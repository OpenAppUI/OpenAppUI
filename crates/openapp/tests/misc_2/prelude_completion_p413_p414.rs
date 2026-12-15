//! Witness: the P4.13 (Badge / Toolbar) and P4.14 (Chip / Number) families are
//! reachable via `use openapp::prelude::*;` ALONE — closing the incomplete-sweep
//! oversight where these symbols lived at the umbrella ROOT but never got their
//! prelude companion (Doctrine rule 9: reachability is BOTH crates).
//!
//! ## Compilation IS the assertion (band-aid-immune)
//!
//! The `prelude_half` module imports ONLY `use openapp::prelude::*;` (never
//! `crate::` / `openapp::{…}`), so a symbol that is present at the root but
//! MISSING from the prelude glob does NOT satisfy it — resolution fails with
//! E0412 / E0425 / E0599. This defeats the exact false-GREEN that let the
//! P4.13/P4.14 blocks ship root-only. Mirrors
//! `sa_weather_tier1_umbrella_reachability.rs`.

#![forbid(unsafe_code)]

#[allow(dead_code, unused_imports)]
mod prelude_half {
    use openapp::prelude::*;

    // Types named UNQUALIFIED through the glob.
    fn _types(_b: &Badge, _bp: &BadgePosition, _cv: &ChipVariant, _tb: &Toolbar) {}

    // Generic types named through the glob.
    fn _badged_node(_bw: &BadgedWidget) {}
    fn _chip_group<T: Clone + Eq + 'static>(_cg: &ChipGroup<T>) {}

    // Free constructors resolve through the glob.
    fn _ctors() {
        let _: Badge = Badge::count(3u32);
        let _: Chip = chip("Mentions");
        let _: Toolbar = toolbar();
        let _: NumberField<i32> = number_field(Signal::new(Some(0_i32)));
    }

    // THE load-bearing case: `.badge(...)` is an extension method that only
    // resolves when the `WidgetBadge` trait is in scope — via the prelude here.
    fn _dot_badge(t: Text) {
        let _ = t.badge(Badge::count(1u32));
    }

    // Name the extension trait directly as a bound, too.
    fn _widget_badge_bound<W: WidgetBadge>(_w: W) {}
}

/// A real test target so the surface is exercised under `cargo test` (the
/// module above is the compile-time assertion; this makes it a runnable node).
#[test]
fn prelude_completion_compiles() {}
