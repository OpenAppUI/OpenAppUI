//! INTENTIONAL RED — AP#15 RED witness for Phase 4.7-signalgraph card P4.7.SG-2b.
//!
//! EXPECTED TO FAIL until Phase 4.7-signalgraph P4.7.SG-2b lands.
//!
//! # What this pins
//!
//! The Signal Graph pane must PAINT a real dependency graph:
//!   - NODES: N distinct signal writes → N painted node Rects (one per node,
//!     non-degenerate, inside the pane bounds), readable via `painted_nodes()` —
//!     the EXACT painted geometry (the single source of truth the future click
//!     hit-test resolves against), mirroring
//!     `FrameFlameGraphPane::painted_bars_detailed` (`flame_graph.rs:373`).
//!   - EDGES: an A→B cascade → a painted connector (`painted_edges()`) whose
//!     endpoints land in the two nodes' rects.
//!
//! # Why RED at HEAD (the gap file:line)
//!
//! `paint` renders a flat TABLE (`signal_graph.rs:144-224`): zero node rects,
//! zero edge connectors. Unlike `FrameFlameGraphPane`
//! (`painted_bars_detailed: RefCell<Vec<PaintedBar>>` `flame_graph.rs:217`,
//! pushed at `flame_graph_paint.rs:421`, read via `painted_bars_detailed()`
//! `flame_graph.rs:373`), the Signal Graph pane records NO painted geometry —
//! there is no `painted_nodes()` / `painted_edges()` and no
//! `PaintedSignalNode` / `PaintedSignalEdge` type.
//!
//! # COMPILE NOTE (AP#15 witness-lands-with-the-feature)
//!
//! This witness references `SignalGraphPaneWidget::painted_nodes()` /
//! `painted_edges()` + `PaintedSignalNode` / `PaintedSignalEdge`, which do NOT
//! exist at HEAD — so the FILE does not compile against the current tree (the
//! same shape as the sibling `p4_7c_redx_flame_*` witnesses that reference the
//! unbuilt `FlameMode`). It is the authored-RED gate that LANDS WITH the
//! P4.7.SG-2b card: the executor adds the painted-geometry records + accessors,
//! at which point this file COMPILES and runs RED→GREEN as the graph paint is
//! wired. Depends on P4.7.SG-2a (which builds the `nodes()` / `edges()` model
//! this paint consumes). Registry: `docs/build/phase4.7-signalgraph/INDEX.md`.
//!
//! # The production fix that greens it (card P4.7.SG-2b)
//!
//! Replace the tabular paint body with a graph render consuming SG-2a's
//! `nodes()` / `edges()`: a deterministic layered (or grid) layout, node Rects +
//! labels, edge connectors; record `PaintedSignalNode { signal_id, rect, label }`
//! + `PaintedSignalEdge { from, to, start, end }` during paint (mirror the flame
//! `painted_bars_detailed` clear-then-push). The golden
//! `v23_p4_27c_1_signal_graph_pane_pseudo_states.rs` is regenerated in lockstep.
//!
//! # §15.5 no-feedback-loop honored
//!
//! Read-only against the shared ring; the pane never `set`s a signal. Driven
//! through the production pane-as-root paint walk (the flame-witness
//! `new_pane_harness` pattern). The assertion is on the EXACT painted Rects /
//! connectors (`painted_nodes()` / `painted_edges()`), NOT a table string / a
//! pixel heuristic / a const.
//!
//! # Why band-aid-immune
//!
//! NODES asserts each rect is non-degenerate, inside bounds, and the id SET
//! matches the N distinct produced signals (a fixed-count dummy vec fails).
//! EDGES asserts a real connector whose `start` is inside the `from` rect and
//! `end` inside the `to` rect, for the SPECIFIC discovered A→B pair (reversed or
//! absent fails). Faking the accessors while keeping the table fails because the
//! node rects must be PAINTED through the production paint walk (non-vacuity).
//!
//! # AP#18 revert-replay
//!
//! Reverting the graph paint (back to the tabular body) re-REDs both assertions.
//! Env: `OPENAPP_SG2B_PAINT_REVERT=1`.
//!
//! # DO NOT delete, `#[ignore]`, or weaken this witness.
//!
//! It is the P4.7.SG-2b acceptance gate.

// SEAM-WITNESS-REVERT-ENV: OPENAPP_SG2B_PAINT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=C16×L5; kind=ap15-red-witness; mechanism=SignalGraphPaneWidget paints a real graph — painted_nodes() returns one node Rect per distinct signal (non-degenerate, in-bounds) and painted_edges() returns a connector whose endpoints land in the from/to node rects for an A→B cascade; driven through the production pane-as-root paint over the shared ring

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, SignalGraphPaneWidget,
};
use openapp_geo::{Point, Rect};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Widget};

// ── NULL painter (the pane runs its paint; geometry is read via accessors) ──

// ── NODES producer — N distinct signals, one write each, during paint ──

struct MultiSignalRoot {
    sigs: Vec<Signal<i32>>,
}
impl MultiSignalRoot {
    fn new(n: usize) -> Self {
        Self {
            sigs: (0..n).map(|i| Signal::new(i as i32)).collect(),
        }
    }
}
impl Renderable for MultiSignalRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        for s in &self.sigs {
            let v = s.get();
            s.set(v + 1);
        }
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

// ── EDGES producer — A then B set inside the SAME event::dispatch span ──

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
        _c: &mut EventCtx,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let a = self.sig_a.peek();
        self.sig_a.set(a + 1);
        EventResult::Handled
    }

    fn type_name(&self) -> &'static str {
        "CascadeRoot"
    }
}

// ── harness: paint the pane as App root over the shared ring; read geometry ──

fn with_painted_pane<R>(
    producer: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&SignalGraphPaneWidget, Rect) -> R,
) -> R {
    common::with_owned_signal_graph(producer, |pane| {
        f(
            pane,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: DEFAULT_SIZE,
            },
        )
    })
}

// ════════════════════════════════════════════════════════════════════════
//  NODES witness — one painted node Rect per distinct signal
// ════════════════════════════════════════════════════════════════════════

#[test]
fn signal_graph_paints_one_rect_per_node() {
    on_main(|| {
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
            "[P4.7.SG-2b RED] precondition: ≥{N} distinct writes. Got {}.",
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

        with_painted_pane(&mut ph, |pane, bounds| {
            let nodes = pane.painted_nodes();
            // (a) one painted node per distinct signal, ids cover the write set.
            let node_ids: std::collections::BTreeSet<u64> =
                nodes.iter().map(|n| n.signal_id).collect();
            assert!(
                distinct_ids.is_subset(&node_ids),
                "[P4.7.SG-2b RED — ARCH §15.5] painted_nodes() must paint one \
                 node Rect per DISTINCT signal write. RED at HEAD: the pane \
                 paints a flat table (signal_graph.rs:144-224), no node rects. \
                 Distinct write ids: {distinct_ids:?}; painted node ids: \
                 {node_ids:?}."
            );
            // (b) each node rect is non-degenerate AND inside the pane bounds.
            for n in &nodes {
                assert!(
                    n.rect.size.width > 1.0 && n.rect.size.height > 1.0,
                    "[P4.7.SG-2b RED] painted node {} rect must be non-degenerate \
                     (a real box), got {:?}.",
                    n.signal_id,
                    n.rect
                );
                assert!(
                    n.rect.origin.x >= bounds.origin.x - 0.5
                        && n.rect.origin.y >= bounds.origin.y - 0.5
                        && n.rect.origin.x + n.rect.size.width
                            <= bounds.origin.x + bounds.size.width + 0.5
                        && n.rect.origin.y + n.rect.size.height
                            <= bounds.origin.y + bounds.size.height + 0.5,
                    "[P4.7.SG-2b RED] painted node {} rect {:?} must sit inside \
                     the pane bounds {:?}.",
                    n.signal_id,
                    n.rect,
                    bounds
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
//  EDGES witness — a painted connector between the two cascade nodes
// ════════════════════════════════════════════════════════════════════════

#[test]
fn signal_graph_paints_edge_connector() {
    on_main(|| {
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
        let _ = ph.tick();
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

        with_painted_pane(&mut ph, |pane, _bounds| {
            let edges = pane.painted_edges();
            let nodes = pane.painted_nodes();
            // The A→B connector must exist and its endpoints land in the two
            // nodes' rects (start in A's rect, end in B's rect).
            let a_rect = nodes
                .iter()
                .find(|n| n.signal_id == a_id)
                .map(|n| n.rect)
                .expect("[P4.7.SG-2b RED] node A must be painted");
            let b_rect = nodes
                .iter()
                .find(|n| n.signal_id == b_id)
                .map(|n| n.rect)
                .expect("[P4.7.SG-2b RED] node B must be painted");
            let in_rect = |p: openapp_geo::space::Point<openapp_geo::space::Committed>,
                           r: openapp_geo::space::Rect<openapp_geo::space::Committed>|
             -> bool {
                p.x >= r.origin.x - 0.5
                    && p.x <= r.origin.x + r.size.width + 0.5
                    && p.y >= r.origin.y - 0.5
                    && p.y <= r.origin.y + r.size.height + 0.5
            };
            let has_connector = edges.iter().any(|e| {
                e.from_signal_id == a_id
                    && e.to_signal_id == b_id
                    && in_rect(e.start, a_rect)
                    && in_rect(e.end, b_rect)
            });
            assert!(
                has_connector,
                "[P4.7.SG-2b RED — ARCH §15.5] painted_edges() must paint a \
                 directed connector A→B (A={a_id}, B={b_id}) whose start lands in \
                 A's node rect and end in B's node rect — B's write fired inside \
                 the span that wrote A. RED at HEAD: the flat table paints no \
                 connectors. Painted edges: {edges:?}; A rect {a_rect:?}; B rect \
                 {b_rect:?}."
            );
        });
    });
}
