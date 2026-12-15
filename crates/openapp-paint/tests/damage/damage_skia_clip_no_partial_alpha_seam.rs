//! **Caret/hover 1px-seam RED witness** — the damage-clip applied by
//! `Painter::clip_to_damage_rects` must NOT leave a partial-alpha
//! boundary pixel when the damage rect has a FRACTIONAL device edge.
//!
//! # The defect this witness pins
//!
//! Damage rects arrive in fractional LOGICAL coordinates (e.g. a caret
//! sliver `h = 28.79998`). Under engaged partial repaint the runtime
//! does `painter.save() → clip_to_damage_rects(rects) → … paint …`.
//! Pre-fix `clip_to_damage_rects` called
//! `canvas.clip_path(&path, ClipOp::Intersect, Some(true))` — the
//! `Some(true)` is `doAntiAlias`. On a FRACTIONAL device edge an
//! anti-aliased clip produces a partial-coverage boundary row/column:
//! a fill drawn under that clip is composited at sub-1.0 alpha against
//! whatever was already there. Against the retained (un-repainted)
//! previous-frame pixels that AA boundary reads as a faint 1px hairline
//! — the caret / hover "seam" the user sees in dark mode.
//!
//! # The mechanism the fix greens on
//!
//! `clip_to_damage_rects` now (a) reads the device scale from the
//! canvas matrix, (b) snaps each rect's edges OUT to whole device
//! pixels (floor the min edge, ceil the max edge in device space,
//! rebuilt in logical space), and (c) applies the clip with
//! `Some(false)` (hard, non-AA). With integer device edges the clip is
//! exact and no partial-alpha boundary pixel exists.
//!
//! # Band-aid-immune observable (read_pixels)
//!
//! The test pre-fills the surface with one OPAQUE color, forces a
//! fractional device edge (canvas `scale(1.5, 1.5)` + a fractional-
//! height logical rect), then through the PRODUCTION
//! `clip_to_damage_rects` clips and fills a SECOND opaque color, and
//! reads the framebuffer back. It scans the device rows/columns
//! straddling the clip boundary and asserts EVERY pixel is one of the
//! two PURE opaque colors — never an in-between blend. A blended pixel
//! (a channel value strictly between the two pure values) is the
//! partial-alpha seam and fails the test.
//!
//! Pre-fix (AA clip on the fractional edge) the boundary device row
//! carries a blended pixel → RED. Post-fix (snapped + hard clip) the
//! boundary is exact → GREEN. AP#18: reverting `Some(false)` →
//! `Some(true)` (or dropping the device-pixel snap) re-introduces the
//! blended boundary pixel → re-RED.
//!
//! DO NOT delete / DO NOT `#[ignore]`.

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

const W: i32 = 200;
const H: i32 = 200;

/// The two PURE opaque colors. The background is filled first
/// (everywhere), then the clipped fill paints the foreground inside the
/// damage clip. The single varying channel is RED:
/// background R = 0x20, foreground R = 0xE0. Any boundary pixel whose R
/// is strictly between these (after accounting for a small tolerance)
/// is a partial-alpha blend — the seam.
const BG_R: u8 = 0x20;
const FG_R: u8 = 0xE0;

/// Render: pre-fill opaque BG everywhere, apply a 1.5x device scale,
/// clip to one fractional-edge logical damage rect via the production
/// `clip_to_damage_rects`, fill opaque FG, read back RGBA8.
fn render() -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);

    // (1) Opaque background EVERYWHERE — the "retained previous frame"
    // pixels the AA seam would blend against. Filled at the identity
    // device transform so it covers the whole device surface.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: W as f32,
                height: H as f32,
            },
        },
        &Paint::Solid(Color::rgb(BG_R, 0x20, 0x20)),
    );

    // (2) Force a fractional DEVICE edge: a 1.5x device scale means a
    // logical edge at e.g. y = 19.19998 maps to device y = 28.79997 —
    // a fractional device row. This is the caret-sliver scenario.
    painter.save();
    painter.scale(1.5, 1.5);

    // A damage rect whose logical edges, times 1.5, are NOT integer
    // device pixels. width/height chosen so device extents are
    // fractional: 20.0 .. 60.4 logical → 30.0 .. 90.6 device (bottom
    // edge fractional); 13.13 .. 80.0 logical → 19.695 .. 120.0 device
    // (top edge fractional).
    let damage = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(13.13, 12.79),
        size: Size {
            width: 60.4,
            height: 60.41,
        },
    };
    painter.clip_to_damage_rects(&[damage]);

    // (3) Opaque foreground inside the clip — a big rect that more than
    // covers the damage region (its own edges are irrelevant; the CLIP
    // shape decides the painted boundary).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 200.0,
            },
        },
        &Paint::Solid(Color::rgb(FG_R, 0x20, 0x20)),
    );

    painter.restore();

    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let read_ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(read_ok, "surface readback must succeed");
    rgba
}

/// Read the RED channel of pixel (x, y) from an RGBA8 buffer.
fn red(buf: &[u8], x: usize, y: usize) -> u8 {
    let off = (y * (W as usize) + x) * 4;
    buf[off]
}

#[test]
fn damage_clip_leaves_no_partial_alpha_boundary_pixel() {
    let buf = render();

    // Every device pixel must be EITHER the pure background R (0x20) or
    // the pure foreground R (0xE0) — never a blend in between. A
    // fractional-edge AA clip produces boundary pixels at intermediate
    // R values (partial coverage compositing FG over BG). The hard,
    // device-snapped clip leaves only the two pure values.
    //
    // Tolerance: ±2 around each pure value absorbs Skia's
    // premul→unpremul readback rounding without admitting a real blend
    // (the AA seam sits well inside the [0x22, 0xDE] forbidden band).
    let lo_ok = |r: u8| r <= BG_R.saturating_add(2);
    let hi_ok = |r: u8| r >= FG_R.saturating_sub(2);

    let mut blended: Vec<(usize, usize, u8)> = Vec::new();
    for y in 0..(H as usize) {
        for x in 0..(W as usize) {
            let r = red(&buf, x, y);
            if !lo_ok(r) && !hi_ok(r) {
                blended.push((x, y, r));
            }
        }
    }

    assert!(
        blended.is_empty(),
        "found {} partial-alpha boundary pixel(s) (R strictly between \
         pure BG 0x{:02X} and pure FG 0x{:02X}) — the caret/hover 1px \
         seam. The damage clip must snap to whole device pixels and use \
         a HARD (non-AA) clip so a fractional-edge damage rect leaves no \
         blended boundary row/col. First offenders: {:?}",
        blended.len(),
        BG_R,
        FG_R,
        &blended[..blended.len().min(8)]
    );

    // Sanity: the clip actually painted SOMETHING (≥1 pure-FG pixel) and
    // left SOMETHING (≥1 pure-BG pixel) — guards against a degenerate
    // all-one-color buffer trivially satisfying the no-blend assertion.
    let any_fg = (0..(H as usize)).any(|y| (0..(W as usize)).any(|x| hi_ok(red(&buf, x, y))));
    let any_bg = (0..(H as usize)).any(|y| (0..(W as usize)).any(|x| lo_ok(red(&buf, x, y))));
    assert!(any_fg, "clip must paint ≥1 foreground pixel (setup sanity)");
    assert!(any_bg, "clip must leave ≥1 background pixel (setup sanity)");
}
