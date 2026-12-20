//! Workspace health checks for the paired HTTP client.
//! A detected mismatch remains blocked until an explicit pairing.
use super::{json, Continuity, HostHealth, HostRuntime, Result, StoredHost, CHECK_TIMEOUT};
use serde_json::Value;
use std::sync::Arc;

impl HostRuntime {
    pub(super) async fn verify_host(
        &self,
        host: &StoredHost,
        generation: &Arc<()>,
    ) -> Result<HostHealth> {
        let id = &host.workspace_id;
        if let Some(Continuity::Mismatch { observed }) =
            self.with_continuity(id, generation, |state| state.clone())?
        {
            return Ok(mismatch_health(host, observed));
        }
        let resp = match self
            .client
            .get(format!("{}/api/session", host.origin))
            .timeout(CHECK_TIMEOUT)
            .bearer_auth(&host.token)
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(err) => {
                self.clear_continuity(id, generation)?;
                return Ok(HostHealth::new(
                    id,
                    "offline",
                    Some(format!("Cannot reach {}: {err}", host.origin)),
                    None,
                ));
            }
        };
        let status = resp.status();
        let code = status.as_u16();
        let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if code != 401 && !status.is_success() {
            self.clear_continuity(id, generation)?;
            let msg = body["error"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Remote server returned HTTP {code}"));
            return Ok(HostHealth::new(id, "offline", Some(msg), None));
        }
        if code == 401 || body["paired"].as_bool() != Some(true) {
            self.clear_continuity(id, generation)?;
            return Ok(HostHealth::new(
                id,
                "revoked",
                Some("This device pairing was revoked on the remote server.".into()),
                None,
            ));
        }
        let observed = body["workspaceId"].as_str().unwrap_or("").to_owned();
        if observed != *id {
            self.with_continuity(id, generation, |state| {
                *state = Some(Continuity::Mismatch {
                    observed: observed.clone(),
                });
            })?;
            return Ok(mismatch_health(host, observed));
        }
        let mismatch = self.with_continuity(id, generation, |state| {
            if let Some(Continuity::Mismatch { observed }) = state {
                return Some(observed.clone());
            }
            *state = Some(Continuity::Verified {
                origin: host.origin.clone(),
            });
            None
        })?;
        if let Some(observed) = mismatch {
            return Ok(mismatch_health(host, observed));
        }
        Ok(HostHealth::new(id, "online", None, Some(observed)))
    }
}

fn mismatch_health(host: &StoredHost, observed: String) -> HostHealth {
    let error = format!(
        "Blocked: {} served workspace `{observed}` instead of `{}`. Remove and pair again explicitly.",
        host.origin, host.workspace_id
    );
    HostHealth::new(
        &host.workspace_id,
        "mismatch",
        Some(error),
        (!observed.is_empty()).then_some(observed),
    )
}
