//! Windows-port Wave 3 (plat-05): the appearance bridge is platform-neutral
//! (`platform_bridge`, formerly `macos_bridge`) and the Windows fan-out
//! helper lives in it. Driven on every host: a registered reader decides
//! `Theme::system()`; `ThemeFanout` retains the shared system writer and
//! applies an OS flip to all of them exactly once per CHANGE — a repeated
//! value is dropped (no spurious theme effects), a flipped value lands.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 3, plat-05).

use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::platform_bridge::{
    clear_appearance_observer_hook, register_appearance_observer_hook,
    register_system_appearance_reader_hook, system_appearance_is_dark, ThemeFanout,
};
use openapp_style::Theme;
use std::cell::Cell;
use std::rc::Rc;

#[test]
#[serial_test::serial(theme_system_signal)]
fn registered_reader_decides_theme_system_on_bridge_platforms() {
    openapp_test_worker::on_main(|| {
        clear_appearance_observer_hook();
        register_system_appearance_reader_hook(Box::new(|| true));
        assert!(system_appearance_is_dark());
        if cfg!(any(target_os = "macos", windows, target_os = "linux")) {
            assert!(
                Theme::system().is_dark(),
                "the reader is consulted on macOS, Windows and Linux"
            );
        } else {
            assert!(
                !Theme::system().is_dark(),
                "no bridge arm yet: light fallback"
            );
        }
        register_system_appearance_reader_hook(Box::new(|| false));
        assert!(!Theme::system().is_dark());
        clear_appearance_observer_hook();
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn fanout_applies_each_change_once_and_drops_repeats() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            clear_appearance_observer_hook();
            let fanout = Rc::new(ThemeFanout::new());
            // Both consumers share the one OS-owned writer; install it once.
            let installer = Rc::clone(&fanout);
            register_appearance_observer_hook(Box::new(move |s| installer.retain(s)));
            let (a, b) = (Theme::system_signal(), Theme::system_signal());
            assert_eq!(a.id(), b.id(), "readers share the native source identity");
            assert_eq!(
                fanout.retained_count(),
                1,
                "one shared OS writer, not one per consumer"
            );
            let runs = Rc::new(Cell::new(0));
            let r = Rc::clone(&runs);
            let a_eff = a.clone();
            let _eff = openapp_signals::guarded_effect(move || {
                let _ = a_eff.get();
                r.set(r.get() + 1);
            });
            SignalRuntime::flush();
            let base = runs.get();
            let other_runs = Rc::new(Cell::new(0));
            let other = other_runs.clone();
            let b_eff = b.clone();
            let _other_effect = openapp_signals::guarded_effect(move || {
                let _ = b_eff.get();
                other.set(other.get() + 1);
            });
            SignalRuntime::flush();
            let other_base = other_runs.get();

            assert!(fanout.notify(true), "first value applies");
            SignalRuntime::flush();
            assert!(a.get().is_dark() && b.get().is_dark());
            assert_eq!(runs.get(), base + 1);
            assert_eq!(other_runs.get(), other_base + 1);

            assert!(!fanout.notify(true), "a repeated value is dropped");
            SignalRuntime::flush();
            assert_eq!(runs.get(), base + 1, "no spurious re-run");
            assert_eq!(
                other_runs.get(),
                other_base + 1,
                "shared reader must not rerun either"
            );

            assert!(fanout.notify(false), "a flipped value applies");
            SignalRuntime::flush();
            assert!(!a.get().is_dark() && !b.get().is_dark());
            assert_eq!(runs.get(), base + 2);
            assert_eq!(other_runs.get(), other_base + 2);

            fanout.clear();
            assert_eq!(fanout.retained_count(), 0);
            assert!(
                fanout.notify(false),
                "after clear the last value is forgotten"
            );
            clear_appearance_observer_hook();
        });
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn fanout_keeps_distinct_explicit_writers_and_deduplicates_notifications() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fanout = ThemeFanout::new();
            let a = Signal::new(Theme::light());
            let b = Signal::new(Theme::light());
            fanout.retain(a.clone());
            fanout.retain(b.clone());
            assert_eq!(fanout.retained_count(), 2);
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let a_read = a.clone();
            let b_read = b.clone();
            let _effect = openapp_signals::guarded_effect(move || {
                assert_eq!(a_read.get().is_dark(), b_read.get().is_dark());
                count.set(count.get() + 1);
            });
            SignalRuntime::flush();
            let baseline = calls.get();
            assert!(fanout.notify(true));
            SignalRuntime::flush();
            assert!(a.get().is_dark() && b.get().is_dark());
            assert_eq!(calls.get(), baseline + 1);
            assert!(!fanout.notify(true));
            SignalRuntime::flush();
            assert_eq!(calls.get(), baseline + 1);
            assert!(fanout.notify(false));
            SignalRuntime::flush();
            assert!(!a.get().is_dark() && !b.get().is_dark());
            assert_eq!(calls.get(), baseline + 2);
        });
    });
}
