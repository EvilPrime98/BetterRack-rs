use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use br_core::cbz;
use gpui::BackgroundExecutor;
use serde::Deserialize;

use crate::platform::webview::WebView;

const SCRIPT: &str = include_str!("extract_issue.js");
const POLL: Duration = Duration::from_millis(300);
const STALL: Duration = Duration::from_secs(30);
const RETRIES: u32 = 3;
const MAX_PAGES: usize = 2000;
const MAX_NAME_CHARS: usize = 150;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Pending,
    Loaded,
    Failed,
}

#[derive(Deserialize)]
struct Page {
    src: String,
    state: State,
}

#[derive(Deserialize)]
pub struct Snapshot {
    key: String,
    heading: Option<String>,
    title: String,
    url: String,
    pages: Vec<Page>,
}

impl Snapshot {
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    fn heading(&self) -> &str {
        self.heading.as_deref().unwrap_or(&self.title)
    }

    pub fn info(&self) -> cbz::Issue {
        cbz::Issue {
            web: Some(self.url.clone()),
            ..cbz::parse_heading(self.heading())
        }
    }

    pub fn file_name(&self) -> String {
        let title = self.info().title;
        let name: String = title
            .as_deref()
            .unwrap_or_else(|| self.heading())
            .chars()
            .take(MAX_NAME_CHARS)
            .collect();
        let name = br_core::download::sanitize_filename(&name);
        let name = if name.is_empty() { "comic" } else { &name };
        format!("{name}.cbz")
    }
}

async fn read(
    view: &WebView,
    key: Option<&str>,
    retry: &[usize],
) -> Result<Option<Snapshot>, String> {
    let request = serde_json::json!({ "key": key, "retry": retry });
    let script = format!("(() => {{\n{SCRIPT}\nreturn extractIssue({request});\n}})()");
    let json = view.run_script(&script).await?;
    let snapshot: Option<Snapshot> =
        serde_json::from_str(&json).map_err(|e| format!("the page could not be read: {e}"))?;
    if snapshot.as_ref().is_some_and(|s| s.pages.len() > MAX_PAGES) {
        return Err("the page lists too many images.".into());
    }
    Ok(snapshot)
}

pub async fn locate(view: &WebView) -> Result<Option<Snapshot>, String> {
    Ok(read(view, None, &[]).await?.filter(|s| !s.pages.is_empty()))
}

async fn copy(view: &WebView, url: &str) -> Result<Vec<u8>, String> {
    let content = view.loaded_resource(url).await?;
    let data = STANDARD.decode(content).map_err(|e| e.to_string())?;
    match cbz::page_extension(&data) {
        Some(_) => Ok(data),
        None => Err("it is not a supported image".into()),
    }
}

pub async fn pages(
    view: &WebView,
    issue: &Snapshot,
    executor: BackgroundExecutor,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<Vec<u8>>, String> {
    let gone = || "the issue is no longer on the page.".to_string();
    let mut pages: Vec<Option<Vec<u8>>> = Vec::new();
    let mut tries: Vec<u32> = Vec::new();
    let mut retry = Vec::new();
    let mut progressed = Instant::now();
    loop {
        let snapshot = read(view, Some(&issue.key), &retry)
            .await?
            .ok_or_else(gone)?;
        let total = snapshot.pages.len();
        if total < pages.len().max(issue.page_count()) {
            return Err(gone());
        }
        pages.resize_with(total, || None);
        tries.resize(total, 0);
        retry.clear();
        let stalled = progressed.elapsed() >= STALL;
        for (i, page) in snapshot.pages.iter().enumerate() {
            if pages[i].is_some() || tries[i] > RETRIES {
                continue;
            }
            let failed = match page.state {
                State::Loaded => match copy(view, &page.src).await {
                    Ok(data) => {
                        pages[i] = Some(data);
                        progressed = Instant::now();
                        progress(pages.iter().flatten().count(), total);
                        false
                    }
                    Err(why) => {
                        tracing::warn!("could not copy page {}: {why}", i + 1);
                        true
                    }
                },
                State::Failed => true,
                State::Pending => stalled,
            };
            if failed {
                tries[i] += 1;
                if tries[i] <= RETRIES {
                    retry.push(i);
                }
            }
        }
        if stalled {
            progressed = Instant::now();
        }
        if pages
            .iter()
            .zip(&tries)
            .all(|(page, &tries)| page.is_some() || tries > RETRIES)
        {
            break;
        }
        executor.timer(POLL).await;
    }

    let missing: Vec<String> = pages
        .iter()
        .enumerate()
        .filter(|(_, page)| page.is_none())
        .map(|(i, _)| (i + 1).to_string())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "could not load page {} of {}.",
            missing.join(", "),
            pages.len()
        ));
    }
    Ok(pages.into_iter().flatten().collect())
}
