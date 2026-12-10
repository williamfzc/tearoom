//! Tearoom desktop Tauri library: thin IPC adapter over `tearoom-server`.
pub mod agent_discovery;
pub mod bot_commands;
pub mod dashboard;
pub mod project_commands;
mod remote;
pub mod runtime_commands;
pub mod scoped_files;
pub mod task_commands;
pub mod terminal;
pub mod wake_commands;
pub mod worker_commands;

pub use desktop::handler;

mod desktop {
    use super::{
        agent_discovery, bot_commands, dashboard, project_commands, remote, runtime_commands,
        scoped_files, task_commands, terminal, wake_commands, worker_commands,
    };
    use std::sync::Arc;
    use tauri::Manager;

    pub fn handler<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + 'static {
        tauri::generate_handler![
            dashboard::workspace_snapshot,
            dashboard::theme_update,
            agent_discovery::available_agents,
            agent_discovery::agent_probe,
            agent_discovery::hc_template_save,
            bot_commands::bot_create,
            bot_commands::bot_update,
            bot_commands::bot_delete,
            bot_commands::bot_thread_create,
            bot_commands::bot_thread_close,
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
            remote::remote_status,
            remote::remote_start,
            remote::remote_cancel,
            remote::remote_stop,
            wake_commands::wake_create,
            wake_commands::wake_show,
            wake_commands::wake_pause,
            wake_commands::wake_resume,
            wake_commands::wake_trigger,
            wake_commands::wake_cancel,
            task_commands::task_create,
            task_commands::task_update,
            task_commands::task_status,
            task_commands::task_note,
            task_commands::task_delete,
            task_commands::task_bot_restart,
            task_commands::task_bot_new_session,
            task_commands::task_detail,
            task_commands::task_records,
            worker_commands::worker_spawn,
            worker_commands::worker_policy_update,
            worker_commands::worker_stop,
            worker_commands::worker_list,
            scoped_files::project_files_open,
            scoped_files::task_files_open,
            scoped_files::task_workspace_open,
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
        app.manage(remote::RemoteState::default());
        let headless =
            std::env::var_os("TEAROOM_HEADLESS").is_some_and(|v| !v.is_empty() && v != "0");
        if headless {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        }
        Ok(())
    }
}

pub fn run() {
    tauri::Builder::default()
        .setup(desktop::setup)
        .invoke_handler(desktop::handler())
        .run(tauri::generate_context!())
        .expect("tearoom app failed to run");
}
