use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use br_metron::*;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Reply = (u16, Vec<(&'static str, String)>, String);

#[derive(Default)]
struct Mock {
    script: Mutex<VecDeque<Reply>>,
    seen: Mutex<Vec<String>>,
    headers: Mutex<HeaderMap>,
}

async fn handle(State(mock): State<Arc<Mock>>, uri: Uri, headers: HeaderMap) -> Response {
    mock.seen.lock().unwrap().push(uri.to_string());
    *mock.headers.lock().unwrap() = headers;
    if let Some((status, headers, body)) = mock.script.lock().unwrap().pop_front() {
        let mut response = (StatusCode::from_u16(status).unwrap(), body).into_response();
        for (name, value) in headers {
            response.headers_mut().insert(name, value.parse().unwrap());
        }
        return response;
    }
    let fixtures: Value = serde_json::from_str(include_str!("fixtures/catalog.json")).unwrap();
    let parts: Vec<&str> = uri.path().trim_matches('/').split('/').collect();
    let key = match parts[..] {
        ["api", "issue"] | ["api", _, _, "issue_list"] => "issue_list",
        ["api", "series"] | ["api", _, _, "series_list"] => "series_list",
        ["api", "role" | "series_type"] => "refs",
        ["api", _] => "list",
        ["api", resource, _] => resource,
        _ => "",
    };
    match fixtures.get(key) {
        Some(body) => (
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve(script: impl IntoIterator<Item = Reply>) -> (Client, Arc<Mock>) {
    let mock = Arc::new(Mock {
        script: Mutex::new(script.into_iter().collect()),
        ..Mock::default()
    });
    let app = axum::Router::new()
        .fallback(handle)
        .with_state(mock.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Client::new("secret").unwrap().with_base_url(&base), mock)
}

fn reply(status: u16, headers: &[(&'static str, &str)]) -> Reply {
    let headers = headers.iter().map(|(n, v)| (*n, v.to_string())).collect();
    (status, headers, String::new())
}

fn exhausted(remaining: &'static str, reset: &'static str, seconds: u64) -> Reply {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + Duration::from_secs(seconds);
    (
        200,
        vec![
            (remaining, "0".to_string()),
            (reset, at.as_secs().to_string()),
        ],
        r#"{"count":0,"next":null,"previous":null,"results":[]}"#.to_string(),
    )
}

fn assert_limited_for(result: Result<impl std::fmt::Debug>, at_least: u64) {
    match result {
        Err(Error::RateLimited { retry_at }) => {
            let wait = retry_at.duration_since(SystemTime::now()).unwrap();
            assert!(wait > Duration::from_secs(at_least), "{wait:?}");
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test]
async fn sends_the_token_and_user_agent() {
    let (client, mock) = serve([]).await;
    client.arc(7).await.unwrap();
    let headers = mock.headers.lock().unwrap();
    assert_eq!(headers["authorization"], "Bearer secret");
    assert_eq!(
        headers["user-agent"],
        concat!("br-metron/", env!("CARGO_PKG_VERSION"))
    );
    assert!(!format!("{client:?}").contains("secret"));
}

#[tokio::test]
async fn reads_every_endpoint() {
    let (client, mock) = serve([]).await;
    let resource = ResourceFilter::default();
    let names = NameFilter::default();

    let arcs = client.arcs(&resource).await.unwrap();
    assert!(arcs.has_next);
    assert_eq!((arcs.count, arcs.results[0].id), (1, 2));
    client.characters(&resource).await.unwrap();
    client.creators(&resource).await.unwrap();
    client.imprints(&resource).await.unwrap();
    client.teams(&resource).await.unwrap();
    client.publishers(&Default::default()).await.unwrap();
    client.universes(&Default::default()).await.unwrap();
    assert!(!client.roles(&names).await.unwrap().has_next);
    client.series_types(&names).await.unwrap();

    let issues = client.issues(&Default::default()).await.unwrap();
    assert_eq!(issues.results[0].image, None);
    assert_eq!(issues.results[0].store_date, None);
    client.arc_issues(1, None).await.unwrap();
    client.character_issues(1, None).await.unwrap();
    client.team_issues(1, None).await.unwrap();
    client.series_issues(1, Some(3)).await.unwrap();
    let series = client.series_list(&Default::default()).await.unwrap();
    assert_eq!(series.results[0].series, "Saga (2012)");
    client.publisher_series(1, None).await.unwrap();

    let issue = client.issue(5).await.unwrap();
    assert_eq!((issue.page, issue.isbn.as_str()), (Some(44), ""));
    assert_eq!(issue.price.as_deref(), Some("2.99"));
    assert_eq!(issue.credits[0].role[0].name, "Writer");
    assert_eq!(issue.variants[0].image, None);
    assert_eq!(client.series(3).await.unwrap().status, "Ongoing");
    client.arc(7).await.unwrap();
    assert!(client.character(7).await.unwrap().alias.is_empty());
    assert_eq!(client.creator(7).await.unwrap().death, None);
    client.team(7).await.unwrap();
    assert_eq!(client.universe(7).await.unwrap().designation, "Earth-616");
    assert_eq!(client.publisher(7).await.unwrap().founded, Some(1939));
    client.imprint(7).await.unwrap();

    let seen = mock.seen.lock().unwrap();
    assert_eq!(seen[0], "/api/arc/");
    assert!(seen.contains(&"/api/series_type/".to_string()));
    assert!(seen.contains(&"/api/series/1/issue_list/?page=3".to_string()));
    assert!(seen.contains(&"/api/publisher/1/series_list/".to_string()));
}

#[tokio::test]
async fn sends_only_the_set_filters() {
    let (client, mock) = serve([]).await;
    let issues = IssueFilter {
        number: Some("1".into()),
        series_name: Some("Saga & Co".into()),
        missing_cv_id: Some(false),
        cover_hash_near: Some("00ff00ff00ff00ff".into()),
        role_id: vec![1, 2],
        page: Some(2),
        ..Default::default()
    };
    client.issues(&issues).await.unwrap();
    let series = SeriesFilter {
        status: Some(SeriesStatus::Ongoing),
        year_began: Some(2012),
        ..Default::default()
    };
    client.series_list(&series).await.unwrap();
    assert_eq!(
        *mock.seen.lock().unwrap(),
        [
            "/api/issue/?number=1&series_name=Saga+%26+Co&missing_cv_id=false\
             &cover_hash_near=00ff00ff00ff00ff&role_id=1%2C2&page=2",
            "/api/series/?status=4&year_began=2012",
        ]
    );
}

#[tokio::test]
async fn maps_failures_to_errors_without_retrying() {
    let (client, mock) = serve([
        reply(401, &[]),
        reply(403, &[]),
        reply(404, &[]),
        reply(503, &[]),
        reply(200, &[]),
    ])
    .await;
    assert!(matches!(client.issue(1).await, Err(Error::Auth)));
    assert!(matches!(client.issue(1).await, Err(Error::Auth)));
    assert!(matches!(client.issue(1).await, Err(Error::NotFound)));
    assert!(matches!(
        client.issue(1).await,
        Err(Error::Status { status, .. }) if status == 503
    ));
    assert!(matches!(client.issue(1).await, Err(Error::Decode(_))));
    assert_eq!(mock.seen.lock().unwrap().len(), 5);

    let unreachable = client.with_base_url("http://127.0.0.1:1");
    assert!(matches!(unreachable.issue(1).await, Err(Error::Network(_))));
    assert!(matches!(Client::new("bad\ntoken"), Err(Error::Auth)));
}

#[tokio::test]
async fn waits_out_a_short_429_and_retries() {
    let (client, mock) = serve([reply(429, &[("retry-after", "1")])]).await;
    let start = Instant::now();
    client.issue(5).await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1));
    assert_eq!(mock.seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn gives_up_on_a_429_that_keeps_coming() {
    let (client, mock) = serve(vec![reply(429, &[("retry-after", "0")]); 5]).await;
    assert!(matches!(
        client.issue(5).await,
        Err(Error::RateLimited { .. })
    ));
    assert_eq!(mock.seen.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn a_long_429_fails_at_once_and_blocks_clones() {
    let (client, mock) = serve([reply(429, &[("retry-after", "3600")])]).await;
    let clone = client.clone();
    assert_limited_for(client.issue(5).await, 3500);
    assert_limited_for(clone.issue(5).await, 3500);
    assert_eq!(mock.seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_exhausted_daily_limit_stops_the_next_request() {
    let (client, mock) = serve([exhausted(
        "x-ratelimit-sustained-remaining",
        "x-ratelimit-sustained-reset",
        3600,
    )])
    .await;
    client.arcs(&Default::default()).await.unwrap();
    assert_limited_for(client.issue(5).await, 3500);
    assert_eq!(mock.seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_exhausted_burst_limit_delays_the_next_request() {
    let (client, _) = serve([exhausted(
        "x-ratelimit-burst-remaining",
        "x-ratelimit-burst-reset",
        2,
    )])
    .await;
    client.arcs(&Default::default()).await.unwrap();
    let start = Instant::now();
    client.issue(5).await.unwrap();
    assert!(start.elapsed() >= Duration::from_millis(500));
}

#[tokio::test]
async fn the_maximum_wait_is_configurable() {
    let (client, mock) = serve([reply(429, &[("retry-after", "30")])]).await;
    let client = client.with_max_wait(Duration::from_secs(5));
    assert_limited_for(client.issue(5).await, 25);
    assert_eq!(mock.seen.lock().unwrap().len(), 1);
}
