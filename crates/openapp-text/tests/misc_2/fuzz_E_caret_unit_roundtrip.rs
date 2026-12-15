//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ Card E — byte ↔ UTF-16 ↔ USV round-trip + caret_rect totality FUZZ.║
//! ║                                                                    ║
//! ║ Property/fuzz coverage for the two conversion primitives Skia's    ║
//! ║ index-carrying FFI rides on and the caret geometry that consumes   ║
//! ║ them. Adversarial corpus (the historical bug triggers): ASCII,     ║
//! ║ accented Latin (2-byte), CJK (3-byte / 1 unit), astral emoji       ║
//! ║ (4-byte / 2 UTF-16 units / surrogate pair), combining marks, ZWJ   ║
//! ║ sequences, RTL, empty.                                             ║
//! ║                                                                    ║
//! ║ Invariants:                                                        ║
//! ║  • `utf16_byte_roundtrip_at_boundaries` — for any char-boundary    ║
//! ║    byte b: `utf16_units_for_byte(t,b)` == UTF-16 code units of     ║
//! ║    t[..b], AND `byte_for_utf16_units(t, that)` == b.               ║
//! ║  • `caret_rect_x_monotone_and_total` — `caret_rect(BytePos(b))` is ║
//! ║    finite for EVERY b in 0..=len (snapped when mid-codepoint), its ║
//! ║    x is monotone non-decreasing over ascending char boundaries on  ║
//! ║    a single LTR line, and a mid-codepoint offset resolves to the   ║
//! ║    SAME rect as its snapped char boundary.                         ║
//! ║  • `prop_caret_byte_is_boundary_and_in_range` — a text_field-style ║
//! ║    (USV preedit cursor → byte) mapping only ever hands caret_rect  ║
//! ║    a valid char boundary <= text_byte_len, and caret_rect stays    ║
//! ║    total against a raw mid-codepoint offset from a buggy caller.   ║
//! ║                                                                    ║
//! ║ Run with a HIGH case count (hardening density):                    ║
//! ║   PROPTEST_CASES=2048 cargo nextest run -p openapp-text \           ║
//! ║       --test fuzz_E_caret_unit_roundtrip                            ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::{byte_for_utf16_units, utf16_units_for_byte, BytePos, LaidOutParagraph};
use proptest::prelude::*;

fn simple(text: &str) -> LaidOutParagraph {
    LaidOutParagraph::from_simple_string(
        text,
        16.0,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    )
}

/// Char boundaries of `t` in ascending order, including `t.len()`.
fn boundaries(t: &str) -> Vec<usize> {
    t.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(t.len()))
        .collect()
}

// ────────────────────────────────────────────────────────────────────
// Adversarial corpus generators.
// ────────────────────────────────────────────────────────────────────

/// LTR token pool: ASCII, accented Latin (2-byte), CJK (3-byte),
/// astral emoji (4-byte / 2 UTF-16 units), combining marks, ZWJ seqs.
/// No control chars, no RTL — for the single-line monotone invariant.
fn ltr_token() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("a"),
        Just("Z"),
        Just("7"),
        Just(" "),
        Just("é"),
        Just("ñ"),
        Just("ü"),
        Just("漢"),
        Just("字"),
        Just("你"),
        Just("好"),
        Just("😀"),
        Just("👩"),
        Just("🦀"),
        Just("a\u{0301}"),              // base + combining acute
        Just("👩\u{200D}👦"),           // woman + ZWJ + boy (family)
        Just("👨\u{200D}👩\u{200D}👧"), // 3-way ZWJ family
    ]
}

fn ltr_text() -> impl Strategy<Value = String> {
    prop::collection::vec(ltr_token(), 0..10).prop_map(|v| v.concat())
}

/// IME-adversarial corpus: the LTR pool PLUS RTL scalars and the empty
/// string (winit preedit/commit strings span all of these).
fn ime_text() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        9 => prop::collection::vec(
            prop_oneof![
                ltr_token(),
                Just("\u{05D0}"), // Hebrew alef (RTL)
                Just("\u{05DC}"), // Hebrew lamed (RTL)
                Just("\u{0645}"), // Arabic meem (RTL)
                Just("\u{0634}"), // Arabic sheen (RTL)
            ],
            0..10,
        )
        .prop_map(|v| v.concat()),
    ]
}

// ════════════════════════════════════════════════════════════════════
// (1) byte ↔ UTF-16 unit round-trip.
// ════════════════════════════════════════════════════════════════════

proptest! {
    #[test]
    fn utf16_byte_roundtrip_at_boundaries(t in ime_text()) {
        for b in boundaries(&t) {
            let units = utf16_units_for_byte(&t, b);
            // Oracle: UTF-16 code units of the prefix t[..b] (b is a
            // char boundary, so the slice is valid).
            let oracle = t[..b].encode_utf16().count();
            prop_assert_eq!(
                units, oracle,
                "utf16_units_for_byte({:?}, {}) = {} != oracle {}",
                t, b, units, oracle
            );
            // Inverse round-trips exactly to the boundary byte.
            let back = byte_for_utf16_units(&t, units);
            prop_assert_eq!(
                back, b,
                "round-trip byte_for_utf16_units({:?}, {}) = {} != {}",
                t, units, back, b
            );
        }
        // Total byte↔unit count agrees end-to-end.
        prop_assert_eq!(
            utf16_units_for_byte(&t, t.len()),
            t.encode_utf16().count(),
            "total UTF-16 unit count mismatch for {:?}", t
        );
    }
}

// ════════════════════════════════════════════════════════════════════
// (2) caret_rect — TOTAL over every byte, monotone x over boundaries,
//     mid-codepoint == snapped boundary.
// ════════════════════════════════════════════════════════════════════

proptest! {
    #[test]
    fn caret_rect_x_monotone_and_total(t in ltr_text()) {
        let p = simple(&t);
        let len = t.len();

        // TOTAL: finite for EVERY byte in 0..=len (incl. mid-codepoint).
        for b in 0..=len {
            let r = p.caret_rect(BytePos(b));
            prop_assert!(
                r.origin.x.is_finite()
                    && r.origin.y.is_finite()
                    && r.size.width.is_finite()
                    && r.size.height.is_finite(),
                "caret_rect(BytePos({})) non-finite on {:?}: {:?}", b, t, r
            );
        }

        // SNAP: a mid-codepoint byte resolves to the SAME rect as its
        // snapped char boundary (RED pre-fix — the un-snapped offset
        // over-counts UTF-16 units and lands at the glyph trailing edge).
        for b in 0..=len {
            if !t.is_char_boundary(b) {
                let mut snapped = b - 1;
                while !t.is_char_boundary(snapped) {
                    snapped -= 1;
                }
                let r = p.caret_rect(BytePos(b));
                let rs = p.caret_rect(BytePos(snapped));
                prop_assert!(
                    (r.origin.x - rs.origin.x).abs() <= 0.5
                        && (r.origin.y - rs.origin.y).abs() <= 0.5,
                    "mid-codepoint byte {} must equal snapped boundary {} on {:?}: \
                     {:?} vs {:?}", b, snapped, t, r, rs
                );
            }
        }

        // MONOTONE: caret x non-decreasing over ascending char boundaries
        // on this single LTR line.
        let mut prev = f32::NEG_INFINITY;
        for b in boundaries(&t) {
            let x = p.caret_rect(BytePos(b)).origin.x;
            prop_assert!(
                x + 0.5 >= prev,
                "caret x not monotone at byte {} on {:?}: {} < {}", b, t, x, prev
            );
            prev = x;
        }
    }
}

// ════════════════════════════════════════════════════════════════════
// (3) IME compose+commit → caret_rect only ever gets valid boundaries;
//     caret_rect stays total against a raw mid-codepoint offset.
// ════════════════════════════════════════════════════════════════════

proptest! {
    #[test]
    fn prop_caret_byte_is_boundary_and_in_range(
        t in ime_text(),
        cursor_usv in 0usize..48,
    ) {
        let p = simple(&t);
        let byte_len = t.len();
        let usv_len = t.chars().count();

        // Model the text_field caret local-rect path: a winit preedit
        // cursor is a USV index; the widget maps USV → byte via char
        // boundaries, clamped to the text end. The mapped offset MUST be a
        // valid char boundary <= byte_len before it reaches caret_rect.
        let clamped_usv = cursor_usv.min(usv_len);
        let byte = t
            .char_indices()
            .nth(clamped_usv)
            .map(|(i, _)| i)
            .unwrap_or(byte_len);
        prop_assert!(
            t.is_char_boundary(byte),
            "USV→byte mapping produced non-boundary {} on {:?}", byte, t
        );
        prop_assert!(byte <= byte_len, "mapped byte {} > len {}", byte, byte_len);
        let r = p.caret_rect(BytePos(byte));
        prop_assert!(
            r.origin.x.is_finite() && r.size.height.is_finite(),
            "caret_rect non-finite at mapped byte {} on {:?}: {:?}", byte, t, r
        );

        // Defensive totality: even a RAW mid-codepoint offset (a buggy
        // caller that skipped the mapping) yields a finite rect.
        for b in 0..=byte_len {
            let rb = p.caret_rect(BytePos(b));
            prop_assert!(
                rb.origin.x.is_finite() && rb.size.height.is_finite(),
                "caret_rect non-finite at raw byte {} on {:?}: {:?}", b, t, rb
            );
        }
    }
}
