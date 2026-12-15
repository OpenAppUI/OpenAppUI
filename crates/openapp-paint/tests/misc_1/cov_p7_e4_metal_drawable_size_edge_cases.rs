//! Phase 7 — Metal GPU backend — E4 (swap-chain recreation on resize).
//! **D6-kind-3 COVERAGE SEAM (`is_red = false`).**
//!
//! ============================================================================
//! WHY THIS IS A GREEN COVERAGE SEAM, NOT AN `INTENTIONAL RED` WITNESS
//! ============================================================================
//!
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md` (Phase-7 Metal GPU backend).
//! Binding witness-kind rules: `docs/build/phase7-MetalGPU/ENTRIES.md` §D6.
//!
//! Per the user-ruled **D6 — Headless-GPU witness reality** (ENTRIES.md §D6),
//! an on-screen Metal `present()` / swap-chain flip at a new size CANNOT be
//! witnessed headless — there is no live GPU + on-screen window inside a
//! planning/CI agent. The genuinely-GPU-on-screen behavior of E4 (a resize
//! completes <16.6ms at the new `drawableSize` and presents a non-corrupt
//! frame) is therefore **D6 kind-3: coverage seam + live-execution gate**, NOT
//! a behavioral RED. ENTRIES.md §D6 is explicit: "Do NOT fake a behavioral RED
//! for these; honesty over coverage theater."
//!
//! `is_red = false` BY DESIGN: this is **edge-case mutation-resistance over the
//! SAME `drawable_size_px` recompute fn that the E4 source-presence + the E4/E6
//! happy-path seam already pin**. It adds a guarded, mutation-resistant value
//! seam for the three edge classes that have NO clean RED home of their own
//! (degenerate zero-dim, fractional-scale deterministic rounding, and the
//! very-large-dims overflow ceiling), so it ships GREEN in the SAME card as E4
//! — it does not assert a new production gap, it hardens the recompute fn the
//! RED witnesses already require to exist and be correct.
//!
//!   - Sibling source-presence RED (the fn must EXIST + return correctly):
//!     `crates/openapp-paint/tests/p7/p7_e1_metal_painter_source_presence.rs`
//!     (the `MetalSkiaPainter` core) — RED until E1.
//!   - Sibling happy-path seam (the 1×/2×/3× + winit-parity recompute):
//!     `crates/openapp-paint/tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`.
//!   - Sibling cross-frame matrix-stability RED (no scale leak on resize, the
//!     SA48/AP#12 temporal class):
//!     `crates/openapp-paint/tests/p7_e4_metal_cross_frame_matrix_stability.rs`.
//!
//! This file is GREEN today because it encodes the reference recompute
//! arithmetic as the single source of truth (SSOT) and asserts the real
//! computed `(u32, u32)` values across the three edge classes. There is no
//! production gap for it to "go RED at"; it is the executable spec the E4
//! `drawable_size_px` helper must match when it lands.
//!
//! ============================================================================
//! THE OBSERVABLE (band-aid-immune): real `(u32, u32)` physical dims, not a proxy
//! ============================================================================
//!
//! `drawable_size_px(width_px: u32, height_px: u32, scale: f32) -> (u32, u32)`
//! is the pure recompute the E4 production caller invokes on
//! `WindowEvent::Resized` to set `CAMetalLayer.set_drawable_size(CGSize)` (the
//! swap-chain "recreation": the next `nextDrawable()` returns a texture at the
//! new physical size). The brief's signature #2 takes the *physical*
//! logical-input width/height (`u32`) the resize event already carries and the
//! backing `scale` (`f32`); E4 wires the live caller, this seam pins the math.
//!
//! Each assertion compares a REAL computed `(u32, u32)` against a hand-derived
//! expected value — never a return-value-of-a-stub proxy, never a trace event.
//!
//! ============================================================================
//! THE THREE EDGE CLASSES (each has NO clean RED home — that is why they live here)
//! ============================================================================
//!
//! 1. **Zero-dim input (degenerate / minimized window) ⇒ MIN-1 (C-DEG).** A
//!    transient 0-dim resize event (minimize on some platforms, or a 0×0 inner
//!    size) must yield a *presentable* drawable of at least `(1, 1)`, never a
//!    panic, never a wrapped value, and (per the canonical C-DEG contract)
//!    never `(0, 0)`. `metal_drawable_dims` ALWAYS returns ≥ (1, 1): per axis,
//!    `max(1, round(dimension_logical * scale))`. The decision to SKIP
//!    *presenting* a zero-size window lives in the CALLER (the platform layer),
//!    mirroring the softbuffer `NonZeroU32` guard at
//!    `crates/openapp-platform/src/app.rs:941-948` (the `sb_pixel_count == 0`
//!    present-skip) and the raster guard at
//!    `crates/openapp-paint/src/skia/surface.rs:96-107` (`ensure` returns `None`
//!    and drops the cached surface when `width == 0 || height == 0`) — it is NOT
//!    this recompute fn's job. So `metal_drawable_dims` itself floors a 0-dim
//!    axis to 1 rather than returning a 0 extent.
//!
//! 2. **Fractional scale (1.5× and friends).** Real hardware reports fractional
//!    backing scales ("More Space" scaled-retina modes report 1.5×/2.5×). The
//!    recompute must round deterministically (winit's `LogicalSize::to_physical`
//!    convention = `round(input * scale)`), the SAME convention the softbuffer
//!    path's `PhysicalSize<u32>` already obeys, so the Metal drawable does not
//!    drift one pixel off the fallback for an identical window.
//!
//! 3. **Very large dims (no `u32` overflow; saturating ceiling matches
//!    `RasterSurface::ensure`).** Skia surfaces are dimensioned with `i32`
//!    (`crates/openapp-paint/src/skia/surface.rs:113-114`:
//!    `let w = i32::try_from(width).unwrap_or(i32::MAX);`). A physical dim that
//!    exceeds `i32::MAX` would, in `ensure`, saturate to `i32::MAX` rather than
//!    panic or wrap. `drawable_size_px` must therefore produce a value that the
//!    downstream `i32` surface path can consume without UB — it SATURATES at
//!    `i32::MAX as u32` (2_147_483_647) rather than wrapping through a lossy
//!    cast, so the two paths agree on the ceiling. This is the edge the
//!    happy-path seam never exercises (it stops at 3× of 1280×720).
//!
//! ============================================================================
//! THE MUTATIONS THAT FLIP THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! Each assertion pins a concrete value, so a mutation of the recompute body
//! flips a specific assertion RED:
//!   - **drop the min-1 clamp** (let `0 * scale` / a non-finite or negative
//!     product flow through to a `0` or a wrapping `as u32`): the zero-dim and
//!     nonsense-scale assertions read `(1, 1)` (per C-DEG) and fail if the fn
//!     returns `(0, 0)`, a wrapped garbage value, or panics.
//!   - **swap `round` for `floor`/`trunc`/`ceil`** on the fractional cases: the
//!     1.5×/2.5× assertions fail (e.g. 101×101 @1.5× = 151.5×151.5 → round 152,
//!     floor 151, ceil 152 — the .5 boundary discriminates round from floor).
//!   - **replace the saturating `i32::MAX` ceiling with a wrapping `as u32`
//!     cast** (or an `unwrap()` that panics on the `i32::try_from` failure path
//!     `ensure` guards against): the very-large-dims assertions fail — a
//!     wrapping cast of a `> i32::MAX` product produces a small wrong value, not
//!     the `2_147_483_647` ceiling that `ensure` clamps to.
//!   - **cast input to a narrower type before multiplying** (truncation
//!     pre-scale): the large-input fractional case fails.
//! AP#18 revert-replay: when the E4 production `drawable_size_px` helper lands,
//! reverting its body to any of the above mutations must re-flip THIS seam's
//! mirror assertions RED (the E4 card's own production-caller test asserts the
//! real helper equals this reference SSOT for the same inputs, so a drift in the
//! production arithmetic is caught against this seam's encoded reference).
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! The on-screen behavior this headless seam structurally cannot witness — and
//! which the E4 card MUST gate at execution time on a real Mac with a real GPU
//! — is:
//!   - **E4 LIVE DRAG-RESIZE GATE:** on a Metal-default macOS build, a real
//!     drag-resize of an on-screen window must, on `WindowEvent::Resized`,
//!     update the `CAMetalLayer.drawableSize` so the very next `nextDrawable()`
//!     is at the new size, and PRESENT A NON-CORRUPT FRAME AT THE NEW SIZE
//!     WITHIN ONE FRAME (no torn/half-old-half-new frame, no stale matrix/scale
//!     leak, completing inside the <16.6ms budget). The verification probe's
//!     **exit code is captured DIRECTLY, never through a `tail`/pipe** — the
//!     phase5.0-a11y live-VoiceOver-probe lesson (a piped `$?` reads the pipe's
//!     status, not the probe's, and false-greened a dead adapter once).
//!
//! ============================================================================
//! GAP (re-derived against `f69f518bc`)
//! ============================================================================
//!
//! `drawable_size_px` / `MetalSkiaPainter` / `Backend::Metal` / any
//! `drawableSize` / `nextDrawable` symbol do NOT exist anywhere in the tree
//! (grep across `crates/` = ZERO). The only concrete painter is `SkiaPainter<'s>`
//! over a CPU raster surface borrowing a `softbuffer::Buffer`
//! (`crates/openapp-paint/src/skia/painter.rs:260`, `impl Painter` at :1370);
//! `end_frame` flushes with `None::<&mut skia_safe::gpu::DirectContext>` — there
//! is NO GPU context. The resize path is softbuffer-only:
//! `WindowEvent::Resized(physical)` at `crates/openapp-platform/src/app.rs:1171`
//! calls `self.resize(our_id, physical)` (`fn resize` at app.rs:939) which calls
//! ONLY `ow.surface.resize(w, h)` (softbuffer) at :949 — no Metal-layer
//! `drawableSize` update exists. The raster realloc clamps to `i32::MAX` on the
//! `i32::try_from` failure path (`surface.rs:113-114`); this seam's
//! very-large-dims arithmetic agrees with that ceiling so the Metal recompute
//! cannot hand the surface path a value it would have to clamp differently.
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage seam, NOT a CI failure. If the E4
//! `drawable_size_px` recompute ever regresses to one of the mutations above,
//! this seam goes RED on purpose — that is the point. Greening/keeping-green is
//! done only by landing/keeping the correct production recompute arithmetic.
//! ============================================================================

#![forbid(unsafe_code)]

// ----------------------------------------------------------------------------
// REFERENCE SSOT — the pure-logic E4 drawable-size recompute arithmetic.
//
// CANONICAL SSOT TARGET (R2): the ONE production symbol this reference stands in
// for is the crate-root `openapp_paint::metal_drawable_dims(size: Size,
// scale_factor: f32) -> (u32, u32)` that the spec_red sibling
// `tests/spec_red_metal_drawable_dims.rs` pins — NOT a separate
// `metal::drawable_size_px(u32, u32, f32)` (that divergent name/shape was the
// witness-set incoherence this reconcile removed; the E4 source-presence witness
// `seam_p7_e4_drawable_size_recompute.rs` now imports `metal_drawable_dims`
// too). The local `drawable_size_px` fn below is an illustrative reference whose
// VALUES are the load-bearing contract; when E4/E6 lands, re-point these asserts
// at `metal_drawable_dims(Size::new(w as f64, h as f64), scale)`.
//
// CANONICAL DEGENERATE CONTRACT (C-DEG — RESOLVED, no longer a deferred call):
// `metal_drawable_dims` ALWAYS returns a presentable drawable of at least
// `(1, 1)`. Per axis it computes `max(1, round(dimension_logical * scale))`. Any
// non-finite (NaN / ±Inf) or ≤ 0 factor — in EITHER a logical dimension OR the
// scale — is handled defensively so that axis floors to **1**, NEVER wrapped
// through `as u32` (no garbage value), and NEVER `(0, 0)`. The decision to SKIP
// presenting a zero-size window lives in the CALLER (the platform layer,
// mirroring the existing `sb_pixel_count == 0` skip) — it is NOT this fn's job,
// so `metal_drawable_dims` itself never returns `(0, 0)`.
//
// This file's local reference helper `drawable_size_px` below MIRRORS that SSOT
// contract (C-DEG): a degenerate 0-dim INPUT, a degenerate (NaN / ±Inf / ≤ 0)
// SCALE, and the round-vs-floor + saturating-ceiling behavior all resolve to the
// SAME min-1-always semantics the canonical `seam_metal_drawable_dims_logic.rs`
// already encodes. Both seams now assert IDENTICAL outputs for identical
// degenerate inputs — there is no surviving 0-vs-min-1 axis split. When E4/E6
// lands, re-point these asserts at `metal_drawable_dims(Size::new(w as f64,
// h as f64), scale)`; their VALUES are the load-bearing contract.
//
// It is pure (no skia, no GPU, no `metal` feature, no `__test-support`) so this
// file builds + runs everywhere, including non-macOS CI.
// ----------------------------------------------------------------------------

/// The Skia surface dimension ceiling. `RasterSurface::ensure`
/// (`crates/openapp-paint/src/skia/surface.rs:113-114`) clamps a `u32` width or
/// height that does not fit in `i32` to `i32::MAX` via
/// `i32::try_from(width).unwrap_or(i32::MAX)`. The Metal recompute saturates at
/// the SAME ceiling so a pathological large resize hands both backends an
/// identical, non-wrapping, non-panicking dimension.
const I32_MAX_AS_U32: u32 = i32::MAX as u32; // 2_147_483_647

/// Compute the Metal `CAMetalLayer.drawableSize` (physical pixels) from the
/// resize event's input dims and the backing scale factor.
///
/// MIRRORS the `metal_drawable_dims` SSOT contract (C-DEG): this fn ALWAYS
/// returns a presentable drawable of at least `(1, 1)` — it NEVER returns
/// `(0, 0)`. The decision to skip *presenting* a zero-size window is the
/// CALLER's job (the platform `sb_pixel_count == 0` present-skip), not this
/// recompute's.
///
/// Contract (the three edge classes this seam pins):
///   - **min-1 floor (C-DEG):** per axis ⇒ `max(1, round(dim * scale))`. A
///     degenerate 0-dim input, a non-finite (NaN/±Inf) scale, or a ≤ 0 scale all
///     floor that axis to 1 — never `(0, 0)`, never a wrapping `as u32`. (The
///     caller mirrors `surface.rs:96-107` + the `app.rs:941-948` `NonZeroU32`
///     present-skip to drop a 0-size window; this fn just guarantees a
///     presentable extent.)
///   - **rounding:** non-degenerate dims ⇒ `round(input * scale)` (winit's
///     `LogicalSize::to_physical` convention — byte-identical to the
///     `PhysicalSize<u32>` the softbuffer path consumes for the same window).
///   - **saturating ceiling:** a product that exceeds `i32::MAX` saturates to
///     `i32::MAX as u32` rather than wrapping (agrees with `surface.rs:113`'s
///     `i32::try_from(..).unwrap_or(i32::MAX)` clamp).
fn drawable_size_px(width_px: u32, height_px: u32, scale: f32) -> (u32, u32) {
    let recompute = |dim: u32| -> u32 {
        // Multiply in f64 so an `i32::MAX`-scale product does not lose
        // precision before the ceiling check (f32 cannot represent every
        // integer up to i32::MAX; f64 can). A 0-dim input multiplies to 0 and
        // is floored to 1 by the C-DEG min-1 clamp below — never short-circuited
        // to (0, 0).
        let scaled = (dim as f64) * (scale as f64);
        let rounded = scaled.round();
        if !rounded.is_finite() || rounded < 1.0 {
            // C-DEG min-1 floor: a non-finite (NaN/±Inf scale) product, a
            // negative product (≤ 0 scale), or a sub-1 product (incl. a 0-dim
            // input) floors to 1 — NEVER 0, NEVER a wrapping/garbage `as u32`.
            1
        } else if rounded >= I32_MAX_AS_U32 as f64 {
            // Saturating ceiling: agrees with `RasterSurface::ensure`'s
            // `i32::try_from(width).unwrap_or(i32::MAX)` clamp (surface.rs:113).
            I32_MAX_AS_U32
        } else {
            rounded as u32
        }
    };

    (recompute(width_px), recompute(height_px))
}

// ----------------------------------------------------------------------------
// EDGE CLASS 1 — zero-dim input (degenerate / minimized window) ⇒ MIN-1 (1, 1).
// Per C-DEG `metal_drawable_dims` NEVER returns (0, 0); the present-skip for a
// zero-size window is the CALLER's job (the platform `sb_pixel_count == 0` skip),
// not this recompute's. So a degenerate 0-dim axis floors to 1.
// ----------------------------------------------------------------------------

#[test]
fn drawable_size_zero_dims_yield_min_one_drawable() {
    // Both dims zero (fully minimized) ⇒ (1, 1) per C-DEG (NOT (0, 0)). The
    // recompute always returns a presentable extent; the platform layer is what
    // skips presenting a zero-size window (mirroring `sb_pixel_count == 0`).
    assert_eq!(
        drawable_size_px(0, 0, 2.0),
        (1, 1),
        "0×0 window floors to (1, 1) per C-DEG — metal_drawable_dims never returns \
         (0, 0); zero-size present-skip is the caller's job"
    );
    // One dim zero (a collapsed pane / transient resize) ⇒ that axis floors to 1
    // while the other scales normally: per-axis min-1, no (0, …) extent.
    assert_eq!(
        drawable_size_px(0, 600, 2.0),
        (1, 1200),
        "zero width floors to 1 per C-DEG (max(1, round(0*scale))); the 600 axis \
         scales to 1200 — per-axis min-1, never a 0 extent"
    );
    assert_eq!(
        drawable_size_px(800, 0, 2.0),
        (1600, 1),
        "zero height floors to 1 per C-DEG; the 800 axis scales to 1600 — per-axis \
         min-1, never a 0 extent"
    );
}

#[test]
fn drawable_size_zero_dims_floor_to_one_even_for_nonsense_scale() {
    // A NaN / Inf / negative scale on a 0-dim window is doubly degenerate, but
    // C-DEG is unconditional: the result is always ≥ (1, 1), never a panic and
    // never a NaN-propagated wrap. A mutation that dropped the min-1 clamp would
    // surface here as a (0, 0) / wrapped result or a panic.
    assert_eq!(
        drawable_size_px(0, 0, f32::NAN),
        (1, 1),
        "0×0 @ NaN scale ⇒ (1, 1)"
    );
    assert_eq!(
        drawable_size_px(0, 600, f32::INFINITY),
        (1, 1),
        "zero width @ +Inf scale: both axes floor to 1 (0-dim ⇒ 1; +Inf product \
         is non-finite ⇒ 1)"
    );
    assert_eq!(
        drawable_size_px(800, 0, -1.0),
        (1, 1),
        "zero height @ neg scale: both axes floor to 1 (0-dim ⇒ 1; negative \
         product ⇒ 1)"
    );
}

// ----------------------------------------------------------------------------
// EDGE CLASS 2 — fractional scale rounds deterministically (winit convention).
// ----------------------------------------------------------------------------

#[test]
fn drawable_size_fractional_scale_rounds_at_half_boundary() {
    // 101 * 1.5 = 151.5 → round → 152 (floor would give 151, ceil 152 — the .5
    // boundary is exactly where round/floor/trunc disagree). Both dims land on
    // the .5 boundary so a single assertion discriminates round from floor/trunc.
    assert_eq!(
        drawable_size_px(101, 101, 1.5),
        (152, 152),
        "1.5×: 101*1.5=151.5 must round to 152 (winit `to_physical`); floor/trunc \
         would under-size to 151 and leave a 1px uncovered seam every frame"
    );

    // 100 * 1.5 = 150 exact (no rounding ambiguity) — pins the exact-integer
    // fractional case so a `+1`/`-1` off-by-one in the rounding path shows up.
    assert_eq!(
        drawable_size_px(100, 200, 1.5),
        (150, 300),
        "1.5×: exact products 150 / 300 — no off-by-one"
    );
}

#[test]
fn drawable_size_fractional_scale_rounds_down_below_half() {
    // 100 * 1.25 = 125 exact; 101 * 1.25 = 126.25 → round → 126 (round DOWN;
    // ceil would over-size to 127). Pins the round-down side of the boundary.
    assert_eq!(
        drawable_size_px(100, 101, 1.25),
        (125, 126),
        "1.25×: 100*1.25=125 exact, 101*1.25=126.25 rounds DOWN to 126 (not ceil 127)"
    );

    // 99 * 2.5 = 247.5 → round → 248 (round UP at the .5 boundary again, at a
    // different scale — guards a scale-specific rounding regression).
    assert_eq!(
        drawable_size_px(99, 100, 2.5),
        (248, 250),
        "2.5×: 99*2.5=247.5 rounds to 248, 100*2.5=250 exact"
    );
}

// ----------------------------------------------------------------------------
// EDGE CLASS 3 — very large dims: no u32 overflow; saturate at i32::MAX (the
// `RasterSurface::ensure` ceiling), never wrap, never panic.
// ----------------------------------------------------------------------------

#[test]
fn drawable_size_large_dims_saturate_at_i32_max_ceiling() {
    // A pathological input whose *unscaled* dim already exceeds i32::MAX once
    // scaled up. `u32::MAX` (4_294_967_295) at 2× = ~8.6e9, well past i32::MAX
    // (2_147_483_647). The recompute must SATURATE at `i32::MAX as u32`, the
    // exact ceiling `RasterSurface::ensure` clamps to (surface.rs:113), so the
    // downstream `i32` skia surface path consumes it without a wrap or panic.
    assert_eq!(
        drawable_size_px(u32::MAX, u32::MAX, 2.0),
        (I32_MAX_AS_U32, I32_MAX_AS_U32),
        "very-large dims @2× must saturate to i32::MAX ({I32_MAX_AS_U32}), matching \
         `RasterSurface::ensure`'s `i32::try_from(..).unwrap_or(i32::MAX)` clamp \
         (surface.rs:113) — never wrap through a lossy cast, never panic"
    );

    // An input that is ALREADY above i32::MAX at scale 1.0 (no scaling needed to
    // breach the ceiling): u32 value just past i32::MAX saturates to i32::MAX.
    let just_over_i32 = I32_MAX_AS_U32 + 1; // 2_147_483_648
    assert_eq!(
        drawable_size_px(just_over_i32, 100, 1.0),
        (I32_MAX_AS_U32, 100),
        "a width just past i32::MAX @1× saturates to i32::MAX; the small height is untouched"
    );

    // The boundary itself: exactly i32::MAX @1× stays i32::MAX (no off-by-one
    // saturation that would clip a legitimately-representable max dimension).
    assert_eq!(
        drawable_size_px(I32_MAX_AS_U32, 1, 1.0),
        (I32_MAX_AS_U32, 1),
        "exactly i32::MAX @1× is representable and must NOT be clipped below the ceiling"
    );
}

#[test]
fn drawable_size_large_dim_scaled_past_ceiling_saturates() {
    // A realistic-shaped breach: a large-but-plausible logical dim driven over
    // the ceiling by a high scale factor. 1_500_000_000 * 2.0 = 3.0e9 > i32::MAX
    // ⇒ saturate. The smaller dim scales normally (no false saturation).
    assert_eq!(
        drawable_size_px(1_500_000_000, 1000, 2.0),
        (I32_MAX_AS_U32, 2000),
        "1.5e9 @2× = 3.0e9 saturates to i32::MAX; the 1000-px dim scales normally to 2000 \
         (per-axis saturation, no cross-axis contamination)"
    );
}

#[test]
fn drawable_size_nonsense_scale_on_real_dims_clamps_to_min_one_not_wrap() {
    // A NaN / Inf / negative scale on a non-zero window is nonsense (never
    // produced by a real `scale_factor()`), but the recompute must floor to a
    // MINIMUM of 1 (per C-DEG) rather than wrap a NaN/Inf through `as u32`
    // (which is UB-shaped / produces a garbage value). The PRESERVED property is
    // "no NaN/Inf/negative wrap through `as u32`"; only the clamp TARGET changed
    // from 0 to 1 (C-DEG: metal_drawable_dims never returns (0, 0)). Pins the
    // defensive non-finite path distinct from the saturating-large path above.
    assert_eq!(
        drawable_size_px(800, 600, f32::NAN),
        (1, 1),
        "NaN scale on a real window floors to (1, 1) per C-DEG (no NaN-through-`as u32`)"
    );
    assert_eq!(
        drawable_size_px(800, 600, f32::INFINITY),
        (1, 1),
        "+Inf scale ⇒ +Inf product is non-finite ⇒ floors to (1, 1) (the `!is_finite()` \
         guard fires BEFORE the saturating-ceiling branch); a non-finite scale is nonsense \
         input, never wrapped through `as u32`"
    );
    assert_eq!(
        drawable_size_px(800, 600, -2.0),
        (1, 1),
        "negative scale ⇒ negative product ⇒ floors to (1, 1) (never a wrapping negative \
         `as u32`)"
    );
}

// ----------------------------------------------------------------------------
// CROSS-CHECK — the happy-path 1×/2×/3× still hold here too (so this edge-case
// seam is a strict superset guard, not a divergent re-spec of the same fn).
// ----------------------------------------------------------------------------

#[test]
fn drawable_size_integer_scales_unchanged_under_edge_seam() {
    assert_eq!(drawable_size_px(800, 600, 1.0), (800, 600), "1× identity");
    assert_eq!(drawable_size_px(800, 600, 2.0), (1600, 1200), "2× retina");
    assert_eq!(drawable_size_px(800, 600, 3.0), (2400, 1800), "3× retina");

    // Smallest non-degenerate window (1×1) must survive every integer scale —
    // distinguishes the C-DEG min-1 floor (a 0-dim axis floors to 1) from a
    // 1-dim window (which scales as a real, presentable drawable: 1*2 = 2).
    assert_eq!(
        drawable_size_px(1, 1, 2.0),
        (2, 2),
        "1×1 @2× is a real 2×2 drawable, not 1"
    );
}
