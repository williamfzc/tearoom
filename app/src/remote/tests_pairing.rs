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
    pairing.logout("another browser", now).unwrap();
    assert!(pairing.connected(now));
    pairing.logout(&session, now).unwrap();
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
    restored.logout(&device1, now).unwrap();
    assert!(!restored.authorized(&device1, now));
    assert!(restored.authorized(&device2, now));
    assert_eq!(restored.device_count(now), 1);

    // Explicit disconnect revokes all remaining devices.
    restored.revoke_all().unwrap();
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

    persist::clear_config(root).unwrap();
    assert!(persist::load_config(root).is_none());
}

#[test]
fn adding_a_device_reuses_the_custom_origin_and_consumption_clears_the_invite() {
    let state = RemoteState::default();
    let mut pairing = Pairing::new("https://phone.example").unwrap();
    let first = pairing.invite().unwrap();
    let token = first.url.split("#invite=").nth(1).unwrap();
    let device = pairing.redeem(token, Instant::now()).unwrap();
    assert!(!pairing.invite_pending(Instant::now()));
    state.lock().pairing = Some(pairing);

    // The default Add device action must work without a LAN address.
    let second = state.start_lan().unwrap();
    assert!(second.url.starts_with("https://phone.example/"));
    assert!(state.status().unwrap().active && state.status().unwrap().invite_pending);
    assert!(state
        .lock()
        .pairing
        .as_ref()
        .unwrap()
        .authorized(&device, Instant::now()));
    state.cancel().unwrap();
    assert!(state.status().unwrap().active);
    assert!(!state.status().unwrap().invite_pending);
    assert!(state.status().unwrap().connected);
}

#[test]
fn shutdown_retains_valid_devices_but_empty_access_does_not_resume() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let state = RemoteState::default();
    state.lock().workspace_override = Some(root.to_owned());
    let config = RemoteConfig {
        enabled: true,
        mode: RemoteMode::Custom,
        origin: Some("https://phone.example".into()),
        port: Some(PORT),
    };
    persist::save_config(root, &config).unwrap();
    let mut pairing =
        Pairing::with_store("https://phone.example", persist::open_store(root).unwrap()).unwrap();
    let offer = pairing.invite().unwrap();
    let token = offer.url.split("#invite=").nth(1).unwrap();
    let device = pairing.redeem(token, Instant::now()).unwrap();
    state.lock().pairing = Some(pairing);
    state.shutdown();
    assert_eq!(persist::load_config(root), Some(config));
    let mut restored =
        Pairing::with_store("https://phone.example", persist::open_store(root).unwrap()).unwrap();
    assert!(restored.authorized(&device, Instant::now()));
    restored.revoke_all().unwrap();
    assert!(!state.restore().unwrap());
    assert!(persist::load_config(root).is_none());
}

#[test]
fn canceling_the_first_invite_disables_access() {
    let dir = tempfile::tempdir().unwrap();
    let state = RemoteState::default();
    state.lock().workspace_override = Some(dir.path().to_owned());
    let mut pairing = Pairing::with_store(
        "https://phone.example",
        persist::open_store(dir.path()).unwrap(),
    )
    .unwrap();
    pairing.invite().unwrap();
    state.lock().pairing = Some(pairing);
    persist::save_config(
        dir.path(),
        &RemoteConfig {
            enabled: true,
            mode: RemoteMode::Custom,
            origin: Some("https://phone.example".into()),
            port: Some(PORT),
        },
    )
    .unwrap();
    state.cancel().unwrap();
    assert!(!state.status().unwrap().active);
    assert!(persist::load_config(dir.path()).is_none());
}

#[test]
fn revoking_one_device_keeps_the_other_connected_and_last_disconnect_stops_access() {
    let dir = tempfile::tempdir().unwrap();
    let state = RemoteState::default();
    state.lock().workspace_override = Some(dir.path().to_owned());
    let mut pairing = Pairing::with_store(
        "https://phone.example",
        persist::open_store(dir.path()).unwrap(),
    )
    .unwrap();
    let now = Instant::now();
    let offer = pairing.invite().unwrap();
    let first = pairing
        .redeem(offer.url.split("#invite=").nth(1).unwrap(), now)
        .unwrap();
    let offer = pairing.invite().unwrap();
    let second = pairing
        .redeem(offer.url.split("#invite=").nth(1).unwrap(), now)
        .unwrap();
    state.lock().pairing = Some(pairing);
    persist::save_config(
        dir.path(),
        &RemoteConfig {
            enabled: true,
            mode: RemoteMode::Custom,
            origin: Some("https://phone.example".into()),
            port: Some(PORT),
        },
    )
    .unwrap();
    let devices = state.status().unwrap().devices;
    assert_eq!(devices.len(), 2);
    let first_id = &devices[0].id;
    state.revoke(first_id).unwrap();
    assert!(state.status().unwrap().active);
    assert_eq!(state.status().unwrap().device_count, 1);
    let remote = state.lock();
    let pairing = remote.pairing.as_ref().unwrap();
    assert_ne!(
        pairing.authorized(&first, now),
        pairing.authorized(&second, now)
    );
    drop(remote);
    let last = state.status().unwrap().devices.remove(0).id;
    state.revoke(&last).unwrap();
    let status = state.status().unwrap();
    assert!(!status.active && status.devices.is_empty());
    assert!(persist::load_config(dir.path()).is_none());
    assert!(state.revoke(&last).is_err());
}
