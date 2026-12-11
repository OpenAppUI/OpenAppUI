//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  COVERAGE SEAM (is_red = false) — RETARGETED ONTO PRODUCTION (p5i18n-18). ║
//! ║  The 30-case UAX #9 P2/P3 spec table below now drives the REAL re-exported║
//! ║  `openapp_i18n::bidi::paragraph_direction` (homed in `openapp_text::bidi` ║
//! ║  per R4). The local `LayoutDirection` mirror + the `mod uax9` reference scanner ║
//! ║  that stood in while the surface was greenfield are DELETED; the spec     ║
//! ║  table is what survives. Stays GREEN against the live fn; AP#18: reverting║
//! ║  the production scanner wiring (or the re-export) re-breaks it. The header ║
//! ║  narrative below documents the ORIGINAL greenfield rationale (historical).║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! # Witness for Phase5.0-i18n card **C6** (BiDi/RTL — paragraph direction)
//!
//! Entry **C6** of `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` (§8 cluster table,
//! line 247) and CRATES.md Crate-18 **test #6** (`docs/CRATES.md:3135`: "BiDi
//! paragraph direction per UAX #9 — 30 documented cases (LTR-only, RTL-only,
//! mixed with neutrals, LRO/RLO/PDF embeddings, isolated runs) match the
//! Unicode-published reference output"). This seam pins the **`LayoutDirection`
//! classification contract** that the public surface
//! `openapp_i18n::bidi::paragraph_direction(text: &str) -> LayoutDirection`
//! (`docs/CRATES.md:3078`) must satisfy, as a frozen reference table checked
//! GREEN today and retargeted onto the real scanner the instant it compiles.
//!
//! ## Why a coverage seam, not an INTENTIONAL-RED witness (is_red = false)
//!
//! The band-aid-immune observable is *"the `LayoutDirection` value returned by
//! `bidi::paragraph_direction(text)`"* for each of the 30 UAX-9 cases. But the
//! entire production path is greenfield and would fail to **COMPILE**, not fail
//! an assertion, which the doctrine (WORKFLOW_PLANNING_GUIDE.md § "RED tests on
//! main are the point" — a proxy/setup/compile error is NOT a right-reason RED)
//! forbids as a proxy RED:
//!   - `openapp_i18n::bidi` does not exist — `crates/openapp-i18n/src/lib.rs` is
//!     the 8-line Phase-0 placeholder (no `bidi` module, no re-export).
//!   - the `LayoutDirection` enum is undeclared anywhere in the workspace (re-grepped
//!     2026-06-11: no `enum LayoutDirection`, no `mod bidi`, no `paragraph_direction`
//!     in any crate — confirming the greenfield gap).
//!   - per **RD1** (DECISIONS.md / blast-radius §C6), the inference fn lands in
//!     `openapp-text` and `openapp-i18n` *re-exports* it as
//!     `openapp_i18n::bidi::paragraph_direction` to satisfy `docs/CRATES.md:3078`
//!     WITHOUT a forbidden Layer4→Layer3 edge — none of that plumbing exists yet.
//! A test `use`ing `openapp_i18n::bidi::paragraph_direction` therefore fails at
//! `E0432`/`E0433`, a setup/compile error — never a band-aid-immune behavioral
//! RED. Per the Coverage allowance this is `is_red = false`: a GREEN seam over a
//! **local UAX-9 P2/P3 reference scanner** (`mod uax9` below) that reproduces,
//! for every one of the 30 documented cases, the Unicode-published reference
//! classification, so the frozen `WITNESSED_CASES` spec table is executable
//! today.
//!
//! ## What this pins (band-aid-immune observable: the resolved `LayoutDirection`)
//!
//! A 30-case table spanning every axis the production first-strong (P2) scanner
//! + P3 resolution must get right — the categories named verbatim in
//! `docs/CRATES.md:3135`:
//!
//! - **LTR-only** — first strong char is `L` (or no strong char at all, which
//!   P3 also resolves LTR). Includes the empty string, neutrals-only, and
//!   European-number-only (`EN` is NOT a strong type for P2; "12345" → LTR by
//!   the no-strong-char fallback).
//! - **RTL-only** — first strong char is `R` (Hebrew, U+05D0…) or `AL` (Arabic,
//!   U+0627…). P3 maps both AL and R to RTL.
//! - **Mixed with neutrals** — the first STRONG char wins regardless of leading
//!   whitespace / punctuation / digits / combining marks; a leading run of
//!   neutrals then a Hebrew letter is RTL, a leading run of neutrals then an
//!   ASCII letter is LTR.
//! - **LRO/RLO/PDF embeddings** — the explicit override/embedding controls
//!   (U+202A LRE / U+202B RLE / U+202C PDF / U+202D LRO / U+202E RLO) are NOT
//!   strong types and DO NOT change P2's view of a character's type: P2 uses each
//!   character's **original** bidi class, so `RLO + 'A'` (U+202E U+0041) is
//!   **LTR** (the override would flip the *resolved level* of 'A' during
//!   reordering, but P2 sees 'A' as plain `L`). This is the highest-value
//!   band-aid-immunity row: a naive scanner that treats RLO as "make everything
//!   after it RTL" gets it wrong.
//! - **Isolated runs** — LRI/RLI/FSI (U+2066/67/68) open an isolate that P2
//!   **skips entirely** up to the matching PDI (U+2069); the strong chars INSIDE
//!   an isolate do not count. `RLI 'A' PDI 'alef'` (U+2067 A U+2069 U+05D0) is
//!   **RTL** because 'A' is hidden inside the isolate and the Hebrew alef after
//!   the PDI is the first *visible* strong char. Conversely `LRI 'alef' PDI 'A'`
//!   is **LTR**. Unmatched isolates skip to end-of-paragraph (so `RLI 'A'` with
//!   no PDI has no visible strong char → LTR fallback).
//!
//! ## Why this is mutation-resistant (band-aid-immunity — AP#15)
//!
//! The cases are chosen so that any plausible band-aid stub mis-classifies at
//! least one row — the table is "table-driven … any mutation of the scanner's
//! class handling flips at least one row" (blast-radius §C6 witness note):
//! - A stub that returns a constant `LayoutDirection` fails every row of the other
//!   class (the table carries both LTR and RTL outcomes).
//! - A stub that keys only on the FIRST char (ignoring neutral-skip) fails the
//!   `"  \u{05D0}"` (leading-spaces-then-Hebrew = RTL) and `"123\u{05D0}"` rows.
//! - A stub that treats `RLO`/`RLE` as "RTL from here" (override-affects-P2)
//!   fails `"\u{202E}A"` = LTR and `"\u{202B}A"` = LTR.
//! - A stub that does NOT skip isolate contents fails `RLI A PDI alef` (=RTL),
//!   `LRI alef PDI A` (=LTR), and the unmatched-isolate fallback row.
//! - A stub that maps `AL` to LTR (only handling Hebrew `R`, not Arabic `AL`)
//!   fails every Arabic row.
//! - A stub that treats European numbers (`EN`) as strong fails `"12345"` =LTR-
//!   by-fallback only incidentally, but fails `"\u{0660}\u{05D0}"` style intent —
//!   so the table pins digit-before-strong rows explicitly.
//! There is no shortcut that classifies all 30 documented cases without actually
//! implementing the UAX-9 P2 isolate-aware first-strong scan + P3 resolution —
//! which is exactly what the production scanner (RD1, `openapp-text`) does.
//!
//! ## The mutation that flips this seam RED (mutation-resistance contract)
//!
//! Any of these edits to the `uax9` reference scanner MUST turn this seam RED —
//! that is what makes it load-bearing, not tautological:
//!   1. Make `bidi_class` classify the RLO/RLE override codes as a strong type
//!      (or have the scan flip to RTL on seeing them) → the `"\u{202E}A"` /
//!      `"\u{202B}A"` = LTR rows fail.
//!   2. Drop the isolate-depth skip (count strong chars inside isolates) → the
//!      `RLI A PDI alef` (=RTL) and `LRI alef PDI A` (=LTR) rows fail.
//!   3. Map Arabic `AL` to LTR instead of RTL in P3 → every Arabic row fails.
//!   4. Stop on the first char without skipping leading neutrals → the
//!      leading-neutrals-then-strong rows fail.
//!   5. Treat `EN`/`AN` (numbers) as strong for P2 → the digit-prefixed rows that
//!      must defer to a later strong char fail.
//!   6. Return a constant `LayoutDirection` → the whole opposite-class half fails.
//!
//! ## Production hand-off (greenability — DECISIONS.md / BLAST §C6, card p5i18n-18)
//!
//! When card **p5i18n-18** lands the inference fn in `openapp-text` and
//! re-exports it as `openapp_i18n::bidi::paragraph_direction` (RD1), the maker
//! DELETES `mod uax9` + the local `LayoutDirection` mirror and retargets every case
//! onto the real path (the spec table — `WITNESSED_CASES` — is what SURVIVES;
//! the scanner here is scaffolding):
//!
//! ```ignore
//! // p5i18n-18 retarget (replaces the local UAX-9 model):
//! use openapp_i18n::bidi::{paragraph_direction};
//! for case in WITNESSED_CASES {
//!     let got = paragraph_direction(case.text);                  // the OBSERVABLE
//!     assert_eq!(got, case.expected, "case {:?}: {}", case.text, case.note);
//! }
//! ```
//!
//! `paragraph_direction` runs UAX-9 rule **P2** (isolate-aware first-strong
//! scan: skip everything between an isolate initiator and its matching PDI;
//! consider a character only at isolate-depth 0; use its ORIGINAL bidi class)
//! then rule **P3** (found `AL`|`R` → `LayoutDirection::Rtl`; otherwise → `LayoutDirection::
//! Ltr`). The returned `LayoutDirection` IS this seam's observable. The blast-radius
//! wiring (§C6 B1) then threads it into `TextStyle::direction` (Auto resolution)
//! → `build_skia_paragraph` `set_text_direction` → the P4.13 align thread, so the
//! pixel-level RTL acceptance is carried by the SEPARATE committed witness
//! `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` (workspace-tests).
//! THIS seam is the unit-level classification contract feeding that pixel gate.
//! If the production scanner disagrees with this table, THIS seam fails: that is
//! the AP#15 band-aid-immunity (it asserts the resolved `LayoutDirection`, never a
//! return-code / trace / `NextWake` proxy) and the greenability trace (the
//! planned P2/P3 mechanism reproduces exactly these cases, so it *can* green it).
//!
//! ### Unicode-version caveat the maker MUST honor (re-bless, do NOT delete)
//!
//! The bidi-class assignments below are stable Unicode properties (the bidi
//! class of `L`/`R`/`AL`/`EN`/`AN`/the format controls has not changed in modern
//! Unicode and the P2/P3 rules are frozen by UAX #9). If the production scanner
//! reads bidi classes from an ICU4X properties table whose Unicode rev ever
//! reassigns one of the sampled codepoints, the maker RE-BLESSES the affected
//! `expected` against the algorithm's ground truth — the seam stays, the case is
//! re-derived. Re-blessing to match the reference is NOT the AP#18 defect;
//! weakening an assertion (collapsing to "always LTR", dropping the override or
//! isolate cases) to dodge a wrong implementation IS, and the verifier catches it.
//!
//! ## DO NOT
//!
//! Do **NOT** `#[ignore]`, delete, weaken, or invert this seam. Do **NOT** drop
//! the LRO/RLO/PDF override rows or the isolate rows, collapse `AL` and `R`
//! handling, or reduce the case set below 30 — those are exactly the band-aids
//! the seam exists to forbid. Green it by making `bidi::paragraph_direction`
//! honor the table via the real UAX-9 P2/P3 scan. **AP#18 revert-replay**: once
//! re-pointed at production, reverting the scanner wiring (or the RD1 re-export)
//! must re-break this.
//!
//! ## Registry
//!
//! Phase index: `docs/build/Phase5.0-i18n/INDEX.md` (entry C6 / card p5i18n-18).
//! Design inputs: DECISIONS.md (RD1 — inference home in `openapp-text`,
//! re-exported via `openapp-i18n` to dodge the Layer4→Layer3 edge);
//! blast-radius `I18N_BUILDOUT_BLAST_RADIUS.md` (entry C6, line 247; §C6 B1
//! wiring). Gap: `crates/openapp-i18n/src/lib.rs` (8-line placeholder, no `bidi`
//! module) + the unwritten `openapp-text` inference fn. Companion carried
//! witness (the PIXEL gate this unit seam feeds):
//! `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` (openapp-workspace-tests).

// ───────────────────────────────────────────────────────────────────────────
// RETARGETED onto production (p5i18n-18).
//
// The local `LayoutDirection` mirror + the `mod uax9` reference scanner that stood in
// while the production surface was greenfield are now DELETED, and the spec table
// is re-pointed at the REAL re-exported production fn per this file's in-rustdoc
// recipe:
//
//     use openapp_i18n::bidi::{paragraph_direction};
//
// The 30-case `WITNESSED_CASES` table + every `#[test]` below are UNCHANGED — the
// table is what SURVIVES; the local scanner was scaffolding. The observable is
// now the `LayoutDirection` returned by the production `openapp_i18n::bidi::
// paragraph_direction` (re-exported from `openapp_text::bidi` per R4). AP#18: if
// the production scanner wiring is reverted, this seam re-breaks.
// ───────────────────────────────────────────────────────────────────────────
use openapp_i18n::bidi::paragraph_direction;

use openapp_geo::LayoutDirection;

/// One witnessed UAX-9 case: the input `text` and the Unicode-published
/// reference `LayoutDirection`. The production `bidi::paragraph_direction(text)` MUST
/// return `expected`. The local scanner stands in until p5i18n-18 retargets.
#[derive(Clone, Copy, Debug)]
struct WitnessedCase {
    /// The paragraph text (the production signature's only arg).
    text: &'static str,
    /// The UAX-9 P3 reference outcome.
    expected: LayoutDirection,
    /// Which documented axis this case exercises + why the outcome holds.
    note: &'static str,
}

// Sampled strong characters, named for readability of the table below.
//   Hebrew alef U+05D0 (R); Arabic alef U+0627 + beh U+0628 (AL).
const HE_ALEF: &str = "\u{05D0}"; // R — Hebrew
const AR_ALEF: &str = "\u{0627}"; // AL — Arabic
const AR_BEH: &str = "\u{0628}"; // AL — Arabic
                                 // Explicit embedding/override controls (NON-strong for P2).
const LRE: &str = "\u{202A}";
const RLE: &str = "\u{202B}";
const PDF: &str = "\u{202C}";
const LRO: &str = "\u{202D}";
const RLO: &str = "\u{202E}";
// Isolate controls.
const LRI: &str = "\u{2066}";
const RLI: &str = "\u{2067}";
const FSI: &str = "\u{2068}";
const PDI: &str = "\u{2069}";

/// The 30-case frozen spec table, grouped by the axes named in
/// `docs/CRATES.md:3135`. Every `expected` is the Unicode-published UAX-9 P2/P3
/// reference output; the maker re-blesses against the production scanner's
/// ground truth at execution time per the header caveat.
const WITNESSED_CASES: &[WitnessedCase] = &[
    // ── Axis A: LTR-only (first strong = L, or no strong → LTR fallback) ──────
    WitnessedCase {
        text: "hello",
        expected: LayoutDirection::Ltr,
        note: "A1 LTR-only: leading L 'h'",
    },
    WitnessedCase {
        text: "Hello, World!",
        expected: LayoutDirection::Ltr,
        note: "A2 LTR-only with trailing neutrals",
    },
    WitnessedCase {
        text: "",
        expected: LayoutDirection::Ltr,
        note: "A3 empty string: no strong char → P3 LTR fallback",
    },
    WitnessedCase {
        text: "   ",
        expected: LayoutDirection::Ltr,
        note: "A4 whitespace-only (WS neutrals): no strong → LTR",
    },
    WitnessedCase {
        text: "!@#$%",
        expected: LayoutDirection::Ltr,
        note: "A5 punctuation-only (ON neutrals): no strong → LTR",
    },
    WitnessedCase {
        text: "12345",
        expected: LayoutDirection::Ltr,
        note: "A6 digits-only (EN, NOT strong for P2): no strong → LTR",
    },
    WitnessedCase {
        text: "\u{0660}\u{0661}\u{0662}",
        expected: LayoutDirection::Ltr,
        note: "A7 Arabic-Indic digits-only (AN, NOT strong): no strong → LTR",
    },
    // ── Axis B: RTL-only (first strong = R or AL → RTL) ───────────────────────
    WitnessedCase {
        text: HE_ALEF,
        expected: LayoutDirection::Rtl,
        note: "B1 RTL-only: single Hebrew letter (R)",
    },
    WitnessedCase {
        text: "\u{05D0}\u{05E9}\u{05DC}\u{05D5}\u{05DD}",
        expected: LayoutDirection::Rtl,
        note: "B2 RTL-only: Hebrew word (shalom), leading R",
    },
    WitnessedCase {
        text: AR_ALEF,
        expected: LayoutDirection::Rtl,
        note: "B3 RTL-only: single Arabic letter (AL → Rtl)",
    },
    WitnessedCase {
        text: "\u{0627}\u{0644}\u{0633}\u{0644}\u{0627}\u{0645}",
        expected: LayoutDirection::Rtl,
        note: "B4 RTL-only: Arabic word (al-salam), leading AL",
    },
    WitnessedCase {
        text: "\u{0627}bc",
        expected: LayoutDirection::Rtl,
        note: "B5 leading AL then Latin: first strong is AL → Rtl",
    },
    // ── Axis C: mixed with neutrals (first STRONG wins, neutrals skipped) ─────
    WitnessedCase {
        text: "   hello",
        expected: LayoutDirection::Ltr,
        note: "C1 leading spaces then L → Ltr (neutrals skipped)",
    },
    WitnessedCase {
        text: "   \u{05D0}",
        expected: LayoutDirection::Rtl,
        note: "C2 leading spaces then R → Rtl (neutrals skipped, not first-char)",
    },
    WitnessedCase {
        text: "123 \u{05D0}",
        expected: LayoutDirection::Rtl,
        note: "C3 digits+space then R: EN not strong, R wins → Rtl",
    },
    WitnessedCase {
        text: "123 abc",
        expected: LayoutDirection::Ltr,
        note: "C4 digits+space then L: EN not strong, L wins → Ltr",
    },
    WitnessedCase {
        text: "!@# \u{0627}",
        expected: LayoutDirection::Rtl,
        note: "C5 punctuation then AL → Rtl (neutrals skipped)",
    },
    WitnessedCase {
        text: "(\u{05D0})",
        expected: LayoutDirection::Rtl,
        note: "C6 paren-wrapped Hebrew: leading ON neutral, then R → Rtl",
    },
    WitnessedCase {
        text: "A \u{05D0} B",
        expected: LayoutDirection::Ltr,
        note: "C7 mixed L…R…L: FIRST strong is L → Ltr (later R ignored)",
    },
    WitnessedCase {
        text: "\u{05D0} A \u{0628}",
        expected: LayoutDirection::Rtl,
        note: "C8 mixed R…L…AL: first strong is R → Rtl",
    },
    // ── Axis D: LRO/RLO/PDF embeddings (P2 uses ORIGINAL class; controls non-strong) ──
    WitnessedCase {
        text: "\u{202E}A",
        expected: LayoutDirection::Ltr,
        note: "D1 RLO then 'A': override does NOT flip P2; 'A'=L → Ltr (KEY band-aid-immunity)",
    },
    WitnessedCase {
        text: "\u{202B}A",
        expected: LayoutDirection::Ltr,
        note: "D2 RLE then 'A': embedding non-strong; 'A'=L → Ltr",
    },
    WitnessedCase {
        text: "\u{202D}\u{05D0}",
        expected: LayoutDirection::Rtl,
        note: "D3 LRO then Hebrew: override non-strong; R wins → Rtl",
    },
    WitnessedCase {
        text: "\u{202A}\u{0627}",
        expected: LayoutDirection::Rtl,
        note: "D4 LRE then Arabic: embedding non-strong; AL wins → Rtl",
    },
    WitnessedCase {
        text: "\u{202E}\u{202C}A",
        expected: LayoutDirection::Ltr,
        note: "D5 RLO PDF then 'A': controls non-strong; first strong 'A'=L → Ltr",
    },
    WitnessedCase {
        text: "\u{202B}\u{202C}\u{05D0}",
        expected: LayoutDirection::Rtl,
        note: "D6 RLE PDF then Hebrew: controls non-strong; R wins → Rtl",
    },
    // ── Axis E: isolated runs (LRI/RLI/FSI … PDI skipped entirely) ────────────
    WitnessedCase {
        text: "\u{2067}A\u{2069}\u{05D0}",
        expected: LayoutDirection::Rtl,
        note: "E1 RLI A PDI then Hebrew: 'A' hidden in isolate; R after PDI → Rtl",
    },
    WitnessedCase {
        text: "\u{2066}\u{05D0}\u{2069}A",
        expected: LayoutDirection::Ltr,
        note: "E2 LRI alef PDI then 'A': Hebrew hidden in isolate; L after PDI → Ltr",
    },
    WitnessedCase {
        text: "\u{2067}A",
        expected: LayoutDirection::Ltr,
        note:
            "E3 RLI 'A' unmatched (no PDI): isolate skips to end, no visible strong → LTR fallback",
    },
    WitnessedCase {
        text: "\u{2068}\u{2069}\u{0627}",
        expected: LayoutDirection::Rtl,
        note: "E4 FSI PDI (empty isolate) then Arabic: isolate empty; AL after PDI → Rtl",
    },
];

/// Classify a case through the production scanner (retargeted onto
/// `openapp_i18n::bidi::paragraph_direction` at p5i18n-18 — see header).
fn classify(case: &WitnessedCase) -> LayoutDirection {
    paragraph_direction(case.text)
}

#[test]
fn uax9_paragraph_direction_table_matches_reference_for_all_cases() {
    // The spec: each documented case classifies to its Unicode-published UAX-9
    // P3 outcome. At execution time (p5i18n-18) `classify` re-points at the real
    // `bidi::paragraph_direction(text)` — the table is unchanged; if production
    // disagrees, THIS fails (AP#15: the observable is the resolved `LayoutDirection`).
    for case in WITNESSED_CASES {
        let got = classify(case);
        assert_eq!(
            got, case.expected,
            "UAX-9 paragraph_direction({:?}) must be {:?} per the Unicode reference, got {:?}. \
             Case: {}",
            case.text, case.expected, got, case.note,
        );
    }
}

#[test]
fn table_covers_thirty_cases_and_every_documented_axis() {
    // Breadth is the band-aid-immunity (header + CRATES.md:3135 "30 documented
    // cases"): the table must carry ≥30 rows AND every axis named in the spec —
    // LTR-only, RTL-only, mixed-with-neutrals, LRO/RLO/PDF embeddings, isolated
    // runs — so no constant/first-char/override-naive/isolate-blind stub passes.
    // This guards the table itself from being silently shrunk to dodge a wrong impl.
    assert!(
        WITNESSED_CASES.len() >= 30,
        "the UAX-9 table must carry ≥30 documented cases (CRATES.md:3135); has {}",
        WITNESSED_CASES.len(),
    );
    // Both P3 outcomes are present (kills a constant-return stub).
    assert!(
        WITNESSED_CASES
            .iter()
            .any(|c| c.expected == LayoutDirection::Ltr),
        "the table must carry at least one Ltr case",
    );
    assert!(
        WITNESSED_CASES
            .iter()
            .any(|c| c.expected == LayoutDirection::Rtl),
        "the table must carry at least one Rtl case",
    );
    // Each documented axis is exercised (the axis prefix in the `note`).
    for axis in ["A", "B", "C", "D", "E"] {
        let prefix = axis.chars().next().unwrap();
        assert!(
            WITNESSED_CASES.iter().any(|c| c.note.starts_with(prefix)),
            "the table must exercise documented axis {axis:?} (note prefix {prefix:?})",
        );
    }
}

#[test]
fn override_controls_do_not_flip_p2_classification() {
    // Focused guard for the highest-value band-aid: the explicit
    // embedding/override controls (LRE/RLE/LRO/RLO/PDF) are NOT strong types and
    // do NOT change how P2 views a following character. `RLO + 'A'` is LTR (the
    // override would flip 'A's *resolved level* during reordering, but P2 reads
    // 'A' as plain L). A scanner that treats RLO/RLE as "RTL from here" fails here.
    assert_eq!(
        paragraph_direction(&format!("{RLO}A")),
        LayoutDirection::Ltr,
        "RLO (U+202E) then 'A' must be Ltr: P2 uses the ORIGINAL bidi class (L), the override does not flip it",
    );
    assert_eq!(
        paragraph_direction(&format!("{RLE}A")),
        LayoutDirection::Ltr,
        "RLE (U+202B) then 'A' must be Ltr: an embedding control is non-strong for P2",
    );
    assert_eq!(
        paragraph_direction(&format!("{LRO}{HE_ALEF}")),
        LayoutDirection::Rtl,
        "LRO (U+202D) then Hebrew must be Rtl: the override is non-strong; the R letter wins P2",
    );
    // PDF/embedding interleaving still resolves on the first ORIGINAL strong char.
    assert_eq!(
        paragraph_direction(&format!("{LRE}{PDF}{AR_BEH}")),
        LayoutDirection::Rtl,
        "LRE PDF then Arabic must be Rtl: controls non-strong, AL wins",
    );
}

#[test]
fn isolate_contents_are_skipped_in_first_strong_scan() {
    // Focused guard for the isolate-skip rule (UAX-9 P2): strong characters
    // BETWEEN an isolate initiator (LRI/RLI/FSI) and its matching PDI do NOT
    // count; the first strong char OUTSIDE any open isolate wins. A scanner that
    // does not track isolate depth fails here.
    assert_eq!(
        paragraph_direction(&format!("{RLI}A{PDI}{HE_ALEF}")),
        LayoutDirection::Rtl,
        "RLI 'A' PDI then Hebrew must be Rtl: the 'A' is hidden inside the isolate; the R after PDI is first visible strong",
    );
    assert_eq!(
        paragraph_direction(&format!("{LRI}{HE_ALEF}{PDI}A")),
        LayoutDirection::Ltr,
        "LRI Hebrew PDI then 'A' must be Ltr: the Hebrew is hidden inside the isolate; the L after PDI is first visible strong",
    );
    // Unmatched isolate skips to end-of-paragraph → no visible strong → LTR.
    assert_eq!(
        paragraph_direction(&format!("{RLI}{HE_ALEF}")),
        LayoutDirection::Ltr,
        "RLI Hebrew with NO matching PDI must be Ltr: the unmatched isolate skips to end, leaving no visible strong char (P3 fallback)",
    );
    // Nested isolates: inner strong chars stay hidden until depth returns to 0.
    assert_eq!(
        paragraph_direction(&format!("{RLI}{LRI}A{PDI}{HE_ALEF}{PDI}{AR_ALEF}")),
        LayoutDirection::Rtl,
        "nested isolates: both inner strong chars hidden until depth 0; the AL after the outer PDI wins → Rtl",
    );
    // FSI (First Strong Isolate, U+2068) is an isolate initiator too: its
    // contents are skipped exactly like LRI/RLI up to the matching PDI.
    assert_eq!(
        paragraph_direction(&format!("{FSI}A{PDI}{HE_ALEF}")),
        LayoutDirection::Rtl,
        "FSI 'A' PDI then Hebrew must be Rtl: FSI opens an isolate; the 'A' is hidden, R after PDI wins",
    );
}
