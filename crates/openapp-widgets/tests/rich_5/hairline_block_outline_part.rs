//! **hairline-parts — the RichDocArea selected-block outline is the shared
//! `HairlineStyle` part (`RichDocArea::block_outline_style`).**
//!
//! Rendered witnesses through the public widget surface (real harness pixels,
//! a selected horizontal-rule block framed by the outline):
//!
//! 1. `thickness` sets the outline band's width (the stock 2 px → 6 px).
//! 2. `inset` means what it means on every hairline — each of the outline's
//!    four edge runs is trimmed at BOTH ends — so at `inset > 0` the CORNERS
//!    OPEN while the edges keep their full outer extent; `inset == 0` (the
//!    default) is the closed box.
//! 3. An all-unset part is the identity: the outline paints exactly as with no
//!    part call.
//!
//! AP#18: ignoring the part's `thickness` / `inset` in `BlockOutline::paint`
//! REDs arms 1 / 2.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::{HairlineStyle, Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;
/// A part color no built-in RDA ink uses; green-dominant so an anti-aliased
/// edge pixel still classifies as outline ink.
const INK: Color = Color::rgb(0x11, 0xAA, 0x33);
/// The probe rectangle around the rule row (the g88 witness's region).
const REGION: ((u32, u32), (u32, u32)) = ((PAD as u32 - 6, 20), (PAD as u32 + 320, 130));

fn model_with_rule() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("aaa", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("bbb", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// Mount a RichDocArea over the rule document, optionally with a block-outline
/// part, and select the rule block so paint frames it.
fn selected_rule(part: Option<HairlineStyle>) -> HeadlessHarness<WidgetApp> {
    let area = rich_doc_area_shared(model_with_rule()).font_size(16.0);
    let area = match part {
        Some(p) => area.block_outline_style(p),
        None => area,
    };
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
    h.click_at(Point::new(PAD + 40.0, PAD + 24.0 + 8.0 + 6.0));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Outline ink: green-dominant (covers anti-aliased edge pixels too).
fn inked(p: [u8; 4]) -> bool {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    g > r + 40 && g > b + 40
}

/// The inked pixel set's bounding box `(min_x, min_y, max_x, max_y)`.
fn ink_bbox(h: &mut HeadlessHarness<WidgetApp>) -> (u32, u32, u32, u32) {
    let ((x0, y0), (x1, y1)) = REGION;
    let mut bb: Option<(u32, u32, u32, u32)> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            if inked(h.pixel_at(x, y)) {
                bb = Some(match bb {
                    None => (x, y, x, y),
                    Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
                });
            }
        }
    }
    bb.expect("the selected rule must be framed by the outline ink")
}

/// Contiguous inked pixels going DOWN from the top edge at the band's middle.
fn top_band_rows(h: &mut HeadlessHarness<WidgetApp>, bb: (u32, u32, u32, u32)) -> u32 {
    let x = (bb.0 + bb.2) / 2;
    (bb.1..bb.3)
        .take_while(|&y| inked(h.pixel_at(x, y)))
        .count() as u32
}

/// Any ink in the `n × n` square at the box's top-left corner.
fn corner_inked(h: &mut HeadlessHarness<WidgetApp>, bb: (u32, u32, u32, u32), n: u32) -> bool {
    (bb.1..bb.1 + n).any(|y| (bb.0..bb.0 + n).any(|x| inked(h.pixel_at(x, y))))
}

#[test]
fn thickness_sets_the_outline_band_width() {
    let mut thin = selected_rule(Some(HairlineStyle::new().color(INK)));
    let thin_bb = ink_bbox(&mut thin);
    let thin_rows = top_band_rows(&mut thin, thin_bb);
    let mut thick = selected_rule(Some(HairlineStyle::new().color(INK).thickness(6.0)));
    let thick_bb = ink_bbox(&mut thick);
    let thick_rows = top_band_rows(&mut thick, thick_bb);
    assert!(
        (2..=3).contains(&thin_rows),
        "the stock outline band is 2 px (±1 AA row); got {thin_rows}"
    );
    assert!(
        (6..=7).contains(&thick_rows),
        "a `thickness(6.0)` part must paint a 6 px band (±1 AA row); got {thick_rows}"
    );
    assert!(
        thick_bb.0 < thin_bb.0 && thick_bb.1 < thin_bb.1,
        "the thicker outline still sits OUTSIDE the framed box, so it grows \
         outward: thin bbox {thin_bb:?}, thick bbox {thick_bb:?}"
    );
}

#[test]
fn inset_opens_the_corners_and_keeps_the_outer_extent() {
    let mut closed = selected_rule(Some(HairlineStyle::new().color(INK)));
    let closed_bb = ink_bbox(&mut closed);
    assert!(
        corner_inked(&mut closed, closed_bb, 2),
        "inset 0 is a CLOSED box: its corner is inked"
    );
    let mut open = selected_rule(Some(HairlineStyle::new().color(INK).inset(10.0)));
    let open_bb = ink_bbox(&mut open);
    assert_eq!(
        open_bb, closed_bb,
        "an inset trims the runs ALONG their length; the outer extent (the long \
         edges' mid-spans) is unchanged"
    );
    assert!(
        !corner_inked(&mut open, open_bb, 8),
        "an `inset(10.0)` part must OPEN the corners: no ink in the 8×8 corner square"
    );
    assert!(
        top_band_rows(&mut open, open_bb) >= 2,
        "the trimmed top run still paints its middle"
    );
}

#[test]
fn an_all_unset_part_is_the_identity() {
    let mut bare = selected_rule(None);
    let mut unset = selected_rule(Some(HairlineStyle::new()));
    let ((x0, y0), (x1, y1)) = REGION;
    for y in y0..y1 {
        for x in x0..x1 {
            assert_eq!(
                bare.pixel_at(x, y),
                unset.pixel_at(x, y),
                "an all-unset block_outline_style must paint exactly the stock outline \
                 (first difference at ({x},{y}))"
            );
        }
    }
}
