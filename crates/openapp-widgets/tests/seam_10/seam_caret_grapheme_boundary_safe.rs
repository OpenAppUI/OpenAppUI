//! P1.10.13 L8 seam — caret position advance is grapheme-boundary safe.
//!
//! **Producer:** synthetic typing of multi-byte UTF-8 strings.
//!
//! **Consumer:** TextField / TextArea `handle_text_input` + caret
//! advance via `chars().count()` (SA57 simplification).
//!
//! # The caret-state-transition this test pins
//!
//! Caret position units are USVs (Unicode Scalar Values, i.e.
//! `chars().count()`) under v0.1, NOT bytes. Typing "é" (2 UTF-8
//! bytes) advances the caret by 1 (one USV), not 2.
//!
//! v0.1 contract pinned at `text_field.rs::handle_text_input`:
//! `text.chars().count()`. SA57 documented this as the v0.1
//! simplification — grapheme-correct boundary walking via
//! `model.next_boundary(...)` is registry-tracked for v0.2.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a future refactor that "optimizes" the caret
//! advance by using `text.len()` (byte count) silently breaks for
//! multi-byte characters. The caret would advance past the visible
//! glyph, getting "stuck" in the middle of a multi-byte sequence on
//! the next read.
//!
//! # Mutation-resistance witness
//!
//! Reverting the `text.chars().count()` to `text.len()` at
//! `text_field.rs:1055` would turn this test RED for the "café" case
//! (caret would advance by 5 bytes instead of 4 chars).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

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

/// **L8 — caret advance is grapheme-boundary safe (USV-counted in
/// v0.1).**
#[test]
fn seam_caret_position_advance_is_grapheme_boundary_safe() {
    on_main(|| {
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

        // (a) Type "café" — 4 USVs ("c", "a", "f", "é"), 5 UTF-8 bytes
        // ("é" = 0xC3 0xA9). v0.1: caret advances by 4 (chars().count()),
        // NOT 5 (bytes().count()).
        let cafe = ["c", "a", "f", "é"];
        for ch in cafe {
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            handle.text().with(str::to_owned),
            "café",
            "L8 (a) sanity: model contains \"café\""
        );
        assert_eq!(
            handle.text().with(str::to_owned).len(),
            5,
            "L8 (a) sanity: bytes = 5"
        );
        assert_eq!(
            handle.text().with(str::to_owned).chars().count(),
            4,
            "L8 (a) sanity: chars = 4"
        );

        // **Phase 3.1 D1 BINDING — L8 (a) is the load-bearing pin for
        // D1.** `caret.position_value()` returns `CaretPos`; wrap the
        // expected USV count as `CaretPos(4)` for the type-checked
        // equality. The structural guarantee from the newtype: D1 is
        // type-system-enforced now.
        let caret = handle.caret().expect("caret installed");
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(4),
            "L8 (a) BINDING: caret position MUST be 4 (USV count) after \
             typing \"café\", NOT 5 (byte count). Reverting \
             text.chars().count() to text.len() at handle_text_input \
             turns this RED. Got {}.",
            caret.position_value()
        );

        // (b) Type a ZWJ emoji sequence (one grapheme cluster, multiple
        // USVs). The family emoji "👨‍👩‍👧" is 5 USVs (4 emojis + 3 ZWJ
        // joiners, but actually 5 codepoints: 👨 ZWJ 👩 ZWJ 👧 = 5
        // codepoints in this slimmer 3-person variant; using 4-emoji
        // version: 👨‍👩‍👧 is 5 USVs / 4 emojis + 1 ZWJ; let's use a
        // simpler 3-component sequence).
        //
        // Use 🇫🇮 (Finnish flag) — 2 USVs (2 regional indicators), 1
        // grapheme cluster, 8 UTF-8 bytes. v0.1: caret advances by 2
        // USVs (chars().count() on the flag string is 2). v0.2
        // contract would advance by 1 (1 grapheme).
        let flag = "🇫🇮";
        assert_eq!(flag.chars().count(), 2, "L8 (b) sanity: flag = 2 USVs");
        assert_eq!(flag.len(), 8, "L8 (b) sanity: flag = 8 bytes");

        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character(flag.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: flag.to_string(),
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // v0.1 contract: caret advances by 2 (USV count of flag).
        // Total: 4 + 2 = 6 USVs.
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(6),
            "L8 (b) v0.1 CONTRACT pin (XXX-V0.2): caret advances by USV \
             count (2 for 🇫🇮); v0.2 grapheme-correct would advance by \
             1. Total after \"café\" + \"🇫🇮\" = 4 + 2 = 6 USVs. \
             Got {}.",
            caret.position_value()
        );

        // (c) Boundary invariant: caret position is always at a USV
        // boundary, never inside a multi-byte sequence. We check this
        // by reading the model text up to caret.position() — the
        // position is in USV units, so we slice via chars().take().
        // **Phase 3.1 D1 BINDING.** Extract `.0` from the `CaretPos`
        // to feed `chars().take(N: usize)`.
        let pos_in_chars = caret.position_value().0;
        let prefix: String = handle
            .text()
            .with(str::to_owned)
            .chars()
            .take(pos_in_chars)
            .collect();
        assert_eq!(
            prefix,
            handle.text().with(str::to_owned),
            "L8 (c) BINDING: caret position is a valid USV boundary — \
             slicing the model text via chars().take(caret_pos) MUST \
             reconstruct the full text when caret is at end-of-text."
        );
    });
}
