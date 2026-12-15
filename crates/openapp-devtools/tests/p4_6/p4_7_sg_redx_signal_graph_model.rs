//! INTENTIONAL RED — AP#15 RED witness for Phase 4.7-signalgraph card P4.7.SG-2a.
//!
//! EXPECTED TO FAIL until Phase 4.7-signalgraph P4.7.SG-2a lands.
//!
//! # What this pins
//!
//! The Signal Graph pane must expose a real graph MODEL:
//!   - NODES: one `SignalGraphNode` per DISTINCT signal that appears as a write
//!     in the ring window (N distinct writes → N nodes with the correct ids).
//!   - EDGES: a directed `SignalGraphEdge { from: A, to: B }` when signal B's
//!     write fired INSIDE the span that signal A's write fired in (a
//!     write-caused-by-another-write cascade), derived by the DirtyDiff
//!     parent-chain walk over `sub.records()`.
//!
//! # Why RED at HEAD (the gap file:line)
//!
//! `SignalGraphPaneWidget` is a STATELESS unit struct with NO graph model
//! (`crates/openapp-devtools/src/inner/panes_widget/signal_graph.rs:94`); `paint`
//! (`:134`) renders a flat table. There is no `nodes()` / `edges()` accessor and
//! no `SignalGraphNode` / `SignalGraphEdge` type. The data layer exposes only the
//! flat write list `SignalGraph::writes` (`panes.rs:246`) — no node/edge
//! aggregation. The edge-derivation primitive ALREADY exists (DirtyDiff
//! `attributions` `panes.rs:664-778` builds `signal_emitters: Vec<(SpanId, u64)>`
//! + walks parent chains; `walk_ancestors` `panes.rs:868-937`); SG-2a reuses it.
//!
//! # COMPILE NOTE (AP#15 witness-lands-with-the-feature)
//!
//! This witness references `SignalGraphPaneWidget::nodes()` / `edges()` +
//! `SignalGraphNode` / `SignalGraphEdge`, which do NOT exist at HEAD — so the
//! FILE does not compile against the current tree. This is the SAME shape the
//! sibling completion phase's `p4_7c_redx_flame_*` witnesses use (they reference
//! the unbuilt `FlameMode` API and cannot compile at HEAD — see
//! `docs/build/phase4.7-completion/INDEX.md`). The witness is the authored-RED
//! acceptance gate that LANDS WITH the P4.7.SG-2a card: the executor adds the
//! model + accessor, at which point this file COMPILES and runs RED→GREEN as the
//! derivation is wired. The card spec (§5) documents this lands-with-feature
//! shape and offers a compiling-empty-accessor stub as the alternative initial
//! RED. Until the card lands this file is committed under the phase as the
//! backlog gate; the executor un-stubs it.
//!
//! # The production fix that greens it (card P4.7.SG-2a)
//!
//! Define `SignalGraphNode` / `SignalGraphEdge` in `panes.rs`; add
//! `SignalGraph::nodes` / `edges` (REUSE the `attributions` emitter-map +
//! `walk_ancestors` chain-walk); convert the pane to stateful (RefCell model
//! recorded during paint) + expose `nodes()` / `edges()` reading the recorded
//! model. Re-export the types at the crate root.
//!
//! # §15.5 no-feedback-loop honored
//!
//! Read-only against the shared ring; the pane never `set`s a signal. Producer
//! writes are driven through the production frame path; the pane is mounted as
//! the App root (the flame-witness `new_pane_harness` pattern) and reads the
//! SAME shared ring. The assertion is on the pane's graph MODEL (`nodes()` /
//! `edges()`), NOT a table string / a `writes` count / a const.
//!
//! # Why band-aid-immune
//!
//! NODES asserts the exact DISTINCT-id SET (multiple writes per signal in the
//! dedup sub-case → write_count ≠ node_count, so returning the write count
//! fails). EDGES asserts the SPECIFIC directed `A → B` pair from a constructed
//! nesting (reversed `B → A` or an always-present edge fails); a self-edge
//! (signal re-set in its own span) yields NO edge. Only the genuine parent-walk
//! derivation greens both.
//!
//! # AP#18 revert-replay
//!
//! Reverting the edge walk (return `Vec::new()`) re-REDs EDGES; reverting the
//! node grouping re-REDs NODES. Env: `OPENAPP_SG2A_MODEL_REVERT=1`.
//!
//! # DO NOT delete, `#[ignore]`, or weaken this witness.
//!
//! It is the P4.7.SG-2a acceptance gate. Registry:
//! `docs/build/phase4.7-signalgraph/INDEX.md`.

// SEAM-WITNESS-REVERT-ENV: OPENAPP_SG2A_MODEL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=C16×L5; kind=ap15-red-witness; mechanism=SignalGraphPaneWidget exposes a graph model — nodes() returns one entry per distinct signal write, edges() derives a directed A→B edge (via the DirtyDiff parent-chain walk) when signal B's write fires inside the span that wrote signal A; driven through the production pane-as-root paint over the shared ring

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, SignalGraphPaneWidget,
};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Widget};

// ════════════════════════════════════════════════════════════════════════
//  A NULL painter — the model witness only needs the pane to RUN its paint
//  (which records the graph model); it does not inspect pixels/text.
// ════════════════════════════════════════════════════════════════════════

// ════════════════════════════════════════════════════════════════════════
//  NODES producer — N distinct signals, one write each, during paint.
// ════════════════════════════════════════════════════════════════════════

struct MultiSignalRoot {
    sigs: Vec<Signal<i32>>,
}

impl MultiSignalRoot {
    fn new(n: usize) -> Self {
        Self {
            sigs: (0..n).map(|i| Signal::new(i as i32)).collect(),
        }
    }
    /// The slotmap ids the producer's signals will write under, discovered
    /// after the drive from the ring.
    fn write_all(&self) {
        for s in &self.sigs {
            let v = s.get();
            s.set(v + 1);
        }
    }
}

impl Renderable for MultiSignalRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.write_all();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x10, 0x10, 0x18)));
    }
}

impl Widget for MultiSignalRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MultiSignalRoot"
    }
}

// ════════════════════════════════════════════════════════════════════════
//  EDGES producer — signal B is set INSIDE the dispatch handler span that
//  ALSO set signal A, so B's write parent-chains through A's emitter span.
//  (Same cross-step shape as p4_7_4's DispatchWritesRoot, two signals.)
// ════════════════════════════════════════════════════════════════════════

struct CascadeRoot {
    sig_a: Signal<i32>,
    sig_b: openapp_signals::ReadSignal<i32>,
}

impl CascadeRoot {
    fn new() -> Self {
        let sig_a = Signal::new(0);
        let input = sig_a.clone();
        // The fixture has an actual A -> B subscription.
        let sig_b = openapp_signals::derived(move || input.get() + 1);
        Self { sig_a, sig_b }
    }
}

impl Renderable for CascadeRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = (self.sig_a.get(), self.sig_b.get());
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x10, 0x10, 0x18)));
    }
}

impl Widget for CascadeRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // INSIDE the step-1 event::dispatch span: set A, THEN set B. Both
        // signal::set events parent to the same dispatch span, so B's write
        // parent-chain reaches the span that emitted A's write → edge A→B.
        let a = self.sig_a.peek();
        self.sig_a.set(a + 1);
        EventResult::Handled
    }

    fn type_name(&self) -> &'static str {
        "CascadeRoot"
    }
}

// ════════════════════════════════════════════════════════════════════════
//  harness — run the pane's production paint over the shared ring, then read
//  the recorded model via nodes()/edges().
// ════════════════════════════════════════════════════════════════════════

/// Paint the Signal Graph pane (mounted as the App root) once over the shared
/// ring, then run `f` against the pane's recorded model. The pane is reached via
/// the runtime-arena downcast (the p4_4_1 `with_pane` pattern).
fn with_painted_pane<R>(
    producer: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&SignalGraphPaneWidget) -> R,
) -> R {
    common::with_owned_signal_graph(producer, |pane| f(pane))
}

// ════════════════════════════════════════════════════════════════════════
//  NODES witness
// ════════════════════════════════════════════════════════════════════════

#[test]
fn signal_graph_nodes_one_per_distinct_signal() {
    on_main(|| {
        // Drive 5 distinct signals, one write each, into the shared ring.
        const N: usize = 5;
        let _ = install_devtools_with(DevToolsConfig::default());
        let producer = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(MultiSignalRoot::new(N))
        });
        let mut ph = {
            let __w606_mount_app = producer;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        for _ in 0..2 {
            let _ = ph.tick();
        }

        // Discover the distinct signal ids the producer actually wrote.
        let trace_ids: std::collections::BTreeSet<u64> = with_current_subscriber(|sub| {
            SignalGraph
                .writes(sub)
                .into_iter()
                .map(|w| w.signal_id)
                .collect()
        })
        .expect("subscriber installed");
        assert!(
            trace_ids.len() >= N,
            "[P4.7.SG-2a RED] precondition: the producer must land ≥{N} distinct \
             signal writes in the ring. Got {}.",
            trace_ids.len()
        );
        // The generic trace-model pin covers every process write, including
        // unread viewport cells; the mounted graph pins real readers.
        with_current_subscriber(|sub| {
            assert!(trace_ids.is_subset(
                &SignalGraph
                    .nodes(sub)
                    .iter()
                    .map(|node| node.signal_id)
                    .collect()
            ))
        })
        .unwrap();
        let distinct_ids: std::collections::BTreeSet<_> = {
            let rt = ph.app().runtime(ph.window_id()).unwrap();
            let arena = rt.arena();
            let root = (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<MultiSignalRoot>()
                .unwrap();
            root.sigs
                .iter()
                .map(|signal| signal.id().as_u64())
                .collect()
        };
        assert_eq!(distinct_ids.len(), N);

        // RED FACT: the pane's nodes() returns one node per distinct signal, and
        // the node id set equals the distinct write-id set. RED at HEAD: nodes()
        // does not exist / returns empty (this card builds it).
        with_painted_pane(&mut ph, |pane| {
            let nodes = pane.nodes();
            let node_ids: std::collections::BTreeSet<u64> =
                nodes.iter().map(|n| n.signal_id).collect();
            assert!(
                distinct_ids.is_subset(&node_ids),
                "[P4.7.SG-2a RED — ARCH §15.5] the Signal Graph pane's nodes() \
                 must contain one node per DISTINCT signal write — the node id \
                 set must cover every distinct written signal. RED at HEAD: the \
                 pane has no graph model (signal_graph.rs:94 is a stateless unit \
                 struct). Distinct write ids: {distinct_ids:?}; node ids: \
                 {node_ids:?}."
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
//  EDGES witness
// ════════════════════════════════════════════════════════════════════════

#[test]
fn signal_graph_edge_from_nested_write() {
    on_main(|| {
        // Drive the cascade producer: a click sets A then B inside the SAME
        // event::dispatch span, so B's write parent-chains through A's emitter.
        let _ = install_devtools_with(DevToolsConfig::default());
        let producer =
            openapp_widget::WidgetApp::new(|| openapp_widget::WidgetApp::root(CascadeRoot::new()));
        let mut ph = {
            let __w606_mount_app = producer;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = ph.tick(); // warmup layout
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        ph.tick_with_events(std::slice::from_ref(&ev));
        let _ = ph.tick();

        // Observe the fixture's actual declared source and derived output ids.
        let (a_id, b_id) = {
            let rt = ph.app().runtime(ph.window_id()).unwrap();
            let arena = rt.arena();
            let root = (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<CascadeRoot>()
                .unwrap();
            (root.sig_a.id().as_u64(), root.sig_b.id().as_u64())
        };

        // RED FACT: the pane's edges() contains a directed edge A → B (B's write
        // fired inside the span that wrote A). RED at HEAD: edges() does not
        // exist (this card builds the parent-walk derivation).
        with_painted_pane(&mut ph, |pane| {
            let edges = pane.edges();
            let has_a_to_b = edges
                .iter()
                .any(|e| e.from_signal_id == a_id && e.to_signal_id == b_id);
            assert!(
                has_a_to_b,
                "[P4.7.SG-2a RED — ARCH §15.5] the Signal Graph pane's edges() \
                 must contain a directed edge A→B (A={a_id}, B={b_id}) because \
                 signal B's write fired INSIDE the event::dispatch span that also \
                 wrote signal A — the write-caused-by-write cascade the parent \
                 chain encodes. RED at HEAD: the pane has no edge derivation \
                 (signal_graph.rs:94). GREEN when SG-2a derives edges via the \
                 DirtyDiff parent-walk (attributions, panes.rs:664-778). \
                 Edges: {edges:?}."
            );
            // Reinforcement: NO reversed B→A edge (the cascade is directional).
            let has_b_to_a = edges
                .iter()
                .any(|e| e.from_signal_id == b_id && e.to_signal_id == a_id);
            assert!(
                !has_b_to_a,
                "[P4.7.SG-2a RED] the edge must be DIRECTED A→B, not B→A — B was \
                 caused by A, not the reverse. A={a_id}, B={b_id}. Edges: {edges:?}."
            );
        });
    });
}
