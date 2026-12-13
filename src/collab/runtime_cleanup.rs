//! Reclaims terminals owned by this workspace using their exact hc addresses.

use super::{HcRuntime, Runtime};
use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::BTreeSet;

/// Returns true when an `hc` terminal belongs to this Tearoom instance rather
/// than an external user session (such as Herdr `herdr.space`/`herdr.tab` or
/// an unlabeled `zsh`).
pub fn is_tearoom_terminal(term: &Value, workspace_label: Option<&str>) -> bool {
    is_workspace_or_service_terminal(term, workspace_label)
        || term["labels"]["tearoom.probe"].as_str() == Some("true")
}

/// Returns true only when the terminal carries this workspace's exact label.
pub fn is_workspace_terminal(term: &Value, workspace_label: Option<&str>) -> bool {
    workspace_label.is_some_and(|ws| term["labels"]["tearoom.workspace"].as_str() == Some(ws))
}

/// Returns true for this workspace's terminals and the shared Tearoom service.
pub fn is_workspace_or_service_terminal(term: &Value, workspace_label: Option<&str>) -> bool {
    is_workspace_terminal(term, workspace_label)
        || term["labels"]["tearoom.service"].as_str() == Some("global")
}

/// Returns true only when no external or unscoped live terminals remain in `hc`.
pub fn should_stop_hc(terminals: &[Value], workspace_label: Option<&str>) -> bool {
    !terminals.iter().any(|term| {
        let live = term["state"].as_str().is_none_or(|state| state == "live");
        live && !is_workspace_or_service_terminal(term, workspace_label)
    })
}

#[derive(Default)]
pub struct WorkspaceStop {
    pub stopped: Vec<String>,
    pub failed: Vec<String>,
}

impl HcRuntime {
    pub fn stop_workspace(&self) -> Result<WorkspaceStop> {
        let Some(label) = self.workspace_label.as_deref() else {
            bail!("workspace identity is unavailable; refusing broad terminal cleanup");
        };
        let terminals = self.live_terminals()?;
        let parents: Vec<&Value> = terminals
            .iter()
            .filter(|t| t["labels"]["tearoom.workspace"].as_str() == Some(label))
            .collect();
        self.kill_panels_and_children(&terminals, &parents)
    }

    pub(super) fn kill_panels_and_children(
        &self,
        all_live: &[Value],
        parents: &[&Value],
    ) -> Result<WorkspaceStop> {
        let mut addresses: BTreeSet<_> = parents
            .iter()
            .filter_map(|terminal| terminal["address"].as_str())
            .collect();
        loop {
            let children: Vec<_> = all_live
                .iter()
                .filter_map(|terminal| {
                    addresses
                        .contains(terminal["parent"].as_str()?)
                        .then(|| terminal["address"].as_str())
                        .flatten()
                })
                .collect();
            let before = addresses.len();
            addresses.extend(children);
            if addresses.len() == before {
                break;
            }
        }
        let mut result = WorkspaceStop::default();
        for address in addresses {
            match self.stop(address) {
                Ok(()) => result.stopped.push(address.to_owned()),
                Err(error) => result.failed.push(format!("{address}: {error}")),
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_tearoom_vs_external_terminals() {
        let ws = Some("ws-main");
        assert!(is_tearoom_terminal(
            &json!({"name": "tearoom-service", "labels": {"tearoom.service": "global"}}),
            ws
        ));
        assert!(is_tearoom_terminal(
            &json!({"name": "probe", "labels": {"tearoom.probe": "true"}}),
            ws
        ));
        assert!(is_tearoom_terminal(
            &json!({"name": "tr-bot", "labels": {"tearoom.workspace": "ws-main", "tearoom.bot": "b1"}}),
            ws
        ));
        assert!(is_tearoom_terminal(
            &json!({"name": "tr-w-1", "labels": {"tearoom.workspace": "ws-main", "tearoom.worker": "w-1"}}),
            ws
        ));
        // Unlabeled or other-workspace or Herdr terminals are NOT ours.
        assert!(!is_tearoom_terminal(
            &json!({"name": "tearoom-service"}),
            ws
        ));
        assert!(!is_tearoom_terminal(
            &json!({"name": "zsh", "labels": {"herdr.space": "s1", "herdr.tab": "t1"}}),
            ws
        ));
        assert!(!is_tearoom_terminal(&json!({"name": "zsh"}), ws));
        assert!(!is_tearoom_terminal(
            &json!({"name": "tr-bot", "labels": {"tearoom.workspace": "ws-other"}}),
            ws
        ));
        assert!(!is_tearoom_terminal(
            &json!({"name": "tr-bot", "labels": {"tearoom.workspace": "ws-main"}}),
            None
        ));
        assert!(is_workspace_terminal(
            &json!({"labels": {"tearoom.workspace": "ws-main"}}),
            ws
        ));
        assert!(!is_workspace_terminal(
            &json!({"labels": {"tearoom.workspace": "ws-other"}}),
            ws
        ));
        assert!(!is_workspace_terminal(
            &json!({"labels": {"tearoom.workspace": "ws-main"}}),
            None
        ));
        assert!(!is_workspace_or_service_terminal(
            &json!({"labels": {"tearoom.probe": "true"}}),
            ws
        ));
    }

    #[test]
    fn should_stop_hc_only_when_no_non_tearoom_live_terminals_remain() {
        let ws = Some("ws-main");
        assert!(should_stop_hc(&[], ws));
        assert!(should_stop_hc(&[], None));
        assert!(should_stop_hc(
            &[
                json!({"address": "t1", "name": "tearoom-service", "state": "live", "labels": {"tearoom.service": "global"}})
            ],
            ws
        ));
        assert!(should_stop_hc(
            &[
                json!({"address": "t2", "name": "zsh", "state": "finished", "labels": {"herdr.space": "s1"}})
            ],
            ws
        ));
        assert!(!should_stop_hc(
            &[
                json!({"address": "t8", "name": "zsh", "state": "live", "labels": {"herdr.space": "s1", "herdr.tab": "t1"}})
            ],
            ws
        ));
        assert!(!should_stop_hc(
            &[json!({"address": "t9", "name": "zsh", "state": "live"})],
            ws
        ));
        assert!(!should_stop_hc(
            &[
                json!({"address": "t10", "name": "tr-bot", "state": "live", "labels": {"tearoom.workspace": "ws-other"}})
            ],
            ws
        ));
        assert!(!should_stop_hc(
            &[json!({"address": "probe", "state": "live", "labels": {"tearoom.probe": "true"}})],
            ws
        ));
    }
}
