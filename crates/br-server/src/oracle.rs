//! Oracle, the librarian: a chat agent that answers questions about the library and acts on it
//! through the server's own endpoints. The agent loop runs here, so every client gets it.
//!
//! Tools come from `oracle_tools.json`, one entry per endpoint with a permission tier. A tool call
//! is replayed against the core router in-process. Destructive tools wait for an admin to approve
//! them; the gate is in `Oracle::execute`, not in the prompt.

use crate::error::ApiError;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use br_core::config::keys_match;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::path::{Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};
use tower::ServiceExt;

mod cli;

const ADMIN_HEADER: &str = "x-br-admin-key";
const MAX_STEPS: usize = 12;
const MAX_CONVERSATIONS: usize = 200;
const TOOL_RESULT_CHARS: usize = 12_000;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);
const MODEL_TIMEOUT: Duration = Duration::from_secs(180);
const OPENAI_BASE: &str = "https://api.openai.com/v1";
const ANTHROPIC_BASE: &str = "https://api.anthropic.com";
const DEFAULT_PROMPT: &str = "You are Oracle, the librarian of a BetterRack comic library. \
Answer questions about the library and act on it with the tools. Look things up with the tools \
instead of guessing. Be brief. Destructive actions pause for the user's approval: ask for one \
only when the user wants it. When a tool says the store is not configured, tell the user to set \
the store API URL in Settings.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Read,
    Write,
    Destructive,
}

#[derive(Debug, Deserialize)]
struct ParamDef {
    name: String,
    #[serde(rename = "in")]
    loc: String,
    #[serde(default)]
    required: bool,
    schema: Value,
}

#[derive(Debug, Deserialize)]
struct ToolDef {
    name: String,
    description: String,
    method: String,
    path: String,
    tier: Tier,
    #[serde(default)]
    fixed: BTreeMap<String, String>,
    params: Vec<ParamDef>,
}

impl ToolDef {
    fn schema(&self) -> Value {
        let props: Map<String, Value> = self
            .params
            .iter()
            .map(|p| (p.name.clone(), p.schema.clone()))
            .collect();
        let required: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required)
            .map(|p| p.name.as_str())
            .collect();
        json!({ "type": "object", "properties": props, "required": required })
    }
}

fn tools() -> &'static [ToolDef] {
    static TOOLS: OnceLock<Vec<ToolDef>> = OnceLock::new();
    TOOLS.get_or_init(|| {
        serde_json::from_str(include_str!("../oracle_tools.json"))
            .expect("oracle_tools.json is valid")
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct OracleConfig {
    /// `openai` (any OpenAI-compatible endpoint), `anthropic`, or `claude-cli` (a spawned Claude Code, on the user's subscription). Empty means not set up.
    provider: String,
    base_url: String,
    model: String,
    api_key: String,
    system_prompt: String,
    read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Call {
    id: String,
    name: String,
    args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolResult {
    call_id: String,
    name: String,
    content: String,
    /// `done`, `error` or `denied`.
    state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
enum Msg {
    User {
        text: String,
    },
    Assistant {
        text: String,
        #[serde(default)]
        calls: Vec<Call>,
    },
    Tool {
        results: Vec<ToolResult>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conversation {
    id: String,
    title: String,
    created_at: i64,
    updated_at: i64,
    messages: Vec<Msg>,
    /// The Claude CLI session of this chat, for `--resume` (`claude-cli` provider).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    claude_session: Option<String>,
}

struct Pending {
    conversation_id: String,
    tool: String,
    args: Value,
    tx: oneshot::Sender<bool>,
}

pub struct Oracle {
    dir: PathBuf,
    admin_key: Option<String>,
    config: Mutex<OracleConfig>,
    running: Mutex<HashSet<String>>,
    pending: Mutex<HashMap<String, Pending>>,
    /// The last failed turn of each conversation, for clients that poll instead of streaming.
    errors: Mutex<HashMap<String, String>>,
    counter: AtomicU64,
    http: reqwest::Client,
    /// Port of the loopback MCP endpoint the Claude CLI calls tools through.
    bridge: tokio::sync::OnceCell<u16>,
    sessions: Mutex<HashMap<String, std::sync::Arc<cli::CliSession>>>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn truncate(mut s: String) -> String {
    if s.chars().count() <= TOOL_RESULT_CHARS {
        return s;
    }
    let total = s.len();
    let cut = s
        .char_indices()
        .nth(TOOL_RESULT_CHARS)
        .map_or(s.len(), |(i, _)| i);
    s.truncate(cut);
    format!("{s}\n...[truncated, {total} bytes in all; page the query or narrow it]")
}

impl Oracle {
    /// Config and history live under `<data_dir>/oracle*`. `admin_key` (`BR_ADMIN_KEY`) names the
    /// admin; without it every holder of the API key is the admin.
    pub fn open(data_dir: &FsPath, admin_key: Option<String>) -> Self {
        let config = std::fs::read_to_string(data_dir.join("oracle.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            dir: data_dir.to_path_buf(),
            admin_key,
            config: Mutex::new(config),
            running: Mutex::new(HashSet::new()),
            pending: Mutex::new(HashMap::new()),
            errors: Mutex::new(HashMap::new()),
            counter: AtomicU64::new(0),
            http: reqwest::Client::new(),
            bridge: tokio::sync::OnceCell::new(),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    fn config(&self) -> OracleConfig {
        self.config.lock().unwrap().clone()
    }

    fn is_admin(&self, headers: &HeaderMap) -> bool {
        match &self.admin_key {
            None => true,
            Some(k) => headers
                .get(ADMIN_HEADER)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|p| keys_match(p, k)),
        }
    }

    fn require_admin(&self, headers: &HeaderMap) -> Result<(), ApiError> {
        if self.is_admin(headers) {
            Ok(())
        } else {
            Err(ApiError::Json(
                StatusCode::FORBIDDEN,
                "Only the admin can do this.".into(),
            ))
        }
    }

    fn conversations_dir(&self) -> PathBuf {
        self.dir.join("oracle")
    }

    fn load(&self, id: &str) -> Option<Conversation> {
        if !valid_id(id) {
            return None;
        }
        let text =
            std::fs::read_to_string(self.conversations_dir().join(format!("{id}.json"))).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn save(&self, conv: &Conversation) {
        let dir = self.conversations_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string(conv) {
            if let Err(e) = std::fs::write(dir.join(format!("{}.json", conv.id)), text) {
                tracing::error!(err = %e, "could not save an Oracle conversation");
            }
        }
    }

    fn all(&self) -> Vec<Conversation> {
        let Ok(entries) = std::fs::read_dir(self.conversations_dir()) else {
            return Vec::new();
        };
        let mut all: Vec<Conversation> = entries
            .filter_map(Result::ok)
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|t| serde_json::from_str(&t).ok())
            .collect();
        all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        all
    }

    fn set_running(&self, id: &str) -> bool {
        self.running.lock().unwrap().insert(id.to_string())
    }

    /// Run one tool call. Destructive calls park here until an admin answers or the wait runs out.
    async fn execute(
        &self,
        router: &Router,
        conv_id: &str,
        call: &Call,
        read_only: bool,
        tx: &mpsc::Sender<Value>,
    ) -> ToolResult {
        let result = |state: &str, content: String| ToolResult {
            call_id: call.id.clone(),
            name: call.name.clone(),
            content,
            state: state.into(),
        };
        let Some(tool) = tools().iter().find(|t| t.name == call.name) else {
            return result("error", format!("Unknown tool {}.", call.name));
        };
        if read_only && tool.tier != Tier::Read {
            return result(
                "denied",
                "Oracle is read-only; this action is not allowed.".into(),
            );
        }
        if tool.tier == Tier::Destructive {
            let (otx, orx) = oneshot::channel();
            self.pending.lock().unwrap().insert(
                call.id.clone(),
                Pending {
                    conversation_id: conv_id.to_string(),
                    tool: call.name.clone(),
                    args: call.args.clone(),
                    tx: otx,
                },
            );
            let _ = tx
                .send(call_event(call, tool.tier, "pending_approval"))
                .await;
            let approved = matches!(
                tokio::time::timeout(APPROVAL_TIMEOUT, orx).await,
                Ok(Ok(true))
            );
            self.pending.lock().unwrap().remove(&call.id);
            if !approved {
                return result(
                    "denied",
                    "The user did not approve this action (denied or no answer). Do not retry it unless they ask again.".into(),
                );
            }
        }
        let _ = tx.send(call_event(call, tool.tier, "running")).await;
        let (state, content) = match build_request(tool, &call.args) {
            Err(e) => ("error", e),
            Ok(req) => match router.clone().oneshot(req).await {
                Err(never) => match never {},
                Ok(res) => {
                    let status = res.status();
                    let bytes = axum::body::to_bytes(res.into_body(), 8 << 20)
                        .await
                        .unwrap_or_default();
                    let body = String::from_utf8_lossy(&bytes).into_owned();
                    if status == StatusCode::CONFLICT && body.contains("Store API URL") {
                        (
                            "error",
                            "The store is not set up: its API URL is empty. Ask the user to set the Store API URL in Settings, then try again.".to_string(),
                        )
                    } else if status.is_success() {
                        ("done", truncate(body))
                    } else {
                        ("error", truncate(format!("HTTP {status}: {body}")))
                    }
                }
            },
        };
        result(state, content)
    }

    async fn run_turn(
        &self,
        state: AppState,
        mut conv: Conversation,
        tx: mpsc::Sender<Value>,
    ) -> Result<(), String> {
        let cfg = self.config();
        let cli = cfg.provider == "claude-cli";
        if cfg.provider.is_empty() || (cfg.model.is_empty() && !cli) {
            return Err("Oracle is not set up. The admin must choose a provider and a model in its settings.".into());
        }
        let router = crate::api_router(state.clone());
        let read_only = cfg.read_only;
        let system = if cfg.system_prompt.trim().is_empty() {
            DEFAULT_PROMPT.to_string()
        } else {
            cfg.system_prompt.clone()
        };
        if cli {
            return state
                .oracle
                .clone()
                .run_cli(router, conv, &cfg, &system, tx)
                .await;
        }
        for _ in 0..MAX_STEPS {
            let reply = self
                .ask_model(&cfg, &system, &conv.messages, read_only)
                .await?;
            if !reply.text.is_empty() {
                let _ = tx.send(json!({ "type": "text", "text": reply.text })).await;
            }
            if reply.calls.is_empty() {
                conv.messages.push(Msg::Assistant {
                    text: reply.text,
                    calls: Vec::new(),
                });
                conv.updated_at = now_ms();
                self.save(&conv);
                return Ok(());
            }
            let mut results = Vec::new();
            for call in &reply.calls {
                let r = self.execute(&router, &conv.id, call, read_only, &tx).await;
                let _ = tx
                    .send(json!({
                        "type": "tool_result", "callId": r.call_id, "name": r.name,
                        "state": r.state, "content": r.content,
                    }))
                    .await;
                results.push(r);
            }
            conv.messages.push(Msg::Assistant {
                text: reply.text,
                calls: reply.calls,
            });
            conv.messages.push(Msg::Tool { results });
            conv.updated_at = now_ms();
            self.save(&conv);
        }
        Err(format!(
            "Stopped after {MAX_STEPS} tool rounds without an answer."
        ))
    }

    async fn ask_model(
        &self,
        cfg: &OracleConfig,
        system: &str,
        history: &[Msg],
        read_only: bool,
    ) -> Result<Reply, String> {
        let visible: Vec<&ToolDef> = tools()
            .iter()
            .filter(|t| !read_only || t.tier == Tier::Read)
            .collect();
        let (url, body) = match cfg.provider.as_str() {
            "anthropic" => (
                format!("{}/v1/messages", base(&cfg.base_url, ANTHROPIC_BASE)),
                anthropic_body(cfg, system, history, &visible),
            ),
            "openai" => (
                format!("{}/chat/completions", base(&cfg.base_url, OPENAI_BASE)),
                openai_body(cfg, system, history, &visible),
            ),
            other => return Err(format!("Unknown provider {other:?}.")),
        };
        let mut req = self.http.post(&url).timeout(MODEL_TIMEOUT).json(&body);
        if cfg.provider == "anthropic" {
            req = req
                .header("x-api-key", &cfg.api_key)
                .header("anthropic-version", "2023-06-01");
        } else if !cfg.api_key.is_empty() {
            req = req.bearer_auth(&cfg.api_key);
        }
        let res = req
            .send()
            .await
            .map_err(|e| format!("Could not reach the model endpoint: {e}"))?;
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        if !status.is_success() {
            let shown: String = text.chars().take(400).collect();
            return Err(format!("The model endpoint answered {status}: {shown}"));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("The model endpoint sent invalid JSON: {e}"))?;
        if cfg.provider == "anthropic" {
            parse_anthropic(&v)
        } else {
            parse_openai(&v, &self.counter)
        }
    }
}

fn base(configured: &str, default: &'static str) -> String {
    let b = configured.trim().trim_end_matches('/');
    if b.is_empty() { default } else { b }.to_string()
}

struct Reply {
    text: String,
    calls: Vec<Call>,
}

fn call_event(call: &Call, tier: Tier, state: &str) -> Value {
    json!({
        "type": "tool_call", "callId": call.id, "name": call.name,
        "args": call.args, "tier": tier, "state": state,
    })
}

fn build_request(tool: &ToolDef, args: &Value) -> Result<Request<Body>, String> {
    let args = match args {
        Value::Object(m) => m.clone(),
        Value::Null => Map::new(),
        _ => return Err("Tool arguments must be a JSON object.".into()),
    };
    for p in tool.params.iter().filter(|p| p.required) {
        if args.get(&p.name).is_none_or(Value::is_null) {
            return Err(format!("Missing required argument {}.", p.name));
        }
    }
    let mut path = tool.path.clone();
    let mut query: Vec<(String, String)> = tool.fixed.clone().into_iter().collect();
    let mut body = Map::new();
    for p in &tool.params {
        let Some(v) = args.get(&p.name).filter(|v| !v.is_null()) else {
            continue;
        };
        match p.loc.as_str() {
            "path" => {
                path = path.replace(&format!("{{{}}}", p.name), &percent_encode(&value_text(v)))
            }
            "query" => query.push((p.name.clone(), value_text(v))),
            _ => {
                body.insert(p.name.clone(), v.clone());
            }
        }
    }
    if !query.is_empty() {
        let q: Vec<String> = query
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
            .collect();
        path = format!("{path}?{}", q.join("&"));
    }
    let method: Method = tool.method.parse().map_err(|_| "bad method".to_string())?;
    let mut req = Request::builder().method(method).uri(path);
    let body = if body.is_empty() && tool.method != "PATCH" {
        Body::empty()
    } else {
        req = req.header(header::CONTENT_TYPE, "application/json");
        Body::from(Value::Object(body).to_string())
    };
    req.body(body).map_err(|e| e.to_string())
}

fn openai_body(cfg: &OracleConfig, system: &str, history: &[Msg], tools: &[&ToolDef]) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": system })];
    for m in history {
        match m {
            Msg::User { text } => messages.push(json!({ "role": "user", "content": text })),
            Msg::Assistant { text, calls } => {
                let mut o = json!({ "role": "assistant", "content": text });
                if !calls.is_empty() {
                    o["tool_calls"] = calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.id, "type": "function",
                                "function": { "name": c.name, "arguments": c.args.to_string() },
                            })
                        })
                        .collect();
                }
                messages.push(o);
            }
            Msg::Tool { results } => {
                for r in results {
                    messages.push(json!({
                        "role": "tool", "tool_call_id": r.call_id, "content": r.content,
                    }));
                }
            }
        }
    }
    let mut body = json!({ "model": cfg.model, "messages": messages });
    if !tools.is_empty() {
        body["tools"] = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": { "name": t.name, "description": t.description, "parameters": t.schema() },
                })
            })
            .collect();
    }
    body
}

fn parse_openai(v: &Value, counter: &AtomicU64) -> Result<Reply, String> {
    let msg = &v["choices"][0]["message"];
    if msg.is_null() {
        return Err("The model endpoint sent no message.".into());
    }
    let calls = msg["tool_calls"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| {
                    let args = match &c["function"]["arguments"] {
                        Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                        Value::Null => json!({}),
                        other => other.clone(),
                    };
                    Call {
                        id: c["id"].as_str().map(str::to_string).unwrap_or_else(|| {
                            format!("call{}", counter.fetch_add(1, Ordering::Relaxed))
                        }),
                        name: c["function"]["name"].as_str().unwrap_or("").to_string(),
                        args,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Reply {
        text: msg["content"].as_str().unwrap_or("").to_string(),
        calls,
    })
}

fn anthropic_body(cfg: &OracleConfig, system: &str, history: &[Msg], tools: &[&ToolDef]) -> Value {
    let mut messages = Vec::new();
    for m in history {
        match m {
            Msg::User { text } => messages.push(json!({ "role": "user", "content": text })),
            Msg::Assistant { text, calls } => {
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for c in calls {
                    blocks.push(json!({
                        "type": "tool_use", "id": c.id, "name": c.name, "input": c.args,
                    }));
                }
                messages.push(json!({ "role": "assistant", "content": blocks }));
            }
            Msg::Tool { results } => {
                let blocks: Vec<Value> = results
                    .iter()
                    .map(|r| {
                        json!({
                            "type": "tool_result", "tool_use_id": r.call_id,
                            "content": r.content, "is_error": r.state != "done",
                        })
                    })
                    .collect();
                messages.push(json!({ "role": "user", "content": blocks }));
            }
        }
    }
    let mut body = json!({
        "model": cfg.model, "max_tokens": 4096, "system": system, "messages": messages,
    });
    if !tools.is_empty() {
        body["tools"] = tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.schema() }))
            .collect();
    }
    body
}

fn parse_anthropic(v: &Value) -> Result<Reply, String> {
    let blocks = v["content"]
        .as_array()
        .ok_or("The model endpoint sent no content.")?;
    let mut text = String::new();
    let mut calls = Vec::new();
    for b in blocks {
        match b["type"].as_str() {
            Some("text") => text.push_str(b["text"].as_str().unwrap_or("")),
            Some("tool_use") => calls.push(Call {
                id: b["id"].as_str().unwrap_or("").to_string(),
                name: b["name"].as_str().unwrap_or("").to_string(),
                args: b["input"].clone(),
            }),
            _ => {}
        }
    }
    Ok(Reply { text, calls })
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/oracle/status", get(status))
        .route("/api/oracle/config", axum::routing::put(put_config))
        .route(
            "/api/oracle/conversations",
            get(list_conversations).post(create_conversation),
        )
        .route(
            "/api/oracle/conversations/{id}",
            get(get_conversation).delete(delete_conversation),
        )
        .route(
            "/api/oracle/conversations/{id}/messages",
            post(send_message),
        )
        .route("/api/oracle/approvals", get(list_approvals))
        .route("/api/oracle/approvals/{call_id}", post(answer_approval))
}

/// Never includes the API key.
async fn status(State(s): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let o = &s.oracle;
    let c = o.config();
    Json(json!({
        "configured": c.provider == "claude-cli" || (!c.provider.is_empty() && !c.model.is_empty()),
        "provider": c.provider, "baseUrl": c.base_url, "model": c.model,
        "systemPrompt": c.system_prompt, "readOnly": c.read_only,
        "hasKey": !c.api_key.is_empty(),
        "admin": o.is_admin(&headers),
    }))
}

async fn put_config(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let o = &s.oracle;
    o.require_admin(&headers)?;
    let mut c = o.config();
    let text = |k: &str| {
        body.get(k)
            .and_then(Value::as_str)
            .map(|v| v.trim().to_string())
    };
    if let Some(p) = text("provider") {
        if !matches!(p.as_str(), "" | "openai" | "anthropic" | "claude-cli") {
            return Err(ApiError::bad_request(
                "provider must be openai, anthropic or claude-cli.",
            ));
        }
        c.provider = p;
    }
    if let Some(v) = text("baseUrl") {
        c.base_url = v;
    }
    if let Some(v) = text("model") {
        c.model = v;
    }
    if let Some(v) = body.get("systemPrompt").and_then(Value::as_str) {
        c.system_prompt = v.to_string();
    }
    if let Some(v) = body.get("readOnly").and_then(Value::as_bool) {
        c.read_only = v;
    }
    match text("apiKey") {
        Some(k) if !k.is_empty() => c.api_key = k,
        _ if body.get("clearApiKey").and_then(Value::as_bool) == Some(true) => c.api_key.clear(),
        _ => {}
    }
    let file = o.dir.join("oracle.json");
    let json = serde_json::to_string_pretty(&c).map_err(|e| ApiError::Internal(e.to_string()))?;
    std::fs::write(&file, json).map_err(|e| ApiError::Internal(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    *o.config.lock().unwrap() = c;
    Ok(status(State(s), headers).await)
}

async fn list_conversations(State(s): State<AppState>) -> Json<Value> {
    let list: Vec<Value> = s
        .oracle
        .all()
        .iter()
        .map(|c| json!({ "id": c.id, "title": c.title, "updatedAt": c.updated_at }))
        .collect();
    Json(json!(list))
}

async fn create_conversation(State(s): State<AppState>) -> Json<Value> {
    let o = &s.oracle;
    let now = now_ms();
    let conv = Conversation {
        id: format!(
            "{:x}{:04x}",
            now,
            o.counter.fetch_add(1, Ordering::Relaxed) & 0xffff
        ),
        title: "New chat".into(),
        created_at: now,
        updated_at: now,
        messages: Vec::new(),
        claude_session: None,
    };
    o.save(&conv);
    for old in o.all().into_iter().skip(MAX_CONVERSATIONS) {
        let _ = std::fs::remove_file(o.conversations_dir().join(format!("{}.json", old.id)));
    }
    Json(json!(conv))
}

fn conversation_not_found() -> ApiError {
    ApiError::Json(StatusCode::NOT_FOUND, "Conversation not found".into())
}

async fn get_conversation(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let conv = s.oracle.load(&id).ok_or_else(conversation_not_found)?;
    let mut v = json!(conv);
    v["running"] = json!(s.oracle.running.lock().unwrap().contains(&id));
    v["error"] = json!(s.oracle.errors.lock().unwrap().get(&id));
    Ok(Json(v))
}

async fn delete_conversation(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if s.oracle.load(&id).is_none() {
        return Err(conversation_not_found());
    }
    let _ = std::fs::remove_file(s.oracle.conversations_dir().join(format!("{id}.json")));
    Ok(Json(json!({ "error": false })))
}

#[derive(Deserialize)]
struct SendBody {
    text: String,
}

fn sse_event(v: &Value) -> Event {
    Event::default()
        .event(v["type"].as_str().unwrap_or("message"))
        .data(v.to_string())
}

/// Runs one user turn and streams it: `text`, `tool_call`, `tool_result`, then `done` or `error`.
/// The turn keeps running if the client leaves; an approval nobody answers is denied.
/// `?stream=false` answers `202` at once instead: the turn runs on, and the client polls the
/// conversation (`running`, `error`) and `/approvals`.
async fn send_message(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<SendBody>,
) -> Result<Response, ApiError> {
    let text = body.text.trim().to_string();
    if text.is_empty() {
        return Err(ApiError::bad_request("text is required."));
    }
    let mut conv = s.oracle.load(&id).ok_or_else(conversation_not_found)?;
    if !s.oracle.set_running(&id) {
        return Err(ApiError::Json(
            StatusCode::CONFLICT,
            "This conversation is already answering.".into(),
        ));
    }
    if conv.messages.is_empty() {
        conv.title = text.chars().take(60).collect();
    }
    conv.messages.push(Msg::User { text });
    conv.updated_at = now_ms();
    s.oracle.save(&conv);
    s.oracle.errors.lock().unwrap().remove(&id);
    let streaming = q.get("stream").is_none_or(|v| v != "false");

    let (tx, rx) = mpsc::channel::<Value>(64);
    let task_state = s.clone();
    tokio::spawn(async move {
        let outcome = task_state
            .oracle
            .run_turn(task_state.clone(), conv, tx.clone())
            .await;
        let last = match outcome {
            Ok(()) => json!({ "type": "done" }),
            Err(message) => {
                task_state
                    .oracle
                    .errors
                    .lock()
                    .unwrap()
                    .insert(id.clone(), message.clone());
                json!({ "type": "error", "message": message })
            }
        };
        task_state.oracle.running.lock().unwrap().remove(&id);
        let _ = tx.send(last).await;
    });
    if !streaming {
        return Ok((StatusCode::ACCEPTED, Json(json!({ "error": false }))).into_response());
    }
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|v| (Ok::<_, Infallible>(sse_event(&v)), rx))
    });
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

async fn list_approvals(State(s): State<AppState>) -> Json<Value> {
    let list: Vec<Value> = s
        .oracle
        .pending
        .lock()
        .unwrap()
        .iter()
        .map(|(call_id, p)| {
            json!({
                "callId": call_id, "conversationId": p.conversation_id,
                "name": p.tool, "args": p.args,
            })
        })
        .collect();
    Json(json!(list))
}

#[derive(Deserialize)]
struct ApprovalBody {
    approve: bool,
}

async fn answer_approval(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(call_id): Path<String>,
    Json(body): Json<ApprovalBody>,
) -> Result<Json<Value>, ApiError> {
    s.oracle.require_admin(&headers)?;
    let pending = s.oracle.pending.lock().unwrap().remove(&call_id);
    let Some(p) = pending else {
        return Err(ApiError::Json(
            StatusCode::NOT_FOUND,
            "Nothing waits for that approval.".into(),
        ));
    };
    let _ = p.tx.send(body.approve);
    Ok(Json(json!({ "error": false })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_is_well_formed() {
        let mut seen = HashSet::new();
        for t in tools() {
            assert!(seen.insert(&t.name), "duplicate tool {}", t.name);
            t.method.parse::<Method>().unwrap();
            for p in t.params.iter().filter(|p| p.loc == "path") {
                assert!(t.path.contains(&format!("{{{}}}", p.name)), "{}", t.name);
            }
        }
    }

    #[test]
    fn request_substitutes_and_encodes() {
        let t = tools().iter().find(|t| t.name == "comic_info").unwrap();
        let req = build_request(t, &json!({ "uid": "a b/c" })).unwrap();
        assert_eq!(req.uri().path(), "/api/library/a%20b%2Fc/comicinfo");
        assert!(build_request(t, &json!({})).is_err());
    }

    #[test]
    fn long_results_are_cut() {
        let cut = truncate("x".repeat(TOOL_RESULT_CHARS + 50));
        assert!(cut.contains("truncated"));
        assert!(cut.len() < TOOL_RESULT_CHARS + 120);
    }
}
