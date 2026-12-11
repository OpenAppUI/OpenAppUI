//! Keyboard-completeness gates for the CodeArea scaffold — the motion/edit
//! chords beyond the basic arrows already covered by the scaffold shipgate:
//! ⇧⌘-arrow extension + typing-replaces, ⌘-arrows on multibyte lines, the
//! caret_to_line_x column-affinity path (Arrow Up/Down, PageUp/PageDown) on
//! ragged + multibyte buffers, PageUp/PageDown clamping, block-indent /
//! ⇧Tab-outdent (mixed tabs+spaces, partial removal / removed_any), Enter
//! auto-indent (tab-char + mid-indent + undo), and Home/End on leading
//! whitespace. Behavioral asserts over the model text / caret bytes through
//! `HeadlessHarness`, in the scaffold ship-gate idiom.
//!
//! Every gate names the product-code revert that REDs it (AP#18). Helpers
//! are copied from `code_area_scaffold_shipgate.rs` (test files cannot
//! import each other).

// Home/End gestures are declared off macOS; the boundary assertions stay.
#[path = "../support/boundary_input.rs"]
mod boundary_input;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_text::{EditHistory, TextModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{code_area_shared, CodeAreaHandle};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// Whether the caret bar paints inside the physical region. Card `w3-04`:
/// the caret is the TEXT INK (as in every editor), so its colour no longer
/// tells it from a glyph — the caret is what the BLINK changes. The region is
/// read in the shown phase and in the hidden phase (the runtime's own blink,
/// stepped on the synthetic clock), then the caret is shown again; any pixel
/// that differs is the bar.
fn caret_in(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
) -> bool {
    fn grab(
        h: &mut HeadlessHarness<WidgetApp>,
        (x0, y0): (u32, u32),
        (x1, y1): (u32, u32),
    ) -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                out.push(h.pixel_at(x, y));
            }
        }
        out
    }
    if !caret_phase(h, true) {
        return false; // nothing caret-bearing is focused: no bar anywhere
    }
    let shown = grab(h, (x0, y0), (x1, y1));
    if !caret_phase(h, false) {
        return false;
    }
    let hidden = grab(h, (x0, y0), (x1, y1));
    caret_phase(h, true);
    shown != hidden
}

/// Advance the synthetic clock one blink phase at a time until the focused
/// caret's blink phase is `want` (a fresh edit holds the first toggle, so it
/// may take two). `false` when nothing caret-bearing is focused.
fn caret_phase(h: &mut HeadlessHarness<WidgetApp>, want: bool) -> bool {
    fn phase(h: &HeadlessHarness<WidgetApp>) -> Option<bool> {
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)?
            .focused_caret_visible_for_test()
    }
    for _ in 0..8 {
        match phase(h) {
            None => return false,
            Some(v) if v == want => return true,
            Some(_) => {
                let _ = h.advance(std::time::Duration::from_millis(600));
            }
        }
    }
    phase(h) == Some(want)
}

fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

fn cmd() -> Modifiers {
    Modifiers::NONE.with_accelerator(true)
}

fn cmd_shift() -> Modifiers {
    Modifiers::NONE.with_accelerator(true).with_shift(true)
}

/// Build a harness over `model` AND return the handle (the scaffold
/// shipgate's inline pattern, factored).
fn build<M: TextModel + 'static>(
    model: openapp_text::SharedTextModel<M>,
) -> (HeadlessHarness<WidgetApp>, CodeAreaHandle<M>) {
    let area = code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle)
}

/// (line, column) of `caret` in `text` — independent of the widget's
/// internal LineIndex, so an off-by-one there can't hide inside the oracle.
fn line_col(text: &str, caret: usize) -> (usize, usize) {
    let before = &text[..caret];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    (line, caret - line_start)
}

// ── ⇧⌘-arrow extension + typing-replaces ────────────────────────────────

#[test]
fn shift_cmd_right_extends_to_line_end_and_typing_replaces() {
    // REDs if the ⌘-arrow arm drops `extend`/anchor arming (line 2388-2395)
    // or routes ⌘→ off `line_range(..).end`.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(0); // Home on line 0
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = cmd_shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(0..25),
        "⇧⌘→ must select from the caret to the end of line 0 (\"line 0 of the demo buffer\")"
    );

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().to_string().lines().next().unwrap(),
        "Z",
        "typing over the ⇧⌘→ selection must replace the whole line's content"
    );
}

#[test]
fn shift_cmd_down_then_up_extends_across_document_bounds_retaining_anchor() {
    // REDs if ⌘↓ stops routing to `doc.text.len()` / ⌘↑ to 0 (line 2405-2406),
    // or if the shared anchor-arming stops retaining an existing anchor.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    // Home on line 1 → byte 26 ("line 0 of the demo buffer\n" = 26 bytes).
    handle.set_caret(26);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let __w606_input_1 = cmd_shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let full = handle.text().with(str::to_owned).len();
    assert_eq!(
        handle.selection(),
        Some(26..full),
        "⇧⌘↓ must extend the selection from line 1's start to the document end"
    );

    // A follow-up ⇧⌘↑ keeps the SAME anchor (26) and drives the caret to 0.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let __w606_input_1 = cmd_shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(0..26),
        "⇧⌘↑ must retain the anchor at byte 26 and move the caret to the document start"
    );
}

// ── ⌘-arrows / arrows land on char boundaries with multibyte text ───────

#[test]
fn cmd_left_right_on_a_multibyte_line_land_on_char_boundaries() {
    // Line 0 mixes a 1-byte 'x', a 4-byte emoji and a 3-byte em-dash. ⌘←/⌘→
    // route through line_range, whose bounds are always scalar boundaries —
    // REDs if that arm ever hit-tests a raw pixel column instead.
    let line0 = "x\u{1F600}y\u{2014}z"; // x 😀 y — z  (1+4+1+3+1 = 10 bytes)
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(format!(
        "{line0}\nsecond line"
    )));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(5); // just after the emoji (a valid boundary mid-line)
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.caret(), 0, "⌘← must land on line 0's start");
    assert!(handle
        .text()
        .with(str::to_owned)
        .is_char_boundary(handle.caret()));

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        line0.len(),
        "⌘→ must land on line 0's content end (byte 10)"
    );
    assert!(
        handle
            .text()
            .with(str::to_owned)
            .is_char_boundary(handle.caret()),
        "⌘→ must land on a scalar boundary, never mid-emoji/em-dash"
    );

    // ⌘↓ / ⌘↑ jump to document bounds — also boundaries.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        handle.text().with(str::to_owned).len(),
        "⌘↓ → document end"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let __w606_input_1 = cmd();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.caret(), 0, "⌘↑ → document start");
}

#[test]
fn arrow_up_down_on_emoji_lines_land_on_scalar_boundaries() {
    // The caret_to_line_x hit-test path (line 1364) is where a multibyte
    // regression would land the caret mid-scalar. Two identical 4-emoji
    // lines: Up/Down must snap to an EMOJI boundary (0/4/8/12/16 on line 0),
    // never mid-4-byte-scalar, and must actually move to the target line.
    //
    // NOTE (pinned, deliberately NOT asserting exact column): the emoji
    // `caret_rect`↔`hit_test` round-trip is asymmetric in the shaping layer
    // (measured: column 2 on line 1 → column 1 on line 0), so exact column
    // affinity is NOT gated here — that discrepancy lives in openapp-text's
    // paragraph shaping, not the keyboard arm. Plain-monospace column
    // affinity IS gated by `page_up_preserves_the_caret_column_on_ragged_lines`.
    let emojis = "\u{1F600}\u{1F600}\u{1F600}\u{1F600}"; // 4 × 4 bytes = 16
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(format!(
        "{emojis}\n{emojis}"
    ))); // line 1 starts at byte 17
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(17 + 8); // line 1, column 2 (after two emojis)
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let up = handle.caret();
    assert!(
        handle.text().with(str::to_owned).is_char_boundary(up),
        "ArrowUp must not land mid-emoji (byte {up})"
    );
    assert!(
        up % 4 == 0,
        "ArrowUp must land on an emoji boundary on line 0 (byte {up})"
    );
    assert_eq!(
        line_col(&handle.text().with(str::to_owned), up).0,
        0,
        "ArrowUp must move to line 0 (up={up})"
    );
    assert!(up > 0, "ArrowUp must not collapse the caret to column 0");

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let down = handle.caret();
    assert!(
        handle.text().with(str::to_owned).is_char_boundary(down),
        "ArrowDown must not land mid-emoji (down={down})"
    );
    assert_eq!(
        line_col(&handle.text().with(str::to_owned), down).0,
        1,
        "ArrowDown must return to line 1 (down={down})"
    );
    assert!(
        (down - 17) % 4 == 0,
        "ArrowDown must land on an emoji boundary on line 1 (down={down})"
    );
}

// ── PageUp / PageDown: clamping + column affinity ───────────────────────

#[test]
fn page_up_at_the_top_clamps_to_the_first_line() {
    // REDs if PageUp drops the `saturating_sub` (line 2616) and underflows /
    // panics, or scrolls past line 0.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(60)));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(0);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Move to line 2, then PageUp twice — must pin to line 0, never below.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageUp;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (l1, _) = line_col(&handle.text().with(str::to_owned), handle.caret());
    assert_eq!(
        l1, 0,
        "PageUp from line 2 (< one page) must clamp to line 0"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageUp;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // already at top
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (l2, _) = line_col(&handle.text().with(str::to_owned), handle.caret());
    assert_eq!(l2, 0, "PageUp at the top is a no-op, not an underflow");
}

#[test]
fn page_down_at_the_bottom_clamps_to_the_last_line() {
    // REDs if caret_to_line_x drops its `line.min(line_count-1)` clamp
    // (line 1368) — PageDown past the end would panic on line_range.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(10)));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(0);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Land on line 5, then PageDown (a >10-line stride) → clamp to line 9.
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowDown;
                let __w606_input_1 = Modifiers::default();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                boundary_input::boundary_event(k, modifiers)
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (line, _) = line_col(&handle.text().with(str::to_owned), handle.caret());
    assert_eq!(
        line, 9,
        "PageDown past the buffer end must clamp to the last line"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageDown;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    }; // already bottom
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (line, _) = line_col(&handle.text().with(str::to_owned), handle.caret());
    assert_eq!(
        line, 9,
        "PageDown at the bottom stays on the last line, no panic"
    );
}

#[test]
fn page_up_preserves_the_caret_column_on_ragged_lines() {
    // caret_x → caret_to_line_x carries the caret's pixel-x, so on a
    // monospace buffer of RAGGED (but all ≥ column-20) lines the column is
    // preserved across the page jump. REDs if PageUp stops sourcing the x
    // from `caret_x()` (line 2615) and instead resets to column 0.
    let text: String = (0..60)
        .map(|i| "x".repeat(24 + i % 7)) // widths 24..30 — ragged, all ≥ 20
        .collect::<Vec<_>>()
        .join("\n");
    // line 50 starts at sum of (len+1) for lines 0..50.
    let start50: usize = (0..50).map(|i| 24 + i % 7 + 1).sum();
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(start50 + 20); // line 50, column 20
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (l0, c0) = line_col(&handle.text().with(str::to_owned), handle.caret());
    assert_eq!(
        (l0, c0),
        (50, 20),
        "precondition: caret at line 50, column 20"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageUp;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (line, col) = line_col(&handle.text().with(str::to_owned), handle.caret());
    assert!(
        line < 50,
        "PageUp must move the caret up a page (landed line {line})"
    );
    assert_eq!(
        col, 20,
        "the caret COLUMN must survive the page jump (x-affinity); landed at column {col}"
    );
}

// ── Block indent / ⇧Tab outdent ─────────────────────────────────────────

#[test]
fn block_indent_with_selection_ending_at_byte0_of_a_line_indents_that_line() {
    // PINNED behavior: `selected_line_block` uses `line_of_byte(sel.end)`,
    // and a byte sitting exactly on line N's start addresses line N — so a
    // selection that ENDS at column 0 of line 2 still indents line 2 (unlike
    // some editors, which exclude a trailing line touched only at column 0).
    // REDs if selected_line_block changes its end-line resolution.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("aa\nbb\ncc"));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.select(0..6); // 6 = start of line 2 ("cc")
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let lines: Vec<String> = model
        .borrow()
        .to_string()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        lines,
        vec!["    aa", "    bb", "    cc"],
        "a selection ending at byte 0 of line 2 STILL indents line 2 (pinned; TAB = 4 spaces)"
    );
}

#[test]
fn outdent_removes_one_hard_tab_then_leaves_following_spaces() {
    // PINNED: outdent strips EITHER one leading '\t' OR up to 4 leading
    // spaces — never both. "\t  foo" loses the tab (keeps the 2 spaces);
    // "  \tbar" loses the 2 spaces (stops at the tab). REDs if outdent_lines
    // (line 831-835) stops branching on the leading-tab case.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\t  foo\n  \tbar"));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.select(0..model.borrow().len().0);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        "  foo\n\tbar",
        "mixed-indent outdent: strip one leading tab OR up to 4 leading spaces, not both"
    );
}

#[test]
fn outdent_partial_removal_leaves_unindented_lines_untouched() {
    // removed_any semantics: outdent over a block where only SOME lines have
    // indentation removes from those and leaves the bare line alone, and
    // (because something was removed) the op is consumed. REDs if
    // outdent_lines stops per-line-guarding on `strip > 0` (line 838).
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("    a\nb\n    c"));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.select(0..model.borrow().len().0);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        "a\nb\nc",
        "outdent removes indent from the indented lines and no-ops the bare middle line"
    );
}

#[test]
fn outdent_on_a_fully_unindented_block_is_a_quiet_noop() {
    // Negative control for removed_any=false: nothing is indented, so ⇧Tab
    // removes nothing (returns Ignored so reverse focus-traversal survives)
    // and the buffer is byte-for-byte unchanged. REDs if outdent ever edits
    // an unindented line (e.g. deleting a leading real character).
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("a\nb\nc"));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.select(0..model.borrow().len().0);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        "a\nb\nc",
        "⇧Tab on an unindented block must change nothing"
    );
}

// ── Enter auto-indent ───────────────────────────────────────────────────

#[test]
fn enter_auto_indent_carries_a_tab_character_indent() {
    // The auto-indent copies the current line's LEADING WHITESPACE verbatim,
    // including a literal '\t' (line 2525-2528 takes both ' ' and '\t').
    // REDs if the take_while ever narrows to spaces only.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\tfoo"));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(4); // end of "\tfoo"
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        "\tfoo\n\t",
        "Enter must open a new line carrying the previous line's tab indent"
    );
    assert_eq!(
        handle.caret(),
        6,
        "caret must sit after the carried '\\t' on the new line"
    );
}

#[test]
fn enter_mid_indent_carries_only_the_prefix_before_the_caret() {
    // Caret INSIDE the leading whitespace carries only what precedes it —
    // the every-editor default (line 2524: prefix = line_start..caret).
    // "    foo" with the caret between spaces 2 and 3 carries 2 spaces.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("    foo"));
    let (mut h, handle) = build(model.clone());
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(2); // between the 2nd and 3rd leading space
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        *model.borrow(),
        "  \n    foo",
        "a caret mid-indent carries only the 2 spaces before it (the remaining 2 stay on line 1)"
    );
}

#[test]
fn undo_after_auto_indent_restores_the_buffer_and_caret_exactly() {
    // Auto-indent is ONE edit; over an EditHistory model ⌘Z reverts it
    // completely, restoring both text and the pre-edit caret. REDs if the
    // Enter arm splits the auto-indent into two edits or drops caret
    // recording (a caret-unaware replace would restore byte 0).
    let model = openapp_text::SharedTextModel::new(EditHistory::new(
        openapp_text::GapBuffer::from("    x"),
    ));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(5); // end of "    x"
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "    x\n    ",
        "precondition: auto-indent inserted \\n + 4 spaces"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "    x",
        "⌘Z must restore the pre-Enter buffer exactly"
    );
    assert_eq!(
        handle.caret(),
        5,
        "⌘Z must restore the pre-edit caret, not byte 0"
    );
}

// ── Home / End on leading whitespace ────────────────────────────────────

#[test]
fn home_goes_to_column_zero_not_the_first_glyph_and_end_to_content_end() {
    // PINNED: Home is "dumb" — it goes to the line's byte-0 (BEFORE the
    // leading whitespace), not smart-home to the first non-space glyph
    // (line 2597 = line_range().start). End goes to the content end, before
    // the terminator (line 2607). REDs if Home ever gains a smart-home skip.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("    foo\nbar"));
    let (mut h, handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    handle.set_caret(5); // inside "foo" on line 0
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        0,
        "Home must land on column 0 (before the 4 leading spaces), not the first glyph"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        7,
        "End must land at the content end (byte 7, before the newline)"
    );
    // And a shifted Home from the content end selects the whole line incl.
    // the leading whitespace (column-0 anchor).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(0..7),
        "⇧Home selects back to column 0"
    );
}

// ── caret visibility smoke: End on a long line keeps the caret painted ───

#[test]
fn end_on_a_long_line_keeps_the_caret_bar_visible_via_hscroll() {
    // A completeness smoke that End + the caret-follow h-scroll cooperate:
    // the caret bar must remain painted somewhere in the viewport after End
    // on an over-wide line. REDs if End stops calling scroll_caret_into_view.
    let long = format!("{}END", "word ".repeat(60));
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(long));
    let (mut h, _handle) = build(model);
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        h.click_at(Point::new(60.0, line_y(0)));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (60, 20)),
        "precondition: caret bar visible at the line start"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            boundary_input::boundary_event(k, modifiers)
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (899, 20)),
        "End on a long line must h-scroll so the caret bar stays visible"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `accelerator: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
