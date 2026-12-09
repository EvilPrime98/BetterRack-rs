//! The `claude-cli` provider: the turn runs in a spawned `claude -p`, which signs in with the
//! user's own Claude subscription. The CLI's built-in tools are off; it reaches the library only
//! through an MCP endpoint served here on a loopback port, so `Oracle::execute` (read-only mode,
//! approvals) still gates every call.

use super::*;
use std::hash::{BuildHasher, Hasher};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

pub(super) struct CliSession {
    conv_id: String,
    read_only: bool,
    router: Router,
    tx: mpsc::Sender<Value>,
    /// What the turn produced, in order, to append to the conversation afterwards.
    log: Mutex<Vec<Msg>>,
}

fn random_token() -> String {
    let hash = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!("{:016x}{:016x}", hash(), hash())
}

impl Oracle {
    /// The loopback MCP endpoint, bound on first use.
    async fn bridge_port(self: &Arc<Self>) -> Result<u16, String> {
        self.bridge
            .get_or_try_init(|| async {
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .map_err(|e| format!("Could not open the Oracle tool endpoint: {e}"))?;
                let port = listener.local_addr().map_err(|e| e.to_string())?.port();
                let app = Router::new()
                    .route("/mcp/{token}", post(mcp))
                    .with_state(self.clone());
                tokio::spawn(async move {
                    let _ = axum::serve(listener, app).await;
                });
                Ok(port)
            })
            .await
            .copied()
    }

    pub(super) async fn run_cli(
        self: &Arc<Self>,
        router: Router,
        mut conv: Conversation,
        cfg: &OracleConfig,
        system: &str,
        tx: mpsc::Sender<Value>,
    ) -> Result<(), String> {
        let port = self.bridge_port().await?;
        let token = random_token();
        let session = Arc::new(CliSession {
            conv_id: conv.id.clone(),
            read_only: cfg.read_only,
            router,
            tx: tx.clone(),
            log: Mutex::new(Vec::new()),
        });
        self.sessions
            .lock()
            .unwrap()
            .insert(token.clone(), session.clone());
        let workdir = self.dir.join("oracle-cli");
        let _ = std::fs::create_dir_all(&workdir);
        let config_file = workdir.join(format!("mcp-{token}.json"));
        let outcome = self
            .spawn_claude(
                &mut conv,
                cfg,
                system,
                &session,
                port,
                &token,
                &config_file,
                &tx,
            )
            .await;
        self.sessions.lock().unwrap().remove(&token);
        let _ = std::fs::remove_file(&config_file);
        conv.messages.append(&mut session.log.lock().unwrap());
        conv.updated_at = now_ms();
        self.save(&conv);
        outcome
    }

    #[allow(clippy::too_many_arguments)]
    async fn spawn_claude(
        &self,
        conv: &mut Conversation,
        cfg: &OracleConfig,
        system: &str,
        session: &CliSession,
        port: u16,
        token: &str,
        config_file: &FsPath,
        tx: &mpsc::Sender<Value>,
    ) -> Result<(), String> {
        let mcp = json!({ "mcpServers": { "oracle": {
            "type": "http", "url": format!("http://127.0.0.1:{port}/mcp/{token}"),
        } } });
        std::fs::write(config_file, mcp.to_string()).map_err(|e| e.to_string())?;
        let prompt = match conv.messages.iter().rev().find_map(|m| match m {
            Msg::User { text } => Some(text.clone()),
            _ => None,
        }) {
            Some(p) => p,
            None => return Err("There is nothing to ask.".into()),
        };

        let bin = std::env::var("BR_CLAUDE_PATH")
            .ok()
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| "claude".into());
        let mut cmd = Command::new(&bin);
        cmd.current_dir(self.dir.join("oracle-cli"))
            .args(["-p", "--output-format", "stream-json", "--verbose"])
            .args(["--strict-mcp-config", "--mcp-config"])
            .arg(config_file)
            .args(["--tools", "", "--setting-sources", "project"])
            .args(["--allowedTools", "mcp__oracle"])
            .args(["--system-prompt", system])
            .env(
                "MCP_TOOL_TIMEOUT",
                (APPROVAL_TIMEOUT.as_millis() + 60_000).to_string(),
            )
            // An API key in the environment would bill the API instead of the subscription.
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if !cfg.model.is_empty() {
            cmd.args(["--model", &cfg.model]);
        }
        if let Some(id) = &conv.claude_session {
            cmd.args(["--resume", id]);
        }
        let mut child = cmd.spawn().map_err(|e| {
            format!("Could not start `{bin}`: {e}. Install Claude Code and sign in, or set BR_CLAUDE_PATH.")
        })?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        stdin
            .write_all(prompt.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        drop(stdin);
        let mut stderr = child.stderr.take().ok_or("no stderr")?;
        let stderr_task = tokio::spawn(async move {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s).await;
            s
        });

        let mut failure: Option<String> = None;
        let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(ev) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(id) = ev["session_id"].as_str() {
                conv.claude_session = Some(id.to_string());
            }
            match ev["type"].as_str() {
                Some("assistant") => {
                    for block in ev["message"]["content"].as_array().into_iter().flatten() {
                        let text = block["text"].as_str().unwrap_or("").trim();
                        if block["type"] == "text" && !text.is_empty() {
                            let _ = tx.send(json!({ "type": "text", "text": text })).await;
                            session.log.lock().unwrap().push(Msg::Assistant {
                                text: text.to_string(),
                                calls: Vec::new(),
                            });
                        }
                    }
                }
                Some("result") if ev["is_error"] == true => {
                    failure = Some(
                        ev["result"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("Claude stopped with an error.")
                            .to_string(),
                    );
                }
                _ => {}
            }
        }
        let status = child.wait().await.map_err(|e| e.to_string())?;
        let stderr = stderr_task.await.unwrap_or_default();
        if let Some(message) = failure {
            if conv.claude_session.is_some() && message.contains("No conversation found") {
                conv.claude_session = None;
            }
            return Err(message);
        }
        if !status.success() {
            let shown: String = stderr.trim().chars().take(400).collect();
            return Err(format!("`{bin}` exited with {status}: {shown}"));
        }
        Ok(())
    }
}

async fn mcp(
    State(o): State<Arc<Oracle>>,
    Path(token): Path<String>,
    Json(req): Json<Value>,
) -> Response {
    let Some(session) = o.sessions.lock().unwrap().get(&token).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(id) = req.get("id").cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = &req["params"];
    let result = match req["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-03-26"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "oracle", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => {
            let list: Vec<Value> = tools()
                .iter()
                .filter(|t| !session.read_only || t.tier == Tier::Read)
                .map(|t| {
                    json!({
                        "name": t.name, "description": t.description,
                        "inputSchema": t.schema(),
                    })
                })
                .collect();
            json!({ "tools": list })
        }
        "tools/call" => {
            let call = Call {
                id: format!("cli{}", o.counter.fetch_add(1, Ordering::Relaxed)),
                name: params["name"].as_str().unwrap_or("").to_string(),
                args: params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            };
            let r = o
                .execute(
                    &session.router,
                    &session.conv_id,
                    &call,
                    session.read_only,
                    &session.tx,
                )
                .await;
            let _ = session
                .tx
                .send(json!({
                    "type": "tool_result", "callId": r.call_id, "name": r.name,
                    "state": r.state, "content": r.content,
                }))
                .await;
            let reply = json!({
                "content": [{ "type": "text", "text": r.content }],
                "isError": r.state != "done",
            });
            let mut log = session.log.lock().unwrap();
            log.push(Msg::Assistant {
                text: String::new(),
                calls: vec![call],
            });
            log.push(Msg::Tool { results: vec![r] });
            reply
        }
        _ => {
            return Json(json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": "Method not found" },
            }))
            .into_response();
        }
    };
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}
