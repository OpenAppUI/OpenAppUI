//! One-shot final cleanup belongs to the run and executes with app scope alive.
use super::class_e_quit_drain_runtime::{reset, Blank};
use openapp_platform::{QuitDecision, QuitDriver, QuitPolicy, QuitReason};
use openapp_test_worker::on_main;
use openapp_widget::WidgetApp;
use std::cell::Cell;
use std::rc::Rc;
#[test]
fn registration_captures_final_before_first_app_update() {
    on_main(|| {
        reset();
        let seen = Rc::new(Cell::new(0));
        let f = seen.clone();
        let driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank))
                .on_final_teardown(move || f.set(f.get() + 1)),
        );
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 1);
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 1);
        drop(driver);
        reset();
    });
}
#[test]
fn uncommitted_driver_drop_unregisters_and_drops_hook_without_calling_it() {
    on_main(|| {
        reset();
        let seen = Rc::new(Cell::new(false));
        let f = seen.clone();
        let driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank)).on_final_teardown(move || f.set(true)),
        );
        drop(driver);
        assert!(!seen.get());
        // A fresh run can register; startup failure cannot leak the previous hook.
        let next = QuitDriver::new(WidgetApp::new_once(|| WidgetApp::root(Blank)));
        assert!(next.native_quit(QuitReason::Command));
        drop(next);
        reset();
    });
}
#[test]
fn last_policy_and_final_builder_win() {
    on_main(|| {
        reset();
        let seen = Rc::new(Cell::new(0));
        let f = seen.clone();
        let driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Decide(Rc::new(|_| {
                    panic!("replaced policy called")
                })))
                .quit_policy(QuitPolicy::Allow)
                .on_final_teardown(|| panic!("replaced final called"))
                .on_final_teardown(move || f.set(f.get() + 1)),
        );
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 1);
        drop(driver);
        reset();
    });
}
#[test]
fn final_cleanup_can_read_and_write_app_owned_signals() {
    on_main(|| {
        reset();
        let app = WidgetApp::new_once(|| WidgetApp::root(Blank));
        let signal = app
            .global_signals()
            .run(|| openapp_signals::Signal::new(7u32));
        let observed = Rc::new(Cell::new(0));
        let o = observed.clone();
        let driver = QuitDriver::new(app.on_final_teardown(move || {
            signal.set(signal.get() + 1);
            o.set(signal.get());
        }));
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(observed.get(), 8);
        drop(driver);
        reset();
    });
}
#[test]
fn cancelled_policy_keeps_final_hook_for_a_fresh_attempt() {
    on_main(|| {
        reset();
        let permit = Rc::new(Cell::new(false));
        let p = permit.clone();
        let seen = Rc::new(Cell::new(0));
        let f = seen.clone();
        let driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Decide(Rc::new(move |_| {
                    if p.get() {
                        QuitDecision::Allow
                    } else {
                        QuitDecision::Cancel
                    }
                })))
                .on_final_teardown(move || f.set(f.get() + 1)),
        );
        assert!(!driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 0);
        permit.set(true);
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 1);
        drop(driver);
        reset();
    });
}

struct TrackedRoot(Rc<Cell<usize>>);
impl Drop for TrackedRoot {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}
impl openapp_widget::Renderable for TrackedRoot {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for TrackedRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        _: &mut openapp_widget::EventCtx<'_>,
        _: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }
}
#[test]
fn early_committed_quit_retires_prepared_runtime_and_root_before_final() {
    on_main(|| {
        reset();
        let dropped = Rc::new(Cell::new(0));
        let d = dropped.clone();
        let app = WidgetApp::new_once(move || WidgetApp::root(TrackedRoot(d)));
        assert_eq!(app.runtime_count(), 1);
        let d = dropped.clone();
        let driver = QuitDriver::new(app.on_final_teardown(move || {
            assert_eq!(d.get(), 1, "actual root drop must precede final cleanup")
        }));
        assert!(driver.native_quit(QuitReason::Command));
        let app = driver.into_app();
        assert_eq!(app.runtime_count(), 0);
        assert_eq!(dropped.get(), 1);
        drop(app);
        reset();
    });
}

#[test]
fn run_registration_survives_all_window_scope_disposal() {
    on_main(|| {
        reset();
        let seen = Rc::new(Cell::new(0));
        let s = seen.clone();
        let mut driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank))
                .on_final_teardown(move || s.set(s.get() + 1)),
        );
        driver.with_app(|app| {
            assert!(openapp_platform::App::on_window_close(
                app,
                openapp_platform::WindowId::MAIN
            ));
            assert_eq!(app.runtime_count(), 0);
        });
        assert_eq!(seen.get(), 0);
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 1);
        drop(driver);
        reset();
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=run-owned session registration captures policy and final before first idle, and a matching commit finalizes once
#[cfg(windows)]
#[test]
fn windows_run_registers_termination_before_first_idle_and_only_once() {
    on_main(|| {
        reset();
        let count = Rc::new(Cell::new(0));
        let c = count.clone();
        let app = WidgetApp::new_once(|| WidgetApp::root(Blank))
            .quit_policy(QuitPolicy::Allow)
            .on_final_teardown(move || c.set(c.get() + 1));
        let mut driver = QuitDriver::new(app);
        // Unpaired confirmation cannot manufacture a committed quit.
        driver.session_end(true);
        assert_eq!(count.get(), 0);
        assert!(driver.session_query());
        assert_eq!(count.get(), 0, "approval alone cannot finalize");
        driver.session_end(false);
        driver.with_app(|app| {
            openapp_platform::App::configure_window(
                app,
                openapp_platform::WindowId::MAIN,
                &mut openapp_platform::WindowConfig::default(),
            );
            openapp_platform::App::configure_window(
                app,
                openapp_platform::WindowId::MAIN,
                &mut openapp_platform::WindowConfig::default(),
            );
            assert_eq!(app.runtime_count(), 1);
        });
        assert!(driver.session_query());
        driver.session_end(true);
        assert_eq!(count.get(), 1);
        driver.session_end(true);
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(
            count.get(),
            1,
            "configuration and repeated requests cannot rearm final cleanup"
        );
        let app = driver.into_app();
        assert_eq!(app.runtime_count(), 0);
        drop(app);
        reset();
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=cancelled session registration drop cannot leak an unrun final callback into the next run
#[cfg(windows)]
#[test]
fn windows_uncommitted_registration_drop_does_not_leak_final_to_next_run() {
    on_main(|| {
        reset();
        let old_count = Rc::new(Cell::new(0));
        let old = old_count.clone();
        let driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Allow)
                .on_final_teardown(move || old.set(old.get() + 1)),
        );
        assert!(driver.session_query());
        driver.session_end(false);
        drop(driver);
        assert_eq!(old_count.get(), 0);
        let next_count = Rc::new(Cell::new(0));
        let next = next_count.clone();
        let driver = QuitDriver::new(
            WidgetApp::new_once(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Allow)
                .on_final_teardown(move || next.set(next.get() + 1)),
        );
        driver.session_end(true);
        assert_eq!(
            next_count.get(),
            0,
            "the previous run's query cannot approve this run"
        );
        assert!(driver.session_query());
        driver.session_end(true);
        assert_eq!(next_count.get(), 1);
        assert_eq!(
            old_count.get(),
            0,
            "discarded run's final must never execute"
        );
        drop(driver);
        reset();
    });
}
