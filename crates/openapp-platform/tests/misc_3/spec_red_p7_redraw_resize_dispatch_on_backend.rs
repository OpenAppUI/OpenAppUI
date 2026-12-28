//! INTENTIONAL RED — source-presence witness for Phase 7 entry **E2**
//! (per-window render-backend DISPATCH STRUCTURE inside `redraw()` + `resize()`;
//! crate `openapp-platform`).
//!
//! EXPECTED TO FAIL until phase7 card **E2** (per-window `WindowBackend` enum +
//! the once-per-fn dispatch branch in `redraw()` and `resize()`) lands.
//!
//! ## What this pins (the band-aid-immune observable) — and how it differs from
//! the sibling `p7_e2_per_window_backend_field_source_presence.rs`
//!
//! The sibling E2 witness pins the *public* half of the abstraction (a `pub enum
//! Backend`, its `lib.rs` re-export, the `WindowConfig::backend(...)` builder) and
//! the *presence* of a non-softbuffer field on `OwnedWindow` + a backend reference
//! inside `redraw`. THIS witness pins the **production dispatch STRUCTURE** of the
//! two per-window present entry points — and adds the `resize()` path the sibling
//! never touches:
//!
//!   * `fn redraw` (crates/openapp-platform/src/app.rs:977) must, in its body,
//!     branch ONCE on the per-window backend — a `match` over the `WindowBackend`
//!     variants, so a `Metal` arm AND a `Softbuffer`/`WindowBackend::` arm token
//!     both appear in the dispatch region — rather than unconditionally acquiring
//!     `ow.surface.buffer_mut()` (the bare softbuffer present path, app.rs:1005)
//!     for every window regardless of backend.
//!   * `fn resize` (crates/openapp-platform/src/app.rs:939) must branch the SAME
//!     way — the Softbuffer arm doing today's `ow.surface.resize(w, h)`
//!     (app.rs:949), the Metal arm updating the layer's `drawableSize` — rather
//!     than unconditionally calling `ow.surface.resize(...)` for every window.
//!     (`resize()` is part of E2's dispatch surface and is the attach point for the
//!     E4 swap-chain-recreation seam; the sibling witness omits it entirely.)
//!
//! ### The RED anchors (band-aid-immune, comment-stripped)
//!
//! Each fn is asserted via TWO halves so neither a comment nor a half-refactor can
//! green it:
//!
//!   * **RED anchor / negative half** — the *unconditional* softbuffer token must
//!     be GONE from the dispatch region. For `redraw` that is the bare
//!     `ow.surface.buffer_mut()` (must be present TODAY = proves the gap is real;
//!     must be GONE-from-the-unconditional-path after wiring = proves the fix). For
//!     `resize` that is the bare `ow.surface.resize` call. (Per D4 the softbuffer
//!     acquire/resize moves INTO the Softbuffer match arm, where it is reached
//!     through the backend, not unconditionally — so the bare top-level call
//!     disappears.)
//!   * **backend-variant arm / positive half** — a backend-variant arm token (a
//!     `WindowBackend::` path, or both a `Metal` and a `Softbuffer` arm token)
//!     must appear in the dispatch region, proving the body actually branches over
//!     the backend variants rather than merely *mentioning* a backend field.
//!
//! This is NOT a return-value / trace / `NextWake` proxy — it reads the actual
//! production dispatch structure of the two hot-path present entry points. The
//! redraw + resize fn bodies are sliced with `slice_between` so the assertions are
//! scoped to exactly those regions (a `match` elsewhere in `app.rs` cannot green
//! them, and the bare-softbuffer-token check is not polluted by unrelated code).
//!
//! ## Why RED / the gap (re-derived on the current tree @ f69f518bc — worktree HEAD)
//!
//! Re-derived BY SYMBOL (not trusting the entry's drifted line cites):
//!
//!   * `struct OwnedWindow` (app.rs:454) holds the bare field
//!     `surface: softbuffer::Surface<Rc<winit::window::Window>, Rc<winit::window::Window>>`
//!     (app.rs:461) — there is NO per-window backend abstraction.
//!   * `fn resize` (app.rs:939) calls `ow.surface.resize(w, h)` unconditionally
//!     (app.rs:949) for every window — no backend branch.
//!   * `fn redraw` (app.rs:977) acquires `ow.surface.buffer_mut()` unconditionally
//!     (app.rs:1005), moves the buffer into `SkiaPainter::begin_frame_into`
//!     (app.rs:1044), and the softbuffer present is consumed inside
//!     `end_frame`/`end_frame_back_into` (app.rs:1052-1053) — again, no branch.
//!   * `grep -rn "enum WindowBackend" crates/` = ZERO; `grep -rn "enum Backend"
//!     crates/` = ZERO. The `backend:` tokens that DO exist in app.rs (e.g.
//!     :842/:1559) are `&'static str` PlatformError / trace tags, NOT a render
//!     backend type — so the per-window dispatch this witness pins is genuinely
//!     absent.
//!
//! So `redraw_branches_once_on_the_window_backend` and
//! `resize_branches_once_on_the_window_backend` each fail at the positive half
//! (no `WindowBackend`/variant arm token in the body) — the genuine downstream
//! source-presence assertion — NOT at a compile/setup error (the witness only
//! reads source text via `std::fs`; it never references the absent `WindowBackend`
//! type, so it always compiles). The Metal painter itself is entry **E1**
//! (`MetalSkiaPainter` in `openapp-paint`, absent today).
//!
//! ## Production mechanism it greens on
//!
//! E2 wiring: introduce a per-window `enum WindowBackend { Softbuffer { surface },
//! Metal(MetalWindowSurface) }`; replace `OwnedWindow.surface` with `backend:
//! WindowBackend`; then `redraw()` and `resize()` each branch ONCE on `ow.backend`
//! — the Softbuffer arm = today's `buffer_mut`/`resize` path, the Metal arm =
//! `MetalSkiaPainter` present / `drawableSize` update. When that lands, the bare
//! `ow.surface.buffer_mut()` / `ow.surface.resize` move into the Softbuffer arm
//! (so the unconditional-path tokens disappear) and a `WindowBackend::` /
//! `Metal` + `Softbuffer` arm token appears in each dispatch region — greening
//! both tests.
//!
//! ## AP#18 (revert-replay) note
//!
//! Reverting the E2 branch — restoring `redraw()` to the unconditional
//! `ow.surface.buffer_mut()` and `resize()` to the unconditional
//! `ow.surface.resize(w, h)`, deleting the `WindowBackend` match arms — must turn
//! this witness RED again. Each test keys on the real `fn redraw` / `fn resize`
//! source slices (comments stripped), the bare-softbuffer-token negative half AND
//! the variant-arm positive half, so a revert (or a half-revert that drops only
//! one arm) cannot be masked.
//!
//! ## D6 witness-kind / live-Mac gate
//!
//! This is a D6-kind-1 **source-presence** RED (the dispatch structure / variant
//! arms are genuinely absent). The *live* routing — `redraw()` actually presenting
//! a frame through the Metal drawable, `resize()` actually updating an on-screen
//! `drawableSize` — is D6-kind-3: `redraw`/`resize` are `pub(crate)` and require a
//! live OS window + GPU (even `run_app_pumped` needs a real event loop, and the
//! existing lifecycle seams fix painter size at the harness boundary and never
//! drive the real `surface.buffer_mut`→present chain), so it is an execution-time
//! live-Mac verification gate authored by the E2 execution maker, NOT a headless
//! behavioral RED. Honesty over coverage theater (D6 binding).
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness is intentionally un-`#[ignore]`'d and RED. It is the
//! dispatch-structure gate for the Phase 7 E2 per-window backend seam across BOTH
//! `redraw()` and `resize()`. Do NOT delete it and do NOT `#[ignore]` it to quiet
//! CI — it is supposed to be RED until E2 lands, then it stands as the regression
//! guard for that dispatch structure. Per house convention the file is
//! dependency-free (std-only) and ungated. Planning witnesses do NOT enable the
//! `metal` feature — they assert the ABSENCE of Metal wiring.
//!
//! ## Registry pointer
//!
//! Plan home: docs/build/phase7-MetalGPU/INDEX.md (Phase 7 — Metal GPU backend;
//! E2 = per-window backend abstraction in the platform layer; sibling witness
//! `p7_e2_per_window_backend_field_source_presence.rs` pins the public enum +
//! builder + field presence; THIS witness pins the redraw()/resize() dispatch
//! structure; E1 = `MetalSkiaPainter` core in openapp-paint).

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
/// writing the required dispatch in a COMMENT cannot green these tests.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not including)
/// the next occurrence of `end_marker`; to end-of-input if the end marker never
/// appears. Panics with a re-anchoring hint if the start marker is gone (the fn
/// this witness pins was renamed/moved — re-anchor, do NOT delete).
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this Phase 7 E2 redraw/resize dispatch witness pins was renamed \
             or moved. Re-anchor the witness to the new shape; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// True if `slice` contains a backend-variant arm token — proof that the body
/// actually branches over the `WindowBackend` variants rather than merely
/// mentioning a backend field. Accepts the canonical shapes a maker would write:
/// a `WindowBackend::` qualified path (the `match` arms), OR both a `Metal` and a
/// `Softbuffer` arm token present together (a `use`d-variant `match`). Does NOT
/// accept a bare lone `backend` field mention — that is the sibling witness's job;
/// THIS witness pins the dispatch ARMS.
fn has_backend_variant_arm(slice: &str) -> bool {
    slice.contains("WindowBackend::")
        || slice.contains("WindowBackend {")
        || (slice.contains("Metal") && slice.contains("Softbuffer"))
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (redraw dispatch) — `fn redraw` branches once on the per-window backend
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): `fn redraw` (app.rs:977) must branch ONCE on
// the per-window backend — a `match` over the `WindowBackend` variants — instead
// of unconditionally acquiring `ow.surface.buffer_mut()` (app.rs:1005) for every
// window. RED anchor = the bare `ow.surface.buffer_mut()` token (present today,
// gone-from-the-unconditional-path after wiring) + the required variant arm token.
#[test]
fn redraw_branches_once_on_the_window_backend() {
    let app_rs = src_file("app.rs");
    // Scope to exactly the `redraw` fn body: from its signature to the next item
    // (`fn into_app`). Comments are stripped AFTER slicing so the `into_app`
    // rustdoc that follows redraw (it mentions "softbuffer surfaces") cannot
    // leak a token into the negative half.
    let redraw_block = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn redraw(&mut self, our_id: WindowId) {",
        "fn into_app",
    ));

    // RED anchor / negative half: the UNCONDITIONAL softbuffer acquire must be
    // GONE from the dispatch region. It is present TODAY (proving the gap is
    // real); after E2 wiring it moves INTO the Softbuffer match arm — reached
    // through the backend, not unconditionally — so the bare token disappears.
    assert!(
        !redraw_block.contains("ow.surface.buffer_mut()"),
        "CONTRACT (Phase 7 / E2): `fn redraw` (crates/openapp-platform/src/app.rs:977) \
         must DISPATCH on the per-window backend — the unconditional \
         `ow.surface.buffer_mut()` (app.rs:1005) acquire must move INTO the \
         Softbuffer match arm (reached via the backend, per D4), NOT be the lone \
         present path for every window. While that bare softbuffer acquire is still \
         unconditional in `redraw`, there is no backend dispatch. EXPECTED RED until \
         E2 lands. (Comments stripped; only the real refactor satisfies it.)"
    );

    // Positive half: a backend-variant arm token must appear in the body, proving
    // it actually branches over the `WindowBackend` variants (a `Metal` arm AND a
    // `Softbuffer`/`WindowBackend::` arm), not merely mentions a backend field.
    assert!(
        has_backend_variant_arm(&redraw_block),
        "CONTRACT (Phase 7 / E2): `fn redraw` must branch ONCE on `ow.backend` — a \
         `match` over the `WindowBackend` variants, so both a `Metal` arm and a \
         `Softbuffer`/`WindowBackend::` arm token appear in the dispatch region \
         (Metal arm = `MetalSkiaPainter` present; Softbuffer arm = today's \
         `buffer_mut`→present path). Today the redraw body has no backend variant \
         arm — it is hard-wired to softbuffer. EXPECTED RED until E2 lands. Current \
         redraw body: {redraw_block:?}. (Comments stripped; only a real variant-arm \
         dispatch satisfies it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// E2 (resize dispatch) — `fn resize` branches once on the per-window backend
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(E2, source-structural): `fn resize` (app.rs:939) must branch the SAME
// way as redraw — the Softbuffer arm doing today's `ow.surface.resize(w, h)`
// (app.rs:949), the Metal arm updating the layer's `drawableSize` — instead of
// unconditionally calling `ow.surface.resize(...)` for every window. This is the
// E4-seam attach point the sibling E2 witness omits entirely.
#[test]
fn resize_branches_once_on_the_window_backend() {
    let app_rs = src_file("app.rs");
    // Scope to exactly the `resize` fn body: from its signature to the next item
    // (`fn redraw`).
    let resize_block = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn resize(&mut self, our_id: WindowId, new: winit::dpi::PhysicalSize<u32>) {",
        "fn redraw",
    ));

    // RED anchor / negative half: the UNCONDITIONAL softbuffer resize must be GONE
    // from the dispatch region. It is present TODAY (proving the gap); after E2 it
    // moves INTO the Softbuffer match arm.
    assert!(
        !resize_block.contains("ow.surface.resize"),
        "CONTRACT (Phase 7 / E2): `fn resize` (crates/openapp-platform/src/app.rs:939) \
         must DISPATCH on the per-window backend — the unconditional \
         `ow.surface.resize(w, h)` (app.rs:949) must move INTO the Softbuffer match \
         arm (the Metal arm updates the layer `drawableSize`), NOT be the lone \
         resize path for every window. While that bare softbuffer resize is still \
         unconditional, there is no backend dispatch in `resize`. EXPECTED RED until \
         E2 lands. (Comments stripped; only the real refactor satisfies it.)"
    );

    // Positive half: a backend-variant arm token must appear in the resize body,
    // proving it branches over the `WindowBackend` variants.
    assert!(
        has_backend_variant_arm(&resize_block),
        "CONTRACT (Phase 7 / E2): `fn resize` must branch ONCE on `ow.backend` — a \
         `match` over the `WindowBackend` variants, so both a `Metal` arm and a \
         `Softbuffer`/`WindowBackend::` arm token appear (Softbuffer arm = today's \
         `surface.resize`; Metal arm = update the layer `drawableSize`, the E4 seam \
         attach point). Today the resize body has no backend variant arm — it is \
         hard-wired to softbuffer. EXPECTED RED until E2 lands. Current resize body: \
         {resize_block:?}. (Comments stripped; only a real variant-arm dispatch \
         satisfies it.)"
    );
}

// NOTE on the RED-anchor integrity (why there is no separate "tokens present
// today" test): the negative half of each test above keys on the bare
// `ow.surface.buffer_mut()` / `ow.surface.resize` token. That token IS present
// today (proving the gap is real) — which is exactly why the negative half
// `assert!(!...)` is RED today. After E2 wiring, the softbuffer surface lives
// INSIDE the `WindowBackend::Softbuffer { surface }` variant, so the call becomes
// `surface.buffer_mut()` / `surface.resize(...)` on the destructured arm binding
// and the qualified `ow.surface.*` token disappears — greening the negative half.
// A standalone "token present today" assertion would therefore be GREEN now and
// go RED when E2 lands (the inverse polarity), making it a maintenance trap rather
// than an anchor guard; so the anchor's presence-today fact lives in the banner +
// is implicitly proven by the negative half being RED, not in a separate test.
