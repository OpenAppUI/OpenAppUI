//! **a11y-airtight (container per-item AX nodes, part B) — the open-list
//! (`Dropdown` / `Combobox` popup body) "selection is inaudible" fix.**
//!
//! When a `Dropdown` / `Combobox` is open, the popup body publishes a
//! `AxRole::ListBox` node (the popup-stack walk attaches it under the popup
//! root). The option rows are paint-only — a body mints NO per-row arena
//! children — so per-option `ListBoxOption` child nodes structurally cannot
//! exist. Pre-fix the body published ONE bare `AxState::default` node with
//! `value: None`: the currently-selected option (`Dropdown`) / the keyboard
//! highlight over the filtered candidates (`Combobox`) was NEVER reflected, so
//! an AT user browsing an open list could not hear which row was active.
//!
//! The fix folds the live selection / highlight into the listbox node itself
//! (the `openapp_widgets::collection_a11y` readout): `state.selected` reflects
//! whether a row is active, `name` carries the active option's label, and
//! `value` speaks its 1-based position within the option / match set
//! (`"Row 3 of 5"`) or — with nothing active — the set size (`"5 items"`).
//!
//! # Observables (band-aid-immune)
//!
//! Every witness asserts the REAL translated `accesskit::Node` fields
//! (`ak.value()` / `ak.label()` / `ak.is_selected()`; since heat 1 / U6-4 the
//! container label is `None` and never selected — the choice is read on its
//! item) via
//! `openapp_a11y::ax_node_to_accesskit` — never a source string — and proves
//! the readout is LIVE by flipping the selection Signal / highlight and
//! re-reading (a hardcoded value cannot track the flip).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{ComboboxBody, DropdownBody};

fn opts() -> Vec<(i32, String)> {
    vec![
        (10, "Apple".into()),
        (20, "Banana".into()),
        (30, "Cherry".into()),
        (40, "Date".into()),
        (50, "Elderberry".into()),
    ]
}

// ─── Dropdown open list — the selected option ─────────────────────────────

// SEAM-TEST-TAXONOMY: cell=A11Y-OPENLIST × L8; kind=mechanism-witness; mechanism=DropdownBody listbox node reflects the LIVE selected Signal<T> into accesskit value+label+is_selected (positional readout + selected option label)
#[test]
fn dropdown_body_speaks_the_live_selected_option() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            // Selection starts on option index 0 ("Apple", value 10).
            let selected = Signal::new(10i32);
            let body = DropdownBody::new_for_test(opts(), selected.clone());

            let ak = ax_node_to_accesskit(
                &<DropdownBody<i32> as Widget>::accessibility(&body).expect("open body publishes"),
            );
            assert_eq!(ak.role(), accesskit::Role::ListBox);
            assert_eq!(
                ak.value(),
                Some("Row 1 of 5"),
                "the open list must speak the selected option's 1-based position"
            );
            // Heat 1 / U6-4: the NS-tier container keeps the readout but never
            // names or selects the choice; the selected option is its own item.
            assert_eq!(
                ak.label(),
                None,
                "the open list container never echoes the selected option"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "the open list container is never selected"
            );
            assert_eq!(
                crate::common::selected_item_name(&body).as_deref(),
                Some("Apple"),
                "the selected option item"
            );

            // Flip the bound selection to option index 2 ("Cherry", value 30) —
            // a hardcoded readout cannot track this.
            selected.set(30);
            let ak = ax_node_to_accesskit(
                &<DropdownBody<i32> as Widget>::accessibility(&body).expect("open body publishes"),
            );
            assert_eq!(ak.value(), Some("Row 3 of 5"));
            assert_eq!(ak.label(), None);
            assert_ne!(ak.is_selected(), Some(true));
            assert_eq!(
                crate::common::selected_item_name(&body).as_deref(),
                Some("Cherry")
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-OPENLIST × L8; kind=edge-case; mechanism=a bound value naming no option → size floor, unselected, no name (no phantom row)
#[test]
fn dropdown_body_with_unmatched_value_reads_size_floor() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            // 99 names no option.
            let selected = Signal::new(99i32);
            let body = DropdownBody::new_for_test(opts(), selected);
            let ak = ax_node_to_accesskit(
                &<DropdownBody<i32> as Widget>::accessibility(&body).expect("open body publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("5 items"),
                "a bound value naming no option must speak the size floor, not a phantom row"
            );
            assert_ne!(ak.is_selected(), Some(true));
            assert_eq!(ak.label(), None);
        });
    });
}

// ─── Combobox open list — the keyboard highlight over the filtered set ─────

// SEAM-TEST-TAXONOMY: cell=A11Y-OPENLIST × L8; kind=mechanism-witness; mechanism=ComboboxBody listbox node reflects the LIVE highlighted_index over the filtered candidate list into accesskit value+label+is_selected
#[test]
fn combobox_body_speaks_the_live_highlight() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let labels: Vec<String> = opts().into_iter().map(|(_, l)| l).collect();
            let body: ComboboxBody<String> = ComboboxBody::new_for_test(labels, 10);

            // Nothing highlighted yet → the match-count floor, unselected.
            let ak = ax_node_to_accesskit(
                &<ComboboxBody<String> as Widget>::accessibility(&body)
                    .expect("open body publishes"),
            );
            assert_eq!(ak.role(), accesskit::Role::ListBox);
            assert_eq!(
                ak.value(),
                Some("5 items"),
                "an open combobox with no highlight must speak its match count"
            );
            assert_ne!(ak.is_selected(), Some(true));

            // Move the keyboard highlight to filtered row 2 ("Cherry").
            body.set_highlighted_for_test(Some(2));
            let ak = ax_node_to_accesskit(
                &<ComboboxBody<String> as Widget>::accessibility(&body)
                    .expect("open body publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("Row 3 of 5"),
                "the highlighted candidate's 1-based position must be spoken"
            );
            assert_eq!(
                ak.label(),
                None,
                "U6-4: the results container never echoes the highlight"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "U6-4: the results container is never selected"
            );
            assert_eq!(
                crate::common::selected_item_name(&body).as_deref(),
                Some("Cherry"),
                "the highlighted candidate item"
            );
        });
    });
}
