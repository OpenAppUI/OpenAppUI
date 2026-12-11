//! **P4.7-completion REDX — the `Timeline` Frame Flame Graph mode renders the
//! 60-frame wall-time OVERVIEW (multiple depth-0 `frame` bars via the retained
//! `compute_bar_layout`); clicking a frame bar drills into THAT frame's classic
//! single-frame flame, and a "← Back" chip restores the overview.**
//!
//! INTENTIONAL RED. EXPECTED TO FAIL until Phase 4.7-completion card **P4.7.14c**
//! (Recent / Worst / Timeline-select frame selection).
//!
//! # The gap this witness encodes (confirmed against the real source + a live drive)
//!
//! ARCH §15.5 (`docs/ARCHITECTURE.md`, grep `^\*\*Frame Flame Graph\.\*\*`): the
//! user requested four selectable view modes. `Timeline` is the wall-time
//! OVERVIEW of every window frame side-by-side — the geometry the RETAINED
//! `compute_bar_layout` (`flame_graph_layout.rs`, grep `pub(super) fn
//! compute_bar_layout`) produces — with a drill-in: clicking a frame bar shows
//! THAT frame's classic single-frame flame.
//!
//! At HEAD (after 14a/14b, before 14c) the pane has the `FlameMode` enum + the
//! `flame_mode` / `selected_frame` signals + accessors (14b) and BOTH layout
//! functions (14a) — but **NO arm reads `flame_mode_get()` to dispatch**, and
//! the `Widget::handle` `MouseDown` path has **NO Timeline frame-click
//! branch**:
//!   - `flame_graph_paint.rs` (grep `recent_root_id`) hardwires 14a's classic
//!     Recent render for EVERY mode — Timeline does NOT route to
//!     `compute_bar_layout`, so it paints ONE root, not the multi-root overview.
//!   - `flame_graph.rs` `Widget::handle` (grep `fn handle`) routes a
//!     flame-body `MouseDown` to `drill_into` (the span-subtree `focused_span`
//!     drill) — there is NO `selected_frame` frame-drill, no
//!     `select_frame(frame_slot_id)` call.
//!
//! So Timeline mode neither shows the overview nor drills a frame. This witness
//! references the `set_flame_mode` / `selected_frame` / `FlameMode` API (14b) so
//! it compiles once 14b's API exists, and goes RED-against-the-unwired-dispatch
//! → GREEN when 14c's Timeline overview + frame-click drill land. (Failure is a
//! runtime assertion, never a build error, once 14b's API exists.)
//!
//! # The observable (band-aid-immune — never a proxy)
//!
//! Drives the production-shape pane harness:
//!   (a) **Overview = multiple roots via `compute_bar_layout`.** After
//!       `set_flame_mode(FlameMode::Timeline)` + a tick, the pane paints
//!       MULTIPLE non-degenerate depth-0 `frame` bars (the tiled wall-time
//!       overview), read from the EXACT painted rects (`painted_bars_detailed`).
//!   (b) **A frame-bar click drills into THAT frame's classic flame.** A
//!       `MouseDown` synthesized at a NON-LAST frame bar's center, driven through
//!       the PRODUCTION hit-test (`tick_with_events` → `Widget::handle`),
//!       sets `selected_frame()` to the clicked frame's id, and the NEXT render
//!       is a CLASSIC single-frame flame of THAT frame: exactly ONE
//!       non-degenerate depth-0 root, with area-filling rows ≥ 14px (the classic
//!       single-frame shape, NOT the thin tiled overview).
//!   (c) **"← Back" restores the overview.** A `MouseDown` on the back chip
//!       (`compute_back_chip_rect`) clears `selected_frame()` to `None` and the
//!       multi-root overview returns.
//!
//! Band-aid-immune: pins the post-click render to a single-frame classic flame
//! of the SPECIFIC clicked frame (its id + its tall area-filling rows), not a
//! state-only toggle. A const / setter-stub cannot produce the overview's many
//! roots, then collapse to exactly the clicked frame's tall-row classic flame,
//! then restore the many roots.
//!
//! # AP#18 revert-replay
//!
//! Reverting the Step-2 Timeline-selected branch (or the Step-3
//! `select_frame` wiring) restores the overview after the click (or never sets
//! `selected_frame`) → observable (b)'s "exactly one tall-row root after click"
//! re-REDs.
//!
//! # DO NOT delete or `#[ignore]` this witness.
//! It is an acceptance gate (AC-2) for Phase 4.7-completion card P4.7.14c.
//! Registry: `docs/build/phase4.7-completion/INDEX.md`.

// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=ap15-red-witness; mechanism=timeline_mode_overview_then_frame_click_drill via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window) + set_flame_mode(Timeline) + a MouseDown at a NON-LAST frame bar's EXACT painted rect (painted_bars_detailed depth-0 `frame`) driven through the production Widget::handle (tick_with_events -> Runtime::tick step-1 drain) — asserting the overview paints MULTIPLE depth-0 `frame` roots (compute_bar_layout reuse), the click sets selected_frame() to the clicked frame's id AND the next render is EXACTLY ONE classic single-frame root with area-filling rows >=14px, and a Back-chip MouseDown clears selected_frame() restoring the multi-root overview; NOT a return-value / flame_mode()-const / span-fired proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{new_pane_harness, FlameWitnessHarness};
use common::on_main;

use openapp_devtools::{FlameMode, FrameFlameGraphPane, PaintedBar};
use openapp_geo::{Point, Rect};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_trace::SpanId;
use openapp_widget::WidgetApp;

/// A depth-0 bar narrower than this (logical px) is the degenerate in-flight
/// `frame` sliver (`duration_ns = 0` → `MIN_TICK_PX`-floored width) and is NOT
/// counted as a rendered overview root.
const MIN_REAL_ROOT_WIDTH: f32 = 8.0;

/// The classic single-frame flame's readable-row floor (logical px). The
/// classic layout area-fills with `row_h ∈ [16, 64]` (`CLASSIC_MIN_ROW_H`);
/// the thin tiled OVERVIEW uses `ROW_HEIGHT = 5`. So a post-click classic
/// render has rows comfortably ≥ this floor while the overview's do not —
/// pinning the post-click shape to the classic single-frame flame, not the
/// thin overview. Mirrors the `p4_7_redx_flame_graph_classic_redesign` W1
/// `MIN_READABLE_ROW_H` floor.
const MIN_READABLE_ROW_H: f32 = 14.0;

/// Borrow the root [`FrameFlameGraphPane`] (the App root in `new_pane_harness`).
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.7c-REDX 14c] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// Center of a logical-pixel rect.
fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// The non-degenerate depth-0 `frame` roots in a painted-bar set, in paint
/// order.
fn real_frame_roots(bars: &[PaintedBar]) -> Vec<&PaintedBar> {
    bars.iter()
        .filter(|b| b.depth == 0 && b.name == "frame" && b.rect.size.width >= MIN_REAL_ROOT_WIDTH)
        .collect()
}

// ════════════════════════════════════════════════════════════════════════
//  AC-2 — Timeline overview (multi-root) → frame click drill → Back restore
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD** (after 14a/14b: Timeline renders 14a's single Recent root,
/// not the overview; no Timeline frame-click branch). GREEN when 14c lands:
/// Timeline reuses `compute_bar_layout` for the multi-root overview, a frame
/// click sets `selected_frame` + renders that frame's classic flame, and Back
/// clears it.
#[test]
fn timeline_overview_then_frame_click_drills_into_that_frames_classic_flame() {
    on_main(|| {
        // Real trace emission, with deterministic monotonic timestamps: host
        // scheduling/Skia startup must not dwarf later frame widths below the
        // unchanged 8px root floor. The clock advances on each trace probe.
        let _clock = openapp_trace::__freeze_clock_for_test(1_000_000, 1_000_000);
        // 60-frame window + many ticks so the overview tiles MULTIPLE frames.
        let mut h = new_pane_harness(60);
        for _ in 0..10 {
            let _ = h.tick();
        }

        // Freeze capture using the production observer suppression boundary;
        // the following real input/paint ticks inspect completed frames and
        // cannot move the wall-time domain or append an in-flight child.
        let _observer = openapp_trace::DevToolsScopeGuard::new();

        // ── (a) Timeline overview paints MULTIPLE depth-0 `frame` roots ────
        with_pane(&h, |p| p.set_flame_mode(FlameMode::Timeline));
        h.app()
            .runtime(WindowId::MAIN)
            .expect("pane runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = h.tick();
        let overview = with_pane(&h, |p| p.painted_bars_detailed());
        assert!(
            !overview.is_empty(),
            "[P4.7c-REDX 14c / AC-2] the Timeline-mode drive must paint data-bearing flame bars; \
             got none (harness mis-wire — the pane rendered the empty hint)."
        );
        let overview_roots = real_frame_roots(&overview);
        assert!(
            overview_roots.len() >= 2,
            "[P4.7c-REDX 14c / AC-2] the Timeline OVERVIEW must reuse `compute_bar_layout` and \
             tile MULTIPLE depth-0 `frame` bars side-by-side along the wall-time X axis; saw {} \
             non-degenerate depth-0 `frame` root(s). At HEAD Timeline renders 14a's single Recent \
             classic flame (one root) — the Timeline arm must route the unselected overview to \
             `compute_bar_layout`.",
            overview_roots.len(),
        );

        // Pick a NON-LAST frame bar (so the drill is not just "the recent
        // frame"). Capture its id + click point from the EXACT painted rect.
        let target = overview_roots[0];
        let target_id: SpanId = target.id;
        let (cx, cy) = rect_center(crate::common::flame_native::committed_rect(&h, target.rect));
        // Precondition: nothing drilled yet.
        let before = with_pane(&h, |p| p.selected_frame());
        assert_eq!(
            before, None,
            "[P4.7c-REDX 14c / AC-2] precondition: no frame is drilled before the click; got \
             {before:?}."
        );

        // ── (b) Click the frame bar through the PRODUCTION hit-test ────────
        // `tick_with_events` routes the MouseDown through the real
        // `Runtime::tick` step-1 drain → `Widget::handle`, exactly as a
        // real user click would.
        h.tick_with_events(&[{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        }]);
        let selected = with_pane(&h, |p| p.selected_frame());
        assert_eq!(
            selected,
            Some(target_id),
            "[P4.7c-REDX 14c / AC-2] clicking the Timeline frame bar (center {cx:.1},{cy:.1}, id \
             {target_id:?}) through the production hit-test must set `selected_frame()` to that \
             frame's depth-0 `frame` slot id; got {selected:?}. The handler's Timeline branch must \
             resolve the hit bar's depth-0 `frame` slot and call `select_frame(id)`."
        );

        // The render after the click is a CLASSIC single-frame flame of the
        // clicked frame: exactly ONE non-degenerate depth-0 root, with
        // area-filling rows ≥ 14px (NOT the thin 5px overview rows).
        let _ = h.tick();
        let drilled = with_pane(&h, |p| p.painted_bars_detailed());
        let drilled_roots: Vec<&PaintedBar> = drilled
            .iter()
            .filter(|b| b.depth == 0 && b.rect.size.width >= MIN_REAL_ROOT_WIDTH)
            .collect();
        assert_eq!(
            drilled_roots.len(),
            1,
            "[P4.7c-REDX 14c / AC-2] after the Timeline frame click the view must drill into THAT \
             frame's CLASSIC single-frame flame → exactly ONE non-degenerate depth-0 root; saw {} \
             (widths {:?}). A state-only toggle that kept the overview would leave many roots.",
            drilled_roots.len(),
            drilled_roots
                .iter()
                .map(|b| b.rect.size.width)
                .collect::<Vec<_>>(),
        );
        let drilled_root = drilled_roots[0];
        assert_eq!(
            drilled_root.id, target_id,
            "[P4.7c-REDX 14c / AC-2] the drilled-in classic flame must be the SPECIFIC clicked \
             frame (id {target_id:?}); rendered root id is {:?}. The Timeline-selected arm must \
             look up the `selected_frame` bucket, not just any frame.",
            drilled_root.id,
        );
        // Area-filling rows ≥ 14px → the classic single-frame shape, NOT the
        // thin tiled overview (whose rows are ROW_HEIGHT = 5px).
        assert!(
            drilled_root.rect.size.height >= MIN_READABLE_ROW_H,
            "[P4.7c-REDX 14c / AC-2] the drilled-in flame must use the CLASSIC area-fill row \
             height (≥ {MIN_READABLE_ROW_H}px), proving it routed to `compute_classic_flame_layout` \
             — NOT the thin tiled overview (`ROW_HEIGHT = 5`). Rendered root height is {:.1}px.",
            drilled_root.rect.size.height,
        );

        // ── (c) "← Back" clears the selection + restores the overview ──────
        let bounds = with_pane(&h, |p| p.painted_bars_snapshot());
        let _ = bounds; // (the back chip rect is derived from last_painted_bounds inside the pane)
                        // The back chip lives at the LEFT edge of the header strip
                        // (`compute_back_chip_rect`): logical (PADDING + BACK_CHIP_WIDTH/2,
                        // PADDING + (HEADER_HEIGHT-4)/2) against the full-surface pane bounds
                        // anchored at (0, 0). PADDING = 12, BACK_CHIP_WIDTH = 64,
                        // HEADER_HEIGHT = 24 → center ≈ (44, 22).
        let back_cx = 12.0 + 64.0 / 2.0;
        let back_cy = 12.0 + (24.0 - 4.0) / 2.0;
        h.tick_with_events(&[{
            let __w606_input_0 = back_cx;
            let __w606_input_1 = back_cy;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        }]);
        let after_back = with_pane(&h, |p| p.selected_frame());
        assert_eq!(
            after_back, None,
            "[P4.7c-REDX 14c / AC-2] a MouseDown on the \"← Back\" chip (center \
             {back_cx:.1},{back_cy:.1}) must clear `selected_frame()` to None; got {after_back:?}. \
             The Timeline branch must check the Back chip first when a frame is selected and call \
             `clear_selected_frame()`."
        );

        // The overview's multiple roots return.
        let _ = h.tick();
        let restored = with_pane(&h, |p| p.painted_bars_detailed());
        let restored_roots = real_frame_roots(&restored);
        assert!(
            restored_roots.len() >= 2,
            "[P4.7c-REDX 14c / AC-2] after \"← Back\" the Timeline OVERVIEW must return (multiple \
             depth-0 `frame` roots via `compute_bar_layout`); saw {}. Clearing `selected_frame` \
             must restore the unselected overview render.",
            restored_roots.len(),
        );
    });
}
