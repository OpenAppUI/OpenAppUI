//! An interceptor never outlives the widget it routes to.
//!
//! A widget registers an interceptor (`EventCtx::push_interceptor` /
//! `Runtime::register_interceptor`) and no unmount hook hands it an `EventCtx`
//! to pop it with. A stale entry is not inert: while the interception stack is
//! non-empty the window-chrome path refuses keyboard access to the menu bar.
//! So the removal of the widget ends its interceptor — the same backstop that
//! ends a focus scope with its root. Both removal routes are pinned: the
//! interceptor's own widget removed, and an ancestor of it removed.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_test_worker::on_main;
use openapp_widget::{EventFilter, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};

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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

struct Parent {
    kids: Vec<WidgetId>,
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
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.kids.iter().copied());
    }
}

fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

#[test]
fn removing_the_interceptor_widget_ends_its_interceptor() {
    on_main(|| {
        let mut rt = runtime(0xD2_0001);
        let (leaf, _) = rt.arena_mut().insert_dyn(Box::new(Leaf));
        let (root, _) = rt
            .arena_mut()
            .insert_dyn(Box::new(Parent { kids: vec![leaf] }));
        rt.set_root(root);
        let baseline = rt.interception_len_for_test();
        let _handle =
            rt.register_interceptor(WidgetHandle::<dyn Widget>::from_id(leaf), EventFilter::All);
        assert_eq!(rt.interception_len_for_test(), baseline + 1);

        rt.remove_widget(leaf);
        rt.drain_drop_queue_for_test_support();
        assert!(rt.arena().get(leaf).is_none(), "the widget is gone");
        assert_eq!(
            rt.interception_len_for_test(),
            baseline,
            "the interceptor of a removed widget must leave the stack with it"
        );
    });
}

#[test]
fn removing_an_ancestor_ends_the_interceptors_of_its_subtree() {
    on_main(|| {
        let mut rt = runtime(0xD2_0002);
        let (leaf, _) = rt.arena_mut().insert_dyn(Box::new(Leaf));
        let (mid, _) = rt
            .arena_mut()
            .insert_dyn(Box::new(Parent { kids: vec![leaf] }));
        let (keep, _) = rt.arena_mut().insert_dyn(Box::new(Leaf));
        let (root, _) = rt.arena_mut().insert_dyn(Box::new(Parent {
            kids: vec![mid, keep],
        }));
        rt.set_root(root);
        let baseline = rt.interception_len_for_test();
        let _dies = rt.register_interceptor(
            WidgetHandle::<dyn Widget>::from_id(leaf),
            EventFilter::KeyboardOnly,
        );
        let _lives = rt.register_interceptor(
            WidgetHandle::<dyn Widget>::from_id(keep),
            EventFilter::MouseOnly,
        );

        rt.remove_widget(mid);
        rt.drain_drop_queue_for_test_support();
        assert!(rt.arena().get(leaf).is_none(), "the subtree is gone");
        assert_eq!(
            rt.interception_len_for_test(),
            baseline + 1,
            "only the surviving widget's interceptor stays registered"
        );
    });
}
