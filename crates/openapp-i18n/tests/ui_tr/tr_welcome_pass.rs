//! W2.pass (compile-PASS fixture) — `openapp_i18n::tr!("welcome", name = ...)` against the
//! fixture catalog `tests/fixtures/i18n/en-US/app.ftl` COMPILES as a standalone program.
//!
//! Driven by `t.pass(...)` in `tests/ui_tr.rs` (the driver sets `OPENAPP_I18N_DIR` to
//! `tests/fixtures/i18n` before invoking trybuild). The real `trybuild` compile-PASS pins
//! the spec-mandated capability (CRATES.md:3136 test #7 / I18N.md §2): a `tr!` call whose
//! key exists in the source-language bundle AND whose named-arg set matches the message's
//! `{ $var }` references expands to validated, type-checking Rust. This is a REAL compiler
//! outcome, not a bool the macro sets.
//!
//! The macro expands to a block constructing `TranslationArgs` from the named args and calling
//! `openapp_i18n::translate("welcome", &args)` — the C2-landed runtime seam (I18N.md §2). The
//! resolved value is a `Cow<'static, str>`; this fixture binds it and reads it so the expansion
//! is genuinely exercised (an expansion that produced ill-typed code would fail here).

fn main() {
    let name = "Ada";

    // The key `welcome` exists in tests/fixtures/i18n/en-US/app.ftl and references exactly the
    // single var `{ $name }`; the call supplies exactly `name = ...`. The macro must accept this
    // (key found + arg set matches) and expand to a valid `translate("welcome", &args)` call.
    let greeting = openapp_i18n::tr!("welcome", name = name);

    // The expansion yields a string-like value (Cow<'static, str>); read it so the expanded code
    // is exercised, not just elaborated.
    let s: &str = greeting.as_ref();
    assert!(!s.is_empty());
}
