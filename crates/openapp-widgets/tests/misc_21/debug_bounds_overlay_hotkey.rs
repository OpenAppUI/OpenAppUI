//! debug-bounds-overlay — Cmd+Shift+B toggles the layout-bounds debug overlay.
//!
//! Pins the runtime-side wiring of the new debug feature: the per-event
//! dispatcher (`Runtime::dispatch_event`) intercepts a Cmd+Shift+B `KeyDown`
//! and flips `openapp_widget::layout_bounds_overlay_enabled()` — but ONLY when
//! an `openapp-devtools` overlay-paint callback is installed (otherwise there
//! is nothing to draw the boxes, so the arm is inert and the keystroke falls
//! through). Mirrors the proven Cmd+Shift+I devtools-hotkey arm + the
//! `seam_runtime_polls_devtools_hotkey.rs` harness shape.
//!
//! No `devtools` feature needed: the test installs a no-op overlay-paint
//! callback through the public, unconditional `openapp-widget` seam.

use openapp_geo::Size;
use openapp_platform::event::{Key, Modifiers};
use openapp_widget::{
    clear_devtools_overlay_paint_callback, layout_bounds_overlay_enabled,
    set_devtools_overlay_paint_callback, set_layout_bounds_overlay_enabled, WidgetApp,
};
use openapp_widgets::text;

// ── Singleton-worker thread pin (runtime is main-thread-affine; mirrors
//    seam_runtime_polls_devtools_hotkey.rs). ───────────────────────────────

use openapp_widgets_testkit::on_main;

/// A no-op overlay-paint callback — its mere PRESENCE in the
/// `DEVTOOLS_OVERLAY_PAINT_CALLBACK` slot is what
/// `devtools_overlay_paint_callback_installed()` keys on (i.e. the binary was
/// built with `--features devtools` + `install_devtools` ran).
fn noop_overlay_paint(_ctx: &mut openapp_widget::NativeOverlayCtx<'_>) {}

#[test]
fn cmd_shift_b_toggles_layout_bounds_overlay_when_devtools_installed() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(text("hello")));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 200.0,
                height: 100.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Mount the root so the toggle's `mark_paint_dirty(root)` has a target.
        let _ = harness.tick();

        // Phase 1 — INERT without an installed overlay-paint callback.
        clear_devtools_overlay_paint_callback();
        set_layout_bounds_overlay_enabled(false);
        let r0 = harness.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE
                    .with_shift(true)
                    .with_cmd(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            !layout_bounds_overlay_enabled(),
            "Cmd+Shift+B must be INERT when no DevTools overlay-paint callback \
             is installed (nothing to draw the boxes) — the flag must stay false"
        );
        assert_ne!(
            r0,
            openapp_platform::event::EventResult::Handled,
            "Cmd+Shift+B must NOT be Handled when DevTools is absent — it falls \
             through to the rest of the pipeline"
        );

        // Phase 2 — TOGGLE on/off when the overlay-paint callback IS installed.
        let _prev = set_devtools_overlay_paint_callback(noop_overlay_paint);
        set_layout_bounds_overlay_enabled(false);

        let r1 = harness.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE
                    .with_shift(true)
                    .with_cmd(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            layout_bounds_overlay_enabled(),
            "first Cmd+Shift+B must ENABLE the layout-bounds overlay"
        );
        assert_eq!(
            r1,
            openapp_platform::event::EventResult::Handled,
            "Cmd+Shift+B must be Handled (consumed) when DevTools is installed"
        );

        let r2 = harness.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE
                    .with_shift(true)
                    .with_cmd(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            !layout_bounds_overlay_enabled(),
            "second Cmd+Shift+B must DISABLE the layout-bounds overlay (toggle)"
        );
        assert_eq!(
            r2,
            openapp_platform::event::EventResult::Handled,
            "the toggle-off Cmd+Shift+B must also be Handled"
        );

        // Case-insensitive: uppercase "B" toggles too (the arm uses
        // eq_ignore_ascii_case).
        let r3 = harness.dispatch_event(&{
            let __w606_input_0 = "B";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE
                    .with_shift(true)
                    .with_cmd(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            layout_bounds_overlay_enabled(),
            "uppercase Cmd+Shift+B must also toggle the overlay (case-insensitive)"
        );
        assert_eq!(r3, openapp_platform::event::EventResult::Handled);

        // Cleanup so we don't leak the callback / flag to sibling tests on
        // this worker thread.
        clear_devtools_overlay_paint_callback();
        set_layout_bounds_overlay_enabled(false);
    });
}
