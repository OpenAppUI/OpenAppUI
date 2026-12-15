//! CM-5 — widget-layer context-menu policy routing on every host.
//!
//! The chokepoint `correction_menu::build_and_mount` branches on the process-
//! global [`ContextMenuPolicy`](openapp_platform::ContextMenuPolicy):
//!
//! - (a) `InCanvas` (the opt-out) — a text-host right-click mounts the in-canvas
//!   Skia `Popup<Menu>` (byte-for-byte the pre-CM-5 path) and enqueues NO native
//!   POP request. Pins the unchanged path.
//! - (b) `PlatformNative` (the DEFAULT) under `HeadlessHarness` — the chokepoint
//!   enqueues exactly one native-pop request on macOS/Windows (the decision
//!   point), then falls back to the same in-canvas `Popup<Menu>` because the
//!   harness has no live native window. Linux degrades directly to in-canvas,
//!   publishing the same popup while the actual native request count stays0.
//! - (d) `PlatformNative` + a text field built with `.no_context_menu()` — the
//!   right-click reaches neither `build_and_mount` nor the native queue: nothing
//!   mounts, nothing is enqueued (zero-config `.no_context_menu()` still means
//!   "no menu" under BOTH policies).
//!
//! The entry-conversion witness (c) lives inline in `src/correction_menu.rs`
//! (`native_item_and_fallback_from_entry` is `pub(crate)`).
//!
//! The request counter is observable through __test-support on every host;
//! native queueing remains macOS/Windows only. The positive popup observation
//! is paired with the exact count, so0 alone cannot stand in for Linux routing.
//!
//! # Policy-cell serialization
//!
//! The process-global context-menu policy cell is once-set. `nextest` runs each
//! `#[test]` in its own process (fresh default), but under `cargo test` these
//! share a process — so each body resets + re-sets the policy under a lock, and
//! each runs its runtime work through the singleton `on_main` worker (the
//! `openapp-signals` single-thread contract).

use openapp_geo::{Platform, Point, Size, WidgetId};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, ContextMenuPolicy, Modifiers, MouseButton, WindowId};
use openapp_platform_services::set_context_menu_policy;
use openapp_text::EditHistory;
use openapp_widget::{native_context_menu_request_count, WidgetApp};
use openapp_widgets::text_field;
use openapp_widgets::WidgetContextMenu as _; // U4-5: shared context-menu binding extension.

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 400.0,
    height: 60.0,
};
const WARMUP_FRAMES: u64 = 3;

/// Serialize the once-set policy cell across tests (harmless under nextest's
/// process-per-test; load-bearing under `cargo test`).
static POLICY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Build a `WidgetApp` hosting a single `TextField` over `"hello world"`,
/// optionally with `.no_context_menu()` (the zero-config opt-out), warm it up
/// so it lays out + paints, and return `(harness, root id)`.
fn mount_text_field_app(disable_menu: bool) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    // The `TextField` `__register_text_model` hook (fired by `insert_dyn`) needs
    // the production text-model registry factory installed.
    openapp_text::install_default_text_model_registry_factory();

    let mut builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        "hello world",
    )));
    if disable_menu {
        builder = builder.no_context_menu() /* Was: context_menu(None). */;
    }
    let field = move || WidgetApp::root(builder.build());
    let app = WidgetApp::new_once(field);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = WARMUP_FRAMES;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime after WidgetApp::new")
        .root()
        .expect("root set to the TextField id");
    (harness, root)
}

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

// ──────────────────────────────────────────────────────────────────────────
// (a) InCanvas — mounts the in-canvas Popup<Menu>, enqueues NO native request.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn incanvas_policy_mounts_popup_and_enqueues_no_native_request() {
    on_main(|| {
        let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
        with_mock_backend(|| {
            set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("set InCanvas");
            openapp_widget::take_native_context_menu_request_count_for_test();
            // Clipboard text guarantees a non-empty default menu (Paste row) so a
            // mount actually happens (empty menus are suppressed).
            Clipboard::set_text("x").expect("mock set_text");

            let (mut harness, _root) = mount_text_field_app(false);
            assert_eq!(popup_depth(&harness), 0, "no popup before the right-click");

            {
                let __w606_input_0 = &mut harness;
                let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let right = openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 20.0),
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build();
                let _ = harness.dispatch_event(&right);
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
            };

            assert_eq!(
                popup_depth(&harness),
                1,
                "InCanvas policy mounts the in-canvas Popup<Menu> (unchanged path)"
            );
            assert_eq!(
                native_context_menu_request_count(),
                0,
                "InCanvas policy enqueues NO native-pop request"
            );
        });
    });
}

// ──────────────────────────────────────────────────────────────────────────
// (b) PlatformNative headless — native request1 on macOS/Windows, direct
//     in-canvas request0 on Linux; both publish the actual canvas popup.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn platformnative_headless_takes_native_request_then_falls_back_incanvas() {
    on_main(|| {
        let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
        with_mock_backend(|| {
            set_context_menu_policy(ContextMenuPolicy::PlatformNative).expect("set PlatformNative");
            assert_eq!(
                openapp_platform_services::context_menu_policy(),
                ContextMenuPolicy::PlatformNative,
                "the routing witness uses the requested native policy"
            );
            openapp_widget::take_native_context_menu_request_count_for_test();
            Clipboard::set_text("x").expect("mock set_text");

            let (mut harness, _root) = mount_text_field_app(false);
            assert_eq!(popup_depth(&harness), 0, "no popup before the right-click");

            {
                let __w606_input_0 = &mut harness;
                let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let right = openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 20.0),
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build();
                let _ = harness.dispatch_event(&right);
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
            };

            // Read the actual enqueue counter, not a platform-derived result.
            // The expected route is native on macOS/Windows and the supported
            // direct in-canvas degradation on Linux.
            assert_eq!(
                native_context_menu_request_count(),
                usize::from(matches!(
                    Platform::current(),
                    Platform::MacOs | Platform::Windows
                )),
                "PlatformNative enqueues exactly one request on macOS/Windows \
                 and none on the Linux direct in-canvas path"
            );
            // Positively observe the mounted popup on every host.
            assert_eq!(
                popup_depth(&harness),
                1,
                "headless PlatformNative publishes the in-canvas Popup<Menu>"
            );
        });
    });
}

// ──────────────────────────────────────────────────────────────────────────
// (d) .no_context_menu() under native policy — nothing mounts, nothing queued.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn context_menu_none_under_native_policy_neither_mounts_nor_queues() {
    on_main(|| {
        let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
        with_mock_backend(|| {
            set_context_menu_policy(ContextMenuPolicy::PlatformNative).expect("set PlatformNative");
            openapp_widget::take_native_context_menu_request_count_for_test();
            // Even WITH clipboard text, `.no_context_menu()` means no menu.
            Clipboard::set_text("x").expect("mock set_text");

            let (mut harness, _root) = mount_text_field_app(true);
            assert_eq!(popup_depth(&harness), 0, "no popup before the right-click");

            {
                let __w606_input_0 = &mut harness;
                let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let right = openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(10.0, 20.0),
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build();
                let _ = harness.dispatch_event(&right);
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
            };

            assert_eq!(
                native_context_menu_request_count(),
                0,
                ".no_context_menu() enqueues NO native-pop request under native policy"
            );
            assert_eq!(
                popup_depth(&harness),
                0,
                ".no_context_menu() mounts nothing under native policy"
            );
        });
    });
}
