//! Card `w5-187` — a frame report names WHY the window still owes a frame.
//!
//! `tick_until_idle` used to fail with "needs_redraw true" and nothing else;
//! the producer behind three exhausted grid budgets took a bisect to find. The
//! report's `owes` ([`openapp_platform::FrameDebt`]) carries one field per arm
//! of `window_needs_redraw` plus the thread's `Soon` gate.
//!
//! 1. Lockstep: on every frame of an ordinary session (mount, click, typing,
//!    settling) `owes.window_owes()` IS `window_needs_redraw` — the debt can
//!    neither invent an arm nor drop one.
//! 2. A paint owed by an owner no window serves is named: its token is in
//!    `paint_owners` with the gate up, and `tick_until_idle`'s panic quotes it.

use std::panic::AssertUnwindSafe;

use openapp_geo::Size;
use openapp_platform::App;
use openapp_signals::SignalRuntime;
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widgets::{column, text, text_field};

use crate::common;
use common::on_main;

const SIZE: Size = Size {
    width: 320.0,
    height: 140.0,
};
const NOBODY: u64 = 0x5187_00DE;

fn assert_lockstep(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    step: &str,
) {
    let main = h.window_id();
    let owes = h.last_frame().expect("a frame was reported").owes;
    assert_eq!(
        owes.window_owes(),
        h.app().window_needs_redraw(main),
        "{step}: the frame debt {owes:?} disagrees with window_needs_redraw"
    );
}

#[test]
fn the_frame_debt_answers_window_needs_redraw_arm_for_arm() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "ab".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let mut h = common::mount(SIZE, move || column().child(text("label")).child(field));
        let field_id = handle.widget_id().expect("the field minted a WidgetId");

        h.click(field_id);
        assert_lockstep(&mut h, "click");
        for (i, ch) in ["c", "d", "e"].into_iter().enumerate() {
            h.type_str(ch);
            assert_lockstep(&mut h, &format!("keystroke {i}"));
            for f in 0..3 {
                let _ = h.tick();
                assert_lockstep(&mut h, &format!("keystroke {i}, frame {f}"));
            }
        }
        // Settled: nothing owed and the report says so field by field.
        let owes = h.last_frame().expect("a frame was reported").owes;
        assert!(
            !owes.window_owes(),
            "a settled field owes nothing; got {owes:?}"
        );
    });
}

#[test]
fn a_paint_owed_by_an_owner_no_window_serves_is_named() {
    on_main(|| {
        let mut h = common::mount(SIZE, || column().child(text("label")));
        SignalRuntime::mark_pending_paint_for(NOBODY);
        let _ = h.tick();
        let owes = h.last_frame().expect("a frame was reported").owes;
        assert!(
            owes.paint_owners.contains(&NOBODY) && owes.paint_gate && owes.pending_work,
            "the debt names the owner holding the gate up; got {owes:?}"
        );

        let panic = std::panic::catch_unwind(AssertUnwindSafe(|| h.tick_until_idle()))
            .expect_err("a paint nobody pays off keeps MAIN owing frames");
        let message = panic.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(
            message.contains("paint_owners: [") && message.contains(&NOBODY.to_string()),
            "tick_until_idle's panic names the owner; got: {message}"
        );
        // Leave the shared test thread clean (the window-agnostic flush drains
        // every attribution).
        SignalRuntime::flush();
    });
}
