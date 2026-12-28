//! **w3-38 — a composite popup lays its children out inside the popup box.**
//!
//! The overlay solve measures the popup content root's intrinsic box and
//! commits the popup at it. Until w3-38 it then solved the content against
//! the WHOLE window: every reconcile arm stamps the root `Length(viewport)`
//! and `solve(size)` only changes the available space. Only the root's
//! committed rect was overwritten with the popup box, so the root looked
//! right while every descendant kept a window-wide rect — every composite
//! popup painted its children at window width (the ColorWell's SV plane ran
//! to the window's right edge); leaf popups (a calendar, a dropdown list)
//! have no children and hid it.
//!
//! The invariant, not the numbers: a popup whose body is a column of two
//! stretch-filled leaves, in a window much wider than the body,
//!
//! - commits at its content's intrinsic size (the widest leaf × the summed
//!   leaf heights), never the viewport;
//! - commits every descendant INSIDE its own committed rect.
//!
//! Sabotage: delete the `shadow.pin_root(size)` call in the runtime's popup
//! solve — the leaves commit at the window's width and the containment leg
//! goes red.

#![forbid(unsafe_code)]

use std::cell::RefCell;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{
    popup_when, AlignItems, FlexDirection, PaintCtx, Renderable, TaffyStyleContribution, Widget,
    WidgetApp, WidgetArena,
};

use openapp_test_worker::on_main;

const WINDOW: Size = Size {
    width: 600.0,
    height: 400.0,
};
const LEAF: Size = Size {
    width: 120.0,
    height: 20.0,
};

/// A leaf with a natural size that stretches to whatever cross extent its
/// column gives it (the ColorWell's picker and "No colour" row).
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(LEAF))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W338Leaf"
    }
}

/// A flex container: a stretching column (the popup body), or the window's
/// root holding the `popup_when`.
struct Flex {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    ids: RefCell<Vec<WidgetId>>,
    align: AlignItems,
}
impl Flex {
    fn new(align: AlignItems, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: RefCell::new(children),
            ids: RefCell::new(Vec::new()),
            align,
        }
    }
}
impl Renderable for Flex {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Flex {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W338Flex"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut *self.inline.borrow_mut()) {
            let (id, _) = arena.insert_dyn(child);
            self.ids.borrow_mut().push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(self.align))
    }
}

fn inside(inner: Rect, outer: Rect) -> bool {
    const EPS: f32 = 0.5;
    inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + EPS
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + EPS
}

// SEAM-TEST-TAXONOMY: cell=D2 × L3; kind=layout-invariant; mechanism=the runtime's overlay solve pins the popup content root to its measured intrinsic box (ShadowTree::pin_root) before solving, so a composite popup commits at its intrinsic size and every descendant commits inside the popup rect — not at the window's width
#[test]
fn a_composite_popup_commits_its_children_inside_its_intrinsic_box() {
    on_main(|| {
        let open = Signal::new(false);
        let open_in_body = open.clone();
        let app = WidgetApp::new(move || {
            let open = open_in_body.clone();
            WidgetApp::root(Flex::new(
                AlignItems::Start,
                vec![Box::new(popup_when(open, || {
                    Flex::new(AlignItems::Stretch, vec![Box::new(Leaf), Box::new(Leaf)])
                }))],
            ))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        open.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let popup = runtime
            .popup_stack_topmost_id()
            .expect("popup_when(true) mounts the popup")
            .widget_id();
        let popup_rect = harness
            .widget_bounds(popup)
            .expect("the popup has committed bounds");
        let intrinsic = Size {
            width: LEAF.width,
            height: 2.0 * LEAF.height,
        };
        assert_eq!(
            popup_rect.size, intrinsic,
            "[w3-38] the popup commits at its content's intrinsic size (widest leaf x summed \
             heights), not the {WINDOW:?} viewport"
        );

        let arena = runtime.arena();
        let mut stack = vec![popup];
        let mut descendants = 0;
        let mut outside = Vec::new();
        while let Some(id) = stack.pop() {
            let mut kids = Vec::new();
            arena.get(id).expect("a mounted node").children(&mut kids);
            for kid in kids {
                descendants += 1;
                let rect = harness
                    .widget_bounds(kid)
                    .expect("a descendant has committed bounds");
                if !inside(rect, popup_rect) {
                    let name = arena.get(kid).map(|w| w.type_name()).unwrap_or("?");
                    outside.push(format!("{name} {kid:?} {rect:?}"));
                }
                stack.push(kid);
            }
        }
        assert!(
            descendants >= 3,
            "[w3-38] precondition: the popup body and its two leaves are mounted ({descendants})"
        );
        assert!(
            outside.is_empty(),
            "[w3-38] every descendant of a popup commits inside the popup's rect {popup_rect:?}; \
             outside: {outside:?}"
        );
    });
}
