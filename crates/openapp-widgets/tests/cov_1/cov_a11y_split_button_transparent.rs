//! **a11y coverage (Wave 3) — `SplitButton` is a11y-TRANSPARENT (own node
//! `None`).**
//!
//! `SplitButton::accessibility()` (split_button.rs:464) always returns `None`
//! BY DESIGN — the wrapper publishes no node of its own; its two interactive
//! children (the primary `ToggleButton` + the disclosure `MenuButton`) are the
//! accessible surface (the `FontPicker` / `BadgedWidget` composite-transparent
//! precedent). The end-to-end reachability of those children is pinned by
//! `behav_a11y_split_button_reachable_in_tree`; this complements it by pinning
//! the wrapper's OWN emission (the `None` line the reachable test never
//! invokes — there the runtime re-parents the children past the wrapper
//! without asking the wrapper for a node).
//!
//! Pinning the transparent floor guards against a regression that starts
//! publishing a redundant wrapper node — which would inject a phantom
//! actionable node that hit-tests nothing. AP#18: changing split_button.rs:464
//! to emit `Some(..)` REDs this witness.

#![forbid(unsafe_code)]

use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{split_button, SplitButton};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[test]
fn split_button_wrapper_publishes_no_node_of_its_own() {
    on_main(|| {
        SignalScope::new().run(|| {
            let menu = MenuDef::new(
                "List style",
                vec![
                    MenuItem::item("Bulleted", None, "u48.fixture.crates.openapp-widgets.tests.cov_1.cov_a11y_split_button_transparent.rs:36", openapp_signals::Event::new()),
                    MenuItem::item("Numbered", None, "u48.fixture.crates.openapp-widgets.tests.cov_1.cov_a11y_split_button_transparent.rs:37", openapp_signals::Event::new()),
                ],
            );
            let sb = split_button(Signal::new(false), menu);
            assert!(
                <SplitButton as Widget>::accessibility(&sb).is_none(),
                "SplitButton is a11y-transparent — the wrapper must publish NO node of its \
                 own (the two children carry the accessible surface); a Some(..) here would \
                 inject a phantom actionable node that hit-tests nothing"
            );

            // The latch state is irrelevant to transparency: a pressed primary
            // still yields no wrapper node.
            let sb_on = split_button(
                Signal::new(true),
                MenuDef::new("Align", vec![MenuItem::item("Left", None, "u48.fixture.crates.openapp-widgets.tests.cov_1.cov_a11y_split_button_transparent.rs:52", openapp_signals::Event::new())]),
            );
            assert!(
                <SplitButton as Widget>::accessibility(&sb_on).is_none(),
                "transparency holds regardless of the primary's latch state"
            );
        });
    });
}
