//! SEAM — Cross-frame OFF-DAMAGE retention through the production
//! clear/clip + present-swizzle path under PARTIAL-REPAINT-ENGAGED.
//!
//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ BANNER — WHAT THIS IS / WHAT IT IS NOT (read before editing)       ║
//! ╠══════════════════════════════════════════════════════════════════╣
//! ║ EXPECTED AT HEAD: **RED** (failing, for the right reason).         ║
//! ║ This is a BUG-PINNING witness. The first witness                  ║
//! ║ (`first_frame_off_damage_region_presents_background_not_black`)   ║
//! ║ FAILS at HEAD because the partial-repaint clear gate leaves the   ║
//! ║ off-damage region of a fresh/just-allocated surface at            ║
//! ║ transparent-black (0,0,0,0), and the production present swizzle   ║
//! ║ `(R<<16)|(G<<8)|B` (alpha dropped) turns that into the opaque     ║
//! ║ u32 `0x000000` = the on-screen black the user reported. It GREENS ║
//! ║ once the fix ensures a freshly-allocated surface's entire canvas  ║
//! ║ carries the clear color before partial-repaint frames begin       ║
//! ║ deferring the clear to the damage clip.                            ║
//! ║                                                                    ║
//! ║ The second witness                                                ║
//! ║ (`cross_frame_off_damage_region_retains_prior_presented_bytes`)   ║
//! ║ is a CHARACTERIZATION / retention test: frame 1 full-repaints,    ║
//! ║ frame 2 partial-repaints one leaf; the OFF-damage region of the   ║
//! ║ frame-2 presented buffer MUST byte-equal frame 1's presented bg.  ║
//! ║ This is GREEN at HEAD *iff* frame 1 actually painted the whole    ║
//! ║ surface (it does — frame 1 is a full repaint), and proves the     ║
//! ║ present carries the full retained surface, not a stale            ║
//! ║ back-buffer. It is the band-aid tripwire: any "fix" that greens   ║
//! ║ witness #1 by zeroing/short-circuiting retention trips #2.        ║
//! ╠══════════════════════════════════════════════════════════════════╣
//! ║ HONEST HEADLESS-FEASIBILITY CAVEAT (no-false-green):              ║
//! ║ These tests do NOT and CANNOT reproduce the on-screen VISUAL      ║
//! ║ black. The workflow harness is headless (no GPU / window          ║
//! ║ session). What is pinned here is the *mechanism*:                  ║
//! ║   (a) the production cross-frame surface RETENTION (one surface   ║
//! ║       carried across two frames — the real `WindowPainterState`   ║
//! ║       carry-forward, NOT a hand-cleared `surfaces::raster`),       ║
//! ║   (b) the production deferred-clear gate under                     ║
//! ║       `partial_repaint_engaged()` (whole-canvas clear SUPPRESSED  ║
//! ║       in `begin_frame_into`; clear restricted to the damage clip  ║
//! ║       via `clip_to_damage_rects` + `clear_active_clip` — both     ║
//! ║       driven here through the REAL `Painter` trait overrides),     ║
//! ║   (c) the production present SWIZZLE (`(R<<16)|(G<<8)|B`, alpha    ║
//! ║       dropped) that converts a transparent-black surface region   ║
//! ║       into opaque `0x000000`.                                      ║
//! ║                                                                    ║
//! ║ TWO layers remain a genuine real-window / integration gate and    ║
//! ║ are NOT faked here:                                                ║
//! ║   1. The literal production present is a softbuffer                ║
//! ║      `Buffer<'_, D, W>` consumed by a `PresentFn` closure with     ║
//! ║      `is_test_mode == false` (`begin_frame_into`,                  ║
//! ║      painter.rs:866; `end_frame` swizzle+present, painter.rs:791). ║
//! ║      That closure path is unreachable headlessly without booting   ║
//! ║      winit; the swizzle helper `blit::surface_to_u32_slice` is     ║
//! ║      `pub(crate)`. Per the established house idiom                 ║
//! ║      (`tests/seam_skia_to_softbuffer.rs`) we replicate the         ║
//! ║      documented swizzle inline and drive the REAL surface          ║
//! ║      clear/clip code — but the `Buffer`/`CALayer`-contents present ║
//! ║      itself is the integration seam.                               ║
//! ║   2. Whether softbuffer's macOS CoreGraphics back-buffer           ║
//! ║      aliases / returns a freshly-zeroed buffer (`age()==0`,        ║
//! ║      SECONDARY amplifier, painter.rs:941-946 `buffer.len()==       ║
//! ║      src.len()` copy gate) needs a live GPU/window session — the   ║
//! ║      `#[ignore]`'d release-binary e2e                              ║
//! ║      (`seam_temporal_first_frame_matches_steady_state`) covers     ║
//! ║      that and must be upgraded to read the PRESENTED buffer (not   ║
//! ║      the `OPENAPP_DUMP_FRAME` `image_snapshot()` PNG, which reads  ║
//! ║      the PRE-swizzle surface and therefore CANNOT observe the      ║
//! ║      alpha-drop). See the module-level NOTE at the bottom.         ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! ## Why the OFFSCREEN dump renders correctly but the LIVE window is black
//!
//! The `OPENAPP_DUMP_FRAME` harness writes `surface.image_snapshot()`
//! (`painter.rs:762`) — i.e. the PRE-swizzle Skia surface, whose
//! transparent-black region encodes as RGBA(0,0,0,**0**). A PNG viewer
//! composites that against white/checkerboard, so the dump LOOKS fine.
//! The on-screen present, by contrast, runs `surface_to_u32_slice`
//! which DROPS alpha (`blit.rs:113-118`): RGBA(0,0,0,0) →
//! u32 `0x000000` → opaque black under softbuffer's no-alpha XRGB
//! CALayer present. The dump path and the present path diverge EXACTLY
//! at the alpha-drop; `architectural_debt` Entry 19's "two-gate visual
//! smoke" checked the dump path only and never exercised the swizzle.
//!
//! ## Reproduction of the PRODUCTION frame loop (no `surfaces::raster`
//! ## hand-clear)
//!
//! The two production gate sites this mirrors:
//!   * `SkiaPainter::begin_frame_into` (painter.rs:898-916): under
//!     `partial_repaint_engaged()` the whole-canvas `canvas.clear(...)`
//!     is SUPPRESSED. We reproduce that by simply NOT clearing the
//!     surface ourselves at frame start when partial repaint is on.
//!   * `Runtime::paint` (runtime.rs:6058-6118): applies
//!     `clip_to_damage_rects(&damage)` then `clear_active_clip(theme_bg)`
//!     — so the clear fills ONLY the damage union. We call BOTH real
//!     `Painter` trait overrides on the real `SkiaPainter`.
//! Cross-frame, ONE surface is carried frame-1 → frame-2 via
//! `drain_test_painter` → `build_test_painter` (the surface object, and
//! thus its retained pixels, persists — the real `WindowPainterState`
//! carry-forward; the only production element substituted is the
//! softbuffer present closure, replaced by the documented inline
//! swizzle).

#![deny(unsafe_code)]

use openapp_geo::Rect;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo, Surface};
use std::sync::Mutex;

/// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is read process-globally by
/// `openapp_paint::damage::partial_repaint_engaged()`. The two witnesses
/// pin behavior under the DEFAULT (engaged) regime; we set the env
/// explicitly and serialize so a concurrent test cannot perturb the
/// read. Held for the duration of each `#[test]`.
static ENV_GUARD: Mutex<()> = Mutex::new(());

/// Physical window size. Small enough to keep the Skia raster + readback
/// cheap; large enough that the damage rect is a clear sub-region.
const W: u32 = 64;
const H: u32 = 48;

/// Light-mode theme background (`#F5F5F7`) — the canonical clear color
/// the production `redraw` path passes as `App::clear_color(window_id)`
/// (sourced from `Runtime.theme.background`). This is the color the
/// off-damage region MUST present.
const BG: Color = Color::rgb(0xF5, 0xF5, 0xF7);

/// The damage rect for the partial-repaint frame: a single dirty leaf in
/// the top-left quadrant. Everything outside it is OFF-damage and must
/// retain the background.
const DAMAGE: Rect = Rect {
    origin: openapp_geo::Point::new(4.0, 4.0),
    size: openapp_geo::Size {
        width: 16.0,
        height: 12.0,
    },
};

/// Allocate a FRESH N32-premul raster surface — zero-initialized
/// (transparent black, RGBA 0,0,0,0). This is byte-identical to what
/// `RasterSurface::ensure` (`surface.rs:90` → `surfaces::raster`)
/// produces on the first frame or after a `Resized` re-allocation: the
/// exact production "never-fully-cleared surface" the PRIMARY root cause
/// names.
fn fresh_surface() -> Surface {
    let info = ImageInfo::new_n32_premul((W as i32, H as i32), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation")
}

/// Read the surface back as canonical `[R, G, B, A]` bytes via the SAME
/// `read_pixels(RGBA8888, Premul)` conversion the production blit uses
/// (`blit.rs:101-111`), then apply the production present SWIZZLE
/// (`blit.rs:113-118`): `dst = (R<<16)|(G<<8)|B` — **alpha dropped**.
/// The returned `Vec<u32>` is exactly what softbuffer would present.
///
/// Replicated inline because `blit::surface_to_u32_slice` is
/// `pub(crate)` — the documented, established idiom from
/// `tests/seam_skia_to_softbuffer.rs`.
fn present_swizzle(surface: &mut Surface) -> Vec<u32> {
    let width = surface.width();
    let height = surface.height();
    let info = ImageInfo::new(
        (width, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let ok = surface.read_pixels(&info, &mut rgba, (width * 4) as usize, (0, 0));
    assert!(ok, "canonical RGBA8 readback should succeed");
    rgba.chunks_exact(4)
        .map(|c| {
            let r = c[0] as u32;
            let g = c[1] as u32;
            let b = c[2] as u32;
            // PRODUCTION SWIZZLE — alpha (c[3]) is DROPPED. This is the
            // load-bearing step: a transparent-black surface pixel
            // (0,0,0,0) becomes the OPAQUE u32 0x000000.
            (r << 16) | (g << 8) | b
        })
        .collect()
}

/// The expected presented u32 for the background color under the
/// production swizzle: `(R<<16)|(G<<8)|B`.
fn bg_u32() -> u32 {
    ((BG.r() as u32) << 16) | ((BG.g() as u32) << 8) | (BG.b() as u32)
}

/// Linear index of physical pixel (x, y) into the row-major presented
/// buffer.
fn idx(x: u32, y: u32) -> usize {
    (y * W + x) as usize
}

/// Is (x, y) OUTSIDE the damage rect? (off-damage = must retain bg).
fn is_off_damage(x: u32, y: u32) -> bool {
    let xf = x as f32 + 0.5;
    let yf = y as f32 + 0.5;
    let in_damage = (DAMAGE.origin.x..DAMAGE.origin.x + DAMAGE.size.width).contains(&xf)
        && (DAMAGE.origin.y..DAMAGE.origin.y + DAMAGE.size.height).contains(&yf);
    !in_damage
}

/// Run ONE production-shaped frame against a carried surface.
///
/// `partial_repaint`: when `true`, mirror `begin_frame_into`'s gate —
/// the whole-canvas clear at frame start is SUPPRESSED; the clear is
/// deferred to `clip_to_damage_rects(&damage)` + `clear_active_clip(BG)`
/// (the real `Runtime::paint` path). When `false`, the whole-canvas
/// clear runs at frame start (the `=0` / disabled path).
///
/// `damage`: `Some(rect)` → partial frame clipped to that rect;
/// `None` → full repaint (no damage clip; clear covers the whole
/// canvas).
///
/// Returns the surface (carried to the next frame) — the production
/// `WindowPainterState` cross-frame retention.
fn run_frame(surface: Surface, partial_repaint: bool, damage: Option<Rect>) -> Surface {
    let mut painter = build_test_painter(surface);

    // ── begin_frame_into gate (painter.rs:898-916) ──────────────────
    // Whole-canvas clear is SUPPRESSED iff partial repaint is engaged.
    if !partial_repaint {
        painter.clear_active_clip(BG);
    }

    // ── Runtime::paint deferred clear under the damage clip
    //    (runtime.rs:6058-6118) ───────────────────────────────────────
    painter.save();
    match damage {
        Some(rect) => {
            // Partial frame: clip to the damage union, then the deferred
            // clear fills ONLY that region (the production behavior the
            // PRIMARY root cause indicts).
            painter.clip_to_damage_rects(&[rect]);
            painter.clear_active_clip(BG);
        }
        None => {
            // Full repaint: no damage clip. The deferred clear (when
            // partial repaint is engaged) covers the whole canvas — this
            // is the >=80% / full-repaint frame that legitimately fills
            // everything.
            painter.clear_active_clip(BG);
        }
    }
    // (A real widget paint walk would draw leaves here. The retention
    //  question is entirely about the OFF-damage backdrop, so painting
    //  widgets is not load-bearing for these assertions.)
    painter.restore();

    painter.end_frame();
    drain_test_painter(painter).expect("test-mode painter returns its surface")
}

/// **PRIMARY BUG WITNESS (RED at HEAD).**
///
/// A FRESH surface (first frame / post-`Resized` realloc) under
/// partial-repaint-ENGAGED with a sub-full damage rect: the OFF-damage
/// region was never cleared (the whole-canvas clear is suppressed; the
/// deferred clear is clipped to the damage rect). It stays
/// transparent-black (0,0,0,0). The production present swizzle DROPS
/// alpha, so every off-damage presented pixel is `0x000000` = opaque
/// black — the live-window black the user reported.
///
/// The assertion: every OFF-damage presented pixel MUST equal the
/// background `0x00F5F5F7`, NOT `0x000000`.
///
/// RED at HEAD: off-damage pixels are `0x000000`.
/// GREEN after fix: a freshly-allocated surface is fully cleared to the
/// background before partial-repaint frames defer the clear (so the
/// off-damage backdrop is bg, not transparent-black).
#[test]
#[allow(unsafe_code)]
fn first_frame_off_damage_region_presents_background_not_black() {
    let _g = ENV_GUARD.lock().unwrap_or_else(|p| p.into_inner());
    // DEFAULT regime: partial repaint engaged. Set explicitly so the
    // gate read is deterministic regardless of ambient env.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "1") };
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "precondition: this witness pins the partial-repaint-ENGAGED regime"
    );

    // FRESH surface — the production first-frame / post-realloc state.
    let mut surface = run_frame(
        fresh_surface(),
        /*partial_repaint=*/ true,
        Some(DAMAGE),
    );

    let presented = present_swizzle(&mut surface);
    let bg = bg_u32();

    // Sample off-damage pixels (the whole backdrop outside the dirty
    // leaf). Count how many present as opaque black vs background.
    let mut off_damage_total = 0usize;
    let mut off_damage_black = 0usize;
    let mut first_black: Option<(u32, u32, u32)> = None;
    for y in 0..H {
        for x in 0..W {
            if !is_off_damage(x, y) {
                continue;
            }
            off_damage_total += 1;
            let px = presented[idx(x, y)];
            if px == 0x000000 {
                off_damage_black += 1;
                if first_black.is_none() {
                    first_black = Some((x, y, px));
                }
            }
        }
    }

    assert!(
        off_damage_total > 0,
        "test setup invalid: no off-damage pixels sampled (damage rect \
         covers the whole {W}x{H} surface)"
    );
    assert_eq!(
        off_damage_black, 0,
        "PARTIAL-REPAINT ON-SCREEN BLACK BUG: {off_damage_black} of \
         {off_damage_total} OFF-damage pixels present as OPAQUE BLACK \
         (0x000000) instead of the background 0x{bg:06X}. A freshly \
         allocated raster surface is transparent-black (0,0,0,0); under \
         partial-repaint the whole-canvas clear in \
         `begin_frame_into` is suppressed and the deferred \
         `clear_active_clip` is clipped to the damage rect \
         {DAMAGE:?}, so the off-damage region is never written; the \
         present swizzle (R<<16)|(G<<8)|B drops alpha and emits \
         0x000000. First black off-damage pixel: {first_black:?}. \
         FIX: a freshly-allocated surface must be fully cleared to the \
         background before partial-repaint frames begin deferring the \
         clear to the damage clip."
    );
}

/// **RETENTION / BAND-AID TRIPWIRE (GREEN at HEAD, must STAY green).**
///
/// Frame 1 FULL-repaints the carried surface (fills the whole canvas
/// with bg). Frame 2 PARTIAL-repaints a single dirty leaf. The
/// OFF-damage region of FRAME 2's presented buffer MUST byte-equal
/// FRAME 1's presented background — proving the present carries the full
/// retained surface across frames (the persistent-surface contract),
/// NOT a stale/zeroed back-buffer.
///
/// This is GREEN at HEAD because frame 1's full repaint legitimately
/// writes bg across the entire surface, and the surface is RETAINED into
/// frame 2 (the production `WindowPainterState` carry-forward). It is the
/// band-aid tripwire for the PRIMARY witness: a "fix" that greens witness
/// #1 by, say, force-clearing every frame regardless of the gate would
/// be acceptable here too — but a fix that greens #1 by zeroing or
/// short-circuiting cross-frame retention (breaking the persistent
/// surface) would TRIP this test, because frame 2's off-damage region
/// would no longer carry frame 1's pixels.
#[test]
#[allow(unsafe_code)]
fn cross_frame_off_damage_region_retains_prior_presented_bytes() {
    let _g = ENV_GUARD.lock().unwrap_or_else(|p| p.into_inner());
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "1") };
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "precondition: partial-repaint-ENGAGED regime"
    );

    // FRAME 1 — full repaint of a fresh surface: bg across the whole
    // canvas. (No damage clip → the deferred clear covers everything.)
    let surface = fresh_surface();
    let mut surface = run_frame(
        surface, /*partial_repaint=*/ true, /*damage=*/ None,
    );
    let frame1 = present_swizzle(&mut surface);

    // Capture frame 1's off-damage presented bytes BEFORE frame 2.
    let frame1_off: Vec<(usize, u32)> = (0..H)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .filter(|&(x, y)| is_off_damage(x, y))
        .map(|(x, y)| {
            let i = idx(x, y);
            (i, frame1[i])
        })
        .collect();

    // FRAME 2 — partial repaint of the SAME carried surface, one dirty
    // leaf. The off-damage region must be untouched and present
    // identically to frame 1.
    let mut surface = run_frame(surface, /*partial_repaint=*/ true, Some(DAMAGE));
    let frame2 = present_swizzle(&mut surface);

    let bg = bg_u32();

    // (1) Frame 1's off-damage backdrop must itself be the background
    //     (full repaint wrote it). This anchors the comparison so it is
    //     not vacuously satisfied by two identically-WRONG frames.
    let mut frame1_nonbg = 0usize;
    for &(_i, px) in &frame1_off {
        if px != bg {
            frame1_nonbg += 1;
        }
    }
    assert_eq!(
        frame1_nonbg, 0,
        "anchor failed: frame 1 (full repaint) did not present the \
         background across its off-damage region — {frame1_nonbg} pixels \
         != 0x{bg:06X}. The retention comparison would be meaningless if \
         frame 1 were already wrong; this guards the PRIMARY witness from \
         a false-green where both frames are black."
    );

    // (2) Frame 2's off-damage region must byte-equal frame 1's — the
    //     present carries the full RETAINED surface, not a stale buffer.
    let mut drift = 0usize;
    let mut first_drift: Option<(usize, u32, u32)> = None;
    for &(i, f1) in &frame1_off {
        let f2 = frame2[i];
        if f1 != f2 {
            drift += 1;
            if first_drift.is_none() {
                first_drift = Some((i, f1, f2));
            }
        }
    }
    assert_eq!(
        drift, 0,
        "CROSS-FRAME RETENTION BROKEN: {drift} OFF-damage pixels differ \
         between frame 1 and frame 2 of the partial-repaint loop. The \
         persistent surface must carry frame 1's pixels into frame 2's \
         present unchanged outside the damage rect {DAMAGE:?}. First \
         drift (index, frame1, frame2): {first_drift:?}. If frame 2's \
         off-damage went black (0x000000), a present/retention \
         regression dropped the carried surface; if it changed to \
         another value, the damage clip leaked."
    );
}

// ─── NOTE — remaining real-window / integration gate (NOT faked) ──────
//
// Neither witness above reproduces the on-screen VISUAL black; they pin
// the surface-state + swizzle-contract MECHANISM. The literal production
// present — softbuffer `Buffer<'_, D, W>` driven by the `PresentFn`
// closure with `is_test_mode == false` (`begin_frame_into` painter.rs:
// 866 → `end_frame` swizzle+present painter.rs:791) — and softbuffer's
// macOS CoreGraphics CALayer-contents behavior (the SECONDARY amplifier
// at painter.rs:941-946: `buffer.copy_from_slice` is SKIPPED on a
// size/scale mismatch frame, presenting a freshly-zeroed `age()==0`
// buffer) require a live GPU/window session. The `#[ignore]`'d
// release-binary e2e `seam_temporal_first_frame_matches_steady_state`
// is the harness for that layer and MUST be upgraded to read the
// PRESENTED buffer (the swizzled u32 slice), NOT the `OPENAPP_DUMP_FRAME`
// `image_snapshot()` PNG — the dump reads the PRE-swizzle surface and so
// is structurally blind to the alpha-drop that produces the black.
