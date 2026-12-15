//! BEHAVIORAL PLURAL-SELECTION witness — the primary, band-aid-immune downstream
//! observable for the `tr!` .ftl-type-aware feature (lifting DD-C3-2).
//!
//! Contract: a `$var` used as the selector of a CLDR plural `Select`
//! (`{ $count -> [one] … *[other] … }`) is classified NUMERIC by the macro's
//! compile-time `.ftl` AST walk, so the expansion emits `__args.set_number(count, …)`
//! (not `set_str`). At resolve time `translation_args_to_fluent` maps the numeric
//! `ArgValue::I64/U64/F64` to `FluentValue::Number`, which is the ONLY value kind
//! fluent-bundle's `SelectExpression` runs its transitive CLDR plural-category
//! matcher on. So `count = 1i64` selects the `[one]` arm and `count = 2i64` selects
//! the `*[other]` arm — for en-US.
//!
//! WHY RED AT HEAD: today's macro emits `set_str` for EVERY named arg (v0.1
//! DD-C3-2 deferral). The count then crosses as `FluentValue::String("1")`, which
//! fluent compares by EXACT string key against the variant keys `[one]`/`[other]`;
//! it matches neither, so BOTH counts fall through to the `*[other]` default —
//! `count = 1i64` resolves to "…1… items" instead of "one item". This test FAILS
//! at HEAD for exactly that reason (the `[one]` arm is never selected). It greens
//! only when the macro classifies `$count` numeric and emits `set_number`.
//!
//! AP#18 revert-replay: reverting the `set_number` emission (back to `set_str` for
//! the plural selector) re-flips this RED — both counts select `*[other]` again.
//!
//! Band-aid immunity: a stub that ALWAYS emits `set_number` would break the string
//! callers (`tr!("welcome", name = "Alice")` — see `tr_macro_runtime_roundtrip.rs`,
//! which stays GREEN via `set_str`); a stub that ALWAYS emits `set_str` fails THIS
//! test. Only a genuine per-var classifier passes both.
//!
//! COMPILE-TIME ROOT: the live `tr!` validates + classifies against the en-US
//! bundle at macro-expansion time. This crate's `build.rs` points
//! `OPENAPP_I18N_DIR` at the committed fixture catalog (`tests/fixtures/i18n`),
//! which now carries the `items-count` plural message. The RUNTIME resolver is the
//! tempdir-backed `FluentTranslator` installed below (independent of the
//! compile-time bundle — the macro emits only `translate(key, &args)`).
//!
//! DO NOT delete / DO NOT `#[ignore]` — this is the acceptance gate for the
//! numeric-classification slice.

use std::borrow::Cow;

/// The en-US source catalog for the runtime resolver. Carries the SAME
/// `items-count` plural message the compile-time fixture catalog does (so the
/// macro's compile-time classification and the runtime resolution agree), plus
/// `welcome`/`save-button` so the tree mirrors the fixture catalog.
const APP_FTL: &str = "save-button = Save\n\
    welcome = Welcome, { $name }!\n\
    items-count = { $count ->\n    [one] one item\n   *[other] { $count } items\n}\n";

/// Install a real `FluentTranslator` over a `tempfile` `.ftl` tree carrying
/// `APP_FTL`, so the LIVE `tr!` path resolves `items-count` against a genuine
/// on-disk bundle whose plural Select fluent-bundle evaluates with its CLDR
/// matcher. The `thread_local!` install slot is `ThreadId`-guarded, so each
/// `#[test]` installs + resolves on its own cargo test thread (sound — no
/// cross-test sharing). The returned `TempDir` guard MUST outlive resolution.
fn install_plural_translator() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("create tempdir for the .ftl tree");
    let en = root.path().join("i18n").join("en-US");
    std::fs::create_dir_all(&en).expect("create i18n/en-US under the tempdir");
    std::fs::write(en.join("app.ftl"), APP_FTL).expect("write the en-US app.ftl");
    let t = openapp_i18n::FluentTranslator::from_bundles(
        &[openapp_geo::Locale::EN_US],
        root.path().join("i18n"),
    )
    .expect("build the FluentTranslator over the tempdir .ftl tree");
    openapp_i18n::install_translator(std::rc::Rc::new(t));
    root
}

/// PRIMARY — `tr!("items-count", count = 1i64)` selects the `[one]` arm (numeric
/// classification → `FluentValue::Number` → CLDR maps en-US 1 → "one"). At HEAD
/// (macro emits `set_str`) the count crosses as `FluentValue::String("1")` → CLDR
/// never runs → falls through to `*[other]` → "…1… items", so this FAILS.
#[test]
fn plural_count_one_selects_the_one_arm() {
    let _guard = install_plural_translator();

    let resolved: Cow<'static, str> = openapp_i18n::tr!("items-count", count = 1i64);

    assert!(
        resolved.contains("one item"),
        "count = 1i64 must select the `[one]` plural arm (\"one item\") — the \
         macro must classify `$count` NUMERIC (its .ftl selector is a plural \
         Select) and emit `set_number`, so it crosses as FluentValue::Number and \
         the CLDR selector maps 1 → \"one\" for en-US; a `set_str` expansion \
         crosses it as FluentValue::String(\"1\") which matches no variant key \
         and falls through to `*[other]`; got {:?}",
        resolved.as_ref()
    );
    // Band-aid discriminator: the `[one]` arm has NO `{ $count }` interpolation,
    // so the digit "1" must be ABSENT — a `*[other]`-fallthrough (the HEAD bug)
    // renders "…1… items" WITH the digit.
    assert!(
        !resolved.contains('1'),
        "the `[one]` arm text is \"one item\" with no `{{ $count }}` — the digit \
         `1` must be absent; its presence means the count fell through to \
         `*[other]` (the HEAD `set_str` bug — count crossed as a String); got {:?}",
        resolved.as_ref()
    );
}

/// PRIMARY — `tr!("items-count", count = 2i64)` selects the `*[other]` arm (CLDR
/// maps en-US 2 → "other"), which interpolates `{ $count }` → the isolated "2".
/// This arm IS reachable at HEAD too (everything falls through to `*[other]`), so
/// on its own it does not prove the fix; paired with the `[one]` test it pins that
/// selection genuinely DISCRIMINATES by count.
#[test]
fn plural_count_two_selects_the_other_arm() {
    let _guard = install_plural_translator();

    let resolved: Cow<'static, str> = openapp_i18n::tr!("items-count", count = 2i64);

    assert!(
        resolved.contains("items"),
        "count = 2i64 must select the `*[other]` plural arm (\"… items\"); got {:?}",
        resolved.as_ref()
    );
    // The `*[other]` arm interpolates `{ $count }` → the digit "2" is present
    // (isolated by fluent's default FSI/PDI). Its presence + the "one item"
    // ABSENCE proves the two counts select DIFFERENT arms (the discriminator the
    // HEAD bug collapses — where both would render the "…items" other arm).
    assert!(
        resolved.contains('2'),
        "the `*[other]` arm interpolates `{{ $count }}` → the digit `2` must be \
         present; got {:?}",
        resolved.as_ref()
    );
    assert!(
        !resolved.contains("one item"),
        "count = 2i64 must NOT select the `[one]` arm; got {:?}",
        resolved.as_ref()
    );
}
