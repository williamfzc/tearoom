//! Owns phone invitations, single-use redemption, and persistent multi-device sessions.
//! Backed by `PairingStore` so paired devices survive app restarts and new QR codes.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::net::SocketAddrV4;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tearoom::gateway::pairing_store::{now_epoch, PairingStore};
use url::Url;

pub(super) const PORT: u16 = 7761;
const INVITE_AGE: Duration = Duration::from_secs(120);
pub(super) const SESSION_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

type Hash = [u8; 32];

pub(super) struct Pairing {
    pub origin: String,
    pub host: String,
    pub secure: bool,
    store: Arc<PairingStore>,
    invite: Option<Invitation>,
    epoch_ref_instant: Instant,
    epoch_ref_unix: i64,
}

struct Invitation {
    expires: Instant,
    key: Hash,
}

pub(super) struct Offer {
    pub url: String,
    pub expires_in: u64,
}

/// A paired browser's public identity and the end of its access window.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Device {
    pub(super) id: String,
    label: String,
    paired_at: i64,
    expires_at: i64,
}

impl Pairing {
    #[cfg(test)]
    pub fn new(value: &str) -> Result<Self, String> {
        let store = PairingStore::open_memory().map_err(|error| error.to_string())?;
        Self::with_store(value, Arc::new(store))
    }

    pub fn with_store(value: &str, store: Arc<PairingStore>) -> Result<Self, String> {
        if value.len() > 300 {
            return Err("The remote address is too long.".into());
        }
        let url = Url::parse(value.trim()).map_err(|_| "Enter a valid HTTPS address.")?;
        let secure = url.scheme() == "https";
        let local_http = url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
            && url.port() == Some(PORT);
        if !(secure || local_http)
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(format!(
                "Enter an HTTPS origin without a path, or http://localhost:{PORT} for this computer."
            ));
        }
        let origin = url.origin().ascii_serialization();
        let (_, host) = origin.split_once("://").ok_or("Invalid origin.")?;
        Ok(Self::for_host(host.to_owned(), secure, store))
    }

    #[cfg(test)]
    pub fn lan(address: SocketAddrV4) -> Self {
        let store = PairingStore::open_memory().expect("in-memory pairing store");
        Self::lan_with_store(address, Arc::new(store))
    }

    pub fn lan_with_store(address: SocketAddrV4, store: Arc<PairingStore>) -> Self {
        Self::for_host(address.to_string(), false, store)
    }

    fn for_host(host: String, secure: bool, store: Arc<PairingStore>) -> Self {
        let scheme = if secure { "https" } else { "http" };
        Self {
            origin: format!("{scheme}://{host}"),
            host,
            secure,
            store,
            invite: None,
            epoch_ref_instant: Instant::now(),
            epoch_ref_unix: now_epoch(),
        }
    }

    pub fn store(&self) -> Arc<PairingStore> {
        Arc::clone(&self.store)
    }

    fn to_epoch(&self, now: Instant) -> i64 {
        let delta = now
            .saturating_duration_since(self.epoch_ref_instant)
            .as_secs() as i64;
        self.epoch_ref_unix.saturating_add(delta)
    }

    fn is_unexpired(&self, created_at: i64, now_unix: i64) -> bool {
        now_unix < created_at.saturating_add(SESSION_AGE.as_secs() as i64)
    }

    /// Creates a new single-use invitation without disconnecting existing paired devices.
    pub fn invite(&mut self) -> Result<Offer, String> {
        let (_, token, _) = self
            .store
            .create_invite("Phone", INVITE_AGE.as_secs())
            .map_err(|error| error.to_string())?;
        self.invite = Some(Invitation {
            expires: Instant::now() + INVITE_AGE,
            key: hash(&token),
        });
        Ok(Offer {
            url: format!("{}/#invite={token}", self.origin),
            expires_in: INVITE_AGE.as_secs(),
        })
    }

    #[cfg(test)]
    pub fn redeem(&mut self, token: &str, now: Instant) -> Result<String, String> {
        self.redeem_with_label(token, None, now)
    }

    pub fn redeem_with_label(
        &mut self,
        token: &str,
        label: Option<&str>,
        now: Instant,
    ) -> Result<String, String> {
        let valid = self
            .invite
            .as_ref()
            .is_some_and(|invite| now < invite.expires && hash(token) == invite.key);
        if !valid {
            return Err(
                "This link is invalid or has already been used. Generate a new one on the desktop."
                    .into(),
            );
        }
        let now_unix = self.to_epoch(now);
        let (_, secret) = self
            .store
            .redeem_invite_at(token, label, now_unix)
            .map_err(|_| {
                "This link is invalid or has already been used. Generate a new one on the desktop."
                    .to_owned()
            })?;
        self.invite = None;
        Ok(secret)
    }

    pub fn cancel(&mut self) {
        self.invite = None;
    }

    pub fn invite_pending(&self, now: Instant) -> bool {
        self.invite
            .as_ref()
            .is_some_and(|invite| now < invite.expires)
    }

    pub fn device_count(&self, now: Instant) -> usize {
        self.devices(now).map_or(0, |devices| devices.len())
    }

    pub fn devices(&self, now: Instant) -> Result<Vec<Device>, String> {
        let now_unix = self.to_epoch(now);
        let rows = self
            .store
            .list_devices()
            .map_err(|error| error.to_string())?;
        Ok(rows
            .into_iter()
            .filter(|row| row.revoked_at.is_none() && self.is_unexpired(row.created_at, now_unix))
            .map(|row| Device {
                id: row.id,
                label: row.label,
                paired_at: row.created_at,
                expires_at: row.created_at.saturating_add(SESSION_AGE.as_secs() as i64),
            })
            .collect())
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<(), String> {
        let revoked = self
            .store
            .revoke_device(device_id)
            .map_err(|error| error.to_string())?;
        if !revoked {
            return Err("Paired device was not found or was already disconnected.".into());
        }
        Ok(())
    }

    pub fn connected(&self, now: Instant) -> bool {
        self.device_count(now) > 0
    }

    pub fn authorized(&self, secret: &str, now: Instant) -> bool {
        let now_unix = self.to_epoch(now);
        let Ok(Some(device_id)) = self.store.authenticate_at(secret, now_unix) else {
            return false;
        };
        self.store
            .list_devices()
            .ok()
            .and_then(|rows| rows.into_iter().find(|row| row.id == device_id))
            .is_some_and(|row| {
                row.revoked_at.is_none() && self.is_unexpired(row.created_at, now_unix)
            })
    }

    pub fn logout(&mut self, secret: &str, now: Instant) -> Result<(), String> {
        let now_unix = self.to_epoch(now);
        if let Some(device_id) = self
            .store
            .authenticate_at(secret, now_unix)
            .map_err(|e| e.to_string())?
        {
            self.store
                .revoke_device(&device_id)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn revoke_all(&mut self) -> Result<(), String> {
        let rows = self.store.list_devices().map_err(|e| e.to_string())?;
        for row in rows {
            if row.revoked_at.is_none() {
                self.store
                    .revoke_device(&row.id)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

fn hash(secret: &str) -> Hash {
    Sha256::digest(secret.as_bytes()).into()
}
