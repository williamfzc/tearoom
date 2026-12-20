//! Desktop-owned opt-in browser endpoint with persistent multi-device pairing.
//! Automatically resumes on app restart until the user clicks Disconnect.
mod http;
mod listener;
mod pairing;
mod persist;

use base64::{engine::general_purpose::STANDARD, Engine};
use pairing::{Pairing, PORT};
use persist::{bind, bind_preferred, lan_address, RemoteConfig, RemoteMode};
use qrcode::{render::svg, QrCode};
use serde::Serialize;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::async_runtime::{self, JoinHandle};
use tearoom::gateway::pairing_store::PairingStore;

#[derive(Clone, Default)]
pub(crate) struct RemoteState(Arc<Mutex<Remote>>);

#[derive(Default)]
struct Remote {
    pairing: Option<Pairing>,
    server: Option<JoinHandle<()>>,
    watcher: Option<tokio::task::JoinHandle<()>>,
    address: Option<SocketAddrV4>,
    workspace_override: Option<PathBuf>,
}

impl Remote {
    fn stop_server(&mut self) {
        self.pairing = None;
        self.address = None;
        if let Some(watcher) = self.watcher.take() {
            watcher.abort();
        }
        if let Some(server) = self.server.take() {
            server.abort();
        }
    }

    fn workspace_root(&self) -> Result<PathBuf, String> {
        match &self.workspace_override {
            Some(path) => Ok(path.clone()),
            None => tearoom::store::Store::workspace_root().map_err(|error| error.to_string()),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    origin: Option<String>,
    connected: bool,
    active: bool,
    device_count: usize,
    invite_pending: bool,
    devices: Vec<pairing::Device>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Invitation {
    url: String,
    qr: String,
    expires_in: u64,
}

impl RemoteState {
    fn lock(&self) -> MutexGuard<'_, Remote> {
        self.0.lock().expect("remote access state lock")
    }

    fn status(&self) -> Result<Status, String> {
        let remote = self.lock();
        let pairing = remote.pairing.as_ref();
        let now = Instant::now();
        let devices = pairing
            .map(|p| p.devices(now))
            .transpose()?
            .unwrap_or_default();
        let device_count = devices.len();
        Ok(Status {
            origin: pairing.map(|p| p.origin.clone()),
            connected: device_count > 0,
            active: pairing.is_some(),
            device_count,
            invite_pending: pairing.is_some_and(|p| p.invite_pending(now)),
            devices,
        })
    }

    fn render_invite(pairing: &mut Pairing) -> Result<Invitation, String> {
        let offer = pairing.invite()?;
        let svg = QrCode::new(&offer.url)
            .map_err(|_| "The remote address is too long for a QR code.")?
            .render::<svg::Color<'_>>()
            .min_dimensions(256, 256)
            .build();
        Ok(Invitation {
            url: offer.url,
            qr: format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)),
            expires_in: offer.expires_in,
        })
    }

    #[cfg(test)]
    fn invite(remote: &mut Remote, candidate: Pairing) -> Result<Invitation, String> {
        let pairing = if remote
            .pairing
            .as_ref()
            .is_some_and(|active| active.origin == candidate.origin)
        {
            remote.pairing.as_mut().expect("checked pairing")
        } else {
            remote.pairing.insert(candidate)
        };
        Self::render_invite(pairing)
    }

    fn cancel(&self) -> Result<(), String> {
        let mut remote = self.lock();
        if let Some(pairing) = remote.pairing.as_mut() {
            pairing.cancel();
            if pairing.connected(Instant::now()) {
                return Ok(());
            }
            persist::clear_config(&remote.workspace_root()?)?;
            remote.stop_server();
        }
        Ok(())
    }

    pub(crate) fn stop(&self) -> Result<(), String> {
        let mut remote = self.lock();
        if let Some(pairing) = remote.pairing.as_mut() {
            pairing
                .revoke_all()
                .map_err(|error| format!("Could not revoke device access: {error}"))?;
        }
        let root = remote.workspace_root()?;
        persist::clear_config(&root)
            .map_err(|error| format!("Could not disable remote access on restart: {error}"))?;
        remote.stop_server();
        Ok(())
    }

    fn revoke(&self, device_id: &str) -> Result<(), String> {
        let mut remote = self.lock();
        let pairing = remote.pairing.as_ref().ok_or("Remote access is off.")?;
        pairing.revoke_device(device_id)?;
        if pairing.devices(Instant::now())?.is_empty() && !pairing.invite_pending(Instant::now()) {
            let root = remote.workspace_root()?;
            remote.stop_server();
            persist::clear_config(&root)
                .map_err(|error| format!("Could not disable remote access on restart: {error}"))?;
        }
        Ok(())
    }

    /// Close the listener on app exit while retaining paired devices and settings.
    pub(crate) fn shutdown(&self) {
        self.lock().stop_server();
    }
}

fn gateway_state(
    origin: &str,
    store: Arc<PairingStore>,
    workspace_root: PathBuf,
) -> Result<tearoom::gateway::auth::GatewayState, String> {
    tearoom::gateway::auth::GatewayState::new(store, workspace_root, origin, None, None)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn remote_status(state: tauri::State<'_, RemoteState>) -> Result<Status, String> {
    state.status()
}

#[tauri::command]
pub(crate) fn remote_revoke(
    state: tauri::State<'_, RemoteState>,
    device_id: String,
) -> Result<(), String> {
    state.revoke(&device_id)
}

#[tauri::command]
pub(crate) async fn remote_start(
    state: tauri::State<'_, RemoteState>,
    origin: Option<String>,
) -> Result<Invitation, String> {
    match origin.as_deref() {
        Some(origin) => state.start_custom(origin),
        None => state.start_lan(),
    }
}

#[tauri::command]
pub(crate) fn remote_cancel(state: tauri::State<'_, RemoteState>) -> Result<(), String> {
    state.cancel()
}

#[tauri::command]
pub(crate) fn remote_stop(state: tauri::State<'_, RemoteState>) -> Result<(), String> {
    state.stop()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_pairing;

#[cfg(test)]
mod tests_lan;
