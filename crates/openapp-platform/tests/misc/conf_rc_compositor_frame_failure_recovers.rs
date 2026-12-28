//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29), a single       ║
//! ║  compositor frame failure demotes a window to softbuffer FOREVER.        ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap (`crates/openapp-platform/src/app.rs`, the redraw arm for
//! `WindowBackend::Compositor`): every `Err` from `GpuCompositor::frame_scene`
//! replaces the window's backend with a softbuffer surface and never looks at
//! the GPU again for the life of that window. The errors that reach it include
//! transient ones — a failed DIAGNOSTIC dump (`scene.dump_if_requested` returns
//! `Err` BEFORE `queue.present`, so the frame is also lost), a recording over
//! its op or byte limit, a span whose cache key exceeded its own cap — and the
//! one deliberate case, a lost Vulkan device on Windows, where re-creating the
//! device on a live HWND is unsafe. One policy, no distinction, no way back.
//!
//! What this pins (AP#15 source-presence; the live GPU path has no headless
//! harness):
//!   * a PURE recovery policy exists in `backend.rs`, beside the election it
//!     complements, with the one contract every arm of the redraw path reads:
//!       `pub enum FrameFailureKind { .. }`     — Transient / DeviceLost / Diagnostic
//!       `pub enum FrameFallback { .. }`        — keep, soft-until(Instant), soft-for-window
//!       `pub struct GpuRecovery { .. }`        — per-window state
//!       `pub fn note_frame_failure(&mut self, now: Instant, kind: FrameFailureKind) -> FrameFallback`
//!       `pub fn retry_due(&self, now: Instant) -> bool`
//!   * the redraw arm consults it (`note_frame_failure(`) and the window path
//!     re-attempts the compositor when a retry is due (`retry_due(`);
//!   * a diagnostic dump failure never costs the frame: in `gpu.rs` nothing
//!     between `dump_if_requested(` and `queue.present(` returns `Err`.
//!
//! Greens when the durable recovery lands (fix plan: "compositor fallback").
//! DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

fn crate_source(rel: &str) -> String {
    let path = format!("{}/{rel}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Collapse whitespace and blank every comment (through the house lexer,
/// `openapp_test_source::walk::lex`) so a doc-comment cannot false-green a signature assertion.
fn normalized(source: &str) -> String {
    let lexed = openapp_test_source::walk::lex(source)
        .unwrap_or_else(|e| panic!("lex the crate source: {e}"));
    lexed
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_pure_frame_recovery_policy_exists_beside_the_election() {
    let backend = normalized(&crate_source("src/backend.rs"));
    assert!(
        backend.contains("pub fn resolve_backend("),
        "precondition: the election lives in backend.rs"
    );
    for needle in [
        "pub enum FrameFailureKind {",
        "pub enum FrameFallback {",
        "pub struct GpuRecovery",
        "pub fn note_frame_failure(&mut self, now: Instant, kind: FrameFailureKind) -> FrameFallback",
        "pub fn retry_due(&self, now: Instant) -> bool",
    ] {
        assert!(backend.contains(needle), "backend.rs must declare `{needle}` (RED at HEAD: no recovery policy exists)");
    }
}

#[test]
fn the_redraw_arm_consults_the_policy_and_retries_the_compositor() {
    let app = normalized(&crate_source("src/app.rs"));
    assert!(
        app.contains("fn build_window_backend("),
        "precondition: the backend builder exists"
    );
    assert!(
        app.contains("note_frame_failure("),
        "the compositor frame-failure arm must route through GpuRecovery::note_frame_failure (RED at HEAD: unconditional softbuffer swap)"
    );
    assert!(
        app.contains("retry_due("),
        "a demoted window must re-attempt its compositor when a retry is due (RED at HEAD: no path back)"
    );
}

#[test]
fn a_failed_diagnostic_dump_never_costs_the_frame() {
    let gpu = normalized(&crate_source("../openapp-paint/src/compositor/gpu.rs"));
    let between = gpu
        .split("dump_if_requested(")
        .nth(1)
        .expect("precondition: the dump hook is called from the frame path")
        .split("queue.present(")
        .next()
        .expect("precondition: the frame presents after the dump hook");
    assert!(
        !between.contains("return Err("),
        "a diagnostic dump failure must be logged, not turned into a frame error that skips the present \
         (RED at HEAD: `if let Err(error) = scene.dump_if_requested(&s) {{ .. return Err(error); }}`)"
    );
}
