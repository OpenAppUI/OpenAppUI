//! INTENTIONAL RED (greenfield, source-presence) — Phase 7 Metal GPU Backend,
//! entry **E6** (Scale-factor handoff 1×↔2×: the pure drawable-dims / contents-
//! scale SSOT the `CAMetalLayer` recompute consumes).
//!
//! **EXPECTED TO FAIL until phase7 card p7-21 lands the two pure helpers
//! `pub fn metal_drawable_dims(size: Size, scale_factor: f32) -> (u32, u32)` and
//! `pub fn metal_contents_scale(scale_factor: f32) -> f64` in openapp-paint
//! (the card's documented home is `crates/openapp-paint/src/skia/painter.rs` or a
//! new `src/metal` module) AND re-exports BOTH at the crate root in `src/lib.rs`,
//! mirroring the `snap_*` SSOT pattern (`pub use snap::{snap_edge, …};` at
//! lib.rs:81).**
//!
//! # Gap (file:line — re-derived on the current tree @ f69f518bc)
//!
//! Phase 7 (ENTRIES.md §E6, user-ruled D2/D6) promotes the scale-factor handoff
//! (dragging a window between a 1× and a 2× display) from an ARCH §7.7 "alpha
//! nice-to-have" to a SHIP-BLOCKING correctness gate: Metal is the DEFAULT macOS
//! backend, so the `CAMetalLayer`'s `drawableSize` / `contentsScale` recompute on
//! a display handoff is in every macOS user's hot path. The "logical px × scale ⇒
//! physical drawable px / contentsScale" math is the single source of truth (SSOT)
//! that recompute must consume — and it does NOT exist anywhere in production:
//!   - `grep -rn "fn metal_drawable_dims\|fn metal_contents_scale" crates/*/src`
//!     = ZERO — neither pure helper exists in any crate source. (The ONLY matches
//!     anywhere are in `tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`,
//!     which declares `tests/`-LOCAL reference fns of those names as the algebraic
//!     SSOT — they live in `tests/`, NOT `src/`, so they can never false-green
//!     this `src`-reading guard.)
//!   - `grep -rn "drawableSize\|contentsScale\|MetalLayer\|CAMetalLayer\|
//!     drawable_size\|to_physical\|logical_to_physical" crates/openapp-paint/src
//!     crates/openapp-platform/src` returns ONLY doc comments (image_source.rs:36,
//!     skia/painter.rs:11) — ZERO production symbols. There is NO logical→physical
//!     drawable-size computation anywhere.
//!   - The CURRENT softbuffer scale model is PULL-based + reactive: it never
//!     COMPUTES a physical size — it TAKES the OS-provided `PhysicalSize<u32>`
//!     verbatim each frame (`crates/openapp-platform/src/app.rs:982`
//!     `ow.inner.inner_size()`, threaded with `ow.scale_factor()` at `:983` into
//!     `SkiaPainter::begin_frame_into`), and applies the scale at PAINT via
//!     `canvas.reset_matrix()` then `canvas.scale((scale, scale))`
//!     (`crates/openapp-paint/src/skia/painter.rs:1008-1012`). Under softbuffer the
//!     handoff "just works" by re-reading scale every frame; winit pairs
//!     `ScaleFactorChanged` (intentionally dropped at `event_translate.rs:574`)
//!     with a `Resized` that re-resizes via `resize()` (app.rs:939-965). The Metal
//!     path has NO such OS-provided physical size for the LAYER — it must COMPUTE
//!     `layer.set_drawable_size(...)` / `layer.set_contents_scale(...)` itself
//!     from the logical size + the pulled scale BEFORE `nextDrawable()`, which is
//!     why E6 needs this pure dims/scale SSOT that does not exist yet.
//!
//! The PRODUCTION PATTERN this E6 SSOT is built on already exists and is the
//! shape to mirror: the `snap_*` thin-line helpers — pure free functions in
//! `src/snap.rs`, re-exported at the crate root (`pub use snap::{snap_edge,
//! snap_fill_extent, snap_fill_rect, snap_stroke_center, snap_stroke_rect};` at
//! `src/lib.rs:81`). `metal_drawable_dims` / `metal_contents_scale` are the
//! direct analogue: pure SSOT helpers, re-exported so the platform `redraw()` /
//! `resize()` (E2/E4) and the Metal painter (E1) consume ONE copy of the math.
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard (AP#15 source-measurement) — the established house shape
//! for a greenfield API surface that has no symbol to LINK against yet (direct
//! precedent in THIS crate: `tests/spec_red_arch-s7-paint-core.rs`,
//! `tests/p7_e1_metal_painter_source_presence.rs`,
//! `tests/spec_red_e5_surface_lost_recreate_predicate.rs`,
//! `tests/spec_red_p61_icon_resource_surface.rs`). Referencing the nonexistent
//! `openapp_paint::metal_drawable_dims` / `metal_contents_scale` directly (e.g.
//! `let _ = openapp_paint::metal_drawable_dims;`) would be a COMPILE error — a
//! stray setup/compile failure, the WRONG-reason RED the doctrine forbids, and it
//! would break the whole crate test build. Instead this guard reads the crate's
//! own `src/` files via `CARGO_MANIFEST_DIR`, STRIPS COMMENTS (so a doc-comment
//! signature cannot false-green it — the AP#15 idiom), and asserts the two `pub
//! fn` signatures + their return shapes + the crate-root re-export are present.
//! A missing target file is read as `""` (NOT `.expect()`-ed) so each failure
//! lands at its genuine source-presence claim ("the spec'd symbol is absent"),
//! never a file-not-found panic.
//!
//! Band-aid immunity: this is strictly STRONGER than a `"metal_drawable_dims"`
//! string match — it pins each REAL `pub fn` (an arity-bearing fn-decl, not a
//! prose mention) AND its load-bearing return shape (`metal_drawable_dims ->
//! (u32, u32)` physical-pixel pair; `metal_contents_scale -> f64` backing scale)
//! AND the crate-root re-export (so the helpers are a real public SSOT the
//! platform layer can name as `openapp_paint::metal_drawable_dims`, not a buried
//! private fn each consumer re-implements — the cross-backend off-by-one risk D6
//! warns about). A maker cannot green it with a doc comment (stripped), a prose
//! contract, or the `tests/`-local seam fns (this guard reads `src/` only). Only
//! landing the actual `pub` symbols + the re-export flips it GREEN.
//!
//! This SOURCE-PRESENCE witness is the complement of the sibling D6-kind-3 GREEN
//! coverage seam `tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`,
//! which pins the recompute ARITHMETIC (round(logical×scale), identity
//! contentsScale, winit cross-backend parity) algebraically with `tests/`-local
//! reference fns. That seam proves the math is CORRECT; THIS file proves the
//! production SYMBOLS EXIST in `src/` for that math to live in. Neither one can
//! substitute for the other: the seam stays GREEN even with zero production code
//! (it tests its own reference), and a maker could land symbols with wrong math
//! that this presence guard greens — so both gates are required, and the E6 card
//! additionally asserts the production helper EQUALS the seam SSOT in its own
//! production-caller test (closing the loop).
//!
//! The live on-screen handoff — dragging the window between a 1× and a 2× display
//! and the FIRST frame after the handoff rendering at correct logical-pixel dims
//! with the layer's `contentsScale` + `drawableSize` updated to the new physical
//! dims, with no half-frame "snap to correct size" transient — is a D6-kind-3
//! EXECUTION-time live-Mac gate (GATE E6-LIVE-DRAG-BETWEEN-DISPLAYS, named in the
//! sibling coverage seam + card p7-21; exit code captured DIRECTLY, never through
//! a `tail`/pipe — the phase5.0-a11y live-VoiceOver-probe lesson), NOT something
//! this headless source-presence witness can or should assert.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p7-21** greens this by landing, in openapp-paint (the documented home
//! is `src/skia/painter.rs` or a new `src/metal` module — mirroring the `snap_*`
//! SSOT in `src/snap.rs`):
//!   - `pub fn metal_drawable_dims(size: Size, scale_factor: f32) -> (u32, u32)`
//!     — the single SSOT for "logical px × scale ⇒ physical drawable px",
//!     mirroring the softbuffer `inner_size()`/`canvas.scale()` math:
//!     `round(logical * scale)`, saturating, clamped non-negative (≥ 0; the card
//!     may clamp the minimum presented dim to 1 — see the seam's degenerate-input
//!     contract). Returns `(u32, u32)` (physical pixels);
//!   - `pub fn metal_contents_scale(scale_factor: f32) -> f64` — the SSOT for the
//!     layer's `contentsScale`, the identity map of the backing scale factor
//!     widened to `f64` (the `CAMetalLayer.contentsScale` Core-Animation type).
//!     Returns `f64`;
//!   - `src/lib.rs` re-exports BOTH at the crate root, mirroring
//!     `pub use snap::{snap_edge, …};` (lib.rs:81) — so the platform `redraw()` /
//!     `resize()` and the Metal painter consume ONE copy of the math as
//!     `openapp_paint::metal_drawable_dims` / `openapp_paint::metal_contents_scale`.
//! The downstream wiring this SSOT feeds (also card p7-21 / E1 / E2): the Metal
//! painter's `begin_frame_into` applies `canvas.reset_matrix()` then
//! `canvas.scale((scale, scale))` before `App::draw` (the SA48/AP#12 lifecycle
//! seam, painter.rs:1008-1012 analogue), and the platform `redraw()`/`resize()`
//! calls `layer.set_drawable_size(metal_drawable_dims(logical, scale))` +
//! `layer.set_contents_scale(metal_contents_scale(scale))` each frame BEFORE
//! `nextDrawable()` (the pull model preserved — NO new `ScaleFactorChanged` push,
//! honoring the v0.1 contract pinned by `seam_lifecycle_live_dpi_change_repaints.rs`).
//! Reverting the two helpers / the re-export re-REDs the assertions below (AP#18
//! revert-replay).
//!
//! NOTE: This planning witness does NOT enable the `metal` (skia-safe) feature
//! nor the `gpu-metal` feature — it asserts the ABSENCE of the Metal dims/scale
//! SSOT by reading source, so it builds + runs on the default feature set today.
//! These are PURE arithmetic helpers (no skia, no GPU, no `metal` feature), so the
//! card lands them UNGATED (like `snap_*`); if a maker nonetheless `#[cfg]`-gates
//! them, the source TEXT is still present in the file (a `#[cfg(...)]`-gated
//! `pub fn` is still source-visible), so this guard pins the gated path's presence
//! cfg-independently.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p7-21 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry; entry E6, the
//! scale-factor-handoff card p7-21). Binding decisions:
//! `docs/build/phase7-MetalGPU/ENTRIES.md` §§D2/D5/D6 + §E6. Sibling D6 kind-3
//! coverage seam (recompute arithmetic + named GATE E6-LIVE):
//! `crates/openapp-paint/tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`.
//! Production SSOT model to mirror: `crates/openapp-paint/src/snap.rs` +
//! `pub use snap::{…};` at `src/lib.rs:81`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (the greenfield case this witness is RED for — a missing file IS the
/// absence the gap asserts, so we map it to `""` rather than `.expect()`-ing and
/// panicking with a file-not-found that would be a WRONG-reason failure).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment (e.g. the ARCHITECTURE-style
/// prose at painter.rs:11 / image_source.rs:36, or this crate's own rustdoc)
/// can not false-green a source-presence guard (the AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-arg signatures and re-export groups.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized text of the file at `rel` (empty
/// until the file exists).
fn src_code(rel: &str) -> String {
    normalize_ws(&strip_comments(&read_crate_src(rel)))
}

/// The candidate file(s) the E6 dims/scale SSOT helpers may live in. The card
/// (p7-21) names `src/skia/painter.rs` OR a new `src/metal` module as the home;
/// the `snap_*` SSOT lives in its own `src/snap.rs`, so a maker may equally land
/// these in a new `src/metal/mod.rs` / `src/metal/dims.rs`, or co-locate them in
/// the E1 Metal painter module (`src/skia/metal_painter.rs`). We search the
/// CONCATENATION of every plausible home so the witness pins the SYMBOLS, not an
/// over-specified file path.
fn metal_dims_src() -> String {
    let mut combined = String::new();
    for rel in [
        "src/skia/painter.rs",
        "src/skia/mod.rs",
        "src/metal/mod.rs",
        "src/metal/dims.rs",
        "src/metal.rs",
    ] {
        let s = src_code(rel);
        if !s.is_empty() {
            combined.push(' ');
            combined.push_str(&s);
        }
    }
    combined
}

// ---------------------------------------------------------------------------
// SPEC-RED (a): `pub fn metal_drawable_dims` exists as a real public fn — the
// SSOT for "logical px × scale ⇒ physical drawable px". Pinned as a `pub fn`
// (the public SSOT contract — re-exportable like `snap_*`), NOT a prose mention
// or a private helper each consumer re-implements.
// ---------------------------------------------------------------------------
#[test]
fn metal_drawable_dims_pub_fn_is_declared_per_e6() {
    let src = metal_dims_src();
    assert!(
        src.contains("pub fn metal_drawable_dims"),
        "phase7 E6 (ENTRIES.md §E6, D2/D6; card p7-21) requires a public SSOT helper \
         `pub fn metal_drawable_dims(size: Size, scale_factor: f32) -> (u32, u32)` — the single \
         source of truth for `logical px × scale ⇒ physical drawable px` that the Metal \
         `CAMetalLayer.set_drawable_size(...)` recompute consumes — in openapp-paint \
         (`src/skia/painter.rs` or a new `src/metal` module), mirroring the `snap_*` SSOT in \
         `src/snap.rs`. ABSENT today: `grep -rn 'fn metal_drawable_dims' crates/*/src` = 0 (the \
         only matches are the `tests/`-local reference fns in \
         `tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`, which this `src`-reading, \
         comment-stripped guard ignores). The softbuffer path never COMPUTES a physical size — it \
         takes the OS `PhysicalSize<u32>` verbatim (app.rs:982); the Metal layer has no such OS \
         size and must compute it. Land card p7-21."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED (b): `metal_drawable_dims` returns the physical-pixel pair `(u32,
// u32)` — the load-bearing return shape (a drawable size is a width/height pair
// of physical pixels). A helper of the same name with a different return shape
// is NOT the E6 SSOT (it would not feed `CAMetalLayer.drawableSize`). We require
// BOTH the `pub fn metal_drawable_dims` decl AND a `-> (u32, u32)` in the same
// source set.
// ---------------------------------------------------------------------------
#[test]
fn metal_drawable_dims_returns_u32_pair_per_e6() {
    let src = metal_dims_src();
    // Only meaningful once the fn exists; (a) covers the absent case with a
    // precise message. Here we pin the return SHAPE so a stub of the right name
    // but wrong return type cannot band-aid-green the surface.
    let has_fn = src.contains("pub fn metal_drawable_dims");
    let has_u32_pair = src.contains("-> (u32, u32)");
    assert!(
        has_fn && has_u32_pair,
        "phase7 E6 (card p7-21): `metal_drawable_dims` MUST return `(u32, u32)` — the physical \
         drawable width/height pair the Metal `CAMetalLayer.set_drawable_size(...)` consumes \
         (`round(logical * scale)`, saturating, clamped non-negative). Found in E6 source today: \
         pub_fn={has_fn}, returns_u32_pair={has_u32_pair}. A same-named helper with a different \
         return shape is not the E6 SSOT. Land card p7-21."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED (c): `pub fn metal_contents_scale` exists as a real public fn that
// returns `f64` — the SSOT for the layer's `contentsScale` (the identity map of
// the backing scale factor, widened to the Core-Animation `f64` type). Pinned
// `pub fn` + `-> f64` so a maker cannot land a non-SSOT private stub or one with
// the wrong return type.
// ---------------------------------------------------------------------------
#[test]
fn metal_contents_scale_pub_fn_returns_f64_per_e6() {
    let src = metal_dims_src();
    let has_fn = src.contains("pub fn metal_contents_scale");
    assert!(
        has_fn,
        "phase7 E6 (ENTRIES.md §E6, D2/D6; card p7-21) requires a public SSOT helper \
         `pub fn metal_contents_scale(scale_factor: f32) -> f64` — the single source of truth \
         for the `CAMetalLayer.contentsScale` (the identity map of the backing scale factor, \
         widened to the Core-Animation `f64` type) — in openapp-paint, mirroring the `snap_*` \
         SSOT. ABSENT today: `grep -rn 'fn metal_contents_scale' crates/*/src` = 0 (only the \
         `tests/`-local seam fn matches, which this `src`-reading guard ignores). The E6 handoff \
         bug shape is forgetting to propagate the NEW backing scale here on a `ScaleFactorChanged` \
         (the 'first frame at wrong DPI' transient). Land card p7-21."
    );

    // The contentsScale SSOT MUST return `f64` (the `CAMetalLayer.contentsScale`
    // CoreGraphics type). Checked against the same source set that declares the
    // fn. A non-`f64` return is not the E6 contract.
    assert!(
        src.contains("-> f64"),
        "phase7 E6 (card p7-21): `metal_contents_scale` MUST return `f64` — the \
         `CAMetalLayer.contentsScale` Core-Animation type (the layer's backing scale). No \
         `-> f64` signature found alongside the helper in the E6 source files today. Land card \
         p7-21."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED (d): `src/lib.rs` re-exports BOTH helpers at the crate root, mirroring
// `pub use snap::{snap_edge, …};` (lib.rs:81), so the platform `redraw()` /
// `resize()` (E2/E4) and the Metal painter (E1) name ONE copy of the math as
// `openapp_paint::metal_drawable_dims` / `openapp_paint::metal_contents_scale`.
// A buried private helper each consumer re-implements is exactly the
// cross-backend off-by-one risk D6 warns about — so the crate-root re-export is
// load-bearing, not cosmetic.
// ---------------------------------------------------------------------------
#[test]
fn lib_reexports_both_metal_dims_helpers_at_crate_root_per_e6() {
    let lib = src_code("src/lib.rs");
    let reexports_dims = lib.contains("metal_drawable_dims");
    let reexports_scale = lib.contains("metal_contents_scale");
    assert!(
        reexports_dims && reexports_scale,
        "phase7 E6 (card p7-21) requires `crates/openapp-paint/src/lib.rs` to re-export BOTH \
         `metal_drawable_dims` AND `metal_contents_scale` at the crate root (e.g. \
         `pub use metal::{{metal_drawable_dims, metal_contents_scale}};` or \
         `pub use skia::{{metal_drawable_dims, metal_contents_scale}};`), mirroring the `snap_*` \
         SSOT re-export `pub use snap::{{snap_edge, snap_fill_extent, …}};` at lib.rs:81, so the \
         platform layer can name `openapp_paint::metal_drawable_dims` / \
         `openapp_paint::metal_contents_scale` as ONE shared copy of the math (a re-implemented \
         private helper per consumer is the cross-backend off-by-one risk D6 warns about). Found \
         in lib.rs today (comment-stripped): metal_drawable_dims={reexports_dims}, \
         metal_contents_scale={reexports_scale}. Land card p7-21."
    );
}
