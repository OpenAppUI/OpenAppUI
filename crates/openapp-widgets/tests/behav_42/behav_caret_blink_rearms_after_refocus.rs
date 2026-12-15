//! **BUG 2 — BEHAVIORAL witness: a window blur → refocus cycle RE-ARMS the
//! caret blink for the still-focused field.**
//!
//! ## What this pins
//!
//! Native behavior: backgrounding a window then bringing it forward leaves the
//! caret blinking. In this runtime a window blur dispatches `UiEvent::FocusLost`
//! (which DISARMS the blink so a backgrounded window's loop sleeps), and window
//! refocus dispatches `UiEvent::FocusGained` to the SAME widget (widget-level
//! focus never changed). The blink must be RE-ARMED on that `FocusGained`.
//!
//! ## Why it is RED on current HEAD (the bug)
//!
//! The `dispatch_event_inner` match has a `UiEvent::FocusLost` arm (which calls
//! `disarm_blink_timer`) but NO `UiEvent::FocusGained` arm — `FocusGained` falls
//! into `_ => {}`. The ONLY place the blink is re-armed is the focus-IDENTITY
//! change handler (`apply_focus_transition_pseudo_state`), which is gated on
//! `old_focus != new_focus` and does NOT fire on a blur→refocus cycle (the field
//! keeps widget-level focus the whole time). So after FocusLost disarms, nothing
//! re-arms: the caret freezes at its last solid state and never blinks again. A
//! full-period advance after refocus therefore produces NO toggle on HEAD → the
//! "blink toggles after refocus" assertion FAILS.
//!
//! ## What GREEN means (after the fix)
//!
//! A new `UiEvent::FocusGained` dispatch arm (sibling to `FocusLost`) re-arms the
//! blink for the still-focused caret-bearing field (`arm_blink_timer(id)` when
//! `caret_view_for(id).is_some()`), mirroring the FocusLost disarm. After a
//! blur→refocus the timer ticks again and the caret resumes blinking.
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, drop the post-refocus toggle assertion, or substitute a
//! structural "the arm exists" check (the bug is a missing BEHAVIOR — the blink
//! must actually fire after refocus). FocusLost/FocusGained must be dispatched
//! through the production `dispatch_event` path.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

fn caret_visible(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_visible_for_test()
        .expect("a caret-bearing field is focused")
}

/// Count caret `visible` toggles across `frames` small advances of `step`.
fn count_toggles(h: &mut HeadlessHarness<WidgetApp>, frames: usize, step: Duration) -> usize {
    let mut last = caret_visible(h);
    let mut toggles = 0usize;
    for _ in 0..frames {
        let _ = h.advance(step);
        let now = caret_visible(h);
        if now != last {
            toggles += 1;
            last = now;
        }
    }
    toggles
}

#[test]
fn window_blur_then_refocus_rearms_the_blink() {
    let toggles_after_refocus = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle
            .widget_id()
            .expect("field minted a WidgetId on mount");
        let _ = {
            let __w606_input_0 = &mut h;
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

        // Sanity: the blink is alive after focus-gain (it toggles over ~1 s of
        // small advances). This guards against a regression that breaks the
        // focus→arm path itself (which would make the post-refocus assertion
        // vacuously RED for the wrong reason).
        let toggles_focused = count_toggles(&mut h, 64, Duration::from_millis(16));
        assert!(
            toggles_focused >= 1,
            "precondition: a freshly-focused field must blink (focus→arm path); \
             observed {toggles_focused} toggles",
        );

        // Window BLUR — dispatch FocusLost through the production path. The
        // field keeps WIDGET-level focus (no identity change), but FocusLost
        // disarms the blink so a backgrounded window's loop can sleep.
        let _ = h.dispatch_event(&UiEvent::FocusLost);

        // Window REFOCUS — dispatch FocusGained to the SAME still-focused field.
        // Because widget focus never changed, the focus-IDENTITY handler does
        // NOT re-arm; only a dedicated FocusGained arm can. (HEAD has none.)
        let _ = h.dispatch_event(&UiEvent::FocusGained);

        // Drive ~1 s of small advances and count caret toggles. GREEN ⇒ the
        // blink was re-armed and ticks again; HEAD (no FocusGained arm) ⇒ the
        // timer stays disarmed and the caret never toggles → 0.
        count_toggles(&mut h, 64, Duration::from_millis(16))
    });

    assert!(
        toggles_after_refocus >= 1,
        "BUG 2 (blink frozen after window blur→refocus): a `UiEvent::FocusGained` \
         to the still-focused caret-bearing field must RE-ARM the blink. Observed \
         {toggles_after_refocus} caret toggles in ~1 s after refocus — the blink \
         is frozen because `dispatch_event_inner` has a FocusLost arm (disarm) \
         but NO FocusGained arm (re-arm), and the focus-identity handler does not \
         fire on a same-widget blur→refocus cycle. Fix: add a FocusGained \
         dispatch arm that re-arms the blink for the still-focused field.",
    );
}
