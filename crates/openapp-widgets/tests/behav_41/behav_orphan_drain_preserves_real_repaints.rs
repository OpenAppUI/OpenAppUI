//! **Bug #2 fix — the orphan drain must NOT swallow a genuinely-owed repaint.**
//!
//! `WidgetApp::about_to_wait`'s idle arm calls
//! `SignalRuntime::drain_orphan_signals()` to remove SUBSCRIBERLESS dirty
//! signals (the IME-facade spin, killed in
//! `behav_idle_wake_no_spin_on_subscriberless_signal.rs`). These witnesses pin
//! the OTHER half of the contract: a dirty signal that DOES have a consumer
//! must be left in the queue so the frame still repaints. They pin two
//! regression classes an adversarial audit surfaced against an earlier
//! `flush_reactive` (run-the-computations) design, which drain-only-orphans
//! avoids by construction (it never touches a subscribed signal and runs no
//! computations):
//!
//!  1. a signal read DIRECTLY in a widget's `paint` (the
//!     NumberField/Slider/ProgressBar shape: a widget subscriber, no
//!     computation) — the owed repaint rides `PENDING_WIDGET_DIRTY`, a channel
//!     `has_pending()` does not read;
//!  2. a reactive node (`dynamic`) whose signal write must fire a rebuild.
//!
//! Both are written OUT of dispatch (as an async/one-shot-timer body, or the
//! in-`about_to_wait` menu-role dispatch, would be) and routed through the
//! idle `None` arm — the exact path the drain runs on. HeadlessHarness::advance
//! force-paints, so it cannot observe the idle path; the witnesses drive
//! `App::about_to_wait()` directly.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{dynamic, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{column, text};

use common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

// w6-06b5: these witnesses count clock steps explicitly; they do not claim quiescence.

/// A leaf whose `paint` reads a `Signal<i32>` DIRECTLY via `.get()` — a widget
/// subscriber with NO computation between the signal and the widget.
struct SignalPaintLeaf {
    sig: Signal<i32>,
}
impl Renderable for SignalPaintLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.sig.get(); // tracked read → (widget, sig, PaintOnly) edge
    }
}
impl Widget for SignalPaintLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=bug2-orphan-drain-preserves-direct-widget-repaint
#[test]
fn direct_widget_read_write_out_of_dispatch_wakes_soon() {
    on_main(|| {
        let sig = Signal::new(0_i32);
        let root = || WidgetApp::root(column().child(SignalPaintLeaf { sig: sig.clone() }));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 5;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };
        assert!(matches!(h.app_mut().about_to_wait(), NextWake::Idle));

        sig.set(42); // out-of-dispatch write to a DIRECTLY-widget-read signal

        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Soon),
            "a directly-widget-read signal write must wake Soon so the frame \
             repaints — the drain must LEAVE it in dirty_signals (it has a \
             widget subscriber), not swallow it"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=bug2-orphan-drain-preserves-derived-repaint
#[test]
fn derived_widget_read_write_out_of_dispatch_wakes_soon() {
    on_main(|| {
        let count = Signal::new(0_i32);
        let label = text(openapp_signals::derived({
            let count = count.clone();
            move || format!("Count: {}", count.get())
        }));
        let root = || WidgetApp::root(column().child(label));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 5;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };
        assert!(matches!(h.app_mut().about_to_wait(), NextWake::Idle));

        count.set(42);

        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Soon),
            "a derived-backed reactive-text write must wake Soon (the derived is \
             a computation subscriber — not an orphan)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=bug2-orphan-drain-preserves-reactive-rebuild
#[test]
fn reactive_dynamic_out_of_dispatch_write_wakes_soon_and_settles() {
    on_main(|| {
        let which: Signal<i32> = Signal::new(0);
        let body = dynamic(which.clone(), (), |k: &i32, _| text(format!("branch {k}")));
        let root = || WidgetApp::root(column().child(body));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 6;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };
        assert!(matches!(h.app_mut().about_to_wait(), NextWake::Idle));

        which.set(1); // out-of-dispatch write that flips the reactive branch

        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Soon),
            "a reactive-node signal write must wake Soon so the next tick drains \
             the rebuild queue (its trigger is a computation subscriber — not an \
             orphan)"
        );

        // The rebuild drains and the tree returns to Idle (no stranded / looping
        // rebuild).
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 3;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };
        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Idle),
            "after the rebuild drains, the tree settles back to Idle"
        );
    });
}
