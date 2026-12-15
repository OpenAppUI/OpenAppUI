//! Work-count witnesses separate traversal from actual geometry recomputation.
use super::{tests_support::on_main, CommittedRect, Runtime};
use crate::{GeometryCtx, PaintCtx, Renderable, Widget, WidgetArena};
use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Default)]
struct Work {
    styles: Cell<usize>,
    bindings: Cell<usize>,
    declarations: Cell<usize>,
    layouts: Cell<usize>,
    bounds: crate::GeometryBounds,
    preparations: Cell<usize>,
    value: Cell<f32>,
    font: Cell<f32>,
    context: Cell<Option<(f32, openapp_geo::LayoutDirection, Rect)>>,
}
struct Node {
    pending: Vec<Box<dyn Widget>>,
    children: Vec<WidgetId>,
    work: Rc<Work>,
    value: Option<Signal<f32>>,
    props: crate::StyleProps,
    enabled: Option<openapp_signals::ReadSignal<bool>>,
    after_prepare: Option<Signal<bool>>,
    narrow: bool,
    after_bind: Option<Rc<dyn Fn()>>,
    scope: Option<Rc<openapp_style::ScopedTheme>>,
    intrinsic: Option<Size>,
}
impl Renderable for Node {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Node {
    fn mount(&self, _mount: &crate::MountCtx<'_>) {
        crate::widget_internals::register_widget_probes::<Self>();
    }
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        // Heat 3 / U5-1 c — without a declared intrinsic, the zero door its
        // b1-era default `layout` answered.
        Some(self.intrinsic.map_or_else(
            || crate::IntrinsicSize::new(Size::default()),
            crate::IntrinsicSize::rigid,
        ))
    }

    // Re-pointed by card `container-opacity`: a node's style declaration is its
    // `StyleProps` (the retired `style_override` overlay counted here before).
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        self.work.styles.set(self.work.styles.get() + 1);
        Some(&self.props)
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in self.pending.drain(..) {
            self.children.push(arena.insert_dyn(child).0);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(&self.children);
    }
    fn geometry(&self) -> Option<crate::GeometryMount> {
        self.work.declarations.set(self.work.declarations.get() + 1);
        self.value.as_ref()?;
        let work = self.work.clone();
        let after_bind = self.after_bind.clone();
        Some(crate::GeometryMount::bind_with(move |source| {
            work.bindings.set(work.bindings.get() + 1);
            let unbind = crate::GeometryMount::bounds(&work.bounds).bind(source);
            if let Some(callback) = after_bind {
                callback();
            }
            unbind
        }))
    }
    fn owns_content_damage(&self) -> bool {
        self.narrow
    }
    fn forget_child(&mut self, child: WidgetId) {
        self.children.retain(|id| *id != child);
    }
    fn prepare_geometry(
        &self,
        ctx: &GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if let Some(signal) = &self.after_prepare {
            if !signal.peek() {
                signal.set(true);
            }
        }
        if self.enabled.as_ref().is_some_and(|v| !v.get()) {
            self.work.value.set(0.0);
            return;
        }
        self.work.preparations.set(self.work.preparations.get() + 1);
        self.work.value.set(self.value.as_ref().unwrap().get());
        self.work.font.set(ctx.theme.font_size);
        self.work
            .context
            .set(Some((ctx.scale_factor, ctx.direction, ctx.viewport)));
    }
}

impl crate::widget_internals::WidgetProbes for Node {
    fn theme_scope(&self) -> Option<Rc<openapp_style::ScopedTheme>> {
        self.scope.clone()
    }
}
fn node(value: Option<Signal<f32>>, pending: Vec<Box<dyn Widget>>) -> (Box<Node>, Rc<Work>) {
    let work = Rc::new(Work::default());
    (
        Box::new(Node {
            pending,
            children: vec![],
            work: work.clone(),
            value,
            props: crate::StyleProps::default(),
            enabled: None,
            after_prepare: None,
            narrow: false,
            after_bind: None,
            scope: None,
            intrinsic: None,
        }),
        work,
    )
}
// Establish a real native viewport before the measured tree is registered.
// Its first binding/preparation remains cold; the temporary owner is retired.
fn receiving_window_fixture(window: WindowId, viewport: Size) -> Runtime {
    let mut rt = Runtime::new(window);
    let temporary = rt.arena_mut().insert(node(None, vec![]).0).0;
    rt.set_root(temporary);
    rt.layout(viewport);
    rt
}
fn seed(root: Box<Node>) -> Runtime {
    seed_window(root, WindowId::MAIN)
}
fn seed_window(root: Box<Node>, window: WindowId) -> Runtime {
    let mut rt = receiving_window_fixture(
        window,
        Size {
            width: 640.0,
            height: 360.0,
        },
    );
    let id = rt.arena_mut().insert(root).0;
    rt.set_root(id);
    rt.drain_drop_queue_for_test_support();
    let ids: Vec<_> = rt
        .arena()
        .id_to_slot_for_test_support()
        .keys()
        .copied()
        .collect();
    for id in ids {
        rt.bounds
            .insert(id, CommittedRect::new(0.0, 0.0, 640.0, 360.0));
    }
    rt.prepare_geometry();
    SignalRuntime::flush();
    rt.prepare_geometry();
    rt
}
#[test]
fn profile_geometry_work_for_sparse_and_dense_trees() {
    on_main(|| {
        for participating in [0, 1, 1000] {
            let mut works = vec![];
            let mut children: Vec<Box<dyn Widget>> = vec![];
            let mut values = vec![];
            for i in 0..1000 {
                let value = (i < participating).then(|| Signal::new(1.0));
                if let Some(value) = &value {
                    values.push(value.clone());
                }
                let (child, work) = node(value, vec![]);
                works.push(work);
                children.push(child);
            }
            let (root, root_work) = node(None, children);
            works.push(root_work);
            let mut rt = seed(root);
            for work in &works {
                work.styles.set(0);
                work.preparations.set(0);
            }
            // Force a real walk without changing widget geometry inputs.
            rt.geometry_prep_gate.set(None);
            let start = Instant::now();
            rt.prepare_geometry();
            let elapsed = start.elapsed();
            let styles: usize = works.iter().map(|w| w.styles.get()).sum();
            let preparations: usize = works.iter().map(|w| w.preparations.get()).sum();
            eprintln!("GEOMETRY_PROFILE participants={participating} nodes=1001 styles={styles} prepares={preparations} elapsed_us={}", elapsed.as_micros());
            assert_eq!(preparations, 0, "unchanged prepared inputs are cached");
            let expected = match participating {
                0 => 0,
                // One traversal: the second stage keeps the converged walk.
                1 => 2,
                _ => 1001,
            };
            assert_eq!(
                styles, expected,
                "only geometry paths need style resolution"
            );
            if let Some(value) = values.first() {
                value.set(2.0);
                SignalRuntime::flush();
                rt.prepare_geometry();
                assert_eq!(works[0].value.get(), 2.0);
                assert_eq!(works.iter().map(|w| w.preparations.get()).sum::<usize>(), 1);
            }
        }
    });
}

fn inert_children(count: usize) -> Vec<Box<dyn Widget>> {
    (0..count)
        .map(|_| node(None, vec![]).0 as Box<dyn Widget>)
        .collect()
}
fn root_ids(rt: &Runtime) -> Vec<WidgetId> {
    let mut ids = vec![];
    rt.arena().get(rt.root.unwrap()).unwrap().children(&mut ids);
    ids
}
fn force_prepare(rt: &mut Runtime) {
    rt.geometry_prep_gate.set(None);
    rt.prepare_geometry();
}
#[test]
fn sparse_paths_keep_inherited_styles_and_skip_inert_siblings() {
    on_main(|| {
        let font = Signal::new(18.0_f32);
        let (leaf, geometry) = node(Some(Signal::new(1.0)), vec![]);
        let (mut branch, ancestor) = node(None, vec![leaf]);
        branch.props.font_size = Some(openapp_style::IntoFontSize::into_font_size(font.clone()));
        let (inert, inert_work) = node(None, inert_children(100));
        let (root, _) = node(None, vec![branch, inert]);
        let mut rt = seed(root);
        assert_eq!(geometry.font.get(), 18.0);
        ancestor.styles.set(0);
        inert_work.styles.set(0);
        font.set(27.0);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(geometry.font.get(), 27.0);
        assert!(ancestor.styles.get() > 0);
        assert_eq!(inert_work.styles.get(), 0);
    });
}
#[test]
fn reactive_geometry_opt_in_is_discovered_in_a_pruned_branch() {
    on_main(|| {
        let enabled = Signal::new(false);
        let (mut leaf, work) = node(Some(Signal::new(5.0)), vec![]);
        leaf.enabled = Some(enabled.read_only());
        let mut children = inert_children(50);
        children.push(leaf);
        children.push(node(Some(Signal::new(1.0)), vec![]).0);
        let (root, _) = node(None, children);
        let mut rt = seed(root);
        assert_eq!(work.preparations.get(), 0);
        enabled.set(true);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.value.get(), 5.0);
        assert_eq!(work.preparations.get(), 1);
        enabled.set(false);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.preparations.get(), 1);
    });
}
#[test]
fn reparented_consumer_uses_new_ancestor_style() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let (mut first, _) = node(None, vec![leaf]);
        first.props.font_size = Some(openapp_style::FontSize::Px(18.0).into());
        let (mut second, _) = node(None, inert_children(40));
        second.props.font_size = Some(openapp_style::FontSize::Px(29.0).into());
        let (root, _) = node(None, vec![first, second]);
        let mut rt = seed(root);
        assert_eq!(work.font.get(), 18.0);
        let ids = root_ids(&rt);
        {
            let mut arena = rt.arena_mut();
            let first = (arena.get_mut(ids[0]).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<Node>()
                .unwrap();
            let moved = first.children.pop().unwrap();
            let second = (arena.get_mut(ids[1]).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<Node>()
                .unwrap();
            second.children.push(moved);
            arena.record_parent_links_for(ids[0]);
            arena.record_parent_links_for(ids[1]);
        }
        force_prepare(&mut rt);
        assert_eq!(work.font.get(), 29.0);
    });
}
#[test]
fn inserted_consumer_is_bound_and_removed_consumer_is_not_prepared() {
    on_main(|| {
        let (root, _) = node(None, inert_children(40));
        let mut rt = seed(root);
        let (leaf, work) = node(Some(Signal::new(8.0)), vec![]);
        let id = rt.arena_mut().insert(leaf).0;
        let root = rt.root.unwrap();
        {
            let mut arena = rt.arena_mut();
            (arena.get_mut(root).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<Node>()
                .unwrap()
                .children
                .push(id);
            arena.record_parent_links_for(root);
        }
        rt.bounds
            .insert(id, CommittedRect::new(0.0, 0.0, 30.0, 30.0));
        rt.prepare_geometry();
        assert_eq!(work.value.get(), 8.0);
        let prepared = work.preparations.get();
        drop(rt.arena_mut().remove(id));
        force_prepare(&mut rt);
        assert_eq!(work.preparations.get(), prepared);
    });
}
#[test]
fn pending_drop_excludes_a_geometry_branch_before_preparing_it() {
    on_main(|| {
        let source = Signal::new(1.0);
        let (leaf, work) = node(Some(source.clone()), vec![]);
        let (branch, _) = node(None, vec![leaf]);
        let mut children = inert_children(40);
        children.push(branch);
        let (root, _) = node(None, children);
        let mut rt = seed(root);
        let branch = *root_ids(&rt).last().unwrap();
        let count = work.preparations.get();
        rt.arena.borrow().enqueue_drop(branch);
        source.set(9.0);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.preparations.get(), count);
        assert!(rt.arena.borrow().in_dropping_subtree(branch));
    });
}
#[test]
fn layout_publication_is_balanced_even_without_geometry_consumers() {
    on_main(|| {
        let (root, _) = node(None, inert_children(20));
        let mut rt = seed(root);
        let root = rt.root.unwrap();
        for _ in 0..3 {
            rt.bounds.begin_layout();
            rt.bounds
                .insert(root, CommittedRect::new(0.0, 0.0, 640.0, 360.0));
            rt.prepare_geometry();
            assert!(!rt.bounds.layout_in_progress());
        }
    });
}
#[test]
fn overlay_preparation_survives_an_empty_geometry_tree() {
    struct Surface(Rc<Cell<usize>>);
    impl Renderable for Surface {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Surface {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::prepare())
        }
        fn prepare_geometry(
            &self,
            _: &GeometryCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            self.0.set(self.0.get() + 1);
        }
    }
    on_main(|| {
        let (root, _) = node(None, inert_children(20));
        let mut rt = seed(root);
        let calls = Rc::new(Cell::new(0));
        let counter = calls.clone();
        rt.install_detached(crate::OverlayOrigin::Window, move || Surface(counter));
        rt.prepare_geometry();
        assert!(calls.get() > 0);
    });
}
#[test]
fn pruning_preserves_deferred_dispatch_and_does_not_flush() {
    on_main(|| {
        let source = Signal::new(1.0);
        let (leaf, work) = node(Some(source.clone()), vec![]);
        let mut children = inert_children(40);
        children.push(leaf);
        let (root, _) = node(None, children);
        let mut rt = seed(root);
        let flushes = rt.boundary_flush_count_for_test();
        let _guard = super::DispatchDepthGuard::enter(&rt.dispatch_depth);
        source.set(2.0);
        force_prepare(&mut rt);
        assert_eq!(rt.boundary_flush_count_for_test(), flushes);
        // No layout transaction or convergence was introduced by pruning.
        assert!(!rt.bounds.layout_in_progress());
        drop(_guard);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.value.get(), 2.0);
    });
}

#[test]
fn profile_alternating_baseline_and_pruned_walks() {
    on_main(|| {
        let (root, _) = node(None, inert_children(1000));
        let mut rt = seed(root);
        let mut baseline = Vec::new();
        let mut pruned = Vec::new();
        for round in 0..40 {
            for enabled in if round % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                rt.geometry_pruning_enabled.set(enabled);
                rt.geometry_prep_gate.set(None);
                let start = Instant::now();
                rt.prepare_geometry();
                let elapsed = start.elapsed().as_nanos();
                if round > 3 {
                    if enabled {
                        pruned.push(elapsed);
                    } else {
                        baseline.push(elapsed);
                    }
                }
            }
        }
        baseline.sort_unstable();
        pruned.sort_unstable();
        eprintln!(
            "GEOMETRY_AB baseline_median_ns={} pruned_median_ns={}",
            baseline[baseline.len() / 2],
            pruned[pruned.len() / 2]
        );
    });
}

#[test]
fn sparse_consumer_receives_scale_direction_and_viewport_changes() {
    on_main(|| {
        let (mut leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        // A consumer measured after layout needs real intrinsic geometry.
        leaf.intrinsic = Some(Size {
            width: 40.0,
            height: 30.0,
        });
        let mut children = inert_children(40);
        children.push(leaf);
        let (root, _) = node(None, children);
        let mut rt = seed(root);
        rt.bind_window_sink(std::rc::Rc::new(
            crate::test_support::RecordingWindowSink::with_scale_provider(Rc::new(|| 2.0)),
        ));
        rt.set_direction(openapp_geo::LayoutDirection::Rtl);
        let viewport = Rect::new(0.0, 0.0, 800.0, 480.0);
        // Native receiving viewport and mounted recipient box are distinct
        // inputs, even when this fixture places the root at the window origin.
        rt.layout(viewport.size);
        rt.bounds
            .insert(rt.root.unwrap(), CommittedRect::new(0.0, 0.0, 800.0, 480.0));
        force_prepare(&mut rt);
        assert_eq!(
            work.context.get(),
            Some((2.0, openapp_geo::LayoutDirection::Rtl, viewport))
        );
    });
}
#[test]
fn sparse_paths_preserve_theme_scope_rerooting() {
    on_main(|| {
        let (leaf, scoped) = node(Some(Signal::new(1.0)), vec![]);
        let (mut scope, _) = node(None, vec![leaf]);
        let mut root_style = openapp_style::ComputedStyle::root_default();
        root_style.font_size = 31.0;
        scope.scope = Some(Rc::new(openapp_style::ScopedTheme::new(
            Rc::new(openapp_style::Theme::light()),
            root_style,
        )));
        let (ordinary, normal) = node(Some(Signal::new(1.0)), vec![]);
        let mut children = inert_children(40);
        children.push(scope);
        children.push(ordinary);
        let (root, _) = node(None, children);
        let mut rt = seed(root);
        let mut theme = openapp_style::ComputedStyle::root_default();
        theme.font_size = 22.0;
        rt.set_theme(theme);
        force_prepare(&mut rt);
        assert_eq!(scoped.font.get(), 31.0);
        assert_eq!(normal.font.get(), 22.0);
    });
}
#[test]
fn detached_popup_geometry_is_not_pruned_with_the_inert_root() {
    on_main(|| {
        let (root, _) = node(None, inert_children(40));
        let mut rt = seed(root);
        let (mut content, work) = node(Some(Signal::new(7.0)), vec![]);
        content.intrinsic = Some(Size {
            width: 40.0,
            height: 30.0,
        });
        let popup = crate::popup::Popup::new(*content);
        rt.push_popup(popup, crate::OverlayOrigin::Window);
        force_prepare(&mut rt);
        assert_eq!(work.value.get(), 7.0);
        assert!(work.preparations.get() > 0);
    });
}
#[test]
fn runtime_geometry_paths_do_not_alias_other_window_ids() {
    on_main(|| {
        let a = Signal::new(1.0);
        let b = Signal::new(2.0);
        let (leaf_a, work_a) = node(Some(a.clone()), vec![]);
        let (leaf_b, work_b) = node(Some(b), vec![]);
        let mut children_a = inert_children(40);
        children_a.push(leaf_a);
        let mut children_b = inert_children(40);
        children_b.push(leaf_b);
        let mut first = seed(node(None, children_a).0);
        let mut second = seed_window(
            node(None, children_b).0,
            WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap()),
        );
        let count = work_b.preparations.get();
        a.set(9.0);
        SignalRuntime::flush();
        first.prepare_geometry();
        second.prepare_geometry();
        assert_eq!(work_a.value.get(), 9.0);
        assert_eq!(work_b.value.get(), 2.0);
        assert_eq!(work_b.preparations.get(), count);
    });
}
#[test]
fn disappearing_bounds_do_not_prepare_an_unlaid_out_consumer() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut children = inert_children(40);
        children.push(leaf);
        let mut rt = seed(node(None, children).0);
        let id = *root_ids(&rt).last().unwrap();
        let count = work.preparations.get();
        rt.bounds.remove(id);
        force_prepare(&mut rt);
        assert_eq!(work.preparations.get(), count);
        assert!(!rt.geometry_prepared.borrow().contains_key(&id));
    });
}

#[path = "geometry_discovery_tests.rs"]
mod discovery;

#[test]
fn geometry_style_publication_is_shared_equal_gated_and_retired() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut runtime = seed(leaf);
        let bounds = work.bounds.peek();
        let evaluations = Rc::new(Cell::new(0));
        let (input, count) = (work.bounds.clone(), evaluations.clone());
        let observed = openapp_signals::derived_with_eq(
            |a, b| a == b,
            move || {
                count.set(count.get() + 1);
                input.style().map(|style| style.font_size)
            },
        );
        assert_eq!(
            observed.get(),
            Some(work.font.get()),
            "derived reader and prepare consume one cascade value"
        );
        let prepared_before = work.preparations.get();
        let evaluated_before = evaluations.get();
        let mut style = runtime.theme_for_test();
        style.font_size += 7.0;
        let expected = style.font_size;
        runtime.set_theme(style.clone());
        force_prepare(&mut runtime);
        SignalRuntime::settle_derived();
        assert_eq!(
            work.bounds.peek(),
            bounds,
            "style-only change has identical committed bounds"
        );
        assert_eq!(
            work.preparations.get(),
            prepared_before + 1,
            "key comparison must precede publication"
        );
        assert_eq!(work.font.get(), expected);
        assert_eq!(observed.get(), Some(expected));
        assert_eq!(evaluations.get(), evaluated_before + 1);
        let before = (work.preparations.get(), evaluations.get());
        runtime.set_theme(style);
        force_prepare(&mut runtime);
        SignalRuntime::settle_derived();
        for _ in 0..16 {
            assert_eq!(observed.get(), Some(expected));
        }
        assert_eq!(
            (work.preparations.get(), evaluations.get()),
            before,
            "equal style/idle reads do no preparation or derived work"
        );
        drop(runtime);
        SignalRuntime::settle_derived();
        assert_eq!(
            work.bounds.style(),
            None,
            "whole-runtime teardown retires the publication before scope teardown"
        );
        assert_eq!(observed.get(), None);
    });
}

#[test]
fn cancelled_geometry_registration_retires_the_same_style_reader() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let runtime = seed(leaf);
        assert!(work.bounds.style().is_some());
        runtime
            .arena
            .borrow()
            .capabilities
            .cancel_geometry(runtime.root.unwrap());
        SignalRuntime::settle_derived();
        assert_eq!(work.bounds.style(), None);
        assert_eq!(work.bounds.get(), None);
    });
}

/// A real mounted consumer which requires the canonical style-derived value
/// inside preparation, as NumberField's stepper and popup viewport engines do.
struct StyleDerivedPreparation {
    bounds: crate::GeometryBounds,
    derived: Rc<crate::PreparedGeometry<f32>>,
    seen: Rc<Cell<Option<f32>>>,
    preparations: Rc<Cell<usize>>,
    evaluations: Rc<Cell<usize>>,
    props: crate::StyleProps,
}
impl Renderable for StyleDerivedPreparation {
    fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
}
impl Widget for StyleDerivedPreparation {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        Some(&self.props)
    }
    fn geometry(&self) -> Option<crate::GeometryMount> {
        let inputs = self.bounds.clone();
        let evaluations = self.evaluations.clone();
        Some(
            crate::GeometryMount::bounds(&self.bounds).and(crate::GeometryMount::derived(
                &self.derived,
                move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            evaluations.set(evaluations.get() + 1);
                            bounds.get()?;
                            Some(inputs.style()?.font_size)
                        },
                    )
                },
            )),
        )
    }
    fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, _: CommittedRect) {
        let font = self
            .derived
            .get()
            .expect("canonical style derive must be ready before preparation");
        assert_eq!(
            font, ctx.theme.font_size,
            "same publication, never the prior style memo"
        );
        self.seen.set(Some(font));
        self.preparations.set(self.preparations.get() + 1);
    }
}

#[test]
fn style_derived_preparation_is_ready_on_first_mount_and_style_change_without_idle_work() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let font = rt.scope_run(|| Signal::new(19.0f32));
        let seen = Rc::new(Cell::new(None));
        let preparations = Rc::new(Cell::new(0));
        let evaluations = Rc::new(Cell::new(0));
        let widget = StyleDerivedPreparation {
            bounds: Default::default(),
            derived: Rc::new(Default::default()),
            seen: seen.clone(),
            preparations: preparations.clone(),
            evaluations: evaluations.clone(),
            props: crate::StyleProps::default()
                .with_font_size(openapp_style::IntoFontSize::into_font_size(font.clone())),
        };
        let (id, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(id);
        let size = Size {
            width: 160.0,
            height: 80.0,
        };
        let mut painter = openapp_paint::test_support::MockPainter::new();
        rt.tick(&[], size, &mut painter);
        assert_eq!(seen.get(), Some(19.0));
        assert_eq!(
            preparations.get(),
            1,
            "publication staging must not call preparation twice"
        );
        let idle_evaluations = evaluations.get();
        rt.tick(&[], size, &mut painter);
        assert_eq!(preparations.get(), 1);
        assert_eq!(
            evaluations.get(),
            idle_evaluations,
            "idle frame must do no derived work"
        );

        // Direct writes are deliberately visible to cascade reads, but dispatch
        // must not settle even an unrelated user derived or consume stale geometry.
        let user_runs = Rc::new(Cell::new(0));
        let user_derived = rt.scope_run(|| {
            let font = font.clone();
            let runs = user_runs.clone();
            openapp_signals::derived(move || {
                runs.set(runs.get() + 1);
                font.get() * 2.0
            })
        });
        let runs = user_runs.get();
        font.set(31.0);
        {
            let _dispatch = super::DispatchDepthGuard::enter(&rt.dispatch_depth);
            rt.prepare_geometry();
            rt.prepare_geometry();
        }
        assert_eq!(
            user_runs.get(),
            runs,
            "dispatch does not settle user derives"
        );
        assert_eq!(user_derived.peek(), 38.0);
        assert_eq!(
            preparations.get(),
            1,
            "unready publication remains deferred across repeated dispatch probes"
        );
        assert!(
            rt.geometry_prep_gate.get().is_none(),
            "deferred work must not be declared clean"
        );
        rt.tick(&[], size, &mut painter);
        assert_eq!(seen.get(), Some(31.0), "next real frame is final");
        assert_eq!(user_derived.peek(), 62.0);
        assert_eq!(preparations.get(), 2);
        let settled = evaluations.get();
        rt.tick(&[], size, &mut painter);
        assert_eq!(preparations.get(), 2);
        assert_eq!(evaluations.get(), settled);
    });
}

#[test]
fn preparation_key_and_repeated_visible_reads_share_one_recipient_fold() {
    struct VisibleConsumer {
        calls: Rc<Cell<usize>>,
        seen: Rc<Cell<Option<CommittedRect>>>,
    }
    impl Renderable for VisibleConsumer {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for VisibleConsumer {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::prepare())
        }
        fn geometry_uses_visible_rect(&self) -> bool {
            true
        }
        fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, rect: CommittedRect) {
            let first = ctx.visible_rect(rect);
            assert_eq!(ctx.visible_rect(rect), first);
            assert_eq!(ctx.visible_rect(rect), first);
            self.seen.set(first);
            self.calls.set(self.calls.get() + 1);
        }
    }
    on_main(|| {
        let calls = Rc::new(Cell::new(0));
        let seen = Rc::new(Cell::new(None));
        let (root, _) = node(
            None,
            vec![Box::new(VisibleConsumer {
                calls: calls.clone(),
                seen: seen.clone(),
            })],
        );
        let rt = seed(root);
        let root = rt.root.unwrap();
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        let child = children[0];
        rt.geometry_prepared.borrow_mut().remove(&child);
        let root_style = rt.theme.borrow().clone();
        let app_theme = rt.resolved_theme.borrow().clone();
        let viewport = Rect::new(0.0, 0.0, 100.0, 80.0);
        // Exercise the actual staged walk and consumer once, rather than
        // combining unrelated layout/paint/follow-up pass folds in one total.
        for changed in [true, false] {
            let before = calls.get();
            let jobs = std::cell::RefCell::new(Vec::new());
            let visited = std::cell::RefCell::new(crate::widget_id_map::WidgetIdSet::default());
            let extent_bars = std::cell::RefCell::new(Vec::new());
            crate::hit_test::VIEWPORT_FOLD_EDGES.with(|n| n.set(0));
            {
                let arena = rt.arena.borrow();
                arena.mappings.publish(&arena, &rt.bounds);
                let inputs = super::GeometryPreparationInputs {
                    scope: &rt.scope,
                    viewport,
                    arena: &arena,
                    bounds: &rt.bounds,
                    prepared: &rt.geometry_prepared,
                    paths: None,
                    owner: rt.window_id.raw().get(),
                    visited: &visited,
                    jobs: &jobs,
                    extent_bars: &extent_bars,
                };
                super::prepare_geometry_subtree(
                    &inputs,
                    &root_style,
                    &app_theme,
                    root,
                    rt.scale_factor(),
                    rt.direction.peek(),
                );
            }
            SignalRuntime::settle_derived();
            for bar in extent_bars.into_inner() {
                bar.settle_extent_damage();
            }
            {
                let arena = rt.arena.borrow();
                assert!(super::consume_geometry_jobs(
                    &arena,
                    &rt.bounds,
                    &rt.geometry_prepared,
                    &rt.pointer.revision,
                    rt.window_id.raw().get(),
                    jobs.into_inner(),
                    true
                ));
            }
            assert_eq!(seen.get(), Some(CommittedRect::new(0.0, 0.0, 100.0, 80.0)));
            assert_eq!(calls.get(), before + usize::from(changed));
            assert_eq!(
                crate::hit_test::VIEWPORT_FOLD_EDGES.with(|n| n.get()),
                1,
                "one real parent edge: key and all callback reads must use the same borrowed Frame"
            );
        }
    });
}

#[test]
fn deferred_publication_becomes_ready_at_next_event_boundary_without_a_paint_or_dispatch_settle() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let font = rt.scope_run(|| Signal::new(19.0f32));
        let seen = Rc::new(Cell::new(None));
        let preparations = Rc::new(Cell::new(0));
        let evaluations = Rc::new(Cell::new(0));
        let widget = StyleDerivedPreparation {
            bounds: Default::default(),
            derived: Rc::new(Default::default()),
            seen: seen.clone(),
            preparations: preparations.clone(),
            evaluations,
            props: crate::StyleProps::default()
                .with_font_size(openapp_style::IntoFontSize::into_font_size(font.clone())),
        };
        let (id, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(id);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        rt.tick(
            &[],
            Size {
                width: 160.0,
                height: 80.0,
            },
            &mut painter,
        );
        assert_eq!(seen.get(), Some(19.0));
        assert_eq!(preparations.get(), 1);
        let user_runs = Rc::new(Cell::new(0));
        let user_derived = rt.scope_run(|| {
            let font = font.clone();
            let runs = user_runs.clone();
            openapp_signals::derived(move || {
                runs.set(runs.get() + 1);
                font.get() * 2.0
            })
        });
        let runs = user_runs.get();
        font.set(31.0);
        {
            let _dispatch = super::DispatchDepthGuard::enter(&rt.dispatch_depth);
            rt.prepare_geometry();
            rt.prepare_geometry();
        }
        assert_eq!(
            preparations.get(),
            1,
            "dirty existing publication remains deferred across repeated dispatch probes"
        );
        assert_eq!(
            user_runs.get(),
            runs,
            "preparation must not settle user computations"
        );
        assert_eq!(user_derived.peek(), 38.0);
        assert!(
            !rt.geometry_prepared.borrow().contains_key(&id),
            "the old key was genuinely retired"
        );
        let flushes = rt.boundary_flush_count.get();
        // An inside move also changes HOVER/HOVER_WITHIN and correctly asks
        // for another preparation. Isolate this style-publication boundary
        // with a native cursor outside every actual root instead.
        let pos = openapp_geo::Point::new(-2.0, -2.0);
        for root in rt.live_roots(super::RootPurpose::Geometry) {
            assert!(
                crate::hit_test::hit_test(&rt.arena.borrow(), &rt.bounds, root.id, pos).is_empty(),
                "neutral pointer must miss every root"
            );
        }
        let pseudo = rt.arena.borrow().pseudo_state_bits(id);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            rt.arena.borrow().pseudo_state_bits(id),
            pseudo,
            "no unrelated hover/focus input changed during the work aperture"
        );
        assert_eq!(
            rt.boundary_flush_count.get(),
            flushes + 1,
            "the canonical next event boundary owns one flush"
        );
        assert_eq!(
            user_runs.get(),
            runs + 1,
            "only that actual boundary evaluates the user derive"
        );
        assert_eq!(user_derived.peek(), 62.0);
        assert_eq!(
            seen.get(),
            Some(31.0),
            "settled publication must no longer be starved by its absent previous key"
        );
        assert_eq!(
            preparations.get(),
            2,
            "exactly one fresh preparation without any test-driven tick or paint"
        );
    });
}

// An explicit core-only window presenter for bootstrap work witnesses.
// The real widget declares preparation, so its actual new-owner publication is
// observable without importing concrete widgets into the core crate.
fn bootstrap_find_bar_fixture(_: &WidgetArena, _: Option<WidgetId>) -> Box<dyn Widget> {
    struct Bar(crate::find_bar_overlay::TestFindBarController);
    impl Renderable for Bar {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for Bar {
        fn mount(&self, _mount: &crate::MountCtx<'_>) {
            crate::widget_internals::register_widget_probes::<Self>();
        }
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::prepare())
        }
    }

    impl crate::widget_internals::WidgetProbes for Bar {
        fn as_find_bar_overlay(&self) -> Option<crate::FindBarOverlayRef<'_>> {
            Some(crate::FindBarOverlayRef(&self.0))
        }
        fn as_find_bar_overlay_mut(&mut self) -> Option<crate::FindBarOverlayMut<'_>> {
            Some(crate::FindBarOverlayMut(&mut self.0))
        }
    }
    // The factory reads the controller probe before mount.
    crate::widget_internals::register_widget_probes::<Bar>();
    Box::new(Bar(Default::default()))
}

#[test]
fn fresh_find_bar_bootstrap_publishes_only_new_owner_without_consuming_existing_user_updates() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.set_find_bar(bootstrap_find_bar_fixture);
        let font = rt.scope_run(|| Signal::new(19.0f32));
        let seen = Rc::new(Cell::new(None));
        let preparations = Rc::new(Cell::new(0));
        let evaluations = Rc::new(Cell::new(0));
        let widget = StyleDerivedPreparation {
            bounds: Default::default(),
            derived: Rc::new(Default::default()),
            seen: seen.clone(),
            preparations: preparations.clone(),
            evaluations,
            props: crate::StyleProps::default()
                .with_font_size(openapp_style::IntoFontSize::into_font_size(font.clone())),
        };
        let (id, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(id);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        rt.tick(
            &[],
            Size {
                width: 160.0,
                height: 80.0,
            },
            &mut painter,
        );
        let before = rt
            .root_solve_work_for_test()
            .into_iter()
            .find(|row| row.0 == id)
            .unwrap();
        let user_runs = Rc::new(Cell::new(0));
        let user_derived = rt.scope_run(|| {
            let font = font.clone();
            let runs = user_runs.clone();
            openapp_signals::derived(move || {
                runs.set(runs.get() + 1);
                font.get() * 2.0
            })
        });
        let runs = user_runs.get();
        font.set(31.0);
        let flushes = rt.boundary_flush_count.get();
        {
            let _dispatch = super::DispatchDepthGuard::enter(&rt.dispatch_depth);
            rt.surface_find_bar();
        }
        let body = rt
            .find_bar
            .expect("actual newly mounted presenter")
            .widget_id();
        assert!(
            rt.bounds.get(body).is_some(),
            "fresh owner's canonical solve is published before opening returns"
        );
        assert!(
            rt.arena
                .borrow()
                .capabilities
                .read(body, |record| record
                    .geometry_style
                    .as_ref()
                    .and_then(|source| source.peek()))
                .flatten()
                .is_some(),
            "actual style source published"
        );
        assert!(
            !rt.geometry_prepared.borrow().contains_key(&body),
            "bootstrap publishes, never calls preparation before a boundary"
        );
        assert_eq!(
            user_runs.get(),
            runs,
            "fresh-owner initialization cannot settle existing user computations"
        );
        assert_eq!(user_derived.peek(), 38.0);
        assert_eq!(seen.get(), Some(19.0));
        assert_eq!(preparations.get(), 1);
        assert_eq!(
            rt.boundary_flush_count.get(),
            flushes,
            "bootstrap cannot introduce a hidden flush"
        );
        let work = rt.root_solve_work_for_test();
        assert_eq!(
            work.iter().find(|row| row.0 == id).unwrap(),
            &before,
            "existing dirty owner is not solved by fresh bootstrap"
        );
        assert_eq!(
            work.iter().find(|row| row.0 == body).unwrap().3,
            1,
            "one real solve of the new root"
        );
    });
}

#[test]
fn fresh_find_bar_bootstrap_does_not_consume_existing_computed_mapping() {
    struct Mapped {
        mapping: crate::Mapping,
        prepares: Rc<Cell<usize>>,
    }
    impl Renderable for Mapped {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for Mapped {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mapping(&self) -> crate::Mapping {
            self.mapping.clone()
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::prepare())
        }
        fn prepare_geometry(&self, _: &GeometryCtx<'_>, _: CommittedRect) {
            self.prepares.set(self.prepares.get() + 1);
        }
    }
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.set_find_bar(bootstrap_find_bar_fixture);
        let offset = rt.scope_run(|| Signal::new(11.0f32));
        let reads = Rc::new(Cell::new(0));
        let prepares = Rc::new(Cell::new(0));
        let input = offset.clone();
        let calls = reads.clone();
        let declaration =
            crate::Mapping::new().transform(crate::MappingValue::computed(move |_| {
                calls.set(calls.get() + 1);
                openapp_geo::Affine::translate(input.get(), 0.0)
            }));
        let (id, _) = rt.insert_dyn_scoped(Box::new(Mapped {
            mapping: declaration,
            prepares: prepares.clone(),
        }));
        rt.set_root(id);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        rt.tick(
            &[],
            Size {
                width: 160.0,
                height: 80.0,
            },
            &mut painter,
        );
        let before = reads.get();
        let before_prepares = prepares.get();
        let published = rt.arena.borrow().mappings.published(id).unwrap().transform;
        offset.set(37.0);
        {
            let _dispatch = super::DispatchDepthGuard::enter(&rt.dispatch_depth);
            rt.surface_find_bar();
        }
        assert_eq!(
            reads.get(),
            before,
            "actual new owner bootstrap cannot re-evaluate an existing computed mapping"
        );
        assert_eq!(prepares.get(), before_prepares);
        assert_eq!(
            rt.arena.borrow().mappings.published(id).unwrap().transform,
            published
        );
        assert!(
            rt.arena.borrow().mappings.needs_publication(&rt.bounds),
            "old mapping work remains queued"
        );
        assert!(
            rt.bounds.get(rt.find_bar.unwrap().widget_id()).is_some(),
            "new root really initialized"
        );
    });
}

#[test]
fn custom_find_bar_factory_mapping_runs_once_with_its_actual_solved_allocation() {
    struct Root;
    impl Renderable for Root {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for Root {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    struct Bar {
        controller: crate::find_bar_overlay::TestFindBarController,
        seen: Rc<std::cell::RefCell<Vec<CommittedRect>>>,
    }
    impl Renderable for Bar {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for Bar {
        fn mount(&self, _mount: &crate::MountCtx<'_>) {
            crate::widget_internals::register_widget_probes::<Self>();
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::prepare())
        }
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::StructuralContainer {
                own_size: crate::OwnSize::Auto,
                children: Vec::new(),
            })
        }
        fn mapping(&self) -> crate::Mapping {
            let seen = self.seen.clone();
            crate::Mapping::new().transform(crate::MappingValue::computed(move |bounds| {
                seen.borrow_mut().push(bounds);
                openapp_geo::Affine::translate(7.0, 9.0)
            }))
        }
    }

    impl crate::widget_internals::WidgetProbes for Bar {
        fn as_find_bar_overlay(&self) -> Option<crate::FindBarOverlayRef<'_>> {
            Some(crate::FindBarOverlayRef(&self.controller))
        }
        fn as_find_bar_overlay_mut(&mut self) -> Option<crate::FindBarOverlayMut<'_>> {
            Some(crate::FindBarOverlayMut(&mut self.controller))
        }
    }
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        // The window factory creates the observed actual Widget; its owned
        // mapping receipt is read after mount.
        rt.set_find_bar(|_, _| {
            crate::widget_internals::register_widget_probes::<Bar>();
            Box::new(Bar {
                controller: Default::default(),
                seen: Rc::new(std::cell::RefCell::new(Vec::new())),
            })
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(Root));
        rt.set_root(id);
        rt.layout(Size {
            width: 160.0,
            height: 80.0,
        });
        assert!(rt.find_bar.is_none(), "factory has not been invoked yet");
        {
            let _dispatch = super::DispatchDepthGuard::enter(&rt.dispatch_depth);
            rt.surface_find_bar();
        }
        let body = rt.find_bar.expect("actual registered owner").widget_id();
        let seen = {
            let arena = rt.arena.borrow();
            (arena.get(body).unwrap() as &dyn std::any::Any)
                .downcast_ref::<Bar>()
                .unwrap()
                .seen
                .clone()
        };
        let solved = rt.bounds.get(body).expect("canonical root solution");
        assert_eq!(solved, CommittedRect::new(0.0, 0.0, 160.0, 80.0));
        assert_eq!(&*seen.borrow(),&[solved],"new mapping must execute once at canonical publication, never as a zero-bounds projection fallback");
        assert_eq!(
            rt.arena
                .borrow()
                .mappings
                .published(body)
                .unwrap()
                .transform,
            openapp_geo::Affine::translate(7.0, 9.0)
        );
    });
}

// Real Runtime consumption controls for late geometry publication and paint writes.
#[cfg(test)]
mod paint_debt_controls {
    use super::{on_main, CommittedRect, Runtime};
    use crate::{GeometryBounds, GeometryMount, PaintCtx, Renderable, Widget, WidgetArena};
    use openapp_geo::{Size, WidgetId};
    use openapp_paint::{test_support::MockPainter, Color, Paint};
    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalRuntime};
    use std::{cell::Cell, num::NonZeroU64, rc::Rc};

    const VIEW: Size = Size {
        width: 180.0,
        height: 100.0,
    };
    struct Leaf {
        bounds: GeometryBounds,
        value: Signal<u32>,
        late: Option<(Signal<u32>, Rc<Cell<bool>>)>,
    }
    impl Renderable for Leaf {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: CommittedRect) {
            let local = self
                .bounds
                .local()
                .expect("actual runtime publishes geometry before paint");
            let rect = self.bounds.to_committed_rect_with_offset(local, 0.0, 0.0);
            let value = self.value.get();
            ctx.painter
                .fill_rect(rect, &Paint::Solid(Color::rgb(value as u8, 7, 13)));
            if let Some((target, armed)) = &self.late {
                if armed.replace(false) {
                    target.set(target.peek() + 1);
                }
            }
        }
    }
    impl Widget for Leaf {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<GeometryMount> {
            Some(GeometryMount::bounds(&self.bounds))
        }
        fn type_name(&self) -> &'static str {
            "PaintDebtLeaf"
        }
        fn measure_context(
            &self,
            _: &crate::MeasureCtx<'_>,
        ) -> Option<Box<dyn Fn(crate::MeasureInput) -> crate::Measured>> {
            Some(Box::new(move |input: crate::MeasureInput| {
                let size = {
                    Size {
                        width: 40.0,
                        height: 20.0,
                    }
                };
                crate::Measured::new(openapp_geo::Size {
                    width: size.width,
                    height: input.height.unwrap_or(size.height),
                })
            }))
        }
    }
    struct Row {
        pending: Vec<Box<dyn Widget>>,
        children: Vec<WidgetId>,
    }
    impl Renderable for Row {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for Row {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(&self.children);
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            for child in self.pending.drain(..) {
                self.children.push(arena.insert_dyn(child).0);
            }
        }
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::FlexContainer {
                axis: crate::FlexDirection::Column,
                gap: 0.0,
                padding: openapp_geo::Insets::ZERO,
                align: crate::AlignItems::Stretch,
                justify: crate::JustifyContent::Start,
            })
        }
    }
    fn leaf(value: Signal<u32>, late: Option<(Signal<u32>, Rc<Cell<bool>>)>) -> Box<dyn Widget> {
        Box::new(Leaf {
            bounds: GeometryBounds::default(),
            value,
            late,
        })
    }
    fn mount(window: u64, children: Vec<Box<dyn Widget>>) -> Runtime {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window).unwrap()));
        let (id, _) = rt.insert_dyn_scoped(Box::new(Row {
            pending: children,
            children: Vec::new(),
        }));
        rt.set_root(id);
        for _ in 0..4 {
            let _ = tick(&mut rt, VIEW);
        }
        rt
    }
    fn tick(rt: &mut Runtime, size: Size) -> Vec<(CommittedRect, Color)> {
        let mut painter = MockPainter::new();
        rt.tick(&[], size, &mut painter);
        painter
            .rect_fill_calls()
            .filter_map(|(rect, paint)| match paint {
                Paint::Solid(color)
                    if (color.to_rgba_u32() & 0x00ff_ffff)
                        == (Color::rgb(0, 7, 13).to_rgba_u32() & 0x00ff_ffff) =>
                {
                    Some((rect, *color))
                }
                _ => None,
            })
            .collect()
    }
    fn color(value: u32) -> Color {
        Color::rgb(value as u8, 7, 13)
    }

    #[test]
    fn current_geometry_publication_is_consumed_before_the_next_idle_frame() {
        on_main(|| {
            let value = Signal::new(31);
            let mut rt = mount(601_960, vec![leaf(value.clone(), None)]);
            let resized = Size {
                width: 260.0,
                height: 100.0,
            };
            let painted = tick(&mut rt, resized);
            assert_eq!(painted.len(), 1);
            assert_eq!(painted[0].0.size.width, 260.0);
            assert_eq!(painted[0].1, color(31));
            assert!(
                !SignalRuntime::owner_has_pending_widget_dirty(601_960),
                "current geometry was actually painted, no owner debt remains"
            );
            assert!(
                !SignalRuntime::has_pending(),
                "served geometry publication must also leave the host globally idle"
            );
            assert!(
                tick(&mut rt, resized).is_empty(),
                "unchanged next frame emits zero leaf ink"
            );
            value.set(32);
            let changed = tick(&mut rt, resized);
            assert_eq!(changed.len(), 1);
            assert_eq!(changed[0].1, color(32), "a later real input still repaints");
        });
    }

    #[test]
    fn later_same_widget_same_signal_write_inside_paint_survives() {
        on_main(|| {
            let value = Signal::new(41);
            let armed = Rc::new(Cell::new(false));
            let mut rt = mount(
                601_961,
                vec![leaf(value.clone(), Some((value.clone(), armed.clone())))],
            );
            value.set(42);
            armed.set(true);
            let first = tick(&mut rt, VIEW);
            assert_eq!(first.len(), 1);
            assert_eq!(first[0].1, color(42));
            assert_eq!(value.peek(), 43);
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(601_961),
                "late write remains owed"
            );
            let second = tick(&mut rt, VIEW);
            assert_eq!(second.len(), 1);
            assert_eq!(second[0].1, color(43));
        });
    }

    #[test]
    fn later_sibling_writer_keeps_already_painted_reader_owed() {
        on_main(|| {
            let shared = Signal::new(51);
            let writer = Signal::new(71);
            let armed = Rc::new(Cell::new(false));
            let mut rt = mount(
                601_962,
                vec![
                    leaf(shared.clone(), None),
                    leaf(writer.clone(), Some((shared.clone(), armed.clone()))),
                ],
            );
            shared.set(52);
            writer.set(72);
            armed.set(true);
            let first = tick(&mut rt, VIEW);
            assert_eq!(
                first.iter().map(|(_, c)| *c).collect::<Vec<_>>(),
                vec![color(52), color(72)],
                "reader really painted before writer"
            );
            assert_eq!(shared.peek(), 53);
            assert!(SignalRuntime::owner_has_pending_widget_dirty(601_962));
            let second = tick(&mut rt, VIEW);
            assert!(
                second.iter().any(|(_, c)| *c == color(53)),
                "later writer cannot erase prior reader's next frame"
            );
        });
    }

    #[test]
    fn colliding_window_ids_and_shared_signal_keep_the_other_window_owed() {
        on_main(|| {
            for reverse in [false, true] {
                let shared = Signal::new(81);
                let mut a = mount(601_963, vec![leaf(shared.clone(), None)]);
                let mut b = mount(601_964, vec![leaf(shared.clone(), None)]);
                assert_ne!(a.root, b.root, "live arenas mint process-unique ids");
                let (first, second) = if reverse {
                    (&mut b, &mut a)
                } else {
                    (&mut a, &mut b)
                };
                shared.set(82);
                // Same multi-runtime fanout as WidgetApp before its first tick drains.
                first.apply_pending_signal_dirty();
                second.apply_pending_signal_dirty();
                let drawn = tick(first, VIEW);
                assert!(drawn.iter().any(|(_, c)| *c == color(82)));
                assert!(
                    second.needs_redraw(),
                    "one owner consuming cannot clear the other arena's debt"
                );
                let other = tick(second, VIEW);
                assert!(other.iter().any(|(_, c)| *c == color(82)));
            }
        });
    }
    #[test]
    fn direct_paint_ack_cannot_consume_a_colliding_windows_unapplied_queue() {
        on_main(|| {
            for reverse in [false, true] {
                let shared = Signal::new(91);
                let mut a = mount(601_965, vec![leaf(shared.clone(), None)]);
                let mut b = mount(601_966, vec![leaf(shared.clone(), None)]);
                assert_ne!(a.root, b.root, "live arenas mint process-unique ids");
                let (first, second, second_owner) = if reverse {
                    (&mut b, &mut a, 601_965)
                } else {
                    (&mut a, &mut b, 601_966)
                };
                assert!(
                    !second.needs_redraw(),
                    "B starts with no latched arena dirty bit"
                );
                shared.set(92);
                assert!(SignalRuntime::owner_has_pending_widget_dirty(second_owner));
                // Deliberately NO B apply and NO Runtime::tick global drain. A's
                // real paint must not acknowledge B's still-unapplied queue row.
                first.apply_pending_signal_dirty();
                let mut first_painter = MockPainter::new();
                first.paint(&mut first_painter);
                assert!(first_painter
                    .rect_fill_calls()
                    .any(|(_, p)| matches!(p,Paint::Solid(c) if *c==color(92))));
                assert!(
                    !second.needs_redraw(),
                    "B's arena remains unapplied; provenance is the only surviving debt"
                );
                assert!(
                    SignalRuntime::owner_has_pending_widget_dirty(second_owner),
                    "A consumed its pixels but B's same-ID/shared-signal queue claim must remain"
                );
                second.apply_pending_signal_dirty();
                assert!(
                    second.needs_redraw(),
                    "preserved queue actually dirties B when applied"
                );
                let mut second_painter = MockPainter::new();
                second.paint(&mut second_painter);
                assert!(
                    second_painter
                        .rect_fill_calls()
                        .any(|(_, p)| matches!(p,Paint::Solid(c) if *c==color(92))),
                    "B's real later paint consumes the shared new value"
                );
            }
        });
    }

    #[cfg(feature = "skia")]
    #[test]
    fn retained_surface_consumes_published_geometry_and_next_frame_is_idle() {
        on_main(|| {
            use openapp_paint::Painter;
            assert!(
                openapp_paint::partial_repaint_engaged(),
                "this control exercises the real partial path"
            );
            let value = Signal::new(61);
            let mut rt = mount(601_967, vec![leaf(value, None)]);
            let mut painter = openapp_paint::test_support::build_test_painter(
                skia_safe::surfaces::raster_n32_premul((260, 100)).unwrap(),
            );
            assert!(painter.target_retains_content());
            rt.tick(&[], VIEW, &mut painter);
            let resized = Size {
                width: 260.0,
                height: 100.0,
            };
            let before = painter.fill_pixel_count_since_frame_start();
            rt.tick(&[], resized, &mut painter);
            let after = painter.fill_pixel_count_since_frame_start();
            assert!(
                after > before,
                "actual retained backend paints current geometry"
            );
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(601_967));
            rt.tick(&[], resized, &mut painter);
            assert_eq!(
                painter.fill_pixel_count_since_frame_start(),
                after,
                "next idle frame has zero actual backend fill work"
            );
            let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let mut rgba = vec![0u8; 260 * 100 * 4];
            let info = skia_safe::ImageInfo::new(
                (260, 100),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            assert!(surface.read_pixels(&info, &mut rgba, 260 * 4, (0, 0)));
            assert_eq!(
                &rgba[(10 * 260 + 10) * 4..(10 * 260 + 10) * 4 + 4],
                &[61, 7, 13, 255]
            );
        });
    }

    #[test]
    fn damage_coverage_rejects_partial_ink_and_bbox_holes() {
        use openapp_geo::Rect;
        use openapp_paint::DamageSet;
        let viewport = Rect::new(0.0, 0.0, 100.0, 100.0);
        let ink = Rect::new(10.0, 10.0, 30.0, 20.0);
        let mut partial = DamageSet::new((100, 100));
        partial.add(Rect::new(10.0, 10.0, 10.0, 20.0));
        assert!(!super::super::paint_debt_footprint_covered(
            Some(&partial),
            viewport,
            ink,
            1.0
        ));
        partial.add(Rect::new(30.0, 10.0, 10.0, 20.0));
        assert_eq!(partial.bounding_rect(), Some(ink));
        assert!(
            !super::super::paint_debt_footprint_covered(Some(&partial), viewport, ink, 1.0),
            "bbox contains a real undamaged hole"
        );
        let mut complete = DamageSet::new((100, 100));
        complete.add(ink);
        assert!(super::super::paint_debt_footprint_covered(
            Some(&complete),
            viewport,
            ink,
            1.0
        ));
        assert!(!super::super::paint_debt_footprint_covered(
            None, viewport, ink, 1.0
        ));
        assert!(!super::super::paint_debt_footprint_covered(
            Some(&complete),
            viewport,
            Rect::new(f32::NAN, 10.0, 1.0, 1.0),
            1.0
        ));
    }

    struct AbortAfterPaint {
        inner: Leaf,
        armed: Rc<Cell<bool>>,
    }
    impl Renderable for AbortAfterPaint {
        fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: CommittedRect) {
            self.inner.paint(ctx, bounds);
            if self.armed.replace(false) {
                panic!("abort real body after ink, before frame commit");
            }
        }
    }
    impl Widget for AbortAfterPaint {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<GeometryMount> {
            self.inner.geometry()
        }
        fn measure_context(
            &self,
            ctx: &crate::MeasureCtx<'_>,
        ) -> Option<Box<dyn Fn(crate::MeasureInput) -> crate::Measured>> {
            self.inner.measure_context(ctx)
        }
    }
    #[test]
    fn failed_actual_runtime_paint_keeps_receipt_until_successful_retry() {
        on_main(|| {
            let value = Signal::new(101);
            let armed = Rc::new(Cell::new(false));
            let child = AbortAfterPaint {
                inner: Leaf {
                    bounds: GeometryBounds::default(),
                    value: value.clone(),
                    late: None,
                },
                armed: armed.clone(),
            };
            let mut rt = mount(601_968, vec![Box::new(child)]);
            value.set(102);
            armed.set(true);
            let mut painter = MockPainter::new();
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || rt.paint(&mut painter)
            ))
            .is_err());
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(601_968),
                "failed frame cannot acknowledge even already-emitted ink"
            );
            let mut retry = MockPainter::new();
            rt.paint(&mut retry);
            assert!(retry
                .rect_fill_calls()
                .any(|(_, p)| matches!(p,Paint::Solid(c) if *c==color(102))));
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(601_968));
        });
    }

    #[cfg(feature = "devtools-bridge")]
    #[test]
    fn swallowed_actual_frame_retains_paint_debt() {
        on_main(|| {
            let value = Signal::new(111);
            let mut rt = mount(601_969, vec![leaf(value.clone(), None)]);
            value.set(112);
            rt.arm_fault_swallow_damage();
            let mut swallowed = MockPainter::new();
            rt.paint(&mut swallowed);
            assert!(!swallowed
                .rect_fill_calls()
                .any(|(_, p)| matches!(p,Paint::Solid(c) if *c==color(112))));
            assert!(SignalRuntime::owner_has_pending_widget_dirty(601_969));
            let mut repair = MockPainter::new();
            rt.paint(&mut repair);
            assert!(repair
                .rect_fill_calls()
                .any(|(_, p)| matches!(p,Paint::Solid(c) if *c==color(112))));
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(601_969));
        });
    }

    struct ScopedMeasure(Signal<String>);
    impl Renderable for ScopedMeasure {
        fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: CommittedRect) {
            ctx.painter.fill_rect(
                bounds,
                &Paint::Solid(Color::rgb(self.0.get().as_bytes()[0], 7, 13)),
            );
        }
    }
    impl Widget for ScopedMeasure {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn measure_context(
            &self,
            _: &crate::MeasureCtx<'_>,
        ) -> Option<Box<dyn Fn(crate::MeasureInput) -> crate::Measured>> {
            let width = self.0.get().len() as f32 * 10.0;
            Some(Box::new(move |input: crate::MeasureInput| {
                let size = {
                    Size {
                        width,
                        height: 20.0,
                    }
                };
                crate::Measured::new(openapp_geo::Size {
                    width: size.width,
                    height: input.height.unwrap_or(size.height),
                })
            }))
        }
    }
    #[test]
    fn fanout_same_size_measurement_uses_receiving_owner_without_ambient_scope() {
        on_main(|| {
            let content = Signal::new(String::from("A"));
            let mut rt = mount(601_970, vec![Box::new(ScopedMeasure(content.clone()))]);
            let mut children = Vec::new();
            rt.arena()
                .get(rt.root.unwrap())
                .unwrap()
                .children(&mut children);
            assert_eq!(children.len(), 1);
            let leaf = children[0];
            assert_eq!(SignalRuntime::widget_subscription_count_for(None, leaf), 0);
            for (next, foreign_owner) in [("B", None), ("C", Some(601_971))] {
                content.set(next.to_owned());
                SignalRuntime::flush();
                {
                    let _foreign = foreign_owner.map(SignalRuntime::push_subscription_owner);
                    rt.apply_pending_signal_dirty();
                }
                assert_eq!(
                    SignalRuntime::widget_subscription_count_for(None, leaf),
                    0,
                    "fanout remeasurement cannot mint an unowned subscription"
                );
                assert_eq!(
                    SignalRuntime::widget_subscription_count_for(Some(601_971), leaf),
                    0,
                    "a caller's foreign scope cannot own the receiving runtime's read"
                );
                assert!(SignalRuntime::widget_subscription_count_for(Some(601_970), leaf) > 0);
                let arena = rt.arena();
                let bits = arena.dirty_bits_for(leaf).unwrap();
                assert!(
                    bits.paint_dirty() && !bits.layout_dirty(),
                    "actual equal-size measure must downgrade to paint-only"
                );
                assert!(
                    rt.downgrade_restamp.borrow().contains(&leaf),
                    "fresh measured closure is queued by the real downgrade path"
                );
                drop(arena);
                let painted = tick(&mut rt, VIEW);
                assert!(painted
                    .iter()
                    .any(|(_, c)| *c == color(u32::from(next.as_bytes()[0]))));
            }
        });
    }

    #[test]
    fn receiving_owner_flush_preserves_a_later_write_from_actual_same_size_measurement() {
        struct Measured {
            content: Signal<String>,
            armed: Rc<Cell<bool>>,
        }
        impl Renderable for Measured {
            fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {
                let _ = self.content.get();
            }
        }
        impl Widget for Measured {
            fn style_properties(&self) -> Option<&crate::StyleProps> {
                None
            }
            fn measure_context(
                &self,
                _: &crate::MeasureCtx<'_>,
            ) -> Option<Box<dyn Fn(crate::MeasureInput) -> crate::Measured>> {
                let value = self.content.get();
                if self.armed.replace(false) {
                    self.content.set(String::from("C"));
                }
                let width = value.len() as f32 * 10.0;
                Some(Box::new(move |input: crate::MeasureInput| {
                    let size = {
                        Size {
                            width,
                            height: 20.0,
                        }
                    };
                    crate::Measured::new(openapp_geo::Size {
                        width: size.width,
                        height: input.height.unwrap_or(size.height),
                    })
                }))
            }
        }
        on_main(|| {
            let owner = 601_995;
            let content = Signal::new(String::from("A"));
            let armed = Rc::new(Cell::new(false));
            let mut runtime = mount(
                owner,
                vec![Box::new(Measured {
                    content: content.clone(),
                    armed: armed.clone(),
                })],
            );
            let size = Size {
                width: 160.0,
                height: 80.0,
            };
            for _ in 0..3 {
                runtime.tick(
                    &[],
                    size,
                    &mut openapp_paint::test_support::MockPainter::new(),
                );
            }
            content.set(String::from("B"));
            armed.set(true);
            runtime.flush_signals();
            assert!(!armed.get(), "the actual same-size remeasurement ran");
            assert_eq!(content.peek(), "C");
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(owner),
                "measurement's later write survives this owner's taken snapshot"
            );
            runtime.tick(
                &[],
                size,
                &mut openapp_paint::test_support::MockPainter::new(),
            );
            assert_eq!(content.peek(), "C");
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(owner));
        });
    }
}

#[test]
fn final_focus_geometry_tracks_same_recipient_reparented_focus_and_hover_chains() {
    struct StateNode {
        pending: Vec<Box<dyn Widget>>,
        children: Vec<WidgetId>,
        focusable: bool,
        bounds: crate::GeometryBounds,
        seen: Rc<Cell<crate::PseudoStateRead>>,
        preparations: Rc<Cell<usize>>,
    }
    impl Renderable for StateNode {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for StateNode {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn is_focusable(&self) -> bool {
            self.focusable
        }
        fn layout_style(&self) -> crate::LayoutStyle {
            crate::LayoutStyle {
                width: Some(openapp_style::Dimension::Px(100.0)),
                height: Some(openapp_style::Dimension::Px(80.0)),
                ..Default::default()
            }
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            for child in self.pending.drain(..) {
                self.children.push(arena.insert_dyn(child).0);
            }
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.children.iter().copied());
        }
        // Heat 3 / U5-1 c — a focusable (childless) StateNode answers the zero
        // door its b1-era default `layout` answered.
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            self.focusable
                .then(|| crate::IntrinsicSize::new(Size::default()))
        }
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            (!self.focusable).then_some(crate::TaffyStyleContribution::FlexContainer {
                axis: crate::FlexDirection::Column,
                gap: 0.0,
                padding: openapp_geo::Insets::ZERO,
                align: crate::AlignItems::Stretch,
                justify: crate::JustifyContent::Start,
            })
        }
        fn geometry(&self) -> Option<crate::GeometryMount> {
            Some(crate::GeometryMount::bounds(&self.bounds))
        }
        fn prepare_geometry(&self, _: &GeometryCtx<'_>, _: CommittedRect) {
            self.seen.set(
                self.bounds
                    .pseudo_state()
                    .expect("actual mounted pseudo source"),
            );
            self.preparations.set(self.preparations.get() + 1);
        }
    }
    type StateNodeObservations = (
        Box<dyn Widget>,
        Rc<Cell<crate::PseudoStateRead>>,
        Rc<Cell<usize>>,
    );
    fn state_node(focusable: bool, pending: Vec<Box<dyn Widget>>) -> StateNodeObservations {
        let seen = Rc::new(Cell::new(crate::PseudoStateRead::default()));
        let preparations = Rc::new(Cell::new(0));
        (
            Box::new(StateNode {
                pending,
                children: Vec::new(),
                focusable,
                bounds: Default::default(),
                seen: seen.clone(),
                preparations: preparations.clone(),
            }),
            seen,
            preparations,
        )
    }
    on_main(|| {
        let (leaf, leaf_seen, _) = state_node(true, Vec::new());
        let (left, left_seen, left_work) = state_node(false, vec![leaf]);
        let (right, right_seen, right_work) = state_node(false, Vec::new());
        let (root, _, _) = state_node(false, vec![left, right]);
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        let (left, right, leaf) = {
            let arena = rt.arena();
            let mut branches = Vec::new();
            arena.get(root).unwrap().children(&mut branches);
            let mut children = Vec::new();
            arena.get(branches[0]).unwrap().children(&mut children);
            (branches[0], branches[1], children[0])
        };
        rt.arena().register_initial_focus(leaf);
        let size = Size {
            width: 300.0,
            height: 240.0,
        };
        rt.layout(size);
        assert_eq!(rt.focus.focused().map(|handle| handle.id()), Some(leaf));
        assert!(
            leaf_seen.get().focused(),
            "early initial-focus request reaches canonical pseudo geometry"
        );
        rt.publish_physical_hover(&[root, left, leaf]);
        rt.layout(size);
        // api-leftovers-5: geometry reads the decoded state; both within-facts.
        let within = |s: crate::PseudoStateRead| s.focus_within() && s.hover_within();
        let none_within = |s: crate::PseudoStateRead| !s.focus_within() && !s.hover_within();
        assert!(within(left_seen.get()));
        assert!(none_within(right_seen.get()));
        {
            let mut arena = rt.arena_mut();
            (arena.get_mut(left).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<StateNode>()
                .unwrap()
                .children
                .clear();
            (arena.get_mut(right).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<StateNode>()
                .unwrap()
                .children
                .push(leaf);
            arena.record_parent_links_for(left);
            arena.record_parent_links_for(right);
            assert!(arena.mark_layout_dirty_for_test(left));
            assert!(arena.mark_layout_dirty_for_test(right));
        }
        rt.layout(size);
        assert_eq!(
            rt.focus.focused().map(|handle| handle.id()),
            Some(leaf),
            "recipient identity did not change"
        );
        assert_eq!(
            rt.hovered_widget.get(),
            Some(leaf),
            "physical recipient did not change during this layout"
        );
        assert!(
            none_within(left_seen.get()),
            "old ancestry is gone from prepared geometry immediately"
        );
        assert!(
            within(right_seen.get()),
            "new ancestry reaches prepared geometry in the same layout"
        );
        let before = (left_work.get(), right_work.get());
        for _ in 0..8 {
            rt.prepare_geometry();
        }
        assert_eq!(
            (left_work.get(), right_work.get()),
            before,
            "unchanged canonical gate adds no preparation"
        );
    });
}

#[test]
fn native_allocation_preserves_translated_degenerate_boxes_and_rejects_invalid_frames() {
    struct ZeroLeaf;
    impl Renderable for ZeroLeaf {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for ZeroLeaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size {
                width: 0.0,
                height: 1.0,
            }))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn layout_style(&self) -> crate::LayoutStyle {
            crate::LayoutStyle {
                width: Some(openapp_style::Dimension::Px(0.0)),
                height: Some(openapp_style::Dimension::Px(1.0)),
                ..Default::default()
            }
        }
    }
    struct Parent {
        child: WidgetId,
        transform: Signal<openapp_geo::Affine>,
    }
    impl Renderable for Parent {
        fn paint(&self, _: &mut PaintCtx<'_>, _: CommittedRect) {}
    }
    impl Widget for Parent {
        fn mapping(&self) -> crate::Mapping {
            let transform = self.transform.clone();
            crate::Mapping::new().transform(crate::MappingValue::computed(move |_| transform.get()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.push(self.child);
        }
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::FlexContainer {
                axis: crate::FlexDirection::Column,
                gap: 0.0,
                padding: openapp_geo::Insets::ZERO,
                align: crate::AlignItems::Start,
                justify: crate::JustifyContent::Start,
            })
        }
    }
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let transform =
            runtime.scope_run(|| Signal::new(openapp_geo::Affine::translate(17.0, 23.0)));
        let (child, _) = runtime.insert_dyn_scoped(Box::new(ZeroLeaf));
        let (root, _) = runtime.insert_dyn_scoped(Box::new(Parent {
            child,
            transform: transform.clone(),
        }));
        runtime.set_root(root);
        runtime.tick(
            &[],
            Size {
                width: 200.0,
                height: 100.0,
            },
            &mut openapp_paint::test_support::MockPainter::new(),
        );
        assert_eq!(
            runtime.bounds.get(child).unwrap().size,
            Size {
                width: 0.0,
                height: 1.0
            }
        );
        assert_eq!(
            runtime.native_allocation_for_test(child),
            Some(openapp_geo::Rect::new(17.0, 23.0, 0.0, 1.0))
        );
        assert_eq!(
            runtime.native_bounds_for_test(child),
            None,
            "degenerate allocation has no visible intersection"
        );
        {
            let arena = runtime.arena.borrow();
            let frame = crate::Frame::for_geometry(&arena, &runtime.bounds, child).unwrap();
            assert!(frame.allocation_window_rect().is_some());
            transform.set(openapp_geo::Affine::scale(0.0, 1.0));
            arena.mappings.publish(&arena, &runtime.bounds);
            assert_eq!(
                frame.allocation_window_rect(),
                None,
                "a stale published frame cannot project"
            );
        }
        assert_eq!(
            runtime.native_allocation_for_test(child),
            None,
            "current singular mapping is refused"
        );
        transform.set(openapp_geo::Affine::translate(17.0, 23.0));
        {
            let arena = runtime.arena.borrow();
            arena.mappings.publish(&arena, &runtime.bounds);
        }
        runtime
            .bounds
            .insert(child, CommittedRect::new(f32::NAN, 0.0, 0.0, 1.0));
        assert_eq!(
            runtime.native_allocation_for_test(child),
            None,
            "nonfinite actual allocation is refused"
        );
        runtime
            .bounds
            .insert(child, CommittedRect::new(0.0, 0.0, 0.0, 1.0));
        runtime.remove_widget(child);
        runtime.drain_drop_queue_for_test_support();
        assert_eq!(
            runtime.native_allocation_for_test(child),
            None,
            "retired owner cannot mint a frame"
        );
    });
}
