//! Completion must release its own resources after normal external arena removal.
use super::*;
use crate::{PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use openapp_platform::App;
use openapp_test_worker::on_main;

/// Well past a CrossFade — four of the stock scale's CrossFade
/// role (a test advance, not motion; the duration is the token's, not a
/// literal of its own).
fn past_the_fade() -> Duration {
    openapp_style::defaults::motion(
        &openapp_style::MotionScale::baseline(),
        openapp_style::defaults::MotionRole::CrossFade,
    )
    .0 * 4
}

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
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::rigid(Size {
            width: 20.0,
            height: 10.0,
        }))
    }
}
fn draw(app: &mut WidgetApp) {
    app.draw(
        app.primary_window(),
        &mut openapp_paint::test_support::MockPainter::new(),
        Size {
            width: 120.0,
            height: 80.0,
        },
    );
}
fn node(runtime: &Runtime) -> std::cell::Ref<'_, CrossFade<u32>> {
    runtime
        .widget::<CrossFade<u32>>(runtime.root().unwrap())
        .expect("real CrossFade root")
}
#[test]
fn completed_track_retires_its_observer_after_outgoing_was_removed_externally() {
    on_main(|| {
        let _clock = openapp_platform::clock_scope::ClockOwner::new();
        let preferences = openapp_style::AccessibilityPreferences::signal();
        struct Restore(openapp_style::AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(preferences.peek());
        let mut current = preferences.peek();
        current.reduce_motion = false;
        openapp_style::AccessibilityPreferences::set_system_for_test(current);
        let key = Signal::new(0_u32);
        let mut app = WidgetApp::new_once({
            let key = key.clone();
            move || WidgetApp::root(crossfade_from(key, |_| Leaf))
        });
        let window = app.primary_window();
        draw(&mut app);
        key.set(1);
        draw(&mut app);
        let (outgoing, weak_track) = {
            let current = node(app.runtime(window).unwrap());
            assert!(
                current.is_animating(),
                "the real swap owns an unfinished outgoing fade"
            );
            assert!(current.completion_trigger.borrow().is_some());
            assert!(current.outgoing_scope.borrow().is_some());
            let outgoing = current.outgoing_id.borrow().expect("real outgoing subtree");
            let weak = Rc::downgrade(current.out_track.borrow().as_ref().unwrap());
            (outgoing, weak)
        };
        app.runtime_mut(window).unwrap().remove_widget(outgoing);
        draw(&mut app);
        assert!(app.runtime(window).unwrap().arena().get(outgoing).is_none());
        {
            let current = node(app.runtime(window).unwrap());
            assert!(
                current.outgoing_id.borrow().is_none(),
                "the real arena removal reached forget_child"
            );
            assert!(
                current.is_animating(),
                "removal happened before the actual fade completed"
            );
        }
        app.advance_animations(past_the_fade());
        draw(&mut app);
        draw(&mut app);
        let current = node(app.runtime(window).unwrap());
        assert!(
            current.completion_trigger.borrow().is_none(),
            "completion releases its observer even after forget_child"
        );
        assert!(
            current.outgoing_scope.borrow().is_none(),
            "the retired child's build scope is released"
        );
        assert!(
            current.out_track.borrow().is_none(),
            "the finished outgoing track leaves its slot"
        );
        assert!(
            weak_track.upgrade().is_none(),
            "neither observer nor slot retains the actual outgoing animation"
        );
        assert!(
            current.incoming_id.peek().is_some(),
            "the live incoming subtree remains mounted"
        );
    });
}

#[test]
fn completing_fade_and_removing_its_ancestor_in_one_flush_reclaims_both_children() {
    on_main(|| {
        let _clock = openapp_platform::clock_scope::ClockOwner::new();
        let preferences = openapp_style::AccessibilityPreferences::signal();
        struct Restore(openapp_style::AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(preferences.peek());
        let mut current = preferences.peek();
        current.reduce_motion = false;
        openapp_style::AccessibilityPreferences::set_system_for_test(current);
        let show = Signal::new(true);
        let key = Signal::new(0_u32);
        let mut app = WidgetApp::new_once({
            let show = show.clone();
            let key = key.clone();
            move || {
                WidgetApp::root(dynamic(show, (), move |shown, _| -> Box<dyn Widget> {
                    if *shown {
                        Box::new(crossfade_from(key.clone(), |_| Leaf))
                    } else {
                        Box::new(Leaf)
                    }
                }))
            }
        });
        let window = app.primary_window();
        draw(&mut app);
        let ancestor = app.runtime(window).unwrap().root().unwrap();
        let mut children = Vec::new();
        app.runtime(window)
            .unwrap()
            .arena()
            .get(ancestor)
            .unwrap()
            .children(&mut children);
        assert_eq!(children.len(), 1);
        let fade_id = children[0];
        key.set(1);
        draw(&mut app);
        let (outgoing, incoming) = {
            let fade = app
                .runtime(window)
                .unwrap()
                .widget::<CrossFade<u32>>(fade_id)
                .unwrap();
            assert!(fade.is_animating());
            let outgoing = fade.outgoing_id.borrow().expect("real outgoing child");
            (
                outgoing,
                fade.incoming_id.peek().expect("real incoming child"),
            )
        };
        show.set(false);
        app.advance_animations(past_the_fade());
        openapp_signals::SignalRuntime::flush();
        {
            let runtime = app.runtime(window).unwrap();
            let fade = runtime.widget::<CrossFade<u32>>(fade_id).unwrap();
            assert!(
                !fade.is_animating(),
                "actual animation completion precedes the shared rebuild drain"
            );
            let queue = runtime.reactive_rebuild_queue_clone_for_test();
            let pending = queue.borrow();
            assert!(
                pending.contains(&ancestor) && pending.contains(&fade_id),
                "ancestor removal and completion really enter the same ancestor-first drain"
            );
        }
        draw(&mut app);
        draw(&mut app);
        let runtime = app.runtime(window).unwrap();
        assert!(
            runtime.arena().get(ancestor).is_some(),
            "the replacing Dynamic remains live"
        );
        assert!(
            runtime.arena().get(fade_id).is_none(),
            "the ancestor removed the actual CrossFade"
        );
        assert!(
            runtime.arena().get(incoming).is_none(),
            "the incoming subtree was reclaimed"
        );
        assert!(runtime.arena().get(outgoing).is_none(),
            "finished outgoing remains owned until retirement, so ancestor teardown cannot orphan it");
    });
}
