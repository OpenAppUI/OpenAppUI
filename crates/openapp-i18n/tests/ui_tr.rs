//! INTENTIONAL RED — C3 `tr!` proc-macro compile-outcome witnesses (W2 of the three-witness
//! lock; `trybuild` driver, the `ui_derive.rs` precedent).
//!
//! Card: Phase5.0-i18n C3 (new `crates/openapp-i18n-macros` member + macro-time `.ftl`
//! parse/validation + `openapp_i18n::tr` re-export; exec cards p5i18n-06/03b).
//! Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//! Gap: `crates/openapp-i18n-macros/` DOES NOT EXIST (re-derived on `main`;
//! I18N_BUILDOUT_BLAST_RADIUS.md:1.1 / :53 "the spec'd proc-macro sub-crate
//! `openapp-i18n-macros` does not exist at all"); `crates/openapp-i18n/src/lib.rs:1-8` (the
//! 8-line Phase-0 placeholder) has no `pub use openapp_i18n_macros::tr` re-export
//! (CRATES.md:3082); the workspace `tr!` macro genuinely does not happen (CRATES.md:3136
//! test #7).
//!
//! ── EXPECTED TO FAIL until Phase5.0-i18n C3 (p5i18n-06 member/macro + p5i18n-07 snapshots) ──
//!
//! THE THREE-WITNESS LOCK (forced by the proc-macro compile-order constraint, NOT a weakening of
//! rigor; see the W1 banner in `spec_red_p5i18n_c3_tr_macro_member.rs`):
//!   • W1 = source-presence scaffold (`spec_red_p5i18n_c3_tr_macro_member.rs`) — the sole
//!     planning-time-RUNNABLE RED (compiles today; reads on-disk artifacts).
//!   • W2 = THIS FILE — the `trybuild` driver: the REAL rustc compiles a `t.pass` fixture
//!     (a valid `tr!("welcome", name = ...)` against the fixture catalog) and two `t.compile_fail`
//!     fixtures (unknown key; arg-set mismatch) whose pinned `.stderr` snapshots hold the
//!     DD-C3-1 span-pointed validation diagnostics.
//!   • W3 = the runtime round-trip through the installed `Translator` (C2's witnesses + C8).
//!
//! WHY THIS IS A `trybuild` DRIVER, NOT AN INLINE `tr!` CALL (the `ui_derive.rs` precedent): the
//! observable is a REAL COMPILER OUTCOME, never a return-value/trace/bool the macro sets —
//!   • the `t.pass` fixture COMPILES iff the macro expands genuinely validated, type-checking Rust;
//!   • each `t.compile_fail` fixture FAILS with the EXACT pinned `.stderr` `trybuild` writes from
//!     the real rustc stderr — so the snapshots are real-compiler-emitted, not hand-asserted text
//!     (`TRYBUILD=overwrite` regenerates them after a deliberate change).
//! This is band-aid-immune BOTH directions: a stub macro that returns the key and skips `.ftl`
//! validation greens the pass fixture but can NEVER produce the unknown-key / arg-mismatch
//! compile failures (so it fails W2.fail-1/2); a macro that always errors fails the pass fixture.
//! Only a macro that genuinely parses the bundle (key set + each message's `{ $var }` reference
//! set) and emits `syn::Error::new(span, ..).to_compile_error()` at the call-site span satisfies
//! all three legs.
//!
//! WHY RED AT HEAD (the planning-time compile-gap, per CAVEAT DD-C3-6):
//!   This planning step is creation-only (WORKFLOW_PLANNING_GUIDE.md § "Planning-only: no
//!   production edits"), so it does NOT add the one crate-local `trybuild = "1"` dev-dep this
//!   driver needs, NOR does it create the `openapp-i18n-macros` member the fixtures import. At
//!   HEAD this test therefore fails to COMPILE — `use trybuild;` is unresolved (E0432/E0463) and,
//!   were it linked, the three fixtures would each fail with `cannot find macro `tr` in this
//!   scope` (the macro does not exist), NOT the documented validation diagnostic. THAT
//!   COMPILE-GAP IS THE DEBT THIS GATE TRACKS: the entire member → macro-time `.ftl` parse →
//!   span-pointed-error → re-export seam is unbuilt. This mirrors the established sibling
//!   precedent (`spec_i18n_c2_translator_install_and_conformance.rs`, whose dev-deps are likewise
//!   "intentionally NOT added by this planning step") and the `p5m-21` `ui_derive.rs` template.
//!
//!   p5i18n-07 (exec) flips this to GREEN by, in ONE land: (i) adding the crate-local
//!   `trybuild = "1"` line to `crates/openapp-i18n/Cargo.toml [dev-dependencies]` (precedent:
//!   `crates/openapp-model/Cargo.toml:60`, `crates/openapp-widget/Cargo.toml:173`); (ii) capturing
//!   the two `.stderr` snapshots from the real rustc against the landed macro (p5m-21 precedent:
//!   the maker pins the snapshots at exec, `TRYBUILD=overwrite`). p5i18n-06 must already have
//!   landed the member + macro core + `pub use openapp_i18n_macros::tr` re-export (W1's GREEN
//!   condition) so the fixtures resolve `openapp_i18n::tr!`.
//!
//! WHAT THE FIXTURES OBSERVE (genuine downstream, band-aid-immune — AP#15):
//!   • `ui_tr/tr_welcome_pass.rs` — `tr!("welcome", name = ...)` against the fixture catalog
//!     `tests/fixtures/i18n/en-US/app.ftl` (key present, arg set matches its `{ $name }` ref set)
//!     COMPILES and the resolved `Cow<str>` is bound + read.
//!   • `ui_tr/tr_unknown_key_fail.rs` — `tr!("welcome-misspelled")` (no such key in the bundle)
//!     FAILS with a span-pointed unknown-key error at the key literal.
//!   • `ui_tr/tr_arg_mismatch_fail.rs` — `tr!("welcome", greeting = ...)` (key exists; arg set
//!     `{ greeting }` ≠ the message's `{ name }` ref set) FAILS with a span-pointed error at the
//!     offending arg ident — proving the macro read the bundle's VARIABLE signature, not merely
//!     that the key exists.
//!
//! GREENS ON: p5i18n-06 (member + macro-time `.ftl` parse making the pass fixture compile) +
//! p5i18n-07 (the `trybuild` dev-dep line + the validation diagnostics matching the pinned
//! snapshots). The fixture catalog + the `OPENAPP_I18N_DIR` override below are the C3-scoped
//! drivers; the workspace `i18n/` catalog dir (C8) is NOT consumed (these fixtures use the
//! override).
//!
//! AP#18 REVERT-REPLAY: once C3 greens this, reverting the macro's `.ftl` key/arg validation
//! (emitting a constant/the key for any input) must re-RED the two `compile_fail` legs (no
//! span-pointed diagnostic → snapshot mismatch); reverting the member or the `pub use …::tr`
//! re-export must re-RED the pass leg (`tr!` unresolved). Greenability is structural: the planned
//! `openapp_i18n::tr!` re-export → `openapp-i18n-macros` macro-time parse → `syn::Error` path
//! terminates exactly in the real-compiler outcomes these fixtures pin.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert the assertions (do NOT
//! delete the fixtures, do NOT replace `compile_fail` with `pass`). It is an intentional RED
//! acceptance gate on `main` and STAYS RED until C3 lands the real wiring; its RED status is NOT
//! a CI failure to "fix" by editing the test (see docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED
//! tests on main are the point").

#[test]
fn tr_macro_compile_outcomes() {
    // The macro discovers the i18n root from `OPENAPP_I18N_DIR` (I18N.md:62 "configurable";
    // DECISIONS.md Q6 step 1). Point it at the crate-local fixture catalog so the fixtures
    // resolve against `tests/fixtures/i18n/en-US/app.ftl` rather than the (C8-owned, not-yet-
    // existent) workspace `i18n/` directory. Set before `trybuild` shells out to rustc so the
    // child compiles see it.
    let fixture_root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/i18n");
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_I18N_DIR", fixture_root) };

    let t = trybuild::TestCases::new();

    // W2.pass — a valid `tr!("welcome", name = ...)` (key present, arg set matches) compiles.
    t.pass("tests/ui_tr/tr_welcome_pass.rs");

    // W2.fail-1 — an unknown key is rejected with the span-pointed unknown-key diagnostic.
    t.compile_fail("tests/ui_tr/tr_unknown_key_fail.rs");

    // W2.fail-2 — a mismatched named-arg set is rejected with the span-pointed arg diagnostic.
    t.compile_fail("tests/ui_tr/tr_arg_mismatch_fail.rs");

    // W2.pass-2 (.ftl-type-aware, numeric) — `tr!("items-count", count = 1i64)` compiles: the
    // `$count` plural selector is classified NUMERIC so the expansion emits `set_number`, which
    // accepts the sealed-`ArgNumber` `i64`.
    t.pass("tests/ui_tr/tr_plural_numeric_pass.rs");

    // W2.fail-3 (.ftl-type-aware, wrong type) — `tr!("items-count", count = "5")` supplies a
    // `&str` where the macro emits `set_number` (numeric-classified plural selector); rustc
    // rejects it via the sealed `ArgNumber` bound (`&str: ArgNumber` not satisfied) — the
    // DD-C3-2 arg-TYPE check, band-aid-immune (a `set_str` stub would COMPILE this).
    t.compile_fail("tests/ui_tr/tr_plural_wrong_type_fail.rs");
}

/// Card `w5-120b` — a message that passes an OPTION to `NUMBER()` is refused where a
/// `tr!` names it (the runtime would print "NUMBER()" and log nothing), and ONLY
/// there: a `tr!` naming a sound message of the same bundle compiles. Its own
/// fixture root (`tests/fixtures/i18n_number_options`) — nextest runs this in its
/// own process, so the root does not leak into `tr_macro_compile_outcomes`.
#[test]
fn tr_refuses_an_option_on_number() {
    let fixture_root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/i18n_number_options"
    );
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_I18N_DIR", fixture_root) };
    let t = trybuild::TestCases::new();
    t.pass("tests/ui_tr/tr_number_plain_pass.rs");
    t.compile_fail("tests/ui_tr/tr_number_option_fail.rs");
}
