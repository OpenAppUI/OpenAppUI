//! PopupWhen defaults a directional popup to its real mounted parent.
//! The custom trigger sits below a tall filler. Exact below-trigger geometry
//! distinguishes the canonical parent anchor from viewport fallback; AtPoint
//! keeps its independent point.

#![forbid(unsafe_code)]

use openapp_signals::Signal;
use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Popup, PopupAnchor, Renderable, Runtime, Sizable, Widget,
};
use openapp_widgets::{column, container, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 400.0,
};
/// A tall filler above the mounter so its committed rect is genuinely
/// non-origin — the discriminator between "anchored to the mounter" and the
/// viewport-origin fallback.
const FILLER_H: f32 = 100.0;
const MOUNTER_H: f32 = 30.0;
/// The popup content panel size (well inside the viewport at every anchor).
const PANEL: Size = Size {
    width: 120.0,
    height: 80.0,
};
/// The explicit point for the `AtPoint` arm — distinct from both the origin
/// AND the mounter bottom, so a pass proves the point was preserved.
const AT_POINT: Point = openapp_geo::space::Point::new(140.0, 250.0);

// ── Popup content: a fixed-size solid leaf so the overlay pass has a real rect
//    to resolve + commit. ──────────────────────────────────────────────────
struct PanelLeaf;
impl Renderable for PanelLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0x30, 0x60, 0xF0, 0xFF)));
    }
}
impl Widget for PanelLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(PANEL))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PanelLeaf"
    }
}

// ── The mounter: a leaf that, on the first primary MouseDown, mounts a popup
//    with the configured anchor and NO `anchor_target`. ────────────────────
struct PopupMounter {
    anchor: PopupAnchor,
    open: Signal<bool>,
    host: Option<openapp_geo::WidgetId>,
}
impl PopupMounter {
    fn new(anchor: PopupAnchor) -> Self {
        Self {
            anchor,
            open: Signal::new(false),
            host: None,
        }
    }
}
impl Renderable for PopupMounter {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0x80, 0x40, 0x20, 0xFF)));
    }
}
impl Widget for PopupMounter {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        out.extend(self.host);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if self.host.is_some() {
            return;
        }
        let anchor = self.anchor;
        let host = openapp_widget::PopupWhen::from_popup(self.open.clone(), move || {
            Popup::new(PanelLeaf).anchor(anchor)
        });
        self.host = Some(arena.insert_dyn(Box::new(host)).0);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        if self.host == Some(id) {
            self.host = None;
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(VIEWPORT.width),
                height: input.height.unwrap_or(MOUNTER_H),
            })
        }))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(
            self.host
                .into_iter()
                .map(|id| {
                    openapp_widget::StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::new(0.0, 0.0, own.width, 0.0),
                    )
                })
                .collect(),
        ))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            button: MouseButton::Left,
            ..
        } = event
        {
            self.open.set_if_changed(true);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "PopupMounter"
    }
}

/// A fixed-size solid filler (the `behav_picker_popup_anchor_target` idiom).
fn filler() -> openapp_widgets::Container {
    container()
        .width(Dimension::Px(VIEWPORT.width))
        .height(Dimension::Px(FILLER_H))
        .background(Paint::Solid(Color::rgba(0x20, 0x80, 0x30, 0xFF)))
}

fn frame(rt: &mut Runtime) {
    rt.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// Mount `column[ filler, PopupMounter(anchor) ]` (built inside the runtime's
/// ambient build scope per phase7.3), warm one frame, and return the runtime +
/// the mounter's committed rect.
fn mount_scene(seed: u64, anchor: PopupAnchor) -> (Runtime, Rect) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = rt.scope_run(|| {
        column()
            .gap(0.0)
            .child(filler())
            .child(PopupMounter::new(anchor))
    });
    let (root_id, _h) = rt.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);
    frame(&mut rt);

    // The mounter is the unique MOUNTER_H-tall rect at y == FILLER_H.
    let mounter = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .map(|(_, r)| r)
        .find(|r| (r.size.height - MOUNTER_H).abs() < 0.5 && (r.origin.y - FILLER_H).abs() < 0.5)
        .expect("fixture: the mounter's committed rect (30 tall at y == 100) after warmup");
    (rt, mounter)
}

fn open_and_resolve(rt: &mut Runtime, mounter: Rect) -> Rect {
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = openapp_geo::space::Point::new(
            mounter.origin.x + 20.0,
            mounter.origin.y + MOUNTER_H / 2.0,
        );
        let rt: &mut Runtime = __w606_input_0;
        let p: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    frame(rt); // Serve the real signal-owner mount frame before observing the stack.
    assert_eq!(
        rt.popup_stack_depth(),
        1,
        "fixture: the MouseDown must mount exactly one popup (depth 0 → 1)"
    );
    let popup_id = rt
        .popup_stack_topmost_id()
        .expect("topmost popup id at depth 1")
        .widget_id();
    frame(rt); // overlay pass resolves the anchor + commits the popup rect
    rt.bounds_for_test_support()
        .get(popup_id)
        .expect("the overlay pass must commit the popup's resolved rect")
}

// ─────────────────────────────────────────────────────────────────────────
// (1) A directional (`Below`) popup with no target auto-anchors to the mounter.
//     RED without the auto-anchor (resolved y collapses to the viewport origin).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn directional_popup_auto_anchors_to_mounter() {
    on_main(|| {
        let (mut rt, mounter) = mount_scene(0xA0_C0_01, PopupAnchor::below());
        let mounter_bottom = mounter.origin.y + mounter.size.height;

        // Non-vacuity: the mounter genuinely sits below the filler, so the
        // auto-anchor target (~130) and the origin fallback (0) are far apart.
        assert!(
            mounter.origin.y > 1.0 && mounter_bottom > 1.0,
            "fixture non-vacuity: mounter must sit below the filler; got {mounter:?}",
        );

        let resolved = open_and_resolve(&mut rt, mounter);
        assert!(
            (resolved.origin.y - mounter_bottom).abs() < 1.0,
            "PopupWhen must DEFAULT a directional popup's anchor_target to the \
             mounting widget: the `Below` popup must resolve at the mounter's \
             committed BOTTOM (y ≈ {mounter_bottom}); got {}. Without the \
             mounted host → parent auto-anchor the overlay pass falls back \
             to a zero rect at the viewport ORIGIN (y == 0).",
            resolved.origin.y,
        );
        assert!(
            (resolved.origin.x - mounter.origin.x).abs() < 1.0,
            "a `Below` anchor keeps x == mounter.x ({}); got {}",
            mounter.origin.x,
            resolved.origin.x,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) An `AtPoint` popup is NOT overridden — it carries its own coordinates
//     (context menu / CommandPalette / FindBar). Regression guard.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn at_point_popup_is_not_overridden() {
    on_main(|| {
        let (mut rt, mounter) = mount_scene(0xA0_C0_02, PopupAnchor::AtPoint(AT_POINT));
        let mounter_bottom = mounter.origin.y + mounter.size.height;

        let resolved = open_and_resolve(&mut rt, mounter);
        assert!(
            (resolved.origin.x - AT_POINT.x).abs() < 1.0
                && (resolved.origin.y - AT_POINT.y).abs() < 1.0,
            "an AtPoint popup must resolve at its OWN point {AT_POINT:?}; got {:?}. \
             The mount-path auto-anchor must skip AtPoint (it carries its own \
             coordinates — a context menu / palette must not jump to the trigger).",
            resolved.origin,
        );
        // Explicitly distinct from the mounter bottom — proves it was not
        // silently converted into a directional-to-mounter anchor.
        assert!(
            (resolved.origin.y - mounter_bottom).abs() > 1.0,
            "AtPoint must NOT have been auto-anchored to the mounter bottom \
             ({mounter_bottom}); got y = {}",
            resolved.origin.y,
        );
    });
}
