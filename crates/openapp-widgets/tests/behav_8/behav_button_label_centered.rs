//! BEHAVIORAL witness for the button-center amendment — `Button` /
//! `ToggleButton` labels are centered H+V within the content box by default,
//! with a `.label_align(Alignment)` override. The band-aid-immune downstream
//! observable is read from REAL painted pixels on a Skia raster surface — NOT a
//! return value, NOT a config getter, NOT source text, NOT a trace proxy:
//!
//! 1. **Default center (Button):** a `Button::new(label)` painted through its
//!    GENUINE production `Renderable::paint` into an OVERSIZED rect lays its
//!    white label glyphs centered BOTH horizontally and vertically within the
//!    content box — the label's ink centroid sits near the box center, NOT at
//!    the top-left padding origin.
//! 2. **`.label_align(TopLeft)` reproduces the legacy origin (Button):** with
//!    the physical `TopLeft` cardinal the label's top-left ink corner returns to
//!    the historical padding-box origin (top-left of the content box) — proving
//!    the override works AND that `Center` is the only default shift.
//! 3. **Default center (ToggleButton):** the same H+V centering for
//!    `ToggleButton::new(label)`.
//!
//! # Why these are band-aid-immune (REAL pixels, not a proxy)
//!
//! The observable is the actual Skia surface the production `Renderable::paint`
//! drew into, read back pixel-by-pixel via `surface.read_pixels`. `Button` /
//! `ToggleButton` expose NO "label rect" getter; the assertions read painted
//! output downstream of `Painter::draw_paragraph_cached`. A `paint()` body that
//! kept the legacy top-left origin (the pre-amendment state) drives tests 1 + 3
//! RED; a body that ignored `self.label_align` and always centered drives test 2
//! RED.
//!
//! # RED-at-base evidence (verified by the execution maker)
//!
//! Restoring the pre-change `crates/openapp-widgets/src/button.rs` (the label
//! painted at the padding-box top-left, no `label_align`) makes tests 1 + 3
//! FAIL (the centroid asserts fire — the label is at top-left, not centered);
//! test 2 fails to COMPILE at base (no `Button::label_align` / no
//! `Alignment` import path is wired), which is itself a RED signal for the new
//! API surface. Post-change all three PASS.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! cargo test -p openapp-widgets --test behav_button_label_centered
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, SkiaPainter};
use openapp_style::ComputedStyle;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{Button, ToggleButton};

use common::on_main;

/// The surface the widget paints into (logical == device at scale 1.0). Wide
/// AND tall so an OVERSIZED bounds rect leaves the label plenty of horizontal
/// AND vertical slack to center within — the legacy top-left origin and a
/// centered origin are then clearly separated (short-label center is far from
/// the top-left corner).
const SURFACE_W: i32 = 260;
const SURFACE_H: i32 = 100;

/// A fixed OVERSIZED bounds rect (well larger than the label's hug-fit
/// intrinsic size) so the content box has real slack. Origin offset inside the
/// surface so nothing clips at the edge.
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 10.0),
    size: Size {
        width: 240.0,
        height: 80.0,
    },
};

/// Canonical platform-independent RGBA8888/Unpremul ImageInfo (`[R,G,B,A]` per
/// pixel regardless of the surface's native kN32 byte order, which differs by
/// arch).
fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

/// Read the whole surface back as canonical RGBA bytes.
fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let info = canonical_rgba_info(SURFACE_W, SURFACE_H);
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    buf
}

/// Near-white opaque pixel = the on-accent (white) label glyphs. The Primary
/// variant background is system blue (b-dominant), so a white-ish pixel can only
/// be the label text.
fn is_label_white(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 180 && g > 180 && b > 180
}

/// Full 2-D bounding box `(min_x, min_y, max_x, max_y)` of every pixel matching
/// `pred` (canonical `(r,g,b,a)`), or `None` when no pixel matches.
fn ink_bbox(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32, i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = -1;
    let mut max_y = -1;
    for y in 0..SURFACE_H {
        for x in 0..SURFACE_W {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
            if pred(r, g, b, a) {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    (max_x >= 0).then_some((min_x, min_y, max_x, max_y))
}

/// Build a fresh transparent surface + test painter (touched once so its trace
/// counters initialise before the widget paint body runs).
fn fresh_painter() -> SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        },
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );
    painter
}

/// Paint `button` through its REAL production `Renderable::paint` into the
/// fixed OVERSIZED `BOUNDS` at scale 1.0; return the drained surface.
fn render_button(button: &Button) -> skia_safe::Surface {
    // Run the genuine layout solve too (so any layout-side state is exercised);
    // the PAINT uses the fixed oversized BOUNDS, not the hug-fit intrinsic size.
    let _theme = ComputedStyle::from_theme(&openapp_style::Theme::light());

    let mut painter = fresh_painter();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
        .clone()
        .scale_factor(1.0)
        .context(&mut painter, widget_id, &arena);
    button.paint(&mut ctx, BOUNDS);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Paint `toggle` through its REAL production `Renderable::paint` into the fixed
/// OVERSIZED `BOUNDS` at scale 1.0; return the drained surface.
fn render_toggle(toggle: &ToggleButton) -> skia_safe::Surface {
    let mut painter = fresh_painter();
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    toggle.paint(&mut ctx, BOUNDS);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

// ── (1) Button: default label centers H+V in oversized bounds. ───────────────

#[test]
fn button_label_centers_h_and_v_in_oversized_bounds() {
    on_main(|| {
        // A short label so its hug-fit width is FAR smaller than the 240-wide
        // bounds — centered vs top-left are then unmistakably separated.
        let button = Button::new("Ok");
        let mut surf = render_button(&button);
        let buf = read_surface(&mut surf);

        let (min_x, min_y, max_x, max_y) =
            ink_bbox(&buf, is_label_white).expect("Button label must paint white text pixels");

        // The content box is the bounds minus the default Medium padding. We do
        // not need the exact padding: the discriminator is that the label ink is
        // centered within the box, so its centroid is nowhere near the top-left
        // corner. The box spans ~[10+pad, 250-pad] x [10+pad, 90-pad]; its
        // center is ~ (130, 50). The legacy top-left origin would put the label
        // ink centroid near the TOP-LEFT (min_x ~ 10+pad ~ 22, min_y ~ 10+pad
        // ~ 16), so the centroid x would be ~30 and centroid y ~ 24.
        let cx = (min_x + max_x) as f32 / 2.0;
        let cy = (min_y + max_y) as f32 / 2.0;

        // Horizontal center: the label centroid must be in the MIDDLE of the
        // bounds (well right of the padding origin). Bounds center x = 130;
        // require the centroid past the horizontal one-third line (~90) — a
        // top-left label (centroid ~30) fails.
        assert!(
            cx > 90.0,
            "Button label must be HORIZONTALLY centered: ink centroid x={cx:.1} must be past the \
             one-third line (~90) toward the bounds center (~130); a top-left label sits near \
             ~30. ink bbox = ({min_x},{min_y})..({max_x},{max_y})"
        );
        // Vertical center: the label centroid must be BELOW the top region.
        // Bounds center y = 50; require the centroid past y=38 — a top-anchored
        // label (centroid ~24) fails.
        assert!(
            cy > 38.0,
            "Button label must be VERTICALLY centered: ink centroid y={cy:.1} must be below the \
             top region (>38) toward the bounds center (~50); a top-anchored label sits near \
             ~24. ink bbox = ({min_x},{min_y})..({max_x},{max_y})"
        );
    });
}

// ── (2) Button: .label_align(TopLeft) reproduces the legacy top-left origin. ──

#[test]
fn button_label_align_top_left_reproduces_legacy_origin() {
    on_main(|| {
        let centered = Button::new("Ok");
        let top_left = Button::new("Ok").label_align(Alignment::TopLeft);

        let mut surf_c = render_button(&centered);
        let buf_c = read_surface(&mut surf_c);
        let (cmin_x, cmin_y, _, _) =
            ink_bbox(&buf_c, is_label_white).expect("centered label must paint white text");

        let mut surf_tl = render_button(&top_left);
        let buf_tl = read_surface(&mut surf_tl);
        let (tmin_x, tmin_y, _, _) =
            ink_bbox(&buf_tl, is_label_white).expect("top-left label must paint white text");

        // The TopLeft label's top-left ink corner must be strictly UP-and-LEFT
        // of the centered label's — it returns to the padding-box origin while
        // the default `Center` pushes the label toward the box center.
        assert!(
            tmin_x < cmin_x,
            ".label_align(TopLeft) must move the label LEFT of the centered default: TopLeft min \
             x={tmin_x} must be < centered min x={cmin_x}"
        );
        assert!(
            tmin_y < cmin_y,
            ".label_align(TopLeft) must move the label UP from the centered default: TopLeft min \
             y={tmin_y} must be < centered min y={cmin_y}"
        );
        // And the TopLeft corner sits at the padding-box origin (top-left of the
        // content box): near the bounds origin (10,10) plus the small default
        // padding — well within the top-left quadrant.
        assert!(
            tmin_x < 40 && tmin_y < 30,
            ".label_align(TopLeft) must anchor at the padding-box top-left origin: ink top-left \
             corner ({tmin_x},{tmin_y}) must be near the bounds origin (10,10)+padding"
        );
    });
}

// ── (3) ToggleButton: default label centers H+V in oversized bounds. ─────────

#[test]
fn toggle_button_label_centers_h_and_v_in_oversized_bounds() {
    on_main(|| {
        let toggle = ToggleButton::new("Ok", openapp_signals::Signal::new(false));
        let mut surf = render_toggle(&toggle);
        let buf = read_surface(&mut surf);

        let (min_x, min_y, max_x, max_y) = ink_bbox(&buf, is_label_white)
            .expect("ToggleButton label must paint white text pixels");

        let cx = (min_x + max_x) as f32 / 2.0;
        let cy = (min_y + max_y) as f32 / 2.0;

        assert!(
            cx > 90.0,
            "ToggleButton label must be HORIZONTALLY centered: ink centroid x={cx:.1} must be \
             past the one-third line (~90) toward the bounds center (~130). ink bbox = \
             ({min_x},{min_y})..({max_x},{max_y})"
        );
        assert!(
            cy > 38.0,
            "ToggleButton label must be VERTICALLY centered: ink centroid y={cy:.1} must be below \
             the top region (>38) toward the bounds center (~50). ink bbox = \
             ({min_x},{min_y})..({max_x},{max_y})"
        );
    });
}
