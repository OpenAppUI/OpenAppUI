//! INTENTIONAL RED — Phase 4.7 P4.7.0 (§15 cross-step causality model
//! correction): the C13-views2 cascade guard, RE-AUTHORED to the
//! production-shape **sibling** topology + the two-edge **correlation**
//! reconstruction (Edge A then Edge B), replacing the impossible
//! `frame { effect::run { widget::paint } }` direct-parent tree.
//!
//! EXPECTED TO FAIL until Phase 4.7 P4.7.0 (model) + P4.7.4 (the
//! correlation reconstruction in `RepaintChainPaneWidget` /
//! `DirtyDiff`). This is the NEW correlation-topology guard authored
//! ALONGSIDE the retirement of the frozen
//! `arch_s15_c13_repaint_chain_recognizes_effect_run_cascade_root`
//! in `spec_red_arch-s15-devtools-window-views_2.rs:326` (which the
//! P4.7.4 maker retires once the reconstruction lands — see card §3a:
//! "the guard's *name* stays accurate; its *mechanism* moves from
//! impossible-parent-nesting to correlation"). The frozen guard's
//! assertions are NOT touched here.
//!
//! GAP: `crates/openapp-devtools/src/inner/panes.rs:692`
//! (`DirtyDiff::walk_ancestors`) is a LITERAL parent walk: from a
//! `widget::paint` span it follows `parent` links to the `parent==None`
//! root. In the **production** span tree the cascade-root spans
//! (`event::dispatch`, step 1; `effect::run`/`derived::recompute`,
//! step 4) and `widget::paint` (step 8) are temporally-ordered
//! **SIBLINGS** under `frame`, NOT ancestors of `widget::paint` (card §0
//! / architectural_debt Entry 23; `runtime.rs` frame loop opens+closes
//! `event::dispatch` at dispatch.rs:139-186 and the `effect::run` pairs
//! in `flush_signals` BEFORE `paint::pass` opens at runtime.rs:6470).
//! So `widget::paint`'s real parent chain is `widget::paint → paint::pass
//! → frame` — it contains NO `event::dispatch`/`effect::run` link, and a
//! literal `walk_ancestors(widget::paint)` reaches `frame` and stops.
//! `DirtyDiff::attributions` (panes.rs:580) likewise reconstructs the
//! signal→paint edge ONLY by walking the paint span's PARENT chain for a
//! `signal::set` emitter — which, on the sibling topology, finds nothing
//! (the `signal::set`'s parent `event::dispatch` is not in the paint's
//! ancestry). There is NO correlation primitive at HEAD that composes the
//! dirty-attribution edge (Edge A) with the within-step parent of the
//! attributed `signal::set` (Edge B) to surface the cascade root.
//!
//! WHY RED: the production-shape sibling frame this witness drives has the
//! cascade root `event::dispatch` reachable ONLY by correlation, never by
//! a parent walk from `widget::paint`. The witness asserts the Repaint
//! Chain RECONSTRUCTS the cascade root for the painted widget — i.e. that
//! the surfaced chain for the `widget::paint` reaches `event::dispatch`.
//! At HEAD it CANNOT: `attributions` returns no entry for the paint
//! (sibling topology → no signal in its parent chain), and
//! `walk_ancestors(widget::paint)` terminates at `frame`. The assertion
//! FAILS at the genuine downstream observable (the reconstructed cascade
//! root), not at a return-value/trace-fired proxy. It greens only when
//! P4.7.4 implements the two-edge correlation reconstruction P4.7.0
//! specs (card §1) and the pane surfaces `event::dispatch` as the
//! reconstructed cascade root of the `widget::paint`.
//!
//! AP#18 REVERT-REPLAY: when the correlation reconstruction is reverted
//! (e.g. `OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN=1`, the revert env the
//! sibling p4_16 repaint-chain witness already honors), this witness must
//! return to RED — the reconstruction is the ONLY mechanism that bridges
//! the sibling topology, so removing it strands the cascade root again.
//!
//! DO NOT delete or `#[ignore]` this witness. Registry / disposition:
//! `docs/build/phase4.7/INDEX.md` (card P4.7.0, AC-2; carrier for
//! architectural_debt Entry 23; correctness pixel-witness is P4.7.4).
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

/// The signal id written inside the step-1 `event::dispatch` and linked
/// to the step-8 `widget::paint` by the dirty-attribution edge.
const SIGNAL_ID: u64 = 42;

/// Build the PRODUCTION-SHAPE sibling topology of a `click → handler
/// writes signal → widget repaints` cascade (card §0 / §3a):
///
/// ```text
/// frame                              (runtime.rs:6337, parent = None)
/// ├─ event::dispatch                 (STEP 1; dispatch.rs:139, opens+CLOSES)
/// │    └─ signal::set(signal=42)     (event!, current_parent() = event::dispatch)
/// └─ paint::pass                     (STEP 8; runtime.rs:6470)
///      └─ widget::paint              (the repainted widget)
/// ```
///
/// `event::dispatch` and `paint::pass` are temporally-ordered SIBLINGS
/// under `frame` — `event::dispatch` fully EXITS (step 1) before
/// `paint::pass` opens (step 8). So the `widget::paint`'s literal parent
/// chain is `widget::paint → paint::pass → frame`; the cascade root
/// `event::dispatch` is NOT in it.
///
/// Returns `(sub, dispatch_id, signal_emit_parent, widget_paint_id)`.
fn drive_production_shape_sibling_frame() -> (DevToolsSubscriber, SpanId, SpanId, SpanId) {
    let mut sub = DevToolsSubscriber::with_capacity(100);

    // ── frame opens ──────────────────────────────────────────────────
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 1_000,
    });

    // ── STEP 1: event::dispatch opens, emits signal::set, then CLOSES ─
    let dispatch = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: dispatch,
        parent: Some(frame),
        name: "event::dispatch",
        fields: &[],
        wall_time_ns: 1_010,
    });
    // The handler's write: a `signal::set` event whose `current_parent()`
    // at emit time IS `event::dispatch` (the span running when the write
    // happened). This is the REAL within-step parent — Edge B's anchor.
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(SIGNAL_ID))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(dispatch),
        fields: &sf,
        wall_time_ns: 1_015,
    });
    // event::dispatch EXITS at end of step 1 — long before any paint.
    sub.on_trace(Trace::SpanExit {
        id: dispatch,
        duration_ns: 8_000,
    });

    // ── STEP 8: paint::pass { widget::paint } — a SEPARATE sub-tree ───
    let paint_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 1_100,
    });
    let widget_paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: widget_paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 1_110,
    });
    sub.on_trace(Trace::SpanExit {
        id: widget_paint,
        duration_ns: 50_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 60_000,
    });

    // ── frame closes ─────────────────────────────────────────────────
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    (sub, dispatch, dispatch, widget_paint)
}

// ─────────────────────────────────────────────────────────────────────
// INTENTIONAL RED [Phase 4.7 P4.7.0/P4.7.4]: the Repaint Chain
// reconstructs the cascade root via correlation (Edge A then Edge B)
// — ARCH §15.5 L6081 (live), guard line :326 on the frozen original.
//
// Observable (band-aid-immune): on the PRODUCTION-SHAPE sibling
// topology, the chain the Repaint Chain surfaces for the `widget::paint`
// must REACH the `event::dispatch` cascade root. At HEAD the only
// reconstruction primitives are the literal `walk_ancestors`
// (terminates at `frame`) and `attributions` (no signal in the paint's
// parent chain → empty), so NO surfaced chain reaches `event::dispatch`.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c13_repaint_chain_reconstructs_cascade_root_by_correlation() {
    // Honor the sibling repaint-chain witness's revert env (AP#18): with
    // the reconstruction reverted, the cascade root is unreachable again.
    if std::env::var("OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN=1 — repaint-chain reconstruction revert active"
        );
    }

    let (sub, dispatch_id, _signal_parent, widget_paint) = drive_production_shape_sibling_frame();

    // ── Floor 1: the topology IS the production sibling shape ─────────
    // The literal parent walk from `widget::paint` reaches `frame` and
    // STOPS — it never touches `event::dispatch`. This is not the thing
    // under test; it pins that the fixture is the honest sibling tree
    // (NOT the retired impossible `effect::run { widget::paint }`).
    let literal = DirtyDiff.walk_ancestors(&sub, widget_paint);
    let literal_names: Vec<&str> = literal.iter().map(|a| a.name.as_str()).collect();
    assert!(
        literal_names.contains(&"widget::paint")
            && literal_names.contains(&"paint::pass")
            && literal_names.contains(&"frame"),
        "production-shape floor: the literal parent chain of the paint must be \
         widget::paint → paint::pass → frame, got {literal_names:?}"
    );
    assert!(
        !literal.iter().any(|a| a.name == "event::dispatch"),
        "production-shape floor: `event::dispatch` is a SIBLING of `paint::pass` under `frame`, \
         so it MUST NOT appear in the literal parent walk of the paint. If it does, the fixture \
         has regressed to the impossible direct-parent nesting. Got {literal_names:?}"
    );

    // ── The reconstruction the Repaint Chain MUST perform ─────────────
    // Edge A — the dirty-attribution edge from the `widget::paint` to the
    // `signal::set`(s) that dirtied it (§12.3, the Dirty Diff edge). On
    // the sibling topology this must name SIGNAL_ID for THIS paint.
    let edge_a = DirtyDiff.attributions(&sub);
    let attributed_signal = edge_a
        .iter()
        .find(|a| a.id == widget_paint)
        .map(|a| a.triggering_signal_id);

    // Edge B — from the attributed `signal::set`, the REAL within-step
    // parent (`current_parent()` at emit = `event::dispatch`, the cascade
    // root). The reconstructed chain TERMINATES at that cascade root.
    let reconstructed_root: Option<ChainAncestor> = attributed_signal.and_then(|sid| {
        debug_assert_eq!(sid, SIGNAL_ID);
        // The within-step parent walk from the signal's emitting span
        // must land on `event::dispatch` (id == dispatch_id).
        let chain = DirtyDiff.walk_ancestors(&sub, dispatch_id);
        chain.into_iter().find(|a| a.name == "event::dispatch")
    });

    // THE observable: the Repaint Chain reconstructs the cascade root for
    // the painted widget. RED at HEAD — Edge A returns no attribution for
    // the paint (the sibling `signal::set`'s parent `event::dispatch` is
    // not in the paint's ancestry, so `attributions` finds nothing), so
    // `reconstructed_root` is `None` and the cascade root is stranded.
    let root = reconstructed_root.expect(
        "ARCH §15.5 L6081 + card P4.7.0 §1: the Repaint Chain must RECONSTRUCT the cascade root \
         of a `widget::paint` by correlation — Edge A (the dirty-attribution edge naming the \
         `signal::set` that dirtied this paint) then Edge B (that `signal::set`'s real within-step \
         parent, the `event::dispatch`/`effect::run` cascade root). On the production-shape \
         SIBLING topology the cascade root is NOT an ancestor of the paint, so a literal parent \
         walk (and HEAD's `attributions`, which itself walks the paint's parent chain for a \
         signal emitter) cannot reach it: Edge A yields no attribution for this paint, so the \
         cascade root is unreachable. This greens only when P4.7.4 lands the two-edge correlation \
         reconstruction. attributions-for-paint = None.",
    );

    assert_eq!(
        root.name, "event::dispatch",
        "the reconstructed cascade root of the `widget::paint` must be the step-1 \
         `event::dispatch` that started the cascade (card P4.7.0 §1, Edge B), got `{}`",
        root.name
    );
    assert_eq!(
        root.id, dispatch_id,
        "the reconstructed cascade root must be the SAME `event::dispatch` span (id={dispatch_id:?}) \
         the handler's `signal::set` was emitted inside, not some other span",
    );
}
