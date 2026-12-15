//! One `FormFields` impl gets one answer from both of its hosts.
//!
//! A `FormError` whose target names no input field (a section, a note, a row,
//! a missing index) is a validator bug. `FormDialog`'s Apply fails loudly on
//! it; `FormDraft::snapshot` makes the same check, so a form does not pass
//! in one host and panic in the other.
use openapp_signals::Signal;
use openapp_widgets::{
    EditableForm, FormDraft, FormError, FormErrorTarget, FormField, FormFieldKind, FormFields,
};

#[derive(Clone)]
struct Profile {
    name: Signal<String>,
    city: Signal<String>,
    postcode: Signal<String>,
    refusal: fn() -> FormError,
}

impl Profile {
    fn new(refusal: fn() -> FormError) -> Self {
        Self {
            name: Signal::new(String::new()),
            city: Signal::new(String::new()),
            postcode: Signal::new(String::new()),
            refusal,
        }
    }
}

impl FormFields for Profile {
    type Values = (String, String);
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::section("Account"),
            FormField::new("Name", FormFieldKind::text(self.name.clone()), true),
            FormField::row(vec![
                FormField::new("City", FormFieldKind::text(self.city.clone()), false),
                FormField::new(
                    "Postcode",
                    FormFieldKind::text(self.postcode.clone()),
                    false,
                ),
            ]),
        ]
    }
    fn values(&self) -> Self::Values {
        (self.name.peek(), self.city.peek())
    }
    fn validate(&self) -> Result<(), FormError> {
        if self.name.peek().is_empty() {
            return Err((self.refusal)());
        }
        Ok(())
    }
}

impl EditableForm for Profile {
    fn read_values(&self) -> Self::Values {
        (self.name.get(), self.city.get())
    }
    fn replace_values(&self, value: &Self::Values) {
        self.name.set(value.0.clone());
        self.city.set(value.1.clone());
    }
}

/// The panic message of `snapshot` for a form refusing with `refusal`, or
/// the target it returned.
fn snapshot_outcome(refusal: fn() -> FormError) -> Result<FormErrorTarget, String> {
    crate::common::on_main(move || {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let draft = FormDraft::new(Profile::new(refusal));
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                draft.snapshot().expect_err("an empty name is refused")
            }));
            outcome.map(|error| error.target).map_err(|panic| {
                panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default()
            })
        })
    })
}

#[test]
fn snapshot_returns_an_error_that_names_an_input_field() {
    assert_eq!(
        snapshot_outcome(|| FormError::field(1, "Name is required")),
        Ok(FormErrorTarget::Field(1))
    );
    assert_eq!(
        snapshot_outcome(|| FormError::row_field(2, 0, "Unknown city")),
        Ok(FormErrorTarget::RowField(2, 0))
    );
    assert_eq!(
        snapshot_outcome(|| FormError::form("Incomplete")),
        Ok(FormErrorTarget::Form)
    );
}

/// One refused target: how to build the error, and the words its panic must name.
type RefusalCase = (fn() -> FormError, &'static str);

#[test]
fn snapshot_refuses_a_target_that_names_no_input_field() {
    let cases: [RefusalCase; 4] = [
        (
            || FormError::field(0, "a section"),
            "names a Section / Note / Row",
        ),
        (
            || FormError::field(2, "a row"),
            "names a Section / Note / Row",
        ),
        (|| FormError::field(9, "nothing"), "names no field"),
        (|| FormError::row_field(1, 0, "not a row"), "is not a Row"),
    ];
    for (refusal, expected) in cases {
        let message = snapshot_outcome(refusal)
            .expect_err("a target that names no input field must not be returned as valid");
        assert!(
            message.contains(expected),
            "expected a panic naming {expected:?}, got {message:?}"
        );
    }
}

/// An untouched form that has not loaded yet is not dirty: the tracked signal
/// and the synchronous check give the same answer at every step.
#[test]
fn dirty_signal_agrees_with_has_unsaved_changes_before_the_first_load() {
    crate::common::on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let draft = FormDraft::new(Profile::new(|| FormError::form("Incomplete")));
            let dirty = draft.dirty_signal();
            let agree = |step: &str, expected: bool| {
                openapp_signals::SignalRuntime::flush();
                assert_eq!(draft.has_unsaved_changes(), expected, "{step}: synchronous");
                assert_eq!(dirty.get(), expected, "{step}: tracked");
            };
            agree("untouched, still loading", false);
            draft.fields().name.set("Ada".into());
            agree("edited while loading", true);
            draft.fields().name.set(String::new());
            agree("edit undone while loading", false);
            draft.accept_loaded(("Grace".into(), "Arlington".into()));
            agree("loaded into an untouched form", false);
            draft.fields().city.set("Boston".into());
            agree("edited after the load", true);
            draft.accept_saved(draft.fields().values());
            agree("saved", false);
        });
    });
}
