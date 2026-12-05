//! In-memory hc command state for the Wake scheduler's deterministic tests.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct MockRuntime {
    pub(super) calls: RefCell<Vec<String>>,
    pub(super) terms: RefCell<BTreeMap<String, super::mock_wake::MockTerm>>,
    pub(super) refused_launches: RefCell<BTreeSet<String>>,
    pub(super) unconfirmed_launches: RefCell<BTreeSet<String>>,
    /// Launches that started the terminal and then lost the reply, as an EOF
    /// or a failed persistence flush after a successful start does.
    pub(super) lost_reply_launches: RefCell<BTreeMap<String, String>>,
    pub(super) unreachable_launches: RefCell<BTreeSet<String>>,
    /// Kills that took effect but whose reply failed.
    pub(super) failing_kill_replies: RefCell<BTreeSet<String>>,
    pub(super) failing_kills: RefCell<BTreeSet<String>>,
    pub(super) failing_removes: RefCell<BTreeSet<String>>,
    /// Terminals whose observation fails, as an hc error does.
    pub(super) failing_facts: RefCell<BTreeSet<String>>,
}

impl MockRuntime {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn record(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}
