//! Regression witness — a paint-created `Animated<Rect>` indicator must
//! ride the PRODUCTION `App::draw` + `App::advance_animations` seam.
//!
//! # The bug this pins
//!
//! `SegmentedControl` lazily constructs its `Animated<Rect>` selection
//! indicator INSIDE its `paint()` body (`segmented_control/mod.rs`, the
//! `animated::<Rect>(..)` call). `animated()` registers the new
//! `Animated` with whatever animation registry is on the thread-local
//! scope stack AT CONSTRUCTION TIME — and captures `registry_handle =
//! None` (no registration) when NO scope is installed.
//!
//! `Runtime::tick` — the per-window frame body the production `App::draw`
//! path delegates to — wraps ONLY its `drain_reactive_rebuilds()` step in
//! `with_animation_scope`; the later `layout()` / `paint()` passes run
//! with NO animation scope on the stack. So an `Animated` minted during
//! paint orphans: it is NEVER added to the registry that
//! `Runtime::advance_animations` iterates. `animate_to` marks it active,
//! but `advance_animations` never ticks it, so `value().get()` stays
//! pinned at the slide START — the indicator freezes on the previously-
//! selected segment even after the bound signal, `on_change`, and focus
//! all update correctly.
//!
//! # Why the EXISTING witnesses masked it
//!
//! `tests/widget_segmented_control_animated_indicator.rs` drives every
//! `paint_once` INSIDE `runtime.scope_run(|| ..)`. `scope_run` DOES
//! install `with_animation_scope`, so the manually-scoped paint registers
//! the `Animated` and the slide works — but that is NOT the seam
//! production uses. This witness drives the REAL `App::draw` →
//! `Runtime::tick` → `paint` path via `HeadlessHarness`, exactly like the
//! settings-panel frame dump, so it catches the orphaned-registration
//! bug the scoped tests cannot.
//!
//! # What is asserted
//!
//! After the selection flips to the third segment and the clock is
//! advanced well past the ~150ms slide duration:
//!
//! 1. The animated indicator rect's `origin.x` reached the target
//!    segment's `origin.x` (the SLIDE completed). Read through a shared
//!    `Rc` handle cloned before the widget moved into the arena, so it is
//!    the EXACT `Animated<Rect>` the paint path drives.
//! 2. Pixel truth — the white indicator pill actually paints OVER the
//!    third segment and NO LONGER over the first (framedump-verified, not
//!    just a boolean).
//!
//! Pre-fix: both assertions fail (rect frozen on segment 0, pill still on
//! the left).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Visual>;
use openapp_signals::Signal;
use openapp_widget::{animation::Animated, WidgetApp};
use openapp_widgets::{segmented_control, SegmentedControl};

const WINDOW: Size = Size {
    width: 480.0,
    height: 120.0,
};

/// Snapshot the shared indicator's current animated rect. `None` before
/// the first paint constructs the `Animated`.
fn indicator_rect(handle: &Rc<RefCell<Option<Animated<Rect>>>>) -> Option<Rect> {
    handle.borrow().as_ref().map(|a| a.value_signal().peek())
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness; mechanism=a
// paint-created Animated<Rect> indicator advances through the production
// App::draw + App::advance_animations seam (HeadlessHarness), NOT the
// scope_run-wrapped paint_once path the existing witnesses use.
#[test]
fn segmented_control_indicator_slides_to_selected_through_app_draw() {
    common::on_main(|| {
        // Reduce-motion OFF so `animate_to` schedules a real slide (not a
        // reduce-motion snap). This is the state a user actually sees.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        // Three-segment control bound to a `u8` selection, starting on 0.
        // `Signal<T>` is `Copy`, so we retain `selected` to drive the
        // selection programmatically (the settings-panel bug reproduces
        // identically whether the write comes from a real click's
        // `on_change` or a direct `selected.set` — both flip the same
        // bound signal the paint path reads via `.get()`).
        let selected: Signal<u8> = Signal::new(0);
        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "One")
            .segment(1u8, "Two")
            .segment(2u8, "Three");
        // Clone the SHARED indicator handle BEFORE the control moves into
        // the arena, so we can read the exact `Animated<Rect>` the paint
        // path drives after `WidgetApp::new` consumes the control.
        let indicator = ctrl.indicator_handle_for_test();

        let app = WidgetApp::new_once(|| WidgetApp::root(ctrl));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warm up so layout converges + the first paint constructs the
        // indicator and snaps it to segment 0.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Baseline: the indicator is parked on segment 0 (origin.x ≈ 0).
        let base = indicator_rect(&indicator).expect("indicator constructed on first paint");
        assert!(
            base.origin.x.abs() < 1.0,
            "baseline: indicator should be parked on segment 0 (origin.x≈0), got {}",
            base.origin.x
        );
        assert!(
            base.size.width > 1.0,
            "baseline: indicator cell width must be positive, got {}",
            base.size.width
        );
        // The three segments split the control width evenly, so segment 2's
        // left edge is exactly two cell widths in.
        let cell_w = base.size.width;
        let target_x = base.origin.x + 2.0 * cell_w;

        // Flip the bound selection to the third segment (index 2).
        selected.set(2u8);

        // One tick so `paint()` observes the selection change (via its
        // `selected.get()` subscriber edge) and kicks
        // `animate_to(target_rect)`.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Settle the finite slide (~150ms) using the harness convenience —
        // advances 16ms/step until the animation reports idle (or the bound
        // fires). The assertion below proves it settled well before the
        // bound, so the slide genuinely completed rather than the cap
        // firing.
        let steps = harness.settle(Duration::from_millis(16), 64);
        assert!(
            steps < 64,
            "the indicator slide must SETTLE (reach NextWake::Idle) before the \
             64-step bound; ran the full {steps} steps ⇒ it never quiesced"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── Assertion 1: the animated rect reached the target segment. ──
        let final_rect = indicator_rect(&indicator).expect("indicator present");
        assert!(
            (final_rect.origin.x - target_x).abs() < 2.0,
            "indicator must SLIDE to the third segment through the App::draw + \
             advance_animations seam. target origin.x≈{target_x}, got {}. \
             If this is still ≈0, the paint-created Animated<Rect> orphaned: it \
             was constructed with NO animation scope on the stack, so \
             Runtime::advance_animations never ticked it.",
            final_rect.origin.x
        );

        // ── Assertion 2 (framedump truth): the white pill moved. ──
        // Light mode: the pill is `defaults::raised_surface` = opaque white.
        // Sample segment 0 (should NO LONGER be the pill) and segment 2
        // (should now be the pill). Probe points are derived from the
        // control's OWN reported geometry. Sample the LEFT QUARTER of each
        // cell (near the pill's leading edge) rather than the cell CENTER —
        // the centered per-segment label glyph paints dark-on-white AT the
        // center, so a center probe hits anti-aliased text (gray), not the
        // pill fill. The left-quarter is clear of the label and reads the
        // solid pill background.
        let y = base.origin.y + base.size.height * 0.5;
        let seg0_probe = (base.origin.x + cell_w * 0.20, y);
        let seg2_probe = (base.origin.x + cell_w * 2.20, y);

        let is_white = |px: [u8; 4]| px[0] > 240 && px[1] > 240 && px[2] > 240;

        let seg2_px = harness.pixel_at_logical(seg2_probe.0, seg2_probe.1);
        assert!(
            is_white(seg2_px),
            "framedump: the white indicator pill must now paint over segment 2 \
             at logical ({:.0},{:.0}); got rgba={seg2_px:?}",
            seg2_probe.0,
            seg2_probe.1
        );
        let seg0_px = harness.pixel_at_logical(seg0_probe.0, seg0_probe.1);
        assert!(
            !is_white(seg0_px),
            "framedump: the white indicator pill must NO LONGER paint over \
             segment 0 at logical ({:.0},{:.0}); got rgba={seg0_px:?} (still \
             white ⇒ the pill never left segment 0)",
            seg0_probe.0,
            seg0_probe.1
        );

        openapp_widgets_testkit::dump(
            &mut // Optional visual artifact for eyeballing.
        harness,
            "behav_segmented_control_indicator_slides_through_app_draw/seg_indicator_slide",
        )
        .expect("scenario dump");

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
