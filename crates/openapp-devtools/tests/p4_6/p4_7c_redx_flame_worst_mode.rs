//! **P4.7-completion REDX — the `Worst` Frame Flame Graph mode renders the
//! SLOWEST frame in the window (max `duration_ns`) as a classic single-frame
//! flame, NOT the most-recent one (Recent).**
//!
//! INTENTIONAL RED. EXPECTED TO FAIL until Phase 4.7-completion card **P4.7.14c**
//! (Recent / Worst / Timeline-select frame selection).
//!
//! # The gap this witness encodes (confirmed against the real source + a live drive)
//!
//! ARCH §15.5 (`docs/ARCHITECTURE.md`, grep `^\*\*Frame Flame Graph\.\*\*`):
//! the Frame Flame Graph answers "*where did this frame's time go* at a glance."
//! The user requested four selectable view modes; `Worst` is the
//! Brendan-Gregg "show me the SLOWEST frame" — the depth-0 `frame` slot with
//! the MAX `duration_ns` in the 60-frame window, rendered as the classic
//! single-frame flame (`compute_classic_flame_layout`).
//!
//! At HEAD (after 14a/14b, before 14c) the pane has the `FlameMode` enum + the
//! `flame_mode` signal + the mode-bar chips (14b), and the classic single-frame
//! layout (14a) — but **NO arm reads `flame_mode_get()` to SELECT a frame**.
//! Every mode (including `Worst`) renders 14a's hardwired Recent selection (the
//! LAST completed `frame`'s tree):
//!   - `flame_graph_paint.rs` (grep `recent_root_id`) unconditionally picks the
//!     last local-root `frame` with `duration_ns > 0` — there is no
//!     `match pane.flame_mode_get()` dispatch, no `max_by_key(duration_ns)`
//!     Worst arm, no group-by-frame bucketing.
//!
//! So setting `Worst` renders the SAME frame as Recent. This witness references
//! the `set_flame_mode` / `FlameMode` API (14b) so it compiles once 14b's API
//! exists, and goes RED-against-the-unwired-dispatch → GREEN when 14c's Worst
//! arm selects the max-duration bucket. (Failure is a runtime assertion, never
//! a build error, once 14b's API exists.)
//!
//! # The observable (band-aid-immune — never a proxy)
//!
//! Drives the production-shape pane harness, injects a HUGE `duration_ns` into
//! ONE specific frame (capturing its id) via the Seam-B
//! `tick_with_injected_frame_duration` (a real `SpanExit` override through the
//! LIVE shared ring, read by the real `FrameFlameGraph::collect`), then drives
//! MORE ticks so a DIFFERENT (later, organic-duration) frame becomes the
//! most-recent completed one. With that setup:
//!   (a) **`Worst` renders the injected slowest frame.** After
//!       `set_flame_mode(FlameMode::Worst)` + a tick, the SINGLE non-degenerate
//!       depth-0 root's `duration_ns` (read from the EXACT painted rects via
//!       `painted_bars_detailed()`) equals the injected max `N`.
//!   (b) **It is DISTINCT from the most-recent frame.** After selecting the
//!       most-recent COMPLETED frame in the user-facing `Timeline` mode
//!       (`set_flame_mode(FlameMode::Timeline)` + `select_frame(most_recent)`) +
//!       a tick, the single root's `duration_ns` is `!= N` (the most-recent
//!       organic frame, not the slowest).
//!
//! **Why Timeline-select, not `Recent`.** The `Recent` mode-bar chip was removed
//! (it flashes under a busy trace stream; it survives only as a programmatic
//! variant), so the witness expresses "the most-recent frame" through a
//! USER-FACING path: `Timeline` mode drilled into the most-recent completed
//! frame, which renders THAT frame's classic single-frame flame — the same
//! distinctness check (slowest ≠ most-recent) without coupling to a retired,
//! non-user-selectable mode.
//!
//! Band-aid-immune: a const / setter-stub / `flame_mode()` proxy cannot make the
//! RENDERED root's `duration_ns` simultaneously equal the injected max under
//! `Worst` AND differ from it under the Timeline-selected most-recent frame —
//! only a genuine `max_by_key(duration_ns)` bucket selection (distinct from the
//! explicitly-selected most-recent frame) produces both.
//!
//! # AP#18 revert-replay
//!
//! Reverting the Step-2 `Worst` arm (the `max_by_key(duration_ns)` selection)
//! re-collapses `Worst` onto the most-recent frame (14a's recent-of-one
//! selection) → the rendered root's `duration_ns` is the organic recent value,
//! not `N` → observable (a) re-REDs (and (b)'s distinctness collapses).
//!
//! # DO NOT delete or `#[ignore]` this witness.
//! It is an acceptance gate (AC-1) for Phase 4.7-completion card P4.7.14c.
//! Registry: `docs/build/phase4.7-completion/INDEX.md`.

// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=ap15-red-witness; mechanism=worst_mode_renders_max_duration_frame_classic_flame via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window) + Seam-B tick_with_injected_frame_duration (a real SpanExit override of ONE frame's duration through the LIVE shared ring, read by the real FrameFlameGraph::collect) + set_flame_mode(Worst) — reading the pane's EXACT painted rects (painted_bars_detailed: name/depth/duration_ns/rect) and asserting the SINGLE non-degenerate depth-0 root's duration_ns equals the injected max AND, under the user-facing Timeline mode drilled into the most-recent completed frame (set_flame_mode(Timeline)+select_frame), differs from it; NOT a return-value / flame_mode()-const / span-fired proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{new_pane_harness, FlameWitnessHarness, RingSnapshot};
use common::on_main;

use openapp_devtools::{FlameMode, FrameFlameGraphPane, PaintedBar};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

/// A depth-0 bar narrower than this (logical px) is the degenerate in-flight
/// `frame` sliver (`duration_ns = 0` → `MIN_TICK_PX`-floored width) and is NOT
/// counted as a rendered root — only genuine completed-frame roots count.
const MIN_REAL_ROOT_WIDTH: f32 = 8.0;

/// The injected "slowest frame" duration: ~1 second, comfortably above any
/// organic headless-harness frame duration (microseconds to low ms). So the
/// frame this is injected into is unambiguously the window's MAX.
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
        .expect("[P4.7c-REDX 14c] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// The single non-degenerate depth-0 root in the pane's most-recent paint.
/// Asserts EXACTLY one such root (a classic single-frame flame is one
/// call-tree → one base root) and returns it.
fn single_real_root(bars: &[PaintedBar]) -> PaintedBar {
    let real_roots: Vec<&PaintedBar> = bars
        .iter()
        .filter(|b| b.depth == 0 && b.rect.size.width >= MIN_REAL_ROOT_WIDTH)
        .collect();
    assert_eq!(
        real_roots.len(),
        1,
        "[P4.7c-REDX 14c] every classic-flame arm (Recent / Worst / Timeline-selected) renders \
         ONE frame's tree → exactly ONE non-degenerate depth-0 root. Saw {} (widths {:?}).",
        real_roots.len(),
        real_roots
            .iter()
            .map(|b| b.rect.size.width)
            .collect::<Vec<_>>(),
    );
    real_roots[0].clone()
}

// ════════════════════════════════════════════════════════════════════════
//  AC-1 — Worst renders the SLOWEST (injected-max) frame, distinct from Recent
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD** (after 14a/14b: no `flame_mode_get()` dispatch / no Worst
/// `max_by_key(duration_ns)` arm — Worst renders the Recent selection). GREEN
/// when 14c lands: `Worst` selects the window's max-`duration_ns` frame bucket
/// and renders its classic single-frame flame.
#[test]
fn worst_mode_renders_max_duration_frame_distinct_from_recent() {
    on_main(|| {
        // 60-frame window so the injected frame stays in-window after the
        // later ticks that advance the Recent selection past it.
        let mut h = new_pane_harness(60);

        // Warm up a few frames, then inject the HUGE duration into ONE frame
        // (Seam B ticks once internally, then overrides that frame's observed
        // duration through the live ring). Capture its id.
        for _ in 0..3 {
            let _ = h.tick();
        }
        let slow_id = h
            .tick_with_injected_frame_duration(INJECTED_MAX_NS)
            .expect("[P4.7c-REDX 14c] Seam B must produce + override a real `frame` span");

        // Drive MORE ticks so a DIFFERENT (later, organic-duration) frame
        // becomes the most-recent completed one — so Recent != the slow frame.
        for _ in 0..5 {
            let _ = h.tick();
        }

        // ── (a) Worst → the injected slowest frame's tree ──────────────────
        with_pane(&h, |p| p.set_flame_mode(FlameMode::Worst));
        let _ = h.tick();
        let worst_bars = with_pane(&h, |p| p.painted_bars_detailed());
        assert!(
            !worst_bars.is_empty(),
            "[P4.7c-REDX 14c / AC-1] the Worst-mode drive must paint data-bearing flame bars; \
             got none (harness mis-wire — the pane rendered the empty hint)."
        );
        let worst_root = single_real_root(&worst_bars);
        assert_eq!(
            worst_root.name, "frame",
            "[P4.7c-REDX 14c / AC-1] the Worst-mode root must be the `frame` span; got {:?}",
            worst_root.name
        );
        assert_eq!(
            worst_root.duration_ns, INJECTED_MAX_NS,
            "[P4.7c-REDX 14c / AC-1] `Worst` must render the SLOWEST frame (max `duration_ns` in \
             the window). The rendered root's `duration_ns` is {} but the injected max (frame id \
             {slow_id:?}) is {INJECTED_MAX_NS}. The Worst arm must bucket by depth-0 `frame` slot \
             and pick `max_by_key(duration_ns)` — at the pre-14c baseline it renders the \
             most-recent (last) frame.",
            worst_root.duration_ns,
        );

        // ── (b) Timeline-select(most-recent) → a DIFFERENT (organic) frame ──
        //
        // Express "the most-recent frame" through the USER-FACING `Timeline`
        // mode drilled into the most-recent COMPLETED frame (the `Recent` chip
        // was removed from the mode bar). The most-recent completed `frame` span
        // id is read from the live ring (`RingSnapshot`); `select_frame` drills
        // Timeline into it, which renders THAT frame's classic single-frame
        // flame — the same distinctness check (slowest ≠ most-recent), via a
        // mode the user can actually reach.
        let recent_id = RingSnapshot::take()
            .and_then(|s| s.most_recent_frame_id)
            .expect("[P4.7c-REDX 14c / AC-1] the live ring must hold a most-recent `frame` span");
        assert_ne!(
            recent_id, slow_id,
            "[P4.7c-REDX 14c / AC-1] precondition: the later ticks must have made a DIFFERENT \
             frame (id {recent_id:?}) the most-recent completed one, distinct from the injected \
             slow frame (id {slow_id:?}) — otherwise the distinctness check below is vacuous."
        );
        with_pane(&h, |p| {
            p.set_flame_mode(FlameMode::Timeline);
            p.select_frame(recent_id);
        });
        let _ = h.tick();
        let recent_bars = with_pane(&h, |p| p.painted_bars_detailed());
        let recent_root = single_real_root(&recent_bars);
        assert_eq!(
            recent_root.id, recent_id,
            "[P4.7c-REDX 14c / AC-1] the Timeline-selected view must render the EXACT frame it was \
             drilled into (id {recent_id:?}); rendered root id is {:?}.",
            recent_root.id,
        );
        assert_ne!(
            recent_root.duration_ns, INJECTED_MAX_NS,
            "[P4.7c-REDX 14c / AC-1] the most-recent frame (Timeline-selected) must NOT be the \
             slowest. Its `duration_ns` equals the injected max {INJECTED_MAX_NS} — so Worst and \
             the most-recent frame rendered the SAME frame, proving the Worst arm did not genuinely \
             select a distinct max-duration frame. (The most-recent organic frame's duration must \
             differ from the ~1s injected outlier.)",
        );
        assert_ne!(
            worst_root.id, recent_root.id,
            "[P4.7c-REDX 14c / AC-1] the Worst root (id {:?}) and the most-recent frame (id {:?}) \
             must be DIFFERENT frames — Worst selects the slowest, the Timeline drill the \
             most-recent. They are the same id, so the Worst arm did not select a distinct frame.",
            worst_root.id, recent_root.id,
        );
    });
}
