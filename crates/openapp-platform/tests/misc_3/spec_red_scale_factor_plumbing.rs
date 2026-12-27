//! SPEC-RED truth-bomb for the **scale-factor plumbing** seam of
//! `openapp-platform`.
//!
//! HOUSE POLICY (precedent: `tests/spec_red_lifecycle_main_window.rs`,
//! commit 4e72d7bb, + the `tests/spec_red_*.rs` family): each test below pins
//! a confirmed production defect by asserting the DESIRED/documented contract.
//! They start RED and turn GREEN only on the real fix.
//!
//! ## Defect B — the live `WindowHandle` exposed neither `scale_factor()` nor
//! `size()` (FIXED 2026-06-13; these are now regression guards).
//!
//! ARCH §11.1:4509 declares `scale_factor() -> f32` on the window surface. The
//! DEAD `Window` wrapper had both `scale_factor()` (window.rs:487) and `size()`
//! (window.rs:495) but is never constructed; the LIVE user-facing
//! `WindowHandle` (window.rs:577+) — the only handle production code mints
//! (`OpenAppHandler::drain_pending_windows` → `App::window_created`) — had no
//! way to read the OS scale factor or the client size. The platform fix
//! restored both on `WindowHandle` as registry-backed forwards to the
//! underlying `Rc<winit::window::Window>`. These two witnesses now pass and
//! stand as the regression guard for that contract — do NOT weaken or delete
//! them.
//!
//! ## `ScaleFactorChanged` is dropped by contract
//!
//! `event_translate.rs` maps `W::ScaleFactorChanged { .. }` to
//! `TranslateOut::empty()`: scale is pulled from the window on demand, and
//! v0.1 has no `UiEvent::ScaleFactorChanged` variant (ARCH §3.1:126, §7.2;
//! pinned by `seam_lifecycle_v0_1_uievent_has_no_scale_factor_changed_variant`).
//! The widget runtime pulls the per-frame scale through
//! `WindowHandle::scale_factor()`; its regression guards live in
//! `crates/openapp-widget/tests/spec_2/spec_red_runtime_scale_factor.rs`.
//!
//! ## W2 — the live owned-window scale read is SCATTERED, not consolidated
//!
//! The platform PULLS the live scale correctly (the right model), but reads it
//! in THREE scattered places via the raw `ow.inner.scale_factor()` form:
//! `App::redraw` (app.rs:854), the `Resized` arm (app.rs:1047), and the catch-
//! all input arm (app.rs:1069). "Ad-hoc isn't tolerated" — the per-frame live
//! scale of an owned window should be read through ONE sanctioned helper (e.g.
//! `OwnedWindow::scale_factor()` / `App::window_scale(id)`), not duplicated at
//! every call site. This witness pins the consolidation: a single named helper
//! exists AND the raw `ow.inner.scale_factor()` read appears at most once
//! outside it. RED today (3 scattered raw reads, no helper) → GREEN when the
//! reads route through one source.
//!
//! Per house convention the file is dependency-free (std-only) and ungated so
//! it always runs.

use std::fs;
use std::path::Path;

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). This makes the structural assertions band-aid
/// immune: writing the required code in a COMMENT cannot green these tests —
/// only real code can.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not
/// including) the next occurrence of `end_marker`; to end-of-input if the end
/// marker never appears. Panics with a re-anchoring hint if the start marker
/// is gone.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this SPEC-RED scale-factor witness pins was renamed or \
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
// Defect B — the live WindowHandle exposes scale_factor() and size()
//   (restored on the live handle; these guard against regression)
// ─────────────────────────────────────────────────────────────────────────

/// Slice the `impl WindowHandle { ... }` block, comments stripped.
fn window_handle_impl_block(window_rs: &str) -> String {
    strip_comment_lines(slice_between(
        window_rs,
        "window.rs",
        "impl WindowHandle {",
        // The block ends just before the multi-window-dispatcher region.
        "// Multi-window dispatcher (Phase 1",
    ))
}

// GUARD(defect B, scale_factor): the LIVE user-facing `WindowHandle`
// (window.rs:577+) must expose `scale_factor()`. ARCH §11.1:4509 declares it on
// the window surface; the dead `Window` wrapper had it (window.rs:487) but is
// never constructed. The handle holds a weak ref into the registry of
// `Rc<winit::window::Window>`, so this is a thin forward (mirror `set_title` /
// `focus`). A direct behavioral call cannot be a RED test (a missing method is
// a build error, not a failure), so this is source-structural: slice the
// `impl WindowHandle` block, strip comments, require a `fn scale_factor`.
#[test]
fn window_handle_exposes_scale_factor() {
    let window_rs = src_file("window.rs");
    let block = window_handle_impl_block(&window_rs);
    assert!(
        block.contains("fn scale_factor"),
        "CONTRACT (defect B / ARCH §11.1:4509): the LIVE `WindowHandle` must \
         expose `pub fn scale_factor(&self) -> f32`, forwarding to the \
         registry's `Rc<winit::window::Window>` (mirror `set_title` / `focus`: \
         `rt.borrow().windows.get(&self.id).map(|w| w.scale_factor() as f32)`). \
         The accessor must live on the live handle, not only the DEAD, \
         never-constructed `Window` wrapper (window.rs:487). (Comment lines are \
         stripped before this check; only a real `fn scale_factor` in the \
         `impl WindowHandle` block satisfies it.)"
    );
}

// GUARD(defect B, size): same shape for the client-area `size()` accessor. The
// dead `Window` wrapper had `fn size()` (window.rs:495, logical pixels via
// `inner_size().to_logical(scale)`); the live handle must expose it too so a
// handle holder can read the current logical client size without going through
// the `App::draw(window, painter, size)` callback parameter.
#[test]
fn window_handle_exposes_size() {
    let window_rs = src_file("window.rs");
    let block = window_handle_impl_block(&window_rs);
    assert!(
        block.contains("fn size"),
        "CONTRACT (defect B): the LIVE `WindowHandle` must expose `pub fn \
         size(&self) -> Size` returning the current client area in logical \
         pixels, forwarding to the registry window (mirror the dead `Window` \
         wrapper at window.rs:495: `inner_size().to_logical(scale_factor)`). \
         The accessor must live on the live handle, not only the \
         never-constructed `Window` wrapper. (Comment lines are stripped; only \
         a real `fn size` in the `impl WindowHandle` block satisfies this.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// W2 — the live owned-window scale read must be consolidated to ONE helper
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(W2, source-structural): the platform pulls the owned winit window's
// live scale (the correct PULL model) but does so via the raw
// `ow.inner.scale_factor()` form at THREE scattered sites — `App::redraw`
// (app.rs:854), the `Resized` arm (app.rs:1047), and the catch-all input arm
// (app.rs:1069). "Ad-hoc isn't tolerated": the per-frame live scale should be
// sourced through ONE sanctioned helper, not duplicated. This witness asserts
// the consolidation: (1) a named helper that reads the owned window's scale
// exists, AND (2) the raw `ow.inner.scale_factor()` token appears AT MOST ONCE
// outside that helper (the one inside the helper body is the single source).
//
// Comment-immune: comment lines are stripped before counting, so writing the
// reads in a comment cannot change the count. The token counted is
// `.inner.scale_factor()` — the OWNED-window live winit-scale read (via the
// `OwnedWindow.inner: Rc<winit::window::Window>` field, app.rs:368) — which
// matches both the current call-site form `ow.inner.scale_factor()` AND the
// helper-body form `self.inner.scale_factor()` a consolidating
// `impl OwnedWindow` method would use. It does NOT match the unrelated
// `NoopPainter::scale(&mut self, ...)` trait stub (app.rs:306) or the
// `WindowHandle`/`Window` accessors in window.rs (those forward via
// `w.scale_factor()`, no `.inner.` prefix).
#[test]
fn owned_window_live_scale_read_is_consolidated_to_one_helper() {
    let app_rs = src_file("app.rs");
    let stripped = strip_comment_lines(&app_rs);

    // The raw owned-window live winit-scale read token. Today this appears 3×
    // (app.rs:854/:1047/:1069 — each spelled `ow.inner.scale_factor()`). The
    // trailing `()` distinguishes it from a field; the `.inner.` segment pins
    // it to the OwnedWindow's underlying winit window (and lets the single
    // surviving read inside a consolidating `impl OwnedWindow` helper —
    // `self.inner.scale_factor()` — still count, so this witness greens at
    // raw_count == 1 rather than fighting its own non-vacuity guard).
    const RAW: &str = ".inner.scale_factor()";
    let raw_count = stripped.matches(RAW).count();

    // A sanctioned helper: a `fn` whose name carries `scale` AND that reads the
    // owned window scale. We detect the helper by a `fn` declaration whose NAME
    // carries `scale`, other than the existing `NoopPainter` trait stub
    // `fn scale(&mut self, _: f32, _: f32)` (a no-op painter method that takes a
    // scale, does not READ one). The fix would add something like
    // `fn scale_factor_of(&self, id: WindowId) -> f32`,
    // `fn window_scale(&self, id: WindowId) -> f32`, or
    // `impl OwnedWindow { fn scale_factor(&self) -> f32 { self.inner.scale_factor() as f32 } }`.
    let has_named_helper = stripped.lines().filter(|l| l.contains("fn ")).any(|l| {
        // Name carries `scale` somewhere after the `fn ` token. Broad enough
        // to catch `scale_factor` / `scale_of` / `window_scale` helper names.
        let has_scale_name = l
            .split_once("fn ")
            .map(|(_, rest)| rest.contains("scale"))
            .unwrap_or(false);
        // Exclude the NoopPainter no-op `fn scale(&mut self, _: f32, _: f32)`
        // (takes a scale, never reads one — not a consolidating reader).
        let is_noop_painter_stub = l.contains("fn scale(&mut self, _: f32, _: f32)");
        has_scale_name && !is_noop_painter_stub
    });

    // Consolidated IFF: a named scale helper exists AND the raw read appears at
    // most once OUTSIDE it (i.e. total raw reads ≤ 1 — the single read living
    // inside the helper body). Today: no helper, raw_count == 3 → RED.
    let consolidated = has_named_helper && raw_count <= 1;

    // Non-vacuity guard: the raw read MUST be locatable today. If it's gone the
    // witness can't pin the scatter — fail loudly so a refactor re-anchors the
    // token rather than vacuous-greening.
    assert!(
        raw_count >= 1,
        "SANITY (W2): the raw owned-window scale read {RAW:?} is no longer \
         present in app.rs (comments stripped). If the reads were legitimately \
         consolidated through a helper the token may now appear only inside it \
         (count == 1) — that is the GREEN state, not this branch. If the \
         OwnedWindow scale-read shape was refactored away entirely, re-anchor \
         this witness's token; do NOT let it vacuous-green."
    );

    assert!(
        consolidated,
        "DESIRED CONTRACT (W2): the live owned-window scale must be PULLED \
         through ONE sanctioned helper, not read ad-hoc at scattered sites. \
         Today the raw `.inner.scale_factor()` read appears {raw_count}× — at \
         `App::redraw` (app.rs:854), the `Resized` arm (app.rs:1047), and the \
         catch-all input arm (app.rs:1069), each spelled \
         `ow.inner.scale_factor()` — with NO single source. \"Ad-hoc isn't \
         tolerated\": consolidate to one helper (e.g. \
         `impl OwnedWindow {{ fn scale_factor(&self) -> f32 }}` or \
         `App::window_scale(&self, id) -> f32`) and route all three reads \
         through it, so the raw `.inner.scale_factor()` read survives in \
         exactly one place (the helper body). CURRENT STATE: named scale \
         helper present = {has_named_helper}; raw `.inner.scale_factor()` \
         reads = {raw_count} (want a helper + ≤ 1 raw read = the single one \
         inside the helper). (Comment lines are stripped before counting; a \
         comment cannot change the count, and the counted token does not match \
         the `NoopPainter::scale` trait stub at app.rs:306.)",
    );
}
