//! Non-blocking cache of live Bot and Worker panel states.
//!
//! Snapshot reads must never wait on `hc`, so the first call returns the last
//! known set and refreshes on a background thread at most every 3 seconds.
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tearoom::collab::terminal_report;
use tearoom::hc::HcClient;

struct BlockedCache {
    panels: BTreeMap<String, String>,
    refreshed_at: Option<Instant>,
    refreshing: bool,
}

/// Live panel states as of the last refresh, including blocked and error.
pub(crate) fn panel_states() -> BTreeMap<String, String> {
    static CACHE: OnceLock<Mutex<BlockedCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(BlockedCache {
            panels: BTreeMap::new(),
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
            let fresh = fetch_panel_states();
            let mut guard = cache.lock().unwrap();
            guard.panels = fresh;
            guard.refreshed_at = Some(Instant::now());
            guard.refreshing = false;
        });
    }
    snapshot
}

fn fetch_panel_states() -> BTreeMap<String, String> {
    let Ok(client) = HcClient::from_env() else {
        return BTreeMap::new();
    };
    let Ok(listed) = client.call_existing(
        "terminal.list",
        json!({"all": false}),
        Duration::from_millis(800),
    ) else {
        return BTreeMap::new();
    };
    listed["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["state"] == "live")
        .filter_map(|t| {
            let name = t["name"].as_str()?;
            Some((
                name.to_owned(),
                terminal_report(t).state.unwrap_or("unknown").to_owned(),
            ))
        })
        .collect()
}
