//! Non-blocking cache of live Bot and Worker panel states.
//!
//! Snapshot reads must never wait on `hc`, so the first call returns the last
//! known set and refreshes on a background thread at most every 3 seconds.
use serde_json::json;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tearoom::collab::terminal_report;
use tearoom::hc::{HcClient, HcError};

struct BlockedCache {
    panels: BTreeMap<String, String>,
    error: Option<String>,
    refreshed_at: Option<Instant>,
    refreshing: bool,
}

fn cache_lock() -> &'static Mutex<BlockedCache> {
    static CACHE: OnceLock<Mutex<BlockedCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(BlockedCache {
            panels: BTreeMap::new(),
            error: None,
            refreshed_at: None,
            refreshing: false,
        })
    })
}

/// Live panel states as of the last refresh, including blocked and error.
pub(crate) fn panel_states() -> BTreeMap<String, String> {
    refresh_if_stale().0
}

/// Cached non-connect error from the last background `hc` status probe, if any.
pub(crate) fn panel_error() -> Option<String> {
    refresh_if_stale().1
}

fn refresh_if_stale() -> (BTreeMap<String, String>, Option<String>) {
    let cache = cache_lock();
    let (snapshot, error, should_spawn) = {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        let stale = guard
            .refreshed_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        let spawn = stale && !guard.refreshing;
        if spawn {
            guard.refreshing = true;
        }
        (guard.panels.clone(), guard.error.clone(), spawn)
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
            let (fresh, error) = fetch_panel_states();
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            guard.panels = fresh;
            guard.error = error;
            guard.refreshed_at = Some(Instant::now());
            guard.refreshing = false;
        });
    }
    (snapshot, error)
}

fn fetch_panel_states() -> (BTreeMap<String, String>, Option<String>) {
    let client = match HcClient::from_env() {
        Ok(client) => client,
        Err(error) => {
            return (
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
            return (BTreeMap::new(), None)
        }
        Err(error) => {
            return (
                BTreeMap::new(),
                Some(format!("hc status unavailable: {error}")),
            )
        }
    };
    let panels = listed["terminals"]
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
        .collect();
    (panels, None)
}
