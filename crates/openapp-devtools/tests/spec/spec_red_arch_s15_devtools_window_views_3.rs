//! HARD-RED architecture-conformance guards for chunk
//! `arch-s15-devtools-window-views#3` (findings C39, C40).
//!
//! These tests pin DOCUMENTED-but-MISSING Phase 0-4 architecture
//! features for `openapp-devtools`. Each test COMPILES today and FAILS
//! today; each turns GREEN when the documented feature is implemented
//! per `docs/ARCHITECTURE.md` / `docs/CRATES.md`.
//!
//! Mechanism: SOURCE-PRESENCE. The referenced symbols/dependencies are
//! ABSENT from the crate today, so they cannot be named in compiling
//! code. Instead each test reads the owning source file relative to
//! `CARGO_MANIFEST_DIR` and asserts the spec'd token is present. This
//! file is NOT gated on `--features devtools`, so it compiles under the
//! default `cargo test` feature set (it never names a feature-gated
//! symbol — it only reads source text).

use std::fs;

/// Read a file under this crate's manifest dir (`crates/openapp-devtools/`).
fn read_crate_file(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

/// True if any line of `src`, once trimmed of leading whitespace, begins
/// with `name` immediately followed by whitespace or `=` — i.e. a TOML
/// dependency declaration `name = ...` (robust against the token merely
/// appearing inside a comment or another identifier like `catalog`).
fn declares_dependency(src: &str, name: &str) -> bool {
    src.lines().any(|line| {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix(name) {
            matches!(rest.chars().next(), Some(c) if c.is_whitespace() || c == '=')
        } else {
            false
        }
    })
}

// SPEC-RED: openapp-devtools depends on `log` — ARCH/CRATES.md Crate 0c L255,304-312
//
// docs/CRATES.md Crate 0c (§"Dependencies", L304-312) documents the
// dependency set as exactly:
//
//   [dependencies]
//   openapp-trace    = { path = "../openapp-trace" }
//   openapp-platform = { path = "../openapp-platform" }
//   openapp-widgets  = { path = "../openapp-widgets" }
//   log = { workspace = true }
//
// and §15.6 Logging (docs/ARCHITECTURE.md) confirms the framework
// "already depends on" the `log` crate so `log::info!` / `log::warn!`
// fire even without the trace subsystem. Today `crates/openapp-devtools/
// Cargo.toml` has openapp-trace / openapp-platform / openapp-widgets
// (feature-gated) but NO `log` dependency at all. This test FAILS today
// (no `log = ...` line) and GREENS when `log` is added to the manifest.
#[test]
fn devtools_cargo_toml_declares_log_dependency() {
    let manifest = read_crate_file("Cargo.toml");
    assert!(
        declares_dependency(&manifest, "log"),
        "ARCH/CRATES.md Crate 0c L304-312 documents `log = {{ workspace = true }}` \
         as a dependency of openapp-devtools (§15.6 Logging: the framework \"already \
         depends on\" `log`), but crates/openapp-devtools/Cargo.toml declares NO `log` \
         dependency. Add `log` to the manifest to green this guard."
    );
}

// SPEC-RED: overlays paints a widget-bounds debug overlay — ARCH §15.7 (docs/ARCHITECTURE.md:5832)
//
// docs/ARCHITECTURE.md §15.7 "Debug Overlays" documents FOUR toggleable
// overlays painted into the inspected window:
//   - Widget bounds as colored rectangles.          (L5832)
//   - Layout constraints as dimension lines.        (L5833)
//   - Dirty-region rectangles (this frame's DamageSet).  (L5834)
//   - Hit-test hot spots.                           (L5835)
// docs/CRATES.md Crate 0c L276 repeats: overlays.rs paints "bounds,
// dirty regions, hit-test hot spots".
//
// Today crates/openapp-devtools/src/inner/overlays.rs defines ONLY
// `FpsOverlay` + `HitTestOverlay` (hit-test hot spots). There is NO
// widget-bounds overlay type. This test reads overlays.rs and asserts a
// widget-bounds overlay symbol is present; it FAILS today and GREENS
// when the bounds overlay lands.
#[test]
fn overlays_module_paints_widget_bounds_overlay() {
    let overlays = read_crate_file("src/inner/overlays.rs");
    // The documented overlay paints "Widget bounds as colored
    // rectangles". The canonical type name for that overlay is
    // `BoundsOverlay` (parallel to the existing `FpsOverlay` /
    // `HitTestOverlay`). Match any reasonable spelling of a
    // bounds-overlay type so the guard greens on the documented
    // behavior regardless of the exact casing chosen by the implementer.
    let has_bounds_overlay = overlays.contains("BoundsOverlay")
        || overlays.contains("WidgetBoundsOverlay")
        || overlays.contains("struct Bounds");
    assert!(
        has_bounds_overlay,
        "ARCH §15.7 (docs/ARCHITECTURE.md:5832) documents a \"Widget bounds as colored \
         rectangles\" debug overlay painted into the inspected window, and CRATES.md \
         Crate 0c L276 lists `bounds` as an overlays.rs responsibility. \
         crates/openapp-devtools/src/inner/overlays.rs currently defines ONLY FpsOverlay \
         + HitTestOverlay — no widget-bounds overlay type exists. Add a BoundsOverlay \
         (widget-bounds rectangles) to green this guard."
    );
}

// SPEC-RED: overlays paints a dirty-region / DamageSet debug overlay — ARCH §15.7 (docs/ARCHITECTURE.md:5834)
//
// docs/ARCHITECTURE.md §15.7 L5834 documents a dirty-region overlay:
// "Dirty-region rectangles (this frame's `DamageSet`, color-coded by
// triggering widget)." The DamageSet primitive itself exists
// (`openapp_paint::DamageSet`, ARCH §12.5), but overlays.rs neither
// references `DamageSet` nor paints dirty-region rectangles — `grep`
// for DamageSet / dirty_region across the crate returns nothing. This
// test reads overlays.rs and asserts a dirty-region/DamageSet overlay
// marker is present; it FAILS today and GREENS when the dirty-region
// overlay lands.
#[test]
fn overlays_module_paints_dirty_region_damage_set_overlay() {
    let overlays = read_crate_file("src/inner/overlays.rs");
    let has_dirty_region_overlay = overlays.contains("DamageSet")
        || overlays.contains("DirtyRegionOverlay")
        || overlays.contains("dirty_region");
    assert!(
        has_dirty_region_overlay,
        "ARCH §15.7 (docs/ARCHITECTURE.md:5834) documents a \"Dirty-region rectangles \
         (this frame's DamageSet, color-coded by triggering widget)\" debug overlay, and \
         CRATES.md Crate 0c L276 lists `dirty regions` as an overlays.rs responsibility. \
         crates/openapp-devtools/src/inner/overlays.rs references neither `DamageSet` nor \
         any dirty-region overlay — only FpsOverlay + HitTestOverlay exist. Add a \
         dirty-region overlay (consuming the frame's DamageSet) to green this guard."
    );
}
