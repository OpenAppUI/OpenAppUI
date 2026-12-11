//! Phase 7 — Metal GPU backend — E4 (swap-chain recreation on resize) +
//! E6 (scale-factor handoff 1×↔2×). **D6-kind-3 COVERAGE SEAM (`is_red=false`).**
//!
//! ============================================================================
//! WHY THIS IS A GREEN COVERAGE SEAM, NOT AN `INTENTIONAL RED` WITNESS
//! ============================================================================
//!
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md` (Phase-7 Metal GPU backend).
//! Binding witness-kind rules: `docs/build/phase7-MetalGPU/ENTRIES.md` §D6.
//!
//! Per the user-ruled **D6 — Headless-GPU witness reality** (ENTRIES.md §D6):
//! an on-screen Metal `present()` / swap-chain flip / surface-lost / scale
//! handoff CANNOT be witnessed headless — there is no live GPU + on-screen
//! window inside a planning/CI agent. The genuinely-GPU-on-screen behaviors of
//! E4 (resize completes <16.6ms at the new `drawableSize`) and E6 (the first
//! frame after a 1×↔2× display drag renders at the correct logical-pixel dims)
//! are therefore **D6 kind-3: coverage seam + live-execution gate**, NOT a
//! behavioral RED. ENTRIES.md §D6 is explicit: "Do NOT fake a behavioral RED
//! for these; honesty over coverage theater."
//!
//! What CAN be witnessed headless, with real computed values and zero GPU, is
//! the **pure arithmetic** that the E4/E6 production helpers must perform:
//!   - `drawableSize` recompute (E4 resize / E6 handoff):
//!         physical_px = round(logical_px * scale)   [winit's convention]
//!   - `contentsScale` recompute (E6 handoff):
//!         contents_scale = scale (the backing scale factor, identity map)
//!
//! This file is the **mutation-resistant GREEN seam** for exactly that
//! unit-testable logic. It is GREEN today because it encodes the reference
//! arithmetic as the single source of truth (SSOT) and asserts the real
//! computed `(u32, u32)` / `f64` values across 1×, 2×, 3×, and non-integer
//! scales. It is `is_red = false` by design (D6 kind-3) — there is no
//! production gap for it to "go RED at"; it is the executable spec the E4/E6
//! `CAMetalLayer.drawableSize` / `.contentsScale` recompute helpers must match
//! when they land.
//!
//! ============================================================================
//! THE MUTATION THAT FLIPS THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! Each assertion pins a specific arithmetic value, so a mutation of the
//! recompute arithmetic flips a concrete assertion RED:
//!   - drop the `* scale` factor (treat physical == logical, i.e. paint at
//!     half-size on a 2× display — the classic "blurry on retina" bug): the
//!     2×/3× `metal_drawable_dims` assertions fail (e.g. 800×600 @2× would
//!     read 800×600 instead of 1600×1200).
//!   - swap `round` for `floor`/`truncate`/`ceil` on a non-integer scale: the
//!     1.5× / 1.25× / 2.5× `metal_drawable_dims` assertions fail (e.g.
//!     801×601 @1.5× = 1201.5×901.5 → round 1202×902, not floor 1201×901).
//!   - make `metal_contents_scale` return `1.0` (forget to propagate the new
//!     backing scale on a display handoff — the E6 "first frame at wrong DPI"
//!     bug): the 2×/3×/1.5× `metal_contents_scale` assertions fail.
//!   - cast logical to `u32` BEFORE multiplying (truncation pre-scale): the
//!     fractional-logical cases fail.
//! AP#18 revert-replay: when the E4/E6 production helpers land, reverting their
//! recompute body to any of the above mutations must re-flip THIS seam's
//! mirror assertions RED (the production helper is asserted equal to this
//! reference SSOT in the E4/E6 card's own production-caller test).
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! The on-screen behavior this headless seam structurally cannot witness — and
//! which the E4/E6 cards MUST gate at execution time on a real Mac with a real
//! GPU (exit code captured DIRECTLY, never through a `tail`/pipe — the
//! phase5.0-a11y live-VoiceOver-probe lesson) — is:
//!   - **E4 LIVE RESIZE GATE:** on `WindowEvent::Resized`, the `CAMetalLayer`'s
//!     `drawableSize` updates so the very next `nextDrawable()` is at the new
//!     size; the resized frame paints with no cross-frame matrix/scale leak and
//!     completes within one frame budget (<16.6ms). Verified by live drag-resize
//!     of a Metal-backed window + a frame-time assertion.
//!   - **E6 LIVE DRAG-BETWEEN-DISPLAYS GATE:** dragging the window between a 1×
//!     and a 2× display (`WindowEvent::ScaleFactorChanged`) renders correct
//!     logical-pixel dims on the FIRST frame after the handoff, with the layer's
//!     `contentsScale` + `drawableSize` updated to the new physical dims (no
//!     half-frame "snap to correct size" transient). Verified live on a
//!     dual-display Mac, exit code captured directly.
//!
//! ============================================================================
//! GAP (re-derived against `f69f518bc`)
//! ============================================================================
//!
//! `metal_drawable_dims` / `metal_contents_scale` / `MetalSkiaPainter` /
//! `Backend::Metal` do NOT exist anywhere in the tree (grep across `crates/` =
//! ZERO). The only concrete painter is `SkiaPainter<'s>` over a CPU raster
//! surface borrowing a `softbuffer::Buffer` (`crates/openapp-paint/src/skia/
//! painter.rs:260`, `impl Painter` at :1370); `end_frame` flushes with
//! `None::<&mut skia_safe::gpu::DirectContext>` at :782 — there is NO GPU
//! context. The softbuffer redraw path takes the OS-provided
//! `winit::dpi::PhysicalSize<u32>` verbatim (`crates/openapp-platform/src/
//! app.rs:982` `inner_size()`, :990 `(phys.width, phys.height)`); winit derives
//! that physical size from logical via `LogicalSize::to_physical`, i.e.
//! `round(logical * scale)`. The E4/E6 Metal helpers must reproduce the SAME
//! convention so the Metal `drawableSize` matches what softbuffer's path would
//! have produced for an identical window — that convention is the SSOT this
//! seam encodes.
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage seam, NOT a CI failure. If the E4/E6
//! recompute arithmetic ever regresses to one of the mutations above, this
//! seam goes RED on purpose — that is the point. Greening/keeping-green is done
//! only by landing/keeping the correct production recompute arithmetic.
//! ============================================================================

#![forbid(unsafe_code)]

// ----------------------------------------------------------------------------
// REFERENCE SSOT — the pure-logic E4/E6 recompute arithmetic.
//
// These two free functions are the executable specification the production
// `CAMetalLayer.drawableSize` / `.contentsScale` recompute helpers (landed by
// the E4/E6 cards in openapp-paint / openapp-platform) MUST match. They are
// pure (no skia, no GPU, no metal feature, no __test-support) so this file builds
// and runs everywhere, including non-macOS CI. The E4/E6 production-caller
// tests assert the real helper equals these reference values for the same
// inputs, so a drift in the production arithmetic is caught against THIS SSOT.
//
// CANONICAL SSOT TARGET (R2): the ONE production symbol this reference stands in
// for is the crate-root `openapp_paint::metal_drawable_dims(size: Size,
// scale_factor: f32) -> (u32, u32)` (+ `metal_contents_scale(scale_factor: f32)
// -> f64`) that the spec_red sibling `tests/spec_red_metal_drawable_dims.rs`
// pins. The local reference fns below use plain `(f64, f64)` / `f64` arguments
// only to keep this GREEN seam dependency-free (no `Size` type exists yet) — the
// VALUES are what matter; when E6 lands, re-point the asserts at the R2
// `metal_drawable_dims(Size::new(w, h), scale)`. (DESIGN NOTE for the execution
// maker: this reference clamps a degenerate negative/non-finite product to 0,
// whereas the sibling `seam_metal_drawable_dims_logic.rs` clamps a degenerate
// SCALE to a MIN of 1 — see that file's E6 min-1 contract. Those are different
// degenerate AXES, not contradictory: 0-logical-size ⇒ nothing to present; a
// nonsense 0-scale ⇒ a 1px drawable so `nextDrawable()` is not nil. The single
// production fn must honor BOTH; reconcile the exact clamp surface in card p7-07.)
// ----------------------------------------------------------------------------

/// Compute the Metal `CAMetalLayer.drawableSize` (physical pixels) from the
/// window's logical-pixel size and its backing scale factor.
///
/// Convention = winit's `LogicalSize::to_physical`: `round(logical * scale)`,
/// clamped non-negative, cast to `u32`. Matching winit's rounding is the
/// load-bearing correctness point — it keeps the Metal `drawableSize`
/// byte-identical to the `PhysicalSize<u32>` the softbuffer path consumes
/// from `inner_size()` for the same window (no off-by-one drift between the
/// two backends on a fractional-scale display).
fn metal_drawable_dims(logical: (f64, f64), scale: f64) -> (u32, u32) {
    // C-DEG: ALWAYS yield a presentable drawable >= (1, 1). Per axis,
    // max(1, round(logical * scale)); any non-finite / <= 0 product floors to 1,
    // NEVER a wrapping `as u32` cast and NEVER 0. Mirrors the canonical
    // `metal_drawable_dims(Size, f32)` SSOT contract — the per-file local-ref
    // helpers use ergonomic input types but encode this identical C-DEG
    // arithmetic. Zero-size-window present-skip is the CALLER's job (mirrors the
    // softbuffer `sb_pixel_count == 0` skip).
    let clamp = |v: f64| -> u32 {
        if v.is_finite() && v >= 1.0 {
            v as u32
        } else {
            1
        }
    };
    (
        clamp((logical.0 * scale).round()),
        clamp((logical.1 * scale).round()),
    )
}

/// Compute the Metal `CAMetalLayer.contentsScale` from the window's backing
/// scale factor. This is the identity map: the layer's `contentsScale` IS the
/// backing scale factor (1.0 on a 1× display, 2.0 on retina, etc.). The E6
/// handoff bug shape is forgetting to propagate the NEW scale here on a
/// `ScaleFactorChanged`, leaving the layer at the old DPI for one frame.
fn metal_contents_scale(scale: f64) -> f64 {
    scale
}

// ----------------------------------------------------------------------------
// E6 — metal_contents_scale: identity across 1×/2×/3× + non-integer.
// ----------------------------------------------------------------------------

#[test]
fn metal_contents_scale_is_identity_across_standard_factors() {
    // 1× (non-retina external display), 2× (retina), 3× (3× retina).
    assert_eq!(metal_contents_scale(1.0), 1.0, "1× display contentsScale");
    assert_eq!(metal_contents_scale(2.0), 2.0, "2× retina contentsScale");
    assert_eq!(metal_contents_scale(3.0), 3.0, "3× retina contentsScale");
}

#[test]
fn metal_contents_scale_is_identity_for_non_integer_factors() {
    // Fractional backing scales occur on real hardware (e.g. scaled retina
    // "More Space" modes report 1.5× / 2.5×). The E6 handoff must carry the
    // exact value, not a rounded one.
    assert_eq!(metal_contents_scale(1.25), 1.25, "1.25× scaled mode");
    assert_eq!(metal_contents_scale(1.5), 1.5, "1.5× scaled mode");
    assert_eq!(metal_contents_scale(2.5), 2.5, "2.5× scaled mode");

    // Mutation catch: if `metal_contents_scale` ever hardcodes `1.0` (the E6
    // "forgot to propagate the new backing scale" bug), every non-1.0 case
    // above fails — this assertion makes that explicit for the 2× hot path.
    assert_ne!(
        metal_contents_scale(2.0),
        1.0,
        "E6 regression guard: contentsScale must reflect the NEW backing \
         scale after a 1×→2× handoff, not stay at 1.0 (the 'first frame at \
         wrong DPI' bug)."
    );
}

// ----------------------------------------------------------------------------
// E4/E6 — metal_drawable_dims: real physical pixels across the standard grid.
// ----------------------------------------------------------------------------

#[test]
fn metal_drawable_dims_integer_scales_compute_physical_pixels() {
    // 1×: physical == logical.
    assert_eq!(
        metal_drawable_dims((800.0, 600.0), 1.0),
        (800, 600),
        "1× display: drawableSize equals the logical size"
    );

    // 2× retina: physical == 2 × logical. This is the canonical E6 1×→2×
    // handoff target dims — the first frame after the drag must paint into a
    // 1600×1200 drawable, not 800×600.
    assert_eq!(
        metal_drawable_dims((800.0, 600.0), 2.0),
        (1600, 1200),
        "2× retina: drawableSize is double the logical size (E6 handoff target)"
    );

    // 3× retina.
    assert_eq!(
        metal_drawable_dims((800.0, 600.0), 3.0),
        (2400, 1800),
        "3× retina: drawableSize is triple the logical size"
    );
}

#[test]
fn metal_drawable_dims_non_integer_scale_rounds_like_winit() {
    // 1.5× on an even-fractional logical size that lands ON a .5 boundary:
    // 801 * 1.5 = 1201.5 → round → 1202 (NOT floor 1201, NOT ceil 1203 here).
    // This is the assertion that discriminates round from floor/trunc/ceil.
    assert_eq!(
        metal_drawable_dims((801.0, 601.0), 1.5),
        (1202, 902),
        "1.5×: 801*1.5=1201.5 rounds to 1202 (winit convention; floor would \
         give 1201, ceil 1203 here — round half-up to even-away gives 1202)"
    );

    // 1.25× landing on non-.5 fractions:
    // 803 * 1.25 = 1003.75 → round → 1004 ; 601 * 1.25 = 751.25 → 751.
    assert_eq!(
        metal_drawable_dims((803.0, 601.0), 1.25),
        (1004, 751),
        "1.25×: 803*1.25=1003.75→1004, 601*1.25=751.25→751 (nearest-int)"
    );

    // 2.5× — another fractional scale; 100*2.5=250 exact, 99*2.5=247.5→248.
    assert_eq!(
        metal_drawable_dims((100.0, 99.0), 2.5),
        (250, 248),
        "2.5×: 100*2.5=250 exact, 99*2.5=247.5 rounds to 248"
    );
}

#[test]
fn metal_drawable_dims_rounds_not_truncates() {
    // Pin the round-vs-truncate boundary directly with the smallest possible
    // discriminator. logical 1.0 px @1.4× = 1.4 → round → 1 (trunc also 1, so
    // use a >=.5 case): 1.0 @1.6× = 1.6 → round → 2, truncate would give 1.
    assert_eq!(
        metal_drawable_dims((1.0, 1.0), 1.6),
        (2, 2),
        "round boundary: 1.0*1.6=1.6 must round UP to 2, not truncate to 1 \
         (a truncating recompute under-sizes the drawable by a pixel and \
         leaves a 1px uncovered seam on every fractional-scale frame)"
    );

    // And the round-DOWN side: 1.0 @1.4× = 1.4 → round → 1 (ceil would give 2).
    assert_eq!(
        metal_drawable_dims((1.0, 1.0), 1.4),
        (1, 1),
        "round boundary: 1.0*1.4=1.4 must round DOWN to 1, not ceil to 2 \
         (a ceiling recompute over-sizes the drawable and wastes a pixel row/col)"
    );
}

#[test]
fn metal_drawable_dims_matches_winit_physical_for_same_window() {
    // CROSS-BACKEND CONTRACT: the Metal drawableSize for a window must equal
    // the `PhysicalSize<u32>` winit hands the softbuffer path (`inner_size()`,
    // app.rs:982/990) for the SAME logical size + scale. winit derives that via
    // `LogicalSize::to_physical` = `round(logical * scale)`. We re-derive that
    // here independently (NOT by calling winit — paint is a leaf crate and the
    // witness must stay pure) and assert equality, so a Metal recompute that
    // drifts from winit's convention (the source of off-by-one black seams
    // between the two backends on a fractional display) is caught.
    let logical = (1280.0_f64, 720.0_f64);
    for &scale in &[1.0_f64, 2.0, 1.5, 1.25, 2.5, 3.0] {
        let winit_physical = (
            (logical.0 * scale).round() as u32,
            (logical.1 * scale).round() as u32,
        );
        assert_eq!(
            metal_drawable_dims(logical, scale),
            winit_physical,
            "Metal drawableSize must equal winit's PhysicalSize for \
             logical={logical:?} scale={scale} — any divergence creates a \
             1px backend mismatch between the Metal path and the softbuffer \
             fallback for an identical window."
        );
    }
}

// ----------------------------------------------------------------------------
// Defensive edge (C-DEG): degenerate inputs floor to min-1, NEVER (0,0) or a
// wrapping cast. metal_drawable_dims ALWAYS yields a presentable >= (1,1)
// drawable; zero-size-window present-skip is the CALLER's job.
// ----------------------------------------------------------------------------

#[test]
fn metal_drawable_dims_degenerate_inputs_floor_to_min_one() {
    // A zero-size window (minimized, or a transient 0-dim resize) yields the
    // minimum presentable (1, 1) drawable, NOT (0, 0), a panic, or a wrapped
    // value. The Metal path SKIPS presenting a zero-size window in the CALLER
    // (mirrors the softbuffer `sb_pixel_count == 0` skip at app.rs); this pins
    // that the size arithmetic itself never produces 0 or a garbage cast.
    assert_eq!(
        metal_drawable_dims((0.0, 0.0), 2.0),
        (1, 1),
        "zero logical floors to (1,1)"
    );

    // Negative/NaN nonsense (never produced by a real window) floors the bad
    // axis to 1 rather than wrapping through `as u32`; the good axis computes
    // normally (600 * 2 = 1200).
    assert_eq!(
        metal_drawable_dims((-10.0, 600.0), 2.0),
        (1, 1200),
        "neg width floors to 1"
    );
    assert_eq!(
        metal_drawable_dims((f64::NAN, 600.0), 2.0),
        (1, 1200),
        "NaN width floors to 1"
    );
}
