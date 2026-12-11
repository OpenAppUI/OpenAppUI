//! Ship-gate for the **RichDocArea theming slot** (slice 13):
//! `RichDocAreaTheme` resolved from the cascade at paint.
//!
//! - A DARK-forced harness paints `openapp_style::defaults::rich_doc_area(&Theme::dark())` values for
//!   the surface, the rule line, and the selected-block outline —
//!   reverting `paint`'s `ctx.app_theme().rich_doc_area` resolution to
//!   the old hardcoded light constants REDs every leg.
//! - A bare (light) harness paints the light values, and NONE of the
//!   dark ones — proving the dark pixels came from the resolved
//!   cascade, not new constants.

#![forbid(unsafe_code)]
use openapp_widget::Styled as _;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_style::platform_bridge::{force_system_theme_for_test, ForceSystemThemeGuard};
use openapp_style::Theme;
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;

/// `[para "aaa"] [rule] [para "bbb"]` — the rule row gives the theme
/// probes a structural target.
fn model_with_rule() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("aaa", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("bbb", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

fn light_harness(model: openapp_text::SharedRichDocModel) -> HeadlessHarness<WidgetApp> {
    let area = rich_doc_area_shared(model).font_size(16.0);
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

/// Mount with the system theme FORCED dark (the p7-2 idiom): the theme
/// must resolve at `window_created`, BEFORE the harness's first frame.
fn dark_harness(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, ForceSystemThemeGuard) {
    let guard = force_system_theme_for_test(Theme::dark());
    let area = rich_doc_area_shared(model).font_size(16.0);
    let mut app = WidgetApp::new_once(move || WidgetApp::root(area));
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("rich-doc-dark");
    app.window_created(WindowId::MAIN, &cfg, &handle);
    let mut h = {
        let __w606_mount_app = app;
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
    (h, guard)
}

fn rgba(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

/// `top` composited over the opaque `under` — what a translucent ink (the
/// `defaults::rule` hairline, card w3-04) lands as on screen.
fn over(top: Color, under: Color) -> [u8; 4] {
    let a = top.a() as f32 / 255.0;
    let mix = |t: u8, u: u8| (t as f32 * a + u as f32 * (1.0 - a)).round() as u8;
    [
        mix(top.r(), under.r()),
        mix(top.g(), under.g()),
        mix(top.b(), under.b()),
        0xFF,
    ]
}

fn region_has_pixel_like(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
    target: [u8; 4],
    tol: u8,
) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            let p = h.pixel_at(x, y);
            if p.iter()
                .zip(target.iter())
                .all(|(a, b)| a.abs_diff(*b) <= tol)
            {
                return true;
            }
        }
    }
    false
}

#[test]
fn dark_theme_paints_dark_surface_rule_and_outline() {
    let d = openapp_style::defaults::rich_doc_area(&Theme::dark());
    let (mut h, _g) = dark_harness(model_with_rule());

    // Surface: the dark document background, right of the short text.
    assert!(
        region_has_pixel_like(&mut h, (400, 40), (680, 300), rgba(d.background), 2),
        "dark surface must paint openapp_style::defaults::rich_doc_area(&Theme::dark()).background"
    );
    // Rule line: the dark rule color somewhere in the first 120px band.
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 + 10, PAD as u32),
            (PAD as u32 + 200, 120),
            over(d.rule, d.background),
            4
        ),
        "the rule must paint openapp_style::defaults::rich_doc_area(&Theme::dark()).rule \
         (a translucent `defaults::rule`, composited over the document surface)"
    );

    // Select the rule: the outline must be the DARK accent.
    let rule_y = PAD + 24.0 + 8.0 + 6.0;
    h.click_at(Point::new(PAD + 40.0, rule_y));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 - 6, 20),
            (PAD as u32 + 320, 130),
            rgba(d.block_outline),
            6
        ),
        "the selection outline must paint openapp_style::defaults::rich_doc_area(&Theme::dark()).block_outline"
    );
}

#[test]
fn light_harness_paints_light_values_not_dark() {
    let l = openapp_style::defaults::rich_doc_area(&Theme::light());
    let d = openapp_style::defaults::rich_doc_area(&Theme::dark());
    let mut h = light_harness(model_with_rule());
    assert!(
        region_has_pixel_like(&mut h, (400, 40), (680, 300), rgba(l.background), 2),
        "control: the light surface paints the light background"
    );
    assert!(
        !region_has_pixel_like(&mut h, (400, 40), (680, 300), rgba(d.background), 2),
        "control: no dark surface pixels in a light harness (probed on the text-free \
         surface: the dark `surface` is a neutral grey that black-text antialiasing \
         also produces)"
    );
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 + 10, PAD as u32),
            (PAD as u32 + 200, 120),
            over(l.rule, l.background),
            4
        ),
        "control: the light rule color paints"
    );
}
