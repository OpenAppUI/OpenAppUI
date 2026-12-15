//! Native `file://` handler.
//!
//! `fetch` serves the `file` scheme itself — a capped `std::fs::File` read on
//! the worker thread, with no [`HttpClient`](crate::HttpClient) involved.
//! Uniformity is the point: local and remote resources share one `fetch` entry
//! point, which is what lets the image loader treat a bundled asset and a
//! remote URL the same way, and what gives the test surface a hermetic path
//! with no sockets.

use std::io::Read;
use std::ops::ControlFlow;

use crate::error::NetError;
use crate::response::{Response, StreamOutcome};

/// `file://` URL → filesystem path, as [`NetError::Io`] on failure.
///
/// `url` compiles out `Url::to_file_path` on wasm32 (no OS paths there), so
/// the wasm arm errs at the resolution step instead of not compiling — the
/// same contract a malformed file URL already has on native.
fn url_to_path(url: &url::Url) -> Result<std::path::PathBuf, NetError> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        url.to_file_path().map_err(|()| NetError::Io {
            message: format!("invalid file url: {url}"),
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        Err(NetError::Io {
            message: format!("file:// is unsupported on wasm32: {url}"),
        })
    }
}

/// Read a `file://` URL from disk, mapping the outcome to the fetch contract
/// and honoring the `max_response_bytes` cap.
///
/// A successful read is `Ok(Response { status: 200, headers: [], body })`. Any
/// read failure — missing file, a directory, a non-regular file (fifo / device
/// / socket), a permission error — maps to [`NetError::Io`], as does a
/// `file://` URL that does not resolve to a path (a malformed or non-absolute
/// file URL): all are file-resolution failures, not scheme errors, since the
/// scheme is already known to be `file`.
///
/// TOCTOU-safe by construction: the file is OPENED FIRST, then the OPEN fd is
/// `fstat`ed (`File::metadata`) and any non-regular target (fifo / device /
/// socket / directory) is rejected with [`NetError::Io`] BEFORE a byte is read —
/// so the type check and the read apply to the SAME inode, and a local attacker
/// cannot swap a regular file for a fifo/device between a pre-open path stat and
/// the open. On unix the open carries `O_NONBLOCK` so a writer-less fifo returns
/// PROMPTLY from `open()` (an `O_RDONLY` fifo open otherwise blocks for a writer)
/// instead of hanging the worker; it is then rejected by its fstatted type. The
/// read is capped at `max_bytes` (up-front by `meta.len()` and authoritatively
/// during the read via `take` on that same fd), returning [`NetError::TooLarge`]
/// on exceed — the SAME `max_response_bytes` cap the http path honors, so a
/// giant local file cannot become a main-thread decode bomb.
///
/// Runs on the worker (called from `fetch_blocking`), so the blocking read
/// never touches the main thread. `max_bytes` is threaded from the caller
/// (`request.max_response_bytes_value()`).
pub(crate) fn read(url: &url::Url, max_bytes: u64) -> Result<Response, NetError> {
    let path = url_to_path(url)?;

    // Open FIRST — then fstat the OPEN fd (below). No second path resolution, so
    // the type check and the read apply to the SAME inode (TOCTOU-safe). On unix
    // the open is O_NONBLOCK so a writer-less fifo returns immediately from
    // open() rather than blocking the worker in the kernel; we reject it by its
    // fstatted type before reading. A missing file → Io here.
    let mut f = open_readonly(&path).map_err(|e| NetError::Io {
        message: e.to_string(),
    })?;

    // fstat the OPEN fd — the AUTHORITATIVE type gate. Reject any non-regular
    // target (fifo / device / socket / directory) with NetError::Io BEFORE the
    // read, so a special file can neither hang nor be streamed as a body.
    let meta = f.metadata().map_err(|e| NetError::Io {
        message: e.to_string(),
    })?;
    if !meta.file_type().is_file() {
        return Err(NetError::Io {
            message: format!("not a regular file: {}", path.display()),
        });
    }
    // Fast-path reject if the declared length already exceeds the cap.
    if meta.len() > max_bytes {
        return Err(NetError::TooLarge { limit: max_bytes });
    }

    // Authoritative cap during the read from the SAME fd: take(cap + 1) so a file
    // that GROWS between the fstat and the read (or a special file that lies
    // about len()) still caps. saturating_add avoids overflow at u64::MAX.
    let mut body = Vec::new();
    f.by_ref()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut body)
        .map_err(|e| NetError::Io {
            message: e.to_string(),
        })?;
    if body.len() as u64 > max_bytes {
        return Err(NetError::TooLarge { limit: max_bytes });
    }
    Ok(Response::new(200, Vec::new(), body))
}

/// Streaming sibling of [`read`]: hand the file's bytes to `sink` in 64 KiB
/// chunks as they are read, returning a [`StreamOutcome`] (status 200) rather
/// than a buffered [`Response`]. So [`fetch_streaming`](crate::fetch_streaming)
/// serves `file://` uniformly with `http`/`https`, letting a
/// large local file be streamed with progress instead of buffered whole into
/// RAM.
///
/// Identical safety to [`read`]: the file is OPENED FIRST, its OPEN fd is
/// `fstat`ed and any non-regular target (fifo / device / socket / directory) is
/// rejected BEFORE a byte is read (TOCTOU-safe, same inode). The `max_bytes` cap
/// is enforced BOTH by a bounded `take(max_bytes + 1)` reader on that fd AND a
/// per-chunk check BEFORE delivery (strict `>`), so the sink never sees an
/// over-cap byte. Unlike the buffered [`read`], a present `cancel` is polled
/// between chunks — a streamed local read can be long-lived, so a dropped
/// `fetch_streaming` bails promptly; a [`ControlFlow::Break`] from `sink` also
/// stops early.
pub(crate) fn read_streaming(
    url: &url::Url,
    max_bytes: u64,
    cancel: Option<&openapp_async::CancelFlag>,
    sink: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<StreamOutcome, NetError> {
    let path = url_to_path(url)?;

    // Open FIRST, then fstat the OPEN fd — same TOCTOU-safe gate as `read`.
    let mut f = open_readonly(&path).map_err(|e| NetError::Io {
        message: e.to_string(),
    })?;
    let meta = f.metadata().map_err(|e| NetError::Io {
        message: e.to_string(),
    })?;
    if !meta.file_type().is_file() {
        return Err(NetError::Io {
            message: format!("not a regular file: {}", path.display()),
        });
    }
    if meta.len() > max_bytes {
        return Err(NetError::TooLarge { limit: max_bytes });
    }

    // Bounded read from the SAME fd: take(cap + 1) so a file that GROWS after the
    // fstat still caps. The per-chunk check rejects an over-cap total BEFORE
    // delivery, mirroring the http path's `drain_body`.
    let mut reader = f.by_ref().take(max_bytes.saturating_add(1));
    let mut total: u64 = 0;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(NetError::Cancelled);
        }
        let n = reader.read(&mut chunk).map_err(|e| NetError::Io {
            message: e.to_string(),
        })?;
        if n == 0 {
            break; // clean EOF — the whole file fit under the cap
        }
        if total.saturating_add(n as u64) > max_bytes {
            return Err(NetError::TooLarge { limit: max_bytes });
        }
        total += n as u64;
        if sink(&chunk[..n]).is_break() {
            break; // caller asked to stop
        }
    }
    Ok(StreamOutcome::new(200, Vec::new(), total))
}

/// Open `path` read-only. On unix, `O_NONBLOCK` so opening a writer-less fifo
/// returns promptly from `open()` (an `O_RDONLY` fifo open otherwise blocks in
/// the kernel waiting for a writer) — the caller then rejects it by its fstatted
/// type. `O_NONBLOCK` has no effect on regular-file reads, so nothing needs to
/// clear it afterward.
#[cfg(unix)]
fn open_readonly(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// Non-unix open: a plain read-only [`std::fs::File::open`]. There is no
/// writer-less-fifo `open()` block to defeat, so no extra flag is needed.
#[cfg(not(unix))]
fn open_readonly(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}
