//! Coverage tests for `src/caret.rs` — multi-cursor merge-on-collision
//! discipline, `set_primary` bounds-clamping, the `TextModelRegistryImpl`
//! lifecycle + IME-bridge trait surface, and the `Caret` construction
//! getters.
//!
//! # Why this file exists
//!
//! The pre-existing `caret_compile_witness.rs` is purely TYPE-LEVEL — it
//! explicitly refuses to construct a live `Caret` because `Caret::new`
//! touches the `openapp-signals` runtime, which captures the first-
//! touching `ThreadId` in a process-wide `OnceLock` and debug-panics on
//! any later cross-thread access (`crates/openapp-signals/src/runtime.rs`).
//! Cargo runs every `#[test]` on its own worker thread, so the live
//! multi-cursor mutation paths (`add_cursor` / `for_each_cursor` /
//! `notify_edit_at` / `mutate_primary` / `set_primary`) had ZERO
//! integration coverage of their RUNTIME behavior. This file routes every
//! Signal-touching body through a single shared worker thread (the
//! `on_main` harness mirrored from `caret.rs`'s `#[cfg(test)]` module) so
//! the live paths can be exercised.
//!
//! # Targets (src/caret.rs)
//!
//! - **Lines 312–339** — `TextModelRegistryImpl::with_mut` / `unregister`
//!   / `len` / `is_empty` (registry lifecycle).
//! - **Lines 381–467** — the IME-bridge `TextModelRegistry` trait impl:
//!   `ime_set_composition`, `ime_commit_composition`, `ime_replace`,
//!   `ime_composition_range`, `ime_text_len`, `caret_pos_to_byte_for`,
//!   `byte_to_caret_pos_for`, including the `from_token_checked(0) ->
//!   None -> false/None` short-circuit arms.
//! - **Lines 502–504** — `install_default_text_model_registry_factory`
//!   (idempotent install).
//! - **`Caret::model_id` + clone-shares-`visible_signal`** — the surviving
//!   construction getters (the per-caret blink-driver getter was retired).
//! - **dedup_by_key sites (≈1062 / 1175 / 1226)** — multi-cursor
//!   merge-on-collision: when two cursors collide on one position exactly
//!   one survives AND `primary_index` still resolves to a live cursor at
//!   the primary's preserved position.
//! - **`set_primary` (≈1091)** — debug-assert panic on out-of-range +
//!   the documented release-build clamp to `len()-1`.

use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{BytePos, Caret, CaretPos, CursorPos, TextModel};
use openapp_widget::{TextModelRegistry, TextModelToken};

// ────────────────────────────────────────────────────────────────────
// Single-worker-thread harness (mirrors caret.rs's `#[cfg(test)]`
// module). The signal runtime captures the first-touching ThreadId in
// a process-wide OnceLock; subsequent access from a different thread
// debug-panics. Cargo spawns each `#[test]` body on its own worker
// thread, so we route every Signal-touching body through ONE worker
// thread that is the only thread to touch the signal runtime.
// ────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton worker thread; propagate panics back.
use openapp_test_worker::on_main;

/// Register `text` as a fresh `String` model and return the registry +
/// a `Caret` bound to it.
fn make_registry_and_caret(text: &str) -> (TextModelRegistryImpl, Caret) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(text.to_string()));
    let id = registry.register(model);
    let caret = Caret::new(id);
    (registry, caret)
}

/// Read the live cursor list off the worker thread (positions only).
fn positions(caret: &Caret) -> Vec<usize> {
    caret.cursors_value().iter().map(|c| c.position).collect()
}

// ════════════════════════════════════════════════════════════════════
// Group A — multi-cursor MERGE-ON-COLLISION (dedup_by_key sites)
// ════════════════════════════════════════════════════════════════════

/// `for_each_cursor` (dedup site ≈caret.rs:1062): two distinct cursors
/// mapped onto the SAME position must collapse to exactly one survivor,
/// and `primary_index` must still resolve to a live cursor at the
/// primary's post-map position.
#[test]
fn for_each_cursor_merges_collision_keeps_primary_valid() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        // Three cursors at 2, 5, 8; make the cursor at 5 the primary.
        caret.add_cursor(5, false);
        caret.add_cursor(8, false);
        caret.add_cursor(2, false);
        assert_eq!(positions(&caret), vec![0, 2, 5, 8]);
        // Primary the cursor at 5.
        let idx5 = caret
            .cursors_value()
            .iter()
            .position(|c| c.position == 5)
            .unwrap();
        caret.set_primary(idx5);
        assert_eq!(caret.position_value(), CaretPos(5));

        // Map: collapse 2 AND 8 both onto 5 (creating a 3-way tie at 5).
        caret.for_each_cursor(|_i, c| {
            if c.position == 2 || c.position == 8 {
                CursorPos::point(5)
            } else {
                c
            }
        });

        // Exactly one survivor at 5 — the three colliders merged.
        let after = positions(&caret);
        assert_eq!(
            after,
            vec![0, 5],
            "collision must collapse to one cursor at 5"
        );
        assert_eq!(after.iter().filter(|&&p| p == 5).count(), 1);

        // primary_index resolves to a LIVE cursor whose position is the
        // primary's post-map position (5).
        let pidx = caret.primary_index_value();
        let cursors = caret.cursors_value();
        assert!(
            pidx < cursors.len(),
            "primary_index must point at a live cursor"
        );
        assert_eq!(cursors[pidx].position, 5);
        // The mirrored position Signal agrees.
        assert_eq!(caret.position_value(), CaretPos(5));
    });
}

/// `notify_edit_at` (dedup site ≈caret.rs:1175): a wholly-removed range
/// that swallows two cursors collapses them to one survivor at
/// `at + inserted_len`, and the primary (which was inside the removed
/// range) is preserved as the survivor's position.
#[test]
fn notify_edit_at_collision_inside_removed_range_dedups_and_preserves_primary() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        // Cursors at 3 and 6 (plus the default at 0).
        caret.add_cursor(3, false);
        caret.add_cursor(6, false);
        assert_eq!(positions(&caret), vec![0, 3, 6]);
        // Primary the cursor at 3 (it sits INSIDE the range we remove).
        let idx3 = caret
            .cursors_value()
            .iter()
            .position(|c| c.position == 3)
            .unwrap();
        caret.set_primary(idx3);
        assert_eq!(caret.position_value(), CaretPos(3));

        // Remove bytes [2, 8) (removed_len = 6), insert 1 byte. Both 3
        // and 6 are inside [2, 8) so both clamp to at+inserted = 3.
        caret.notify_edit_at(2, 6, 1);

        // Cursor 0 stays at 0 (before `at`); 3 and 6 both clamp to 3 and
        // dedup to one survivor.
        let after = positions(&caret);
        assert_eq!(
            after,
            vec![0, 3],
            "both clamped-to-3 cursors merge into one"
        );
        assert_eq!(after.iter().filter(|&&p| p == 3).count(), 1);

        // Primary preserved at the survivor position (3) and index valid.
        let pidx = caret.primary_index_value();
        let cursors = caret.cursors_value();
        assert!(pidx < cursors.len());
        assert_eq!(cursors[pidx].position, 3);
        assert_eq!(caret.position_value(), CaretPos(3));
    });
}

/// `notify_edit_at` shift arithmetic for cursors strictly past the edit:
/// a pure insertion of N bytes at `at` pushes every cursor at-or-past
/// `at` forward by N (no collision). Strong oracle on each shifted pos.
#[test]
fn notify_edit_at_pure_insertion_shifts_trailing_cursors() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        caret.add_cursor(2, false);
        caret.add_cursor(7, false);
        assert_eq!(positions(&caret), vec![0, 2, 7]);

        // Insert 3 bytes at offset 2 (removed_len = 0): cursor 0 stays;
        // cursors >= 2 shift by +3.
        caret.notify_edit_at(2, 0, 3);
        assert_eq!(positions(&caret), vec![0, 5, 10]);
    });
}

/// `mutate_primary` (dedup site ≈caret.rs:1226): driving the primary
/// (via `set_position`) ONTO a secondary cursor's position collapses the
/// two and the primary survives at the moved-to position with a valid
/// index. Exercises the dedup-after-sort in the shared `mutate_primary`
/// helper that every single-cursor convenience method funnels through.
#[test]
fn mutate_primary_onto_secondary_dedups_primary_survives() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        // Default cursor at 0 is primary; add a secondary at 4.
        caret.add_cursor(4, false);
        assert_eq!(positions(&caret), vec![0, 4]);
        // Primary stays the cursor at 0 (add_cursor with make_primary=false
        // keeps the existing primary, whose position is 0).
        let pidx0 = caret.primary_index_value();
        assert_eq!(caret.cursors_value()[pidx0].position, 0);

        // Move the primary onto position 4 — collides with the secondary.
        caret.set_position(CaretPos(4));

        let after = positions(&caret);
        assert_eq!(
            after,
            vec![4],
            "primary moved onto secondary collapses to one cursor"
        );
        let pidx = caret.primary_index_value();
        let cursors = caret.cursors_value();
        assert!(pidx < cursors.len());
        assert_eq!(cursors[pidx].position, 4);
        assert_eq!(caret.position_value(), CaretPos(4));
    });
}

/// `add_cursor` collision arm (caret.rs:959–978): adding a cursor at an
/// ALREADY-OCCUPIED position is a no-op for the cursor list, but with
/// `make_primary = true` it re-primaries onto the existing cursor.
#[test]
fn add_cursor_at_occupied_position_is_noop_but_can_reprimary() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        caret.add_cursor(5, false);
        assert_eq!(positions(&caret), vec![0, 5]);

        // Re-add at 5 with make_primary=true: list unchanged, but primary
        // now points at the existing cursor at 5.
        caret.add_cursor(5, true);
        assert_eq!(
            positions(&caret),
            vec![0, 5],
            "duplicate add must not grow the list"
        );
        let pidx = caret.primary_index_value();
        assert_eq!(caret.cursors_value()[pidx].position, 5);
        assert_eq!(caret.position_value(), CaretPos(5));
    });
}

// ════════════════════════════════════════════════════════════════════
// Group B — set_primary bounds discipline (caret.rs:1091)
// ════════════════════════════════════════════════════════════════════

/// `set_primary` with an in-range index updates the primary + mirror.
#[test]
fn set_primary_in_range_selects_that_cursor() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        caret.add_cursor(3, false);
        caret.add_cursor(6, false);
        assert_eq!(positions(&caret), vec![0, 3, 6]);

        caret.set_primary(2); // the cursor at position 6
        assert_eq!(caret.primary_index_value(), 2);
        assert_eq!(caret.position_value(), CaretPos(6));
    });
}

/// `set_primary` out-of-range panics on the debug_assert (tests run in
/// debug, so the assert fires). Substring matches the real message at
/// caret.rs:1096 ("Caret::set_primary: index ... out of range").
#[test]
#[should_panic(expected = "out of range")]
fn set_primary_out_of_range_debug_asserts() {
    on_main(|| {
        let (_reg, caret) = make_registry_and_caret("0123456789");
        caret.add_cursor(3, false);
        // len == 2 (positions 0 and 3); index 9 is out of range.
        caret.set_primary(9);
    });
}

// ════════════════════════════════════════════════════════════════════
// Group C — TextModelRegistryImpl lifecycle (caret.rs:312–339)
// ════════════════════════════════════════════════════════════════════

/// `with_mut` mutates the registered model in place; `with` reads it
/// back; `len` / `is_empty` track the model count; `unregister` drops it
/// (after which `with` returns `None`).
#[test]
fn registry_with_mut_unregister_len_is_empty() {
    // No Signals here — registry-only — but route through on_main anyway
    // for uniformity and to avoid any incidental runtime touch.
    on_main(|| {
        let mut registry = TextModelRegistryImpl::new();
        assert!(registry.is_empty());
        assert_eq!(registry.len(), 0);

        let id = registry.register(Box::new(openapp_text::GapBuffer::from("abc")));
        assert!(!registry.is_empty());
        assert_eq!(registry.len(), 1);

        // with_mut: append a char to the model.
        let len_after_edit = registry
            .with_mut(id, |m| {
                m.replace(m.len()..m.len(), "d").expect("append ok");
                m.len()
            })
            .expect("model present");
        assert_eq!(len_after_edit, BytePos(4));

        // with: confirm the mutation is observable through an immutable
        // borrow.
        let text_len = registry.with(id, |m| m.len()).expect("model present");
        assert_eq!(text_len, BytePos(4));

        // unregister drops it; the count returns to zero and `with`
        // returns None for the dead id.
        registry.unregister(id);
        assert!(registry.is_empty());
        assert_eq!(registry.len(), 0);
        assert!(registry.with(id, |m| m.len()).is_none());
        assert!(registry.with_mut(id, |m| m.len()).is_none());
    });
}

// ════════════════════════════════════════════════════════════════════
// Group D — IME-bridge TextModelRegistry trait surface (caret.rs:381–467)
// ════════════════════════════════════════════════════════════════════

/// IME composition lifecycle through the erased trait: set composition,
/// observe the live composition range, commit, observe it cleared.
/// `count()` reflects the single registered model.
#[test]
fn ime_set_composition_then_commit_via_trait() {
    on_main(|| {
        let mut registry = TextModelRegistryImpl::new();
        let id = registry.register(Box::new(openapp_text::GapBuffer::from("ab")));
        let token: TextModelToken = id.to_token();
        assert_eq!(registry.count(), 1);

        // No composition initially.
        assert_eq!(registry.ime_composition_range(token), None);

        // Set a composition "XYZ" over [2, 2) (insert at end).
        let ok = registry.ime_set_composition(token, 2..2, "XYZ");
        assert!(ok, "ime_set_composition must succeed for a live token");

        // The composition range is now observable and spans 3 inserted
        // bytes starting at 2.
        assert_eq!(registry.ime_composition_range(token), Some(2..5));

        // ime_text_len reflects the model length WITH the composition
        // text inserted: "ab" (2) + "XYZ" (3) = 5.
        assert_eq!(registry.ime_text_len(token), Some(5));

        // Commit drops the composition state.
        let committed = registry.ime_commit_composition(token);
        assert!(committed, "commit must succeed for a live token");
        assert_eq!(registry.ime_composition_range(token), None);
        // Length is unchanged by the commit (text stays).
        assert_eq!(registry.ime_text_len(token), Some(5));
    });
}

/// `ime_replace` through the trait returns the new end offset and
/// actually mutates the model.
#[test]
fn ime_replace_returns_new_end_and_mutates() {
    on_main(|| {
        let mut registry = TextModelRegistryImpl::new();
        let id = registry.register(Box::new(openapp_text::GapBuffer::from("hello")));
        let token = id.to_token();

        // Replace "hello" (0..5) with "hi" -> new end is at byte 2.
        let new_end = registry.ime_replace(token, 0..5, "hi");
        assert_eq!(new_end, Some(2));
        // The model now reads "hi" (len 2).
        assert_eq!(registry.ime_text_len(token), Some(2));
    });
}

/// The CaretPos<->BytePos bridge methods round-trip through the model.
/// For an ASCII model byte offsets == USV counts; for a multibyte model
/// they DIFFER, which the bridge must respect.
#[test]
fn ime_caret_byte_bridge_round_trips_ascii_and_multibyte() {
    on_main(|| {
        let mut registry = TextModelRegistryImpl::new();

        // ASCII model: identity.
        let ascii = registry.register(Box::new(openapp_text::GapBuffer::from("abcd")));
        let at = ascii.to_token();
        assert_eq!(registry.caret_pos_to_byte_for(at, 3), Some(3));
        assert_eq!(registry.byte_to_caret_pos_for(at, 3), Some(3));

        // Multibyte model: "café" is 5 bytes / 4 USVs. USV index 4
        // (after the 'é') maps to byte 5; byte 5 maps back to USV 4.
        let cafe = registry.register(Box::new(openapp_text::GapBuffer::from("café")));
        let ct = cafe.to_token();
        assert_eq!(registry.caret_pos_to_byte_for(ct, 4), Some(5));
        assert_eq!(registry.byte_to_caret_pos_for(ct, 5), Some(4));
        // USV 3 (between 'f' and 'é') is byte 3 (é starts at byte 3).
        assert_eq!(registry.caret_pos_to_byte_for(ct, 3), Some(3));
    });
}

/// Every IME-bridge method short-circuits to the documented "no model"
/// answer when handed the zero token (the NoopTextModelRegistry / unwired
/// sentinel) — exercises the `from_token_checked(0) -> None` arms at
/// caret.rs:387/395/407/423/436/449.
#[test]
fn ime_bridge_zero_token_short_circuits() {
    on_main(|| {
        let registry = TextModelRegistryImpl::new();
        let zero = TextModelToken::new(0);

        // The mutating bridges that return bool -> false.
        let mut reg_mut = TextModelRegistryImpl::new();
        assert!(!reg_mut.ime_set_composition(zero, 0..0, "x"));
        assert!(!reg_mut.ime_commit_composition(zero));
        assert_eq!(reg_mut.ime_replace(zero, 0..0, "x"), None);

        // The reading bridges -> None.
        assert_eq!(registry.ime_composition_range(zero), None);
        assert_eq!(registry.ime_text_len(zero), None);
        assert_eq!(registry.caret_pos_to_byte_for(zero, 0), None);
        assert_eq!(registry.byte_to_caret_pos_for(zero, 0), None);
    });
}

/// An UNKNOWN (non-zero, never-registered) token also yields the empty
/// answer: `from_token_checked` succeeds but `with`/`with_mut` miss in
/// the map (caret.rs:307/317 -> `None`).
#[test]
fn ime_bridge_unknown_nonzero_token_is_empty() {
    on_main(|| {
        // Register one model so the minter has advanced, then build a
        // token that was never issued.
        let mut registry = TextModelRegistryImpl::new();
        let _id = registry.register(Box::new(openapp_text::GapBuffer::from("a")));
        let bogus = TextModelToken::new(999_999);

        assert_eq!(registry.ime_text_len(bogus), None);
        assert_eq!(registry.ime_composition_range(bogus), None);
        assert!(!registry.ime_set_composition(bogus, 0..0, "x"));
        assert!(!registry.ime_commit_composition(bogus));
        assert_eq!(registry.ime_replace(bogus, 0..0, "x"), None);
        assert_eq!(registry.caret_pos_to_byte_for(bogus, 0), None);
        assert_eq!(registry.byte_to_caret_pos_for(bogus, 0), None);
    });
}

// ════════════════════════════════════════════════════════════════════
// Group E — factory install + Caret getters (caret.rs:502–504, 623–630)
// ════════════════════════════════════════════════════════════════════

/// `install_default_text_model_registry_factory` is idempotent — calling
/// it twice does not panic (the OnceLock behind the factory ignores the
/// second `set`). Strong oracle: a registry constructed through the
/// installed factory hook is functional (registers + reads a model).
#[test]
fn install_default_factory_is_idempotent_and_functional() {
    on_main(|| {
        // Two installs must not panic.
        openapp_text::install_default_text_model_registry_factory();
        openapp_text::install_default_text_model_registry_factory();

        // The installed factory produces a working registry via the
        // openapp-widget hook.
        let mut produced = openapp_widget::make_text_model_registry_default();
        let token = produced.register_any(openapp_text::pack_text_model(Box::new(
            openapp_text::GapBuffer::from("wired"),
        )));
        assert_ne!(
            token.raw(),
            0,
            "installed factory must mint a real (non-zero) token"
        );
        assert_eq!(produced.ime_text_len(token), Some(5));
        assert_eq!(produced.count(), 1);
    });
}

/// `Caret::model_id` returns exactly the id the caret was bound to, and a
/// cloned `Caret` shares the SAME visibility `Signal`. The focus-gated-blink
/// rewrite retired the per-caret blink-driver apparatus; the surviving
/// clone-sharing contract is the `visible` Signal a clone copies by value —
/// `Signal<bool>` is `Copy`, so both handles point at the same SignalCell. We
/// assert that via `Signal::id` identity plus a cross-handle write.
///
/// Migrated from the old caret-getter coverage test (which asserted `Rc::ptr_eq`
/// on the now-deleted per-caret blink-driver handle): the blink is no longer
/// driver-backed, so the clone-sharing invariant is re-pinned on the caret's own
/// `visible_signal`.
#[test]
fn caret_model_id_and_visible_signal_getters() {
    on_main(|| {
        let mut registry = TextModelRegistryImpl::new();
        let id = registry.register(Box::new(openapp_text::GapBuffer::from("xyz")));
        let caret = Caret::new(id);

        // model_id round-trips the binding.
        assert_eq!(caret.model_id(), id);

        // A clone of the Caret shares the SAME underlying visibility Signal:
        // `Caret::clone` copies the `Copy` `Signal<bool>` field, so both
        // handles resolve to the same SignalCell (same `SignalId`).
        let s1 = caret.visible_signal();
        let caret2 = caret.clone();
        let s2 = caret2.visible_signal();
        assert_eq!(
            s1.id(),
            s2.id(),
            "cloned Caret must share the same visibility Signal cell"
        );
        // Cross-check the shared-state semantic: writing through one handle is
        // observed through the other (they are the same cell, not two cells
        // that merely compare equal).
        caret.set_visible_for_test(false); // w7-18a: the read handles are read-only
        assert!(
            !s2.peek(),
            "a write through the original caret's visible Signal must be \
             observed through the clone's handle (shared cell)"
        );
    });
}
