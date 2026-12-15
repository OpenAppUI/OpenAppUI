//! P1.10.13 L10 seam — multi-cursor invariants (sorted, primary_index
//! valid, no duplicates).
//!
//! **Producer:** programmatic multi-cursor operations
//! (`Caret::add_cursor`, `Caret::clear_secondary_cursors`,
//! `Caret::set_primary`, `Caret::for_each_cursor`).
//!
//! **Consumer:** `Caret::cursors_signal` Signal + `Caret::primary_index_signal`.
//!
//! # The caret-state-transition this test pins
//!
//! Multi-cursor invariants documented at
//! `crates/openapp-text/src/caret.rs:430-447`:
//! - Cursors are sorted by position (ascending).
//! - No two cursors share a position (dedup-by-position).
//! - `primary_index` is always a valid index into the cursor list.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a future refactor that reorders the dedup +
//! sort sequence in `mutate_primary` (caret.rs:945-976) or
//! `add_cursor` (caret.rs:695-753) silently breaks the invariants.
//! Possible defect shapes: cursors out of order, duplicate positions,
//! primary_index pointing past the end of the cursor list.
//!
//! # Mutation-resistance witness
//!
//! Reverting the `new_cursors.sort_by_key(|c| c.position)` call in
//! `add_cursor` (caret.rs:726) leaves cursors unsorted; sub-test (b)
//! turns RED. Reverting the `dedup_by_key` call leaves duplicates;
//! sub-test (c)-style invariants RED.

#![forbid(unsafe_code)]

use openapp_text::caret::{Caret, CursorPos, TextModelRegistryImpl};
use openapp_text::model::TextModel;

use openapp_test_worker::on_main;

fn make_caret(text: &str) -> Caret {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(text.to_string()));
    let id = registry.register(model);
    Caret::new(id)
}

/// **L10 — multi-cursor invariants.**
#[test]
fn seam_caret_multi_cursor_invariants_sorted_and_primary_index_valid() {
    on_main(|| {
        let caret = make_caret("abcdefghij");

        // (a) Default: single cursor at 0, primary_index = 0.
        assert_eq!(
            caret.cursors_value().len(),
            1,
            "L10 (a): single cursor by default"
        );
        assert_eq!(
            caret.primary_index_value(),
            0,
            "L10 (a): primary_index = 0 by default"
        );
        assert_eq!(
            caret.cursors_value()[0],
            CursorPos::point(0),
            "L10 (a): default cursor at position 0"
        );

        // (b) Add a second cursor at position 5; sorted by position.
        caret.add_cursor(5, false);
        let cursors_b = caret.cursors_value();
        assert_eq!(cursors_b.len(), 2, "L10 (b): 2 cursors after add_cursor(5)");
        assert!(
            cursors_b[0].position < cursors_b[1].position,
            "L10 (b) BINDING: cursors MUST be sorted ascending. Got \
             positions [{}, {}].",
            cursors_b[0].position,
            cursors_b[1].position
        );
        assert_eq!(
            cursors_b[0].position, 0,
            "L10 (b): first cursor at position 0"
        );
        assert_eq!(
            cursors_b[1].position, 5,
            "L10 (b): second cursor at position 5"
        );

        // primary_index still points at the original cursor (position 0
        // because make_primary == false).
        let primary_idx_b = caret.primary_index_value();
        assert!(
            primary_idx_b < cursors_b.len(),
            "L10 (b) BINDING: primary_index ({}) MUST be a valid index \
             into cursors (len {}).",
            primary_idx_b,
            cursors_b.len()
        );
        assert_eq!(
            cursors_b[primary_idx_b].position, 0,
            "L10 (b): primary cursor still at position 0 (original)"
        );

        // (c) Add cursor at 3 — insertion between existing two.
        // Cursors after: [0, 3, 5]. Strictly sorted.
        caret.add_cursor(3, false);
        let cursors_c = caret.cursors_value();
        assert_eq!(cursors_c.len(), 3, "L10 (c): 3 cursors");
        let positions_c: Vec<usize> = cursors_c.iter().map(|c| c.position).collect();
        assert_eq!(
            positions_c,
            vec![0, 3, 5],
            "L10 (c) BINDING: cursors sorted ascending after middle \
             insertion. Got {:?}",
            positions_c
        );
        // No duplicates.
        for i in 1..cursors_c.len() {
            assert_ne!(
                cursors_c[i - 1].position,
                cursors_c[i].position,
                "L10 (c) BINDING: no two cursors may share a position"
            );
        }

        // (d) Add duplicate cursor at 3 — must be silently dropped
        // (existing wins per the invariant in add_cursor at caret.rs:
        // 708-722).
        caret.add_cursor(3, false);
        let cursors_d = caret.cursors_value();
        assert_eq!(
            cursors_d.len(),
            3,
            "L10 (d) BINDING: duplicate-position add MUST be silently \
             dropped (no two cursors share a position invariant). \
             Got len {}.",
            cursors_d.len()
        );

        // (e) Move primary to position 8 via set_position — primary
        // still must be a valid index, list stays sorted.
        // (set_position operates on primary, which is at 0; moves it
        // to 8.)
        caret.set_position(openapp_text::CaretPos(8));
        let cursors_e = caret.cursors_value();
        let primary_idx_e = caret.primary_index_value();
        let positions_e: Vec<usize> = cursors_e.iter().map(|c| c.position).collect();
        // Cursors: previous primary (was at 0) moved to 8.
        // After sort: [3, 5, 8].
        assert_eq!(
            positions_e,
            vec![3, 5, 8],
            "L10 (e) BINDING: after primary moves past secondary \
             cursors, list re-sorted ascending. Got {:?}.",
            positions_e
        );
        assert!(
            primary_idx_e < cursors_e.len(),
            "L10 (e) BINDING: primary_index ({}) stays valid post-sort \
             (len {}).",
            primary_idx_e,
            cursors_e.len()
        );
        // The primary's new position is 8 — find it in the sorted list
        // (must be at index 2).
        assert_eq!(
            cursors_e[primary_idx_e].position, 8,
            "L10 (e): primary cursor's position is 8 post-set_position"
        );

        // (f) clear_secondary_cursors keeps the primary's position;
        // primary_index resets to 0; cursors len == 1.
        caret.clear_secondary_cursors();
        let cursors_f = caret.cursors_value();
        assert_eq!(
            cursors_f.len(),
            1,
            "L10 (f) BINDING: clear_secondary_cursors leaves exactly \
             1 cursor"
        );
        assert_eq!(
            caret.primary_index_value(),
            0,
            "L10 (f) BINDING: primary_index resets to 0"
        );
        assert_eq!(
            cursors_f[0].position, 8,
            "L10 (f) BINDING: primary's position is preserved through \
             clear_secondary_cursors. Got {}.",
            cursors_f[0].position
        );

        // (g) for_each_cursor preserves sorted invariant. Add a second
        // cursor, then shift all by +1; assert still sorted.
        caret.add_cursor(2, false);
        caret.for_each_cursor(|_idx, mut c: CursorPos| {
            c.position += 1;
            c
        });
        let cursors_g = caret.cursors_value();
        for i in 1..cursors_g.len() {
            assert!(
                cursors_g[i - 1].position < cursors_g[i].position,
                "L10 (g) BINDING: for_each_cursor preserves sorted \
                 invariant. Got positions {:?}.",
                cursors_g.iter().map(|c| c.position).collect::<Vec<_>>()
            );
        }
        let primary_idx_g = caret.primary_index_value();
        assert!(
            primary_idx_g < cursors_g.len(),
            "L10 (g) BINDING: primary_index stays valid after \
             for_each_cursor"
        );

        // (h) The read-only `primary_index_signal()` PROJECTION reflects
        // the canonical primary index after derived settlement. Per
        // docs/selection-text-inventory.md line 21 ("Settlement and
        // command semantics"): the projection "do[es] not synchronously
        // refresh [itself] when a source is written … read it after
        // normal derived settlement." A bare `set_primary` in a test does
        // not settle on its own, so we settle explicitly, then the tracked
        // projection read MUST agree with the canonical `primary_index_value()`
        // (doc line 58: "Captured read-only projection tests explicitly
        // settle; immediate-value tests use canonical getters"). This is
        // the reactive counterpart of the canonical reads above — both the
        // canonical getter and the projection observe the ONE `Signal<
        // CursorState>`; they must never diverge.
        let primary_signal = caret.primary_index_signal();
        // Move the primary onto the first cursor so the projection has a
        // non-trivial value to settle to (the primary was at the last
        // cursor after the +1 shift above).
        caret.set_primary(0);
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            primary_signal.peek(),
            caret.primary_index_value(),
            "L10 (h) BINDING: the `primary_index_signal()` projection MUST \
             reflect the canonical `primary_index_value()` after derived \
             settlement (docs/selection-text-inventory.md lines 21 + 58)."
        );
        assert!(
            primary_signal.peek() < caret.cursors_value().len(),
            "L10 (h) BINDING: the settled projection stays a valid index \
             into cursors."
        );
    });
}
