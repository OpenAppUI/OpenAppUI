//! Run with `cargo run -p openapp --example selection_inspector`.
//! One shared edit session previews selected properties; application history
//! stores the accepted change. No mirrored numeric signals or sync effects.
use openapp::prelude::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, PartialEq)]
struct Rectangle {
    id: u32,
    width: f64,
}

fn main() -> Result<(), openapp::PlatformError> {
    let app = WidgetApp::new(|| {
        let objects = Signal::new(vec![
            Rectangle { id: 1, width: 10. },
            Rectangle { id: 2, width: 20. },
        ]);
        let selected = Signal::new(vec![1, 2]);
        let generation = Signal::new(0_u32);
        let status = Signal::new(String::from("Enter a width, then Apply or Cancel."));
        #[allow(clippy::type_complexity)]
        let history: Rc<RefCell<Option<ValueEdit<Vec<(u32, f64)>>>>> = Rc::new(RefCell::new(None));
        let widths = {
            let objects = objects.clone();
            openapp::text!(
                "Rectangle widths: {:?}",
                objects.get().iter().map(|o| o.width).collect::<Vec<_>>()
            )
        };
        let selection_label = {
            let selected = selected.clone();
            openapp::text!("Selection for the next edit: {:?}", selected.get())
        };
        let first = button("Select first");
        first.clicked().listen({
            let selected = selected.clone();
            move |_| selected.set(vec![1])
        });
        let both = button("Select both");
        both.clicked().listen({
            let selected = selected.clone();
            move |_| selected.set(vec![1, 2])
        });
        let property = AggregateBinding::new(
            objects,
            selected.read_only(),
            |r| r.id,
            |r| r.width,
            |r, v| r.width = v,
        );
        let editor = dynamic(generation.clone(), (), {
            let history = history.clone();
            let status = status.clone();
            move |_, _| {
                let edit = property.begin_edit();
                let field = number_field(edit.clone())
                    .input_policy(NumberInputPolicy::unit("mm").retain_invalid(true))
                    .min(0.)
                    .max(1000.)
                    .step(1.)
                    .width(220.)
                    .accessibility_label("Selected width in millimetres");
                let error = field.input_error_signal();
                let validation = {
                    let error = error.clone();
                    openapp::text!("{}", error.get().unwrap_or_default())
                };
                let finished = edit.finished_signal();
                let apply = button("Apply").disabled({
                    let finished = finished.clone();
                    derived(move || finished.get() || error.get().is_some())
                });
                apply.clicked().listen({
                    let edit = edit.clone();
                    let history = history.clone();
                    let status = status.clone();
                    move |_| match edit.accept() {
                        Ok(Some(change)) => {
                            *history.borrow_mut() = Some(change);
                            status.set("Applied one undoable edit.".into());
                        }
                        Ok(None) => status.set("No values changed.".into()),
                        Err(error) => status.set(error.to_string()),
                    }
                });
                let cancel = button("Cancel").disabled(finished.clone());
                cancel.clicked().listen({
                    let edit = edit.clone();
                    let status = status.clone();
                    move |_| {
                        status.set(match edit.cancel() {
                            Ok(()) => "Preview cancelled.".into(),
                            Err(error) => error.to_string(),
                        })
                    }
                });
                let conflict = edit.error_signal();
                let again = button("Begin next edit")
                    .disabled(derived(move || !finished.get() && conflict.get().is_none()));
                again.clicked().listen({
                    let generation = generation.clone();
                    move |_| generation.update(|n| *n += 1)
                });
                column()
                    .gap(8.)
                    .child(field)
                    .child(validation)
                    .child(row().gap(8.).child(apply).child(cancel).child(again))
            }
        });
        let undo = button("Undo");
        undo.clicked().listen({
            let history = history.clone();
            let status = status.clone();
            move |_| {
                status.set(match history.borrow().as_ref() {
                    Some(change) => match change.undo() {
                        Ok(()) => "Undone.".into(),
                        Err(error) => error.to_string(),
                    },
                    None => "Apply an edit first.".into(),
                })
            }
        });
        let redo = button("Redo");
        redo.clicked().listen({
            let status = status.clone();
            move |_| {
                status.set(match history.borrow().as_ref() {
                    Some(change) => match change.redo() {
                        Ok(()) => "Redone.".into(),
                        Err(error) => error.to_string(),
                    },
                    None => "Apply an edit first.".into(),
                })
            }
        });
        WidgetApp::root(
            column()
                .gap(12.)
                .child(widths)
                .child(selection_label)
                .child(row().gap(8.).child(first).child(both))
                .child(editor)
                .child(row().gap(8.).child(undo).child(redo))
                .child(openapp::text!("{}", status.get())),
        )
    });
    openapp::run_app(
        WindowConfig::default()
            .title("Selection inspector")
            .size(Size {
                width: 620.,
                height: 380.,
            }),
        app,
    )
}
