//! **GAPS G88 — the RichDocArea selected-block outline retints.**
//!
//! Two rendered witnesses through the public widget surface:
//!
//! 1. A `with_theme(ThemeSpec::…​with_primary(..))` scope retints the
//!    selected-block outline — because `defaults::rich_doc_area(..).block_outline`
//!    now DERIVES from `primary`, so a `with_theme` scope reaches it (the card's
//!    acceptance). Pinned via the RESOLVED role
//!    (`defaults::rich_doc_area(&themed).block_outline`), never a literal
//!    RGB, and cross-checked that the outline is NOT the un-overridden default.
//!
//! 2. The per-instance block-outline PART (`RichDocArea::block_outline_style`,
//!    a `HairlineStyle` — hairline-parts retired the `DocPaletteStyle` bag and
//!    `document_palette`) WINS over the theme-derived default: a part `color`
//!    paints instead of the `primary`-derived color.
//!
//! AP#18: reverting `defaults::rich_doc_area`'s `block_outline` back to the
//! hardcoded hex REDs witness 1 (the outline no longer follows `primary`);
//! reverting the `theme.block_outline = self.block_outline_style.resolve_color`
//! line in `RichDocArea::prepare_geometry` REDs witness 2 (the part no longer
//! reaches paint).

#![forbid(unsafe_code)]
use openapp_widget::Styled as _;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_style::{Theme, ThemeSpec};
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::{HairlineStyle, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, with_theme};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;

fn model_with_rule() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("aaa", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("bbb", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

fn rgba(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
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

/// The selected-block-outline probe rectangle around the rule row.
const OUTLINE_REGION: ((u32, u32), (u32, u32)) = ((PAD as u32 - 6, 20), (PAD as u32 + 320, 130));

#[test]
fn a_with_theme_primary_override_retints_the_selected_block_outline() {
    // A brand accent no built-in RDA constant uses (pure green), so a stale
    // hardcoded blue cannot satisfy the assertion.
    let brand = Color::rgb(0x11, 0xAA, 0x33);

    // The role round-trip: the resolved outline the widget will paint under the
    // overridden primary.
    let themed = ThemeSpec::light().with_primary(brand).resolve();
    let expected = openapp_style::defaults::rich_doc_area(&themed).block_outline;

    let area = rich_doc_area_shared(model_with_rule()).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || {
            WidgetApp::root(with_theme(ThemeSpec::light().with_primary(brand), area))
        });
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
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

        let rule_y = PAD + 24.0 + 8.0 + 6.0;
        h.click_at(Point::new(PAD + 40.0, rule_y));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    assert!(
        region_has_pixel_like(
            &mut h,
            OUTLINE_REGION.0,
            OUTLINE_REGION.1,
            rgba(expected),
            6
        ),
        "the selection outline must paint the with_theme-overridden `primary` \
         (defaults::rich_doc_area(&themed).block_outline)"
    );

    // Cross-check: the outline is NOT the un-overridden light default — proving
    // the override actually reached paint, not a coincidental match.
    let unoverridden = openapp_style::defaults::rich_doc_area(&Theme::light()).block_outline;
    assert!(
        !region_has_pixel_like(
            &mut h,
            OUTLINE_REGION.0,
            OUTLINE_REGION.1,
            rgba(unoverridden),
            6,
        ),
        "the outline must NOT paint the default `primary`-derived color when a \
         with_theme primary override is in scope"
    );
}

#[test]
fn the_document_palette_part_wins_over_the_derived_default() {
    // The part color (pure green) is far from the light default's
    // `primary`-derived outline, so the two are pixel-separable.
    let part_color = Color::rgb(0x11, 0xAA, 0x33);
    let area = rich_doc_area_shared(model_with_rule())
        .font_size(16.0)
        .block_outline_style(HairlineStyle::new().color(part_color));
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
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

        let rule_y = PAD + 24.0 + 8.0 + 6.0;
        h.click_at(Point::new(PAD + 40.0, rule_y));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    assert!(
        region_has_pixel_like(
            &mut h,
            OUTLINE_REGION.0,
            OUTLINE_REGION.1,
            rgba(part_color),
            6,
        ),
        "the document-palette PART's block_outline must paint (it wins over the \
         theme-derived default)"
    );

    // The derived default (light `primary`) must NOT appear — the part replaced
    // it, it did not stack a second outline.
    let derived = openapp_style::defaults::rich_doc_area(&Theme::light()).block_outline;
    assert!(
        !region_has_pixel_like(&mut h, OUTLINE_REGION.0, OUTLINE_REGION.1, rgba(derived), 6),
        "the theme-derived default outline must NOT paint when a part override is set"
    );
}
