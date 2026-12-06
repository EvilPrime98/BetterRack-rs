use crate::error::ApiError;
use crate::state::{AppState, blocking};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use br_core::matching::{self, Hints};
use br_core::metron::{KEY_REJECTED, LookupError, MetronLookup, NO_KEY};
use br_core::settings::{IdentifySource, Preferences};
use br_metron::{Client, Error, Issue, IssueFilter, IssueSummary, NameFilter};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tokio::runtime::Runtime;

const MAX_PAGES: u32 = 3;
const MANUAL_WAIT: Duration = Duration::from_secs(5);

pub struct Metron {
    prefs: Arc<Preferences>,
    base_url: Option<String>,
    client: Mutex<Option<(String, Client)>>,
    runtime: OnceLock<Runtime>,
}

impl Drop for Metron {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

fn lookup_error(e: Error) -> LookupError {
    match e {
        Error::Auth => LookupError::Auth(KEY_REJECTED),
        Error::RateLimited { retry_at } => LookupError::RateLimited(
            retry_at
                .duration_since(SystemTime::now())
                .unwrap_or_default(),
        ),
        other => LookupError::Failed(other.to_string()),
    }
}

impl Metron {
    pub fn new(prefs: Arc<Preferences>, base_url: Option<String>) -> Self {
        Self {
            prefs,
            base_url,
            client: Mutex::new(None),
            runtime: OnceLock::new(),
        }
    }

    fn client_for(&self, key: &str) -> Result<Client, LookupError> {
        let client = Client::new(key).map_err(lookup_error)?;
        Ok(match &self.base_url {
            Some(url) => client.with_base_url(url),
            None => client,
        })
    }

    fn client(&self) -> Result<Client, LookupError> {
        let key = self
            .prefs
            .metron_key()
            .map_err(|e| LookupError::Failed(e.to_string()))?
            .ok_or(LookupError::Auth(NO_KEY))?;
        let mut cached = self.client.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, client)) = cached.as_ref().filter(|(k, _)| *k == key) {
            return Ok(client.clone());
        }
        let client = self.client_for(&key)?;
        *cached = Some((key, client.clone()));
        Ok(client)
    }

    fn run<T>(&self, call: impl Future<Output = br_metron::Result<T>>) -> Result<T, LookupError> {
        self.runtime
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .expect("tokio runtime")
            })
            .block_on(call)
            .map_err(lookup_error)
    }

    pub fn check_key(&self, key: &str) -> Result<(), LookupError> {
        let client = self.client_for(key)?.with_max_wait(MANUAL_WAIT);
        self.run(client.roles(&NameFilter::default()))?;
        Ok(())
    }

    pub fn search(&self, text: &str) -> Result<Vec<Value>, LookupError> {
        let terms = matching::parse_file_name(text);
        let series = matching::search_words(&terms.series);
        if series.is_empty() {
            return Ok(vec![]);
        }
        let filter = IssueFilter {
            series_name: Some(series),
            number: terms.number,
            cover_year: terms.year,
            ..Default::default()
        };
        let client = self.client()?.with_max_wait(MANUAL_WAIT);
        let page = self.run(client.issues(&filter))?;
        Ok(page.results.iter().map(suggestion).collect())
    }

    pub fn comic(&self, id: u64) -> Result<Value, LookupError> {
        let client = self.client()?.with_max_wait(MANUAL_WAIT);
        Ok(to_comic(&self.run(client.issue(id))?))
    }
}

impl MetronLookup for Metron {
    fn identify(&self, hints: &Hints) -> Result<Option<Value>, LookupError> {
        let client = self.client()?;
        let found = self.run(find(&client, hints))?;
        Ok(found.as_ref().map(to_comic))
    }
}

async fn all_pages(
    client: &Client,
    mut filter: IssueFilter,
) -> br_metron::Result<Option<Vec<IssueSummary>>> {
    let mut out = Vec::new();
    for page in 1..=MAX_PAGES {
        filter.page = (page > 1).then_some(page);
        let found = client.issues(&filter).await?;
        out.extend(found.results);
        if !found.has_next {
            return Ok(Some(out));
        }
    }
    Ok(None)
}

fn year_of(date: &str) -> Option<u32> {
    date.get(..4)?.parse().ok()
}

fn fits(hints: &Hints, issue: &IssueSummary) -> bool {
    let years: Vec<u32> = [
        year_of(&issue.cover_date),
        issue.store_date.as_deref().and_then(year_of),
        Some(issue.series.year_began),
    ]
    .into_iter()
    .flatten()
    .collect();
    hints.fits(&issue.series.name, &issue.number, &years)
}

async fn find(client: &Client, hints: &Hints) -> br_metron::Result<Option<Issue>> {
    if let Some(cv_id) = hints.cv_id {
        let filter = IssueFilter {
            cv_id: Some(cv_id),
            ..Default::default()
        };
        if let [only] = client.issues(&filter).await?.results.as_slice() {
            return client.issue(only.id).await.map(Some);
        }
    }
    let series = matching::search_words(&hints.series);
    if series.is_empty() {
        return Ok(None);
    }
    let filter = IssueFilter {
        series_name: Some(series),
        number: hints.number.clone(),
        ..Default::default()
    };
    let first = client.issues(&filter).await?;
    let candidates = if !first.has_next {
        first.results
    } else if let Some(year) = hints.year {
        let by_cover = IssueFilter {
            cover_year: Some(year),
            ..filter.clone()
        };
        let by_series = IssueFilter {
            series_year_began: Some(year),
            ..filter
        };
        let (Some(mut cover), Some(began)) = (
            all_pages(client, by_cover).await?,
            all_pages(client, by_series).await?,
        ) else {
            return Ok(None);
        };
        cover.extend(began);
        cover
    } else {
        match all_pages(client, filter).await? {
            Some(all) => all,
            None => return Ok(None),
        }
    };
    let mut ids: Vec<u64> = candidates
        .iter()
        .filter(|c| fits(hints, c))
        .map(|c| c.id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    match ids[..] {
        [id] => client.issue(id).await.map(Some),
        _ => Ok(None),
    }
}

fn title(series: &str, volume: u32, number: &str) -> String {
    format!("{series} Vol {volume} {number}")
        .trim_end()
        .to_string()
}

fn release_date(date: &str) -> Value {
    let mut parts = date.split('-');
    let mut next = || parts.next().unwrap_or_default().to_string();
    let (year, month, day) = (next(), next(), next());
    json!({ "releaseDay": day, "releaseMonth": month, "releaseYear": year })
}

fn suggestion(issue: &IssueSummary) -> Value {
    json!({
        "title": title(&issue.series.name, issue.series.volume, &issue.number),
        "volume": issue.series.volume.to_string(),
        "issue": issue.number,
        "cover": issue.image.clone().unwrap_or_default(),
        "pageId": issue.id,
        "releaseDate": release_date(issue.store_date.as_deref().unwrap_or(&issue.cover_date)),
        "credits": { "writers": [], "artists": [] },
        "sourceWiki": "",
    })
}

fn to_comic(issue: &Issue) -> Value {
    let credited = |roles: &[&str]| -> Vec<&str> {
        issue
            .credits
            .iter()
            .filter(|c| {
                c.role
                    .iter()
                    .any(|r| roles.iter().any(|name| r.name.eq_ignore_ascii_case(name)))
            })
            .map(|c| c.creator.as_str())
            .collect()
    };
    let other: Vec<Value> = issue
        .characters
        .iter()
        .chain(&issue.teams)
        .map(|r| json!({ "name": r.name, "pageTitle": r.name }))
        .collect();
    let attribution: Vec<Value> = issue
        .attribution
        .iter()
        .map(|a| json!({ "source": a.source, "url": a.url }))
        .collect();
    json!({
        "title": title(&issue.series.name, issue.series.volume, &issue.number),
        "volume": issue.series.volume.to_string(),
        "issue": issue.number,
        "cover": issue.image.clone().unwrap_or_default(),
        "pageId": issue.id,
        "credits": {
            "writers": credited(&["Writer", "Script", "Story", "Plot"]),
            "artists": credited(&["Artist", "Penciller"]),
            "inkers": credited(&["Inker"]),
            "colorists": credited(&["Colorist"]),
            "letterers": credited(&["Letterer"]),
            "editors": credited(&["Editor"]),
            "executiveEditors": credited(&["Executive Editor"]),
        },
        "releaseDate": release_date(issue.store_date.as_deref().unwrap_or(&issue.cover_date)),
        "synopsis": issue.desc,
        "rating": issue.average_rating.map(|r| r.to_string()).unwrap_or_default(),
        "event": "",
        "storyTitles": issue.name,
        "appearing": {
            "featuredCharacters": [],
            "supportingCharacters": [],
            "antagonists": [],
            "otherCharacters": other,
            "locations": [],
            "items": [],
            "concepts": [],
        },
        "coverVariants": [],
        "notes": [],
        "trivia": [],
        "sourceWiki": "",
        "attribution": attribution,
        "resourceUrl": issue.resource_url,
    })
}

pub(crate) fn manual_error(s: &AppState, e: LookupError) -> ApiError {
    let (status, message) = match e {
        LookupError::Auth(reason) => {
            if reason == KEY_REJECTED {
                s.library.pause_metron(reason);
            }
            (
                StatusCode::CONFLICT,
                format!("{reason} Check your API key in Settings."),
            )
        }
        LookupError::RateLimited(wait) => (
            StatusCode::TOO_MANY_REQUESTS,
            format!(
                "Metron rate limit reached. Try again in {} seconds.",
                wait.as_secs().max(1)
            ),
        ),
        LookupError::Failed(message) => (StatusCode::BAD_GATEWAY, message),
    };
    ApiError::Json(status, message)
}

fn status_of(s: &AppState) -> br_core::Result<Value> {
    let chosen = s.prefs.get_app_settings()?.identify_source == IdentifySource::Metron;
    let paused = if chosen {
        s.library.metron_paused()?
    } else {
        None
    };
    Ok(json!({ "keySet": s.prefs.metron_key()?.is_some(), "paused": paused }))
}

pub async fn status(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(blocking(move || status_of(&s)).await?))
}

pub async fn set_key(State(s): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let key = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| Some(v.get("key")?.as_str()?.trim().to_string()))
        .filter(|k| !k.is_empty())
        .ok_or_else(|| ApiError::unprocessable("key is required"))?;
    let (state, candidate) = (s.clone(), key.clone());
    let checked = blocking(move || Ok(state.metron.check_key(&candidate))).await?;
    if let Err(e) = checked {
        return Err(match e {
            LookupError::Auth(_) => ApiError::bad_request(KEY_REJECTED),
            other => manual_error(&s, other),
        });
    }
    Ok(Json(
        blocking(move || {
            s.prefs.set_metron_key(Some(&key))?;
            s.library.resume_metron();
            status_of(&s)
        })
        .await?,
    ))
}

pub async fn remove_key(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(
        blocking(move || {
            s.prefs.set_metron_key(None)?;
            status_of(&s)
        })
        .await?,
    ))
}

pub async fn comics(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let title = q
        .get("title")
        .filter(|t| !t.is_empty())
        .cloned()
        .ok_or_else(|| ApiError::bad_request("A comic title is required."))?;
    let state = s.clone();
    blocking(move || Ok(state.metron.search(&title)))
        .await?
        .map(Json)
        .map_err(|e| manual_error(&s, e))
}
