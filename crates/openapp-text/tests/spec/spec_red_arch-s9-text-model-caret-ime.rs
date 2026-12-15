//! LOCKSTEP architecture-conformance guards for the
//! `arch-s9-text-model-caret-ime` audit chunk — openapp-text findings.
//!
//! Each test pins the SHIPPED Phase 3.1 type-safe-units Text-Layer / Caret API
//! signature against `docs/ARCHITECTURE.md` §9.1 (TextModel trait, real defs at
//! L3167+) and §9.3 (Caret single-cursor convenience, real defs at L3381+).
//! Every test COMPILES today and GREENS today against the correct shipped code;
//! each FAILS only if someone reverts the trait/method surface back to the
//! pre-Phase-3.1 plain-`usize` shape.
//!
//! LOCKSTEP-GUARD rationale (why these are INVERTED, not the original
//! `usize` red guards): the original guards asserted the OLD
//! `usize`/`Signal<usize>`/`Range<usize>` shape was present in source, so they
//! could green ONLY by reverting `model.rs` / `caret.rs` to plain `usize` —
//! which would UNDO the shipped Phase-3.1 D1/D2 `BytePos`/`CaretPos`
//! type-safety. Per the caret-ime C1/C2/C4/C7/C33/C35 dispositions they are
//! inverted to pin the CORRECT shipped newtype shape, landed in the same change
//! as the ARCHITECTURE.md §9.1/§9.3 doc edit that flips the documented
//! signatures to the newtypes. These guards now go RED if (and only if) the
//! source is reverted to the documented-but-superseded `usize` shape.
//!
//! Mechanism note (why SOURCE-PRESENCE, not BEHAVIORAL): all six findings are
//! `status: partial` / `kind: api-signature`. The asserted distinction is the
//! TYPE of the offset units (`BytePos`/`CaretPos` newtype vs plain `usize`).
//! A behavioral call cannot discriminate the two shapes in COMPILING code —
//! the newtypes deliberately forbid a `From`/`as`-cast bridge (see caret.rs
//! L210-217), so only one shape type-checks at a time and the "wrong" arm can
//! never be written as a live call. Each guard therefore reads the owning
//! source file and asserts the SHIPPED newtype signature substring is present.

use std::fs;

// ─────────────────────────────────────────────────────────────────────────
// §9.1 TextModel trait — shipped Phase-3.1 `BytePos` byte-offset signatures
// (ARCHITECTURE.md §9.1, real defs at L3167+)
// ─────────────────────────────────────────────────────────────────────────

// LOCKSTEP GUARD: TextModel::len returns BytePos — ARCH §9.1 (Phase 3.1 D2)
//
// Finding arch-s9-text-model-caret-ime:C1 (INVERTED). The shipped source
// (crates/openapp-text/src/model.rs:60) declares `fn len(&self) -> BytePos;`
// (a "Phase 3.1 D2 BINDING") — type-system-enforced byte-count units. The old
// `usize` red guard greened ONLY by reverting this to plain `usize`, undoing
// the shipped type-safety. Inverted to pin the CORRECT `BytePos` shape: GREEN
// today, RED only if someone reverts the trait method to `-> usize`.
#[test]
fn textmodel_len_returns_bytepos_per_arch_9_1() {
    let src = read_model_rs();
    assert!(
        src.contains("fn len(&self) -> BytePos"),
        "Phase-3.1 §9.1 ships `fn len(&self) -> BytePos`; source has been \
         reverted to the superseded `fn len(&self) -> usize` shape."
    );
}

// LOCKSTEP GUARD: TextModel::text_slice takes Range<BytePos> — ARCH §9.1
// (Phase 3.1 D2)
//
// Finding arch-s9-text-model-caret-ime:C2 (INVERTED). The shipped source
// (crates/openapp-text/src/model.rs:83) declares it over `Range<BytePos>` —
// type-system-enforced byte-range units. The old `Range<usize>` red guard
// greened ONLY by reverting to plain `Range<usize>`. Inverted to pin the
// CORRECT `Range<BytePos>` shape: GREEN today, RED only on a revert to
// `Range<usize>`.
#[test]
fn textmodel_text_slice_takes_range_bytepos_per_arch_9_1() {
    let src = read_model_rs();
    assert!(
        src.contains("fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str>"),
        "Phase-3.1 §9.1 ships \
         `fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str>`; \
         source has been reverted to the superseded `Range<usize>` shape."
    );
}

// LOCKSTEP GUARD: TextModel::replace returns Result<BytePos, TextError> over
// Range<BytePos> — ARCH §9.1 (Phase 3.1 D2)
//
// Finding arch-s9-text-model-caret-ime:C4 (not_a_defect; INVERTED). The shipped
// source (crates/openapp-text/src/model.rs:101) declares
// `fn replace(&mut self, range: Range<BytePos>, with: &str) ->
// Result<BytePos, TextError>` — both the range parameter and the success
// payload carry type-system-enforced byte units. The old `usize` red guard
// greened ONLY by reverting the trait to `Range<usize> -> Result<usize, _>`,
// undoing the shipped type-safety (and the load-bearing `Result` shape that
// fuzz target #1 reads per PLAN §8.3). Inverted to pin the CORRECT
// `Range<BytePos> -> Result<BytePos, TextError>` shape: GREEN today, RED only
// on a revert to `usize`.
#[test]
fn textmodel_replace_returns_result_bytepos_per_arch_9_1() {
    let src = read_model_rs();
    assert!(
        src.contains(
            "fn replace(&mut self, range: Range<BytePos>, with: &str) \
             -> Result<BytePos, TextError>"
        ),
        "Phase-3.1 §9.1 ships `fn replace(&mut self, range: Range<BytePos>, \
         with: &str) -> Result<BytePos, TextError>`; source has been reverted \
         to the superseded `Range<usize> -> Result<usize, TextError>` shape."
    );
}

// LOCKSTEP GUARD: TextModel grapheme navigation prev_boundary/next_boundary
// take + return BytePos — ARCH §9.1 (Phase 3.1 D2)
//
// Finding arch-s9-text-model-caret-ime:C7 (INVERTED). The shipped source
// (crates/openapp-text/src/model.rs:132,138) declares both
// `fn prev_boundary(&self, pos: BytePos) -> BytePos;` and
// `fn next_boundary(&self, pos: BytePos) -> BytePos;` — type-system-enforced
// byte offsets. The old `usize` red guard greened ONLY by reverting both
// methods to plain `usize`. Inverted to pin the CORRECT `BytePos` shape on
// both: GREEN today, RED only on a revert to `usize`.
#[test]
fn textmodel_boundary_navigation_uses_bytepos_per_arch_9_1() {
    let src = read_model_rs();
    assert!(
        src.contains("fn prev_boundary(&self, pos: BytePos) -> BytePos"),
        "Phase-3.1 §9.1 ships `fn prev_boundary(&self, pos: BytePos) -> \
         BytePos`; source has been reverted to the superseded `usize` shape."
    );
    assert!(
        src.contains("fn next_boundary(&self, pos: BytePos) -> BytePos"),
        "Phase-3.1 §9.1 ships `fn next_boundary(&self, pos: BytePos) -> \
         BytePos`; source has been reverted to the superseded `usize` shape."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// §9.3 Caret single-cursor convenience — shipped Phase-3.1 `CaretPos`
// signatures (ARCHITECTURE.md §9.3, real defs at L3381+)
// ─────────────────────────────────────────────────────────────────────────

// LOCKSTEP GUARD: Caret::position_signal returns ReadSignal<CaretPos> — ARCH §9.3
// (Phase 3.1 D1)
//
// Finding arch-s9-text-model-caret-ime:C33 (INVERTED). The shipped source
// (crates/openapp-text/src/caret.rs:645) declares
// `pub fn position_signal(&self) -> ReadSignal<CaretPos>` (a "Phase 3.1 D1 BINDING") —
// USV-count units, type-system-enforced. The old `Signal<usize>` red guard
// greened ONLY by reverting caret.rs:645 to `Signal<usize>`. Inverted to pin
// the CORRECT `ReadSignal<CaretPos>` shape: GREEN today, RED only on a revert to
// `Signal<usize>`.
#[test]
fn caret_position_returns_signal_caretpos_per_arch_9_3() {
    let src = read_caret_rs();
    assert!(
        src.contains("pub fn position_signal(&self) -> ReadSignal<CaretPos>"),
        "Phase-3.1 §9.3 ships `pub fn position_signal(&self) -> ReadSignal<CaretPos>`; \
         source has been reverted to the superseded `Signal<usize>` shape."
    );
}

// LOCKSTEP GUARD: Caret::set_position(CaretPos) +
// set_selection(Range<CaretPos>) — ARCH §9.3 (Phase 3.1 D1)
//
// Finding arch-s9-text-model-caret-ime:C35 (INVERTED). The shipped source
// declares `pub fn set_position(&self, pos: CaretPos)` (caret.rs:685) and
// `pub fn set_selection(&self, range: Range<CaretPos>)` (caret.rs:720) — both
// over USV-count `CaretPos` units, type-system-enforced. The old red guard
// greened ONLY by reverting both setters to plain `usize` / `Range<usize>`.
// Inverted to pin the CORRECT `CaretPos` / `Range<CaretPos>` shapes: GREEN
// today, RED only on a revert to `usize`.
//
// (C35 also corrects the stale module-header citations: the §9.1 L2992-3022 /
// §9.3 L3207-3213 cites drifted; the real defs sit at §9.1 L3167+ and §9.3
// L3381+ — updated in the module-level doc above.)
#[test]
fn caret_set_position_and_set_selection_use_caretpos_per_arch_9_3() {
    let src = read_caret_rs();
    assert!(
        src.contains("pub fn set_position(&self, pos: CaretPos)"),
        "Phase-3.1 §9.3 ships `pub fn set_position(&self, pos: CaretPos)`; \
         source has been reverted to the superseded `usize` shape."
    );
    assert!(
        src.contains("pub fn set_selection(&self, range: Range<CaretPos>)"),
        "Phase-3.1 §9.3 ships `pub fn set_selection(&self, range: \
         Range<CaretPos>)`; source has been reverted to the superseded \
         `Range<usize>` shape."
    );
}

// ---- helpers ------------------------------------------------------------

fn read_model_rs() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/model.rs"))
        .expect("openapp-text/src/model.rs must be readable")
}

fn read_caret_rs() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/caret.rs"))
        .expect("openapp-text/src/caret.rs must be readable")
}
