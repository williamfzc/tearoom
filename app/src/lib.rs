//! Tearoom desktop Tauri library: thin IPC adapter over `tearoom` workspace & gateway modules.
#[cfg(all(not(debug_assertions), dev))]
compile_error!(
    "release tearoom-app cannot disable `custom-protocol` (do not pass --no-default-features for release builds); without it, the binary embeds no frontend assets and loads devUrl (white screen)"
);

pub mod agent_discovery;
pub mod bot_commands;
pub mod dashboard;
pub mod hosts;
pub mod lifecycle;
pub mod project_commands;
pub mod queue_commands;
mod remote;
pub mod runtime_commands;
pub mod scoped_files;
pub mod task_commands;
pub mod terminal;
mod tray;
pub mod wake_commands;
pub mod worker_commands;

pub use desktop::handler;

mod desktop {
    use super::{
        agent_discovery, bot_commands, dashboard, hosts, lifecycle, project_commands,
        queue_commands, remote, runtime_commands, scoped_files, task_commands, terminal, tray,
        wake_commands, worker_commands,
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
            project_commands::project_compact,
            project_commands::project_send,
            project_commands::project_detail,
            project_commands::project_records,
            project_commands::reset_knock,
            queue_commands::queue_enqueue,
            queue_commands::queue_update,
            queue_commands::queue_cancel,
            queue_commands::queue_send_now,
            queue_commands::queue_resume,
            runtime_commands::runtime_status,
            runtime_commands::runtime_cleanup_orphan,
            runtime_commands::runtime_cleanup_finished,
            runtime_commands::service_restart,
            runtime_commands::hc_restart,
            remote::remote_status,
            remote::remote_start,
            remote::remote_cancel,
            remote::remote_revoke,
            remote::remote_stop,
            hosts::host_list,
            hosts::host_pair,
            hosts::host_check,
            hosts::host_remove,
            hosts::host_rpc,
            hosts::host_attach_panel,
            hosts::host_terminal_write,
            hosts::host_terminal_resize,
            hosts::host_detach_panel,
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
            scoped_files::link_preview,
            terminal::panel_info,
            terminal::attach_panel,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::detach_panel,
        ]
    }

    pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
        let headless =
            std::env::var_os("TEAROOM_HEADLESS").is_some_and(|v| !v.is_empty() && v != "0");
        app.manage(Arc::new(super::terminal::TerminalState::new()));
        app.manage(Arc::new(hosts::client::HostRuntime::new()));
        app.manage(Arc::new(hosts::terminal::RemoteTerminalState::new()));
        let remote_state = remote::RemoteState::default();
        app.manage(remote_state.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(error) = remote_state.restore() {
                eprintln!("tearoom remote restore skipped: {error}");
            }
        });
        app.manage(Arc::new(lifecycle::QuitCoordinator::new(headless)));
        if headless {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        } else {
            tray::setup(app)?;
        }
        Ok(())
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .setup(desktop::setup)
        .on_window_event(lifecycle::handle_window_event)
        .invoke_handler(desktop::handler())
        .build(tauri::generate_context!())
        .expect("tearoom app failed to build");
    app.run(|app_handle, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } => {
            lifecycle::handle_exit_requested(app_handle, &api);
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            lifecycle::show_main_window(app_handle);
        }
        _ => {}
    });
}

#[cfg(all(test, feature = "custom-protocol"))]
mod bundle_tests {
    use tauri::utils::assets::AssetKey;

    #[test]
    fn custom_protocol_embeds_index_html_and_all_referenced_assets() {
        const {
            assert!(
                !cfg!(dev),
                "custom-protocol build must not be in dev mode (would load devUrl and white-screen)"
            );
        }
        let ctx: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let assets = ctx.assets();
        let index = assets
            .get(&AssetKey::from("index.html"))
            .expect("embedded bundle must include index.html");
        let html = std::str::from_utf8(index.as_ref()).expect("index.html must be UTF-8");
        assert!(
            html.contains("<div id=\"root\"></div>"),
            "index.html must contain the renderer root mount"
        );
        let mut refs = Vec::new();
        for attr in ["src=\"./", "href=\"./"] {
            let mut rest = html;
            while let Some(pos) = rest.find(attr) {
                rest = &rest[pos + attr.len()..];
                if let Some(end) = rest.find('"') {
                    refs.push(&rest[..end]);
                    rest = &rest[end + 1..];
                }
            }
        }
        assert!(
            refs.iter().any(|path| path.ends_with(".js")),
            "index.html must reference at least one built JS entry"
        );
        assert!(
            refs.iter().any(|path| path.ends_with(".css")),
            "index.html must reference at least one built CSS bundle"
        );
        for rel in refs {
            let asset = assets
                .get(&AssetKey::from(rel))
                .unwrap_or_else(|| panic!("embedded bundle is missing asset `{rel}`"));
            assert!(
                !asset.as_ref().is_empty(),
                "embedded asset `{rel}` must not be empty"
            );
        }
    }
}
