//! **P4.15.17 — per-node attribution GREEN seam (ADR §(g) one-solve-per-root).**
//!
//! The load-bearing, mutation-resistant gate the card authors: under the
//! one-solve-per-root taxonomy the flame's layout phase must show **per-node
//! attribution** — one bar PER laid-out node (the per-node `layout::commit`
//! span, ADR §(g)) — NOT a single monolithic per-root `layout::solve` bar
//! swallowing the entire layout phase.
//!
//! # What this pins (the observable is the consumer's OWN OUTPUT)
//!
//! A synthetic layout-heavy frame is fed to the migrated devtools consumers:
//!   - **`FrameFlameGraph::collect`** must return **≥ N distinct per-node bars**
//!     keyed by distinct `SpanId`s for the `layout::commit` spans (the per-node
//!     attribution successor to the retired per-widget `widget::layout`).
//!   - **`DirtyDiff::attributions`** must attribute each per-node
//!     `layout::commit` span (NOT a single solve bar) to its triggering signal.
//!
//! The assertion counts DISTINCT attributed node bars — never a span-name
//! string-equality proxy.
//!
//! # Mutation-resistance (these mutations MUST fail the fixture)
//!
//!   (a) **Collapse all commit spans to one shared `SpanId`** → the flame /
//!       attribution sees 1 bar → the `>= N distinct` assertion FAILS.
//!   (b) **Revert the consumer to match only the retired `"widget::layout"`**
//!       (the gap-#1 `panes.rs:748` filter) → the layout bars VANISH from the
//!       attribution → 0 per-node layout attributions → FAILS.
//!
//! Both mutations are exercised IN THIS FILE (the collapsed-id arm + the
//! retired-name arm are built as synthetic rings and asserted to NOT satisfy
//! the per-node gate), so a regression on either consumer side is caught here
//! without needing a production revert flag.
//!
//! `is_red = false` — a GREEN seam (consumer-migration / phase-4.8 allowance),
//! per the card. Feature-gated `#![cfg(feature = "devtools")]`; built with
//! `--features devtools,widget-body`.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use openapp_devtools::panes::{DirtyDiff, FrameFlameGraph};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, SpanId, Subscriber, Trace};

/// Number of laid-out nodes in the synthetic layout-heavy frame — the flame
/// must carry one bar PER node (≥ this many distinct per-node bars).
const N_NODES: usize = 5;

fn alloc_id() -> SpanId {
    openapp_trace::__alloc_span_id()
}

/// Build a synthetic one-solve-per-root frame into `sub`:
///   `frame`
///     └─ `layout::pass`
///          ├─ `layout::solve` (per-root; one)
///          └─ `layout::commit` × `n_nodes` (per-node; distinct `widget` ids)
///     └─ `signal::set` (under `frame`, so the commit spans attribute to it)
///
/// `share_commit_id == true` collapses every `layout::commit` onto ONE shared
/// `SpanId` (mutation (a)); `commit_name` overrides the per-node span name
/// (pass the retired `"widget::layout"` for mutation (b)).
///
/// Returns the distinct per-node `SpanId`s the commit spans were given.
fn build_layout_heavy_frame(
    sub: &mut DevToolsSubscriber,
    n_nodes: usize,
    signal_id: u64,
    share_commit_id: bool,
    commit_name: &'static str,
) -> Vec<SpanId> {
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 0,
    });
    // The triggering write, parented to the frame (its parent chain reaches
    // every layout::commit span emitted under the frame).
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(signal_id))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(frame),
        fields: &sf,
        wall_time_ns: 10,
    });
    let layout_pass = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: layout_pass,
        parent: Some(frame),
        name: "layout::pass",
        fields: &[],
        wall_time_ns: 20,
    });
    // Per-root solve span (one).
    let solve = alloc_id();
    let solve_fields: [Field<'_>; 2] = [
        ("root_kind", FieldValue::Str("window")),
        ("solve_skipped", FieldValue::Bool(false)),
    ];
    sub.on_trace(Trace::SpanEnter {
        id: solve,
        parent: Some(layout_pass),
        name: "layout::solve",
        fields: &solve_fields,
        wall_time_ns: 30,
    });
    sub.on_trace(Trace::SpanExit {
        id: solve,
        duration_ns: 100,
    });
    // Per-node commit spans (one per laid-out node).
    let shared = alloc_id();
    let mut commit_ids = Vec::with_capacity(n_nodes);
    for i in 0..n_nodes {
        let id = if share_commit_id { shared } else { alloc_id() };
        commit_ids.push(id);
        // SAFETY of the `'static` field array: the widget-id values are owned
        // by the trace conversion (U64 copy), so a per-iteration array is fine.
        let cf: [Field<'_>; 2] = [
            ("widget", FieldValue::U64(100 + i as u64)),
            ("commit_cache_hit", FieldValue::Bool(false)),
        ];
        sub.on_trace(Trace::SpanEnter {
            id,
            parent: Some(layout_pass),
            name: commit_name,
            fields: &cf,
            wall_time_ns: 40 + i as u64,
        });
        sub.on_trace(Trace::SpanExit {
            id,
            duration_ns: 50,
        });
    }
    sub.on_trace(Trace::SpanExit {
        id: layout_pass,
        duration_ns: 400,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 500,
    });
    if share_commit_id {
        // Collapsed: the caller's "distinct ids" is the single shared id.
        vec![shared]
    } else {
        commit_ids
    }
}

/// **The gate (GREEN).** A layout-heavy frame yields ≥ N distinct per-node
/// `layout::commit` bars in `FrameFlameGraph::collect` AND ≥ N distinct
/// per-node `layout::commit` attributions in `DirtyDiff::attributions` — NOT
/// one monolithic `layout::solve` bar.
#[test]
fn layout_heavy_frame_yields_per_node_commit_bars_not_one_solve_bar() {
    let mut sub = DevToolsSubscriber::with_capacity(200);
    let commit_ids = build_layout_heavy_frame(&mut sub, N_NODES, 42, false, "layout::commit");
    assert_eq!(
        commit_ids.iter().collect::<HashSet<_>>().len(),
        N_NODES,
        "fixture sanity: the {N_NODES} commit spans must have distinct SpanIds"
    );

    // ── Flame: collect returns one bar per node, keyed by distinct SpanId. ──
    let bars = FrameFlameGraph { frame_window: 1 }.collect(&sub);
    let commit_bar_ids: HashSet<SpanId> = bars
        .iter()
        .filter(|b| b.name == "layout::commit")
        .map(|b| b.id)
        .collect();
    assert!(
        commit_bar_ids.len() >= N_NODES,
        "[P4.15.17 per-node attribution] FrameFlameGraph::collect must return ≥{N_NODES} \
         DISTINCT per-node `layout::commit` bars (per-node attribution, NOT a single monolithic \
         `layout::solve` bar swallowing the layout phase). Got {} distinct commit bar ids. \
         All collected bars: {:?}",
        commit_bar_ids.len(),
        bars.iter()
            .map(|b| (b.name.clone(), b.id))
            .collect::<Vec<_>>()
    );
    // The single per-root solve bar is ALSO present (it is the pass boundary),
    // but it is exactly ONE — the per-node bars are the attribution surface.
    let solve_bars = bars.iter().filter(|b| b.name == "layout::solve").count();
    assert_eq!(
        solve_bars, 1,
        "[P4.15.17] exactly one per-root `layout::solve` bar (the pass boundary); the per-node \
         attribution rides the {N_NODES} `layout::commit` bars, not this one solve bar. Got \
         {solve_bars} solve bars."
    );

    // ── Dirty-diff: each per-node commit span attributes to the signal. ──
    let attrs = DirtyDiff.attributions(&sub);
    let attributed_commit_ids: HashSet<SpanId> = attrs
        .iter()
        .filter(|a| a.name == "layout::commit" && a.triggering_signal_id == 42)
        .map(|a| a.id)
        .collect();
    assert!(
        attributed_commit_ids.len() >= N_NODES,
        "[P4.15.17 per-node attribution] DirtyDiff::attributions must attribute ≥{N_NODES} \
         DISTINCT per-node `layout::commit` spans to the triggering signal (per-node, NOT a \
         single solve bar). Got {} distinct attributed commit ids.",
        attributed_commit_ids.len()
    );
}

/// **Mutation (a) — collapsed commit ids.** If every `layout::commit` span
/// shared one `SpanId` (the "stamp all commit spans with one shared id"
/// mutation the card names), the flame would see ONE bar — the per-node gate
/// FAILS. We assert the collapsed shape does NOT satisfy `>= N`.
#[test]
fn mutation_collapsed_commit_ids_fails_per_node_gate() {
    let mut sub = DevToolsSubscriber::with_capacity(200);
    let _ = build_layout_heavy_frame(
        &mut sub,
        N_NODES,
        42,
        /* share_commit_id */ true,
        "layout::commit",
    );

    let bars = FrameFlameGraph { frame_window: 1 }.collect(&sub);
    let commit_bar_ids: HashSet<SpanId> = bars
        .iter()
        .filter(|b| b.name == "layout::commit")
        .map(|b| b.id)
        .collect();
    assert!(
        commit_bar_ids.len() < N_NODES,
        "[P4.15.17 mutation (a)] collapsing all commit spans to ONE shared SpanId must yield \
         FEWER than {N_NODES} distinct bars (the per-node attribution collapses) — proving the \
         gate keys on DISTINCT node ids, not a span-name proxy. Got {} distinct ids.",
        commit_bar_ids.len()
    );
}

/// **Mutation (b) — retired span name.** If the producer (or a reverted
/// consumer) still emitted/matched the retired `"widget::layout"` name, the
/// migrated `DirtyDiff::attributions` (which now matches `layout::commit`, NOT
/// `widget::layout`) would collect ZERO layout attributions — the per-node
/// gate FAILS. We feed the retired name and assert the migrated consumer drops
/// it.
#[test]
fn mutation_retired_widget_layout_name_yields_no_layout_attributions() {
    let mut sub = DevToolsSubscriber::with_capacity(200);
    // Build the SAME frame but with the retired per-widget span name.
    let _ = build_layout_heavy_frame(&mut sub, N_NODES, 42, false, "widget::layout");

    let attrs = DirtyDiff.attributions(&sub);
    let retired_layout_attrs = attrs.iter().filter(|a| a.name == "widget::layout").count();
    assert_eq!(
        retired_layout_attrs, 0,
        "[P4.15.17 mutation (b)] the migrated consumer must NOT collect the retired \
         `widget::layout` span name (the gap-#1 filter now matches `layout::commit`). If this is \
         non-zero the consumer was reverted to the retired name. Got {retired_layout_attrs}."
    );
    // And there are correspondingly NO `layout::commit` attributions either
    // (the frame carried the retired name, so nothing matched the §(g) key) —
    // i.e. the per-node gate is unsatisfiable under the retired-name producer.
    let commit_attrs = attrs.iter().filter(|a| a.name == "layout::commit").count();
    assert_eq!(
        commit_attrs, 0,
        "[P4.15.17 mutation (b)] a retired-name producer emits no `layout::commit` spans, so the \
         migrated consumer collects zero per-node layout attributions — the per-node gate FAILS \
         (as it must when the taxonomy is wrong). Got {commit_attrs}."
    );
}
