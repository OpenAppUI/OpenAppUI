//! POSITIVE source-presence witness for Phase 7 **RC2 / Card B PART 3** (the
//! `WindowEvent::Resized` arm drives a SYNCHRONOUS mid-drag repaint; crate
//! `openapp-platform`).
//!
//! ## What this pins (the band-aid-immune observable)
//!
//! The CORRECTED root cause (RC2 PART 3): during a live-resize drag the window
//! NEVER repaints — only geometry updates. winit's `frameDidChange:` emits
//! `WindowEvent::Resized` SYNCHRONOUSLY per drag step (so this arm runs +
//! `self.resize(...)` recomputes the Metal `drawableSize` every step), but
//! NOTHING on the resize path drives a PAINT:
//!   (a) `request_redraw` is insufficient mid-drag — a pure resize never
//!       populates `pending_redraw` (OpenApp fans `request_redraw` only when a
//!       window has a dirty widget; a resize marks NO dirty widget), and winit
//!       coalesces `request_redraw` to drag-END anyway;
//!   (b) the NSView is LAYER-HOSTING (`setWantsLayer`+`setLayer`) so AppKit
//!       drives NO `drawRect:`/`updateLayer` during the drag.
//! So `begin_frame`/`end_frame` never run mid-drag ⇒ RC2 PART 2's
//! `presentsWithTransaction` toggle + the `end_frame` sync transactional-present
//! arm NEVER execute ⇒ the stale top-left-anchored drawable covers the old
//! bounds and the newly-exposed margin shows the uncovered NSWindow default
//! background (white) until the drag SETTLES and the first drained
//! `RedrawRequested` runs the single "readjust" repaint.
//!
//! The FIX is the ONLY mid-drag paint mechanism: a SYNCHRONOUS `self.redraw(...)`
//! as the FINAL statement of the `WindowEvent::Resized` arm, AFTER the
//! `self.resize(...)` (new `drawableSize`) and AFTER the `UiEvent::Resize`
//! dispatch. `redraw()` re-reads `inLiveResize` per frame ⇒ during the drag it
//! reads `true` ⇒ `set_presents_with_transaction(true)` ⇒ `end_frame` takes the
//! sync transactional-present arm ⇒ the new-size frame lands INSIDE AppKit's
//! resize `CATransaction` with NO white gap. The PART-1 (RC2 Part 1) non-stretch
//! attach holds true scale; this PART-3 redraw is what ENGAGES Part 2.
//!
//! This is the POSITIVE form of the disproven negative witness it replaces
//! (`p7_rc2_resized_arm_no_forced_redraw.rs` / `resized_arm_does_not_force_a_redraw`),
//! whose `!arm.contains("self.redraw(")` assertion encoded the FALSE
//! drawRect-rides-the-resize-loop premise (a layer-hosting view gets no
//! `drawRect:` mid-drag, so nothing rode it). It is paired with
//! `p7_rc2_redraw_toggle_and_ordering.rs` (which pins the POSITIVE
//! `set_presents_with_transaction(in_live_resize)` toggle wiring inside `fn
//! redraw`) and `p7_rc2_end_frame_branches.rs` (the now-REACHABLE sync-present
//! arm).
//!
//! ### Why RED before the fix (the "must-fail-now-for-the-right-reason" half)
//!
//! At HEAD before RC2 PART 3, the `WindowEvent::Resized` arm calls
//! `self.resize(our_id, physical)` and dispatches a `UiEvent::Resize` — but it
//! does NOT contain `self.redraw(` and does NOT carry the PART-3 marker. So
//! assertions (c)/(d)/(e) below are RED now. RC2 PART 3 adds `self.redraw(our_id)`
//! as the final arm statement + the `RC2-PART3-forced-synchronous-redraw` marker
//! ⇒ GREEN. AP#18: removing `self.redraw(` from the arm re-REDs it.
//!
//! ## D6 witness-kind / live-Mac gate
//!
//! D6-kind-1 source-presence (positive WIRING). "No white during resize" + the
//! drag-smoothness verdict are the user's NAMED live-Mac gates — NEVER faked
//! headless pixel REDs. This witness pins source-presence WIRING only.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`. Registry: docs/build/phase7-MetalGPU.

use std::fs;
use std::path::{Path, PathBuf};

fn src_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel)
}

fn src_file(rel: &str) -> String {
    let path = src_path(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Slice `src` from the first occurrence of `start_marker` up to (not including)
/// the next occurrence of `end_marker`. RAW (not comment-stripped) — the
/// deliberate-decision marker this witness keys on lives in a `//`-comment.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             `WindowEvent::Resized` arm this Phase 7 RC2 PART 3 forced-redraw \
             witness pins was renamed or moved. Re-anchor; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// RC2 / PART 3 (POSITIVE) — the `WindowEvent::Resized` arm forces a redraw
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn resized_arm_forces_a_synchronous_redraw() {
    let app_rs = src_file("app.rs");
    // Scope to exactly the `WindowEvent::Resized(physical)` arm body: from the
    // arm head to the next arm (`other =>`). RAW text (the decision marker is a
    // comment).
    let arm = slice_between(
        &app_rs,
        "app.rs",
        "winit::event::WindowEvent::Resized(physical) => {",
        "other => {",
    );

    // Anchor (a): we sliced the right arm — it still does its resize work
    // (recompute `drawableSize` for the new size).
    assert!(
        arm.contains("self.resize("),
        "RC2 / PART 3: the `WindowEvent::Resized` arm no longer calls \
         `self.resize(` — re-anchor the witness to the new resize-arm shape. \
         Current arm: {arm:?}"
    );

    // Anchor (b): the arm still dispatches the `UiEvent::Resize` so user code
    // sees the new logical size.
    assert!(
        arm.contains("self.app.on_event(") && arm.contains("UiEvent::Resize"),
        "RC2 / PART 3: the `WindowEvent::Resized` arm no longer dispatches \
         `self.app.on_event(... UiEvent::Resize ...)` — re-anchor the witness. \
         Current arm: {arm:?}"
    );

    // CONTRACT (c): the arm MUST force a synchronous repaint. This is the ONLY
    // mechanism that repaints mid-drag — `request_redraw` is coalesced to
    // drag-end + never-populated for a pure resize, and the layer-hosting NSView
    // gets no AppKit `drawRect:`. RED at HEAD (no `self.redraw(` yet) ⇒ GREEN
    // when RC2 PART 3 lands.
    assert!(
        arm.contains("self.redraw("),
        "CONTRACT (Phase 7 / RC2 PART 3): the `WindowEvent::Resized` arm MUST \
         force a synchronous repaint via `self.redraw(...)` — it is the ONLY \
         mid-drag paint mechanism (`request_redraw` is coalesced to drag-end and \
         never-populated for a pure resize; the layer-hosting NSView gets no \
         AppKit drawRect mid-drag). The synchronous redraw re-reads `inLiveResize` \
         ⇒ engages RC2 PART 2's `presentsWithTransaction` toggle ⇒ the new-size \
         frame lands inside AppKit's resize CATransaction with no white gap. \
         ABSENT today. EXPECTED RED until RC2 PART 3 lands. Current arm: {arm:?}"
    );

    // CONTRACT (d): ORDERING — the forced `self.redraw(` is the FINAL statement,
    // i.e. AFTER the `self.app.on_event(...)` dispatch (which is itself after
    // `self.resize(...)`). The new-size geometry + the user-visible logical-size
    // dispatch must both precede the repaint so the painted frame reflects the
    // new size. Use `rfind` for the CODE call (the arm reads RAW, not
    // comment-stripped, so the marker block legitimately MENTIONS
    // `self.redraw(our_id)` in prose — the LAST occurrence is the real final
    // statement) and `rfind` for the dispatch (the comment never mentions
    // `self.app.on_event(`, so this is robust either way).
    let redraw_at = arm
        .rfind("self.redraw(")
        .expect("(c) already asserted `self.redraw(` is present");
    let on_event_at = arm
        .rfind("self.app.on_event(")
        .expect("(b) already asserted `self.app.on_event(` is present");
    assert!(
        redraw_at > on_event_at,
        "CONTRACT (Phase 7 / RC2 PART 3): the forced `self.redraw(...)` must be \
         the FINAL statement of the `WindowEvent::Resized` arm — AFTER both \
         `self.resize(...)` (new drawableSize) and `self.app.on_event(... \
         UiEvent::Resize ...)`. Found `self.redraw(` (last) at {redraw_at} but \
         `self.app.on_event(` (last) at {on_event_at}. Current arm: {arm:?}"
    );

    // CONTRACT (e): the PART-3 deliberate-decision marker comment documenting WHY
    // a synchronous redraw is now required. Keyed on the stable token so a future
    // edit cannot quietly drop the rationale.
    assert!(
        arm.contains("RC2-PART3-forced-synchronous-redraw"),
        "CONTRACT (Phase 7 / RC2 PART 3): the `WindowEvent::Resized` arm must \
         carry the deliberate-decision marker comment \
         `RC2-PART3-forced-synchronous-redraw` documenting WHY a synchronous \
         `self.redraw(...)` is the only mid-drag paint (winit coalesces \
         `request_redraw` to drag-end + a pure resize never populates \
         `pending_redraw`; the layer-hosting view has no AppKit drawRect; so the \
         synchronous redraw lands in the resize CATransaction via Part 2's \
         sync-present arm). ABSENT today. EXPECTED RED until RC2 PART 3 lands. \
         Current arm: {arm:?}"
    );
}
