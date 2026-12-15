//! SA34 — boundary test: click on Button with Text sibling correctly increments counter
//!
//! Reproduces the production counter app's body shape:
//!   `column().child(text(derived(...))).child(button(...))`
//!
//! User reported in manual smoke (post-SA32 layout fix): the Increment
//! button RENDERS correctly but clicks don't increment the counter. The
//! existing phase1_counter_e2e ship-gate uses only `column().child(button)`
//! (text widget deliberately omitted with a Phase-3 deferral comment),
//! so the sibling configuration was never tested.
//!
//! This test asserts the production-counter click path works end-to-end
//! when Text + Button are both in the column.
//!
//! Per anti-pattern #9 (BINDING — STAFF_GUIDE): seam test for
//! Click → hit_test → Button.handle → on_click → Signal::update.

use openapp::*;

#[test]
fn click_on_button_with_text_sibling_increments_counter() {
    // Auto-scope: Phase 1.5 (P1.5.3) lazily binds Signal::new to a
    // thread-local default scope. No explicit SignalScope::run wrapper
    // needed for either Signal construction or .update().
    let count = Signal::new(0_i32);

    // EXACT production counter body shape:
    //   column().child(text(derived(...))).child(button(...))
    let display = derived({
        let count = count.clone();
        move || format!("Count: {}", count.get())
    });
    let count_for_click = count.clone();
    let body = || {
        WidgetApp::root(column().child(text(display)).child({
            let __w = button("Increment");
            __w.clicked()
                .listen(move |_| count_for_click.update(|c| *c += 1));
            __w
        }))
    };

    let app = WidgetApp::new_once(body);

    // Click position: aim well inside the button's expected bounds.
    // After SA32 layout fix, with text height ≈ 14 and button height
    // ≈ 30, button bounds are approximately y=14 to y=44. Click at
    // (50, 30) is squarely in the middle of the button's vertical
    // extent and well within its horizontal extent.
    let click_pos = openapp::Point::new(50.0, 30.0);

    // Build the synthetic event sequence: warmup ticks (no events) so
    // layout populates bounds, then MouseDown + MouseUp for one click.
    // The phase1_counter_e2e harness uses the same warmup pattern.
    let events = vec![
        openapp_platform::input_recipe::MouseDown {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
        openapp_platform::input_recipe::MouseUp {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    ];

    // Run 5 ticks: 2 warmup (no events; layout populates bounds) +
    // MouseDown + MouseUp + 1 settle.
    openapp_platform::run_synthetic::run_synthetic(
        app,
        WindowConfig::default().size(openapp::Size {
            width: 320.0,
            height: 200.0,
        }),
        events,
        5,
    )
    .expect("run_synthetic should not error");

    let final_count = count.get();

    assert_eq!(
        final_count, 1,
        "EXPECTED: click on button at (50, 30) — within the button's bounds \
         (y≈14-44) post-SA32 layout — should fire on_click and increment count to 1. \
         ACTUAL: count = {final_count}. \
         Diagnosis tree: count=0 means hit-test or dispatch broken (button bounds \
         not populated, OR bounds populated at wrong rect, OR hit-test doesn't \
         recurse into Column's children, OR Button.handle didn't fire on_click). \
         count>1 means double-fire. \
         Production reach: this is the canonical `examples/counter` body shape; \
         user manual smoke reported clicks don't work post-SA32."
    );
}
