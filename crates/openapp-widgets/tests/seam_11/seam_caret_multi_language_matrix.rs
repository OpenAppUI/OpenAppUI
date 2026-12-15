//! Multi-language event-driven matrix for the Phase 3.1 caret refactor
//! (P3.1.6 Sub-deliverable D — Part 2 of 2 commit on this branch).
//!
//! # Card scope
//!
//! Part 2 of P3.1.6. Each test drives a hand-curated event sequence
//! (typing / undo-redo / paste / IME-commit) on a focused TextField
//! over one of the canonical language families (ASCII / Latin-1 /
//! CJK / emoji / combining marks / mixed-script) and asserts the
//! per-event invariants AND the post-sequence final state.
//!
//! The matrix complements the proptest property suite at
//! `crates/openapp-widget/tests/seam_caret_invariants_proptest_part2.rs`:
//! proptest is the universal-quantification witness over the input
//! space; this matrix is the specific-case battery for each language
//! family's edge cases.
//!
//! # Per-event invariants (asserted after every event)
//!
//! - **(a) caret.position().0 <= model.usv_count()**: the caret never
//!   escapes the model's USV count (Phase 3.1 D1 BINDING).
//! - **(b) caret_pos_to_byte(caret.position()) is on a char boundary**:
//!   the byte offset corresponding to the caret is always a valid
//!   UTF-8 boundary (Phase 3.1 D2 + D3 BINDING).
//! - **(c) paint never panics**: the post-event paint pass completes
//!   without surfacing the `string_model.rs:118: byte index N is not
//!   a char boundary` Class E panic.
//!
//! # Post-sequence invariants
//!
//! - **(d) model text matches expected**: per-family expected-final-text
//!   value.
//! - **(e) caret position matches expected**: per-family expected-final-
//!   caret value.
//!
//! # See also
//!
//! - `crates/openapp-widget/tests/seam_caret_invariants_proptest_part2.rs`
//!   — proptest universal-quantification companion (B-cat-3 + B-cat-4 +
//!   B-cat-5).
//! - `tests/seam_caret_units_diagnostic.rs` — T1-T8 + T6b live contract
//!   pins (the archaeological design document this matrix builds on).
//! - `docs/build/phase3.1/p3-1-6-invariant-property-tests-and-cluster-b-verification.md`
//!   — the card spec §"Sub-deliverable D".

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{CaretPos, EditHistory, TextModel};
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ────────────────────────────────────────────────────────────────────
// Worker infrastructure — every test routes through one thread per
// the signal-runtime thread-affinity invariant.
// ────────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

fn build_focused_textfield() -> (
    WidgetApp,
    openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    openapp_text::install_default_text_model_registry_factory();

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

    let field_id = handle.widget_id().expect("widget_id");
    let click_pos = widget_centroid(&mut app, field_id);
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

fn paint_once(app: &mut WidgetApp) {
    let viewport = Size {
        width: 320.0,
        height: 80.0,
    };
    let mut painter = MockPainter::default();
    app.draw(WindowId::MAIN, &mut painter, viewport);
}

/// Send a single character via the canonical `KeyDown` + `TextInput`
/// pair (mirrors what production browsers + winit emit).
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

fn cmd_z(app: &mut WidgetApp, shift: bool) {
    let mut modifiers = Modifiers::NONE.with_shift(shift);
    modifiers.accelerator = true;
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("z".to_string()),
            modifiers,
            repeat: false,
        }
        .build(),
    );
}

/// Assert the per-event invariants on a focused TextField after an
/// event dispatch + paint pass.
///
/// Per-event invariants (per card spec §"Sub-deliverable D"):
/// - (a) caret.position().0 <= model.usv_count()
/// - (b) caret_pos_to_byte(caret) is on a char boundary
/// - (c) no panic during paint (asserted by the test not catching a
///   panic — if paint panics, the test fails)
fn assert_per_event_invariants(
    handle: &openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    context: &str,
) {
    let caret = handle.caret().expect("caret installed");
    let caret_pos = caret.position_value();
    let text = handle.text().with(str::to_owned);
    let usv_count = text.chars().count();
    assert!(
        caret_pos.0 <= usv_count,
        "Per-event invariant (a) violated at {}: caret_pos={:?} > usv_count={}, text={:?}",
        context,
        caret_pos,
        usv_count,
        text
    );
    let text_snapshot: String = text.to_string();
    let byte_pos =
        openapp_text::GapBuffer::from(text_snapshot.as_str()).caret_pos_to_byte(caret_pos);
    assert!(
        text_snapshot.is_char_boundary(byte_pos.0),
        "Per-event invariant (b) violated at {}: caret_pos_to_byte({:?})={:?} \
         is NOT a char boundary in {:?}",
        context,
        caret_pos,
        byte_pos,
        text_snapshot
    );
}

// ────────────────────────────────────────────────────────────────────
// Matrix tests — one #[test] per language family + event pattern.
// ────────────────────────────────────────────────────────────────────

/// **ASCII baseline.** Type "hello world" character-by-character via
/// TextInput; assert per-event invariants + final caret = 11 USVs.
#[test]
fn seam_caret_multi_language_matrix_ascii_baseline() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        let chars: Vec<&str> = vec!["h", "e", "l", "l", "o", " ", "w", "o", "r", "l", "d"];
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("ascii event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), "hello world");
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(11),
            "ASCII baseline: caret at CaretPos(11) after typing 11 ASCII chars"
        );
    });
}

/// **Latin-1 two-byte codepoints.** Type "café naïve" character-by-
/// character; assert per-event invariants + USV-counted caret.
#[test]
fn seam_caret_multi_language_matrix_latin1_two_byte_codepoints() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        let chars: Vec<&str> = vec!["c", "a", "f", "é", " ", "n", "a", "ï", "v", "e"];
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("latin1 event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), "café naïve");
        // 10 USVs total (5 letters in "café " + 5 letters in "naïve"
        // including the accents counted as 1 USV each).
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(10),
            "Latin-1: caret at CaretPos(10) USVs (NOT 12 bytes — \"é\" + \"ï\" \
             each contribute 2 UTF-8 bytes but 1 USV)"
        );
        assert_eq!(
            handle.text().with(str::to_owned).len(),
            12,
            "Latin-1: 12 bytes (2 multi-byte USVs)"
        );
    });
}

/// **CJK three-byte codepoints.** Type "가나다 你好 こんに" character-by-
/// character; per-event invariants + USV-counted caret over multi-script
/// CJK.
#[test]
fn seam_caret_multi_language_matrix_cjk_three_byte_codepoints() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        let chars: Vec<&str> = vec!["가", "나", "다", " ", "你", "好", " ", "こ", "ん", "に"];
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("cjk event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), "가나다 你好 こんに");
        // 10 USVs total. Byte length: 3*3 + 1 + 3*2 + 1 + 3*3 = 26 bytes.
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(10),
            "CJK: caret at CaretPos(10) USVs"
        );
        assert_eq!(handle.text().with(str::to_owned).chars().count(), 10);
    });
}

/// **Emoji four-byte codepoints.** Type "😀👋🎉🚀" character-by-
/// character. Note: each emoji is one USV (no ZWJ — those are
/// forward-pinned to v0.2).
#[test]
fn seam_caret_multi_language_matrix_emoji_four_byte_codepoints() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        let chars: Vec<&str> = vec!["😀", "👋", "🎉", "🚀"];
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("emoji event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), "😀👋🎉🚀");
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(4),
            "Emoji: caret at CaretPos(4) USVs (NOT 16 bytes — each emoji \
             is a 4-byte UTF-8 codepoint counted as 1 USV)"
        );
        assert_eq!(
            handle.text().with(str::to_owned).len(),
            16,
            "Emoji: 16 bytes (4 × 4-byte USVs)"
        );
    });
}

/// **Combining marks (decomposed form).** Type "e" + U+0301
/// (combining acute accent) — 2 USVs total, 1 grapheme cluster.
///
/// **v0.1 BINDING.** Caret advances by USV count (per D1), so the
/// result is `CaretPos(2)` after typing the 2-USV sequence. v0.2's
/// `GraphemePos` newtype (forward-pinned per Phase 3.1 INDEX line
/// 596) will give grapheme-cluster-aware semantics; in v0.1 the
/// USV count is the contract.
///
/// Per the card spec §"Sub-deliverable D" test 5: this is the
/// decomposed-form witness; the precomposed form ("é" = U+00E9 =
/// 1 USV) is exercised by the Latin-1 test above.
#[test]
fn seam_caret_multi_language_matrix_combining_marks_decomposed_form() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        // Decomposed form: 'e' + U+0301 (COMBINING ACUTE ACCENT)
        let chars: Vec<&str> = vec!["e", "\u{0301}"];
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("combining event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), "e\u{0301}");
        assert_eq!(
            handle.text().with(str::to_owned).chars().count(),
            2,
            "Combining marks: 2 USVs ('e' + U+0301), NOT 1 grapheme"
        );
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(2),
            "Combining marks (decomposed): caret advances by USV count = 2 \
             (v0.1 D1 binding; v0.2 GraphemePos forward-pinned per Phase 3.1 \
             INDEX line 596)"
        );
    });
}

/// **Mixed-script sentence.** Type "Hello 世界 こんにちは café 😀" — a
/// 5-script mixed sentence — character-by-character; per-event invariants.
#[test]
fn seam_caret_multi_language_matrix_mixed_script_sentence() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        // Decompose the sentence into per-USV strings.
        let sentence = "Hello 世界 こんにちは café 😀";
        let chars: Vec<String> = sentence.chars().map(|c| c.to_string()).collect();
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("mixed event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), sentence);
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(sentence.chars().count()),
            "Mixed-script: caret at CaretPos = USV count = {}",
            sentence.chars().count()
        );
    });
}

/// **Undo/redo across multibyte.** Type "café가😀" (6 USVs), then
/// Cmd+Z 6 times, then Cmd+Shift+Z 6 times. Per-event invariants
/// hold throughout; the model + caret restore correctly per the
/// D4 checkpoint contract.
///
/// This is the explicit undo/redo × multibyte cross-product witness
/// (extends the proptest property `P-B-3-bounds` with a specific-case
/// multi-byte scenario).
#[test]
fn seam_caret_multi_language_matrix_undo_redo_across_multibyte() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        let chars: Vec<&str> = vec!["c", "a", "f", "é", "가", "😀"];
        // Forward pass: type each char.
        for (i, ch) in chars.iter().enumerate() {
            type_char(&mut app, ch);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("type event #{}", i));
        }
        assert_eq!(handle.text().with(str::to_owned), "café가😀");
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(6),
            "Undo/redo cross-product: post-type caret at CaretPos(6)"
        );
        // Undo 6 times — model + caret restore to initial state.
        for i in 0..6 {
            cmd_z(&mut app, false);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("undo event #{}", i));
        }
        assert_eq!(
            handle.text().with(str::to_owned),
            "",
            "Undo/redo cross-product: after 6 Cmd+Z model is empty"
        );
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(0),
            "Undo/redo cross-product: after 6 Cmd+Z caret at CaretPos(0) \
             (per D4 checkpoint-model)"
        );
        // Redo 6 times — model + caret restore to post-type state.
        for i in 0..6 {
            cmd_z(&mut app, true);
            paint_once(&mut app);
            assert_per_event_invariants(&handle, &format!("redo event #{}", i));
        }
        assert_eq!(
            handle.text().with(str::to_owned),
            "café가😀",
            "Undo/redo cross-product: after 6 Cmd+Shift+Z model restored"
        );
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(6),
            "Undo/redo cross-product: after 6 Cmd+Shift+Z caret at CaretPos(6)"
        );
    });
}

/// **IME-commit multi-character.** Send a single ImeCommit with a
/// 5-character preedit "안녕하세요" (5 USVs, 15 bytes); assert
/// caret = CaretPos(5) post-commit per D5.
///
/// **D5 binding.** The dispatcher converts byte→USV at the write
/// boundary (per `runtime.rs:2410 byte_to_caret_pos_for`); the
/// observed caret is USV-counted regardless of the commit text's
/// byte length.
#[test]
fn seam_caret_multi_language_matrix_ime_commit_multi_character() {
    on_main(|| {
        let (mut app, handle) = build_focused_textfield();
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeCommit {
                text: "안녕하세요".to_string(),
            },
        );
        paint_once(&mut app);
        assert_eq!(handle.text().with(str::to_owned), "안녕하세요");
        assert_eq!(
            handle.text().with(str::to_owned).len(),
            15,
            "IME commit: 15 bytes (5 × 3-byte Hangul codepoints)"
        );
        assert_eq!(
            handle.text().with(str::to_owned).chars().count(),
            5,
            "IME commit: 5 USVs"
        );
        assert_eq!(
            handle.caret().expect("caret").position_value(),
            CaretPos(5),
            "IME commit: caret at CaretPos(5) USVs (D5 binding — \
             dispatcher converts byte→USV at write boundary; \
             observed = USV count, NOT byte count 15)"
        );
        assert_per_event_invariants(&handle, "post-ime-commit");
    });
}

/// **Paste multibyte.** Drive a `UiEvent::TextInput { text:
/// "café가😀" }` (synthetic paste; the production Cmd+V path
/// also lands here when the clipboard contains text — see
/// `text_field.rs::handle_text_input`). Assert the final caret
/// state matches the character-by-character path.
///
/// **D1 binding witness.** A bulk-paste of N USVs advances the
/// caret by N USVs, matching the per-character path. Reverting
/// SA57's `chars().count()` to `text.len()` makes this fail with
/// the observed caret being the byte length.
#[test]
fn seam_caret_multi_language_matrix_paste_multibyte_via_clipboard() {
    on_main(|| {
        // Reference: same content typed character-by-character.
        let (mut app_ref, handle_ref) = build_focused_textfield();
        for ch in ["c", "a", "f", "é", "가", "😀"] {
            type_char(&mut app_ref, ch);
        }
        paint_once(&mut app_ref);
        let ref_text = handle_ref.text().with(str::to_owned);
        let ref_caret = handle_ref.caret().expect("caret").position_value();

        // Synthetic bulk paste via TextInput with multi-USV payload.
        let (mut app_paste, handle_paste) = build_focused_textfield();
        let _ = app_paste.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: "café가😀".to_string(),
            }
            .build(),
        );
        paint_once(&mut app_paste);
        let paste_text = handle_paste.text().with(str::to_owned);
        let paste_caret = handle_paste.caret().expect("caret").position_value();

        assert_eq!(
            paste_text, ref_text,
            "Paste multibyte: text divergence between bulk-paste and \
             char-by-char paths"
        );
        assert_eq!(
            paste_caret, ref_caret,
            "Paste multibyte: caret divergence between bulk-paste ({:?}) \
             and char-by-char ({:?}) paths",
            paste_caret, ref_caret
        );
        assert_eq!(
            paste_caret,
            CaretPos(6),
            "Paste multibyte: caret at CaretPos(6) USVs after bulk paste \
             (NOT byte length 13)"
        );
        assert_per_event_invariants(&handle_paste, "post-paste");
    });
}
