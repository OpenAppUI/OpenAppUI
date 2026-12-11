//! **a11y coverage (Wave 3) — `BadgedWidget` delegates its AX node to the
//! wrapped inner widget.**
//!
//! `BadgedWidget::accessibility()` (badge.rs:945) publishes the INNER widget's
//! accessibility node verbatim — the badge overlay is decorative and adds no
//! node of its own (`self.inner.as_ref().and_then(|w| w.accessibility())`).
//! This delegate arm is live exactly while the wrapper still holds its inner as
//! a value box — the phase7.3 pending / in-funnel path (`paint_build`
//! → `adopt_at_construction` returns `Err(inner)` → `self.inner = Some(..)`),
//! before the arena drain re-parents the inner as a first-class child. This
//! pins that arm: a badge wrapping a NAMED inner column re-publishes the
//! inner's `Generic`/"Inbox" node through the wrapper; a badge wrapping an
//! a11y-transparent inner (a plain column) delegates its `None`.
//!
//! Band-aid-immune: asserts the translated `accesskit::Node` role/label via
//! `openapp_a11y::ax_node_to_accesskit`. AP#18: changing badge.rs:947 to emit
//! the badge's own node (or `None` unconditionally) REDs the delegate arm.

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;
use openapp_signals::SignalScope;
use openapp_widget::build_arena::paint_build;
use openapp_widget::Widget;
use openapp_widgets::{column, text, Badge, BadgedWidget, WidgetBadge};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[test]
fn badge_wrapper_republishes_the_inner_widgets_node() {
    on_main(|| {
        SignalScope::new().run(|| {
            // A NAMED inner text carries a Paragraph/"Inbox" node (named from
            // its content); wrapping it in a count badge must surface THAT node
            // through the wrapper. Build under the pending session so the
            // wrapper HOLDS the inner as a value box (`self.inner = Some(..)`) —
            // the delegate arm. A declared name is folded into the PUBLISHED
            // node only, and this witness reads the pre-drain delegate
            // directly, so the inner names itself.
            let badged: BadgedWidget = paint_build(|| text("Inbox").badge(Badge::count(5)));
            let node = <BadgedWidget as Widget>::accessibility(&badged)
                .expect("the wrapper delegates to the named inner's Some(node)");
            assert_eq!(node.role, AxRole::Paragraph);
            let ak = ax_node_to_accesskit(&node);
            assert_eq!(
                ak.label(),
                Some("Inbox"),
                "the BadgedWidget must publish the INNER widget's node verbatim, not a \
                 badge node of its own"
            );
        });
    });
}

/// An a11y-transparent inner (a plain, unnamed column → `None`) delegates its
/// `None` — the decorative badge adds no node, so the wrapper stays silent.
#[test]
fn badge_wrapper_over_transparent_inner_stays_silent() {
    on_main(|| {
        SignalScope::new().run(|| {
            let badged: BadgedWidget = paint_build(|| column().badge(Badge::dot()));
            assert!(
                <BadgedWidget as Widget>::accessibility(&badged).is_none(),
                "wrapping an a11y-transparent inner must not conjure a badge node — the \
                 decorative overlay is AT-invisible"
            );
        });
    });
}
