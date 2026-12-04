//! Tearoom desktop Tauri library: single-workspace IPC over Format-5 Store and CLI.
#[cfg(not(target_os = "ios"))]
pub mod agent_discovery;
#[cfg(not(target_os = "ios"))]
pub mod blocked_panels;
#[cfg(not(target_os = "ios"))]
pub mod bot_commands;
#[cfg(not(target_os = "ios"))]
pub mod cli_runner;
#[cfg(not(target_os = "ios"))]
pub mod dashboard;
#[cfg(not(target_os = "ios"))]
pub mod delivery_commands;
#[cfg(not(target_os = "ios"))]
pub mod room_commands;
#[cfg(not(target_os = "ios"))]
pub mod room_preview;
#[cfg(not(target_os = "ios"))]
pub mod terminal;

#[cfg(not(target_os = "ios"))]
pub use desktop::handler;

#[cfg(target_os = "ios")]
#[tauri::mobile_entry_point]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("tearoom app failed to run");
}

#[cfg(not(target_os = "ios"))]
mod desktop {
    use super::{
        agent_discovery, bot_commands, dashboard, delivery_commands, room_commands, room_preview,
        terminal,
    };
    use std::sync::Arc;
    use tauri::Manager;

    pub fn handler<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + 'static {
        tauri::generate_handler![
            dashboard::workspace_snapshot,
            agent_discovery::available_agents,
            bot_commands::bot_create,
            bot_commands::bot_update,
            bot_commands::bot_delete,
            bot_commands::bot_direct_room,
            bot_commands::bot_files_list,
            bot_commands::bot_file_read,
            bot_commands::bot_file_write,
            room_commands::room_create,
            room_commands::room_update,
            room_commands::room_delete,
            room_commands::room_restart,
            room_commands::room_detail,
            room_commands::room_records,
            room_commands::send_message,
            delivery_commands::delivery_resolve,
            room_preview::room_files_open,
            room_preview::room_file_preview,
            terminal::panel_info,
            terminal::attach_panel,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::detach_panel,
        ]
    }

    pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
        app.manage(Arc::new(super::terminal::TerminalState::new()));
        Ok(())
    }
}

#[cfg(not(target_os = "ios"))]
pub fn run() {
    tauri::Builder::default()
        .setup(desktop::setup)
        .invoke_handler(desktop::handler())
        .run(tauri::generate_context!())
        .expect("tearoom app failed to run");
}
