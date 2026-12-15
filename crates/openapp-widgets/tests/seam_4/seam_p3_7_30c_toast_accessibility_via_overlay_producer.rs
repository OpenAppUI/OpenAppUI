//! P3.7.30c-C: the Toast × AX integration contract through the ordinary tree.
//! w4-07 retains the two Alert labels and Polite live-region assertions while
//! retiring the separate overlay producer. A real empty consumer activates,
//! two queue pushes create real keyed children, and the next production frame
//! must deliver their nodes through the adapter. No direct snapshot or manual
//! dirty-set priming supplies the tested update.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::consumer_apply::ConsumerHarness;
use common::on_main;
use openapp_widgets::{Toast, ToastQueue};
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use toast_fixture::{AxDriver, ToastFixture};

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Toast; kind=mechanism-witness; mechanism=ordinary ToastPill Widget::accessibility through reactive rebuild, production frame publisher and adapter delivery
#[test]
fn toast_overlay_producer_publishes_alert_nodes_into_accesskit_tree_update() {
    on_main(|| {
        let queue = ToastQueue::new();
        let size = openapp_geo::Size {
            width: 800.0,
            height: 600.0,
        };
        let mounted = ToastFixture::new(
            queue.clone(),
            openapp_geo::Rect {
                origin: openapp_geo::Point::ZERO,
                size,
            },
            &openapp_style::Theme::light(),
        );
        let mut driver = AxDriver::new(mounted.app, size);
        let activation = driver.activate();
        assert!(
            !activation
                .nodes
                .iter()
                .any(|(_, node)| node.role() == accesskit::Role::Alert),
            "the actual activation baseline must contain no Toast alerts"
        );
        let mut consumer = ConsumerHarness::seed(activation);
        // Real queue changes take the mounted ForEach rebuild → dirty AX →
        // adapter path. The initial consumer receives only delivered frames.
        queue.push(Toast::info("Saved"));
        queue.push(Toast::warning("Disk almost full"));
        let update = driver.incremental();
        consumer
            .apply(update.clone())
            .expect("the delivered Toast update must apply to the live consumer");

        let alert_nodes: Vec<_> = update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == accesskit::Role::Alert)
            .collect();
        assert_eq!(
            alert_nodes.len(),
            2,
            "P3.7.30c-C — the production adapter update must surface one \
             accesskit Role::Alert node per visible Toast. Got \
             {got} Alert nodes (full nodes.len() = {total}).",
            got = alert_nodes.len(),
            total = update.nodes.len(),
        );

        // ── Each Alert node carries the toast message as its
        //    accessibility label (via `Node::set_label` from
        //    `ax_node_to_accesskit`). ───────────────────────────────────
        let labels: Vec<Option<String>> = alert_nodes
            .iter()
            .map(|(_, node)| node.label().map(|s| s.to_string()))
            .collect();
        assert!(
            labels.iter().any(|l| l.as_deref() == Some("Saved")),
            "P3.7.30c-C — Alert nodes must carry toast messages as \
             labels; expected one labelled \"Saved\". Got labels = \
             {labels:?}.",
        );
        assert!(
            labels
                .iter()
                .any(|l| l.as_deref() == Some("Disk almost full")),
            "P3.7.30c-C — Alert nodes must carry toast messages as \
             labels; expected one labelled \"Disk almost full\". Got \
             labels = {labels:?}.",
        );

        // ── Live::Polite is the W3C ARIA `aria-live=\"polite\"`
        //    analogue per P4.23 spec § #12 Path A; AT clients
        //    announce-when-idle on Polite. The `set_live` mapping is
        //    structural to the alert-publish path; if missing, AT
        //    clients never announce non-focused live regions per the
        //    accesskit-0.18 contract. ─────────────────────────────────
        for (id, node) in &alert_nodes {
            assert!(
                consumer.has_node(*id),
                "the delivered Alert must be resident in the live consumer"
            );
            assert_eq!(
                consumer.label_of(*id).as_deref(),
                node.label(),
                "the live consumer must retain the delivered toast label"
            );
            assert_eq!(
                node.live(),
                Some(accesskit::Live::Polite),
                "P3.7.30c-C — every Toast Alert node must have \
                 Live::Polite per the P4.23 spec § #12. Got \
                 live = {live:?}.",
                live = node.live(),
            );
        }
    });
}
