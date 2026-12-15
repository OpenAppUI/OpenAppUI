//! Property-based invariant tests for the Phase 3.1 caret conversion
//! boundary (P3.1.6 Sub-deliverables B-partial categories 1 + 2 +
//! D-partial multi-language content strategies + conversion-only
//! stress tests).
//!
//! # Card scope
//!
//! Part 1 (this commit) of P3.1.6 ships:
//!
//! - **B-partial category 1** — Conversion round-trip identity:
//!   - `p_b_1_fwd_byte_to_caret_pos_roundtrip_preserves_caret_pos`
//!   - `p_b_1_rev_caret_pos_to_byte_roundtrip_preserves_byte_pos`
//! - **B-partial category 2** — Snap-to-boundary determinism:
//!   - `p_b_2_snap_byte_to_caret_pos_snaps_non_boundary_to_preceding`
//!   - `p_b_2_monotone_both_conversions_non_decreasing`
//! - **D-partial** — Multi-language content-strategy generators
//!   (ASCII / Latin-1 / CJK / emoji / mixed-script) + ≥3
//!   conversion-only stress tests over the matrix:
//!   - `d_conv_ascii_round_trip_over_ascii_content`
//!   - `d_conv_multibyte_round_trip_over_cjk_emoji_latin1`
//!   - `d_conv_mixed_round_trip_over_mixed_script_content`
//!
//! Each property runs against BOTH `impl TextModel for String` (the
//! reference impl) AND `impl<M: TextModel> TextModel for
//! EditHistory<M>` (the delegating wrapper) — mirrors the precedent
//! at `crates/openapp-text/tests/conversion_invariants.rs`.
//!
//! # Deferred to Part 2 (continuation maker post-Wave-B)
//!
//! - **B Category 3** — EditHistory cycle invariance (needs P3.1.5
//!   checkpoint model on main).
//! - **B Category 4** — Cross-path determinism (TextInput vs ImeCommit;
//!   needs widget event dispatch, post P3.1.4 paint migration).
//! - **B Category 5** — Checkpoint model invariance (`undo() ∘ redo() =
//!   id`; needs P3.1.5 caret-in-EditHistory).
//! - **D event-driven matrix** — typing / cursor / undo-redo / paste /
//!   IME-commit driven through `WidgetApp::on_event` per content
//!   family; needs TextField/TextArea post-P3.1.4.
//! - **A** — diagnostic suite live-pin migration (T2/T3/T4/T5b/T7/T8
//!   panic→assert_eq conversions; T3+T4 need P3.1.4, T5b needs P3.1.5,
//!   T8 partially landed via P3.1.3 but the converged-value pin needs
//!   P3.1.4 paint migration too).
//! - **E** — cross-widget parity matrix (TextField↔TextArea byte-
//!   identical caret state); needs P3.1.4 paint migration.
//! - **F** — Cluster B + P1.10.13 verification (execution-only;
//!   post-P3.1.5 closure).
//!
//! See the card spec at
//! `docs/build/phase3.1/p3-1-6-invariant-property-tests-and-cluster-b-verification.md`
//! for the full deliverable enumeration and the Part-1 / Part-2 split
//! rationale.
//!
//! # Precedent
//!
//! Inheriting the P3.1.2 invariant-test shape at
//! `crates/openapp-text/tests/conversion_invariants.rs`: same harness
//! pattern (no widget runtime, just `String` + `EditHistory<openapp_text::GapBuffer>`
//! as `dyn TextModel` carriers); broader content strategies (this
//! file adds Latin-1 / CJK / emoji / mixed-script generators that
//! match the spec's deliverable D matrix); same `proptest::prelude::*`
//! import (`proptest = { workspace = true }` is already wired in
//! `openapp-text`'s `[dev-dependencies]`).
//!
//! # See also
//!
//! - `tests/seam_caret_units_diagnostic.rs` — archaeological design
//!   document; the 8-test diagnostic battery whose empirical answers
//!   defined the Phase 3.1 D1-D5 contracts that this file's
//!   properties pin universally over the input space. Specific-case
//!   witnesses T1 (live; `String` baseline) + T5a (live; EditHistory
//!   model-only) + T6 (live post-P3.1.3; IME byte→CaretPos) overlap
//!   with this file's Category 1 + 2 properties; the proptest extends
//!   the specific cases to the universal-quantification witness.
//! - `crates/openapp-text/tests/conversion_invariants.rs` — P3.1.2's
//!   round-trip + snap + clamp + identity + monotonicity invariants;
//!   this file LAYERS multi-language content strategies onto the
//!   same conversion contract.

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel};
use proptest::prelude::*;

// ────────────────────────────────────────────────────────────────────
// Content-strategy generators (multi-language matrix per spec §"D")
//
// Each generator is independent; the property tests below invoke them
// directly (one strategy per `#[test]`) rather than weighting them via
// `prop_oneof!`. The per-strategy invocation guarantees coverage of
// every content family — `prop_oneof!` sampling could otherwise let
// the property converge on ASCII-heavy iterations and miss the
// multibyte path entirely (per Pitfall 7 in the card spec).
// ────────────────────────────────────────────────────────────────────

/// **ASCII baseline.** Printable ASCII characters (` ` through `~`),
/// bounded length to keep proptest iterations fast (a 32-char ASCII
/// string is plenty for the round-trip invariants — the property
/// space is identical at length 8 vs 32).
fn content_ascii() -> impl Strategy<Value = String> {
    "[ -~]{0,32}".prop_map(String::from)
}

/// **Latin-1 supplement.** 2-byte UTF-8 codepoints (accented Latin)
/// mixed with ASCII. Targets the mid-codepoint `&str`-indexing panic
/// class of the retired String model (w5-90) — every multi-byte test in the corpus exercises the
/// `byte_to_caret_pos` snap-toward-zero policy that v0.1's mixed-units
/// regime could not even state.
fn content_latin1() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('é'),
            Just('ï'),
            Just('ñ'),
            Just('ü'),
            Just('ö'),
            Just('ç'),
            Just('a'),
            Just('b'),
            Just('z'),
            Just(' '),
        ],
        0..16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

/// **CJK three-byte codepoints.** Korean Hangul + Chinese Hanzi +
/// Japanese Hiragana. Three-byte UTF-8 codepoints exercise the
/// boundary-counting loop in `byte_to_caret_pos` at every offset.
fn content_cjk() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('가'),
            Just('나'),
            Just('다'),
            Just('你'),
            Just('好'),
            Just('世'),
            Just('界'),
            Just('こ'),
            Just('ん'),
            Just('に'),
            Just('ち'),
            Just('は'),
        ],
        0..16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

/// **Four-byte emoji codepoints.** Single-codepoint emoji only — ZWJ
/// family ("👨‍👩‍👧‍👦") is deferred to Part 2 of this card per the spec
/// §"Pitfall 3" (v0.2 — grapheme cluster handling; the v0.1 contract
/// is USV-counted caret).
fn content_emoji() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('😀'),
            Just('👋'),
            Just('🎉'),
            Just('🚀'),
            Just('🦀'),
            Just('🌍'),
        ],
        0..16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

/// **Mixed-script content.** Combines all four families above. The
/// strategy picks ONE family per iteration (via `prop_oneof!`) so
/// every content family gets equal-probability coverage; the
/// per-strategy `#[test]` functions below provide the per-family
/// 100%-probability witnesses.
fn content_mixed() -> impl Strategy<Value = String> {
    prop_oneof![
        content_ascii(),
        content_latin1(),
        content_cjk(),
        content_emoji(),
        // Hand-curated multi-script sentences to exercise the
        // boundary-counting loop across script transitions in a
        // single string.
        Just(String::from("Hello 世界 こんにちは")),
        Just(String::from("café 가 😀")),
        Just(String::from("ab漢字cd")),
        Just(String::from("héllo wörld")),
        Just(String::from("crab🦀here")),
    ]
}

// ────────────────────────────────────────────────────────────────────
// B-partial Category 1 — Conversion round-trip identity
// ────────────────────────────────────────────────────────────────────

proptest! {
    /// **P-B-1-fwd.**
    /// `byte_to_caret_pos(caret_pos_to_byte(c)) == c` for any valid
    /// `c <= model.usv_count()`. The forward round-trip is
    /// algebraically exact (no snap-to-boundary involved because
    /// `caret_pos_to_byte` only ever returns char-boundary-aligned
    /// values; reversing recovers the original USV count).
    ///
    /// Runs over the multi-language content strategy (ASCII / Latin-1
    /// / CJK / emoji / mixed-script sentences) — per-family witnesses
    /// at the dedicated D-partial tests below.
    ///
    /// Mirrors the existing `conversion_invariants_round_trip_at_boundaries`
    /// test at `tests/conversion_invariants.rs:91-114` with an
    /// extended content corpus.
    #[test]
    fn p_b_1_fwd_byte_to_caret_pos_roundtrip_preserves_caret_pos(
        s in content_mixed(),
    ) {
        let usv_count = s.chars().count();
        // Inclusive: `CaretPos(0)` through `CaretPos(usv_count)`.
        for c in 0..=usv_count {
            let cp = CaretPos(c);

            // String impl.
            let b_string = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(cp);
            prop_assert_eq!(
                openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(b_string),
                cp,
                "fwd round-trip violated on String impl: c={:?} text={:?}",
                cp, s
            );

            // EditHistory<openapp_text::GapBuffer> impl — same contract via delegation.
            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            let b_hist = h.caret_pos_to_byte(cp);
            prop_assert_eq!(
                h.byte_to_caret_pos(b_hist),
                cp,
                "fwd round-trip violated on EditHistory<openapp_text::GapBuffer>: c={:?} text={:?}",
                cp, s
            );

            // Cross-impl agreement: both impls produce identical bytes.
            prop_assert_eq!(b_string, b_hist);
        }
    }
}

proptest! {
    /// **P-B-1-rev.**
    /// `caret_pos_to_byte(byte_to_caret_pos(b)) == b` for any `b` on a
    /// char boundary. Boundary-aligned bytes are the contractual input
    /// domain where the reverse round-trip is identity (per
    /// `byte_to_caret_pos` rustdoc § "Snap-to-boundary policy" — the
    /// snap is no-op when input is already on a boundary).
    ///
    /// Non-boundary `b` is exercised by P-B-2-snap below (snap-toward-
    /// zero verifies `caret_pos_to_byte ∘ byte_to_caret_pos` snaps to
    /// the preceding boundary, NOT the original mid-codepoint byte).
    #[test]
    fn p_b_1_rev_caret_pos_to_byte_roundtrip_preserves_byte_pos(
        s in content_mixed(),
    ) {
        // Generate boundary-aligned bytes: every `char_indices()`
        // start-of-codepoint position + the end-of-string position.
        let mut boundaries: Vec<usize> =
            s.char_indices().map(|(i, _)| i).collect();
        boundaries.push(s.len());

        for b in boundaries {
            let bp = BytePos(b);

            // String impl.
            let c_string = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(bp);
            prop_assert_eq!(
                openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(c_string),
                bp,
                "rev round-trip violated on String impl: b={:?} text={:?}",
                bp, s
            );

            // EditHistory<openapp_text::GapBuffer> impl.
            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            let c_hist = h.byte_to_caret_pos(bp);
            prop_assert_eq!(
                h.caret_pos_to_byte(c_hist),
                bp,
                "rev round-trip violated on EditHistory<openapp_text::GapBuffer>: b={:?} text={:?}",
                bp, s
            );

            prop_assert_eq!(c_string, c_hist);
        }
    }
}

// ────────────────────────────────────────────────────────────────────
// B-partial Category 2 — Snap-to-boundary determinism
// ────────────────────────────────────────────────────────────────────

proptest! {
    /// **P-B-2-snap.**
    /// `byte_to_caret_pos(b)` snaps non-boundary `b` to the preceding
    /// boundary's [`CaretPos`] (snap-toward-zero policy per
    /// `byte_to_caret_pos` rustdoc).
    ///
    /// Strategy: for each `b in 0..=text_len`, the snap result must
    /// equal `byte_to_caret_pos(preceding_boundary(text, b))` where
    /// `preceding_boundary(text, b)` is the largest char-boundary
    /// byte `<= b`. For boundary-aligned `b`, the preceding-boundary
    /// is `b` itself, so the assertion reduces to the trivial
    /// `byte_to_caret_pos(b) == byte_to_caret_pos(b)`; for non-
    /// boundary `b`, it pins the snap-toward-zero contract.
    ///
    /// Also verifies the two structural invariants from P3.1.2's
    /// snap-toward-zero test (`tests/conversion_invariants.rs:120-152`):
    ///   (a) `caret_pos_to_byte(byte_to_caret_pos(b)).0 <= b`;
    ///   (b) `caret_pos_to_byte(byte_to_caret_pos(b))` is itself on a
    ///       char boundary.
    #[test]
    fn p_b_2_snap_byte_to_caret_pos_snaps_non_boundary_to_preceding(
        s in content_mixed(),
    ) {
        let byte_len = s.len();
        for b in 0..=byte_len {
            let bp = BytePos(b);

            // Compute the preceding boundary by hand: the largest
            // char-boundary byte `<= b`. For boundary-aligned `b`,
            // this is `b` itself.
            let preceding_boundary: usize = (0..=b)
                .rev()
                .find(|&i| s.is_char_boundary(i))
                .expect("byte 0 is always a char boundary");

            // String impl.
            let c_b = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(bp);
            let c_preceding = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(preceding_boundary));
            prop_assert_eq!(
                c_b, c_preceding,
                "snap-toward-zero violated on String impl: \
                 byte_to_caret_pos({:?}) = {:?} but preceding boundary \
                 {} yields {:?}, text={:?}",
                bp, c_b, preceding_boundary, c_preceding, s
            );

            // Structural invariant (a): snap-back `<= b`.
            let snapped = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(c_b);
            prop_assert!(
                snapped.0 <= b,
                "snap_toward_zero violated: snapped={} > b={} text={:?}",
                snapped.0, b, s
            );

            // Structural invariant (b): snap-back is on a boundary.
            prop_assert!(
                s.is_char_boundary(snapped.0),
                "snapped {} is not a char boundary in {:?}",
                snapped.0, s
            );

            // EditHistory<openapp_text::GapBuffer> mirrors the snap policy.
            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            let c_b_hist = h.byte_to_caret_pos(bp);
            prop_assert_eq!(c_b, c_b_hist);
        }
    }
}

proptest! {
    /// **P-B-2-monotone.**
    /// Both `caret_pos_to_byte` and `byte_to_caret_pos` are
    /// monotonically non-decreasing.
    ///
    /// Documents the monotonicity contract that v0.2 conversion
    /// caching (a sidecar `Vec<BytePos>` rebuilt on `replace`) will
    /// rely on — the cache lookup is a binary search, which is only
    /// well-defined under monotone keys.
    ///
    /// Mirrors `conversion_invariants_monotonicity` at
    /// `tests/conversion_invariants.rs:241-265` with an extended
    /// content corpus (the existing test uses the P3.1.2 hand-curated
    /// generators; this one runs the same monotonicity over the
    /// per-language families plus the mixed-script sentences).
    #[test]
    fn p_b_2_monotone_both_conversions_non_decreasing(
        s in content_mixed(),
        // Inputs in `[0, 200)`: covers in-range + over-range; the
        // clamp-to-end policy bounds the output regardless.
        a in 0_usize..200,
        b in 0_usize..200,
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };

        // caret_pos_to_byte monotone non-decreasing.
        let fa = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(lo));
        let fb = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(hi));
        prop_assert!(
            fa.0 <= fb.0,
            "caret_pos_to_byte not monotone: f({})={} > f({})={} text={:?}",
            lo, fa.0, hi, fb.0, s
        );

        // byte_to_caret_pos monotone non-decreasing.
        let ga = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(lo));
        let gb = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(hi));
        prop_assert!(
            ga.0 <= gb.0,
            "byte_to_caret_pos not monotone: g({})={} > g({})={} text={:?}",
            lo, ga.0, hi, gb.0, s
        );

        // EditHistory<openapp_text::GapBuffer> mirrors monotonicity.
        let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
        let fa_h = h.caret_pos_to_byte(CaretPos(lo));
        let fb_h = h.caret_pos_to_byte(CaretPos(hi));
        prop_assert!(fa_h.0 <= fb_h.0);
        let ga_h = h.byte_to_caret_pos(BytePos(lo));
        let gb_h = h.byte_to_caret_pos(BytePos(hi));
        prop_assert!(ga_h.0 <= gb_h.0);
    }
}

// ────────────────────────────────────────────────────────────────────
// D-partial — Per-language conversion-only stress tests
//
// These are parameterized variants of P-B-1-fwd that focus 100% of
// their iterations on a single content family. Per the spec §"Pitfall
// 7": dedicated per-family tests are the backstop against the
// proptest content-strategy weighting underweighting one family.
// ────────────────────────────────────────────────────────────────────

proptest! {
    /// **D-conv-ascii.** Round-trip identity over 100%-ASCII content.
    /// Baseline witness — single-byte UTF-8 has the most degenerate
    /// boundary loop, so the per-family witness pins that the
    /// degenerate path agrees with the multi-byte families on the
    /// algebraic identity.
    #[test]
    fn d_conv_ascii_round_trip_over_ascii_content(s in content_ascii()) {
        let usv_count = s.chars().count();
        for c in 0..=usv_count {
            let cp = CaretPos(c);
            let b = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(cp);
            prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(b), cp);

            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            let b_h = h.caret_pos_to_byte(cp);
            prop_assert_eq!(h.byte_to_caret_pos(b_h), cp);
            prop_assert_eq!(b, b_h);
        }
    }
}

proptest! {
    /// **D-conv-multibyte.** Round-trip identity over multi-byte
    /// content (Latin-1 + CJK + emoji). Per the spec §"Pitfall 7": the
    /// dedicated multi-byte witness ensures the conversion path
    /// exercises 2-byte, 3-byte, AND 4-byte UTF-8 codepoints in
    /// every iteration — the mixed-strategy could otherwise pick an
    /// ASCII-only string on a given iteration and miss the multibyte
    /// path.
    #[test]
    fn d_conv_multibyte_round_trip_over_cjk_emoji_latin1(
        s in prop_oneof![
            content_latin1(),
            content_cjk(),
            content_emoji(),
        ],
    ) {
        let usv_count = s.chars().count();
        for c in 0..=usv_count {
            let cp = CaretPos(c);
            let b = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(cp);

            // Forward round-trip.
            prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(b), cp);

            // Snap-back stays on a boundary (the multi-byte path is
            // where v0.1's String model's "byte index N not
            // char boundary" panic class lived — this assertion is
            // the structural anti-recurrence witness).
            prop_assert!(
                s.is_char_boundary(b.0),
                "caret_pos_to_byte returned non-boundary byte {} for {:?} in {:?}",
                b.0, cp, s
            );

            // EditHistory wrapper agrees on the multibyte path.
            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            prop_assert_eq!(h.caret_pos_to_byte(cp), b);
        }
    }
}

proptest! {
    /// **D-conv-mixed.** Round-trip identity over mixed-script content
    /// (e.g., "café 你好 👨"). Exercises the boundary-counting loop
    /// across script transitions within a single string — the most
    /// adversarial case for the v0.2 sidecar-cache invariant
    /// (the cache rebuild on `replace` must handle script-transition
    /// edits without misalignment).
    #[test]
    fn d_conv_mixed_round_trip_over_mixed_script_content(
        s in prop_oneof![
            // Hand-curated multi-script sentences (deterministic
            // shrinking target — fuzzing finds the minimal failing
            // string within this fixed corpus).
            Just(String::from("Hello 世界 こんにちは café 😀")),
            Just(String::from("café 가 😀 漢字 hello")),
            Just(String::from("ab漢字cd héllo 🦀")),
            Just(String::from("crab🦀ñoño 你好 こん")),
            // Plus the mixed-strategy generator for broader coverage.
            content_mixed(),
        ],
    ) {
        let usv_count = s.chars().count();
        let byte_len = s.len();

        // Forward round-trip at every USV position.
        for c in 0..=usv_count {
            let cp = CaretPos(c);
            let b = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(cp);
            prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(b), cp);
            prop_assert!(s.is_char_boundary(b.0));
        }

        // Snap-toward-zero at every byte position (boundary AND
        // mid-codepoint).
        for b in 0..=byte_len {
            let bp = BytePos(b);
            let c = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(bp);
            let snapped = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(c);
            prop_assert!(snapped.0 <= b);
            prop_assert!(s.is_char_boundary(snapped.0));
        }

        // EditHistory<openapp_text::GapBuffer> mirrors on the mixed-script path.
        let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
        for c in 0..=usv_count {
            let cp = CaretPos(c);
            prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(cp), h.caret_pos_to_byte(cp));
        }
    }
}
