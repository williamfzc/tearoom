//! Owns the desktop HTTP listener and restores access for valid paired devices.
//! Adding an invitation reuses the current listener.
use super::*;

impl RemoteState {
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
        mut pairing: Pairing,
        config: &RemoteConfig,
        workspace_root: PathBuf,
    ) -> Result<Invitation, String> {
        let invitation = Self::render_invite(&mut pairing)?;
        persist::save_config(&workspace_root, config)?;
        if let Err(error) =
            self.start_listener(remote, listener, address, pairing, workspace_root.clone())
        {
            persist::clear_config(&workspace_root)?;
            return Err(error);
        }
        Ok(invitation)
    }

    pub(super) fn start_custom(&self, origin: &str) -> Result<Invitation, String> {
        let mut remote = self.lock();
        let workspace_root = remote.workspace_root()?;
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
        if let Some(active) = remote.pairing.as_mut() {
            let candidate = Pairing::with_store(origin, active.store())?;
            if candidate.origin != active.origin {
                return Err("Disconnect remote access before changing its address.".into());
            }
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
        self.serve(
            &mut remote,
            listener,
            address,
            pairing,
            &config,
            workspace_root,
        )
    }

    pub(super) fn start_lan(&self) -> Result<Invitation, String> {
        let mut remote = self.lock();
        // Adding a device uses the existing listener, including a custom HTTPS origin.
        if let Some(active) = remote.pairing.as_mut() {
            return Self::render_invite(active);
        }
        let ip = lan_address()
            .ok_or("Connect this Mac to the same local network as your phone and try again.")?;
        let workspace_root = remote.workspace_root()?;
        let preferred_port = persist::load_config(&workspace_root).and_then(|c| c.port);
        let (listener, address) = bind_preferred(ip, preferred_port)?;
        let store = persist::open_store(&workspace_root)?;
        let pairing = Pairing::lan_with_store(address, store);
        let config = RemoteConfig {
            enabled: true,
            mode: RemoteMode::Lan,
            origin: None,
            port: Some(address.port()),
        };
        self.serve(
            &mut remote,
            listener,
            address,
            pairing,
            &config,
            workspace_root,
        )
    }

    pub(crate) fn restore(&self) -> Result<bool, String> {
        let mut remote = self.lock();
        let workspace_root = remote.workspace_root()?;
        let Some(config) = persist::load_config(&workspace_root).filter(|c| c.enabled) else {
            return Ok(false);
        };
        let store = persist::open_store(&workspace_root)?;
        // Invitations live only in this process. Resume only for a valid paired device.
        let probe =
            Pairing::lan_with_store(SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT), store.clone());
        if !probe.connected(Instant::now()) {
            persist::clear_config(&workspace_root)?;
            return Ok(false);
        }
        match config.mode {
            RemoteMode::Custom => {
                let origin = config
                    .origin
                    .as_deref()
                    .ok_or("Saved remote origin is missing.")?;
                let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
                let pairing = Pairing::with_store(origin, store)?;
                let listener = bind(address)?;
                self.start_listener(&mut remote, listener, address, pairing, workspace_root)?;
            }
            RemoteMode::Lan => {
                let ip = lan_address()
                    .ok_or("No local network address available to restore remote access.")?;
                let (listener, address) = bind_preferred(ip, config.port)?;
                let pairing = Pairing::lan_with_store(address, store);
                self.start_listener(
                    &mut remote,
                    listener,
                    address,
                    pairing,
                    workspace_root.clone(),
                )?;
                if config.port != Some(address.port()) {
                    let _ = persist::save_config(
                        &workspace_root,
                        &RemoteConfig {
                            port: Some(address.port()),
                            ..config
                        },
                    );
                }
            }
        }
        Ok(true)
    }
}
