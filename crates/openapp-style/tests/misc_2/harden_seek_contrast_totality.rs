//! `contrast::seek_contrast` — THE contrast-seeking walk — is TOTAL.
//!
//! Over any color, any `toward`, 0..=3 arbitrary grounds and any target (NaN
//! and infinity included) the walk terminates and returns either a color that
//! clears the target against EVERY ground or `toward` itself; a color that
//! already clears comes back unchanged. Callers: the increase-contrast role
//! strengthening (`Theme::adapted_for_accessibility`) and the focus ring.

use openapp_paint::Color;
use openapp_style::contrast::seek_contrast;
use proptest::prelude::*;

fn any_color() -> impl Strategy<Value = Color> {
    any::<u32>().prop_map(Color::from_rgba_u32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// The general walk (`contrast::seek_contrast`): over any color, any
    /// `toward`, 0..=3 arbitrary grounds and any target (NaN included) it
    /// terminates, and returns either a color that clears every ground or
    /// `toward` itself; a color that already clears comes back unchanged.
    #[test]
    fn seek_contrast_is_total_and_clears_or_returns_toward(
        color in any_color(),
        toward in any_color(),
        grounds in proptest::collection::vec(any_color(), 0..=3),
        target in prop_oneof![1.0f64..=21.0, Just(f64::NAN), Just(f64::INFINITY)],
    ) {
        let clears = |c: Color| grounds.iter().all(|g| (*g).contrast_against(c) >= target);
        let out = seek_contrast(color, toward, &grounds, target);
        prop_assert!(clears(out) || out == toward, "{:?} -> {:?}", color, out);
        if clears(color) {
            prop_assert_eq!(out, color);
        }
    }

}
