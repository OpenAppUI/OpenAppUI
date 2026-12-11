//! **a11y coverage (Wave 3) — the `DropdownBody` / `ComboboxBody` popup-body
//! `!is_open` closed early-return.**
//!
//! Both open-list bodies gate their `AxRole::ListBox` node on their own
//! `is_open` flag: `DropdownBody::accessibility()` (dropdown.rs:574) and
//! `ComboboxBody::accessibility()` (combobox.rs:898) each `return None` while
//! `!is_open` (the DARK lines, dropdown.rs:576 / combobox.rs:900). In the live
//! popup lifecycle the body only exists while open, so this is the defensive
//! floor that keeps a would-be closed body AT-silent. The OPEN readout (the
//! selection / highlight speech) is pinned by
//! `behav_a11y_open_list_selection_readout`; this complements it by pinning the
//! CLOSED early-return + the full open→closed→open state flip (the "stale-AX"
//! class — a hardcoded `Some(..)` cannot follow the flip).
//!
//! Band-aid-immune: asserts presence/absence + role of the emitted
//! `AccessibilityNode`, driving the body's own `is_open` `Signal` via the
//! `set_open_for_test` accessor. AP#18: deleting either `if !is_open { return
//! None }` makes a closed body leak a ListBox node and REDs the closed
//! assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_a11y::AxRole;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{ComboboxBody, DropdownBody};

fn opts() -> Vec<(i32, String)> {
    vec![
        (10, "Apple".into()),
        (20, "Banana".into()),
        (30, "Cherry".into()),
    ]
}

#[test]
fn dropdown_body_publishes_no_node_while_closed_and_republishes_on_reopen() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            let body = DropdownBody::new_for_test(opts(), Signal::new(10i32));

            // OPEN (the `new_for_test` default) → publishes a ListBox.
            let open = <DropdownBody<i32> as Widget>::accessibility(&body)
                .expect("an open DropdownBody publishes its ListBox node");
            assert_eq!(open.role, AxRole::ListBox);

            // CLOSED → the `!is_open` early-return: no node at all.
            body.set_open_for_test(false);
            assert!(
                <DropdownBody<i32> as Widget>::accessibility(&body).is_none(),
                "a closed DropdownBody must publish NO node (the !is_open early-return); a \
                 hardcoded Some(..) would leak a phantom ListBox into the tree"
            );

            // RE-OPEN → republishes (proves the gate is live, not a one-shot).
            body.set_open_for_test(true);
            assert_eq!(
                <DropdownBody<i32> as Widget>::accessibility(&body)
                    .expect("a re-opened DropdownBody republishes its ListBox")
                    .role,
                AxRole::ListBox,
                "the ListBox node returns on re-open — the emission tracks is_open both ways"
            );
        });
    });
}

#[test]
fn combobox_body_publishes_no_node_while_closed_and_republishes_on_reopen() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            let labels: Vec<String> = opts().into_iter().map(|(_, l)| l).collect();
            let body: ComboboxBody<String> = ComboboxBody::new_for_test(labels, 10);

            let open = <ComboboxBody<String> as Widget>::accessibility(&body)
                .expect("an open ComboboxBody publishes its ListBox node");
            assert_eq!(open.role, AxRole::ListBox);

            body.set_open_for_test(false);
            assert!(
                <ComboboxBody<String> as Widget>::accessibility(&body).is_none(),
                "a closed ComboboxBody must publish NO node (the !is_open early-return)"
            );

            body.set_open_for_test(true);
            assert_eq!(
                <ComboboxBody<String> as Widget>::accessibility(&body)
                    .expect("a re-opened ComboboxBody republishes its ListBox")
                    .role,
                AxRole::ListBox,
                "the ListBox node returns on re-open — the emission tracks is_open both ways"
            );
        });
    });
}
