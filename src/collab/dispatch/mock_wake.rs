//! The wake half of the dispatcher's mock runtime (beside
//! `mock_runtime.rs`): the one [`MockRuntime`] also plays the [`WakeProc`]
//! seam — wake terminals set by hand, launch and kill faults injected, every
//! call recorded — so scheduler tests never speak to `hc`.

use super::mock_runtime::MockRuntime;
use crate::collab::dispatch::wake_runtime::{LaunchFailure, WakeLaunch, WakeProc, WakeTermFacts};
use anyhow::{bail, Result};
use std::collections::BTreeMap;

/// One mock wake terminal: live until a test or the scheduler finishes it.
#[derive(Clone, Debug, Default)]
pub(super) struct MockTerm {
    pub(super) live: bool,
    pub(super) exit_code: Option<i64>,
    pub(super) signal: Option<i32>,
    pub(super) reason: Option<String>,
    pub(super) labels: BTreeMap<String, String>,
    pub(super) output: String,
    pub(super) finished_ms: Option<u64>,
}

impl MockRuntime {
    /// Finishes a wake terminal by hand; the scheduler's next tick observes it.
    pub(super) fn finish_terminal(&self, name: &str, exit_code: Option<i64>, reason: &str) {
        self.finish_terminal_at(name, exit_code, reason, 1_500);
    }

    /// Finishes a wake terminal at a given wall-clock millisecond, so tests
    /// can place its end before or after a deadline.
    pub(super) fn finish_terminal_at(
        &self,
        name: &str,
        exit_code: Option<i64>,
        reason: &str,
        finished_ms: u64,
    ) {
        if let Some(term) = self.terms.borrow_mut().get_mut(name) {
            term.live = false;
            term.exit_code = exit_code;
            term.reason = Some(reason.to_owned());
            term.finished_ms = Some(finished_ms);
        }
    }

    pub(super) fn write_output(&self, name: &str, output: &str) {
        if let Some(term) = self.terms.borrow_mut().get_mut(name) {
            term.output = output.to_owned();
        }
    }

    /// Makes `terminal.run` for this name fail, as a refused launch does.
    pub(super) fn refuse_launch(&self, name: &str) {
        self.refused_launches.borrow_mut().insert(name.to_owned());
    }

    /// Clears the refusal, as the refusal's cause going away does.
    pub(super) fn allow_launches(&self, name: &str) {
        self.refused_launches.borrow_mut().remove(name);
    }

    /// Makes `terminal.run` report no outcome: hc may have started it, and
    /// the call is recorded, but no terminal is created.
    pub(super) fn unconfirm_launch(&self, name: &str) {
        self.unconfirmed_launches
            .borrow_mut()
            .insert(name.to_owned());
    }

    /// Makes `terminal.run` start the terminal and then lose the reply, as
    /// hc closing the connection after the request was written does.
    pub(super) fn lose_launch_reply(&self, name: &str) {
        self.lost_reply_launches.borrow_mut().insert(
            name.to_owned(),
            "core closed the connection without a response".into(),
        );
    }

    /// Makes `terminal.run` start the terminal and then answer a persistence
    /// error, as herdr-core's post-start flush failure does.
    pub(super) fn flush_fail_launch(&self, name: &str) {
        self.lost_reply_launches.borrow_mut().insert(
            name.to_owned(),
            "hc rejected request: {\"kind\":\"unavailable\"}: cannot save terminals".into(),
        );
    }

    /// Makes `terminal.run` fail before reaching hc: nothing started.
    pub(super) fn unreachable_launch(&self, name: &str) {
        self.unreachable_launches
            .borrow_mut()
            .insert(name.to_owned());
    }

    /// Clears the unreachable knob, as hc coming back does.
    pub(super) fn reachable_launch(&self, name: &str) {
        self.unreachable_launches.borrow_mut().remove(name);
    }

    /// Makes `terminal.kill` fail until `allow_kills` clears it.
    pub(super) fn fail_kills(&self, name: &str) {
        self.failing_kills.borrow_mut().insert(name.to_owned());
    }

    /// Makes `terminal.kill` take effect and then lose its reply.
    pub(super) fn fail_kill_reply(&self, name: &str) {
        self.failing_kill_replies
            .borrow_mut()
            .insert(name.to_owned());
    }

    /// Makes `terminal.rm` fail, leaving a finished terminal behind.
    pub(super) fn fail_removes(&self, name: &str) {
        self.failing_removes.borrow_mut().insert(name.to_owned());
    }

    /// Makes observing this terminal fail, as an hc error does; a lookup of
    /// another terminal still succeeds.
    pub(super) fn fail_facts(&self, name: &str) {
        self.failing_facts.borrow_mut().insert(name.to_owned());
    }

    pub(super) fn allow_facts(&self, name: &str) {
        self.failing_facts.borrow_mut().remove(name);
    }

    pub(super) fn allow_kills(&self, name: &str) {
        self.failing_kills.borrow_mut().remove(name);
    }

    pub(super) fn allow_removes(&self, name: &str) {
        self.failing_removes.borrow_mut().remove(name);
    }

    pub(super) fn drop_terminal(&self, name: &str) {
        self.terms.borrow_mut().remove(name);
    }

    fn facts_of(&self, name: &str, term: &MockTerm) -> WakeTermFacts {
        WakeTermFacts {
            // The mock cannot report an hc address: it keeps the name path.
            address: None,
            name: name.to_owned(),
            labels: term.labels.clone(),
            live: term.live,
            exit_code: term.exit_code,
            signal: term.signal,
            reason: term.reason.clone(),
            finished_ms: term.finished_ms,
        }
    }
}

impl WakeProc for MockRuntime {
    fn start(&self, launch: &WakeLaunch) -> std::result::Result<(), LaunchFailure> {
        self.record(format!("wake-launch:{}", launch.name));
        if self.refused_launches.borrow().contains(&launch.name) {
            return Err(LaunchFailure::Refused(
                "the mock refuses this launch".into(),
            ));
        }
        if self.unconfirmed_launches.borrow().contains(&launch.name) {
            return Err(LaunchFailure::Unconfirmed(
                "the mock never confirmed this launch".into(),
            ));
        }
        if self.unreachable_launches.borrow().contains(&launch.name) {
            return Err(LaunchFailure::Unreachable(
                "the mock could not be reached".into(),
            ));
        }
        let started = MockTerm {
            live: true,
            labels: launch.labels.clone(),
            ..MockTerm::default()
        };
        if let Some(reason) = self.lost_reply_launches.borrow().get(&launch.name).cloned() {
            // The terminal started; only the answer was lost.
            self.terms.borrow_mut().insert(launch.name.clone(), started);
            return Err(LaunchFailure::Unconfirmed(reason));
        }
        self.terms.borrow_mut().insert(launch.name.clone(), started);
        Ok(())
    }

    fn facts(&self, name: &str) -> Result<Option<WakeTermFacts>> {
        if self.failing_facts.borrow().contains(name) {
            bail!("the mock cannot observe {name}");
        }
        Ok(self
            .terms
            .borrow()
            .get(name)
            .map(|term| self.facts_of(name, term)))
    }

    fn output(&self, term: &WakeTermFacts) -> Result<Option<String>> {
        Ok(self
            .terms
            .borrow()
            .get(&term.name)
            .map(|term| term.output.clone()))
    }

    fn kill(&self, term: &WakeTermFacts) -> Result<()> {
        let name = &term.name;
        self.record(format!("wake-kill:{name}"));
        if self.failing_kills.borrow().contains(name) {
            bail!("the mock cannot kill {name}");
        }
        if let Some(term) = self.terms.borrow_mut().get_mut(name) {
            if term.live {
                term.live = false;
                term.reason = Some("killed".into());
                term.signal = Some(9);
            }
        }
        if self.failing_kill_replies.borrow().contains(name) {
            bail!("the kill landed but its reply was lost");
        }
        Ok(())
    }

    fn remove(&self, term: &WakeTermFacts) -> Result<()> {
        let name = &term.name;
        self.record(format!("wake-rm:{name}"));
        if self.failing_removes.borrow().contains(name) {
            bail!("the mock cannot remove {name}");
        }
        if self.terms.borrow().get(name).is_some_and(|term| term.live) {
            bail!("{name} is still running");
        }
        if self.terms.borrow_mut().remove(name).is_none() {
            bail!("no terminal {name}");
        }
        Ok(())
    }

    fn wake_terminals(&self) -> Result<Vec<WakeTermFacts>> {
        Ok(self
            .terms
            .borrow()
            .iter()
            .filter(|(_, term)| term.labels.contains_key("tearoom.wake.project"))
            .map(|(name, term)| self.facts_of(name, term))
            .collect())
    }
}
