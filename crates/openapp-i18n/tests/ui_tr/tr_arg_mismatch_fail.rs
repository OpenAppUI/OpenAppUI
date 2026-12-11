//! W2.fail-2 (compile-FAIL fixture) — `tr!("welcome", greeting = ...)` supplies a named-arg set
//! that does NOT match the `welcome` message's referenced `{ $var }` set (`welcome` references
//! `{ $name }`, not `{ $greeting }`), and is REJECTED at compile time with the DD-C3-1
//! span-pointed diagnostic at the offending arg ident.
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_tr.rs`. The macro parses
//! `tests/fixtures/i18n/en-US/app.ftl`, finds the key `welcome` (it exists), collects its
//! reference set `{ name }`, compares it to the call's arg set `{ greeting }`, and emits
//! `syn::Error::new(span_of_arg_ident, ..).to_compile_error()` for the mismatch — a
//! real-compiler-emitted error captured in the pinned `.stderr` snapshot. RED today because the
//! macro does not exist (the error is `cannot find macro`, not the documented arg-mismatch
//! diagnostic).
//!
//! This is the other direction of band-aid immunity: a stub that returns the key for ANY input
//! greens the pass fixture but cannot distinguish a matching arg set from a mismatching one, so
//! it can never produce this arg-mismatch failure. The pinned snapshot must point at the wrong
//! arg ident's span (`greeting`), proving the macro read the bundle's variable signature — not
//! merely that the key exists.

fn main() {
    let _ = openapp_i18n::tr!("welcome", greeting = "Ada");
}
