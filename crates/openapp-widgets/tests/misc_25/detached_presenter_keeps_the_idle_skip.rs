//! A mounted detached presenter does not void the steady-idle skip.
//!
//! A window that mounts a `ToastQueue` (most apps do, once, at start-up)
//! used to repaint its WHOLE tree on every pure wake: the skip was gated on
//! "no detached widget registered", a rule carried over from the pre-arena
//! overlay registry. Detached presenters are arena trees now — a change
//! dirties them like any widget, and the presenter pass repaints them onto a
//! fresh composite on every frame — so the gate only cost frames.
//!
//! Pinned here: with an empty queue AND with a toast showing, a steady frame
//! idle-skips; the toast's pixels stay on screen across skipped frames; and
//! once it is dismissed the window is byte-for-byte the frame from before.
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_trace::{TestSubscriber, TraceKind};
use openapp_widget::{OverlayOrigin, WidgetApp};
use openapp_widgets::{column, text, Toast, ToastQueue};
use std::time::Duration;

use crate::common::on_main;

struct ReducedMotion;
impl ReducedMotion {
    fn on() -> Self {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        Self
    }
}
impl Drop for ReducedMotion {
    fn drop(&mut self) {
        openapp_widget::animation::set_reduce_motion_for_test(false);
    }
}

/// One tick: (`paint::idle_skip` events, `widget::paint` spans). On a
/// skipped frame the only spans left are the presenter's own.
fn observed_tick(h: &mut HeadlessHarness<WidgetApp>, full: bool) -> (usize, usize) {
    if full {
        h.faults().force_full_clear_next();
    }
    let installed = TestSubscriber::install();
    let _ = h.tick();
    let records = installed.subscriber().records();
    drop(installed);
    (
        records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "paint::idle_skip")
            .count(),
        records
            .iter()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
            .count(),
    )
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=a window with a mounted ToastQueue idle-skips steady frames (empty and showing), keeps the toast's pixels across skips, and returns to the exact prior frame on dismissal
#[test]
fn a_mounted_toast_queue_still_idle_skips() {
    on_main(|| {
        let _motion = ReducedMotion::on();
        let queue = ToastQueue::new();
        let presenter = queue.clone();
        let app = WidgetApp::new_once(|| WidgetApp::root(column().child(text("host"))))
            .with_detached(WindowId::MAIN, OverlayOrigin::Window, move || presenter);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.0,
            height: 600.0,
        })
        .install(app);
        h.tick_until_idle();
        let _ = h.tick();
        let before = h.snapshot().rgba().to_vec();

        // Empty queue: a steady frame skips the tree walk.
        let (skips, spans) = observed_tick(&mut h, false);
        assert_eq!(
            skips, 1,
            "an empty mounted queue must not force a whole-window repaint"
        );
        let (full_skips, full_spans) = observed_tick(&mut h, true);
        assert_eq!(full_skips, 0, "a forced full frame never skips");
        assert!(
            spans < full_spans,
            "the skipped frame walked the tree: {spans} spans vs {full_spans} on a full frame"
        );
        assert!(h.snapshot().rgba() == before.as_slice());

        // A toast appears: that frame paints (no skip) and changes pixels.
        queue.push(Toast::info("saved").duration(Duration::from_secs(600)));
        h.tick_until_idle();
        assert_eq!(queue.visible_count(), 1);
        let showing = h.snapshot().rgba().to_vec();
        assert!(showing != before, "the toast must be on screen");

        // Steady with the toast showing: the tree walk is skipped, the
        // presenter repaints itself, and the pixels are unchanged.
        for _ in 0..3 {
            let (skips, _) = observed_tick(&mut h, false);
            assert_eq!(skips, 1, "a showing toast must not void the skip");
            assert!(
                h.snapshot().rgba() == showing.as_slice(),
                "the toast's pixels must survive a skipped frame unchanged"
            );
        }

        // Dismissed: the window is exactly the frame from before.
        queue.dismiss(0);
        h.tick_until_idle();
        let _ = h.tick();
        assert_eq!(queue.visible_count(), 0);
        assert!(
            h.snapshot().rgba() == before.as_slice(),
            "a dismissed toast must leave no pixels behind"
        );
        assert_eq!(observed_tick(&mut h, false).0, 1);
    });
}
