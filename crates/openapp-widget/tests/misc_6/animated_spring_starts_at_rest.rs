//! A fresh `animated(.., Easing::Spring(cfg))` is at rest on its initial value,
//! like every other fresh animation: it reports not animating, the window has no
//! animation work to schedule frames for, and ticking it writes nothing. Only
//! `animate_to` releases it.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_signals::effect;
use openapp_test_worker::on_main;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{animated, motion_animated, Easing, Runtime, SpringConfig};

fn runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

#[test]
fn a_fresh_spring_through_animated_is_not_animating() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = runtime();
        let a = runtime.scope_run(|| {
            animated(
                5.0f32,
                Duration::from_millis(300),
                Easing::Spring(SpringConfig::default()),
            )
        });
        assert!(
            !a.is_animating(),
            "a fresh animated(.., Easing::Spring(..)) must start at rest"
        );
        assert!(
            !runtime.has_active_animations(),
            "a fresh spring must not keep the window scheduling frames"
        );
        assert!(
            !runtime.advance_animations(Duration::from_millis(16)),
            "ticking a fresh spring must report no active animation"
        );
    });
}

#[test]
fn a_fresh_spring_through_animated_still_launches_and_settles() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = runtime();
        let a = runtime.scope_run(|| {
            animated(
                0.0f32,
                Duration::from_millis(300),
                Easing::Spring(SpringConfig::default()),
            )
        });
        a.animate_to(100.0);
        assert!(a.is_animating(), "animate_to releases the spring");
        assert!(runtime.has_active_animations());
        let mut frames = 0;
        while a.is_animating() {
            runtime.advance_animations(Duration::from_millis(16));
            frames += 1;
            assert!(
                frames < 400,
                "the default spring settles well within 400 frames"
            );
        }
        runtime.flush_signals();
        assert_eq!(
            a.value_signal().peek(),
            100.0,
            "a spring at rest is on its target"
        );
        assert!(!runtime.has_active_animations());
    });
}

/// Counts the writes an animation's signal receives while it is only ticked.
fn writes_while_ticking(make: impl FnOnce() -> openapp_widget::Animated<f32>) -> usize {
    set_reduce_motion_for_test(false);
    let mut runtime = runtime();
    let runs = Rc::new(Cell::new(0usize));
    let a = runtime.scope_run(|| {
        let a = make();
        let value = a.value_signal();
        let seen = Rc::clone(&runs);
        effect(move || {
            value.get();
            seen.set(seen.get() + 1);
        });
        a
    });
    runtime.flush_signals();
    let before = runs.get();
    for _ in 0..3 {
        runtime.advance_animations(Duration::from_millis(16));
        runtime.flush_signals();
    }
    drop(a);
    runs.get() - before
}

#[test]
fn ticking_a_fresh_animation_writes_nothing() {
    on_main(|| {
        assert_eq!(
            writes_while_ticking(|| animated(
                5.0f32,
                Duration::from_millis(300),
                Easing::Spring(SpringConfig::default())
            )),
            0,
            "a fresh spring has nowhere to go; ticking it must not write its signal"
        );
        assert_eq!(
            writes_while_ticking(|| motion_animated(5.0f32)),
            0,
            "a fresh role-timed animation has nothing to land; ticking it must not write"
        );
    });
}
