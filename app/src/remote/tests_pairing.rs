//! Tests invitation expiry, cancellation, and browser-session revocation.
use super::*;
use std::time::{Duration, Instant};

#[test]
fn expired_or_canceled_invitations_are_refused() {
    let mut pairing = pairing::Pairing::new("https://phone.example").unwrap();
    let invitation = pairing.invite().unwrap();
    let token = invitation.url.split("#invite=").nth(1).unwrap();
    let late = Instant::now() + Duration::from_secs(600);
    assert!(pairing.redeem(token, late).is_err());
    let invitation = pairing.invite().unwrap();
    let token = invitation.url.split("#invite=").nth(1).unwrap();
    pairing.cancel();
    assert!(pairing.redeem(token, Instant::now()).is_err());
    assert!(pairing::Pairing::new("http://192.168.1.10:7761").is_err());
    assert!(pairing::Pairing::new("https://phone.example/subpath").is_err());
}

#[test]
fn a_finished_session_can_log_out_and_expires() {
    let mut pairing = Pairing::new("https://phone.example").unwrap();
    let offer = pairing.invite().unwrap();
    let token = offer.url.split("#invite=").nth(1).unwrap();
    let now = Instant::now();
    let session = pairing.redeem(token, now).unwrap();
    assert!(pairing.authorized(&session, now));
    assert!(!pairing.authorized(&session, now + pairing::SESSION_AGE));
    pairing.logout("another browser", now);
    assert!(pairing.connected(now));
    pairing.logout(&session, now);
    assert!(!pairing.authorized(&session, now));
}
