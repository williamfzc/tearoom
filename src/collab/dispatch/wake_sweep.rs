//! The sweep (docs/architecture/wakes.md): stop wake terminals nobody owns.
//! A wake terminal may live only while an unfinished run row of an open wake
//! claims its occurrence — reporting an outcome never ends the
//! responsibility to stop what the occurrence started, so a terminal whose
//! row already settled is still killed here, at every start and at least
//! every ten seconds. One `terminal.list` per sweep, workspace-scoped; a
//! Project whose evaluation failed this tick is left for a tick that can see
//! its projection. An orphan the sweep has observed live holds the service
//! until a later successful list shows it no longer live — an OK reply to a
//! kill does not confirm the process has exited.

use super::wake_runtime::WakeProc;
use super::wake_sync::WakeScheduler;
use crate::store::Store;
use anyhow::Result;
use std::collections::BTreeSet;

/// How often the sweep runs while the service is up.
pub(super) const SWEEP_EVERY_MS: u64 = 10_000;

impl WakeScheduler {
    /// Whether this tick owes a sweep: at a start, then on the interval.
    pub(super) fn sweep_due(&self, now_ms: u64) -> bool {
        self.last_sweep
            .is_none_or(|last| now_ms.saturating_sub(last) >= SWEEP_EVERY_MS)
    }

    /// The sweep itself: one list of this workspace's wake terminals, each
    /// matched against the row that claims its occurrence. A claiming row's
    /// own flow owns the terminal; an unclaimed one is killed if live and
    /// removed if finished, and nothing is recorded — its outcome was
    /// already reported. A terminal seen live stays an orphan — by address —
    /// until a later successful list shows it no longer live; the set holds
    /// the service meanwhile. A failing lookup, kill, or removal is kept for
    /// the error report while the sweep goes on with the other terminals.
    pub(super) fn sweep(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        now_ms: u64,
        failed: &BTreeSet<String>,
    ) -> Result<()> {
        self.last_sweep = Some(now_ms);
        let mut first = None;
        let mut observed_live = BTreeSet::new();
        for term in proc.wake_terminals()? {
            let Some((project, wake_seq, occurrence)) = term.wake_claim() else {
                continue;
            };
            // Without this tick's projection the sweep cannot know whether
            // the wake closed: the project's terminals are left to a good tick.
            if failed.contains(&project) {
                continue;
            }
            let claimed = match store.unfinished_wake_run_claiming(&project, wake_seq, occurrence) {
                Ok(claimed) => claimed,
                Err(error) => {
                    first.get_or_insert(error);
                    continue;
                }
            };
            if claimed.is_some() {
                continue; // the row's own flow owns this terminal
            }
            if term.live {
                observed_live.insert(term.target().to_owned());
                if let Err(error) = proc.kill(&term) {
                    first.get_or_insert(error);
                }
            } else if let Err(error) = proc.remove(&term) {
                first.get_or_insert(error);
            }
        }
        // Only a later successful list retires an orphan: this list is the
        // one that observed them, so they all stay outstanding for now.
        self.orphans = observed_live;
        first.map_or(Ok(()), Err)
    }
}
