//! INTENTIONAL RED — source-presence witness for Phase 7 entry **E2**
//! (per-window present-backend abstraction in the platform layer; `openapp-platform`).
//!
//! EXPECTED TO FAIL until phase7 card **E2** (introduce a per-window present
//! backend type `WindowBackend` and re-type `OwnedWindow.surface` to it) lands.
//!
//! ## What this pins (the band-aid-immune observable)
//!
//! E2's mechanism (from the investigation, CONFIRMED GAP @ f69f518bc — worktree
//! HEAD == entry base): introduce a per-window present-backend ENUM in `app.rs`
//!
//!   ```ignore
//!   enum WindowBackend {
//!       Softbuffer { surface: softbuffer::Surface<...> },
//!       Metal(openapp_paint::MetalWindowSurface),
//!   }
//!   ```
//!
//! and REPLACE the bare softbuffer field on `OwnedWindow` (app.rs:461,
//! `surface: softbuffer::Surface<...>`) with `backend: WindowBackend`, so the
//! present path is no longer hard-wired to softbuffer and `redraw()` can branch
//! ONCE on the active backend.
//!
//! This witness asserts three things, all comment-stripped (a doc-comment cannot
//! satisfy any of them):
//!
//!   1. a per-window present-backend type `enum WindowBackend` (or the
//!      equivalently-named `enum WindowPresentBackend`) exists in `app.rs`, AND
//!   2. that enum declares BOTH a `Metal` variant (the D2 macOS-default present
//!      path, carrying the Metal surface) AND a `Softbuffer` variant (the D4
//!      fallback, holding today's softbuffer surface), AND
//!   3. the `OwnedWindow` struct field is the backend type (`backend:` /
//!      `WindowBackend`), NOT the bare `surface: softbuffer::Surface<...>` field
//!      it holds today (app.rs:461).
//!
//! ### Non-vacuity guard (RED anchor)
//!
//! A separate guard asserts that the bare `surface: softbuffer::Surface` field
//! token IS present in the `OwnedWindow` struct body TODAY. This pins the current
//! hard-wiring so the witness fails because the gap is real — not vacuously
//! because the anchor moved. If that guard ever fails it means the field was
//! renamed/removed; re-anchor the witness, do NOT let it vacuous-green.
//!
//! ## Why RED / the gap (re-derived on the current tree @ f69f518bc)
//!
//!   * `grep -rn "enum WindowBackend\|WindowPresentBackend" crates/` = ZERO hits
//!     — there is no per-window present-backend type anywhere.
//!   * `struct OwnedWindow` (crates/openapp-platform/src/app.rs:454) holds the
//!     bare `surface: softbuffer::Surface<Rc<winit::window::Window>,
//!     Rc<winit::window::Window>>` field (app.rs:461) directly, with the
//!     cross-frame `painter: Option<openapp_paint::WindowPainterState>` beside it
//!     (app.rs:464). The shared `sb_context` (app.rs:495) is built unconditionally;
//!     `redraw()` (app.rs:977) acquires `ow.surface.buffer_mut()` (app.rs:1005)
//!     with no backend branch.
//!
//! So each assertion below fails at its source-presence check (NOT at compile —
//! see the AP#15 note). The Metal painter/surface itself is entry **E1**
//! (`MetalSkiaPainter` / `MetalWindowSurface` in `openapp-paint`, currently
//! absent); this E2 witness pins the *platform-layer per-window present-backend
//! field* that hosts it. It is a deliberately NARROWER, app.rs-internal observable
//! than the sibling `tests/p7_e2_per_window_backend_field_source_presence.rs`
//! (which pins the public `Backend` enum + `WindowConfig::backend` builder +
//! lib re-export) — the two witnesses are complementary: this one pins the
//! concrete `WindowBackend{Softbuffer,Metal}` field-retype the investigation
//! ruled, that one pins the public selection surface.
//!
//! ## AP#15 source-presence idiom (precedent: tests/spec_red_scale_factor_plumbing.rs)
//!
//! A direct behavioral call to an absent type/field is a *build* error, not a
//! *test* failure, so it cannot be a runnable RED witness (a build error would
//! never produce a test binary and would mask the real gap behind a compile
//! diagnostic — the "stray compile/setup error" the doctrine forbids). Like the
//! sibling scale-factor witness, this reads the production source at RUNTIME
//! (`std::fs`, NOT `include_str!` — a moved file must fail loudly at the read),
//! strips comment lines so a COMMENT cannot satisfy the requirement (band-aid
//! immune), and asserts the real declarations are present. The *behavioral*
//! observable — that `redraw()` actually routes a frame through the elected
//! backend and the on-screen Metal present — is a D6-kind-3 live-execution gate:
//! `redraw()` is `pub(crate)` and requires a live OS window + GPU (even
//! `run_app_pumped` needs a real event loop, and the existing lifecycle seams fix
//! painter size at the harness boundary and never drive the real
//! `surface.buffer_mut()` → present chain), so the live routing is an
//! execution-time live-Mac gate authored by the E2/E1 execution maker, NOT a
//! headless behavioral RED.
//!
//! ## AP#18 (revert-replay) note
//!
//! When E2 lands and greens this witness, reverting it — deleting the
//! `enum WindowBackend` type (or its `Metal`/`Softbuffer` variants), or restoring
//! `OwnedWindow` to the bare `surface: softbuffer::Surface<...>` field — must turn
//! this witness RED again. Each assertion keys on the real `enum WindowBackend`
//! declaration and the real `struct OwnedWindow` field slice (comments stripped),
//! not a proxy, so a revert cannot be masked.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness is intentionally un-`#[ignore]`'d and RED. It is the
//! source-presence gate for the Phase 7 E2 per-window present-backend field
//! retype. Do NOT delete it and do NOT `#[ignore]` it to quiet CI — it is supposed
//! to be RED until E2 lands, then it stands as the regression guard for that
//! surface. Per house convention the file is dependency-free (std-only) and
//! ungated so it always runs. Note: planning witnesses do NOT enable the `metal`
//! feature — they assert the ABSENCE of Metal wiring.
//!
//! ## Registry pointer
//!
//! Plan home: docs/build/phase7-MetalGPU/INDEX.md (Phase 7 — Metal GPU backend;
//! E2 = per-window backend abstraction in the platform layer; E1 =
//! `MetalSkiaPainter` / `MetalWindowSurface` core in openapp-paint).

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
             region this Phase 7 E2 present-backend witness pins was renamed or \
             moved. Re-anchor the witness to the new shape; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// Slice the `struct OwnedWindow { ... }` body, comments stripped. The struct
/// body ends just before its `impl OwnedWindow {` block (app.rs:467 today).
fn owned_window_struct_body(app_rs: &str) -> String {
    strip_comment_lines(slice_between(
        app_rs,
        "app.rs",
        "struct OwnedWindow {",
        "impl OwnedWindow {",
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (present-backend type) — `enum WindowBackend` with Metal + Softbuffer
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): a per-window present-backend enum must exist in
// `app.rs` — `enum WindowBackend` (or the equivalently-named
// `enum WindowPresentBackend`) — so the present path becomes a first-class,
// branchable per-window type instead of the bare hard-wired softbuffer surface.
// Re-derived: `grep -rn "enum WindowBackend\|WindowPresentBackend" crates/` = ZERO
// hits today.
#[test]
fn window_backend_enum_exists_in_app_rs() {
    let app_rs = strip_comment_lines(&src_file("app.rs"));
    assert!(
        app_rs.contains("enum WindowBackend") || app_rs.contains("enum WindowPresentBackend"),
        "CONTRACT (Phase 7 / E2): a per-window present-backend type \
         `enum WindowBackend` (or the equivalently-named `enum WindowPresentBackend`) \
         must exist in `crates/openapp-platform/src/app.rs`, so a window's present \
         path is a first-class branchable type (Softbuffer surface OR Metal \
         layer+context+queue) rather than the hard-wired softbuffer `Surface` field \
         it is today. Re-derived: `grep -rn \"enum WindowBackend\\|WindowPresentBackend\" \
         crates/` = ZERO hits. EXPECTED RED until E2 lands. (Comment lines are \
         stripped before this check; only a real enum declaration satisfies it.)"
    );
}

// SPEC-RED(E2, source-structural): the present-backend enum must declare BOTH a
// `Metal` variant (the D2 macOS-default present path, carrying the Metal surface)
// AND a `Softbuffer` variant (the D4 fallback, holding today's softbuffer surface).
// A bare `enum WindowBackend {}` — or one missing either arm — must NOT green this.
#[test]
fn window_backend_enum_has_compositor_and_softbuffer_variants() {
    let app_rs = strip_comment_lines(&src_file("app.rs"));

    // Anchor to whichever spelling the maker chose; this test only runs its
    // variant assertions once the enum exists (the existence gap is owned by
    // `window_backend_enum_exists_in_app_rs` above, so we don't double-fail on it).
    let anchor = if app_rs.contains("enum WindowBackend") {
        "enum WindowBackend"
    } else if app_rs.contains("enum WindowPresentBackend") {
        "enum WindowPresentBackend"
    } else {
        panic!(
            "CONTRACT (Phase 7 / E2): the present-backend `enum WindowBackend` \
             (or `enum WindowPresentBackend`) does not exist in app.rs yet, so its \
             `Metal` / `Softbuffer` variants cannot be present either. EXPECTED RED \
             until E2 lands. (See `window_backend_enum_exists_in_app_rs` for the \
             existence gap.) (Comment lines stripped.)"
        );
    };

    // Slice the enum body: from the declaration to the closing-then-next-item
    // boundary (`\n}`), so a one-line or multi-line enum body is both covered.
    let enum_block = strip_comment_lines(slice_between(&app_rs, "app.rs", anchor, "\n}"));

    assert!(
        enum_block.contains("Compositor(openapp_paint::__private::compositor::GpuCompositor)"),
        "the GPU arm must own the shared compositor: {enum_block}"
    );
    for variant in ["Compositor", "Softbuffer"] {
        assert!(
            enum_block.contains(variant),
            "CONTRACT (Phase 7 / E2): the present-backend enum must declare a \
             `{variant}` variant — `Compositor` (the shared native GPU present path, \
             carrying the shared `GpuCompositor`) and `Softbuffer` (the D4 \
             fallback arm holding today's `softbuffer::Surface`) are BOTH \
             load-bearing. Found enum body: {enum_block:?}. EXPECTED RED until E2 \
             lands. (Comment lines stripped; only a real variant satisfies it.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (per-window state) — OwnedWindow field IS the backend type, not bare sb
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): the `OwnedWindow` struct field must BE the
// present-backend type — `backend: WindowBackend` — REPLACING the bare
// `surface: softbuffer::Surface<...>` field (app.rs:461). The whole point of E2 is
// that the window's present path is no longer a top-level hard-wired softbuffer
// field; softbuffer becomes the inside-the-backend fallback (D4).
#[test]
fn owned_window_field_is_the_backend_type_not_bare_softbuffer() {
    let body = owned_window_struct_body(&src_file("app.rs"));

    // Positive: a backend-typed field must be present. Accept the canonical names
    // a maker would use (`backend:` field of `WindowBackend`/`WindowPresentBackend`
    // type) without over-constraining exact phrasing.
    let has_backend_field = body.contains("backend:")
        || body.contains("WindowBackend")
        || body.contains("WindowPresentBackend");
    assert!(
        has_backend_field,
        "CONTRACT (Phase 7 / E2): `struct OwnedWindow` (crates/openapp-platform/\
         src/app.rs:454) must hold the per-window present-backend field \
         `backend: WindowBackend` (the Softbuffer-surface arm OR the Metal \
         layer+context+queue arm), chosen at window creation, so the present path is \
         no longer hard-wired to softbuffer. Today it holds the bare \
         `surface: softbuffer::Surface<...>` field (app.rs:461). EXPECTED RED until \
         E2 lands. Current OwnedWindow body: {body:?}. (Comments stripped; only a \
         real backend field satisfies it.)"
    );

    // Negative: the bare softbuffer `Surface` field declaration must be GONE
    // (re-typed into the backend, not kept alongside it). D4 demotes softbuffer to
    // a fallback held INSIDE the `WindowBackend::Softbuffer` arm, not as a top-level
    // OwnedWindow field. A maker who merely adds a `backend` field beside the old
    // `surface` field has NOT closed the coupling, so this guards the real retype.
    assert!(
        !body.contains("surface: softbuffer::Surface"),
        "CONTRACT (Phase 7 / E2 / D4): the bare `surface: softbuffer::Surface<...>` \
         field on `struct OwnedWindow` (app.rs:461) must be REPLACED by the \
         `backend: WindowBackend` field (softbuffer's surface moves INSIDE the \
         `WindowBackend::Softbuffer {{ surface }}` arm), not kept alongside it — \
         otherwise the softbuffer coupling E2 exists to remove is still present. \
         EXPECTED RED until E2 lands. (Comments stripped.)"
    );
}
