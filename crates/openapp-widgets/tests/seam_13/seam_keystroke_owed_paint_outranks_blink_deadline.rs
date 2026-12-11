//! **Typing-perf #1 — a keystroke's owed paint must outrank the armed
//! caret-blink deadline in `WidgetApp::about_to_wait`.**
//!
//! ## What this pins (the bug)
//!
//! Typing into a FOCUSED `TextField` must produce a frame PER KEYSTROKE.
//! Today it does not: a focused field keeps the 500 ms caret-blink interval
//! permanently armed, so `about_to_wait`'s deadline accumulator always yields
//! a future `earliest = Some(blink_deadline)`. The deadline arm
//! (`Some(t) => NextWake::At(t)`) returns BEFORE the owed-paint check (which
//! lives only in the `None` arm), so a keystroke's genuinely-owed frame is
//! deferred to the next blink tick — the user sees typed characters appear in
//! ~2/sec clumps ("sticky typing").
//!
//! `NextWake::At(t)` maps to `winit::ControlFlow::WaitUntil(t)` and the
//! platform fans `request_redraw` ONLY for `NextWake::Soon`
//! (`map_next_wake_to_control_flow` + the `matches!(wake, Soon)` redraw
//! fan-out gate, `openapp-platform/src/app.rs`), so the keystroke's frame is
//! NOT scheduled until the blink deadline elapses.
//!
//! ## Why this witness is RED on the pre-fix tree
//!
//! 1. Build the real `WidgetApp` (a `column` with a `text` label + a
//!    `text_field`).
//! 2. FOCUS the field with a REAL synthesized click (MouseDown + MouseUp on
//!    the field centre). The focus-gain ARMS the 500 ms blink interval — this
//!    is ESSENTIAL: an UNfocused field has `earliest == None` and would route
//!    a keystroke through the `None`-arm owed-paint check, falsely passing.
//! 3. Dispatch ONE `UiEvent::TextInput` with NO following `tick()` /
//!    `dispatch_and_tick` (those call `App::draw`, which paints + clears the
//!    `caret_needs_redraw` / dirty bits and would mask the deferral).
//! 4. PRECONDITION (GREEN today): the edit path correctly owes a frame —
//!    `App::window_needs_redraw(MAIN)` is `true`. This proves the witness
//!    isolates the WAKE-DECISION inversion, NOT a missing edit-wake.
//! 5. LOAD-BEARING (RED today, GREEN after fix): `about_to_wait()` returns
//!    `NextWake::Soon`. Pre-fix it returns `NextWake::At(blink_deadline)`.
//!
//! ## What GREEN means (after the fix)
//!
//! In the `Some(t)` arm, a genuinely-owed non-animation paint now OUTRANKS
//! the future blink deadline: `about_to_wait` returns `Soon` so the platform
//! schedules the keystroke's frame immediately, while still arming `At(t)`
//! for the pure-blink (no-owed-paint) idle case.
//!
//! ## DO NOT WEAKEN
//!
//! Do not relax the load-bearing assertion to admit `At` / `Idle`,
//! `#[ignore]` it, or focus the field through a hand-rolled focus poke. The
//! focus MUST be a real synthesized click (so the production focus→arm path
//! is exercised, arming the blink that creates the deferral) and the
//! keystroke MUST NOT be followed by a tick (a tick would draw + clear the
//! owed-paint bits, masking the bug).

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, Modifiers, MouseButton, NextWake, WindowId};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom; see the sibling
//    `behav_caret_blink_2hz_when_focused.rs`). Every body runs on a singleton
//    main-thread worker so the `openapp_signals::SignalRuntime`
//    `assert_main_thread` guard passes (the shared-thread flake task_7cb0d392).

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

#[test]
fn keystroke_owed_paint_outranks_armed_blink_deadline_returns_soon() {
    let (precondition_owed, nw) = on_main(|| {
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
        // Settle: populate layout, widget ids, the focus tab-ring, caches.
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

        // FOCUS via a real click → arms the 500 ms blink interval (the
        // deferral-creating precondition). The trailing tick inside
        // `click_focus` draws + clears the focus frame's dirty/caret bits.
        let _ = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let snap = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .bounds_snapshot_for_test();
            let rect = snap
                .iter()
                .find(|(i, _)| *i == field_id)
                .map(|(_, r)| *r)
                .expect("field must be laid out");
            let native = h.widget_bounds(field_id).expect("field native bounds");
            let c = openapp_geo::space::Point::new(
                native.origin.x + native.size.width / 2.0,
                native.origin.y + native.size.height / 2.0,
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

        // Sanity: the field is actually focused (so the blink is armed).
        let focused = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .focused_caret_visible_for_test();
        assert!(
            focused.is_some(),
            "the click must focus the text field (so the 500 ms blink interval \
             is armed and `about_to_wait`'s deadline accumulator yields a \
             future `Some(blink_deadline)`); got {focused:?}"
        );

        // ── THE KEYSTROKE. Dispatch ONE TextInput with NO trailing tick: the
        //    edit path writes the paint-subscribed `version` Signal AND sets
        //    the window-scoped `caret_needs_redraw`, so a frame is genuinely
        //    owed — but `App::draw` has NOT run, so those owed-paint bits are
        //    still live for the wake decision below.
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "x".to_string(),
            }
            .build(),
        );

        // PRECONDITION (GREEN today): the framework KNOWS a frame is owed.
        let owed = h.app().window_needs_redraw(WindowId::MAIN);

        // LOAD-BEARING: the wake decision. Pre-fix this returns
        // `At(blink_deadline)`; post-fix it must return `Soon`.
        let nw = h.app_mut().about_to_wait();
        (owed, nw)
    });

    // PRECONDITION: prove the witness isolates the wake-decision inversion,
    // not a missing edit-wake. A keystroke into a focused field genuinely owes
    // a frame — `window_needs_redraw(MAIN)` must already be true today.
    assert!(
        precondition_owed,
        "PRECONDITION FAILURE: a keystroke into a focused TextField must make \
         `window_needs_redraw(MAIN)` report `true` (the edit writes the \
         paint-subscribed `version` Signal AND sets `caret_needs_redraw`). If \
         this fails the witness is mis-built — it would not be isolating the \
         `about_to_wait` wake-decision precedence inversion. Got `false`."
    );

    // LOAD-BEARING (RED pre-fix: `At(blink_deadline)`; GREEN post-fix: `Soon`).
    assert!(
        matches!(nw, NextWake::Soon),
        "TYPING-PERF BUG #1: a keystroke that genuinely owes a frame \
         (`window_needs_redraw(MAIN) == true`) into a FOCUSED field must make \
         `WidgetApp::about_to_wait` return `NextWake::Soon` so the platform \
         schedules the frame THIS vsync. Got {nw:?}. Pre-fix the armed 500 ms \
         caret-blink interval makes the deadline accumulator yield \
         `earliest = Some(blink_deadline)`, and the `Some(t) => At(t)` arm \
         returns BEFORE the owed-paint check (which lives only in the `None` \
         arm) — so the keystroke's owed frame is deferred to the next blink \
         tick (the ~2/sec 'sticky typing'). `At(t)` maps to `WaitUntil(t)`, \
         which the platform does NOT pair with a `request_redraw` fan-out \
         (only `Soon` is). The fix: in the `Some(t)` arm a genuinely-owed \
         non-animation paint must outrank the future blink deadline."
    );
}
