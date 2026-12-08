//! Tearoom desktop Tauri library: single-workspace IPC over the Format-6 Store and CLI.
#[cfg(not(target_os = "ios"))]
pub mod agent_discovery;
#[cfg(not(target_os = "ios"))]
mod agent_models;
#[cfg(not(target_os = "ios"))]
pub mod blocked_panels;
#[cfg(not(target_os = "ios"))]
pub mod bot_commands;
#[cfg(not(target_os = "ios"))]
pub mod cli_runner;
#[cfg(not(target_os = "ios"))]
pub mod dashboard;
#[cfg(not(target_os = "ios"))]
pub mod project_commands;
#[cfg(not(target_os = "ios"))]
pub mod runtime_commands;
#[cfg(not(target_os = "ios"))]
pub mod scoped_files;
#[cfg(not(target_os = "ios"))]
pub mod task_commands;
#[cfg(not(target_os = "ios"))]
pub mod terminal;
#[cfg(not(target_os = "ios"))]
pub mod worker_commands;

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
        agent_discovery, bot_commands, dashboard, project_commands, runtime_commands, scoped_files,
        task_commands, terminal, worker_commands,
    };
    use std::sync::Arc;
    use tauri::Manager;

    pub fn handler<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + 'static {
        tauri::generate_handler![
            dashboard::workspace_snapshot,
            agent_discovery::available_agents,
            agent_discovery::agent_probe,
            agent_discovery::hc_template_save,
            bot_commands::bot_create,
            bot_commands::bot_update,
            bot_commands::bot_delete,
            bot_commands::bot_files_list,
            bot_commands::bot_file_read,
            bot_commands::bot_file_write,
            project_commands::project_create,
            project_commands::project_update,
            project_commands::project_delete,
            project_commands::project_restart,
            project_commands::project_new_session,
            project_commands::project_send,
            project_commands::project_detail,
            project_commands::project_records,
            project_commands::reset_knock,
            runtime_commands::runtime_status,
            runtime_commands::service_restart,
            runtime_commands::hc_restart,
            project_commands::wake_pause,
            project_commands::wake_resume,
            project_commands::wake_trigger,
            project_commands::wake_cancel,
            task_commands::task_create,
            task_commands::task_update,
            task_commands::task_status,
            task_commands::task_note,
            task_commands::task_delete,
            task_commands::task_detail,
            task_commands::task_records,
            worker_commands::worker_spawn,
            worker_commands::worker_policy_update,
            worker_commands::worker_stop,
            worker_commands::worker_list,
            scoped_files::project_files_open,
            scoped_files::task_files_open,
            scoped_files::project_attachment_upload,
            scoped_files::task_attachment_upload,
            scoped_files::project_file_preview,
            scoped_files::task_file_preview,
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
