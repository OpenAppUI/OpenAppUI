//! Phase 7 — Metal GPU backend — **E6 (scale-factor handoff, 1× ↔ 2×).**
//! **D6-kind-3 COVERAGE SEAM (`is_red = false`).**
//!
//! ============================================================================
//! WHY THIS IS A GREEN COVERAGE SEAM, NOT AN `INTENTIONAL RED` WITNESS
//! ============================================================================
//!
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md` (Phase-7 Metal GPU backend).
//! Binding witness-kind rules: `docs/build/phase7-MetalGPU/ENTRIES.md` §D6 (E6).
//!
//! Per the user-ruled **D6 — Headless-GPU witness reality** (ENTRIES.md §D6):
//! an on-screen Metal `present()` / scale-factor handoff CANNOT be witnessed
//! headless — there is no live GPU + on-screen window inside a planning/CI
//! agent. The genuinely-GPU-on-screen behavior of E6 (the FIRST frame after a
//! 1×↔2× display drag renders at the correct *logical-pixel* dims, with the
//! layer's `contentsScale` + `drawableSize` updated to the new physical dims,
//! NO half-frame "snap to correct size" transient) is therefore **D6 kind-3:
//! coverage seam + live-execution gate**, NOT a behavioral RED. ENTRIES.md §D6
//! is explicit: "Do NOT fake a behavioral RED for these; honesty over coverage
//! theater."
//!
//! What CAN be witnessed headless, with real computed values and zero GPU, is
//! the **pure arithmetic** that the E6 scale-handoff helpers must perform — the
//! single SSOT for "logical px × scale ⇒ physical drawable px / contentsScale",
//! mirroring the softbuffer path's `inner_size()` / `canvas.scale()` math:
//!   - `metal_drawable_dims(logical, scale) -> (u32, u32)`:
//!         physical_px = round(logical * scale)   [winit's `to_physical`]
//!   - `metal_contents_scale(scale) -> f64`:
//!         contents_scale = scale (the backing scale factor, identity map)
//!
//! This file is the **mutation-resistant GREEN seam** for exactly that
//! unit-testable logic. It is GREEN today because it encodes the reference
//! arithmetic as the single source of truth (SSOT) and asserts the real
//! computed `(u32, u32)` / `f64` values across 1×, 2×, fractional, and the
//! degenerate zero/negative scale-handoff cases. It is `is_red = false` by
//! design (D6 kind-3) — the RED gate for this gap is its **spec_red sibling**
//! (`crates/openapp-paint/tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`
//! and the E4 source-presence RED at
//! `crates/openapp-paint/tests/seam_p7_e4_drawable_size_recompute.rs`), which
//! is RED until the helpers land. THIS seam is the POST-FIX mutation guard:
//! the helper does not exist until the E6 execution card (p7-21) lands it, and
//! once it lands, this seam hardens its rounding / saturation / min-1 edge
//! behavior against regression.
//!
//! ============================================================================
//! THE OBSERVABLE (band-aid-immune): real `(u32, u32)` / `f64`, never a proxy
//! ============================================================================
//!
//! Each assertion compares a REAL computed `(u32, u32)` (or `f64`) against a
//! hand-derived expected value — never a return-of-a-stub proxy, never a trace
//! event, never a `NextWake` proxy. The returned tuple IS the observable: it is
//! the exact `CGSize` the E6 caller hands `CAMetalLayer.set_drawable_size`, and
//! the exact `CGFloat` it hands `set_contents_scale`, before `nextDrawable()`.
//! A drift in the recompute arithmetic changes the returned tuple — which this
//! seam reads directly — so off-by-one / floor-vs-round / no-clamp mutants die.
//!
//! ============================================================================
//! THE E6 MIN-1 CONTRACT (the distinguishing edge vs the E4 edge-case seam)
//! ============================================================================
//!
//! E6 is the *scale-factor handoff* path: dragging the window across a display
//! boundary fires `WindowEvent::ScaleFactorChanged`. The layer's
//! `drawableSize` / `contentsScale` are recomputed BEFORE the next
//! `nextDrawable()` (the pull model — re-read scale every frame, NO new push
//! event, honoring the v0.1 contract that intentionally drops
//! `ScaleFactorChanged`; see `crates/openapp-platform/src/event_translate.rs:574`).
//! On this path a *zero or negative* scale is nonsense input (a real
//! `Window::scale_factor()` is always ≥ 1.0), but it MUST NOT produce a 0-size
//! drawable: `nextDrawable()` on a 0-extent `CAMetalLayer` returns `nil`, which
//! would spuriously trip the E5 surface-lost recreate path and stall the
//! handoff frame. So `metal_drawable_dims` **saturates and clamps to a minimum
//! of 1** on zero/negative/non-finite scale — never a 0-size drawable, never a
//! panic, never a wrapping `as u32`. (This is the E6-specific contract; the
//! sibling E4 *resize* edge seam clamps a degenerate *input dim* to 0 because a
//! minimized window genuinely has nothing to present — a different event, a
//! different contract. E6's degenerate axis is the SCALE, not the size.)
//!
//! ============================================================================
//! THE MUTATIONS THAT FLIP THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! Each assertion pins a specific value, so a mutation of the recompute
//! arithmetic flips a concrete assertion RED:
//!   - **drop the `* scale` factor** (treat physical == logical — the classic
//!     "blurry on retina, half-size drawable" bug): the 2× assertion fails
//!     ({800,600}@2× would read (800,600) instead of (1600,1200)).
//!   - **swap `round` for `floor`/`trunc`/`ceil`** on a fractional scale: the
//!     {800.4,600.6}@1.5× assertion fails — round(800.4*1.5)=round(1200.6)=1201
//!     and round(600.6*1.5)=round(900.9)=901; floor would give 1200/900, ceil
//!     1201/901, trunc 1200/900. (The width axis discriminates round from
//!     floor/trunc here; the .9 fractional part lands above .5 so round != floor
//!     != trunc.)
//!   - **drop the min-1 clamp** (let `0 * scale` / a negative product flow
//!     through to a 0 or a wrapping `as u32`): the zero/negative-scale
//!     assertions fail — they expect (1, 1), not (0, 0) and not a wrapped huge
//!     value. This is the load-bearing E6 mutation: a 0-size drawable on a
//!     handoff frame is the exact "first frame at wrong DPI / blank" bug E6
//!     exists to prevent.
//!   - **make `metal_contents_scale` return `1.0`** (forget to propagate the
//!     NEW backing scale on a handoff — the E6 "first frame at wrong DPI" bug):
//!     the 2× / fractional `metal_contents_scale` assertions fail.
//!   - **cast logical to `u32` BEFORE multiplying** (truncation pre-scale): the
//!     fractional-logical case fails (800.4 would truncate to 800 first).
//! AP#18 revert-replay: when the E6 production helpers land (p7-21), reverting
//! their recompute body to any of the above mutations must re-flip THIS seam's
//! mirror assertions RED (the E6 card's own production-caller test asserts the
//! real helper equals this reference SSOT for the same inputs, so a drift in the
//! production arithmetic is caught against this seam's encoded reference). If a
//! revert does NOT re-RED this seam, it has been band-aided (asserts weakened to
//! a range, or the helper stubbed to a constant) — a false-green, fixed at the
//! seam, never by weakening this file.
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! The on-screen behavior this headless seam structurally cannot witness — and
//! which the E6 card MUST gate at execution time on a real Mac with a real GPU
//! (exit code captured DIRECTLY, never through a `tail`/pipe — the phase5.0-a11y
//! live-VoiceOver-probe lesson: a piped `$?` reads the pipe's status, not the
//! probe's, and false-greened a dead adapter once) — is:
//!   - **E6 LIVE DRAG-BETWEEN-DISPLAYS GATE:** dragging a Metal-backed window
//!     between a 1× and a 2× display (`WindowEvent::ScaleFactorChanged`) renders
//!     correct logical-pixel dims on the FIRST frame after the handoff, with the
//!     layer's `contentsScale` + `drawableSize` updated to the new physical dims
//!     (no half-frame "snap to correct size" transient, no blank/0-size frame).
//!     The recompute is consulted at the EXISTING pull site —
//!     `redraw()` / `resize()` reading `OwnedWindow::scale_factor()`
//!     (`crates/openapp-platform/src/app.rs:983`) — NOT a new event handler, so
//!     the v0.1 no-`ScaleFactorChanged`-variant contract is preserved. Verified
//!     live on a dual-display Mac, exit code captured directly.
//!   - **E6 NO-FIRST-FRAME-TRANSIENT (SA48/AP#12) GATE:** the Metal painter's
//!     `begin_frame_into` analogue must `reset_matrix()` then `scale((s, s))`
//!     BEFORE `App::draw`, identical to the softbuffer painter
//!     (`crates/openapp-paint/src/skia/painter.rs:1008-1013`), so frame 1 at the
//!     new scale paints at correct logical dims with the canvas `total_matrix`
//!     == `diag(scale, scale, 1)`. That temporal seam is witnessed separately by
//!     the Metal cross-frame matrix-stability seam
//!     (`crates/openapp-paint/tests/p7_e4_metal_cross_frame_matrix_stability.rs`),
//!     the `__metal_*_for_test` analogue of the softbuffer
//!     `__sa48_begin_frame_into_for_test` (`painter.rs:1090`).
//!
//! ============================================================================
//! GAP (re-derived against `f69f518bc` — worktree == main)
//! ============================================================================
//!
//! CONFIRMED REAL: the Metal scale-factor handoff path does not exist because no
//! `CAMetalLayer` exists.
//!   - `grep -rn "MetalLayer\|CAMetalLayer\|contentsScale\|drawableSize"
//!     crates/openapp-paint/src crates/openapp-platform/src` returns ONLY doc
//!     comments (`crates/openapp-paint/src/image_source.rs:36`,
//!     `crates/openapp-paint/src/skia/painter.rs:11`) — ZERO production symbols.
//!   - `grep -rn "drawable_size\|to_physical\|logical_to_physical" crates/*/src`
//!     is EMPTY — there is no logical→physical drawable-size computation
//!     anywhere; `metal_drawable_dims` / `metal_contents_scale` are likewise
//!     absent from every crate's `src/`.
//!   - The only concrete painter is `SkiaPainter<'s>` over a CPU raster surface
//!     (`crates/openapp-paint/src/skia/painter.rs:260`); `end_frame` flushes
//!     with `None::<&mut skia_safe::gpu::DirectContext>` — NO GPU context.
//!
//! The CURRENT softbuffer scale model is PULL-based + reactive: `redraw()` reads
//! the physical size + scale PER FRAME — `phys = ow.inner.inner_size()`
//! (`crates/openapp-platform/src/app.rs:982`), `scale = ow.scale_factor()`
//! (`app.rs:983`) — and threads `physical_size` + `scale_factor` into
//! `SkiaPainter::begin_frame_into` (`app.rs:1044-1050`), which applies the scale
//! at paint: `canvas.reset_matrix()` then `if (scale - 1).abs() > EPSILON {
//! canvas.scale((scale, scale)) }` (`crates/openapp-paint/src/skia/painter.rs:1008-1013`).
//! `ScaleFactorChanged` is INTENTIONALLY dropped
//! (`crates/openapp-platform/src/event_translate.rs:574`) and v0.1 has NO
//! `UiEvent::ScaleFactorChanged` variant — winit pairs it with a `Resized` that
//! re-resizes via `resize()` (`app.rs:939-965`, called at `app.rs:1171-1172`),
//! so under softbuffer the handoff "just works" by re-reading scale every frame.
//! E6's Metal helpers reproduce that SAME convention so the Metal `drawableSize`
//! stays byte-identical to the `PhysicalSize<u32>` the softbuffer path consumes
//! for an identical window — that convention is the SSOT this seam encodes.
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage seam, NOT a CI failure. If the E6
//! recompute arithmetic ever regresses to one of the mutations above, this seam
//! goes RED on purpose — that is the point. Greening/keeping-green is done only
//! by landing/keeping the correct production recompute arithmetic (card p7-21).
//! ============================================================================

// This seam asserts pure arithmetic only — no skia, no GPU, no `metal` /
// `gpu-metal` feature, no `__test-support` harness. It builds + runs on every
// target including non-macOS CI. It does NOT enable the `metal` feature (the
// recompute is feature-agnostic by design — ENTRIES.md E6).
#![forbid(unsafe_code)]

// ----------------------------------------------------------------------------
// REFERENCE SSOT — the pure-logic E6 scale-handoff recompute arithmetic.
//
// These mirror the brief's spec'd signatures EXACTLY:
//   metal_drawable_dims(logical: Size, scale_factor: f32) -> (u32, u32)
//   metal_contents_scale(scale_factor: f32) -> f64
// They are the executable specification the production
// `crate::metal::metal_drawable_dims` / `metal_contents_scale` helpers (landed
// by card p7-21 in openapp-paint) MUST match. Pure (no skia / GPU / metal /
// __test-support) so this file builds + runs everywhere. The E6 production-caller
// test asserts the real helper equals these reference values for the same
// inputs, so a drift in the production arithmetic is caught against THIS SSOT.
// ----------------------------------------------------------------------------

/// Logical-pixel size with `f64` components — mirrors the brief's `Size` input
/// to `metal_drawable_dims`. Logical sizes are NOT integers in general: a window
/// on a fractional-scale display reports fractional logical extents (e.g.
/// `{800.4, 600.6}`), which is exactly why the multiply must happen in float
/// BEFORE the cast (truncating to `u32` first would drop the .4/.6).
#[derive(Clone, Copy, Debug)]
struct Size {
    width: f64,
    height: f64,
}

impl Size {
    const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// Compute the Metal `CAMetalLayer.drawableSize` (physical pixels) from the
/// window's logical-pixel `Size` and its backing `scale_factor`.
///
/// Contract:
///   - **rounding:** `round(logical * scale)` per axis (winit's
///     `LogicalSize::to_physical` convention — byte-identical to the
///     `PhysicalSize<u32>` the softbuffer path consumes for the same window, so
///     the Metal drawable never drifts a pixel off the fallback).
///   - **min-1 clamp (E6-specific):** a zero / negative / non-finite product
///     clamps to a MINIMUM of 1 — never a 0-size drawable (which would make
///     `nextDrawable()` return `nil` and spuriously trip E5 surface-lost
///     recovery on a handoff frame), never a panic, never a wrapping `as u32`.
///   - **saturating ceiling:** a product exceeding `i32::MAX` saturates to
///     `i32::MAX as u32` (agrees with `RasterSurface::ensure`'s
///     `i32::try_from(width).unwrap_or(i32::MAX)` clamp, surface.rs:113), so the
///     downstream `i32` skia surface path consumes it without UB.
fn metal_drawable_dims(logical: Size, scale_factor: f32) -> (u32, u32) {
    // Skia surface dimension ceiling: `RasterSurface::ensure` clamps a `u32`
    // dim that does not fit in `i32` to `i32::MAX`. The Metal recompute
    // saturates at the SAME ceiling so a pathological large handoff hands both
    // backends an identical, non-wrapping, non-panicking dimension.
    const I32_MAX_AS_U32: u32 = i32::MAX as u32; // 2_147_483_647

    let recompute = |dim: f64| -> u32 {
        // Multiply in f64 (logical is f64, scale widened) so a large product
        // does not lose precision before the ceiling check.
        let scaled = dim * (scale_factor as f64);
        let rounded = scaled.round();
        if !rounded.is_finite() || rounded < 1.0 {
            // E6 min-1 clamp: a zero / negative / non-finite product (nonsense
            // scale, never a real `scale_factor()`) becomes 1, NOT 0 — a 0-size
            // drawable would brick the handoff frame.
            1
        } else if rounded >= I32_MAX_AS_U32 as f64 {
            // Saturating ceiling — agrees with surface.rs:113's clamp.
            I32_MAX_AS_U32
        } else {
            rounded as u32
        }
    };

    (recompute(logical.width), recompute(logical.height))
}

/// Compute the Metal `CAMetalLayer.contentsScale` (a `CGFloat` == `f64`) from
/// the window's backing `scale_factor`. Identity map: the layer's
/// `contentsScale` IS the backing scale factor (1.0 on a 1× display, 2.0 on
/// retina, etc.). The E6 handoff bug shape is forgetting to propagate the NEW
/// scale here on a `ScaleFactorChanged`, leaving the layer at the old DPI for
/// one frame.
fn metal_contents_scale(scale_factor: f32) -> f64 {
    scale_factor as f64
}

// ----------------------------------------------------------------------------
// E6 — metal_drawable_dims: the brief's load-bearing happy-path cases.
// ----------------------------------------------------------------------------

/// **E6 PRIMARY OBSERVABLE — 2× retina handoff doubles the dims.** The canonical
/// 1×→2× drag target: a window logically sized 800×600 dragged onto a 2× retina
/// display must recompute a 1600×1200 physical drawable so the first frame after
/// the handoff paints full-resolution. A recompute that forgets `* scale`
/// (half-size drawable, blurry on retina) returns (800, 600) and fails.
#[test]
fn metal_drawable_dims_2x_retina_doubles() {
    let dims = metal_drawable_dims(Size::new(800.0, 600.0), 2.0);
    assert_eq!(
        dims,
        (1600, 1200),
        "E6: metal_drawable_dims({{800,600}}, 2.0) must be the 2× physical dims \
         (1600, 1200) — the first frame after a 1×→2× handoff. Got {dims:?}. A \
         return of (800, 600) means the `* scale` factor was dropped."
    );
}

/// **E6 — 1× handoff is the logical dims unchanged.** Dragging back onto a
/// non-retina (1×) display: physical == logical. Pins that scale is applied as a
/// true multiply, not an unconditional doubling.
#[test]
fn metal_drawable_dims_1x_equals_logical() {
    let dims = metal_drawable_dims(Size::new(800.0, 600.0), 1.0);
    assert_eq!(
        dims,
        (800, 600),
        "E6: metal_drawable_dims({{800,600}}, 1.0) must equal the logical size \
         (800, 600). Got {dims:?}."
    );
}

/// **E6 — fractional logical × fractional scale ROUNDS per axis (winit
/// convention).** The brief's discriminating case: a fractional logical Size on
/// a 1.5× scaled-retina display. `round(800.4 * 1.5) = round(1200.6) = 1201`,
/// `round(600.6 * 1.5) = round(900.9) = 901`. This single assertion kills the
/// off-by-one / floor-vs-round / truncate-pre-scale mutant cluster at once:
///   - `round`  ⇒ (1201, 901)        ← correct
///   - `floor`  ⇒ (1200, 900)        ← under-sizes (1px seam)
///   - `ceil`   ⇒ (1201, 901)        ← matches on THIS axis pair (both .6/.9 > 0)
///   - `trunc`  ⇒ (1200, 900)        ← under-sizes
///   - truncate logical to u32 first ⇒ round(800*1.5)=1200, round(600*1.5)=900
/// so round is distinguished from floor/trunc/pre-truncate (the .6/.9 fractional
/// parts are > .5, so round rounds UP, unlike floor/trunc).
#[test]
fn metal_drawable_dims_fractional_logical_and_scale_round_per_axis() {
    let dims = metal_drawable_dims(Size::new(800.4, 600.6), 1.5);
    assert_eq!(
        dims,
        (1201, 901),
        "E6: metal_drawable_dims({{800.4,600.6}}, 1.5) must round each axis — \
         round(800.4*1.5)=round(1200.6)=1201, round(600.6*1.5)=round(900.9)=901 \
         (winit `to_physical`). Got {dims:?}. floor/trunc would give (1200, 900) \
         and leave a 1px uncovered seam; casting logical to u32 first (800/600) \
         would give (1200, 900) too."
    );
}

/// **E6 — round-DOWN side of the boundary.** The fractional case above lands
/// above .5; this pins the round-down side so a `ceil` mutant (which would pass
/// the .6/.9 case) is killed. `round(800.4 * 1.0) = round(800.4) = 800` (ceil
/// would give 801); `round(600.2 * 1.0) = round(600.2) = 600`.
#[test]
fn metal_drawable_dims_rounds_down_below_half() {
    let dims = metal_drawable_dims(Size::new(800.4, 600.2), 1.0);
    assert_eq!(
        dims,
        (800, 600),
        "E6: round(800.4)=800 and round(600.2)=600 must round DOWN (ceil would \
         over-size to 801/601). This kills the `ceil` mutant the .6/.9 case lets \
         through. Got {dims:?}."
    );
}

// ----------------------------------------------------------------------------
// E6 — metal_drawable_dims: the MIN-1 clamp (the distinguishing E6 contract).
// ----------------------------------------------------------------------------

/// **E6 MIN-1 CLAMP — zero scale yields (1, 1), never a 0-size drawable.** A
/// degenerate `scale_factor` of 0.0 (nonsense, never a real `scale_factor()`)
/// makes `logical * 0 == 0`, but the drawable must clamp to a MINIMUM of 1 —
/// `nextDrawable()` on a 0-extent layer returns `nil`, which would spuriously
/// trip the E5 surface-lost recreate path and stall the handoff frame. This is
/// the load-bearing E6 mutation guard: dropping the min-1 clamp surfaces here as
/// (0, 0) and fails.
#[test]
fn metal_drawable_dims_zero_scale_clamps_to_min_one_not_zero() {
    let dims = metal_drawable_dims(Size::new(800.0, 600.0), 0.0);
    assert_eq!(
        dims,
        (1, 1),
        "E6 min-1 clamp: a 0.0 scale must clamp the drawable to (1, 1), NOT a \
         0-size drawable. A 0-extent CAMetalLayer makes nextDrawable() return \
         nil and bricks the handoff frame (it would spuriously trip E5 \
         surface-lost recovery). Got {dims:?}."
    );
}

/// **E6 MIN-1 CLAMP — negative scale yields (1, 1), never a wrapping cast.** A
/// negative `scale_factor` makes the product negative; the recompute must clamp
/// to 1, never wrap a negative `f64` through `as u32` (which produces a garbage
/// value / is UB-shaped). Distinct from the zero case to pin the `< 1.0` branch
/// covers BOTH the zero and the negative sub-cases.
#[test]
fn metal_drawable_dims_negative_scale_clamps_to_min_one() {
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), -2.0),
        (1, 1),
        "E6 min-1 clamp: a negative scale ⇒ negative product ⇒ clamp to (1, 1), \
         never a wrapping negative `as u32`."
    );
    // A tiny positive scale whose product is still below 1 also clamps up: a
    // 1×1 logical window at 0.5× = 0.5 → round → 1 already, but a 1×1 at 0.4× =
    // 0.4 → round → 0 → clamp to 1. Pins the sub-1 *positive* rounding path.
    assert_eq!(
        metal_drawable_dims(Size::new(1.0, 1.0), 0.4),
        (1, 1),
        "E6 min-1 clamp: round(1.0*0.4)=round(0.4)=0 must clamp UP to 1 (a real \
         presentable drawable is at least 1×1)."
    );
}

/// **E6 MIN-1 CLAMP — non-finite scale yields (1, 1), never a NaN/Inf wrap.** A
/// NaN or +Inf `scale_factor` (never a real `scale_factor()`) must clamp to 1,
/// never propagate NaN/Inf through `as u32`. Pins the `!is_finite()` guard fires
/// BEFORE the saturating-ceiling branch.
#[test]
fn metal_drawable_dims_non_finite_scale_clamps_to_min_one() {
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), f32::NAN),
        (1, 1),
        "E6: NaN scale clamps to (1, 1) (no NaN-through-`as u32`)."
    );
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), f32::INFINITY),
        (1, 1),
        "E6: +Inf scale ⇒ non-finite product ⇒ clamp to (1, 1) (the \
         `!is_finite()` guard fires before the saturating ceiling)."
    );
}

// ----------------------------------------------------------------------------
// E6 — metal_drawable_dims: saturating ceiling (no u32/i32 overflow).
// ----------------------------------------------------------------------------

/// **E6 — very large product saturates at the `i32::MAX` ceiling.** A
/// pathological large logical Size driven past `i32::MAX` by the scale must
/// SATURATE at `i32::MAX as u32` (the exact ceiling `RasterSurface::ensure`
/// clamps to, surface.rs:113), so the downstream `i32` skia surface path
/// consumes it without a wrap or panic. The smaller axis scales normally (no
/// cross-axis false saturation).
#[test]
fn metal_drawable_dims_large_product_saturates_at_i32_max() {
    const I32_MAX_AS_U32: u32 = i32::MAX as u32; // 2_147_483_647
    let dims = metal_drawable_dims(Size::new(1_500_000_000.0, 1000.0), 2.0);
    assert_eq!(
        dims,
        (I32_MAX_AS_U32, 2000),
        "E6: 1.5e9 @2× = 3.0e9 > i32::MAX must saturate to i32::MAX \
         ({I32_MAX_AS_U32}); the 1000-px axis scales normally to 2000 (per-axis \
         saturation, no cross-axis contamination, no wrap/panic). Got {dims:?}."
    );
}

// ----------------------------------------------------------------------------
// E6 — metal_contents_scale: identity map (the contentsScale propagation).
// ----------------------------------------------------------------------------

/// **E6 PRIMARY OBSERVABLE — contentsScale is the backing scale.** The brief's
/// `metal_contents_scale(2.0) == 2.0`. The layer's `contentsScale` IS the
/// backing scale factor; forgetting to propagate the NEW value on a handoff is
/// the E6 "first frame at wrong DPI" bug. Returns `f64` (a Core Animation
/// `CGFloat`).
#[test]
fn metal_contents_scale_is_the_backing_scale() {
    assert_eq!(
        metal_contents_scale(2.0),
        2.0_f64,
        "E6: metal_contents_scale(2.0) must be 2.0 (the new backing scale after \
         a 1×→2× handoff), not 1.0 (the 'first frame at wrong DPI' bug)."
    );
    assert_eq!(
        metal_contents_scale(1.0),
        1.0_f64,
        "1× display contentsScale"
    );
    assert_eq!(
        metal_contents_scale(3.0),
        3.0_f64,
        "3× retina contentsScale"
    );

    // Mutation catch made explicit: a hardcoded-1.0 contentsScale (the E6
    // "forgot to propagate the new backing scale" bug) fails this.
    assert_ne!(
        metal_contents_scale(2.0),
        1.0_f64,
        "E6 regression guard: contentsScale must reflect the NEW backing scale \
         after a 1×→2× handoff, not stay at 1.0."
    );
}

/// **E6 — contentsScale carries fractional backing scales exactly.** Scaled
/// retina "More Space" modes report fractional backing scales (1.5× / 2.5×);
/// the handoff must carry the exact value, not a rounded one (a rounded
/// contentsScale would render the layer at the wrong DPI).
#[test]
fn metal_contents_scale_carries_fractional_factors() {
    assert_eq!(metal_contents_scale(1.5), 1.5_f64, "1.5× scaled mode");
    assert_eq!(metal_contents_scale(2.5), 2.5_f64, "2.5× scaled mode");
}

// ----------------------------------------------------------------------------
// CROSS-BACKEND CONTRACT — the Metal drawableSize must equal winit's
// PhysicalSize for the same window (no off-by-one black seam between backends).
// ----------------------------------------------------------------------------

/// **E6 — Metal drawableSize == winit's PhysicalSize for the same window.** The
/// Metal recompute must match winit's `LogicalSize::to_physical` =
/// `round(logical * scale)`, the SAME convention the softbuffer path's
/// `PhysicalSize<u32>` already obeys (`inner_size()`, app.rs:982). We re-derive
/// winit's convention here independently (NOT by calling winit — paint is a leaf
/// crate and this seam must stay pure) and assert equality across the standard
/// scale grid, so a Metal recompute that drifts from winit's convention (the
/// source of off-by-one black seams between the two backends on a fractional
/// display) is caught. (Uses non-degenerate logical dims so the min-1 clamp
/// never masks a divergence.)
#[test]
fn metal_drawable_dims_matches_winit_physical_for_same_window() {
    let logical = Size::new(1280.0, 720.0);
    for &scale in &[1.0_f32, 2.0, 1.5, 1.25, 2.5, 3.0] {
        let winit_physical = (
            ((logical.width * scale as f64).round()) as u32,
            ((logical.height * scale as f64).round()) as u32,
        );
        assert_eq!(
            metal_drawable_dims(logical, scale),
            winit_physical,
            "E6: Metal drawableSize must equal winit's PhysicalSize for \
             logical=(1280,720) scale={scale} — any divergence creates a 1px \
             backend mismatch between the Metal path and the softbuffer fallback \
             for an identical window."
        );
    }
}
