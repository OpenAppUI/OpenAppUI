//! INTENTIONAL RED — source-presence witness for Phase 7 entry **E2**
//! (per-window render backend abstraction in the platform layer; `openapp-platform`).
//!
//! EXPECTED TO FAIL until phase7 card **E2** (per-window backend field +
//! `WindowConfig::backend` builder + public `Backend` enum) lands.
//!
//! ## What this pins (the band-aid-immune observable)
//!
//! E2 replaces the bare softbuffer coupling inside the per-window state with a
//! per-window **render backend** (Softbuffer surface OR Metal layer+context+queue),
//! chosen at window creation, so `redraw()` dispatches to the *active* backend
//! instead of unconditionally reaching into a softbuffer `Surface`. The public,
//! user-facing half of that abstraction is:
//!
//!   * a public `Backend` enum (ARCH §7.7: `Softbuffer | Metal | Vulkan | Auto`),
//!     re-exported from `crate::lib` so it is reachable on the crate surface, AND
//!   * a `WindowConfig::backend(...) -> Self` builder (+ a `backend:` field on the
//!     `#[non_exhaustive]` `pub struct WindowConfig`), the positional twin of the
//!     existing `kind(WindowKind) -> Self` builder — so a user / the runtime can
//!     request a backend per window.
//!
//! The private half it threads into (also pinned here, by source-structural read
//! of `app.rs` — `OwnedWindow` / `OpenAppHandler` are `pub(crate)`, not reachable
//! from an external test, so reflection is impossible and a source read is the
//! only band-aid-immune option):
//!
//!   * `struct OwnedWindow` (crates/openapp-platform/src/app.rs:454) must hold a
//!     per-window backend field (enum or boxed-trait) — NOT the bare
//!     `surface: softbuffer::Surface<...>` (app.rs:461) it holds today, AND
//!   * `fn redraw` (app.rs:977) must DISPATCH on that backend, NOT unconditionally
//!     call `ow.surface.buffer_mut()` (app.rs:1005) as it does today.
//!
//! ## Why RED / the gap (re-derived on the current tree @ f69f518bc)
//!
//!   * `grep -rn "enum Backend"` across `crates/` = ZERO hits — there is no
//!     `Backend` type anywhere. (ARCHITECTURE.md §7.7 documents it as prose only.)
//!   * `pub struct WindowConfig` (window.rs:188) has fields
//!     `title,size,position,min_size,resizable,decorations,transparent,
//!     always_on_top,chrome,kind` — NO `backend`.
//!   * `impl WindowConfig` (window.rs:231) has the
//!     `title/size/position/min_size/resizable/decorations/transparent/
//!     always_on_top/chrome/kind` builders — NO `backend`.
//!   * `crate::lib` re-exports `WindowChrome, WindowConfig, WindowHandle, WindowId,
//!     WindowKind, ...` (lib.rs:105) — NO `Backend`.
//!   * `struct OwnedWindow` (app.rs:454) holds `surface: softbuffer::Surface<...>`
//!     (app.rs:461) directly; `fn redraw` (app.rs:977) reaches into
//!     `ow.surface.buffer_mut()` (app.rs:1005) with no backend branch.
//!
//! So every assertion below fails at its source-presence check (NOT at compile —
//! see the AP#15 note). The Metal painter itself is entry **E1**
//! (`MetalSkiaPainter` in `openapp-paint`, currently absent — `grep MetalSkiaPainter`
//! across the tree = ZERO; ARCHITECTURE.md:2769 documents it as doc-fiction); this
//! E2 witness pins the *platform-layer per-window backend seam* that hosts it.
//!
//! ## AP#15 source-presence idiom (precedent: tests/spec_red_window_geometry_frame_api.rs)
//!
//! A direct behavioral call to / a `WindowConfig::backend` fn-pointer assignment of
//! an absent API is a *build* error, not a *test* failure, so it cannot be a
//! runnable RED witness (a build error would never even produce a test binary, and
//! would mask the real gap behind a compile diagnostic — the "stray compile/setup
//! error" the doctrine forbids). Like the sibling B3 geometry witness, this reads
//! the production source at RUNTIME (`std::fs`, NOT `include_str!` — a moved file
//! must fail loudly at the read), strips comment lines so a COMMENT cannot satisfy
//! the requirement (band-aid immune), and asserts the real declarations are
//! present. The *behavioral* observable — that `redraw()` actually routes a frame
//! through the elected backend, and the on-screen Metal present — is a D6-kind-3
//! live-execution gate authored by the E2/E1 execution maker once the seam exists
//! (it cannot be witnessed headless: no live GPU + on-screen window in a planning
//! agent).
//!
//! ## AP#18 (revert-replay) note
//!
//! When E2 lands and greens this witness, reverting it — deleting `pub enum
//! Backend`, removing its `lib.rs` re-export, removing the `backend` field/builder
//! from `WindowConfig`, restoring `OwnedWindow` to the bare softbuffer `surface`
//! field, or restoring `redraw()` to the unconditional `ow.surface.buffer_mut()` —
//! must turn this witness RED again. Each assertion keys on the real `pub enum
//! Backend` / `pub struct WindowConfig` / `impl WindowConfig` / `struct OwnedWindow`
//! / `fn redraw` source slices (comments stripped), not a proxy, so a revert cannot
//! be masked.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness is intentionally un-`#[ignore]`'d and RED. It is the source-presence
//! gate for the Phase 7 E2 per-window backend seam. Do NOT delete it and do NOT
//! `#[ignore]` it to quiet CI — it is supposed to be RED until E2 lands, then it
//! stands as the regression guard for that surface. Per house convention the file is
//! dependency-free (std-only) and ungated. Note: planning witnesses do NOT enable
//! the `metal` feature — they assert the ABSENCE of Metal wiring.
//!
//! ## Registry pointer
//!
//! Plan home: docs/build/phase7-MetalGPU/INDEX.md (Phase 7 — Metal GPU backend;
//! E2 = per-window backend abstraction in the platform layer; E1 = `MetalSkiaPainter`
//! core in openapp-paint).

use std::fs;
use std::path::{Path, PathBuf};

/// Resolve a path under this crate's `src/` directory.
fn src_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel)
}

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path = src_path(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune:
/// writing the required code in a COMMENT cannot green these tests.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not including)
/// the next occurrence of `end_marker`; to end-of-input if the end marker never
/// appears. Panics with a re-anchoring hint if the start marker is gone.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this Phase 7 E2 source-presence witness pins was renamed or \
             moved. Re-anchor the witness to the new shape; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (public enum) — a `Backend` enum exists with Metal + Softbuffer + Auto
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): a public `Backend` enum must exist (ARCH §7.7:
// `Softbuffer | Metal | Vulkan | Auto`) so a window's render path is nameable.
// Re-derived: `grep -rn "enum Backend" crates/` = ZERO hits today.
#[test]
fn backend_enum_exists_with_metal_softbuffer_auto_variants() {
    // The enum may live in window.rs (alongside WindowConfig/WindowKind) or a new
    // backend module; search both the window module and lib so the witness does
    // not over-constrain the file home. The PRESENCE + the load-bearing variants
    // are what the contract pins, not the file path.
    let window_rs = strip_comment_lines(&src_file("window.rs"));
    let lib_rs = strip_comment_lines(&src_file("lib.rs"));
    let combined = format!("{window_rs}\n{lib_rs}");

    assert!(
        combined.contains("pub enum Backend"),
        "CONTRACT (Phase 7 / E2): a public `pub enum Backend` must exist \
         (ARCHITECTURE.md §7.7 documents `Softbuffer | Metal | Vulkan | Auto`) so \
         the per-window render path is a first-class, user-selectable type. Today \
         `grep -rn \"enum Backend\" crates/` = ZERO — it is prose-only. EXPECTED \
         RED until E2 lands. (Comment lines are stripped before this check; only a \
         real enum declaration satisfies it.)"
    );

    // Pin the load-bearing variants: Metal (the Phase-7 default on macOS, D2),
    // Softbuffer (the D4 fallback), and Auto (the D2 election entry point). A
    // bare `enum Backend {}` must not green this.
    let backend_block = strip_comment_lines(slice_between(
        &combined,
        "window.rs+lib.rs",
        "pub enum Backend",
        // Stop at the closing-then-next-item boundary; a generous end marker so a
        // one-line or multi-line enum body is both covered.
        "\n}",
    ));
    for variant in ["Metal", "Softbuffer", "Auto"] {
        assert!(
            backend_block.contains(variant),
            "CONTRACT (Phase 7 / E2): `pub enum Backend` must declare a `{variant}` \
             variant — Metal (the macOS default per D2), Softbuffer (the D4 \
             fallback), and Auto (the D2 election entry point) are all load-bearing. \
             Found enum body: {backend_block:?}. EXPECTED RED until E2 lands. \
             (Comments stripped; only a real variant satisfies it.)"
        );
    }
}

// SPEC-RED(E2, source-structural): the `Backend` enum must be re-exported from
// `crate::lib` so it is reachable on the public crate surface, exactly as
// `WindowConfig` / `WindowKind` / `WindowChrome` are today (lib.rs:105).
#[test]
fn backend_enum_is_reexported_from_lib() {
    let lib_rs = strip_comment_lines(&src_file("lib.rs"));
    assert!(
        lib_rs.contains("Backend"),
        "CONTRACT (Phase 7 / E2): `crate::lib` must re-export `Backend` on the \
         public surface (sibling to the existing `WindowChrome, WindowConfig, \
         WindowHandle, WindowId, WindowKind` re-export at lib.rs:105), so a \
         consumer can name `openapp_platform::Backend`. Today lib.rs never \
         mentions `Backend`. EXPECTED RED until E2 lands. (Comments stripped; only \
         a real re-export satisfies it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (config builder) — WindowConfig gains a `backend` field + builder
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): `pub struct WindowConfig` must gain a
// `backend: Backend` (or `backend: Option<Backend>`) field so a created window can
// be told WHICH render backend to use — the per-window half of the abstraction.
// Re-derived: the struct has `title/size/position/.../chrome/kind` but no
// `backend` field today.
#[test]
fn window_config_has_backend_field() {
    let window_rs = src_file("window.rs");
    let block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "pub struct WindowConfig {",
        // The struct body ends before the `impl WindowConfig` block.
        "impl WindowConfig {",
    ));
    assert!(
        block.contains("backend:"),
        "CONTRACT (Phase 7 / E2): `pub struct WindowConfig` must carry a \
         `backend: Backend` (or `backend: Option<Backend>`) field so a window can \
         be told which render backend (Metal / Softbuffer / Auto) to use at \
         creation. Today the struct has `chrome`/`kind` but no `backend` field. \
         EXPECTED RED until E2 lands. (Comment lines are stripped before this \
         check; only a real field satisfies it.)"
    );
}

// SPEC-RED(E2, source-structural): `impl WindowConfig` must expose a
// `pub fn backend(self, ...) -> Self` builder, sibling to `kind(WindowKind) ->
// Self`. This is the `WindowConfig::backend` builder named as the E2 observable.
#[test]
fn window_config_exposes_backend_builder() {
    let window_rs = src_file("window.rs");
    let impl_block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "impl WindowConfig {",
        "impl Default for WindowConfig",
    ));
    assert!(
        impl_block.contains("fn backend"),
        "CONTRACT (Phase 7 / E2): `impl WindowConfig` must expose a \
         `pub fn backend(self, b: Backend) -> Self` builder (sibling to the \
         existing `kind(WindowKind) -> Self`), so the runtime / a user can request \
         a render backend per window. This is the `WindowConfig::backend` builder \
         the E2 entry names as the band-aid-immune public observable. EXPECTED RED \
         until E2 lands. (Comments stripped; only a real builder satisfies it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (per-window state) — OwnedWindow holds a backend, not a bare softbuffer
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): `struct OwnedWindow` (app.rs:454) must hold a
// per-window render backend (enum or boxed-trait), REPLACING the bare
// `surface: softbuffer::Surface<...>` (app.rs:461). The whole point of E2 is that
// a window's present path is no longer hard-wired to softbuffer.
#[test]
fn owned_window_holds_a_backend_field_not_bare_softbuffer() {
    let app_rs = src_file("app.rs");
    let block = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "struct OwnedWindow {",
        // The struct body ends before its `impl OwnedWindow` block.
        "impl OwnedWindow {",
    ));

    // The replacement field must name a render backend. Accept the canonical
    // names a maker would use without over-constraining: a `Backend`-typed field,
    // a `backend:` field, or a boxed/enum present-backend holder. The KEY negative
    // is that the field is no longer a bare softbuffer `Surface` declaration.
    let has_backend_field = block.contains("backend")
        || block.contains("Backend")
        || block.contains("WindowBackend")
        || block.contains("present_backend");
    assert!(
        has_backend_field,
        "CONTRACT (Phase 7 / E2): `struct OwnedWindow` (crates/openapp-platform/\
         src/app.rs:454) must hold a per-window render backend field (an enum or \
         boxed-trait that is Softbuffer surface OR Metal layer+context+queue), \
         chosen at window creation, so the present path is no longer hard-wired to \
         softbuffer. Today it holds the bare \
         `surface: softbuffer::Surface<...>` field (app.rs:461). EXPECTED RED \
         until E2 lands. Current OwnedWindow body: {block:?}. (Comments stripped; \
         only a real backend field satisfies it.)"
    );

    // Negative half: the bare softbuffer `Surface` field declaration must be GONE
    // (replaced, not merely supplemented) — D4 demotes softbuffer to a fallback
    // held *inside* the backend, not as a top-level OwnedWindow field. A maker
    // who merely adds a backend field beside the old `surface` field has NOT
    // closed the coupling, so this guards the real refactor.
    assert!(
        !block.contains("surface: softbuffer::Surface"),
        "CONTRACT (Phase 7 / E2 / D4): the bare `surface: softbuffer::Surface<...>` \
         field on `struct OwnedWindow` must be REPLACED by the per-window backend \
         (softbuffer becomes a fallback held inside that backend), not kept \
         alongside it — otherwise the softbuffer coupling E2 exists to remove is \
         still present. EXPECTED RED until E2 lands. (Comments stripped.)"
    );
}

// SPEC-RED(E2, source-structural): `fn redraw` (app.rs:977) must DISPATCH on the
// active backend, NOT unconditionally call `ow.surface.buffer_mut()` (app.rs:1005)
// as it does today. This is the "redraw() routes to the active backend" half of
// the E2 observable.
#[test]
fn redraw_dispatches_on_the_active_backend() {
    let app_rs = src_file("app.rs");
    let redraw_block = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn redraw(&mut self, our_id: WindowId) {",
        // `redraw` ends before `into_app` (the next fn in the impl).
        "fn into_app",
    ));

    // Negative: the unconditional softbuffer acquire must be GONE — redraw must no
    // longer reach a bare `ow.surface.buffer_mut()` without branching on the
    // backend. (D4: the softbuffer acquire moves INTO the Softbuffer backend arm.)
    assert!(
        !redraw_block.contains("ow.surface.buffer_mut()"),
        "CONTRACT (Phase 7 / E2): `fn redraw` must DISPATCH on the per-window \
         backend (a `match`/branch over the `Backend`, the Metal arm presenting \
         through the drawable, the Softbuffer arm doing the raster present), NOT \
         unconditionally call `ow.surface.buffer_mut()` (app.rs:1005) as it does \
         today. While that bare softbuffer acquire is still the only present path \
         in `redraw`, there is no backend dispatch. EXPECTED RED until E2 lands. \
         (Comments stripped; only the real refactor satisfies it.)"
    );

    // Positive: redraw must branch on the backend. Accept the canonical dispatch
    // shapes (a `match` on the backend, or a method call on a backend holder)
    // without over-constraining the exact phrasing.
    let dispatches = redraw_block.contains("backend")
        || redraw_block.contains("Backend")
        || redraw_block.contains("present_backend");
    assert!(
        dispatches,
        "CONTRACT (Phase 7 / E2): `fn redraw` (crates/openapp-platform/src/app.rs:977) \
         must reference / dispatch on the per-window backend so the active backend \
         (Metal vs Softbuffer) drives the present. Today the redraw body never \
         mentions a backend — it is hard-wired to softbuffer. EXPECTED RED until E2 \
         lands. Current redraw body: {redraw_block:?}. (Comments stripped; only a \
         real backend dispatch satisfies it.)"
    );
}
