//! Owns ephemeral phone invitations, single-use redemption, and browser session expiry.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use std::net::SocketAddrV4;
use std::time::{Duration, Instant};
use url::Url;

pub(super) const PORT: u16 = 7761;
const INVITE_AGE: Duration = Duration::from_secs(120);
pub(super) const SESSION_AGE: Duration = Duration::from_secs(8 * 60 * 60);

type Hash = [u8; 32];

pub(super) struct Pairing {
    pub origin: String,
    pub host: String,
    pub secure: bool,
    invite: Option<Invitation>,
    session: Option<Session>,
}

struct Invitation {
    expires: Instant,
    key: Hash,
}

struct Session {
    key: Hash,
    expires: Instant,
}

pub(super) struct Offer {
    pub url: String,
    pub expires_in: u64,
}

impl Pairing {
    pub fn new(value: &str) -> Result<Self, String> {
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
        Ok(Self::for_host(host.to_owned(), secure))
    }

    pub fn lan(address: SocketAddrV4) -> Self {
        Self::for_host(address.to_string(), false)
    }

    fn for_host(host: String, secure: bool) -> Self {
        let scheme = if secure { "https" } else { "http" };
        Self {
            origin: format!("{scheme}://{host}"),
            host,
            secure,
            invite: None,
            session: None,
        }
    }

    pub fn invite(&mut self) -> Result<Offer, String> {
        let token = random_secret()?;
        self.invite = Some(Invitation {
            expires: Instant::now() + INVITE_AGE,
            key: hash(&token),
        });
        Ok(Offer {
            url: format!("{}/#invite={token}", self.origin),
            expires_in: INVITE_AGE.as_secs(),
        })
    }

    pub fn redeem(&mut self, token: &str, now: Instant) -> Result<String, String> {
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
        let secret = random_secret()?;
        self.invite = None;
        self.session = Some(Session {
            key: hash(&secret),
            expires: now + SESSION_AGE,
        });
        Ok(secret)
    }

    pub fn cancel(&mut self) {
        self.invite = None;
    }

    pub fn connected(&self, now: Instant) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| now < session.expires)
    }

    pub fn authorized(&self, secret: &str, now: Instant) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| now < session.expires && hash(secret) == session.key)
    }

    pub fn logout(&mut self, secret: &str, now: Instant) {
        if self.authorized(secret, now) {
            self.session = None;
        }
    }
}

fn hash(secret: &str) -> Hash {
    Sha256::digest(secret.as_bytes()).into()
}

fn random_secret() -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<32>()?))
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| "Could not generate a secure pairing code.")?;
    Ok(bytes)
}
