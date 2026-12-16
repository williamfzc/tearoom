//! Durable client-side registry of paired remote Tearoom servers (`remote-hosts.json`).
//! Keeps bearer tokens in local filesystem storage (0600) outside the WebView.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use url::Url;

const HOSTS_FILE: &str = "remote-hosts.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredHost {
    pub workspace_id: String,
    pub label: String,
    pub origin: String,
    pub device_id: String,
    pub token: String,
    pub paired_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSummary {
    pub workspace_id: String,
    pub label: String,
    pub origin: String,
    pub device_id: String,
    pub paired_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostHealth {
    pub workspace_id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_workspace_id: Option<String>,
}

impl HostHealth {
    pub fn new(
        workspace_id: &str,
        status: &str,
        error: Option<String>,
        observed_workspace_id: Option<String>,
    ) -> Self {
        Self {
            workspace_id: workspace_id.to_owned(),
            status: status.to_owned(),
            error,
            observed_workspace_id,
        }
    }
}

impl From<&StoredHost> for HostSummary {
    fn from(host: &StoredHost) -> Self {
        Self {
            workspace_id: host.workspace_id.clone(),
            label: host.label.clone(),
            origin: host.origin.clone(),
            device_id: host.device_id.clone(),
            paired_at: host.paired_at.clone(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct HostsFile {
    #[serde(default)]
    hosts: Vec<StoredHost>,
}

pub fn hosts_path(root: &Path) -> PathBuf {
    root.join(HOSTS_FILE)
}

pub fn list_hosts(root: &Path) -> Result<Vec<StoredHost>> {
    let path = hosts_path(root);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let parsed: HostsFile =
        serde_json::from_str(&raw).with_context(|| format!("parse {}", path.display()))?;
    Ok(parsed.hosts)
}

pub fn get_host(root: &Path, workspace_id: &str) -> Result<Option<StoredHost>> {
    Ok(list_hosts(root)?
        .into_iter()
        .find(|h| h.workspace_id == workspace_id))
}

pub fn upsert_host(root: &Path, entry: StoredHost) -> Result<HostSummary> {
    let mut hosts = list_hosts(root)?;
    if let Some(existing) = hosts
        .iter_mut()
        .find(|h| h.workspace_id == entry.workspace_id)
    {
        *existing = entry.clone();
    } else {
        hosts.push(entry.clone());
    }
    write_hosts(root, &hosts)?;
    Ok(HostSummary::from(&entry))
}

pub fn remove_host(root: &Path, workspace_id: &str) -> Result<Option<StoredHost>> {
    let mut hosts = list_hosts(root)?;
    let Some(pos) = hosts.iter().position(|h| h.workspace_id == workspace_id) else {
        return Ok(None);
    };
    let removed = hosts.remove(pos);
    write_hosts(root, &hosts)?;
    Ok(Some(removed))
}

fn write_hosts(root: &Path, hosts: &[StoredHost]) -> Result<()> {
    fs::create_dir_all(root).with_context(|| format!("create {}", root.display()))?;
    let mut tmp = NamedTempFile::new_in(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o600))?;
    }
    let payload = serde_json::to_vec_pretty(&HostsFile {
        hosts: hosts.to_vec(),
    })?;
    tmp.write_all(&payload)?;
    tmp.as_file().sync_all()?;
    tmp.persist(hosts_path(root))
        .map_err(|e| anyhow::anyhow!("persist remote hosts: {}", e.error))?;
    Ok(())
}

/// Parse an invite URL (`http(s)://host[:port]/#invite=<token>`) produced by `tearoom server pair`.
pub fn parse_invite_url(raw: &str) -> Result<(String, String)> {
    let url =
        Url::parse(raw.trim()).context("Enter the full invite URL from `tearoom server pair`.")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("Invite URL must start with http:// or https://.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("Invite URL must not include embedded credentials.");
    }
    let fragment = url
        .fragment()
        .context("Invite URL is missing the `#invite=...` token fragment.")?;
    let token = fragment
        .split('&')
        .find_map(|part| part.strip_prefix("invite="))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .context("Invite URL is missing the `#invite=...` token.")?;
    Ok((url.origin().ascii_serialization(), token.to_owned()))
}

pub fn default_host_label(origin: &str) -> String {
    Url::parse(origin)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| origin.to_owned())
}

pub fn req_str(body: &serde_json::Value, key: &str, msg: &str) -> Result<String> {
    body[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .with_context(|| msg.to_owned())
}
