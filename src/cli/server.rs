//! Headless Tearoom remote server subcommand (`tearoom server`).
//! Owns `serve` (HTTP/SSE/WS gateway) and `pair` (invite/list/revoke) CLI.
use crate::gateway::auth::GatewayState;
use crate::gateway::events::spawn_change_watcher;
use crate::gateway::pairing_store::PairingStore;
use crate::gateway::router;
use crate::store::Store;
use anyhow::{bail, Context, Result};
use qrcode::{render::unicode, QrCode};
use serde_json::json;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use url::Url;

const HELP: &str = "\
tearoom server — Headless Tearoom Web UI gateway and multi-device pairing

Usage:
  tearoom server serve [--bind <ip:port>] [--advertise <origin>] [--ui-dir <path>] [--allow-public]
  tearoom server pair [--label <name>] [--advertise <origin>] [--ttl <secs>]
  tearoom server pair list [--json]
  tearoom server pair revoke <device-id>
";

pub(super) fn server_command(args: &[String]) -> Result<()> {
    tokio::runtime::Runtime::new()?.block_on(run(args))
}

async fn run(args: &[String]) -> Result<()> {
    let Some((cmd, rest)) = args.split_first() else {
        print!("{HELP}");
        return Ok(());
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            print!("{HELP}");
            Ok(())
        }
        "serve" => cmd_serve(rest).await,
        "pair" => cmd_pair(rest),
        other => bail!("unknown command `{other}`\n\n{HELP}"),
    }
}

async fn cmd_serve(args: &[String]) -> Result<()> {
    let mut bind_raw = "127.0.0.1:7761".to_owned();
    let mut advertise_raw: Option<String> = None;
    let mut ui_dir: Option<PathBuf> = None;
    let mut allow_public = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bind" => {
                i += 1;
                bind_raw = args.get(i).context("--bind requires <ip:port>")?.clone();
            }
            "--advertise" => {
                i += 1;
                advertise_raw = Some(
                    args.get(i)
                        .context("--advertise requires <origin>")?
                        .clone(),
                );
            }
            "--ui-dir" => {
                i += 1;
                ui_dir = Some(PathBuf::from(
                    args.get(i).context("--ui-dir requires <path>")?,
                ));
            }
            "--allow-public" => allow_public = true,
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            other => bail!("unknown serve flag `{other}`"),
        }
        i += 1;
    }

    let bind_addr: SocketAddr = bind_raw
        .parse()
        .with_context(|| format!("invalid --bind socket address `{bind_raw}`"))?;
    if !allow_public && !is_private_or_loopback(bind_addr.ip()) {
        bail!(
            "refusing non-private bind address `{}`; pass --allow-public to override",
            bind_addr.ip()
        );
    }
    let advertise = match advertise_raw {
        Some(raw) => normalize_origin(&raw)?,
        None => normalize_origin(&format!("http://{bind_addr}"))?,
    };

    if std::env::var_os("TEAROOM_IDLE_SECS").is_none() {
        std::env::set_var("TEAROOM_IDLE_SECS", "0");
    }
    let root = Store::workspace_root()?;
    let _ = Store::open_or_init(&root)?;
    let pairings = Arc::new(PairingStore::open(&root)?);
    pairings.set_advertise(&advertise)?;
    let loopback_port = bind_addr.ip().is_loopback().then_some(bind_addr.port());
    let state = GatewayState::new(pairings, root.clone(), &advertise, loopback_port, ui_dir)?;

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .with_context(|| format!("bind {bind_addr}"))?;
    let _watcher = spawn_change_watcher(state.clone());
    let _supervisor = spawn_service_supervisor(root.clone());

    eprintln!(
        "tearoom server listening on http://{bind_addr} (advertise={advertise}, workspace={})",
        root.display()
    );
    axum::serve(listener, router(state.clone()))
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            state.drain_events();
        })
        .await?;
    Ok(())
}

fn cmd_pair(args: &[String]) -> Result<()> {
    let root = Store::workspace_root()?;
    let store = PairingStore::open(&root)?;
    match args.first().map(String::as_str) {
        Some("list") => {
            let as_json = args.iter().any(|a| a == "--json");
            let devices = store.list_devices()?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "devices": devices }))?
                );
            } else if devices.is_empty() {
                println!("No paired devices.");
            } else {
                for d in devices {
                    let state = if d.revoked_at.is_some() {
                        "revoked"
                    } else {
                        "active"
                    };
                    println!(
                        "{}  {:<8}  label={:?}  last_seen={}",
                        d.id, state, d.label, d.last_seen_at
                    );
                }
            }
            Ok(())
        }
        Some("revoke") => {
            let id = args
                .get(1)
                .context("Usage: tearoom server pair revoke <device-id>")?;
            if store.revoke_device(id)? {
                println!("Revoked device {id}.");
                Ok(())
            } else {
                bail!("device `{id}` not found or already revoked");
            }
        }
        _ => {
            let mut label = "Device".to_owned();
            let mut advertise_raw: Option<String> = None;
            let mut ttl_secs: u64 = 120;
            let mut i = 0;
            while i < args.len() {
                match args[i].as_str() {
                    "--label" => {
                        i += 1;
                        label = args.get(i).context("--label requires a value")?.clone();
                    }
                    "--advertise" => {
                        i += 1;
                        advertise_raw = Some(
                            args.get(i)
                                .context("--advertise requires an origin")?
                                .clone(),
                        );
                    }
                    "--ttl" => {
                        i += 1;
                        ttl_secs = args.get(i).context("--ttl requires seconds")?.parse()?;
                    }
                    "-h" | "--help" => {
                        print!("{HELP}");
                        return Ok(());
                    }
                    other => bail!("unknown pair flag `{other}`"),
                }
                i += 1;
            }
            let advertise = match advertise_raw {
                Some(raw) => normalize_origin(&raw)?,
                None => store.get_advertise()?.context(
                    "no advertised origin recorded; pass --advertise <origin> or start `tearoom server serve` first",
                )?,
            };
            let (id, token, _exp) = store.create_invite(&label, ttl_secs)?;
            let url = format!("{advertise}/#invite={token}");
            let qr = QrCode::new(&url)?
                .render::<unicode::Dense1x2>()
                .quiet_zone(true)
                .build();
            println!("Invite {id} (expires in {ttl_secs}s, single-use):\n{url}\n\n{qr}");
            Ok(())
        }
    }
}

fn spawn_service_supervisor(root: PathBuf) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        let mut logged_stopped = false;
        loop {
            interval.tick().await;
            if !root.join("tearoom.sqlite").is_file() {
                continue;
            }
            let ws = root.clone();
            match tokio::task::spawn_blocking(move || super::service::auto_resume(&ws)).await {
                Ok(Ok(true)) => logged_stopped = false,
                Ok(Ok(false)) => {
                    if !logged_stopped {
                        eprintln!("tearoom server: service desired_state is stopped; skipping auto-resume");
                        logged_stopped = true;
                    }
                }
                Ok(Err(error)) => {
                    eprintln!("tearoom server: service auto-resume failed: {error:#}");
                }
                Err(error) => {
                    eprintln!("tearoom server: service supervisor join failed: {error}");
                }
            }
        }
    })
}

fn is_private_or_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn normalize_origin(raw: &str) -> Result<String> {
    let url = Url::parse(raw.trim()).with_context(|| format!("invalid origin `{raw}`"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("origin must be http(s)://host[:port] without path, query, or fragment");
    }
    Ok(url.origin().ascii_serialization())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut sigterm) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = sigterm.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
