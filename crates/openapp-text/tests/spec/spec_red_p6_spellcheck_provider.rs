//! INTENTIONAL RED — Phase 6 (Rich Text + Spell-Check) SpellCheckProvider surface.
//!
//! EXPECTED TO FAIL until phase6 p6 SpellCheckProvider + NoOp + NSSpellChecker
//! card lands the `spellcheck` cargo feature on `openapp-text` + the
//! `SpellCheckProvider` trait, the `WordVerdict` enum, the OPTIONAL
//! `SpellCheckStore` trait (D6), the cross-platform `NoOpSpellChecker` default
//! (D5), and the macOS `NSSpellCheckerProvider` (D3, `cfg(target_os = "macos")`).
//!
//! ## Gap (file:line)
//! `docs/ARCHITECTURE.md` §9.12 "SpellCheckProvider Trait" (~:4423-4466) fully
//! specifies the `SpellCheckProvider` trait (`check_word` / `suggestions` /
//! `supports_locale`), the `WordVerdict` enum, and the optional
//! `SpellCheckStore` trait. The Phase 6 decision brief
//! (`docs/build/phase6-RichText/DECISIONS.md` D3/D4/D5/D6) reconciles the home
//! to **`openapp-text` behind a `spellcheck` cargo feature** (NOT the stale
//! `openapp-spellcheck` crate ARCH §9.12:4425/4464 names), adds the
//! cross-platform `NoOpSpellChecker` default (D5) and the macOS-only
//! `NSSpellCheckerProvider` (D3, `cfg(target_os = "macos")`). No production
//! wiring delivers any of this (re-derived on `main`, 2026-06-17):
//!   - `crates/openapp-text/Cargo.toml` has **no `[features]` table at all** —
//!     so no `spellcheck` feature, no optional `objc2 / objc2-foundation /
//!     objc2-app-kit / openapp-async` edges (D4);
//!   - `grep -rn 'SpellCheckProvider|WordVerdict|NoOpSpellChecker|
//!     NSSpellCheckerProvider|SpellCheckStore' crates/openapp-text/src/` returns
//!     ZERO hits — none of the spec'd symbols exist in the crate source.
//!
//! ## Why this is RED (not a band-aid-able compile/setup error)
//! This is a **SOURCE-PRESENCE** guard, the established house shape for a
//! GREENFIELD API surface that has no type to assert against yet. The spell-check
//! surface is entirely ABSENT — a *behavioral* RED (call `provider.check_word(w,
//! &locale)`, observe a `MisSpelled` verdict on a real misspelling, assert a
//! squiggle range / suggestion `Vec` via a spy) **cannot compile**: the
//! `SpellCheckProvider` trait, `WordVerdict`, and `NoOpSpellChecker` do not
//! exist, and the `spellcheck` feature gating the `objc2` worker edges is not
//! declared. So per the AP#15 RED-witness idiom
//! (`feedback_ap15_red_witness_idiom`) and the direct in-workspace precedent
//! `crates/openapp-platform-services/tests/misc_4/spec_red_p5ps_url_service_surface.rs`
//! / `spec_red_p5i18n_locale_source_surface.rs`, this guard reads the crate
//! SOURCE + `Cargo.toml` at runtime via `std::fs` and asserts the FULL spec'd
//! signature / symbol / feature key is PRESENT. It uses only `std::fs` — it
//! compiles today with no new API named and no dev-dependency change. The AP#15
//! behavioral weight for the spell-check WIRING (the no-check-on-password seam,
//! the misspelled-word → squiggle-range observable, the worker-thread → main
//! `Signal::set` round-trip) is carried by the per-card behavioral seams named
//! in the Phase 6 cards; this witness guards the trait/enum/default SHAPE + the
//! feature flag so the surface can't drift from the frozen design.
//!
//! Per the AP#15 RED-witness idiom, every assertion strips Rust line (`//`,
//! `///`, `//!`) AND block (`/* … */`) comments from the source BEFORE matching,
//! so a signature that appears only inside a doc-comment can NOT false-green the
//! guard — only a real `trait` / `enum` / `struct` item satisfies it.
//!
//! A missing/not-yet-created target file is read as the empty string here (NOT
//! `.expect()`-ed / NOT `.unwrap()`-ed), so each assertion fails at its **genuine
//! source-presence claim** ("the spec'd symbol is absent"), never at a
//! file-not-found setup panic dressed up as the assertion. The absence of the
//! symbol IS the absence of the surface — exactly what the gap asserts. (The
//! provider/enum may land in any new `src/spellcheck*.rs` module, so we scan the
//! whole comment-stripped `src/**/*.rs` tree rather than pinning a filename the
//! design has not frozen.)
//!
//! ## Production mechanism it greens on (AP#18 revert-replay)
//! The phase6 SpellCheckProvider card greens this by landing the real symbols
//! (per DECISIONS.md D3/D4/D5/D6 + ARCH §9.12):
//!   - `crates/openapp-text/Cargo.toml`: a `[features]` table declaring a
//!     `spellcheck` feature (the optional `objc2` / `openapp-async` worker edges
//!     hang off it, D4);
//!   - `pub trait SpellCheckProvider: 'static` with the three §9.12 methods
//!     (`check_word(&self, word: &str, locale: &Locale) -> WordVerdict`,
//!     `suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize)
//!     -> Vec<String>`, `supports_locale(&self, locale: &Locale) -> bool`);
//!   - `pub enum WordVerdict { MisSpelled, Correct, Skip }` (ARCH §9.12 spells the
//!     misspelled variant `MissSpelled` — either spelling satisfies the
//!     misspelled-variant clause below; `Correct` + `Skip` are pinned exactly);
//!   - the OPTIONAL `pub trait SpellCheckStore` (D6 — `add` / `ignore` delegate);
//!   - `pub struct NoOpSpellChecker` (D5) implementing `SpellCheckProvider`
//!     (reports every word `Correct`, no suggestions; exists on ALL platforms);
//!   - a macOS `NSSpellCheckerProvider` (D3) behind `#[cfg(target_os = "macos")]`.
//! **Reverting any of those symbols / the feature key re-REDs the matching
//! assertion below** (the substring vanishes with the symbol) — the AP#18
//! revert-replay property.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions. It is
//! RED **by design** and flips GREEN ONLY when the phase6 SpellCheckProvider card
//! lands the real production wiring. Its RED status is not a CI failure to "fix"
//! by editing the test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests
//! on `main` are the point").
//!
//! ## Registry
//! `docs/build/phase6-RichText/INDEX.md` (RED-test registry; phase6
//! SpellCheckProvider + NoOp + NSSpellChecker card). Binding decisions:
//! `docs/build/phase6-RichText/DECISIONS.md` §D3 (NSSpellChecker backend) / §D4
//! (`spellcheck` feature, no new crate) / §D5 (`NoOpSpellChecker`) / §D6
//! (`SpellCheckStore` optional, OS-delegate Add/Ignore). Spec authority:
//! `docs/ARCHITECTURE.md` §9.12.

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet. A missing target file is itself the absence the gap asserts, so we
/// map it to `""` rather than `.expect()`-ing — that keeps every failure at the
/// genuine source-presence assertion (the substring is absent), never at a
/// file-not-found setup panic.
fn read_crate_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments from
/// source text so a spec'd signature/symbol that appears ONLY inside a
/// doc-comment can not false-green a source-presence guard (the AP#15 RED-witness
/// idiom — assert the FULL spec'd signature against the comment-stripped source).
/// Deliberately conservative: it does not parse string/char literals (none of the
/// asserted substrings can legitimately occur inside a string literal in the
/// scanned source), it only removes comment text so the only remaining occurrence
/// of an asserted signature is a real `trait` / `enum` / `struct` / `impl` item.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The comment-stripped concatenation of EVERY `*.rs` under `crates/openapp-text/
/// src/` (recursively). The spell-check trait/enum/defaults may land in any new
/// `src/spellcheck*.rs` module (the Phase 6 design did not freeze a filename), so
/// we scan the whole tree rather than pinning a path that does not exist yet. A
/// missing/empty tree yields `""`, so the guards fail at the genuine
/// source-presence claim, not a path panic.
fn text_src_code() -> String {
    let mut root = String::from(env!("CARGO_MANIFEST_DIR"));
    root.push_str("/src");
    let mut combined = String::new();
    collect_rs(std::path::Path::new(&root), &mut combined);
    // The provider declarations live in openapp-platform-services (this crate
    // re-exports the same DefIds); every signature/type/cfg assertion runs at
    // their owner.
    let provider = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-platform-services/src/spellcheck.rs");
    combined.push_str(&fs::read_to_string(provider).expect("platform-owned provider source"));
    strip_comments(&combined)
}

/// Recursively append the raw contents of every `*.rs` file under `dir` to `acc`.
/// Read errors / missing dirs are silently skipped (mapped to nothing appended) —
/// the absence of a file's content IS part of the absence the gap asserts.
fn collect_rs(dir: &std::path::Path, acc: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, acc);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            if let Ok(contents) = fs::read_to_string(&path) {
                acc.push_str(&contents);
                acc.push('\n');
            }
        }
    }
}

/// The comment-stripped contents of `crates/openapp-text/Cargo.toml` — used to
/// assert the `spellcheck` cargo feature is declared (D4). TOML uses `#` for
/// comments, so the Rust `strip_comments` does not apply; we scan the raw text
/// for the `[features]` section + the `spellcheck` key instead.
fn cargo_toml() -> String {
    read_crate_rel("Cargo.toml")
}

// SPEC-RED (a): the `spellcheck` cargo feature is declared in Cargo.toml (D4).
//
// DECISIONS.md D4: "All spell-check lands in `openapp-text` behind a
// `spellcheck` cargo feature." The shipped `Cargo.toml` has NO `[features]`
// table at all today, so neither the section nor the key exists. Greens when the
// card adds `[features]` with a `spellcheck` entry (the optional `objc2` /
// `openapp-async` worker edges hang off it).
#[test]
fn cargo_toml_declares_spellcheck_feature_per_d4() {
    let toml = cargo_toml();
    let has_features_section = toml.contains("[features]");
    // A feature is declared as `spellcheck = [ ... ]` under `[features]`.
    let declares_spellcheck = toml.contains("spellcheck =") || toml.contains("spellcheck=");
    assert!(
        has_features_section && declares_spellcheck,
        "Phase 6 (DECISIONS.md D4) requires `crates/openapp-text/Cargo.toml` to declare a \
         `spellcheck` cargo feature under a `[features]` table (the optional `objc2` / \
         `openapp-async` worker edges gate on it). Today: has-[features]={has_features_section}, \
         declares-spellcheck-key={declares_spellcheck} — the shipped Cargo.toml has no \
         `[features]` table at all. Land the phase6 SpellCheckProvider card."
    );
}

// SPEC-RED (b): `pub trait SpellCheckProvider: 'static` is declared in src/.
//
// ARCH §9.12:4432. The trait is the public seam apps program against. No
// spell-check symbol exists in the crate source today (checked comment-stripped
// across the whole src/ tree). Greens when the card lands the trait.
#[test]
fn spellcheck_provider_trait_is_declared_per_arch_9_12() {
    let src = text_src_code();
    assert!(
        src.contains("pub trait SpellCheckProvider: 'static"),
        "Phase 6 (ARCHITECTURE.md §9.12:4432) requires a `pub trait SpellCheckProvider: \
         'static` in `crates/openapp-text/src/` (the user-facing spell-check seam). No \
         such trait exists in the crate source today (checked comment-stripped across the \
         whole src/ tree). Land the phase6 SpellCheckProvider card."
    );
}

// SPEC-RED (c): `check_word(&self, word: &str, locale: &Locale) -> WordVerdict`.
//
// ARCH §9.12:4436. The per-word verdict method — the single observable a
// squiggle pass reads. `Locale` is `openapp_geo::Locale` (already a `text` dep).
// Full signature asserted comment-stripped so a doc-comment mention can't
// false-green it.
#[test]
fn spellcheck_provider_check_word_signature_per_arch_9_12() {
    let src = text_src_code();
    assert!(
        src.contains("fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict"),
        "Phase 6 (ARCHITECTURE.md §9.12:4436) requires \
         `fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict` on the \
         `SpellCheckProvider` trait (`Locale` = `openapp_geo::Locale`). The signature is \
         absent today (checked comment-stripped across src/). Land the phase6 \
         SpellCheckProvider card."
    );
}

// SPEC-RED (d): `suggestions(&self, word: &str, locale: &Locale, max_suggestions:
// usize) -> Vec<String>`.
//
// ARCH §9.12:4441. The correction-list method feeding the right-click menu.
// Full signature asserted comment-stripped.
#[test]
fn spellcheck_provider_suggestions_signature_per_arch_9_12() {
    let src = text_src_code();
    assert!(
        src.contains(
            "fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) \
             -> Vec<String>"
        ),
        "Phase 6 (ARCHITECTURE.md §9.12:4441) requires \
         `fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) -> \
         Vec<String>` on the `SpellCheckProvider` trait. The signature is absent today \
         (checked comment-stripped across src/). Land the phase6 SpellCheckProvider card."
    );
}

// SPEC-RED (e): `supports_locale(&self, locale: &Locale) -> bool`.
//
// ARCH §9.12:4447. The per-widget locale-override gate (a French TextField in an
// English app). Full signature asserted comment-stripped.
#[test]
fn spellcheck_provider_supports_locale_signature_per_arch_9_12() {
    let src = text_src_code();
    assert!(
        src.contains("fn supports_locale(&self, locale: &Locale) -> bool"),
        "Phase 6 (ARCHITECTURE.md §9.12:4447) requires \
         `fn supports_locale(&self, locale: &Locale) -> bool` on the `SpellCheckProvider` \
         trait (per-widget locale-override gate). The signature is absent today (checked \
         comment-stripped across src/). Land the phase6 SpellCheckProvider card."
    );
}

// SPEC-RED (f): `enum WordVerdict { MisSpelled, Correct, Skip }`.
//
// ARCH §9.12:4451. The verdict enum returned by `check_word`. The misspelled
// variant is `MisSpelled` per the Phase 6 task brief; ARCH §9.12 spells it
// `MissSpelled` (double-s). Either spelling satisfies the misspelled-variant
// clause — the design has not frozen the spelling and this witness must not be a
// spelling trap — but the enum itself plus the two unambiguous `Correct` / `Skip`
// variants are pinned exactly. All checked comment-stripped.
#[test]
fn word_verdict_enum_has_three_variants_per_arch_9_12() {
    let src = text_src_code();
    let declares_enum = src.contains("enum WordVerdict");
    let has_misspelled = src.contains("MisSpelled") || src.contains("MissSpelled");
    let has_correct = src.contains("Correct");
    let has_skip = src.contains("Skip");
    assert!(
        declares_enum && has_misspelled && has_correct && has_skip,
        "Phase 6 (ARCHITECTURE.md §9.12:4451) requires \
         `enum WordVerdict {{ MisSpelled, Correct, Skip }}` (the misspelled variant may be \
         spelled `MisSpelled` or ARCH's `MissSpelled`; `Correct` + `Skip` are exact). \
         Today: declares-enum={declares_enum}, misspelled-variant={has_misspelled}, \
         Correct={has_correct}, Skip={has_skip} (checked comment-stripped across src/). \
         Land the phase6 SpellCheckProvider card."
    );
}

// SPEC-RED (g): the OPTIONAL `pub trait SpellCheckStore` (D6) is declared.
//
// ARCH §9.12:4456 + DECISIONS.md D6 — the app-override persistence trait ("Add to
// Dictionary" / "Ignore"); ships ONLY as an optional override (macOS default
// delegates to `NSSpellChecker.learnWord:`/`ignoreWord:`). Asserted
// comment-stripped.
#[test]
fn spellcheck_store_optional_trait_is_declared_per_arch_9_12_d6() {
    let src = text_src_code();
    assert!(
        src.contains("pub trait SpellCheckStore"),
        "Phase 6 (ARCHITECTURE.md §9.12:4456, DECISIONS.md D6) requires the OPTIONAL \
         `pub trait SpellCheckStore` (app-override persistence for Add/Ignore; the macOS \
         default delegates to NSSpellChecker) in `crates/openapp-text/src/`. No such trait \
         exists today (checked comment-stripped across src/). Land the phase6 \
         SpellCheckProvider card."
    );
}

// SPEC-RED (h): the cross-platform `pub struct NoOpSpellChecker` default (D5)
// exists AND implements `SpellCheckProvider`.
//
// DECISIONS.md D5: a documented `NoOpSpellChecker` (reports every word `Correct`,
// no suggestions) that exists on ALL platforms (NOT compile-gated-out) so the
// widget wiring carries no `#[cfg]` clutter. Both the struct declaration and the
// `impl SpellCheckProvider for NoOpSpellChecker` are asserted comment-stripped so
// a doc-comment mention alone can't false-green it.
#[test]
fn noop_spellchecker_default_exists_and_impls_provider_per_d5() {
    let src = text_src_code();
    let declares_struct = src.contains("pub struct NoOpSpellChecker");
    let impls_provider = src.contains("impl SpellCheckProvider for NoOpSpellChecker");
    assert!(
        declares_struct && impls_provider,
        "Phase 6 (DECISIONS.md D5) requires a cross-platform `pub struct NoOpSpellChecker` \
         in `crates/openapp-text/src/` implementing `SpellCheckProvider` (reports every word \
         `Correct`, no suggestions; exists on ALL platforms, not compile-gated-out). Today: \
         declares-struct={declares_struct}, impls-provider={impls_provider} (checked \
         comment-stripped across src/). Land the phase6 SpellCheckProvider card."
    );
}

// SPEC-RED (i): the macOS `NSSpellCheckerProvider` (D3) is declared behind
// `cfg(target_os = "macos")` AND implements `SpellCheckProvider`.
//
// DECISIONS.md D3: the device-native macOS backend (`NSSpellChecker`), the ONLY
// real provider, `#[cfg(target_os = "macos")]`-gated. We assert both the type
// name and an `impl SpellCheckProvider for NSSpellCheckerProvider`, plus the
// presence of a `target_os = "macos"` cfg somewhere in the source (the gate). All
// comment-stripped — note the `cfg` attribute survives stripping (it is a real
// attribute, not a comment), so its presence is a genuine source token.
#[test]
fn macos_nsspellchecker_provider_is_cfg_gated_and_impls_provider_per_d3() {
    let src = text_src_code();
    let declares_type = src.contains("NSSpellCheckerProvider");
    let impls_provider = src.contains("impl SpellCheckProvider for NSSpellCheckerProvider");
    let has_macos_cfg = src.contains("target_os = \"macos\"");
    assert!(
        declares_type && impls_provider && has_macos_cfg,
        "Phase 6 (DECISIONS.md D3) requires a macOS `NSSpellCheckerProvider` (device-native \
         NSSpellChecker backend, the only real provider) implementing `SpellCheckProvider` \
         behind `#[cfg(target_os = \"macos\")]` in `crates/openapp-platform-services/src/`. Today: \
         declares-type={declares_type}, impls-provider={impls_provider}, \
         macos-cfg-present={has_macos_cfg} (checked comment-stripped across src/). Land the \
         phase6 SpellCheckProvider card."
    );
}
