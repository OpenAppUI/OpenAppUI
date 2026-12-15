//! Phase 7.4 · C2 WITNESS W2 — native `file://` round-trip + failure mapping.
//!
//! `fetch_blocking` (the synchronous transport body — no spawner, no sockets)
//! routes the `file` scheme to `std::fs::read`: a readable file → `Response {
//! 200, [], bytes }`; a missing file or a directory → `NetError::Io`. Hermetic
//! via `tempfile`.

use std::io::Write;

use openapp_net::{fetch_blocking, NetError, Request};

/// Build a `file://` URL for an absolute path (POSIX: `file://` + the path).
fn file_url(path: &std::path::Path) -> String {
    url::Url::from_file_path(path)
        .expect("absolute path -> file url")
        .to_string()
}

#[test]
fn readable_file_yields_200_and_the_bytes() {
    let mut f = tempfile::NamedTempFile::new().expect("temp file");
    let payload = b"the quick brown fox\x00\x01\x02";
    f.write_all(payload).expect("write temp bytes");
    let url = file_url(f.path());

    let resp = fetch_blocking(&Request::get(url)).expect("file:// read must succeed");
    assert_eq!(resp.status(), 200);
    assert!(resp.is_success());
    assert_eq!(resp.body(), payload);
}

#[test]
fn missing_file_maps_to_io() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("does-not-exist.bin");
    let url = file_url(&missing);

    let err = fetch_blocking(&Request::get(url)).expect_err("missing file must error");
    assert!(
        matches!(err, NetError::Io { .. }),
        "missing file must map to NetError::Io, got {err:?}"
    );
}

#[test]
fn directory_maps_to_io() {
    let dir = tempfile::tempdir().expect("temp dir");
    let url = file_url(dir.path());

    let err = fetch_blocking(&Request::get(url)).expect_err("directory read must error");
    assert!(
        matches!(err, NetError::Io { .. }),
        "reading a directory must map to NetError::Io, got {err:?}"
    );
}
