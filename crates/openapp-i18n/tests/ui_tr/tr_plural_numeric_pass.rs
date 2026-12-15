//! compile-PASS fixture — `tr!("items-count", count = 1i64)` COMPILES: `$count` is
//! classified NUMERIC (its `.ftl` selector is a CLDR plural Select), the macro emits
//! `__args.set_number("count", 1i64)`, and `1i64` implements the sealed `ArgNumber`
//! trait, so the expansion type-checks.
//!
//! Driven by `t.pass(...)` in `tests/ui_tr.rs`. This is the positive companion to
//! `tr_plural_wrong_type_fail.rs`: the SAME key with a correctly-typed `i64` arg
//! compiles, proving the numeric setter accepts `i64`. Read the resolved value so
//! the expansion is genuinely exercised.

fn main() {
    let count: i64 = 1;
    let msg = openapp_i18n::tr!("items-count", count = count);
    let s: &str = msg.as_ref();
    assert!(!s.is_empty());
}
