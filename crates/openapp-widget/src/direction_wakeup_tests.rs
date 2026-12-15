//! Direction changes use the existing layout/paint/AX wake, including cold setup.
use crate::{PaintCtx, Renderable, Runtime, StyleProps, Widget};
use openapp_geo::{LayoutDirection, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
}

#[test]
fn direction_before_root_is_retained_and_live_changes_wake_only_once() {
    let mut runtime = Runtime::new(WindowId::MAIN);
    runtime.set_direction(LayoutDirection::Rtl);
    assert_eq!(runtime.direction(), LayoutDirection::Rtl);
    let (root, _) = runtime.arena_mut().insert(Box::new(Leaf));
    runtime.set_root(root);
    runtime.layout(Size {
        width: 100.0,
        height: 40.0,
    });
    runtime.paint(&mut MockPainter::new());
    assert!(!runtime.needs_redraw());
    runtime.set_direction(LayoutDirection::Rtl);
    assert!(!runtime.needs_redraw());
    runtime.set_direction(LayoutDirection::Ltr);
    let dirty = runtime.arena().dirty_bits_for(root).unwrap();
    assert!(dirty.layout_dirty() && dirty.paint_dirty() && dirty.accessibility_dirty());
    assert!(
        runtime.needs_redraw(),
        "no pointer event or signal flush is needed to schedule layout"
    );
    runtime.layout(Size {
        width: 100.0,
        height: 40.0,
    });
    runtime.paint(&mut MockPainter::new());
    runtime.set_direction(LayoutDirection::Ltr);
    assert!(!runtime.needs_redraw());
}
