use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use br_core::config::Config;
use br_server::{app_with_web, state::AppState};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

async fn mock_model(tool: &str, args: Value) -> (String, Arc<Mutex<Vec<Value>>>) {
    #[derive(Clone)]
    struct M {
        tool: String,
        args: Value,
        seen: Arc<Mutex<Vec<Value>>>,
    }
    async fn chat(State(m): State<M>, Json(body): Json<Value>) -> Json<Value> {
        m.seen.lock().unwrap().push(body.clone());
        let last_is_tool = body["messages"]
            .as_array()
            .and_then(|a| a.last())
            .is_some_and(|l| l["role"] == "tool");
        if last_is_tool {
            return Json(json!({ "choices": [{ "message": { "content": "all done" } }] }));
        }
        Json(
            json!({ "choices": [{ "message": { "content": "", "tool_calls": [{
            "id": "c1", "type": "function",
            "function": { "name": m.tool, "arguments": m.args.to_string() },
        }] } }] }),
        )
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/chat/completions", post(chat))
        .with_state(M {
            tool: tool.into(),
            args,
            seen: seen.clone(),
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

fn router(admin_key: Option<&str>) -> (tempfile::TempDir, Router) {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::from_lookup(|_| None, dir.path().to_path_buf());
    let mut state = AppState::open(config).unwrap();
    state.oracle = Arc::new(br_server::oracle::Oracle::open(
        dir.path(),
        admin_key.map(str::to_string),
    ));
    (dir, app_with_web(state, None))
}

async fn call(
    r: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, String) {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let res = r.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn setup(r: &Router, url: &str, extra: Value) -> String {
    let mut cfg =
        json!({ "provider": "openai", "baseUrl": url, "model": "m", "apiKey": "sk-secret" });
    cfg.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let (s, _) = call(r, "PUT", "/api/oracle/config", Some(cfg), &[]).await;
    assert_eq!(s, StatusCode::OK);
    let (_, conv) = call(r, "POST", "/api/oracle/conversations", None, &[]).await;
    serde_json::from_str::<Value>(&conv).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn read_tool_runs_and_history_is_kept() {
    let (url, seen) = mock_model("server_info", json!({})).await;
    let (_d, r) = router(None);
    let id = setup(&r, &url, json!({})).await;
    let (s, stream) = call(
        &r,
        "POST",
        &format!("/api/oracle/conversations/{id}/messages"),
        Some(json!({ "text": "what server is this?" })),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(stream.contains("event: tool_call"), "{stream}");
    assert!(stream.contains("event: tool_result"), "{stream}");
    assert!(stream.contains("all done") && stream.contains("event: done"));
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["role"] == "tool")
    );
    drop(calls);
    let (_, conv) = call(
        &r,
        "GET",
        &format!("/api/oracle/conversations/{id}"),
        None,
        &[],
    )
    .await;
    let conv: Value = serde_json::from_str(&conv).unwrap();
    assert_eq!(conv["title"], "what server is this?");
    assert_eq!(conv["messages"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn status_never_returns_the_key() {
    let (url, _) = mock_model("server_info", json!({})).await;
    let (_d, r) = router(None);
    setup(&r, &url, json!({})).await;
    let (_, status) = call(&r, "GET", "/api/oracle/status", None, &[]).await;
    assert!(!status.contains("sk-secret"));
    let v: Value = serde_json::from_str(&status).unwrap();
    assert_eq!(v["hasKey"], true);
    assert_eq!(v["configured"], true);
}

#[tokio::test]
async fn destructive_call_waits_for_approval() {
    let (url, _) = mock_model("folder_delete", json!({ "folderUid": "nope" })).await;
    let (_d, r) = router(Some("adm"));
    let (s, _) = call(
        &r,
        "PUT",
        "/api/oracle/config",
        Some(json!({ "provider": "openai", "baseUrl": url, "model": "m" })),
        &[("x-br-admin-key", "adm")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, conv) = call(&r, "POST", "/api/oracle/conversations", None, &[]).await;
    let id = serde_json::from_str::<Value>(&conv).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let turn = {
        let r = r.clone();
        tokio::spawn(async move {
            call(
                &r,
                "POST",
                &format!("/api/oracle/conversations/{id}/messages"),
                Some(json!({ "text": "delete it" })),
                &[],
            )
            .await
        })
    };
    let mut pending = Vec::new();
    for _ in 0..100 {
        let (_, list) = call(&r, "GET", "/api/oracle/approvals", None, &[]).await;
        pending = serde_json::from_str::<Vec<Value>>(&list).unwrap();
        if !pending.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(pending[0]["name"], "folder_delete");
    let uri = format!(
        "/api/oracle/approvals/{}",
        pending[0]["callId"].as_str().unwrap()
    );
    let (s, _) = call(&r, "POST", &uri, Some(json!({ "approve": false })), &[]).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "non-admin cannot answer");
    let (s, _) = call(
        &r,
        "POST",
        &uri,
        Some(json!({ "approve": false })),
        &[("x-br-admin-key", "adm")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, stream) = turn.await.unwrap();
    assert!(stream.contains("\"state\":\"denied\""), "{stream}");
    assert!(stream.contains("event: done"));
}

#[tokio::test]
async fn read_only_denies_writes_and_hides_them() {
    let (url, seen) = mock_model("folder_create", json!({ "folderName": "x" })).await;
    let (_d, r) = router(None);
    let id = setup(&r, &url, json!({ "readOnly": true })).await;
    let (_, stream) = call(
        &r,
        "POST",
        &format!("/api/oracle/conversations/{id}/messages"),
        Some(json!({ "text": "make a folder" })),
        &[],
    )
    .await;
    assert!(stream.contains("\"state\":\"denied\""), "{stream}");
    let tools = seen.lock().unwrap()[0]["tools"].clone();
    let names: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"library_list") && !names.contains(&"folder_create"));
}

#[tokio::test]
async fn unset_store_url_tells_the_agent_what_to_configure() {
    let (url, _) = mock_model("store_search", json!({ "search": "batman" })).await;
    let (_d, r) = router(None);
    let id = setup(&r, &url, json!({})).await;
    let (_, stream) = call(
        &r,
        "POST",
        &format!("/api/oracle/conversations/{id}/messages"),
        Some(json!({ "text": "find batman" })),
        &[],
    )
    .await;
    assert!(stream.contains("Store API URL in Settings"), "{stream}");
}

#[tokio::test]
async fn unconfigured_oracle_reports_an_error() {
    let (_d, r) = router(None);
    let (_, conv) = call(&r, "POST", "/api/oracle/conversations", None, &[]).await;
    let id = serde_json::from_str::<Value>(&conv).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, stream) = call(
        &r,
        "POST",
        &format!("/api/oracle/conversations/{id}/messages"),
        Some(json!({ "text": "hi" })),
        &[],
    )
    .await;
    assert!(stream.contains("event: error") && stream.contains("not set up"));
}

#[tokio::test]
async fn polling_mode_returns_at_once_and_keeps_history() {
    let (url, _) = mock_model("server_info", json!({})).await;
    let (_d, r) = router(None);
    let id = setup(&r, &url, json!({})).await;
    let (s, _) = call(
        &r,
        "POST",
        &format!("/api/oracle/conversations/{id}/messages?stream=false"),
        Some(json!({ "text": "hi" })),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let mut conv = Value::Null;
    for _ in 0..100 {
        let (_, text) = call(
            &r,
            "GET",
            &format!("/api/oracle/conversations/{id}"),
            None,
            &[],
        )
        .await;
        conv = serde_json::from_str(&text).unwrap();
        if conv["running"] == false && conv["messages"].as_array().unwrap().len() == 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(conv["running"], false);
    assert_eq!(conv["messages"].as_array().unwrap().len(), 4);
    assert!(conv["error"].is_null());
}
