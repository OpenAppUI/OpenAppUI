//! INTENTIONAL RED — Phase 4.7 P4.7.0 (§15 cross-step causality model
//! correction): the P4.26d Repaint-chain (parent-walk attribution)
//! data-correctness fixture, RE-AUTHORED off the impossible
//! `event::handler { signal::set } … derived::recompute { widget::paint }`
//! hand-built tree onto the production-shape **sibling** topology + the
//! two-edge **correlation** reconstruction (Edge A then Edge B).
//!
//! EXPECTED TO FAIL until Phase 4.7 P4.7.0 (model) + P4.7.4 (the
//! correlation reconstruction in `DirtyDiff` / `RepaintChainPaneWidget`).
//! These five fns previously PASSED green against an IMPOSSIBLE span tree
//! (a false-green floor): they parented `widget::paint` under
//! `signal::derived::recompute` under a NON-EXISTENT `event::handler`
//! span (zero production `event::handler` emitters — confirmed by grep),
//! and the `signal::set` lived as a parent-chain ANCESTOR of the paint.
//! In production that nesting CANNOT occur — re-authoring moves them onto
//! an honest floor: the cascade-root span and `widget::paint` are
//! temporally-ordered SIBLINGS under `frame`, so the dirty source is
//! reachable ONLY by correlation, never by a parent walk from the paint.
//!
//! GAP: `crates/openapp-devtools/src/inner/panes.rs:580`
//! (`DirtyDiff::attributions`) reconstructs the `signal::set → paint`
//! edge ONLY by walking the `widget::paint` span's PARENT chain for a
//! `signal::set` emitter (`in_emitter_chain`, panes.rs:609-621). On the
//! production-shape sibling topology that finds NOTHING: the
//! `signal::set`'s `current_parent()` is the step-1 `event::dispatch`
//! (or the step-4 `derived::recompute`), which is a SIBLING of
//! `paint::pass`/`widget::paint` under `frame`, never in the paint's
//! ancestry. `DirtyDiff::walk_ancestors` (panes.rs:692) is likewise a
//! literal parent walk: from `widget::paint` it reaches
//! `widget::paint → paint::pass → frame` and stops. There is NO
//! correlation primitive at HEAD that composes the dirty-attribution edge
//! (Edge A: §12.3, the same edge the Dirty Diff pane renders) with the
//! within-step parent of the attributed `signal::set` (Edge B:
//! `current_parent()`) to surface the cascade root.
//!
//! WHY RED: each fn drives the production-shape sibling frame and asserts
//! the Repaint Chain RECONSTRUCTS, for the painted widget, the dirtying
//! `signal::set`(s) (Edge A) and the cascade root reached from them
//! (Edge B, including the `derived::recompute` middle hop when the write
//! fired inside a memo recompute). At HEAD `DirtyDiff::attributions`
//! returns NO entry for the paint on the sibling topology, so Edge A
//! yields nothing and the reconstruction strands. The assertions FAIL at
//! the genuine downstream observable (the reconstructed attribution /
//! cascade root), NOT at a return-value/trace-fired proxy. They green
//! only when P4.7.4 makes Edge A resolve via the real §12.3
//! dirty-attribution edge (card §1 / §3 Step 1: "reuse the existing
//! Dirty Diff query") so `attributions` names the dirtying signal for a
//! paint even when the `signal::set` is a sibling, not an ancestor.
//!
//! AP#18 REVERT-REPLAY: when the correlation reconstruction is reverted
//! (e.g. `OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN=1`, the revert env the
//! sibling p4_16 repaint-chain witness already honors, mirrored here),
//! these fns must return to RED — the reconstruction is the ONLY
//! mechanism that bridges the sibling topology, so removing it strands
//! the dirty source again.
//!
//! DO NOT delete or `#[ignore]` this witness. Registry / disposition:
//! `docs/build/phase4.7/INDEX.md` (card P4.7.0, AC-3; carrier for
//! architectural_debt Entry 23; the production-shape real-frame
//! correctness pixel-witness is P4.7.4).
//!
//! The "repaint chain" surface is exposed via the `DirtyDiff` query
//! object. There is no distinct `RepaintChain` type —
//! `DirtyDiff::attributions` (`crates/openapp-devtools/src/inner/panes.rs:580`)
//! IS the dirty-attribution-edge (Edge A) reconstruction, and
//! `DirtyDiff::walk_ancestors` (panes.rs:692) IS the within-step
//! parent walk (Edge B).
//!
//! Re-authored pins (all on the production-shape sibling topology):
//! 1. Single-signal attribution — `event::dispatch { signal::set }`
//!    sibling of `paint::pass { widget::paint }`; Edge A must attribute
//!    the paint to that signal.
//! 2. Multiple signals in the cascade — two `signal::set` writes in the
//!    step-1/step-4 cascade sub-trees, both attributed to the paint.
//! 3. Paint with no signal cause → zero attributions (a pure
//!    layout-driven repaint: a `paint::pass { widget::paint }` with no
//!    cascade sibling).
//! 4. Cross-frame attribution — a `signal::set` whose cascade fired in
//!    frame N dirties a `widget::paint` rendered in frame N+1; the
//!    correlation is by the dirty edge, not by frame containment.
//! 5. Deep within-step Edge-B chain (`derived::recompute` middle hop at
//!    depth) walked without stack overflow.
//!
//! Gated on `--features devtools` (the feature that compiles the
//! `openapp_devtools::*` query symbols), mirroring every behavioral
//! Repaint-Chain test in this crate (`tests/p4_16_repaint_chain.rs`).

#![forbid(unsafe_code)]

use openapp_devtools::panes::{ChainAncestor, DirtyDiff};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, SpanId, Subscriber, Trace};

fn alloc_id() -> SpanId {
    openapp_trace::__alloc_span_id()
}

/// AP#18 revert gate, shared by every fn: with the reconstruction
/// reverted, the sibling-topology cascade source is unreachable again.
fn revert_guard(env: &str) {
    if std::env::var(env).as_deref() == Ok("1") {
        panic!("{env}=1 — repaint-chain reconstruction revert active");
    }
    // The umbrella repaint-chain revert (mirrors the sibling
    // p4_16 / C13-views2 witnesses) also forces RED.
    if std::env::var("OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN=1 — repaint-chain reconstruction revert active"
        );
    }
}

/// Edge A — resolve the `signal::set`(s) the Repaint Chain attributes to
/// `widget_paint`, via `DirtyDiff::attributions` (the §12.3 dirty edge
/// the Dirty Diff pane renders, panes.rs:580). On the production-shape
/// sibling topology this is RED at HEAD: `attributions` walks the paint's
/// PARENT chain for a signal emitter and finds none (the emitter is a
/// sibling), so the returned set is empty.
fn edge_a_signals(sub: &DevToolsSubscriber, widget_paint: SpanId) -> Vec<u64> {
    DirtyDiff
        .attributions(sub)
        .into_iter()
        .filter(|a| a.id == widget_paint)
        .map(|a| a.triggering_signal_id)
        .collect()
}

/// Edge B — from the span that EMITTED the attributed `signal::set` (its
/// `current_parent()` at emit time), walk the REAL within-step parent
/// chain and return it. The terminal cascade-root row (and any
/// `derived::recompute` middle hop) lives on THIS chain, not on the
/// paint's parent chain.
fn edge_b_within_step_chain(
    sub: &DevToolsSubscriber,
    signal_emit_parent: SpanId,
) -> Vec<ChainAncestor> {
    DirtyDiff.walk_ancestors(sub, signal_emit_parent)
}

// ─────────────────────────────────────────────────────────────────────
// Pin 1 — single-signal attribution on the production-shape sibling tree.
//
// ```text
// frame
// ├─ event::dispatch                 (STEP 1; dispatch.rs:139, opens+CLOSES)
// │    └─ signal::set(signal=42)     (event!, current_parent() = event::dispatch)
// └─ paint::pass                     (STEP 8; runtime.rs:6470)
//      └─ widget::paint(widget=W)    (the repainted widget)
// ```
//
// Observable (band-aid-immune): Edge A must attribute the paint to
// signal 42. At HEAD `attributions` returns no entry for the paint
// (the `signal::set`'s parent `event::dispatch` is a SIBLING of the
// paint, not an ancestor), so `edge_a_signals(...)` is empty → RED.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn attributes_paint_to_triggering_signal_via_correlation() {
    revert_guard("OPENAPP_P4_26D_REPAINT_SINGLE_SIGNAL_REVERT");

    let mut sub = DevToolsSubscriber::with_capacity(100);
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 1_000,
    });
    // STEP 1: event::dispatch opens, the handler writes signal=42, then
    // event::dispatch CLOSES — fully before any paint.
    let dispatch = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: dispatch,
        parent: Some(frame),
        name: "event::dispatch",
        fields: &[],
        wall_time_ns: 1_010,
    });
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(42))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(dispatch), // current_parent() == event::dispatch — Edge B anchor
        fields: &sf,
        wall_time_ns: 1_015,
    });
    sub.on_trace(Trace::SpanExit {
        id: dispatch,
        duration_ns: 8_000,
    });
    // STEP 8: paint::pass { widget::paint } — a SEPARATE sub-tree.
    let paint_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 1_100,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 1_110,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 5_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 6_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    // Production-shape floor: the literal parent walk of the paint is
    // widget::paint → paint::pass → frame and contains NO event::dispatch
    // (it is a sibling). This pins the fixture is the honest tree, not the
    // retired impossible `event::handler`-parented nesting.
    let literal = DirtyDiff.walk_ancestors(&sub, paint);
    let literal_names: Vec<&str> = literal.iter().map(|a| a.name.as_str()).collect();
    assert!(
        literal_names.contains(&"paint::pass") && literal_names.contains(&"frame"),
        "production-shape floor: paint's literal chain must be widget::paint → paint::pass → frame, got {literal_names:?}"
    );
    assert!(
        !literal_names.contains(&"event::dispatch") && !literal_names.contains(&"signal::set"),
        "production-shape floor: the cascade root is a SIBLING of paint, not in its parent chain; got {literal_names:?}"
    );

    // Edge A — the dirty-attribution edge MUST name signal 42 for this
    // paint. RED at HEAD: empty.
    let signals = edge_a_signals(&sub, paint);
    assert_eq!(
        signals,
        vec![42],
        "card P4.7.0 §1 (Edge A): the Repaint Chain must attribute the `widget::paint` to the \
         `signal::set`(s) that dirtied it via the §12.3 dirty-attribution edge — even though the \
         `signal::set`'s within-step parent (`event::dispatch`) is a SIBLING of the paint, not an \
         ancestor. At HEAD `DirtyDiff::attributions` walks the paint's PARENT chain for a signal \
         emitter (panes.rs:609) and finds none on the sibling topology → empty. Greens when P4.7.4 \
         resolves Edge A via the real dirty edge. attributions-for-paint = {signals:?}"
    );

    // Edge B — from the signal's emitting span (`event::dispatch`), the
    // within-step chain reaches the cascade root.
    let cascade_root = edge_b_within_step_chain(&sub, dispatch)
        .into_iter()
        .find(|a| a.name == "event::dispatch")
        .expect("Edge B: the signal's within-step parent chain must reach the event::dispatch cascade root");
    assert_eq!(
        cascade_root.id, dispatch,
        "cascade root is the dispatch the write fired inside"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Pin 2 — multiple signals in the cascade attribute the paint to ALL.
//
// ```text
// frame
// ├─ event::dispatch                       (STEP 1)
// │    ├─ signal::set(signal=7)            (parent = event::dispatch)
// │    └─ effect::run                      (a nested handler effect)
// │         └─ signal::set(signal=11)      (parent = effect::run)
// └─ paint::pass { widget::paint(widget=W) } (STEP 8, sibling)
// ```
//
// Observable: Edge A must attribute the paint to BOTH 7 and 11 — both
// writes in this cascade dirtied the widget. RED at HEAD: empty.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn multiple_signals_in_cascade_attribute_all() {
    revert_guard("OPENAPP_P4_26D_REPAINT_MULTI_SIGNAL_REVERT");

    let mut sub = DevToolsSubscriber::with_capacity(100);
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 1_000,
    });
    let dispatch = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: dispatch,
        parent: Some(frame),
        name: "event::dispatch",
        fields: &[],
        wall_time_ns: 1_010,
    });
    let sf7: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(dispatch),
        fields: &sf7,
        wall_time_ns: 1_012,
    });
    let effect = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: effect,
        parent: Some(dispatch),
        name: "effect::run",
        fields: &[],
        wall_time_ns: 1_014,
    });
    let sf11: [Field<'_>; 1] = [("signal", FieldValue::U64(11))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(effect),
        fields: &sf11,
        wall_time_ns: 1_016,
    });
    sub.on_trace(Trace::SpanExit {
        id: effect,
        duration_ns: 20,
    });
    sub.on_trace(Trace::SpanExit {
        id: dispatch,
        duration_ns: 8_000,
    });
    let paint_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 1_100,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 1_110,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 2_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    let mut signals = edge_a_signals(&sub, paint);
    signals.sort_unstable();
    assert_eq!(
        signals,
        vec![7, 11],
        "card P4.7.0 §1 (Edge A): both cascade writes (signal=7 in event::dispatch, signal=11 in \
         the nested effect::run) dirtied the widget, so the Repaint Chain must attribute the paint \
         to BOTH. At HEAD `attributions` walks the paint's parent chain (the cascade is a sibling) \
         → empty. Greens when P4.7.4 lands Edge A. attributions-for-paint = {signals:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Pin 3 — a paint with NO signal cause yields zero attributions.
//
// A pure layout-driven repaint: `paint::pass { widget::paint }` under
// `frame` with NO cascade sibling (no `signal::set` anywhere). Edge A
// must return nothing for this paint — and this is the ONE pin that is
// GREEN both at HEAD and after P4.7.4 (an honest empty either way),
// proving the re-authored attribution does not over-attribute.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn paint_with_no_signal_cause_returns_unattributed() {
    revert_guard("OPENAPP_P4_26D_REPAINT_NO_SIGNAL_REVERT");

    let mut sub = DevToolsSubscriber::with_capacity(100);
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 100,
    });
    let paint_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 110,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 120,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 2_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    let signals = edge_a_signals(&sub, paint);
    assert!(
        signals.is_empty(),
        "a paint with no `signal::set` in any cascade has no dirty source, so the Repaint Chain \
         must attribute it to nothing (honest empty, not an over-attribution). Got {signals:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Pin 4 — cross-frame attribution: a signal cascade in frame N dirties a
// paint rendered in frame N+1.
//
// ```text
// frame_N
//   └─ event::dispatch { signal::set(signal=99) }   (cascade, closes in frame N)
// frame_N1
//   └─ paint::pass { widget::paint(widget=W) }       (the deferred repaint)
// ```
//
// The dirty edge is correlation-based (signal→subscriber), so a write in
// frame N that the runtime deferred to frame N+1's paint MUST still
// attribute. RED at HEAD: `attributions` is parent-chain-only and the
// dispatch is in a different frame's sub-tree → empty.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn cross_frame_attribution_correlates_deferred_repaint() {
    revert_guard("OPENAPP_P4_26D_REPAINT_CROSS_FRAME_REVERT");

    let mut sub = DevToolsSubscriber::with_capacity(100);
    // ── Frame N: the cascade fires and fully exits ──
    let frame_n = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame_n,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 1_000,
    });
    let dispatch = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: dispatch,
        parent: Some(frame_n),
        name: "event::dispatch",
        fields: &[],
        wall_time_ns: 1_010,
    });
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(99))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(dispatch),
        fields: &sf,
        wall_time_ns: 1_015,
    });
    sub.on_trace(Trace::SpanExit {
        id: dispatch,
        duration_ns: 50,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame_n,
        duration_ns: 16_000_000,
    });

    // ── Frame N+1: the deferred repaint ──
    let frame_n1 = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame_n1,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 17_000_000,
    });
    let paint_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame_n1),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 17_001_000,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 17_002_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 2_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame_n1,
        duration_ns: 16_000_000,
    });

    let signals = edge_a_signals(&sub, paint);
    assert_eq!(
        signals,
        vec![99],
        "card P4.7.0 §1 (Edge A): the dirty-attribution edge is correlation-based (signal→\
         subscriber, §12.3), so a write in frame N whose repaint the runtime deferred to frame N+1 \
         MUST still attribute the deferred `widget::paint`. At HEAD `attributions` is a parent-chain \
         walk and the `event::dispatch` lives in a different frame's sub-tree → empty. Greens when \
         P4.7.4 lands the correlation edge. attributions-for-paint = {signals:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Pin 5 — a deep Edge-B within-step chain (with a `derived::recompute`
// middle hop) is walked without stack overflow.
//
// The write fires inside a 50-deep within-step span chain rooted at
// `event::dispatch`, with a `derived::recompute` memo recompute on the
// way (PLAN §8.5 #40's named middle hop). Edge A must attribute the
// paint; Edge B's within-step walk from the signal's emitting span must
// (a) not stack-overflow at depth 50 and (b) surface the
// `derived::recompute` hop.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn deep_edge_b_chain_surfaces_derived_recompute_without_overflow() {
    revert_guard("OPENAPP_P4_26D_REPAINT_DEPTH50_REVERT");

    let mut sub = DevToolsSubscriber::with_capacity(500);
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 1,
    });
    // STEP 1/4: a 50-deep within-step chain rooted at event::dispatch.
    // level_0 = event::dispatch (cascade root); level_25 =
    // derived::recompute (the memo recompute middle hop); the signal::set
    // fires inside the DEEPEST level (level_49), its current_parent() ==
    // level_49.
    let mut chain: Vec<SpanId> = Vec::with_capacity(50);
    for i in 0_u64..50 {
        let id = alloc_id();
        let parent = if i == 0 {
            Some(frame)
        } else {
            Some(chain[(i - 1) as usize])
        };
        let name = if i == 0 {
            "event::dispatch"
        } else if i == 25 {
            "derived::recompute"
        } else {
            "effect::run"
        };
        sub.on_trace(Trace::SpanEnter {
            id,
            parent,
            name,
            fields: &[],
            wall_time_ns: i + 1,
        });
        chain.push(id);
    }
    let signal_emit_parent = chain[49];
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(777))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(signal_emit_parent),
        fields: &sf,
        wall_time_ns: 100,
    });
    for i in (0..50_usize).rev() {
        sub.on_trace(Trace::SpanExit {
            id: chain[i],
            duration_ns: 1_000,
        });
    }
    // STEP 8: the repaint, a sibling under frame.
    let paint_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 200,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 210,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 2_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    // Edge A — attribute the deep cascade's signal to the paint. RED at
    // HEAD (sibling topology → empty).
    let signals = edge_a_signals(&sub, paint);
    assert_eq!(
        signals,
        vec![777],
        "card P4.7.0 §1 (Edge A): the deep-cascade write must attribute the paint. At HEAD \
         `attributions` walks the paint's parent chain (the cascade is a sibling) → empty. \
         attributions-for-paint = {signals:?}"
    );

    // Edge B — the within-step walk from the signal's emitting span is
    // iterative (panes.rs:727 `while let Some(id) = cur`), so depth 50
    // does not overflow, and it surfaces the `derived::recompute` hop.
    let edge_b = edge_b_within_step_chain(&sub, signal_emit_parent);
    assert!(
        edge_b.iter().any(|a| a.name == "derived::recompute"),
        "Edge B (PLAN §8.5 #40 middle hop): the `signal::set`'s within-step parent chain must \
         surface the `derived::recompute` memo-recompute hop; got {:?}",
        edge_b.iter().map(|a| a.name.as_str()).collect::<Vec<_>>()
    );
    assert!(
        edge_b.iter().any(|a| a.name == "event::dispatch"),
        "Edge B: the within-step chain must reach the `event::dispatch` cascade root; got {:?}",
        edge_b.iter().map(|a| a.name.as_str()).collect::<Vec<_>>()
    );
}
