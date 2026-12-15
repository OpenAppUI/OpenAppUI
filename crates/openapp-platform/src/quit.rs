//! Synchronous app quit policy and native query/commit lifecycle.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Identifies a command, last-window close or operating-system session attempt.
/// [`QuitPolicy::Decide`] receives this reason before windows or application scopes are retired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitReason {
    /// An application command, menu, Dock or unmarked native quit.
    Command,
    /// The last application content window is closing.
    LastWindow,
    /// The operating system is ending the user session.
    SessionTermination,
}

/// The synchronous result of a [`QuitPolicy`] query while application windows remain alive.
/// Cancelling keeps the app usable; allowing permits the matching lifecycle commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QuitDecision {
    /// Permit this attempt.
    Allow,
    /// Cancel this attempt; confirmation or saving can request a fresh attempt.
    Cancel,
}

/// App-wide policy consulted before a quit attempt can retire windows or application scopes.
/// [`Self::Decide`] can cancel this attempt so saving or confirmation can request a fresh one.
#[derive(Clone, Default)]
#[non_exhaustive]
pub enum QuitPolicy {
    /// Permit quit attempts without an application query.
    #[default]
    Allow,
    /// Decide synchronously while windows and application scopes remain alive.
    Decide(Rc<dyn Fn(QuitReason) -> QuitDecision>),
}
impl std::fmt::Debug for QuitPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Allow => "QuitPolicy::Allow",
            Self::Decide(_) => "QuitPolicy::Decide(..)",
        })
    }
}
impl QuitPolicy {
    pub(crate) fn decide(&self, reason: QuitReason) -> QuitDecision {
        match self {
            Self::Allow => QuitDecision::Allow,
            Self::Decide(decide) => decide(reason),
        }
    }
}

/// The synchronous answer of a [`ClosePolicy`] while the window is still open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDecision {
    /// Close the window.
    Allow,
    /// Keep the window open, with its content; saving or confirmation can
    /// close it afterwards (`WindowHandle::close`).
    Cancel,
}

/// A window's own close veto, set with
/// [`WindowConfig::close_policy`](crate::WindowConfig::close_policy).
///
/// Asked when the user closes the window (its close button, the Close Window
/// menu item or its shortcut, on every host) — every window, the last one
/// included — before anything is torn down. `Cancel` keeps the window and its content alive, so a document
/// window can offer "save before closing". When the last application window
/// is allowed to close, that close is a quit: the app-wide [`QuitPolicy`] is
/// asked next ([`QuitReason::LastWindow`]). A close the app requests itself
/// (`WindowHandle::close`) and a committed quit are not asked again.
#[derive(Clone, Default)]
pub enum ClosePolicy {
    /// Close without asking (the default).
    #[default]
    Allow,
    /// Decide synchronously, given the window being closed.
    Decide(Rc<dyn Fn(crate::WindowId) -> CloseDecision>),
}
impl std::fmt::Debug for ClosePolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Allow => "ClosePolicy::Allow",
            Self::Decide(_) => "ClosePolicy::Decide(..)",
        })
    }
}
impl ClosePolicy {
    pub(crate) fn decide(&self, window: crate::WindowId) -> CloseDecision {
        match self {
            Self::Allow => CloseDecision::Allow,
            Self::Decide(decide) => decide(window),
        }
    }
}

/// Where a user's close request for one window goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UserClose {
    /// The window's close policy cancelled: nothing happens.
    Keep,
    /// The last application window: a quit attempt the app's quit policy decides.
    Quit,
    /// Close this window (the app's close hook still runs first).
    Close,
}

/// The one decision for a user's close request — the native close button, the
/// Close Window menu role's queued close and the headless harness's
/// `request_window_close` all route through it. The
/// window's own policy is asked first; an allowed close of the last
/// application window becomes a [`QuitReason::LastWindow`] quit attempt.
pub(crate) fn route_user_close(
    policy: &ClosePolicy,
    window: crate::WindowId,
    app_ending: bool,
) -> UserClose {
    if policy.decide(window) == CloseDecision::Cancel {
        UserClose::Keep
    } else if app_ending {
        UserClose::Quit
    } else {
        UserClose::Close
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Ready,
    Deciding,
    SessionPrepared,
    Committing,
    Committed,
}

pub(crate) struct Lifecycle {
    policy: QuitPolicy,
    phase: Cell<Phase>,
    final_teardown: RefCell<Option<Box<dyn FnOnce()>>>,
}
impl Lifecycle {
    pub(crate) fn new(policy: QuitPolicy, final_teardown: Option<Box<dyn FnOnce()>>) -> Self {
        Self {
            policy,
            phase: Cell::new(Phase::Ready),
            final_teardown: RefCell::new(final_teardown),
        }
    }
    pub(crate) fn dispatch_allowed(&self) -> bool {
        self.phase.get() == Phase::Ready
    }
    pub(crate) fn committed(&self) -> bool {
        self.phase.get() == Phase::Committed
    }
    #[cfg(test)]
    pub(crate) fn query(&self, reason: QuitReason, session: bool) -> QuitDecision {
        self.query_with(reason, session, |policy| policy.decide(reason))
    }
    pub(crate) fn query_with(
        &self,
        _reason: QuitReason,
        session: bool,
        decide: impl FnOnce(&QuitPolicy) -> QuitDecision,
    ) -> QuitDecision {
        if session && self.phase.get() == Phase::SessionPrepared {
            return QuitDecision::Allow;
        }
        if self.phase.get() != Phase::Ready {
            return QuitDecision::Cancel;
        }
        self.phase.set(Phase::Deciding);
        // Restore the phase on unwind; the native boundary may catch app panics.
        struct Restore<'a>(&'a Cell<Phase>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                if self.0.get() == Phase::Deciding {
                    self.0.set(Phase::Ready);
                }
            }
        }
        let restore = Restore(&self.phase);
        let decision = decide(&self.policy);
        self.phase.set(if decision == QuitDecision::Allow {
            if session {
                Phase::SessionPrepared
            } else {
                Phase::Committing
            }
        } else {
            Phase::Ready
        });
        drop(restore);
        decision
    }
    #[cfg(any(windows, test, feature = "__test-support"))]
    pub(crate) fn session_end(&self, committed: bool) -> bool {
        if self.phase.get() != Phase::SessionPrepared {
            return false;
        }
        self.phase.set(if committed {
            Phase::Committing
        } else {
            Phase::Ready
        });
        committed
    }
    pub(crate) fn finish(&self) {
        assert_eq!(self.phase.get(), Phase::Committing);
        // Latch before user code can re-enter. Final cleanup sees the live app scope.
        self.phase.set(Phase::Committed);
        let teardown = self.final_teardown.borrow_mut().take();
        if let Some(teardown) = teardown {
            teardown();
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum NativeRequest {
    Immediate(QuitReason),
    #[cfg(any(windows, test, feature = "__test-support"))]
    SessionQuery,
    #[cfg(any(windows, test, feature = "__test-support"))]
    SessionEnd(bool),
}
type NativeHandler = Rc<dyn Fn(NativeRequest) -> bool>;
thread_local! { static NATIVE_HANDLER: RefCell<Option<NativeHandler>> = const { RefCell::new(None) }; }
pub(crate) struct Registration {
    handler: NativeHandler,
}
impl Registration {
    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn install(handler: NativeHandler) -> Self {
        NATIVE_HANDLER.with(|slot| {
            assert!(
                slot.borrow().is_none(),
                "an application quit registration is already active"
            );
            *slot.borrow_mut() = Some(handler.clone());
        });
        Self { handler }
    }
}
impl Drop for Registration {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        let _ = NATIVE_HANDLER.try_with(|slot| {
            if slot
                .borrow()
                .as_ref()
                .is_some_and(|handler| Rc::ptr_eq(handler, &self.handler))
            {
                slot.borrow_mut().take();
                crate::app::clear_quit_requests();
            }
        });
    }
}
#[cfg(any(target_os = "macos", windows, test, feature = "__test-support"))]
pub(crate) fn native_request(request: NativeRequest) -> bool {
    let handler = NATIVE_HANDLER.with(|slot| slot.borrow().clone());
    // No live registration means no framework app to protect.
    handler.is_none_or(|handler| handler(request))
}

// The SDK kAEQuitReason parameter is optional. Ordinary quit events omit it.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn apple_event_reason(code: Option<u32>) -> QuitReason {
    match code {
        Some(code)
            if [
                u32::from_be_bytes(*b"quia"),
                u32::from_be_bytes(*b"shut"),
                u32::from_be_bytes(*b"rest"),
                u32::from_be_bytes(*b"rlgo"),
            ]
            .contains(&code) =>
        {
            QuitReason::SessionTermination
        }
        _ => QuitReason::Command,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_registration_can_drop_after_native_handler_tls_is_destroyed() {
        // Initialize the holder first: Rust destroys NATIVE_HANDLER before it,
        // so the retained registration is released during later TLS teardown.
        thread_local! {
            static LATE_REGISTRATION: RefCell<Option<Registration>> = const { RefCell::new(None) };
        }
        std::thread::spawn(|| {
            LATE_REGISTRATION.with(|_| {});
            let registration = Registration::install(Rc::new(|_| true));
            LATE_REGISTRATION.with(|holder| *holder.borrow_mut() = Some(registration));
        })
        .join()
        .expect("registration teardown must not panic or abort after its native TLS slot is gone");
    }
    #[test]
    fn session_query_cancel_retry_and_commit_preserve_final_once() {
        let queries = Rc::new(Cell::new(0));
        let finals = Rc::new(Cell::new(0));
        let (q, f) = (queries.clone(), finals.clone());
        let lifecycle = Lifecycle::new(
            QuitPolicy::Decide(Rc::new(move |reason| {
                assert_eq!(reason, QuitReason::SessionTermination);
                q.set(q.get() + 1);
                QuitDecision::Allow
            })),
            Some(Box::new(move || f.set(f.get() + 1))),
        );
        assert_eq!(
            lifecycle.query(QuitReason::SessionTermination, true),
            QuitDecision::Allow
        );
        assert!(!lifecycle.dispatch_allowed());
        assert_eq!(finals.get(), 0);
        assert_eq!(
            lifecycle.query(QuitReason::SessionTermination, true),
            QuitDecision::Allow
        );
        assert_eq!(queries.get(), 1);
        assert!(!lifecycle.session_end(false));
        assert!(lifecycle.dispatch_allowed());
        assert_eq!(finals.get(), 0);
        assert_eq!(
            lifecycle.query(QuitReason::SessionTermination, true),
            QuitDecision::Allow
        );
        assert!(lifecycle.session_end(true));
        lifecycle.finish();
        assert_eq!(queries.get(), 2);
        assert_eq!(finals.get(), 1);
        assert!(lifecycle.committed());
        assert!(!lifecycle.session_end(true));
    }
    #[test]
    fn policy_reentrancy_is_cancelled_and_an_unwound_query_can_retry() {
        let holder = Rc::new(RefCell::new(None::<Rc<Lifecycle>>));
        let h = holder.clone();
        let panic_first = Rc::new(Cell::new(true));
        let p = panic_first.clone();
        let lifecycle = Rc::new(Lifecycle::new(
            QuitPolicy::Decide(Rc::new(move |_| {
                let current = h.borrow().as_ref().unwrap().clone();
                assert_eq!(
                    current.query(QuitReason::Command, false),
                    QuitDecision::Cancel
                );
                assert!(!current.dispatch_allowed());
                if p.replace(false) {
                    panic!("cancelled native boundary panic");
                }
                QuitDecision::Allow
            })),
            None,
        ));
        *holder.borrow_mut() = Some(lifecycle.clone());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || lifecycle.query(QuitReason::Command, false)
        ))
        .is_err());
        assert!(lifecycle.dispatch_allowed());
        assert_eq!(
            lifecycle.query(QuitReason::Command, false),
            QuitDecision::Allow
        );
        lifecycle.finish();
        holder.borrow_mut().take();
    }
    #[test]
    fn veto_never_prepares_and_unpaired_session_end_is_ignored() {
        let lifecycle = Lifecycle::new(QuitPolicy::Decide(Rc::new(|_| QuitDecision::Cancel)), None);
        assert_eq!(
            lifecycle.query(QuitReason::SessionTermination, true),
            QuitDecision::Cancel
        );
        assert!(!lifecycle.session_end(true));
        assert!(lifecycle.dispatch_allowed());
    }
    #[test]
    fn quit_metadata_distinguishes_marked_session_events_from_commands() {
        for code in [None, Some(u32::from_be_bytes(*b"quit")), Some(0)] {
            assert_eq!(apple_event_reason(code), QuitReason::Command);
        }
        for code in [*b"quia", *b"shut", *b"rest", *b"rlgo"] {
            assert_eq!(
                apple_event_reason(Some(u32::from_be_bytes(code))),
                QuitReason::SessionTermination
            );
        }
    }
}
