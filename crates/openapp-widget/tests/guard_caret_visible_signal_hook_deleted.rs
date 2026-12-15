//! **Clean caret/editing redesign (C2) — source-presence GUARD: the
//! `Widget::__caret_visible_signal` vtable hook is GONE crate-wide.**
//!
//! ## What this pins (the net −1 hook delta)
//!
//! The caret-redesign campaign's load-bearing hook-budget claim is that the
//! branch ends NET-NEGATIVE on `__`-prefixed vtable hooks. C1 added the
//! declarative replacement (`WidgetArena::register_caret_view` /
//! `caret_view_for`, a NON-`__` registry class mirroring `register_caret_position`),
//! and C2 DELETES `Widget::__caret_visible_signal` — its trait definition, the
//! `Box<dyn Widget>` blanket-impl forward, and all four widget overrides — and
//! repoints the six runtime call-sites onto `arena.caret_view_for(id, |v|
//! v.visible())`. After C2 the symbol must not appear in ANY crate's production
//! source.
//!
//! ## Why this is a SOURCE-presence guard (and band-aid-immune)
//!
//! The symbol is the literal vtable method name. A guard that scans the real
//! `crates/*/src` tree (not a mock, not a re-declared stub) cannot be greened by
//! anything except actually removing every occurrence — re-introducing the hook
//! anywhere (a regression) re-REDs it. It is the AP#15 source-presence idiom in
//! its deletion form: assert the documented-as-removed API is genuinely absent.
//!
//! ## RED-first (the right reason)
//!
//! Authored BEFORE the deletion: at that point `widget.rs` (def + forward),
//! `runtime.rs` (6 call-sites), and the four `openapp-widgets` widgets each name
//! the symbol, so the count is > 0 and the assert is RED. It greens ONLY when
//! the deletion is complete.
//!
//! ## DO NOT WEAKEN
//!
//! Do not narrow the scan to a single file, do not `#[ignore]`, do not exclude
//! comments/doc-prose (the campaign retires the *name* entirely, including its
//! rustdoc references — a lingering doc mention is a stale-doc regression worth
//! catching). The scan covers EVERY `crates/*/src/**/*.rs` so a re-introduction
//! in any crate is caught.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The retired vtable hook's literal method name.
const RETIRED_HOOK: &str = "__caret_visible_signal";

/// Walk up from `CARGO_MANIFEST_DIR` to the `[workspace]` root (the idiom the
/// sibling source-scanning witnesses use).
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Recursively collect every `.rs` file under `dir`.
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn caret_visible_signal_hook_is_absent_from_all_crate_src() {
    let root = workspace_root();
    let crates_dir = root.join("crates");
    assert!(
        crates_dir.is_dir(),
        "expected a `crates/` directory under the workspace root {}",
        root.display()
    );

    // Every `<crate>/src/**/*.rs` across the whole workspace.
    let mut src_files = Vec::new();
    for entry in std::fs::read_dir(&crates_dir)
        .expect("read crates/ dir")
        .flatten()
    {
        let src = entry.path().join("src");
        if src.is_dir() {
            collect_rs_files(&src, &mut src_files);
        }
    }
    assert!(
        !src_files.is_empty(),
        "no crate src files found under {} — the scan would be vacuously green",
        crates_dir.display()
    );

    // EXCLUDE this guard's own file: it necessarily names the symbol (in the
    // const + prose) to assert its ABSENCE elsewhere. The guard lives in
    // `tests/`, not `src/`, so it is already outside the scanned tree — but
    // make the exclusion explicit so a future relocation cannot self-trip.
    let this_file = Path::new(file!()).file_name().and_then(|n| n.to_str());

    let mut offenders: Vec<String> = Vec::new();
    for path in &src_files {
        if path.file_name().and_then(|n| n.to_str()) == this_file {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let count = text.matches(RETIRED_HOOK).count();
        if count > 0 {
            let rel = path.strip_prefix(&root).unwrap_or(path);
            offenders.push(format!("{} ({} occurrence(s))", rel.display(), count));
        }
    }

    assert!(
        offenders.is_empty(),
        "the retired `Widget::{RETIRED_HOOK}` vtable hook still appears in \
         production source — C2 must DELETE every occurrence (trait def, blanket-\
         impl forward, the four widget overrides, the six runtime call-sites) and \
         repoint visibility resolution onto `arena.caret_view_for(id, |v| \
         v.visible())`. Net hook delta is only −1 when this is empty.\nOffenders:\n  {}",
        offenders.join("\n  ")
    );
}
