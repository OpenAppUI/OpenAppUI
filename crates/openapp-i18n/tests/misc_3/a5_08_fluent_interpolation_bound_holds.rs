//! audit-2026-09 A5-08 WITNESS — the Fluent interpolation bound HOLDS in
//! `fluent-bundle` (the dependency), so a hostile / buggy `.ftl` cannot drive
//! unbounded expansion, a stack overflow, or a hang through `translate`.
//!
//! WHAT THE DOC CLAIMS (and why this witness exists): `docs/SECURITY.md` §2.2
//! (L105) + §4.1 assert that `tr!` "rejects expansion >32 levels deep at
//! runtime" (a "32 levels deep, 64KB output" cap enforced "at the macro
//! layer"). NO such 32-level guard exists in `openapp-i18n` or
//! `openapp-i18n-macros` — the audit (A5-08) confirmed this by grep. The audit
//! maker's judgment (recorded in the wave-2 report): the interpolation bound
//! belongs in `fluent-bundle`, and it HOLDS there — so no redundant openapp-side
//! depth guard is warranted; the DOC is what must be corrected (via the
//! SECURITY-docs PR channel). This witness PROVES the dependency bound holds, so
//! the corrected doc's claim ("bounded by fluent-bundle's MAX_PLACEABLES + cyclic
//! reference detection") stays true and a future `fluent` upgrade that regressed
//! the bound would be CAUGHT here.
//!
//! THE ACTUAL BOUND (empirically, fluent-bundle 0.16):
//!   - a CYCLIC message reference (`a = { a }`) is detected and rendered as the
//!     literal `{ a }` — the resolver does not recurse forever;
//!   - a DEEP linear chain (50 levels, > the doc's claimed 32) and an
//!     EXPONENTIAL doubling chain (40 levels → 2^40 if unbounded) are both
//!     bounded by fluent's `MAX_PLACEABLES` (100 placeable resolutions per
//!     `format_pattern`) to a tiny output — NOT 2^40 bytes, NOT a hang.
//!
//! Band-aid-immune observable (AP#15): the REAL resolved-string LENGTH from
//! `Translator::translate` over pathological catalogs — a bounded, tiny length
//! is the proof the expansion was capped (an unbounded resolver would OOM /
//! hang / stack-overflow and this test would never complete). NOT a flag, NOT a
//! return code. Process survival (the test finishing) is itself part of the
//! observable.
//!
//! No production hunk backs this witness — A5-08's resolution is "the guard
//! belongs in fluent (proven here) + the doc is wrong (PR)", so there is no
//! AP#18 revert-replay: it is a GREEN dependency-invariant / regression seam.

use openapp_i18n::{FluentTranslator, TranslationArgs, Translator};

/// A generous ceiling: every pathological catalog below must resolve to LESS
/// than this. The real outputs are ~16–210 bytes; an UNBOUNDED resolver would
/// blow far past this (the 40-level exponential alone is 2^40 placeables), so
/// this bound is the anti-DoS assertion — not a tight equality on fluent's
/// exact `MAX_PLACEABLES` arithmetic (which is derived, not the invariant).
const BOUNDED_CEILING: usize = 8 * 1024;

#[test]
fn cyclic_reference_is_detected_not_infinitely_expanded() {
    let args = TranslationArgs::new();
    // `loopy` references itself: an unbounded resolver would recurse forever.
    let t = FluentTranslator::from_test_catalogs(&[("en-US", "loopy = pre { loopy } post")]);
    let out = t.translate("loopy", &args);
    assert!(
        out.len() < BOUNDED_CEILING,
        "a self-referential message must be bounded (fluent detects the cycle), \
         got {} bytes",
        out.len()
    );
    // The cycle is broken by rendering the offending reference literally rather
    // than recursing — the resolved text still carries the surrounding literal.
    assert!(
        out.contains("pre") && out.contains("post"),
        "the non-cyclic literal parts must still resolve; got {out:?}"
    );
}

#[test]
fn deep_linear_chain_beyond_32_levels_is_bounded() {
    let args = TranslationArgs::new();
    // 50 levels deep — well past the doc's claimed 32-level cap. `k0` → `k1` →
    // … → `k50 = END`, each wrapping the next in `<{ ... }>`.
    let mut src = String::new();
    for i in 0..50 {
        src.push_str(&format!("k{i} = <{{ k{} }}>\n", i + 1));
    }
    src.push_str("k50 = END\n");
    let t = FluentTranslator::from_test_catalogs(&[("en-US", &src)]);
    let out = t.translate("k0", &args);
    assert!(
        out.len() < BOUNDED_CEILING,
        "a 50-deep reference chain must be bounded by fluent's MAX_PLACEABLES, \
         got {} bytes",
        out.len()
    );
}

#[test]
fn exponential_doubling_chain_is_bounded_not_2_pow_n() {
    let args = TranslationArgs::new();
    // 40 levels of doubling: `e0 = {e1}{e1}`, `e1 = {e2}{e2}`, … Unbounded, this
    // is 2^40 (~10^12) placeable resolutions — an instant OOM/hang. fluent's
    // MAX_PLACEABLES caps it at a tiny output; the test COMPLETING + the small
    // length together are the anti-DoS proof.
    let mut src = String::new();
    for i in 0..40 {
        src.push_str(&format!("e{i} = {{ e{} }}{{ e{} }}\n", i + 1, i + 1));
    }
    src.push_str("e40 = X\n");
    let t = FluentTranslator::from_test_catalogs(&[("en-US", &src)]);
    let out = t.translate("e0", &args);
    assert!(
        out.len() < BOUNDED_CEILING,
        "a 40-level exponential-doubling chain must be capped by fluent's \
         MAX_PLACEABLES (not 2^40 bytes), got {} bytes",
        out.len()
    );
}
