//! TYPE-MISMATCH compile-FAIL fixture — `tr!("items-count", count = "5")` supplies a
//! `&str` where the `.ftl` uses `$count` as a CLDR plural selector
//! (`items-count = { $count -> [one] … *[other] … }`), so the macro classifies
//! `$count` NUMERIC and emits `__args.set_number("count", "5")`. `set_number`'s
//! bound is `value: impl ArgNumber` where `ArgNumber` is a SEALED trait implemented
//! only for the primitive numbers — a `&str` does not implement it, so this is a
//! genuine compile error (`the trait bound `&str: …ArgNumber` is not satisfied`),
//! exactly the DD-C3-2 goal.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_tr.rs` (the driver points
//! `OPENAPP_I18N_DIR` at `tests/fixtures/i18n`, whose `app.ftl` now carries the
//! `items-count` plural message). The type mismatch is rustc's, on the
//! standard-library / sealed-trait bounds the expansion emits — band-aid-immune: a
//! stub that emitted `set_str` for `count` would COMPILE this fixture, so this leg
//! stays RED unless the classifier really routes the plural selector through
//! `set_number`.
//!
//! DO NOT convert to `pass`. DO NOT delete. The pinned `.stderr` is captured with
//! `TRYBUILD=overwrite` against the landed macro.

fn main() {
    let _ = openapp_i18n::tr!("items-count", count = "5");
}
