//! **Tier 3b/3c end-to-end pixel witness — ⌘K opens the action palette
//! ON SCREEN, and a second ⌘K erases it (engaged partial repaint).**
//!
//! # The two-layer bug this pins (found by user live-smoke, 2026-07-07)
//!
//! ⌘K fired (`dispatch = Handled`, `visible = true`, items snapshotted)
//! but the palette NEVER PAINTED under default-on partial repaint:
//!
//! 1. `CommandPalette::paint` gated on `visibility.peek()` — no
//!    subscription, so the flip marked nothing dirty. Latent since the
//!    original P4.11 palette (it predates default-on partial repaint,
//!    when every frame repainted everything).
//! 2. Even subscribed, the wrapper's layout reports a ZERO-SIZED slot
//!    (overlay shape) while its paint covers the viewport — and the
//!    `paint_subtree` fast-skip compared RAW bounds against the damage
//!    bbox, so a zero-area rect intersected nothing and the paint body
//!    was skipped on EVERY engaged frame (it never even ran once to
//!    establish the subscription). Fixed by inflating the skip check by
//!    `Widget::paint_overflow()` — the skip-side mirror of
//!    `compute_damage_set`'s bug-#16 inflate — with `CommandPalette`
//!    declaring viewport-sized overflow.
//!
//! # The witness
//!
//! Drives the REAL flow through `HeadlessHarness`: register an action
//! whose ⌘K toggles `visible` (the Tier-3c global dispatcher path — no
//! menu row, no menu at all), mount `action_palette(visible)`, then:
//! ⌘K → a scrim-region pixel DARKENS (the overlay painted); ⌘K again →
//! the pixel returns to the window background (the overlay ERASED —
//! the close arm exercises the same damage coverage).

#![forbid(unsafe_code)]

use openapp::{
    action_palette, column, register_action, text, ActionDef, Key, Modifiers, Shortcut, Signal,
    WidgetApp,
};
use openapp_platform::headless::DEFAULT_SIZE;

use openapp_test_worker::on_main;

/// A probe point inside the SCRIM region but outside the centered
/// panel (panel is ~600px wide centered, y ∈ [80, ~250]; this point is
/// far below it).
const SCRIM_PROBE: (f32, f32) = (700.0, 400.0);

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-witness; mechanism=cmd-k global-dispatcher toggle paints the action-palette overlay under engaged partial repaint (visibility paint subscription + zero-slot overflow damage/skip coverage) and the second toggle erases it
#[test]
fn cmd_k_paints_the_palette_and_cmd_k_again_erases_it() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let visible: Signal<bool> = Signal::new(false);
        register_action(
            ActionDef::new("t.palette", "Command Palette").shortcut(Shortcut::new(
                Modifiers::NONE.with_accelerator(true),
                Key::Character("k".to_string()),
            )),
        )
        .listen({
            let visible = visible.clone();
            move |_| visible.update(|v| *v = !*v)
        });
        register_action(ActionDef::new("t.other", "Other"));

        let body = {
            let visible = visible.clone();
            move || {
                WidgetApp::root(
                    column()
                        .child(text("content"))
                        .child(action_palette(visible.clone())),
                )
            }
        };
        let app = WidgetApp::new(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );
        let background = harness.pixel_at_logical(SCRIM_PROBE.0, SCRIM_PROBE.1);

        // ⌘K → the global dispatcher toggles `visible` → the overlay
        // must PAINT: the scrim darkens the probe pixel.
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("k".to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            visible.peek(),
            "fixture guard: the Tier-3c global dispatcher must have flipped `visible`"
        );
        let after_open = harness.pixel_at_logical(SCRIM_PROBE.0, SCRIM_PROBE.1);
        assert_ne!(
            after_open, background,
            "⌘K must PAINT the palette overlay: the scrim-region pixel must change \
             from the window background. If equal, the visibility flip produced no \
             repaint (the .peek() paint gate / zero-slot fast-skip regression)."
        );

        // ⌘K again → the overlay must ERASE (same damage coverage on
        // the close arm).
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("k".to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(!visible.peek(), "second ⌘K closes");
        let after_close = harness.pixel_at_logical(SCRIM_PROBE.0, SCRIM_PROBE.1);
        assert_eq!(
            after_close, background,
            "closing must ERASE the overlay back to the window background (the \
             zero-slot wrapper's paint_overflow damage must cover the scrim region \
             on the hide flip too)"
        );
        drop(harness);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}
