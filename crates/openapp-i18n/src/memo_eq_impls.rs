//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). [`reflexive_eq!`](openapp_geo::reflexive_eq)
//! declares an [`Eq`] type (it will not accept a float-bearing one);
//! [`memo_eq_fields!`](openapp_geo::memo_eq_fields) compares a float-bearing
//! struct **field-wise**, pinning the field list against drift.
//!
//! The candidate set is exactly this crate's `pub` types that are
//! `Clone + PartialEq` — `derived`'s bound is `T: Clone + MemoEq`, so a
//! non-`Clone` type can never be a `derived` output.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::reflexive_eq;

use crate::format::currency::{CurrencyCode, CurrencyOptions, CurrencyStyle};
use crate::format::date::{DateError, DateStyle, ZonedDateTime};
use crate::format::number::{NumberOptions, PluralCategory};
use crate::format::relative_time::{
    Numeric, RelativeTimeOptions, RelativeTimeStyle, RelativeTimeUnit,
};
use crate::format::unit::{UnitOptions, UnitWidth};

reflexive_eq!(
    CurrencyCode,
    CurrencyOptions,
    CurrencyStyle,
    DateError,
    DateStyle,
    ZonedDateTime,
    NumberOptions,
    Numeric,
    PluralCategory,
    RelativeTimeOptions,
    RelativeTimeStyle,
    RelativeTimeUnit,
    UnitOptions,
    UnitWidth,
);

// Heat 2 / U6-1: `ZonedDateTime` holds the civil family's `DateTime` (whose
// memo equality `openapp_civil` declares) and its offset as whole
// seconds, so it is `Eq` and takes the marker above.

#[cfg(test)]
mod tests {
    use crate::TranslationArgs;
    use openapp_geo::MemoEq;

    /// `TranslationArgs` is float-bearing through `ArgValue::F64`, so it takes
    /// the hand-written element-wise route rather than the `ReflexiveEq`
    /// marker. This is the P1 shape for it: a `NaN` numeric argument (a
    /// formatter handed a zero-divided-by-zero ratio) must still compare equal
    /// to ITSELF, or a `TranslationArgs`-valued `derived` re-notifies every
    /// subscriber on every no-op upstream write, forever.
    #[test]
    fn translation_args_is_reflexive_with_a_nan_number() {
        // Two bindings, not the `0.0 / 0.0` literal — `clippy::eq_op` /
        // `clippy::zero_divided_by_zero` are deny-by-default on the spelled-out
        // form.
        let zero_num = 0.0_f64;
        let zero_den = 0.0_f64;
        let nan = zero_num / zero_den;
        assert!(nan.is_nan(), "precondition");

        let mut a = TranslationArgs::new();
        a.set_str("name", "Ada").set_number("ratio", nan);
        assert!(a.memo_eq(&a));

        // The OVER-SUPPRESSION guard: a changed sibling argument next to the
        // NaN one must still read as CHANGED.
        let mut b = TranslationArgs::new();
        b.set_str("name", "Grace").set_number("ratio", nan);
        assert!(!a.memo_eq(&b));

        // …and a changed COUNT of arguments is seen too (the `Vec` length leg).
        let mut c = TranslationArgs::new();
        c.set_str("name", "Ada")
            .set_number("ratio", nan)
            .set_number("n", 1_i64);
        assert!(!a.memo_eq(&c));
    }

    /// The memo equality is strictly FINER than `PartialEq` — it adds the
    /// `NaN ≡ NaN` pair and removes none — so every non-NaN inequality
    /// `PartialEq` reports is still reported here.
    #[test]
    fn translation_args_memo_eq_never_suppresses_a_finite_change() {
        let mut a = TranslationArgs::new();
        a.set_number("n", 1.5_f64);
        let mut b = TranslationArgs::new();
        b.set_number("n", 1.5_f64);
        assert!(a.memo_eq(&b));

        let mut d = TranslationArgs::new();
        d.set_number("n", 1.5_f64 + f64::EPSILON);
        assert!(!a.memo_eq(&d));

        // A variant change at the same name is unequal (the catch-all arm):
        // `F64(1.0)` vs `I64(1)` are different CLDR plural inputs.
        let mut f = TranslationArgs::new();
        f.set_number("n", 1.0_f64);
        let mut i = TranslationArgs::new();
        i.set_number("n", 1_i64);
        assert!(!f.memo_eq(&i));
    }
}
