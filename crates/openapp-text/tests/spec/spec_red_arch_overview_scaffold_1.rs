//! Architecture-conformance guards for the `arch-overview-scaffold#1` audit
//! chunk — openapp-text findings.
//!
//! LOCKSTEP-GUARD RESOLUTION. Three of these guards were spec_red probes that
//! pinned the OLD draft-scaffold shapes; greening them would have *reverted*
//! shipped Phase-3.1 type-safety. They are resolved here in lockstep with
//! their doc-site fixes (never by reverting code):
//!
//! - C31 (`textmodel_trait_matches_shipped_bytepos_signature`): INVERTED. Now
//!   pins the shipped BytePos / `Result<BytePos, TextError>` `TextModel`
//!   surface (model.rs:60/83/101/132/138) instead of the old `usize` draft.
//!   Doc lockstep: model.rs:4-9 module header (`replace -> Result<BytePos,
//!   TextError>`) + the trait doc-comment's `BytePos` byte-offset framing
//!   (model.rs:26-46) + SCAFFOLD.md L124-134.
//! - C33 (`undoable_textmodel_undo_redo_return_option_caretpos`): INVERTED.
//!   Now pins the shipped `undo/redo -> Option<CaretPos>` (Phase 3.1 D4 /
//!   SA64; model.rs:311/319) instead of the old `-> bool` draft. Doc
//!   lockstep: ARCH §9.1 L3251-3255 + SCAFFOLD.md L137-142.
//!
//! The two surviving guards are SOURCE-PRESENCE guards: they read model.rs and
//! assert the shipped signature substring (a behavioral call cannot express a
//! "must stay this exact signature" check). They are GREEN today and turn RED
//! only if the shipped BytePos/CaretPos surface regresses to the draft shape.

use std::fs;

// RETIRED (arch-overview-scaffold:C9): `text_provides_named_selection_type`
// pinned an ABSENT named `Selection` type. The architecture intentionally has
// NO `Selection` type — selection is modeled by `CursorPos { position, anchor }`
// + `selection_rects` (ARCH §9.3 / §9.8; CRATES.md Crate-4 Public API exports
// `CursorPos` + `selection_rects`, never a `Selection`). A guard pinning a
// `Selection` type can never green against correct code, so it is retired here
// in lockstep with the SCAFFOLD.md L193 + CRATES.md L922 `Selection`-label doc
// fixes. (No replacement assertion: there is no shipped symbol to pin.)

/// PINNED-GREEN guard: the
/// `TextModel` trait surface must keep the shipped **Phase 3.1 D2** BytePos /
/// `Result<BytePos, TextError>` type-safety — ARCH §9.1, SCAFFOLD.md L124-134.
///
/// The C31 spec_red guard originally asserted the OLD `usize` shape
/// (`fn len(&self) -> usize`, `Range<usize>`, `replace -> usize`, …). Greening
/// THAT would have reverted the shipped BytePos migration. It is inverted here
/// to pin the CORRECT shipped signatures so any regression back to `usize`
/// fails this guard:
///   fn len(&self) -> BytePos;                                         (model.rs:60)
///   fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str>;      (model.rs:83)
///   fn replace(&mut self, range: Range<BytePos>, with: &str)
///       -> Result<BytePos, TextError>;                               (model.rs:101)
///   fn prev_boundary(&self, pos: BytePos) -> BytePos;                (model.rs:132)
///   fn next_boundary(&self, pos: BytePos) -> BytePos;                (model.rs:138)
#[test]
fn textmodel_trait_matches_shipped_bytepos_signature() {
    let model_src = read_model_rs();

    assert!(
        model_src.contains("fn len(&self) -> BytePos"),
        "Phase 3.1 D2 (ARCH §9.1) ships `fn len(&self) -> BytePos`; a revert \
         to `fn len(&self) -> usize` would undo the shipped type-safety."
    );
    assert!(
        model_src.contains("fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str>"),
        "Phase 3.1 D2 (ARCH §9.1) ships `fn text_slice(&self, range: \
         Range<BytePos>) -> Cow<'_, str>`; a revert to `Range<usize>` would \
         undo the shipped type-safety."
    );
    assert!(
        model_src.contains(
            "fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError>"
        ),
        "Phase 3.1 D2 + SA18/SA19 (ARCH §9.1) ship `fn replace(&mut self, \
         range: Range<BytePos>, with: &str) -> Result<BytePos, TextError>`; a \
         revert to `Range<usize> -> usize` would undo the shipped \
         type-safety and the no-panic `Result` contract (PLAN §8.3 fuzz #1)."
    );
    assert!(
        model_src.contains("fn prev_boundary(&self, pos: BytePos) -> BytePos"),
        "Phase 3.1 D2 (ARCH §9.1) ships `fn prev_boundary(&self, pos: BytePos) \
         -> BytePos`; a revert to `usize` would undo the shipped type-safety."
    );
    assert!(
        model_src.contains("fn next_boundary(&self, pos: BytePos) -> BytePos"),
        "Phase 3.1 D2 (ARCH §9.1) ships `fn next_boundary(&self, pos: BytePos) \
         -> BytePos`; a revert to `usize` would undo the shipped type-safety."
    );
}

/// PINNED-GREEN guard:
/// `UndoableTextModel::undo`/`redo` must keep the shipped **Phase 3.1 D4 /
/// SA64** caret-aware return — ARCH §9.1 L3251-3255, SCAFFOLD.md L137-142.
///
/// The C33 spec_red guard originally asserted `undo/redo -> bool`. Greening
/// THAT would have reverted the shipped `Option<CaretPos>` surface. It is
/// inverted here to pin the CORRECT shipped signatures so any regression back
/// to `bool` fails this guard:
///   fn undo(&mut self) -> Option<CaretPos>;   (model.rs:311)
///   fn redo(&mut self) -> Option<CaretPos>;   (model.rs:319)
#[test]
fn undoable_textmodel_undo_redo_return_option_caretpos() {
    let model_src = read_model_rs();
    assert!(
        model_src.contains("fn undo(&mut self) -> Option<CaretPos>"),
        "Phase 3.1 D4 / SA64 (ARCH §9.1) ships `fn undo(&mut self) -> \
         Option<CaretPos>`; a revert to `-> bool` would undo the shipped \
         caret-aware undo contract."
    );
    assert!(
        model_src.contains("fn redo(&mut self) -> Option<CaretPos>"),
        "Phase 3.1 D4 / SA64 (ARCH §9.1) ships `fn redo(&mut self) -> \
         Option<CaretPos>`; a revert to `-> bool` would undo the shipped \
         caret-aware redo contract."
    );
}

// ---- helpers ------------------------------------------------------------

fn read_model_rs() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/model.rs"))
        .expect("openapp-text/src/model.rs must be readable")
}
