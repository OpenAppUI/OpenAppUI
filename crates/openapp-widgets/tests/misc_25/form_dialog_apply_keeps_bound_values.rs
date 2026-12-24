//! A successful Apply keeps the values the app bound to the form.
//!
//! An app that keeps its real state in the signals it hands `FormDialog`
//! (settings-panel's page margins) must still read the applied values after
//! the dialog closes. Before the fix Apply cleared every text field — writing
//! `""` back into the caller's `Signal<String>` — and re-seeded every number
//! and select field to its value at construction, so the edit was lost right
//! after `applied` fired. Clearing is an opt-in (`reset_on_apply(true)`, an
//! "add item" form); the last test reads the public baseline for that door.
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

fn on_main<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    crate::common::on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        f()
    })
}

struct Margins {
    label: Signal<String>,
    top: Signal<Option<f64>>,
    unit: Signal<String>,
    units: Signal<Vec<String>>,
}

impl FormFields for Margins {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Label", FormFieldKind::text(self.label.clone()), false),
            FormField::new("Top", FormFieldKind::number(self.top.clone()), false),
            FormField::new(
                "Unit",
                FormFieldKind::select(self.unit.clone(), self.units.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Build the dialog over `fields`, insert it, edit every field, Apply, flush.
fn apply_edits(fields: Margins, label: &Signal<String>, edit: impl FnOnce()) {
    let visible = Signal::new(true);
    let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
    let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
        FormDialog::new(visible.clone(), fields).title("Page Setup")
    });
    let handles: Vec<_> = dialog.text_field_handles().to_vec();
    assert_eq!(handles.len(), 1);
    let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
        Ok(cell) => cell.into_inner(),
        Err(_) => panic!("build scope popped; sole owner expected"),
    };
    let (dialog_id, _arena_handle) = arena.insert_dyn(Box::new(dialog));
    handles[0].set_text("Letter");
    edit();
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        label.peek(),
        "Letter",
        "precondition: typing writes through to the bound signal"
    );
    let widget = arena.get(dialog_id).expect("dialog in arena");
    let dialog = (widget as &dyn std::any::Any)
        .downcast_ref::<FormDialog<Margins>>()
        .expect("the inserted FormDialog");
    dialog.try_apply();
    openapp_signals::SignalRuntime::flush();
    assert!(!visible.peek(), "a successful Apply closes the dialog");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=after a successful Apply the caller's bound text, number and select signals keep the applied values
#[test]
fn apply_keeps_every_bound_value() {
    on_main(|| {
        SignalScope::new().run(|| {
            let label = Signal::new(String::from("A4"));
            let top = Signal::new(Some(10.0));
            let unit = Signal::new(String::from("mm"));
            let fields = Margins {
                label: label.clone(),
                top: top.clone(),
                unit: unit.clone(),
                units: Signal::new(vec!["mm".into(), "in".into()]),
            };
            // The number and select editors write their bound signals; the
            // edit (after construction) is that write.
            let (edited_top, edited_unit) = (top.clone(), unit.clone());
            apply_edits(fields, &label, move || {
                edited_top.set(Some(100.0));
                edited_unit.set("in".into());
            });
            let mut findings = Vec::new();
            if label.peek() != "Letter" {
                findings.push(format!(
                    "text field: bound signal is {:?} after Apply, expected \"Letter\"",
                    label.peek()
                ));
            }
            if top.peek() != Some(100.0) {
                findings.push(format!(
                    "number field: bound signal is {:?} after Apply, expected Some(100.0)",
                    top.peek()
                ));
            }
            if unit.peek() != "in" {
                findings.push(format!(
                    "select field: bound signal is {:?} after Apply, expected \"in\"",
                    unit.peek()
                ));
            }
            assert!(
                findings.is_empty(),
                "Apply overwrote the app's bound values:\n  {}",
                findings.join("\n  ")
            );
        });
    });
}

/// The reset is an explicit opt-in builder on `FormDialog`.
#[test]
fn reset_on_apply_is_an_opt_in_builder() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    let api =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert!(
        api.lines().any(|line| line
            .starts_with("openapp::FormDialog::reset_on_apply: fn(self, reset: bool) -> Self")),
        "the public baseline has no `FormDialog::reset_on_apply(bool)` builder"
    );
}

struct Subscribe(Signal<bool>);

impl FormFields for Subscribe {
    type Values = bool;
    fn values(&self) -> bool {
        self.0.peek()
    }
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Send me news",
            FormFieldKind::toggle(self.0.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// `reset_on_apply(true)` resets EVERY field: a toggle goes back to its value
/// at construction, as a number and a select do. Without it a toggle keeps the
/// applied value.
#[test]
fn reset_on_apply_resets_a_toggle() {
    on_main(|| {
        for (reset, initial, after) in [
            (true, false, false),
            (true, true, true),
            (false, false, true),
        ] {
            let on = Signal::new(initial);
            let dialog = openapp_widget::build_arena::paint_build(|| {
                FormDialog::new(Signal::new(true), Subscribe(on.clone())).reset_on_apply(reset)
            });
            on.set(!initial);
            dialog.try_apply();
            openapp_signals::SignalRuntime::flush();
            assert_eq!(on.peek(), after, "reset {reset}, initial {initial}");
        }
    });
}
