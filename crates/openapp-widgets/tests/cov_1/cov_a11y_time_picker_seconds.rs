//! **a11y coverage (Wave 3) — `TimePicker`'s seconds-enabled value read-out.**
//!
//! `TimePicker::accessibility()` (time_picker.rs:576) formats the published
//! node's `value` two ways: `HH:MM` when `!show_seconds` (the covered arm) and
//! `HH:MM:SS` when the seconds segment is shown (the DARK arm,
//! time_picker.rs:602). This pins the seconds arm through the REAL publish
//! path — a `.seconds(true)` picker surfaces a node whose spoken `value`
//! carries the seconds field — and proves the read-out is LIVE by flipping the
//! bound `Signal<Time>` and re-publishing. A sibling H/M picker is the
//! negative control (no seconds field). The out-of-range seed is
//! canonicalized on read (`normalized()`), so the spoken value stays in range.
//!
//! Band-aid-immune: asserts the translated `accesskit::Node.value()` in the
//! published tree. AP#18: reverting the `self.show_seconds` branch to always
//! emit `HH:MM` REDs the seconds assertions; reverting `self.value.peek()`
//! (the seed read) freezes the value and REDs the flip.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{column, time_picker, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 400.0,
    height: 320.0,
};

/// The `value` of the published node named `name`, if any (the TimePicker
/// publishes a `GenericContainer` with its label as the name).
fn named_value(update: &accesskit::TreeUpdate, name: &str) -> Option<String> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name))
        .and_then(|(_, n)| n.value().map(str::to_string))
}

/// Mount a runtime whose root is built (session-only, phase7.3) inside
/// `scope_run` by `build`, then run one tick/layout/paint cycle.
fn mount(win: u64, build: impl FnOnce() -> openapp_widgets::Column) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
    let root = runtime.scope_run(build);
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
    runtime
}

/// Re-run a tick/layout/paint cycle so a signal write re-publishes.
fn repaint(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
}

#[test]
fn seconds_picker_publishes_hh_mm_ss_and_tracks_the_bound_signal() {
    on_main(|| {
        SignalScope::new().run(|| {
            let value = Signal::new(Time::from_hms(9, 5, 3));
            let mut runtime = mount(0xC0_20, || {
                column().child(
                    time_picker(value.clone())
                        .seconds(true)
                        .accessibility_label("Alarm"),
                )
            });

            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                named_value(&update, "Alarm").as_deref(),
                // As the default locale (en-US) writes it.
                Some("9:05:03\u{202F}AM"),
                "a seconds-enabled TimePicker must speak the HH:MM:SS value"
            );

            // Flip the bound signal — a hardcoded read-out cannot track this.
            value.set(Time::from_hms(23, 59, 7));
            repaint(&mut runtime);
            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                named_value(&update, "Alarm").as_deref(),
                // As the default locale (en-US) writes it.
                Some("11:59:07\u{202F}PM"),
                "the seconds read-out must track the bound Signal<Time>"
            );
        });
    });
}

/// Negative control: without `.seconds(true)` the value is `HH:MM` — the
/// seconds field is absent even when the bound Time carries a non-zero second.
#[test]
fn no_seconds_picker_publishes_hh_mm_only() {
    on_main(|| {
        SignalScope::new().run(|| {
            // Non-zero second (42) that must NOT appear in the read-out.
            let value = Signal::new(Time::from_hms(9, 5, 42));
            let runtime = mount(0xC0_22, || {
                column().child(time_picker(value).accessibility_label("Start"))
            });

            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                named_value(&update, "Start").as_deref(),
                // As the default locale (en-US) writes it.
                Some("9:05\u{202F}AM"),
                "a H/M TimePicker publishes HH:MM only (seconds field omitted)"
            );
        });
    });
}
