//! GREEN acceptance witness (greenfield, compile-then-behave) —
//! Phase 5.0-platform-services card **p5ps-08** (FileSystem service, the real
//! `std::fs` `read_dir` body + the recorded-call spy `Vec`).
//!
//! **Authored at execution** (the `MockFileSystemService` / `FsEntry` symbols did
//! not exist before p5ps-08), shaped to GREEN against the freshly-landed real API
//! and to re-RED if the wiring is reverted (AP#18). This is the band-aid-immune
//! (AP#15) behavioral acceptance for the cross-platform `read_dir` body + the
//! trash/reveal/read_dir spy. **CI-runnable** — pure `std::fs`, no objc2, no OS UI.
//!
//! # The genuine downstream observables (AP#15)
//!
//! Two real states, never a return-value-only or trace proxy:
//!
//!   1. **The real directory contents.** Through `&dyn FileSystemService`,
//!      `read_dir(tmp)` runs the production `read_dir_std` `std::fs` body and
//!      returns a `Vec<FsEntry>` whose `name` + `is_dir` set EXACTLY matches a
//!      `std::fs` fixture (a real file + a real subdir built in a `tempfile::TempDir`).
//!      A hardcoded-return stub fails the `is_dir`/name match.
//!   2. **The recorded-call spy `Vec`.** Every `read_dir` / `move_to_trash` /
//!      `reveal_in_file_manager` call PUSHES its path into the mock's spy
//!      `RefCell<Vec<PathBuf>>`; `mock.calls()` reads the exact ordered paths. A
//!      `move_to_trash` that no-ops without pushing fails the spy assertion.
//!
//! # The mutations that flip this seam RED (AP#18 revert-replay)
//!
//!   1. **Hardcoded `read_dir`** — returning a canned `Vec<FsEntry>` instead of
//!      `read_dir_std(path)` makes the `name`/`is_dir` set diverge from the real
//!      fixture → the entry assertion FAILS.
//!   2. **Spy-skipping trash/reveal/read_dir** — if any of the three methods
//!      no-ops without pushing into the spy `Vec`, `mock.calls()` is missing that
//!      path → the ordered-`calls()` assertion FAILS.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertion
//!
//! Committed AP#15 acceptance witness on `main`. See
//! `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-08) +
//! `DECISIONS.md` §FileSystem (D1/D4).

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

use openapp_platform_services::{FileSystemService, FsEntry, MockFileSystemService};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime.
//
// `MockFileSystemService::new()` allocates an inner `Signal<Option<FsEvent>>`,
// which touches the main-thread-pinned signals runtime (its `OnceLock<ThreadId>`
// affinity sentinel tolerates exactly ONE thread per test binary). `cargo test`
// spawns a fresh OS thread per `#[test]`, and BOTH tests here construct a
// `MockFileSystemService`, so the SECOND test would otherwise trip the affinity
// assertion (the task_7cb0d392 flake class). We route every test body through a
// singleton worker thread — the canonical pattern reproduced verbatim from the
// shipped `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`.
// This is a HARNESS-thread detail only; it changes nothing about what the
// assertions observe.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main;

/// `read_dir` against a real tempdir returns the EXACT `FsEntry` set (name +
/// is_dir) of a `std::fs` fixture, AND the call path is recorded in the mock's
/// spy `Vec` — both through `&dyn FileSystemService` so the production path is
/// what runs.
#[test]
fn read_dir_returns_real_entries_and_records_the_call_in_the_spy() {
    on_main(read_dir_returns_real_entries_and_records_the_call_in_the_spy_body);
}

fn read_dir_returns_real_entries_and_records_the_call_in_the_spy_body() {
    // Build a real fixture tree: one file + one subdirectory inside a tempdir.
    let tmp = tempfile::tempdir().expect("create tempdir for read_dir fixture");
    let dir_path = tmp.path().to_path_buf();

    let file_path = dir_path.join("alpha.txt");
    fs::write(&file_path, b"alpha contents").expect("write fixture file");

    let subdir_path = dir_path.join("beta_dir");
    fs::create_dir(&subdir_path).expect("create fixture subdir");

    // Through `&dyn FileSystemService` — the production dispatch shape (NOT the
    // concrete mock type), so `read_dir_std` runs and the spy push happens on the
    // trait-object path.
    let mock = MockFileSystemService::new();
    let service: &dyn FileSystemService = &mock;

    let mut entries: Vec<FsEntry> = service
        .read_dir(&dir_path)
        .expect("read_dir on a real tempdir succeeds");

    // Sort by name so the assertion is order-independent (directory iteration
    // order is unspecified across platforms).
    entries.sort_by(|a, b| a.name.cmp(&b.name));

    // `FsEntry` is `#[non_exhaustive]`, so an out-of-crate struct literal is
    // rejected — project each entry to its `(name, path, is_dir)` fields and
    // compare those tuples instead. The EXACT set: the real file (is_dir=false) +
    // the real subdir (is_dir=true), with the full joined paths. A
    // hardcoded-return stub or a wrong is_dir flag diverges and fails here.
    let projected: Vec<(String, PathBuf, bool)> = entries
        .iter()
        .map(|e| (e.name.clone(), e.path.clone(), e.is_dir))
        .collect();
    let expected: Vec<(String, PathBuf, bool)> = vec![
        ("alpha.txt".to_string(), file_path.clone(), false),
        ("beta_dir".to_string(), subdir_path.clone(), true),
    ];
    assert_eq!(
        projected, expected,
        "read_dir on the real tempdir must return the EXACT FsEntry set (name + \
         path + is_dir) of the std::fs fixture (alpha.txt file + beta_dir dir); a \
         hardcoded stub or a wrong is_dir flag diverges and fails here. Got: {:?}",
        entries
    );

    // The spy recorded the read_dir call path (the band-aid-immune recorded-call
    // observable — a read_dir that skips the spy push fails this).
    assert_eq!(
        mock.calls(),
        vec![dir_path.clone()],
        "read_dir must push its call path into the mock's spy Vec; calls() should \
         hold exactly [the tempdir path] after the single read_dir"
    );
}

/// `move_to_trash` and `reveal_in_file_manager` each push their path into the
/// spy `Vec` in call order — the band-aid-immune recorded-call observable for the
/// trash/reveal legs (no real OS side effect; the macOS bodies are p5ps-10).
#[test]
fn trash_and_reveal_record_ordered_paths_in_the_spy() {
    on_main(trash_and_reveal_record_ordered_paths_in_the_spy_body);
}

fn trash_and_reveal_record_ordered_paths_in_the_spy_body() {
    let mock = MockFileSystemService::new();
    let service: &dyn FileSystemService = &mock;

    let a = PathBuf::from("/tmp/openapp-p5ps08/to-trash.txt");
    let b = PathBuf::from("/tmp/openapp-p5ps08/to-reveal.txt");
    let c = PathBuf::from("/tmp/openapp-p5ps08/also-trash.txt");

    // Each call returns Ok on the mock (it IS the in-test backend) AND pushes its
    // path into the spy Vec.
    service
        .move_to_trash(&a)
        .expect("mock move_to_trash returns Ok");
    service
        .reveal_in_file_manager(&b)
        .expect("mock reveal_in_file_manager returns Ok");
    service
        .move_to_trash(&c)
        .expect("mock move_to_trash returns Ok");

    // The EXACT ordered call paths — a spy-skipping no-op leaves the Vec short /
    // out of order.
    assert_eq!(
        mock.calls(),
        vec![a, b, c],
        "move_to_trash / reveal_in_file_manager must each push their path into the \
         spy Vec in call order; a no-op that skips the push fails this ordered \
         assertion (the AP#18 revert-replay mutation)"
    );
}
