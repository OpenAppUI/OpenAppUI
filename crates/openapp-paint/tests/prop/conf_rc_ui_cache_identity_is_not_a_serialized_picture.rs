//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29), the compositor ║
//! ║  keys its UI cache by SERIALIZING the whole UI picture every frame.      ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap (`crates/openapp-paint/src/compositor/gpu.rs`, `Session::cached_ui`):
//! the cache identity of a recorded UI span is `picture.serialize()` — the
//! full SkPicture byte stream — computed on every re-recorded frame (any
//! `ui_dirty`, a caret blink is enough), compared linearly against up to 256
//! retained byte keys, and refused with an `Err` above 32 MiB. That `Err`
//! reaches the platform as a frame failure. The identity of a recording is a
//! property of the recording (a content hash folded while the ops are
//! recorded, or a revision), never a serialization of its output.
//!
//! What this pins (AP#15 source-presence; a live device is needed to drive the
//! cache): `cached_uis` (one batch per scene since the Graphite phase 7) and
//! the Graphite engine that rasterizes its misses never serialize the picture,
//! the cache entry no longer retains a byte-vector key, and the 32 MiB
//! serialization refusal is gone.
//!
//! Greens when the UI cache keys on a recording identity (fix plan:
//! "compositor UI cache"). DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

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

fn compositor_source(file: &str) -> String {
    let path = format!("{}/src/compositor/{file}", env!("CARGO_MANIFEST_DIR"));
    normalized(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}")))
}

fn gpu_source() -> String {
    compositor_source("gpu.rs")
}

#[test]
fn cached_ui_does_not_serialize_the_picture_for_its_identity() {
    let gpu = gpu_source();
    let body = gpu
        .split("fn cached_uis(")
        .nth(1)
        .expect("precondition: Session::cached_uis exists")
        .split(" fn ")
        .next()
        .expect("a following fn bounds the body");
    assert!(
        !body.contains(".serialize()"),
        "cached_uis must not serialize the recorded picture to identify it (RED at HEAD)"
    );
    assert!(
        !compositor_source("graphite.rs").contains(".serialize()"),
        "the Graphite engine hands pictures to its raster threads by reference, never serialized"
    );
    assert!(
        !gpu.contains("recorded span serialization exceeds 32 MiB"),
        "no serialization-size refusal may turn a large UI span into a frame error (RED at HEAD)"
    );
}

#[test]
fn the_ui_cache_entry_keeps_no_byte_vector_key() {
    let gpu = gpu_source();
    let entry = gpu
        .split("struct UiEntry {")
        .nth(1)
        .expect("precondition: UiEntry exists")
        .split('}')
        .next()
        .expect("struct body");
    assert!(
        !entry.contains("Vec<u8>"),
        "UiEntry must key on a recording identity, not a retained byte stream (RED at HEAD: `key: Vec<u8>`)"
    );
}
