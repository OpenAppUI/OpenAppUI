//! Lifecycle resource lifetime consumers.
use super::*;
use crate::runtime::tests_support::on_main;

/// A direct arena removal must release the receiving layout immediately,
/// without waiting for a runtime drain or a subsequent reconcile.
#[test]
fn w603_severing_an_arena_root_releases_its_layout_without_a_tick() {
    struct Leaf;
    impl crate::Renderable for Leaf {
        fn paint(&self, _: &mut crate::PaintCtx<'_>, _: CommittedRect) {}
    }
    impl crate::Widget for Leaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size {
                width: 80.0,
                height: 30.0,
            }))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (id, _) = runtime.arena_mut().insert_dyn(Box::new(Leaf));
        runtime.set_root(id);
        let layout = runtime.root_layout(id);
        let weak = Rc::downgrade(&layout);
        drop(layout);
        assert!(weak.upgrade().is_some(), "mounted root retains its layout");
        assert!(runtime.arena_mut().remove(id).is_some());
        assert_eq!(runtime.arena().state(id), crate::NodeState::Severed);
        assert!(
            weak.upgrade().is_none(),
            "Severed must release the layout in the same removal"
        );
        assert!(
            runtime.arena_mut().remove(id).is_none(),
            "repeated removal remains harmless"
        );
    });
}

/// A focus command for a window that is not open is refused like a plain focus
/// request: nothing is queued, nothing is woken, the refusal is traced, and the
/// command's follow-up is dropped without running.
#[test]
fn a_focus_command_for_a_closed_window_is_refused_and_its_follow_up_never_runs() {
    on_main(|| {
        let trace = openapp_trace::TestSubscriber::install();
        let window = WindowId::from_raw(std::num::NonZeroU64::new(0xC105_ED00_0001).unwrap());
        let runtime = Runtime::new(window);
        drop(runtime);
        SignalRuntime::flush_for(window.raw().get());
        let queued = Runtime::queued_app_focus_requests_for_test();
        let ran = Rc::new(std::cell::Cell::new(false));
        let lease = Rc::new(());
        {
            let ran = ran.clone();
            queue_app_focus_command(
                window,
                WidgetId::from_raw(std::num::NonZeroU64::new(7).unwrap()),
                Rc::downgrade(&lease),
                None,
                Some(Box::new(move || ran.set(true))),
            );
        }
        assert_eq!(
            Runtime::queued_app_focus_requests_for_test(),
            queued,
            "a focus command for a closed window must not be queued"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(window.raw().get()),
            "a focus command for a closed window must not wake the dead window id"
        );
        assert_eq!(
            trace
                .subscriber()
                .count_events_named("focus::refused_app_request"),
            1,
            "the refused command is reported"
        );
        // A later window reusing the raw id inherits nothing and runs nothing.
        let mut again = Runtime::new(window);
        let _ = again.drain_app_focus_requests();
        assert!(!ran.get(), "the refused command's follow-up never runs");
    });
}
