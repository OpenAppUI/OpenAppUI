//! **a11y-airtight (widget-role-state) — DateTimePicker composite VALUE.**
//!
//! The composite is a `Generic` group; its two halves carry their own roles,
//! but the group node itself published `value: None` — so an AT that landed on
//! the group announced an EMPTY control. This witness pins that the group node
//! carries the COMBINED date+time as its `value` (an unambiguous
//! `YYYY-MM-DD HH:MM` summary), reactively reflecting the bound signal, and
//! that the value survives translation into the real `accesskit::Node`.
//!
//! AP#18: reverting `DateTimePicker::accessibility`'s `value` back to `None`
//! re-REDs.

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{date_time_picker, CalendarDate, DateTime, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[test]
fn composite_node_publishes_combined_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dt = DateTime::new(
                CalendarDate::from_ymd(2026, 4, 15),
                Time::from_hms(9, 30, 0),
            );
            let sig = Signal::<DateTime>::new(dt);
            let dtp = openapp_widget::build_arena::paint_build(|| date_time_picker(sig));

            let node = <_ as Widget>::accessibility(&dtp)
                .expect("the composite always publishes its Generic group node");
            assert_eq!(
                node.role,
                AxRole::Generic,
                "the composite stays a Generic group (the halves carry their own roles)"
            );
            assert_eq!(
                node.value.as_deref(),
                // `format_date_time` for the default locale (en-US).
                Some("Apr 15, 2026, 9:30\u{202F}AM"),
                "the group node must announce the COMBINED date+time as its value \
                 (not an empty control) — AP#18: reverting value to None re-REDs."
            );
        });
    });
}

#[test]
fn composite_value_tracks_the_bound_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::<DateTime>::new(DateTime::new(
                CalendarDate::from_ymd(2026, 4, 15),
                Time::from_hms(9, 30, 0),
            ));
            let dtp = openapp_widget::build_arena::paint_build(|| date_time_picker(sig.clone()));

            // A programmatic write to the bound source of truth ...
            sig.set(DateTime::new(
                CalendarDate::from_ymd(1999, 12, 31),
                Time::from_hms(23, 59, 5),
            ));
            // ... is reflected in the freshly-read composite value.
            let node = <_ as Widget>::accessibility(&dtp).expect("group node");
            assert_eq!(
                node.value.as_deref(),
                // As the default locale (en-US) writes it.
                Some("Dec 31, 1999, 11:59\u{202F}PM"),
                "the composite value must reflect the bound signal's current value"
            );
        });
    });
}

#[test]
fn composite_value_survives_translation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::<DateTime>::new(DateTime::new(
                CalendarDate::from_ymd(2026, 4, 15),
                Time::from_hms(9, 30, 0),
            ));
            let dtp = openapp_widget::build_arena::paint_build(|| date_time_picker(sig));
            let node = <_ as Widget>::accessibility(&dtp).expect("group node");
            let ak = ax_node_to_accesskit(&node);
            assert_eq!(
                ak.value(),
                // `format_date_time` for the default locale (en-US).
                Some("Apr 15, 2026, 9:30\u{202F}AM"),
                "the combined value must survive translation into the accesskit Node"
            );
        });
    });
}
