#![no_main]

//! Fuzz target: the IME composition-replace state machine at the
//! `TextModel` level — an arbitrary sequence of `set_composition` /
//! `replace` / `commit_composition` ops driven against the plain model,
//! `GapBuffer` (`crates/openapp-text/src/gap_buffer.rs`).
//!
//! This fuzzes "gap A" — the composition-replace state machine: the
//! composition `Range<usize>` the model owns and re-clamps across every
//! `replace`. (Was: the retired `impl TextModel for String` and its
//! pointer-keyed sidecar, w5-90.) The second-`set_composition`
//! REPLACES-PREVIOUS-RANGE invariant (P2.2 Pitfall #2) and the
//! `commit_composition` clears-range invariant are the interesting
//! transitions.
//!
//! ## Invariants asserted
//!
//! For an arbitrary op sequence against a fresh `GapBuffer` model:
//!
//! 1. **Never panics.** Every op (`set_composition`, `replace`,
//!    `commit_composition`, `composition_range`) is total; a panic on
//!    any sequence is a defect. `catch_unwind` surfaces it as a crash.
//!
//! 2. **Model stays valid UTF-8 after every op.** Composition + replace
//!    both mutate the backing `String`; the bytes must remain decodable.
//!
//! 3. **`composition_range()`, if `Some`, is in-bounds + char-aligned.**
//!    The returned `Range<usize>` must satisfy `start <= end`,
//!    `end <= model.len()`, and both endpoints fall on UTF-8 char
//!    boundaries (`is_char_boundary`). A composition range that points
//!    outside the buffer or mid-codepoint would corrupt every downstream
//!    preedit-render / commit path.
//!
//! ## SUT
//!
//! The `GapBuffer` impl of `openapp_text::TextModel`
//! (`crates/openapp-text/src/gap_buffer.rs`), re-mounted byte-for-byte
//! via the `fuzz/src/lib.rs` `#[path]` seam. Production reachability
//! (anti-pattern #8): the runtime's IME dispatcher
//! (`TextModelRegistry::ime_set_composition` /
//! `ime_commit_composition` / `ime_replace`,
//! `crates/openapp-text/src/caret.rs`) routes every winit
//! `Ime::Preedit` / `Ime::Commit` event into exactly these
//! `set_composition` / `replace` / `commit_composition` calls.

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::caret::BytePos;
use openapp_fuzz::model::TextModel;

/// One fuzz-driven composition op. `String` payloads come straight from
/// `arbitrary` and are valid UTF-8 by construction.
#[derive(Debug, Arbitrary)]
enum Op {
    /// Mark a composition over `start..end` with `text`. Range endpoints
    /// are clamped + char-snapped against the current model inside the
    /// dispatcher. Per the P2.2 second-call invariant, when a
    /// composition is already active this REPLACES the previously marked
    /// range (the dispatcher-supplied range is ignored by the impl on
    /// the second+ call).
    SetComposition {
        start: usize,
        end: usize,
        text: String,
    },
    /// Replace `start..end` with `text` (the same call site
    /// `text_model_replace` fuzzes, here interleaved with composition
    /// ops so the composition re-clamp path is exercised under live
    /// composition state).
    Replace {
        start: usize,
        end: usize,
        text: String,
    },
    /// Commit the active composition (clears `composition_range`).
    CommitComposition,
}

#[derive(Debug, Arbitrary)]
struct Input {
    /// Seed bytes for the model; UTF-8-decoded lossily.
    seed_bytes: Vec<u8>,
    /// Sequence of composition ops to replay.
    ops: Vec<Op>,
}

/// Snap `idx` to the nearest preceding UTF-8 char boundary in `text`,
/// clamped to `text.len()`. Keeps dispatcher-supplied ranges aligned so
/// we exercise the impl's *internal* state machine rather than its
/// caller-misuse guards.
fn snap(text: &str, mut idx: usize) -> usize {
    if idx > text.len() {
        idx = text.len();
    }
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Assert valid-UTF-8 — the ONE invariant that holds after EVERY op.
/// `set_composition` and `replace` both mutate the backing `String`; the
/// bytes must always remain decodable.
fn check_utf8(model: &openapp_fuzz::gap_buffer::GapBuffer) {
    assert!(
        std::str::from_utf8(model.to_string().as_bytes()).is_ok(),
        "model must stay valid UTF-8 after every composition op",
    );
}

/// Assert that an active `composition_range()` is well-formed against the
/// CURRENT model: `start <= end`, `end <= len`, both endpoints on UTF-8
/// char boundaries.
///
/// Asserted after EVERY op. `crates/openapp-text/src/gap_buffer.rs`
/// `replace` clamps + re-snaps any active composition range to the
/// post-edit bounds, and `set_composition` re-snaps a stale carried-forward
/// range, so the model contracts a well-formed `composition_range()` at all
/// times. (This was originally scoped out after `replace`: the SUT then
/// left a stale range past `len()` — the `text_model_composition` target
/// found that, and it was fixed in the then-plain model's `replace`.)
fn check_composition_range_well_formed(model: &openapp_fuzz::gap_buffer::GapBuffer) {
    let text = model.to_string();
    if let Some(range) =
        <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::composition_range(model)
    {
        let len = text.len();
        assert!(
            range.start <= range.end,
            "composition_range start {} > end {}",
            range.start,
            range.end,
        );
        assert!(
            range.end <= len,
            "composition_range end {} out of bounds (len {})",
            range.end,
            len,
        );
        assert!(
            text.is_char_boundary(range.start),
            "composition_range start {} is not a UTF-8 char boundary",
            range.start,
        );
        assert!(
            text.is_char_boundary(range.end),
            "composition_range end {} is not a UTF-8 char boundary",
            range.end,
        );
    }
}

fuzz_target!(|input: Input| {
    // Bound the op count so each case stays inside libfuzzer's per-input
    // tick budget (matches the `ime_state_machine` 256-event cap).
    let ops: Vec<Op> = input.ops.into_iter().take(256).collect();

    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let seed: String = String::from_utf8_lossy(&input.seed_bytes).into_owned();
        let mut model = openapp_fuzz::gap_buffer::GapBuffer::from(seed);

        // A fresh model starts with no active composition: UTF-8 holds
        // and the (absent) composition range is trivially well-formed.
        check_utf8(&model);
        check_composition_range_well_formed(&model);

        for op in ops {
            match op {
                Op::SetComposition { start, end, text } => {
                    // Snap + order the dispatcher-supplied range against
                    // the CURRENT model so it is in-bounds + char-aligned
                    // (the impl carries-forward a prior range on the 2nd+
                    // call, but the 1st-call range must be valid).
                    let current = model.to_string();
                    let mut a = snap(&current, start);
                    let mut b = snap(&current, end);
                    if a > b {
                        std::mem::swap(&mut a, &mut b);
                    }
                    <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::set_composition(
                        &mut model,
                        a..b,
                        &text,
                    );
                    // Right after `set_composition` the model genuinely
                    // contracts a well-formed range — assert both.
                    check_utf8(&model);
                    check_composition_range_well_formed(&model);
                }
                Op::Replace { start, end, text } => {
                    // Snap + order so the range is aligned + in-bounds;
                    // `replace` then takes the aligned-range happy path
                    // (the misaligned-rejection arm is `text_model_replace`'s
                    // job). Phase 3.1 D2: `replace` takes `Range<BytePos>`.
                    let current = model.to_string();
                    let mut a = snap(&current, start);
                    let mut b = snap(&current, end);
                    if a > b {
                        std::mem::swap(&mut a, &mut b);
                    }
                    let _ = <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::replace(
                        &mut model,
                        BytePos(a)..BytePos(b),
                        &text,
                    );
                    // The SUT now clamps + re-snaps any active composition
                    // range to the post-replace bounds (gap_buffer.rs
                    // `replace`), so both invariants hold after a replace.
                    check_utf8(&model);
                    check_composition_range_well_formed(&model);
                }
                Op::CommitComposition => {
                    <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::commit_composition(
                        &mut model,
                    );
                    check_utf8(&model);
                    check_composition_range_well_formed(&model);
                }
            }
        }

        // A final commit must always leave a clean (None) composition
        // range and a valid-UTF-8 model.
        <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::commit_composition(&mut model);
        assert!(
            <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::composition_range(&model).is_none(),
            "composition_range must be None after commit_composition",
        );
        check_utf8(&model);
    }))
    .expect("composition op sequence must not panic on any input");
});
