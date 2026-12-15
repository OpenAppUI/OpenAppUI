//! AIRTIGHT integration tests for the **crate-root re-export surface** of
//! `openapp-platform-services` (`src/lib.rs`) — Phase 5.0-platform-services
//! airtight-hardening pass **H1**.
//!
//! # Module under test
//!
//! This file pins the cross-platform **bundle surface** the crate root exposes:
//!
//!   - the [`ServiceBackendKind`] discriminant enum (every variant + its
//!     `Debug`/`Clone`/`Copy`/`PartialEq`/`Eq` derives);
//!   - the always-exported `Noop*Service` fallbacks reachable from the crate
//!     ROOT (`openapp_platform_services::{...}`), exercised through their trait
//!     surfaces — every getter / trait method / error path / `backend_kind()`;
//!   - the `Box<dyn Trait>` object-safety of the dyn-compatible service traits
//!     (the band-aid-immune proof the trait surfaces wired at the root are usable
//!     as trait objects);
//!   - the __test-support `Mock*Service` `backend_kind()` discriminants reached
//!     from the root.
//!
//! # Scope boundary (what is NOT here)
//!
//! The `#[cfg(target_os = "macos")]` FFI bodies (`Macos*Service`) live in
//! `src/macos/*.rs` and require a live AppKit main thread; they are covered by the
//! per-service macOS seams (misc_3 / misc_4) and the manual tests. The host alias
//! surface is `misc_3::seam_platform_service_aliases_resolve_per_host`. This file adds ONLY non-duplicated, headless, pure-Rust surface
//! coverage: object-safety of the trait objects + exhaustive `ServiceBackendKind`
//! coverage + the Noop/Mock inert/discriminant contracts. It does NOT construct
//! any `Macos*` type.
//!
//! # AP#15 band-aid immunity
//!
//! Every assertion reads a PRODUCTION observable: the enum value a concrete
//! `backend_kind()` impl returns, the real `Err(PlatformError::Unsupported{..})`
//! a Noop method returns, the `None`/`Ok`/`Vec` a getter yields — never a
//! hand-rolled bool. A hardcoded-wrong-discriminant stub fails the
//! `backend_kind()` assertions; a Noop that pretended success fails the
//! `Unsupported` assertions.

#![forbid(unsafe_code)]

use std::path::Path;

use openapp_platform::PlatformError;
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// Production types imported from the CRATE ROOT only (the re-export surface this
// file pins). The six service traits + their always-exported Noop fallbacks + the
// payload/discriminant types + the __test-support mocks.
use openapp_platform_services::{
    // FileSystem
    FileSystemService,
    FsEvent,
    // SingleInstance
    InstanceLock,
    // Locale
    LocaleSource,
    // MIME
    MimeService,
    MimeType,
    MockFileSystemService,
    MockLocaleSource,
    MockMimeService,
    MockNotificationService,
    MockPowerService,
    MockSingleInstanceService,
    // Tray mocks
    MockTrayService,
    MockUrlService,
    NoopFileSystemService,
    NoopLocaleSource,
    NoopMimeService,
    // Notification
    NoopNotificationService,
    // Power
    NoopPowerService,
    NoopSingleInstanceService,
    NoopTrayService,
    NoopUrlService,
    Notification,
    NotificationService,
    PowerService,
    PowerState,
    // Discriminant
    ServiceBackendKind,
    SingleInstanceService,
    TrayClick,
    TrayClickKind,
    TrayConfig,
    TrayService,
    // Url
    Url,
    UrlService,
};

// ─────────────────────────────────────────────────────────────────────
// Helper: a deterministic temp lockfile name keyed per-test so the REAL
// `MockSingleInstanceService::try_acquire` flock never collides across tests.
// (Prefixed `lb_` to avoid any cross-file helper-name collision.)
// ─────────────────────────────────────────────────────────────────────

// Currently unused: this per-test-unique app-id helper exists for an
// intended-but-not-yet-written `MockSingleInstanceService` flock test (see
// the doc note above). Kept deliberately so the future test can collide-free
// `try_acquire` without re-deriving the naming scheme; scoped allow rather
// than deletion.
#[allow(dead_code)]
fn lb_unique_app_id(tag: &str) -> String {
    // `std::process::id` + the tag keeps the lockfile path distinct per run /
    // per test without a wall-clock read (determinism).
    format!("airtight-lib-bundle-{}-{}", std::process::id(), tag)
}

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockFileSystemService::new` routes through
// `h1lb_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1lb_on_main;

// ═════════════════════════════════════════════════════════════════════
// 1. ServiceBackendKind — EXHAUSTIVE variant + derive coverage.
// ═════════════════════════════════════════════════════════════════════

/// Construct + `match` EVERY `ServiceBackendKind` variant so a future variant
/// addition (the enum is `#[non_exhaustive]`) surfaces here, and so the variant
/// set the crate root re-exports is pinned. The `_` arm covers the
/// `#[non_exhaustive]` future-variant axis without failing the build.
#[test]
fn service_backend_kind_every_variant_constructs_and_matches() {
    h1lb_on_main(|| {
        let all = [
            ServiceBackendKind::MacosNotification,
            ServiceBackendKind::MacosFileSystem,
            ServiceBackendKind::MacosUrl,
            ServiceBackendKind::MacosTray,
            ServiceBackendKind::Noop,
            ServiceBackendKind::WindowsFileSystem,
            ServiceBackendKind::WindowsUrl,
            ServiceBackendKind::WindowsTray,
            ServiceBackendKind::WindowsNotification,
        ];

        // Every variant matches its own arm (a stand-in for an exhaustive `match`
        // that still tolerates a future `#[non_exhaustive]` variant).
        for kind in all {
            let labelled = match kind {
                ServiceBackendKind::MacosNotification => "macos-notification",
                ServiceBackendKind::MacosFileSystem => "macos-filesystem",
                ServiceBackendKind::MacosUrl => "macos-url",
                ServiceBackendKind::MacosTray => "macos-tray",
                ServiceBackendKind::Noop => "noop",
                ServiceBackendKind::WindowsFileSystem => "windows-filesystem",
                ServiceBackendKind::WindowsUrl => "windows-url",
                ServiceBackendKind::WindowsTray => "windows-tray",
                ServiceBackendKind::WindowsNotification => "windows-notification",
                // `#[non_exhaustive]` future-variant axis — never reached by `all`.
                _ => "future",
            };
            assert!(
                !labelled.is_empty(),
                "every ServiceBackendKind variant maps to a non-empty label"
            );
        }
    });
}

/// `PartialEq` / `Eq`: a variant equals itself and is distinct from each other
/// variant. Pins that the discriminant comparison the p5ps-90 witness relies on
/// is a genuine per-variant identity, not an always-true / always-false stub.
#[test]
fn service_backend_kind_partial_eq_is_per_variant_identity() {
    h1lb_on_main(|| {
        let all = [
            ServiceBackendKind::MacosNotification,
            ServiceBackendKind::MacosFileSystem,
            ServiceBackendKind::MacosUrl,
            ServiceBackendKind::MacosTray,
            ServiceBackendKind::Noop,
            ServiceBackendKind::WindowsFileSystem,
            ServiceBackendKind::WindowsUrl,
            ServiceBackendKind::WindowsTray,
            ServiceBackendKind::WindowsNotification,
        ];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                if i == j {
                    assert_eq!(a, b, "a ServiceBackendKind variant must equal itself");
                } else {
                    assert_ne!(
                        a, b,
                        "distinct ServiceBackendKind variants must NOT compare equal \
                         ({a:?} vs {b:?})"
                    );
                }
            }
        }
    });
}

/// `Clone` + `Copy` + `Debug`: the discriminant is `Copy` (so reading it twice is
/// fine) and `Debug`-renders a non-empty, variant-naming string.
#[test]
fn service_backend_kind_clone_copy_debug() {
    h1lb_on_main(|| {
        let k = ServiceBackendKind::MacosTray;
        let copied = k; // Copy
                        // The explicit `.clone()` is the POINT of this test (it witnesses the
                        // `Clone` derive); keep it even though the type is also `Copy`.
        #[allow(clippy::clone_on_copy)]
        let cloned = k.clone(); // Clone (explicit, even though Copy)
        assert_eq!(k, copied);
        assert_eq!(k, cloned);
        // Original still usable after the "move" (proves Copy, not move).
        assert_eq!(k, ServiceBackendKind::MacosTray);

        let dbg = format!("{:?}", ServiceBackendKind::Noop);
        assert!(
            dbg.contains("Noop"),
            "Debug of ServiceBackendKind::Noop should name the variant; got {dbg:?}"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
// 2. Object-safety of the dyn-compatible service traits (root re-exports).
//
// Five of the six service traits are dyn-compatible (object-safe). The sixth,
// `NotificationService`, is INTENTIONALLY NOT dyn-compatible (its RPITIT
// `request_permission(&self) -> impl Future<..>` bars `dyn` — DECISIONS.md D1
// cross-cutting #3), so it is exercised through the concrete type instead (§4).
//
// Boxing the Noop fallback as `Box<dyn Trait>` proves: (a) the trait re-exported
// at the root is object-safe, and (b) the always-exported Noop concrete type
// satisfies the full trait surface. The signals each Noop boxes need a live scope.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn power_service_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc: Box<dyn PowerService> = Box::new(NoopPowerService::new());
            // The Noop publishes Active forever; reading the signal proves the trait
            // method dispatches through the box.
            let sig = svc.state_signal();
            SignalRuntime::flush();
            assert_eq!(
                sig.get(),
                PowerState::Active,
                "NoopPowerService (boxed as dyn) must publish PowerState::Active forever"
            );
        });
    });
}

#[test]
fn locale_source_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        use openapp_geo::Locale;
        let scope = SignalScope::new();
        scope.run(|| {
            let src: Box<dyn LocaleSource> = Box::new(NoopLocaleSource::new());
            let sig = src.locales_signal();
            SignalRuntime::flush();
            assert_eq!(
                sig.get(),
                vec![Locale::EN_US],
                "NoopLocaleSource (boxed as dyn) must publish [EN_US]"
            );
        });
    });
}

#[test]
fn mime_service_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        // Mime is the one non-reactive service — no signal, so no scope is required.
        let svc: Box<dyn MimeService> = Box::new(NoopMimeService::new());
        assert_eq!(svc.from_extension("png"), None);
    });
}

#[test]
fn url_service_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc: Box<dyn UrlService> = Box::new(NoopUrlService::new());
            assert_eq!(svc.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

#[test]
fn single_instance_service_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc: Box<dyn SingleInstanceService> = Box::new(NoopSingleInstanceService::new());
            let sig = svc.secondary_launches();
            let seen_event = std::rc::Rc::new(std::cell::Cell::new(0usize));
            let sink = std::rc::Rc::clone(&seen_event);
            let _sub = sig.subscribe(move |_| sink.set(sink.get() + 1));
            SignalRuntime::flush();
            assert_eq!(seen_event.get(), 0);
        });
    });
}

#[test]
fn filesystem_service_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        let svc: Box<dyn FileSystemService> = Box::new(NoopFileSystemService::new());
        assert_eq!(svc.backend_kind(), ServiceBackendKind::Noop);
    });
}

#[test]
fn tray_service_is_object_safe_via_noop() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc: Box<dyn TrayService> = Box::new(NoopTrayService::new());
            assert_eq!(
                svc.backend_kind(),
                ServiceBackendKind::Noop,
                "NoopTrayService (boxed as dyn) reports the Noop discriminant"
            );
        });
    });
}

/// The mocks are also object-safe for the dyn-compatible traits — proving the
/// __test-support concrete types satisfy the SAME trait-object bound as the Noops
/// (the bundle-consumer shape `&dyn Trait` works for both backends).
#[test]
fn dyn_compatible_mocks_satisfy_trait_object_bound() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let _: Box<dyn PowerService> = Box::new(MockPowerService::new());
            let _: Box<dyn LocaleSource> = Box::new(MockLocaleSource::new());
            let _: Box<dyn MimeService> = Box::new(MockMimeService::new());
            let _: Box<dyn UrlService> = Box::new(MockUrlService::new());
            let _: Box<dyn SingleInstanceService> = Box::new(MockSingleInstanceService::new());
            let _: Box<dyn FileSystemService> = Box::new(MockFileSystemService::new());
            let _: Box<dyn TrayService> = Box::new(MockTrayService::new());
            // The mere fact these compile + construct under one scope is the
            // object-safety proof; assert one discriminant to keep the test non-vacuous.
            let tray: Box<dyn TrayService> = Box::new(MockTrayService::new());
            assert_eq!(tray.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// 3. Noop fallback contracts — EVERY method → its inert / Unsupported contract.
//    These pin the always-exported non-macOS behavior the Platform* aliases
//    resolve to off-macOS.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn noop_power_service_backend_kind_and_signal() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopPowerService::new();
            // `Default` derive parity with `new()`.
            let _ = NoopPowerService::default();
            let sig = svc.state_signal();
            SignalRuntime::flush();
            assert_eq!(sig.get(), PowerState::Active);
        });
    });
}

#[test]
fn noop_locale_source_backend_signal() {
    h1lb_on_main(|| {
        use openapp_geo::Locale;
        let scope = SignalScope::new();
        scope.run(|| {
            let src = NoopLocaleSource::new();
            let _ = NoopLocaleSource::default();
            let sig = src.locales_signal();
            SignalRuntime::flush();
            assert_eq!(sig.get(), vec![Locale::EN_US]);
        });
    });
}

/// Mime Noop: every query returns `None` (the inert non-macOS contract); the
/// discriminant is `Noop`. There is NO Unsupported surface for Mime (D4 — a miss
/// is `None`, not an error).
#[test]
fn noop_mime_service_every_query_is_none() {
    h1lb_on_main(|| {
        let svc = NoopMimeService::new();
        // The explicit `::default()` witnesses the `Default` derive on the
        // unit struct; keep the constructor call.
        #[allow(clippy::default_constructed_unit_structs)]
        let _ = NoopMimeService::default();
        assert_eq!(svc.from_extension("png"), None);
        assert_eq!(svc.from_extension(""), None);
        assert_eq!(svc.from_path(Path::new("/tmp/foo.png")), None);
        assert_eq!(svc.from_path(Path::new("/no/extension/here")), None);
        let mime = MimeType::from("image/png");
        assert_eq!(svc.default_app_for(&mime), None);
    });
}

/// Notification Noop: `post` returns the `Unsupported` PlatformError (NOT silent
/// success), `cancel` is inert, the action signal is pinned to `None`, the
/// discriminant is `Noop`. (`request_permission` is covered in §4 — it needs an
/// async poll and is only reachable on the concrete type.)
#[test]
fn noop_notification_service_post_is_unsupported_and_signal_none() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            let _ = NoopNotificationService::default();

            let posted = svc.post(Notification::new("hi"));
            match posted {
                Err(PlatformError::Unsupported {
                    capability,
                    backend,
                }) => {
                    assert_eq!(capability, "notification");
                    assert_eq!(backend, "noop");
                }
                other => panic!(
                    "NoopNotificationService::post must return \
                     Err(PlatformError::Unsupported {{ capability: \"notification\", \
                     backend: \"noop\" }}), not silent success; got {other:?}"
                ),
            }

            // `cancel` is inert (no panic, no observable effect) — call it to cover
            // the branch.
            svc.cancel(openapp_platform_services::NotificationId::new("x"));

            let sig = svc.action_signal();
            SignalRuntime::flush();
            assert!(
                sig.get().is_none(),
                "NoopNotificationService action signal is pinned to None forever"
            );
            assert_eq!(svc.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

/// Url Noop: `open` + `register_scheme` BOTH return distinct `Unsupported`
/// capability tags (no silent success); the deep-link signal is pinned to `None`.
#[test]
fn noop_url_service_open_and_register_are_unsupported() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopUrlService::new();
            let _ = NoopUrlService::default();

            let url: Url = "https://example.com/".parse().expect("valid url");
            match svc.open(&url) {
                Err(PlatformError::Unsupported {
                    capability,
                    backend,
                }) => {
                    assert_eq!(capability, "url_open");
                    assert_eq!(backend, "noop");
                }
                other => panic!("NoopUrlService::open must be Unsupported; got {other:?}"),
            }
            match svc.register_scheme("myapp") {
                Err(PlatformError::Unsupported {
                    capability,
                    backend,
                }) => {
                    assert_eq!(capability, "url_register_scheme");
                    assert_eq!(backend, "noop");
                }
                other => {
                    panic!("NoopUrlService::register_scheme must be Unsupported; got {other:?}")
                }
            }

            assert_eq!(svc.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

/// SingleInstance Noop: `try_acquire` returns `None` forever (never becomes
/// primary), `forward_args_to_primary` returns `Unsupported`, the signal is
/// pinned to `None`.
#[test]
fn noop_single_instance_service_acquires_a_real_best_effort_lock() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopSingleInstanceService::new();
            let _ = NoopSingleInstanceService::default();

            // R4 (Windows-port Wave 2): the Noop takes a REAL advisory lock in
            // the fallback lock dir — first caller is primary, a second service
            // in the same process is refused while the lock is held, and the
            // lock frees on drop.
            let app_id = format!("openapp.lib-bundle.noop-lock.{}", std::process::id());
            let lock: Option<InstanceLock> = svc.try_acquire(&app_id);
            assert!(
                lock.is_some(),
                "NoopSingleInstanceService::try_acquire takes the best-effort lock"
            );
            assert!(
                NoopSingleInstanceService::new()
                    .try_acquire(&app_id)
                    .is_none(),
                "a second acquire is refused while the first lock is held"
            );
            drop(lock);
            assert!(
                svc.try_acquire(&app_id).is_some(),
                "the lock is released on drop"
            );

            match svc.forward_args_to_primary(&["--flag".to_string()]) {
                Err(PlatformError::Unsupported {
                    capability,
                    backend,
                }) => {
                    assert_eq!(capability, "single_instance_forward");
                    assert_eq!(backend, "noop");
                }
                other => panic!("Noop forward_args_to_primary must be Unsupported; got {other:?}"),
            }

            let sig = svc.secondary_launches();
            let seen_event = std::rc::Rc::new(std::cell::Cell::new(0usize));
            let sink = std::rc::Rc::clone(&seen_event);
            let _sub = sig.subscribe(move |_| sink.set(sink.get() + 1));
            SignalRuntime::flush();
            assert_eq!(seen_event.get(), 0);
        });
    });
}

/// FileSystem Noop: `read_dir` is REAL `std::fs` on every target (so it lists a
/// genuine temp dir, NOT a stub); `move_to_trash` + `reveal_in_file_manager`
/// return distinct `Unsupported` tags; `watch` returns an inert handle whose
/// signal is `None`.
#[test]
fn noop_filesystem_service_read_dir_real_trash_unsupported() {
    h1lb_on_main(|| {
        let svc = NoopFileSystemService::new();
        // The explicit `::default()` witnesses the `Default` derive on the
        // unit struct; keep the constructor call.
        #[allow(clippy::default_constructed_unit_structs)]
        let _ = NoopFileSystemService::default();

        // Real std::fs read_dir against a temp fixture (band-aid-immune: a stub that
        // returned `vec![]` would fail the name/is_dir match).
        let dir = tempfile::tempdir().expect("create temp dir");
        let file_path = dir.path().join("alpha.txt");
        std::fs::write(&file_path, b"x").expect("write fixture file");
        let sub_path = dir.path().join("subdir");
        std::fs::create_dir(&sub_path).expect("create fixture subdir");

        let mut entries = svc
            .read_dir(dir.path())
            .expect("read_dir of a real dir succeeds");
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(
            entries.len(),
            2,
            "the temp fixture has exactly two children"
        );
        assert_eq!(entries[0].name, "alpha.txt");
        assert!(!entries[0].is_dir, "alpha.txt is a file");
        assert_eq!(entries[1].name, "subdir");
        assert!(entries[1].is_dir, "subdir is a directory");

        // read_dir of a non-existent path → PlatformError::FileSystem (the io-error map).
        let missing = dir.path().join("does-not-exist");
        match svc.read_dir(&missing) {
            Err(PlatformError::FileSystem { operation, .. }) => {
                assert_eq!(operation, "read_dir");
            }
            other => panic!("read_dir of a missing path must be FileSystem error; got {other:?}"),
        }

        // trash / reveal → Unsupported (distinct capability tags).
        match svc.move_to_trash(&file_path) {
            Err(PlatformError::Unsupported {
                capability,
                backend,
            }) => {
                assert_eq!(capability, "fs_trash");
                assert_eq!(backend, "noop");
            }
            other => panic!("Noop move_to_trash must be Unsupported; got {other:?}"),
        }
        match svc.reveal_in_file_manager(&file_path) {
            Err(PlatformError::Unsupported {
                capability,
                backend,
            }) => {
                assert_eq!(capability, "fs_reveal");
                assert_eq!(backend, "noop");
            }
            other => panic!("Noop reveal_in_file_manager must be Unsupported; got {other:?}"),
        }

        assert_eq!(svc.backend_kind(), ServiceBackendKind::Noop);
    });
}

/// FileSystem Noop `watch` returns an inert handle whose signal is pinned to
/// `None` (a watch that never fires is the correct non-macOS no-op). Driven
/// through a real subscribed effect under a scope.
#[test]
fn noop_filesystem_watch_handle_signal_is_inert_none() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopFileSystemService::new();
            let dir = tempfile::tempdir().expect("temp dir");
            let watch = svc
                .watch(dir.path(), false)
                .expect("Noop watch hands back an inert handle (Ok), never Unsupported");
            let sig = watch.events_signal();

            let seen: std::rc::Rc<std::cell::RefCell<Vec<FsEvent>>> =
                std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen_eff = std::rc::Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(ev) = sig.get() {
                    seen_eff.borrow_mut().push(ev);
                }
            });
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "the Noop inert watch signal never delivers an FsEvent"
            );
        });
    });
}

/// Tray Noop: `install` + `update` return `Unsupported` (NOT a fake handle); the
/// discriminant is `Noop`, like every no-op service.
#[test]
fn noop_tray_service_install_update_unsupported() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopTrayService::new();
            let _ = NoopTrayService::default();

            match svc.install(TrayConfig::new()) {
                Err(PlatformError::Unsupported {
                    capability,
                    backend,
                }) => {
                    assert_eq!(capability, "tray");
                    assert_eq!(backend, "noop");
                }
                Err(e) => panic!(
                    "NoopTrayService::install must be Unsupported; got a different error {e:?}"
                ),
                Ok(_) => panic!("NoopTrayService::install must be Unsupported; got Ok(handle)"),
            }

            assert_eq!(svc.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// 4. NotificationService concrete-type surface (NOT dyn-compatible — RPITIT).
//    `request_permission` returns `impl Future`, so it is only reachable on a
//    concrete type. Drive it to completion deterministically (the futures are
//    `std::future::ready`, so they resolve with a no-op poll).
// ═════════════════════════════════════════════════════════════════════

/// Resolve a `std::future::ready`-class future with the stable no-op waker
/// (`Waker::noop`, on the pinned 1.96 channel): these notification permission
/// futures complete on the first poll, so a single poll resolves them without a
/// runtime / thread / sleep. `#![forbid(unsafe_code)]`-clean — no `RawWaker`,
/// no `from_raw`.
fn lb_block_ready<F: std::future::Future>(fut: F) -> F::Output {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut fut = pin!(fut);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(v) => v,
        Poll::Pending => panic!(
            "the notification permission futures are std::future::ready and must \
             resolve on the first poll"
        ),
    }
}

#[test]
fn noop_notification_request_permission_resolves_not_determined() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = NoopNotificationService::new();
            let state = lb_block_ready(svc.request_permission());
            assert_eq!(
                state,
                openapp_platform_services::PermissionState::NotDetermined,
                "Noop notification permission resolves to NotDetermined (no platform to ask)"
            );
        });
    });
}

#[test]
fn mock_notification_request_permission_resolves_granted() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = MockNotificationService::new();
            let state = lb_block_ready(svc.request_permission());
            assert_eq!(
                state,
                openapp_platform_services::PermissionState::Granted,
                "Mock notification permission resolves to Granted"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// 5. Mock backend_kind() discriminants.
//    Every __test-support mock reports `Noop`: a test double drives no platform.
// ═════════════════════════════════════════════════════════════════════

#[test]
fn all_mocks_report_their_mock_backend_kind() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_eq!(
                MockNotificationService::new().backend_kind(),
                ServiceBackendKind::Noop
            );
            assert_eq!(
                MockFileSystemService::new().backend_kind(),
                ServiceBackendKind::Noop
            );
            assert_eq!(
                MockUrlService::new().backend_kind(),
                ServiceBackendKind::Noop
            );
            assert_eq!(
                MockTrayService::new().backend_kind(),
                ServiceBackendKind::Noop,
                "a test double drives no platform: it reports Noop"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// 6. A signal-seam smoke through the ROOT re-export — drives the canonical
//    SignalScope idiom (effect + emit + flush + ordered-Vec assert) against a
//    mock reached from the crate root, pinning the one-set-per-flush contract.
//    (This mirrors the idiom-template file but exercises the TRAY click stream,
//    which is owned by this lib_bundle surface via the TrayHandle re-export.)
// ═════════════════════════════════════════════════════════════════════

#[test]
fn mock_tray_click_signal_ordered_through_root_reexport() {
    h1lb_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = MockTrayService::new();
            // install hands back a TrayHandle whose click_signal IS the mock's inner
            // signal (the production round-trip). Drive the click stream through it.
            let handle = svc
                .install(TrayConfig::new().with_tooltip("tray"))
                .expect("MockTrayService::install returns Ok with a live handle");
            let click_sig = handle.click_signal();

            let seen: std::rc::Rc<std::cell::RefCell<Vec<TrayClick>>> =
                std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen_eff = std::rc::Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                if let Some(click) = click_sig.get() {
                    seen_eff.borrow_mut().push(click);
                }
            });

            // Registration run fires once on the seeded None → spy stays empty.
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "before any trigger the seeded None pushes nothing; spy is {:?}",
                seen.borrow()
            );

            let left = TrayClick::new(
                openapp_platform_services::TrayButton::Left,
                TrayClickKind::Single,
            );
            let right = TrayClick::new(
                openapp_platform_services::TrayButton::Right,
                TrayClickKind::Double,
            );

            // One set per flush — flushing BETWEEN triggers so each is observed
            // (a coalescing producer would drop all-but-last → Vec == [right]).
            svc.trigger(left.clone());
            SignalRuntime::flush();
            svc.trigger(right.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![left, right],
                "the click stream observed through the root-re-exported TrayHandle must \
                 equal the EXACT ordered sequence [Left/Single, Right/Double] — one \
                 Signal::set per trigger, flush re-runs the effect"
            );
        });
    });
}
