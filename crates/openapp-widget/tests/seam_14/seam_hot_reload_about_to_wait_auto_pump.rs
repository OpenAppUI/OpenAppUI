//! **P3.10 — `Runtime::about_to_wait` auto-drains the reload pump.**
//!
//! The whole point of wiring `pump_pending_reloads()` into
//! `WidgetApp::about_to_wait` is that a running app applies reloads
//! WITHOUT any manual pump call. This witness proves exactly that,
//! deterministically and FS-free:
//!
//! 1. Register a theme pump entry whose `Sender` the TEST owns (via the
//!    `__test-support` `register_pump_for_test` seam).
//! 2. Push a `Theme::dark()` through it. The signal does NOT change yet —
//!    a channel send alone applies nothing (asserted).
//! 3. Drive ONE `HeadlessHarness::tick()`, which calls the real
//!    `WidgetApp::about_to_wait()`. The test NEVER calls
//!    `pump_pending_reloads()` itself.
//! 4. The signal now holds `Theme::dark()` — proving `about_to_wait`
//!    drained the pump.
//!
//! RED at HEAD before the wiring: `about_to_wait` never drains the pump,
//! so the signal stays `Theme::light()` after the tick and assertion (4)
//! fails. The `#[cfg(feature = "hot-reload")]` gate + the widget crate's
//! `hot-reload` dev-dep feature are what compile the drain into
//! `about_to_wait`; without the production `pump_pending_reloads()` call
//! the test is RED even with the feature on.

#![forbid(unsafe_code)]
use std::sync::mpsc;

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_style::{register_pump_for_test, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Minimal widget body (all `Widget` methods default; `Renderable`
//    needs only `layout` + `paint`). The app's tree is irrelevant here —
//    we only drive `about_to_wait` via `HeadlessHarness::tick`.
struct Blank;

impl Renderable for Blank {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Blank {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ── Singleton main-thread worker (openapp-signals is thread-affine; the
//    pump registry is thread-local, so registration + the about_to_wait
//    drain must share one thread).

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 200.0,
    height: 200.0,
};

#[test]
fn about_to_wait_drains_reload_pump_without_manual_call() {
    on_main(|| {
        // A pump entry whose Sender we own — no debouncer, no filesystem.
        let (tx, rx) = mpsc::channel::<Theme>();
        let signal = Signal::new(Theme::light());
        register_pump_for_test(rx, signal.clone(), "auto-pump-witness.toml".into());

        let light_bg = Theme::light().background;
        let dark_bg = Theme::dark().background;
        assert_ne!(light_bg, dark_bg, "sanity: light/dark backgrounds differ");
        assert_eq!(
            signal.peek().background,
            light_bg,
            "signal starts at the light seed"
        );

        // Push a reload. A send ALONE must not apply it (no pump ran yet).
        tx.send(Theme::dark()).expect("send into live channel");
        assert_eq!(
            signal.peek().background,
            light_bg,
            "a channel send without a pump must NOT change the signal"
        );

        // Drive ONE frame. `HeadlessHarness::tick` calls the real
        // `WidgetApp::about_to_wait()`. We NEVER call pump_pending_reloads.
        // phase7.3 a2 idiom — construction inside the build closure.
        let app = WidgetApp::new(|| WidgetApp::root(Blank));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.tick();

        // GREEN only if about_to_wait drained the pump for us.
        assert_eq!(
            signal.peek().background,
            dark_bg,
            "WidgetApp::about_to_wait must auto-drain pump_pending_reloads \
             so the queued Theme::dark() reload applied without a manual pump"
        );
    });
}
