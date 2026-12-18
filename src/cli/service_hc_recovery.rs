//! Supervisor state machine for `hc` crash recovery.
use crate::collab::dispatch::WakeScheduler;
use crate::collab::inbox::InboxPump;
use crate::collab::runtime::HcRuntime;
use crate::collab::worker_pump::WorkerPump;
use crate::hc::HcClient;
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(super) const MAX_RECOVERY_ATTEMPTS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum HcHealth {
    Healthy,
    Recovering {
        attempt: u32,
        next_retry_at: Instant,
        last_error: String,
    },
    Reconciling,
    Tripped {
        reason: String,
    },
}

impl HcHealth {
    pub(super) fn is_tripped(&self) -> bool {
        matches!(self, Self::Tripped { .. })
    }

    pub(super) fn enter_recovering(&mut self, error: String, now: Instant) {
        *self = Self::Recovering {
            attempt: 1,
            next_retry_at: now,
            last_error: error,
        };
    }

    pub(super) fn reset_to_recovering(&mut self, now: Instant) {
        self.enter_recovering(String::new(), now);
    }

    pub(super) fn record_retry_failure(&mut self, error: String, now: Instant) {
        let current = match self {
            Self::Recovering { attempt, .. } => *attempt,
            _ => 1,
        };
        if current >= MAX_RECOVERY_ATTEMPTS {
            *self = Self::Tripped { reason: error };
        } else {
            let attempt = current + 1;
            *self = Self::Recovering {
                attempt,
                next_retry_at: now + backoff_for(attempt),
                last_error: error,
            };
        }
    }

    pub(super) fn status_json(&self) -> Value {
        match self {
            Self::Healthy => json!({"state": "healthy"}),
            Self::Recovering {
                attempt,
                last_error,
                ..
            } => json!({
                "state": "recovering", "attempt": attempt,
                "max_attempts": MAX_RECOVERY_ATTEMPTS, "last_error": last_error,
            }),
            Self::Reconciling => json!({"state": "reconciling"}),
            Self::Tripped { reason } => json!({"state": "tripped", "reason": reason}),
        }
    }

    pub(super) fn step_recovery(&mut self, client: &HcClient, now: Instant) {
        let Self::Recovering { next_retry_at, .. } = self else {
            return;
        };
        if now < *next_retry_at {
            return;
        }
        if client
            .call_existing("server.status", json!({}), Duration::from_secs(1))
            .is_ok()
        {
            *self = Self::Reconciling;
            return;
        }
        match client
            .start(Duration::from_secs(3))
            .and_then(|()| client.call_existing("server.status", json!({}), Duration::from_secs(1)))
        {
            Ok(_) => *self = Self::Reconciling,
            Err(err) => self.record_retry_failure(err.to_string(), Instant::now()),
        }
    }
}

pub(super) fn enter_recovering_on_unreachable(
    hc_health: &mut HcHealth,
    ws: &mut super::WorkspaceEntry,
    error: &anyhow::Error,
) -> bool {
    if !crate::hc::is_hc_unreachable(error) {
        return false;
    }
    hc_health.enter_recovering(error.to_string(), Instant::now());
    let detail = format!("hc unreachable; recovering: {error:#}");
    ws.error = detail.clone();
    super::append_log("WARN", &detail);
    true
}

/// Advance `Recovering`/`Reconciling`/`Tripped` states; returns `Ok(true)`
/// only when `Healthy` and normal pump ticks may execute.
pub(super) fn advance_recovery_gate(
    state: &mut super::ServiceState,
    hc_health: &mut HcHealth,
    runtime: &HcRuntime,
    store: &Store,
    workers: &mut WorkerPump,
    wakes: &mut WakeScheduler,
    inbox: &mut InboxPump,
) -> Result<bool> {
    let Some(ws) = state.workspace.as_mut() else {
        return Ok(false);
    };
    match hc_health {
        HcHealth::Healthy => Ok(true),
        HcHealth::Tripped { .. } => Ok(false),
        HcHealth::Recovering { .. } => {
            hc_health.step_recovery(&runtime.client, Instant::now());
            if let HcHealth::Tripped { reason } = hc_health {
                let detail = format!("hc recovery tripped: {reason}");
                ws.error = detail.clone();
                super::append_log("ERROR", &detail);
                let _ = super::write_state(state);
            } else if matches!(hc_health, HcHealth::Reconciling) {
                super::append_log("INFO", "hc recovered; starting reconciliation");
            }
            Ok(false)
        }
        HcHealth::Reconciling => {
            let owner_label = ws.owner_label.clone();
            match super::reconcile::reconcile_after_hc_restart(
                store,
                runtime,
                &owner_label,
                workers,
                wakes,
                inbox,
                chrono::Utc::now(),
            ) {
                Ok(()) => {
                    *hc_health = HcHealth::Healthy;
                    ws.error.clear();
                    super::append_log("INFO", "hc reconciliation complete");
                    let _ = super::write_state(state);
                    Ok(false)
                }
                Err(error) => {
                    if enter_recovering_on_unreachable(hc_health, ws, &error) {
                        let _ = super::write_state(state);
                        return Ok(false);
                    }
                    Err(error)
                }
            }
        }
    }
}

pub(super) fn backoff_for(attempt: u32) -> Duration {
    match attempt {
        0 | 1 => Duration::from_secs(0),
        n => Duration::from_secs(1u64 << (n - 2).min(3)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hc_health_transitions_and_trip_reset() {
        let now = Instant::now();
        let mut h = HcHealth::Healthy;
        h.enter_recovering("connect refused".into(), now);
        assert!(matches!(h, HcHealth::Recovering { attempt: 1, .. }));

        for expected in 2..=MAX_RECOVERY_ATTEMPTS {
            h.record_retry_failure("still down".into(), now);
            assert!(matches!(h, HcHealth::Recovering { attempt, .. } if attempt == expected));
        }
        h.record_retry_failure("final outage".into(), now);
        assert!(h.is_tripped());
        assert_eq!(h.status_json()["state"], "tripped");

        // Only explicit reset leaves Tripped.
        h.reset_to_recovering(now);
        assert!(matches!(h, HcHealth::Recovering { attempt: 1, .. }));
        assert_eq!(backoff_for(1), Duration::from_secs(0));
        assert_eq!(backoff_for(2), Duration::from_secs(1));
        assert_eq!(backoff_for(5), Duration::from_secs(8));
    }
}
