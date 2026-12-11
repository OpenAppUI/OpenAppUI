//! w5-93: finish delivery, restore registry state, then propagate the first panic.
use openapp_platform::WindowId;
use openapp_test_worker::on_main;
use openapp_widget::{
    animation::{animated, Easing, Lerp},
    timer::{interval, IntervalHandle},
    Runtime,
};
use std::{
    cell::{Cell, RefCell},
    num::NonZeroU64,
    rc::Rc,
    time::{Duration, Instant},
};
fn runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(93).unwrap()))
}
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=panicking timer delivery completes and the next tick fires its surviving entry
#[test]
fn timer_completes_other_entries_restores_state_and_rethrows_the_first_panic() {
    on_main(|| {
        let runtime = runtime();
        let count = Rc::new(Cell::new(0));
        let spy = count.clone();
        let (_first, _later, _healthy) = runtime.scope_run(|| {
            (
                interval(Duration::from_millis(10), || {
                    std::panic::panic_any("first timer")
                }),
                interval(Duration::from_millis(10), || {
                    std::panic::panic_any("later timer")
                }),
                interval(Duration::from_millis(10), move || spy.set(spy.get() + 1)),
            )
        });
        let now = Instant::now() + Duration::from_secs(1);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.advance_intervals_at(now)
        }));
        let payload = match caught {
            Err(p) => p,
            Ok(_) => panic!("user panic must propagate"),
        };
        assert_eq!(panic_message(payload), "first timer");
        assert_eq!(
            count.get(),
            1,
            "healthy timer must finish the panicking tick"
        );
        assert_eq!(
            runtime.interval_registry_len_for_test(),
            1,
            "panicking entries are retired"
        );
        assert!(runtime.advance_intervals_at(now + Duration::from_secs(1)).0);
        assert_eq!(count.get(), 2, "registry must not remain advancing");
    });
}
#[derive(Clone, Debug)]
struct Panics;
impl Lerp for Panics {
    fn lerp(&self, _b: &Self, _t: f32) -> Self {
        std::panic::panic_any("first animation")
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=panicking animation interpolation leaves other animation values advancing across subsequent ticks
#[test]
fn animation_completes_other_entries_and_can_advance_after_a_panic() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let mut runtime = runtime();
        let (_bad, healthy) = runtime.scope_run(|| {
            let bad = animated(Panics, Duration::from_millis(100), Easing::Linear);
            bad.animate_to(Panics);
            let healthy = animated(0.0_f32, Duration::from_millis(100), Easing::Linear);
            healthy.animate_to(10.0);
            (bad, healthy)
        });
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.advance_animations(Duration::from_millis(50))
        }));
        let payload = match caught {
            Err(p) => p,
            Ok(_) => panic!("user panic must propagate"),
        };
        assert_eq!(panic_message(payload), "first animation");
        assert_eq!(
            healthy.value_signal().peek(),
            5.0,
            "healthy interpolation must finish the tick"
        );
        assert_eq!(runtime.animation_registry_len_for_test(), 1);
        assert!(!runtime.advance_animations(Duration::from_millis(50)));
        assert_eq!(healthy.value_signal().peek(), 10.0);
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=a timer registered by a panicking action survives detached-entry cleanup and fires on the next tick
#[test]
fn timer_registered_during_a_panicking_action_survives_cleanup() {
    on_main(|| {
        let runtime = Rc::new(runtime());
        let owner = runtime.clone();
        let created = Rc::new(RefCell::<Option<IntervalHandle>>::new(None));
        let destination = created.clone();
        let count = Rc::new(Cell::new(0));
        let spy = count.clone();
        let _bad = runtime.scope_run(|| {
            interval(Duration::from_millis(10), move || {
                let next = spy.clone();
                *destination.borrow_mut() = Some(owner.scope_run(|| {
                    interval(Duration::from_millis(10), move || next.set(next.get() + 1))
                }));
                std::panic::panic_any("registered then panicked");
            })
        });
        let now = Instant::now() + Duration::from_secs(1);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.advance_intervals_at(now)
        }));
        let payload = match caught {
            Err(p) => p,
            Ok(_) => panic!("user panic must propagate"),
        };
        assert_eq!(
            panic_message(payload),
            "registered then panicked",
            "the registry may not hold a borrow across an action"
        );
        assert_eq!(count.get(), 0, "new entry waits for the next tick");
        assert!(created.borrow().is_some());
        assert_eq!(runtime.interval_registry_len_for_test(), 1);
        runtime.advance_intervals_at(now + Duration::from_secs(1));
        assert_eq!(count.get(), 1);
    });
}
