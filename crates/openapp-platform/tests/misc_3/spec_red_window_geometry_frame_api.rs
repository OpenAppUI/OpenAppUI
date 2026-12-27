//! INTENTIONAL RED — source-presence witness for the Phase 6.1 B3 window-frame
//! PLATFORM primitive (`openapp-platform`).
//!
//! EXPECTED TO FAIL until phase6.1 card **p61-09** (B3 platform: window-frame
//! origin/size API) lands.
//!
//! ## What this pins
//!
//! B3 (session / window-state restore) needs the framework to be able to
//! (a) READ a live window's outer frame (origin + size) at save time, and
//! (b) APPLY a saved origin at window-creation time. Today neither exists:
//!
//!   * `WindowConfig` (crates/openapp-platform/src/window.rs, `pub struct
//!     WindowConfig`) carries `size` but NO origin/position field, so a created
//!     window cannot be told WHERE to open. (`build_attributes` at
//!     crates/openapp-platform/src/app.rs builds winit `WindowAttributes` with
//!     `.with_inner_size(...)` but never `.with_position(...)`.)
//!   * `WindowHandle` (`impl WindowHandle`) exposes `size()` but NO position
//!     getter — there is no way to read the live outer origin to persist it.
//!   * `WindowEvent::Moved` is explicitly IGNORED at
//!     crates/openapp-platform/src/event_translate.rs:495 ("window position is
//!     not yet exposed in `UiEvent`"), so the runtime never observes a move.
//!
//! This card adds the PLATFORM half of the B3 hook, mirroring the existing
//! `size()` / `WindowConfig::size()` shape:
//!
//!   * `WindowConfig::position(Point) -> Self` builder + a `position:
//!     Option<Point>` field, applied via `WindowAttributes::with_position(...)`
//!     in `build_attributes` (winit 0.30 `with_position` exists); AND
//!   * `WindowHandle::outer_position(&self) -> Option<Point>` getter on the LIVE
//!     handle, sibling to `size()`, forwarding to the registry-backed
//!     `winit::window::Window::outer_position()` (returns `None` on a stale
//!     handle, matching the `size()` fallback doctrine).
//!
//! NO `platform -> platform-services` edge: this card adds ONLY the geometry
//! primitives. The Preferences read + the save/restore orchestration live in the
//! runtime (`openapp-widget`, card p61-10) which sits ABOVE both crates.
//!
//! ## Why RED / the gap
//!
//! Re-derived on the current tree @ 142b10c5:
//!   * `pub struct WindowConfig` has fields `title,size,min_size,resizable,
//!     decorations,transparent,always_on_top,chrome,kind` — NO `position`.
//!   * `impl WindowConfig` has `title/size/min_size/resizable/decorations/
//!     transparent/always_on_top/chrome/kind` builders — NO `position`.
//!   * `impl WindowHandle` has `size` but NO `outer_position`.
//! So all three assertions below fail at the presence check (NOT a build error).
//!
//! ## AP#15 source-presence idiom (precedent: tests/spec_red_window_size_signal_api.rs)
//!
//! A direct behavioral call to an absent API is a *build* error, not a *test*
//! failure, so it cannot be a runnable RED witness. Like the size-signal
//! witness, this reads the production source at RUNTIME (`std::fs`, NOT
//! `include_str!` — a moved file must fail loudly at the read), strips comment
//! lines so a COMMENT cannot satisfy the requirement (band-aid immune), and
//! asserts the real declarations are present. The BEHAVIORAL observable (the
//! frame round-trips through creation) is authored by the EXECUTION maker inside
//! card p61-10 when the API exists.
//!
//! ## AP#18 (revert-replay) note
//!
//! When p61-09 lands and greens this witness, reverting it — removing the
//! `position` field/builder from `WindowConfig`, or removing
//! `fn outer_position` from `impl WindowHandle` — must turn this witness RED
//! again. The assertions key on the real `pub struct WindowConfig` / `impl
//! WindowConfig` / `impl WindowHandle` slices, not a proxy, so the revert cannot
//! be masked.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness is intentionally un-`#[ignore]`'d and RED. It is the
//! source-presence gate for the B3 platform geometry primitive. Do NOT delete it
//! and do NOT `#[ignore]` it to quiet CI — it is supposed to be RED until
//! p61-09 lands, then it stands as the regression guard for that surface. Per
//! house convention the file is dependency-free (std-only) and ungated.
//!
//! ## Registry pointer
//!
//! Plan home: docs/build/phase6.1-AppPrimitives/INDEX.md (Phase 6.1 — B3 owns
//! the window-geometry save/restore hook; p61-09 = platform primitive, p61-10
//! = runtime wiring).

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
             region this Phase 6.1 B3 source-presence witness pins was renamed or \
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
// p61-09 (config) — WindowConfig gains an origin/position field + builder
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(p61-09, source-structural): `pub struct WindowConfig` must gain a
// `position: Option<Point>` (or `origin: Option<Point>`) field so a created
// window can be told WHERE to open — the restore half of B3. Re-derived: today
// the struct has size/min_size but no positional field.
#[test]
fn window_config_has_position_field() {
    let window_rs = src_file("window.rs");
    let block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "pub struct WindowConfig {",
        "}",
    ));
    let has_position = block.contains("position:") || block.contains("origin:");
    assert!(
        has_position,
        "CONTRACT (Phase 6.1 / p61-09): `pub struct WindowConfig` must carry a \
         `position: Option<Point>` (or `origin: Option<Point>`) field so a saved \
         window frame's ORIGIN can be applied at creation (B3 restore). Today \
         the struct has `size`/`min_size` but no positional field, so a window \
         cannot be told where to open. EXPECTED RED until p61-09 lands. \
         (Comment lines are stripped before this check; only a real field \
         satisfies it.)"
    );
}

// SPEC-RED(p61-09, source-structural): `impl WindowConfig` must expose a
// `pub fn position(self, ...) -> Self` builder (sibling to `size`), AND
// `build_attributes` (app.rs) must thread it through to winit's `with_position`.
#[test]
fn window_config_exposes_position_builder_and_attributes_wiring() {
    let window_rs = src_file("window.rs");
    let impl_block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "impl WindowConfig {",
        "impl Default for WindowConfig",
    ));
    assert!(
        impl_block.contains("fn position") || impl_block.contains("fn origin"),
        "CONTRACT (Phase 6.1 / p61-09): `impl WindowConfig` must expose a \
         `pub fn position(self, pos: Point) -> Self` builder (sibling to \
         `size`), so the runtime can seed a restored origin onto the config it \
         hands to `WindowHandle::open` / `run_app`. EXPECTED RED until p61-09 \
         lands. (Comments stripped; only a real builder satisfies it.)"
    );

    // The field must actually reach winit, or the builder is dead. Pin the
    // `build_attributes` -> `with_position` wiring in app.rs.
    let app_rs = strip_comment_lines(&src_file("app.rs"));
    assert!(
        app_rs.contains("with_position"),
        "CONTRACT (Phase 6.1 / p61-09): `OpenAppHandler::build_attributes` \
         (crates/openapp-platform/src/app.rs) must apply the config's position \
         via `winit::window::WindowAttributes::with_position(...)` (winit 0.30 \
         provides it), exactly as it already applies `.with_inner_size(...)`. \
         Without this the `WindowConfig::position` builder is dead and the \
         restored origin never reaches the OS window. EXPECTED RED until p61-09 \
         lands. (Comments stripped; only a real `with_position` call satisfies \
         it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// p61-09 (getter) — the LIVE WindowHandle exposes outer_position()
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(p61-09, source-structural): the LIVE `WindowHandle` must expose
// `pub fn outer_position(&self) -> Option<Point>`, sibling to `size()`,
// forwarding to the registry-backed `winit::window::Window::outer_position()` so
// the runtime can READ a window's origin at save time. Today only `size()`
// exists, and `WindowEvent::Moved` is dropped (event_translate.rs:495), so the
// origin is unobservable.
#[test]
fn window_handle_exposes_outer_position() {
    let window_rs = src_file("window.rs");
    let block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "impl WindowHandle {",
        "// Multi-window dispatcher (Phase 1",
    ));
    assert!(
        block.contains("fn outer_position"),
        "CONTRACT (Phase 6.1 / p61-09): the LIVE `WindowHandle` must expose \
         `pub fn outer_position(&self) -> Option<Point>`, sibling to `size()`, \
         a registry-backed forward to the underlying \
         `winit::window::Window::outer_position()` (returning `None` on a stale \
         handle, matching the `size()` fallback doctrine). This is the SAVE half \
         of B3 — the runtime reads the live origin to persist it. EXPECTED RED \
         until p61-09 lands. (Comments stripped; only a real `fn \
         outer_position` in the `impl WindowHandle` block satisfies it.)"
    );
}
