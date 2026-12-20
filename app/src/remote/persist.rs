//! Durable desktop Remote access preferences (`<workspace_root>/.remote-access.json`).
//! Device tokens and single-use invites live alongside in `.serve-pairings.sqlite`.
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tearoom::gateway::pairing_store::PairingStore;

const CONFIG_FILE: &str = ".remote-access.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum RemoteMode {
    Lan,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RemoteConfig {
    pub enabled: bool,
    pub mode: RemoteMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

pub(super) fn config_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(CONFIG_FILE)
}

pub(super) fn open_store(workspace_root: &Path) -> Result<Arc<PairingStore>, String> {
    PairingStore::open(workspace_root)
        .map(Arc::new)
        .map_err(|error| format!("Cannot open remote pairing store. {error}"))
}

pub(super) fn load_config(workspace_root: &Path) -> Option<RemoteConfig> {
    let raw = fs::read_to_string(config_path(workspace_root)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(super) fn save_config(workspace_root: &Path, config: &RemoteConfig) -> Result<(), String> {
    fs::create_dir_all(workspace_root).map_err(|error| error.to_string())?;
    let path = config_path(workspace_root);
    let tmp = workspace_root.join(format!("{CONFIG_FILE}.tmp"));
    let data = serde_json::to_vec_pretty(config).map_err(|error| error.to_string())?;
    fs::write(&tmp, data).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path).map_err(|error| error.to_string())
}

pub(super) fn clear_config(workspace_root: &Path) -> Result<(), String> {
    match fs::remove_file(config_path(workspace_root)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn bind(address: SocketAddrV4) -> Result<TcpListener, String> {
    TcpListener::bind(address).map_err(|error| format!("Cannot start phone pairing. {error}"))
}

pub(super) fn bind_preferred(
    ip: Ipv4Addr,
    preferred_port: Option<u16>,
) -> Result<(TcpListener, SocketAddrV4), String> {
    if let Some(port) = preferred_port.filter(|&p| p > 0) {
        if let Ok(listener) = TcpListener::bind(SocketAddrV4::new(ip, port)) {
            if let Ok(SocketAddr::V4(address)) = listener.local_addr() {
                return Ok((listener, address));
            }
        }
    }
    let listener = bind(SocketAddrV4::new(ip, 0))?;
    let Ok(SocketAddr::V4(address)) = listener.local_addr() else {
        return Err("Could not resolve the local pairing address.".into());
    };
    Ok((listener, address))
}

pub(super) fn lan_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let SocketAddr::V4(address) = socket.local_addr().ok()? else {
        return None;
    };
    let ip = *address.ip();
    (ip.is_private() || ip.is_link_local()).then_some(ip)
}
