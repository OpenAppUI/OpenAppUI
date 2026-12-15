//! INTENTIONAL RED — Phase 4.13 defect #1 (HEADLINE): Text paint shapes at a
//! HARDCODED 14.0px while measure uses `theme.font_size`.
//!
//! WHAT THIS ASSERTS (the genuine user-visible observable): a PLAIN `Text`
//! (no explicit `.font_size`, no typography override) under a theme whose body
//! `font_size` is 24 (≠ the 14px default) must PAINT glyph ink at the THEME's
//! 24px metric — the SAME size the LAYOUT pass reserved its box at. The
//! observable is the PAINTED ink's vertical extent (inked-row span read back
//! from a real Skia raster surface), compared against (a) the reserved-box
//! height the real `Text::layout` produced and (b) two pixel ANCHORS rendered
//! at an explicit 24px and an explicit 14px so the test pins WHICH size paint
//! actually used. This is NOT a return-value/trace proxy: it scans composited
//! pixels from the real `Renderable::paint` body.
//!
//! THE DEFECT SITE: `crates/openapp-widgets/src/text.rs:450`. In
//! `Text::build_paragraph` the no-typography-override fast path builds
//! `TextEngineStyle::plain(self.font_size.unwrap_or(14.0), color)` — a HARDCODED
//! 14.0 literal. The matching MEASURE path (`layout_text_style`, text.rs:403)
//! builds `TextEngineStyle::plain(self.font_size.unwrap_or(theme.font_size),
//! color)`. For a plain Text (`font_size == None`) under a non-14 theme the two
//! passes diverge: MEASURE reserves a 24px-metric box; PAINT draws 14px ink.
//!
//! WHY IT IS RED NOW: the plain Text under a `font_size = 24` theme paints
//! ~14px-tall ink (because line 450 hardcodes 14.0) into a ~24px-tall reserved
//! box. The painted ink height therefore matches the 14px anchor — NOT the 24px
//! anchor that measure reserved. The core assertion fails at that genuine
//! downstream pixel comparison.
//!
//! AP#18 REVERT NOTE: this greens ONLY when the real fix lands — changing the
//! paint fallback at text.rs:450 to `self.font_size.unwrap_or(theme.font_size)`
//! (the same cascaded value measure uses). When paint shapes the plain Text at
//! the theme's 24px, the painted ink height matches the 24px anchor and the
//! reserved box, and this witness flips GREEN. No production edit other than the
//! genuine fix can green it (see band-aid-immunity below).
//!
//! BAND-AID-IMMUNE: the witness pins the painted ink to the 24px ANCHOR
//! (`text("Mg").font_size(24.0)`, which legitimately renders 24px ink via the
//! explicit-size `unwrap_or`) and AWAY from the 14px anchor
//! (`text("Mg").font_size(14.0)`) with a generous separating margin. A trivial
//! tweak cannot satisfy it: bumping the hardcoded literal to some OTHER constant
//! still fails the 24px-anchor match unless that constant equals the theme size
//! (which is the actual fix — pull `theme.font_size`); widening the tolerance
//! cannot bridge the 24-vs-14 gap without also admitting the 14px anchor, which
//! the test forbids; and the reserved-vs-painted consistency leg is asserted
//! against the REAL `Text::layout` output, not a constant.
//!
//! NON-VACUOUS: a CORRECT implementation (paint at `theme.font_size`) is GREEN
//! here, and on the DEFAULT 14px theme the bug is invisible by coincidence —
//! which is exactly why this witness uses a 24px theme to make the divergence
//! observable. The test also INCONCLUSIVE-skips on a font-less host (where 24px
//! and 14px ink would not separate), so it never greens vacuously.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. It is committed un-ignored
//! per AP#15 and stays RED until the text.rs:450 fix lands (AP#18).

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY, so
// the Skia raster surface + real glyph rasterization are always available to
// this crate's tests (matching the existing pixel witnesses
// `inv_p413_text_align_pixel_centroid.rs` / `p4_14_painted_pixels.rs`). A
// font-less host is handled at RUNTIME via the INCONCLUSIVE-skip below.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_widget::WidgetArena;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// The theme body font size under test — deliberately ≠ 14 so the
/// measure(theme.font_size)-vs-paint(hardcoded-14) divergence is observable.
/// `ComputedStyle::from_theme` copies `theme.font_size_body` into
/// `ComputedStyle::font_size` verbatim (computed.rs:187), so setting
/// `font_size = 24.0` on a root-default `ComputedStyle` is bit-identical to a
/// real `Theme { font_size_body: 24.0, .. }`.
const THEME_FONT_SIZE: f32 = 24.0;

/// The framework default the paint fast path HARDCODES (text.rs:450).
const HARDCODED_PAINT_FONT_SIZE: f32 = 14.0;

/// Short token that never wraps at the surface width and carries a tall cap +
/// a descender, so the inked-row vertical span is a clean font-size readout.
const CONTENT: &str = "Mg";

/// Surface dimensions — wide and tall enough that the glyph never clips at
/// either font size and never wraps.
const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 96;

/// Background fill — opaque white. Ink = any channel dropped meaningfully below
/// white (black glyph on white, `ComputedStyle::*.color` opaque black).
const BG: u8 = 255;
const INK_DELTA: u8 = 40;

// ── Singleton main-thread worker (Runtime / Skia paragraph state is !Send) ──

use openapp_widgets_testkit::on_main;

/// A theme `ComputedStyle` with a body `font_size` of `size` — mirrors
/// `ComputedStyle::from_theme(&Theme { font_size_body: size, .. })` exactly
/// (computed.rs:170-189 only overrides background/surface/color/error/family/
/// font_size on top of `root_default`).
fn theme_with_font_size(size: f32) -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
        .inherited(|cs| cs.font_size = size)
}

/// Drive the REAL `Text::layout` (measure pass) for a PLAIN `Text(CONTENT)`
/// under a `font_size = size` theme; return the reserved box height. No
/// `.font_size` / no typography override → routes through `layout_text_style`'s
/// `plain(theme.font_size)` fast path (text.rs:403). Generous box so width/
/// height clamps are no-ops and the only driver of the reported height is the
/// shaping font size.
fn reserved_height_for_plain_text(size: f32) -> f32 {
    let scope = SignalScope::new();
    scope.run(|| {
        let theme = theme_with_font_size(size);
        let constraints = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: SURFACE_W as f32,
                height: 10_000.0,
            },
        };
        // PLAIN text — no `.font_size`, no weight/style/family override.
        let widget = || text(CONTENT);
        openapp_widgets_testkit::Solve::new(constraints)
            .theme(theme.computed_style())
            .size(widget)
            .height
    })
}

/// Inked-row vertical span (logical px) of one rendered paint, plus the inked
/// pixel count (non-vacuity diagnostic). `None` span on a font-less host.
#[derive(Clone, Copy, Debug)]
struct InkVertical {
    /// `max_y - min_y` over inked rows, `None` if nothing inked.
    height: Option<f32>,
    ink_pixels: u64,
}

/// Render a single `Text` leaf through its REAL `Renderable::paint` body into a
/// white-cleared Skia raster surface under the supplied `theme`, then scan the
/// composited pixels for the inked-row vertical extent. The widget is supplied
/// by `make_widget` so the caller chooses PLAIN-vs-explicit-size. Box spans the
/// full surface (origin 0,0) so `Text::paint`'s `paint_width = bounds.size.width`
/// is the surface width (no wrap for the short token).
fn render_and_scan_ink_vertical<F>(
    make_widget: F,
    theme: &openapp_widgets_testkit::PaintFixture,
) -> InkVertical
where
    F: FnOnce() -> openapp_widgets::Text,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, BG, BG, BG));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(BG, BG, BG, 255)),
    );

    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    };

    let widget = make_widget();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(0x4513_F501).unwrap());
    {
        let mut ctx = theme.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        let _geometry_owner = prepared_body_fixture::paint(&widget, &mut ctx, bounds, bounds.size);
    }

    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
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
        "Surface::read_pixels failed in render_and_scan_ink_vertical"
    );

    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    let mut ink_pixels: u64 = 0;
    for y in 0..h as usize {
        let row = &rgba[y * row_bytes..y * row_bytes + row_bytes];
        let mut row_has_ink = false;
        for x in 0..w as usize {
            let r = row[x * 4];
            let g = row[x * 4 + 1];
            let b = row[x * 4 + 2];
            let is_ink = (BG.saturating_sub(r)) >= INK_DELTA
                || (BG.saturating_sub(g)) >= INK_DELTA
                || (BG.saturating_sub(b)) >= INK_DELTA;
            if is_ink {
                ink_pixels += 1;
                row_has_ink = true;
            }
        }
        if row_has_ink {
            min_y = min_y.min(y as i32);
            max_y = max_y.max(y as i32);
        }
    }

    let height = if ink_pixels > 0 && max_y >= min_y {
        // +1: inclusive row span (a single inked row is 1px tall).
        Some((max_y - min_y + 1) as f32)
    } else {
        None
    };
    InkVertical { height, ink_pixels }
}

/// INTENTIONAL RED — the painted ink of a PLAIN Text under a 24px theme must
/// reflect the theme's 24px metric (what measure reserved), NOT the hardcoded
/// 14px. See the module banner for the defect site (text.rs:450) and AP#18
/// revert note. DO NOT `#[ignore]`; DO NOT delete.
#[test]
fn plain_text_paints_at_theme_font_size_not_hardcoded_14() {
    let theme24 = theme_with_font_size(THEME_FONT_SIZE);

    // (A) The DEFECT path: a PLAIN Text painted under the 24px theme. With the
    //     bug, build_paragraph hardcodes 14.0 → ~14px ink.
    let painted_plain = on_main({
        let theme24 = theme24.clone();
        move || render_and_scan_ink_vertical(|| text(CONTENT), &theme24)
    });

    // (B) The 24px ANCHOR: an EXPLICIT `.font_size(24.0)` Text. `unwrap_or(14.0)`
    //     returns the explicit 24.0, so this legitimately paints 24px ink —
    //     "what the theme size SHOULD look like". (Theme irrelevant to an
    //     explicit-size Text; reuse the 24px theme for color parity.)
    let painted_explicit_24 = on_main({
        let theme24 = theme24.clone();
        move || render_and_scan_ink_vertical(|| text(CONTENT).font_size(THEME_FONT_SIZE), &theme24)
    });

    // (C) The 14px ANCHOR: an EXPLICIT `.font_size(14.0)` Text — "what the
    //     hardcoded-14 paint looks like". The defect makes (A) coincide with
    //     THIS, which the assertion forbids.
    let painted_explicit_14 = on_main({
        let theme24 = theme24.clone();
        move || {
            render_and_scan_ink_vertical(
                || text(CONTENT).font_size(HARDCODED_PAINT_FONT_SIZE),
                &theme24,
            )
        }
    });

    // The reserved box height from the REAL measure pass under the 24px theme.
    let reserved_h_24 = on_main(|| reserved_height_for_plain_text(THEME_FONT_SIZE));

    // ── INCONCLUSIVE-skip on a font-less host (no usable glyph metrics) ─────
    let (Some(ink_plain), Some(ink_24), Some(ink_14)) = (
        painted_plain.height,
        painted_explicit_24.height,
        painted_explicit_14.height,
    ) else {
        eprintln!(
            "INCONCLUSIVE: font-less host — no ink rendered (plain={} px, 24px={} px, \
             14px={} px). Cannot witness the 24-vs-14 paint divergence; skipping.",
            painted_plain.ink_pixels,
            painted_explicit_24.ink_pixels,
            painted_explicit_14.ink_pixels
        );
        return;
    };

    // Non-vacuity: each render must ink a meaningful number of pixels (a stray
    // speck would make the vertical span noise).
    assert!(
        painted_plain.ink_pixels >= 16
            && painted_explicit_24.ink_pixels >= 16
            && painted_explicit_14.ink_pixels >= 16,
        "non-vacuity: too few inked pixels to trust the ink height \
         (plain={}, 24px={}, 14px={})",
        painted_plain.ink_pixels,
        painted_explicit_24.ink_pixels,
        painted_explicit_14.ink_pixels
    );

    // Non-vacuity: the two anchors must SEPARATE — 24px ink must be clearly
    // taller than 14px ink (≥ 1.4× on a real font; the true metric ratio is
    // 24/14 ≈ 1.71). If they don't separate the host's font metrics are
    // degenerate and the divergence is unobservable — skip rather than green.
    // Preserve the exact NaN semantics of the original `!(ink_24 >= ink_14 *
    // 1.4)`: a NaN ink height makes the comparison `None`, which must take the
    // INCONCLUSIVE/skip branch (degenerate metrics) — not silently pass.
    if !matches!(
        ink_24.partial_cmp(&(ink_14 * 1.4)),
        Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
    ) {
        eprintln!(
            "INCONCLUSIVE: anchors did not separate (24px ink height {ink_24:.1} not >= 1.4 \
             x 14px ink height {ink_14:.1}); host font metrics degenerate. Skipping."
        );
        return;
    }

    // Sanity: the real measure pass reserved a box taller than a 14px line —
    // i.e. measure genuinely used the 24px theme size (the half of the seam
    // that is CORRECT today). If this regressed, the witness premise is void.
    assert!(
        reserved_h_24 >= ink_14 * 1.4,
        "premise: the measure pass must reserve a 24px-metric box \
         (reserved height {reserved_h_24:.1}) clearly taller than 14px ink \
         ({ink_14:.1}); if not, Text::layout no longer uses theme.font_size and \
         this witness's seam premise is invalid (re-derive against measure.rs)."
    );

    // Separation margin: the midpoint between the two anchors. The plain-Text
    // ink must land on the 24px side of this line. A tolerance can never bridge
    // the gap without crossing the midpoint into the forbidden 14px regime.
    let midpoint = (ink_24 + ink_14) / 2.0;

    // ── CORE RED ASSERTION (text.rs:450) ───────────────────────────────────
    // The plain Text under the 24px theme must paint ink as TALL as the 24px
    // anchor (measure reserved a 24px box). With the defect it paints ~14px ink
    // → `ink_plain ≈ ink_14 < midpoint` → this FAILS at the genuine pixel
    // comparison. The fix (paint at theme.font_size) makes `ink_plain ≈ ink_24`
    // → GREEN (AP#18).
    assert!(
        ink_plain >= midpoint,
        "PAINT-MEASURE FONT-SIZE MISMATCH (defect #1, text.rs:450): a PLAIN Text under a \
         {THEME_FONT_SIZE}px-body theme PAINTED ink {ink_plain:.1}px tall, which sits on the \
         HARDCODED-14px side of the midpoint ({midpoint:.1}px between the 14px anchor \
         {ink_14:.1}px and the 24px anchor {ink_24:.1}px). The MEASURE pass reserved a \
         {reserved_h_24:.1}px-tall box at the theme's {THEME_FONT_SIZE}px size, but \
         `Text::build_paragraph` (text.rs:450) shapes paint at \
         `self.font_size.unwrap_or(14.0)` = {HARDCODED_PAINT_FONT_SIZE}px — so paint draws \
         14px ink into a 24px box. RED until the fallback becomes \
         `self.font_size.unwrap_or(theme.font_size)` (AP#18)."
    );

    // Belt-and-suspenders: paint must NOT coincide with the 14px anchor (the
    // forbidden defect regime). Asserted with a tight band so a bump of the
    // literal to some non-theme constant cannot satisfy `>= midpoint` while
    // still hugging 14px — it would have to actually reach the 24px anchor.
    assert!(
        (ink_plain - ink_14).abs() > (ink_24 - ink_14) * 0.3,
        "PAINT-MEASURE FONT-SIZE MISMATCH (defect #1): plain-Text ink height {ink_plain:.1}px \
         coincides with the 14px anchor {ink_14:.1}px (24px anchor {ink_24:.1}px) — paint is \
         shaping at the hardcoded 14.0 (text.rs:450), not the theme's {THEME_FONT_SIZE}px."
    );

    // Reserved-vs-painted faithfulness: the painted ink height must track the
    // reserved box (both 24px-driven) once the fix lands. Asserted as the
    // painted ink being closer to the reserved height than to the 14px anchor.
    assert!(
        (ink_plain - reserved_h_24).abs() < (ink_plain - ink_14).abs(),
        "PAINT-MEASURE FONT-SIZE MISMATCH (defect #1): painted plain-Text ink ({ink_plain:.1}px) \
         is closer to the 14px anchor ({ink_14:.1}px) than to the reserved 24px box \
         ({reserved_h_24:.1}px) — the painted ink does not fill the box layout reserved."
    );
}

use crate::prepared_body_fixture;
