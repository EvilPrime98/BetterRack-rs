use reqwest::header::{HeaderMap, RETRY_AFTER};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FALLBACK_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, Default)]
pub(crate) struct Limits {
    blocked_until: Mutex<Option<Instant>>,
}

impl Limits {
    pub fn wait(&self) -> Option<Duration> {
        let until = (*self.blocked_until.lock().unwrap())?;
        until
            .checked_duration_since(Instant::now())
            .filter(|wait| !wait.is_zero())
    }

    pub fn observe(&self, headers: &HeaderMap, throttled: bool) {
        let exhausted = ["burst", "sustained"]
            .into_iter()
            .filter(|scope| number(headers, &format!("x-ratelimit-{scope}-remaining")) == Some(0))
            .filter_map(|scope| number(headers, &format!("x-ratelimit-{scope}-reset")))
            .map(until_unix)
            .max();
        let wait = if throttled {
            let retry_after = number(headers, RETRY_AFTER.as_str()).map(Duration::from_secs);
            Some(retry_after.or(exhausted).unwrap_or(FALLBACK_WAIT))
        } else {
            exhausted
        };
        let Some(wait) = wait else { return };
        let until = Instant::now() + wait.min(LONGEST_WAIT);
        let mut blocked = self.blocked_until.lock().unwrap();
        *blocked = (*blocked).max(Some(until));
    }
}

fn number(headers: &HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

fn until_unix(timestamp: u64) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(timestamp).saturating_sub(now)
}
