use crate::library::Library;
use crate::matching::Hints;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const NO_KEY: &str = "No Metron API key is set.";
pub const KEY_REJECTED: &str = "Metron rejected the API key.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupError {
    RateLimited(Duration),
    Auth(&'static str),
    Failed(String),
}

pub trait MetronLookup: Send + Sync {
    fn identify(&self, hints: &Hints) -> std::result::Result<Option<Value>, LookupError>;
}

pub struct NoMetron;

impl MetronLookup for NoMetron {
    fn identify(&self, _hints: &Hints) -> std::result::Result<Option<Value>, LookupError> {
        Err(LookupError::Auth(NO_KEY))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    Queued,
    Paused,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<String>,
    queued: HashSet<String>,
    failed: HashSet<String>,
    paused: Option<&'static str>,
    blocked_until: Option<Instant>,
    closed: bool,
}

impl State {
    fn waiting_on(&self) -> Pending {
        if self.paused.is_some() {
            Pending::Paused
        } else {
            Pending::Queued
        }
    }
}

#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(state: &mut State, uid: &str, front: bool) {
        if state.queued.insert(uid.to_string()) {
            if front {
                state.waiting.push_front(uid.to_string());
            } else {
                state.waiting.push_back(uid.to_string());
            }
        } else if front && let Some(i) = state.waiting.iter().position(|u| u == uid) {
            state.waiting.remove(i);
            state.waiting.push_front(uid.to_string());
        }
    }

    pub fn request(&self, uid: &str) -> Option<Pending> {
        let mut s = self.lock();
        if s.failed.remove(uid) {
            return None;
        }
        Self::push(&mut s, uid, false);
        self.changed.notify_all();
        Some(s.waiting_on())
    }

    pub fn push_front(&self, uid: &str) {
        let mut s = self.lock();
        s.failed.remove(uid);
        Self::push(&mut s, uid, true);
        self.changed.notify_all();
    }

    pub fn push_all(&self, uids: &[String]) {
        let mut s = self.lock();
        for uid in uids {
            s.failed.remove(uid);
            Self::push(&mut s, uid, false);
        }
        self.changed.notify_all();
    }

    pub fn pending(&self, uid: &str) -> Option<Pending> {
        let s = self.lock();
        s.queued.contains(uid).then(|| s.waiting_on())
    }

    pub fn paused(&self) -> Option<&'static str> {
        self.lock().paused
    }

    pub fn pause(&self, reason: &'static str) {
        self.lock().paused = Some(reason);
        self.changed.notify_all();
    }

    pub fn resume(&self) {
        let mut s = self.lock();
        s.paused = None;
        s.blocked_until = None;
        self.changed.notify_all();
    }

    pub fn clear(&self) {
        let mut s = self.lock();
        s.waiting.clear();
        s.queued.clear();
        s.failed.clear();
        self.changed.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    pub fn wait_for(
        &self,
        uids: &[String],
        mut on_left: impl FnMut(usize),
    ) -> std::result::Result<(), &'static str> {
        let mut reported = None;
        loop {
            let (left, paused) = {
                let s = self.lock();
                let left = uids.iter().filter(|u| s.queued.contains(*u)).count();
                (left, s.paused)
            };
            if reported != Some(left) {
                reported = Some(left);
                on_left(left);
            }
            if left == 0 {
                return Ok(());
            }
            if let Some(reason) = paused {
                return Err(reason);
            }
            let s = self.lock();
            let _ = self.changed.wait_timeout(s, Duration::from_secs(1));
        }
    }

    fn next(&self) -> Option<String> {
        let mut s = self.lock();
        loop {
            if s.closed {
                return None;
            }
            let now = Instant::now();
            let blocked = s.blocked_until.and_then(|t| t.checked_duration_since(now));
            if s.paused.is_none()
                && blocked.is_none()
                && let Some(uid) = s.waiting.pop_front()
            {
                return Some(uid);
            }
            s = match blocked {
                Some(wait) => self
                    .changed
                    .wait_timeout(s, wait)
                    .map(|(s, _)| s)
                    .unwrap_or_else(|e| e.into_inner().0),
                None => self.changed.wait(s).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    fn finish(&self, uid: &str, result: std::result::Result<(), LookupError>) {
        let mut s = self.lock();
        if !s.queued.contains(uid) {
            return;
        }
        match result {
            Ok(()) => {
                s.queued.remove(uid);
            }
            Err(LookupError::Failed(e)) => {
                tracing::error!(uid, err = %e, "Metron lookup failed");
                s.queued.remove(uid);
                s.failed.insert(uid.to_string());
            }
            Err(LookupError::Auth(reason)) => {
                tracing::warn!(reason, "Metron identification paused");
                s.paused = Some(reason);
                s.waiting.push_front(uid.to_string());
            }
            Err(LookupError::RateLimited(wait)) => {
                tracing::info!(
                    seconds = wait.as_secs(),
                    "waiting for the Metron rate limit"
                );
                s.blocked_until = Some(Instant::now() + wait.max(Duration::from_secs(1)));
                s.waiting.push_front(uid.to_string());
            }
        }
        self.changed.notify_all();
    }
}

pub fn spawn_worker(library: &Arc<Library>) {
    let queue = library.metron_queue();
    let library = Arc::downgrade(library);
    std::thread::spawn(move || {
        while let Some(uid) = queue.next() {
            let Some(library) = library.upgrade() else {
                break;
            };
            let result = library.metron_lookup(&uid);
            queue.finish(&uid, result);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limits_and_auth_keep_the_file_queued() {
        let q = Queue::default();
        q.push_all(&["a".into(), "b".into()]);
        let uid = q.next().unwrap();
        q.finish(&uid, Err(LookupError::RateLimited(Duration::ZERO)));
        assert_eq!(q.next().as_deref(), Some("a"));
        q.finish("a", Err(LookupError::Auth(KEY_REJECTED)));
        assert_eq!(q.pending("a"), Some(Pending::Paused));
        assert_eq!(q.wait_for(&["a".into()], |_| {}), Err(KEY_REJECTED));
        q.resume();
        assert_eq!(q.next().as_deref(), Some("a"));
        q.finish("a", Err(LookupError::Failed("offline".into())));
        assert_eq!(q.request("a"), None);
        assert_eq!(q.request("a"), Some(Pending::Queued));
    }
}
