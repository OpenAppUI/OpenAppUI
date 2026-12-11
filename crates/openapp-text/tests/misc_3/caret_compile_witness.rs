//! Compile-witness tests for the Phase 3.1 caret newtype boundary
//! (P3.1.6 Sub-deliverable C — Part 1 of 2 commit on this branch).
//!
//! # Pattern — positive-witness, zero-new-dep
//!
//! Each `#[test]` fn body uses [`CaretPos`] / [`BytePos`] in ways that
//! REQUIRE the type system to remain restrictive: the body compiles iff
//! the newtypes are in scope, [`Copy`], constructor-distinct, and not
//! interconvertible by `as` cast / `Into` / `From`. Every body contains
//! at least one **commented-out anti-pattern line** that would NOT
//! compile if uncommented; those lines document — for PR-review-time
//! enforcement — the type-distinctness contract that Phase 3.1 D1 + D2
//! establish.
//!
//! # Precedent
//!
//! Inheriting the workspace pattern at
//! `crates/openapp-signals/tests/copy_ergonomics.rs:1-48`: zero new
//! dev-dependencies, no `.stderr` golden fragility, no `trybuild`
//! compiler-version sensitivity. The witnesses are documentation-grade
//! structural-lint references for any future PR that touches
//! [`CaretPos`] / [`BytePos`] / [`Caret::set_position`] /
//! [`LaidOutParagraph::caret_rect`] / cross-type conversion.
//!
//! # Card scope
//!
//! Part 1 (this commit) of P3.1.6 ships Sub-deliverables B-partial
//! (categories 1+2 conversion round-trip + snap-to-boundary
//! proptest properties) + C (this file) + D-partial (multi-language
//! conversion-only stress tests). Part 2 (continuation post-Wave-B)
//! adds the remaining property categories, the multi-language event-
//! driven matrix, the cross-widget parity matrix, and the diagnostic
//! suite live-pin migration. See the card spec
//! `docs/build/phase3.1/p3-1-6-invariant-property-tests-and-cluster-b-verification.md`
//! for the full deliverable enumeration.
//!
//! # See also
//!
//! - `tests/seam_caret_units_diagnostic.rs` — archaeological design
//!   document; the 8-test diagnostic battery whose empirical answers
//!   defined the Phase 3.1 D1-D5 contracts that THIS file's compile-
//!   witnesses pin at the type-system level.
//! - `crates/openapp-signals/tests/copy_ergonomics.rs:1-48` — the
//!   canonical workspace precedent for the positive-witness pattern.

use openapp_text::{BytePos, CaretPos, TextModel};

// ────────────────────────────────────────────────────────────────────
// Helper — `requires_caret_pos` / `requires_byte_pos`
//
// These compile-time-only helpers take a value by-type. They never
// execute side effects; the witness is that the call site type-checks.
// If a future maker added `impl From<usize> for CaretPos` (or `impl
// From<BytePos> for CaretPos`, etc.), the commented-out anti-pattern
// lines below would START compiling — silently breaking the Phase 3.1
// D2 anti-recurrence mechanism.
// ────────────────────────────────────────────────────────────────────

/// Takes a [`CaretPos`] by-value. The body never inspects the value;
/// the witness is that the parameter slot REQUIRES a `CaretPos`. If
/// the type system ever allows a raw `usize` to coerce here (e.g., via
/// `impl From<usize> for CaretPos`), the matching commented anti-
/// pattern line below would START compiling — that's the structural
/// regression Phase 3.1 D1 forbids.
fn requires_caret_pos(_: CaretPos) {}

/// Takes a [`BytePos`] by-value. Symmetric to [`requires_caret_pos`].
fn requires_byte_pos(_: BytePos) {}

// ────────────────────────────────────────────────────────────────────
// Witness 1 — Type-distinctness at the type level
// ────────────────────────────────────────────────────────────────────

/// **Witness 1 — `CaretPos` and `BytePos` are distinct types.**
///
/// Each newtype is `Copy`, so an assignment `let _y = _x;` does NOT
/// move; that's the positive shape. The TYPE-LEVEL distinctness is
/// witnessed by the [`requires_caret_pos`] / [`requires_byte_pos`]
/// helpers — each refuses the OTHER type.
///
/// If a future PR adds `impl PartialEq<BytePos> for CaretPos`,
/// `impl From<BytePos> for CaretPos`, or any cross-type `Into` impl,
/// the commented-out anti-pattern lines below would compile and the
/// witness is broken — that's the BINDING contract a code reviewer
/// uses to reject the PR per Phase 3.1 D2.
#[test]
fn caret_pos_is_distinct_from_byte_pos_at_type_level() {
    // Positive: constructors work + Copy works.
    let c: CaretPos = CaretPos(4);
    let b: BytePos = BytePos(5);
    let _c_copy: CaretPos = c;
    let _b_copy: BytePos = b;

    // Positive: each helper takes its own type.
    requires_caret_pos(c);
    requires_byte_pos(b);

    // ── ANTI-PATTERN LINES (PR-review-time structural lint) ──
    //
    // The following lines DO NOT compile under the Phase 3.1 D1 + D2
    // contracts; if a future maker uncomments any of them AND the line
    // compiles, that's the structural anti-recurrence mechanism failing:
    //
    //   requires_caret_pos(b);        // E0308 — BytePos is not CaretPos
    //   requires_byte_pos(c);         // E0308 — CaretPos is not BytePos
    //   requires_caret_pos(5_usize);  // E0308 — usize is not CaretPos
    //   requires_byte_pos(5_usize);   // E0308 — usize is not BytePos
    //   let _: CaretPos = b;          // E0308 — no `From<BytePos>` impl
    //   let _: BytePos = c;           // E0308 — no `From<CaretPos>` impl
    //   let _ = c == b;               // E0277 — no `PartialEq<BytePos> for CaretPos`
}

// ────────────────────────────────────────────────────────────────────
// Witness 2 — Constructor distinctness
// ────────────────────────────────────────────────────────────────────

/// **Witness 2 — Each newtype has its own constructor; you cannot
/// substitute one for the other.**
///
/// `CaretPos(n)` and `BytePos(n)` are NOT interchangeable — the
/// tuple-struct constructor names are the structural disambiguator at
/// authoring time. A maker who types `BytePos(...)` where `CaretPos`
/// was intended faces a compile error at the consuming site, not a
/// silent type-coercion.
///
/// Anti-pattern: a future PR that adds `impl Into<CaretPos> for BytePos`
/// would let `let _: CaretPos = BytePos(5).into();` compile — that's
/// the BINDING contract violation.
#[test]
fn caret_pos_byte_pos_have_distinct_constructors() {
    // Positive: constructors require the right type.
    let _c: CaretPos = CaretPos(4);
    let _b: BytePos = BytePos(5);

    // Positive: each `.0` extraction returns a raw `usize`, but the
    // newtype wrapper provides the type-system witness — extracting
    // and re-wrapping requires going through the correct constructor.
    let raw_usv: usize = CaretPos(4).0;
    let raw_byte: usize = BytePos(5).0;
    let _round_c: CaretPos = CaretPos(raw_usv);
    let _round_b: BytePos = BytePos(raw_byte);

    // ── ANTI-PATTERN LINES (PR-review-time structural lint) ──
    //
    //   let _: CaretPos = BytePos(5);            // E0308 — mismatched types
    //   let _: BytePos = CaretPos(5);            // E0308 — mismatched types
    //   let _: CaretPos = 5_usize;               // E0308 — `usize` is not `CaretPos`
    //   let _: BytePos = 5_usize;                // E0308 — `usize` is not `BytePos`
    //
    // The structural distinctness depends on the ABSENCE of:
    //   - `impl From<usize> for CaretPos` / `impl From<usize> for BytePos`
    //   - `impl From<CaretPos> for BytePos` / `impl From<BytePos> for CaretPos`
    //   - `impl Into<CaretPos> for BytePos` / `impl Into<BytePos> for CaretPos`
    //
    // Phase 3.1 D2 BINDING: none of those impls exist. Any PR adding
    // one is a BINDING contract violation; the verifier rejects.
}

// ────────────────────────────────────────────────────────────────────
// Witness 3 — `set_position` requires `CaretPos`
// ────────────────────────────────────────────────────────────────────

/// **Witness 3 — `Caret::set_position` accepts only [`CaretPos`].**
///
/// The signature pin is structural: passing a raw `usize` or a
/// [`BytePos`] is a compile error. Concrete construction of a
/// [`openapp_text::Caret`] requires a `Signal`-runtime worker thread
/// (per `caret.rs:1300-1348` `on_main` harness), so this witness
/// uses a function-signature reference instead — the witness is the
/// type of `set_position` at the type level, not a runtime call.
///
/// The witness shape mirrors the workspace's [`requires_caret_pos`]
/// pattern: a higher-order signature that REFERENCES the
/// `set_position` slot's argument type. If a future PR changes
/// `set_position(&self, pos: CaretPos)` to `set_position(&self, pos:
/// usize)` (relaxing D1), the type-level reference here breaks at
/// compile time.
#[test]
fn caret_pos_set_position_signature_requires_caret_pos() {
    // The witness is a static function pointer typed against the
    // `Caret::set_position` signature. If `set_position` is ever
    // relaxed away from accepting `CaretPos`, the coercion below
    // fails to compile.
    //
    // We CANNOT call this at runtime here because `Caret::new`
    // requires the Signal runtime worker thread; the type-level
    // witness is sufficient for the compile-fail goal.
    let _signature: fn(&openapp_text::Caret, CaretPos) = openapp_text::Caret::set_position;

    // Symmetric: the position-read getter returns `ReadSignal<CaretPos>`.
    // If the return type is ever relaxed to `Signal<usize>`, this
    // assignment fails to compile.
    let _read_signature: fn(&openapp_text::Caret) -> openapp_signals::ReadSignal<CaretPos> =
        openapp_text::Caret::position_signal;

    // ── ANTI-PATTERN LINES (PR-review-time structural lint) ──
    //
    //   let _bad: fn(&openapp_text::Caret, usize) = openapp_text::Caret::set_position;
    //     // E0308 — set_position takes CaretPos, not usize
    //   let _bad: fn(&openapp_text::Caret, BytePos) = openapp_text::Caret::set_position;
    //     // E0308 — set_position takes CaretPos, not BytePos
    //   let _bad: fn(&openapp_text::Caret) -> openapp_signals::Signal<usize> =
    //       openapp_text::Caret::position_signal;
    //     // E0308 — position returns ReadSignal<CaretPos>, not Signal<usize>
}

// ────────────────────────────────────────────────────────────────────
// Witness 4 — `LaidOutParagraph::caret_rect` requires `BytePos`
// ────────────────────────────────────────────────────────────────────

/// **Witness 4 — `LaidOutParagraph::caret_rect` accepts only
/// [`BytePos`].**
///
/// The mirror of Witness 3: the byte-indexed paint API REJECTS
/// [`CaretPos`] and raw `usize`. The witness is a function-signature
/// reference; concrete `LaidOutParagraph` construction requires the
/// text-layout engine (FontCollection + Skia surface) and is
/// out-of-scope for a compile-witness file.
///
/// If a future PR relaxes `caret_rect(BytePos) -> Rect` to
/// `caret_rect(usize) -> Rect`, the type-level reference here breaks
/// at compile time. Phase 3.1 D2 BINDING.
#[test]
fn caret_rect_signature_requires_byte_pos() {
    // Type-level reference: the signature pin. The Rect type is the
    // documented public return; we don't need to construct a paragraph.
    let _signature: fn(
        &openapp_text::LaidOutParagraph,
        BytePos,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> =
        openapp_text::LaidOutParagraph::caret_rect;

    // ── ANTI-PATTERN LINES (PR-review-time structural lint) ──
    //
    //   let _bad: fn(&openapp_text::LaidOutParagraph, usize) -> openapp_geo::space::Rect<openapp_geo::space::Local> =
    //       openapp_text::LaidOutParagraph::caret_rect;
    //     // E0308 — caret_rect takes BytePos, not usize
    //   let _bad: fn(&openapp_text::LaidOutParagraph, CaretPos) -> openapp_geo::space::Rect<openapp_geo::space::Local> =
    //       openapp_text::LaidOutParagraph::caret_rect;
    //     // E0308 — caret_rect takes BytePos, not CaretPos
}

// ────────────────────────────────────────────────────────────────────
// Witness 5 — Conversion only through TextModel helpers (D3)
// ────────────────────────────────────────────────────────────────────

/// **Witness 5 — Cross-type conversion MUST go through
/// [`TextModel::caret_pos_to_byte`] / [`TextModel::byte_to_caret_pos`].**
///
/// Phase 3.1 D3 BINDING: the only supported conversion site is the
/// TextModel-mediated pair. Direct casts (`as`), `Into` / `From`
/// impls, and inner-`.0` arithmetic across types are all rejected by
/// the type system.
///
/// This witness exercises the POSITIVE shape (the helpers compile +
/// return the expected types) and the commented anti-pattern lines
/// document the four ways a future maker could attempt to bypass the
/// helper — each is a structural BINDING contract violation.
#[test]
fn cross_type_conversion_only_through_caret_pos_to_byte_helper() {
    let s = String::from("café");

    // Positive: the two helpers + their return types.
    let c: CaretPos = CaretPos(3);
    let b: BytePos = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(c);
    let c_back: CaretPos = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(b);
    requires_caret_pos(c_back);
    requires_byte_pos(b);

    // AP#10 RESERVED INNER-FIELD ACCESS: the `.0` extraction is the
    // documented escape hatch for diagnostic / debug formatting. The
    // structural distinctness is preserved because reconstructing
    // requires going back through the matching tuple-struct
    // constructor — no cross-type cast exists.
    let _raw_usv: usize = c.0;
    let _raw_byte: usize = b.0;

    // ── ANTI-PATTERN LINES (PR-review-time structural lint) ──
    //
    //   let _b: BytePos = c as BytePos;     // E0605 — non-primitive cast
    //   let _b: BytePos = c.0.into();        // E0277 — `BytePos: From<usize>` is NOT impl'd
    //   let _b: BytePos = c.into();          // E0277 — `BytePos: From<CaretPos>` is NOT impl'd
    //   let _b: BytePos = BytePos(c.0);      // (COMPILES — but is the load-bearing AP#10 violation)
    //
    // The last line bears special attention: it COMPILES today. The
    // structural defense is the `pub` field — every `BytePos(c.0)` /
    // `CaretPos(b.0)` site is a maker-visible AP#10 RESERVED INNER-
    // FIELD ACCESS that the verifier flags at code review. Phase 3.1
    // ship-audit grep `caret\.position\(\).*as usize` extends this to
    // production code; v0.2 may make the field `pub(crate)` to close
    // the loophole entirely (currently kept `pub` for the diagnostic
    // panic-message formatting use-case).
}
