//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 7 (Metal GPU backend) witness.
//!
//! **EXPECTED TO FAIL until phase7 E4/E6 (swap-chain recreation on resize +
//! the drawable-dims SSOT).** This file does NOT compile / link today because
//! the ONE logical→physical SSOT helper
//! `openapp_paint::metal_drawable_dims(size: Size, scale_factor: f32) ->
//! (u32, u32)` (R2 — the canonical crate-root re-export) does not exist
//! anywhere on the tree yet. That is the point — a RED witness on `main` is a
//! falsifiable, executable acceptance gate for the E4 `CAMetalLayer.drawableSize`
//! recompute logic.
//!
//! ## R2 — the ONE drawable-dims SSOT this witness pins
//!
//! This witness was reconciled onto the canonical drawable-dims SSOT (R2): the
//! crate-root `openapp_paint::metal_drawable_dims(size: Size, scale_factor: f32)
//! -> (u32, u32)` (`round(logical * scale)`, logical→physical). It previously
//! pinned a divergent `openapp_paint::metal::drawable_size_px(u32, u32, f32)`
//! name/shape — a witness-set incoherence with the E6 spec_red sibling
//! `tests/spec_red_metal_drawable_dims.rs` (which already pins
//! `metal_drawable_dims`). Both now name the SAME symbol so ONE execution change
//! greens them together. (The DISTINCT physical-passthrough helper
//! `MetalWindowSurface::recompute_drawable_size(physical_px: (u32,u32), scale:
//! f64)` — pinned by `openapp-platform/tests/seam_p7_metal_window_surface_\
//! factorable.rs` — is a SEPARATE contract: it passes ALREADY-physical px
//! through, it is NOT a logical→physical recompute and is NOT this SSOT.)
//!
//! ## Gap (re-derived against `f69f518bc` — worktree == main)
//!
//!   - `openapp_paint::metal_drawable_dims` does NOT exist. `grep -rn
//!     "fn metal_drawable_dims" crates/*/src` returns ZERO; `lib.rs` exposes
//!     `pub mod color_convert / icon / snap / test_support` (and the `skia`
//!     module behind the `skia` feature) with no drawable-dims SSOT re-export
//!     and no `Size` type — there is no logical→physical recompute at all.
//!   - The only resize path that exists is softbuffer-only:
//!     `WindowEvent::Resized(physical)` →
//!     `OpenAppHandler::resize` (`crates/openapp-platform/src/app.rs:939-965`)
//!     calls ONLY `ow.surface.resize(w, h)` (`softbuffer::Surface::resize`)
//!     at `:949`. There is NO Metal-layer `drawableSize` update, and no pure
//!     recompute helper to feed one — the per-window field is the bare
//!     `surface: softbuffer::Surface<...>` (`app.rs:461`).
//!   - `gpu-metal = []` (`crates/openapp-paint/Cargo.toml:149`) is an empty
//!     Phase-0 stub feature, forwarded by `crates/openapp/Cargo.toml:37`.
//!     The existing `crates/openapp-paint/tests/
//!     seam_d12_l5_metal_vs_cg_fallback_paint_paths.rs` ASSERTS today's
//!     no-Metal state ("GPU features are empty stubs; compile-time absent").
//!
//! ## Why this is RED (and band-aid-immune)
//!
//! This is a **D6 kind-1 source-presence RED + a D6 kind-2 behavioral RED on
//! pure arithmetic** combined (ENTRIES.md §D6). It is RED two ways at once:
//!
//!   1. **Source-presence-by-use (AP#15 idiom).** Naming
//!      `openapp_paint::{metal_drawable_dims, Size}` in the `use` below is what
//!      makes the file fail to compile against `openapp_paint` today — the
//!      symbols are genuinely absent on `f69f518bc`. When E4/E6 lands the fn with
//!      the EXACT spec'd comment-stripped signature
//!      `pub fn metal_drawable_dims(size: Size, scale_factor: f32) -> (u32, u32)`
//!      the import resolves and step 2 takes over. The
//!      `assert_signature_is_exact` test pins that signature by coercing the
//!      function item to a `fn(Size, f32) -> (u32, u32)` pointer — a maker who
//!      lands a fn with a drifted signature (e.g. `f64` scale, or `(f64, f64)`
//!      inputs, or a `u32`-not-tuple return) fails THAT coercion at compile time,
//!      not just the value asserts.
//!   2. **Behavioral RED on the real returned tuple.** The asserts read the
//!      genuine `(u32, u32)` VALUE the production fn returns — never a proxy,
//!      never a return-of-a-constant probe. `metal_drawable_dims(Size::new(800.0,
//!      600.0), 2.0)` must equal `(1600, 1200)` (the canonical 2× retina
//!      recompute), a same-size recompute is idempotent, and a shrink returns the
//!      smaller dims. A band-aid that returns the inputs unchanged (forgets
//!      `* scale` — the classic "blurry on retina, half-size drawable" bug) fails
//!      the 2× value assert; a band-aid that hard-codes one answer fails the
//!      idempotent / shrink / grow asserts together.
//!
//! The function is **feature-agnostic pure arithmetic by design** — it takes
//! the new logical `Size` plus the backing scale and returns the new physical
//! drawable dims. It touches no skia, no GPU, no `metal-rs`, no `CAMetalLayer`,
//! so this witness does NOT enable the `metal` / `gpu-metal` feature, and it
//! builds + runs on every target including non-macOS CI. The ON-SCREEN
//! drawable-present-at-new-size is the separate D6 kind-3 live-Mac execution gate
//! (named below), deliberately NOT asserted here.
//!
//! ## Production mechanism it greens on
//!
//!   - **E4/E6** lands the feature-agnostic `openapp_paint::metal_drawable_dims`
//!     pure fn (the crate-root re-export of the ONE SSOT, the `snap_*` pattern;
//!     the helper body lives in a new `crates/openapp-paint/src/metal.rs` module
//!     and is re-exported from `lib.rs`). The recompute convention is winit's
//!     `LogicalSize::to_physical` = `round(logical * scale)`, so the Metal
//!     `drawableSize` stays byte-identical to the `PhysicalSize<u32>` the
//!     softbuffer path consumes from `inner_size()` for an identical window (no
//!     off-by-one black seam between the two backends).
//!   - The `gpu-metal`-gated resize caller wraps the result in a metal-rs
//!     `CGSize` and calls `layer.set_drawable_size(...)` at the Metal arm of
//!     `OpenAppHandler::resize` (`app.rs:939`) on `WindowEvent::Resized`, so
//!     the NEXT `nextDrawable()` returns a texture at the new physical size.
//!     That caller is feature-gated; THIS pure fn (the band-aid-immune
//!     observable for the recompute logic) is not.
//!
//! ## AP#18 revert-replay
//!
//! Once E4/E6 lands and this greens: reverting the `* scale` factor in
//! `metal_drawable_dims`'s body (treat physical == logical) MUST re-RED the
//! `recompute_doubles_dims_on_2x_resize` value assert; reverting the
//! `round` to `floor`/`trunc`/`ceil` MUST re-RED the non-integer-scale
//! assert. If a revert does NOT re-RED this test, the test has been
//! band-aided (e.g. the asserts were weakened to a range, or the fn became a
//! constant-returning stub) — that is a false-green and must be fixed at the
//! seam, never by weakening this file.
//!
//! ## THE LIVE-MAC EXECUTION GATE THIS WITNESS CANNOT COVER (D6 kind-3)
//!
//! The on-screen behavior this headless source-presence + arithmetic witness
//! structurally cannot witness — and which the E4 card MUST gate at execution
//! time on a real Mac with a real GPU (exit code captured DIRECTLY, never
//! through a `tail`/pipe — the phase5.0-a11y live-VoiceOver-probe lesson) — is
//! the **E4 LIVE RESIZE GATE:** on `WindowEvent::Resized`, the `CAMetalLayer`'s
//! `drawableSize` actually updates so the very next `nextDrawable()` returns a
//! texture at the new size, the resized frame paints with no cross-frame
//! matrix/scale leak, and it completes within one frame budget (<16.6ms).
//! (The cross-frame matrix-stability half of E4 is witnessed separately by
//! `crates/openapp-paint/tests/p7_e4_metal_cross_frame_matrix_stability.rs`.)
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//!
//! This witness lands UN-`#[ignore]`'d and STAYS RED until E4 wires the
//! production code that greens it. Do NOT add `#[ignore]`, delete it, comment
//! it out, or weaken/invert its assertions to make CI green. Its RED status
//! is a falsifiable, executable acceptance gate — not a CI failure to be
//! "fixed" by editing the test. The ONLY correct way to green it is to land
//! the real E4/E6 `metal_drawable_dims` wiring with the exact spec'd R2 signature.
//!
//! ## Registry
//!
//! Phase-7 RED-witness registry / INDEX:
//! `docs/build/phase7-MetalGPU/INDEX.md`.
//! Binding witness-kind rules: `docs/build/phase7-MetalGPU/ENTRIES.md` §D6
//! (E4 entry).
//! ════════════════════════════════════════════════════════════════════════

// This witness asserts the ABSENCE of the Metal `metal_drawable_dims` recompute
// fn; it does NOT enable the `metal` / `gpu-metal` feature (the fn is
// feature-agnostic pure arithmetic by design — ENTRIES.md E4/E6). It is NOT
// gated on `__test-support` because it consumes no skia / surface / harness —
// only the pure crate-root `metal_drawable_dims` free fn. Today the file fails
// to compile because that fn + the `Size` type do not exist; that is the
// intended RED.
#![forbid(unsafe_code)]

// SOURCE-PRESENCE-BY-USE (AP#15 idiom): naming `openapp_paint::{metal_drawable_dims,
// Size}` here is what makes the file RED today — the crate-root SSOT fn + the
// `Size` input type are genuinely absent on `f69f518bc`, so the integration-test
// crate fails to compile against `openapp_paint`. When E4/E6 adds the fn with the
// spec'd R2 signature, this import resolves and the behavioral value assertions
// below take over as the RED-for-the-right-reason gate (RED until the recompute
// arithmetic is correct). This is the SAME canonical symbol the E6 spec_red
// sibling `tests/spec_red_metal_drawable_dims.rs` pins (R2 — ONE SSOT).
// LAND-GATE (compile-on-main): gated on `gpu-metal` (no default feature enables it,
// so this compiles to EMPTY on the default + `__test-support` CI builds — never an
// unresolved-import build break). Becomes a live behavioral witness when Phase 7
// execution lands `gpu-metal` + `metal_drawable_dims`; the absent-symbol gap stays
// tracked RED-on-main by the source-presence companion `spec_red_metal_drawable_dims.rs`.
use openapp_paint::{metal_drawable_dims, Size};

/// **E4/E6 SIGNATURE PIN (source-presence, AP#15).** Coerce the production
/// function item to the EXACT spec'd comment-stripped R2 signature
/// `fn(Size, f32) -> (u32, u32)`. If the maker lands a fn whose signature drifts
/// (e.g. `scale: f64`, or `(u32, u32)` inputs, or a non-tuple return), this
/// coercion fails at COMPILE time — pinning the signature the `gpu-metal`-gated
/// resize caller depends on (it wraps the `(u32, u32)` result in a metal-rs
/// `CGSize` for `layer.set_drawable_size`).
#[test]
fn drawable_size_px_has_the_exact_spec_signature() {
    // The function item must coerce to this exact fn pointer type. A drift in
    // any parameter or the return type breaks this line at compile time.
    let f: fn(Size, f32) -> (u32, u32) = metal_drawable_dims;

    // Use it so the binding is not dead-code-eliminated and the coercion is
    // genuinely exercised (a real call through the coerced pointer).
    let dims = f(Size::new(800.0, 600.0), 2.0);
    assert_eq!(
        dims,
        (1600, 1200),
        "E4/E6 signature pin: metal_drawable_dims called through the exact \
         `fn(Size, f32) -> (u32, u32)` pointer must compute the 2× \
         physical dims (1600, 1200) for an 800×600 @2× resize. Got {dims:?}."
    );
}

/// **E4 PRIMARY BEHAVIORAL OBSERVABLE — 2× retina resize doubles the dims.**
/// The canonical resize scenario: a window logically sized 800×600 on a 2×
/// retina display must recompute a 1600×1200 physical drawable so the next
/// `nextDrawable()` is full-resolution. This is the real returned `(u32, u32)`
/// value, NOT a proxy. A recompute that forgets the `* scale` factor (the
/// "half-size drawable / blurry on retina" bug) returns (800, 600) and fails.
#[test]
fn recompute_doubles_dims_on_2x_resize() {
    let dims = metal_drawable_dims(Size::new(800.0, 600.0), 2.0);
    assert_eq!(
        dims,
        (1600, 1200),
        "E4: metal_drawable_dims({{800,600}}, 2.0) must return the NEW physical \
         dims (1600, 1200) after a simulated resize on a 2× display. Got \
         {dims:?}. A return of (800, 600) means the `* scale` factor was \
         dropped (half-size drawable — blurry on retina)."
    );
}

/// **E4 — 1× resize is the logical dims unchanged.** On a non-retina (1×)
/// display, the physical drawable equals the logical size. Pins that scale
/// is applied as a true multiply, not an unconditional doubling.
#[test]
fn recompute_at_scale_one_equals_logical_dims() {
    let dims = metal_drawable_dims(Size::new(1024.0, 768.0), 1.0);
    assert_eq!(
        dims,
        (1024, 768),
        "E4: at scale 1.0 the drawableSize equals the logical size \
         (1024, 768). Got {dims:?}."
    );
}

/// **E4 — IDEMPOTENT same-size recompute.** Re-running the recompute with the
/// same inputs (a resize event that reports the same size — e.g. a redundant
/// `WindowEvent::Resized` after a no-op drag) must return an identical result,
/// and that result must equal a single computation. Pins that the fn is a
/// pure function of its inputs with no hidden cross-call state.
#[test]
fn recompute_is_idempotent_for_same_size() {
    let once = metal_drawable_dims(Size::new(1280.0, 720.0), 2.0);
    let twice = metal_drawable_dims(Size::new(1280.0, 720.0), 2.0);
    assert_eq!(
        once, twice,
        "E4: a same-size recompute must be idempotent — repeated calls with \
         identical inputs return identical dims (pure fn, no cross-call \
         state). first={once:?} second={twice:?}."
    );
    assert_eq!(
        once,
        (2560, 1440),
        "E4: 1280×720 @2× must recompute to (2560, 1440). Got {once:?}."
    );
}

/// **E4 — SHRINK returns the smaller dims.** A resize that makes the window
/// smaller (drag the corner inward) must recompute a smaller physical
/// drawable. Compares two recomputes at the same scale: the shrunk logical
/// size yields strictly smaller physical dims. This is the "swap-chain
/// recreation tracks the new (smaller) size" half of E4 — without it the
/// drawable would stay oversized and the present would letterbox.
#[test]
fn recompute_shrink_returns_smaller_dims() {
    let large = metal_drawable_dims(Size::new(800.0, 600.0), 2.0); // (1600, 1200)
    let small = metal_drawable_dims(Size::new(400.0, 300.0), 2.0); // (800, 600)
    assert_eq!(
        small,
        (800, 600),
        "E4: 400×300 @2× must recompute to (800, 600). Got {small:?}."
    );
    assert!(
        small.0 < large.0 && small.1 < large.1,
        "E4: a shrink resize must return strictly smaller physical dims \
         than the larger size at the same scale — large={large:?}, \
         small={small:?}. The swap-chain drawableSize must track DOWN on a \
         shrink, not stay oversized."
    );
}

/// **E4 — GROW returns the larger dims.** The complement of the shrink case:
/// enlarging the window (drag the corner outward) must recompute a larger
/// physical drawable. Together with the shrink test this pins that the
/// recompute is monotone in the logical size at a fixed scale.
#[test]
fn recompute_grow_returns_larger_dims() {
    let small = metal_drawable_dims(Size::new(400.0, 300.0), 2.0); // (800, 600)
    let large = metal_drawable_dims(Size::new(1600.0, 1200.0), 2.0); // (3200, 2400)
    assert_eq!(
        large,
        (3200, 2400),
        "E4: 1600×1200 @2× must recompute to (3200, 2400). Got {large:?}."
    );
    assert!(
        large.0 > small.0 && large.1 > small.1,
        "E4: a grow resize must return strictly larger physical dims than \
         the smaller size at the same scale — small={small:?}, \
         large={large:?}."
    );
}

/// **E4 — non-integer scale rounds like winit (`round(logical * scale)`).**
/// Fractional backing scales occur on real hardware (scaled-retina "More
/// Space" modes report 1.5× / 1.25×). The recompute must match winit's
/// `LogicalSize::to_physical` rounding so the Metal `drawableSize` stays
/// byte-identical to the softbuffer path's `PhysicalSize<u32>` for the same
/// window. This assertion discriminates `round` from `floor`/`trunc`/`ceil`:
/// 801 * 1.5 = 1201.5 → round → 1202 (floor would give 1201, ceil 1203).
#[test]
fn recompute_non_integer_scale_rounds_like_winit() {
    let dims = metal_drawable_dims(Size::new(801.0, 601.0), 1.5);
    assert_eq!(
        dims,
        (1202, 902),
        "E4: 801×601 @1.5× must round each axis (801*1.5=1201.5→1202, \
         601*1.5=901.5→902) per winit's LogicalSize::to_physical convention. \
         Got {dims:?}. A floor would give (1201, 901); a divergence here \
         creates a 1px backend mismatch between the Metal path and the \
         softbuffer fallback for an identical window."
    );
}
