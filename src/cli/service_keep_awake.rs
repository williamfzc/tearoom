//! Holds a macOS idle-sleep assertion while local service work is actively running.
//! Owned by `tearoom __service` so CLI and desktop runs share one process-bound lifecycle.

use crate::store::Store;
use anyhow::Result;

pub(super) trait PowerBackend {
    fn acquire(&mut self) -> Result<u32, String>;
    fn release(&mut self, id: u32);
}

pub(super) struct KeepAwake<B: PowerBackend = SystemPower> {
    backend: B,
    assertion: Option<u32>,
    last_error: Option<String>,
}

impl KeepAwake<SystemPower> {
    pub(super) fn system() -> Self {
        Self::new(SystemPower)
    }

    /// Holds idle-sleep prevention only while Workers, Wake commands, or unacknowledged
    /// non-attention Bot inbox items are active (never for resting sessions or future cron).
    pub(super) fn sync(
        &mut self,
        store: &Store,
        has_workers: bool,
        has_running_wake: bool,
    ) -> Result<()> {
        let has_pending_mail = store
            .bot_mailboxes(None)?
            .iter()
            .any(|row| row.member && row.unread > 0 && row.attention.is_empty());
        if let Some(err) = self.set(has_workers || has_running_wake || has_pending_mail) {
            super::append_log("WARN", &format!("keep-awake: {err}"));
        }
        Ok(())
    }
}

impl<B: PowerBackend> KeepAwake<B> {
    #[cfg(test)]
    fn new_for_test(backend: B) -> Self {
        Self::new(backend)
    }

    fn new(backend: B) -> Self {
        Self {
            backend,
            assertion: None,
            last_error: None,
        }
    }

    /// Updates the assertion state, returning a deduplicated error message once
    /// per distinct acquire failure so the 500 ms pump loop never spams logs.
    pub(super) fn set(&mut self, hold: bool) -> Option<String> {
        match (hold, self.assertion) {
            (true, None) => match self.backend.acquire() {
                Ok(id) => {
                    self.assertion = Some(id);
                    self.last_error = None;
                    None
                }
                Err(msg) => {
                    if self.last_error.as_deref() == Some(msg.as_str()) {
                        None
                    } else {
                        self.last_error = Some(msg.clone());
                        Some(msg)
                    }
                }
            },
            (false, Some(id)) => {
                self.assertion = None;
                self.last_error = None;
                self.backend.release(id);
                None
            }
            (false, None) => {
                self.last_error = None;
                None
            }
            (true, Some(_)) => None,
        }
    }
}

impl<B: PowerBackend> Drop for KeepAwake<B> {
    fn drop(&mut self) {
        if let Some(id) = self.assertion.take() {
            self.backend.release(id);
        }
    }
}

pub(super) struct SystemPower;

#[cfg(target_os = "macos")]
impl PowerBackend for SystemPower {
    fn acquire(&mut self) -> Result<u32, String> {
        macos::acquire()
    }

    fn release(&mut self, id: u32) {
        macos::release(id);
    }
}

#[cfg(not(target_os = "macos"))]
impl PowerBackend for SystemPower {
    fn acquire(&mut self) -> Result<u32, String> {
        Ok(0)
    }

    fn release(&mut self, _id: u32) {}
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{c_char, c_void};

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPMAssertionCreateWithName(
            assertion_type: *const c_void,
            level: u32,
            name: *const c_void,
            assertion_id: *mut u32,
        ) -> i32;
        fn IOPMAssertionRelease(assertion_id: u32) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    const ASSERTION_LEVEL_ON: u32 = 255;
    const UTF8: u32 = 0x0800_0100;

    /// Prevents idle system sleep while allowing the display to sleep.
    /// macOS automatically releases the assertion if this process exits or crashes.
    pub(super) fn acquire() -> Result<u32, String> {
        unsafe {
            let kind = CFStringCreateWithCString(
                std::ptr::null(),
                c"PreventUserIdleSystemSleep".as_ptr(),
                UTF8,
            );
            let reason = CFStringCreateWithCString(
                std::ptr::null(),
                c"Tearoom keeps this Mac awake while local Bots or Workers are running".as_ptr(),
                UTF8,
            );
            let mut id = 0;
            let result = if kind.is_null() || reason.is_null() {
                -1
            } else {
                IOPMAssertionCreateWithName(kind, ASSERTION_LEVEL_ON, reason, &mut id)
            };
            for value in [kind, reason] {
                if !value.is_null() {
                    CFRelease(value);
                }
            }
            if result == 0 {
                Ok(id)
            } else {
                Err(format!("macOS refused the keep-awake assertion ({result})"))
            }
        }
    }

    pub(super) fn release(id: u32) {
        unsafe {
            IOPMAssertionRelease(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone, Default)]
    struct FakeState {
        acquires: usize,
        releases: Vec<u32>,
        next_error: Option<String>,
        next_id: u32,
    }

    struct FakeBackend(Rc<RefCell<FakeState>>);

    impl PowerBackend for FakeBackend {
        fn acquire(&mut self) -> Result<u32, String> {
            let mut state = self.0.borrow_mut();
            state.acquires += 1;
            if let Some(err) = state.next_error.clone() {
                return Err(err);
            }
            state.next_id += 1;
            Ok(state.next_id)
        }

        fn release(&mut self, id: u32) {
            self.0.borrow_mut().releases.push(id);
        }
    }

    #[test]
    fn set_is_idempotent_and_drop_releases_held_assertion() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        {
            let mut keep_awake = KeepAwake::new_for_test(FakeBackend(Rc::clone(&state)));
            assert_eq!(keep_awake.set(false), None);
            assert_eq!(state.borrow().acquires, 0);

            assert_eq!(keep_awake.set(true), None);
            assert_eq!(keep_awake.set(true), None);
            assert_eq!(state.borrow().acquires, 1);

            assert_eq!(keep_awake.set(false), None);
            assert_eq!(keep_awake.set(false), None);
            assert_eq!(state.borrow().releases, vec![1]);

            assert_eq!(keep_awake.set(true), None);
            assert_eq!(state.borrow().acquires, 2);
        }
        assert_eq!(state.borrow().releases, vec![1, 2]);
    }

    #[test]
    fn acquire_errors_deduplicate_until_changed_or_recovered() {
        let state = Rc::new(RefCell::new(FakeState {
            next_error: Some("boom".into()),
            ..FakeState::default()
        }));
        let mut keep_awake = KeepAwake::new_for_test(FakeBackend(Rc::clone(&state)));
        assert_eq!(keep_awake.set(true).as_deref(), Some("boom"));
        assert_eq!(keep_awake.set(true), None);
        state.borrow_mut().next_error = Some("other".into());
        assert_eq!(keep_awake.set(true).as_deref(), Some("other"));
        state.borrow_mut().next_error = None;
        assert_eq!(keep_awake.set(true), None);
        assert_eq!(keep_awake.set(false), None);
        assert_eq!(state.borrow().releases, vec![1]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_power_assertion_acquires_and_releases() {
        let mut keep_awake = KeepAwake::system();
        assert_eq!(keep_awake.set(true), None);
        assert_eq!(keep_awake.set(false), None);
    }
}
