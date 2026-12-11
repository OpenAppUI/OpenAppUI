//! Private current-API controls; no proposed root-enumerator interface.
//! Intended runtime child module: `mod live_root_controls_tests;`.
use super::{tests_support::on_main, Runtime};
use crate::{
    pseudo, AccessibilityNode, AxRole, GeometryBounds, GeometryCtx, GeometryMount, MaybeSignal,
    OverlayOrigin, PaintCtx, Popup, Renderable, StyleProps, Widget,
};
use openapp_geo::{Size, WidgetId};
use openapp_paint::{test_support::MockPainter, Paint};
use openapp_platform::{AxTarget, WindowId};
use openapp_signals::Signal;
use std::{
    cell::Cell,
    num::NonZeroU64,
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{Arc, Mutex},
};
const VIEW: Size = Size {
    width: 240.0,
    height: 160.0,
};
#[derive(Clone, Default)]
struct Counts {
    disabled: Rc<Cell<usize>>,
    geometry: Rc<Cell<usize>>,
    paint: Rc<Cell<usize>>,
}
struct Probe {
    counts: Counts,
    disabled: Signal<bool>,
    bounds: GeometryBounds,
    label: &'static str,
}
impl Probe {
    fn new(counts: Counts, disabled: Signal<bool>, label: &'static str) -> Self {
        Self {
            counts,
            disabled,
            bounds: GeometryBounds::default(),
            label,
        }
    }
}
impl Renderable for Probe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.counts.paint.set(self.counts.paint.get() + 1);
        ctx.painter
            .fill_rect(rect, &Paint::Solid(openapp_style::palette::ERROR_FILL));
    }
}
impl Widget for Probe {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        self.counts.disabled.set(self.counts.disabled.get() + 1);
        Some(self.disabled.clone().into())
    }
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn geometry(&self) -> Option<GeometryMount> {
        Some(GeometryMount::bounds(&self.bounds))
    }
    fn prepare_geometry(
        &self,
        _: &GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.counts.geometry.set(self.counts.geometry.get() + 1);
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_owned())))
    }
}
fn runtime(raw: u64) -> (Runtime, WidgetId, Counts) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let counts = Counts::default();
    let probe = runtime.scope_run(|| Probe::new(counts.clone(), Signal::new(false), "main root"));
    let root = runtime.insert_dyn_scoped(Box::new(probe)).0;
    runtime.set_root(root);
    (runtime, root, counts)
}
fn tick(runtime: &mut Runtime) {
    runtime.tick(&[], VIEW, &mut MockPainter::new());
}
fn bits(runtime: &Runtime, id: WidgetId) -> (bool, bool) {
    let bits = runtime.arena().pseudo_state_bits(id);
    (
        bits & pseudo::DISABLED != 0,
        bits & pseudo::DISABLED_INHERITED != 0,
    )
}
#[test]
fn a_real_popup_also_named_by_its_focus_scope_reads_each_disabled_source_once_per_pass() {
    on_main(|| {
        let (mut runtime, root, main_counts) = runtime(40311);
        let counts = Counts::default();
        let disabled = Signal::new(true);
        let popup =
            runtime.scope_run(|| Popup::new(Probe::new(counts.clone(), disabled, "popup child")));
        let popup = runtime.push_popup(popup, OverlayOrigin::Window);
        let popup_root = popup.widget_id();
        assert!(runtime.arena().get(root).is_some());
        assert_eq!(runtime.popup_stack_topmost_id(), Some(popup));
        assert!(
            runtime.focus.scope_roots().any(|id| id == popup_root),
            "the actual popup mount also registered the same root in FocusManager"
        );
        let child = {
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena.get(popup_root).unwrap().children(&mut children);
            assert_eq!(children.len(), 1);
            children[0]
        };
        assert_eq!(runtime.arena().parent_of(child), Some(popup_root));
        assert_eq!(
            bits(&runtime, child),
            (false, false),
            "not pre-produced by insertion"
        );
        main_counts.disabled.set(0);
        counts.disabled.set(0);
        runtime.produce_disabled_bits(); // the entire measurement aperture: ONE actual pass
        assert_eq!(main_counts.disabled.get(), 1, "positive main-node work");
        assert_eq!(
            bits(&runtime, child),
            (true, false),
            "the live popup was actually processed"
        );
        assert_eq!(
            counts.disabled.get(),
            1,
            "one live child is not re-read through both popup ownership and its focus scope"
        );
    });
}
#[test]
fn a_live_scope_only_sentinel_participates_in_state_but_not_geometry_paint_or_accessibility() {
    on_main(|| {
        let (mut runtime, root, main_counts) = runtime(40312);
        let counts = Counts::default();
        let disabled = Signal::new(false);
        let probe =
            runtime.scope_run(|| Probe::new(counts.clone(), disabled.clone(), "scope sentinel"));
        let sentinel = runtime.insert_dyn_scoped(Box::new(probe)).0;
        assert!(runtime.arena().parent_of(sentinel).is_none());
        let scope = runtime.focus.push_scope_non_trapping(sentinel);
        assert!(runtime.focus.scope_roots().any(|id| id == sentinel));
        assert_eq!(runtime.popup_stack_depth(), 0);
        assert!(runtime.detached_mounts.is_empty());
        tick(&mut runtime);
        assert!(
            main_counts.geometry.get() > 0 && main_counts.paint.get() > 0,
            "the normal frame really prepared and painted the connected root"
        );
        assert!(runtime.bounds_for_test_support().get(root).is_some());
        assert_eq!(runtime.bounds_for_test_support().get(sentinel), None);
        assert_eq!(
            counts.geometry.get(),
            0,
            "scope membership is not geometry ownership"
        );
        assert_eq!(
            counts.paint.get(),
            0,
            "the publishing/painting-capable sentinel is not a visual root"
        );
        disabled.set(true);
        counts.disabled.set(0);
        runtime.produce_disabled_bits();
        assert_eq!(
            counts.disabled.get(),
            1,
            "live uncovered scope roots do participate in State"
        );
        assert_eq!(bits(&runtime, sentinel), (true, false));
        let tree = runtime.publish_full_ax_tree();
        assert!(
            tree.nodes.iter().any(|(id, _)| id.0 == root.raw().get()),
            "positive full-AX control"
        );
        assert!(!tree
            .nodes
            .iter()
            .any(|(id, _)| id.0 == sentinel.raw().get()));
        let hits = runtime.ax_hits();
        assert!(
            hits.iter().any(|hit| hit.target == AxTarget::Widget(root)),
            "positive AX-hit control"
        );
        assert!(!hits
            .iter()
            .any(|hit| hit.target == AxTarget::Widget(sentinel)));
        assert!(runtime.focus.pop_scope(scope));
    });
}
#[derive(Clone, Debug)]
struct Warning {
    name: &'static str,
    level: Option<String>,
    ids: Vec<u64>,
}
struct Warnings(Arc<Mutex<Vec<Warning>>>);
impl openapp_trace::Subscriber for Warnings {
    fn on_trace(&mut self, trace: openapp_trace::Trace<'_>) {
        if let openapp_trace::Trace::Event { name, fields, .. } = trace {
            let mut warning = Warning {
                name,
                level: None,
                ids: Vec::new(),
            };
            for (key, value) in fields {
                match (*key, value) {
                    ("level", openapp_trace::FieldValue::Str(level)) => {
                        warning.level = Some((*level).to_owned())
                    }
                    (_, openapp_trace::FieldValue::U64(id)) => warning.ids.push(*id),
                    _ => {}
                }
            }
            if warning.level.as_deref() == Some("warn") {
                self.0.lock().unwrap().push(warning);
            }
        }
    }
}
struct RestoreSubscriber(Option<Box<dyn openapp_trace::Subscriber + Send>>);
impl Drop for RestoreSubscriber {
    fn drop(&mut self) {
        let _ = openapp_trace::clear_subscriber();
        if let Some(previous) = self.0.take() {
            let _ = openapp_trace::set_subscriber(previous);
        }
    }
}
#[cfg(debug_assertions)]
fn panic_text(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic")
}
#[test]
fn an_allocated_then_removed_scope_target_is_diagnosed_once_and_omitted_in_release() {
    on_main(|| {
        let (mut runtime, root, main_counts) = runtime(40313);
        let counts = Counts::default();
        let probe =
            runtime.scope_run(|| Probe::new(counts.clone(), Signal::new(true), "soon removed"));
        let dead = runtime.insert_dyn_scoped(Box::new(probe)).0;
        assert!(
            runtime.arena().get(dead).is_some(),
            "a real arena allocation, never a forged ID"
        );
        let scope = runtime.focus.push_scope_non_trapping(dead);
        // Deliberately violate the focus owner's documented pop-on-unmount
        // obligation through real arena removal; no malformed node is traversed.
        drop(
            runtime
                .arena_mut()
                .remove(dead)
                .expect("actual allocation was removed"),
        );
        assert!(runtime.arena().get(dead).is_none());
        assert!(
            runtime.focus.scope_roots().any(|id| id == dead),
            "the stale owner record is the premise"
        );
        assert!(runtime.arena().get(root).is_some());
        let records = Arc::new(Mutex::new(Vec::new()));
        let _restore = RestoreSubscriber(openapp_trace::set_subscriber(Box::new(Warnings(
            records.clone(),
        ))));
        main_counts.disabled.set(0);
        counts.disabled.set(0);
        for _ in 0..2 {
            let result = catch_unwind(AssertUnwindSafe(|| runtime.produce_disabled_bits()));
            #[cfg(debug_assertions)]
            {
                let payload = result
                    .expect_err("a dead focus scope is a debug assertion, not a silent omission");
                assert!(
                    panic_text(payload.as_ref())
                        .to_ascii_lowercase()
                        .contains("scope"),
                    "the assertion must identify the stale focus-scope defect"
                );
            }
            #[cfg(not(debug_assertions))]
            assert!(
                result.is_ok(),
                "release must omit the invalid scope without panicking"
            );
        }
        #[cfg(not(debug_assertions))]
        assert_eq!(
            main_counts.disabled.get(),
            2,
            "both release passes still process live roots"
        );
        assert_eq!(
            counts.disabled.get(),
            0,
            "a removed allocation is never probed"
        );
        let warnings = records.lock().unwrap();
        assert_eq!(
            warnings.len(),
            1,
            "one warning for the same invalid owner record across repeated calls"
        );
        assert!(warnings[0].name.to_ascii_lowercase().contains("scope"));
        assert!(
            warnings[0].ids.contains(&dead.raw().get()),
            "warning identifies the actual removed widget"
        );
        drop(warnings);
        // Balance the deliberately broken owner without changing the measured calls.
        assert!(runtime.focus.pop_scope(scope));
    });
}

#[test]
fn required_popup_owner_eligibility_reaches_child_scopes_and_node_presenters() {
    on_main(|| {
        for required in [true, false] {
            let (mut runtime, owner, _) = runtime(if required { 40314 } else { 40315 });
            let child_counts = Counts::default();
            let presenter_counts = Counts::default();
            let popup = runtime.scope_run(|| {
                let popup = Popup::new(Probe::new(
                    child_counts.clone(),
                    Signal::new(true),
                    "popup scope child",
                ));
                if required {
                    popup
                        .anchor(crate::PopupAnchor::below())
                        .anchor_target(owner)
                } else {
                    popup.anchor(crate::PopupAnchor::window_center())
                }
            });
            let popup = runtime.push_popup(popup, OverlayOrigin::Node(owner));
            tick(&mut runtime);
            let child = {
                let arena = runtime.arena();
                let mut children = Vec::new();
                arena
                    .get(popup.widget_id())
                    .unwrap()
                    .children(&mut children);
                assert_eq!(children.len(), 1);
                children[0]
            };
            assert_eq!(runtime.arena().parent_of(child), Some(popup.widget_id()));
            let scope = runtime.focus.push_scope_non_trapping(child);
            let counts = presenter_counts.clone();
            runtime.install_detached(OverlayOrigin::Node(child), move || {
                Probe::new(counts, Signal::new(true), "child-origin presenter")
            });
            let presenter = runtime
                .detached_mounts
                .last()
                .expect("real ordinary presenter mount")
                .root;
            tick(&mut runtime);
            child_counts.disabled.set(0);
            presenter_counts.disabled.set(0);
            runtime.produce_disabled_bits();
            assert!(
                child_counts.disabled.get() > 0 && presenter_counts.disabled.get() > 0,
                "both genuinely live nodes participate in State before removal"
            );
            assert_eq!(bits(&runtime, child), (true, false));
            assert_eq!(
                bits(&runtime, presenter),
                (true, false),
                "Node cascade origin is not an interaction-state parent"
            );
            let present = |runtime: &Runtime, id: WidgetId| {
                let full = runtime
                    .publish_full_ax_tree()
                    .nodes
                    .iter()
                    .any(|(node, _)| node.0 == id.raw().get());
                let hit = runtime
                    .ax_hits()
                    .iter()
                    .any(|hit| hit.target == AxTarget::Widget(id));
                (full, hit)
            };
            assert_eq!(present(&runtime, child), (true, true));
            assert_eq!(present(&runtime, presenter), (true, true));
            runtime.remove_widget(owner);
            assert!(
                runtime.arena().get(owner).is_some(),
                "the anchor is pending, not physically removed"
            );
            assert!(
                runtime.arena().get(child).is_some() && runtime.arena().get(presenter).is_some()
            );
            assert!(
                runtime.focus.scope_roots().any(|id| id == child),
                "the distinct descendant scope remains recorded"
            );
            child_counts.disabled.set(0);
            presenter_counts.disabled.set(0);
            runtime.produce_disabled_bits();
            let reads = (child_counts.disabled.get(), presenter_counts.disabled.get());
            let child_ax = present(&runtime, child);
            let presenter_ax = present(&runtime, presenter);
            if required {
                assert_eq!((reads, child_ax, presenter_ax), ((0, 0), (false, false), (false, false)),
                    "required-owner exclusion must propagate through popup children, independently named scopes, and Node presenters");
            } else {
                assert!(
                    reads.0 > 0 && reads.1 > 0,
                    "centered optional-origin descendants remain actual State roots"
                );
                assert_eq!(child_ax, (true, true));
                assert_eq!(
                    presenter_ax,
                    (true, true),
                    "an optional cascade hint is not a required liveness edge"
                );
            }
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "read-only queries cannot retire the popup owner"
            );
            assert!(runtime.focus.pop_scope(scope));
        }
    });
}

#[test]
fn a_parented_main_modal_keeps_the_connected_root_disabled_boundary() {
    on_main(|| {
        struct Parent {
            child: WidgetId,
            disabled: Signal<bool>,
        }
        impl Renderable for Parent {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Parent {
            fn style_properties(&self) -> Option<&StyleProps> {
                None
            }
            fn children(&self, out: &mut Vec<WidgetId>) {
                out.push(self.child);
            }
            fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
                Some(self.disabled.clone().into())
            }
        }
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(40316).unwrap()));
        let counts = Counts::default();
        let child = runtime
            .scope_run(|| Probe::new(counts.clone(), Signal::new(false), "parented main modal"));
        let child = runtime.insert_dyn_scoped(Box::new(child)).0;
        let parent = runtime
            .insert_dyn_scoped(Box::new(Parent {
                child,
                disabled: Signal::new(true),
            }))
            .0;
        assert_eq!(
            runtime.arena().parent_of(child),
            Some(parent),
            "the actual insertion funnel recorded a real child edge"
        );
        // Produce the external parent's disabled state through the real
        // rootless State path before choosing any connected root.
        assert!(runtime.root().is_none());
        let scope = runtime.focus.push_scope_non_trapping(parent);
        runtime.produce_disabled_bits();
        assert_eq!(bits(&runtime, parent), (true, false));
        assert_eq!(
            bits(&runtime, child),
            (true, true),
            "positive inherited-state production before rerooting"
        );
        assert!(runtime.focus.pop_scope(scope));
        runtime.set_root(child); // initial root selection: no previous root is queued
        assert!(!runtime.arena.borrow().has_pending_drops());
        counts.disabled.set(0);
        runtime.produce_disabled_bits();
        assert!(
            counts.disabled.get() > 0,
            "the connected root was genuinely processed"
        );
        assert_eq!(
            bits(&runtime, child),
            (false, false),
            "a connected root does not inherit an external arena parent's bit"
        );
        runtime.mount_modal(child, crate::ModalControl::new(Signal::new(true)));
        assert_eq!(runtime.root(), Some(child));
        assert!(runtime.modal_mounts.borrow().contains_key(&child));
        assert_eq!(runtime.dialog_stack_ids_for_test(), vec![child]);
        assert_eq!(runtime.arena().parent_of(child), Some(parent));
        assert!(
            bits(&runtime, parent).0,
            "the external parent's produced disabled state survives modal mounting"
        );
        counts.disabled.set(0);
        runtime.produce_disabled_bits();
        assert!(counts.disabled.get() > 0);
        assert_eq!(bits(&runtime, child), (false, false),
            "retaining the concrete Modal owner role must not change the same WidgetId's Main-state boundary");
    });
}
