//! INTENTIONAL RED — file:// safety (non-regular-file guard + honor the byte cap).
//!
//! EXPECTED TO FAIL until phase7.4-security SEC-2 lands the rewritten
//! `file_scheme::read`.
//!
//! Gap: crates/openapp-net/src/file_scheme.rs:29 — `read` does
//! `url.to_file_path()` -> `std::fs::read(&path)` with NO file-type guard and NO
//! size cap (the doc comment even self-grants the deferral: "The
//! `max_response_bytes` cap is not enforced for `file://` in v0.1"). The cap
//! value is never threaded to `read` from the caller
//! (crates/openapp-net/src/lib.rs:129, `"file" => file_scheme::read(&parsed)`),
//! so a `file://` transfer through the shipped `fetch`/`fetch_blocking` path can
//! (1) block a worker FOREVER on a fifo/device (`File::open` on a writer-less
//! fifo blocks in the kernel `open()`), and (2) read an arbitrarily large
//! regular file whole, ignoring `Request::max_response_bytes`.
//!
//! Why RED today (behavioral, NOT a compile gap — every symbol used already
//! exists on this tree):
//!   * ARM 1 (`fifo_returns_promptly_instead_of_blocking_forever`, #[cfg(unix)]):
//!     `std::fs::read` -> `File::open` on a writer-less fifo blocks forever, so
//!     the detached worker never sends, `recv_timeout(3s)` fires Timeout, and the
//!     PROMPTNESS assertion fails. A hang is therefore observable as an assertion
//!     failure, not as a test that hangs — the timeout makes it band-aid-immune:
//!     you cannot "green" it by hanging. The blocked worker is reaped at process
//!     exit (under nextest each test is its own process; under `cargo test` it
//!     lingers harmlessly and dies when the harness process exits).
//!   * ARM 2 (`oversize_file_honors_the_byte_cap`): `std::fs::read` ignores the
//!     cap and returns `Ok(200, 4096 bytes)`, so the `matches!(TooLarge{1024})`
//!     assertion fails. The exact `limit == 1024` + the real `NetError::TooLarge`
//!     variant cannot be faked without actually honoring the cap.
//!   * ARM 3 (`small_file_within_cap_still_reads_ok`, CONTROL): a small regular
//!     file within cap must STILL read `Ok(200, payload)` — green today AND after
//!     the fix. This forces SEC-2 to be a DISCRIMINATING guard (metadata `is_file`
//!     + cap check), never a blanket reject that would trivially green arms 1 & 2.
//!
//! Greens on (SEC-2 wiring): rewrite `file_scheme::read` to
//! `std::fs::metadata(&path)` first and reject `!file_type().is_file()` with
//! `NetError::Io` BEFORE any blocking `File::open` (arm 1), then a capped read
//! (`meta.len() > cap` and/or `File::open(...).take(cap+1)`) returning
//! `NetError::TooLarge { limit: cap }` (arm 2), with `cap =
//! request.max_response_bytes_value()` threaded from lib.rs:129.
//!
//! AP#18 revert-replay: after SEC-2 lands, reverting the metadata `is_file`
//! guard re-REDs arm 1 (worker blocks -> recv times out), and reverting the cap
//! check re-REDs arm 2 (`std::fs::read` returns `Ok` over-cap). Arm 3 stays green
//! across the revert — it is the discrimination control.
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or invert the
//! assertions. Its RED status IS the executable acceptance gate for SEC-2 — flip
//! it GREEN only by landing the production wiring above, never by editing the
//! test. See docs/build/WORKFLOW_PLANNING_GUIDE.md, "RED tests are the point".
//!
//! Registry: docs/build/phase7.4-security/INDEX.md
//! ($WORKTREE/docs/build/phase7.4-security/INDEX.md)
//!
//! Hermetic: temp files + the `/usr/bin/mkfifo` binary only — no crate dep, no
//! sockets, no external net. Not gated on the `ureq` feature: the `file` scheme
//! is served natively by `fetch_blocking` with no `HttpClient`.

use std::io::Write;
#[cfg(unix)]
use std::time::Duration;

use openapp_net::{fetch_blocking, NetError, Request};

/// Build a `file://` URL for an absolute path (matches `file_scheme_roundtrip`).
fn file_url(path: &std::path::Path) -> String {
    url::Url::from_file_path(path)
        .expect("absolute path -> file url")
        .to_string()
}

/// Create a named pipe at `path` via the stock `/usr/bin/mkfifo` binary (POSIX;
/// present on every unix). No `libc` FFI, no crate dependency.
#[cfg(unix)]
fn make_fifo(path: &std::path::Path) {
    let status = std::process::Command::new("/usr/bin/mkfifo")
        .arg(path)
        .status()
        .or_else(|_| std::process::Command::new("mkfifo").arg(path).status())
        .expect("spawn mkfifo");
    assert!(
        status.success(),
        "mkfifo must create the fifo (status {status:?})"
    );
}

/// ARM 1 (RED) — a `file://` on a writer-less fifo must return PROMPTLY, not
/// block the worker forever. Band-aid-immune: a hang manifests as a
/// `recv_timeout` Timeout -> the promptness `.expect` fails; you cannot green
/// this by hanging.
#[cfg(unix)]
#[test]
fn fifo_returns_promptly_instead_of_blocking_forever() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fifo = dir.path().join("hostile.fifo");
    make_fifo(&fifo);
    let url = file_url(&fifo);

    // Run the read on a DETACHED worker that reports over a channel. Today
    // `std::fs::read` -> `File::open` blocks in the kernel `open()` waiting for a
    // writer that never comes, so nothing is ever sent.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(fetch_blocking(&Request::get(url)));
    });

    let inner = rx
        .recv_timeout(Duration::from_secs(3))
        .expect("file:// on a fifo must return promptly, not block (SEC-2 gap file_scheme.rs:29)");

    assert!(
        matches!(inner, Err(NetError::Io { .. })),
        "a fifo (non-regular file) must map to NetError::Io, got {inner:?}"
    );
}

/// ARM 2 (RED) — a regular file larger than `max_response_bytes` must be
/// rejected with the real `TooLarge` variant echoing the exact cap. Cannot be
/// faked without honoring the cap.
#[test]
fn oversize_file_honors_the_byte_cap() {
    let mut f = tempfile::NamedTempFile::new().expect("temp file");
    f.write_all(&[0xABu8; 4096]).expect("write 4096 bytes");
    f.flush().expect("flush");
    let url = file_url(f.path());

    let result = fetch_blocking(&Request::get(url).max_response_bytes(1024));

    assert!(
        matches!(result, Err(NetError::TooLarge { limit }) if limit == 1024),
        "a 4096-byte file under a 1024-byte cap must be rejected with \
         TooLarge {{ limit: 1024 }} (SEC-2 cap unenforced, file_scheme.rs:29), got {result:?}"
    );
}

/// ARM 3 (CONTROL, green now + after) — a small regular file within cap still
/// reads `Ok(200, payload)`. Forces SEC-2 to be a discriminating guard, not a
/// blanket reject.
#[test]
fn small_file_within_cap_still_reads_ok() {
    let mut f = tempfile::NamedTempFile::new().expect("temp file");
    let payload = b"a small teapot, well within cap";
    f.write_all(payload).expect("write payload");
    f.flush().expect("flush");
    let url = file_url(f.path());

    let resp =
        fetch_blocking(&Request::get(url)).expect("a small regular file within cap must read Ok");
    assert_eq!(resp.status(), 200, "status must be 200");
    assert_eq!(resp.body(), payload, "body must round-trip the exact bytes");
}
