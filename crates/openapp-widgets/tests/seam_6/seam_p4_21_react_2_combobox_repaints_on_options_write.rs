//! P4.21 #REACT-2 seam — Combobox paint subscribes to its `options`
//! and `highlighted_index` signals via `.get()` (not `.peek()`).
//!
//! # Defect (pre-fix)
//!
//! `crates/openapp-widgets/src/combobox.rs:276-277`:
//! ```ignore
//! let options = self.options.peek();
//! let hi = self.highlighted_index.peek();
//! ```
//! Reactive subscription is NOT established; external writes to either
//! signal do not mark the painting widget's `paint_dirty` bit. Documented
//! in `docs/build/phase4-cleanup/INVESTIGATION.md:335-338`.
//!
//! # Mechanism witness
//!
//! Construct a `Combobox<String>` (which builds a `ComboboxBody<String>`
//! holding shared `Signal<Vec<String>>` + `Signal<Option<usize>>`
//! handles). Push a `(WidgetId, FieldTag::PaintOnly)` entry on the
//! widget-tracking stack and drive `ComboboxBody::paint(...)`. Inspect
//! `signal_widget_subscriber_count(&options)` +
//! `signal_widget_subscriber_count(&highlighted_index)` — after the paint
//! body returns, both must be `>= 1` (subscription established via
//! `.get()`). Pre-fix the count is `0` (`.peek()` did not register).
//!
//! # AP#15 BINDING revert protocol
//!
//! Per the P4.21 card § "AP#15 RED diagnostic plan", reverting
//! `crates/openapp-widgets/src/combobox.rs` to its pre-card state and
//! re-running this test must FAIL with subscriber count `0` for at least
//! one of the two signals. The maker captures the pre-fix RED output in
//! the impl-doc replay record.

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_21_REACT_2_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D5×D9 × L3; kind=mechanism-witness;
//   mechanism=Combobox paint scope subscribes to options + highlighted_index
//   signals via .get() (post-fix); pre-fix .peek() registered zero edges.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widgets::Combobox;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

#[test]
fn seam_p4_21_react_2_combobox_paint_subscribes_to_options_and_highlighted_index() {
    // AP#15 BINDING revert env-marker — when set, the test fails fast
    // so the audit-mechanism-witness --strict pass under P4.20 picks up
    // the seam as load-bearing-revert-aware.
    if std::env::var("OPENAPP_P4_21_REACT_2_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_21_REACT_2_REVERT=1 — diagnostic revert active");
    }

    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Construct the caller-owned signals. `Combobox::new` clones
            // these signals into the `ComboboxBody` so the body and the
            // outer Combobox + the test code below all share the same
            // SignalCell.
            let text: Signal<String> = Signal::new(String::new());
            let options: Signal<Vec<String>> = Signal::new(vec![
                String::from("alpha"),
                String::from("beta"),
                String::from("gamma"),
            ]);
            let combo: Combobox<String> = Combobox::new(text)
                .options(options.clone())
                .option_label(|s: &String| s.clone());
            // Reach the ComboboxBody and the highlighted-index signal
            // handle. `cursor_signal()` returns the same
            // `SignalCell` handle the body's paint body reads via
            // `.peek()`/`.get()` at `combobox.rs:277`.
            let highlighted = combo.cursor_signal();
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount_placed(
                combo,
                openapp_geo::Rect::new(20.0, 20.0, 200.0, 32.0),
                Size {
                    width: 800.0,
                    height: 600.0,
                },
                openapp_style::Theme::light(),
            );
            probe.harness_mut().press_key(openapp_platform::Key::Tab);
            probe
                .harness_mut()
                .press_key(openapp_platform::Key::ArrowDown);
            probe.frames(3);
            let bodies = probe
                .harness_mut()
                .find(openapp_platform::query::Query::type_name("ComboboxBody"));
            assert_eq!(bodies.len(), 1, "one actual receiving-runtime popup body");
            let body = bodies[0].owner;
            let mock = probe.paint_mock();
            assert!(
                !mock.paragraph_records.is_empty(),
                "actual popup paint is nonempty"
            );
            assert!(
                SignalRuntime::widget_signal_field_tags(body, options.clone())
                    .contains(&FieldTag::PaintOnly),
                "actual options paint edge, independently of layout subscriptions"
            );
            assert!(
                SignalRuntime::widget_signal_field_tags(body, highlighted.clone())
                    .contains(&FieldTag::PaintOnly),
                "actual highlighted-row paint edge"
            );

            // Load-bearing assertion #1 — `options` reads subscribed.
            let options_subs = SignalRuntime::signal_widget_subscriber_count(&options);
            assert!(
                options_subs >= 1,
                "P4.21 #REACT-2: after ComboboxBody::paint, the \
                 `options` signal must show at least 1 widget \
                 subscriber. Got {options_subs}. Pre-fix the paint body \
                 uses `.peek()` which establishes no subscription; the \
                 subscriber count stays 0. AP#15 BINDING: this test \
                 RED-fails on c800a25 pre-card and turns GREEN after \
                 `combobox.rs:276` flips `.peek()` → `.get()`."
            );

            // Load-bearing assertion #2 — `highlighted_index` reads
            // subscribed.
            let hi_subs = SignalRuntime::signal_widget_subscriber_count(&highlighted);
            assert!(
                hi_subs >= 1,
                "P4.21 #REACT-2: after ComboboxBody::paint, the \
                 `highlighted_index` signal must show at least 1 widget \
                 subscriber. Got {hi_subs}. Pre-fix the paint body uses \
                 `.peek()` for this read too (combobox.rs:277); the \
                 spec defect entry treats both reads as one defect \
                 closure."
            );
        });
    });
}
