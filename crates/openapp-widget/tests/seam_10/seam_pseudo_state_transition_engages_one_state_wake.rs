//! **Phase 4.2 P4.2.3 — one-state-wake mechanism witness (band-aid-immune).**
//!
//! # What this file pins
//!
//! Two witnesses that together prove the P4.2.3 reroute of
//! `Runtime::mark_paint_dirty`'s wake off the legacy per-window repaint
//! closure (and the P4.2.0 redraw band-aid) onto the framework's OWN
//! one-state pending-work channel (`SignalRuntime::has_pending()`):
//!
//! 1. **Behavioral (through `HeadlessHarness`).** A runtime pseudo-state
//!    transition (hover) — driven through the PRODUCTION
//!    `Runtime::dispatch_event` path, not a direct `widget.handle()` /
//!    `PaintCtx::new(...)` — makes `SignalRuntime::has_pending()` read
//!    TRUE. This is band-aid-immune: `has_pending()` reads
//!    `dirty_signals` / `computations` + the P4.2.3 pending-paint flag;
//!    it does NOT read the P4.2.0 `needs_redraw` band-aid. PROVEN by
//!    AP#15 audit T7: a band-aid wake leaves `has_pending() == false` yet
//!    `about_to_wait() == Soon`. The gate is `has_pending()`, NOT
//!    `NextWake::Soon`.
//!
//! 2. **Structural (band-aid-immune by deletion).** The
//!    `Runtime::mark_paint_dirty` body — sliced out of
//!    `crates/openapp-widget/src/runtime.rs` — references NEITHER the
//!    legacy closure (`repaint_request`) NOR the P4.2.0 band-aid
//!    (`needs_redraw`). The wake is rerouted to the one-state channel;
//!    the closure invoke is gone from the body (P4.2.4 deletes the
//!    residual closure infrastructure workspace-wide).
//!
//! # P4.28 BINDING (compositional-widget-through-runtime test pattern)
//!
//! The behavioral witness drives the production
//! `Runtime::dispatch_event` path via `HeadlessHarness::dispatch_event`
//! and reads `SignalRuntime::has_pending()`. A direct-paint
//! `PaintCtx::new(...)` or direct `widget.handle(...)` would not exercise
//! the dispatch arm at all — that anti-pattern is exactly the gap P4.28's
//! doctrine closes.

#![forbid(unsafe_code)]

use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::Modifiers;
use openapp_signals::SignalRuntime;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
//
// `openapp-signals` uses a process-global `OnceLock<ThreadId>` to enforce
// single-threaded access; cargo's per-test fresh threads would trip it.
// Mirrors `crates/openapp-widget/tests/p4_2_0_closure_wire_repaint_path.rs`.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

/// A minimal leaf that fills its parent's max so a MouseMove anywhere
/// inside the window hit-tests to it, driving the HOVER-set transition
/// arm in `Runtime::dispatch_event`. It ignores every event (the HOVER
/// pseudo-state bit is flipped by the runtime's transition arm, NOT by
/// the widget's own `handle`).
struct HoverableLeaf;

impl Renderable for HoverableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for HoverableLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness-one-state;
// mechanism=a runtime pseudo-state transition (hover) routes its wake
// through the framework's OWN pending-work channel (has_pending), NOT the
// repaint_request closure / needs_redraw bandage.
/// **ONE-STATE WITNESS — a pseudo-state transition (hover) MUST wake via
/// `SignalRuntime::has_pending()`, not the legacy closure / band-aid.**
#[test]
fn hover_transition_wakes_via_has_pending_not_the_closure_bandage() {
    on_main(|| {
        // Boot a hoverable leaf through the production runtime path.
        let app = WidgetApp::new(|| WidgetApp::root(HoverableLeaf));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warmup tick populates WidgetBounds so the MouseMove hit-tests.
        let _ = harness.tick();

        // Drain the pending-work channel so the transition's wake is
        // isolated (mirrors the committed P4.2.1 witnesses' precondition).
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[precondition] warmup drained so the transition's wake is isolated"
        );

        // MouseMove into the widget → HOVER-set arm → mark_paint_dirty.
        let inside = Point::new(DEFAULT_SIZE.width / 2.0, DEFAULT_SIZE.height / 2.0);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: inside,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // BAND-AID-IMMUNE: the transition must register on the framework's
        // own pending-work channel. has_pending() reads dirty_signals +
        // computations + the P4.2.3 pending-paint flag — it does NOT read
        // the P4.2.0 needs_redraw bandage — so the bandage cannot satisfy
        // this (PROVEN by AP#15 T7: a bandage wake leaves
        // has_pending()==false yet about_to_wait==Soon).
        assert!(
            SignalRuntime::has_pending(),
            "ONE-STATE WITNESS: a pseudo-state transition must wake via \
             has_pending(), not the per-window repaint closure / redraw \
             band-aid. has_pending() is the band-aid-immune gate (NOT \
             NextWake::Soon, which the band-aid CAN satisfy per AP#15 T7)."
        );

        // DEDUP-GATE corollary: after a flush, a no-op repeat MouseMove
        // (HOVER already set → set_pseudo_state_bit returns false →
        // mark_paint_dirty NOT called) leaves has_pending() false. This
        // pins that the wake is gated on the `changed` guard, not the
        // event itself.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[dedup precondition] flush drained the transition's wake"
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(inside.x + 5.0, inside.y + 5.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            !SignalRuntime::has_pending(),
            "DEDUP GATE: a no-op repeat MouseMove (HOVER already set) MUST \
             NOT re-arm has_pending() after a flush — the `if changed` \
             guard on set_pseudo_state_bit suppresses the redundant wake."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness-one-state-structural;
// mechanism=the Runtime::mark_paint_dirty body references NEITHER the
// repaint_request closure NOR the needs_redraw band-aid — band-aid-immune
// by deletion (the wake is rerouted to the one-state channel).
/// **STRUCTURAL WITNESS — `mark_paint_dirty`'s body no longer references
/// the legacy closure or the P4.2.0 band-aid.**
#[test]
fn mark_paint_dirty_no_longer_references_repaint_request() {
    // Slice the `fn mark_paint_dirty` body out of the runtime source.
    let src = include_str!("../../src/runtime.rs");
    let wrapper = method_body(src, "pub(crate) fn mark_paint_dirty(");
    assert!(
        wrapper.contains("Self::mark_paint_dirty_in("),
        "runtime wrapper must use the shared wake owner"
    );
    let body = method_body(src, "pub(crate) fn mark_paint_dirty_in(");

    assert!(
        !body.contains("repaint_request"),
        "P4.2.3 (AC#1): mark_paint_dirty must not call \
         (self.repaint_request)(); the wake is rerouted to the one-state \
         channel (SignalRuntime::mark_pending_paint). Body sliced:\n{body}"
    );
    assert!(
        !body.contains("needs_redraw"),
        "P4.2.3 (AC#2): the reroute must NOT depend on the P4.2.0 \
         needs_redraw band-aid (P4.2.4 deletes it). Body sliced:\n{body}"
    );
    // Positive co-assertion: the body DOES wake via the new one-state hook
    // (guards against an over-aggressive deletion that drops the wake
    // entirely — which would silently kill all 9 pseudo-state repaints).
    assert!(
        body.contains("SignalRuntime::mark_pending_paint_for("),
        "P4.2.3: mark_paint_dirty's body must still wake the loop — via \
         SignalRuntime::mark_pending_paint (the one-state pending-work \
         channel). The wake must be REROUTED, not dropped. Body sliced:\n{body}"
    );
}

/// Slice the body of `fn mark_paint_dirty` from the runtime source: from
/// the function signature line through its closing `    }` (4-space
/// indent — the method-level closing brace). Doc comments ABOVE the
/// signature are excluded so a doc-comment mention of `repaint_request`
/// elsewhere cannot mask a body reference.
fn method_body(src: &str, signature: &str) -> String {
    let sig_idx = src
        .find(signature)
        .expect("fn mark_paint_dirty signature must exist in runtime.rs");
    let after_sig = &src[sig_idx..];
    // The method body ends at the first line that is exactly the
    // 4-space-indented closing brace `    }` (method-level indent inside
    // an `impl`). Search for the line break followed by that token.
    let end_marker = "\n    }";
    let end_rel = after_sig
        .find(end_marker)
        .expect("fn mark_paint_dirty must have a 4-space-indented closing brace");
    // Include the closing brace token in the slice.
    after_sig[..end_rel + end_marker.len()].to_string()
}
