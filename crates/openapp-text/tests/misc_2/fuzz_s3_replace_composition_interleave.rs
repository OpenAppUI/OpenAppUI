//! §3.5 TextModel — deep interleaved replace/composition/boundary FUZZ
//! (proptest idiom — the established in-crate fuzz harness).
//!
//! STAGE-2 VERY-HIGH fuzz focus. A prior libfuzzer pass on this crate
//! found a REAL composition-range panic; this proptest target reproduces
//! the same adversarial surface (arbitrary sequences of replace +
//! set_composition + commit + conversions + boundary walks) and asserts
//! the WHOLE invariant bundle holds after EVERY step:
//!
//!  I1. No panic across the entire sequence.
//!  I2. The model stays valid UTF-8 (full-document slice never panics).
//!  I3. `len()` equals the byte length of the full slice.
//!  I4. `composition_range()` is None or valid (aligned, in-bounds).
//!  I5. `version()` is monotonic non-decreasing.
//!  I6. caret_pos_to_byte / byte_to_caret_pos never escape [0,len]/[0,usv]
//!      and caret_pos_to_byte stays char-boundary-aligned.
//!  I7. The full content AND the composition marker always match an
//!      independent lockstep oracle that replays the same
//!      replace/composition ops via std primitives.
//!
//! Runs against BOTH `GapBuffer` and `EditHistory<GapBuffer>`. Higher case
//! count than the focused property files since this is the catch-all.
//!
//! The plain model owns its marker, so the oracle pins text and marker
//! exactly, on the proptest thread.

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel};
use proptest::prelude::*;

// ---------------------------------------------------------------------
// Operation alphabet
// ---------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Op {
    Replace {
        start: usize,
        span: usize,
        with: String,
    },
    SetComposition {
        at: usize,
        text: String,
    },
    Commit,
    // Pure reads interleaved to exercise the read paths under churn.
    CaretToByte(usize),
    ByteToCaret(usize),
    NextBoundary(usize),
    PrevBoundary(usize),
}

fn text_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z]{0,4}".prop_map(String::from),
        Just("\u{4F60}".to_string()),  // 3-byte
        Just("\u{00E9}".to_string()),  // 2-byte
        Just("\u{1F600}".to_string()), // 4-byte
        Just("ni".to_string()),
        Just("\u{4F60}\u{597D}".to_string()),
        Just(String::new()),
    ]
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0usize..40, 0usize..20, text_strategy())
            .prop_map(|(start, span, with)| Op::Replace { start, span, with }),
        3 => (0usize..40, text_strategy()).prop_map(|(at, text)| Op::SetComposition { at, text }),
        2 => Just(Op::Commit),
        1 => (0usize..40).prop_map(Op::CaretToByte),
        1 => (0usize..60).prop_map(Op::ByteToCaret),
        1 => (0usize..40).prop_map(Op::NextBoundary),
        1 => (0usize..40).prop_map(Op::PrevBoundary),
    ]
}

fn unicode_seed() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            "[a-z]".prop_map(String::from),
            Just("\u{4F60}".to_string()),
            Just("\u{00E9}".to_string()),
            Just("\u{1F600}".to_string()),
            Just("\u{0301}".to_string()),
        ],
        0..16,
    )
    .prop_map(|cs| cs.concat())
}

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

fn snap_range(text: &str, start: usize, span: usize) -> (usize, usize) {
    let len = text.len();
    let mut start_b = start.min(len);
    while start_b < len && !text.is_char_boundary(start_b) {
        start_b += 1;
    }
    let mut end_b = start_b.saturating_add(span).min(len);
    if end_b < start_b {
        end_b = start_b;
    }
    while end_b < len && !text.is_char_boundary(end_b) {
        end_b += 1;
    }
    (start_b, end_b)
}

fn snap_to_boundary(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while p > 0 && !text.is_char_boundary(p) {
        p -= 1;
    }
    p
}

/// Lockstep oracle over std primitives: the text AND the composition
/// marker, by the trait contract the plain model implements
/// (`gap_buffer.rs`, `impl TextModel for GapBuffer`):
/// - `replace` splices, then clamps an active marker to the new length and
///   snaps both ends down to char boundaries;
/// - `set_composition` replaces the ACTIVE marker's range when one is set
///   (the second-call rule), else the given range; a range that is out of
///   bounds or mid-codepoint collapses to its snapped start; the marker
///   becomes the inserted text's span;
/// - `commit_composition` clears the marker.
struct Oracle {
    text: String,
    marker: Option<std::ops::Range<usize>>,
}

impl Oracle {
    fn new(seed: String) -> Self {
        Oracle {
            text: seed,
            marker: None,
        }
    }

    fn snap_down(&self, mut p: usize) -> usize {
        p = p.min(self.text.len());
        while p > 0 && !self.text.is_char_boundary(p) {
            p -= 1;
        }
        p
    }

    fn replace(&mut self, s: usize, e: usize, with: &str) {
        self.text.replace_range(s..e, with);
        if let Some(m) = self.marker.clone() {
            let end = self.snap_down(m.end);
            let start = self.snap_down(m.start.min(end));
            self.marker = Some(start..end);
        }
    }

    fn set_composition(&mut self, range: std::ops::Range<usize>, with: &str) {
        let r = self.marker.clone().unwrap_or(range);
        let valid = r.start <= r.end
            && r.end <= self.text.len()
            && self.text.is_char_boundary(r.start)
            && self.text.is_char_boundary(r.end);
        let r = if valid {
            r
        } else {
            let start = self.snap_down(r.start);
            start..start
        };
        self.text.replace_range(r.clone(), with);
        self.marker = Some(r.start..r.start + with.len());
    }

    fn commit(&mut self) {
        self.marker = None;
    }
}

fn run_sequence<M, F>(seed: String, ops: Vec<Op>, wrap: F) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let mut model = wrap(seed.clone());
    let mut oracle = Oracle::new(seed);
    let mut last_version = model.version();

    for op in &ops {
        match op {
            Op::Replace { start, span, with } => {
                let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
                let (s, e) = snap_range(&cur, *start, *span);
                let res = model.replace(BytePos(s)..BytePos(e), with);
                // Snapped range is valid → must succeed.
                prop_assert!(res.is_ok(), "snapped replace failed: {:?}", res);
                oracle.replace(s, e, with);
            }
            Op::SetComposition { at, text } => {
                let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
                let a = {
                    // First-call range must be aligned forward in-bounds.
                    let len = cur.len();
                    let mut a = (*at).min(len);
                    while a < len && !cur.is_char_boundary(a) {
                        a += 1;
                    }
                    a
                };
                model.set_composition(a..a, text);
                oracle.set_composition(a..a, text);
            }
            Op::Commit => {
                model.commit_composition();
                oracle.commit();
            }
            Op::CaretToByte(p) => {
                let b = model.caret_pos_to_byte(CaretPos(*p));
                let full = model.text_slice(BytePos(0)..model.len()).into_owned();
                // I6: aligned + in-bounds.
                prop_assert!(b.0 <= full.len());
                prop_assert!(
                    full.is_char_boundary(b.0),
                    "caret_pos_to_byte not boundary-aligned"
                );
            }
            Op::ByteToCaret(p) => {
                let full = model.text_slice(BytePos(0)..model.len()).into_owned();
                let c = model.byte_to_caret_pos(BytePos(*p));
                prop_assert!(c.0 <= full.chars().count(), "byte_to_caret_pos overshoot");
            }
            Op::NextBoundary(p) => {
                let full = model.text_slice(BytePos(0)..model.len()).into_owned();
                let aligned = snap_to_boundary(&full, *p);
                let n = model.next_boundary(BytePos(aligned));
                prop_assert!(full.is_char_boundary(n.0), "next_boundary not aligned");
                prop_assert!(n.0 >= aligned && n.0 <= full.len());
            }
            Op::PrevBoundary(p) => {
                let full = model.text_slice(BytePos(0)..model.len()).into_owned();
                let aligned = snap_to_boundary(&full, *p);
                let pv = model.prev_boundary(BytePos(aligned));
                prop_assert!(full.is_char_boundary(pv.0), "prev_boundary not aligned");
                prop_assert!(pv.0 <= aligned);
            }
        }

        // ---- Invariants checked after EVERY op ----
        let full = model.text_slice(BytePos(0)..model.len()).into_owned(); // I2

        // I3: len() matches the byte length of the materialized slice.
        prop_assert_eq!(
            model.len(),
            BytePos(full.len()),
            "len() disagrees with full-slice byte length"
        );

        // I4: composition range valid.
        if let Some(r) = model.composition_range() {
            prop_assert!(r.start <= r.end, "comp inverted: {:?}", r);
            prop_assert!(
                r.end <= full.len(),
                "comp end OOB: {:?} len {}",
                r,
                full.len()
            );
            prop_assert!(full.is_char_boundary(r.start), "comp start mid-codepoint");
            prop_assert!(full.is_char_boundary(r.end), "comp end mid-codepoint");
        }

        // I5: version monotone.
        let v = model.version();
        prop_assert!(
            v >= last_version,
            "version regressed {} -> {}",
            last_version,
            v
        );
        last_version = v;

        // I7: content AND marker match the lockstep oracle.
        prop_assert_eq!(
            &full,
            &oracle.text,
            "model content diverged from oracle after {:?}",
            op
        );
        prop_assert_eq!(
            model.composition_range(),
            oracle.marker.clone(),
            "composition marker diverged from oracle after {:?}",
            op
        );
        // After an explicit Commit (the deterministic clear path), the
        // marker MUST be cleared.
        if matches!(op, Op::Commit) {
            prop_assert_eq!(
                model.composition_range(),
                None,
                "commit must clear the marker"
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(768))]

    #[test]
    fn fuzz_interleave_gap_buffer(
        seed in unicode_seed(),
        ops in prop::collection::vec(op_strategy(), 0..60),
    ) {
        run_sequence(seed, ops, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn fuzz_interleave_edithistory(
        seed in unicode_seed(),
        ops in prop::collection::vec(op_strategy(), 0..60),
    ) {
        run_sequence(seed, ops, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}
