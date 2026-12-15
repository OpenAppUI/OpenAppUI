//! Integration tests for P1.5.4 — `WidgetApp::new(body)` body
//! activation + `WidgetApp::with_per_window_body(factory)` per-window
//! body factory.
//!
//! Per the card AC #5 + #7, this binary asserts:
//!
//! - `WidgetApp::new(body)` inserts `body` into the per-`MAIN`
//!   runtime's arena via `WidgetArena::insert_dyn` at construction time
//!   and pins the resulting `WidgetId` as the runtime's root.
//! - `WidgetApp::with_per_window_body(factory)` registers a factory
//!   that the framework invokes inside `App::window_created` for every
//!   NEW window; the factory's return value is inserted as the new
//!   window's root.
//!
//! # Singleton-worker thread routing
//!
//! `openapp-signals` enforces single-threaded access via a
//! process-global `OnceLock<ThreadId>`. `cargo test` spawns a fresh OS
//! thread per `#[test]`, so without serialization the second test's
//! thread would fail the debug-assert. This binary routes every test
//! body through one singleton worker thread (mirroring P1.13's
//! `multi_window_handle_open.rs` and P1.13-fix1's
//! `p1_13_fix1_window_open_production.rs`).

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Test bodies.
// ---------------------------------------------------------------------------

use openapp_geo::WidgetId;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

/// Minimal leaf widget for these tests. The `type_name` override gives
/// the assertion a stable string to lock against — it confirms the
/// widget the framework reports for the runtime's root is the widget
/// the test handed to `WidgetApp::new`.
struct StubWidget {
    /// Tag string carried in `type_name()` so callers can confirm
    /// widget identity end-to-end (we can't compare boxed trait
    /// objects directly).
    tag: &'static str,
}

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        self.tag
    }
}

/// AC #5 second bullet — `WidgetApp::new(Box::new(widget))` inserts
/// the body into the per-`MAIN` runtime's arena via
/// `WidgetArena::insert_dyn` at construction time AND pins the
/// resulting `WidgetId` as the runtime's root. The pre-Phase-1.5
/// behavior was to stash the body in `pending_bodies` until the
/// example layer manually drove `arena_mut().insert(...) +
/// set_root(...)`; this test is the witness that the activation has
/// landed.
#[test]
fn widget_app_new_inserts_body_into_main_arena() {
    on_main(|| {
        let body = || {
            WidgetApp::root(StubWidget {
                tag: "main-body-stub",
            })
        };
        let app = WidgetApp::new(body);

        // Assert: MAIN runtime exists and has exactly one widget in
        // the arena (the body we just inserted).
        let main = app
            .runtime(WindowId::MAIN)
            .expect("WidgetApp::new always seeds MAIN runtime");
        assert_eq!(
            main.arena().len(),
            1,
            "WidgetApp::new must insert body into MAIN arena"
        );
        // Assert: the runtime's root is set to the body's id.
        let root = main
            .root()
            .expect("WidgetApp::new must pin body as MAIN root");
        // The root id resolves through the arena to the live widget.
        let arena_ref = main.arena();
        let widget = arena_ref
            .get(root)
            .expect("root id resolves to the live arena entry");
        // Confirm the widget IS the one we passed in (via `type_name`
        // tag) — proves the body wasn't dropped or replaced with a
        // placeholder.
        assert_eq!(
            widget.type_name(),
            "main-body-stub",
            "root widget identity preserved end-to-end"
        );
    });
}

/// AC #5 third bullet (the optional/recommended one) —
/// `with_per_window_body(factory)` provisions the factory body inside
/// `App::window_created`. Synthesize the production drain by directly
/// invoking `App::window_created(id, &config)` after registering the
/// factory; assert the new window's arena has exactly one widget (the
/// factory's return value) and the runtime's root is set to that id.
#[test]
fn with_per_window_body_provisions_factory_body_on_window_created() {
    on_main(|| {
        let main_body = || {
            WidgetApp::root(StubWidget {
                tag: "main-body-stub",
            })
        };
        // Register a factory that returns a tagged widget so we can
        // confirm the framework actually invoked our closure (not a
        // placeholder, not nothing).
        let mut app = WidgetApp::new(main_body).with_per_window_body(|window_id| {
            // Encode the window id in the tag indirectly via a known
            // constant — we'll cross-check with the WindowId below.
            let _ = window_id;
            Box::new(StubWidget {
                tag: "factory-body-stub",
            }) as Box<dyn Widget>
        });

        // Pre-condition: MAIN runtime exists; no other runtimes yet.
        assert!(app.has_runtime(WindowId::MAIN));
        assert_eq!(app.runtime_count(), 1);

        // Mint a fresh non-MAIN WindowId via `create_window` (the
        // imperative path — equivalent for this test to the
        // dispatcher-driven path, since both ultimately invoke
        // `window_created` with a fresh id). NB: `create_window`
        // already allocates the runtime; the framework's
        // `window_created` hook is idempotent on the runtime, but
        // the factory only fires the FIRST time the runtime is
        // allocated. So we go through `window_created` directly to
        // exercise the factory invocation cleanly.
        //
        // To do that with a fresh (uninstalled) runtime, we use
        // `WindowId::from_raw` with a known non-MAIN id and call
        // `window_created` to mirror the production drain
        // (`OpenAppHandler::drain_pending_windows`).
        let new_id = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        assert!(
            !app.has_runtime(new_id),
            "no runtime allocated for new_id before window_created fires"
        );
        let cfg = WindowConfig::default().title("factory-window");
        // SA21: `App::window_created` now takes a `&WindowHandle`. Tests
        // synthesize one via `empty_window_handle_for_test_support`
        // (the registry-empty handle whose `set_ime_cursor_area` calls
        // gracefully no-op).
        let handle = empty_window_handle_for_test_support(new_id);
        app.window_created(new_id, &cfg, &handle);

        // Assert: runtime now exists for new_id.
        assert!(
            app.has_runtime(new_id),
            "window_created must allocate the per-window runtime"
        );
        let rt = app.runtime(new_id).expect("runtime present");
        assert_eq!(
            rt.arena().len(),
            1,
            "per-window factory must insert exactly one widget"
        );
        let root = rt.root().expect("factory must pin its body as root");
        {
            // p7-3-01b: scoped guard — released before the `&mut app`
            // window_created re-fire below.
            let arena_ref = rt.arena();
            let widget = arena_ref.get(root).expect("root resolves");
            assert_eq!(
                widget.type_name(),
                "factory-body-stub",
                "factory's returned widget is the new window's root"
            );
        }

        // Idempotency: re-firing `window_created` for the same id is
        // a no-op. The factory should NOT be re-invoked (the existing
        // arena state is canonical).
        app.window_created(new_id, &cfg, &handle);
        let rt = app.runtime(new_id).expect("runtime still present");
        assert_eq!(
            rt.arena().len(),
            1,
            "re-firing window_created must not re-insert the factory body"
        );
    });
}

/// `with_per_window_body` does NOT retroactively re-provision windows
/// created BEFORE the factory was registered. The factory is only
/// invoked for new windows created AFTER registration. (The MAIN
/// window's body, set by `WidgetApp::new`, takes precedence; the
/// factory is for ADDITIONAL windows.)
#[test]
fn with_per_window_body_does_not_replace_main_body() {
    on_main(|| {
        let body = || {
            WidgetApp::root(StubWidget {
                tag: "main-body-stub",
            })
        };
        let app = WidgetApp::new(body).with_per_window_body(|_window_id| {
            Box::new(StubWidget {
                tag: "factory-body-stub",
            }) as Box<dyn Widget>
        });

        let main = app.runtime(WindowId::MAIN).expect("MAIN runtime exists");
        assert_eq!(main.arena().len(), 1, "MAIN arena holds the original body");
        let root = main.root().expect("MAIN root pinned");
        let arena_ref = main.arena();
        let widget = arena_ref.get(root).expect("MAIN root resolves");
        assert_eq!(
            widget.type_name(),
            "main-body-stub",
            "registering the per-window factory must not replace the MAIN body"
        );
    });
}
