//! **Lazy-publish demand gate (paged-keystroke perf, phase 2).**
//!
//! Supersedes `seam_c_ax_snapshot_skipped_when_no_ax_change.rs` (Option C):
//! that witness pinned the dirty-gate around the per-frame activation
//! SNAPSHOT refresh. The snapshot cell no longer exists — activation now
//! rides the accesskit PLACEHOLDER path — and the per-frame publish itself
//! became demand-gated. The intent it protected ("no O(arena)/O(document)
//! AX work the frame doesn't need") is preserved and STRENGTHENED here:
//!
//! - **Inactive adapter** (macOS production, VoiceOver off — the common
//!   case): a frame builds NOTHING. Not "builds and drops" — the widget
//!   resolvers are never consulted (a resolver spy proves it), and
//!   `update_if_active` is never called. The bookkeeping accumulators
//!   still drain (bounded state), and the unconditional
//!   `accesskit::publish` trace event still fires (the
//!   `ax_publish_after_present` ship-gate's dependency).
//! - **Placeholder adapter** (the activation-completing frame): exactly ONE
//!   update is forwarded and it is a SELF-CONTAINED full tree
//!   (`tree: Some`, root + leaf present) — the accesskit `update_if_active`
//!   contract when `request_initial_tree` returned `None`; an incremental
//!   here panics `accesskit_consumer::Tree::new`.
//! - **Active adapter**: the pre-gate pipeline byte-for-byte — per-frame
//!   incremental updates (`tree: None`) flow again.
//!
//! # Band-aid-immune mechanism
//!
//! The witness installs a real [`AdapterHandle`] whose backend reports a
//! test-controlled [`AdapterDemand`] and RECORDS every forwarded update —
//! the genuine production sink, reached only through the real
//! `Runtime::tick` publish step. The resolver spy (`AxLeaf::published`) is
//! flipped inside the widget's own `accessibility()` — the only way it
//! stays cold on an inactive dirty frame is for the publish step to
//! genuinely not build.
//!
//! SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=production-cost-witness;
//! mechanism=Runtime::tick's publish step consults AdapterBackend::demand
//! and builds nothing/full-tree/incremental accordingly (NOT a
//! return-value / getter / span proxy).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{InstalledTestSubscriber, TestSubscriber};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterDemand, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 120.0,
};

// ── Singleton main-thread worker (the SignalRuntime is thread-affine). ──

use openapp_test_worker::on_main;

// ── Demand-controlled recording backend — the genuine production sink. ──

#[derive(Clone)]
struct GateProbe {
    demand: Arc<Mutex<AdapterDemand>>,
    updates: Arc<Mutex<Vec<accesskit::TreeUpdate>>>,
}

impl GateProbe {
    fn new(initial: AdapterDemand) -> Self {
        Self {
            demand: Arc::new(Mutex::new(initial)),
            updates: Arc::new(Mutex::new(Vec::new())),
        }
    }
    fn set_demand(&self, d: AdapterDemand) {
        *self.demand.lock().expect("demand mutex poisoned") = d;
    }
    fn drain(&self) -> Vec<accesskit::TreeUpdate> {
        std::mem::take(&mut *self.updates.lock().expect("updates mutex poisoned"))
    }
}

struct GateBackend {
    probe: GateProbe,
}

impl openapp_widget::AdapterBackendSeal for GateBackend {}
impl AdapterBackend for GateBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.probe
            .updates
            .lock()
            .expect("updates mutex poisoned")
            .push(update);
    }
    fn demand(&self) -> AdapterDemand {
        *self.probe.demand.lock().expect("demand mutex poisoned")
    }
}

fn install_gate_adapter(runtime: &mut Runtime, initial: AdapterDemand) -> GateProbe {
    let probe = GateProbe::new(initial);
    let backend = Box::new(GateBackend {
        probe: probe.clone(),
    });
    let router = Arc::new(register_action_handler(|_req| {}));
    runtime.set_adapter_handle(AdapterHandle::new(backend, router));
    probe
}

// ── Fixture: an AX-publishing leaf with a resolver SPY. ──
struct AxLeaf {
    /// Flipped true whenever this widget's `accessibility()` runs — the
    /// band-aid-immune "did the publish step build?" probe.
    published: Rc<Cell<bool>>,
}

impl Renderable for AxLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AxLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.published.set(true);
        Some(AccessibilityNode::new(AxRole::Paragraph).with_name(Some("ax leaf".to_string())))
    }
}

/// Count `accesskit::publish` events added to the trace ring after `baseline`.
fn ax_publish_events_since(installed: &InstalledTestSubscriber, baseline: usize) -> usize {
    installed
        .subscriber()
        .records()
        .into_iter()
        .skip(baseline)
        .filter(|r| r.name == "accesskit::publish")
        .count()
}

// ════════════════════════════════════════════════════════════════════════

/// **Inactive frames build NOTHING** — the widget resolver stays cold, no
/// update is forwarded, the bookkeeping drains, and the unconditional
/// `accesskit::publish` event still fires.
#[test]
fn inactive_adapter_frames_build_nothing_yet_stay_bounded_and_publish_event_fires() {
    on_main(|| {
        let installed = TestSubscriber::install();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let published = Rc::new(Cell::new(false));
            let leaf = AxLeaf {
                published: Rc::clone(&published),
            };
            let (leaf_id, _h) = runtime.arena_mut().insert(Box::new(leaf));
            runtime.set_root(leaf_id);
            let probe = install_gate_adapter(&mut runtime, AdapterDemand::Inactive);

            // An AX-DIRTY tick with an INACTIVE adapter.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(leaf_id);
            let base = installed.subscriber().records().len();
            let mut p = openapp_paint::test_support::MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut p);

            assert!(
                probe.drain().is_empty(),
                "LAZY-GATE BINDING: an inactive-adapter frame must not forward \
                 any update (nothing was built to forward)"
            );
            assert!(
                !published.get(),
                "LAZY-GATE BINDING: an inactive-adapter frame must not consult \
                 the widget's accessibility() resolver at all — 'build and \
                 drop' is exactly the per-keystroke cost the gate removes"
            );
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().is_empty(),
                "the inactive frame must still DRAIN ax_dirty_set (bounded \
                 bookkeeping — an undrained set would latch has_pending_ax \
                 and grow across the app session)"
            );
            assert!(
                ax_publish_events_since(&installed, base) >= 1,
                "the unconditional accesskit::publish trace event must keep \
                 firing on inactive frames (the ax_publish_after_present \
                 ship-gate's dependency)"
            );
        });
    });
}

/// **The activation frame forwards exactly ONE self-contained full tree**,
/// then the pipeline resumes incrementals.
#[test]
fn placeholder_demand_forwards_one_full_tree_then_incrementals_resume() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
            let published = Rc::new(Cell::new(false));
            let leaf = AxLeaf {
                published: Rc::clone(&published),
            };
            let (leaf_id, _h) = runtime.arena_mut().insert(Box::new(leaf));
            runtime.set_root(leaf_id);
            let probe = install_gate_adapter(&mut runtime, AdapterDemand::Inactive);

            // Quiescent inactive frame (models the VoiceOver-off steady state).
            let mut p0 = openapp_paint::test_support::MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut p0);
            assert!(probe.drain().is_empty());

            // The AT activates → placeholder → FullTree demand. NOTE: the
            // app is QUIESCENT (nothing dirty) — the demand alone must drive
            // the forward, else the AT sits on the placeholder forever.
            probe.set_demand(AdapterDemand::FullTree);
            let mut p1 = openapp_paint::test_support::MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut p1);
            let forwarded = probe.drain();
            assert_eq!(
                forwarded.len(),
                1,
                "PLACEHOLDER CONTRACT: the activation frame forwards exactly \
                 one update; got {}",
                forwarded.len()
            );
            let full = &forwarded[0];
            assert!(
                full.tree.is_some(),
                "PLACEHOLDER CONTRACT: the forwarded update must be a \
                 self-contained full tree (tree: Some) — an incremental here \
                 panics accesskit_consumer::Tree::new"
            );
            assert!(
                full.nodes
                    .iter()
                    .any(|(id, _)| *id == accesskit::NodeId(leaf_id.raw().get())),
                "the activation full tree must contain the published leaf"
            );
            assert!(
                published.get(),
                "the activation frame builds the full tree, so the resolver runs"
            );

            // Active state: the FIRST dirty tick after activation may
            // legitimately forward a full-tree reconcile — the leaf was never
            // emitted through the INCREMENTAL channel (the inactive frames
            // drained without publishing), so the a11y-menu-rows FIRST-TIME
            // detector escalates once; the consumer already knows the node
            // from the activation tree, and the wholesale reconcile is the
            // coherent delivery. The pipeline must then CONVERGE.
            probe.set_demand(AdapterDemand::Incremental);
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(leaf_id);
            let mut p2 = openapp_paint::test_support::MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut p2);
            assert!(
                !probe.drain().is_empty(),
                "an active adapter receives the per-frame updates again"
            );

            // Steady state: the SECOND dirty tick must be a genuine
            // INCREMENTAL (tree: None) — the first-time escalation converged.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(leaf_id);
            let mut p3 = openapp_paint::test_support::MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut p3);
            let steady = probe.drain();
            assert!(
                steady.iter().any(|u| u.tree.is_none()),
                "steady active frames forward INCREMENTAL updates (tree: None) \
                 once the first-time escalation has converged"
            );
        });
    });
}
