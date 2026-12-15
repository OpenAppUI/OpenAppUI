//! **P4.7-completion REDX — the DEFAULT Frame Flame Graph view renders ONE
//! frame's span tree as a classic Brendan-Gregg flame, NOT all `frame_window`
//! frames tiled side-by-side along one wall-time X axis.**
//!
//! INTENTIONAL RED at the pre-14a baseline. GREEN since card 14a (classic
//! single-frame layout) + 14c (Recent/Worst/Timeline selection).
//!
//! # Default-mode update (the flame "Recent" mode-bar removal)
//!
//! This witness pre-dated the mode-bar redesign that **removed `Recent` as a
//! user-selectable mode-bar chip**. `Recent` re-renders the newest frame on
//! every paint, so under a busy trace stream the default view flashed/stuttered;
//! the stable [`FlameMode::Worst`] (the slowest frame — which does not change on
//! every paint) is now the constructed `#[default]` view. `Recent` is retained
//! only as a programmatic variant (no chip).
//!
//! That redesign does NOT touch the invariant this witness pins. Both `Recent`
//! and `Worst` (and Timeline-with-a-selected-frame) are CLASSIC single-frame
//! flames — exactly ONE depth-0 `frame` root with its sub-spans stacked above.
//! The defect this guards against is the OLD all-frames-tiled layout, where
//! every completed `frame` in the window got its own depth-0 bar at a distinct
//! X origin. The witness therefore asserts the **default view** (now `Worst`)
//! renders exactly ONE non-degenerate depth-0 `frame` root with descendants —
//! the same structural invariant, re-pointed at the new default.
//!
//! # The gap this witness encodes (confirmed against the real source + a live drive)
//!
//! ARCH §15.5 (`docs/ARCHITECTURE.md`, grep `^\*\*Frame Flame Graph\.\*\*`):
//! the Frame Flame Graph is "the default view … identifies *where did this
//! frame's time go* at a glance." A CLASSIC Brendan-Gregg flame shows ONE
//! call-tree: a single root spans the base, children stack above.
//!
//! At the pre-14a baseline the renderer instead tiled ALL `frame_window` frames
//! LEFT-TO-RIGHT along one shared wall-time X axis:
//!   - `compute_bar_layout` (`flame_graph_layout.rs`, grep `frame_origin_x`)
//!     advances `next_min_x` per depth-0 `frame` slot, so EVERY completed
//!     `frame` in the window gets its own depth-0 bar at a distinct X origin.
//!   - a live `new_pane_harness` + multi-tick drive painted MANY depth-0
//!     `frame` bars (one per completed window frame), not the single root a
//!     classic flame has.
//!
//! # Determinism (why Seam B + a default-mode repaint kick)
//!
//! The pane paints *inside* its own `Runtime::tick` frame span, so the
//! most-recent `frame` SpanEnter at paint time is the in-flight one
//! (`duration_ns = 0`). The default `Worst` arm selects the window's
//! MAX-`duration_ns` COMPLETED frame, which requires a real completed frame
//! whose `SpanExit` duration has landed in the live ring. Organic
//! headless-harness frame durations are tiny + the shared process-global ring's
//! warmth is test-ORDER dependent, so we make the witness deterministic by
//! injecting ONE real completed frame's `duration_ns` through the live ring
//! (Seam B `tick_with_injected_frame_duration` — a real `SpanExit` override of a
//! genuinely-produced `frame` span, read by the real `FrameFlameGraph::collect`)
//! and then re-asserting the pane's OWN default mode so its one-state repaint
//! re-runs the paint pass with the now-data-bearing ring. We do NOT change the
//! mode (we write back the value `flame_mode()` already reports) — the witness
//! tests the *default* view, just forced to actually render. This is the same
//! Seam-B mechanism the twin `p4_7c_redx_flame_worst_mode` witness uses.
//!
//! # Why this is band-aid-immune
//!
//! It pairs the default-mode precondition with two invariants over the EXACT
//! painted rects (`painted_bars_detailed`), the single source of truth the click
//! hit-test also resolves against:
//!   (a) exactly ONE non-degenerate depth-0 bar is painted (the single root) —
//!       a const tweak cannot collapse the tiled frame bars into one without
//!       genuinely selecting a single frame's tree;
//!   (b) that one root is named `"frame"` AND carries real descendants (≥1
//!       depth-≥1 bar in its subtree) — so the fix cannot "pass" by dropping
//!       to an empty/degenerate single bar.
//!
//! # AP#18 revert-replay
//!
//! Reverting the single-frame selection (restoring the all-frames-tiled
//! `compute_bar_layout` drive into the default mode) re-REDs this witness:
//! multiple depth-0 `frame` bars reappear and assertion (a) fails again.
//!
//! # DO NOT delete or `#[ignore]` this witness.
//! It is an acceptance gate for Phase 4.7-completion. Registry:
//! `docs/build/phase4.7-completion/INDEX.md`.

// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=ap15-red-witness; mechanism=default_mode_renders_one_frame_classic_flame via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window) + Seam-B tick_with_injected_frame_duration (a real SpanExit override of ONE frame's duration through the LIVE shared ring, read by the real FrameFlameGraph::collect) + a default-mode repaint kick (set_flame_mode(flame_mode()) — same value, forces the one-state repaint) — reading the pane's EXACT painted rects (painted_bars_detailed: name/depth/duration_ns/parent/rect) and asserting the DEFAULT view (FlameMode::Worst) paints exactly ONE non-degenerate depth-0 `frame` root with real descendants — NOT all frame_window frames tiled along one wall-time X axis; NOT a return-value / const / span-fired proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{new_pane_harness, FlameWitnessHarness};
use common::on_main;

use openapp_devtools::{FlameMode, FrameFlameGraphPane, PaintedBar};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

/// A depth-0 bar narrower than this (logical px) is the degenerate in-flight
/// `frame` sliver (`duration_ns = 0` → `MIN_TICK_PX`-floored width) and is NOT
/// counted as a rendered root — only genuine completed-frame roots count.
const MIN_REAL_ROOT_WIDTH: f32 = 8.0;

/// The injected "completed frame" duration: ~1 second, comfortably above any
/// organic headless-harness frame duration (microseconds to low ms), so the
/// frame this lands on is unambiguously the window's MAX — the frame the default
/// `Worst` arm selects regardless of test-order ring warmth.
const INJECTED_MAX_NS: u64 = 999_999_999;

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
        .expect("[P4.7c-REDX] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// **GREEN since 14a/14c.** The default view paints exactly ONE frame's tree as
/// a classic flame (one depth-0 root with descendants). RED at the pre-14a
/// baseline, where the default tiled all `frame_window` frames side-by-side
/// (many depth-0 `frame` bars).
#[test]
fn default_view_renders_exactly_one_frame_classic_flame() {
    on_main(|| {
        let mut h = new_pane_harness(60);

        // Precondition: the constructed default mode is the stable `Worst` view
        // (the `#[default]` after the Recent mode-bar removal), NOT `Recent`.
        // This pins the re-pointing — if a future change flips the default back
        // to `Recent` (which flashes under load) this assertion catches it.
        let default_mode = with_pane(&h, |p| p.flame_mode());
        assert_eq!(
            default_mode,
            FlameMode::Worst,
            "[P4.7c-REDX] the constructed default Frame Flame Graph view must be the stable \
             `FlameMode::Worst` (the `#[default]` since `Recent` was removed from the mode bar — \
             `Recent` flashes under a busy trace stream); got {default_mode:?}."
        );

        // Warm a few organic frames, then inject ONE real completed frame's
        // duration through the live ring (Seam B), so the window holds a
        // Worst-selectable completed frame deterministically (independent of
        // organic timing + shared-ring test-order warmth).
        for _ in 0..3 {
            let _ = h.tick();
        }
        let _ = h
            .tick_with_injected_frame_duration(INJECTED_MAX_NS)
            .expect("[P4.7c-REDX] Seam B must produce + override a real `frame` span");
        for _ in 0..2 {
            let _ = h.tick();
        }

        // Force the DEFAULT view to actually render: write back the value
        // `flame_mode()` already reports (NOT a mode change) so the pane's
        // one-state repaint re-runs the paint pass against the now-data-bearing
        // ring. (The pane's first paint saw an empty ring → early-returned the
        // hint before reading `flame_mode_get()`, so no organic repaint was
        // enqueued; this kick is the harness-deterministic equivalent of the
        // production reactive re-render.)
        with_pane(&h, |p| p.set_flame_mode(default_mode));
        let _ = h.tick();

        let bars = with_pane(&h, |p| p.painted_bars_detailed());
        assert!(
            !bars.is_empty(),
            "[P4.7c-REDX] the production drive must paint data-bearing flame bars; got none \
             (harness mis-wire — the pane rendered the empty hint)."
        );

        // (a) Exactly ONE non-degenerate depth-0 root. A classic flame is ONE
        // call-tree → ONE base root. RED at the pre-14a baseline: the
        // all-frames-tiled layout paints one depth-0 `frame` bar PER completed
        // window frame.
        let real_roots: Vec<&PaintedBar> = bars
            .iter()
            .filter(|b| b.depth == 0 && b.rect.size.width >= MIN_REAL_ROOT_WIDTH)
            .collect();
        assert_eq!(
            real_roots.len(),
            1,
            "[P4.7c-REDX] the default classic flame renders ONE frame's tree → exactly ONE \
             non-degenerate depth-0 root. Saw {} depth-0 roots (widths {:?}). The pre-14a layout \
             tiled all `frame_window` frames side-by-side along one wall-time X axis \
             (compute_bar_layout advances `next_min_x` per depth-0 `frame` slot). The default \
             view must render only the selected single `frame` span's tree as a classic flame.",
            real_roots.len(),
            real_roots
                .iter()
                .map(|b| b.rect.size.width)
                .collect::<Vec<_>>(),
        );

        // (b) The single root is a `frame` span carrying real descendants — so
        // the fix cannot pass by collapsing to an empty/degenerate single bar.
        let root = real_roots[0];
        assert_eq!(
            root.name, "frame",
            "[P4.7c-REDX] the single default-mode root must be the `frame` span; got {:?}",
            root.name
        );
        let has_descendant = bars
            .iter()
            .any(|b| b.depth >= 1 && b.parent == Some(root.id));
        assert!(
            has_descendant,
            "[P4.7c-REDX] the single default-mode `frame` root must carry real descendants \
             (a classic flame stacks the frame's sub-spans above the root); none found under \
             root id {:?}.",
            root.id
        );
    });
}
