//! Workspace runtime recovery handlers delegating to the `tearoom service` CLI.
use super::cli_runner::cli_json;
use serde_json::Value;

pub async fn runtime_status() -> Result<Value, String> {
    cli_json(vec!["service".into(), "status".into()]).await
}

pub async fn service_restart() -> Result<Value, String> {
    cli_json(vec!["service".into(), "restart".into()]).await
}

pub async fn hc_restart(confirm: Option<bool>) -> Result<Value, String> {
    if confirm != Some(true) {
        return Err("confirmation is required to restart hc and close terminals".into());
    }
    cli_json(vec![
        "service".into(),
        "restart-hc".into(),
        "--confirm".into(),
    ])
    .await
}

pub async fn runtime_cleanup_orphan(address: String) -> Result<Value, String> {
    cli_json(vec![
        "service".into(),
        "cleanup-orphan".into(),
        "--address".into(),
        address,
    ])
    .await
}

pub async fn runtime_cleanup_finished() -> Result<Value, String> {
    cli_json(vec!["service".into(), "cleanup-finished".into()]).await
}
