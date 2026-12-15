//! VISUAL (framedump) witness — Card **CA-codearea-scroll-rtl-a11y**, defect
//! #3 (P2). The bug is ON SCREEN: the `ImeComposition` arm stored the preedit
//! and damaged the caret band but NEVER scrolled the caret into view — so a
//! preedit WIDER than the viewport, with the IME cursor at its end, painted its
//! composition caret bar OFF the right edge (clipped away), invisible to the
//! user mid-composition.
//!
//! ## What this pins (band-aid-immune)
//!
//! Real render through `HeadlessHarness`. Park the caret at the start of line 0,
//! then compose a 200-char preedit with the IME cursor at the END. The
//! composition caret bar (a distinctly BLUE, opaque pixel) must appear INSIDE
//! the text viewport — and toward its RIGHT (proving the view followed the
//! composition point ~200 glyphs in, not that a bar merely lingered at column
//! 0). The probe reads raw framebuffer pixels, never a source string / scroll
//! signal.
//!
//! Pre-fix: no `scroll_caret_into_view()` on composition → `scroll_x` stays 0 →
//! the bar sits ~1560px line-local → screen x ~1590 > 900 → clipped → no blue
//! pixel anywhere in the viewport → RED. Post-fix: composition scrolls the
//! preedit-aware (`visual_caret_x`) composition caret into view → the blue bar
//! lands near the right margin → GREEN. The PNG is dumped for review.
//!
//! ## DO NOT
//! Do NOT `#[ignore]`, delete, or weaken. Do NOT force a full clear.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn harness_over(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) -> HeadlessHarness<WidgetApp> {
    let area = code_area_shared(model);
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
    h
}

/// Physical y of the vertical mid-row of text line `n` (line-0-centered).
fn row(n: usize) -> u32 {
    ((n as f32 + 0.5) * LH) as u32
}

/// Leftmost viewport x of the caret bar on the row at physical `y`, if the
/// bar is painted. Card `w3-04`: the caret is the TEXT INK (as in every
/// editor), so its colour no longer tells it from the black preedit glyphs and
/// underline — the bar is what the BLINK changes on that row: the row is read
/// in the shown and the hidden phase (the runtime's own blink, stepped on the
/// synthetic clock), then the caret is shown again.
fn caret_bar_x(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> Option<u32> {
    let width = WIN.width as u32;
    if !caret_phase(h, true) {
        return None;
    }
    let shown: Vec<[u8; 4]> = (0..width).map(|x| h.pixel_at(x, y)).collect();
    if !caret_phase(h, false) {
        return None;
    }
    let hidden: Vec<[u8; 4]> = (0..width).map(|x| h.pixel_at(x, y)).collect();
    caret_phase(h, true);
    (0..width).find(|&x| shown[x as usize] != hidden[x as usize])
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

// w5-198: the local `caret_to_line0_start` (click on line 0, Home) is gone — callers use the harness's `click_at` + `press_key`.

#[test]
fn wide_composition_scrolls_its_caret_into_view() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(8)));
    let mut h = harness_over(model.clone());
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // A 200-char preedit (~1560px at Menlo 13) far exceeds the ~900px window;
    // the IME cursor sits at its END, so the composition caret is ~1560px
    // line-local — off-screen unless the view follows it.
    let preedit = "a".repeat(200);
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: Some((preedit.len(), preedit.len())),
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

    let path = openapp_widgets_testkit::dump(&mut h, "ime-pixel/ca_composition_scroll")
        .expect("scenario dump")
        .directory
        .join("frame.png");
    eprintln!("dumped {path:?}");

    let bar_x = caret_bar_x(&mut h, row(0));
    let bar_x = bar_x.expect(
        "the composition caret bar must be VISIBLE inside the viewport — a preedit \
         wider than the window with the cursor at its end must scroll the composition \
         point into view (it was clipped off the right edge before the fix)",
    );
    // It must sit toward the RIGHT of the text viewport: the view followed the
    // caret ~200 glyphs in, not left it parked at column 0.
    assert!(
        bar_x > 400,
        "the composition caret followed to the preedit END must land in the right \
         portion of the viewport (got x={bar_x}); a bar near column 0 would mean the \
         view never scrolled"
    );
    assert!(
        bar_x < WIN.width as u32,
        "the caret bar must be within the window, not clipped (x={bar_x})"
    );
    // The model never carries the provisional preedit.
    assert!(
        !model.borrow().to_string().contains(&preedit),
        "composition must not touch the model"
    );
}

#[test]
fn narrow_composition_keeps_caret_visible_control() {
    // Negative control: a short preedit that already fits needs no scroll — the
    // caret stays visible. Guards the fix against over-scrolling a fitting line.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(8)));
    let mut h = harness_over(model);
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "abc".into(),
            cursor: Some((3, 3)),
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

    let bar_x = caret_bar_x(&mut h, row(0)).expect("short-preedit caret bar must be visible");
    assert!(
        bar_x < 200,
        "a short preedit near line start keeps the caret near the left (got x={bar_x})"
    );
}
