//! Reclaims terminals owned by this workspace using their exact hc addresses.

use super::{HcRuntime, Runtime};
use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::BTreeSet;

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
