//! du-02 — the DevTools **pane kit** + focus-overlay flag (Graphite Rail +
//! Inspector).
//!
//! OBSERVABLE (pixel/geometry invariants — which token paints where, and the
//! kit metrics — never the helpers' return values):
//!
//! Part 1 — kit helpers rendered through a real raster `PaintCtx` onto a
//! 320×240 surface and probed:
//!  (a) `header` band pixel = `SURFACE_ELEVATED`; the bottom rule =
//!      `HAIRLINE_STRONG` composited over the band; the title glyph clears
//!      WCAG AA vs the band (measured on the lightest glyph pixel).
//!  (b) `row` selected → a 2px `ACCENT` bar at the row's left edge over an
//!      `ACCENT_MUTED` wash; hover → `SURFACE_HOVER`; zebra_odd → the
//!      composited `ROW_ZEBRA` value.
//!  (c) `section` label clears AA vs `SURFACE`; the top rule = composited
//!      `HAIRLINE`.
//!  (d) `tree_row` level 2 chevron's left edge sits at x = inset + 2·16 (the
//!      indent invariant, not the glyph shape).
//!  (e) `empty_state` headline is CENTRED: its painted midpoint tracks the
//!      rect centre rigidly (a 120px-wider rect shifts the midpoint by exactly
//!      60px, within ±1px).
//!  (f) the focus / tab-order overlay FLAG is its own thread-local: defaults
//!      off, `focus_overlay_enabled()` round-trips `set_focus_overlay_enabled`,
//!      and it is INDEPENDENT of the four shipped overlay flags. (The flag's
//!      epoch-driven repaint — the `bump_devtools_overlay_epoch` the setter
//!      shares with the four shipped toggles — is the __runtime-internal
//!      idle-skip-void already witnessed generically by `openapp-widget`'s
//!      `damage_idle_skip_steady_frame::devtools_overlay_epoch_bump_voids_the_skip`;
//!      HeadlessHarness does not surface that decision, and the numbered DRAW
//!      lands in du-07 — so du-02 pins the flag semantics + a live dump.)
//!
//! Part 2 — migration: each migrated pane, mounted with a populated ring at
//! 1000×650, paints its header band in `SURFACE_ELEVATED` (arm per pane below).
//!
//! AP#18: reverting the kit's paint (the `header` band fill, the `row` accent
//! bar / washes, the `section`/`tree_row`/`empty_state` bodies) — keeping this
//! witness — turns the matching arm RED at its genuine pixel assertion;
//! reverting the `FOCUS_OVERLAY_ENABLED` Cell write in
//! `set_focus_overlay_enabled` turns arm (f) RED (the flag never flips).
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use openapp_devtools::{
    devtools_palette as dp, focus_overlay_enabled, install_devtools_with, pane_kit,
    set_focus_overlay_enabled, DevToolsConfig,
};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::HeadlessHarness;

use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Sizable, Styled, WidgetApp, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Raster harness ───────────────────────────────────────────────────────

/// A stateless placeholder — the `PaintCtx` ctor needs a live `WidgetId` +
/// arena; the kit helpers only touch `ctx.painter`.
struct Placeholder;
impl openapp_widget::Renderable for Placeholder {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for Placeholder {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Placeholder"
    }
}

/// A read-back raster frame: rgba8 (unpremul) pixels + dims.
struct Frame {
    w: u32,
    px: Vec<u8>,
}
impl Frame {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }
    /// Relative luminance-ish channel sum, for finding the "lightest" pixel.
    fn lum(px: [u8; 4]) -> u32 {
        u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])
    }
}

/// Render `f` into a `w×h` raster surface pre-cleared to `clear`, returning the
/// read-back rgba frame. The kit reads its own `dp` tokens (not `ctx.theme`),
/// so the cascade is a neutral `root_default`.
fn render(w: i32, h: i32, clear: Color, f: impl FnOnce(&mut PaintCtx<'_>)) -> Frame {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface.canvas().clear(skia_safe::Color::from_argb(
        clear.a(),
        clear.r(),
        clear.g(),
        clear.b(),
    ));
    let mut painter = build_test_painter(surface);
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(Placeholder));
    {
        let ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            ComputedStyle::root_default(),
            1.0,
            widget_id,
            &arena,
        );
        let mut ctx = openapp_devtools::in_instrument_palette(ctx);
        f(&mut ctx);
    }
    let mut surface = drain_test_painter(painter).expect("surface");
    let width = surface.width() as u32;
    let height = surface.height() as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    Frame { w: width, px: rgba }
}

fn within(a: u8, b: u8, tol: u8) -> bool {
    (i32::from(a) - i32::from(b)).abs() <= i32::from(tol)
}

fn is_color(px: [u8; 4], c: Color, tol: u8) -> bool {
    within(px[0], c.r(), tol) && within(px[1], c.g(), tol) && within(px[2], c.b(), tol)
}

/// Straight-alpha source-over of `over` onto opaque `base` — the witness'
/// OWN compositing (independent of the kit's helper), for the wash expectations.
fn composite(over: Color, base: Color) -> Color {
    let a = f32::from(over.a()) / 255.0;
    let mix = |o: u8, b: u8| ((f32::from(o) * a + f32::from(b) * (1.0 - a)).round()) as u8;
    Color::rgb(
        mix(over.r(), base.r()),
        mix(over.g(), base.g()),
        mix(over.b(), base.b()),
    )
}

const TOL: u8 = 3;

/// Compose the whole kit vocabulary onto one `w×h` "instrument" surface (BG
/// ground + a floating pane card of a header, rows, a kv row, a toggle row,
/// sections, tree rows, and an empty-state block) and dump it — the du-02 kit
/// gallery the maker + orchestrator LOOK at.
fn render_kit_gallery(w: i32, h: i32) -> Frame {
    render(w, h, dp::BG, |ctx| {
        let card = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(8.0, 8.0),
            size: Size {
                width: w as f32 - 16.0,
                height: h as f32 - 16.0,
            },
        };
        pane_kit::paint_pane_surface(ctx, card);
        let x = card.origin.x + 4.0;
        let cw = card.size.width - 8.0;
        let mut y = card.origin.y + 4.0;
        let mut band = |_ctx: &mut PaintCtx<'_>,
                        height: f32|
         -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
            let r = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(x, y),
                size: Size { width: cw, height },
            };
            y += height;
            r
        };
        let hr = band(ctx, pane_kit::HEADER_HEIGHT);
        pane_kit::header(ctx, hr, "Event Log", Some("live"));
        for i in 0..4 {
            let r = band(ctx, pane_kit::ROW_HEIGHT);
            pane_kit::row(
                ctx,
                r,
                &format!("[{i}] widget::paint  claimed  dur=1.2ms"),
                pane_kit::RowState {
                    selected: i == 1,
                    hover: i == 2,
                    zebra_odd: i % 2 == 1,
                    dense: false,
                },
            );
        }
        let kr = band(ctx, pane_kit::KV_ROW_HEIGHT);
        pane_kit::kv_row(ctx, kr, "events", "PointerDown → Button");
        let sr = band(ctx, pane_kit::SECTION_HEIGHT);
        pane_kit::section(ctx, sr, "Appearance");
        let tgr = band(ctx, pane_kit::TOGGLE_ROW_HEIGHT);
        pane_kit::toggle_row(ctx, tgr, "Reduce motion");
        for (lvl, (lbl, exp, sel, foc)) in [
            ("Window", true, false, false),
            ("VStack", true, false, false),
            ("Button \"OK\"", false, true, false),
            ("Label", false, false, true),
        ]
        .into_iter()
        .enumerate()
        {
            let r = band(ctx, pane_kit::TREE_ROW_HEIGHT);
            pane_kit::tree_row(ctx, r, lvl as u16, Some(exp), lbl, Some("24×18"), sel, foc);
        }
        // Empty-state block fills the remaining card space.
        let remaining = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(x, y + 8.0),
            size: Size {
                width: cw,
                height: (card.origin.y + card.size.height - y - 12.0).max(60.0),
            },
        };
        pane_kit::empty_state(
            ctx,
            remaining,
            "No frames captured yet",
            "Enable Frame reports to capture",
        );
    })
}

/// UI-verification dumps (1000×650 AND 600×400) of the kit gallery.
#[test]
fn du02_kit_gallery_dumps() {
    on_main(|| {
        let big = render_kit_gallery(1000, 650);
        {
            let __w606_input_0 = &big;
            let __w606_input_1 = 650;
            let __w606_input_2 =
                &openapp_env::dump_dir("devtools/du-02").join("kit_gallery_1000x650.png");
            let frame: &Frame = __w606_input_0;
            let h: u32 = __w606_input_1;
            let path: &std::path::Path = __w606_input_2;
            openapp_paint::test_support::golden::write_png(
                std::path::Path::new(path),
                frame.w,
                h,
                &frame.px,
            )
            .expect("dump png");
        };
        let small = render_kit_gallery(600, 400);
        {
            let __w606_input_0 = &small;
            let __w606_input_1 = 400;
            let __w606_input_2 =
                &openapp_env::dump_dir("devtools/du-02").join("kit_gallery_600x400.png");
            let frame: &Frame = __w606_input_0;
            let h: u32 = __w606_input_1;
            let path: &std::path::Path = __w606_input_2;
            openapp_paint::test_support::golden::write_png(
                std::path::Path::new(path),
                frame.w,
                h,
                &frame.px,
            )
            .expect("dump png");
        };
    });
}

// ── (a) header band + rule + title contrast ───────────────────────────────
#[test]
fn du02_a_header_band_rule_and_title_contrast() {
    on_main(|| {
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 320.0,
                height: pane_kit::HEADER_HEIGHT,
            },
        };
        let f = render(320, 240, dp::BG, |ctx| {
            pane_kit::header(ctx, rect, "Event Log", None);
        });

        // Band fill = SURFACE_ELEVATED (probe well clear of the title glyphs).
        let band = f.at(280, 14);
        assert!(
            is_color(band, dp::SURFACE_ELEVATED, TOL),
            "du-02 (a): header band MUST be SURFACE_ELEVATED {:?}, got {band:?}. \
             AP#18: reverting the band fill → RED.",
            [
                dp::SURFACE_ELEVATED.r(),
                dp::SURFACE_ELEVATED.g(),
                dp::SURFACE_ELEVATED.b()
            ]
        );

        // Bottom rule = HAIRLINE_STRONG composited over the band.
        let expect_rule = composite(dp::HAIRLINE_STRONG, dp::SURFACE_ELEVATED);
        let rule = f.at(280, (pane_kit::HEADER_HEIGHT as u32) - 1);
        assert!(
            is_color(rule, expect_rule, TOL + 2),
            "du-02 (a): header bottom rule MUST be HAIRLINE_STRONG over the band \
             ({:?}), got {rule:?}.",
            [expect_rule.r(), expect_rule.g(), expect_rule.b()]
        );

        // Title glyph contrast ≥ AA: the lightest pixel in the title strip is a
        // glyph core (≈ TEXT_PRIMARY); measure it against the band.
        let mut lightest = [0u8; 4];
        for y in 6..22 {
            for x in 10..120 {
                let p = f.at(x, y);
                if Frame::lum(p) > Frame::lum(lightest) {
                    lightest = p;
                }
            }
        }
        let ratio = (Color::rgb(lightest[0], lightest[1], lightest[2]))
            .contrast_against(dp::SURFACE_ELEVATED);
        assert!(
            ratio >= 4.5,
            "du-02 (a): title glyph contrast {ratio:.2} < AA 4.5 (lightest glyph \
             pixel {lightest:?} vs band) — a title token regression"
        );
    });
}

// ── (b) row selected bar+wash / hover / zebra ─────────────────────────────
#[test]
fn du02_b_row_selected_hover_zebra_washes() {
    on_main(|| {
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 320.0,
                height: pane_kit::ROW_HEIGHT,
            },
        };
        // The card ground the rows sit on is SURFACE.
        // selected: 2px ACCENT bar at the left edge + ACCENT_MUTED wash interior.
        let sel = render(320, 240, dp::SURFACE, |ctx| {
            pane_kit::row(
                ctx,
                rect,
                "r",
                pane_kit::RowState {
                    selected: true,
                    ..Default::default()
                },
            );
        });
        let bar = sel.at(0, 11);
        assert!(
            is_color(bar, dp::ACCENT, TOL),
            "du-02 (b): selected row's left edge MUST be the 2px ACCENT bar {:?}, \
             got {bar:?}. AP#18: reverting the accent-bar fill → RED.",
            [dp::ACCENT.r(), dp::ACCENT.g(), dp::ACCENT.b()]
        );
        let expect_wash = composite(dp::ACCENT_MUTED, dp::SURFACE);
        let interior = sel.at(250, 11);
        assert!(
            is_color(interior, expect_wash, TOL + 2),
            "du-02 (b): selected row interior MUST be ACCENT_MUTED over SURFACE \
             ({:?}), got {interior:?}.",
            [expect_wash.r(), expect_wash.g(), expect_wash.b()]
        );

        // hover: SURFACE_HOVER wash.
        let hov = render(320, 240, dp::SURFACE, |ctx| {
            pane_kit::row(
                ctx,
                rect,
                "r",
                pane_kit::RowState {
                    hover: true,
                    ..Default::default()
                },
            );
        });
        let hpx = hov.at(250, 11);
        assert!(
            is_color(hpx, dp::SURFACE_HOVER, TOL),
            "du-02 (b): hovered row MUST be SURFACE_HOVER {:?}, got {hpx:?}.",
            [
                dp::SURFACE_HOVER.r(),
                dp::SURFACE_HOVER.g(),
                dp::SURFACE_HOVER.b()
            ]
        );

        // zebra_odd: ROW_ZEBRA composited over SURFACE.
        let zeb = render(320, 240, dp::SURFACE, |ctx| {
            pane_kit::row(
                ctx,
                rect,
                "r",
                pane_kit::RowState {
                    zebra_odd: true,
                    ..Default::default()
                },
            );
        });
        let expect_zebra = composite(dp::ROW_ZEBRA, dp::SURFACE);
        let zpx = zeb.at(250, 11);
        assert!(
            is_color(zpx, expect_zebra, TOL),
            "du-02 (b): zebra_odd row MUST be ROW_ZEBRA over SURFACE ({:?}), got \
             {zpx:?}.",
            [expect_zebra.r(), expect_zebra.g(), expect_zebra.b()]
        );
    });
}

// ── (c) section label contrast + top rule ─────────────────────────────────
#[test]
fn du02_c_section_label_contrast_and_rule() {
    on_main(|| {
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 320.0,
                height: pane_kit::SECTION_HEIGHT,
            },
        };
        let f = render(320, 240, dp::SURFACE, |ctx| {
            pane_kit::section(ctx, rect, "Appearance");
        });
        // Top rule = HAIRLINE over SURFACE.
        let expect_rule = composite(dp::HAIRLINE, dp::SURFACE);
        let rule = f.at(280, 0);
        assert!(
            is_color(rule, expect_rule, TOL + 2),
            "du-02 (c): section top rule MUST be HAIRLINE over SURFACE ({:?}), got \
             {rule:?}.",
            [expect_rule.r(), expect_rule.g(), expect_rule.b()]
        );
        // Label contrast ≥ AA vs SURFACE (SECONDARY, not TERTIARY).
        let mut lightest = [0u8; 4];
        for y in 2..(pane_kit::SECTION_HEIGHT as u32) {
            for x in 10..150 {
                let p = f.at(x, y);
                if Frame::lum(p) > Frame::lum(lightest) {
                    lightest = p;
                }
            }
        }
        let ratio =
            (Color::rgb(lightest[0], lightest[1], lightest[2])).contrast_against(dp::SURFACE);
        assert!(
            ratio >= 4.5,
            "du-02 (c): section label contrast {ratio:.2} < AA 4.5 (glyph pixel \
             {lightest:?} vs SURFACE) — label must be SECONDARY on SURFACE"
        );
    });
}

// ── (d) tree_row level-2 chevron indent invariant ─────────────────────────
#[test]
fn du02_d_tree_row_chevron_indent() {
    on_main(|| {
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 320.0,
                height: pane_kit::TREE_ROW_HEIGHT,
            },
        };
        let f = render(320, 240, dp::SURFACE, |ctx| {
            pane_kit::tree_row(ctx, rect, 2, Some(false), "Button", None, false, false);
        });
        // Scan the chevron's vertical centre row for the leftmost painted
        // (non-SURFACE) pixel — the chevron's left edge.
        let cy = (pane_kit::TREE_ROW_HEIGHT * 0.5) as u32;
        let mut leftmost: Option<u32> = None;
        for x in 0..200 {
            let p = f.at(x, cy);
            if !is_color(p, dp::SURFACE, 6) {
                leftmost = Some(x);
                break;
            }
        }
        let expected = pane_kit::INSET + 2.0 * pane_kit::TREE_INDENT; // 10 + 32 = 42
        let got = leftmost.expect("du-02 (d): a chevron must paint on the row");
        assert!(
            (got as f32 - expected).abs() <= 2.0,
            "du-02 (d): level-2 chevron left edge MUST sit at inset+2·16 = {expected} \
             (±2), got {got}. Pins the indent invariant, not the glyph shape."
        );
        // Nothing paints LEFT of the indent (columns before the chevron are ground).
        for x in 0..((expected as u32).saturating_sub(3)) {
            let p = f.at(x, cy);
            assert!(
                is_color(p, dp::SURFACE, 6),
                "du-02 (d): column {x} left of the level-2 indent MUST be ground \
                 SURFACE, got {p:?}"
            );
        }
    });
}

// ── (e) empty_state headline centring (rigid midpoint tracking) ───────────
#[test]
fn du02_e_empty_state_centred() {
    on_main(|| {
        let headline = "No frames captured yet";
        let hint = "Enable Frame reports to capture";

        // Painted-midpoint of the headline band for a given rect width.
        let midpoint = |width: i32| -> f32 {
            let rect = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: width as f32,
                    height: 240.0,
                },
            };
            let f = render(width, 240, dp::SURFACE, |ctx| {
                pane_kit::empty_state(ctx, rect, headline, hint);
            });
            // The headline sits above the hint; scan the whole vertical span
            // and take the widest painted row's [left,right] as the headline
            // extent (the headline is the wider, larger line).
            let mut best: Option<(u32, u32)> = None;
            for y in 0..240 {
                let mut l = None;
                let mut r = None;
                for x in 0..(width as u32) {
                    if !is_color(f.at(x, y), dp::SURFACE, 6) {
                        if l.is_none() {
                            l = Some(x);
                        }
                        r = Some(x);
                    }
                }
                if let (Some(l), Some(r)) = (l, r) {
                    let span = r - l;
                    if best.is_none_or(|(bl, br)| (br - bl) < span) {
                        best = Some((l, r));
                    }
                }
            }
            let (l, r) = best.expect("du-02 (e): empty_state must paint text");
            (l as f32 + r as f32) * 0.5
        };

        // Centring is rigid: a 120px-wider rect shifts the painted midpoint by
        // exactly 60px (the same glyphs, re-centred). This pins CENTRING
        // independent of per-glyph side-bearings.
        let m_narrow = midpoint(320);
        let m_wide = midpoint(440);
        let shift = m_wide - m_narrow;
        assert!(
            (shift - 60.0).abs() <= 1.0,
            "du-02 (e): empty_state headline must be CENTRED — widening the rect \
             by 120px must shift the painted midpoint by 60±1px, got {shift:.2} \
             (narrow mid {m_narrow:.1}, wide mid {m_wide:.1})"
        );
    });
}

// ── (f) focus-overlay flag: round-trip + epoch-driven repaint ─────────────

/// A STATIC inspected app that can reach steady idle (no button / caret / anim).
fn build_static_app() -> WidgetApp {
    use openapp_widgets::{column, container};
    WidgetApp::new(|| {
        WidgetApp::root(
            column().child(
                container()
                    .background(Paint::Solid(Color::rgb(0x30, 0x60, 0xC0)))
                    .width(openapp_style::Dimension::Px(120.0))
                    .height(openapp_style::Dimension::Px(60.0)),
            ),
        )
    })
}

/// du-02 (f) — the focus / tab-order overlay FLAG is wired as its own
/// thread-local, defaults off, round-trips its setter, and is INDEPENDENT of
/// the four shipped overlay flags. (The flag's epoch-driven REPAINT — the
/// `bump_devtools_overlay_epoch` call the setter shares with the four shipped
/// overlay toggles — is a __runtime-internal idle-skip-void already witnessed
/// generically by `openapp-widget`'s
/// `damage_idle_skip_steady_frame::devtools_overlay_epoch_bump_voids_the_skip`;
/// HeadlessHarness does not surface that idle-skip decision, so du-02 pins the
/// flag semantics here and the numbered DRAW lands in du-07.)
///
/// AP#18: reverting the `FOCUS_OVERLAY_ENABLED.set(..)` write in
/// `set_focus_overlay_enabled` (so the setter no longer flips the Cell) turns
/// the round-trip assertion RED.
#[test]
fn du02_f_focus_overlay_flag_wired_and_independent() {
    on_main(|| {
        use openapp_devtools::{
            dirty_region_overlay_enabled, fps_overlay_enabled, hit_test_overlay_enabled,
            set_dirty_region_overlay_enabled, set_fps_overlay_enabled,
            set_hit_test_overlay_enabled,
        };
        use openapp_widget::{layout_bounds_overlay_enabled, set_layout_bounds_overlay_enabled};

        // Sandbox: all overlays off.
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
        set_fps_overlay_enabled(false);
        set_hit_test_overlay_enabled(false);
        set_layout_bounds_overlay_enabled(false);
        set_dirty_region_overlay_enabled(false);

        // Default off — BC #4 zero-pixel-drift in the default state.
        assert!(
            !focus_overlay_enabled(),
            "du-02 (f): focus overlay defaults OFF"
        );

        // Round-trip.
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, true);
        assert!(
            focus_overlay_enabled(),
            "du-02 (f): set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, true) MUST flip the flag. \
             AP#18: reverting the FOCUS_OVERLAY_ENABLED Cell write → RED."
        );

        // INDEPENDENCE: enabling focus does not disturb the other four flags.
        assert!(
            !fps_overlay_enabled()
                && !hit_test_overlay_enabled()
                && !layout_bounds_overlay_enabled()
                && !dirty_region_overlay_enabled(),
            "du-02 (f): the focus flag is its OWN thread-local — enabling it must \
             not touch FPS / HitTest / Bounds / Dirty"
        );

        // And conversely: flipping a sibling flag does not touch focus.
        set_fps_overlay_enabled(true);
        assert!(
            focus_overlay_enabled(),
            "du-02 (f): a sibling overlay toggle must not clear the focus flag"
        );

        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
        assert!(
            !focus_overlay_enabled() && fps_overlay_enabled(),
            "du-02 (f): disabling focus must not touch the sibling FPS flag"
        );

        // Sandbox cleanup so sibling tests start clean.
        set_fps_overlay_enabled(false);
    });
}

/// du-02 (f, dump) — the inspected window repaints cleanly with the focus
/// overlay flag enabled (the du-07 numbered draw is not yet wired, so the frame
/// is unchanged; this produces the framedump for the record + exercises the
/// setter against a live inspected `WidgetApp`).
#[test]
fn du02_f_focus_overlay_flag_live_dump() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_text::install_default_text_model_registry_factory();
        let app = build_static_app();
        let mut h = HeadlessHarness::new(
            app,
            Size {
                width: 260.0,
                height: 200.0,
            },
        );
        let _ = install_devtools_with(DevToolsConfig::default());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, true);
        let _ = h.tick();
        openapp_widgets_testkit::dump(&mut h, "devtools/du-02/focus_flag_260x200")
            .expect("scenario dump");
        // The inspected window is still legible (a real widget painted).
        let px = h.pixel_at(4, 4);
        let _ = px; // no crash / paint completed
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
    });
}

// ══════════════════════════════════════════════════════════════════════════
// Part 2 — migration: each migrated pane, mounted + painted at 1000×650,
// paints its header band in SURFACE_ELEVATED (the kit `header`). Behaviour
// witnesses stay in their own families; this arm pins the migrated HEADER
// pixel (which token paints where) + dumps the pane for the record.
// ══════════════════════════════════════════════════════════════════════════

/// Mount `pane` in a fresh arena and paint it into `bounds` on a `w×h` raster
/// surface pre-cleared to `clear`; return the read-back frame. Mirrors the
/// v23 pane pseudo-state mount recipe.
fn render_pane<W: openapp_widget::Widget>(
    w: i32,
    h: i32,
    clear: Color,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    build: impl FnOnce() -> W,
) -> Frame {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface.canvas().clear(skia_safe::Color::from_argb(
        clear.a(),
        clear.r(),
        clear.g(),
        clear.b(),
    ));
    let mut painter = build_test_painter(surface);
    let mut arena = WidgetArena::new();
    // phase7.3 arena ownership: panes adopt child leaves at construction, which
    // must happen inside a build session.
    let pane = openapp_widget::build_arena::detached_build(build);
    let (widget_id, _hh) = arena.insert(Box::new(pane));
    {
        let ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            ComputedStyle::root_default(),
            1.0,
            widget_id,
            &arena,
        );
        let mut ctx = openapp_devtools::in_instrument_palette(ctx);
        let w = arena.get(widget_id).expect("pane widget");
        w.paint(&mut ctx, bounds);
    }
    let mut surface = drain_test_painter(painter).expect("surface");
    let width = surface.width() as u32;
    let height = surface.height() as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    Frame { w: width, px: rgba }
}

/// du-02 (g, SignalBacktrace) — the migrated pane paints the shared
/// `pane_kit::header` band: a SURFACE_ELEVATED strip inset into the surface
/// card, with the card SURFACE fill still showing ABOVE the band (the band is
/// inset, not flush to the card top). AP#18: reverting the pane's
/// `pane_kit::header` call (back to a bare paragraph) → the probed band pixel
/// is the card SURFACE, not SURFACE_ELEVATED → RED.
/// Shared arm-(g) body: mount `build`'s pane at 1000×650 and 600×400, assert
/// the migrated header band pixel is SURFACE_ELEVATED (inset band, y≈28) and is
/// BOUNDED to the header (a rows-region pixel is NOT elevated), and dump each.
fn assert_migrated_header_band<W: openapp_widget::Widget>(
    pane: &'static str,
    build: impl Fn() -> W,
) {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    openapp_text::install_default_text_model_registry_factory();
    // Header band inset = 8 (card margin 4 + corner clearance 4); band height
    // 22. Bounds at (10,10) → band spans y ∈ [18, 40].
    for (w, h) in [(1000, 650), (600, 400)] {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(10.0, 10.0),
            size: Size {
                width: w as f32 - 20.0,
                height: h as f32 - 20.0,
            },
        };
        let f = render_pane(w, h, dp::BG, bounds, &build);
        // Scan the header-band row (y ≈ 28, mid-band) across its width: the
        // migrated band FILLS the strip with SURFACE_ELEVATED, so the vast
        // majority of pixels are elevated (glyphs + an optional right-edge chip
        // are the only exceptions). A band-aid probe of a single pixel could hit
        // the inactive overlay-toggle chip (also SURFACE_ELEVATED); the majority
        // scan is immune — without the band the strip is card SURFACE and the
        // fraction collapses. AP#18: reverting the pane's pane_kit::header call
        // drops this well below the 0.6 floor → RED.
        let x0 = (pane_kit::INSET as u32) + 18;
        let x1 = (w as u32) - (pane_kit::INSET as u32) - 18;
        let (mut elevated, mut total) = (0u32, 0u32);
        for x in x0..x1 {
            total += 1;
            if is_color(f.at(x, 20), dp::SURFACE_ELEVATED, TOL) {
                elevated += 1;
            }
        }
        let frac = f64::from(elevated) / f64::from(total.max(1));
        assert!(
            frac >= 0.6,
            "du-02 (g) {pane} {w}×{h}: the header band row must be mostly \
             SURFACE_ELEVATED (the migrated `pane_kit::header` band), got \
             {frac:.2} elevated. AP#18: reverting the pane_kit::header call → RED."
        );
        // The band is BOUNDED to the header: the same scan deep in the pane
        // body (below the header strip) is NOT mostly elevated.
        let (mut body_elev, mut body_total) = (0u32, 0u32);
        for x in x0..x1 {
            body_total += 1;
            if is_color(f.at(x, (h as u32) / 2), dp::SURFACE_ELEVATED, TOL) {
                body_elev += 1;
            }
        }
        let body_frac = f64::from(body_elev) / f64::from(body_total.max(1));
        assert!(
            body_frac < 0.2,
            "du-02 (g) {pane} {w}×{h}: the header band must be BOUNDED — the pane \
             body row must NOT be mostly SURFACE_ELEVATED, got {body_frac:.2}"
        );
        {
            let __w606_input_0 = &f;
            let __w606_input_1 = h as u32;
            let __w606_input_2 =
                &openapp_env::dump_dir("devtools/du-02").join(format!("{pane}_{w}x{h}.png"));
            let frame: &Frame = __w606_input_0;
            let h: u32 = __w606_input_1;
            let path: &std::path::Path = __w606_input_2;
            openapp_paint::test_support::golden::write_png(
                std::path::Path::new(path),
                frame.w,
                h,
                &frame.px,
            )
            .expect("dump png");
        };
    }
}

#[test]
fn du02_g_signal_backtrace_header_band_migrated() {
    on_main(|| {
        assert_migrated_header_band(
            "signal_backtrace",
            openapp_devtools::SignalBacktracePane::new,
        );
    });
}

#[test]
fn du02_g_signal_graph_header_band_migrated() {
    on_main(|| {
        assert_migrated_header_band("signal_graph", || {
            openapp_devtools::SignalGraphPaneWidget::new(openapp_platform::WindowId::MAIN, true)
        });
    });
}

#[test]
fn du02_g_hit_test_header_band_migrated() {
    on_main(|| {
        assert_migrated_header_band("hit_test", openapp_devtools::HitTestPaneWidget::new);
    });
}

#[test]
fn du02_g_hit_test_replay_header_band_migrated() {
    on_main(|| {
        assert_migrated_header_band(
            "hit_test_replay",
            openapp_devtools::HitTestReplayPaneWidget::new,
        );
    });
}
