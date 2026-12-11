//! A real in-canvas menu changes the detached root's origin, not the tooltip's
//! window-space target. Compare the first actual painted bubble after each
//! target publication against explicit declarations; no direct presenter call.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_platform_services::{menu::registry, MenuDef};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{ChildSlot, PaintCtx, Renderable, Runtime, Widget, WidgetApp, WidgetArena};
use openapp_widgets::TooltipOverlay;

const VIEW: Size = Size {
    width: 400.0,
    height: 240.0,
};
const TARGET: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 20.0),
    size: Size {
        width: 80.0,
        height: 24.0,
    },
};
const LABEL: &str = "Viewport bubble";
struct MenuRestore(Option<MenuDef>);
impl Drop for MenuRestore {
    fn drop(&mut self) {
        registry::clear_menu_bar(WindowId::MAIN);
        if let Some(menu) = self.0.take() {
            registry::register_menu_bar(WindowId::MAIN, menu);
        }
    }
}
struct Target;
impl Renderable for Target {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Target {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(TARGET.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W407InsetTarget"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.tooltip(openapp_widget::MaybeSignal::value(LABEL.to_owned()));
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(TARGET.size.width))
            .with_height(openapp_widget::Dimension::Px(TARGET.size.height))
    }
}
struct Scene(ChildSlot<Target>);
impl Renderable for Scene {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Scene {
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
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(
            openapp_widget::StructuralPlacement::new(
                self.0
                    .id()
                    .into_iter()
                    .map(|id| openapp_widget::StructuralChildPlacement::new(id, TARGET))
                    .collect(),
            )
            .with_own_size(size),
        )
    }
}
fn rect_of(
    runtime: &Runtime,
    name: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let matches: Vec<_> = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter(|(id, _)| {
            runtime
                .arena()
                .get(*id)
                .is_some_and(|widget| widget.type_name() == name)
        })
        .collect();
    assert_eq!(matches.len(), 1, "one real {name} widget required");
    matches[0].1
}

#[test]
fn tooltip_window_target_is_translated_once_with_a_real_canvas_menu_inset() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let _restore = MenuRestore(registry::get_menu_bar(WindowId::MAIN));
        registry::clear_menu_bar(WindowId::MAIN);
        let app = {
            let detached_app =
                WidgetApp::new_once(|| WidgetApp::root(Scene(ChildSlot::deferred(Target))));
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                || {
                    let mut tooltip = TooltipOverlay::new();
                    tooltip.set_delay(std::time::Duration::ZERO);
                    tooltip
                },
            )
        };
        let theme = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .scope_run(|| Signal::new(Theme::light()));
        let mut app = app.theme(theme);
        // The strip is the band type × the density at the window root cascade.
        let strip =
            openapp_widget::menu_bar_strip_height(&openapp_style::ComputedStyle::root_default());
        for inset in [0.0_f32, strip, 0.0] {
            if inset == 0.0 {
                registry::clear_menu_bar(WindowId::MAIN);
            } else {
                registry::register_menu_bar(WindowId::MAIN, MenuDef::new("App", Vec::new()));
            }
            let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
            runtime.layout(VIEW); // Prepare the owner before hover; no presentation paint.
            let viewport = runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| Some(*id) == runtime.root())
                .unwrap()
                .1;
            assert_eq!(
                viewport.origin.y.to_bits(),
                inset.to_bits(),
                "real menu registry must move the root"
            );
            assert_eq!(
                viewport.size.height.to_bits(),
                (VIEW.height - inset).to_bits()
            );
            let target = rect_of(runtime, "W407InsetTarget");
            assert_eq!(
                target,
                openapp_geo::space::Rect::new(20.0, 20.0 + inset, 80.0, 24.0)
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(
                        target.origin.x + 5.0,
                        target.origin.y + 5.0,
                    ),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = runtime.flush_signals();
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.tick(&[], VIEW, &mut painter); // First actual painted frame after this target publication.
            assert!(painter.paragraph_records.iter().any(|record|
                record.glyph_count == LABEL.chars().count() as u32 && record.intrinsic_size.width > 0.0),
                "the real tooltip must paint; the blank target and 3-letter menu cannot satisfy this");
            assert!(
                runtime
                    .ax_hits()
                    .iter()
                    .any(|hit| hit.node.name.as_deref() == Some(LABEL)),
                "the ordinary bubble must also publish AX on this frame"
            );
            let bubble = visible_inline_bubble(runtime);
            assert_eq!(
                rect_of(runtime, "TooltipOverlay"),
                viewport,
                "detached presenter receives the real viewport"
            );
            assert!(bubble.size.width > 0.0 && bubble.size.height > 0.0);
            let expected_y = target.origin.y + target.size.height + Theme::light().spacing.sm;
            assert_eq!(bubble.origin.y.to_bits(), expected_y.to_bits(),
                "window-space target + stock gap: inset must be added exactly once, inset={inset}, viewport={viewport:?}, target={target:?}, bubble={bubble:?}");
            assert_eq!(bubble.origin.x.to_bits(), target.origin.x.to_bits());
        }
    });
}

// Current-API coordinate counterexample: the hover source exists before the
// ordinary presenter mounts, independently of the hidden-size refresh finding.
const INLINE_BOX: Size = Size {
    width: 240.0,
    height: 140.0,
};
struct InlineScene {
    target: ChildSlot<Target>,
    presenter: ChildSlot<Box<dyn Widget>>,
    origin: Signal<openapp_geo::space::Point<openapp_geo::space::Local>>,
}
impl Renderable for InlineScene {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InlineScene {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.target.realize(arena);
        self.presenter.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.target.id());
        out.extend(self.presenter.id());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.target.forget(id);
        self.presenter.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(
            self.target.id().into_iter().chain(self.presenter.id()),
        ))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let origin = self.origin.get();
        let mut children = Vec::new();
        if let Some(id) = self.target.id() {
            children.push(openapp_widget::StructuralChildPlacement::new(id, TARGET));
        }
        if let Some(id) = self.presenter.id() {
            children.push(openapp_widget::StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin,
                    size: INLINE_BOX,
                },
            ));
        }
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(size))
    }
}
fn visible_inline_bubble(runtime: &Runtime) -> Rect {
    let hits: Vec<_> = runtime
        .ax_hits()
        .into_iter()
        .filter(|hit| hit.node.name.as_deref() == Some(LABEL))
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "one real visible TooltipBubble must publish window-space geometry"
    );
    assert!(
        hits[0].widget_id().is_some(),
        "not a synthetic accessibility item"
    );
    hits[0]
        .bounds
        .expect("visible bubble has mapped window bounds")
}

#[test]
fn inline_tooltip_clamps_to_its_current_box_on_first_mount_and_first_move() {
    on_main(|| {
        use openapp_widget::Sizable;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _restore = MenuRestore(registry::get_menu_bar(WindowId::MAIN));
        registry::clear_menu_bar(WindowId::MAIN);
        let shown = Signal::new(false);
        let position = Signal::new(openapp_geo::space::Point::new(100.0, 60.0));
        let visible = shown.clone();
        let origin = position.clone();
        let mut app = WidgetApp::new_once(move || {
            WidgetApp::root(InlineScene {
                target: ChildSlot::deferred(Target),
                origin,
                presenter: ChildSlot::deferred(Box::new(openapp_widget::show(
                    move || visible.get(),
                    || {
                        let mut tooltip = TooltipOverlay::new();
                        tooltip.set_delay(std::time::Duration::ZERO);
                        tooltip.width(INLINE_BOX.width).height(INLINE_BOX.height)
                    },
                )) as Box<dyn Widget>),
            })
        })
        .theme(Signal::new(Theme::light()));
        let window = app.primary_window();
        app.set_layout_direction(window, openapp_geo::LayoutDirection::Ltr);
        let runtime = app.runtime_mut(window).expect("receiving runtime");
        runtime.layout(VIEW); // Only establish the real target before publication.
        assert_eq!(
            rect_of(runtime, "W407InsetTarget"),
            openapp_geo::space::Rect::new(20.0, 20.0, 80.0, 24.0)
        );
        assert!(
            !runtime
                .bounds_snapshot_for_test()
                .iter()
                .any(|(id, _)| runtime
                    .arena()
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "TooltipOverlay")),
            "presenter must not exist before the physical hover"
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(TARGET.origin.x + 5.0, TARGET.origin.y + 5.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        shown.set(true); // Real dynamic mount binds the already-published source.
        let mut failures = Vec::new();
        for (stage, origin, expected_origin) in [
            (
                "first mount",
                openapp_geo::space::Point::new(100.0, 60.0),
                openapp_geo::space::Point::new(100.0, 60.0),
            ),
            (
                "first move",
                openapp_geo::space::Point::new(120.0, 80.0),
                openapp_geo::space::Point::new(120.0, 80.0),
            ),
        ] {
            position.set(origin);
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.tick(&[], VIEW, &mut painter); // EXACT first frame after each change.
            let own = rect_of(runtime, "TooltipOverlay");
            assert_eq!(
                own,
                openapp_geo::space::Rect {
                    origin: expected_origin,
                    size: INLINE_BOX
                },
                "literal ordinary presenter box, {stage}"
            );
            let bubble = visible_inline_bubble(runtime);
            assert!(
                bubble.size.width > 0.0 && bubble.size.height > 0.0,
                "isolate position from the separate hidden-size defect: {bubble:?}"
            );
            assert!(
                bubble.size.width < own.size.width && bubble.size.height < own.size.height,
                "real slack in both axes must expose a wrong origin, not mask it by a zero clamp"
            );
            assert!(
                painter
                    .paragraph_records
                    .iter()
                    .any(|record| record.glyph_count == LABEL.chars().count() as u32
                        && record.intrinsic_size.width > 0.0),
                "first frame paints real tooltip text"
            );
            // The declared target lies strictly above and left of this box,
            // including its stock anchor gap. Correct clamping is exactly its
            // declared top-left; no candidate-derived position math is copied.
            assert!(TARGET.origin.x < own.origin.x);
            assert!(
                TARGET.origin.y + TARGET.size.height + Theme::light().spacing.sm < own.origin.y
            );
            // This inline fixture has no ancestor mapping; keep exact native
            // versus local-origin equality without retagging either point.
            if (bubble.origin.x, bubble.origin.y) != (origin.x, origin.y) {
                failures.push(format!(
                    "{stage}: bubble {bubble:?} must clamp to own origin {origin:?}"
                ));
            }
            let mut next = openapp_paint::test_support::mock::MockPainter::new();
            runtime.tick(&[], VIEW, &mut next);
            assert_eq!(
                visible_inline_bubble(runtime),
                bubble,
                "the immediate next frame may not repair placement"
            );
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

// Real ordinary mapping ancestors. These declare only transforms/scrolls;
// Runtime publishes them and performs the physical hover, paint and AX walks.
struct MappedParent {
    child: ChildSlot<Box<dyn Widget>>,
    transform: Signal<openapp_geo::Affine>,
    scroll: openapp_widget::ScrollController,
}
impl Renderable for MappedParent {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MappedParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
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
    fn mapping(&self) -> openapp_widget::Mapping {
        // The presenter branch is noninteractive, including its empty Dynamic
        // before reveal. It must not occlude the real physical hover producer.
        openapp_widget::Mapping::new()
            .hit_self(false)
            .skip_hits(true)
            .transform(self.transform.clone())
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // Use an actual declared viewport; the allocation and visible-clip
        // oracles below are separate.
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.scroll,
                openapp_widget::ScrollAxes::Both,
                openapp_widget::EdgePolicy::Chain,
            )
            .children()
            .extent(|_: &Self, _, bounds| Size {
                width: bounds.size.width + 100.0,
                height: bounds.size.height + 100.0,
            }),
        );
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.child.id()))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(
            openapp_widget::StructuralPlacement::new(
                self.child
                    .id()
                    .into_iter()
                    .map(|id| {
                        openapp_widget::StructuralChildPlacement::new(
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
struct MappedControls {
    declared_origin: openapp_geo::space::Point<openapp_geo::space::Local>,
    shown: Signal<bool>,
    transform: Signal<openapp_geo::Affine>,
    outer_scroll: openapp_widget::ScrollController,
    inner_scroll: openapp_widget::ScrollController,
}
fn mapped_inline_fixture(
    origin: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> (WidgetApp, MappedControls) {
    use openapp_widget::Sizable;
    let controls = MappedControls {
        declared_origin: origin,
        shown: Signal::new(false),
        transform: Signal::new(openapp_geo::Affine::IDENTITY),
        outer_scroll: openapp_widget::ScrollController::new(),
        inner_scroll: openapp_widget::ScrollController::new(),
    };
    let shown = controls.shown.clone();
    let transform = controls.transform.clone();
    let outer_scroll = controls.outer_scroll.clone();
    let inner_scroll = controls.inner_scroll.clone();
    let mut app = WidgetApp::new_once(move || {
        WidgetApp::root(InlineScene {
            target: ChildSlot::deferred(Target),
            origin: Signal::new(origin),
            presenter: ChildSlot::deferred(Box::new(MappedParent {
                transform,
                scroll: outer_scroll,
                child: ChildSlot::deferred(Box::new(MappedParent {
                    transform: Signal::new(openapp_geo::Affine::IDENTITY),
                    scroll: inner_scroll,
                    child: ChildSlot::deferred(Box::new(openapp_widget::show(
                        move || shown.get(),
                        || {
                            let mut tooltip = TooltipOverlay::new();
                            tooltip.set_delay(std::time::Duration::ZERO);
                            tooltip.width(INLINE_BOX.width).height(INLINE_BOX.height)
                        },
                    )) as Box<dyn Widget>),
                }) as Box<dyn Widget>),
            }) as Box<dyn Widget>),
        })
    })
    .theme(Signal::new(Theme::light()));
    let window = app.primary_window();
    app.set_layout_direction(window, openapp_geo::LayoutDirection::Ltr);
    let runtime = app.runtime_mut(window).unwrap();
    runtime.layout(VIEW);
    assert_eq!(
        rect_of(runtime, "W407InsetTarget"),
        openapp_geo::space::Rect::new(20.0, 20.0, 80.0, 24.0)
    );
    runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(TARGET.origin.x + 5.0, TARGET.origin.y + 5.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    controls.shown.set(true);
    (app, controls)
}
fn natural_bubble_size() -> Size {
    use openapp_paint::Paragraph;
    let theme = Theme::light();
    let text = openapp_text::LaidOutParagraph::from_simple_string(
        LABEL,
        theme.type_scale.small,
        openapp_style::defaults::tooltip_ink(&theme),
        openapp_geo::LayoutDirection::Ltr,
    )
    .intrinsic_size();
    let p = openapp_style::defaults::tooltip_padding(&theme.spacing);
    Size {
        width: text.width + (p.left + p.right),
        height: text.height + (p.top + p.bottom),
    }
}
fn declared_viewport_clip(
    controls: &MappedControls,
    direction: openapp_geo::LayoutDirection,
) -> Rect {
    // Independent fixture geometry: both viewport boxes have INLINE_BOX size;
    // only the outer viewport scroll translates the inner viewport's own clip.
    // These tests declare positive axis scales or identity, never rotation.
    let transform = controls.transform.peek();
    let matrix = transform.as_array();
    assert_eq!((matrix[1], matrix[2]), (0.0, 0.0));
    let origin = controls.declared_origin;
    let projected_box = |offset: openapp_geo::space::Point<openapp_geo::space::Content>| {
        let near = transform.transform_point(Point::new(-offset.x, -offset.y));
        let far = transform.transform_point(Point::new(
            INLINE_BOX.width - offset.x,
            INLINE_BOX.height - offset.y,
        ));
        Rect::new(
            origin.x + near.x,
            origin.y + near.y,
            far.x - near.x,
            far.y - near.y,
        )
    };
    // The declared content is exactly100px wider than each viewport. This
    // independent oracle converts logical scroll to physical displacement;
    // it does not call the production mapping/direction helpers.
    let logical = controls.outer_scroll.offset_signal().peek();
    let physical = openapp_geo::space::Point::new(
        if direction == openapp_geo::LayoutDirection::Rtl {
            100.0 - logical.x
        } else {
            logical.x
        },
        logical.y,
    );
    projected_box(openapp_geo::space::Point::ZERO)
        .intersection(projected_box(physical))
        .expect("the declared clips overlap")
        .intersection(Rect::new(0.0, 0.0, VIEW.width, VIEW.height))
        .expect("the declared clips reach the window")
}
fn draw_first_mapped_frame(app: &mut WidgetApp, controls: &MappedControls) -> Rect {
    let window = app.primary_window();
    let runtime = app.runtime_mut(window).unwrap();
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    runtime.tick(&[], VIEW, &mut painter);
    let visible = visible_inline_bubble(runtime);
    let hits = runtime.ax_hits();
    let bubble = hits
        .iter()
        .find(|hit| hit.node.name.as_deref() == Some(LABEL))
        .unwrap()
        .widget_id()
        .expect("real mounted bubble");
    let allocation = runtime
        .native_allocation_for_test(bubble)
        .expect("live bubble allocation");
    // Real viewport declarations clip visibility; keep the exact placement
    // oracle on allocation and independently assert the explicit visible
    // intersection.
    let expected_visible = allocation
        .intersection(declared_viewport_clip(controls, runtime.direction()))
        .expect("the declared bubble has nonempty visible content");
    assert!(expected_visible.size.width > 0.0 && expected_visible.size.height > 0.0);
    // AX publishes the complete mapped allocation (ax_window_rect); paint
    // visibility is independently clipped through the actual recipient Frame.
    assert_eq!(visible, allocation, "AX is the actual mapped allocation");
    assert_eq!(
        runtime.native_bounds_for_test(bubble),
        Some(expected_visible),
        "native visible geometry is the declared clipped portion of the actual allocation"
    );
    assert!(
        painter
            .paragraph_records
            .iter()
            .any(|record| record.glyph_count == LABEL.chars().count() as u32
                && record.intrinsic_size.width > 0.0),
        "the same first frame must emit the real bubble paragraph"
    );
    allocation
}
fn first_mapped_frame(app: &mut WidgetApp, controls: &MappedControls, expected: Rect) {
    assert_eq!(
        draw_first_mapped_frame(app, controls),
        expected,
        "first frame must use declared current ancestor mappings, not prior mapping publication"
    );
}
fn first_affine_frame(app: &mut WidgetApp, controls: &MappedControls, expected: Rect) {
    let actual = draw_first_mapped_frame(app, controls);
    // The declared rational transform is independent of Frame. f32 inverse
    // 1/1.5 then forward1.5 can round 44/1.5+4 to50.000004, and the AABB
    // subtracts fractional paragraph corners. Only affine arms admit this
    // numerical roundoff; the scroll/offset/direction arms remain exact.
    for (name, got, want) in [
        ("x", actual.origin.x, expected.origin.x),
        ("y", actual.origin.y, expected.origin.y),
        ("width", actual.size.width, expected.size.width),
        ("height", actual.size.height, expected.size.height),
    ] {
        assert!((got - want).abs() <= 0.0001,
            "current affine {name}: {got} differs from declared reference {want}; actual={actual:?}");
    }
}
#[test]
fn inline_tooltip_uses_both_current_scroll_offsets_on_the_first_frame() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _restore = MenuRestore(registry::get_menu_bar(WindowId::MAIN));
        registry::clear_menu_bar(WindowId::MAIN);
        let (mut app, controls) =
            mapped_inline_fixture(openapp_geo::space::Point::new(100.0, 60.0));
        controls
            .outer_scroll
            .scroll_to(openapp_geo::space::Point::new(10.0, 5.0));
        controls
            .inner_scroll
            .scroll_to(openapp_geo::space::Point::new(7.0, 3.0));
        let size = natural_bubble_size();
        // Both declared scroll translations put the presenter at (83,52).
        // The external target lies above/left, so the local clamp is zero.
        first_mapped_frame(
            &mut app,
            &controls,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(83.0, 52.0),
                size,
            },
        );
        controls
            .outer_scroll
            .scroll_to(openapp_geo::space::Point::new(20.0, 10.0));
        controls
            .inner_scroll
            .scroll_to(openapp_geo::space::Point::new(10.0, 5.0));
        // Its origin is now (70,45); target bottom44 + stock gap4 lands at48.
        first_mapped_frame(
            &mut app,
            &controls,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(70.0, 48.0),
                size,
            },
        );
    });
}
#[test]
fn inline_tooltip_inverts_current_affine_and_hides_on_singular_or_missing_target() {
    on_main(|| {
        use openapp_geo::Affine;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _restore = MenuRestore(registry::get_menu_bar(WindowId::MAIN));
        registry::clear_menu_bar(WindowId::MAIN);
        let (mut app, controls) = mapped_inline_fixture(openapp_geo::space::Point::ZERO);
        let natural = natural_bubble_size();
        controls.transform.set(Affine::scale(2.0, 1.5));
        // The target bottom is window44. A local4px gap adds6px at scaleY1.5;
        // scaleX2 converts window20 to local10 and back20. The axes differ.
        first_affine_frame(
            &mut app,
            &controls,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(20.0, 50.0),
                size: Size {
                    width: natural.width * 2.0,
                    height: natural.height * 1.5,
                },
            },
        );
        controls.transform.set(Affine::scale(1.5, 2.0));
        first_affine_frame(
            &mut app,
            &controls,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(20.0, 52.0),
                size: Size {
                    width: natural.width * 1.5,
                    height: natural.height * 2.0,
                },
            },
        );
        controls.transform.set(Affine::scale(0.0, 1.0));
        let window = app.primary_window();
        {
            let runtime = app.runtime_mut(window).unwrap();
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.tick(&[], VIEW, &mut painter);
            assert!(
                !runtime
                    .ax_hits()
                    .iter()
                    .any(|hit| hit.node.name.as_deref() == Some(LABEL)),
                "a singular parent has no inverse frame and must publish no bubble"
            );
            assert!(
                !painter
                    .paragraph_records
                    .iter()
                    .any(|record| record.glyph_count == LABEL.chars().count() as u32),
                "identity is not a rendering fallback for singular coordinates"
            );
        }
        controls.transform.set(Affine::IDENTITY);
        first_mapped_frame(
            &mut app,
            &controls,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(20.0, 48.0),
                size: natural,
            },
        );
        let runtime = app.runtime_mut(window).unwrap();
        runtime.dispatch_event(&UiEvent::MouseLeave);
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        runtime.tick(&[], VIEW, &mut painter);
        assert!(
            !runtime
                .ax_hits()
                .iter()
                .any(|hit| hit.node.name.as_deref() == Some(LABEL)),
            "removing the physical target retires the projection immediately"
        );
        assert!(!painter
            .paragraph_records
            .iter()
            .any(|record| record.glyph_count == LABEL.chars().count() as u32));
        controls.shown.set(false);
        runtime.tick(
            &[],
            VIEW,
            &mut openapp_paint::test_support::mock::MockPainter::new(),
        );
        runtime.tick(
            &[],
            VIEW,
            &mut openapp_paint::test_support::mock::MockPainter::new(),
        );
        assert!(
            !runtime
                .bounds_snapshot_for_test()
                .iter()
                .any(|(id, _)| runtime
                    .arena()
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "TooltipOverlay")),
            "ordinary unmount removes the real presenter after normal deferred drain"
        );
    });
}
#[test]
fn inline_tooltip_alignment_uses_its_receiving_windows_current_direction() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _restore = MenuRestore(registry::get_menu_bar(WindowId::MAIN));
        registry::clear_menu_bar(WindowId::MAIN);
        let (mut app, controls) = mapped_inline_fixture(openapp_geo::space::Point::ZERO);
        let window = app.primary_window();
        let size = natural_bubble_size();
        let rtl_x = (100.0 - size.width).max(0.0);
        assert_ne!(
            rtl_x, 20.0,
            "the reference text must distinguish the two leading edges"
        );
        for (direction, x) in [
            (openapp_geo::LayoutDirection::Ltr, 20.0),
            (openapp_geo::LayoutDirection::Rtl, rtl_x),
            (openapp_geo::LayoutDirection::Ltr, 20.0),
        ] {
            app.set_layout_direction(window, direction);
            // Isolate Tooltip alignment from the declared viewports' separate
            // RTL logical-scroll convention: physical displacement stays zero.
            let logical_x = if direction == openapp_geo::LayoutDirection::Rtl {
                100.0
            } else {
                0.0
            };
            controls
                .outer_scroll
                .scroll_to(openapp_geo::space::Point::new(logical_x, 0.0));
            controls
                .inner_scroll
                .scroll_to(openapp_geo::space::Point::new(logical_x, 0.0));
            first_mapped_frame(
                &mut app,
                &controls,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(x, 48.0),
                    size,
                },
            );
            let runtime = app.runtime(window).unwrap();
            let arena = runtime.arena();
            let parents: Vec<_> = runtime
                .descendants(runtime.root().unwrap())
                .into_iter()
                .filter(|id| {
                    arena
                        .get(*id)
                        .is_some_and(|widget| (widget as &dyn std::any::Any).is::<MappedParent>())
                })
                .collect();
            assert_eq!(
                parents.len(),
                2,
                "both actual declared viewport owners are mounted"
            );
            for parent in parents {
                assert_eq!(
                    runtime.native_allocation_for_test(parent),
                    Some(Rect::new(0.0, 0.0, INLINE_BOX.width, INLINE_BOX.height)),
                    "physical ancestor allocation stays constant across receiving directions"
                );
            }
        }
    });
}
