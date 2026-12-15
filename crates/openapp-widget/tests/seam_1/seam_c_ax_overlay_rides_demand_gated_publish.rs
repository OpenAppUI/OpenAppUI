//! Ordinary detached AX survives quiescent incremental publication, appears in
//! activation snapshots, and never forces an inactive adapter to build a tree.
//! w4-07 repoint: unchanged Widgets retain their published identity; unlike the
//! removed pull producer, they need not resend an unchanged node every frame.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::Mutex;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterDemand, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget, WidgetApp};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 120.0,
};

/// The overlay node's name — used to assert it rides the forwarded updates.
const OVERLAY_NODE_NAME: &str = "toast: saved";

// ── Singleton main-thread worker (the SignalRuntime is thread-affine). ──

use openapp_test_worker::on_main;

// ── Demand-controlled recording backend. ──

#[derive(Clone)]
struct GateProbe {
    demand: Arc<Mutex<AdapterDemand>>,
    updates: Arc<Mutex<Vec<accesskit::TreeUpdate>>>,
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
    let probe = GateProbe {
        demand: Arc::new(Mutex::new(initial)),
        updates: Arc::new(Mutex::new(Vec::new())),
    };
    let backend = Box::new(GateBackend {
        probe: probe.clone(),
    });
    let router = Arc::new(register_action_handler(|_req| {}));
    runtime.set_adapter_handle(AdapterHandle::new(backend, router));
    probe
}

/// A plain leaf that publishes an AccessKit node.
struct AxLeaf(&'static str);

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
        Some(AccessibilityNode::new(AxRole::Paragraph).with_name(Some(self.0.to_owned())))
    }
}

/// True if any node in any recorded update carries the overlay node's name.
fn any_update_contains_overlay(updates: &[accesskit::TreeUpdate]) -> bool {
    updates.iter().any(|u| {
        u.nodes.iter().any(|(_id, node)| {
            node.label()
                .map(|l| l == OVERLAY_NODE_NAME)
                .unwrap_or(false)
        })
    })
}

fn overlay_runtime(_seed: u64, initial: AdapterDemand) -> (WidgetApp, GateProbe) {
    let mut app = {
        let detached_app = WidgetApp::new(|| WidgetApp::root(AxLeaf("ax leaf")));
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(
            receiving_window,
            openapp_widget::OverlayOrigin::Window,
            || AxLeaf(OVERLAY_NODE_NAME),
        )
    };
    let probe = install_gate_adapter(app.runtime_mut(WindowId::MAIN).unwrap(), initial);
    (app, probe)
}
fn reactive_overlay_runtime() -> (WidgetApp, GateProbe, Signal<Vec<u64>>) {
    let app = WidgetApp::new(|| WidgetApp::root(AxLeaf("ax leaf")));
    let keys = app
        .runtime(WindowId::MAIN)
        .unwrap()
        .scope_run(|| Signal::new(Vec::<u64>::new()));
    let source = keys.clone();
    let mut app = {
        let detached_app = app;
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(
            receiving_window,
            openapp_widget::OverlayOrigin::Window,
            move || {
                openapp_widget::for_each(
                    move || source.get(),
                    |key| *key,
                    |_| AxLeaf(OVERLAY_NODE_NAME),
                )
            },
        )
    };
    let probe = install_gate_adapter(
        app.runtime_mut(WindowId::MAIN).unwrap(),
        AdapterDemand::FullTree,
    );
    (app, probe, keys)
}
fn overlay_id(update: &accesskit::TreeUpdate) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(OVERLAY_NODE_NAME))
        .map(|(id, _)| *id)
        .expect("live detached AX node")
}

// ════════════════════════════════════════════════════════════════════════

/// Active quiescence retains the published detached identity; inactivity
/// performs no publish work even with the same ordinary root installed.
#[test]
fn overlay_rides_active_quiescent_frames_but_never_forces_inactive_work() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── ACTIVE adapter, QUIESCENT frame: the overlay must remain live. ──
            // A real client first activates against an empty presenter. The
            // subsequent child insertion, not a synthetic snapshot/dirty set,
            // establishes the incremental publisher's live node identity.
            let (mut app_active, probe_active, keys) = reactive_overlay_runtime();
            let rt_active = app_active.runtime_mut(WindowId::MAIN).unwrap();
            rt_active.tick(
                &[],
                VIEWPORT,
                &mut openapp_paint::test_support::MockPainter::default(),
            );
            let activation = probe_active.updates.lock().expect("updates").clone();
            assert_eq!(activation.len(), 1, "one real empty activation update");
            assert!(
                activation[0].tree.is_some(),
                "activation must be self-contained"
            );
            assert!(
                !any_update_contains_overlay(&activation),
                "the pending detached leaf is not mounted yet"
            );
            *probe_active.demand.lock().expect("demand") = AdapterDemand::Incremental;
            probe_active.updates.lock().expect("updates").clear();
            keys.set(vec![1]);
            let mut p1 = openapp_paint::test_support::MockPainter::default();
            rt_active.tick(&[], VIEWPORT, &mut p1);
            let activated = probe_active.updates.lock().expect("updates").clone();
            assert!(
                any_update_contains_overlay(&activated),
                "first live frame must publish the detached node"
            );
            assert_eq!(activated.len(), 1, "one real first-live adapter update");
            let first_tree = &activated[0];
            let before = overlay_id(first_tree);
            let parents: Vec<_> = first_tree
                .nodes
                .iter()
                .filter(|(_, node)| node.children().contains(&before))
                .map(|(id, _)| *id)
                .collect();
            assert!(
                !parents.is_empty(),
                "activation must parent the detached node"
            );
            let builds = rt_active.ax_publish_build_count_for_test();
            // Nothing dirty on the SECOND tick — the pure-quiescent frame.
            probe_active.updates.lock().expect("updates").clear();
            let mut p2 = openapp_paint::test_support::MockPainter::default();
            rt_active.tick(&[], VIEWPORT, &mut p2);
            let quiescent = probe_active.updates.lock().expect("updates").clone();
            assert_eq!(
                quiescent.len(),
                1,
                "the active incremental channel is serviced on an idle frame"
            );
            assert_eq!(rt_active.ax_publish_build_count_for_test(), builds + 1);
            assert_eq!(
                overlay_id(&rt_active.publish_full_ax_tree().into_accesskit()),
                before,
                "quiescence must retain the live detached node and its stable identity"
            );
            assert!(
                rt_active
                    .ax_state_for_test()
                    .ax_published_nodes()
                    .values()
                    .any(|id| *id == before),
                "the incremental publisher must retain the live widget identity"
            );
            for update in &quiescent {
                for (id, node) in &update.nodes {
                    if parents.contains(id) {
                        assert!(
                            node.children().contains(&before),
                            "idle parent update must not detach the live node"
                        );
                    }
                    if *id == before {
                        assert_eq!(
                            node.label(),
                            Some(OVERLAY_NODE_NAME),
                            "idle node update must preserve its live content"
                        );
                    }
                }
            }
            assert!(
                quiescent.iter().all(|update| update.tree.is_none()
                    || update.nodes.iter().any(|(id, _)| *id == before)),
                "a replacement activation tree must not erase a live detached node"
            );
            drop(app_active); // public facade owns MAIN; finish before reusing its window id

            // ── INACTIVE adapter, same detached widget: nothing flows. ──
            let (mut app_inactive, probe_inactive) =
                overlay_runtime(0x0A12, AdapterDemand::Inactive);
            let rt_inactive = app_inactive.runtime_mut(WindowId::MAIN).unwrap();
            let builds = rt_inactive.ax_publish_build_count_for_test();
            let mut p3 = openapp_paint::test_support::MockPainter::default();
            rt_inactive.tick(&[], VIEWPORT, &mut p3);
            let mut p4 = openapp_paint::test_support::MockPainter::default();
            rt_inactive.tick(&[], VIEWPORT, &mut p4);
            assert_eq!(
                rt_inactive.ax_publish_build_count_for_test(),
                builds,
                "an inactive adapter must build no accessibility update"
            );
            assert!(
                probe_inactive.updates.lock().expect("updates").is_empty(),
                "OVERLAY HAZARD BINDING: a mounted detached widget must NOT \
                 act as a permanently-open gate — an INACTIVE adapter's frames \
                 forward nothing (the Option C hazard, re-expressed against the \
                 demand gate)"
            );
        });
    });
}

/// Hazard 2: an AT activating WHILE a toast is showing finds the overlay in
/// the placeholder-completing full tree.
#[test]
fn activation_full_tree_carries_the_live_overlay() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut app, probe) = overlay_runtime(0x0A13, AdapterDemand::Inactive);
            let rt = app.runtime_mut(WindowId::MAIN).unwrap();
            let mut p1 = openapp_paint::test_support::MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut p1);
            assert!(probe.updates.lock().expect("updates").is_empty());

            // Activation (placeholder) — next frame forwards the full tree.
            *probe.demand.lock().expect("demand") = AdapterDemand::FullTree;
            let mut p2 = openapp_paint::test_support::MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut p2);
            let forwarded = probe.updates.lock().expect("updates").clone();
            assert_eq!(forwarded.len(), 1, "one activation forward");
            assert!(
                forwarded[0].tree.is_some(),
                "the activation forward is a self-contained full tree"
            );
            assert!(
                any_update_contains_overlay(&forwarded),
                "an AT activating while a toast is showing must find the \
                 overlay node in the activation full tree — not wait for the \
                 next incremental"
            );
        });
    });
}
