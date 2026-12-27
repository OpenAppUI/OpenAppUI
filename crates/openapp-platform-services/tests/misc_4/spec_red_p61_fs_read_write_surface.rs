//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.1 App Primitives,
//! work-area C3 (FileSystemService read/write).
//!
//! **EXPECTED TO FAIL until phase6.1 p61-06 adds
//! `FileSystemService::read_file` / `write_file` (atomic temp+rename) to
//! `crates/openapp-platform-services/src/filesystem.rs`.**
//!
//! # Gap (file:line — re-derived on the current tree @ 142b10c5)
//!
//! `DECISIONS.md` §D-C3 (and `WEATHER_APP_FRAMEWORK_NEEDS.md` §C3) require
//! `FileSystemService::read_file(path) -> Result<Vec<u8>, PlatformError>` and
//! `write_file(path, bytes) -> Result<(), PlatformError>` with **atomic write**
//! (write temp + rename). The shipped `pub trait FileSystemService` at
//! `crates/openapp-platform-services/src/filesystem.rs:627-659` has EXACTLY five
//! methods — `watch`, `read_dir`, `move_to_trash`, `reveal_in_file_manager`,
//! `backend_kind` — and NO `read_file` / `write_file` (`grep fn read_file|fn
//! write_file` over `src/` returns nothing). The cross-platform `std::fs` body
//! pattern these mirror is `read_dir_std` at `filesystem.rs:559`.
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard (same house shape as
//! `tests/spec_red_p5ps_url_service_surface.rs`): `std::fs` only, no new API named,
//! no dev-dep. Each assertion strips comments first (AP#15 idiom) so a
//! doc-comment mention can't false-green it; a missing file maps to `""` so each
//! failure lands at its genuine source-presence claim.
//!
//! The BEHAVIORAL observables the EXECUTION maker authors when the API exists
//! (card p61-06): (1) `write_file(p, b)` then `read_file(p)` round-trips the
//! exact bytes; (2) ATOMICITY — `write_file` writes a sibling temp file then
//! `std::fs::rename`s it over the destination, so a reader that opens the
//! destination mid-write sees either the OLD complete file or the NEW complete
//! file, never a truncated/partial one (assert via the temp+rename code path: a
//! temp path distinct from the destination exists transiently and the destination
//! is replaced by `rename`, never by an in-place truncating write). AP#18: revert
//! the temp+rename to a direct `File::create` write → the atomicity observable
//! re-REDs.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p61-06** greens this by adding the two trait methods + shared
//! cross-platform `read_file_std` / `write_file_std` bodies (pure `std::fs`,
//! mirroring `read_dir_std`), implemented by delegation in all three backends
//! (`MacosFileSystemService` / `NoopFileSystemService` / `MockFileSystemService`)
//! — these are REAL on every target (like `read_dir`), errors mapping onto the
//! existing `#[non_exhaustive]` `PlatformError::FileSystem { operation, message }`
//! variant (`crates/openapp-platform/src/error.rs:129`) with `read_file` /
//! `write_file` operation tags. Reverting the methods re-REDs every assertion.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p61-06 lands the real wiring.
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (RED-test registry; work-area
//! C3-appdir, card p61-06). Binding decisions:
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` §D-C3. Sibling shape:
//! `tests/spec_red_p5ps_url_service_surface.rs`; body precedent: `read_dir_std`
//! (`src/filesystem.rs:559`).

#![forbid(unsafe_code)]

use std::fs;

fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments (AP#15 idiom — a doc-comment mention must not
/// false-green a source-presence guard).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Comment-stripped `src/filesystem.rs`.
fn filesystem_src_code() -> String {
    strip_comments(&read_crate_src("src/filesystem.rs"))
}

// SPEC-RED (a): `fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError>`
// on the `FileSystemService` trait.
#[test]
fn fs_service_read_file_is_declared_per_decisions_d_c3() {
    let src = filesystem_src_code();
    assert!(
        src.contains("fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError>"),
        "phase6.1 C3 (DECISIONS §D-C3) requires \
         `fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError>` on \
         `pub trait FileSystemService` in `src/filesystem.rs` (the 5-method shipped trait \
         at :627 has no read_file). Absent today (checked comment-stripped). \
         Land card p61-06."
    );
}

// SPEC-RED (b): `fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError>`.
#[test]
fn fs_service_write_file_is_declared_per_decisions_d_c3() {
    let src = filesystem_src_code();
    assert!(
        src.contains(
            "fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError>"
        ),
        "phase6.1 C3 (DECISIONS §D-C3) requires \
         `fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError>` on \
         `pub trait FileSystemService` in `src/filesystem.rs`. Absent today \
         (checked comment-stripped). Land card p61-06."
    );
}

// SPEC-RED (c): the ATOMIC write code path (temp + rename), not an in-place write.
// DECISIONS §D-C3: "atomic write (write temp + rename)". The shared body must use
// `std::fs::rename` to replace the destination, so a partial write never appears
// at the destination path.
#[test]
fn write_file_body_is_atomic_temp_plus_rename_per_decisions_d_c3() {
    let src = filesystem_src_code();
    // Assert the CALL form `fs::rename(` (NOT the bare word "rename", which also
    // appears in the `FsEvent::Renamed` variant + `rename_*` test-fn names). Only
    // the atomic write body's `std::fs::rename(temp, dest)` introduces a real
    // `fs::rename(` call — a direct `File::create` in-place write would not, so
    // this stays band-aid-immune (AP#18: swapping temp+rename for a direct write
    // removes the `fs::rename(` call and re-REDs this).
    let owner = strip_comments(&read_crate_src("src/atomic_file.rs"));
    let renames = src.contains("crate::atomic_file::replace(path, bytes,")
        && owner.contains("std::fs::rename(from, to)")
        && owner.contains("rename_with_sharing_retry(&self.path, destination)")
        && owner.contains("create_new(true)");
    assert!(
        renames,
        "phase6.1 C3 (DECISIONS §D-C3) requires the `write_file` body to be ATOMIC — write a \
         sibling temp file then `std::fs::rename` it over the destination (never an in-place \
         truncating write), mirroring the shared `read_dir_std` cross-platform body at \
         `src/filesystem.rs:559`. No `fs::rename(` call is present today (checked \
         comment-stripped; the bare word `rename` only appears in `FsEvent::Renamed` + \
         `rename_*` test names). Land card p61-06."
    );
}
