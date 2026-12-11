//! **phase6.3-PickersVisualControls p63-13 (lcd-display) — the BEHAVIORAL /
//! PIXEL acceptance gate the execution maker authors once `LcdDisplay` links.**
//!
//! This is the band-aid-immune downstream observable the source-presence
//! witnesses (`p63_lcd_display_public_surface.rs`,
//! `behav_p63_lcd_value_signal_drives_glyphs.rs`,
//! `p63_lcd_display_segment_map_pixel_golden.rs`) stand in for while the symbol
//! is absent. Now that `openapp_widgets::{lcd_display, LcdDisplay}` exists, the
//! gate is COMPILABLE and is the load-bearing proof:
//!
//! 1. **MockPainter op-stream gate** (real recorded geometry+paint): build
//!    `lcd_display(sig)` over a `Signal<String>` seeded `"1"`; paint into a fresh
//!    `MockPainter`; the digit `1` lights EXACTLY TWO of the seven segments
//!    (b,c). Then `sig.set("8")`, re-paint into a FRESH `MockPainter`, and the
//!    digit `8` lights ALL SEVEN. The lit / dim discrimination is on the
//!    recorded `Paint::Solid` ALPHA (lit = full, dim = the `DIM_ALPHA` ghost);
//!    the count is on the recorded `FillRrect` op-stream — never a getter on the
//!    widget. The value `Signal` drives the SHOWN glyphs through the subscribing
//!    `value.get()` read in `paint`.
//!
//! 2. **Real-Skia pixel golden** (paint correctness): render `lcd_display("8")`
//!    into a raster surface and sample the 7 segment-center pixels — all 7 lit
//!    (non-background). Render `lcd_display("1")` and assert exactly the two
//!    right-side (b,c) segment centers are lit while the other 5 are
//!    background/dim. The lit/dim decision per center pixel is read from the
//!    rasterized surface (`read_pixels` BGRA→RGBA), NOT a return value.
//!
//! ## AP#18 revert-replay (verified by the execution maker)
//!
//! - Light-all-segments-unconditionally (drop the `SEGMENT_MAP` lookup) makes
//!   `'1'` light all 7 in BOTH the op-stream (2 → 7) and the golden → re-REDs.
//! - Revert `paint()` to read a CONSTANT glyph (drop the subscribing
//!   `value.get()`) freezes the op-stream so `set("8")` no longer flips 2 → 7 →
//!   re-REDs.
//!
//! ## DO NOT delete / `#[ignore]` / weaken — this is the executable acceptance
//! gate for p63-13.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test p63_lcd_display_segment_map_pixel
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Paint;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{lcd_display, LcdDisplay};

use common::{
    new_skia_surface, on_main, paint_into_mock, render_one_frame, MockPainter, PaintCall,
};

/// The lit-vs-dim alpha threshold. The lit segments paint at the resolved
/// foreground alpha (≈255); the dim "ghost" segments at the `DIM_ALPHA` (~0.15)
/// derivation (~38). Anything at or above this is a LIT bar.
const LIT_ALPHA_FLOOR: u8 = 96;

/// Single-glyph paint bounds — one cell's worth of width, the intrinsic glyph
/// height, so all 7 segment bars of the one glyph land inside.
fn one_glyph_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 24.0,
            height: 40.0,
        },
    }
}

/// Count the LIT `FillRrect` segment bars in a paint op-stream — a bar whose
/// recorded `Paint::Solid` alpha is at/above the lit floor AND has non-zero
/// area. (The dim ghost bars are recorded too, but at low alpha.)
fn lit_segment_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| match c {
            PaintCall::FillRrect { rect, paint, .. } => {
                let area_ok = rect.size.width > 0.01 && rect.size.height > 0.01;
                let lit = matches!(paint, Paint::Solid(color) if color.a() >= LIT_ALPHA_FLOOR);
                area_ok && lit
            }
            _ => false,
        })
        .count()
}

// ─────────────────────────────────────────────────────────────────────────
// Gate 1 — MockPainter op-stream: the value Signal drives the lit-segment SET.
//          `1` → 2 lit; `set("8")` → 7 lit. The lit-count flips ONLY because
//          the subscribing `value.get()` read re-paints the new glyph through
//          SEGMENT_MAP. (AP#18: a constant-glyph paint freezes this at 2.)
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_value_signal_drives_lit_segment_count_through_op_stream() {
    let (lit_for_one, lit_for_eight) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::new(String::from("1"));
            let lcd = lcd_display(sig.clone());

            // `1` lights exactly segments b,c → 2 lit bars.
            let mock_one: MockPainter = paint_into_mock(&lcd, one_glyph_bounds());
            let lit_one = lit_segment_count(&mock_one);

            // Drive the bound signal → `8` lights all 7 segments. A FRESH
            // MockPainter so the count is the new frame's, not cumulative.
            sig.set(String::from("8"));
            let mock_eight: MockPainter = paint_into_mock(&lcd, one_glyph_bounds());
            let lit_eight = lit_segment_count(&mock_eight);

            (lit_one, lit_eight)
        })
    });

    assert_eq!(
        lit_for_one, 2,
        "the digit `1` must light EXACTLY 2 segments (b,c) — got {lit_for_one} lit FillRrect bars. \
         (SEGMENT_MAP['1'] = b,c. A light-all-unconditionally band-aid would light all 7.)"
    );
    assert_eq!(
        lit_for_eight, 7,
        "after `sig.set(\"8\")` the digit `8` must light ALL 7 segments — got {lit_for_eight}. The \
         lit-count flips 2 → 7 ONLY because `paint` reads the bound value via the SUBSCRIBING \
         `value.get()` and maps the NEW glyph through SEGMENT_MAP. (AP#18: a constant-glyph paint \
         freezes this at 2.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Gate 2 — MockPainter op-stream lit-vs-dim SET (a static value, no signal).
//          Confirms the lit/dim split is keyed on the recorded Paint, and that
//          a non-`1`/`8` glyph lights its own per-glyph segment count.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_static_glyphs_light_their_own_segment_count() {
    // `7` lights a,b,c (3); `0` lights a,b,c,d,e,f (6) — distinct counts prove
    // SEGMENT_MAP (not a flat fill) drives the lit SET.
    let lit_seven = on_main(|| {
        let lcd = LcdDisplay::new("7");
        let mock = paint_into_mock(&lcd, one_glyph_bounds());
        lit_segment_count(&mock)
    });
    let lit_zero = on_main(|| {
        let lcd = LcdDisplay::new("0");
        let mock = paint_into_mock(&lcd, one_glyph_bounds());
        lit_segment_count(&mock)
    });

    assert_eq!(
        lit_seven, 3,
        "`7` lights a,b,c → 3 lit bars; got {lit_seven}"
    );
    assert_eq!(
        lit_zero, 6,
        "`0` lights a,b,c,d,e,f → 6 lit bars; got {lit_zero}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Gate 3 — Real-Skia PIXEL golden. Render `8` → all 7 segment centers lit;
//          render `1` → exactly the b,c centers lit, the other 5 dim. The
//          lit/dim decision is read from the RASTERIZED surface (read_pixels
//          BGRA→RGBA), not a return value.
// ─────────────────────────────────────────────────────────────────────────

const SURFACE_W: u32 = 24;
const SURFACE_H: u32 = 40;

/// Read a single RGBA pixel from a Skia surface at (x, y). n32 premul = BGRA on
/// little-endian → returned as RGBA. (p4_14_painted_pixels.rs:31 idiom.)
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[2], buf[1], buf[0], buf[3]) // BGRA → RGBA
}

/// A pixel is LIT if it differs meaningfully from the opaque-white background
/// (`render_one_frame` clears to white). A dim ghost segment at ~15% alpha over
/// white is near-white; a fully-lit (default dark foreground) segment is far
/// from white.
fn is_lit_pixel(px: (u8, u8, u8, u8)) -> bool {
    let (r, g, b, _a) = px;
    // Distance from white, summed over RGB. A dark lit segment scores high; a
    // near-white dim/background pixel scores ~0.
    let dist = (255 - r as i32) + (255 - g as i32) + (255 - b as i32);
    dist > 180
}

/// The 7 segment-center pixel coordinates for a single glyph filling the
/// surface, in canonical a,b,c,d,e,f,g order. Mirrors `LcdDisplay`'s cell
/// geometry (CELL_INSET=4, GLYPH 24×40): the cell content rect is
/// (4,4)-(20,36), so width≈16, height≈32, half_h≈14. Centers:
///   a top-mid, b upper-right-mid, c lower-right-mid, d bottom-mid,
///   e lower-left-mid, f upper-left-mid, g center.
fn segment_centers() -> [(i32, i32); 7] {
    // Cell: x∈[4,20], y∈[4,36]. mid-x=12. Bars are 4px thick.
    [
        (12, 6),  // a — top horizontal
        (18, 12), // b — upper-right vertical
        (18, 28), // c — lower-right vertical
        (12, 34), // d — bottom horizontal
        (6, 28),  // e — lower-left vertical
        (6, 12),  // f — upper-left vertical
        (12, 20), // g — middle horizontal
    ]
}

#[test]
fn lcd_segment_map_pixel_golden_eight_all_lit_one_only_bc() {
    let centers = segment_centers();

    // `8` — all 7 segment centers lit.
    let eight_lit: Vec<bool> = on_main(move || {
        let lcd = LcdDisplay::new("8");
        let mut slot = Some(new_skia_surface(SURFACE_W, SURFACE_H));
        render_one_frame(&lcd, &mut slot);
        let mut surface = slot.unwrap();
        centers
            .iter()
            .map(|(x, y)| is_lit_pixel(read_pixel(&mut surface, *x, *y)))
            .collect()
    });
    assert!(
        eight_lit.iter().all(|&lit| lit),
        "`8` must light ALL 7 segment centers; got per-segment lit = {eight_lit:?} \
         (order a,b,c,d,e,f,g)"
    );

    // `1` — exactly the b,c centers lit (indices 1,2), the other 5 dim.
    let one_lit: Vec<bool> = on_main(move || {
        let lcd = LcdDisplay::new("1");
        let mut slot = Some(new_skia_surface(SURFACE_W, SURFACE_H));
        render_one_frame(&lcd, &mut slot);
        let mut surface = slot.unwrap();
        centers
            .iter()
            .map(|(x, y)| is_lit_pixel(read_pixel(&mut surface, *x, *y)))
            .collect()
    });
    let expected_one = [false, true, true, false, false, false, false];
    assert_eq!(
        one_lit.as_slice(),
        expected_one.as_slice(),
        "`1` must light EXACTLY segments b,c (indices 1,2) and leave a,d,e,f,g dim; got \
         per-segment lit = {one_lit:?} (order a,b,c,d,e,f,g). (AP#18: lighting all segments \
         unconditionally would make `1` light all 7.)"
    );
}
