//! Shared Bot terminal launch and label-verified lookup for Project sessions
//! and isolated Task side-threads.
use super::{HcRuntime, PanelStatus};
use crate::core::Bot;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;

impl HcRuntime {
    pub(super) fn launch_project_bot(
        &self,
        panel: &str,
        project_id: &str,
        bot: &Bot,
        workspace_root: &Path,
    ) -> Result<()> {
        let extra = [
            ("TEAROOM_WORKER", String::new()),
            ("TEAROOM_TASK", String::new()),
            ("TEAROOM_ACTOR", bot.id.clone()),
            ("TEAROOM_PROJECT", project_id.to_owned()),
            (
                "TEAROOM_PROJECT_FILES",
                workspace_root
                    .join("projects")
                    .join(project_id)
                    .join("files")
                    .display()
                    .to_string(),
            ),
            ("TEAROOM_HOME", workspace_root.display().to_string()),
        ];
        let labels = json!({
            "tearoom.project": stable_label(project_id),
            "tearoom.bot": stable_label(&bot.id)
        });
        self.launch_bot_terminal(panel, bot, workspace_root, &extra, labels)
    }

    pub(super) fn launch_task_bot(
        &self,
        panel: &str,
        task_id: &str,
        project_id: &str,
        bot: &Bot,
        workspace_root: &Path,
    ) -> Result<()> {
        let extra = [
            ("TEAROOM_WORKER", String::new()),
            ("TEAROOM_ACTOR", bot.id.clone()),
            ("TEAROOM_TASK", task_id.to_owned()),
            (
                "TEAROOM_TASK_FILES",
                workspace_root
                    .join("tasks")
                    .join(task_id)
                    .join("files")
                    .display()
                    .to_string(),
            ),
            ("TEAROOM_PROJECT", project_id.to_owned()),
            (
                "TEAROOM_PROJECT_FILES",
                workspace_root
                    .join("projects")
                    .join(project_id)
                    .join("files")
                    .display()
                    .to_string(),
            ),
            ("TEAROOM_HOME", workspace_root.display().to_string()),
        ];
        let labels = json!({
            "tearoom.task": stable_label(task_id),
            "tearoom.bot": stable_label(&bot.id)
        });
        self.launch_bot_terminal(panel, bot, workspace_root, &extra, labels)
    }

    fn launch_bot_terminal(
        &self,
        panel: &str,
        bot: &Bot,
        workspace_root: &Path,
        extra_env: &[(&str, String)],
        mut labels: Value,
    ) -> Result<()> {
        if bot.command.is_empty() {
            bail!("bot {:?} has no command", bot.name);
        }
        let prog = Path::new(&bot.command[0])
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if prog == "codex" && !bot.command.iter().any(|a| a == "--no-daemon") {
            bail!("Codex command must include --no-daemon");
        }
        let mut env = super::super::agent_env(self.client.socket())?;
        for (key, value) in extra_env {
            env.insert((*key).into(), json!(value));
        }
        if let Some(workspace) = &self.workspace_label {
            labels["tearoom.workspace"] = json!(workspace);
        }
        let mut argv = super::super::ensure_pi_lifecycle(&bot.command)?;
        if matches!(prog, "traecli" | "trae-cli" | "traex" | "trae")
            && !argv.iter().any(|a| a == "--add-dir")
        {
            argv.push("--add-dir".into());
            argv.push(workspace_root.display().to_string());
        }
        let mut params = json!({
            "argv": argv,
            "name": panel,
            "cwd": workspace_root.join("bots").join(&bot.id),
            "env": env,
            "no_parent": self.caller.is_none(),
            "no_notify": true,
            "outlive_parent": true,
            "labels": labels
        });
        if let Some(caller) = &self.caller {
            params["caller"] = json!(caller);
        }
        self.call("terminal.run", params)?;
        Ok(())
    }

    pub(super) fn lookup_bot_terminal(
        &self,
        panel: &str,
        scope_key: &str,
        scope_id: &str,
        bot: &str,
    ) -> Result<Option<(String, PanelStatus)>> {
        let matched = self
            .live_terminals()?
            .into_iter()
            .find(|term| term["name"] == panel);
        let Some(term) = matched else {
            return Ok(None);
        };
        if term["labels"]["tearoom.workspace"].as_str() != self.workspace_label.as_deref()
            || term["labels"][scope_key] != stable_label(scope_id)
            || term["labels"]["tearoom.bot"] != stable_label(bot)
        {
            bail!("refusing an unrelated terminal named {panel}");
        }
        let address = term["address"]
            .as_str()
            .context("terminal without address")?;
        Ok(Some((address.to_owned(), PanelStatus::reported(&term))))
    }
}

/// Render the deterministic label used to bind a terminal to one entity.
pub fn stable_label(value: &str) -> String {
    use sha2::{Digest, Sha256};
    if value.len() <= 32 && !value.contains(['=', ',', '\n', '\r']) {
        return value.into();
    }
    format!(
        "lbl-{}",
        hex::encode(&Sha256::digest(value.as_bytes())[..12])
    )
}
