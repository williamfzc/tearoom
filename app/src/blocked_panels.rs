//! Non-blocking cache of live Bot panels reporting `blocked` or `error`.
//!
//! Snapshot reads must never wait on `hc`, so the first call returns the last
//! known set and refreshes on a background thread at most every 3 seconds.
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tearoom::collab::terminal_report;
use tearoom::hc::HcClient;

struct BlockedCache {
    panels: BTreeSet<String>,
    refreshed_at: Option<Instant>,
    refreshing: bool,
}

/// Panel names whose agent is paused for a person, as of the last refresh.
pub(crate) fn blocked_panels_nonblocking() -> BTreeSet<String> {
    static CACHE: OnceLock<Mutex<BlockedCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(BlockedCache {
            panels: BTreeSet::new(),
            refreshed_at: None,
            refreshing: false,
        })
    });
    let (snapshot, should_spawn) = {
        let mut guard = cache.lock().unwrap();
        let stale = guard
            .refreshed_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        let spawn = stale && !guard.refreshing;
        if spawn {
            guard.refreshing = true;
        }
        (guard.panels.clone(), spawn)
    };
    if should_spawn {
        std::thread::spawn(move || {
            let fresh = fetch_blocked_panels();
            let mut guard = cache.lock().unwrap();
            guard.panels = fresh;
            guard.refreshed_at = Some(Instant::now());
            guard.refreshing = false;
        });
    }
    snapshot
}

fn fetch_blocked_panels() -> BTreeSet<String> {
    let Ok(client) = HcClient::from_env() else {
        return BTreeSet::new();
    };
    let Ok(listed) = client.call_existing(
        "terminal.list",
        json!({"all": false}),
        Duration::from_millis(800),
    ) else {
        return BTreeSet::new();
    };
    listed["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["state"] == "live")
        .filter(|t| matches!(terminal_report(t).state, Some("blocked" | "error")))
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect()
}
