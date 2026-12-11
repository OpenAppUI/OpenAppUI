//! **A5-06 — the `#![forbid(unsafe_code)]` allowlist gate, made real.**
//!
//! `docs/SECURITY.md` §3.1 claims: *"CI enforces `#![forbid(unsafe_code)]`
//! on every crate's `lib.rs` *except* the explicit allowlist."* The audit
//! (finding A5-06) found NO such gate anywhere in `.github/` or `scripts/`,
//! and 12 framework crate roots that lacked the attribute entirely — so the
//! claim was unbacked. This module IS that enforcement: it reads every
//! `crates/*/src/lib.rs` LIVE and holds the memory-safety posture that
//! §3.1 documents, so the invariant can no longer silently drift.
//!
//! # The invariant (dual, so it cannot be papered over)
//!
//! For every workspace crate under `crates/`:
//!
//!  * **Allowlisted crate** (permitted `unsafe`, one row per crate below):
//!    it MUST genuinely contain `unsafe` in its `src/`. A crate cannot sit
//!    on the allowlist "just in case" — that would let real, un-audited
//!    `unsafe` hide behind a stale exemption. This is the card's
//!    "do NOT paper over a crate by adding it to the allowlist" rule,
//!    turned into a test.
//!  * **Every other crate**: its crate-root `lib.rs` MUST carry
//!    `#![forbid(unsafe_code)]` AND its `src/` MUST contain no `unsafe`.
//!    `forbid` (unlike `deny`) cannot be locally overridden, so the
//!    attribute is a compile-time proof the crate is 100% safe Rust.
//!
//! The allowlist here is the single source of truth mirrored by
//! `docs/SECURITY.md` §3.1's table. A5-06's three specific corrections are
//! baked in: `openapp-trace` (real `unsafe`: the main-thread subscriber
//! slot's `Box::from_raw` reclaim + the edition-2024 `test_env` env-mutation
//! re-export) is now IN; `openapp-async` (which the doc listed but which has
//! ZERO `unsafe` in its `src/`) is OUT; and the `openapp-widget`
//! `adapter_handle` seam is a LIVE `accesskit_macos` FFI adapter, not the
//! "deferred logging no-op" the doc claimed.
//!
//! # Failure path (AP#18)
//!
//! Revert any one of the 12 `#![forbid(unsafe_code)]` additions this card
//! makes (e.g. remove it from `crates/openapp-async/src/lib.rs`) and
//! `every_non_allowlisted_framework_crate_forbids_unsafe_code` goes RED,
//! naming the offending crate.

use std::fs;
use std::path::{Path, PathBuf};

/// `CARGO_MANIFEST_DIR` of the `openapp-workspace-tests` package IS the
/// workspace root.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Crates PERMITTED to contain `unsafe`, each with the ONE-LINE reason it is
/// exempt from `#![forbid(unsafe_code)]`. This is the in-tree mirror of
/// `docs/SECURITY.md` §3.1. A crate on this list MUST genuinely contain
/// `unsafe`; a crate NOT on this list MUST forbid it.
const UNSAFE_ALLOWLIST: &[(&str, &str)] = &[
    (
        "openapp-platform",
        "objc2/AppKit callback trampolines + set_ime_cursor_area raw-pointer marshalling",
    ),
    (
        "openapp-platform-services",
        "objc2 trampolines: UNUserNotificationCenter, IOPMAssertion, single-instance Apple Events",
    ),
    (
        "openapp-paint",
        "skia-bindings FFI surface + wgpu/Metal GpuSurface handles (feature gpu-metal)",
    ),
    (
        "openapp-widget",
        "adapter_handle module only: the macOS AccessKit SubclassingAdapter NSView-pointer FFI seam",
    ),
    (
        "openapp-trace",
        "the unsafe edition-2024 test_env set/remove_var re-export",
    ),
    (
        "openapp-text",
        "gap_buffer str::from_utf8_unchecked storage invariant + NSSpellChecker objc2 FFI",
    ),
];

/// Every framework crate directory under `crates/` that has a `src/lib.rs`
/// crate root. Enumerated live so a newly-added crate is automatically
/// subject to the gate (it will fail until it either forbids unsafe or is
/// given an allowlist row with a reason).
fn framework_crate_roots() -> Vec<(String, PathBuf)> {
    let crates_dir = workspace_root().join("crates");
    let mut out = Vec::new();
    for entry in fs::read_dir(&crates_dir).expect("read crates/") {
        let dir = entry.expect("dir entry").path();
        if !dir.is_dir() {
            continue;
        }
        let lib = dir.join("src").join("lib.rs");
        if lib.is_file() {
            let name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .expect("utf-8 crate name")
                .to_string();
            out.push((name, lib));
        }
    }
    out.sort();
    assert!(
        out.len() >= 20,
        "expected the full framework crate set under crates/, found only {} — did the layout move?",
        out.len()
    );
    out
}

/// True if `lib.rs` carries an inner `#![forbid(unsafe_code)]` attribute
/// (comment lines excluded).
fn declares_forbid_unsafe(lib_rs: &Path) -> bool {
    let src = fs::read_to_string(lib_rs).expect("read lib.rs");
    xtask::walk::lex(&src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .any(|line| {
            let t = line.trim_start();
            t.starts_with("#![") && t.contains("forbid(unsafe_code)")
        })
}

/// True if any `.rs` file under `crate_dir/src/` contains a genuine `unsafe`
/// keyword (a code token, not a comment and not the `unsafe_code` /
/// `unsafe_op_in_unsafe_fn` lint identifiers). The keyword `unsafe` is always
/// followed by a non-word char (space/brace); the lint identifiers are
/// `unsafe_…`, so a word-boundary scan that rejects a trailing word char
/// separates them.
fn contains_unsafe(crate_dir: &Path) -> bool {
    fn is_word(c: u8) -> bool {
        c == b'_' || c.is_ascii_alphanumeric()
    }
    // `code` is a line of the one lexer's comment-blanked view (`xtask::walk`).
    fn line_has_unsafe_keyword(code: &str) -> bool {
        let bytes = code.as_bytes();
        let needle = b"unsafe";
        let mut i = 0;
        while i + needle.len() <= bytes.len() {
            if &bytes[i..i + needle.len()] == needle {
                let before_ok = i == 0 || !is_word(bytes[i - 1]);
                let after = bytes.get(i + needle.len()).copied();
                let after_ok = match after {
                    Some(c) => !is_word(c),
                    None => true,
                };
                if before_ok && after_ok {
                    return true;
                }
            }
            i += 1;
        }
        false
    }
    fn walk(dir: &Path) -> bool {
        for entry in fs::read_dir(dir).expect("read src dir") {
            let p = entry.expect("dir entry").path();
            if p.is_dir() {
                if walk(&p) {
                    return true;
                }
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                let src = fs::read_to_string(&p).expect("read rs file");
                let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
                if lexed
                    .without_comments()
                    .lines()
                    .any(line_has_unsafe_keyword)
                {
                    return true;
                }
            }
        }
        false
    }
    let src = crate_dir.join("src");
    walk(&src)
}

/// The main sweep: every non-allowlisted framework crate root forbids
/// `unsafe_code` and is genuinely unsafe-free.
#[test]
fn every_non_allowlisted_framework_crate_forbids_unsafe_code() {
    let allow: std::collections::BTreeSet<&str> =
        UNSAFE_ALLOWLIST.iter().map(|(c, _)| *c).collect();

    let mut missing_forbid = Vec::new();
    let mut unexpected_unsafe = Vec::new();

    for (name, lib) in framework_crate_roots() {
        if allow.contains(name.as_str()) {
            continue;
        }
        let crate_dir = lib.parent().unwrap().parent().unwrap();
        if !declares_forbid_unsafe(&lib) {
            missing_forbid.push(name.clone());
        }
        if contains_unsafe(crate_dir) {
            unexpected_unsafe.push(name.clone());
        }
    }

    assert!(
        missing_forbid.is_empty(),
        "SECURITY.md §3.1 says CI enforces `#![forbid(unsafe_code)]` outside the \
         allowlist, but these non-allowlisted crate roots do NOT carry it: {missing_forbid:?}. \
         Add `#![forbid(unsafe_code)]` to each crate's src/lib.rs (or, if it genuinely \
         needs unsafe, add an allowlist row with a one-line reason)."
    );
    assert!(
        unexpected_unsafe.is_empty(),
        "these crates contain `unsafe` but are NOT on the SECURITY.md §3.1 allowlist: \
         {unexpected_unsafe:?}. A crate with unsafe must be allowlisted with a one-line \
         audited reason — never left implicit."
    );
}

/// No papering over: every allowlisted crate genuinely contains `unsafe`.
/// A stale exemption on a now-safe crate is a hole (real unsafe could later
/// be added under the cover of the exemption without any gate firing).
#[test]
fn allowlisted_crates_genuinely_contain_unsafe() {
    let mut paper = Vec::new();
    for (name, _reason) in UNSAFE_ALLOWLIST {
        let crate_dir = workspace_root().join("crates").join(name);
        assert!(
            crate_dir.join("src").is_dir(),
            "allowlist names `{name}` but crates/{name}/src is missing"
        );
        if !contains_unsafe(&crate_dir) {
            paper.push(*name);
        }
    }
    assert!(
        paper.is_empty(),
        "these crates are on the SECURITY.md §3.1 unsafe allowlist but contain NO \
         `unsafe` in src/ — remove the stale exemption and forbid unsafe_code instead: \
         {paper:?}"
    );
}

/// A5-06 finding, pinned directly: `openapp-async` was listed in the doc
/// allowlist ("tokio LocalSet !Send future pinning") but has ZERO `unsafe`
/// in its `src/`. It must be OUT of the allowlist and must forbid unsafe.
#[test]
fn openapp_async_is_not_allowlisted_and_is_unsafe_free() {
    let listed = UNSAFE_ALLOWLIST.iter().any(|(c, _)| *c == "openapp-async");
    assert!(
        !listed,
        "openapp-async has no unsafe in src/ (A5-06) — it must NOT be on the allowlist"
    );
    let crate_dir = workspace_root().join("crates").join("openapp-async");
    assert!(
        !contains_unsafe(&crate_dir),
        "openapp-async src/ unexpectedly contains unsafe; the A5-06 premise changed"
    );
    assert!(
        declares_forbid_unsafe(&crate_dir.join("src").join("lib.rs")),
        "openapp-async is safe Rust and must carry #![forbid(unsafe_code)]"
    );
}

/// A5-06 finding, pinned directly: `openapp-trace` carries REAL `unsafe`
/// (the main-thread subscriber slot + the test_env re-export) yet was
/// OMITTED from the doc allowlist. It must be IN, and must actually contain
/// unsafe.
#[test]
fn openapp_trace_is_allowlisted_and_contains_real_unsafe() {
    let listed = UNSAFE_ALLOWLIST.iter().any(|(c, _)| *c == "openapp-trace");
    assert!(
        listed,
        "openapp-trace contains real unsafe and must be on the allowlist (A5-06)"
    );
    let crate_dir = workspace_root().join("crates").join("openapp-trace");
    assert!(
        contains_unsafe(&crate_dir),
        "openapp-trace src/ must contain the audited unsafe the allowlist row cites"
    );
}
