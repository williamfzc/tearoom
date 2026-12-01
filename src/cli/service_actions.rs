//! Request actions for the single-workspace collaboration service.
use super::shutdown::{cleanup, hc_runtime_for};
use crate::cli::service::{
    canonical_hc_socket, identity, write_state, Request, ServiceState, WorkspaceEntry,
};
use crate::collab::dispatch::Dispatcher;
use crate::collab::panel_name;
use crate::collab::runtime::{workspace_label, Runtime};
use crate::store::Store;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;

pub(super) fn handle(request: Request, state: &mut ServiceState) -> Result<Value> {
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
            if let Some(existing) = &state.workspace {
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
            state.workspace = Some(WorkspaceEntry {
                owner_label: workspace_label(&root)?,
                root,
                identity: requested,
                error: String::new(),
            });
            write_state(state)?;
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
            if runtime.caller.is_none() {
                bail!("hc did not provide a parent terminal ID; refusing to launch an unmanaged Agent");
            }
            let room = request.room.as_deref().context("room id missing")?;
            let bot = request.bot.as_deref().context("bot id missing")?;
            let dispatcher = Dispatcher { store, runtime };
            dispatcher.restart(room, bot, request.confirm)?;
            let panel = panel_name(&root, room, bot)?;
            let status = dispatcher.runtime.status(&panel)?;
            Ok(json!({"panel": panel, "status": status.as_str()}))
        }
        "status" => Ok(json!({
            "running": true,
            "stopping": state.stopping,
            "workspace": state.workspace,
        })),
        "stop" => {
            state.stopping = true;
            let errors = cleanup(state);
            if let Some(ws) = &mut state.workspace {
                if let Some(err) = errors.first() {
                    ws.error = format!("cleanup failed: {err}");
                } else {
                    ws.error.clear();
                }
            }
            let exited = errors.is_empty();
            if exited {
                state.stopping = false;
                state.workspace = None;
            }
            write_state(state)?;
            Ok(json!({
                "stopping": !exited,
                "stopped": exited,
                "exited": exited,
                "cleanup_errors": errors,
            }))
        }
        other => bail!("unknown service request {other:?}"),
    }
}
