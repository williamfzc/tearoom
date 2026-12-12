//! Desktop-owned opt-in browser endpoint. Closing the app drops its server and sessions.
mod http;
mod pairing;

use base64::{engine::general_purpose::STANDARD, Engine};
use pairing::{Pairing, PORT};
use qrcode::{render::svg, QrCode};
use serde::Serialize;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::async_runtime::{self, JoinHandle};

#[derive(Clone, Default)]
pub(crate) struct RemoteState(Arc<Mutex<Remote>>);

#[derive(Default)]
struct Remote {
    pairing: Option<Pairing>,
    server: Option<JoinHandle<()>>,
    watcher: Option<tokio::task::JoinHandle<()>>,
    address: Option<SocketAddrV4>,
}

impl Remote {
    fn stop(&mut self) {
        self.pairing = None;
        self.address = None;
        if let Some(watcher) = self.watcher.take() {
            watcher.abort();
        }
        if let Some(server) = self.server.take() {
            server.abort();
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Status {
    origin: Option<String>,
    connected: bool,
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
        Status {
            origin: pairing.map(|pairing| pairing.origin.clone()),
            connected: pairing.is_some_and(|pairing| pairing.connected(now)),
        }
    }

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

    fn serve(
        &self,
        remote: &mut Remote,
        listener: TcpListener,
        address: SocketAddrV4,
        pairing: Pairing,
    ) -> Result<Invitation, String> {
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let gateway = gateway_state(&pairing.origin)?;
        remote.stop();
        let invitation = Self::invite(remote, pairing)?;
        let router = http::router(self.clone(), gateway.clone());
        remote.watcher = Some(tearoom_server::gateway::events::spawn_change_watcher(
            gateway,
        ));
        remote.address = Some(address);
        remote.server = Some(async_runtime::spawn(async move {
            if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
                let _ = axum::serve(listener, router).await;
            }
        }));
        Ok(invitation)
    }

    fn start_custom(&self, origin: &str) -> Result<Invitation, String> {
        let pairing = Pairing::new(origin)?;
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
        let mut remote = self.lock();
        if remote.address == Some(address) {
            return Self::invite(&mut remote, pairing);
        }
        let listener = bind(address)?;
        self.serve(&mut remote, listener, address, pairing)
    }

    fn start_lan(&self) -> Result<Invitation, String> {
        let ip = lan_address()
            .ok_or("Connect this Mac to the same local network as your phone and try again.")?;
        let mut remote = self.lock();
        if let Some(address) = remote.address.filter(|address| *address.ip() == ip) {
            return Self::invite(&mut remote, Pairing::lan(address));
        }
        let listener = bind(SocketAddrV4::new(ip, 0))?;
        let Ok(SocketAddr::V4(address)) = listener.local_addr() else {
            return Err("Could not resolve the local pairing address.".into());
        };
        self.serve(&mut remote, listener, address, Pairing::lan(address))
    }

    fn cancel(&self) {
        let mut remote = self.lock();
        if let Some(pairing) = remote.pairing.as_mut() {
            pairing.cancel();
            if pairing.connected(Instant::now()) {
                return;
            }
        }
        remote.stop();
    }

    pub(crate) fn stop(&self) {
        self.lock().stop();
    }
}

fn gateway_state(origin: &str) -> Result<tearoom_server::gateway::auth::GatewayState, String> {
    let pairings = tearoom_server::gateway::pairing_store::PairingStore::open_memory()
        .map_err(|error| error.to_string())?;
    let root = tearoom::store::Store::workspace_root().map_err(|error| error.to_string())?;
    tearoom_server::gateway::auth::GatewayState::new(Arc::new(pairings), root, origin, None, None)
        .map_err(|error| error.to_string())
}

fn bind(address: SocketAddrV4) -> Result<TcpListener, String> {
    TcpListener::bind(address).map_err(|error| format!("Cannot start phone pairing. {error}"))
}

fn lan_address() -> Option<Ipv4Addr> {
    // Select the interface used by the default IPv4 route without sending a packet.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let SocketAddr::V4(address) = socket.local_addr().ok()? else {
        return None;
    };
    let ip = *address.ip();
    (ip.is_private() || ip.is_link_local()).then_some(ip)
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
