//! w7-17: completion before propagation, with recovery on the next delivery.
//! Ordered side effects are the observable, and the original panic reaches
//! the flush caller.
use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use std::{cell::RefCell, rc::Rc};
#[test]
fn one_panicking_effect_completes_remaining_effects_in_same_flush() {
    on_main(|| {
        SignalScope::new().run(|| {
            let trigger = Signal::new(0_i32);
            let armed = Signal::new(true);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let _e1 = {
                let trigger = trigger.clone();
                let armed = armed.clone();
                let spy = spy.clone();
                guarded_effect(move || {
                    let t = trigger.get();
                    let is_armed = armed.get();
                    spy.borrow_mut().push("E1");
                    if t > 0 && is_armed {
                        panic!("intentional E1 failure");
                    }
                })
            };
            let _e2 = {
                let trigger = trigger.clone();
                let spy = spy.clone();
                guarded_effect(move || {
                    let _ = trigger.get();
                    spy.borrow_mut().push("E2");
                })
            };
            assert_eq!(*spy.borrow(), vec!["E1", "E2"]);
            spy.borrow_mut().clear();
            trigger.set(1);
            let fault =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush))
                    .unwrap_err();
            assert_eq!(
                fault.downcast_ref::<&str>(),
                Some(&"intentional E1 failure")
            );
            // Completion is mandatory.
            assert_eq!(*spy.borrow(), vec!["E1", "E2"]);
            assert!(!SignalRuntime::has_pending());
            spy.borrow_mut().clear();
            armed.set(false);
            trigger.set(2);
            SignalRuntime::flush();
            assert_eq!(
                *spy.borrow(),
                vec!["E1", "E2"],
                "fresh delivery remains usable"
            );
        });
    });
}
