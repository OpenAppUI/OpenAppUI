//! Caret-units canonical contract battery — eight tests pinning the
//! design document Phase 3.1 closed.
//!
//! This file originated as a DIAGNOSTIC instrument at commit `91192c8`
//! on worktree `agent-a836b06dd5c08ec38` (ff-merged to main via P3.1.0).
//! Each test's panic message recorded the empirical units the layer
//! produced; the staff engineer read the panic messages and converted
//! them into the Phase 3.1 design (D1-D5 in `docs/build/phase3.1/INDEX.md`).
//!
//! Post-P3.1.6, the file is the LIVE CONTRACT BATTERY for caret units:
//! - **T1 / T5a** have been live since P3.1.0 (baselines + EditHistory
//!   model-only).
//! - **T6** went live via P3.1.3 (IME byte→CaretPos boundary closure).
//! - **T6b** was added in P3.1.3 as the cross-path determinism pin
//!   (TextInput vs ImeCommit both produce `CaretPos(3)` when inserting
//!   "가" at caret=2 in "ab").
//! - **T2 / T3 / T4 / T5b / T7 / T8** go live via P3.1.6 Part 2
//!   (this commit) — converted from `#[ignore]`'d DIAGNOSTIC PANICs
//!   to live `assert_eq!` contract pins.
//!
//! All eight tests + T6b are now `#[test]` (no `#[ignore]`) and pin the
//! post-Phase-3.1 design with `assert_eq!` against the values the
//! diagnostic phase documented. The original `git log` traceability
//! (commit `91192c8` + the diagnostic panic messages preserved as
//! assertion failure messages) is the archaeological record.
//!
//! # The eight tests + T6b
//!
//! - **T1** — `caret.position()` units after ASCII typing (baseline
//!   sanity, all units coincide → `CaretPos(3)` after typing "abc").
//! - **T2** — `caret.position()` units after multibyte typing
//!   ("café"): `CaretPos(4)` (USV count, NOT byte count). D1 binding.
//! - **T3** — `LaidOutParagraph::caret_rect(BytePos)` parameter units:
//!   `caret_rect(BytePos(b))` panics in debug when `b > text.len()`,
//!   returns `Rect::default()` in release; in-range non-boundary
//!   bytes return `Rect::default()` (no panic). D2 binding.
//! - **T4** — `<openapp_text::GapBuffer as TextModel>::text_slice(Range<BytePos>)`
//!   parameter units: byte-indexed via `Cow::Borrowed(&self[range])`
//!   at `string_model.rs:118`; non-boundary byte indices panic. D2
//!   binding.
//! - **T5a** — `EditHistory::redo()` reports model state through a
//!   manual replace/undo/redo cycle (no caret install).
//! - **T5b** — caret position behavior across `Cmd+Z` / `Cmd+Y`:
//!   post-P3.1.5 D4 checkpoint model RESTORES caret on undo/redo
//!   .
//! - **T6** — minimal reproducer (4 events) for the
//!   `string_model.rs:118: byte index N is not a char boundary`
//!   panic class; post-P3.1.3 D5 boundary conversion closes the panic.
//! - **T6b** — cross-path determinism: TextInput vs ImeCommit produce
//!   byte-identical `(model, caret)` for the same logical insertion.
//!   D5 binding.
//! - **T7** — `handle_text_input` caret-advance witness: one TextInput
//!   "가" → `CaretPos(1)` (USV-advance per SA57). D1 binding.
//! - **T8** — `dispatch_ime_commit` caret witness: starting from
//!   "ab" + caret=`CaretPos(2)`, one ImeCommit "가" →
//!   `CaretPos(3)` (USV; post-D5 byte→USV boundary conversion).
//!
//! # Running
//!
//! ```text
//! # All 8 T-tests + T6b are now live `#[test]` (no `--ignored` needed):
//! cargo test --test seam_caret_units_diagnostic
//!
//! # Release-mode contract pin (3-of-3 deterministic per AC):
//! cargo test --release --test seam_caret_units_diagnostic
//! ```
//!
//! # Mutation-resistance witness
//!
//! - Reverting P3.1.1's `Caret::position_signal` signature to raw `usize`
//!   would force T2/T7 to type-error at compile time (assertions are
//!   typed against `CaretPos(N)`).
//! - Reverting P3.1.3's IME byte→CaretPos boundary conversion would
//!   make T8 fail at runtime (the post-ImeCommit caret would land on
//!   the byte offset 5 instead of `CaretPos(3)`).
//! - Reverting P3.1.5's `Transaction { caret_before, caret_after }`
//!   checkpoint model would make T5b fail at runtime (caret would stay
//!   put at `CaretPos(3)` across undo instead of restoring to
//!   `CaretPos(2)`).

#![allow(non_snake_case)]
#![allow(clippy::too_many_lines)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{App, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{
    install_default_text_model_registry_factory, BytePos, CaretPos, EditHistory, LaidOutParagraph,
    TextModel,
};
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

#[allow(unused_imports)]
use crate::common;
use common::on_main::on_main;

// ───────────────────────────────────────────────────────────────────────
// MockPainter — local mirror of the helper used in
// `tests/seam_input_click_to_type.rs` and the per-crate seam tests.
// (Phase 1 ship-gate tests intentionally re-define this locally rather
// than share a single global helper; we follow the same pattern.)
// ───────────────────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ───────────────────────────────────────────────────────────────────────
// Test fixture — build a TextField, focus it via click, return the
// `(app, handle)` pair. Mirrors the working pattern in
// `tests/seam_input_click_to_type.rs:172+`.
// ───────────────────────────────────────────────────────────────────────

/// Build + focus a TextField inside a fresh `WidgetApp`. Performs one
/// warmup paint pass to populate layout bounds (so the click hit-test
/// resolves) and synthesizes a left-click `MouseDown`+`MouseUp` to
/// establish focus.
///
/// Returns the live `WidgetApp` and a `TextFieldHandle` clone for
/// model + caret reads. The viewport is fixed at 320×80 logical pixels.
fn build_focused_textfield() -> (
    WidgetApp,
    openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_field(model);
    let handle = builder.handle();
    let widget = builder.build();
    let body = || WidgetApp::root(widget);

    let mut app = WidgetApp::new_once(body);

    let viewport = Size {
        width: 320.0,
        height: 80.0,
    };
    let mut painter = MockPainter::default();
    app.draw(WindowId::MAIN, &mut painter, viewport);

    // Click to focus — production click→focus path (P1.9.1).
    let click_pos = openapp_geo::space::Point::new(50.0, 30.0);
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseDown {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseUp {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );

    (app, handle)
}

/// Drive a paint pass to allow layout / signal flushes to complete.
fn paint_once(app: &mut WidgetApp) {
    let viewport = Size {
        width: 320.0,
        height: 80.0,
    };
    let mut painter = MockPainter::default();
    app.draw(WindowId::MAIN, &mut painter, viewport);
}

/// Type a single character via the production seam: `KeyDown` +
/// `TextInput` (mirrors what `tests/seam_caret_grapheme_boundary_safe.rs`
/// does, which is what production browsers + winit emit).
fn type_char(app: &mut WidgetApp, ch: &str) {
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(ch.to_string()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::TextInput {
            text: ch.to_string(),
        }
        .build(),
    );
}

// ───────────────────────────────────────────────────────────────────────
// T1 — caret.position() units after ASCII typing (baseline)
// ───────────────────────────────────────────────────────────────────────

/// **T1** — All caret units collapse for pure ASCII: byte count = USV
/// count = caret position. This is the baseline sanity assertion; if
/// THIS one fails, something is broken at a layer below the units
/// question.
#[test]
fn T1_caret_position_after_ascii_typing_baseline() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();

        for ch in ["a", "b", "c"] {
            type_char(&mut app, ch);
        }
        paint_once(&mut app);

        assert_eq!(handle.text(), "abc", "T1 sanity: model contains \"abc\"");
        assert_eq!(handle.text().len(), 3, "T1 sanity: \"abc\".len() == 3");
        assert_eq!(
            handle.text().with(|text| text.chars().count()),
            3,
            "T1 sanity: chars().count() == 3"
        );

        let caret = handle.caret().expect("T1: caret installed after typing");
        // Phase 3.1 P3.1.1 BINDING: `caret.position()` returns
        // `Signal<CaretPos>`; the pre-flip assertion `caret.position()
        // == 3` adapts to `== CaretPos(3)` via the type-safe-units
        // contract. T1 baseline asserts ASCII-typing collapses all
        // units to the same value.
        assert_eq!(
            caret.position_signal().peek(),
            CaretPos(3),
            "T1 BINDING: caret.position() == CaretPos(3) after typing \"abc\" \
             (all units coincide for pure ASCII)."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T2 — caret.position() units after multibyte typing (diagnostic)
// ───────────────────────────────────────────────────────────────────────

/// **T2** — Phase 3.1 D1 BINDING contract pin (post-P3.1.6 Part 2;
/// originally `#[ignore]`'d DIAGNOSTIC PANIC at P3.1.0 commit
/// `91192c8`). Type "café" (4 USVs, 5 bytes) and assert
/// `caret.position()` returns `CaretPos(4)` — the USV count, NOT the
/// byte count.
///
/// **Empirical answer (recorded by the diagnostic phase):**
/// `caret.position().peek() == CaretPos(4)` (4 USVs).
///
/// **Mutation-resistance witness.** Reverting P3.1.1's `Caret::position_signal`
/// signature flip from `Signal<usize>` to `Signal<CaretPos>` would
/// type-error at compile time (the assertion's RHS is `CaretPos(4)`,
/// which has no `From<usize>` impl per D2). Any future PR that
/// silently re-introduces a byte-indexed `caret.position()` semantics
/// (e.g., by changing the `text_field.rs::handle_text_input` advance
/// from USV count to byte length) would make this assertion fail at
/// runtime — the post-revert observed value would be `CaretPos(5)`.
#[test]
fn T2_caret_position_after_multibyte_typing_diagnostic() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();

        // "café" — 4 USVs ("c", "a", "f", "é"), 5 bytes ("é" = 0xC3 0xA9).
        for ch in ["c", "a", "f", "é"] {
            type_char(&mut app, ch);
        }
        paint_once(&mut app);

        // Sanity precondition — if model contents drift, the failure
        // surfaces here rather than at the load-bearing CaretPos pin
        // below.
        assert_eq!(handle.text(), "café", "T2 precondition: model = \"café\"");
        assert_eq!(handle.text().len(), 5, "T2 precondition: bytes = 5");
        assert_eq!(
            handle.text().with(|text| text.chars().count()),
            4,
            "T2 precondition: USVs = 4"
        );

        let caret = handle.caret().expect("T2: caret installed");
        let caret_pos = caret.position_signal().peek();

        // Phase 3.1 D1 BINDING contract pin. The diagnostic phase
        // documented `caret_pos == 4` (USV; per the SA57 contract that
        // `handle_text_input` advances by `text.chars().count()`).
        // P3.1.1's newtype foundation typed this as `CaretPos(4)`; the
        // assertion below is the live contract pin. Reverting D1 turns
        // this RED (or, if the revert changes the type, fails to
        // compile — the type system is the first line of defense).
        assert_eq!(
            caret_pos,
            CaretPos(4),
            "T2 contract pin (D1 BINDING): caret.position() after typing \
             \"café\" = {:?}. Expected CaretPos(4) — USV semantics under \
             Phase 3.1 D1 (NOT byte count 5). If CaretPos(5), caret is \
             byte-indexed and Phase 3.1 D1 has regressed. Any other \
             value means units are unclear at this layer. \
             (Diagnostic phase answer recorded at commit 91192c8.)",
            caret_pos
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T3 — caret_rect() parameter units (diagnostic)
// ───────────────────────────────────────────────────────────────────────

/// **T3** — Phase 3.1 D2 BINDING contract pin (post-P3.1.6 Part 2;
/// originally `#[ignore]`'d DIAGNOSTIC PANIC at P3.1.0 commit
/// `91192c8`). Build a `LaidOutParagraph` from each of "abc" and
/// "café" and assert the `caret_rect(BytePos)` parameter contract:
/// byte-indexed; in-range bytes (including non-boundary bytes inside
/// multi-byte codepoints) return `Rect::default()`; over-end bytes
/// (`b > text.len()`) panic in debug and return `Rect::default()` in
/// release.
///
/// **Empirical answers (recorded by the diagnostic phase + verified
/// in both debug + release by P3.1.6 Part 2):**
///   - `caret_rect(BytePos(3))` on "abc" → valid rect (x > 0).
///   - `caret_rect(BytePos(4))` on "abc" (over-end) → panic in debug
///     ("byte_offset 4 > text.len() 3"); `Rect::default()` in release.
///   - `caret_rect(BytePos(3))` on "café" → valid rect (x > 0;
///     before "é").
///   - `caret_rect(BytePos(4))` on "café" (mid-é, in-range non-
///     boundary) → REAL rect (x>0; no panic — in-range bytes do NOT
///     trigger the debug-assert, and the caret row-derivation rework
///     recovers real geometry instead of the old degenerate default).
///   - `caret_rect(BytePos(5))` on "café" → valid rect (x > 0;
///     end-of-text).
///
/// **Mutation-resistance witness.** Reverting P3.1.4's paint migration
/// (the `caret_pos_to_byte` conversion at the call sites in
/// `text_field.rs` / `text_area.rs`) would feed raw
/// `caret.position().peek().0` (USV count) into `caret_rect`. For
/// "café" with caret at `CaretPos(4)` the resulting `BytePos(4)` lands
/// mid-é and the paint output would silently degrade to
/// `Rect::default()` (no panic in release; just a hidden caret). This
/// test pins the API contract so the call-site migration cannot drift.
#[test]
fn T3_caret_rect_parameter_units_diagnostic() {
    on_main(|| {
        let abc_para = LaidOutParagraph::from_simple_string(
            "abc",
            14.0,
            openapp_paint::Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        );
        let cafe_para = LaidOutParagraph::from_simple_string(
            "café",
            14.0,
            openapp_paint::Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        );

        // Wrap each call in `catch_unwind` so the test can observe both
        // the panic + the return shape uniformly. We assert the
        // observed behavior against the empirical-answer table below.
        //
        // `AssertUnwindSafe` on the *closure* — the closure captures
        // `para` by reference + `offset` by copy, and Skia FFI types
        // are !RefUnwindSafe transitively. We assert the closure is
        // unwind-safe (no shared mutable state escapes the test thread;
        // we own everything).
        #[derive(Debug, PartialEq, Eq)]
        enum Probe {
            Ok { x_positive: bool, h_positive: bool },
            Default,
            Panic,
        }
        let probe = |para: &LaidOutParagraph, offset: usize| -> Probe {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                para.caret_rect(BytePos(offset))
            }));
            match res {
                Ok(r) => {
                    if r == openapp_geo::space::Rect::default() {
                        Probe::Default
                    } else {
                        Probe::Ok {
                            x_positive: r.origin.x > 0.0,
                            h_positive: r.size.height > 0.0,
                        }
                    }
                }
                Err(_) => Probe::Panic,
            }
        };

        // "abc" — bytes = chars = 3. Probe end (3) and over-end (4).
        let r_abc_3 = probe(&abc_para, 3);
        let r_abc_4 = probe(&abc_para, 4);

        // "café" — bytes = 5, chars = 4. Probe boundary-before-é (3),
        // mid-é non-boundary (4), end-of-text (5).
        let r_cafe_3 = probe(&cafe_para, 3);
        let r_cafe_4 = probe(&cafe_para, 4);
        let r_cafe_5 = probe(&cafe_para, 5);

        // "abc" caret_rect(3) — end-of-text; valid rect.
        assert!(
            matches!(
                r_abc_3,
                Probe::Ok {
                    x_positive: true,
                    h_positive: true
                }
            ),
            "T3 contract pin (D2 BINDING): caret_rect(BytePos(3)) on \"abc\" \
             returns a valid rect with x>0 + h>0 (end-of-text position). \
             Observed: {:?}",
            r_abc_3
        );

        // "abc" caret_rect(4) — over-end; debug panics, release returns
        // Rect::default(). Both shapes are contractually acceptable
        // (per `paragraph.rs:334-345` rustdoc); the test accepts EITHER
        // panic OR default (the bifurcation is debug-cfg).
        assert!(
            matches!(r_abc_4, Probe::Panic | Probe::Default),
            "T3 contract pin (D2 BINDING): caret_rect(BytePos(4)) on \"abc\" \
             (over-end; byte_offset > text.len()) panics in debug + returns \
             openapp_geo::space::Rect::default() in release. Observed: {:?}",
            r_abc_4
        );

        // "café" caret_rect(3) — before "é"; valid rect.
        assert!(
            matches!(
                r_cafe_3,
                Probe::Ok {
                    x_positive: true,
                    h_positive: true
                }
            ),
            "T3 contract pin (D2 BINDING): caret_rect(BytePos(3)) on \"café\" \
             returns a valid rect with x>0 + h>0 (boundary-before-é). \
             Observed: {:?}",
            r_cafe_3
        );

        // "café" caret_rect(4) — mid-é non-boundary, BUT in-range
        // (4 <= text.len() == 5). Returns a REAL caret rect (x>0, h>0)
        // with NO panic. The debug_assert at `paragraph.rs:571` fires only
        // on OVER-END offsets (`byte_offset > text.len()`), not on
        // non-boundary in-range offsets, so byte 4 flows to the normal
        // Skia geometry path: `get_rects_for_range(4..5)` frames the "é"
        // glyph (and, were that single-code-unit range empty, the
        // `recover_caret_box` grapheme-range fallback recovers the same
        // é-glyph geometry) — either way the rect sits after "caf", so
        // x>0, h>0. (Previously this arm expected `Rect::default()`; that
        // degenerate (0,0) corner was the exact wrap-boundary caret-detach
        // defect the caret row-derivation rework closed — commits
        // 72d5f09f6 + 295da145f, `paragraph.rs:563+` — so an in-range byte
        // whose single-unit Skia box is empty no longer collapses to the
        // top-left corner.)
        assert_eq!(
            r_cafe_4,
            Probe::Ok {
                x_positive: true,
                h_positive: true
            },
            "T3 contract pin (D2 BINDING): caret_rect(BytePos(4)) on \"café\" \
             (mid-é non-boundary byte, in-range) returns a REAL caret rect \
             (x>0, h>0) WITHOUT panic. The debug_assert fires only on over-end \
             offsets; an in-range mid-codepoint byte resolves through the \
             normal Skia geometry path (or the `recover_caret_box` grapheme \
             fallback), never the degenerate (0,0) corner (that collapse was \
             the wrap-boundary caret-detach defect closed by the row-derivation \
             rework at paragraph.rs:563+). Observed: {:?}. Reverting P3.1.4's \
             `caret_pos_to_byte` conversion at the call sites in \
             text_field.rs / text_area.rs would feed CaretPos(4) directly here \
             as BytePos(4) — but production NEVER feeds a mid-codepoint byte to \
             this API; the byte-space conversion keeps every real call \
             boundary-aligned. This arm pins that the API is TOTAL over \
             in-range bytes.",
            r_cafe_4
        );

        // "café" caret_rect(5) — end-of-text; valid rect.
        assert!(
            matches!(
                r_cafe_5,
                Probe::Ok {
                    x_positive: true,
                    h_positive: true
                }
            ),
            "T3 contract pin (D2 BINDING): caret_rect(BytePos(5)) on \"café\" \
             (end-of-text byte_offset == text.len()) returns a valid rect. \
             Observed: {:?}",
            r_cafe_5
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T4 — text_slice() parameter units (diagnostic)
// ───────────────────────────────────────────────────────────────────────

/// **T4** — Phase 3.1 D2 BINDING contract pin (post-P3.1.6 Part 2;
/// originally `#[ignore]`'d DIAGNOSTIC PANIC at P3.1.0 commit
/// `91192c8`). Construct a `String` (which impls `TextModel`) for
/// "café" and assert the `text_slice(Range<BytePos>)` parameter
/// contract: byte-indexed via `Cow::Borrowed(&self[range])` at
/// `string_model.rs:118`; boundary-aligned bytes return the
/// expected slice; non-boundary bytes inside multi-byte codepoints
/// PANIC.
///
/// **Empirical answers (recorded by the diagnostic phase + verified
/// by P3.1.6 Part 2):**
///   - `text_slice(BytePos(0)..BytePos(3))` on "café" → `"caf"`.
///   - `text_slice(BytePos(0)..BytePos(4))` on "café" → PANIC
///     ("byte index 4 is not a char boundary; it is inside 'é'
///     (bytes 3..5) of `café`").
///   - `text_slice(BytePos(0)..BytePos(5))` on "café" → `"café"`.
///
/// **Mutation-resistance witness.** This is the canonical
/// `phase2_textfield_e2e` panic-shape reproducer at the smallest
/// possible scope. If a future PR re-introduces a path where a
/// USV count is fed directly into `text_slice` as a byte index,
/// the same `byte index N is not a char boundary` panic class
/// will resurface; the type system (D2) blocks the most common
/// instance of this hazard, and this test pins the contract at
/// the API boundary.
#[test]
fn T4_text_slice_parameter_units_diagnostic() {
    on_main(|| {
        let cafe = String::from("café");
        debug_assert_eq!(cafe.len(), 5);
        debug_assert_eq!(cafe.chars().count(), 4);
        let cafe_model = openapp_text::GapBuffer::from(cafe.as_str());

        // Wrap each call in `catch_unwind` so the test can assert on
        // both the Ok-shape (returned slice content) and the Err-shape
        // (panic) uniformly. Per Phase 3.1 D2, the byte range is typed
        // as `Range<BytePos>` so the API consumer cannot accidentally
        // pass a `Range<usize>` representing USV counts (a v0.1 hazard
        // closed structurally by P3.1.1's signature flip).
        let probe = |range: std::ops::Range<usize>| -> Result<String, String> {
            let s_ref = &cafe_model;
            let r = BytePos(range.start)..BytePos(range.end);
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                <openapp_text::GapBuffer as TextModel>::text_slice(s_ref, r).into_owned()
            }));
            match res {
                Ok(s) => Ok(s),
                Err(payload) => {
                    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                        (*s).to_string()
                    } else if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else {
                        "<non-string panic payload>".to_string()
                    };
                    Err(msg)
                }
            }
        };

        // text_slice(0..3) — boundary-aligned slice "caf".
        assert_eq!(
            probe(0..3).expect("T4: text_slice(0..3) must succeed"),
            "caf",
            "T4 contract pin (D2 BINDING): text_slice(BytePos(0)..BytePos(3)) \
             on \"café\" returns \"caf\" (byte-indexed slice; boundary-aligned)."
        );

        // text_slice(0..4) — NON-BOUNDARY mid-é byte; PANICS in the
        // plain model's char-boundary guard. This is the canonical
        // phase2_textfield_e2e panic shape.
        let err = probe(0..4).expect_err(
            "T4 contract pin (D2 BINDING): text_slice(BytePos(0)..BytePos(4)) \
             on \"café\" MUST panic — byte 4 is mid-é (non-boundary)",
        );
        assert!(
            err.contains("does not lie on UTF-8 char boundaries"),
            "T4 contract pin (D2 BINDING): the panic message must surface \
             the char-boundary violation. Observed: {:?}. This is the \
             canonical phase2_textfield_e2e panic-shape; reverting \
             P3.1.4's paint-path BytePos migration would surface this \
             panic from production paint paths.",
            err
        );

        // text_slice(0..5) — boundary-aligned slice "café".
        assert_eq!(
            probe(0..5).expect("T4: text_slice(0..5) must succeed"),
            "café",
            "T4 contract pin (D2 BINDING): text_slice(BytePos(0)..BytePos(5)) \
             on \"café\" returns \"café\" (full byte-range slice)."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T5a — EditHistory::redo() does not touch caret (model-only)
// ───────────────────────────────────────────────────────────────────────

/// **T5a** — DIAGNOSTIC (NOT ignored — model-only, deterministic).
/// Drives `EditHistory::new(openapp_text::GapBuffer::from("hello"))` through replace / undo /
/// redo directly (no widget event handlers) and reports the model
/// contents at each step. This is the ground-truth for "what does
/// `EditHistory::redo` do to the wrapped model?"
///
/// Specifically: `EditHistory::redo` reads only `self.redo_stack` and
/// calls `self.inner.replace(...)`. It never touches caret state
/// because `EditHistory` doesn't OWN caret state. Caret lives on the
/// widget; redo only restores model bytes.
#[test]
fn T5a_edit_history_redo_model_only_no_caret() {
    on_main(|| {
        use openapp_text::UndoableTextModel;

        let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));
        assert_eq!(h.inner(), "hello");
        assert_eq!(h.undo_depth(), 0);
        assert_eq!(h.redo_depth(), 0);

        // replace 0..5 with "hi"
        // **Phase 3.1 D2 BINDING.** Wrap as `Range<BytePos>` for the
        // post-Phase-3.1 `TextModel::replace` signature.
        h.replace(openapp_text::BytePos(0)..openapp_text::BytePos(5), "hi")
            .unwrap();
        let after_replace = h.inner().to_string();
        let undo_depth_after_replace = h.undo_depth();
        let redo_depth_after_replace = h.redo_depth();

        // undo
        // Phase 3.1 D4 (P3.1.5 / SA64 closure): `undo` now returns
        // `Option<CaretPos>`; `Some(_)` is success. T5a's
        // diagnostic remains a model-trace witness — the popped caret
        // value is the caret-unaware-path sentinel `CaretPos(0)` (the
        // T5a body calls the trait `replace` forwarding, not the
        // caret-aware `replace_with_caret` inherent method). The T5b
        // widget-path companion captures the caret-aware path.
        let undid = h.undo().is_some();
        let after_undo = h.inner().to_string();
        let undo_depth_after_undo = h.undo_depth();
        let redo_depth_after_undo = h.redo_depth();

        // redo
        let redid = h.redo().is_some();
        let after_redo = h.inner().to_string();
        let undo_depth_after_redo = h.undo_depth();
        let redo_depth_after_redo = h.redo_depth();

        eprintln!(
            "T5a — EditHistory<openapp_text::GapBuffer> model trace:\n\
             \t  after replace(0..5, \"hi\")  -> inner={after_replace:?} undo={undo_depth_after_replace} redo={redo_depth_after_replace}\n\
             \t  after undo (returned {undid}) -> inner={after_undo:?} undo={undo_depth_after_undo} redo={redo_depth_after_undo}\n\
             \t  after redo (returned {redid}) -> inner={after_redo:?} undo={undo_depth_after_redo} redo={redo_depth_after_redo}\n\
             Post-P3.1.5 (SA64 closure): EditHistory::undo / ::redo now \
             return `Option<CaretPos>` carrying the popped \
             transaction's caret_before / caret_after checkpoint. The \
             caret-unaware `TextModel::replace` forwarding path \
             (what this T5a body uses) records the sentinel \
             `CaretPos(0)` on both sides; the widget-side caret-aware \
             path lives in `EditHistory::replace_with_caret` which \
             TextField / TextArea bodies call into."
        );

        assert_eq!(after_replace, "hi");
        assert!(undid, "T5a: first undo must succeed");
        assert_eq!(after_undo, "hello");
        assert!(redid, "T5a: redo must succeed");
        assert_eq!(after_redo, "hi");
    });
}

// ───────────────────────────────────────────────────────────────────────
// T5b — Undo/redo caret behavior through the widget event path
// ───────────────────────────────────────────────────────────────────────

/// **T5b** — Phase 3.1 D4 BINDING contract pin (post-P3.1.6 Part 2;
/// originally `#[ignore]`'d DIAGNOSTIC PANIC at P3.1.0 commit
/// `91192c8`). Type "ab", then "가" (3-byte CJK), then Cmd+Z (undo)
/// and Cmd+Y (redo). Assert that the caret RESTORES across both
/// transitions per P3.1.5's checkpoint-model
/// `Transaction { caret_before, caret_after }`.
///
/// **Empirical answers (recorded by the diagnostic phase + verified
/// by P3.1.6 Part 2 post-P3.1.5 closure):**
///   - After type "ab": text = "ab", caret = `CaretPos(2)`, paint OK.
///   - After type "가" (1 USV append): text = "ab가", caret =
///     `CaretPos(3)`, paint OK.
///   - After Cmd+Z (undo 'ㄱ' transaction): text = "ab", caret =
///     `CaretPos(2)` (RESTORED to `caret_before` per D4), paint OK.
///   - After Cmd+Y (redo 'ㄱ' transaction): text = "ab가", caret =
///     `CaretPos(3)` (RESTORED to `caret_after` per D4), paint OK.
///
/// **Mutation-resistance witness.** Pre-P3.1.5 the v0.1 EditHistory
/// did NOT snapshot caret; undo/redo were model-only. The pre-P3.1.5
/// observed values were `caret = CaretPos(3)` after Cmd+Z (DANGLING
/// past end of "ab" which has only 2 USVs) — and the subsequent
/// paint panicked at `string_model.rs:118: byte index 3 is not a
/// char boundary` because byte 3 lands mid-codepoint in "ab"'s
/// 2-byte text. P3.1.5's `Transaction { caret_before, caret_after }`
/// checkpoint model closes this structurally; reverting P3.1.5
/// makes this assertion fail at runtime (the dangling caret returns).
#[test]
fn T5b_undo_redo_caret_position_diagnostic() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();

        // Type "ab" — caret advances to CaretPos(2).
        type_char(&mut app, "a");
        type_char(&mut app, "b");
        paint_once(&mut app);
        assert_eq!(handle.text(), "ab", "T5b seed: text after \"ab\"");
        assert_eq!(
            handle
                .caret()
                .expect("T5b: caret installed")
                .position_signal()
                .peek(),
            CaretPos(2),
            "T5b seed: caret at CaretPos(2) after \"ab\""
        );

        // Type "가" (U+AC00, 3 bytes, 1 USV) — caret advances to
        // CaretPos(3).
        type_char(&mut app, "가");
        paint_once(&mut app);
        assert_eq!(handle.text(), "ab가", "T5b seed: text after \"ab가\"");
        assert_eq!(
            handle
                .caret()
                .expect("T5b: caret installed")
                .position_signal()
                .peek(),
            CaretPos(3),
            "T5b seed: caret at CaretPos(3) after \"ab가\" \
             (3 USVs: a, b, 가 — NOT 5 bytes)"
        );

        // Cmd+Z (undo the implicit 'ㄱ' transaction). Per P3.1.5 D4
        // checkpoint-model: text restores to "ab"; caret restores to
        // CaretPos(2) (the popped transaction's `caret_before`).
        let cmd = Modifiers::NONE.with_accelerator(true);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".to_string()),
                modifiers: cmd,
                repeat: false,
            }
            .build(),
        );
        paint_once(&mut app);
        assert_eq!(
            handle.text(),
            "ab",
            "T5b BINDING (D4): Cmd+Z restores model to \"ab\""
        );
        assert_eq!(
            handle
                .caret()
                .expect("T5b: caret survives undo")
                .position_signal()
                .peek(),
            CaretPos(2),
            "T5b contract pin (D4 BINDING — SA64 closure via P3.1.5): \
             Cmd+Z restores caret to CaretPos(2) (the popped transaction's \
             caret_before; pre-edit position). Pre-P3.1.5 the caret stayed \
             at CaretPos(3) DANGLING past the end of \"ab\" (2 USVs) and \
             the next paint would have panicked at \
             string_model.rs:118: byte index 3 is not a char boundary. \
             Reverting P3.1.5's `Transaction.caret_before` checkpoint \
             model in crates/openapp-text/src/edit_history.rs turns this RED."
        );

        // Cmd+Y (redo the 'ㄱ' transaction). Per P3.1.5 D4
        // checkpoint-model: text restores to "ab가"; caret restores
        // to CaretPos(3) (the popped redo-stack transaction's
        // `caret_after`).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("y".to_string()),
                modifiers: cmd,
                repeat: false,
            }
            .build(),
        );
        paint_once(&mut app);
        assert_eq!(
            handle.text(),
            "ab가",
            "T5b BINDING (D4): Cmd+Y restores model to \"ab가\""
        );
        assert_eq!(
            handle
                .caret()
                .expect("T5b: caret survives redo")
                .position_signal()
                .peek(),
            CaretPos(3),
            "T5b contract pin (D4 BINDING — SA64 closure via P3.1.5): \
             Cmd+Y restores caret to CaretPos(3) (the popped redo-stack \
             transaction's caret_after; post-edit position)."
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T6 — Minimal reproducer for the phase2_textfield_e2e panic
// ───────────────────────────────────────────────────────────────────────

/// **T6** — Phase 3.1 D5 closure pin. Minimal IME sequence that
/// pre-Phase-3.1 panicked with
/// `string_model.rs:110: byte index N is not a char boundary` from
/// the `phase2_textfield_e2e_validates_10k_mixed_keystrokes` 22K-event
/// stress test; post-Phase-3.1-P3.1.3 the dispatcher converts USV →
/// BYTE at the platform boundary via
/// `TextModelRegistry::caret_pos_to_byte_for`, so the byte-range
/// arithmetic stays in byte space and no non-boundary write reaches
/// the model.
///
/// **Pre-P3.1.3 mechanism (now structurally closed).** The dispatcher
/// at `crates/openapp-widget/src/runtime.rs:2258-2264` read
/// `__ime_caret_get_position()` (a USV count under the SA57 contract)
/// and fed it as a BYTE-range start to `ime_set_composition`. After
/// typing two 3-byte CJK characters the caret position was 2 (USV),
/// but byte 2 is mid-"가" — `String::replace_range(2..2, "g")` panicked
/// in `text_slice` with "byte index 2 is not a char boundary." The
/// P3.1.3 migration routes the read through `caret_pos_to_byte_for`
/// at the read boundary (USV → BYTE) and routes the write through
/// `byte_to_caret_pos_for` at the write boundary (BYTE → USV); both
/// conversions go through the Layer-4 bridge methods on
/// `TextModelRegistry` (which forward to `TextModel::caret_pos_to_byte`
/// / `byte_to_caret_pos`). The dispatcher's internal arithmetic stays
/// in byte space; the widget hook contract stays in USV space; the
/// non-boundary write is impossible.
///
/// **Concrete sequence under test.** 4 events:
///   1. type "가" via TextInput
///   2. type "나" via TextInput
///   3. ImeComposition `{ preedit: "g", cursor: Some((1, 1)) }`
///   4. ImeCommit `{ text: "가" }`
///
/// **Post-P3.1.3 invariants this test pins:**
///   - **No panic.** The full sequence runs to completion; no
///     `string_model.rs:110` panic surfaces.
///   - **Pre-IME caret state.** After typing 2 CJK USVs the caret is
///     at `CaretPos(2)` (2 USVs, NOT 6 bytes).
///   - **Post-IME caret state.** After the ImeComposition + ImeCommit
///     the caret has advanced to `CaretPos(3)` — 2 pre-IME USVs + 1
///     IME-committed USV.
///   - **Final model text.** 3 USVs total (가 + 나 + 가). The ImeCommit
///     replaces the marked "g" preedit with "가"; the final byte
///     length is 9 (3 × 3-byte CJK) and the final char count is 3.
///
/// **Mechanism witness.** This test was `#[ignore]`'d at Phase 3.1
/// P3.1.0 ff-merge (commit `0f1fec5`) with rationale "DESIGN DOCUMENT —
/// un-ignored by P3.1.3 maker." This un-`#[ignore]` lands atomically
/// with the production migration per Phase 3.1 P3.1.3 AP#7 binding.
/// The diagnostic mechanism witness becomes a live regression pin.
#[test]
fn T6_minimal_panic_repro_for_string_model_byte_index_non_boundary() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();

        // Build the multibyte preamble. Two CJK characters = 6 bytes,
        // 2 USVs. After typing, caret position is `CaretPos(2)` (2
        // USVs), but model byte length = 6. Pre-P3.1.3 this divergence
        // (2 USVs vs 6 bytes) was the latent mechanism that surfaced
        // as the byte-index-non-boundary panic on the next IME event.
        type_char(&mut app, "가"); // U+AC00, 3 bytes UTF-8
        type_char(&mut app, "나"); // U+B098, 3 bytes UTF-8
        paint_once(&mut app);

        // Pre-IME pin — caret is at CaretPos(2), 2 USVs, 6 bytes.
        let pre_caret = handle
            .caret()
            .expect("T6: caret installed after typing 2 USVs")
            .position_signal()
            .peek();
        assert_eq!(
            pre_caret,
            CaretPos(2),
            "T6: caret is CaretPos(2) after typing 2 CJK USVs ('가나'); \
             byte length is 6 but the caret position is USV-counted per \
             Phase 3.1 D1 binding"
        );
        assert_eq!(handle.text(), "가나");
        assert_eq!(handle.text().len(), 6, "T6: pre-IME byte length is 6");
        assert_eq!(
            handle.text().with(|text| text.chars().count()),
            2,
            "T6: pre-IME char count is 2"
        );

        // Send the IME composition that pre-P3.1.3 panicked in
        // `string_model.rs:110`. Post-P3.1.3 the dispatcher converts
        // CaretPos(2) → BytePos(6) via `caret_pos_to_byte_for` at the
        // read boundary; the byte-range arithmetic stays in byte
        // space; no non-boundary write reaches the model.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "g".to_string(),
                cursor: Some((1, 1)),
            },
        );
        paint_once(&mut app);

        // Commit the composition with "가". The dispatcher writes the
        // new-end byte offset through `byte_to_caret_pos_for` at the
        // write boundary; the widget hook receives a USV count per
        // the Phase 3.1 D1 widget-hook unit binding.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeCommit {
                text: "\u{AC00}".to_string(), // "가"
            },
        );
        paint_once(&mut app);

        // Post-state pinning — the canonical D5 closure contract.
        let final_caret = handle
            .caret()
            .expect("T6: caret installed after IME commit")
            .position_signal()
            .peek();
        let final_text = handle.text();

        // The IME commit replaced the marked "g" preedit with "가" —
        // the model gained one USV (3 bytes). The caret advanced
        // through the IME path to the end of the inserted text. Post-
        // D5 the path lands at CaretPos(3) — 2 pre-IME USVs + 1 IME-
        // committed USV.
        assert_eq!(
            final_caret,
            CaretPos(3),
            "T6: caret advanced by 1 USV through the IME path; \
             expected CaretPos(3) (= 2 pre-IME USVs + 1 IME-committed \
             USV) post-Phase-3.1 D5 boundary conversion. \
             text={final_text:?} bytes={} chars={}",
            final_text.len(),
            final_text.with(|text| text.chars().count())
        );
        assert_eq!(
            final_text.with(|text| text.chars().count()),
            3,
            "T6: 3 USVs in final text (가, 나, 가 after replacing the \
             'g' preedit with '가')"
        );
        assert_eq!(
            final_text.len(),
            9,
            "T6: 9 bytes in final text (3 × 3-byte CJK USVs)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T6b — Cross-path determinism (D5 closure of T8 divergence)
// ───────────────────────────────────────────────────────────────────────

/// **T6b** — Phase 3.1 D5 cross-path determinism pin. Closes the
/// pre-Phase-3.1 T8 divergence where the same logical event "insert
/// 가 at caret=2 into 'ab'" produced different final caret state via
/// the TextInput path vs the ImeCommit path.
///
/// **Pre-Phase-3.1 divergence (now structurally closed):**
///   - **Path A (TextInput):** `TextField::handle_text_input` at
///     `text_field.rs:1158-1161` reads `caret.position().peek() +
///     text.chars().count()` = `2 + 1` = caret position 3 (USV).
///   - **Path D (ImeCommit):** `Runtime::dispatch_ime_commit` at
///     `runtime.rs:2410` fed the byte-end (`new_end = 2 + 3 = 5`) to
///     `__ime_caret_set_position`. The caret signal received 5
///     (byte offset) instead of 3 (USV count). The user saw the caret
///     "skip" forward by 2 positions on the next paint.
///
/// **Post-Phase-3.1 D5 convergence:** the dispatcher converts BYTE →
/// USV at the write boundary via `byte_to_caret_pos_for(5) = 3`
/// (post-replace text is "ab가"; byte 5 is the end-of-text byte; 3
/// USVs precede it). Both paths now write `CaretPos(3)` and the final
/// model text is `"ab가"` on both paths.
///
/// **Test design — two independent apps.** Each path runs against a
/// fresh `WidgetApp` to ensure no state bleeds between them. The
/// cross-path equality assertion is structurally rigorous: same
/// pre-state ("ab" + caret at CaretPos(2)) + same logical event
/// (insert "가") → same post-state on both paths.
///
/// **Independence rationale.** Running both paths sequentially against
/// a single app would conflate "Path A produces CaretPos(3)" with
/// "Path A's state at step N is what Path D sees as input at step
/// N+1." The independence ensures each path's final state is read
/// against an identical starting condition.
///
/// **First-principles derivation of `CaretPos(3)`:**
///   - Path A (TextInput): `CaretPos(2) + 1 = CaretPos(3)` (USV-add
///     per SA57 in `handle_text_input`).
///   - Path D (ImeCommit, post-D5): `byte_to_caret_pos_for("ab가", 5)
///     = CaretPos(3)` (3 USVs precede byte 5 in "ab가": a, b, 가).
#[test]
fn T6b_textinput_and_imecommit_paths_produce_identical_caret_state() {
    on_main(|| {
        // Path A — TextInput.
        let (mut app_a, handle_a) = build_focused_textfield();
        type_char(&mut app_a, "a");
        type_char(&mut app_a, "b");
        paint_once(&mut app_a);
        // Sanity: pre-IME caret is at CaretPos(2), text is "ab".
        assert_eq!(
            handle_a
                .caret()
                .expect("T6b: Path A caret installed")
                .position_signal()
                .peek(),
            CaretPos(2),
            "T6b: Path A pre-state caret is CaretPos(2) after typing \"ab\""
        );
        assert_eq!(handle_a.text(), "ab");

        // Multibyte insert via TextInput path (SA57 USV-add).
        let _ = app_a.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: "\u{AC00}".to_string(), // "가", 3 bytes, 1 USV
            }
            .build(),
        );
        paint_once(&mut app_a);
        let caret_a = handle_a
            .caret()
            .expect("T6b: Path A caret")
            .position_signal()
            .peek();
        let text_a = handle_a.text().with(str::to_owned);

        // Path D — ImeCommit.
        let (mut app_d, handle_d) = build_focused_textfield();
        type_char(&mut app_d, "a");
        type_char(&mut app_d, "b");
        paint_once(&mut app_d);
        // Sanity: pre-IME caret is at CaretPos(2), text is "ab".
        assert_eq!(
            handle_d
                .caret()
                .expect("T6b: Path D caret installed")
                .position_signal()
                .peek(),
            CaretPos(2),
            "T6b: Path D pre-state caret is CaretPos(2) after typing \"ab\""
        );
        assert_eq!(handle_d.text(), "ab");

        // Multibyte insert via ImeCommit path. Pre-Phase-3.1 this wrote
        // the byte-end (5) to the caret signal; post-Phase-3.1 D5 the
        // dispatcher converts BYTE → USV at the write boundary so the
        // caret signal receives the USV count (3).
        let _ = app_d.on_event(
            WindowId::MAIN,
            &UiEvent::ImeCommit {
                text: "\u{AC00}".to_string(), // "가", 3 bytes, 1 USV
            },
        );
        paint_once(&mut app_d);
        let caret_d = handle_d
            .caret()
            .expect("T6b: Path D caret")
            .position_signal()
            .peek();
        let text_d = handle_d.text().with(str::to_owned);

        // BINDING — cross-path determinism (D5 closure of T8 divergence).
        assert_eq!(
            caret_a, caret_d,
            "T6b: TextInput and ImeCommit paths produce identical caret \
             state under Phase 3.1 D5 boundary conversion. \
             Path A (TextInput) caret = {caret_a}; Path D (ImeCommit) \
             caret = {caret_d}; both should be CaretPos(3)."
        );
        assert_eq!(
            text_a, text_d,
            "T6b: TextInput and ImeCommit paths produce identical model \
             text. Path A text = {text_a:?}; Path D text = {text_d:?}; \
             both should be \"ab가\"."
        );
        assert_eq!(
            caret_a,
            CaretPos(3),
            "T6b: both paths converge to CaretPos(3) under Phase 3.1 D5 \
             boundary conversion (2 pre-IME USVs + 1 IME-inserted USV). \
             caret_a={caret_a}, caret_d={caret_d}"
        );
        assert_eq!(
            text_a, "ab\u{AC00}",
            "T6b: final model text on both paths is \"ab가\""
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T7 — handle_text_input caret-advance witness
// ───────────────────────────────────────────────────────────────────────

/// **T7** — Phase 3.1 D1 BINDING contract pin (post-P3.1.6 Part 2;
/// originally `#[ignore]`'d DIAGNOSTIC PANIC at P3.1.0 commit
/// `91192c8`). Type a single 3-byte multibyte character "가" via
/// `UiEvent::TextInput` (the production path that lands in
/// `TextField::handle_text_input`) and assert
/// `caret.position() == CaretPos(1)` — USV count, NOT byte count.
///
/// **Empirical answer (recorded by the diagnostic phase + verified
/// by P3.1.6 Part 2):**
///   - 1 TextInput "가" (3 bytes, 1 USV) → text = "가",
///     `caret.position() == CaretPos(1)`.
///
/// **Source:** `crates/openapp-widgets/src/text_field.rs:1158-1161`
/// reads `caret.position().peek() + text.chars().count()` and calls
/// `caret.set_position(new_pos)`. The advance is by USV count per
/// the SA57 binding — preserved structurally by P3.1.1's newtype
/// foundation (the `+ text.chars().count()` increment is now typed
/// against `CaretPos`, so a future PR that swaps `chars().count()`
/// for `text.len()` would surface as a type mismatch at the call site).
///
/// **Mutation-resistance witness.** Reverting SA57 (the
/// `chars().count()` advance back to byte length) would make the
/// post-event observed value `CaretPos(3)` (byte count). The
/// assertion below catches that mutation at runtime.
#[test]
fn T7_handle_text_input_caret_advance_witness() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();

        // One TextInput with a 3-byte multibyte char "가" (U+AC00).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: "\u{AC00}".to_string(),
            }
            .build(),
        );
        paint_once(&mut app);

        let caret_pos = handle
            .caret()
            .expect("T7: caret installed")
            .position_signal()
            .peek();
        let text = handle.text();

        // Sanity precondition.
        assert_eq!(
            text, "가",
            "T7 precondition: text after one \"가\" TextInput"
        );
        assert_eq!(text.len(), 3, "T7 precondition: 3 bytes");
        assert_eq!(
            text.with(|text| text.chars().count()),
            1,
            "T7 precondition: 1 USV"
        );

        // Phase 3.1 D1 BINDING contract pin.
        assert_eq!(
            caret_pos,
            CaretPos(1),
            "T7 contract pin (D1 BINDING — SA57): handle_text_input advances \
             caret by USV count, NOT byte count. For 1 USV typed the answer \
             is CaretPos(1) (NOT CaretPos(3)). Observed: {:?}. Reverting \
             SA57's `chars().count()` advance back to `text.len()` at \
             text_field.rs:1158-1161 turns this RED (observed becomes \
             CaretPos(3)). (Diagnostic phase answer recorded at commit \
             91192c8.)",
            caret_pos
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// T8 — dispatch_ime_commit caret witness
// ───────────────────────────────────────────────────────────────────────

/// **T8** — Phase 3.1 D5 BINDING contract pin (post-P3.1.6 Part 2;
/// originally `#[ignore]`'d DIAGNOSTIC PANIC at P3.1.0 commit
/// `91192c8`). Start from "ab" (caret at `CaretPos(2)`), send
/// `UiEvent::ImeCommit { text: "가" }`, and assert
/// `caret.position() == CaretPos(3)` — USV count, NOT byte count.
///
/// **Empirical answers (recorded by the diagnostic phase + verified
/// by P3.1.6 Part 2 post-P3.1.3 D5 closure):**
///   - Pre: text = "ab", caret = `CaretPos(2)`.
///   - Event: ImeCommit "가" (3 bytes, 1 USV).
///   - Post: text = "ab가", caret = `CaretPos(3)`.
///
/// **D5 closure (P3.1.3 carrier).** Pre-P3.1.3 the dispatcher at
/// `crates/openapp-widget/src/runtime.rs:2376-2411` called
/// `ime_replace(token, insert_range, commit_text)` which returned a
/// BYTE-offset new-end, and fed that raw byte offset to
/// `widget.__ime_caret_set_position(new_end)` → so the caret signal
/// received a BYTE offset (5) instead of a USV count (3). The user
/// saw the caret "skip" forward by 2 positions on the next paint
/// (the dangling caret would have landed mid-codepoint if the post-
/// IME text were shorter, surfacing as the
/// `string_model.rs:118: byte index N is not a char boundary` panic
/// class).
///
/// **Post-P3.1.3 D5 convergence:** the dispatcher converts BYTE→USV
/// at the write boundary via `byte_to_caret_pos_for(5) == CaretPos(3)`
/// (post-replace text is "ab가"; byte 5 is the end-of-text byte;
/// 3 USVs precede it). T6b (added by P3.1.3) is the cross-path
/// determinism witness: TextInput vs ImeCommit produce identical
/// `(model, caret)` for the same logical insertion.
///
/// **Mutation-resistance witness.** Reverting P3.1.3's IME byte→USV
/// boundary conversion makes the post-ImeCommit observed value
/// `CaretPos(5)` (the raw byte offset). The assertion below catches
/// that mutation at runtime.
#[test]
fn T8_dispatch_ime_commit_caret_witness() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();

        // Pre-state: type "ab" (caret at CaretPos(2)).
        type_char(&mut app, "a");
        type_char(&mut app, "b");
        paint_once(&mut app);
        assert_eq!(handle.text(), "ab", "T8 precondition: text = \"ab\"");
        assert_eq!(
            handle
                .caret()
                .expect("T8: caret installed")
                .position_signal()
                .peek(),
            CaretPos(2),
            "T8 precondition: caret at CaretPos(2) after \"ab\""
        );

        // Send ImeCommit with a 3-byte multibyte char "가" (U+AC00).
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeCommit {
                text: "\u{AC00}".to_string(),
            },
        );
        paint_once(&mut app);

        // Post-state: text = "ab가" (5 bytes, 3 USVs), caret = CaretPos(3).
        assert_eq!(
            handle.text(),
            "ab가",
            "T8 BINDING: ImeCommit appends \"가\" to \"ab\""
        );
        assert_eq!(
            handle.text().len(),
            5,
            "T8 BINDING: post-ImeCommit byte length = 5 (\"ab\" + \"가\")"
        );
        assert_eq!(
            handle.text().with(|text| text.chars().count()),
            3,
            "T8 BINDING: post-ImeCommit USV count = 3 (a, b, 가)"
        );

        // Phase 3.1 D5 BINDING contract pin.
        assert_eq!(
            handle
                .caret()
                .expect("T8: caret survives ImeCommit")
                .position_signal()
                .peek(),
            CaretPos(3),
            "T8 contract pin (D5 BINDING — P3.1.3 closure): ImeCommit \
             converges with TextInput on USV-counted caret semantics. \
             Expected CaretPos(3) (= 2 pre-IME USVs + 1 IME-committed \
             USV). Reverting P3.1.3's byte→USV boundary conversion at \
             crates/openapp-widget/src/runtime.rs:2410 turns this RED \
             (observed becomes CaretPos(5) = byte count). \
             (Diagnostic phase answer recorded at commit 91192c8.)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// Dead-code witnesses — silence "unused import" warnings for the
// `RefCell` + `Rc` shapes the diagnostic file documents but does not
// directly construct (parity with phase2_textfield_e2e.rs:1207-1214).
// ───────────────────────────────────────────────────────────────────────

#[allow(dead_code)]
type _RefCellWitness = RefCell<()>;
#[allow(dead_code)]
type _RcWitness = Rc<()>;
