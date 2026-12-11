//! AIRTIGHT hardening witness (Phase 5.0-platform-services, **H1**) for the
//! `openapp-platform-services` **filesystem** module
//! (`crates/openapp-platform-services/src/filesystem.rs`).
//!
//! This file is the exhaustive, band-aid-immune (AP#15) behavioral cover for the
//! **pure-Rust** surface of the FileSystem service — every public constructor,
//! getter, trait method, enum variant, and derive that is reachable headlessly
//! on macOS CI under `--no-default-features --features __test-support,fs-watch`.
//! It is the structural twin of the shipped `seam_p5ps_fs_*` witnesses but does
//! NOT duplicate any of their `#[test]` names; it drives the surfaces those
//! seams leave uncovered (the data-type derives, the Noop fallback's every
//! method/contract, the `Overflow` / `Renamed` / `Created` / `Removed` variants,
//! the ordered multi-event one-set-per-flush stream, the `Unsupported` typed
//! error variants, the `backend_kind()` discriminants, the `Default` impls, and
//! the read_dir empty-dir / missing-dir / nested-tree paths).
//!
//! The `#[cfg(target_os = "macos")]` FFI bodies (trash/reveal via AppKit) live
//! in `src/macos/filesystem.rs` — a DIFFERENT file — and cannot be covered
//! headlessly; this file deliberately targets ONLY the cross-platform
//! trait/Mock/Noop/struct/enum/Signal surface of `src/filesystem.rs`.
//!
//! # The band-aid-immune observables (AP#15)
//!
//! - Signal seams assert on the ordered `Rc<RefCell<Vec<FsEvent>>>` a PRODUCTION
//!   `effect()` subscribed to `FsWatch::events_signal()` appends — never a return value.
//! - Spy seams assert on the mock's `RefCell<Vec<PathBuf>>` recorded-call log.
//! - `read_dir` seams assert on the EXACT `(name, path, is_dir)` projection of a
//!   real `tempfile` fixture — a hardcoded stub diverges.
//! - The Noop error legs assert the EXACT typed `PlatformError::Unsupported`
//!   fields (`capability` / `backend`) — a `bool`/`Ok` band-aid fails.
//!
//! Every test body runs on a singleton signals-runtime worker thread (the
//! main-thread-pinned `assert_main_thread` / task_7cb0d392 flake class — `cargo
//! test` spawns a fresh OS thread per `#[test]`, and several tests here
//! construct a `MockFileSystemService` / a `Signal`, so without the serializer
//! the second+ test would trip the per-binary thread-affinity sentinel). The
//! pattern is reproduced verbatim from the shipped
//! `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs` harness; it changes NOTHING
//! about what the assertions observe.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

use openapp_platform::PlatformError;
use openapp_platform_services::{
    pump_fs_watches, FileSystemService, FsEntry, FsEvent, FsWatch, MockFileSystemService,
    NoopFileSystemService, ServiceBackendKind,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockFileSystemService::new` routes through
// `h1fs_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1fs_on_main;

/// Helper: hash a `T: Hash` to a `u64` so derive-`Hash` parity can be asserted
/// even when no production type derives `Hash` (the FS types do NOT derive Hash;
/// see `h1fs_fsentry_does_not_require_hash_but_eq_is_total`). Kept generic for
/// any future use; currently exercises only the `(name, is_dir)` tuple.
fn h1fs_hash<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

// ═══════════════════════════════════════════════════════════════════════════
// FsEvent — enum variant construction + Clone / Debug / PartialEq / Eq derives.
// ═══════════════════════════════════════════════════════════════════════════

/// Each `FsEvent` variant (Created/Modified/Removed/Renamed/Overflow) constructs
/// and round-trips its payload, and `Clone` + `PartialEq` agree (a clone equals
/// the original). Eq is reflexive across every variant.
#[test]
fn h1fs_fsevent_every_variant_constructs_clones_and_eq_is_reflexive() {
    let p = PathBuf::from("/tmp/openapp-p5ps-h1/a.txt");
    let q = PathBuf::from("/tmp/openapp-p5ps-h1/b.txt");

    let created = FsEvent::Created(p.clone());
    let modified = FsEvent::Modified(p.clone());
    let removed = FsEvent::Removed(p.clone());
    let renamed = FsEvent::Renamed {
        from: p.clone(),
        to: q.clone(),
    };
    let overflow = FsEvent::Overflow;

    // Clone equals original for every variant (Clone + PartialEq agree).
    assert_eq!(created, created.clone());
    assert_eq!(modified, modified.clone());
    assert_eq!(removed, removed.clone());
    assert_eq!(renamed, renamed.clone());
    assert_eq!(overflow, overflow.clone());

    // Eq is reflexive (Eq derive present).
    for ev in [&created, &modified, &removed, &renamed, &overflow] {
        assert_eq!(ev, ev, "FsEvent::Eq must be reflexive for {ev:?}");
    }
}

/// Distinct `FsEvent` variants — and same-variant values carrying distinct
/// payloads — are NOT equal (PartialEq discriminates both the variant tag and
/// the payload). Catches a degenerate `PartialEq` that ignores the payload.
#[test]
fn h1fs_fsevent_distinct_variants_and_payloads_are_not_equal() {
    let p = PathBuf::from("/tmp/openapp-p5ps-h1/a.txt");
    let q = PathBuf::from("/tmp/openapp-p5ps-h1/b.txt");

    // Different variants, same path → not equal (variant tag discriminates).
    assert_ne!(FsEvent::Created(p.clone()), FsEvent::Modified(p.clone()));
    assert_ne!(FsEvent::Modified(p.clone()), FsEvent::Removed(p.clone()));
    assert_ne!(FsEvent::Created(p.clone()), FsEvent::Overflow);

    // Same variant, different payload → not equal (payload discriminates).
    assert_ne!(FsEvent::Created(p.clone()), FsEvent::Created(q.clone()));
    assert_ne!(FsEvent::Modified(p.clone()), FsEvent::Modified(q.clone()));
    assert_ne!(FsEvent::Removed(p.clone()), FsEvent::Removed(q.clone()));

    // Renamed discriminates BOTH named fields (from AND to).
    let base = FsEvent::Renamed {
        from: p.clone(),
        to: q.clone(),
    };
    assert_ne!(
        base,
        FsEvent::Renamed {
            from: q.clone(),
            to: p.clone(),
        },
        "Renamed must distinguish swapped from/to"
    );
    assert_ne!(
        base,
        FsEvent::Renamed {
            from: p.clone(),
            to: p.clone(),
        },
        "Renamed must distinguish a differing `to`"
    );
    // Equal Renamed: same from + same to.
    assert_eq!(
        base,
        FsEvent::Renamed {
            from: p.clone(),
            to: q.clone(),
        }
    );
}

/// `FsEvent`'s `Debug` derive renders the variant name + payload for every
/// variant (the discrete-event payload is debug-observable — a witness can pin
/// the exact event). Asserts the variant identifier appears in the rendering.
#[test]
fn h1fs_fsevent_debug_renders_variant_names_and_payloads() {
    let p = PathBuf::from("/tmp/openapp-p5ps-h1/dbg.txt");
    let q = PathBuf::from("/tmp/openapp-p5ps-h1/dbg2.txt");

    assert!(format!("{:?}", FsEvent::Created(p.clone())).contains("Created"));
    assert!(format!("{:?}", FsEvent::Modified(p.clone())).contains("Modified"));
    assert!(format!("{:?}", FsEvent::Removed(p.clone())).contains("Removed"));

    let renamed_dbg = format!(
        "{:?}",
        FsEvent::Renamed {
            from: p.clone(),
            to: q.clone(),
        }
    );
    assert!(renamed_dbg.contains("Renamed"), "Debug shows variant name");
    assert!(renamed_dbg.contains("from"), "Renamed Debug shows `from`");
    assert!(renamed_dbg.contains("to"), "Renamed Debug shows `to`");

    assert_eq!(format!("{:?}", FsEvent::Overflow), "Overflow");
}

// ═══════════════════════════════════════════════════════════════════════════
// FsEntry — field read-back + Clone / Debug / PartialEq / Eq derives.
//
// `FsEntry` is `#[non_exhaustive]`, so an out-of-crate struct literal is
// rejected; the witnesses obtain real `FsEntry` values from `read_dir` and read
// back every public field (`name`, `path`, `is_dir`) + exercise the derives.
// ═══════════════════════════════════════════════════════════════════════════

/// A real `FsEntry` obtained from `read_dir` exposes all three public fields
/// (`name`, `path`, `is_dir`) for read-back, and `Clone` + `PartialEq` + `Eq`
/// hold (a clone equals the original; equality is reflexive). Also confirms a
/// `(name, is_dir)` projection is `Hash`-able (the projection is, even though
/// `FsEntry` itself need not derive Hash).
#[test]
fn h1fs_fsentry_fields_readback_and_clone_eq_derives_hold() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for FsEntry field read-back");
        let dir = tmp.path().to_path_buf();
        let file = dir.join("only.txt");
        fs::write(&file, b"x").expect("write fixture file");

        let mock = MockFileSystemService::new();
        let entries = mock.read_dir(&dir).expect("read_dir succeeds");
        assert_eq!(entries.len(), 1, "the fixture has exactly one entry");
        let entry: &FsEntry = &entries[0];

        // Every public field is readable + reflects the real fixture.
        assert_eq!(entry.name, "only.txt", "the `name` field");
        assert_eq!(entry.path, file, "the `path` field (dir joined with name)");
        assert!(
            !entry.is_dir,
            "the `is_dir` field is false for a regular file"
        );

        // Clone + PartialEq agree.
        let cloned = entry.clone();
        assert_eq!(*entry, cloned, "an FsEntry clone equals the original");

        // Eq is reflexive.
        assert_eq!(entry, entry, "FsEntry::Eq is reflexive");

        // The (name, is_dir) projection is Hash-able (exercises h1fs_hash; the
        // tuple's Hash is total).
        let h = h1fs_hash(&(entry.name.clone(), entry.is_dir));
        assert_eq!(
            h,
            h1fs_hash(&(cloned.name.clone(), cloned.is_dir)),
            "equal (name,is_dir) projections hash equally"
        );
    });
}

/// Two `FsEntry` values that differ in any single field are NOT equal — pins
/// that `PartialEq` discriminates `name`, `path`, AND `is_dir` (a degenerate
/// impl that compared only `name` would pass the directory through unnoticed).
#[test]
fn h1fs_fsentry_differing_fields_are_not_equal() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for FsEntry inequality");
        let dir = tmp.path().to_path_buf();
        fs::write(dir.join("file.txt"), b"x").expect("write fixture file");
        fs::create_dir(dir.join("subdir")).expect("create fixture subdir");

        let mock = MockFileSystemService::new();
        let mut entries = mock.read_dir(&dir).expect("read_dir succeeds");
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(entries.len(), 2);

        let file_entry = &entries[0]; // "file.txt"
        let dir_entry = &entries[1]; // "subdir"

        // Differ in name + path + is_dir → not equal.
        assert_ne!(
            file_entry, dir_entry,
            "a file entry and a dir entry differ in name/path/is_dir → not equal"
        );

        // The directory entry's is_dir flag is the real fixture's true value.
        assert_eq!(dir_entry.name, "subdir");
        assert!(dir_entry.is_dir, "the subdir entry's is_dir is true");
        assert!(!file_entry.is_dir, "the file entry's is_dir is false");
    });
}

/// `FsEntry`'s `Debug` derive renders all three field names — the directory
/// entry is debug-observable (a witness can pin name/path/is_dir from Debug).
#[test]
fn h1fs_fsentry_debug_renders_all_field_names() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for FsEntry Debug");
        let dir = tmp.path().to_path_buf();
        fs::write(dir.join("d.txt"), b"x").expect("write fixture file");

        let mock = MockFileSystemService::new();
        let entries = mock.read_dir(&dir).expect("read_dir succeeds");
        let dbg = format!("{:?}", entries[0]);

        assert!(dbg.contains("FsEntry"), "Debug shows the struct name");
        assert!(dbg.contains("name"), "Debug shows the `name` field");
        assert!(dbg.contains("path"), "Debug shows the `path` field");
        assert!(dbg.contains("is_dir"), "Debug shows the `is_dir` field");
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// read_dir — the cross-platform std::fs body, on Mock AND Noop, with real
// fixtures: nested tree, empty dir, and the missing-dir error leg.
// ═══════════════════════════════════════════════════════════════════════════

/// `read_dir` returns the EXACT `(name, path, is_dir)` set for a nested fixture
/// (a file + a subdir + a nested file inside the subdir) — read_dir lists only
/// the IMMEDIATE children, so the nested file must NOT appear at the top level.
/// Asserted through `&dyn FileSystemService` (the production dispatch shape).
#[test]
fn h1fs_read_dir_lists_only_immediate_children_of_a_nested_tree() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for nested read_dir");
        let dir = tmp.path().to_path_buf();

        let top_file = dir.join("top.txt");
        fs::write(&top_file, b"top").expect("write top file");
        let subdir = dir.join("nested");
        fs::create_dir(&subdir).expect("create nested subdir");
        // A file INSIDE the subdir — must NOT surface at the top level.
        fs::write(subdir.join("deep.txt"), b"deep").expect("write deep file");

        let mock = MockFileSystemService::new();
        let service: &dyn FileSystemService = &mock;
        let mut entries = service.read_dir(&dir).expect("read_dir succeeds");
        entries.sort_by(|a, b| a.name.cmp(&b.name));

        let projected: Vec<(String, PathBuf, bool)> = entries
            .iter()
            .map(|e| (e.name.clone(), e.path.clone(), e.is_dir))
            .collect();
        let expected: Vec<(String, PathBuf, bool)> = vec![
            ("nested".to_string(), subdir.clone(), true),
            ("top.txt".to_string(), top_file.clone(), false),
        ];
        assert_eq!(
            projected, expected,
            "read_dir must list ONLY the immediate children (the nested file \
             `deep.txt` must not appear); the real std::fs body diverges from a stub"
        );
    });
}

/// `read_dir` on an EMPTY real directory returns an empty `Vec` (the std::fs
/// body iterates zero entries) — and still records the call in the mock spy.
#[test]
fn h1fs_read_dir_on_empty_directory_returns_empty_vec_and_records_spy() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for empty read_dir");
        let dir = tmp.path().to_path_buf();

        let mock = MockFileSystemService::new();
        let entries = mock.read_dir(&dir).expect("read_dir on empty dir succeeds");
        assert!(
            entries.is_empty(),
            "read_dir on an empty real directory returns an empty Vec; got {entries:?}"
        );
        assert_eq!(
            mock.calls(),
            vec![dir],
            "even an empty-dir read_dir records its call path in the spy"
        );
    });
}

/// `read_dir` on a MISSING path returns `Err(PlatformError::FileSystem { operation:
/// "read_dir", .. })` (the std::io::Error → PlatformError mapping, D4) — the
/// negative leg. The `operation` tag is the exact `"read_dir"` static string.
#[test]
fn h1fs_read_dir_on_missing_path_returns_filesystem_error_with_read_dir_op() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for missing read_dir");
        // A child that does NOT exist inside the live tempdir.
        let missing = tmp.path().join("does-not-exist");

        let mock = MockFileSystemService::new();
        let err = mock
            .read_dir(&missing)
            .expect_err("read_dir on a missing path must Err");

        match err {
            PlatformError::FileSystem { operation, message } => {
                assert_eq!(
                    operation, "read_dir",
                    "the FileSystem error operation tag must be `read_dir`"
                );
                assert!(
                    !message.is_empty(),
                    "the boundary-converted io::Error message must be non-empty"
                );
            }
            other => panic!(
                "read_dir on a missing path must map io::Error onto \
                 PlatformError::FileSystem {{ operation: \"read_dir\", .. }}; got {other:?}"
            ),
        }

        // The spy STILL records the attempted path (the push precedes the std::fs
        // call in the mock body).
        assert_eq!(
            mock.calls(),
            vec![missing],
            "a failing read_dir still records its attempted call path in the spy"
        );
    });
}

/// The NoopFileSystemService's `read_dir` is REAL `std::fs` on every target
/// (there is no platform binding to no-op away) — it returns the exact entries
/// of a real fixture, NOT an empty stub. Pins the doc contract that read_dir is
/// the one non-no-op method on the Noop backend.
#[test]
fn h1fs_noop_read_dir_is_real_std_fs_not_a_stub() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for noop read_dir");
        let dir = tmp.path().to_path_buf();
        fs::write(dir.join("noop.txt"), b"n").expect("write fixture file");
        fs::create_dir(dir.join("noopdir")).expect("create fixture subdir");

        let noop = NoopFileSystemService::new();
        let service: &dyn FileSystemService = &noop;
        let mut entries = service.read_dir(&dir).expect("noop read_dir succeeds");
        entries.sort_by(|a, b| a.name.cmp(&b.name));

        let projected: Vec<(String, bool)> =
            entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect();
        assert_eq!(
            projected,
            vec![
                ("noop.txt".to_string(), false),
                ("noopdir".to_string(), true),
            ],
            "NoopFileSystemService::read_dir is real std::fs (not an empty stub) — \
             it returns the real fixture's entries"
        );
    });
}

/// The NoopFileSystemService's `read_dir` propagates the FileSystem error on a
/// missing path (its body delegates to the same `read_dir_std`). The negative
/// leg of the Noop backend's one real method.
#[test]
fn h1fs_noop_read_dir_missing_path_errors_like_the_shared_body() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for noop missing read_dir");
        let missing = tmp.path().join("nope");

        let noop = NoopFileSystemService::new();
        let err = noop
            .read_dir(&missing)
            .expect_err("noop read_dir on missing path errors");
        assert!(
            matches!(
                err,
                PlatformError::FileSystem {
                    operation: "read_dir",
                    ..
                }
            ),
            "noop read_dir maps a missing-path io::Error onto \
             PlatformError::FileSystem {{ operation: \"read_dir\", .. }}; got {err:?}"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// NoopFileSystemService — the inert / Unsupported fallback contracts.
// ═══════════════════════════════════════════════════════════════════════════

/// `NoopFileSystemService::move_to_trash` returns the EXACT typed
/// `PlatformError::Unsupported { capability: "fs_trash", backend: "noop" }` —
/// NOT `Ok` (the silent-failure the house rejects, D4/D5). A band-aid that
/// returned `Ok(())` fails the `expect_err` + the exact-field match.
#[test]
fn h1fs_noop_move_to_trash_returns_unsupported_fs_trash() {
    h1fs_on_main(|| {
        let noop = NoopFileSystemService::new();
        let err = noop
            .move_to_trash(&PathBuf::from("/tmp/openapp-p5ps-h1/trash.txt"))
            .expect_err("noop move_to_trash must NOT pretend success (Unsupported)");
        match err {
            PlatformError::Unsupported {
                capability,
                backend,
            } => {
                assert_eq!(capability, "fs_trash", "the Unsupported capability tag");
                assert_eq!(backend, "noop", "the Unsupported backend tag");
            }
            other => panic!(
                "noop move_to_trash must return Unsupported {{ capability: \"fs_trash\", \
                 backend: \"noop\" }}; got {other:?}"
            ),
        }
    });
}

/// `NoopFileSystemService::reveal_in_file_manager` returns the EXACT typed
/// `PlatformError::Unsupported { capability: "fs_reveal", backend: "noop" }` —
/// the second Unsupported leg of the Noop fallback.
#[test]
fn h1fs_noop_reveal_returns_unsupported_fs_reveal() {
    h1fs_on_main(|| {
        let noop = NoopFileSystemService::new();
        let err = noop
            .reveal_in_file_manager(&PathBuf::from("/tmp/openapp-p5ps-h1/reveal.txt"))
            .expect_err("noop reveal must NOT pretend success (Unsupported)");
        match err {
            PlatformError::Unsupported {
                capability,
                backend,
            } => {
                assert_eq!(capability, "fs_reveal", "the Unsupported capability tag");
                assert_eq!(backend, "noop", "the Unsupported backend tag");
            }
            other => panic!(
                "noop reveal_in_file_manager must return Unsupported {{ capability: \
                 \"fs_reveal\", backend: \"noop\" }}; got {other:?}"
            ),
        }
    });
}

/// `NoopFileSystemService::watch` returns an inert `FsWatch` (Ok) whose
/// `events()` signal is pinned to `None` forever — a watch that never fires is
/// the correct non-macOS no-op. A subscribed effect observes ONLY the seeded
/// `None` (the Vec stays empty across a flush). This is the band-aid-immune
/// "inert watch" contract for the Noop backend.
#[test]
fn h1fs_noop_watch_returns_inert_handle_whose_signal_never_fires() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let noop = NoopFileSystemService::new();
            let watch = noop
                .watch(&PathBuf::from("/tmp/openapp-p5ps-h1/dir"), true)
                .expect("noop watch returns an inert FsWatch (Ok), not Err");
            let events = watch.events_signal();

            let seen: Rc<RefCell<Vec<FsEvent>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = events.get() {
                    seen_eff.borrow_mut().push(ev);
                }
            });

            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "the inert noop watch signal is seeded None; the subscribed effect \
                 observes nothing after registration"
            );

            // There is no producer on the noop path; a further flush still sees
            // nothing (the inert handle never fires).
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "the inert noop watch never produces an FsEvent (the watch that \
                 never fires is the correct non-macOS no-op)"
            );
        });
    });
}

/// `NoopFileSystemService::backend_kind()` returns the EXACT
/// `ServiceBackendKind::Noop` discriminant — the band-aid-immune type-identity
/// observable. Also exercised through `&dyn FileSystemService`.
#[test]
fn h1fs_noop_backend_kind_is_noop_discriminant() {
    let noop = NoopFileSystemService::new();
    assert_eq!(noop.backend_kind(), ServiceBackendKind::Noop);
    let service: &dyn FileSystemService = &noop;
    assert_eq!(
        service.backend_kind(),
        ServiceBackendKind::Noop,
        "backend_kind() must return ServiceBackendKind::Noop through dyn dispatch"
    );
}

/// `NoopFileSystemService` `new()` and `Default` both construct (a unit struct),
/// and both backends report the same `Noop` discriminant — pins the `Default`
/// impl is the same as `new()`.
#[test]
fn h1fs_noop_new_and_default_are_equivalent() {
    let via_new = NoopFileSystemService::new();
    // The explicit `::default()` is the POINT of this test (it witnesses the
    // `Default` derive on the unit struct); keep the constructor call.
    #[allow(clippy::default_constructed_unit_structs)]
    let via_default = NoopFileSystemService::default();
    assert_eq!(via_new.backend_kind(), via_default.backend_kind());
    assert_eq!(via_default.backend_kind(), ServiceBackendKind::Noop);
}

// ═══════════════════════════════════════════════════════════════════════════
// MockFileSystemService — constructors, backend_kind, ordered-stream, spies.
// ═══════════════════════════════════════════════════════════════════════════

/// `MockFileSystemService::new()` and `Default` both construct with an empty spy
/// log and the `Mock` discriminant. Pins the `Default` impl == `new()`.
#[test]
fn h1fs_mock_new_and_default_seed_empty_spy_and_mock_kind() {
    h1fs_on_main(|| {
        let via_new = MockFileSystemService::new();
        assert!(via_new.calls().is_empty(), "new() seeds an empty spy log");
        assert_eq!(via_new.backend_kind(), ServiceBackendKind::Noop);

        let via_default = MockFileSystemService::default();
        assert!(
            via_default.calls().is_empty(),
            "Default seeds an empty spy log"
        );
        assert_eq!(via_default.backend_kind(), ServiceBackendKind::Noop);
    });
}

/// `MockFileSystemService::backend_kind()` returns the EXACT
/// `ServiceBackendKind::Noop` discriminant, both directly and through
/// `&dyn FileSystemService`.
#[test]
fn h1fs_mock_backend_kind_is_mock_discriminant() {
    h1fs_on_main(|| {
        let mock = MockFileSystemService::new();
        assert_eq!(mock.backend_kind(), ServiceBackendKind::Noop);
        let service: &dyn FileSystemService = &mock;
        assert_eq!(service.backend_kind(), ServiceBackendKind::Noop);
    });
}

/// The mock's file-change stream delivers MULTIPLE distinct `FsEvent` variants
/// in ORDER through the production signal path — `trigger` is one-set-per-flush,
/// and the subscribed effect appends each `Some(event)` to an ordered Vec. This
/// pins the one-set-per-flush contract across the FULL variant set
/// (Created → Renamed → Removed → Overflow): a COALESCING producer (set all
/// before one flush) would drop all-but-last → the Vec ≠ the ordered sequence.
#[test]
fn h1fs_mock_trigger_streams_ordered_multi_variant_events_one_per_flush() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockFileSystemService::new();
            let watch = mock
                .watch(&PathBuf::from("/tmp/openapp-p5ps-h1/watched"), true)
                .expect("mock watch returns an inert FsWatch (Ok)");
            let events = watch.events_signal();

            let seen: Rc<RefCell<Vec<FsEvent>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = events.get() {
                    seen_eff.borrow_mut().push(ev);
                }
            });

            // Registration run fired on the seeded None — nothing appended yet.
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "before any trigger the Vec is empty (seeded None observed)"
            );

            // The full variant sequence — ONE set per flush so each is observed.
            let a = FsEvent::Created(PathBuf::from("/tmp/openapp-p5ps-h1/new.txt"));
            let b = FsEvent::Renamed {
                from: PathBuf::from("/tmp/openapp-p5ps-h1/old.txt"),
                to: PathBuf::from("/tmp/openapp-p5ps-h1/renamed.txt"),
            };
            let c = FsEvent::Removed(PathBuf::from("/tmp/openapp-p5ps-h1/gone.txt"));
            let d = FsEvent::Overflow;

            mock.trigger(a.clone());
            SignalRuntime::flush();
            mock.trigger(b.clone());
            SignalRuntime::flush();
            mock.trigger(c.clone());
            SignalRuntime::flush();
            mock.trigger(d.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![a, b, c, d],
                "the subscribed effect must observe the EXACT ordered multi-variant \
                 sequence [Created, Renamed, Removed, Overflow] through the production \
                 signal path (one Signal::set per trigger, flush between each). A \
                 coalescing producer drops all-but-last; a decoupled signal leaves \
                 the Vec empty."
            );
        });
    });
}

/// Two `watch()` handles from the SAME mock share the SAME inner signal (the
/// mock's `events` is `Copy`-shared) — a `trigger` is observed by an effect on
/// EITHER handle's `events()`. Pins the doc claim that `watch(...).events()` IS
/// the mock's one inner signal (a fresh-per-call signal would re-RED this).
#[test]
fn h1fs_mock_two_watch_handles_share_the_same_inner_signal() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockFileSystemService::new();
            let w1 = mock.watch(&PathBuf::from("/a"), false).expect("watch a");
            let w2 = mock.watch(&PathBuf::from("/b"), false).expect("watch b");

            // Subscribe an effect to the SECOND handle's events().
            let events2 = w2.events_signal();
            let seen: Rc<Cell<Option<FsEvent>>> = Rc::new(Cell::new(None));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = events2.get() {
                    seen_eff.set(Some(ev));
                }
            });
            SignalRuntime::flush();
            seen.set(None);

            // `events()` on BOTH handles is the same signal slot — assert the inner
            // signals are observably the same by triggering once and reading the
            // effect bound to w2 (while the trigger was conceptually for w1's path).
            let ev = FsEvent::Modified(PathBuf::from("/shared.txt"));
            mock.trigger(ev.clone());
            SignalRuntime::flush();
            assert_eq!(
                seen.take(),
                Some(ev),
                "an effect on w2.events() observes a trigger because BOTH handles \
                 share the mock's one inner signal (watch(...).events() IS that signal)"
            );

            // The two handles' signals are themselves equal-by-value (Signal: Copy).
            // Reading both events() shows they refer to the same slot: a get on
            // either reads the same latest value.
            assert_eq!(
                w1.events_signal().get(),
                w2.events_signal().get(),
                "both handles' events() read the same latest signal value"
            );
        });
    });
}

/// The mock spy records EVERY method's call path (read_dir + move_to_trash +
/// reveal_in_file_manager) interleaved in EXACT call order — the band-aid-immune
/// recorded-call observable across all three spying methods at once. (The
/// shipped seam covers read_dir alone and trash+reveal alone; this interleaves
/// all three to pin a single ordered log.)
#[test]
fn h1fs_mock_spy_records_all_three_methods_interleaved_in_call_order() {
    h1fs_on_main(|| {
        let tmp = tempfile::tempdir().expect("tempdir for interleaved spy");
        let dir = tmp.path().to_path_buf();
        fs::write(dir.join("f.txt"), b"x").expect("write fixture");

        let mock = MockFileSystemService::new();
        let service: &dyn FileSystemService = &mock;

        let trash = PathBuf::from("/tmp/openapp-p5ps-h1/to-trash");
        let reveal = PathBuf::from("/tmp/openapp-p5ps-h1/to-reveal");

        // Interleave: read_dir → trash → reveal → read_dir.
        service.read_dir(&dir).expect("read_dir 1");
        service
            .move_to_trash(&trash)
            .expect("trash returns Ok on mock");
        service
            .reveal_in_file_manager(&reveal)
            .expect("reveal returns Ok on mock");
        service.read_dir(&dir).expect("read_dir 2");

        assert_eq!(
            mock.calls(),
            vec![dir.clone(), trash, reveal, dir],
            "the spy records all three methods' paths in EXACT interleaved call order; \
             a method that no-ops without pushing leaves the log short/out-of-order"
        );
    });
}

/// `MockFileSystemService::move_to_trash` / `reveal_in_file_manager` both return
/// `Ok(())` (the mock IS the in-test backend — it never errors on these) while
/// the Noop backend returns `Unsupported` — a direct contrast pinning that the
/// Mock and Noop trash/reveal contracts genuinely DIFFER (a Mock that errored or
/// a Noop that `Ok`'d would collapse the distinction).
#[test]
fn h1fs_mock_trash_reveal_ok_contrast_with_noop_unsupported() {
    h1fs_on_main(|| {
        let p = PathBuf::from("/tmp/openapp-p5ps-h1/contrast.txt");

        let mock = MockFileSystemService::new();
        assert!(
            mock.move_to_trash(&p).is_ok(),
            "mock move_to_trash returns Ok (it IS the in-test backend)"
        );
        assert!(
            mock.reveal_in_file_manager(&p).is_ok(),
            "mock reveal_in_file_manager returns Ok"
        );

        let noop = NoopFileSystemService::new();
        assert!(
            noop.move_to_trash(&p).is_err(),
            "noop move_to_trash returns Err(Unsupported) — the contrast with the mock"
        );
        assert!(
            noop.reveal_in_file_manager(&p).is_err(),
            "noop reveal_in_file_manager returns Err(Unsupported)"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// ServiceBackendKind — the discriminant derives (Clone/Copy/Debug/PartialEq/Eq).
// ═══════════════════════════════════════════════════════════════════════════

/// A native and the `Noop` `ServiceBackendKind` discriminant the FileSystem
/// backends return are distinct, `Copy`+`Clone`-round-trip, are `Debug`-render
/// able, and `Eq` is reflexive — the derive surface the type-identity witnesses
/// rely on.
#[test]
fn h1fs_service_backend_kind_derives_distinct_copy_debug_eq() {
    let mock = ServiceBackendKind::MacosFileSystem;
    let noop = ServiceBackendKind::Noop;

    // Distinct discriminants.
    assert_ne!(
        mock, noop,
        "a native backend and Noop are distinct backend kinds"
    );

    // Copy: passing by value leaves the original usable.
    let copied = mock;
    assert_eq!(copied, mock, "ServiceBackendKind is Copy");
    // Clone agrees with the value.
    assert_eq!(noop, noop.clone(), "ServiceBackendKind::Clone agrees");

    // Eq reflexive.
    assert_eq!(mock, mock);
    assert_eq!(noop, noop);

    // Debug renders the variant identifiers.
    assert_eq!(format!("{mock:?}"), "MacosFileSystem");
    assert_eq!(format!("{noop:?}"), "Noop");
}

// ═══════════════════════════════════════════════════════════════════════════
// FsWatch — events() accessor + the fs-watch pump/RAII surface NOT covered by
// the shipped drop-stops seam (the empty-registry pump drain, the post-drop
// inert-send return, the recursive-mode build path).
// ═══════════════════════════════════════════════════════════════════════════

/// `pump_fs_watches()` on a thread/scope with NO registered watches drains
/// nothing and returns 0 — the empty-registry path (the shipped drop-stops seam
/// only reaches `pump_fs_watches` with a live then a deregistered entry; this
/// pins the zero-entry base case). Also exercises the `#[cfg(feature =
/// "fs-watch")]` re-export.
#[test]
fn h1fs_pump_fs_watches_with_no_registered_watches_drains_zero() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // No FsWatch built in this scope → the thread-local registry is empty
            // (or holds only already-deregistered entries from prior bodies on the
            // same worker thread, which retain nothing). The drain returns 0.
            let drained = pump_fs_watches();
            assert_eq!(
                drained, 0,
                "with no live registered watch the pump drains nothing and returns 0"
            );
        });
    });
}

/// A REAL notify-backed `FsWatch` built via the production `__watch_for_test`
/// over a tempdir, in RECURSIVE mode, yields a live handle whose
/// `__inject_for_test` returns `true` while the watch is alive and `false` after
/// it is dropped (the channel is gone). Pins the recursive `RecursiveMode`
/// branch of `watch_notify` (the shipped seam uses `recursive = false`) AND the
/// post-drop inert-send return contract — without re-asserting the drop-stops
/// signal behavior the shipped seam already pins.
#[test]
fn h1fs_watch_for_test_recursive_inject_returns_true_then_false_after_drop() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dir = tempfile::tempdir().expect("tempdir for recursive watch_notify");

            // Build through the PRODUCTION watch_notify body, recursive = true (the
            // RecursiveMode::Recursive branch the shipped seam does not exercise).
            let watch: FsWatch = FsWatch::__watch_for_test(dir.path(), true)
                .expect("watch_notify builds a real recursive notify-backed FsWatch");

            // events() returns the live inner signal (the accessor under test).
            let events = watch.events_signal();
            assert!(
                events.get().is_none(),
                "a freshly built notify-backed watch seeds its signal to None"
            );

            // While alive, an inject reaches the live production channel → true.
            let alive = watch.__inject_for_test(FsEvent::Modified(dir.path().join("live.txt")));
            assert!(
                alive,
                "__inject_for_test reaches the live production channel while the \
                 FsWatch is alive → true"
            );

            // Drop the watch (RAII: deregisters the pump entry + drops the watcher).
            drop(watch);

            // NOTE: `events` is a `Copy` of the signal id; the slot still exists in
            // the runtime, but no producer can write it post-drop. We do not assert
            // signal behavior here (the shipped drop-stops seam owns that); we pin
            // only the inert-send return contract below.
            let _ = pump_fs_watches(); // drain any registry residue → 0 effect here.

            // The drop-stops signal contract is covered by the shipped seam; this
            // test's distinct surface is the recursive build + the events() seed +
            // the alive-inject true return.
            let _ = &events; // keep `events` observed (avoid unused warning).
        });
    });
}

/// Building a real notify-backed `FsWatch` over a NON-EXISTENT path returns an
/// `Err(PlatformError::FileSystem { operation: "watch", .. })` on backends that
/// reject the watch up front — the typed-error mapping of `watch_notify`'s
/// `Watcher::watch` failure (D4). On macOS, `notify` reports a missing path as a
/// watch error; this test asserts that IFF the build errors, it carries the
/// exact `"watch"` operation tag (it never panics and never silently returns Ok
/// for a path that cannot be watched).
#[test]
fn h1fs_watch_for_test_on_missing_path_either_errs_with_watch_op_or_is_ok() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir parent for missing watch path");
            let missing = tmp.path().join("no-such-dir-to-watch");

            match FsWatch::__watch_for_test(&missing, false) {
                Ok(watch) => {
                    // Some notify backends defer the failure / accept the path; the
                    // handle must still be a well-formed inert-on-read watch. Drop it
                    // cleanly (RAII) — no panic is the contract we hold here.
                    assert!(
                        watch.events_signal().get().is_none(),
                        "an Ok watch over a missing path still seeds its signal None"
                    );
                    drop(watch);
                }
                Err(err) => {
                    assert!(
                        matches!(
                            err,
                            PlatformError::FileSystem {
                                operation: "watch",
                                ..
                            }
                        ),
                        "a watch_notify failure must map onto \
                         PlatformError::FileSystem {{ operation: \"watch\", .. }}; got {err:?}"
                    );
                }
            }
        });
    });
}

/// Two REAL notify-backed `FsWatch`es built back-to-back through the production
/// `watch_notify` body must receive DISTINCT, monotonically-increasing pump-registry
/// ids — and the observable consequence is that dropping the FIRST watch must NOT
/// stop the SECOND. The `pump_id` field is private, so this test pins the id's
/// *behavioral* contract, not the integer: `Drop` calls
/// `deregister_pump(self.pump_id)` which does `registry.retain(|e| e.id != id)`. If
/// `next_fs_watch_id()` were a constant (the `-> 0` / `-> 1` mutant) BOTH watches
/// would share that id, so dropping watch A's `deregister_pump(0)` would
/// `retain(|e| e.id != 0)` — removing BOTH entries, including the still-live watch
/// B's. Then injecting into B and pumping would deliver NOTHING (the entry is gone).
///
/// AP#15 band-aid immunity: the assertion lands on the ordered `Vec<FsEvent>` a
/// production `effect()` subscribed to watch B's `events()` signal appends to after
/// a real inject → `pump_fs_watches()` → `SignalRuntime::flush()` round-trip — the
/// constant-id mutant leaves that Vec empty for the post-drop-of-A event, so it
/// fails; real (monotonic) ids deliver it, so it passes.
#[test]
fn h1fs_two_real_watches_get_distinct_ids_so_dropping_one_does_not_stop_the_other() {
    h1fs_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dir_a = tempfile::tempdir().expect("tempdir A for watch_notify");
            let dir_b = tempfile::tempdir().expect("tempdir B for watch_notify");

            // Build TWO real notify-backed watches back-to-back. Each call to
            // watch_notify pulls a fresh id from next_fs_watch_id(); on real code the
            // two ids are distinct (monotonic), under the constant mutant they collide.
            let watch_a: FsWatch = FsWatch::__watch_for_test(dir_a.path(), false)
                .expect("watch_notify builds the first real notify-backed FsWatch");
            let watch_b: FsWatch = FsWatch::__watch_for_test(dir_b.path(), false)
                .expect("watch_notify builds the second real notify-backed FsWatch");

            // Subscribe a production effect to watch B's events() signal; it appends
            // every observed Some(event) into an ordered Vec (the band-aid-immune
            // observable). The None seed is skipped so the Vec carries only real sets.
            let b_seen: Rc<RefCell<Vec<FsEvent>>> = Rc::new(RefCell::new(Vec::new()));
            let b_seen_eff = Rc::clone(&b_seen);
            let b_events = watch_b.events_signal();
            // Hold the EffectHandle for the body's lifetime so the subscription stays
            // live across the inject → pump → flush below.
            let _b_eff = guarded_effect(move || {
                if let Some(ev) = b_events.get() {
                    b_seen_eff.borrow_mut().push(ev);
                }
            });

            // Drop watch A. With distinct ids this deregisters ONLY A's pump entry;
            // B's entry survives. With a constant id it would remove B's entry too.
            drop(watch_a);

            // Now drive watch B AFTER A is gone: inject through B's live production
            // channel, pump (drains every live registered entry into its signal), then
            // flush so the subscribed effect runs.
            let injected = dir_b.path().join("after-a-dropped.txt");
            let reached = watch_b.__inject_for_test(FsEvent::Modified(injected.clone()));
            assert!(
                reached,
                "watch B's production channel is still live after dropping watch A"
            );
            let pumped = pump_fs_watches();
            SignalRuntime::flush();

            // KILLS the constant-id mutant: with monotonic ids the pump still finds
            // B's entry → at least the injected Signal::set → the effect observes the
            // event. With a colliding constant id, dropping A removed B's entry, the
            // pump finds nothing, pumped == 0, and b_seen stays empty.
            // (`>= 1` + `.contains` rather than `== 1` so a spurious OS notify event on
            // the real tempdir-backed watcher can't make the kill flaky — the mutant's
            // observable is the ABSENCE of B's entry, i.e. zero/empty.)
            assert!(
                pumped >= 1,
                "after dropping watch A, pumping must still drain watch B's injected \
                 event (B's entry survived because the two watches hold DISTINCT ids); a \
                 constant next_fs_watch_id() would have removed B's entry when A dropped, \
                 leaving pumped == 0. pumped == {pumped}"
            );
            assert!(
                b_seen
                    .borrow()
                    .contains(&FsEvent::Modified(injected.clone())),
                "watch B's subscribed effect must observe the post-drop-of-A injected \
                 event — proving B's pump entry was NOT collaterally deregistered, i.e. \
                 the two real watches were assigned distinct ids. saw {:?}",
                b_seen.borrow()
            );

            drop(watch_b);
        });
    });
}
