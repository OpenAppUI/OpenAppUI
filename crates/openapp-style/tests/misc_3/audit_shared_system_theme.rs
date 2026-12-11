//! Repeated OS-theme consumers share one observation.

use openapp_signals::Signal;
use openapp_style::{platform_bridge::*, Theme};

#[test]
fn repeated_consumers_share_one_os_source_across_scope_and_window_lifetimes() {
    openapp_test_worker::on_main(|| {
        clear_appearance_observer_hook();
        let fanout = std::rc::Rc::new(ThemeFanout::new());
        let installed = fanout.clone();
        register_appearance_observer_hook(Box::new(move |signal| installed.retain(signal)));
        let first = Theme::system_signal();
        for _ in 0..100 {
            let scope = openapp_signals::SignalScope::new();
            let consumer = scope.run(Theme::system_signal);
            assert_eq!(consumer.id(), first.id());
            drop(scope);
            assert_eq!(consumer.peek(), first.peek());
        }
        assert_eq!(fanout.retained_count(), 1);
        fanout.notify(true);
        assert!(first.peek().is_dark());
        let explicit =
            openapp_platform::ThemeIntent::Explicit(Signal::new(Theme::light()).read_only());
        let following = openapp_platform::ThemeIntent::FollowSystem;
        assert_eq!(following.theme_signal().unwrap().id(), first.id());
        assert!(openapp_platform::ThemeIntent::Disabled
            .theme_signal()
            .is_none());
        fanout.notify(false);
        fanout.notify(true);
        assert!(
            !explicit.theme_signal().unwrap().peek().is_dark(),
            "window intent remains independent"
        );
        fanout.clear();
        clear_appearance_observer_hook();
        assert_eq!(fanout.retained_count(), 0);
    });
}

#[test]
fn a_shared_source_created_before_startup_installs_one_observer() {
    openapp_test_worker::on_main(|| {
        clear_appearance_observer_hook();
        let first = Theme::system_signal();
        for _ in 0..100 {
            assert_eq!(Theme::system_signal().id(), first.id());
        }
        assert_eq!(appearance_pending_queue_len(), 1);
        let fanout = std::rc::Rc::new(ThemeFanout::new());
        let installed = fanout.clone();
        register_appearance_observer_hook(Box::new(move |signal| {
            signal.set(Theme::dark());
            installed.retain(signal);
        }));
        assert_eq!(appearance_pending_queue_len(), 0);
        assert_eq!(fanout.retained_count(), 1);
        assert!(first.peek().is_dark());
        fanout.clear();
        clear_appearance_observer_hook();
    });
}

#[test]
fn installing_the_native_reader_seeds_a_prebootstrap_shared_source() {
    openapp_test_worker::on_main(|| {
        clear_appearance_observer_hook();
        let early = Theme::system_signal();
        assert!(!early.peek().is_dark());
        register_system_appearance_reader_hook(Box::new(|| true));
        let fanout = std::rc::Rc::new(ThemeFanout::new());
        let installed = fanout.clone();
        register_appearance_observer_hook(Box::new(move |signal| {
            assert!(
                signal.peek().is_dark(),
                "seed before pending observers drain"
            );
            installed.retain(signal);
        }));
        assert!(early.peek().is_dark());
        assert_eq!(Theme::system_signal().id(), early.id());
        assert_eq!(fanout.retained_count(), 1);
        fanout.clear();
        clear_appearance_observer_hook();
    });
}
