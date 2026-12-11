//! INTENTIONAL RED — Phase 6.3 (Pickers + Visual Controls) FontPicker font-source seam.
//!
//! EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-09 (font-enum-query)
//! lands `crates/openapp-text/src/font_enum.rs`'s
//! `pub fn available_font_families() -> Vec<String>` (wrapping
//! `skia_safe::FontMgr::new().family_names()`, deduped + sorted) + the `lib.rs`
//! re-export `pub use font_enum::available_font_families;`.
//!
//! ## Gap (file:line)
//! No production symbol enumerates the host font families today. Re-derived on
//! `main` (commit b6253acc, 2026-06-22):
//!   - `grep -rn 'available_font_families' crates/` returns ZERO hits — the
//!     function does not exist in any crate;
//!   - `crates/openapp-text/src/` (lib.rs:108-118 module list) has no
//!     `font_enum` module; `font_collection.rs` exposes `FontCollection`
//!     (register/fallback-chain) but nothing that *lists* the host families;
//!   - `crates/openapp-text/src/lib.rs:206-225` (the P2.3/P2.4 re-export block)
//!     re-exports `FontCollection` / `FontFallbackChain` / `TextLayoutEngine`
//!     etc. but NO font-enumeration entry point.
//! The FontPicker widget (phase6.3 catalog entry "font-picker") needs the live
//! list of installed family names to populate its menu; that list has no
//! production source yet.
//!
//! ## Why this is RED (band-aid-immune, AP#15)
//! This drives the **production** path — it calls
//! `openapp_text::available_font_families()` directly (the exact symbol the
//! FontPicker will consume), then asserts the returned set against an
//! INDEPENDENT live oracle: a *fresh* `skia_safe::FontMgr::new()` whose
//! `family_names()` are deduped + sorted by the test itself. The two must be
//! EQUAL.
//!   - A hardcoded-stub implementation (`vec!["Helvetica".into(), ...]`) FAILS
//!     the equality oracle — it diverges from whatever the live FontMgr reports
//!     on this host. So the only way to green it is to genuinely enumerate the
//!     live font manager, which is the spec'd behavior.
//!   - Non-existence: the symbol is absent today, so the call site does not yet
//!     resolve. The RED is genuine-by-non-existence AT THE PRODUCTION CALL SITE
//!     (this is the established greenfield-API witness shape — the assertion is a
//!     real observable, the oracle is the live FontMgr, and there is no
//!     return-value/trace/NextWake proxy). When the symbol lands but the impl is
//!     a stub, the equality oracle is what keeps it RED.
//!
//! ## Fontless-host guard (cov_font_collection.rs skip pattern)
//! A genuinely fontless host (non-macOS CI with no families installed) cannot
//! distinguish a correct empty list from a broken one, so — mirroring
//! `tests/cov_font_collection.rs`'s host-font skip pattern — the non-empty
//! assertion is gated on the live oracle reporting `count_families() > 0`. When
//! the fresh FontMgr reports zero families, the non-empty leg skips-returns. The
//! set-equality leg always runs (an empty production list MUST still equal the
//! empty oracle set on a truly fontless host — divergence there is still a
//! genuine failure).
//!
//! ## Production mechanism it greens on (AP#18 revert-replay)
//! Card p63-09 greens this by landing:
//!   - `crates/openapp-text/src/font_enum.rs` with
//!     `pub fn available_font_families() -> Vec<String>` that calls
//!     `skia_safe::FontMgr::new().family_names()`, collects, dedups, and sorts;
//!   - `crates/openapp-text/src/lib.rs`: `pub mod font_enum;` +
//!     `pub use font_enum::available_font_families;`.
//! **Reverting the module / the re-export re-REDs this witness** (the
//! `openapp_text::available_font_families` path stops resolving — the symbol
//! vanishes). That is the AP#18 revert-replay property.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions. It is
//! RED **by design** and flips GREEN ONLY when card p63-09 lands the real
//! production wiring. Its RED status is not a CI failure to "fix" by editing the
//! test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point").
//!
//! ## Registry
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! phase6.3 font-picker / card p63-09).

/// The independent live oracle: the deduped + sorted set of family names a
/// *fresh* `skia_safe::FontMgr` reports on this host. This is computed entirely
/// outside the production path — a band-aided / hardcoded
/// `available_font_families` cannot match it (it would have to hardcode exactly
/// this host's live font set, which is impossible to do statically and is itself
/// the spec'd behavior). Returns `(families, raw_count)` where `raw_count` is the
/// FontMgr's `count_families()` BEFORE dedup, used by the fontless-host skip
/// guard.
fn oracle_family_set() -> (Vec<String>, usize) {
    let mgr = skia_safe::FontMgr::new();
    let raw_count = mgr.count_families();
    let mut families: Vec<String> = mgr.family_names().collect();
    families.sort();
    families.dedup();
    (families, raw_count)
}

/// **Set-equality oracle (always runs).** The production
/// `available_font_families()` must return EXACTLY the family set an independent
/// fresh `FontMgr` reports (deduped + sorted). A hardcoded-stub impl diverges
/// from the live set and FAILS here; a genuine wrap of `FontMgr::family_names()`
/// matches.
#[test]
fn available_font_families_equals_live_fontmgr_set() {
    // Production path under test — the exact symbol the FontPicker consumes.
    let mut produced = openapp_text::available_font_families();
    // Normalize the production list the same way the oracle is normalized, so the
    // comparison is over SETS, not over the impl's chosen ordering/duplication.
    // (The spec'd impl already dedups + sorts; this keeps the witness robust to a
    // correct-but-unsorted variant while still failing a stub, whose CONTENTS
    // differ from the live set regardless of ordering.)
    produced.sort();
    produced.dedup();

    let (oracle, _raw) = oracle_family_set();

    assert_eq!(
        produced,
        oracle,
        "openapp_text::available_font_families() must return exactly the live \
         host font family set (deduped + sorted) that a fresh \
         skia_safe::FontMgr reports. Produced {} families, oracle reports {}. A \
         hardcoded-stub impl diverges from the live FontMgr set — land card \
         p63-09 (font_enum.rs wrapping FontMgr::new().family_names()).",
        produced.len(),
        oracle.len()
    );
}

/// **Non-empty oracle (skips on a fontless host).** When the live FontMgr
/// reports `count_families() > 0` (the normal macOS / fonts-installed case), the
/// production `available_font_families()` MUST be non-empty. On a genuinely
/// fontless host (oracle `count_families() == 0`) this skip-returns, mirroring
/// the `cov_font_collection.rs` host-font skip pattern — an empty list there is
/// correct, not a defect, and is still pinned by the set-equality test above.
#[test]
fn available_font_families_non_empty_when_host_has_fonts() {
    let (oracle, raw_count) = oracle_family_set();

    if raw_count == 0 || oracle.is_empty() {
        eprintln!(
            "skipping non-empty assertion: fresh skia_safe::FontMgr reports no \
             font families (raw_count={raw_count}, deduped={}) — fontless / \
             non-macOS CI host. The set-equality witness still pins the empty \
             case.",
            oracle.len()
        );
        return;
    }

    // Production path under test.
    let produced = openapp_text::available_font_families();

    assert!(
        !produced.is_empty(),
        "openapp_text::available_font_families() must be non-empty when the host \
         has fonts (a fresh skia_safe::FontMgr reports {raw_count} families). \
         Got an empty Vec — land card p63-09 (font_enum.rs wrapping \
         FontMgr::new().family_names())."
    );
}
