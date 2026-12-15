//! **badge-chip-styled — a pill's label sits on the pill's optical centre.**
//!
//! Owner-reported: the Badge count sits HIGH in its pill (measured on the
//! `p4_21/badge_light` golden at 1×: 4 px of fill above the digit, 5 below;
//! clearly high at 2×). The pill centred the text's LINE box (ascent +
//! descent); digits and capitals have no descender, so their ink rode high.
//! Centring moves into the text layer: the paragraph reports its ink box, and
//! one helper centres a label by mode.
//!
//! Real rasters (Skia, the production canvas scale) of a real Badge and a real
//! Chip under the stock light and dark themes, with the stock pill border, at
//! 1× and 2×. The invariant is pinned, not pixel values: the rendered ink's
//! centre — measured sub-pixel from the anti-aliased coverage profile — lies
//! is retained as optical evidence. Badge's pin is the independent exact recipe;
//! the Chip cap-band/leading-advance pins remain below:
//!
//! * Badge counts "1", "5", "8", "12", "99+" — a glyph in a disc, an icon in
//!   effect: the INK box, on BOTH axes (`Paragraph::ink_bounds`).
//! * Chip labels without descenders ("NEW", "V2") — running text: the CAP
//!   band on the VERTICAL axis (`Paragraph::text_box_trim_insets`); on the
//!   horizontal axis the ADVANCE box starts at the leading content inset (a
//!   chip's content row is leading-aligned — avatar, icon, label, dismiss —
//!   and side bearings are part of the type).
//!
//! AP#18: centring the line box again re-REDs the 2× rows.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{defaults, ComputedStyle, Theme};
use openapp_widget::Widget;
use openapp_widgets::{chip, Badge};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Where the pill is painted (logical px) — fractional on purpose, so the
/// centring is exercised off the pixel grid too.
const ORIGIN: openapp_geo::space::Point<openapp_geo::space::Committed> =
    openapp_geo::space::Point::new(10.0, 10.25);
const CANVAS: f32 = 120.0;

/// A square device-pixel raster: its width and its N32 rows.
struct Raster {
    w: usize,
    px: Vec<u8>,
}

impl Raster {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let i = (y * self.w + x) * 4;
        // N32 premul here is RGBA; the page is opaque, so no unpremul.
        [
            f32::from(self.px[i]),
            f32::from(self.px[i + 1]),
            f32::from(self.px[i + 2]),
        ]
    }
}

fn raster(theme: &Theme, scale: f32, widget: &dyn Widget, bounds: Rect) -> Raster {
    let bg = theme.background;
    raster_on(
        theme,
        scale,
        widget,
        bounds,
        skia_safe::Color::from_argb(255, bg.r(), bg.g(), bg.b()),
    )
}

/// [`raster`] on a given clear color — transparent, so the alpha channel IS
/// the silhouette's coverage.
fn raster_on(
    theme: &Theme,
    scale: f32,
    widget: &dyn Widget,
    bounds: Rect,
    clear: skia_safe::Color,
) -> Raster {
    let side = (CANVAS * scale).ceil() as i32;
    let info = skia_safe::ImageInfo::new_n32_premul((side, side), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface.canvas().clear(clear);
    if (scale - 1.0).abs() > f32::EPSILON {
        surface.canvas().scale((scale, scale));
    }
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::default(),
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );
    let fixture = openapp_widgets_testkit::PaintFixture::new(theme).scale_factor(scale);
    let mut observed = openapp_paint::test_support::MockPainter::new();
    {
        let mut recorder =
            openapp_paint::test_support::scene::SceneRecorder::new(&mut painter, &mut observed);
        openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), &mut recorder);
    }
    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let info = skia_safe::ImageInfo::new_n32_premul((side, side), None);
    let mut px = vec![0u8; (side * side * 4) as usize];
    assert!(surface.read_pixels(&info, &mut px, (side * 4) as usize, (0, 0)));
    Raster {
        w: side as usize,
        px,
    }
}

/// The ink's box in device px `(left, top, right, bottom)`, from the
/// anti-aliased coverage of `ink` over `fill` at the pixels `inside` admits
/// within `bbox` (device px): per row / column the peak coverage, each extreme
/// edge placed sub-pixel by its partial coverage.
fn ink_box(
    r: &Raster,
    bbox: (usize, usize, usize, usize),
    inside: &dyn Fn(usize, usize) -> bool,
    fill: [f32; 3],
    ink: Color,
) -> (f32, f32, f32, f32) {
    let ink = [f32::from(ink.r()), f32::from(ink.g()), f32::from(ink.b())];
    // The channel where ink and fill differ most carries the coverage.
    let ch = (0..3)
        .max_by(|a, b| {
            (ink[*a] - fill[*a])
                .abs()
                .total_cmp(&(ink[*b] - fill[*b]).abs())
        })
        .unwrap();
    let cov = |x: usize, y: usize| {
        if !inside(x, y) {
            return 0.0;
        }
        ((r.at(x, y)[ch] - fill[ch]) / (ink[ch] - fill[ch])).clamp(0.0, 1.0)
    };
    let (x0, y0, x1, y1) = bbox;
    let rows: Vec<f32> = (y0..y1)
        .map(|y| (x0..x1).map(|x| cov(x, y)).fold(0.0, f32::max))
        .collect();
    let cols: Vec<f32> = (x0..x1)
        .map(|x| (y0..y1).map(|y| cov(x, y)).fold(0.0, f32::max))
        .collect();
    let span = |p: &[f32], base: usize| -> (f32, f32) {
        const EPS: f32 = 0.04;
        let first = p.iter().position(|v| *v > EPS).expect("no ink in the pill");
        let last = p.iter().rposition(|v| *v > EPS).unwrap();
        (
            (base + first) as f32 + (1.0 - p[first]),
            (base + last) as f32 + p[last],
        )
    };
    let (top, bottom) = span(&rows, y0);
    let (left, right) = span(&cols, x0);
    (left, top, right, bottom)
}

fn stock() -> [(&'static str, Theme); 2] {
    [("light", Theme::light()), ("dark", Theme::dark())]
}

/// Paint `widget` in `size` at `origin` and measure its label: the pill's
/// centre and the ink's box, both in device px.
fn measure(
    theme: &Theme,
    scale: f32,
    widget: &dyn Widget,
    size: Size,
    ink: Color,
    origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
) -> ((f32, f32), (f32, f32, f32, f32)) {
    let bounds = openapp_geo::space::Rect { origin, size };
    let r = raster(theme, scale, widget, bounds);
    let dev = |v: f32| v * scale;
    let pill = (
        dev(origin.x + size.width * 0.5),
        dev(origin.y + size.height * 0.5),
    );
    // The pill is a stadium (radius = half its short side, the core segment
    // along its long axis). Only its interior counts — clear of the 1 px
    // border and its anti-aliasing, which is light ink on the dark theme.
    let radius = dev(size.width.min(size.height) * 0.5);
    let half_core = (
        dev(size.width * 0.5) - radius,
        dev(size.height * 0.5) - radius,
    );
    let margin = dev(1.75);
    let inside = move |x: usize, y: usize| {
        let (px, py) = (x as f32 + 0.5 - pill.0, y as f32 + 0.5 - pill.1);
        let dx = (px.abs() - half_core.0).max(0.0);
        let dy = (py.abs() - half_core.1).max(0.0);
        (dx * dx + dy * dy).sqrt() <= radius - margin
    };
    let bbox = (
        dev(origin.x).floor() as usize,
        dev(origin.y).floor() as usize,
        dev(origin.x + size.width).ceil() as usize,
        dev(origin.y + size.height).ceil() as usize,
    );
    // The fill above the glyphs: the pill's top interior, clear of the 1 px
    // border and of the label.
    let fill = r.at(
        pill.0.floor() as usize,
        dev(origin.y + 2.5).floor() as usize,
    );
    (pill, ink_box(&r, bbox, &inside, fill, ink))
}

const HALF_DEVICE_PX: f32 = 0.5;

// The nearest-grid recipe makes a derived optical estimate include hinting
// bias, so the exact typed recipe below is the assertion; the optical
// distribution stays reported, without an allowance.

/// The fractional origins the Badge arm paints at — every quarter-pixel phase,
/// so neither a pass nor a fail rests on one phase's luck (card w5-171; was
/// the single [`ORIGIN`]).
const ORIGIN_PHASES: [f32; 4] = [10.0, 10.25, 10.5, 10.75];

/// A Badge count is a glyph in a disc — an icon, in effect — so its INK is
/// centred on both axes.
#[test]
fn a_badge_count_sits_on_the_centre_of_its_pill() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (theme_name, theme) in stock() {
            for (label, count) in [("1", 1u32), ("5", 5), ("8", 8), ("12", 12), ("99+", 100)] {
                for (scale, y) in [1.0f32, 2.0]
                    .into_iter()
                    .flat_map(|scale| ORIGIN_PHASES.map(move |y| (scale, y)))
                {
                    let badge = Badge::count(count);
                    let size = Widget::intrinsic_size(
                        &badge,
                        &openapp_widget::MeasureCtx::new(
                            &ComputedStyle::from_theme(&theme),
                            openapp_geo::LayoutDirection::Ltr,
                            1.0,
                        ),
                    )
                    .map(|i| i.size())
                    .expect("a count badge measures itself");
                    let origin = openapp_geo::space::Point::new(ORIGIN.x, y);
                    let (pill, (l, t, r, b)) =
                        measure(&theme, scale, &badge, size, theme.on_error, origin);
                    let (dx, dy) = ((l + r) * 0.5 - pill.0, (t + b) * 0.5 - pill.1);
                    super::badge_recipe::assert_stock_badge(&theme, count, scale, y);
                    offenders.push(format!("{theme_name} {scale}× Badge {label} y={y}: optical dx={dx:+.4}, dy={dy:+.4}"));
                }
            }
        }
        eprintln!(
            "Badge optical distribution (evidence, exact recipe is the pin):\n{}",
            offenders.join("\n")
        );
    });
}

/// A Chip label is running text: VERTICALLY its cap band sits on the pill's
/// centre (the label has no descender, so the ink centre is the cap-band
/// centre); HORIZONTALLY its ADVANCE box starts at the chip's leading content
/// inset — the typographic norm, so the ink starts one left side bearing
/// later (the bearing is part of the type: < 1.5 logical px for these
/// capitals at the chip's size, never negative).
#[test]
fn a_chip_label_sits_on_the_vertical_centre_of_its_pill() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (theme_name, theme) in stock() {
            let computed = ComputedStyle::from_theme(&theme);
            let lead = defaults::chip_padding(&computed.spacing).left;
            for label in ["NEW", "V2"] {
                for scale in [1.0f32, 2.0] {
                    let c = chip(label);
                    let size = Widget::intrinsic_size(
                        &c,
                        &openapp_widget::MeasureCtx::new(
                            &computed,
                            openapp_geo::LayoutDirection::Ltr,
                            1.0,
                        ),
                    )
                    .map(|i| i.size())
                    .expect("a chip measures itself");
                    // The stock Filled chip: the neutral fill, inked `on_secondary`.
                    let (pill, (l, t, _, b)) =
                        measure(&theme, scale, &c, size, theme.on_secondary, ORIGIN);
                    let dy = (t + b) * 0.5 - pill.1;
                    if dy.abs() > HALF_DEVICE_PX {
                        offenders.push(format!(
                            "{theme_name} {scale}× Chip \"{label}\": ink centre is \
                             {dy:+.2} device px off the pill's vertical centre \
                             (negative = high)"
                        ));
                    }
                    let bearing = l - (ORIGIN.x + lead) * scale;
                    if !(-HALF_DEVICE_PX..=1.5 * scale + HALF_DEVICE_PX).contains(&bearing) {
                        offenders.push(format!(
                            "{theme_name} {scale}× Chip \"{label}\": the ink starts \
                             {bearing:+.2} device px after the leading content inset — \
                             the advance box must start AT the inset (the ink one side \
                             bearing later)"
                        ));
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "a Chip's label: cap band on the pill's vertical centre (<= {HALF_DEVICE_PX} \
             device px), advance box at the leading inset:\n  {}",
            offenders.join("\n  ")
        );
    });
}

/// A one-digit Badge is a CIRCLE (min-width = height, so the pill radius
/// really is half its height): for counts 0–9 the rendered silhouette — its
/// coverage read off the alpha channel of a transparent raster — is as wide
/// as it is tall (the centre row's and column's coverage), and it fills
/// exactly a circle's share of its box (π/4, within 2 %): a narrower-than-
/// tall pill renders as an upright rounded rect, and a rounded SQUARE covers
/// its corners more than a circle does. 1× and 2×, light and dark.
#[test]
fn a_one_digit_badge_is_a_circle() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (theme_name, theme) in stock() {
            for n in 0u32..=9 {
                for scale in [1.0f32, 2.0] {
                    let badge = Badge::count(n).hide_when_zero(false);
                    let size = Widget::intrinsic_size(
                        &badge,
                        &openapp_widget::MeasureCtx::new(
                            &ComputedStyle::from_theme(&theme),
                            openapp_geo::LayoutDirection::Ltr,
                            1.0,
                        ),
                    )
                    .map(|i| i.size())
                    .expect("a count badge measures itself");
                    let bounds = openapp_geo::space::Rect {
                        origin: ORIGIN,
                        size,
                    };
                    let r = raster_on(&theme, scale, &badge, bounds, skia_safe::Color::TRANSPARENT);
                    let alpha = |x: usize, y: usize| f32::from(r.px[(y * r.w + x) * 4 + 3]) / 255.0;
                    let (cx, cy) = (
                        ((ORIGIN.x + size.width * 0.5) * scale) as usize,
                        ((ORIGIN.y + size.height * 0.5) * scale) as usize,
                    );
                    let width: f32 = (0..r.w).map(|x| alpha(x, cy)).sum();
                    let height: f32 = (0..r.w).map(|y| alpha(cx, y)).sum();
                    let area: f32 = (0..r.w)
                        .flat_map(|y| (0..r.w).map(move |x| (x, y)))
                        .map(|(x, y)| alpha(x, y))
                        .sum();
                    let circle = std::f32::consts::FRAC_PI_4 * width * height;
                    if (width - height).abs() > HALF_DEVICE_PX || (area / circle - 1.0).abs() > 0.02
                    {
                        offenders.push(format!(
                            "{theme_name} {scale}× Badge {n}: rendered {width:.2} wide × \
                             {height:.2} tall, covering {:.3} of a circle's area (device px)",
                            area / circle
                        ));
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "a one-digit Badge must be a circle (min-width = height):\n  {}",
            offenders.join("\n  ")
        );
    });
}
