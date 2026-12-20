//! HTTP client and workspace_id continuity guard for paired remote Tearoom servers.
//! Refuses RPC writes if the remote server's workspace_id changes or pairing is revoked.
use super::store::{
    default_host_label, get_host, parse_invite_url, remove_host, req_str, upsert_host, HostHealth,
    HostSummary, StoredHost,
};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "client_health.rs"]
mod health;

const RPC_TIMEOUT: Duration = Duration::from_secs(30);
const CHECK_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Continuity {
    Verified { origin: String },
    Mismatch { observed: String },
}

#[derive(Default)]
struct Connection {
    generation: Arc<()>,
    continuity: Option<Continuity>,
}

pub struct HostRuntime {
    client: Client,
    connections: Mutex<HashMap<String, Connection>>,
}

impl Default for HostRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl HostRuntime {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(RPC_TIMEOUT)
            .build()
            .expect("build reqwest client");
        Self {
            client,
            connections: Mutex::new(HashMap::new()),
        }
    }

    pub fn http(&self) -> &Client {
        &self.client
    }

    pub async fn pair(
        &self,
        root: &Path,
        invite_url: &str,
        label: Option<&str>,
    ) -> Result<HostSummary> {
        let (origin, token) = parse_invite_url(invite_url)?;
        let label_clean = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| default_host_label(&origin));
        let url = format!("{origin}/api/pair");
        let resp = self
            .client
            .post(&url)
            .timeout(CHECK_TIMEOUT)
            .header("Origin", &origin)
            .json(&json!({ "token": token, "label": label_clean, "mode": "token" }))
            .send()
            .await
            .with_context(|| format!("Could not reach {origin}"))?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            let msg = body["error"].as_str().unwrap_or("Pairing failed.");
            bail!("{msg}");
        }
        let device_id = req_str(
            &body,
            "deviceId",
            "Remote server did not return a deviceId.",
        )?;
        let bearer = req_str(
            &body,
            "token",
            "Remote server did not return a device token.",
        )?;
        let workspace_id = req_str(
            &body,
            "workspaceId",
            "Remote server did not report a workspaceId; upgrade tearoom server.",
        )?;

        let entry = StoredHost {
            workspace_id: workspace_id.clone(),
            label: label_clean,
            origin: origin.clone(),
            device_id,
            token: bearer,
            paired_at: Utc::now().to_rfc3339(),
        };
        let mut connections = self.lock_connections();
        let summary = upsert_host(root, entry)?;
        // A new pairing invalidates all responses from the previous connection.
        connections.insert(
            workspace_id,
            Connection {
                generation: Arc::new(()),
                continuity: Some(Continuity::Verified { origin }),
            },
        );
        Ok(summary)
    }

    fn load_host(&self, root: &Path, workspace_id: &str) -> Result<(StoredHost, Arc<()>)> {
        let mut connections = self.lock_connections();
        let host = get_host(root, workspace_id)?
            .with_context(|| format!("Unknown remote server `{workspace_id}`."))?;
        let connection = connections.entry(workspace_id.to_owned()).or_default();
        Ok((host, Arc::clone(&connection.generation)))
    }

    pub async fn check(&self, root: &Path, workspace_id: &str) -> Result<HostHealth> {
        let (host, generation) = self.load_host(root, workspace_id)?;
        self.verify_host(&host, &generation).await
    }

    pub async fn ensure_verified(
        &self,
        root: &Path,
        workspace_id: &str,
    ) -> Result<(StoredHost, Arc<()>)> {
        let (host, generation) = self.load_host(root, workspace_id)?;
        let cached = self.with_continuity(workspace_id, &generation, |state| state.clone())?;
        match cached {
            Some(Continuity::Verified { origin }) if origin == host.origin => Ok((host, generation)),
            Some(Continuity::Mismatch { observed }) => bail!(
                "Blocked: {} now serves workspace `{observed}` instead of `{workspace_id}`. Remove and pair again explicitly.",
                host.origin
            ),
            _ => {
                let health = self.verify_host(&host, &generation).await?;
                if health.status == "online" {
                    return Ok((host, generation));
                }
                let err = health.error.unwrap_or_else(|| format!("Remote server is {}.", health.status));
                bail!("{err}");
            }
        }
    }

    pub(crate) fn check_status(
        &self,
        workspace_id: &str,
        generation: &Arc<()>,
        origin: &str,
        status: reqwest::StatusCode,
        body: &Value,
        fallback: &str,
    ) -> Result<()> {
        match status.as_u16() {
            409 => {
                let obs = body["workspaceId"].as_str().unwrap_or("").to_owned();
                self.with_continuity(workspace_id, generation, |state| {
                    *state = Some(Continuity::Mismatch {
                        observed: obs.clone(),
                    });
                })?;
                bail!("Blocked: {origin} now serves workspace `{obs}` instead of `{workspace_id}`. Remove and pair again explicitly.");
            }
            401 => {
                self.clear_continuity(workspace_id, generation)?;
                let detail = body["error"]
                    .as_str()
                    .unwrap_or("Remote pairing was revoked or expired.");
                bail!("Remote pairing revoked (401): {detail}");
            }
            _ if !status.is_success() => {
                bail!("{}", body["error"].as_str().unwrap_or(fallback));
            }
            _ => Ok(()),
        }
    }

    pub async fn rpc(
        &self,
        root: &Path,
        workspace_id: &str,
        command: &str,
        args: Value,
    ) -> Result<Value> {
        if command.is_empty()
            || !command
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            bail!("Invalid remote RPC command `{command}`.");
        }
        let (host, generation) = self.ensure_verified(root, workspace_id).await?;
        let url = format!("{}/api/rpc/{command}", host.origin);
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&host.token)
            .header("X-Tearoom-Workspace-Id", workspace_id)
            .json(&args)
            .send()
            .await
            .map_err(|err| {
                let _ = self.clear_continuity(workspace_id, &generation);
                anyhow::anyhow!("Cannot reach {}: {err}", host.origin)
            })?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        let fallback = format!("Remote server returned HTTP {}", status.as_u16());
        self.check_status(
            workspace_id,
            &generation,
            &host.origin,
            status,
            &body,
            &fallback,
        )?;
        Ok(body)
    }

    pub async fn remove(&self, root: &Path, workspace_id: &str) -> Result<()> {
        let removed = {
            let mut connections = self.lock_connections();
            let removed = remove_host(root, workspace_id)?;
            connections.remove(workspace_id);
            removed
        };
        if let Some(host) = removed {
            let url = format!("{}/api/logout", host.origin);
            let _ = self
                .client
                .post(&url)
                .timeout(Duration::from_secs(3))
                .bearer_auth(&host.token)
                .send()
                .await;
        }
        Ok(())
    }

    fn lock_connections(&self) -> std::sync::MutexGuard<'_, HashMap<String, Connection>> {
        self.connections.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with_continuity<T>(
        &self,
        workspace_id: &str,
        generation: &Arc<()>,
        update: impl FnOnce(&mut Option<Continuity>) -> T,
    ) -> Result<T> {
        let mut connections = self.lock_connections();
        let connection = connections
            .get_mut(workspace_id)
            .filter(|connection| Arc::ptr_eq(&connection.generation, generation))
            .context("Remote pairing changed while the request was in flight.")?;
        Ok(update(&mut connection.continuity))
    }

    pub(crate) fn clear_continuity(&self, workspace_id: &str, generation: &Arc<()>) -> Result<()> {
        self.with_continuity(workspace_id, generation, |state| {
            if !matches!(state, Some(Continuity::Mismatch { .. })) {
                *state = None;
            }
        })
    }
}
