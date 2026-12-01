//! Recovery and safe cleanup for Tearoom-owned Agent terminals.
use super::super::{identity, ServiceState, WorkspaceEntry};
use crate::collab::runtime::HcRuntime;
use crate::store::Store;
use anyhow::{bail, Result};
use std::path::Path;
use std::time::Duration;

pub(super) fn mark_uncertain(root: &Path) -> Result<()> {
    let store = Store::open(root)?;
    store.recover_submitting()?;
    for d in store.list_deliveries(None)? {
        if d.state == crate::store::dispatch_db::DeliveryState::Submitted {
            store.update_delivery_state(
                &d.room_id,
                d.seq,
                &d.bot_id,
                crate::store::dispatch_db::DeliveryState::Unknown,
                "service restarted; inspect before resolving",
            )?;
        }
    }
    Ok(())
}

pub(super) fn cleanup(state: &ServiceState) -> Vec<String> {
    let Some(ws) = &state.workspace else {
        return Vec::new();
    };
    let result = (|| -> Result<()> {
        if ws.owner_label.is_empty() {
            bail!("no verified workspace label; refusing broad cleanup");
        }
        let runtime = hc_runtime_for(ws)?;
        let stopped = runtime.stop_workspace()?;
        if let Ok(store) = Store::open(&ws.root) {
            if matches!(identity(&ws.root), Ok(found) if found == ws.identity) {
                store.mark_submitted_unknown_for_panels(
                    &stopped.stopped,
                    "service stopped; inspect the Room before resolving this interrupted delivery",
                )?;
                store.clear_all_active_panels()?;
            }
        }
        if !stopped.failed.is_empty() {
            bail!("{}", stopped.failed.join("; "));
        }
        Ok(())
    })();
    match result {
        Ok(()) => Vec::new(),
        Err(error) => vec![format!("{}: {error:#}", ws.root.display())],
    }
}

pub(super) fn report_cleanup(failures: Vec<String>) -> Result<()> {
    if failures.is_empty() {
        Ok(())
    } else {
        bail!(
            "service stopped with cleanup failures: {}",
            failures.join("; ")
        )
    }
}

pub(super) fn hc_runtime_for(ws: &WorkspaceEntry) -> Result<HcRuntime> {
    if ws.owner_label.is_empty() {
        bail!("registered workspace has no verified owner label");
    }
    Ok(HcRuntime {
        client: crate::hc::HcClient::from_env()?,
        timeout: Duration::from_secs(30),
        workspace_label: Some(ws.owner_label.clone()),
        caller: std::env::var("HC_TERMINAL_ID")
            .ok()
            .filter(|id| !id.is_empty()),
    })
}
