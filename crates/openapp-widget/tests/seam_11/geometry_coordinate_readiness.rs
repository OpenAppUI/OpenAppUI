//! #3 readiness: independent coordinate oracles through real Runtime dispatch.
//! The two ignored tests are future-contract acceptance tests, run explicitly
//! during readiness. Existing dispatch already supports full affine mapping;
//! cursor queries currently reconstruct only additive coordinates.

use openapp_geo::{Affine, Point, Size, WidgetId};
use openapp_platform::{CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{
    EventCtx, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};
use std::{cell::RefCell, num::NonZeroU64, rc::Rc};

#[derive(Default)]
struct Observed {
    delivered: Option<openapp_geo::space::Point<openapp_geo::space::Committed>>,
    roundtrip: Option<Point>,
    cursor: Option<openapp_geo::space::Point<openapp_geo::space::Local>>,
}

struct Leaf(Rc<RefCell<Observed>>);
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        panic!("coordinate witnesses must not require painting")
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.,
            height: 60.,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseMove { pos, .. } = event {
            let mut seen = self.0.borrow_mut();
            seen.delivered = Some(*pos);
            seen.roundtrip = Some(ctx.to_window(*pos));
        }
        EventResult::Ignored
    }
    fn cursor_icon(
        &self,
        local: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        self.0.borrow_mut().cursor = Some(local);
        Some(CursorIcon::Crosshair)
    }
}

struct Placer {
    child: Option<Box<dyn Widget>>,
    id: Option<WidgetId>,
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    transform: Affine,
    scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
}
impl Renderable for Placer {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        panic!("coordinate witnesses must not require painting")
    }
}
impl Widget for Placer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_transform = self.transform;
            openapp_widget::MappingValue::computed(move |_bounds| input_transform)
        })
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(offset) = self.scroll {
            declare_scroll::<Self>(mount, offset);
        }
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.id);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.child.take() {
            self.id = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.id
                .into_iter()
                .map(|id| StructuralChildPlacement::new(id, self.rect))
                .collect(),
        ))
    }
}

fn close<S>(
    actual: openapp_geo::space::Point<S>,
    expected: openapp_geo::space::Point<S>,
    label: &str,
) {
    assert!(
        (actual.x - expected.x).abs() < 0.001 && (actual.y - expected.y).abs() < 0.001,
        "{label}: actual {actual:?}, expected {expected:?}"
    );
}

fn witness(transform: Affine, window_point: Point, assert_cursor: bool) {
    let scope = SignalScope::new();
    scope.run(|| {
        let observed = Rc::new(RefCell::new(Observed::default()));
        let inner = Placer {
            child: Some(Box::new(Leaf(observed.clone()))),
            id: None,
            rect: openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(20., 25.),
                size: Size {
                    width: 80.,
                    height: 60.,
                },
            },
            transform,
            scroll: Some(openapp_geo::space::Point::new(7., 11.)),
        };
        let root = Placer {
            child: Some(Box::new(inner)),
            id: None,
            rect: openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(40., 30.),
                size: Size {
                    width: 200.,
                    height: 160.,
                },
            },
            transform: Affine::IDENTITY,
            scroll: None,
        };
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(30303).unwrap()));
        let id = runtime.arena_mut().insert_dyn(Box::new(root)).0;
        runtime.set_root(id);
        runtime.layout(Size {
            width: 500.,
            height: 400.,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: window_point,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime.last_resolved_cursor(),
            CursorIcon::Crosshair,
            "leaf must be the hit target"
        );
        let seen = observed.borrow();
        // Committed leaf origin = (40,30)+(20,25) = (60,55).
        // The existing event API is committed-bounds space, not local space.
        let delivered = seen.delivered.expect("leaf receives event");
        close(
            delivered,
            openapp_geo::space::Point::new(65., 63.),
            "event committed-bounds position",
        );
        close(
            seen.roundtrip.unwrap(),
            window_point,
            "event to_window round trip",
        );
        if assert_cursor {
            let local = openapp_geo::space::Point::new(delivered.x - 60., delivered.y - 55.);
            close(
                local,
                openapp_geo::space::Point::new(5., 8.),
                "normalized event local position",
            );
            close(
                seen.cursor.expect("leaf queried for cursor"),
                local,
                "cursor/event mapping agreement",
            );
        }
    });
}

#[test]
fn identity_scroll_cursor_and_event_mapping_agree_without_paint() {
    // (65,63) minus scroll(7,11) = (58,52).
    witness(
        Affine::IDENTITY,
        openapp_geo::space::Point::new(58., 52.),
        true,
    );
}

#[test]
fn scaled_event_mapping_control_without_paint() {
    // About (40,30): (58,52) -> (40+2*18,30+3*22) = (76,96).
    witness(
        Affine::scale(2., 3.),
        openapp_geo::space::Point::new(76., 96.),
        false,
    );
}

#[test]
fn rotated_event_mapping_control_without_paint() {
    // Rotate relative (18,22) by 90 degrees, then translate (100,0):
    // (40,30) + (78,18) = (118,48). Explicit oracle avoids inverse helper reuse.
    witness(
        Affine::translate(100., 0.).compose(Affine::rotate(std::f32::consts::FRAC_PI_2)),
        openapp_geo::space::Point::new(118., 48.),
        false,
    );
}

#[test]
fn scaled_cursor_and_event_mapping_agree_without_paint() {
    witness(
        Affine::scale(2., 3.),
        openapp_geo::space::Point::new(76., 96.),
        true,
    );
}

#[test]
fn rotated_cursor_and_event_mapping_agree_without_paint() {
    witness(
        Affine::translate(100., 0.).compose(Affine::rotate(std::f32::consts::FRAC_PI_2)),
        openapp_geo::space::Point::new(118., 48.),
        true,
    );
}

#[test]
#[should_panic(expected = "event committed-bounds position")]
fn coordinate_oracle_rejects_an_incorrect_pointer_fixture() {
    // Test-side fault injection: x=78 hits the same leaf but is not local x=5.
    // The event-position oracle must detect that difference before cursor checks.
    witness(
        Affine::scale(2., 3.),
        openapp_geo::space::Point::new(78., 96.),
        false,
    );
}

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
