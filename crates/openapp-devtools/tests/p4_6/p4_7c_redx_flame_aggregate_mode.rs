//! INTENTIONAL RED
//!
//! EXPECTED TO FAIL until Phase 4.7-completion card P4.7.14d
//! (Aggregate mode — same-stack merge across the window).
//!
//! Gap: crates/openapp-devtools/src/inner/panes_widget/flame_graph_layout.rs:341
//! (compute_bar_layout is the ONLY layout path; no aggregate_merge / no
//! FlameMode::Aggregate arm) and flame_graph_paint.rs:209 (single
//! compute_bar_layout call, no Aggregate dispatch).
//!
//! Why RED: at HEAD there is no Aggregate merge. set_flame_mode(FlameMode::
//! Aggregate) does not exist before P4.7.14b, and even once it does, until 14d
//! the Aggregate arm is a placeholder (falls through to Recent or empty), so
//! painted_bars_detailed() carries one frame's per-stack durations, NOT the
//! cross-window SUM, and N copies of each NAME path exist (one per frame), not
//! one merged bar per path.
//!
//! AP#18 revert-replay: reverting the aggregate_merge wiring (or its paint arm)
//! re-collapses Aggregate to a single frame / per-frame copies, so the merged
//! bar's duration_ns no longer equals the cross-frame SUM and the per-path count
//! is no longer one — this witness re-REDs. The equality + the count are
//! band-aid-immune: a const cannot make a bar's duration equal the cross-frame
//! SUM while also collapsing the per-path count to exactly one.
//!
//! DO NOT delete, weaken, or #[ignore] this witness — it is the P4.7.14d
//! acceptance gate.
//!
//! Registry: docs/build/phase4.7-completion/INDEX.md (RED-test registry).
//!
//! # The observable (band-aid-immune — never a proxy)
//!
//! Drives the production-shape pane harness (install_devtools → WidgetApp::draw
//! → Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window).
//! To make the cross-window SUM EXACT (no organic-duration noise), two completed
//! `frame` spans get a KNOWN huge duration injected via the Seam-B
//! `tick_with_injected_frame_duration` (a real `SpanExit` override of ONE frame's
//! duration through the LIVE shared ring, read by the real
//! `FrameFlameGraph::collect`). Then `set_flame_mode(FlameMode::Aggregate)` + a
//! tick renders the merged flame.
//!
//!   - **Observable (a) — the SUM, averaged (D-15).** The merged `frame`-path
//!     `PaintedBar`'s `duration_ns` (read from the EXACT painted rects via
//!     `painted_bars_detailed()`) equals the SUM of every completed per-frame
//!     `frame` root's `duration_ns` across the window, divided by those frames
//!     (Aggregate is the window's average frame). That ground-truth sum is
//!     reconstructed INDEPENDENTLY of `aggregate_merge` from a post-tick live-ring
//!     snapshot (every `frame` SpanExit duration, EXCLUDING the single most-recent
//!     `frame` that was in-flight — duration-0 — during the Aggregate paint, which
//!     mirrors exactly what the merge summed). The sum includes the two injected
//!     huge durations, so it is large, deterministic, and provably multi-source.
//!   - **Observable (b) — one bar per path.** Grouping `painted_bars_detailed()`
//!     by each bar's reconstructed root-to-node NAME path yields EXACTLY ONE bar
//!     per distinct NAME path (the same-stack collapse). The HEAD/placeholder
//!     render carries N copies of each path (one per frame); the merge collapses
//!     them to one.
//!
//! Band-aid-immune: a const / setter-stub / `flame_mode()` proxy cannot make the
//! merged `frame` bar's `duration_ns` equal the cross-frame SUM (including the two
//! injected outliers) AND simultaneously collapse the per-path count to exactly
//! one — only the genuine path-keyed merge produces both.

// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=ap15-red-witness; mechanism=aggregate_mode_merges_same_name_path_summing_duration via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window) + Seam-B tick_with_injected_frame_duration (real SpanExit overrides of TWO frames' durations through the LIVE shared ring, read by the real FrameFlameGraph::collect) + set_flame_mode(Aggregate) — reading the pane's EXACT painted rects (painted_bars_detailed: name/parent/depth/duration_ns/rect) and asserting (a) the merged `frame`-path bar's duration_ns equals the cross-window SUM of per-frame `frame`-root durations reconstructed INDEPENDENTLY from a live-ring snapshot, and (b) exactly ONE painted bar exists per distinct root-to-node NAME path; NOT a return-value / flame_mode()-const / span-fired proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{new_pane_harness, FlameWitnessHarness};
use common::on_main;

use std::collections::HashMap;

use openapp_devtools::{with_current_subscriber, FlameMode, FrameFlameGraphPane, PaintedBar};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_trace::{SpanId, TraceKind};
use openapp_widget::WidgetApp;

/// The injected per-frame `frame` duration: ~1 second, dwarfing any organic
/// headless-harness frame (microseconds to low ms), so the cross-window SUM is
/// dominated by the two injected outliers — deterministic and unambiguous.
const INJECTED_NS: u64 = 999_999_999;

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
        .expect("[P4.7c-REDX 14d] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// Reconstruct each painted bar's root-to-node NAME path (root segment first)
/// from the painted bar set, by walking the `parent` chain over the bars'
/// retained `id`/`parent` — the SAME bounded walk the renderer uses. Returns a
/// `Vec<(NAME path, &PaintedBar)>`. Used by observable (b) to group by path.
fn paths_of(bars: &[PaintedBar]) -> Vec<(Vec<String>, &PaintedBar)> {
    let by_id: HashMap<SpanId, &PaintedBar> = bars.iter().map(|b| (b.id, b)).collect();
    bars.iter()
        .map(|b| {
            let mut chain: Vec<String> = vec![b.name.clone()];
            let mut cur = b.parent;
            let mut hops = 0usize;
            let mut visited: Vec<SpanId> = Vec::new();
            while let Some(pid) = cur {
                if hops >= 64 || visited.contains(&pid) {
                    break;
                }
                let Some(parent) = by_id.get(&pid) else {
                    break;
                };
                visited.push(pid);
                hops += 1;
                chain.push(parent.name.clone());
                cur = parent.parent;
            }
            chain.reverse();
            (chain, b)
        })
        .collect()
}

/// Reconstruct the cross-window SUM of per-frame `frame`-root durations EXACTLY
/// as the Aggregate merge saw it, from a post-Aggregate-tick live-ring snapshot.
///
/// The pane paints INSIDE its own `Runtime::tick` `frame` span, so the
/// most-recent `frame` SpanEnter at paint time is the IN-FLIGHT one (its
/// `SpanExit` had not landed → duration 0 → it contributes 0 to the merge). So
/// the merged `frame`-path duration is the sum of every COMPLETED `frame`
/// SpanExit duration EXCEPT that single most-recent (in-flight-at-paint) frame.
/// We compute exactly that, independently of `aggregate_merge`.
fn reconstruct_frame_path_sum() -> (u64, u64) {
    with_current_subscriber(|sub| {
        // `frame` SpanEnter ids in ring (FIFO) order.
        let frame_ids: Vec<SpanId> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
            .filter_map(|r| r.id)
            .collect();
        // Drop the LAST (the Aggregate tick's own in-flight-at-paint frame).
        let counted: &[SpanId] = if frame_ids.is_empty() {
            &[]
        } else {
            &frame_ids[..frame_ids.len() - 1]
        };
        // SpanExit duration per id (FIFO keeps the LAST value per key, matching
        // `collect`'s `durations` map — so a Seam-B duration override wins).
        let durations: HashMap<SpanId, u64> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanExit)
            .filter_map(|r| match (r.id, r.duration_ns) {
                (Some(id), Some(d)) => Some((id, d)),
                _ => None,
            })
            .collect();
        let completed: Vec<u64> = counted
            .iter()
            .filter_map(|id| durations.get(id).copied())
            .collect();
        (completed.iter().sum(), completed.len() as u64)
    })
    .expect("[P4.7c-REDX 14d] a subscriber must be installed by new_pane_harness")
}

// ════════════════════════════════════════════════════════════════════════
//  AC-1 — Aggregate merges same-NAME-path bars across the window, SUMMING
//  duration (one merged bar per distinct path).
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD** (after 14a/14b, before 14d: the Aggregate arm falls through
/// to the Recent single-frame selection — `painted_bars_detailed()` carries ONE
/// frame's per-stack durations and N copies of each path across frames). GREEN
/// when 14d lands: the Aggregate arm merges every depth-0 `frame` slot's tree
/// across the window by root-to-node NAME path, summing `duration_ns`, into one
/// classic flame with exactly one bar per distinct path.
#[test]
fn aggregate_mode_merges_same_name_path_summing_duration() {
    on_main(|| {
        // 60-frame window so every driven frame stays in-window (none evicted),
        // making the cross-window sum exact.
        let mut h = new_pane_harness(60);

        // Warm up so real `frame` + `layout::solve` (ADR §(g)) + `widget::paint`
        // spans populate the ring across multiple completed frames.
        for _ in 0..3 {
            let _ = h.tick();
        }

        // Inject a KNOWN huge duration into TWO distinct completed frames (each
        // Seam-B call ticks once internally, then overrides that frame's observed
        // duration through the live ring). These two outliers dominate the
        // cross-window `frame`-path sum, making observable (a) deterministic and
        // provably multi-source (≥2 contributors summed).
        let id_a = h
            .tick_with_injected_frame_duration(INJECTED_NS)
            .expect("[P4.7c-REDX 14d] Seam B must produce + override a real `frame` span (A)");
        let id_b = h
            .tick_with_injected_frame_duration(INJECTED_NS)
            .expect("[P4.7c-REDX 14d] Seam B must produce + override a real `frame` span (B)");
        assert_ne!(
            id_a, id_b,
            "[P4.7c-REDX 14d] the two injected frames must be DISTINCT spans so their durations \
             genuinely SUM in the aggregate; got the same id {id_a:?}."
        );

        // A couple more organic frames so the window holds many distinct `frame`
        // roots (the two injected + several organic) → the `frame`-path merge
        // genuinely collapses MULTIPLE bars into one.
        for _ in 0..2 {
            let _ = h.tick();
        }

        // ── Render the Aggregate flame ─────────────────────────────────────
        with_pane(&h, |p| p.set_flame_mode(FlameMode::Aggregate));
        let _ = h.tick();
        let bars = with_pane(&h, |p| p.painted_bars_detailed());

        // Reconstruct the ground-truth cross-window `frame`-path sum from a live
        // ring snapshot taken at THIS state (mirrors exactly what the merge saw).
        let (expected_frame_sum, completed_frames) = reconstruct_frame_path_sum();

        assert!(
            !bars.is_empty(),
            "[P4.7c-REDX 14d / AC-1] the Aggregate-mode drive must paint data-bearing flame bars; \
             got none (harness mis-wire — the pane rendered the empty hint)."
        );

        // The expected sum must be a genuine MULTI-source sum (≥ 2 injected
        // outliers), else the test is not exercising the merge meaningfully.
        assert!(
            expected_frame_sum >= 2 * INJECTED_NS,
            "[P4.7c-REDX 14d / AC-1] precondition: the reconstructed cross-window `frame`-path sum \
             ({expected_frame_sum}) must include BOTH injected outliers (>= {}). The two injected \
             frames must still be in-window.",
            2 * INJECTED_NS,
        );

        let paths = paths_of(&bars);

        // ── Observable (b): EXACTLY one bar per distinct NAME path ─────────
        // Group the painted bars by their reconstructed root-to-node NAME path.
        // The aggregate is a same-stack collapse → every distinct path appears
        // EXACTLY once. The HEAD/placeholder Recent fall-through renders one
        // frame's tree (≤1 per path) and could mask the merge; a genuine merge
        // over a multi-frame window collapses what would otherwise be N copies.
        let mut per_path: HashMap<Vec<String>, usize> = HashMap::new();
        for (path, _) in &paths {
            *per_path.entry(path.clone()).or_insert(0) += 1;
        }
        for (path, count) in &per_path {
            assert_eq!(
                *count, 1,
                "[P4.7c-REDX 14d / AC-1 / observable b] Aggregate is a same-stack merge → exactly \
                 ONE painted bar per distinct root-to-node NAME path. The path {path:?} appears {count} \
                 times. A genuine path-keyed merge collapses the per-frame copies to one.",
            );
        }

        // The merged tree must carry MORE than just the root (a classic flame of
        // the window's hottest stacks) — so the merge is non-degenerate.
        assert!(
            per_path.len() >= 2,
            "[P4.7c-REDX 14d / AC-1] the merged Aggregate flame must have ≥2 distinct NAME paths \
             (the `frame` root + ≥1 descendant stack); saw {} (paths {:?}).",
            per_path.len(),
            per_path.keys().collect::<Vec<_>>(),
        );

        // ── Observable (a): the merged `frame`-path bar SUMS the per-frame
        //    `frame`-root durations across the window ───────────────────────
        let frame_path = vec!["frame".to_string()];
        let frame_bars: Vec<&PaintedBar> = paths
            .iter()
            .filter(|(path, _)| *path == frame_path)
            .map(|(_, b)| *b)
            .collect();
        assert_eq!(
            frame_bars.len(),
            1,
            "[P4.7c-REDX 14d / AC-1 / observable a] there must be EXACTLY ONE merged `frame`-path \
             root (the single synthetic base of the aggregate flame); saw {}. At HEAD the Aggregate \
             arm falls through to the Recent single-frame render — still one root — but a multi-frame \
             merge is what makes the SUM below correct.",
            frame_bars.len(),
        );
        let merged_frame = frame_bars[0];
        assert_eq!(
            merged_frame.depth, 0,
            "[P4.7c-REDX 14d / AC-1] the merged `frame`-path bar must be the depth-0 root; got depth {}.",
            merged_frame.depth,
        );
        // D-15 — Aggregate is the window's AVERAGE frame: the path-keyed SUM
        // divided by the completed frames it merged (the owner read a 31.5 ms
        // sum as one frame).
        assert!(
            completed_frames >= 2,
            "the window holds several completed frames; got {completed_frames}"
        );
        assert_eq!(
            merged_frame.duration_ns, expected_frame_sum / completed_frames,
            "[P4.7c-REDX 14d / AC-1 / observable a + D-15] the merged `frame`-path bar's `duration_ns` ({}) \
             must equal the cross-window SUM of every completed per-frame `frame`-root `duration_ns` \
             ({expected_frame_sum}, reconstructed independently from the live ring, including the two \
             injected outliers id_a={id_a:?} id_b={id_b:?}) divided by those {completed_frames} frames. \
             A single frame's duration, or an undivided sum, fails this equality; only a genuine \
             path-keyed `aggregate_merge` averaged over the completed frames produces it.",
            merged_frame.duration_ns,
        );
    });
}
