//! **P3.7.6 — TextArea × Reactivity Matrix-1 closure (T3).**
//!
//! Direct content-signal-driven repaint witness for TextArea — not the
//! caret-install-level coverage credited by audit footnote `[45]`.
//! Matrix 1 row `TextArea × Reactivity` was `◐ 1 [45]` pre-Phase-3.7:
//! the existing caret-blink driver test
//! (`seam_caret_blink_driver_wires_through_caret_install.rs`) pinned
//! reactivity at the caret-install level only, not at the content-
//! mutation level. P3.7.6 lifts this to `✓` by pinning content-mutation-
//! driven Signal propagation through the TextArea observation bundle.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! Production state on main HEAD: `TextArea::publish_observation` (per
//! `text_area.rs:366-384`) writes the bound model's current `text` +
//! `length` + `caret_snapshot` to the `Rc<TextAreaObservationCell>`
//! Signal bundle on every mutation path
//! (`handle_text_input`, Backspace, Enter, paste, undo, etc.). The
//! handle's `text_signal()` reads from the same Signal cell.
//!
//! The mechanism witness here pins the
//! handle-`.set_text(...)` → `publish_observation` → `text_signal.get()`
//! propagation edge at the TextArea-widget level (NOT the caret-install
//! level per [45]). Design intent matches production exactly →
//! GREEN-on-landing per Phase 3.7 D1 BINDING.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `text_area.rs::publish_observation` to drop the
//!   `self.observation.text.set(text)` line → the post-mutation
//!   `text_signal.get()` returns the seeded (pre-mutation) value →
//!   test panics on the post-mutation `assert_eq!`.
//! - Revert `TextAreaHandle::set_text` to not invoke the
//!   widget-side mutation that triggers `publish_observation` → the
//!   length signal stays at the seeded value → the length-assertion
//!   panics.
//!
//! The 3 mutation assertions (text + length post-set_text, post-clear)
//! are all individually load-bearing.

#![forbid(unsafe_code)]

use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widgets::text_area;

// Singleton-worker harness — mirrors text_field_observation.rs.

use openapp_widgets_testkit::on_main;

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=TextArea content-mutation through TextAreaHandle::set_text triggers publish_observation which writes the new text to the shared observation Signal cell — Signal observers (text_signal / length_signal) read the updated value within 1 SignalRuntime::flush tick — content reactivity at the TextArea widget level (NOT caret-install level per audit footnote [45]) — per crates/openapp-widgets/src/text_area.rs:366-384
#[test]
fn text_area_content_handle_set_text_propagates_to_text_signal_within_1_flush() {
    on_main(|| {
        // Seed the model so the seeded length is non-zero — makes the
        // post-clear assertion load-bearing (proves length really did
        // change vs the trivially-zero starting state).
        let model = EditHistory::new(openapp_text::GapBuffer::from("seed".to_string()));
        let builder = text_area(model);
        let handle = builder.handle();
        let _widget = builder.build();

        let text_sig = handle.text_signal();
        let length_sig = handle.length_signal();

        // Seeded values match the model's initial content. `peek` reads
        // without subscribing the test caller; both Signals reflect the
        // observation bundle's `TextAreaObservationCell::new(initial_text,
        // initial_length)` seeding (per `text_area.rs:197-207`).
        assert_eq!(
            text_sig.peek(),
            "seed",
            "P3.7.6 — pre-mutation: text_signal carries the seeded model content"
        );
        assert_eq!(
            length_sig.peek(),
            4,
            "P3.7.6 — pre-mutation: length_signal carries the seeded model length"
        );

        // Drive a multi-line mutation through the handle. This routes
        // through `TextAreaHandle::set_text` → widget-side
        // `replace(0..length, ...)` → `publish_observation` (per
        // `text_area.rs:366-384`) which writes the new text + length
        // into the observation Signal cell.
        handle.set_text("first line\nsecond line");
        SignalRuntime::flush();
        assert_eq!(
            text_sig.get(),
            "first line\nsecond line",
            "P3.7.6 — post-handle-set_text: text_signal reflects the \
             new multi-line content within 1 SignalRuntime::flush tick. \
             This pins content reactivity at the TextArea-widget level \
             (NOT the caret-install level per audit footnote [45])."
        );
        assert_eq!(
            length_sig.get(),
            22, // "first line\nsecond line" = 22 bytes
            "P3.7.6 — post-handle-set_text: length_signal reflects the \
             new byte count"
        );

        // Clear → empty. Tests the inverse-direction propagation.
        handle.clear();
        SignalRuntime::flush();
        assert_eq!(
            text_sig.get(),
            "",
            "P3.7.6 — post-handle-clear: text_signal reflects the \
             cleared content"
        );
        assert_eq!(
            length_sig.get(),
            0,
            "P3.7.6 — post-handle-clear: length_signal reflects 0 bytes"
        );
    });
}
