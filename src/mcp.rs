//! Stdio MCP Apps (SEP-1865) server embedded in the `tearoom` binary.
//! Reads newline-delimited JSON-RPC 2.0 requests and dispatches them concurrently over Tokio.
mod protocol;
mod tools;

use crate::store::Store;
use crate::workspace::change_watcher::WorkspaceChangeHub;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

const HELP: &str = "\
tearoom mcp — Stdio MCP Apps server for embedding the Tearoom Board in AI hosts

Usage:
  tearoom mcp [--ui-file <path>]

Options:
  --ui-file <path>  Serve an external single-file HTML bundle instead of the embedded build
  -h, --help        Show this help
";

#[derive(Clone)]
pub(crate) struct McpState {
    pub workspace_root: PathBuf,
    pub ui_file: Option<PathBuf>,
    pub changes: WorkspaceChangeHub,
    pub resumed_once: Arc<AtomicBool>,
}

impl McpState {
    pub fn maybe_auto_resume(&self) {
        if self
            .resumed_once
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let root = self.workspace_root.clone();
        tokio::task::spawn_blocking(move || {
            if !root.join("tearoom.sqlite").is_file() {
                return;
            }
            if let Err(err) = crate::cli::auto_resume_service(&root) {
                eprintln!("tearoom mcp: service auto-resume skipped: {err:#}");
            }
        });
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let mut ui_file: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--ui-file" => {
                i += 1;
                let value = args.get(i).context("--ui-file requires <path>")?;
                ui_file = Some(PathBuf::from(value));
            }
            "-h" | "--help" | "help" => {
                print!("{HELP}");
                return Ok(());
            }
            other => bail!("unknown mcp flag `{other}`\n\n{HELP}"),
        }
        i += 1;
    }

    let workspace_root = Store::workspace_root()?;
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(serve_stdio(workspace_root, ui_file))
}

async fn serve_stdio(workspace_root: PathBuf, ui_file: Option<PathBuf>) -> Result<()> {
    let state = McpState {
        changes: WorkspaceChangeHub::new(workspace_root.clone()),
        workspace_root,
        ui_file,
        resumed_once: Arc::new(AtomicBool::new(false)),
    };

    let (in_tx, mut in_rx) = mpsc::unbounded_channel::<String>();
    std::thread::Builder::new()
        .name("tearoom-mcp-stdin".to_owned())
        .spawn(move || {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(text) => {
                        if in_tx.send(text).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        eprintln!("tearoom mcp: stdin read failed: {err}");
                        break;
                    }
                }
            }
        })
        .context("spawn mcp stdin reader")?;

    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();
    let writer = std::thread::Builder::new()
        .name("tearoom-mcp-stdout".to_owned())
        .spawn(move || {
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            while let Some(line) = out_rx.blocking_recv() {
                if let Err(err) = out.write_all(line.as_bytes()).and_then(|()| out.flush()) {
                    eprintln!("tearoom mcp: stdout write failed: {err}");
                    break;
                }
            }
        })
        .context("spawn mcp stdout writer")?;

    let mut tasks = tokio::task::JoinSet::new();
    while let Some(line) = in_rx.recv().await {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                send_json(
                    &out_tx,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": { "code": -32700, "message": format!("Parse error: {err}") }
                    }),
                );
                continue;
            }
        };
        if msg.get("id").is_none() {
            // Notification (e.g. notifications/initialized, notifications/cancelled).
            continue;
        }
        let state = state.clone();
        let out_tx = out_tx.clone();
        tasks.spawn(async move {
            let response = protocol::handle_request(&state, msg).await;
            send_json(&out_tx, &response);
        });
    }

    while tasks.join_next().await.is_some() {}
    drop(out_tx);
    let _ = writer.join();
    Ok(())
}

fn send_json(out_tx: &mpsc::UnboundedSender<String>, value: &Value) {
    if let Ok(mut line) = serde_json::to_string(value) {
        line.push('\n');
        let _ = out_tx.send(line);
    }
}
