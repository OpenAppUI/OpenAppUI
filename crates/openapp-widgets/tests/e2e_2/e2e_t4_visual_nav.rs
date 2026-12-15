//! Card T4 · finding **A4-03** — TextArea Up/Down arrows walk LOGICAL `\n`
//! lines, not visual soft-wrapped rows.
//!
//! # What this pins (auditor #2 of Card T4)
//!
//! > after ArrowDown the caret byte lies in a LOWER visual row, and ArrowUp
//! > returns.
//!
//! `caret_edit::vertical()` (the Up/Down arm reached by `nav_caret` →
//! `move_caret`) splits the model on `\n` only and ignores the wrapped
//! `LaidOutParagraph`. For a single logical paragraph that soft-wraps to many
//! visual rows (`soft_wrap` defaults to `true`), `vertical(down)` hits
//! `line_end >= text.len()` and returns `Some(cur)` — a **no-op** — because the
//! whole wrapped paragraph is ONE logical line. So ArrowDown from the top of a
//! wrapped paragraph does not descend a visual row, and ArrowUp from the bottom
//! does not ascend one.
//!
//! # The pixel-free invariant
//!
//! Pinning the exact landing byte needs the paint-time `LaidOutParagraph`
//! (unavailable once the widget is in the app), so this witness pins the
//! INVARIANT the finding names without derived geometry: on a paragraph proven
//! (via the public layout engine) to wrap to ≥ 3 visual rows,
//!   * ArrowDown from USV 0 must move the caret DOWN into a lower row ⇒
//!     `position_usv > 0`;
//!   * ArrowUp from the document end must move the caret UP into a higher row ⇒
//!     `position_usv < len`.
//! Both hold for any correct visual-row implementation and both FAIL for the
//! logical-line no-op shipped on `bd20dafc7`.
//!
//! # Driving path — the REAL stack
//!
//! `HeadlessHarness<WidgetApp>` → click-to-focus → `Key::ArrowDown` / `ArrowUp`
//! dispatched through the runtime into the focused `TextArea::handle`.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{CaretPos, TextLayoutEngine, TextStyle};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, rich_text_area_bound, text_area_bound, TextAreaHandle};

use openapp_text::EditHistory;

const WINDOW: Size = Size {
    width: 400.0,
    height: 240.0,
};
/// The editor well is 120 px wide (the card's TextArea width).
const WELL_W: f32 = 120.0;
const INSIDE: Point = Point::new(20.0, 24.0);

type Handle = TextAreaHandle<EditHistory<openapp_text::GapBuffer>>;

/// A single logical paragraph (no `\n`) of many short ASCII words — it
/// soft-wraps to many visual rows at 120 px but is ONE logical line, exactly
/// the shape the finding regresses on.
fn wrapped_paragraph() -> String {
    let mut s = String::new();
    for i in 0..120 {
        if i > 0 {
            s.push(' ');
        }
        s.push_str("word");
    }
    s
}

fn build(value: Signal<String>) -> (WidgetApp, Handle) {
    install_default_text_model_registry_factory();
    let builder = text_area_bound(value).max_rows(Some(3));
    let handle = builder.handle();
    let area = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(WELL_W).height(60.0).body(area)
    });
    let root = move || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

/// Precondition guard: the chosen text really wraps to ≥ 3 visual rows at the
/// well width, via the SAME public layout engine the widget paints with. If
/// this ever fails the TEST is wrong (the text stopped wrapping), not the
/// finding — so it is asserted separately with its own message.
fn assert_wraps_to_at_least_3_rows(text: &str) {
    let style = TextStyle::plain(14.0, Color::rgba(0, 0, 0, 0xFF));
    let para =
        TextLayoutEngine::new().layout(text, &style, WELL_W, openapp_geo::LayoutDirection::Ltr);
    assert!(
        para.line_count() >= 3,
        "test precondition: the seeded paragraph must soft-wrap to ≥3 visual \
         rows at {WELL_W}px (got {} rows) — otherwise ArrowDown/Up are \
         legitimately no-ops and the witness would not exercise A4-03",
        para.line_count()
    );
}

/// **A4-03 auditor #2 (Down leg) — ArrowDown from the top of a wrapped
/// paragraph must descend a visual row.**
#[test]
fn arrow_down_descends_a_visual_row_in_a_wrapped_paragraph() {
    common::on_main(|| {
        let text = wrapped_paragraph();
        assert_wraps_to_at_least_3_rows(&text);

        let value = Signal::new(text);
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(caret.position_value().0, 0, "seed: caret at row 0, col 0");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };

        let landed = caret.position_value().0;
        assert!(
            landed > 0,
            "[A4-03 auditor #2] ArrowDown on a paragraph that wraps to ≥3 \
             visual rows must move the caret into a LOWER visual row \
             (position_usv > 0). caret_edit::vertical() walks logical `\\n` \
             lines; the whole wrapped paragraph is one logical line, so \
             `line_end >= text.len()` and Down returns Some(cur) — a no-op. \
             Observed caret still at USV {landed}."
        );
    });
}

/// **A4-03 auditor #2 (Up leg) — ArrowUp from the end of a wrapped paragraph
/// must ascend a visual row.**
#[test]
fn arrow_up_ascends_a_visual_row_in_a_wrapped_paragraph() {
    common::on_main(|| {
        let text = wrapped_paragraph();
        assert_wraps_to_at_least_3_rows(&text);
        let len = text.chars().count();

        let value = Signal::new(text);
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(len));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(caret.position_value().0, len, "seed: caret at document end");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowUp;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };

        let landed = caret.position_value().0;
        assert!(
            landed < len,
            "[A4-03 auditor #2] ArrowUp from the last visual row of a wrapped \
             paragraph must move the caret into a HIGHER visual row \
             (position_usv < len={len}). The logical-line arm returns Some(cur) \
             because `line_start == 0`. Observed caret still at USV {landed}."
        );
    });
}

/// **Teeth control (GREEN) — the same ArrowDown observable moves across HARD
/// `\n` lines.** With explicit newlines, logical rows == visual rows, so the
/// logical-line nav DOES descend. Proves the caret-move observable is wired and
/// the RED on a soft-wrapped single paragraph is a real visual-vs-logical
/// discrimination, not a dead ArrowDown.
#[test]
fn arrow_down_moves_across_hard_newline_lines_control() {
    common::on_main(|| {
        // Three short hard-`\n` lines that do NOT wrap at 120px.
        let text = "aa\nbb\ncc".to_string();
        let value = Signal::new(text);
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };

        let landed = caret.position_value().0;
        assert!(
            landed > 0,
            "teeth control: ArrowDown across hard-`\\n` lines must descend \
             (logical == visual here) — proving the soft-wrap RED is a real \
             discrimination. Observed caret at USV {landed}."
        );
    });
}

/// **A4-03 — RichTextArea sibling.** The finding names `rich_text_area.rs`'s
/// Up/Down arm alongside TextArea's; both route through the SAME shared
/// `caret_edit::move_caret` → `vertical`, so the visual-row fix must reach the
/// styled area too. ArrowDown on a wrapped RichTextArea paragraph descends a
/// visual row, ArrowUp from the end ascends one.
#[test]
fn rich_text_area_arrow_down_up_walks_visual_rows() {
    common::on_main(|| {
        let text = wrapped_paragraph();
        assert_wraps_to_at_least_3_rows(&text);
        let len = text.chars().count();

        install_default_text_model_registry_factory();
        let value = Signal::new(text);
        let builder = rich_text_area_bound(value).max_rows(Some(3));
        let handle = builder.handle();
        let area = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(WELL_W).height(60.0).body(area)
        });
        let root = move || WidgetApp::root(column().child(well));
        let app = WidgetApp::new_once(root);

        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");

        // Down leg: from the top the caret must descend into a lower visual row.
        caret.set_position(CaretPos(0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        let down = caret.position_value().0;
        assert!(
            down > 0,
            "[A4-03 RTA] ArrowDown on a wrapped RichTextArea paragraph must \
             descend a visual row (position_usv > 0); observed {down}."
        );

        // Up leg: from the document end the caret must ascend a visual row.
        caret.set_position(CaretPos(len));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowUp;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        let up = caret.position_value().0;
        assert!(
            up < len,
            "[A4-03 RTA] ArrowUp from the last visual row of a wrapped \
             RichTextArea must ascend a visual row (position_usv < len={len}); \
             observed {up}."
        );
    });
}
