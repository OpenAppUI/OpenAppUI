//! Architecture-conformance guards for shard
//! `arch-s9-text-layout-fonts-render`.
//!
//! This shard's two original spec_red findings were LOCKSTEP GUARDS that
//! pinned OLD shapes the architecture has since superseded. They have been
//! reconciled against the shipped truth rather than "fixed" by reverting code:
//!
//!  * C8 (`caret_rect`) — INVERTED. The old guard pinned the pre-Phase-3.1
//!    `byte_offset: usize` surface; greening it would have undone the shipped
//!    Phase 3.1 D2 BytePos type-safety. It now pins the shipped
//!    `byte_offset: BytePos` surface (GREEN), in lockstep with the
//!    ARCHITECTURE.md §9.5 (L3753 — the `LaidOutParagraph::caret_rect`
//!    signature) + the SA65 test-matrix narrative (L1366) BytePos re-spec.
//!
//! The remaining guard is a SOURCE-PRESENCE check: it reads the owning source
//! file via `CARGO_MANIFEST_DIR` and asserts the shipped signature substring.

use std::fs;

/// Read a source file relative to this crate's manifest dir
/// (`crates/openapp-text`).
fn read_crate_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

// LOCKSTEP GUARD (s9-render:C8) — INVERTED to pin the SHIPPED BytePos surface.
//
// Finding arch-s9-text-layout-fonts-render:C8 was originally written to pin
// the OLD `usize` byte-offset shape:
//   `pub fn caret_rect(&self, byte_offset: usize) -> Rect`
// That guard could only go green by REVERTING the trait to `usize`, which
// would UNDO the shipped Phase 3.1 D2 BytePos type-safety. Per the C8 LOCKSTEP
// GUARD decision, this test is INVERTED to assert the CORRECT shipped surface
// at crates/openapp-text/src/paragraph.rs:335:
//   `pub fn caret_rect(&self, byte_offset: BytePos) -> Rect`
// and lands in lockstep with the ARCHITECTURE.md §9.5 (L3753) doc edit
// (+ the SA65 test-matrix narrative at L1366) that re-specs the public
// surface as `BytePos`.
//
// Phase 3.1 (shipped). GREEN today: the BytePos surface is the shipped truth.
#[test]
fn caret_rect_public_surface_takes_bytepos_byte_offset_per_arch_9_5() {
    let src = read_crate_src("src/paragraph.rs");
    assert!(
        src.contains("pub fn caret_rect(&self, byte_offset: BytePos) -> Rect"),
        "ARCHITECTURE.md §9.5 (L3753, BytePos re-spec; + SA65 narrative L1366) \
         and Phase 3.1 D2 require the shipped public surface \
         `pub fn caret_rect(&self, byte_offset: BytePos) -> Rect`, but \
         crates/openapp-text/src/paragraph.rs does not contain that \
         signature. The BytePos type-safe offset must not be reverted to \
         `usize`."
    );
}

// RETIRED (s9-render:C93) — guard deleted; it pinned a RELOCATED re-export.
//
// Finding arch-s9-text-layout-fonts-render:C93 originally pinned
//   `pub use openapp_platform::ime::ImeState;`
// in openapp-text/src/lib.rs. This re-export was intentionally RELOCATED by
// Phase 2.6: the ImeState consumer re-export now lives in openapp-widget
// (openapp-widget/src/lib.rs:92), the single canonical definition is in
// openapp-platform (openapp-platform/src/ime.rs `pub enum ImeState`, now at
// :98 after the C53 cap insertion pushed it below MAX_IME_COMPOSITION_BYTES +
// char_boundary_truncate_len), and openapp-text
// deliberately has NO openapp-platform dependency. The guard can therefore
// never green against openapp-text correctly, so it is RETIRED (delete) in
// lockstep with the CRATES.md L940/L976 doc strip. If a re-export guard is
// still wanted, it must be RETARGETED to openapp-widget — not openapp-text.
//
// Phase 2 (relocated to openapp-widget).
