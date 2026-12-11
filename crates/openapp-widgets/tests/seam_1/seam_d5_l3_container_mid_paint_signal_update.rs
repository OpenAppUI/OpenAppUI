//! **P3.5.3 mechanism witness — `effect`-driven cascade pin.**
//!
//! Maps to `docs/build/phase3.5/p3-5-3-container-background-reactive.md`
//! §5 "NEW T3." Cell sub-axis: **D5 × L3 — reactive-surface** + **D7 × L5 — cascade**.
//!
//! The spec §5 NEW T3 nominally calls for a `derived(|t| Paint::Solid(t.surface))`
//! cascade pin. However, [`Paint`] does not implement `PartialEq`
//! workspace-wide (Pitfall 3 of the P3.5.3 spec — cascading derive
//! churn was deferred); `derived<T: Clone + PartialEq>` therefore
//! cannot produce a `Signal<Paint>` directly. The equivalent cascade
//! shape — the one `examples/todo::install_dark_mode_theme` uses to
//! bridge `Signal<bool>` → `Signal<Theme>` — is an `effect` that
//! reads an upstream signal and `set()`s a downstream `Signal<Paint>`.
//! This test pins that pattern end-to-end:
//!
//! ```text
//! Signal<bool> (dark_mode)
//!   ↓ effect: `theme_paint.set(if dark { dark.surface } else { light.surface })`
//! Signal<Paint> (theme_paint)
//!   ↓ Container::background(theme_paint.clone())
//! Container's paint body (`MaybeSignal::get()`)
//! ```
//!
//! Toggling `dark_mode.set(true)` cascades through the effect → the
//! `Signal<Paint>` set → the container's auto-tracking edge → the
//! next paint. The recorded backdrop pixel flips from
//! `Theme::light().surface` (`#FFFFFF`) to `Theme::dark().surface`
//! (`#2C2C2E`).
//!
//! **Load-bearing per AP#18.** Pins the cascade through TWO Signal
//! layers (upstream bool → downstream Paint). A hypothetical
//! mid-pipeline cache (e.g. the `effect`'s closure capturing the
//! initial value rather than `.get()`-reading every fire) would FAIL
//! frame 2. A `.peek()` revert in the paint body would FAIL frame 2.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    test_support::mock::{MockPainter, PaintCall},
    Color, Paint,
};
use openapp_signals::{guarded_effect, FieldTag, Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widgets::container;

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock};

fn first_fill_rrect_color(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect call with Paint::Solid; \
         got {:?}",
        painter.calls
    )
}

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

// SEAM-TEST-TAXONOMY: cell=D5×L3; kind=mechanism-witness; mechanism=container-background-effect-driven-cascade-from-upstream-bool-signal-to-paint-signal-to-paint-body
#[test]
fn seam_d5_l3_container_mid_paint_effect_driven_cascade() {
    // Construct the two-layer cascade emulating
    // `examples/todo::install_dark_mode_theme` but at the
    // Paint-not-Theme layer (the surface that Container actually
    // consumes). Drive the upstream `dark_mode` bool through three
    // states (light, dark, light) and witness the container backdrop
    // tracking via the downstream `Signal<Paint>` source.
    let (frame_1, frame_2, frame_3, witness_pending) = on_main(|| {
        // ── Subscription witness (the load-bearing get()-vs-peek()
        // discriminator the color pins below CANNOT provide). ──────────
        //
        // The color pins (frames 1/2/3) pass under BOTH `.get()` and
        // `.peek()` because the effect's `set()`+`flush()` updates
        // `theme_paint`'s CELL VALUE before each manual repaint, and the
        // test repaints by hand — it never relies on the container's
        // subscription to schedule the repaint. So they witness only the
        // value re-read, not the auto-tracking EDGE.
        //
        // This witness pins the edge directly: paint the container ONCE
        // under a `(container_id, FieldTag::PaintOnly)` widget-tracking
        // scope (mirroring what the real runtime's `paint_subtree` pushes;
        // `paint_into_mock` does NOT push one on its own). The container's
        // `self.background.get()` (container.rs:311) registers the
        // PaintOnly edge ONLY under `.get()`. Then drive the effect via
        // `dark_mode.set(true) + flush()` (which fires
        // `theme_paint.set(...)`) and assert the downstream `set()`
        // enqueued `(container_id, PaintOnly)` into the pending
        // widget-dirty queue. Under a `.peek()` revert at container.rs:311
        // no edge is registered, the `set()` does not dirty the container,
        // and this witness FAILS.
        let w_container_id = WidgetId::from_raw(NonZeroU64::new(0xD5_C0).unwrap());
        let w_dark_mode: Signal<bool> = Signal::new(false);
        let w_theme_paint: Signal<Paint> = Signal::new(Paint::Solid(Theme::light().surface));
        let w_dm = w_dark_mode.clone();
        let w_tp = w_theme_paint.clone();
        let _w_handle = guarded_effect(move || {
            let next = if w_dm.get() {
                Theme::dark().surface
            } else {
                Theme::light().surface
            };
            w_tp.set(Paint::Solid(next));
        });
        // Drain anything the effect's initial run enqueued.
        SignalRuntime::flush();
        let w_container = container().background(w_theme_paint);
        {
            // Frame 1 under the PaintOnly tracking scope → the
            // container's `background.get()` registers the edge.
            let _guard = SignalRuntime::push_widget_tracking(w_container_id, FieldTag::PaintOnly);
            let _p = paint_into_mock(&w_container, BOUNDS);
            // `_guard` drops here, popping the tracking entry.
        }
        // Clear any dirty residue accumulated so far so the assertion
        // below sees ONLY the downstream `theme_paint.set()` propagation.
        SignalRuntime::clear_pending_widget_dirty();
        // Flip upstream → effect re-fires → `theme_paint.set(...)` →
        // propagation walks the container's PaintOnly edge.
        w_dark_mode.set(true);
        SignalRuntime::flush();
        let witness_pending = SignalRuntime::peek_pending_widget_dirty();

        let dark_mode: Signal<bool> = Signal::new(false);
        let theme_paint: Signal<Paint> = Signal::new(Paint::Solid(Theme::light().surface));

        // The cascade effect — reads `dark_mode` (auto-subscribes),
        // sets `theme_paint` accordingly. Mirrors the
        // `install_dark_mode_theme` shape at
        // `examples/todo/src/lib.rs:889-907`.
        let dm = dark_mode.clone();
        let tp = theme_paint.clone();
        let _handle = guarded_effect(move || {
            let next = if dm.get() {
                Theme::dark().surface
            } else {
                Theme::light().surface
            };
            tp.set(Paint::Solid(next));
        });

        let container_widget = container().background(theme_paint);

        // Frame 1 — initial state (light).
        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let c1 = first_fill_rrect_color(&p1);

        // Flip dark_mode → effect re-fires → theme_paint flips →
        // container's auto-tracking edge dirties paint.
        //
        // **Flush BINDING.** `SignalRuntime::flush()` drains the
        // dirty queue and re-runs the effect closure under the
        // updated upstream signal value. Without this the effect
        // stays queued until the runtime's normal frame-tick drives
        // a flush; in the test harness we flush manually because
        // there's no runtime tick driver here (we paint directly
        // into a `MockPainter`).
        dark_mode.set(true);
        SignalRuntime::flush();
        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let c2 = first_fill_rrect_color(&p2);

        // Flip back to light.
        dark_mode.set(false);
        SignalRuntime::flush();
        let p3 = paint_into_mock(&container_widget, BOUNDS);
        let c3 = first_fill_rrect_color(&p3);

        (c1, c2, c3, witness_pending)
    });

    // ── Subscription-witness assertion (get()-vs-peek() discriminator). ──
    // Recompute the deterministic id used inside `on_main`.
    let witness_container_id = WidgetId::from_raw(NonZeroU64::new(0xD5_C0).unwrap());
    assert!(
        witness_pending.contains(&(witness_container_id, FieldTag::PaintOnly)),
        "container.rs:311 must read `self.background.get()` (NOT `.peek()`): \
         after painting the container under a (container_id, PaintOnly) \
         widget-tracking scope, an upstream effect-driven \
         `Signal<Paint>::set()` MUST propagate `(container_id, PaintOnly)` \
         into the pending widget-dirty queue. Got {witness_pending:?}, which \
         does not contain ({witness_container_id:?}, PaintOnly). A `.peek()` \
         revert registers no auto-tracking edge, so the downstream set() \
         never dirties the container — the cascade is silently broken even \
         though the value-re-read color pins still pass."
    );

    let light_surface = Theme::light().surface;
    let dark_surface = Theme::dark().surface;

    assert_eq!(
        frame_1, light_surface,
        "frame 1 (dark_mode=false, initial): container backdrop must reflect \
         `Theme::light().surface` = {:?}. Got {:?}.",
        light_surface, frame_1
    );
    assert_eq!(
        frame_2, dark_surface,
        "frame 2 (dark_mode flipped to true): container backdrop must reflect \
         `Theme::dark().surface` = {:?}. Got {:?}. If this equals `light().surface` the \
         cascade is broken at the effect→signal layer OR the auto-tracking edge in the \
         paint body.",
        dark_surface, frame_2
    );
    assert_eq!(
        frame_3, light_surface,
        "frame 3 (dark_mode flipped back to false): container backdrop must re-track \
         `Theme::light().surface` = {:?}. Got {:?}. The cascade must persist across \
         multiple flips — a one-shot subscription drop would fail this assertion.",
        light_surface, frame_3
    );
}
