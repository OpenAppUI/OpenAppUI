//! SPEC-SURFACE WITNESS 3 — `FieldTag::AccessibilityOnly` is a first-class
//! edge in the widget-subscription index (field_tag.rs:87; the THIRD
//! variant added by P4.11.18a).
//!
//! The existing `seam_graph_subscribe_widget_idempotent_on_full_tuple.rs`
//! exercises only `LayoutAffecting` / `PaintOnly`. NOTHING witnesses that
//! the third variant survives a `subscribe_widget` → `widget_signal_field_tags`
//! round-trip as a DISTINCT edge. This pins it:
//!
//!   - `subscribe_widget(W, S, AccessibilityOnly)` makes
//!     `widget_signal_field_tags(W, S)` contain `AccessibilityOnly`.
//!   - It is distinct from the other two: registering all THREE tags for
//!     one (W, S) yields THREE edges (`widget_subscription_count == 3`) and
//!     `widget_signal_field_tags` returns exactly the three-element set.
//!   - The signal-side `signal_widget_subscriber_count` stays 1 (the widget
//!     appears once on the signal side regardless of tag count — the
//!     asymmetric-column shape per P3.6 Decision 2).
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL `Vec<FieldTag>`
//! returned by `widget_signal_field_tags` (which reads the actual
//! `Graph::widget_to_signals` storage, runtime.rs:588-606) collected into a
//! `HashSet<FieldTag>` — real graph state, not a bool/return proxy. The
//! third variant must be observably PRESENT and the membership/cardinality
//! cannot be faked without genuinely storing the edge.
//!
//! Multi-`#[test]` binary: bodies route through the singleton `on_main`
//! worker. Run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A single `(W, S, AccessibilityOnly)` registration round-trips: the tag
/// is observably present in `widget_signal_field_tags(W, S)`.
#[test]
fn accessibility_only_edge_round_trips() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            let w = WidgetId::from_raw(NonZeroU64::new(0xA11A_0001).unwrap());

            SignalRuntime::subscribe_widget(w, &s, FieldTag::AccessibilityOnly);

            let tags: Vec<FieldTag> = SignalRuntime::widget_signal_field_tags(w, &s);
            assert_eq!(
                tags,
                vec![FieldTag::AccessibilityOnly],
                "a single (W,S,AccessibilityOnly) registration must round-trip \
                 as exactly that tag in widget_signal_field_tags (the third \
                 FieldTag variant, field_tag.rs:87, is a first-class edge)."
            );
            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                1,
                "one AccessibilityOnly edge = one widget-side edge."
            );
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "signal-side count is 1 — W appears once regardless of tag."
            );
        });
    });
}

/// All THREE FieldTag variants are distinct edges on one (W, S): three
/// edges, and `widget_signal_field_tags` returns exactly the three-element
/// set including `AccessibilityOnly`.
#[test]
fn all_three_tags_are_distinct_edges() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            let w = WidgetId::from_raw(NonZeroU64::new(0xA11A_0002).unwrap());

            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
            SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(w, &s, FieldTag::AccessibilityOnly);

            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                3,
                "three DISTINCT tags on one (W,S) must produce THREE distinct \
                 edges (full-tuple dedup keys on the tag, graph.rs subscribe \
                 dedup). AccessibilityOnly must not be silently merged with \
                 the other two."
            );

            let tags: HashSet<FieldTag> = SignalRuntime::widget_signal_field_tags(w, &s)
                .into_iter()
                .collect();
            let expected: HashSet<FieldTag> = [
                FieldTag::PaintOnly,
                FieldTag::LayoutAffecting,
                FieldTag::AccessibilityOnly,
            ]
            .into_iter()
            .collect();
            assert_eq!(
                tags, expected,
                "widget_signal_field_tags must return exactly the three \
                 distinct variants, AccessibilityOnly included (real \
                 Graph::widget_to_signals state, runtime.rs:588-606)."
            );

            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "signal-side count STILL 1 — W appears once regardless of how \
                 many tags it carries (asymmetric column, P3.6 Decision 2)."
            );
        });
    });
}
