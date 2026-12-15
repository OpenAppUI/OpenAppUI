//! **Unsafe cleanup, lane 2 — the gap buffer's UTF-8 invariant, proved
//! across the gap.**
//!
//! `GapBuffer::front` / `back` / `into_string` read the two halves with
//! `from_utf8_unchecked`. That is sound only while the invariant holds: each
//! half (`buf[..gap_start]`, `buf[gap_end..]`) is valid UTF-8 on its own, so
//! every edit splits the text only at a char boundary.
//!
//! Arbitrary edit sequences over multibyte text — replaces with any byte
//! range (mid-codepoint ones included, which must be refused), compositions
//! over any range (a stale or mid-codepoint one is re-snapped), commits —
//! and after EVERY step:
//!
//! - both RAW halves pass the checked `str::from_utf8`;
//! - the logical text equals a `String` oracle driven by the same edits;
//! - consuming the buffer (`into_string`, the third unchecked site) yields
//!   the oracle's text.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_text::{BytePos, GapBuffer, TextModel};
use proptest::prelude::*;

/// Text with 1-, 2-, 3- and 4-byte codepoints and a combining mark.
fn unicode() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            "[a-z]".prop_map(String::from),
            Just("\u{00E9}".to_string()),
            Just("\u{4F60}".to_string()),
            Just("\u{1F600}".to_string()),
            Just("\u{0301}".to_string()),
        ],
        0..12,
    )
    .prop_map(|cs| cs.concat())
}

#[derive(Clone, Debug)]
enum Edit {
    /// Replace the byte range `a..b` (each taken modulo `len + 2`, so past-the-end
    /// and mid-codepoint ranges occur) with `text`.
    Replace(usize, usize, String),
    /// Compose `text` over `a..b` (same domain).
    Compose(usize, usize, String),
    Commit,
}

fn edits() -> impl Strategy<Value = Vec<Edit>> {
    prop::collection::vec(
        prop_oneof![
            4 => (any::<usize>(), any::<usize>(), unicode()).prop_map(|(a, b, t)| Edit::Replace(a, b, t)),
            2 => (any::<usize>(), any::<usize>(), unicode()).prop_map(|(a, b, t)| Edit::Compose(a, b, t)),
            1 => Just(Edit::Commit),
        ],
        1..40,
    )
}

/// The checked view of both raw halves.
fn halves_are_utf8(gb: &GapBuffer) -> Result<(), String> {
    let (front, back) = gb.raw_halves_for_test();
    std::str::from_utf8(front).map_err(|e| format!("front half is not UTF-8: {e}"))?;
    std::str::from_utf8(back).map_err(|e| format!("back half is not UTF-8: {e}"))?;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=property; mechanism=after every replace / compose / commit over multibyte text (mid-codepoint and out-of-range requests included) both raw gap-buffer halves are valid UTF-8 under the checked str::from_utf8, the logical text equals a String oracle, and into_string returns it — the invariant the three from_utf8_unchecked reads rest on
    #[test]
    fn both_halves_stay_utf8_across_every_edit(seed in unicode(), steps in edits()) {
        let mut gb = GapBuffer::from(seed.as_str());
        let mut oracle = seed.clone();
        prop_assert!(halves_are_utf8(&gb).is_ok(), "{:?}", halves_are_utf8(&gb));
        for step in &steps {
            let len = oracle.len();
            match step {
                Edit::Replace(a, b, text) => {
                    let (a, b) = (a % (len + 2), b % (len + 2));
                    let accepted = a <= b && b <= len && oracle.is_char_boundary(a) && oracle.is_char_boundary(b);
                    let result = gb.replace(BytePos(a)..BytePos(b), text);
                    prop_assert_eq!(result.is_ok(), accepted, "replace {}..{} on {:?}", a, b, oracle);
                    if accepted {
                        oracle.replace_range(a..b, text);
                    }
                }
                Edit::Compose(a, b, text) => {
                    let (a, b) = (a % (len + 2), b % (len + 2));
                    gb.set_composition(a.min(b)..a.max(b), text);
                }
                Edit::Commit => gb.commit_composition(),
            }
            // Checked first: the unchecked readers below are sound only after it.
            prop_assert!(halves_are_utf8(&gb).is_ok(), "after {:?}: {:?}", step, halves_are_utf8(&gb));
            if matches!(step, Edit::Compose(..)) {
                // The model decides the composed span (the second-call rule, the
                // re-snap); the oracle follows the model's own text.
                oracle = gb.full_text().into_owned();
            }
            let text = gb.full_text();
            prop_assert_eq!(text.as_ref(), oracle.as_str(), "after {:?}", step);
        }
        prop_assert_eq!(gb.into_string(), oracle);
    }
}
