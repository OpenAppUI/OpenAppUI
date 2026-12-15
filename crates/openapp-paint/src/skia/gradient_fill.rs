//! Opaque linear gradient fills of pixel-aligned rectangles, computed here
//! and written straight to the raster target.
//!
//! The general route hands the gradient to the shader pipeline, which
//! evaluates it per pixel through a chain of general stages and blends the
//! result against the destination. A linear gradient needs far less: its
//! position advances by one constant per pixel, and an opaque one replaces
//! the destination outright. This module computes each row with one
//! multiply-add per channel and copies rows that repeat.
//!
//! Only fills this module can reproduce exactly in shape are taken: every
//! stop opaque, a scale-and-translate transform, a rectangle whose device
//! edges sit on pixel boundaries, and a plain rectangular clip. Everything
//! else is declined and drawn by the general route.
//!
//! Fills whose drawing was held back (see `deferred_fill`) are written the
//! same way, straight into the surface's pixel memory.

use std::cell::RefCell;

use skia_safe::{AlphaType, Canvas, ColorType, IRect, ImageInfo, Rect};

use crate::LinearGradient;

/// How far a device edge may sit from a pixel boundary and still count as on
/// it. The general route would give such an edge pixel full coverage too.
const EDGE_SLACK: f64 = 1.0 / 1024.0;
/// Rows are produced in blocks of about this many pixels, small enough to
/// stay in cache between being computed and being written.
const BLOCK_PIXELS: usize = 1 << 16;

thread_local! {
    static ROWS: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// One colour stop with its channels in target byte order.
#[derive(Clone, Copy)]
pub(super) struct Stop {
    at: f64,
    channels: [f32; 3],
}

/// The position of the gradient across device pixels: `origin` at the centre
/// of pixel `(left, top)`, advancing by `dx` per pixel and `dy` per row.
#[derive(Clone, Copy)]
struct Field {
    origin: f64,
    dx: f64,
    dy: f64,
}

/// Where a rectangle fill lands on the target.
pub(super) enum Area {
    /// Not a fill this module takes: the general route must draw it.
    Declined,
    /// The fill covers no pixel.
    Nothing,
    /// The fill covers exactly these device pixels.
    Pixels(IRect),
}

/// The device pixels a fill of `rect` on `canvas` covers, when they are a
/// whole-pixel rectangle: a scale-and-translate transform, edges on pixel
/// boundaries, a plain rectangular clip, and a target with readable pixels.
pub(super) fn area(canvas: &Canvas, rect: Rect) -> Area {
    if !matches!(
        canvas.image_info().color_type(),
        ColorType::RGBA8888 | ColorType::BGRA8888
    ) || canvas.peek_pixels().is_none()
    {
        return Area::Declined;
    }
    let Some(whole) = device_rect(canvas, rect) else {
        return Area::Declined;
    };
    let (left, top, right, bottom) = (whole.left, whole.top, whole.right, whole.bottom);
    if canvas.is_clip_empty() || right <= left || bottom <= top {
        return Area::Nothing;
    }
    if !canvas.is_clip_rect() {
        return Area::Declined;
    }
    let Some(clip) = canvas.device_clip_bounds() else {
        return Area::Nothing;
    };
    let area = IRect::from_ltrb(
        left.max(clip.left),
        top.max(clip.top),
        right.min(clip.right),
        bottom.min(clip.bottom),
    );
    if area.is_empty() {
        Area::Nothing
    } else {
        Area::Pixels(area)
    }
}

/// The device pixels a fill of `rect` covers, as whole-pixel rectangles:
/// [`area`] where the clip is one rectangle, and one rectangle per piece of
/// the damage clip where the clip is several. `None` when this is not a
/// fill this module takes; empty when it covers no pixel.
pub(super) fn areas(canvas: &Canvas, rect: Rect, damage: &[IRect]) -> Option<Vec<IRect>> {
    match area(canvas, rect) {
        Area::Nothing => Some(Vec::new()),
        Area::Pixels(area) => Some(vec![area]),
        Area::Declined => {
            let whole = device_rect(canvas, rect)?;
            if canvas.is_clip_rect() {
                return None;
            }
            clip_pieces(canvas, whole, damage)
        }
    }
}

/// [`clip_area`] for a clip of several rectangles: its pieces.
pub(super) fn clip_areas(canvas: &Canvas, damage: &[IRect]) -> Option<Vec<IRect>> {
    if let Some(area) = clip_area(canvas) {
        return Some(vec![area]);
    }
    if canvas.is_clip_rect() || canvas.is_clip_empty() {
        return None;
    }
    let bounds = canvas.device_clip_bounds()?;
    clip_pieces(canvas, bounds, damage).filter(|pieces| !pieces.is_empty())
}

/// The clip inside `within`, as one whole-pixel rectangle per damage
/// rectangle, when it is exactly that.
///
/// `damage` holds the rectangles of the installed damage clip, so the clip
/// lies inside their union and is the union of what it leaves of each. Each
/// such part is asked of the canvas itself: a rectangle is taken, nothing is
/// skipped, and any other shape (a path clip crossing the piece) declines
/// the whole fill.
fn clip_pieces(canvas: &Canvas, within: IRect, damage: &[IRect]) -> Option<Vec<IRect>> {
    let readable = matches!(
        canvas.image_info().color_type(),
        ColorType::RGBA8888 | ColorType::BGRA8888
    ) && canvas.peek_pixels().is_some();
    if !readable || damage.is_empty() {
        return None;
    }
    let mut pieces = Vec::with_capacity(damage.len());
    for piece in damage {
        let part = IRect::from_ltrb(
            piece.left.max(within.left),
            piece.top.max(within.top),
            piece.right.min(within.right),
            piece.bottom.min(within.bottom),
        );
        if part.is_empty() {
            continue;
        }
        canvas.save();
        canvas.reset_matrix();
        canvas.clip_rect(Rect::from(part), skia_safe::ClipOp::Intersect, false);
        let left = if canvas.is_clip_empty() {
            Some(None)
        } else if canvas.is_clip_rect() {
            Some(canvas.device_clip_bounds().filter(|area| !area.is_empty()))
        } else {
            None
        };
        canvas.restore();
        match left {
            None => return None,
            Some(None) => {}
            Some(Some(area)) => pieces.push(area),
        }
    }
    Some(pieces)
}

/// The device pixels `rect` covers on `canvas` before clipping, when the
/// transform is scale and translation and every edge sits on a pixel
/// boundary. The rectangle may be empty.
pub(super) fn device_rect(canvas: &Canvas, rect: Rect) -> Option<IRect> {
    let (sx, sy, tx, ty) = placement(canvas)?;
    let edge = |local: f32, scale: f64, shift: f64| {
        let device = f64::from(local) * scale + shift;
        let snapped = device.round();
        ((device - snapped).abs() <= EDGE_SLACK && snapped.abs() < f64::from(i32::MAX / 2))
            .then_some(snapped as i32)
    };
    Some(IRect::from_ltrb(
        edge(rect.left, sx, tx)?,
        edge(rect.top, sy, ty)?,
        edge(rect.right, sx, tx)?,
        edge(rect.bottom, sy, ty)?,
    ))
}

/// Whole device pixels that a fill of `rect` with corner `radius` covers
/// in full, whatever its edges do: the pixels at least `radius` and one
/// pixel more inside every edge, within the clip. `None` when the fill is
/// not one whose inside is known (see [`area`]) or has no such pixels.
pub(super) fn inner_area(canvas: &Canvas, rect: Rect, radius: f32) -> Option<IRect> {
    let readable = matches!(
        canvas.image_info().color_type(),
        ColorType::RGBA8888 | ColorType::BGRA8888
    ) && canvas.peek_pixels().is_some();
    if !readable || !canvas.is_clip_rect() || !radius.is_finite() || radius < 0.0 {
        return None;
    }
    let (sx, sy, tx, ty) = placement(canvas)?;
    let clip = canvas.device_clip_bounds()?;
    let inset = f64::from(radius);
    let low = |local: f32, scale: f64, shift: f64| {
        ((f64::from(local) + inset) * scale + shift).ceil() + 1.0
    };
    let high = |local: f32, scale: f64, shift: f64| {
        ((f64::from(local) - inset) * scale + shift).floor() - 1.0
    };
    let edges = [
        low(rect.left, sx, tx),
        low(rect.top, sy, ty),
        high(rect.right, sx, tx),
        high(rect.bottom, sy, ty),
    ];
    if !edges
        .iter()
        .all(|edge| edge.is_finite() && edge.abs() < f64::from(i32::MAX / 2))
    {
        return None;
    }
    let area = IRect::from_ltrb(
        (edges[0] as i32).max(clip.left),
        (edges[1] as i32).max(clip.top),
        (edges[2] as i32).min(clip.right),
        (edges[3] as i32).min(clip.bottom),
    );
    (!area.is_empty()).then_some(area)
}

/// The device pixels of the whole active clip, when it is one rectangle on
/// a target with readable pixels.
pub(super) fn clip_area(canvas: &Canvas) -> Option<IRect> {
    let readable = matches!(
        canvas.image_info().color_type(),
        ColorType::RGBA8888 | ColorType::BGRA8888
    ) && canvas.peek_pixels().is_some();
    if !readable || !canvas.is_clip_rect() {
        return None;
    }
    canvas.device_clip_bounds().filter(|area| !area.is_empty())
}

/// The canvas transform as scale and translation, when it is nothing else.
fn placement(canvas: &Canvas) -> Option<(f64, f64, f64, f64)> {
    let mut m = [0.0f32; 9];
    canvas.local_to_device_as_3x3().get_9(&mut m);
    let (sx, sy, tx, ty) = (
        f64::from(m[0]),
        f64::from(m[4]),
        f64::from(m[2]),
        f64::from(m[5]),
    );
    let plain = m[1] == 0.0
        && m[3] == 0.0
        && m[6] == 0.0
        && m[7] == 0.0
        && m[8] == 1.0
        && sx > 0.0
        && sy > 0.0
        && [sx, sy, tx, ty].iter().all(|v| v.is_finite());
    plain.then_some((sx, sy, tx, ty))
}

/// An opaque gradient laid over device pixels: its stops and its position
/// at one pixel.
#[derive(Clone)]
pub(crate) struct Ramp {
    stops: Vec<Stop>,
    field: Field,
    /// The pixel `field.origin` is the position of.
    at: (i32, i32),
}

/// `gradient` as it lands on `canvas`, positioned at pixel `at`, when it is
/// one this module fills.
pub(super) fn ramp(canvas: &Canvas, gradient: &LinearGradient, at: (i32, i32)) -> Option<Ramp> {
    let stops = stops_of(gradient, canvas)?;
    let (sx, sy, tx, ty) = placement(canvas)?;
    // The gradient position of a device pixel centre. The whole-pixel part of
    // the translation is taken out before any fractional arithmetic, so the
    // same fill moved by whole pixels produces the same colours.
    let (ax, ay) = (
        f64::from(gradient.end.x) - f64::from(gradient.start.x),
        f64::from(gradient.end.y) - f64::from(gradient.start.y),
    );
    let length = ax * ax + ay * ay;
    let (whole_x, whole_y) = (tx.floor(), ty.floor());
    let local_x = ((f64::from(at.0) - whole_x) + 0.5 - (tx - whole_x)) / sx;
    let local_y = ((f64::from(at.1) - whole_y) + 0.5 - (ty - whole_y)) / sy;
    let field = Field {
        origin: ((local_x - f64::from(gradient.start.x)) * ax
            + (local_y - f64::from(gradient.start.y)) * ay)
            / length,
        dx: ax / (sx * length),
        dy: ay / (sy * length),
    };
    (field.origin.is_finite() && field.dx.is_finite() && field.dy.is_finite()).then_some(Ramp {
        stops,
        field,
        at,
    })
}

/// Write the pixels of `area` from `ramp`. `false` when the target refused
/// them, with nothing written.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn write_ramp(canvas: &Canvas, area: IRect, ramp: &Ramp) -> bool {
    let field = Field {
        origin: ramp.field.origin
            + f64::from(area.left - ramp.at.0) * ramp.field.dx
            + f64::from(area.top - ramp.at.1) * ramp.field.dy,
        ..ramp.field
    };
    let info = target_info(canvas, area.width());
    ROWS.with_borrow_mut(|rows| write(canvas, &info, area, field, &ramp.stops, rows))
}

/// The rows of `area` in the pixel memory of `surface`, for writing: one
/// slice of `area.width()` pixels per row, top to bottom. `None` when the
/// surface has no such memory or `area` is not inside it.
fn rows_of(
    surface: &mut skia_safe::Surface,
    area: IRect,
    mut each: impl FnMut(usize, &mut [u8]),
) -> bool {
    whole_of(surface, area, |bytes, row_bytes| {
        let (left, right) = (area.left as usize * 4, area.right as usize * 4);
        for (index, y) in (area.top as usize..area.bottom as usize).enumerate() {
            let start = y * row_bytes;
            each(index, &mut bytes[start + left..start + right]);
        }
    })
}

/// The pixel memory of `surface` and its row length in bytes, for writing
/// `area`. `false`, with `write` not run, when the surface has no such memory
/// of four bytes a pixel or `area` is not inside it.
fn whole_of(
    surface: &mut skia_safe::Surface,
    area: IRect,
    write: impl FnOnce(&mut [u8], usize),
) -> bool {
    let inside = area.left >= 0
        && area.top >= 0
        && area.right <= surface.width()
        && area.bottom <= surface.height()
        && !area.is_empty();
    if !inside {
        return false;
    }
    // A snapshot that shares these pixels must get its own copy first.
    surface.notify_content_will_change(skia_safe::surface::ContentChangeMode::Retain);
    let Some(mut pixels) = surface.peek_pixels() else {
        return false;
    };
    let row_bytes = pixels.row_bytes();
    if pixels.info().bytes_per_pixel() != 4 {
        return false;
    }
    let Some(bytes) = pixels.bytes_mut() else {
        return false;
    };
    write(bytes, row_bytes);
    true
}

/// Set the pixels of `area` in the memory of `surface` to `pixel`. `false`
/// when the surface has no such memory, with nothing written.
pub(super) fn store_flat(surface: &mut skia_safe::Surface, area: IRect, pixel: [u8; 4]) -> bool {
    // One row is set pixel by pixel; the rows under it are block copies of
    // it, which is several times faster than setting each one.
    let width = area.width().max(0) as usize * 4;
    let mut first: Option<usize> = None;
    whole_of(surface, area, |bytes, row_bytes| {
        let left = area.left as usize * 4;
        for y in area.top as usize..area.bottom as usize {
            let start = y * row_bytes + left;
            match first {
                None => {
                    let (pixels, _) = bytes[start..start + width].as_chunks_mut::<4>();
                    pixels.fill(pixel);
                    first = Some(start);
                }
                Some(from) => bytes.copy_within(from..from + width, start),
            }
        }
    })
}

/// Compute the pixels of `area` from `ramp` straight into the memory of
/// `surface`. `false` when the surface has no such memory, with nothing
/// written.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn store_ramp(surface: &mut skia_safe::Surface, area: IRect, ramp: &Ramp) -> bool {
    let origin = ramp.field.origin
        + f64::from(area.left - ramp.at.0) * ramp.field.dx
        + f64::from(area.top - ramp.at.1) * ramp.field.dy;
    let (dx, dy) = (ramp.field.dx, ramp.field.dy);
    if dy != 0.0 {
        return rows_of(surface, area, |index, out| {
            row(out, origin + index as f64 * dy, dx, &ramp.stops);
        });
    }
    // Every row is the same: compute it once and copy it down.
    ROWS.with_borrow_mut(|first| {
        first.resize(area.width() as usize * 4, 0);
        row(first, origin, dx, &ramp.stops);
        rows_of(surface, area, |_, out| out.copy_from_slice(first))
    })
}

/// Write one opaque colour to exactly the device pixels `area`, which lie
/// inside the clip (a piece from [`areas`] or [`clip_areas`]).
pub(super) fn write_flat(canvas: &Canvas, area: IRect, color: crate::Color) {
    canvas.save();
    canvas.reset_matrix();
    canvas.clip_rect(Rect::from(area), skia_safe::ClipOp::Intersect, false);
    canvas.clear(skia_safe::Color::from_argb(
        255,
        color.r(),
        color.g(),
        color.b(),
    ));
    canvas.restore();
}

/// The target's bytes for one opaque colour.
pub(super) fn pixel(canvas: &Canvas, color: crate::Color) -> [u8; 4] {
    if canvas.image_info().color_type() == ColorType::BGRA8888 {
        [color.b(), color.g(), color.r(), 255]
    } else {
        [color.r(), color.g(), color.b(), 255]
    }
}

/// The stops in target byte order, when the gradient and the target are ones
/// this module fills.
fn stops_of(gradient: &LinearGradient, canvas: &Canvas) -> Option<Vec<Stop>> {
    let swap = match canvas.image_info().color_type() {
        ColorType::RGBA8888 => false,
        ColorType::BGRA8888 => true,
        _ => return None,
    };
    let finite = [
        gradient.start.x,
        gradient.start.y,
        gradient.end.x,
        gradient.end.y,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finite || gradient.start == gradient.end || gradient.stops.len() < 2 {
        return None;
    }
    let mut last = f32::NEG_INFINITY;
    let mut stops = Vec::with_capacity(gradient.stops.len());
    for (at, color) in &gradient.stops {
        if color.a() != 255 || !(0.0..=1.0).contains(at) || *at < last {
            return None;
        }
        last = *at;
        let (r, g, b) = (
            f32::from(color.r()),
            f32::from(color.g()),
            f32::from(color.b()),
        );
        stops.push(Stop {
            at: f64::from(*at),
            channels: if swap { [b, g, r] } else { [r, g, b] },
        });
    }
    Some(stops)
}

fn target_info(canvas: &Canvas, width: i32) -> ImageInfo {
    let target = canvas.image_info();
    ImageInfo::new(
        (width, 1),
        target.color_type(),
        AlphaType::Premul,
        target.color_space(),
    )
}

/// Compute the rows of `area` block by block and write each block.
fn write(
    canvas: &Canvas,
    info: &ImageInfo,
    area: IRect,
    field: Field,
    stops: &[Stop],
    rows: &mut Vec<u8>,
) -> bool {
    let width = area.width() as usize;
    let height = area.height() as usize;
    let row_bytes = width * 4;
    let block = (BLOCK_PIXELS / width).clamp(1, height);
    rows.resize(row_bytes * block, 0);
    let info_of = |count: usize| info.with_dimensions((width as i32, count as i32));

    if field.dy == 0.0 {
        // Every row is the same: compute one, repeat it through the block,
        // and write the block down the area.
        let (first, rest) = rows.split_at_mut(row_bytes);
        row(first, field.origin, field.dx, stops);
        for copy in rest.chunks_exact_mut(row_bytes) {
            copy.copy_from_slice(first);
        }
    }
    let mut done = 0;
    while done < height {
        let count = block.min(height - done);
        if field.dy != 0.0 {
            for (index, out) in rows.chunks_exact_mut(row_bytes).take(count).enumerate() {
                let start = field.origin + (done + index) as f64 * field.dy;
                row(out, start, field.dx, stops);
            }
        }
        let wrote = canvas.write_pixels(
            &info_of(count),
            &rows[..row_bytes * count],
            row_bytes,
            (area.left, area.top + done as i32),
        );
        if !wrote {
            // Nothing has been written when the very first block is refused,
            // and the general route can still take the whole fill.
            assert!(done == 0, "gradient fill: target refused a later block");
            return false;
        }
        done += count;
    }
    true
}

/// One row of pixels whose gradient position starts at `start` and advances
/// by `step` per pixel.
fn row(out: &mut [u8], start: f64, step: f64, stops: &[Stop]) {
    let count = out.len() / 4;
    if step < 0.0 {
        // Compute the mirrored row, then mirror the pixels.
        row(out, start + (count - 1) as f64 * step, -step, stops);
        let (pixels, _) = out.as_chunks_mut::<4>();
        pixels.reverse();
        return;
    }
    let (pixels, _) = out.as_chunks_mut::<4>();
    let flat = |pixels: &mut [[u8; 4]], stop: &Stop| {
        let [a, b, c] = stop.channels;
        pixels.fill([a as u8, b as u8, c as u8, 255]);
    };
    if step == 0.0 {
        pixels.fill(color_at(start, stops));
        return;
    }
    // The first pixel at or past position `at`.
    let reach = |at: f64| (((at - start) / step).ceil().max(0.0) as usize).min(count);
    let (first, last) = (&stops[0], &stops[stops.len() - 1]);
    let mut from = reach(first.at);
    flat(&mut pixels[..from], first);
    for pair in stops.windows(2) {
        let to = reach(pair[1].at).max(from);
        if to > from {
            span(
                &mut pixels[from..to],
                start + from as f64 * step,
                step,
                pair,
            );
        }
        from = to;
    }
    flat(&mut pixels[from..], last);
}

/// The colour at one gradient position.
fn color_at(at: f64, stops: &[Stop]) -> [u8; 4] {
    let (first, last) = (&stops[0], &stops[stops.len() - 1]);
    let whole = |stop: &Stop| {
        let [a, b, c] = stop.channels;
        [a as u8, b as u8, c as u8, 255]
    };
    if at < first.at {
        return whole(first);
    }
    let Some(pair) = stops.windows(2).find(|pair| at < pair[1].at) else {
        return whole(last);
    };
    let mut pixel = [[0u8; 4]];
    span(&mut pixel, at, 0.0, pair);
    pixel[0]
}

/// Pixels that all lie between the two stops of `pair`: the first at
/// position `start`, each next one `step` further.
fn span(pixels: &mut [[u8; 4]], start: f64, step: f64, pair: &[Stop]) {
    let (low, high) = (&pair[0], &pair[1]);
    let width = high.at - low.at;
    let along = ((start - low.at) / width) as f32;
    let advance = (step / width) as f32;
    let [a0, b0, c0] = low.channels;
    let [a1, b1, c1] = high.channels;
    let (da, db, dc) = (a1 - a0, b1 - b0, c1 - c0);
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let u = (along + index as f32 * advance).clamp(0.0, 1.0);
        *pixel = [
            (a0 + da * u + 0.5) as u8,
            (b0 + db * u + 0.5) as u8,
            (c0 + dc * u + 0.5) as u8,
            255,
        ];
    }
}

#[cfg(test)]
#[path = "gradient_fill_tests.rs"]
mod tests;
