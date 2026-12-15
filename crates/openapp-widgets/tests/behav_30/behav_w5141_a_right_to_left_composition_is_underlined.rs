//! **A right-to-left composition is underlined** (card `w5-141`, census group
//! C).
//!
//! CodeArea underlines an IME composition (the preedit run) from the caret at
//! its first byte to the caret at its end, and drew it only `if x1 > x0`. In a
//! right-to-left run the end stands LEFT of the start, so an Arabic composition
//! got no underline at all. The underline spans the two carets min to max.
//!
//! The observable: the pixels of the underline band (the line's last two
//! pixels, `y + line_height - 2` .. `- 0.5`) differ between a frame with the
//! text COMPOSING and a frame with the same text COMMITTED — by the
//! underline's length. A Latin composition is the control.
//!
//! RED before the card: the Arabic composition's band equals the committed
//! frame's.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::headless::{Frame, HeadlessHarness};
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

const WIN: Size = Size {
    width: 600.0,
    height: 200.0,
};
/// The code grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

fn harness() -> HeadlessHarness<WidgetApp> {
    let area = code_area_shared(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::new(),
    ));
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
    h.click_at(Point::new(60.0, LH / 2.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn composing(text: &str) -> Frame {
    let mut h = harness();
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: text.to_owned(),
            cursor: Some((text.len(), text.len())),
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
    h.snapshot()
}

fn committed(text: &str) -> Frame {
    let mut h = harness();
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: text.to_owned(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.snapshot()
}

/// The x columns (logical, 0.5-px steps) where the underline band of line 0
/// differs between the two frames.
fn underline_columns(a: &Frame, b: &Frame) -> usize {
    let rows = [LH - 1.75, LH - 1.0];
    let mut n = 0;
    let mut x = 0.0f32;
    while x < WIN.width {
        if rows
            .iter()
            .any(|&y| a.pixel_logical(x, y) != b.pixel_logical(x, y))
        {
            n += 1;
        }
        x += 0.5;
    }
    n
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a CodeArea composition in Arabic is underlined along its run (the underline band differs from the committed text's by at least 10 px), as a Latin composition is (control)
#[test]
fn a_right_to_left_composition_is_underlined_like_a_left_to_right_one() {
    let mut failures = Vec::new();
    for (name, text) in [
        ("Latin (control)", "save"),
        ("Arabic", "\u{062D}\u{0641}\u{0638}"),
    ] {
        let cols = underline_columns(&composing(text), &committed(text));
        // 20 half-pixel columns = 10 px of underline.
        if cols < 20 {
            failures.push(format!(
                "{name} {text:?}: the composition's underline band differs from the committed text's in {} px — no underline",
                cols as f32 / 2.0
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-141 C preedit underline]\n{}",
        failures.join("\n")
    );
}
