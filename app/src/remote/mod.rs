//! Desktop-owned opt-in browser endpoint with persistent multi-device pairing.
//! Automatically resumes on app restart until the user clicks Disconnect.
mod http;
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

    fn status(&self) -> Status {
        let remote = self.lock();
        let pairing = remote.pairing.as_ref();
        let now = Instant::now();
        let device_count = pairing.map_or(0, |p| p.device_count(now));
        Status {
            origin: pairing.map(|p| p.origin.clone()),
            connected: device_count > 0,
            active: pairing.is_some(),
            device_count,
        }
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

    fn start_listener(
        &self,
        remote: &mut Remote,
        listener: TcpListener,
        address: SocketAddrV4,
        pairing: Pairing,
        workspace_root: PathBuf,
    ) -> Result<(), String> {
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let gateway = gateway_state(&pairing.origin, pairing.store(), workspace_root)?;
        remote.stop_server();
        remote.pairing = Some(pairing);
        let router = http::router(self.clone(), gateway.clone());
        remote.watcher = Some(tearoom::gateway::events::spawn_change_watcher(gateway));
        remote.address = Some(address);
        remote.server = Some(async_runtime::spawn(async move {
            if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
                let _ = axum::serve(listener, router).await;
            }
        }));
        Ok(())
    }

    fn serve(
        &self,
        remote: &mut Remote,
        listener: TcpListener,
        address: SocketAddrV4,
        pairing: Pairing,
        config: &RemoteConfig,
        workspace_root: PathBuf,
    ) -> Result<Invitation, String> {
        self.start_listener(remote, listener, address, pairing, workspace_root.clone())?;
        persist::save_config(&workspace_root, config)?;
        let pairing = remote.pairing.as_mut().expect("started pairing");
        Self::render_invite(pairing)
    }

    fn start_custom(&self, origin: &str) -> Result<Invitation, String> {
        let mut remote = self.lock();
        let workspace_root = remote.workspace_root()?;
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
        let current_addr = remote.address;
        if let Some(active) = remote.pairing.as_mut().filter(|p| {
            current_addr == Some(address)
                && Pairing::with_store(origin, p.store())
                    .is_ok_and(|candidate| candidate.origin == p.origin)
        }) {
            return Self::render_invite(active);
        }
        let store = persist::open_store(&workspace_root)?;
        let pairing = Pairing::with_store(origin, store)?;
        let config = RemoteConfig {
            enabled: true,
            mode: RemoteMode::Custom,
            origin: Some(pairing.origin.clone()),
            port: Some(PORT),
        };
        let listener = bind(address)?;
        self.serve(&mut remote, listener, address, pairing, &config, workspace_root)
    }

    fn start_lan(&self) -> Result<Invitation, String> {
        let ip = lan_address()
            .ok_or("Connect this Mac to the same local network as your phone and try again.")?;
        let mut remote = self.lock();
        let workspace_root = remote.workspace_root()?;
        let same_lan_ip = remote.address.is_some_and(|addr| *addr.ip() == ip);
        if let Some(active) = remote.pairing.as_mut().filter(|_| same_lan_ip) {
            return Self::render_invite(active);
        }
        let preferred_port = persist::load_config(&workspace_root).and_then(|c| c.port);
        let (listener, address) = bind_preferred(ip, preferred_port)?;
        let store = persist::open_store(&workspace_root)?;
        let pairing = Pairing::lan_with_store(address, store);
        let config = RemoteConfig { enabled: true, mode: RemoteMode::Lan, origin: None, port: Some(address.port()) };
        self.serve(&mut remote, listener, address, pairing, &config, workspace_root)
    }

    pub(crate) fn restore(&self) -> Result<bool, String> {
        let mut remote = self.lock();
        let workspace_root = remote.workspace_root()?;
        let Some(config) = persist::load_config(&workspace_root).filter(|c| c.enabled) else { return Ok(false); };
        let store = persist::open_store(&workspace_root)?;
        match config.mode {
            RemoteMode::Custom => {
                let origin = config.origin.as_deref().ok_or("Saved remote origin is missing.")?;
                let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
                let pairing = Pairing::with_store(origin, store)?;
                let listener = bind(address)?;
                self.start_listener(&mut remote, listener, address, pairing, workspace_root)?;
            }
            RemoteMode::Lan => {
                let ip = lan_address().ok_or("No local network address available to restore remote access.")?;
                let (listener, address) = bind_preferred(ip, config.port)?;
                let pairing = Pairing::lan_with_store(address, store);
                self.start_listener(&mut remote, listener, address, pairing, workspace_root.clone())?;
                if config.port != Some(address.port()) {
                    let _ = persist::save_config(&workspace_root, &RemoteConfig { port: Some(address.port()), ..config });
                }
            }
        }
        Ok(true)
    }

    fn cancel(&self) {
        let mut remote = self.lock();
        if let Some(pairing) = remote.pairing.as_mut() {
            pairing.cancel();
            if pairing.connected(Instant::now()) {
                return;
            }
        }
        if let Ok(root) = remote.workspace_root() {
            persist::clear_config(&root);
        }
        remote.stop_server();
    }

    pub(crate) fn stop(&self) {
        let mut remote = self.lock();
        if let Some(pairing) = remote.pairing.as_mut() {
            pairing.revoke_all();
        }
        if let Ok(root) = remote.workspace_root() {
            persist::clear_config(&root);
        }
        remote.stop_server();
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
pub(crate) fn remote_status(state: tauri::State<'_, RemoteState>) -> Status {
    state.status()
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
pub(crate) fn remote_cancel(state: tauri::State<'_, RemoteState>) {
    state.cancel();
}

#[tauri::command]
pub(crate) fn remote_stop(state: tauri::State<'_, RemoteState>) {
    state.stop();
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_pairing;

#[cfg(test)]
mod tests_lan;
