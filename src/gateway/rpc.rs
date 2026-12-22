//! Allowlisted HTTP JSON RPC adapter over transport-neutral `workspace::dispatch`.
use super::auth::{api_error, ApiError, ApiResult};
use crate::workspace::dispatch::{self, DispatchError, DispatchErrorKind, DispatchPolicy};
use axum::body::Bytes;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::Json;
use serde_json::Value;

/// Desktop remote is restricted to workspace operations, not local process control.
pub async fn desktop_dispatch(Path(command): Path<String>, body: Bytes) -> ApiResult {
    if !super::DESKTOP_COMMANDS.contains(&command.as_str()) {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Command is unavailable to remote clients.",
        ));
    }
    if matches!(command.as_str(), "task_create" | "task_update")
        && parse_body(&body)?
            .get("workspace")
            .is_some_and(|v| !v.is_null())
    {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Setting a local workspace is unavailable to remote clients.",
        ));
    }
    dispatch(Path(command), body).await
}

pub async fn dispatch_upload(Path(command): Path<String>, body: Bytes) -> ApiResult {
    let payload = parse_body(&body)?;
    dispatch::dispatch_upload(&command, payload)
        .await
        .map(Json)
        .map_err(map_err)
}

pub async fn dispatch(Path(command): Path<String>, body: Bytes) -> ApiResult {
    let payload = parse_body(&body)?;
    dispatch::dispatch(&command, payload, DispatchPolicy::RemoteGateway)
        .await
        .map(Json)
        .map_err(map_err)
}

fn parse_body(body: &Bytes) -> Result<Value, ApiError> {
    if body.is_empty() {
        return Ok(Value::Object(serde_json::Map::new()));
    }
    serde_json::from_slice(body)
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, format!("invalid JSON: {e}")))
}

fn map_err(err: DispatchError) -> ApiError {
    let status = match err.kind {
        DispatchErrorKind::BadRequest => StatusCode::BAD_REQUEST,
        DispatchErrorKind::Forbidden => StatusCode::FORBIDDEN,
        DispatchErrorKind::NotFound => StatusCode::NOT_FOUND,
        DispatchErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    };
    api_error(status, err.message)
}

#[cfg(test)]
mod desktop_tests {
    use super::*;

    #[tokio::test]
    async fn rejects_process_control_and_local_workspace() {
        for (command, body) in [
            ("agent_probe", "{}"),
            ("worker_spawn", "{}"),
            ("wake_create", "{}"),
            ("bot_create", "{}"),
            ("bot_update", "{}"),
            ("bot_files_list", "{}"),
            ("bot_file_read", "{}"),
            ("bot_file_write", "{}"),
            ("project_files_open", "{}"),
            ("task_create", r#"{"workspace":"/tmp"}"#),
            ("task_update", r#"{"workspace":"/tmp"}"#),
        ] {
            let result = desktop_dispatch(Path(command.to_owned()), Bytes::from(body)).await;
            assert_eq!(result.unwrap_err().0, StatusCode::FORBIDDEN, "{command}");
        }
    }
}
