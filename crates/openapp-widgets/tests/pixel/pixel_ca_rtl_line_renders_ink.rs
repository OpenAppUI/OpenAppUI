//! VISUAL (framedump) witness — Card **CA-codearea-scroll-rtl-a11y**, defect
//! #4 (P2, RTL). The bug is ON SCREEN: a `code_area` line whose FIRST STRONG
//! character is RTL renders BLANK (0 ink).
//!
//! ## Root cause
//!
//! Code lines shape at `f32::INFINITY` width (unwrapped) with the inherited
//! `TextAlign::Start`. Under the default `TextDirection::Auto` a first-strong-RTL
//! line resolves the PARAGRAPH base to RTL, and `Start` then right-aligns the
//! glyphs to the paragraph's right edge — which at infinite width is x ≈ +∞, so
//! the run paints entirely off the right of the viewport (0 ink). Pinning the
//! base direction to LTR in `text_style()` left-anchors the line at the text
//! origin; the embedded RTL runs still reorder right-to-left within themselves,
//! so the text reads correctly AND actually paints.
//!
//! ## What this pins (band-aid-immune)
//!
//! Real render through `HeadlessHarness`; the text band (right of the gutter,
//! over line 0) must carry INK — a threshold count of non-background pixels, not
//! a source-string check. Two arms — a pure-RTL line and a comment whose leading
//! `//` is neutral so the first STRONG char is still the Arabic run. Pre-fix
//! (Auto → RTL base at ∞ width): 0 ink → RED. Post-fix (LTR base): hundreds of
//! ink pixels → GREEN. The PNG is dumped for visual review.
//!
//! ## DO NOT
//! Do NOT `#[ignore]`, delete, or weaken. Do NOT force a full clear.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The code_area editor background (light theme) — pure white.
const EDITOR_BG: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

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

/// Physical y-band of text line `n` (± a little slack around the 19.5px row).
fn line_band(n: usize) -> (u32, u32) {
    let top = (n as f32 * LH) as u32;
    let bot = ((n as f32 + 1.0) * LH).ceil() as u32;
    (top, bot)
}

/// Ink in the text band (RIGHT of the gutter — a 1-line buffer's gutter is
/// under ~30px, so `x ∈ [40, 880)` clears the line-number glyphs while still
/// catching a short, left-anchored line) on line 0: count non-background
/// pixels. Dumps the frame for review.
fn text_band_ink(label: &str, model: &str) -> u32 {
    let mut h = harness_over(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(model.to_string()),
    ));

    let path = openapp_widgets_testkit::dump(&mut h, &format!("ime-pixel/ca_rtl_{label}"))
        .expect("scenario dump")
        .directory
        .join("frame.png");
    eprintln!("[{label}] dumped {path:?}");

    let (y0, y1) = line_band(0);
    h.count_non_background_pixels(40, y0, 880, y1, EDITOR_BG, 24)
}

/// Minimum ink for a rendered line of text — a genuine paint of a several-glyph
/// line marks hundreds of pixels; a blank (off-screen) line marks ~0.
const INK_MIN: u32 = 60;

#[test]
fn pure_rtl_line_renders_ink() {
    // "Welcome" in Arabic — first strong char is RTL, so Auto resolves the
    // paragraph base to RTL (the blank-line trigger).
    let ink = text_band_ink("pure_rtl", "مرحبا بكم");
    assert!(
        ink >= INK_MIN,
        "a pure-RTL code line must PAINT ink in the text band (got {ink}, need >= {INK_MIN}); \
         a first-strong-RTL line shaped at ∞ width under Auto right-aligns to +∞ and renders blank"
    );
}

#[test]
fn comment_leading_rtl_renders_ink() {
    // Leading `//` is neutral (BiDi class ON), so the FIRST STRONG char is
    // still the Arabic run → the same RTL-base blank-line trigger.
    let ink = text_band_ink("comment_rtl", "// مرحبا");
    assert!(
        ink >= INK_MIN,
        "a comment line whose first strong char is RTL must PAINT ink (got {ink}, need >= {INK_MIN})"
    );
}

#[test]
fn ltr_line_still_renders_ink_control() {
    // Negative control: an ordinary LTR line was never broken and must stay
    // inked — guards against the fix accidentally blanking normal lines.
    let ink = text_band_ink("ltr_control", "let x = 42;");
    assert!(
        ink >= INK_MIN,
        "an ordinary LTR line must still paint ink (got {ink}, need >= {INK_MIN})"
    );
}
