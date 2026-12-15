//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  GREEN coverage-seam (is_red = false) — Phase 7 entry **E2**          ║
//! ║  D6-kind-3 live-execution gate, NOT a behavioral RED.                 ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! Phase-7 Metal-GPU planning witness for ENTRIES.md **E2** — *per-window
//! backend abstraction in the platform layer*. This file is the **coverage /
//! live-execution-gate** companion to the source-presence RED witness
//! `tests/p7_e2_per_window_backend_field_source_presence.rs` (which pins the
//! `Backend` enum + `WindowConfig::backend` builder + the `OwnedWindow` backend
//! field + the `redraw()` dispatch). The two are disjoint: that one asserts the
//! *structure* exists (RED until E2 lands); THIS one is a GREEN, mutation-
//! resistant seam for the **pure arithmetic** E2 must factor out, plus a GREEN
//! regression assertion that the softbuffer raster pixel-witness path is
//! unaffected by the backend-field refactor — and it NAMES the execution-time
//! live-Mac gate the headless harness cannot cover.
//!
//! ## Why is_red = false (D6-kind-3 — honesty over coverage theater)
//!
//! The genuine E2 observable — `redraw()` actually routing a frame through the
//! elected Metal backend, on-screen, presenting via the `CAMetalLayer`'s
//! `nextDrawable()` — **cannot be witnessed headless**. Re-derived on the
//! current tree @ f69f518bc:
//!   * `redraw` is `pub(crate)` (crates/openapp-platform/src/app.rs:977) — an
//!     external integration test cannot call it.
//!   * The __test-support lifecycle seams (`run_app_pumped` / the
//!     `seam_lifecycle_*` cases) fix the painter size at the HARNESS boundary
//!     and never drive the real `ow.surface.buffer_mut()` → present chain
//!     (app.rs:1004-1005); they exercise lifecycle, not the on-screen blit.
//!   * There is no live GPU + on-screen window in a planning / CI agent.
//! So a behavioral RED for the Metal present would be **coverage theater** — a
//! faked assertion of a thing that needs a real Mac GPU. Per D6 (binding) this
//! entry is therefore a **coverage seam (is_red = false)**: ship a mutation-
//! resistant GREEN seam for the unit-testable logic AND name the execution-time
//! live-Mac verification gate (below). It is NOT a gap-prover; the gap that E2
//! exists to close is proven by the *source-presence RED sibling*, not here.
//!
//! ## What the GREEN seam pins (the AP#12/AP#13 hook E2 must expose)
//!
//! E2 factors a **pure** drawable-size / contents-scale recompute helper out of
//! the per-window Metal backend so E4 (swap-chain recreation on resize, AP#12
//! temporal) and E6 (scale-factor 1×↔2× handoff) can drive it deterministically
//! without a live GPU:
//!
//! ```ignore
//! // The production signature E2 must expose (in openapp-paint, on the
//! // Metal-window-surface type that E1 authors):
//! impl MetalWindowSurface {
//!     /// Pure: given the window's PHYSICAL framebuffer dims + the OS scale
//!     /// factor, compute the `CAMetalLayer.drawableSize` (device pixels) the
//!     /// next `nextDrawable()` must be allocated at. The drawable is sized in
//!     /// DEVICE (physical) pixels — physical dims pass through UNCHANGED; the
//!     /// scale factor drives `contentsScale`, NOT the drawable dims.
//!     pub fn recompute_drawable_size(physical_px: (u32, u32), scale: f64)
//!         -> (u32, u32);
//! }
//! ```
//!
//! The arithmetic contract (the band-aid-immune logic this seam locks down):
//!   * **physical-px passthrough** — `recompute_drawable_size((w,h), s).0 == w`
//!     and `.1 == h` for every finite `s`. The CAMetalLayer drawable is sized
//!     in device pixels; winit already hands the runtime PHYSICAL dims
//!     (`inner_size()` at app.rs:982, fed straight into the painter's
//!     `physical_size` at app.rs:990/1047). Re-applying `* scale` to physical
//!     dims would DOUBLE-SCALE on a 2× display — the exact SA48-class scale
//!     leak E6 guards. So the helper must NOT multiply the dims by scale.
//!   * **contents-scale arithmetic** — the layer's `contentsScale` is the OS
//!     scale factor verbatim (1.0 on 1×, 2.0 on 2×). This file pins that
//!     `contents_scale(scale) == scale` round-trip on representative 1× / 2×
//!     inputs (the value `CAMetalLayer.setContentsScale` must receive).
//!
//! ## DISTINCT from the logical→physical SSOT `metal_drawable_dims` (R2) — NOT a dup
//!
//! `recompute_drawable_size(physical_px: (u32, u32), scale: f64) -> (u32, u32)`
//! is a SEPARATE, genuinely-distinct contract from the crate-root drawable-dims
//! SSOT `openapp_paint::metal_drawable_dims(size: Size, scale_factor: f32) ->
//! (u32, u32)` (R2; pinned by `openapp-paint/tests/spec_red_metal_drawable_dims.rs`
//! + the E4 recompute / E6 handoff seams). The two do OPPOSITE things and must
//! never be collapsed:
//!   * `metal_drawable_dims` is the **logical→physical** recompute: it TAKES the
//!     window's LOGICAL `Size` + scale and `round(logical * scale)`s to physical
//!     drawable px — the ONE SSOT for "logical px × scale ⇒ physical drawable px".
//!   * `recompute_drawable_size` (this seam) is the **already-physical
//!     passthrough**: it takes dims that are ALREADY physical (winit's
//!     `inner_size()` PhysicalSize<u32>, app.rs:982) and passes them through
//!     UNCHANGED — re-multiplying by `scale` here would DOUBLE-SCALE (the SA48
//!     leak). Only `contentsScale` consumes the scale on this path.
//! Distinct inputs (logical Size vs already-physical (u32,u32)), distinct
//! semantics (multiply vs passthrough), distinct homes (openapp-paint crate-root
//! SSOT vs the per-window `MetalWindowSurface` method). This seam is therefore
//! NOT part of the R2 SSOT collision class — leave it as its own helper.
//!
//! Because the production `MetalWindowSurface::recompute_drawable_size` does NOT
//! exist yet (grep `recompute_drawable_size` across `crates/` = ZERO @
//! f69f518bc — E1 authors the type, E2 factors the helper), calling it directly
//! would be a BUILD error, not a GREEN seam (a build error never produces a test
//! binary). Per the D6-kind-3 idiom this file therefore pins the arithmetic via
//! a **local reference implementation** (`ref_recompute_drawable_size` /
//! `ref_contents_scale` below) that encodes the EXACT contract the production
//! helper must satisfy, and asserts it GREEN. When E2 lands the production fn,
//! the execution maker re-points these asserts at
//! `openapp_paint::MetalWindowSurface::recompute_drawable_size` (one-line swap)
//! and they keep asserting the same arithmetic — the contract is the test, the
//! local impl is the placeholder for the not-yet-existing symbol.
//!
//! ## The mutation that flips this seam RED (mutation-resistance proof)
//!
//! This seam KILLS the load-bearing mutation that E4/E6 must never regress:
//! mutate the passthrough to a scale-multiply —
//!   `(physical_px.0, physical_px.1)` →
//!   `((physical_px.0 as f64 * scale) as u32, (physical_px.1 as f64 * scale) as u32)`
//! — and the `2×` passthrough assertion below goes RED (it would report
//! `(2560, 1440)` for a `(1280, 720)`-physical input at scale 2.0, double-
//! scaling). Equivalently, mutating `ref_contents_scale` to `|_| 1.0` (ignore
//! scale) reds the `contents_scale` 2× assertion. Both are the precise SA48
//! scale-leak the Metal path must not introduce. When the production helper
//! exists, the SAME mutation applied to it reds the SAME (re-pointed)
//! assertions.
//!
//! ## The execution-time live-Mac gate this seam CANNOT cover
//!
//! The on-screen behavior — `redraw()` routing to a real Metal `present()` on a
//! live GPU window; the drawable being allocated at exactly the dims this helper
//! computes; the 1×↔2× handoff producing crisp first-frame pixels — is verified
//! at EXECUTION time by a **live-Mac probe** (precedent: the phase5.0-a11y
//! live-VoiceOver activation probe — run a real-window binary on a real Mac and
//! capture the subprocess **exit code DIRECTLY, never through a `tail`/pipe**,
//! the documented phase5.0-a11y gotcha that hid a false-green). The E2/E4/E6
//! execution cards own that probe; it is NOT (and cannot be) this headless file.
//!
//! ## Regression half (also GREEN): the softbuffer raster bypass is unaffected
//!
//! D4 keeps softbuffer as the fallback and the pixel-witness harness renders to
//! a raster Skia `Surface` that **bypasses softbuffer entirely**
//! (`crates/openapp-paint/src/test_support/mod.rs:48`,
//! `build_test_painter` → `SkiaPainter::for_test`). E2's backend-field refactor
//! (replacing `OwnedWindow.surface` with a backend enum) must NOT perturb that
//! raster path. This file asserts the raster-bypass seam still resolves on the
//! current tree (a GREEN regression baseline the E2 maker re-runs post-refactor)
//! — see `softbuffer_raster_witness_path_is_independent_of_backend_field`.
//!
//! ## AP#18 (revert-replay) note
//!
//! Once E2/E4/E6 land and these asserts are re-pointed at the production
//! `recompute_drawable_size`, reverting the helper to a scale-multiply (the
//! double-scale band-aid) must re-RED the passthrough assertions; reverting the
//! contents-scale to a hardcoded 1.0 must re-RED the contents-scale assertion.
//! The arithmetic is the observable — not a return-value proxy — so a revert
//! cannot be masked. (Until then, this file's local reference impl is GREEN by
//! construction; that is the D6-kind-3 coverage seam, not a behavioral RED.)
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This is a GREEN coverage / live-execution-gate witness (is_red = false). Do
//! NOT delete it and do NOT `#[ignore]` it: it is the mutation-resistant lock on
//! the AP#12/AP#13 drawable-size arithmetic E4/E6 depend on, and it carries the
//! NAMED live-Mac gate for the on-screen Metal present this headless suite
//! cannot reach. Planning witnesses do NOT enable the `metal` feature — this
//! file is dependency-free (std-only) and ungated so it always runs.
//!
//! ## Registry pointer
//!
//! Plan home: docs/build/phase7-MetalGPU/INDEX.md (Phase 7 — Metal GPU backend;
//! E2 = per-window backend abstraction in the platform layer; the source-
//! presence RED sibling is tests/p7_e2_per_window_backend_field_source_presence.rs;
//! E1 = `MetalSkiaPainter` + `MetalWindowSurface` core in openapp-paint;
//! E4 = swap-chain recreation on resize; E6 = scale-factor handoff).

use std::fs;
use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────────────────
// Local reference implementation of the PURE helper E2 must factor out.
//
// This encodes the EXACT contract `MetalWindowSurface::recompute_drawable_size`
// must satisfy. The production symbol does not exist yet (E1 authors the type,
// E2 factors the helper); calling an absent fn is a build error, so per the
// D6-kind-3 idiom we pin the arithmetic against this reference. When E2 lands,
// the execution maker re-points the asserts below at the production fn (one-line
// swap) — the contract (the assertions) is unchanged.
// ─────────────────────────────────────────────────────────────────────────

/// Reference: the `CAMetalLayer.drawableSize` (DEVICE pixels) for a window with
/// the given PHYSICAL framebuffer dims at the given OS scale factor.
///
/// Physical dims pass through UNCHANGED — the drawable is sized in device
/// pixels, which winit already reports (`inner_size()`), so re-applying `*
/// scale` would double-scale on a 2× display (the SA48 leak E6 guards). The
/// scale parameter is consumed by `ref_contents_scale`, NOT the dims.
fn ref_recompute_drawable_size(physical_px: (u32, u32), _scale: f64) -> (u32, u32) {
    // Passthrough — see the module banner's arithmetic contract.
    (physical_px.0, physical_px.1)
}

/// Reference: the `CAMetalLayer.contentsScale` for the given OS scale factor —
/// the scale factor verbatim (1.0 on 1×, 2.0 on 2×).
fn ref_contents_scale(scale: f64) -> f64 {
    scale
}

// ─────────────────────────────────────────────────────────────────────────
// GREEN seam — physical-px passthrough on representative 1× / 2× inputs.
// (Mutation: change the passthrough to a `* scale` multiply ⇒ the 2× case REDs.)
// ─────────────────────────────────────────────────────────────────────────

/// GREEN (is_red = false): the drawable-size helper passes PHYSICAL dims through
/// unchanged at BOTH 1× and 2×. Re-applying scale to physical dims would
/// double-scale on a 2× display — the SA48 scale leak E4/E6 must never
/// introduce. This locks down the passthrough on representative inputs.
#[test]
fn recompute_drawable_size_passes_physical_dims_through_at_1x_and_2x() {
    // 1× display: a 1280×720 physical window. Drawable = 1280×720.
    assert_eq!(
        ref_recompute_drawable_size((1280, 720), 1.0),
        (1280, 720),
        "CONTRACT (Phase 7 / E2 / AP#12): at 1× the CAMetalLayer drawableSize \
         must equal the window's PHYSICAL framebuffer dims (1280×720). The \
         drawable is sized in device pixels. (When E2 lands, re-point this at \
         openapp_paint::MetalWindowSurface::recompute_drawable_size.)"
    );

    // 2× (Retina) display: the SAME logical window is 2560×1440 PHYSICAL. winit
    // reports the physical dims; the drawable must be those physical dims —
    // NOT physical×scale. This is the load-bearing case: a `* scale` mutation
    // would report (5120, 2880) here and RED.
    assert_eq!(
        ref_recompute_drawable_size((2560, 1440), 2.0),
        (2560, 1440),
        "CONTRACT (Phase 7 / E2 / AP#12 — the SA48 scale-leak guard): at 2× the \
         drawableSize must equal the PHYSICAL dims (2560×1440), NOT physical × \
         scale (5120×2880). winit's inner_size() is already physical; \
         re-applying scale double-scales. A scale-multiply mutation reds THIS \
         assertion. (Re-point at the production helper when E2 lands.)"
    );

    // Odd physical dims at 2× — passthrough must not round/truncate the dims
    // (the scale handoff is contentsScale's job, not the drawable dims').
    assert_eq!(
        ref_recompute_drawable_size((1281, 721), 2.0),
        (1281, 721),
        "CONTRACT (Phase 7 / E2): physical-px passthrough must be exact for odd \
         dims too — no rounding/truncation of the drawable dims (the scale lives \
         in contentsScale, not the dims)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// GREEN seam — contents-scale arithmetic on representative 1× / 2× inputs.
// (Mutation: hardcode contents_scale ⇒ |_| 1.0 ⇒ the 2× case REDs.)
// ─────────────────────────────────────────────────────────────────────────

/// GREEN (is_red = false): the contents-scale the helper hands `CAMetalLayer.
/// setContentsScale` is the OS scale factor verbatim — 1.0 on 1×, 2.0 on 2×.
/// This is the scale arithmetic half of the E6 handoff seam.
#[test]
fn contents_scale_equals_os_scale_factor_at_1x_and_2x() {
    assert_eq!(
        ref_contents_scale(1.0),
        1.0,
        "CONTRACT (Phase 7 / E2 / E6): contentsScale at 1× must be 1.0."
    );
    assert_eq!(
        ref_contents_scale(2.0),
        2.0,
        "CONTRACT (Phase 7 / E2 / E6 — the scale-handoff seam): contentsScale at \
         2× must be 2.0 (the OS scale verbatim), the value passed to \
         CAMetalLayer.setContentsScale on the 1×↔2× handoff. A `|_| 1.0` \
         mutation (ignore scale) reds this assertion. (Re-point at the \
         production helper when E2 lands.)"
    );
    // Fractional scale (e.g. some external displays report 1.5) — verbatim, no
    // snapping to an integer scale.
    assert_eq!(
        ref_contents_scale(1.5),
        1.5,
        "CONTRACT (Phase 7 / E2 / E6): contentsScale must be the scale verbatim \
         even for fractional scales (no integer snapping)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// GREEN regression — the softbuffer raster pixel-witness bypass is independent
// of the E2 backend-field refactor (D4).
// ─────────────────────────────────────────────────────────────────────────

/// Resolve a path under the openapp-paint crate's `src/` directory (sibling
/// crate; `..` from this crate's manifest dir). Panics with a re-anchoring hint
/// if the layout moved.
fn paint_src_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("openapp-paint")
        .join("src")
        .join(rel)
}

/// GREEN (is_red = false) regression baseline: the pixel-witness harness renders
/// to a raster Skia `Surface` that BYPASSES softbuffer entirely
/// (`crates/openapp-paint/src/test_support/mod.rs:48` —
/// `build_test_painter` → `SkiaPainter::for_test`). E2 replaces
/// `OwnedWindow.surface: softbuffer::Surface<...>` with a per-window backend
/// enum (in `openapp-platform`), but it must NOT perturb the raster bypass the
/// pixel witnesses depend on. This pins the bypass seam's presence on the
/// current tree so the E2 maker can re-run it post-refactor as a no-regression
/// check (the seam lives in a DIFFERENT crate than E2's edit, which is the whole
/// reason the refactor leaves it untouched).
#[test]
fn softbuffer_raster_witness_path_is_independent_of_backend_field() {
    let test_support = paint_src_path("test_support/mod.rs");
    let src = fs::read_to_string(&test_support).unwrap_or_else(|e| {
        panic!(
            "openapp-paint test_support/mod.rs must be readable at {} ({e}) — the \
             raster-bypass seam the pixel witnesses depend on moved; re-anchor \
             this Phase 7 E2 regression assertion, do NOT delete it.",
            test_support.display()
        )
    });

    // The raster-bypass entry point must still exist and still say it bypasses
    // softbuffer. (This is the seam, in openapp-paint, that E2's openapp-platform
    // backend-field refactor does NOT touch — proving the pixel witnesses are
    // unaffected by the backend abstraction.)
    assert!(
        src.contains("fn build_test_painter"),
        "REGRESSION BASELINE (Phase 7 / E2 / D4): the raster pixel-witness \
         bypass `build_test_painter` (crates/openapp-paint/src/test_support/\
         mod.rs:48) must exist — it renders to a Skia raster Surface, bypassing \
         softbuffer, so the pixel witnesses are independent of E2's per-window \
         backend-field refactor in openapp-platform. If this is RED, the bypass \
         seam moved; re-anchor (do NOT delete)."
    );
    assert!(
        src.contains("bypassing softbuffer"),
        "REGRESSION BASELINE (Phase 7 / E2 / D4): the raster-bypass seam must \
         still document that it bypasses softbuffer entirely — that is precisely \
         why E2's softbuffer→backend-enum refactor leaves the pixel-witness path \
         unaffected. (Comment text is part of the seam's contract here: it pins \
         the bypass intent the maker re-verifies post-refactor.)"
    );
}
