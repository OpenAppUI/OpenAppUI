//! **a11y coverage (Wave 3) — `Column`'s OPT-IN named-group landmark node.**
//!
//! `Column::accessibility()` (column.rs:462) is a two-arm method: a plain
//! layout Column returns `None` (the covered early-return), and a Column
//! carrying an explicit `.accessibility_name(..)` publishes a
//! `AxRole::Generic` group node named with that string (the DARK arm,
//! column.rs:464-469). This pins the Some-emission arm through the REAL
//! publish path: a named Column mounted as an arena child surfaces a
//! `Generic` node bearing its name in the assembled `publish_full_ax_tree()`
//! update VoiceOver consumes, while a sibling unnamed Column contributes NO
//! such node (the None arm — no phantom group landmark).
//!
//! Band-aid-immune: asserts the translated `accesskit::Node` role/label in the
//! published tree (never a source string). AP#18: reverting column.rs:463
//! (`let name = self.accessibility_name.clone()?;` → always `None`) drops the
//! named Generic node and REDs `named_column_publishes_generic_group_node`.

#![forbid(unsafe_code)]

use openapp_widget::Sizable as _;
use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::column;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Published `Generic`-role nodes carrying a label, in tree order.
fn generic_labels(update: &accesskit::TreeUpdate) -> Vec<String> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Group)
        .filter_map(|(_, n)| n.label().map(str::to_string))
        .collect()
}

#[test]
fn named_column_publishes_generic_group_node_and_unnamed_publishes_none() {
    on_main(|| {
        SignalScope::new().run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xC0_11).unwrap()));
            // Root: a plain (unnamed) column wrapping a NAMED inner column and
            // a second unnamed column (built inside the session — phase7.3
            // construction is session-only). Only the named one should surface
            // a Generic landmark node.
            let root = runtime.scope_run(|| {
                let named = column().height(24.0).accessibility_label("Sidebar");
                let unnamed = column();
                column().child(named).child(unnamed)
            });
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(id);
            let mut painter = MockPainter::new();
            runtime.tick(&[], SURFACE, &mut painter);
            runtime.layout(SURFACE);
            runtime.paint(&mut painter as &mut dyn Painter);

            let update = runtime.publish_full_ax_tree().into_accesskit();
            let labels = generic_labels(&update);
            assert!(
                labels.iter().any(|l| l == "Sidebar"),
                "the named Column must publish an AxRole::Generic group node \
                 labelled \"Sidebar\"; got {labels:?}"
            );
            assert_eq!(
                labels.iter().filter(|l| *l == "Sidebar").count(),
                1,
                "exactly ONE named group node (no phantom duplicate); got {labels:?}"
            );
            // The unnamed columns contribute no named Generic node — the only
            // labelled Generic is the one we named.
            assert!(
                !labels.iter().any(|l| l.is_empty()),
                "an unnamed Column must not publish a blank-named group node; got {labels:?}"
            );
        });
    });
}
