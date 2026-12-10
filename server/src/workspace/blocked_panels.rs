//! Non-blocking cache of live Bot and Worker panel states and activity trails.
//! Snapshot reads never wait on `hc`; a background watcher subscribes to `hc`
//! events for real-time status/title updates and reconciles foreground info.
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::io::ErrorKind;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tearoom::collab::terminal_report;
use tearoom::hc::{HcClient, HcError};

const MAX_TRAIL_ITEMS: usize = 4;

struct BlockedCache {
    panels: BTreeMap<String, String>,
    activities: BTreeMap<String, String>,
    trails: BTreeMap<String, Vec<String>>,
    error: Option<String>,
    refreshed_at: Option<Instant>,
    watcher_started: bool,
}

fn cache_lock() -> &'static Mutex<BlockedCache> {
    static CACHE: OnceLock<Mutex<BlockedCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(BlockedCache {
            panels: BTreeMap::new(),
            activities: BTreeMap::new(),
            trails: BTreeMap::new(),
            error: None,
            refreshed_at: None,
            watcher_started: false,
        })
    })
}

/// Live panel states as of the last refresh, including blocked and error.
pub fn panel_states() -> BTreeMap<String, String> {
    snapshot().0
}

/// Live OSC 7501 / title / foreground activity strings as of the last refresh.
pub fn panel_activities() -> BTreeMap<String, String> {
    snapshot().1
}

/// Recent distinct activity steps for currently working panels (oldest -> newest).
pub fn panel_activity_trails() -> BTreeMap<String, Vec<String>> {
    snapshot().2
}

/// Cached non-connect error from the last background `hc` status probe, if any.
pub fn panel_error() -> Option<String> {
    snapshot().3
}

/// Stable hash over live panel states, activities, trails, and probe error.
pub fn panel_fingerprint() -> u64 {
    let (panels, activities, trails, error) = snapshot();
    let mut hasher = DefaultHasher::new();
    panels.hash(&mut hasher);
    activities.hash(&mut hasher);
    trails.hash(&mut hasher);
    error.hash(&mut hasher);
    hasher.finish()
}

type PanelSnapshot = (
    BTreeMap<String, String>,
    BTreeMap<String, String>,
    BTreeMap<String, Vec<String>>,
    Option<String>,
);

fn snapshot() -> PanelSnapshot {
    let cache = cache_lock();
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if !guard.watcher_started {
        guard.watcher_started = true;
        std::thread::spawn(move || run_watcher(cache));
    }
    (
        guard.panels.clone(),
        guard.activities.clone(),
        guard.trails.clone(),
        guard.error.clone(),
    )
}

fn update_trails(
    trails: &mut BTreeMap<String, Vec<String>>,
    panels: &BTreeMap<String, String>,
    activities: &BTreeMap<String, String>,
) {
    trails.retain(|name, _| panels.get(name).is_some_and(|s| s == "working"));
    for (name, state) in panels {
        if state != "working" {
            continue;
        }
        let Some(activity) = activities.get(name) else {
            continue;
        };
        let entry = trails.entry(name.clone()).or_default();
        if entry.last().is_none_or(|prev| prev != activity) {
            entry.push(activity.clone());
            if entry.len() > MAX_TRAIL_ITEMS {
                let excess = entry.len() - MAX_TRAIL_ITEMS;
                entry.drain(0..excess);
            }
        }
    }
}

fn extract_from_terminals<'a>(
    terminals: impl Iterator<Item = &'a Value>,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut panels = BTreeMap::new();
    let mut activities = BTreeMap::new();
    for term in terminals.filter(|t| t["state"] == "live") {
        let Some(name) = term["name"].as_str() else {
            continue;
        };
        let report = terminal_report(term);
        panels.insert(
            name.to_owned(),
            report.state.unwrap_or("unknown").to_owned(),
        );
        if let Some(activity) = report.activity {
            activities.insert(name.to_owned(), activity);
        }
    }
    (panels, activities)
}

fn publish(
    cache: &'static Mutex<BlockedCache>,
    panels: BTreeMap<String, String>,
    activities: BTreeMap<String, String>,
    error: Option<String>,
) {
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    update_trails(&mut guard.trails, &panels, &activities);
    guard.panels = panels;
    guard.activities = activities;
    guard.error = error;
    guard.refreshed_at = Some(Instant::now());
}

fn index_terminals(list: &Value) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for term in list.as_array().into_iter().flatten() {
        if let Some(addr) = term["address"].as_str() {
            map.insert(addr.to_owned(), term.clone());
        }
    }
    map
}

fn apply_hc_event(by_addr: &mut BTreeMap<String, Value>, msg: &Value) -> bool {
    match msg["method"].as_str() {
        Some("missed") => {
            *by_addr = index_terminals(&msg["params"]["terminals"]);
            true
        }
        Some("event") => {
            let params = &msg["params"];
            let Some(addr) = params["terminal"].as_str() else {
                return false;
            };
            match params["type"].as_str() {
                Some("created" | "restarted") => {
                    if let Some(rec) = params["data"].get("record") {
                        by_addr.insert(addr.to_owned(), rec.clone());
                        return true;
                    }
                    false
                }
                Some("finished" | "removed" | "lost") => by_addr.remove(addr).is_some(),
                Some("status") => {
                    if let Some(term) = by_addr.get_mut(addr) {
                        let data = &params["data"];
                        term["status"] = data["status"].clone();
                        if !data["records"].is_null() {
                            term["records"] = data["records"].clone();
                        }
                        if let Some(reported) = data["reported"].as_bool() {
                            term["reported"] = Value::Bool(reported);
                        }
                        return true;
                    }
                    false
                }
                Some("title") => {
                    if let Some(term) = by_addr.get_mut(addr) {
                        term["title"] = params["data"]["title"].clone();
                        return true;
                    }
                    false
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn fetch_terminal_list(client: &HcClient) -> Result<BTreeMap<String, Value>, Option<String>> {
    match client.call_existing(
        "terminal.list",
        json!({"all": false}),
        Duration::from_millis(800),
    ) {
        Ok(listed) => Ok(index_terminals(&listed["terminals"])),
        Err(HcError::Connect(error))
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            ) =>
        {
            Err(None)
        }
        Err(error) => Err(Some(format!("hc status unavailable: {error}"))),
    }
}

fn run_watcher(cache: &'static Mutex<BlockedCache>) {
    loop {
        let client = match HcClient::from_env() {
            Ok(client) => client,
            Err(error) => {
                publish(
                    cache,
                    BTreeMap::new(),
                    BTreeMap::new(),
                    Some(format!("hc configuration error: {error}")),
                );
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
        };
        #[cfg(unix)]
        if let Ok((initial, mut events)) =
            client.subscribe_events(json!({}), Duration::from_millis(800))
        {
            let mut by_addr = index_terminals(&initial["terminals"]);
            let (panels, activities) = extract_from_terminals(by_addr.values());
            publish(cache, panels, activities, None);
            let mut last_list = Instant::now();
            loop {
                match events.drain() {
                    Ok(batch) => {
                        let mut changed = false;
                        for msg in &batch {
                            if apply_hc_event(&mut by_addr, msg) {
                                changed = true;
                            }
                        }
                        let working = by_addr
                            .values()
                            .any(|t| terminal_report(t).state == Some("working"));
                        let sync_every = if working {
                            Duration::from_millis(1200)
                        } else {
                            Duration::from_secs(4)
                        };
                        if last_list.elapsed() >= sync_every {
                            if let Ok(fresh) = fetch_terminal_list(&client) {
                                by_addr = fresh;
                                changed = true;
                            }
                            last_list = Instant::now();
                        }
                        if changed {
                            let (panels, activities) = extract_from_terminals(by_addr.values());
                            publish(cache, panels, activities, None);
                        }
                    }
                    Err(_) => break,
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        match fetch_terminal_list(&client) {
            Ok(by_addr) => {
                let (panels, activities) = extract_from_terminals(by_addr.values());
                publish(cache, panels, activities, None);
            }
            Err(error) => publish(cache, BTreeMap::new(), BTreeMap::new(), error),
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_trail_deduplicates_bounds_and_clears_on_idle() {
        let mut trails = BTreeMap::new();
        let working = BTreeMap::from([("p1".into(), "working".into())]);
        for step in ["Step 1", "Step 1", "Step 2", "Step 3", "Step 4", "Step 5"] {
            let acts = BTreeMap::from([("p1".into(), step.into())]);
            update_trails(&mut trails, &working, &acts);
        }
        assert_eq!(
            trails.get("p1").unwrap(),
            &vec!["Step 2", "Step 3", "Step 4", "Step 5"]
        );
        let idle = BTreeMap::from([("p1".into(), "idle".into())]);
        update_trails(&mut trails, &idle, &BTreeMap::new());
        assert!(!trails.contains_key("p1"));
    }

    #[test]
    fn hc_status_and_title_events_update_terminal_state() {
        let mut by_addr = index_terminals(&json!([{
            "address": "t1", "name": "tr-bot", "state": "live",
            "status": {"state": "working", "msg": "Reading files"}
        }]));
        let status_ev = json!({
            "method": "event",
            "params": {
                "type": "status", "terminal": "t1",
                "data": {"status": {"state": "working", "msg": "Running tests"}, "reported": true}
            }
        });
        assert!(apply_hc_event(&mut by_addr, &status_ev));
        let (panels, acts) = extract_from_terminals(by_addr.values());
        assert_eq!(panels.get("tr-bot").map(String::as_str), Some("working"));
        assert_eq!(
            acts.get("tr-bot").map(String::as_str),
            Some("Running tests")
        );

        let title_ev = json!({
            "method": "event",
            "params": {"type": "title", "terminal": "t1", "data": {"title": "⠋ Building app"}}
        });
        by_addr.get_mut("t1").unwrap()["status"] = json!({"state": "working"});
        assert!(apply_hc_event(&mut by_addr, &title_ev));
        let (_, acts) = extract_from_terminals(by_addr.values());
        assert_eq!(acts.get("tr-bot").map(String::as_str), Some("Building app"));
    }
}
