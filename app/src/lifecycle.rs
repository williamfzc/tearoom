//! Desktop window-close vs. true-quit lifecycle state machine and clean background shutdown.
//! Owns active-worker quit confirmation, service/terminal teardown, and shared-`hc` protection.

use crate::remote::RemoteState;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, ExitRequestApi, Manager, Runtime, Window, WindowEvent};
use tearoom::collab::runtime::{is_tearoom_terminal, should_stop_hc};
use tearoom::hc::HcClient;
use tearoom::store::Store;

const IDLE: u8 = 0;
const CONFIRMING: u8 = 1;
const CLEANING: u8 = 2;
const EXITING: u8 = 3;

const HC_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitDecision {
    StartQuit,
    AlreadyInProgress,
    AllowExit,
}

/// Guards the desktop quit lifecycle so cleanup runs once and never loops.
pub struct QuitCoordinator {
    state: AtomicU8,
    headless: bool,
}

impl QuitCoordinator {
    pub fn new(headless: bool) -> Self {
        Self {
            state: AtomicU8::new(IDLE),
            headless,
        }
    }

    pub fn should_hide_on_close(&self) -> bool {
        self.should_hide_on_close_for_platform(cfg!(target_os = "macos"))
    }

    pub fn should_hide_on_close_for_platform(&self, is_macos: bool) -> bool {
        is_macos && self.state.load(Ordering::SeqCst) == IDLE
    }

    pub fn on_exit_requested(&self) -> ExitDecision {
        match self.state.compare_exchange(
            IDLE,
            CONFIRMING,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) => ExitDecision::StartQuit,
            Err(EXITING) => ExitDecision::AllowExit,
            Err(_) => ExitDecision::AlreadyInProgress,
        }
    }

    pub fn begin_explicit_quit(&self) -> bool {
        self.state
            .compare_exchange(IDLE, CONFIRMING, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn cancel_quit(&self) {
        self.state.store(IDLE, Ordering::SeqCst);
    }

    pub fn mark_cleaning(&self) {
        self.state.store(CLEANING, Ordering::SeqCst);
    }

    pub fn mark_ready_to_exit(&self) {
        self.state.store(EXITING, Ordering::SeqCst);
    }

    pub fn is_headless(&self) -> bool {
        self.headless
    }
}

/// Returns the confirmation message when active Workers require confirmation
/// before quitting, or `None` when quitting can proceed immediately.
pub fn quit_confirmation_message(active_workers: usize) -> Option<String> {
    match active_workers {
        0 => None,
        1 => Some(
            "1 active Worker is currently running. Quitting will stop Tearoom's background service and active Worker."
                .to_owned(),
        ),
        n => Some(format!(
            "{n} active Workers are currently running. Quitting will stop Tearoom's background service and all active Workers."
        )),
    }
}

/// Counts active Workers (`pending`, `launching`, `running`) in the given workspace.
pub fn active_worker_count_in(root: &Path) -> usize {
    let Ok(store) = Store::open(root) else {
        return 0;
    };
    store
        .list_workers(None)
        .map(|workers| workers.into_iter().filter(|w| w.state.active()).count())
        .unwrap_or(0)
}

fn active_worker_count() -> usize {
    Store::workspace_root()
        .map(|root| active_worker_count_in(&root))
        .unwrap_or(0)
}

pub(crate) fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub(crate) fn handle_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        let quit = window.app_handle().state::<Arc<QuitCoordinator>>();
        if quit.should_hide_on_close() {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

pub(crate) fn handle_exit_requested<R: Runtime>(app: &AppHandle<R>, api: &ExitRequestApi) {
    let quit = Arc::clone(app.state::<Arc<QuitCoordinator>>().inner());
    match quit.on_exit_requested() {
        ExitDecision::StartQuit => {
            api.prevent_exit();
            spawn_quit_sequence(app.clone(), quit);
        }
        ExitDecision::AlreadyInProgress => {
            api.prevent_exit();
        }
        ExitDecision::AllowExit => {}
    }
}

pub(crate) fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    let quit = Arc::clone(app.state::<Arc<QuitCoordinator>>().inner());
    if quit.begin_explicit_quit() {
        spawn_quit_sequence(app.clone(), quit);
    }
}

fn spawn_quit_sequence<R: Runtime>(app: AppHandle<R>, quit: Arc<QuitCoordinator>) {
    std::thread::spawn(move || {
        if !quit.is_headless() {
            let active = active_worker_count();
            if let Some(message) = quit_confirmation_message(active) {
                if !confirm_stop_workers(&message) {
                    quit.cancel_quit();
                    return;
                }
            }
        }
        quit.mark_cleaning();
        if let Some(remote) = app.try_state::<RemoteState>() {
            remote.stop();
        }
        shutdown_background_services();
        quit.mark_ready_to_exit();
        app.exit(0);
    });
}

#[cfg(target_os = "macos")]
fn confirm_stop_workers(message: &str) -> bool {
    let script = r#"on run argv
tell me to activate
display alert "Quit Tearoom?" message (item 1 of argv) as warning buttons {"Cancel", "Stop Workers & Quit"} default button "Cancel" cancel button "Cancel"
end run"#;
    std::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .arg("--")
        .arg(message)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
fn confirm_stop_workers(_message: &str) -> bool {
    true
}

fn shutdown_background_services() {
    let _ = tearoom_server::workspace::cli_runner::run_checked(&["service", "stop"]);
    let workspace_label = Store::workspace_root()
        .ok()
        .and_then(|root| tearoom::collab::workspace_label(&root).ok());
    if let Ok(client) = HcClient::from_env() {
        cleanup_hc_after_service_stop(&client, workspace_label.as_deref());
    }
}

/// Removes lingering/finished Tearoom terminals from an already-running `hc`
/// and stops `hc` itself only when zero non-Tearoom live terminals remain.
/// Never autostarts `hc`.
pub fn cleanup_hc_after_service_stop(client: &HcClient, workspace_label: Option<&str>) {
    let Some(mut live) = list_hc_terminals(client, false) else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut killed = false;
    while live
        .iter()
        .any(|term| is_tearoom_terminal(term, workspace_label))
    {
        if !killed && Instant::now() + Duration::from_millis(500) >= deadline {
            killed = true;
            for term in live
                .iter()
                .filter(|term| is_tearoom_terminal(term, workspace_label))
            {
                if let Some(addr) = term["address"].as_str() {
                    let _ = client.call_existing(
                        "terminal.kill",
                        json!({"terminal": addr}),
                        HC_TIMEOUT,
                    );
                }
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        let Some(next) = list_hc_terminals(client, false) else {
            return;
        };
        live = next;
    }

    if let Some(all_terms) = list_hc_terminals(client, true) {
        for term in all_terms
            .iter()
            .filter(|t| t["state"] == "finished" && is_tearoom_terminal(t, workspace_label))
        {
            if let Some(addr) = term["address"].as_str() {
                let _ = client.call_existing("terminal.rm", json!({"terminal": addr}), HC_TIMEOUT);
            }
        }
    }

    let Some(remaining_live) = list_hc_terminals(client, false) else {
        return;
    };
    if should_stop_hc(&remaining_live, workspace_label) {
        let _ = client.call_existing("server.stop", json!({}), HC_TIMEOUT);
    }
}

fn list_hc_terminals(client: &HcClient, all: bool) -> Option<Vec<Value>> {
    let value = client
        .call_existing("terminal.list", json!({"all": all}), HC_TIMEOUT)
        .ok()?;
    serde_json::from_value(value["terminals"].clone()).ok()
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
