//! Non-blocking cache of live Bot and Worker panel states.
//! Snapshot reads never wait on `hc`; refreshes run in the background every 3s.
use serde_json::json;
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::io::ErrorKind;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tearoom::collab::terminal_report;
use tearoom::hc::{HcClient, HcError};

struct BlockedCache {
    panels: BTreeMap<String, String>,
    activities: BTreeMap<String, String>,
    error: Option<String>,
    refreshed_at: Option<Instant>,
    refreshing: bool,
}

fn cache_lock() -> &'static Mutex<BlockedCache> {
    static CACHE: OnceLock<Mutex<BlockedCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(BlockedCache {
            panels: BTreeMap::new(),
            activities: BTreeMap::new(),
            error: None,
            refreshed_at: None,
            refreshing: false,
        })
    })
}

/// Live panel states as of the last refresh, including blocked and error.
pub fn panel_states() -> BTreeMap<String, String> {
    refresh_if_stale().0
}

/// Live OSC 7501 activity strings as of the last refresh.
pub fn panel_activities() -> BTreeMap<String, String> {
    refresh_if_stale().1
}

/// Cached non-connect error from the last background `hc` status probe, if any.
pub fn panel_error() -> Option<String> {
    refresh_if_stale().2
}

/// Stable hash over live panel states, activities, and probe error for change detection.
pub fn panel_fingerprint() -> u64 {
    let (panels, activities, error) = refresh_if_stale();
    let mut hasher = DefaultHasher::new();
    panels.hash(&mut hasher);
    activities.hash(&mut hasher);
    error.hash(&mut hasher);
    hasher.finish()
}

type PanelSnapshot = (
    BTreeMap<String, String>,
    BTreeMap<String, String>,
    Option<String>,
);

fn refresh_if_stale() -> PanelSnapshot {
    let cache = cache_lock();
    let (snapshot, activities, error, should_spawn) = {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        let stale = guard
            .refreshed_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        let spawn = stale && !guard.refreshing;
        if spawn {
            guard.refreshing = true;
        }
        (
            guard.panels.clone(),
            guard.activities.clone(),
            guard.error.clone(),
            spawn,
        )
    };
    if should_spawn {
        std::thread::spawn(move || {
            struct ResetGuard(&'static Mutex<BlockedCache>);
            impl Drop for ResetGuard {
                fn drop(&mut self) {
                    self.0.lock().unwrap_or_else(|e| e.into_inner()).refreshing = false;
                }
            }
            let _reset = ResetGuard(cache);
            let (fresh, acts, error) = fetch_panel_states();
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            guard.panels = fresh;
            guard.activities = acts;
            guard.error = error;
            guard.refreshed_at = Some(Instant::now());
            guard.refreshing = false;
        });
    }
    (snapshot, activities, error)
}

fn fetch_panel_states() -> PanelSnapshot {
    let client = match HcClient::from_env() {
        Ok(client) => client,
        Err(error) => {
            return (
                BTreeMap::new(),
                BTreeMap::new(),
                Some(format!("hc configuration error: {error}")),
            )
        }
    };
    let listed = match client.call_existing(
        "terminal.list",
        json!({"all": false}),
        Duration::from_millis(800),
    ) {
        Ok(listed) => listed,
        Err(HcError::Connect(error))
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            ) =>
        {
            return (BTreeMap::new(), BTreeMap::new(), None)
        }
        Err(error) => {
            return (
                BTreeMap::new(),
                BTreeMap::new(),
                Some(format!("hc status unavailable: {error}")),
            )
        }
    };
    let mut panels = BTreeMap::new();
    let mut activities = BTreeMap::new();
    for term in listed["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["state"] == "live")
    {
        let Some(name) = term["name"].as_str() else {
            continue;
        };
        let report = terminal_report(term);
        panels.insert(
            name.to_owned(),
            report.state.unwrap_or("unknown").to_owned(),
        );
        if let Some(act) = report.msg.filter(|s| !s.trim().is_empty()) {
            activities.insert(name.to_owned(), act.to_owned());
        }
    }
    (panels, activities, None)
}
