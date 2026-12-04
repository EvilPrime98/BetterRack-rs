use crate::limits::Limits;
use crate::*;
use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::Arc as Shared;
use std::time::{Duration, SystemTime};

const BASE_URL: &str = "https://metron.cloud";
const USER_AGENT: &str = concat!("br-metron/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_WAIT: Duration = Duration::from_secs(65);
const MAX_RETRIES: u32 = 3;

/// Clones share the connection pool and the rate-limit state.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    max_wait: Duration,
    limits: Shared<Limits>,
}

impl Client {
    /// `token` is a Metron API token. It is only kept in memory, to be sent with each request.
    pub fn new(token: &str) -> Result<Self> {
        let mut auth =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Auth)?;
        auth.set_sensitive(true);
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .default_headers(HeaderMap::from_iter([(AUTHORIZATION, auth)]))
            .timeout(TIMEOUT)
            .build()?;
        Ok(Self {
            http,
            base_url: BASE_URL.to_string(),
            max_wait: MAX_WAIT,
            limits: Shared::default(),
        })
    }

    /// Replaces `https://metron.cloud`, for tests.
    pub fn with_base_url(mut self, base_url: &str) -> Self {
        self.base_url = base_url.trim_end_matches('/').to_string();
        self
    }

    /// The longest rate-limit wait a call sits out before returning [`Error::RateLimited`].
    /// Default 65 s.
    pub fn with_max_wait(mut self, max_wait: Duration) -> Self {
        self.max_wait = max_wait;
        self
    }

    pub async fn arcs(&self, filter: &ResourceFilter) -> Result<Page<ListRef>> {
        self.get("arc/", filter).await
    }

    pub async fn arc(&self, id: u64) -> Result<Arc> {
        self.detail("arc", id).await
    }

    pub async fn arc_issues(&self, id: u64, page: Option<u32>) -> Result<Page<IssueSummary>> {
        self.nested("arc", id, "issue_list", page).await
    }

    pub async fn characters(&self, filter: &ResourceFilter) -> Result<Page<ListRef>> {
        self.get("character/", filter).await
    }

    pub async fn character(&self, id: u64) -> Result<Character> {
        self.detail("character", id).await
    }

    pub async fn character_issues(&self, id: u64, page: Option<u32>) -> Result<Page<IssueSummary>> {
        self.nested("character", id, "issue_list", page).await
    }

    pub async fn creators(&self, filter: &ResourceFilter) -> Result<Page<ListRef>> {
        self.get("creator/", filter).await
    }

    pub async fn creator(&self, id: u64) -> Result<Creator> {
        self.detail("creator", id).await
    }

    pub async fn imprints(&self, filter: &ResourceFilter) -> Result<Page<ListRef>> {
        self.get("imprint/", filter).await
    }

    pub async fn imprint(&self, id: u64) -> Result<Imprint> {
        self.detail("imprint", id).await
    }

    pub async fn issues(&self, filter: &IssueFilter) -> Result<Page<IssueSummary>> {
        self.get("issue/", filter).await
    }

    pub async fn issue(&self, id: u64) -> Result<Issue> {
        self.detail("issue", id).await
    }

    pub async fn publishers(&self, filter: &PublisherFilter) -> Result<Page<ListRef>> {
        self.get("publisher/", filter).await
    }

    pub async fn publisher(&self, id: u64) -> Result<Publisher> {
        self.detail("publisher", id).await
    }

    pub async fn publisher_series(
        &self,
        id: u64,
        page: Option<u32>,
    ) -> Result<Page<SeriesSummary>> {
        self.nested("publisher", id, "series_list", page).await
    }

    pub async fn series_list(&self, filter: &SeriesFilter) -> Result<Page<SeriesSummary>> {
        self.get("series/", filter).await
    }

    pub async fn series(&self, id: u64) -> Result<Series> {
        self.detail("series", id).await
    }

    pub async fn series_issues(&self, id: u64, page: Option<u32>) -> Result<Page<IssueSummary>> {
        self.nested("series", id, "issue_list", page).await
    }

    pub async fn teams(&self, filter: &ResourceFilter) -> Result<Page<ListRef>> {
        self.get("team/", filter).await
    }

    pub async fn team(&self, id: u64) -> Result<Team> {
        self.detail("team", id).await
    }

    pub async fn team_issues(&self, id: u64, page: Option<u32>) -> Result<Page<IssueSummary>> {
        self.nested("team", id, "issue_list", page).await
    }

    pub async fn universes(&self, filter: &UniverseFilter) -> Result<Page<ListRef>> {
        self.get("universe/", filter).await
    }

    pub async fn universe(&self, id: u64) -> Result<Universe> {
        self.detail("universe", id).await
    }

    pub async fn roles(&self, filter: &NameFilter) -> Result<Page<Ref>> {
        self.get("role/", filter).await
    }

    pub async fn series_types(&self, filter: &NameFilter) -> Result<Page<Ref>> {
        self.get("series_type/", filter).await
    }

    async fn detail<T: DeserializeOwned>(&self, resource: &str, id: u64) -> Result<T> {
        self.get(&format!("{resource}/{id}/"), &()).await
    }

    async fn nested<T: DeserializeOwned>(
        &self,
        resource: &str,
        id: u64,
        list: &str,
        page: Option<u32>,
    ) -> Result<T> {
        self.get(&format!("{resource}/{id}/{list}/"), &[("page", page)])
            .await
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &(impl Serialize + ?Sized),
    ) -> Result<T> {
        let url = format!("{}/api/{path}", self.base_url);
        let mut retries = 0;
        loop {
            self.wait_for_budget().await?;
            let response = self.http.get(&url).query(query).send().await?;
            let status = response.status();
            let throttled = status == StatusCode::TOO_MANY_REQUESTS;
            self.limits.observe(response.headers(), throttled);
            if throttled {
                if retries == MAX_RETRIES {
                    return Err(rate_limited(self.limits.wait().unwrap_or_default()));
                }
                retries += 1;
                continue;
            }
            return match status {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Error::Auth),
                StatusCode::NOT_FOUND => Err(Error::NotFound),
                s if s.is_success() => Ok(serde_json::from_slice(&response.bytes().await?)?),
                _ => Err(Error::Status {
                    status,
                    body: response.text().await?,
                }),
            };
        }
    }

    async fn wait_for_budget(&self) -> Result<()> {
        while let Some(wait) = self.limits.wait() {
            if wait > self.max_wait {
                return Err(rate_limited(wait));
            }
            tokio::time::sleep(wait).await;
        }
        Ok(())
    }
}

fn rate_limited(wait: Duration) -> Error {
    Error::RateLimited {
        retry_at: SystemTime::now() + wait,
    }
}
