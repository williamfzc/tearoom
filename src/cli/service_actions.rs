//! Request actions for the single-workspace collaboration service.
use super::super::hc_recovery::HcHealth;
use super::super::shutdown::{hc_runtime_for, stop};
use crate::cli::service::{
    canonical_hc_socket, identity, write_state, DesiredState, Request, ServiceState, WorkspaceEntry,
};
use crate::collab::inbox::InboxPump;
use crate::collab::runtime::Runtime;
use crate::collab::workspace_label;
use crate::store::Store;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;

pub(super) fn handle(
    request: Request,
    state: &mut ServiceState,
    hc_health: &mut HcHealth,
) -> Result<Value> {
    match request.action.as_str() {
        "register" => {
            if state.stopping {
                bail!("service is stopping after incomplete cleanup; retry 'tearoom service stop' first");
            }
            let root = fs::canonicalize(request.root.context("workspace root missing")?)?;
            let requested = request.identity.context("workspace identity missing")?;
            let requested_socket = request.hc_socket.context("hc socket identity missing")?;
            let current_socket = canonical_hc_socket(crate::hc::HcClient::from_env()?.socket())?;
            if requested_socket != current_socket {
                bail!(
                    "the running Tearoom service uses hc socket {}; this command uses {}; stop the service before switching hc sessions",
                    current_socket.display(),
                    requested_socket.display()
                );
            }
            let store = Store::open(&root)?;
            if identity(store.root())? != requested {
                bail!("workspace identity changed; activation refused");
            }
            if let Some(existing) = state.workspace.clone() {
                if crate::cli::service::workspace_stale(&existing) {
                    super::super::append_log(
                        "INFO",
                        &format!(
                            "clearing stale workspace {} before registering {}",
                            existing.root.display(),
                            root.display()
                        ),
                    );
                    let errors = stop(state)?;
                    if !errors.is_empty() {
                        bail!(
                            "previous workspace {} is gone or replaced and cleanup failed: {}",
                            existing.root.display(),
                            errors.join("; ")
                        );
                    }
                } else {
                    if existing.root != root {
                        bail!(
                            "running service is pinned to {}; run 'tearoom service stop' before switching TEAROOM_HOME",
                            existing.root.display()
                        );
                    }
                    if existing.identity != requested {
                        bail!("workspace identity changed; stop the service and verify before reactivating");
                    }
                }
            }
            if request.reset_recovery && hc_health.is_tripped() {
                hc_health.reset_to_recovering(std::time::Instant::now());
            }
            let preserved_error = if !request.reset_recovery && hc_health.is_tripped() {
                state
                    .workspace
                    .as_ref()
                    .map(|w| w.error.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let root_display = root.display().to_string();
            state.desired_state = DesiredState::Running;
            state.pid = Some(std::process::id());
            state.workspace = Some(WorkspaceEntry {
                owner_label: workspace_label(&root)?,
                root,
                identity: requested,
                error: preserved_error,
            });
            write_state(state)?;
            super::super::append_log("INFO", &format!("registered workspace {root_display}"));
            Ok(json!({"registered": true}))
        }
        "restart" => {
            if state.stopping {
                bail!("service is stopping; retry after cleanup completes");
            }
            let root = fs::canonicalize(request.root.context("workspace root missing")?)?;
            let ws = state
                .workspace
                .as_ref()
                .filter(|w| w.root == root)
                .context("workspace is not registered")?;
            if !matches!(identity(&root), Ok(found) if found == ws.identity) {
                bail!("workspace identity mismatch; restart refused");
            }
            let store = Store::open(&root)?;
            let runtime = hc_runtime_for(ws)?;
            let bot = request.bot.as_deref().context("bot id missing")?;
            let inbox = InboxPump::default();
            let (scope, panel) = if let Some(task) = request.task.as_deref() {
                (
                    task,
                    inbox.restart_task(&store, &runtime, task, bot, request.confirm)?,
                )
            } else {
                let project = request.project.as_deref().context("project id missing")?;
                (
                    project,
                    inbox.restart(&store, &runtime, project, bot, request.confirm)?,
                )
            };
            let status = runtime.status(&panel)?;
            super::super::append_log(
                "INFO",
                &format!(
                    "restarted {scope}/{bot} panel={panel} status={}",
                    status.as_str()
                ),
            );
            Ok(json!({"panel": panel, "status": status.as_str()}))
        }
        "status" => Ok(json!({
            "running": true,
            "stopping": state.stopping,
            "desired_state": state.desired_state,
            "pid": std::process::id(),
            "hc_recovery": hc_health.status_json(),
            "workspace": state.workspace,
        })),
        "stop" => {
            // The service always exits on stop; an unfinished cleanup is retried
            // by the next `service stop`, from the CLI if no service is left.
            super::super::append_log("INFO", "stop requested");
            state.desired_state = DesiredState::Stopped;
            state.pid = None;
            let errors = stop(state)?;
            if !errors.is_empty() {
                super::super::append_log(
                    "ERROR",
                    &format!("stop cleanup errors: {}", errors.join("; ")),
                );
            }
            let stopped = errors.is_empty();
            Ok(json!({
                "stopping": !stopped,
                "stopped": stopped,
                "exited": true,
                "cleanup_errors": errors,
            }))
        }
        other => bail!("unknown service request {other:?}"),
    }
}
