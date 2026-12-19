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

#[test]
fn new_invite_keeps_existing_devices_paired_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let origin = "https://phone.example";
    let now = Instant::now();

    let (device1, device2) = {
        let store = persist::open_store(&root).unwrap();
        let mut pairing = Pairing::with_store(origin, store).unwrap();
        let offer1 = pairing.invite().unwrap();
        let tok1 = offer1.url.split("#invite=").nth(1).unwrap();
        let dev1 = pairing.redeem(tok1, now).unwrap();
        assert!(pairing.authorized(&dev1, now));
        assert_eq!(pairing.device_count(now), 1);

        // Generating a second QR invite keeps device 1 authorized.
        let offer2 = pairing.invite().unwrap();
        assert!(pairing.authorized(&dev1, now));
        let tok2 = offer2.url.split("#invite=").nth(1).unwrap();
        let dev2 = pairing.redeem(tok2, now).unwrap();
        assert!(pairing.authorized(&dev1, now));
        assert!(pairing.authorized(&dev2, now));
        assert_eq!(pairing.device_count(now), 2);
        (dev1, dev2)
    };

    // Simulate app restart by reopening the store from disk.
    let store_reopened = persist::open_store(&root).unwrap();
    let mut restored = Pairing::with_store(origin, store_reopened).unwrap();
    assert!(restored.authorized(&device1, now));
    assert!(restored.authorized(&device2, now));
    assert_eq!(restored.device_count(now), 2);

    // Logging out device 1 leaves device 2 connected.
    restored.logout(&device1, now);
    assert!(!restored.authorized(&device1, now));
    assert!(restored.authorized(&device2, now));
    assert_eq!(restored.device_count(now), 1);

    // Explicit disconnect revokes all remaining devices.
    restored.revoke_all();
    assert!(!restored.authorized(&device2, now));
    assert_eq!(restored.device_count(now), 0);
}

#[test]
fn persist_config_roundtrip_and_bind_preferred_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(persist::load_config(root).is_none());

    let cfg = persist::RemoteConfig {
        enabled: true,
        mode: persist::RemoteMode::Lan,
        origin: None,
        port: Some(41234),
    };
    persist::save_config(root, &cfg).unwrap();
    assert_eq!(persist::load_config(root), Some(cfg));

    // bind_preferred reuses an available port and falls back if occupied.
    let (first, addr1) = persist::bind_preferred(std::net::Ipv4Addr::LOCALHOST, None).unwrap();
    let port1 = addr1.port();
    let (_second, addr2) =
        persist::bind_preferred(std::net::Ipv4Addr::LOCALHOST, Some(port1)).unwrap();
    assert_ne!(addr2.port(), port1);
    drop(first);
    let (_third, addr3) =
        persist::bind_preferred(std::net::Ipv4Addr::LOCALHOST, Some(port1)).unwrap();
    assert_eq!(addr3.port(), port1);

    persist::clear_config(root);
    assert!(persist::load_config(root).is_none());
}
