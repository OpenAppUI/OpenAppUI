//! **Phase 4.13 invariant T-INV-ALIGN-PX** — the WIDGET paint path
//! honours `text-align` at the PIXEL level: in a box much wider than the
//! content, the rendered-ink x-centroid is MONOTONE across
//! `Start < Center < End`, and `Center` sits at ≈ the box midline.
//!
//! THE PROPERTY (rendered pixels, not tokens, not the engine algebra):
//! render a single short `Text` leaf through its REAL `Text::paint` body
//! (text.rs:636) into a Skia raster surface at a box of width `W` that is
//! MUCH WIDER than the content `c`; scan the surface for inked columns
//! and compute the ink x-centroid for each alignment. Then:
//!
//!   centroid(Start)  <  centroid(Center)  <  centroid(End)        [monotone]
//!   centroid(Center) ≈ W / 2                                      [box midline]
//!
//! SEAM: `Text::paint` shapes the painted paragraph at `bounds.size.width`
//! (NOT `f32::INFINITY`) and threads `self.align` into the cached
//! paragraph fingerprint (`with_cached_paragraph`, text.rs:473 / 499), so
//! Skia's paragraph-style alignment displaces the ink inside the finite
//! box. Rendered via the canonical paint harness
//! `openapp_paint::test_support::{build_test_painter, drain_test_painter}`
//! over a white-cleared raster surface; the inked centroid is read back
//! via `Surface::read_pixels`.
//!
//! # The P4.13 oracle-diff signal (origin/main RED, phase4.13 GREEN)
//!
//! **Pre-P4.13** `Text::paint` shaped single-line at `f32::INFINITY` and
//! DROPPED `self.align` — the "TextAlign Center/End silently dropped"
//! headline defect. Every alignment painted the ink flush-left, so the
//! three centroids COINCIDED and the monotone law was RED. The shipped
//! fix (paint at `bounds.size.width` + align in the cache fingerprint,
//! 841f79ad) makes Center/End displace the ink. On `phase4.13` this is
//! GREEN; on `origin/main` it is an honest RED-real-gap. Benchmarked on
//! `phase4.13` per design OQ2.
//!
//! # NON-VACUITY (a tight box would be a vacuous / false-RED)
//!
//! The design is explicit: the generator MUST FORCE A WIDE BOX. A box
//! tight to content (`W == c`) makes Start/Center/End ink coincide and
//! the monotone claim vacuous (the shipped `probe_p413_cov_text_align_
//! center_centroid` is BLOCKED for exactly this reason — its fixture is
//! tight). Here every case uses `W = c + slack` with `slack` ranging over
//! [200 .. 600]px above the measured content width, so there is large,
//! observable slack to distribute. The assertions REQUIRE a non-trivial
//! centroid delta (Center strictly right of Start by a fraction of the
//! slack), so a collapsed Start-everywhere fallback fails LOUDLY.
//!
//! REALISTIC content: short single words AND a longer multi-word phrase
//! whose content width still fits the wide box on one line (so the
//! single-line centroid read is unambiguous) — the align law is exercised
//! across VARYING text, not one fixed string.
//!
//! Font-less host ⇒ no ink ⇒ INCONCLUSIVE-skip (we never assert a
//! monotone law over zero ink — that would be vacuous).

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY
// (Cargo.toml:39/45), so the Skia raster surface + real glyph rasterization
// are always available to this crate's tests (matching the existing pixel
// tests `p4_9_8_fix4_rendered_text_contrast.rs` / `p4_14_painted_pixels.rs`,
// which carry no skia gate either). A font-less host is handled at RUNTIME
// via the INCONCLUSIVE-skip below (zero ink ⇒ `prop_assume!`), never a
// compile-time elision.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::WidgetArena;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait
use openapp_widgets::{text, TextAlign};
use proptest::prelude::*;

const CASES: u32 = 32;

/// Surface height — comfortably taller than one line of the largest font.
const SURFACE_H: i32 = 64;
/// Font size for the rendered text. Whole px; comfortably renderable.
const FONT_SIZE: f32 = 20.0;
/// Background fill — opaque white. Ink = any pixel whose luminance falls
/// meaningfully below white (a black glyph is the high-contrast default
/// text color `ComputedStyle::root_default().color`).
const BG: u8 = 255;
/// A pixel counts as INK when ANY channel drops this far below white. A
/// generous threshold (anti-aliased glyph edges feather toward white).
const INK_DELTA: u8 = 40;

// ── Singleton main-thread worker (Skia paragraph state is thread-affine) ─

use openapp_widgets_testkit::on_main;

/// The ink-column scan result for one rendered alignment.
#[derive(Clone, Copy, Debug)]
struct InkScan {
    /// Inked-pixel x-centroid (logical px), `None` if NO ink (font-less host).
    centroid_x: Option<f32>,
    /// Total inked pixels (non-vacuity diagnostic).
    ink_pixels: u64,
}

/// Build a `Text(content @ FONT_SIZE).text_align(align)`, render it through
/// its real `Renderable::paint` body into a `surface_w × SURFACE_H`
/// white-cleared raster surface at a box of the given width, then scan the
/// composited pixels for the inked-column x-centroid. Runs on the worker
/// thread (Skia paragraph state is `!Send`); returns only `Send` data.
fn render_and_scan_centroid(content: String, align: TextAlign, surface_w: i32) -> InkScan {
    let scope = SignalScope::new();
    scope.run(|| {
        // White-cleared raster surface + a test painter that owns it.
        let info = skia_safe::ImageInfo::new_n32_premul((surface_w, SURFACE_H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(255, BG, BG, BG));
        let mut painter = build_test_painter(surface);
        // Belt-and-suspenders: fill the whole surface white via the
        // Painter API too (matches the canonical p4_9_8 harness shape).
        painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: surface_w as f32,
                    height: SURFACE_H as f32,
                },
            },
            &Paint::Solid(Color::rgba(BG, BG, BG, 255)),
        );

        // The widget box spans the FULL surface width — `Text::paint`
        // shapes at `bounds.size.width`, so the box width IS the paint
        // width Skia aligns within. Origin (0,0) so box-left == surface-left.
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: surface_w as f32,
                height: SURFACE_H as f32,
            },
        };

        let widget = text(content).font_size(FONT_SIZE).text_align(align);
        let computed = openapp_style::Theme::light(); // black text on white.
        let arena = WidgetArena::new();
        let widget_id = WidgetId::from_raw(NonZeroU64::new(0x4513_AA01).unwrap());
        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &computed,
                1.0,
                widget_id,
                &arena,
            );
            let _geometry_owner =
                prepared_body_fixture::paint(&widget, &mut ctx, bounds, bounds.size);
        }

        let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");

        // Read back the composited RGBA8 pixels.
        let w = surface.width();
        let h = surface.height();
        let row_bytes = (w as usize) * 4;
        let mut rgba = vec![0u8; (h as usize) * row_bytes];
        let read_info = skia_safe::ImageInfo::new(
            (w, h),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
        assert!(
            ok,
            "Surface::read_pixels failed in render_and_scan_centroid"
        );

        // Weighted x-centroid over inked pixels (a pixel is ink when any
        // channel drops INK_DELTA below white).
        let mut weighted_x: f64 = 0.0;
        let mut ink_pixels: u64 = 0;
        for y in 0..h as usize {
            let row = &rgba[y * row_bytes..y * row_bytes + row_bytes];
            for x in 0..w as usize {
                let r = row[x * 4];
                let g = row[x * 4 + 1];
                let b = row[x * 4 + 2];
                let is_ink = (BG.saturating_sub(r)) >= INK_DELTA
                    || (BG.saturating_sub(g)) >= INK_DELTA
                    || (BG.saturating_sub(b)) >= INK_DELTA;
                if is_ink {
                    weighted_x += x as f64;
                    ink_pixels += 1;
                }
            }
        }

        let centroid_x = if ink_pixels > 0 {
            Some((weighted_x / ink_pixels as f64) as f32)
        } else {
            None
        };
        InkScan {
            centroid_x,
            ink_pixels,
        }
    })
}

/// Measure the content's single-line max-content width (logical px) via
/// the engine oracle at the SAME font size the widget paints — so the box
/// width can be forced wide RELATIVE to the real content extent.
fn content_width(content: &str) -> f32 {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    engine.measure_intrinsic_max_width(content, &style)
}

/// Short single words AND a longer multi-word phrase — the realistic,
/// VARYING content the align law must hold for. All are short enough that,
/// in the wide box (`W = c + 200..600`), they stay on a SINGLE line, so
/// the ink x-centroid is a clean alignment readout (no wrap ambiguity).
const SHORT_TEXTS: &[&str] = &["Hi", "Save", "Hello", "Cancel", "open file"];

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    /// T-INV-ALIGN-PX — rendered ink x-centroid is monotone
    /// Start < Center < End in a box much wider than content, with
    /// Center ≈ the box midline.
    #[test]
    fn align_ink_centroid_monotone_in_wide_box(
        content in prop::sample::select(SHORT_TEXTS),
        // SLACK above the content width — FORCES A WIDE BOX (the non-
        // vacuity precondition). 200..600px of distributable slack.
        slack in 200i32..=600,
    ) {
        let content = content.to_string();

        // Measure content on the worker thread (the engine is host-affine).
        let c = on_main({
            let content = content.clone();
            move || content_width(&content)
        });
        // Skip degenerate / font-less measurement (no real content extent
        // ⇒ the wide-box premise is meaningless; not a false-RED).
        prop_assume!(c > 1.0);

        // Box width = content + slack, rounded to a whole px surface size.
        // Comfortably wider than content so Start/Center/End genuinely
        // spread out.
        let surface_w = (c.ceil() as i32) + slack;
        let w = surface_w as f32;

        let render = |align: TextAlign| {
            let content = content.clone();
            on_main(move || render_and_scan_centroid(content, align, surface_w))
        };

        let start = render(TextAlign::Start);
        let center = render(TextAlign::Center);
        let end = render(TextAlign::End);

        // ── INCONCLUSIVE-skip on a font-less host (no ink at all) ──────
        // We never assert a monotone law over zero ink (vacuous). If even
        // ONE alignment rendered nothing, the host has no usable font.
        prop_assume!(
            start.ink_pixels > 0 && center.ink_pixels > 0 && end.ink_pixels > 0
        );

        let cs = start.centroid_x.expect("start ink present");
        let cc = center.centroid_x.expect("center ink present");
        let ce = end.centroid_x.expect("end ink present");

        // Non-vacuity: each alignment must have inked a meaningful number
        // of pixels (a stray 1-pixel speck would make the centroid noise).
        prop_assert!(
            start.ink_pixels >= 8 && center.ink_pixels >= 8 && end.ink_pixels >= 8,
            "non-vacuity: too few inked pixels to trust the centroid \
             (start={}, center={}, end={}); content={:?} W={}",
            start.ink_pixels, center.ink_pixels, end.ink_pixels, content, w
        );

        // The minimum centroid spread we REQUIRE between adjacent aligns.
        // With slack S the Start→End centroid shift is ≈ S (the whole
        // content slides right by the full slack); Start→Center ≈ S/2.
        // Demand at least a quarter of the half-slack so a collapsed
        // (align-dropped) Start-everywhere fallback — where the three
        // centroids COINCIDE — fails loudly. This is the band-aid-immune
        // core: a tolerance, not an exact equality, but a tolerance that a
        // dropped-align regression cannot satisfy.
        let half_slack = (w - c) / 2.0;
        let min_delta = (half_slack * 0.25).max(2.0);

        // (1) Monotone with a NON-TRIVIAL gap (rejects the coincident
        //     Start-everywhere fallback — the origin/main defect).
        prop_assert!(
            cc - cs >= min_delta,
            "T-INV-ALIGN-PX: Center centroid ({:.1}) must sit at least \
             {:.1}px RIGHT of Start centroid ({:.1}) in a wide box — a \
             coincident centroid means align was DROPPED (the pre-P4.13 \
             defect). content={:?} W={} c={:.1} slack={:.1}",
            cc, min_delta, cs, content, w, c, w - c
        );
        prop_assert!(
            ce - cc >= min_delta,
            "T-INV-ALIGN-PX: End centroid ({:.1}) must sit at least \
             {:.1}px RIGHT of Center centroid ({:.1}). content={:?} W={} \
             c={:.1} slack={:.1}",
            ce, min_delta, cc, content, w, c, w - c
        );

        // (2) Center ≈ box midline. The content is centred, so its ink
        //     centroid is the content's own centre ≈ W/2 (symmetric glyph
        //     mass assumption holds well for these strings). Tolerance
        //     scales with the content width (a wide word's own asymmetry).
        let midline = w / 2.0;
        let center_tol = (c * 0.35).max(8.0);
        prop_assert!(
            (cc - midline).abs() <= center_tol,
            "T-INV-ALIGN-PX: Center ink centroid ({:.1}) must sit ≈ the \
             box midline ({:.1}) within ±{:.1}px. content={:?} W={} c={:.1}",
            cc, midline, center_tol, content, w, c
        );

        // (3) Sanity: Start centroid sits in the LEFT portion, End in the
        //     RIGHT portion of the box (anchors the absolute positions, not
        //     just the relative order).
        prop_assert!(
            cs < midline,
            "T-INV-ALIGN-PX: Start ink centroid ({:.1}) must be LEFT of the \
             midline ({:.1}). content={:?} W={}", cs, midline, content, w
        );
        prop_assert!(
            ce > midline,
            "T-INV-ALIGN-PX: End ink centroid ({:.1}) must be RIGHT of the \
             midline ({:.1}). content={:?} W={}", ce, midline, content, w
        );
    }
}

/// Deterministic static witness: "Save" in a 400px-wide box. The three
/// aligned centroids must spread Start < Center < End with Center ≈ 200.
/// Re-executable by hand even if the proptest config drifts. INCONCLUSIVE-
/// skips (returns early) on a font-less host.
#[test]
fn align_centroid_static_save_in_wide_box() {
    let content = "Save".to_string();
    let surface_w = 400;
    let w = surface_w as f32;

    let c = on_main({
        let content = content.clone();
        move || content_width(&content)
    });
    if c <= 1.0 {
        eprintln!("INCONCLUSIVE: font-less host (content width ~0); skipping");
        return;
    }

    let render = |align: TextAlign| {
        let content = content.clone();
        on_main(move || render_and_scan_centroid(content, align, surface_w))
    };
    let start = render(TextAlign::Start);
    let center = render(TextAlign::Center);
    let end = render(TextAlign::End);

    if start.ink_pixels == 0 || center.ink_pixels == 0 || end.ink_pixels == 0 {
        eprintln!("INCONCLUSIVE: font-less host (no ink rendered); skipping");
        return;
    }

    let cs = start.centroid_x.unwrap();
    let cc = center.centroid_x.unwrap();
    let ce = end.centroid_x.unwrap();

    assert!(
        cc - cs >= 20.0 && ce - cc >= 20.0,
        "static: 'Save' centroids must spread Start({cs:.1}) < \
         Center({cc:.1}) < End({ce:.1}) by >= 20px each in a 400px box"
    );
    assert!(
        (cc - w / 2.0).abs() <= 24.0,
        "static: 'Save' Center centroid ({cc:.1}) must sit ≈ midline (200) ±24px"
    );
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
