//! A persisted signal's last change reaches disk when the app quits, even when
//! the quit lands inside the flush debounce (or while the window's timers are
//! paused). Every window close (the user's, the app's, a committed quit) runs
//! through `App::on_window_close`; that path must run the pending flushes
//! synchronously instead of dropping them with the window's timer wheel.
//!
//! Two arms: a bridge homed in the window's scope (built inside the body), and
//! a bridge built before any window existed (the app-lifetime binding).

#![forbid(unsafe_code)]

use openapp_platform::{App, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{persist_signal, set_current_app_id, PaintCtx, Renderable, Widget, WidgetApp};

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
        let id = format!("openapp.misc6.persistquit.{tag}.{}", std::process::id());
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

/// The committed-quit path: every window of the app closes through the
/// close hook, no timer is advanced.
fn quit(app: &mut WidgetApp) {
    for window in App::quit_window_ids(app) {
        let _ = App::on_window_close(app, window);
    }
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn a_change_made_inside_the_debounce_reaches_disk_at_quit() {
    on_main(|| {
        let scratch = Scratch::new("window");
        set_current_app_id(&scratch.0).expect("a valid application id");
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
        let s = app
            .runtime_mut(WindowId::MAIN)
            .expect("the main runtime")
            .scope_run(|| {
                let s = Signal::new("C".to_string());
                persist_signal("unit", &s);
                s
            });
        SignalRuntime::flush();
        s.set("F".to_string());
        // The bridge re-arms its debounce; no timer runs before the quit.
        SignalRuntime::flush();
        quit(&mut app);
        assert_eq!(
            scratch.stored("unit"),
            Some("F".to_string()),
            "a persisted change made less than the debounce before quit must reach disk"
        );
    });
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn a_change_to_an_app_lifetime_binding_reaches_disk_at_quit() {
    on_main(|| {
        let scratch = Scratch::new("app");
        // Built before the app id and outside any scope: the app-lifetime bridge.
        let s = Signal::new("C".to_string());
        persist_signal("unit", &s);
        set_current_app_id(&scratch.0).expect("a valid application id");
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody));
        SignalRuntime::flush();
        s.set("F".to_string());
        SignalRuntime::flush();
        quit(&mut app);
        assert_eq!(
            scratch.stored("unit"),
            Some("F".to_string()),
            "a change to a persisted signal bound for the app's lifetime must reach disk at quit"
        );
    });
}

/// `on_final_teardown` runs after every window has closed, so no later close
/// writes what it stored.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn a_change_made_in_the_final_teardown_reaches_disk() {
    on_main(|| {
        let scratch = Scratch::new("teardown");
        let s = Signal::new("running".to_string());
        persist_signal("unit", &s);
        set_current_app_id(&scratch.0).expect("a valid application id");
        let last = s.clone();
        let mut app = WidgetApp::new(|| WidgetApp::root(InertBody))
            .on_final_teardown(move || last.set("quit cleanly".to_string()));
        SignalRuntime::flush();
        quit(&mut app);
        App::take_final_teardown(&mut app).expect("the registered teardown")();
        assert_eq!(
            scratch.stored("unit"),
            Some("quit cleanly".to_string()),
            "a persisted change made in the final teardown must reach disk"
        );
    });
}
