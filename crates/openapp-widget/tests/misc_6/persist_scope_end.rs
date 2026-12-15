//! What the end of the registering scope means for the two persistence doors.
//! `persist_signal` writes its pending change when its scope ends. `persist_with`
//! runs the application's own writer, so it writes nothing for a retired owner;
//! every flush that reaches a retained binding afterwards (the debounce, a window
//! close, an explicit call) is refused, and the refusal is published on the
//! binding's error signal instead of being lost.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{App, WindowId};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::{
    persist_signal, persist_with, set_current_app_id, PaintCtx, PersistErrorKind, Renderable,
    Widget, WidgetApp,
};

struct InertBody;
impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// A per-process app id whose data directory is removed on drop.
struct Scratch(String);
impl Scratch {
    fn new(tag: &str) -> Self {
        let id = format!("openapp.misc6.persistscope.{tag}.{}", std::process::id());
        if let Ok(dir) = openapp_platform_services::app_data_dir(&id) {
            let _ = std::fs::remove_dir_all(dir);
        }
        Self(id)
    }
    fn stored(&self, key: &str) -> Option<String> {
        openapp_platform_services::Preferences::load(&self.0)
            .expect("a readable preferences store")
            .get_str(key)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Ok(dir) = openapp_platform_services::app_data_dir(&self.0) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Every window of the app closes through the close hook; no timer is advanced.
fn quit(app: &mut WidgetApp) {
    for window in App::quit_window_ids(app) {
        let _ = App::on_window_close(app, window);
    }
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn persist_signal_writes_its_pending_change_when_its_scope_ends() {
    on_main(|| {
        let scratch = Scratch::new("signal");
        set_current_app_id(&scratch.0).expect("a valid application id");
        let owner = SignalScope::new();
        let unit = Signal::new("C".to_string());
        owner.run(|| persist_signal("unit", &unit));
        SignalRuntime::flush();
        unit.set("F".to_string());
        // The bridge re-arms its debounce; no timer runs before the scope ends.
        SignalRuntime::flush();
        drop(owner);
        assert_eq!(scratch.stored("unit"), Some("F".to_string()));
    });
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn persist_with_writes_nothing_once_its_scope_ended_and_says_so() {
    on_main(|| {
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
        let _ = app.runtime_mut(WindowId::MAIN).expect("the main runtime");
        let owner = SignalScope::new();
        let source = Signal::new(1u32);
        let written = Rc::new(RefCell::new(Vec::new()));
        let binding = owner.run(|| {
            let written = Rc::clone(&written);
            persist_with(source.read_only(), move |value| {
                written.borrow_mut().push(value);
                Ok(())
            })
        });
        SignalRuntime::flush();
        binding.flush().expect("a live owner writes");
        assert_eq!(*written.borrow(), vec![1]);
        assert_eq!(binding.error_signal().peek(), None);

        source.set(2);
        // The binding re-arms its debounce; the scope ends inside it.
        SignalRuntime::flush();
        assert!(binding.pending_signal().peek());
        drop(owner);
        assert_eq!(
            *written.borrow(),
            vec![1],
            "the end of the scope runs no application writer"
        );

        // The app quits with the binding retained: the close-time flush is
        // refused, and the refusal is observable.
        quit(&mut app);
        assert_eq!(*written.borrow(), vec![1]);
        assert!(
            binding.pending_signal().peek(),
            "the change never committed"
        );
        assert_eq!(
            binding.error_signal().peek().map(|e| e.kind()),
            Some(PersistErrorKind::Retired),
            "a close-time flush refused for a retired owner must be reported"
        );
        let refused = binding.flush().expect_err("a retired owner cannot write");
        assert_eq!(refused.kind(), PersistErrorKind::Retired);
    });
}
