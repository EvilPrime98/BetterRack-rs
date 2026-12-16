//! Per-comic progress/rating/read flag, loaded once at startup.
//! Writes update locally at once and debounce the PATCH 400 ms per uid. `flush_pending` must run
//! before views that read server-side progress (Reading) and on exit.

use std::collections::HashMap;
use std::time::Duration;

use futures_util::future::{FutureExt as _, Shared, join_all};
use gpui::{AppContext as _, Context, Task};

use crate::api::ApiClient;
use crate::model::ComicCache;
use crate::runtime;

const DEBOUNCE: Duration = Duration::from_millis(400);

fn apply_read(c: &mut ComicCache, read: bool) {
    c.read = read;
    c.read_per = if read { 100.0 } else { 0.0 };
    if !read {
        c.current_page = 0;
    }
}

#[derive(Default)]
pub struct ComicCacheStore {
    pub client: Option<ApiClient>,
    pub cache: HashMap<String, ComicCache>,
    pub ready: bool,
    /// uid → the timer task that will send it. Replacing a task drops (cancels) the old timer.
    pending: HashMap<String, Task<()>>,
    /// uid → the last PATCH sent for it. Each waits for the one before, so an older save can't
    /// land last.
    sending: HashMap<String, Shared<Task<()>>>,
}

impl ComicCacheStore {
    /// Initial load (`comicCache.init`). Failures leave an empty, ready cache.
    pub fn init(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let loaded = match client {
                Some(c) => runtime::run(async move { c.comic_data().await }).await.ok(),
                None => None,
            };
            this.update(cx, |s, cx| {
                if let Some(map) = loaded {
                    s.cache = map;
                }
                s.ready = true;
                cx.notify();
            })
            .ok();
        })
    }

    pub fn get(&self, uid: &str) -> Option<&ComicCache> {
        self.cache.get(uid)
    }

    /// 0..=100; `read == true` forces 100.
    pub fn read_per(&self, uid: &str) -> f32 {
        match self.cache.get(uid) {
            Some(c) if c.read => 100.0,
            Some(c) => c.read_per,
            None => 0.0,
        }
    }

    /// `setCacheById`: merge locally, then debounce the PATCH (the full merged object is sent).
    pub fn update(
        &mut self,
        uid: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ComicCache),
    ) {
        let entry = self.cache.entry(uid.to_string()).or_default();
        change(entry);
        cx.notify();
        self.schedule_patch(uid, cx);
    }

    fn schedule_patch(&mut self, uid: &str, cx: &mut Context<Self>) {
        let uid = uid.to_string();
        let key = uid.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |s, cx| {
                s.pending.remove(&uid);
                s.send(uid, cx);
            })
            .ok();
        });
        self.pending.insert(key, task);
    }

    /// PATCH the current entry. The request lives in `sending`, so restarting the debounce timer
    /// doesn't cancel it.
    fn send(&mut self, uid: String, cx: &mut Context<Self>) {
        let Some((client, data)) = self.client.clone().zip(self.cache.get(&uid).cloned()) else {
            return;
        };
        let previous = self.sending.get(&uid).cloned();
        let id = uid.clone();
        let task = cx.background_spawn(async move {
            if let Some(previous) = previous {
                previous.await;
            }
            let target = id.clone();
            if let Err(e) =
                runtime::run(async move { client.patch_comic_data(&target, &data).await }).await
            {
                tracing::warn!("saving progress for {id} failed: {e}");
            }
        });
        self.sending.insert(uid, task.shared());
    }

    pub fn set_rating(&mut self, uid: &str, rating: f32, cx: &mut Context<Self>) {
        self.update(uid, cx, |c| c.rating = rating);
    }

    /// Mark read/unread (`mark-as-read-button`): read pins progress to 100, unread resets it.
    pub fn set_read(&mut self, uid: &str, read: bool, cx: &mut Context<Self>) {
        self.update(uid, cx, |c| apply_read(c, read));
    }

    pub fn set_read_many(&mut self, uids: &[String], read: bool, cx: &mut Context<Self>) {
        let mut changed = false;
        for uid in uids {
            if self.cache.get(uid).is_some_and(|c| c.read == read) {
                continue;
            }
            apply_read(self.cache.entry(uid.clone()).or_default(), read);
            self.schedule_patch(uid, cx);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Send everything still waiting on a debounce timer. The returned task completes when every
    /// PATCH, including those already on their way, has been answered.
    pub fn flush_pending(&mut self, cx: &mut Context<Self>) -> Task<()> {
        for uid in std::mem::take(&mut self.pending).into_keys() {
            self.send(uid, cx);
        }
        cx.background_spawn(join_all(self.sending.values().cloned()).map(drop))
    }
}
