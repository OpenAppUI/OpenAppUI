//! a11y-default-names Card F — B2 pickers PUBLISH BY DEFAULT + carry the
//! label-association pair.
//!
//! # What this pins
//!
//! The Card B/C/D machinery covered text inputs; the PICKERS (Combobox,
//! DatePicker, TimePicker) still had opt-in gates AND the defaulted no-op
//! relation pair — so `labeled(..)` / `FormDialog` edges stamped on them
//! silently vanished. Concretely: a `FormDialog` **Select row was the ONE
//! field kind whose label never reached VoiceOver**. Card F closes it.
//!
//! Arms:
//!   (a) plain `combobox()` → `Some(ComboBox)` node, unnamed; the
//!       PLACEHOLDER floor names it (same ladder as Card B);
//!   (b) plain DatePicker → `Some(ComboBox)` (default role, was
//!       hard-required), value = trigger label; plain TimePicker →
//!       `Some(SpinButton)` with the time value (w3-19; was `Generic`);
//!   (c) `labeled("Country", combobox)` wires the edge AND the REAL
//!       publish path carries the relation (the pair now stores);
//!   (d) the `FormDialog` Select-row gap: a mounted dialog's Select input
//!       is `labelled_by` its rendered label Text.
//!
//! ## Why RED pre-Card-F
//!
//! (a)/(b) fail on `expect("publishes by default")`; (c)/(d) fail because
//! the pickers' default no-op setter swallowed the edge.
//!
//! ## AP#18 revert-replay
//!
//! Restoring any picker's opt-in gate re-REDs its arm; deleting a picker's
//! pair override re-REDs (c)/(d) (the edge silently vanishes again — the
//! exact pre-fix behavior).
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    combobox, date_picker, labeled, time_picker, CalendarDate, Combobox, FormDialog, FormError,
    FormField, FormFieldKind, FormFields, Time,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

fn install_defaults() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// (a) — plain Combobox publishes; the placeholder rides the AX Placeholder
/// channel, NOT the name (a11y-airtight NS-tier).
#[test]
fn plain_combobox_publishes_with_placeholder_floor() {
    on_main(|| {
        let plain: Combobox<i32> = combobox::<i32>(Signal::new(String::new()));
        let node = <Combobox<i32> as Widget>::accessibility(&plain)
            .expect("plain combobox publishes by default (Card F)");
        assert_eq!(node.role, openapp_a11y::AxRole::ComboBox);
        assert!(node.name.is_none(), "no label source → unnamed");
        assert!(
            node.state.placeholder.is_none(),
            "no placeholder set → no placeholder property"
        );

        let with_ph: Combobox<i32> =
            combobox::<i32>(Signal::new(String::new())).placeholder("Priority…");
        let node = <Combobox<i32> as Widget>::accessibility(&with_ph).expect("publishes");
        assert!(
            node.name.is_none(),
            "a placeholder is a HINT, not the picker's NAME (got {:?}) — folding \
             it into `name` made VoiceOver announce the placeholder as the \
             picker's label",
            node.name
        );
        assert_eq!(
            node.state.placeholder.as_deref(),
            Some("Priority…"),
            "the placeholder rides the dedicated AX Placeholder channel \
             (state.placeholder → set_placeholder)"
        );
    });
}

/// (b) — DatePicker + TimePicker publish by default with sensible roles.
#[test]
fn date_and_time_pickers_publish_by_default() {
    on_main(|| {
        let dp = date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 7, 12))));
        let node = Widget::accessibility(&dp)
            .expect("plain DatePicker publishes by default (Card F — role was hard-required)");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::ComboBox,
            "default role: a dropdown-style date trigger (Dropdown sibling)"
        );
        assert!(node.value.is_some(), "value = the localized trigger label");

        let tp = time_picker(Signal::new(Time::from_hms(9, 30, 0)));
        let node = Widget::accessibility(&tp).expect("plain TimePicker publishes by default");
        // w3-19: a Tab stop publishes a FOCUSABLE role.
        assert_eq!(node.role, openapp_a11y::AxRole::SpinButton);
        // As the default locale (en-US) writes it.
        assert_eq!(node.value.as_deref(), Some("9:30\u{202F}AM"));
    });
}

/// (c) — labeled(picker) wires the edge; the publish path carries it.
#[test]
fn labeled_combobox_carries_the_relation_through_publish() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(4501));
        let root = runtime.scope_run(|| {
            labeled(
                "Country",
                combobox::<String>(Signal::new(String::new()))
                    .options(Signal::new(vec!["US".to_string()]))
                    .option_label(|s: &String| s.clone()),
            )
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 400.0,
            height: 120.0,
        });
        let arena = runtime.arena();
        let mut kids = Vec::new();
        arena.get(root_id).expect("row").children(&mut kids);
        assert_eq!(kids.len(), 2, "labeled row: [label Text, combobox]");
        let (label_id, picker_id) = (kids[0], kids[1]);
        assert_eq!(
            arena.accessibility_labelled_by_of(picker_id),
            Some(label_id),
            "the picker's pair must STORE the edge (the pre-Card-F default \
             no-op setter silently swallowed it)"
        );
        drop(arena);
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let picker_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(picker_id.raw().get()))
            .map(|(_, n)| n)
            .expect("picker publishes (Card F default)");
        assert_eq!(
            picker_node.labelled_by(),
            &[accesskit::NodeId(label_id.raw().get())],
            "the publish path carries the picker's label relation"
        );
    });
}

struct SelectOnly {
    choice: Signal<String>,
    options: Signal<Vec<String>>,
}

impl FormFields for SelectOnly {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Country",
            FormFieldKind::select(self.choice.clone(), self.options.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// (d) — the FormDialog Select-row gap is CLOSED: the Select input is
/// labelled_by its rendered label Text.
#[test]
fn form_dialog_select_row_is_labelled() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(4502));
        let dialog = runtime.scope_run(|| {
            let fields = SelectOnly {
                choice: Signal::new("US".to_string()),
                options: Signal::new(vec!["US".to_string(), "DE".to_string()]),
            };
            FormDialog::new(Signal::new(true), fields).title("Region")
        });
        let (dialog_id, _h) = runtime.insert_dyn_scoped(Box::new(dialog));
        runtime.set_root(dialog_id);
        runtime.layout(Size {
            width: 480.0,
            height: 300.0,
        });
        let arena = runtime.arena();
        let mut dialog_kids = Vec::new();
        arena
            .get(dialog_id)
            .expect("dialog")
            .children(&mut dialog_kids);
        // The dialog's title header (a leaf Text) sits ahead of the field
        // wrapper since FormDialog started rendering .title(); locate the
        // wrapper structurally as the first child that itself has children.
        let wrapper = dialog_kids
            .iter()
            .copied()
            .find(|&k| {
                let mut sub = Vec::new();
                arena.get(k).expect("dialog child").children(&mut sub);
                !sub.is_empty()
            })
            .expect("a dialog child owning the field rows");
        let mut kids = Vec::new();
        arena.get(wrapper).expect("wrapper").children(&mut kids);
        // Select row shape: [label Text, combobox, error Text, …].
        assert_eq!(
            arena.accessibility_labelled_by_of(kids[1]),
            Some(kids[0]),
            "the FormDialog Select row's combobox must be labelled_by its \
             rendered label — this was the ONE field kind whose label never \
             reached VoiceOver (Card D wired it; the pre-Card-F Combobox \
             swallowed it)"
        );
    });
}
