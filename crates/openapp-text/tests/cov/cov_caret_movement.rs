//! COVERAGE — `Caret` movement: word / char / line / home-end + boundary
//! clamping + `set_primary` clamp & its panic contract.
//!
//! WHY THIS FILE EXISTS (audit gap)
//! --------------------------------
//! The in-`src` unit suite (`crates/openapp-text/src/caret.rs` `mod tests`)
//! covers `move_right` (grapheme + emoji ZWJ), `move_left` at zero,
//! `move_doc_start` / `move_doc_end`, and `move_line_start` / `move_line_end`
//! on one fixed string — but `move_word_left` has **NO direct test** at all,
//! and `move_word_right` only has a **loose-range oracle**
//! (`pos1.0 > 0 && pos1.0 <= "hello".len() + 1`) — it never pins the exact
//! landing, never iterates past the first hop, and never tests a string with
//! embedded punctuation.
//!
//! No integration test drives `Caret` movement at runtime at all (the only
//! integration touch, `caret_compile_witness.rs`, uses type-level signature
//! references because `Caret::new` requires the signal-runtime worker
//! thread).
//!
//! This file closes that gap with **EXACT-landing oracles** for both word
//! directions on a string with punctuation/whitespace/mixed segments, plus
//! char-movement clamping at both string ends, line/home-end movement, and
//! the `set_primary` clamp + its debug-assert panic contract.
//!
//! TARGET LINES (src/caret.rs)
//! ---------------------------
//!
//! - `move_word_left`  (800-812)  — UAX-29 prev-word-boundary walk
//! - `move_word_right` (817-829)  — UAX-29 next-word-boundary walk
//! - `move_left` / `move_right` clamp at 0 / len  (756-783)
//! - `move_line_start` / `move_line_end`          (839-868)
//! - `move_doc_start` / `move_doc_end`            (876-894)
//! - `set_primary` clamp + debug_assert (1091-1106; assert msg @ 1095-1098)
//! - `clear_secondary_cursors` happy path         (1017-1028)
//!
//! UAX-29 word boundaries are computed by the free functions
//! `prev_word_boundary` / `next_word_boundary` in `src/caret.rs`, which call
//! `unicode_segmentation::split_word_bound_indices`. The expected byte
//! offsets below are the UAX-29 segment-start indices for the fixtures,
//! derived analytically and pinned as constants (NOT re-derived through the
//! same library — that would be a circular oracle).
//!
//! SIGNAL-RUNTIME THREADING
//! ------------------------
//! `Caret` is built on `openapp_signals::Signal`, whose runtime pins itself
//! to the first thread that touches it (process-wide `OnceLock<ThreadId>`).
//! Cargo runs each `#[test]` body on its own worker thread, so every body
//! here funnels through a single shared worker thread via the `on_main`
//! harness (mirrors `src/caret.rs` `mod tests` + `openapp-signals`'
//! `runtime.rs`). The `#[should_panic]` test reaches the assertion through
//! that worker thread; the harness re-raises the worker-thread panic on the
//! calling thread so `#[should_panic]` observes it.
//!
//! FONTLESS-CI ROBUSTNESS
//! ----------------------
//! Caret *movement* operates purely on the byte-indexed `TextModel` (a
//! `String` here) via UAX-29 segmentation — it does NOT depend on host-font
//! shaping (that is the *caret-rect geometry* path, exercised by the
//! `probe_p413_cov_text_caret_*` suite). So these oracles are deterministic
//! on any host. To honor the suite's font-robustness convention, each
//! geometry-free body first asserts a control fact about the fixture model
//! (its byte length) so a broken fixture is reported, not silently passed.

#![forbid(unsafe_code)]

use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, CaretPos, TextModel};

// ─────────────────────────────────────────────────────────────────────────
// Single-worker-thread harness (mirrors src/caret.rs `mod tests` `on_main`).
// The signal runtime pins the first-touching ThreadId in a process-wide
// OnceLock; every Caret-touching body must run on the SAME thread.
// ─────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton worker thread and return its result. A panic in
/// `f` (e.g. the `set_primary` debug-assert) is captured on the worker and
/// re-raised on the calling thread so `#[should_panic]` can observe it.
use openapp_test_worker::on_main;

fn make(text: &str) -> (TextModelRegistryImpl, Caret) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(text.to_string()));
    let id = registry.register(model);
    let caret = Caret::new(id);
    (registry, caret)
}

fn pos(caret: &Caret) -> usize {
    caret.position_value().0
}

// ─────────────────────────────────────────────────────────────────────────
// FIXTURE: "foo, bar baz"
//
// UAX-29 word segments (ASCII letters, comma, spaces each form their own
// segment), with byte START index of each segment:
//
//   "foo"  [0..3)   start 0
//   ","    [3..4)   start 3
//   " "    [4..5)   start 4
//   "bar"  [5..8)   start 5
//   " "    [8..9)   start 8
//   "baz"  [9..12)  start 9
//   <end>           12  (== len)
//
// Boundary START indices, ascending:  0, 3, 4, 5, 8, 9, 12
//
// move_word_right(pos) lands on the FIRST boundary strictly > pos.
// move_word_left(pos)  lands on the LAST  boundary strictly < pos.
// (Per `next_word_boundary` / `prev_word_boundary` in src/caret.rs.)
// ─────────────────────────────────────────────────────────────────────────

const FIXTURE: &str = "foo, bar baz";
/// UAX-29 word-segment start indices for FIXTURE, ascending (analytically
/// derived; see the block comment above). The trailing 12 is `len`.
const WORD_BOUNDARIES: [usize; 7] = [0, 3, 4, 5, 8, 9, 12];

// ─────────────────────────────────────────────────────────────────────────
// move_word_right — EXACT landings, full left→right sweep
// ─────────────────────────────────────────────────────────────────────────

/// From offset 0, each successive `move_word_right` lands on the EXACT next
/// UAX-29 boundary: 0 → 3 → 4 → 5 → 8 → 9 → 12, then idempotent at 12.
#[test]
fn move_word_right_lands_on_each_exact_boundary_from_zero() {
    on_main(|| {
        let (registry, caret) = make(FIXTURE);
        // Control: fixture byte length is what the boundary table assumes.
        assert_eq!(FIXTURE.len(), 12, "fixture length regressed");
        assert_eq!(pos(&caret), 0, "fresh caret must start at 0");

        // Walk the boundary table forward, asserting each EXACT landing.
        for &expected in WORD_BOUNDARIES.iter().skip(1) {
            caret.move_word_right(&registry);
            assert_eq!(
                pos(&caret),
                expected,
                "move_word_right must land on the exact next UAX-29 boundary"
            );
        }
        // Already at len (12); one more move is a no-op (next_word_boundary
        // returns text.len() when pos >= text.len()).
        caret.move_word_right(&registry);
        assert_eq!(pos(&caret), 12, "move_word_right at end must stay at len");
    });
}

/// `move_word_right` from a position in the MIDDLE of a word jumps to the
/// next boundary, NOT to the next word's middle. From offset 1 (inside
/// "foo") it lands on 3 (the start of ","), proving the "strictly >" rule.
#[test]
fn move_word_right_from_mid_word_jumps_to_next_boundary() {
    on_main(|| {
        let (registry, caret) = make(FIXTURE);
        caret.set_position(CaretPos(1)); // mid "foo"
        caret.move_word_right(&registry);
        assert_eq!(
            pos(&caret),
            3,
            "from mid-word offset 1, next boundary strictly > 1 is 3"
        );
        // From offset 6 (mid "bar") the next boundary strictly > 6 is 8.
        caret.set_position(CaretPos(6));
        caret.move_word_right(&registry);
        assert_eq!(pos(&caret), 8, "from mid 'bar' (6), next boundary is 8");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// move_word_left — EXACT landings, full right→left sweep (THE AUDIT GAP)
// ─────────────────────────────────────────────────────────────────────────

/// From the document end, each successive `move_word_left` lands on the
/// EXACT previous UAX-29 boundary: 12 → 9 → 8 → 5 → 4 → 3 → 0, then
/// idempotent at 0. `move_word_left` had NO direct test before this.
#[test]
fn move_word_left_lands_on_each_exact_boundary_from_end() {
    on_main(|| {
        let (registry, caret) = make(FIXTURE);
        assert_eq!(FIXTURE.len(), 12, "fixture length regressed");
        caret.move_doc_end(&registry);
        assert_eq!(pos(&caret), 12, "move_doc_end must land on len");

        // Walk the boundary table BACKWARD, asserting each EXACT landing.
        // Skip the last element (12, the start point); iterate 9,8,5,4,3,0.
        for &expected in WORD_BOUNDARIES.iter().rev().skip(1) {
            caret.move_word_left(&registry);
            assert_eq!(
                pos(&caret),
                expected,
                "move_word_left must land on the exact previous UAX-29 boundary"
            );
        }
        // Already at 0; one more move is a no-op (prev_word_boundary returns
        // 0 when pos == 0).
        caret.move_word_left(&registry);
        assert_eq!(pos(&caret), 0, "move_word_left at start must stay at 0");
    });
}

/// `move_word_left` from a MID-word position jumps to that word's start
/// boundary, not the previous word. From offset 7 (inside "bar", [5..8)) it
/// lands on 5 (the boundary strictly < 7 nearest to it).
#[test]
fn move_word_left_from_mid_word_jumps_to_word_start() {
    on_main(|| {
        let (registry, caret) = make(FIXTURE);
        caret.set_position(CaretPos(7)); // mid "bar"
        caret.move_word_left(&registry);
        assert_eq!(
            pos(&caret),
            5,
            "from mid 'bar' (7), previous boundary strictly < 7 is 5"
        );
        // From offset 2 (mid "foo") the previous boundary strictly < 2 is 0.
        caret.set_position(CaretPos(2));
        caret.move_word_left(&registry);
        assert_eq!(pos(&caret), 0, "from mid 'foo' (2), previous boundary is 0");
    });
}

/// Word movement is a faithful inverse on this fixture: stepping right N
/// times then left N times returns to the same offsets at every step. This
/// pins the symmetry of `next_word_boundary` / `prev_word_boundary`.
#[test]
fn word_movement_right_then_left_is_inverse() {
    on_main(|| {
        let (registry, caret) = make(FIXTURE);
        // March right collecting landings.
        let mut going_right = Vec::new();
        for _ in 0..6 {
            caret.move_word_right(&registry);
            going_right.push(pos(&caret));
        }
        assert_eq!(
            going_right,
            vec![3, 4, 5, 8, 9, 12],
            "rightward landings must match the boundary table"
        );
        // Now march left; landings must be the reverse boundary sequence
        // ending at 0.
        let mut going_left = Vec::new();
        for _ in 0..6 {
            caret.move_word_left(&registry);
            going_left.push(pos(&caret));
        }
        assert_eq!(
            going_left,
            vec![9, 8, 5, 4, 3, 0],
            "leftward landings must be the inverse, ending at 0"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// char movement (move_left / move_right) — boundary clamping at 0 and len
// ─────────────────────────────────────────────────────────────────────────

/// `move_right` walks one grapheme per call and CLAMPS at `len`: repeated
/// calls past the end never exceed the document length. ASCII fixture so
/// USV count == byte count.
#[test]
fn move_right_clamps_at_len() {
    on_main(|| {
        let (registry, caret) = make("ab");
        assert_eq!("ab".len(), 2, "fixture length regressed");
        caret.move_right(&registry);
        assert_eq!(pos(&caret), 1);
        caret.move_right(&registry);
        assert_eq!(pos(&caret), 2, "second move_right reaches len");
        // Two extra moves past the end must stay pinned at len.
        caret.move_right(&registry);
        caret.move_right(&registry);
        assert_eq!(
            pos(&caret),
            2,
            "move_right must clamp at len, never exceed it"
        );
    });
}

/// `move_left` walks one grapheme per call and CLAMPS at 0: repeated calls
/// at the start never go negative (and `usize` never wraps).
#[test]
fn move_left_clamps_at_zero() {
    on_main(|| {
        let (registry, caret) = make("ab");
        caret.set_position(CaretPos(2));
        caret.move_left(&registry);
        assert_eq!(pos(&caret), 1);
        caret.move_left(&registry);
        assert_eq!(pos(&caret), 0, "second move_left reaches 0");
        // Two extra moves at the start must stay pinned at 0.
        caret.move_left(&registry);
        caret.move_left(&registry);
        assert_eq!(pos(&caret), 0, "move_left must clamp at 0, never wrap");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// home / end of line  (move_line_start / move_line_end)
// ─────────────────────────────────────────────────────────────────────────

/// FIXTURE: "alpha\nbeta\ngamma"  (bytes:  alpha=0..5, \n=5, beta=6..10,
/// \n=10, gamma=11..16). `move_line_end` walks forward to the next '\n';
/// `move_line_start` walks back to the byte AFTER the previous '\n'.
#[test]
fn line_home_and_end_land_at_newline_fences() {
    on_main(|| {
        let text = "alpha\nbeta\ngamma";
        let (registry, caret) = make(text);
        assert_eq!(text.len(), 16, "fixture length regressed");

        // From the start of "beta" (offset 6) line-end is the next '\n' @ 10.
        caret.set_position(CaretPos(6));
        caret.move_line_end(&registry);
        assert_eq!(
            pos(&caret),
            10,
            "line-end from inside 'beta' is the '\\n' at 10"
        );

        // From inside "beta" (offset 8) line-start is byte after prev '\n' = 6.
        caret.set_position(CaretPos(8));
        caret.move_line_start(&registry);
        assert_eq!(
            pos(&caret),
            6,
            "line-start from inside 'beta' is 6 (post-'\\n')"
        );

        // First line has no preceding '\n': line-start collapses to 0.
        caret.set_position(CaretPos(3));
        caret.move_line_start(&registry);
        assert_eq!(
            pos(&caret),
            0,
            "first line's line-start is 0 (no preceding '\\n')"
        );

        // Last line has no following '\n': line-end collapses to len.
        caret.set_position(CaretPos(13));
        caret.move_line_end(&registry);
        assert_eq!(
            pos(&caret),
            16,
            "last line's line-end is len (no following '\\n')"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// doc start / doc end
// ─────────────────────────────────────────────────────────────────────────

/// `move_doc_start` jumps to 0 and `move_doc_end` jumps to the model's USV
/// length, from arbitrary interior starting positions.
#[test]
fn doc_start_and_end_jump_to_extremes() {
    on_main(|| {
        let (registry, caret) = make(FIXTURE);
        caret.set_position(CaretPos(5));
        caret.move_doc_start();
        assert_eq!(pos(&caret), 0, "move_doc_start jumps to 0");
        caret.move_doc_end(&registry);
        assert_eq!(
            pos(&caret),
            12,
            "move_doc_end jumps to len (ASCII: USV==byte)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// set_primary — in-range select, out-of-range clamp, debug-assert panic
// ─────────────────────────────────────────────────────────────────────────

/// `add_cursor` builds a 3-cursor list; `set_primary` with an in-range index
/// selects that cursor and mirrors its position into the `position` Signal.
/// Cursors are kept sorted ascending by position, so the index→position map
/// is: 0→2, 1→5, 2→9.
#[test]
fn set_primary_selects_in_range_cursor() {
    on_main(|| {
        let (_registry, caret) = make(FIXTURE);
        // Fresh caret has one cursor at 0; move it to 2, then add 5 and 9.
        caret.set_position(CaretPos(2));
        caret.add_cursor(5, false);
        caret.add_cursor(9, false);
        let cursors = caret.cursors_value();
        assert_eq!(
            cursors.iter().map(|c| c.position).collect::<Vec<_>>(),
            vec![2, 5, 9],
            "cursors must be sorted ascending: [2,5,9]"
        );

        caret.set_primary(1);
        assert_eq!(caret.primary_index_value(), 1);
        assert_eq!(pos(&caret), 5, "primary index 1 maps to the cursor at 5");

        caret.set_primary(2);
        assert_eq!(caret.primary_index_value(), 2);
        assert_eq!(pos(&caret), 9, "primary index 2 maps to the cursor at 9");
    });
}

/// `set_primary` with an out-of-range index PANICS in debug builds via its
/// `debug_assert!` (tests run in debug). Panic contract per
/// src/caret.rs:1094 — message begins "Caret::set_primary: index ... out of
/// range". The single-cursor fresh caret has max index 0, so index 5 trips
/// the assert.
#[test]
#[should_panic(expected = "Caret::set_primary: index")]
fn set_primary_out_of_range_trips_debug_assert() {
    on_main(|| {
        let (_registry, caret) = make(FIXTURE);
        // One cursor only → max valid index is 0.
        caret.set_primary(5);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// clear_secondary_cursors — collapse to the primary, preserving its position
// ─────────────────────────────────────────────────────────────────────────

/// `clear_secondary_cursors` drops every cursor except the primary, resets
/// `primary_index` to 0, and preserves the primary's EXACT position (Pitfall
/// 5). Here the primary (the cursor at 9) survives as the sole cursor.
#[test]
fn clear_secondary_cursors_keeps_primary_position() {
    on_main(|| {
        let (_registry, caret) = make(FIXTURE);
        caret.set_position(CaretPos(2));
        caret.add_cursor(5, false);
        caret.add_cursor(9, true); // make the cursor at 9 the primary
        assert_eq!(pos(&caret), 9, "primary is the cursor at 9");
        assert_eq!(caret.cursors_value().len(), 3);

        caret.clear_secondary_cursors();

        let cursors = caret.cursors_value();
        assert_eq!(cursors.len(), 1, "only the primary survives");
        assert_eq!(
            cursors[0].position, 9,
            "surviving cursor is the primary @ 9"
        );
        assert_eq!(caret.primary_index_value(), 0, "primary index reset to 0");
        assert_eq!(
            pos(&caret),
            9,
            "primary position preserved across the collapse"
        );
    });
}
