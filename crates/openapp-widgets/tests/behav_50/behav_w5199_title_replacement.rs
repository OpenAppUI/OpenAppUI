//! Replacing a title must drain its displaced header through the arena.
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{dialog, form_dialog, modal_dialog, text, FormError, FormField, FormFields};
struct EmptyFields;
impl FormFields for EmptyFields {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        Vec::new()
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}
fn nodes(root: impl FnOnce() -> Box<dyn Widget> + 'static) -> usize {
    let app = WidgetApp::new_once(move || WidgetApp::root(root()));
    let mut h = crate::common::MountSpec::new(openapp_geo::Size {
        width: 480.0,
        height: 360.0,
    })
    .unpainted()
    .install(app);
    // Construction queues the displaced header; ordinary runtime ticks drain it.
    for _ in 0..4 {
        let _ = h.tick();
    }
    crate::common::main_runtime(&h).arena().len()
}
fn check(label: &str, build: fn(bool, bool) -> Box<dyn Widget>) {
    for empty in [false, true] {
        let repeated = nodes(move || build(true, empty));
        let single = nodes(move || build(false, empty));
        assert_eq!(
            repeated, single,
            "{label}: replacing title (empty={empty}) must leave no parentless header"
        );
    }
}
#[test]
fn dialog_title_replacement_leaves_no_header_behind() {
    crate::common::on_main(|| {
        check("Dialog", |repeat, empty| {
            let mut w = dialog(text("Body"));
            if repeat {
                w = w.title("First");
            }
            w.title(if empty { "" } else { "Final" })
                .into_boxed_widget()
        })
    });
}
#[test]
fn modal_title_replacement_leaves_no_header_behind() {
    crate::common::on_main(|| {
        check("ModalDialog", |repeat, empty| {
            let mut w = modal_dialog(Signal::new(false), text("Body"));
            if repeat {
                w = w.title("First");
            }
            w.title(if empty { "" } else { "Final" })
                .into_boxed_widget()
        })
    });
}
#[test]
fn form_title_replacement_leaves_no_header_behind() {
    crate::common::on_main(|| {
        check("FormDialog", |repeat, empty| {
            let mut w = form_dialog(Signal::new(false), EmptyFields);
            if repeat {
                w = w.title("First");
            }
            w.title(if empty { "" } else { "Final" })
                .into_boxed_widget()
        })
    });
}
