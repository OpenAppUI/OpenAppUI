//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — Phase 6.1 (App Primitives) §D-B3 window-geometry
//! save/restore RUNTIME wiring (`openapp-widget`), card **p61-10**.
//! ════════════════════════════════════════════════════════════════════════
//!
//! Authored at EXECUTION (card p61-10) now that the save/restore hook + the
//! p61-09 platform geometry primitive + the p61-07 `Preferences` store all
//! exist. This is the band-aid-immune downstream observable the source-presence
//! gate (`spec_red_window_geometry_restore_wiring.rs`) is necessary-but-NOT-
//! sufficient for: it drives the PRODUCTION arms (`WidgetApp::window_created`
//! RESTORE + handle stash, `WidgetApp::on_window_close` SAVE) against the REAL
//! on-disk `Preferences` store and asserts REAL state — the bytes persisted to
//! disk, and the `position`/`size` carried by the `WindowConfig` drained from
//! the platform deferred-open queue — NEVER a return value, a trace, or a
//! deadline proxy (AP#15 T7).
//!
//! Registry: docs/build/phase6.1-AppPrimitives/INDEX.md (behavioral table, card
//! p61-10). Card: docs/build/phase6.1-AppPrimitives/p61-10-window-geometry-restore-wiring.md.
//! Binding decisions: DECISIONS.md §D-B3 (depends on §D-B2 / p61-07 + the B3
//! platform primitive / p61-09).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The two band-aid-immune observables
//! ────────────────────────────────────────────────────────────────────────
//!
//! **(1) Save → fresh-runtime restore (REAL on-disk persistence + REAL drained
//! config).** On a FIRST runtime: build
//! `WidgetApp::new(body).with_app_id(app_id).expect("a valid application id")`; stash a
//! `WindowHandle` for `MAIN` via `window_created` whose LIVE frame
//! (`outer_position()` + `size()`) is `(origin=(120,80), size=(640,480))`
//! (seeded through the platform __test-support frame seam so the SAVE arm reads a
//! REAL frame headlessly — `cargo test` may not boot winit, Q29); then drive
//! the SAVE path (`on_window_close(MAIN)`). Assert the bytes written under the
//! window key (read directly back through a FRESH `Preferences::load(app_id)`)
//! decode to that frame — the on-disk record, not the first app's in-memory
//! state. Then in a SECOND, fresh runtime + the SAME `app_id` + SAME on-disk
//! path: drive the RESTORE path (a base config opened through the production
//! deferred-open dispatcher, then the platform's pre-creation `App::configure_window`) and assert the
//! `WindowConfig` drained from `drain_deferred_queue_for_test_support` carries
//! `position == Some((120,80))` AND `size == (640,480)` — the actual config that
//! would create the window, read from the platform deferred queue.
//!
//! **(2) Hook-off baseline (no spurious write/restore).** A `WidgetApp` WITHOUT
//! `with_app_id`, driven through the same save path, writes
//! NOTHING (no preferences file appears), and a fresh non-persisting runtime
//! opens the window at the default frame (`position == None`).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay (verified live by the exec maker; restored after)
//! ────────────────────────────────────────────────────────────────────────
//!
//! - REVERT the apply-at-creation (RESTORE) arm — drop the `Preferences`
//!   read + the `restored_window_config` config seed so the FRESH-runtime
//!   `App::configure_window` leaves `base` unchanged: observable (1)
//!   RE-REDs — the saved bytes are still on disk, but the drained
//!   `WindowConfig` carries `position == None` (the value no longer survives a
//!   relaunch).
//! - Equivalently, REVERT the SAVE arm in `on_window_close` so it never writes:
//!   the prefs file is empty/absent, the restore reads nothing → `position ==
//!   None` → observable (1) RE-REDs.
//! GREEN ⇔ BOTH the apply-at-creation AND the save-on-close arms are wired. The
//! observable is the drained `WindowConfig`'s real `position`/`size` state,
//! never a `NextWake` / trace / return-value proxy.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Hermetic + main-thread-pinned
//! ────────────────────────────────────────────────────────────────────────
//!
//! The disk round-trip is hermetic via a UNIQUE per-test app id rooted at the
//! REAL `app_data_dir` path (`~/Library/Application Support/<app_id>/`, the
//! production path) — keyed by pid + test name so concurrent tests do not
//! collide — and the directory is cleaned up on `Drop`. macOS, Windows and Linux (the supported app-directory hosts). Touches the `openapp-signals`
//! main-thread runtime (a `WidgetApp` owns a per-window `Runtime`), so each
//! `#[test]` body runs on the singleton-worker thread pin (`on_main`) to dodge
//! the `task_7cb0d392` cross-thread `assert_main_thread` flake. The platform
//! deferred-open queue + the __test-support frame seam are per-thread
//! thread-locals reset in setup/teardown so sibling tests on the worker do not
//! contend.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp_geo::{Point, Size};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support, set_window_frame_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the p61-08 persisted-signal tests) ────

use openapp_test_worker::on_main;

// ── Inert widget body — contributes nothing to wake / tick decisions ───────────

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// The platform's pre-creation step for a window about to be created under
/// `window` (what `run_app` and the deferred-open drain run before the native
/// window exists). api-deref-removal: the restore is applied here, automatically.
fn configured(app: &WidgetApp, window: WindowId, base: WindowConfig) -> WindowConfig {
    let mut config = base;
    App::configure_window(app, window, &mut config);
    config
}

fn inert_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(InertBody))
}

// SEAM-TEST-TAXONOMY: cell=wayland-geometry; kind=behavioral-witness; mechanism=size-only preferences restore without inventing a global position
#[test]
fn size_only_record_restores_and_invalid_dimensions_use_the_base_config() {
    on_main(|| {
        let scratch = AppIdScratch::new("size-only");
        let app = inert_app()
            .with_app_id(&scratch.app_id)
            .expect("a valid application id");
        let mut prefs = openapp_platform_services::Preferences::load(&scratch.app_id)
            .expect("a current-format preferences store");
        let mut bytes = Vec::from(*b"SIZE");
        bytes.extend_from_slice(&800.0f32.to_le_bytes());
        bytes.extend_from_slice(&600.0f32.to_le_bytes());
        prefs.set_bytes("window-geometry.main", &bytes);
        let restored = configured(&app, WindowId::MAIN, WindowConfig::default());
        assert_eq!(
            restored.size,
            Size {
                width: 800.0,
                height: 600.0
            }
        );
        assert!(restored.position.is_none());
        bytes[4..8].copy_from_slice(&f32::NAN.to_le_bytes());
        prefs.set_bytes("window-geometry.main", &bytes);
        let base = WindowConfig::default().size(Size {
            width: 123.0,
            height: 456.0,
        });
        assert_eq!(
            configured(&app, WindowId::MAIN, base).size,
            Size {
                width: 123.0,
                height: 456.0
            }
        );
    });
}

// ── Hermetic per-test app-id scratch, rooted at the REAL app_data_dir ──────────

struct AppIdScratch {
    app_id: String,
}

impl AppIdScratch {
    fn new(test_name: &str) -> Self {
        Self {
            app_id: format!("openapp.p61-10.behav.{}.{}", std::process::id(), test_name),
        }
    }
    fn app_id(&self) -> &str {
        &self.app_id
    }
    fn dir(&self) -> PathBuf {
        openapp_platform_services::app_data_dir(&self.app_id)
            .expect("app_data_dir should succeed with $HOME set")
    }
    fn prefs_file(&self) -> PathBuf {
        self.dir().join("preferences.kv")
    }
}

impl Drop for AppIdScratch {
    fn drop(&mut self) {
        if let Ok(dir) = openapp_platform_services::app_data_dir(&self.app_id) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

const SAVED_ORIGIN: Point = Point::new(120.0, 80.0);
const SAVED_SIZE: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// **Observable (1): a SAVED frame SURVIVES a fresh-runtime relaunch as the real
/// drained creation-config state.**
///
/// FIRST runtime (persistence ON) saves a live `(120,80)/(640,480)` frame to
/// disk on close; a SECOND, fresh runtime (same `app_id`) RESTORES it onto the
/// `WindowConfig` it hands to creation — proving the frame travelled to disk and
/// was re-applied at creation, not that the first app's in-memory state leaked.
#[test]
fn saved_frame_survives_a_fresh_runtime_relaunch() {
    on_main(|| {
        let scratch = AppIdScratch::new("survives");
        // Clean per-thread platform state (deferred-open queue + frame seam).
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::test_frames"])
                .expect("reset after fixture teardown")
        };

        // ── FIRST runtime: SAVE the live frame on close. ──────────────────
        {
            let mut app = inert_app()
                .with_app_id(scratch.app_id())
                .expect("a valid application id");

            // Seed the live frame the stashed handle reports (no winit window
            // headlessly, Q29) so the SAVE arm reads a REAL frame.
            set_window_frame_for_test_support(WindowId::MAIN, SAVED_ORIGIN, SAVED_SIZE);
            let handle = empty_window_handle_for_test_support(WindowId::MAIN);
            // Sanity: the seam genuinely surfaces the frame on the handle (this
            // is what the production SAVE arm reads).
            assert_eq!(
                handle.outer_position(),
                Some(SAVED_ORIGIN),
                "[p61-10] test seam: the handle must report the seeded live origin"
            );
            assert_eq!(handle.size(), SAVED_SIZE);

            // window_created stashes the handle (gated on the hook) so
            // on_window_close — which gets only a WindowId — can read the live
            // frame off it.
            let config = WindowConfig::default();
            app.window_created(WindowId::MAIN, &config, &handle);

            // SAVE arm: read the live frame off the stashed handle → encode →
            // Preferences::set_bytes → atomic disk write.
            assert!(
                app.on_window_close(WindowId::MAIN),
                "default close policy returns true"
            );
            // `app` (and its runtime) drops here — only the disk persists.
        }

        // The on-disk preferences file exists (the SAVE genuinely wrote — a
        // concrete on-disk artifact, not a return value).
        assert!(
            scratch.prefs_file().exists(),
            "[p61-10] the SAVE arm must have written the Preferences file under \
             app_data_dir(app_id); none found. AP#18: reverting the on_window_close \
             SAVE arm leaves no file and the frame cannot survive a relaunch."
        );

        // The saved BYTES (read back through a fresh load) decode to the frame —
        // the on-disk record, not in-memory state.
        let reloaded_bytes = openapp_platform_services::Preferences::load(scratch.app_id())
            .expect("a current-format preferences store")
            .get_bytes("window-geometry.main")
            .expect("[p61-10] a saved frame record must exist under the MAIN key");
        // 16-byte fixed-layout record: 4 little-endian f32 scalars.
        assert_eq!(
            reloaded_bytes.len(),
            16,
            "[p61-10] the geometry record is a tiny fixed-layout 16-byte (4×f32) \
             record (no serde); got {} bytes",
            reloaded_bytes.len()
        );
        let f = |i: usize| {
            f32::from_le_bytes([
                reloaded_bytes[i],
                reloaded_bytes[i + 1],
                reloaded_bytes[i + 2],
                reloaded_bytes[i + 3],
            ])
        };
        assert_eq!(
            (f(0), f(4), f(8), f(12)),
            (
                SAVED_ORIGIN.x,
                SAVED_ORIGIN.y,
                SAVED_SIZE.width,
                SAVED_SIZE.height
            ),
            "[p61-10] the persisted record must decode to the saved frame"
        );

        // ── SECOND, fresh runtime + same app_id: RESTORE at creation. ─────
        // Drive the RESTORE path through the PRODUCTION deferred-open
        // dispatcher: open a window from the restored config and assert the
        // drained (WindowId, WindowConfig) carries the saved frame — the exact
        // config the production about_to_wait drain hands to
        // ActiveEventLoop::create_window.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();

        let app2 = inert_app()
            .with_app_id(scratch.app_id())
            .expect("a valid application id");
        // The app opens the base config and the platform's pre-creation hook restores
        // the frame (the drain's configure step).
        let _handle = WindowHandle::open(WindowConfig::default())
            .expect("WindowHandle::open with the production dispatcher returns Ok");

        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(
            pending.len(),
            1,
            "[p61-10] exactly one window was enqueued through the production dispatcher"
        );
        let drained_config = &configured(&app2, WindowId::MAIN, pending[0].1.clone());

        assert_eq!(
            drained_config.position,
            Some(SAVED_ORIGIN),
            "[p61-10] a FRESH runtime with the same app_id must RESTORE the saved \
             origin onto the WindowConfig handed to creation — the band-aid-immune \
             relaunch observable (read from the platform deferred queue, not a \
             return value). AP#18: revert the apply-at-creation arm → this drains \
             None → RE-RED."
        );
        assert_eq!(
            drained_config.size, SAVED_SIZE,
            "[p61-10] the restored SIZE rides the config alongside the origin"
        );

        drop(app2);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::test_frames"])
                .expect("reset after fixture teardown")
        };
    });
}

/// **Observable (2): the hook is OFF by default — no spurious write, no restore.**
///
/// A `WidgetApp` WITHOUT `with_app_id`, driven through the
/// same save path, writes NOTHING; a fresh non-persisting runtime opens at the
/// default frame (`position == None`). This proves the RESTORE/SAVE arms are
/// genuinely gated on the opt-in (a default app keeps open-at-OS-default and
/// never touches the prefs dir).
#[test]
fn hook_off_writes_nothing_and_restores_default_frame() {
    on_main(|| {
        let scratch = AppIdScratch::new("hookoff");
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::test_frames"])
                .expect("reset after fixture teardown")
        };

        // ── Drive the same close path on a NON-persisting app. ────────────
        {
            let mut app = inert_app(); // NO .with_app_id(..).expect("a valid application id")

            set_window_frame_for_test_support(WindowId::MAIN, SAVED_ORIGIN, SAVED_SIZE);
            let handle = empty_window_handle_for_test_support(WindowId::MAIN);
            let config = WindowConfig::default();
            app.window_created(WindowId::MAIN, &config, &handle);
            assert!(app.on_window_close(WindowId::MAIN));
        }

        // Nothing was written — the hook is off, so on_window_close took the
        // plain close path (no Preferences IO).
        assert!(
            !scratch.prefs_file().exists(),
            "[p61-10] a non-persisting app must NOT write a Preferences file (the \
             SAVE arm is gated on with_app_id); found {}",
            scratch.prefs_file().display()
        );

        // A fresh NON-persisting runtime opens at the OS default (position None):
        // App::configure_window leaves the base config unchanged when the hook
        // is off, even if a stale record existed.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();

        let app2 = inert_app(); // hook OFF
        let _handle = WindowHandle::open(WindowConfig::default()).expect("open returns Ok");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 1);
        assert_eq!(
            configured(&app2, WindowId::MAIN, pending[0].1.clone()).position,
            None,
            "[p61-10] with the hook OFF the drained config carries no restored \
             origin — the OS-places-it default (the open-at-OS-default behavior an \
             app that never opts in keeps)"
        );

        drop(app2);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::test_frames"])
                .expect("reset after fixture teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=paired session commit saves live geometry before retiring runtimes and invoking the final FnOnce
#[cfg(windows)]
#[test]
fn windows_confirmed_geometry_flush_precedes_user_final_and_uses_live_handles() {
    on_main(|| {
        let reset = || {
            let mut registry = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&[
                    "openapp_platform::app::quit",
                    "openapp_platform::app::os_quit",
                    "openapp_platform::window::test_frames",
                ])
                .expect("reset outside the run-owned fixture");
        };
        reset();
        let scratch = AppIdScratch::new("session-confirmed-order");
        let app_id = scratch.app_id().to_owned();
        let observed = std::rc::Rc::new(std::cell::Cell::new(false));
        let hit = observed.clone();
        let app = inert_app()
            .with_app_id(scratch.app_id())
            .expect("a valid application id")
            .quit_policy(openapp_platform::QuitPolicy::Allow)
            .on_final_teardown(move || {
                let bytes = openapp_platform_services::Preferences::load(&app_id)
                    .expect("a current-format preferences store")
                    .get_bytes("window-geometry.main")
                    .expect("geometry must precede final hook");
                let expected: Vec<u8> = [
                    SAVED_ORIGIN.x,
                    SAVED_ORIGIN.y,
                    SAVED_SIZE.width,
                    SAVED_SIZE.height,
                ]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect();
                assert_eq!(bytes, expected);
                hit.set(true);
            });
        let mut driver = openapp_platform::QuitDriver::new(app);
        // Add the handle AFTER the run captures its policy/final callback.
        // A startup snapshot would miss this geometry at confirmation.
        driver.with_app(|app| {
            app.configure_window(WindowId::MAIN, &mut WindowConfig::default());
            set_window_frame_for_test_support(WindowId::MAIN, SAVED_ORIGIN, SAVED_SIZE);
            let handle = empty_window_handle_for_test_support(WindowId::MAIN);
            app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
        });
        assert!(driver.session_query());
        assert!(!observed.get(), "query must not run final cleanup");
        driver.session_end(false);
        driver.with_app(|app| {
            assert!(
                app.runtime_mut(WindowId::MAIN).is_some(),
                "cancelled query must preserve the live runtime"
            )
        });
        assert!(
            openapp_platform_services::Preferences::load(scratch.app_id())
                .expect("a current-format preferences store")
                .get_bytes("window-geometry.main")
                .is_none(),
            "cancelled query must not save geometry"
        );
        assert!(driver.session_query());
        driver.session_end(true);
        assert!(observed.get());
        driver.session_end(true);
        let app = driver.into_app();
        assert_eq!(
            app.runtime_count(),
            0,
            "confirmed session retires runtimes before final cleanup"
        );
        drop(app);
        reset();
    });
}

#[test]
fn ab_app_identity_validates_at_builder_and_restores_the_shared_owner() {
    on_main(|| {
        let previous = openapp_platform_services::app_identity::replace(None)
            .expect("clearing the identity is valid");
        for invalid in ["My App", "a/b", "a\\b", "a\0b"] {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                inert_app()
                    .with_app_id(invalid)
                    .expect("a valid application id")
            }));
            assert!(
                result.is_err(),
                "invalid identity must fail at the builder: {invalid:?}"
            );
            assert!(openapp_platform_services::app_identity::current().is_none());
        }
        let _app = inert_app()
            .with_app_id("com.openapp.IdentityProbe")
            .expect("a valid application id");
        let mut config = WindowConfig::default();
        _app.configure_window(WindowId::MAIN, &mut config);
        assert_eq!(config.app_id.as_deref(), Some("com.openapp.IdentityProbe"));
        assert_eq!(
            openapp_platform_services::app_identity::current().as_deref(),
            Some("com.openapp.IdentityProbe")
        );
        let result = std::panic::catch_unwind(|| {
            openapp_widget::with_app_id("com.openapp.Scoped", || {
                assert_eq!(
                    openapp_platform_services::app_identity::current().as_deref(),
                    Some("com.openapp.Scoped")
                );
                panic!("exercise scope restoration");
            })
        });
        assert!(result.is_err());
        assert_eq!(
            openapp_platform_services::app_identity::current().as_deref(),
            Some("com.openapp.IdentityProbe")
        );
        openapp_platform_services::app_identity::replace(previous)
            .expect("the prior identity was admitted");
    });
}
