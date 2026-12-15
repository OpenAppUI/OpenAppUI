//! A sidebar's resize bounds are one pair, declared and validated in one
//! call: inverted or invalid bounds fail at that call, not at mount far from
//! it, and no call order can matter.

use crate::public_baseline::declarations;

#[test]
fn the_resize_bounds_are_one_validated_builder() {
    let mut failures = Vec::new();
    for half in [
        "openapp::Sidebar::resizable_min_width",
        "openapp::Sidebar::resizable_max_width",
    ] {
        let found = declarations(half);
        if !found.is_empty() {
            failures.push(format!(
                "a half of the bound pair is its own builder: {found:?}"
            ));
        }
    }
    let pair = declarations("openapp::Sidebar::resizable_width_range");
    if !pair
        .iter()
        .any(|line| line.contains("range: ops::RangeInclusive<f32>"))
    {
        failures.push(format!("no one-call bound builder: {pair:?}"));
    }
    assert!(
        failures.is_empty(),
        "sidebar bounds:\n{}",
        failures.join("\n")
    );
}

/// Invalid bounds fail at the call that wrote them: the builder itself
/// panics, before anything is mounted.
#[test]
fn invalid_bounds_refuse_at_the_call() {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut accepted = Vec::new();
    for (min, max) in [
        (200.0, 100.0),
        (f32::NAN, 200.0),
        (-1.0, 200.0),
        (10.0, f32::NAN),
        (f32::INFINITY, f32::INFINITY),
        (0.0, f32::NEG_INFINITY),
    ] {
        let refused = catch_unwind(AssertUnwindSafe(|| {
            openapp_widget::build_arena::detached_build(|| {
                drop(
                    openapp_widgets::sidebar(openapp_widgets::spacer())
                        .resizable_width_range(min..=max),
                );
            });
        }))
        .is_err();
        if !refused {
            accepted.push(format!("{min}..={max}"));
        }
    }
    assert!(
        accepted.is_empty(),
        "invalid sidebar bounds were accepted at the call: {accepted:?}"
    );
    let valid = catch_unwind(AssertUnwindSafe(|| {
        openapp_widget::build_arena::detached_build(|| {
            drop(
                openapp_widgets::sidebar(openapp_widgets::spacer())
                    .resizable_width_range(0.0..=f32::INFINITY),
            );
            drop(
                openapp_widgets::sidebar(openapp_widgets::spacer())
                    .resizable_width_range(120.0..=120.0),
            );
        });
    }));
    assert!(valid.is_ok(), "valid sidebar bounds were refused");
}
