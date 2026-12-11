//! INVARIANT A — per-frame DAMAGE-CORRECTNESS helper.
//!
//! The framework-wide net that protects partial-repaint correctness for any
//! widget: under engaged partial repaint the runtime clears + repaints ONLY the
//! damage region, so the raster surface PERSISTS across frames. Therefore every
//! pixel that changed between two consecutive frames MUST lie within that
//! frame's damage region — otherwise a stale (or wrongly-anchored) damage rect
//! leaves visibly-broken pixels on screen while a size-only witness stays green.
//!
//! This is exactly the blind spot the caret-x bug exploited: the blink damaged
//! a sliver at the field's LEFT padding while the caret ink toggled at its real
//! (non-zero) x, so the toggled caret pixels changed OUTSIDE the damage. The
//! `paint::damage_rect` trace carries only w/h (never x/y), so no size check
//! could catch it; `Runtime::last_damage_rects_for_test()` exposes the rects
//! WITH position, and this helper does the per-pixel containment diff.
//!
//! `width`/`height` are PHYSICAL; the damage rects are window-LOGICAL, so they
//! are multiplied by `scale` before comparison (the painter applies
//! `scale((sf, sf))` once per frame). `tol` inflates each rect by a few px to
//! absorb anti-aliasing bleed at the damage boundary.

#![allow(dead_code)]

use openapp_geo::{Point, Rect};

/// Return the FIRST pixel `(x, y, prev_rgba, cur_rgba)` that changed between
/// `prev` and `cur` yet lies OUTSIDE every (scaled, inflated) damage rect, or
/// `None` if every changed pixel is covered.
///
/// Both framebuffers are tightly-packed RGBA8 of `width * height` pixels (the
/// shape `HeadlessHarness::framebuffer_rgba` returns). `damage_rects` are the
/// window-LOGICAL clip rects from `Runtime::last_damage_rects_for_test()`.
pub fn first_change_outside_damage(
    prev: &[u8],
    cur: &[u8],
    width: u32,
    height: u32,
    scale: f32,
    damage_rects: &[Rect],
    tol: f32,
) -> Option<(u32, u32, [u8; 4], [u8; 4])> {
    assert_eq!(
        prev.len(),
        cur.len(),
        "framebuffers must be the same length"
    );
    assert_eq!(
        prev.len(),
        (width as usize) * (height as usize) * 4,
        "framebuffer length must equal width*height*4"
    );

    // Scale logical damage → physical, then grow by `tol` (inset by a negative
    // amount = outset) to absorb AA bleed at the rect boundary.
    let phys: Vec<Rect> = damage_rects
        .iter()
        .map(|r| {
            Rect::new(
                r.origin.x * scale,
                r.origin.y * scale,
                r.size.width * scale,
                r.size.height * scale,
            )
            .inset(-tol)
        })
        .collect();

    for i in (0..cur.len()).step_by(4) {
        if cur[i..i + 4] != prev[i..i + 4] {
            let pixel = i / 4;
            let x = (pixel % width as usize) as u32;
            let y = (pixel / width as usize) as u32;
            // Sample at the pixel CENTER so the half-open `Rect::contains`
            // (`>= origin`, `< origin+size`) treats edge pixels symmetrically.
            let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            if !phys.iter().any(|r| r.contains(p)) {
                let pp = [prev[i], prev[i + 1], prev[i + 2], prev[i + 3]];
                let cc = [cur[i], cur[i + 1], cur[i + 2], cur[i + 3]];
                return Some((x, y, pp, cc));
            }
        }
    }
    None
}

/// Count how many pixels changed between `prev` and `cur` (any channel). A
/// sanity gate so a witness can assert the frame actually changed SOMETHING
/// before asserting the change was contained (defeats a vacuous green where
/// nothing toggled at all).
pub fn count_changed_pixels(prev: &[u8], cur: &[u8]) -> usize {
    assert_eq!(prev.len(), cur.len());
    let mut n = 0;
    for i in (0..cur.len()).step_by(4) {
        if cur[i..i + 4] != prev[i..i + 4] {
            n += 1;
        }
    }
    n
}

/// SIGNIFICANCE-AWARE variant of [`first_change_outside_damage`] returning
/// `(count, bbox)` of the pixels whose max per-channel delta exceeds `min_delta`
/// AND that lie OUTSIDE every (scaled, inflated) damage rect.
///
/// `min_delta` filters the ~1-LSB anti-aliasing / re-clear rounding noise that
/// can ripple across a redrawn band, so the witness keys on the CARET INK
/// (a strong color flip: white pill ↔ black caret) rather than rounding dust.
/// `count > 0` ⇒ a real, visible toggle escaped the damage region — the
/// caret-x bug. `bbox` is `(min_x, min_y, max_x, max_y)` of those offenders
/// (all-zero when none), useful for asserting the offenders sit at the caret's
/// computed x.
#[allow(clippy::too_many_arguments)]
pub fn significant_changes_outside_damage(
    prev: &[u8],
    cur: &[u8],
    width: u32,
    height: u32,
    scale: f32,
    damage_rects: &[Rect],
    tol: f32,
    min_delta: u8,
) -> (usize, (u32, u32, u32, u32)) {
    assert_eq!(prev.len(), cur.len());
    let phys: Vec<Rect> = damage_rects
        .iter()
        .map(|r| {
            Rect::new(
                r.origin.x * scale,
                r.origin.y * scale,
                r.size.width * scale,
                r.size.height * scale,
            )
            .inset(-tol)
        })
        .collect();

    let mut count = 0usize;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for i in (0..cur.len()).step_by(4) {
        if cur[i..i + 4] != prev[i..i + 4] {
            let delta = (0..3)
                .map(|c| (cur[i + c] as i32 - prev[i + c] as i32).unsigned_abs())
                .max()
                .unwrap_or(0);
            if delta <= u32::from(min_delta) {
                continue;
            }
            let pixel = i / 4;
            let x = (pixel % width as usize) as u32;
            let y = (pixel / width as usize) as u32;
            let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            if !phys.iter().any(|r| r.contains(p)) {
                count += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let _ = height;
    if count == 0 {
        (0, (0, 0, 0, 0))
    } else {
        (count, (min_x, min_y, max_x, max_y))
    }
}
