//! W2.fail-1 (compile-FAIL fixture) — `tr!("welcome-misspelled")` references a key absent from
//! the source-language bundle and is REJECTED at compile time with the DD-C3-1 span-pointed
//! diagnostic (CRATES.md:3136 test #7: "produces a documented compile error pointing at the
//! call site").
//!
//! Driven by `t.compile_fail(...)` in `tests/ui_tr.rs`. The macro parses
//! `tests/fixtures/i18n/en-US/app.ftl` (which has `save-button` + `welcome`, but NO
//! `welcome-misspelled`) at macro-expansion time, finds no matching message id, and emits
//! `syn::Error::new(span_of_key_literal, ..).to_compile_error()` — a real-compiler-emitted error
//! captured in the pinned `.stderr` snapshot, NOT a bool the macro sets. RED today because the
//! macro does not exist (the error is `cannot find macro`, not the documented validation
//! diagnostic). A stub macro that skips `.ftl` validation greens the pass fixture but can never
//! produce this unknown-key compile failure — band-aid-immune.

fn main() {
    let _ = openapp_i18n::tr!("welcome-misspelled", name = "Ada");
}
