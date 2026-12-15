//! **BEHAVIORAL acceptance witness — the text caret blinks in a REAL app
//! (focus-gated-blink rewrite).**
//!
//! ## History
//!
//! The user-confirmed bug (live on origin/main `f6be93df7`): the text caret
//! rendered SOLID and never blinked. The ORIGINAL fix wired a per-caret blink
//! driver through the per-window animation scope so it registered as
//! an `AnimationTickable` and ticked off `advance_animations`. That fix was
//! later REPLACED by the focus-gated-blink rewrite, which RETIRED the blink from
//! the animation registry entirely (a perpetual 60 Hz wake for any app with a
//! text field — see `behav_caret_blink_idle_sleeps_when_unfocused` /
//! `behav_caret_blink_2hz_when_focused`). The blink is now a focus-gated 500 ms
//! INTERVAL the runtime arms on focus-gain and drives off `advance_intervals`.
//!
//! ## What this witness now pins (migrated, NOT retired)
//!
//! The load-bearing behavioral fact survives the rewrite: a REAL text field
//! mounted through the production `WidgetApp::new` → `WidgetArena::insert_dyn`
//! path, once FOCUSED through the production dispatch path, blinks — its caret
//! `visible` Signal TOGGLES across `advance` (which drives the focus-gated
//! interval). This is still the production-mount gate (not a `scope_run`
//! seam-build): the same blindspot class as reactive-swap-dead-in-prod + the
//! a11y-adapter false-green.
//!
//! Two differences from the pre-rewrite witness:
//!   1. The field must be FOCUSED (a real synthesized click) — an UNFOCUSED
//!      field deliberately does NOT blink (the framework-safety invariant).
//!   2. The blink is no longer in the animation registry, so the
//!      `animation_registry_len_for_test()` corroboration is REMOVED (a
//!      caret-bearing mount must NOT grow the animation registry now — the
//!      retirement is itself an invariant, asserted here as `== 0`).
//!
//! `set_reduce_motion_for_test(false)` is kept for parity with the sibling
//! witnesses (the focus-gated timer does not consult reduce-motion, but the
//! setting is harmless and documents intent).
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, invert, or rebuild the Caret inside `scope_run`. The
//! load-bearing assertion is the `visible` Signal TOGGLE of a FOCUSED,
//! production-mounted field observed through `WidgetApp::new` + `HeadlessHarness`.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field};

// ── on_main single-worker serializer (task_7cb0d392 main-thread-affinity flake
//    guard). VERBATIM idiom from the sibling production-mount witness
//    `behav_register_children_trace_span_emitted.rs:59`. `WidgetApp::new`
//    constructs a `Runtime` (`SignalRuntime::assert_main_thread`), so EVERYTHING
//    that touches it must run on the SAME OS thread.

use openapp_widgets_testkit::on_main;

/// Number of 500ms blink-period advances to drive. `harness.advance(500ms)`
/// drives the focus-gated interval on a synthetic clock then ticks; a FOCUSED,
/// armed blink fires once per period. Over 4 advances a live blink flips
/// visible true→false→true→false→true — observably NOT stuck.
const ADVANCE_STEPS: usize = 4;
const PERIOD: Duration = Duration::from_millis(500);

const SIZE: Size = DEFAULT_SIZE;

// ───────────────────────────────────────────────────────────────────────────
// TextField: a FOCUSED field mounted through the production `WidgetApp::new`
// driver blinks — its `visible` Signal TOGGLES across `advance`. The blink is
// NOT in the animation registry (focus-gated-blink retirement invariant).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn textfield_caret_blinks_when_mounted_through_production_insert_dyn() {
    let (v0, toggled, anim_registry_len) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());

        // PRODUCTION mount through `WidgetApp::new` (`app.rs:509` insert).
        let app = WidgetApp::new_once(body);
        // Retirement invariant: a caret-bearing mount must NOT grow the
        // animation registry — the blink left the animation path entirely.
        let anim_registry_len = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new")
            .animation_registry_len_for_test();

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = SIZE;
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

        let field_id = handle
            .widget_id()
            .expect("field minted a WidgetId on mount");
        let _ = {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };

        let caret = handle
            .caret()
            .expect("register_text_model installs the Caret during insert_dyn");
        let visible = caret.visible_signal();
        let v0 = visible.peek();

        let mut toggled = false;
        for _ in 0..ADVANCE_STEPS {
            let _ = harness.advance(PERIOD);
            if visible.peek() != v0 {
                toggled = true;
            }
        }

        (v0, toggled, anim_registry_len)
    });

    assert!(
        toggled,
        "PRODUCTION BUG: a FOCUSED TextField's caret `visible` Signal NEVER \
         toggled across {} advances of {}ms each (init visible={v0}) — the caret \
         renders SOLID and never blinks. The focus-gated 500ms blink interval \
         must be armed on focus-gain (`apply_focus_transition_pseudo_state`) and \
         fire through `advance_intervals`.",
        ADVANCE_STEPS,
        PERIOD.as_millis(),
    );

    assert_eq!(
        anim_registry_len, 0,
        "RETIREMENT INVARIANT: mounting a caret-bearing TextField must NOT grow \
         the animation registry — the blink is a focus-gated timer, not an \
         AnimationTickable. A non-zero len means the blink re-entered the 60Hz \
         animation path (the W1/W2 perpetual-wake regression). Got \
         len={anim_registry_len}."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// TextArea: same path through `text_area.rs` `register_text_model` → `Caret::new`.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn textarea_caret_blinks_when_mounted_through_production_insert_dyn() {
    let (v0, toggled, anim_registry_len) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());

        let app = WidgetApp::new_once(body);
        let anim_registry_len = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new")
            .animation_registry_len_for_test();

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = SIZE;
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

        let field_id = handle
            .widget_id()
            .expect("field minted a WidgetId on mount");
        let _ = {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };

        let caret = handle
            .caret()
            .expect("register_text_model installs the Caret during insert_dyn");
        let visible = caret.visible_signal();
        let v0 = visible.peek();

        let mut toggled = false;
        for _ in 0..ADVANCE_STEPS {
            let _ = harness.advance(PERIOD);
            if visible.peek() != v0 {
                toggled = true;
            }
        }

        (v0, toggled, anim_registry_len)
    });

    assert!(
        toggled,
        "PRODUCTION BUG (TextArea): a FOCUSED field's caret `visible` Signal \
         NEVER toggled across {} advances of {}ms each (init visible={v0}) — \
         solid caret, no blink. The focus-gated blink interval must be armed on \
         focus-gain and fire through `advance_intervals`.",
        ADVANCE_STEPS,
        PERIOD.as_millis(),
    );

    assert_eq!(
        anim_registry_len, 0,
        "RETIREMENT INVARIANT (TextArea): a caret-bearing mount must NOT grow the \
         animation registry. Got len={anim_registry_len}."
    );
}
