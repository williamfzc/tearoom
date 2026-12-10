//! Resolves a terminal target (Project Bot, Task Bot, Worker, or Wake)
//! and verifies live `hc` label ownership before inspection or attachment.
use super::dashboard::cached_store;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::time::Duration;
use tearoom::collab::{panel_name, stable_label, terminal_report, workspace_label};
use tearoom::hc::{HcClient, HcError};
use tearoom::store::Store;

pub struct Target {
    pub name: String,
    pub address: Option<String>,
    pub workspace: String,
    pub labels: Vec<(&'static str, String)>,
    pub command: Vec<String>,
    pub attention: String,
}

#[derive(Deserialize)]
pub struct WakeTarget {
    pub seq: u64,
    pub occurrence: u64,
}

pub async fn panel_info(
    project: Option<String>,
    task: Option<String>,
    bot: Option<String>,
    worker: Option<String>,
    wake: Option<WakeTarget>,
    include_context: Option<bool>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || -> Result<Value> {
        let target = Target::resolve(
            project.as_deref(),
            task.as_deref(),
            bot.as_deref(),
            worker.as_deref(),
            wake,
        )?;
        let Some(terminal) = target.live(&HcClient::from_env()?)? else {
            return Ok(json!({
                "panel": target.name, "live": false, "status": "not running",
                "command": target.command, "attention": target.attention
            }));
        };
        let report = terminal_report(&terminal);
        let mut panel = json!({
            "panel": target.name, "address": terminal["address"], "live": true,
            "status": report.state.unwrap_or("unknown"), "activity": report.activity,
            "reason": report.kind, "progress": report.progress, "command": target.command,
            "attention": target.attention
        });
        if include_context.unwrap_or(false) {
            panel["directory"] = terminal["cwd"].clone();
        }
        Ok(panel)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| format!("{error:#}"))
}

impl Target {
    pub fn resolve(
        project: Option<&str>,
        task: Option<&str>,
        bot: Option<&str>,
        worker: Option<&str>,
        wake: Option<WakeTarget>,
    ) -> Result<Self> {
        let store = cached_store(&Store::workspace_root()?)?;
        let workspace = workspace_label(store.root())?;
        match (project, task, bot, worker, wake) {
            (Some(project), None, Some(bot), None, None) => {
                let project = store.resolve_project(project)?;
                let bot = store.resolve_bot(bot)?;
                if !project.bots.contains(&bot.id) {
                    bail!("Bot {} is not on this Project", bot.name);
                }
                let attention = store
                    .bot_mailboxes(Some(&project.id))?
                    .into_iter()
                    .find(|mail| mail.bot_id == bot.id)
                    .map(|mail| mail.attention)
                    .unwrap_or_default();
                Ok(Self {
                    name: panel_name(store.root(), &project.id, &bot.id)?,
                    address: None,
                    workspace,
                    labels: vec![
                        ("tearoom.project", stable_label(&project.id)),
                        ("tearoom.bot", stable_label(&bot.id)),
                    ],
                    command: bot.command,
                    attention,
                })
            }
            (None, Some(task), Some(bot), None, None) => {
                let _task = store.resolve_task(task)?;
                let bot = store.resolve_bot(bot)?;
                let direct = store
                    .bot_direct_project(&bot.id)?
                    .context("Bot has no direct Project")?;
                let attention = store
                    .bot_mailboxes(Some(&direct))?
                    .into_iter()
                    .find(|mail| mail.bot_id == bot.id)
                    .map(|mail| mail.attention)
                    .unwrap_or_default();
                Ok(Self {
                    name: panel_name(store.root(), &direct, &bot.id)?,
                    address: None,
                    workspace,
                    labels: vec![
                        ("tearoom.project", stable_label(&direct)),
                        ("tearoom.bot", stable_label(&bot.id)),
                    ],
                    command: bot.command,
                    attention,
                })
            }
            (None, None, None, Some(worker), None) => {
                let worker = store.get_worker(worker)?.context("unknown Worker")?;
                Ok(Self {
                    name: worker.panel,
                    address: worker.hc_address,
                    workspace,
                    labels: vec![("tearoom.worker", worker.id)],
                    command: worker.command,
                    attention: String::new(),
                })
            }
            (Some(project), None, None, None, Some(wake)) => {
                let project = store.resolve_project(project)?;
                let run = store
                    .unfinished_wake_run(&project.id, wake.seq)?
                    .filter(|run| run.occurrence == wake.occurrence)
                    .context("Wake command is no longer running")?;
                Ok(Self {
                    name: run.name,
                    address: None,
                    workspace,
                    labels: vec![
                        ("tearoom.wake.project", project.id),
                        ("tearoom.wake.seq", wake.seq.to_string()),
                        ("tearoom.wake.occ", wake.occurrence.to_string()),
                    ],
                    command: Vec::new(),
                    attention: String::new(),
                })
            }
            _ => bail!("select a Project Bot, a Task Bot, a Worker, or a Project Wake terminal"),
        }
    }

    pub fn live(&self, client: &HcClient) -> Result<Option<Value>> {
        let observed = client.call_existing(
            "terminal.get",
            json!({"terminal": self.address.as_ref().unwrap_or(&self.name)}),
            Duration::from_millis(800),
        );
        match observed {
            Ok(terminal) if terminal["state"] == "live" => {
                let labels = &terminal["labels"];
                let matches_target = self
                    .labels
                    .iter()
                    .all(|(key, value)| labels[*key] == *value);
                if terminal["name"] != self.name
                    || labels["tearoom.workspace"] != self.workspace
                    || !matches_target
                {
                    bail!("terminal does not belong to this workspace target");
                }
                Ok(Some(terminal))
            }
            Ok(_) => Ok(None),
            Err(error) if error.is_not_found() => Ok(None),
            Err(HcError::Connect(error))
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }
}
