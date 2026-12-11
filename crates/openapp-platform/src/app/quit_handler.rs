//! App-lifetime native registration over the complete event-loop handler.
use super::*;
use crate::quit::{NativeRequest, Registration};

impl<A: App> OpenAppHandler<A> {
    fn query_quit(&mut self, reason: crate::QuitReason, session: bool) -> crate::QuitDecision {
        let lifecycle = self.quit_lifecycle.clone();
        lifecycle.query_with(reason, session, |policy| {
            let windows: std::collections::HashSet<_> =
                self.app.quit_window_ids().into_iter().collect();
            if !self.app.prepare_quit_input() {
                return crate::QuitDecision::Cancel;
            }
            let decision = policy.decide(reason);
            let current: std::collections::HashSet<_> =
                self.app.quit_window_ids().into_iter().collect();
            if decision == crate::QuitDecision::Allow
                && (!self.app.quit_input_is_settled() || windows != current)
            {
                crate::QuitDecision::Cancel
            } else {
                decision
            }
        })
    }
    pub(super) fn handle_quit(&mut self, request: NativeRequest) -> bool {
        let lifecycle = self.quit_lifecycle.clone();
        if lifecycle.committed() {
            return true;
        }
        // Native WindowHandle operations may be on the stack outside the
        // winit handler. A query there must cancel rather than promise
        // cleanup while the live registry is borrowed.
        if self.runtime_windows.try_borrow_mut().is_err() {
            return false;
        }
        match request {
            #[cfg(any(windows, test, feature = "__test-support"))]
            NativeRequest::SessionQuery => {
                self.query_quit(crate::QuitReason::SessionTermination, true)
                    == crate::QuitDecision::Allow
            }
            #[cfg(any(windows, test, feature = "__test-support"))]
            NativeRequest::SessionEnd(committed) => {
                if lifecycle.session_end(committed) {
                    self.commit_quit();
                }
                wake_event_loop();
                lifecycle.committed()
            }
            NativeRequest::Immediate(reason) => {
                if self.query_quit(reason, false) != crate::QuitDecision::Allow {
                    return false;
                }
                self.commit_quit();
                wake_event_loop();
                true
            }
        }
    }
}

pub(super) struct QuitHandler<A: App> {
    pub(super) inner: Rc<RefCell<OpenAppHandler<A>>>,
    // Retains native dispatch registration until this run-owned handler is released.
    _registration: Registration,
}
impl<A: App> QuitHandler<A> {
    pub(super) fn new(app: A, config: WindowConfig) -> Self {
        let inner = Rc::new(RefCell::new(OpenAppHandler::new(app, config)));
        let weak = Rc::downgrade(&inner);
        let registration = Registration::install(Rc::new(move |request| {
            let Some(inner) = weak.upgrade() else {
                return false;
            };
            // A request nested inside input, paint, policy or teardown cancels.
            // A positive session query reserves dispatch until end/cancellation,
            // so committed WM_ENDSESSION can always take this mutable borrow.
            let Ok(mut handler) = inner.try_borrow_mut() else {
                return false;
            };
            handler.handle_quit(request)
        }));
        Self {
            inner,
            _registration: registration,
        }
    }
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn into_app(self) -> A {
        let Self {
            inner,
            _registration: registration,
        } = self;
        drop(registration);
        Rc::try_unwrap(inner)
            .ok()
            .expect("native registration retains only a weak handler")
            .into_inner()
            .into_app()
    }
    fn dispatch(&self, f: impl FnOnce(&mut OpenAppHandler<A>)) {
        if let Ok(mut handler) = self.inner.try_borrow_mut() {
            if handler.quit_lifecycle.dispatch_allowed() {
                f(&mut handler);
            }
        }
    }
}
impl<A: App> winit::application::ApplicationHandler for QuitHandler<A> {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.dispatch(|handler| handler.resumed(event_loop));
    }
    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        self.dispatch(|handler| handler.window_event(event_loop, id, event));
    }
    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.inner.borrow().quit_lifecycle.committed() {
            event_loop.exit();
            return;
        }
        if !self.inner.borrow().quit_lifecycle.dispatch_allowed() {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            return;
        }
        self.dispatch(|handler| handler.about_to_wait(event_loop));
    }
    fn exiting(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.inner.borrow_mut().exiting(event_loop);
    }
}

/// Drive the real run-owned quit lifecycle without creating native windows.
/// Existing headless App windows are retired by the fixture; native-window
/// cleanup is exercised separately through the pumped event-loop runner.
#[cfg(any(test, feature = "__test-support"))]
pub struct QuitDriver<A: App> {
    handler: QuitHandler<A>,
}
#[cfg(any(test, feature = "__test-support"))]
impl<A: App> QuitDriver<A> {
    /// Install the app-lifetime native registration and capture the app policy.
    pub fn new(app: A) -> Self {
        Self {
            handler: QuitHandler::new(app, WindowConfig::default()),
        }
    }
    /// Run a normal app update and consume a pending command through the policy.
    pub fn update(&mut self) -> crate::QuitDecision {
        let mut handler = self.handler.inner.borrow_mut();
        if !handler.quit_lifecycle.dispatch_allowed() {
            return crate::QuitDecision::Cancel;
        }
        handler.app.about_to_wait();
        if take_os_quit_request() {
            request_quit_reason(crate::QuitReason::SessionTermination);
        }
        if !take_quit_request() {
            return crate::QuitDecision::Cancel;
        }
        let reason = QUIT_REASON.with(Cell::get);
        if handler.handle_quit(NativeRequest::Immediate(reason)) {
            crate::QuitDecision::Allow
        } else {
            crate::QuitDecision::Cancel
        }
    }
    /// Borrow the owned app while no session query/quit is reserved.
    pub fn with_app<R>(&mut self, f: impl FnOnce(&mut A) -> R) -> R {
        let mut handler = self.handler.inner.borrow_mut();
        assert!(
            handler.quit_lifecycle.dispatch_allowed(),
            "app dispatch is reserved by quit"
        );
        f(&mut handler.app)
    }
    /// Deliver a synchronous native quit using the same registered handler.
    pub fn native_quit(&self, reason: crate::QuitReason) -> bool {
        crate::quit::native_request(NativeRequest::Immediate(reason))
    }
    /// Attempt a native delivery while the event handler is already borrowed.
    pub fn while_app_borrowed_native_quit(&self, reason: crate::QuitReason) -> bool {
        let _borrow = self.handler.inner.borrow_mut();
        crate::quit::native_request(NativeRequest::Immediate(reason))
    }
    /// Deliver an OS session query; approval does not commit cleanup.
    pub fn session_query(&self) -> bool {
        crate::quit::native_request(NativeRequest::SessionQuery)
    }
    /// Deliver committed/cancelled session termination.
    pub fn session_end(&self, committed: bool) {
        crate::quit::native_request(NativeRequest::SessionEnd(committed));
    }
    /// Return the app and unregister without implying a committed quit.
    pub fn into_app(self) -> A {
        self.handler.into_app()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Bare {
        final_seen: Rc<Cell<usize>>,
    }
    impl App for Bare {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn take_final_teardown(&mut self) -> Option<Box<dyn FnOnce()>> {
            let seen = self.final_seen.clone();
            Some(Box::new(move || seen.set(seen.get() + 1)))
        }
    }
    #[test]
    fn a_borrowed_live_registry_cancels_native_query_without_consuming_final() {
        let final_seen = Rc::new(Cell::new(0));
        let handler = QuitHandler::new(
            Bare {
                final_seen: final_seen.clone(),
            },
            WindowConfig::default(),
        );
        let registry = handler.inner.borrow().runtime_windows.clone();
        let active_window_call = registry.borrow();
        assert!(!crate::quit::native_request(NativeRequest::SessionQuery));
        assert_eq!(final_seen.get(), 0);
        drop(active_window_call);
        assert!(crate::quit::native_request(NativeRequest::SessionQuery));
        assert_eq!(final_seen.get(), 0);
        crate::quit::native_request(NativeRequest::SessionEnd(false));
        assert_eq!(final_seen.get(), 0);
        assert!(crate::quit::native_request(NativeRequest::Immediate(
            crate::QuitReason::Command
        )));
        assert_eq!(final_seen.get(), 1);
        drop(handler);
    }
}
