//! The `hc` implementation of the wake process seam
//! (docs/architecture/wakes.md): `HcRuntime` answers [`WakeProc`] over the
//! pinned herdr-core terminal verbs — `terminal.run` with `no_parent` and the
//! wake labels, `get`, `read`, `kill`, `rm`, and `list` by label — so the
//! scheduler never speaks to `hc` itself. Every action after an observation
//! is sent to the observed terminal's address (`t7`), which hc pins to that
//! terminal forever; a name would resolve to whoever holds it now.

use super::wake_runtime::{LaunchFailure, WakeLaunch, WakeProc, WakeTermFacts};
use crate::collab::runtime::HcRuntime;
use crate::hc::HcError;
use anyhow::Result;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

impl WakeProc for HcRuntime {
    fn start(&self, launch: &WakeLaunch) -> std::result::Result<(), LaunchFailure> {
        let env: Map<String, Value> = launch
            .env
            .iter()
            .cloned()
            .map(|(key, value)| (key, Value::String(value)))
            .collect();
        let mut params = json!({
            "argv": launch.argv,
            "cwd": launch.cwd,
            "env": env,
            "name": launch.name,
            "labels": launch.labels,
            "no_parent": true,
        });
        if let Some(workspace) = &self.workspace_label {
            params["labels"]["tearoom.workspace"] = json!(workspace);
        }
        self.client
            .call("terminal.run", params, self.timeout)
            .map_err(launch_failure)
            .map(|_| ())
    }

    fn facts(&self, name: &str) -> Result<Option<WakeTermFacts>> {
        match self
            .client
            .call_existing("terminal.get", json!({"terminal": name}), self.timeout)
        {
            Ok(term) => Ok(Some(term_facts(&term))),
            Err(error) if error.is_not_found() => Ok(None),
            // hc being unreachable is not a lost command; the tick retries.
            Err(error) => Err(error.into()),
        }
    }

    fn output(&self, term: &WakeTermFacts) -> Result<Option<String>> {
        let read = json!({"terminal": term.target(), "lines": 1000});
        match self
            .client
            .call_existing("terminal.read", read, self.timeout)
        {
            Ok(text) => Ok(Some(text["text"].as_str().unwrap_or_default().to_owned())),
            Err(error) if error.is_not_found() => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn kill(&self, term: &WakeTermFacts) -> Result<()> {
        match self.client.call_existing(
            "terminal.kill",
            json!({"terminal": term.target()}),
            self.timeout,
        ) {
            Ok(_) => Ok(()),
            // The exact terminal is already gone: a kill has nothing to do.
            Err(error) if error.is_not_found() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn remove(&self, term: &WakeTermFacts) -> Result<()> {
        match self.client.call_existing(
            "terminal.rm",
            json!({"terminal": term.target()}),
            self.timeout,
        ) {
            Ok(_) => Ok(()),
            // Already gone: the removal is complete.
            Err(error) if error.is_not_found() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn wake_terminals(&self) -> Result<Vec<WakeTermFacts>> {
        let mut labels = BTreeMap::new();
        if let Some(workspace) = &self.workspace_label {
            labels.insert("tearoom.workspace".to_owned(), workspace.clone());
        }
        let listed = self.client.call_existing(
            "terminal.list",
            json!({"all": true, "labels": labels}),
            self.timeout,
        )?;
        let mut terms = Vec::new();
        // One list per sweep; the list carries each terminal's labels. One
        // that left its wake project label out is fetched before it counts.
        for term in listed["terminals"].as_array().cloned().unwrap_or_default() {
            let labeled = term["labels"].get("tearoom.wake.project").is_some();
            let partial = !labeled && term["labels"].get("tearoom.wake.seq").is_some();
            let term = if partial {
                self.client
                    .call_existing(
                        "terminal.get",
                        json!({"terminal": term["address"]}),
                        self.timeout,
                    )
                    .unwrap_or(term)
            } else {
                term
            };
            if term["labels"].get("tearoom.wake.project").is_some() {
                terms.push(term_facts(&term));
            }
        }
        Ok(terms)
    }
}

/// Which launch failures prove what. Only a provable non-start is a
/// refusal: hc's own parameter-level refusals — answered before `start`
/// could create a terminal — and the client-side failures that can never
/// succeed. A `Connect` or `Startup` error proves the request never reached
/// hc. Everything else — `Submission`, `Response`, `Protocol` (a request
/// written and then EOF, bad JSON, or a missing result), and any `Remote`
/// answer that can follow an already-created terminal — leaves the fate
/// unknown and is never resent blindly: herdr-core runs its persistence
/// flush after the terminal starts and answers `unavailable` or an internal
/// error when that flush fails (pinned 7edc5df, `api/run.rs`, `runtime.rs`).
fn launch_failure(error: HcError) -> LaunchFailure {
    let reason = error.to_string();
    match error {
        HcError::Configuration(_) | HcError::Unsupported => LaunchFailure::Refused(reason),
        HcError::Connect(_) | HcError::Startup(_) => LaunchFailure::Unreachable(reason),
        HcError::Remote(ref answer) if parameter_refusal(answer) => LaunchFailure::Refused(reason),
        HcError::Submission(_)
        | HcError::Response(_)
        | HcError::Protocol(_)
        | HcError::Remote(_) => LaunchFailure::Unconfirmed(reason),
    }
}

/// Whether hc rejected the request's parameters before a terminal could
/// exist: `terminal.run` answers `invalid_params` (bad argv/size) and
/// `invalid_template` (an unloadable template named first in argv) before
/// `start` runs, while `unavailable` and `internal` can follow a created
/// terminal's persistence flush.
fn parameter_refusal(answer: &Value) -> bool {
    matches!(
        answer["data"]["kind"].as_str(),
        Some("invalid_params") | Some("invalid_template")
    )
}

fn term_facts(term: &Value) -> WakeTermFacts {
    WakeTermFacts {
        address: term["address"].as_str().map(str::to_owned),
        name: term["name"].as_str().unwrap_or_default().to_owned(),
        labels: term["labels"]
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        live: term["state"].as_str() == Some("live"),
        exit_code: term["exit_code"].as_i64(),
        signal: term["signal"].as_i64().map(|signal| signal as i32),
        reason: term["reason"].as_str().map(str::to_owned),
        finished_ms: term["finished_ms"].as_u64(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(error: HcError) -> bool {
        matches!(launch_failure(error), LaunchFailure::Refused(_))
    }

    #[test]
    fn only_a_provable_non_start_is_a_refusal() {
        // Client-side failures that can never succeed, and hc's own
        // parameter-level refusals, answered before a terminal could exist.
        assert!(refused(HcError::Configuration("bad socket".into())));
        assert!(refused(HcError::Unsupported));
        assert!(refused(HcError::Remote(serde_json::json!({
            "code": -32602, "message": "give argv or line, not both",
            "data": {"kind": "invalid_params"}
        }))));
        assert!(refused(HcError::Remote(serde_json::json!({
            "code": -32000, "message": "template: parse error",
            "data": {"kind": "invalid_template"}
        }))));
        // The request never reached hc.
        assert!(matches!(
            launch_failure(HcError::Connect(std::io::Error::other("refused"))),
            LaunchFailure::Unreachable(_)
        ));
        assert!(matches!(
            launch_failure(HcError::Startup("hc ls exited".into())),
            LaunchFailure::Unreachable(_)
        ));
    }

    #[test]
    fn an_answer_that_can_follow_a_started_terminal_is_unconfirmed() {
        // A request written and then EOF, bad JSON, or a missing result.
        assert!(matches!(
            launch_failure(HcError::Protocol(
                "core closed the connection without a response".into()
            )),
            LaunchFailure::Unconfirmed(_)
        ));
        // herdr-core flushes its persistence after the terminal starts: the
        // `unavailable` and internal answers it can then return prove nothing.
        for kind in ["unavailable", "internal"] {
            assert!(
                matches!(
                    launch_failure(HcError::Remote(serde_json::json!({
                        "code": -32000, "message": "cannot save terminals",
                        "data": {"kind": kind}
                    }))),
                    LaunchFailure::Unconfirmed(_)
                ),
                "{kind} after a created terminal is not a refusal"
            );
        }
        assert!(matches!(
            launch_failure(HcError::Submission(std::io::Error::other("broken pipe"))),
            LaunchFailure::Unconfirmed(_)
        ));
        assert!(matches!(
            launch_failure(HcError::Response(std::io::Error::other("timed out"))),
            LaunchFailure::Unconfirmed(_)
        ));
    }
}
