//! IME totality guard — `CRATES.md` §513 #1 spec-mandated exhaustive
//! cursor-range invariant pin (openapp-platform audit Rank 16).
//!
//! Reinforces the just-landed `on_preedit` mid-codepoint snap fix
//! (SA-IME-snap, audit Rank 2; see `src/ime.rs` and its inline regression
//! `preedit_in_range_mid_codepoint_cursor_snaps_to_char_boundary`). Where
//! that inline test pins a hand-picked set of CJK cases, this file is the
//! *totality* witness: it EXHAUSTIVELY enumerates every `(c0, c1)` byte pair
//! — including mid-codepoint, reversed, and out-of-range offsets — over a
//! fixed set of multi-byte strings and asserts the public
//! [`ImeStateMachine`] contract holds for ALL of them:
//!
//! 1. `on_preedit` never panics (this binary is built with
//!    `debug_assertions`, so the `is_char_boundary` debug_asserts inside
//!    `on_preedit` are live — a malformed snap would abort the test).
//! 2. Whenever `state()` is `Composing { preedit_text: t, cursor_range:
//!    (a, b) }`, the documented invariant `a <= b <= t.len()` holds AND
//!    both `t.is_char_boundary(a)` and `t.is_char_boundary(b)` are true.
//!
//! It also pins the `cursor: None` default (caret at end of preedit,
//! `(len, len)`) and asserts an exhaustive `on_preedit → on_commit →
//! on_disabled` sequence over the fixed strings always lands in a documented
//! state and never panics.
//!
//! `ImeStateMachine` is `pub` with no `__test-support` gate (matching
//! `ime_composition_cap_c53.rs`, which imports it ungated), so this file
//! needs no `#![cfg(...)]` header.

use openapp_platform::ime::{ImeState, ImeStateMachine, ImeTransition};

/// The fixed corpus of preedit strings. Spans the boundary classes the IME
/// translation layer can hand us: empty, pure-ASCII single char, a 3-byte
/// CJK hiragana, two of them, an ASCII+emoji+ASCII mix (the emoji is a
/// 4-byte codepoint), and an accented-Latin string (`é` is a 2-byte
/// codepoint here, U+00E9 precomposed). Together these exercise 1-, 2-, 3-,
/// and 4-byte codepoints plus zero-length input.
const CORPUS: &[&str] = &["", "a", "あ", "あい", "a😀b", "héllo"];

/// Assert the documented `Composing` cursor-range invariant for one state.
///
/// Holds the totality contract (audit Rank 16): if and only if the machine
/// is `Composing`, the byte range must be ordered, in-bounds of the stored
/// preedit, and both endpoints must fall on UTF-8 char boundaries. `Idle` is
/// vacuously fine — it carries no range.
fn assert_composing_invariant(state: &ImeState, ctx: &str) {
    if let ImeState::Composing {
        preedit_text,
        cursor_range,
    } = state
    {
        let (a, b) = *cursor_range;
        assert!(
            a <= b,
            "{ctx}: cursor_range start {a} > end {b} (must be ordered)",
        );
        assert!(
            b <= preedit_text.len(),
            "{ctx}: cursor_range end {b} > preedit_text.len() {} (out of bounds)",
            preedit_text.len(),
        );
        assert!(
            preedit_text.is_char_boundary(a),
            "{ctx}: cursor_range start {a} not on a UTF-8 char boundary in {preedit_text:?}",
        );
        assert!(
            preedit_text.is_char_boundary(b),
            "{ctx}: cursor_range end {b} not on a UTF-8 char boundary in {preedit_text:?}",
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine::on_preedit over EVERY (c0,c1) byte pair (incl. mid-codepoint/reversed/out-of-range) on a fixed multi-byte corpus never panics and any resulting Composing state satisfies a<=b<=t.len() with both endpoints on char boundaries
/// Audit Rank 16 (CRATES.md §513 #1). EXHAUSTIVE totality: for every corpus
/// string and every `(c0, c1)` with `c0, c1 in 0..=len` — covering
/// mid-codepoint offsets, reversed pairs (`c0 > c1`), and offsets *past* the
/// string length — `on_preedit` must not panic, and any resulting
/// `Composing` state must satisfy `a <= b <= t.len()` with both endpoints on
/// UTF-8 char boundaries. This is the spec-mandated guard that the
/// mid-codepoint snap (audit Rank 2) holds for the FULL input space, not
/// just the curated CJK cases pinned inline in `src/ime.rs`.
#[test]
fn on_preedit_cursor_range_invariant_is_total_over_all_byte_offsets() {
    for &s in CORPUS {
        let len = s.len();
        // Enumerate every byte offset in `0..=len` for both endpoints,
        // including the equal, reversed, and out-of-range (`> len`) cases.
        // `len + 2` reaches one and two bytes past the end to pin the
        // length-clamp arm explicitly.
        for c0 in 0..=len + 2 {
            for c1 in 0..=len + 2 {
                let mut sm = ImeStateMachine::new();
                // (1) Must not panic — the live debug_asserts inside
                // `on_preedit` are the tripwire for a bad snap.
                let transition = sm.on_preedit(s, Some((c0, c1)));

                // An empty preedit transitions to Idle (NoChange from a
                // fresh machine); anything non-empty must be Composing.
                if s.is_empty() {
                    assert_eq!(
                        sm.state(),
                        &ImeState::Idle,
                        "empty preedit must leave the machine Idle",
                    );
                    assert_eq!(
                        transition,
                        ImeTransition::NoChange,
                        "empty preedit from a fresh machine is NoChange",
                    );
                } else {
                    assert!(
                        matches!(sm.state(), ImeState::Composing { .. }),
                        "non-empty preedit {s:?} must enter Composing (cursor {:?})",
                        (c0, c1),
                    );
                }

                // (2) The core totality invariant, for every offset pair.
                let ctx = format!("preedit {s:?} cursor ({c0}, {c1})");
                assert_composing_invariant(sm.state(), &ctx);
            }
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine::on_preedit with cursor=None substitutes (len,len) — caret at end of preedit — for every non-empty multi-byte corpus string, and the substituted range lands on char boundaries
/// Audit Rank 16 (CRATES.md §513 #1). `on_preedit(s, None)` must substitute
/// `(s.len(), s.len())` — caret after the entire preedit — for every
/// non-empty corpus string. Because the corpus ends on char boundaries by
/// construction, the substituted range is trivially valid; this pins the
/// documented `None` default across the multi-byte set rather than a single
/// hand-picked string.
#[test]
fn on_preedit_cursor_none_defaults_to_end_of_preedit() {
    for &s in CORPUS {
        let mut sm = ImeStateMachine::new();
        sm.on_preedit(s, None);

        match sm.state() {
            ImeState::Idle => assert!(
                s.is_empty(),
                "only the empty preedit may leave the machine Idle, got {s:?} Idle",
            ),
            ImeState::Composing {
                preedit_text,
                cursor_range,
            } => {
                assert_eq!(preedit_text, s, "preedit must be stored verbatim");
                assert_eq!(
                    *cursor_range,
                    (s.len(), s.len()),
                    "cursor=None must default to (len, len) for {s:?}",
                );
                let ctx = format!("None-cursor preedit {s:?}");
                assert_composing_invariant(sm.state(), &ctx);
            }
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=exhaustive on_preedit→on_commit→on_disabled sequencing over the corpus (with mid-codepoint cursors) always lands in a documented Idle/Composing state, commit text round-trips, and the final state is Idle — never panics
/// Audit Rank 16 (CRATES.md §513 #1). An arbitrary
/// `on_preedit → on_commit → on_disabled` sequence over the fixed corpus
/// must always yield a documented state and never panic. We drive a
/// mid-codepoint cursor `(1, 1)` (inside the first codepoint for the
/// multi-byte strings) into `on_preedit` to keep the snap live, then commit
/// each corpus string and confirm the transition + final-Idle contract.
#[test]
fn preedit_commit_disabled_sequence_is_total_over_corpus() {
    for &preedit in CORPUS {
        for &commit in CORPUS {
            let mut sm = ImeStateMachine::new();

            // A mid-codepoint cursor — `(1, 1)` lands inside the 3-byte
            // hiragana / 4-byte emoji's leading codepoint, exercising the
            // snap on the way into Composing. Must not panic.
            let _ = sm.on_preedit(preedit, Some((1, 1)));
            assert_composing_invariant(sm.state(), &format!("seq preedit {preedit:?}"));

            // Commit always returns the machine to Idle; the transition
            // carries the commit text verbatim iff it is non-empty.
            let commit_transition = sm.on_commit(commit);
            assert_eq!(
                sm.state(),
                &ImeState::Idle,
                "on_commit must always return state to Idle (commit {commit:?})",
            );
            if commit.is_empty() {
                assert_eq!(
                    commit_transition,
                    ImeTransition::NoChange,
                    "empty commit is NoChange",
                );
            } else {
                assert_eq!(
                    commit_transition,
                    ImeTransition::Commit {
                        text: commit.to_owned(),
                    },
                    "non-empty commit must round-trip the text verbatim",
                );
            }

            // Disabled while already Idle (post-commit) is NoChange and is
            // idempotent; the final state is the documented Idle. Must not
            // panic.
            let disabled_transition = sm.on_disabled();
            assert_eq!(
                disabled_transition,
                ImeTransition::NoChange,
                "on_disabled while Idle is NoChange (after commit {commit:?})",
            );
            assert_eq!(
                sm.state(),
                &ImeState::Idle,
                "final state after preedit→commit→disabled must be Idle",
            );
        }
    }
}
