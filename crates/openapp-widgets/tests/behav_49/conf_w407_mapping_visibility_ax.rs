//! Current API RED: Mapping visibility must retire and restore the ordinary
//! AX subtree through the actual adapter, not just omit it from one snapshot.
//! Mapping hides child paint and all subtree hits; its own paint stays intact.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{
    adapter_handle::AdapterDemand, test_support::MockAccessKitAdapter, AccessibilityNode, AxRole,
    ChildSlot, Dimension, LayoutStyle, Mapping, OwnSize, PaintCtx, Renderable, Runtime,
    SolvedChild, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget,
    WidgetArena,
};
use openapp_widgets_testkit::{consumer_apply::ConsumerHarness, on_main};
use std::num::NonZeroU64;

const VIEW: Size = Size {
    width: 160.0,
    height: 100.0,
};
const BLUE: Color = Color::rgba(20, 50, 180, 255);
const RED: Color = Color::rgba(220, 30, 40, 255);
const LEAF: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 20.0),
    size: Size {
        width: 60.0,
        height: 30.0,
    },
};
const NESTED: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 10.0),
    size: Size {
        width: 120.0,
        height: 80.0,
    },
};
fn node(role: AxRole, name: &str) -> AccessibilityNode {
    AccessibilityNode::new(role).with_name(Some(name.to_owned()))
}
fn fixed(size: Size) -> LayoutStyle {
    LayoutStyle::default()
        .with_width(Dimension::Px(size.width))
        .with_height(Dimension::Px(size.height))
}
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(rect, &Paint::Solid(RED));
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(LEAF.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W407MappingAxLeaf"
    }
    fn layout_style(&self) -> LayoutStyle {
        fixed(LEAF.size)
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(node(AxRole::Button, "Mapped child"))
    }
}
struct Parent {
    child: ChildSlot<Leaf>,
    shown: Signal<bool>,
    size: Size,
    publishes: bool,
}
impl Renderable for Parent {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(rect, &Paint::Solid(BLUE));
    }
}
impl Widget for Parent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W407MappingAxParent"
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.id());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
    fn layout_style(&self) -> LayoutStyle {
        fixed(self.size)
    }
    fn mapping(&self) -> Mapping {
        Mapping::new().visible(self.shown.clone())
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.publishes
            .then(|| node(AxRole::Generic, "Mapped parent"))
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(
            StructuralPlacement::new(
                self.child
                    .id()
                    .into_iter()
                    .map(|id| StructuralChildPlacement::new(id, LEAF))
                    .collect(),
            )
            .with_own_size(size),
        )
    }
}
struct Outer(ChildSlot<Parent>);
impl Renderable for Outer {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Outer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.0.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.0.id());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.0.forget(id);
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(node(AxRole::Generic, "Stable outer"))
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(
            StructuralPlacement::new(
                self.0
                    .id()
                    .into_iter()
                    .map(|id| StructuralChildPlacement::new(id, NESTED))
                    .collect(),
            )
            .with_own_size(size),
        )
    }
}
fn find(
    runtime: &Runtime,
    kind: &str,
) -> (
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    let found: Vec<_> = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter(|(id, _)| {
            runtime
                .arena()
                .get(*id)
                .is_some_and(|widget| widget.type_name() == kind)
        })
        .collect();
    assert_eq!(found.len(), 1, "fixture requires one mounted {kind}");
    found[0]
}
fn render(
    runtime: &mut Runtime,
    adapter: &MockAccessKitAdapter,
    demand: AdapterDemand,
    surface: skia_safe::Surface,
) -> (skia_safe::Surface, Vec<u8>, accesskit::TreeUpdate) {
    adapter.set_demand(demand);
    adapter.clear_recorded_updates();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    runtime.tick(&[], VIEW, &mut painter);
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("real raster surface");
    let mut rgba = vec![0; 160 * 100 * 4];
    let info = skia_safe::ImageInfo::new(
        (160, 100),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut rgba, 160 * 4, (0, 0)));
    let mut updates = adapter.recorded_updates();
    assert_eq!(
        updates.len(),
        1,
        "one real adapter update for the requested frame demand"
    );
    (surface, rgba, updates.pop().unwrap())
}
fn pixel(rgba: &[u8], point: Point) -> [u8; 4] {
    let offset = ((point.y as usize) * 160 + point.x as usize) * 4;
    rgba[offset..offset + 4].try_into().unwrap()
}
fn exercise(nested: bool, publishes: bool) {
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(if !publishes {
            60143
        } else if nested {
            60142
        } else {
            60141
        })
        .unwrap(),
    ));
    let shown = runtime.scope_run(|| Signal::new(true));
    let parent = Parent {
        child: ChildSlot::deferred(Leaf),
        shown: shown.clone(),
        size: if nested { NESTED.size } else { VIEW },
        publishes,
    };
    let root: Box<dyn Widget> = if nested {
        Box::new(Outer(ChildSlot::deferred(parent)))
    } else {
        Box::new(parent)
    };
    let (root, _) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root);
    let adapter = MockAccessKitAdapter::new();
    runtime.set_adapter_handle(adapter.clone().into_adapter_handle());
    let info = skia_safe::ImageInfo::new_n32_premul((160, 100), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::WHITE);
    let (mut surface, first, activation) =
        render(&mut runtime, &adapter, AdapterDemand::FullTree, surface);
    let (parent, parent_rect) = find(&runtime, "W407MappingAxParent");
    let (child, child_rect) = find(&runtime, "W407MappingAxLeaf");
    let root_rect = runtime
        .bounds_for_test_support()
        .get(root)
        .expect("canonical root allocation");
    let expected_parent = if nested {
        openapp_geo::space::Rect::new(
            root_rect.origin.x + NESTED.origin.x,
            root_rect.origin.y + NESTED.origin.y,
            NESTED.size.width,
            NESTED.size.height,
        )
    } else {
        root_rect
    };
    assert_eq!(parent_rect, expected_parent);
    assert_eq!(
        child_rect,
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                parent_rect.origin.x + LEAF.origin.x,
                parent_rect.origin.y + LEAF.origin.y
            ),
            size: LEAF.size
        }
    );
    let child_point =
        openapp_geo::space::Point::new(child_rect.origin.x + 5.0, child_rect.origin.y + 5.0);
    let parent_point =
        openapp_geo::space::Point::new(parent_rect.origin.x + 5.0, parent_rect.origin.y + 5.0);
    assert_eq!(pixel(&first, child_point), [220, 30, 40, 255]);
    assert_eq!(pixel(&first, parent_point), [20, 50, 180, 255]);
    let hit_ids: Vec<_> = runtime
        .hit_chain(child_point)
        .into_iter()
        .map(|hit| hit.widget)
        .collect();
    assert!(hit_ids.contains(&parent) && hit_ids.contains(&child));
    let parent_ax = accesskit::NodeId(parent.raw().get());
    let child_ax = accesskit::NodeId(child.raw().get());
    let mut consumer = ConsumerHarness::seed(activation);
    assert_eq!(consumer.has_node(parent_ax), publishes);
    assert!(consumer.has_node(child_ax));
    if publishes {
        assert_eq!(consumer.child_ids_of(parent_ax), vec![child_ax]);
    }
    let mut failures = Vec::new();
    for visible in [false, true] {
        shown.set(visible);
        let (next_surface, rgba, update) =
            render(&mut runtime, &adapter, AdapterDemand::Incremental, surface);
        surface = next_surface;
        // The candidate reaches the existing consumer before any full reference
        // is built. No test-side full prime, manual dirt or removal is used.
        consumer
            .apply(update)
            .expect("visibility update must be coherent for an active consumer");
        assert_eq!(find(&runtime, "W407MappingAxParent"), (parent, parent_rect));
        assert_eq!(find(&runtime, "W407MappingAxLeaf"), (child, child_rect));
        // Mapping visibility rules every consumer off, its owner's paint
        // included.
        assert_eq!(
            pixel(&rgba, parent_point),
            if visible {
                [20, 50, 180, 255]
            } else {
                [245, 245, 247, 255]
            },
            "mapping visibility includes its owner's paint"
        );
        assert_eq!(
            pixel(&rgba, child_point),
            if visible {
                [220, 30, 40, 255]
            } else {
                [245, 245, 247, 255]
            },
            "real child ink follows the canonical clip"
        );
        let hits: Vec<_> = runtime
            .hit_chain(child_point)
            .into_iter()
            .map(|hit| hit.widget)
            .collect();
        assert_eq!(hits.contains(&parent), visible);
        assert_eq!(hits.contains(&child), visible);
        let ax_hits = runtime.ax_hits();
        let full = runtime.publish_full_ax_tree().into_accesskit();
        for (name, id, ax_id) in [("parent", parent, parent_ax), ("child", child, child_ax)] {
            let hit = ax_hits
                .iter()
                .any(|hit| hit.target == openapp_platform::AxTarget::Widget(id));
            let snapshot = full.nodes.iter().any(|(node, _)| *node == ax_id);
            let resident = consumer.has_node(ax_id);
            let expected = visible && (name != "parent" || publishes);
            if (hit, snapshot, resident) != (expected, expected, expected) {
                failures.push(format!("{name}: visible={visible}, expected AX={expected}, AX hits={hit}, full={snapshot}, live consumer={resident}"));
            }
        }
        if visible && publishes {
            assert_eq!(consumer.child_ids_of(parent_ax), vec![child_ax]);
        }
    }
    assert!(
        failures.is_empty(),
        "[Mapping visibility AX parity]\n{}",
        failures.join("\n")
    );
}
#[test]
fn mapped_root_visibility_reaches_full_hits_and_active_incremental_ax() {
    on_main(|| exercise(false, true));
}
#[test]
fn mapped_nested_visibility_reaches_full_hits_and_active_incremental_ax() {
    on_main(|| exercise(true, true));
}

#[test]
fn transparent_mapped_parent_visibility_reaches_active_incremental_ax() {
    on_main(|| exercise(true, false));
}

// A relation consumer can be outside the mapped subtree. Hiding its label must
// retire all three edges in the existing consumer, then restore them on reveal.
struct RelationControl;
impl Renderable for RelationControl {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RelationControl {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(LEAF.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button))
    }
}
struct RelationWrapper(ChildSlot<RelationControl>);
impl Renderable for RelationWrapper {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RelationWrapper {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.0.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.0.id());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.0.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(
            StructuralPlacement::new(
                self.0
                    .id()
                    .into_iter()
                    .map(|id| {
                        StructuralChildPlacement::new(
                            id,
                            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                                origin:
                                    openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO,
                                size,
                            },
                        )
                    })
                    .collect(),
            )
            .with_own_size(size),
        )
    }
}
struct RelationRoot {
    label: ChildSlot<Parent>,
    wrapper: ChildSlot<RelationWrapper>,
}
impl Renderable for RelationRoot {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RelationRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.label.realize(arena);
        self.wrapper.realize(arena);
        let label = self.label.id().unwrap();
        let wrapper = self.wrapper.id().unwrap();
        let mut children = Vec::new();
        arena.get(wrapper).unwrap().children(&mut children);
        assert_eq!(children.len(), 1);
        let control = children[0];
        arena.set_accessibility_labelled_by(wrapper, label);
        arena.set_accessibility_described_by(control, label);
        arena.set_accessibility_error_message(control, label);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.label.id());
        out.extend(self.wrapper.id());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.label.forget(id);
        self.wrapper.forget(id);
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(node(AxRole::Generic, "Relation root"))
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(
            StructuralPlacement::new(
                [self.label.id(), self.wrapper.id()]
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(|(i, id)| {
                        StructuralChildPlacement::new(
                            id,
                            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                    i as f32 * 80.0,
                                    0.0,
                                ),
                                size: Size {
                                    width: 80.0,
                                    height: 80.0,
                                },
                            },
                        )
                    })
                    .collect(),
            )
            .with_own_size(size),
        )
    }
}
fn assert_relation_edges(node: &accesskit::Node, label: accesskit::NodeId, visible: bool) {
    let edges = if visible { vec![label] } else { Vec::new() };
    assert_eq!(node.labelled_by(), edges.as_slice(), "inherited label edge");
    assert_eq!(
        node.described_by(),
        edges.as_slice(),
        "direct description edge"
    );
    assert_eq!(
        node.error_message(),
        visible.then_some(label),
        "direct error edge"
    );
}
#[test]
fn mapped_label_visibility_republishes_external_inherited_and_direct_relations() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(60144).unwrap()));
        let shown = runtime.scope_run(|| Signal::new(true));
        let label = Parent {
            child: ChildSlot::deferred(Leaf),
            shown: shown.clone(),
            size: Size {
                width: 80.0,
                height: 80.0,
            },
            publishes: true,
        };
        let root = RelationRoot {
            label: ChildSlot::deferred(label),
            wrapper: ChildSlot::deferred(RelationWrapper(ChildSlot::deferred(RelationControl))),
        };
        let (root, _) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root);
        let adapter = MockAccessKitAdapter::new();
        runtime.set_adapter_handle(adapter.clone().into_adapter_handle());
        let info = skia_safe::ImageInfo::new_n32_premul((160, 100), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
        let (mut surface, _, activation) =
            render(&mut runtime, &adapter, AdapterDemand::FullTree, surface);
        let label = accesskit::NodeId(find(&runtime, "W407MappingAxParent").0.raw().get());
        let control = activation
            .nodes
            .iter()
            .find(|(_, node)| node.labelled_by() == [label])
            .map(|(id, _)| *id)
            .expect("transparent wrapper passes its label to the external control");
        assert_relation_edges(
            &activation
                .nodes
                .iter()
                .find(|(id, _)| *id == control)
                .unwrap()
                .1,
            label,
            true,
        );
        let mut consumer = ConsumerHarness::seed(activation);
        assert_eq!(
            consumer.try_label_of(control).unwrap().as_deref(),
            Some("Mapped parent")
        );
        for visible in [false, true] {
            shown.set(visible);
            let (next, _, update) =
                render(&mut runtime, &adapter, AdapterDemand::Incremental, surface);
            surface = next;
            let candidate = update
                .nodes
                .iter()
                .find(|(id, _)| *id == control)
                .map(|(_, node)| node.clone());
            consumer
                .apply(update)
                .expect("actual incremental candidate must apply before a full reference exists");
            assert!(
                consumer.has_node(control),
                "external control remains resident"
            );
            assert_eq!(
                consumer.has_node(label),
                visible,
                "mapped label residency follows visibility"
            );
            assert_eq!(
                consumer
                    .try_label_of(control)
                    .expect("no dangling label relation"),
                visible.then(|| "Mapped parent".to_owned())
            );
            assert_relation_edges(
                &candidate
                    .expect("visibility transition must republish the external relation consumer"),
                label,
                visible,
            );
            let full = runtime.publish_full_ax_tree().into_accesskit();
            assert_relation_edges(
                &full.nodes.iter().find(|(id, _)| *id == control).unwrap().1,
                label,
                visible,
            );
        }
    });
}
