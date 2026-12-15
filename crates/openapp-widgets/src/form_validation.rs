//! Presentation and navigation over application-owned validation results.
use openapp_signals::{derived, ReadSignal};
use openapp_widget::{Accessible, IdPublication};
use std::{future::Future, pin::Pin, rc::Rc};

/// A logical field's existing mount-bound focus/reveal publication. Retain it
/// beside form state.
///
/// One target stands for one field. Clones are the same target (they compare
/// equal and share the publication), so keep one per logical field and, for a
/// collection, one per item incarnation: store it in the item's state and make
/// a new one with the new item. Nothing detects a target that is reused for
/// another row or bound by two mounted fields at once. Its publication then
/// follows the field that mounted last, and unmounting either field clears
/// it: [`focus`](Self::focus) can land on the other row, or do nothing while
/// a field is still on screen. An issue recorded for the earlier row still
/// compares equal, so a summary row is not reported as
/// [`ValidationFocus::Obsolete`] either.
#[derive(Clone)]
pub struct FieldTarget {
    pub(crate) publication: IdPublication,
    identity: Rc<()>,
    #[allow(clippy::type_complexity)]
    prepare: Option<Rc<dyn Fn() -> Pin<Box<dyn Future<Output = ()>>>>>,
}
impl Default for FieldTarget {
    fn default() -> Self {
        Self::new()
    }
}
impl FieldTarget {
    /// Create an unbound field target.
    pub fn new() -> Self {
        Self {
            publication: IdPublication::new(),
            identity: Rc::new(()),
            prepare: None,
        }
    }
    /// Navigate/materialize an inactive pane or row before requesting focus.
    /// The summary owns cancellation and rechecks the issue after completion.
    pub fn with_prepare<F: Future<Output = ()> + 'static>(
        mut self,
        prepare: impl Fn() -> F + 'static,
    ) -> Self {
        self.prepare = Some(Rc::new(move || Box::pin(prepare())));
        self
    }
    /// Request focus/reveal through the normal runtime acceptance and modal gate.
    pub fn focus(&self) {
        self.publication.focus();
    }
    /// Reveal the currently mounted field through existing scroll owners.
    pub fn reveal(&self) {
        self.publication.reveal();
    }
    /// Whether the field currently publishes a mounted identity.
    pub fn mounted(&self) -> bool {
        self.publication.read_only().get().is_some()
    }
}
impl PartialEq for FieldTarget {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.identity, &other.identity)
    }
}

/// One read-only presentation binding, accepted by `form_field`. Error values
/// stay in the validator; visibility is an independent touched/submit policy.
#[derive(Clone)]
pub struct FieldValidation {
    error: ReadSignal<String>,
    shown: Option<ReadSignal<bool>>,
    warning: Option<ReadSignal<String>>,
    pub(crate) target: Option<FieldTarget>,
    path: Option<Vec<usize>>,
}
impl From<ReadSignal<String>> for FieldValidation {
    fn from(error: ReadSignal<String>) -> Self {
        Self::new(error)
    }
}
impl FieldValidation {
    /// Consume the validator’s error message without owning its values.
    pub fn new(error: ReadSignal<String>) -> Self {
        Self {
            error,
            shown: None,
            warning: None,
            target: None,
            path: None,
        }
    }
    /// For example: touched OR submit attempted. Does not change validity.
    pub fn show_when(mut self, shown: ReadSignal<bool>) -> Self {
        self.shown = Some(shown);
        self
    }
    /// A nonblocking advisory; it never sets semantic invalid state.
    pub fn warning(mut self, warning: ReadSignal<String>) -> Self {
        self.warning = Some(warning);
        self
    }
    /// Bind the logical navigation target to this field’s focus stop.
    pub fn target(mut self, target: FieldTarget) -> Self {
        self.target = Some(target);
        self
    }
    /// Child indices relative to the supplied control, for a composite's chosen
    /// focus stop. An unavailable path refuses navigation; it never falls back
    /// to a sibling control. Default is the existing first focus-stop contract.
    pub fn focus_path(mut self, path: impl Into<Vec<usize>>) -> Self {
        self.path = Some(path.into());
        self
    }
    /// Presented invalid state, independent of the validator’s hidden errors.
    pub fn invalid_signal(&self) -> ReadSignal<bool> {
        let this = self.clone();
        derived(move || !this.visible_error().is_empty())
    }
    fn visible_error(&self) -> String {
        if self.shown.as_ref().is_some_and(|s| !s.get()) {
            String::new()
        } else {
            self.error.get()
        }
    }
    pub(crate) fn message(&self) -> ReadSignal<String> {
        let this = self.clone();
        derived(move || this.visible_error())
    }
    pub(crate) fn help(
        &self,
        help: Option<openapp_widget::MaybeSignal<String>>,
    ) -> Option<openapp_widget::MaybeSignal<String>> {
        let Some(warning) = self.warning.clone() else {
            return help;
        };
        Some(
            derived(move || {
                [
                    help.as_ref().map(|h| h.get()).unwrap_or_default(),
                    warning.get(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
            })
            .into(),
        )
    }
    pub(crate) fn resolve_target(
        &self,
        arena: &openapp_widget::WidgetArena,
        control: openapp_geo::WidgetId,
        default: Option<openapp_geo::WidgetId>,
    ) -> Option<openapp_geo::WidgetId> {
        let Some(path) = &self.path else {
            return default;
        };
        // Indices are relative to the supplied control, the field's direct child.
        let mut children = Vec::new();
        let mut node = control;
        for &index in path {
            children.clear();
            arena.get(node)?;
            arena.structural_children(node, &mut children);
            node = *children.get(index)?;
        }
        Some(node)
    }
}
/// Severity is presentation metadata; warnings are not failed validation.
/// Carried by each [`FormIssue`]; first-invalid navigation skips warnings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationSeverity {
    /// Failed validation, eligible for first-invalid navigation.
    Error,
    /// Nonblocking advisory.
    Warning,
}
/// One summary row per stable field identity, in the application's declared order.
/// Changing values or messages does not replace the field's native editor state.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct FormIssue<K> {
    /// Stable field identity; one row per identity.
    pub field: K,
    /// User-facing field name.
    pub label: String,
    /// Current validation diagnostic.
    pub message: String,
    /// Error versus nonblocking warning.
    pub severity: ValidationSeverity,
    /// Existing mount-bound destination.
    pub target: FieldTarget,
}
impl<K: openapp_geo::MemoEq> openapp_geo::MemoEq for FormIssue<K> {
    fn memo_eq(&self, other: &Self) -> bool {
        self.field.memo_eq(&other.field)
            && self.label == other.label
            && self.message == other.message
            && self.severity == other.severity
            && self.target == other.target
    }
}
impl<K> FormIssue<K> {
    /// Construct a field error row.
    pub fn error(
        field: K,
        label: impl Into<String>,
        message: impl Into<String>,
        target: FieldTarget,
    ) -> Self {
        Self {
            field,
            label: label.into(),
            message: message.into(),
            severity: ValidationSeverity::Error,
            target,
        }
    }
    /// Present this row as a nonblocking warning.
    pub fn warning(mut self) -> Self {
        self.severity = ValidationSeverity::Warning;
        self
    }
}
/// A request was queued, not a promise that runtime focus acceptance succeeded.
/// Returned by [`focus_first_invalid`]; activating a [`form_validation_summary`]
/// row follows the same steps for its own issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationFocus {
    /// Focus/reveal queued; runtime still checks visibility, disability and modal traps.
    Requested,
    /// There was no error to go to: the list was empty or held only warnings.
    NoError,
    /// The issue changed, was replaced or went away while its field was being prepared.
    Obsolete,
    /// Materialization completed without mounting the requested field.
    Unavailable,
}
async fn activate<K: Clone + PartialEq + 'static>(
    issues: ReadSignal<Vec<FormIssue<K>>>,
    issue: FormIssue<K>,
) -> ValidationFocus {
    if let Some(prepare) = &issue.target.prepare {
        prepare().await;
    }
    if !issues.peek().iter().any(|current| current == &issue) {
        return ValidationFocus::Obsolete;
    }
    if !issue.target.mounted() {
        return ValidationFocus::Unavailable;
    }
    issue.target.focus();
    ValidationFocus::Requested
}
/// Focus the first current error in declared order, skipping warnings.
///
/// [`ValidationFocus::NoError`] when the list holds no error, so a submit can
/// tell "nothing to fix" from a request that was made or went stale. The list
/// is read once, untracked, when the future is first polled.
///
/// The future may wait for a field's [preparation](FieldTarget::with_prepare).
/// Run it in a scoped task (or a scoped mutation) of the view that owns the
/// form, so retiring that view cancels a pending materialization:
///
/// ```ignore
/// use openapp::prelude::*;
///
/// // In the form's build closure; `issues` is the validator's
/// // `ReadSignal<Vec<FormIssue<K>>>`.
/// let go_to_first_error = scoped_task(
///     ProgressDelivery::Latest,
///     move |(), _| {
///         let issues = issues.clone();
///         async move { Ok::<_, std::convert::Infallible>(focus_first_invalid(issues).await) }
///     },
///     |_: ()| {},
/// );
/// let save = button("Save");
/// save.clicked().listen(move |_| go_to_first_error.submit(()));
/// ```
pub async fn focus_first_invalid<K: Clone + PartialEq + 'static>(
    issues: ReadSignal<Vec<FormIssue<K>>>,
) -> ValidationFocus {
    let issue = issues
        .peek()
        .into_iter()
        .find(|i| i.severity == ValidationSeverity::Error);
    match issue {
        Some(issue) => activate(issues, issue).await,
        None => ValidationFocus::NoError,
    }
}
/// Navigable keyed rows over the same issue list; ordinary button accessibility
/// supplies keyboard/AT activation. No live-region announcements on every edit.
pub fn form_validation_summary<K: Clone + Eq + std::hash::Hash + 'static>(
    issues: ReadSignal<Vec<FormIssue<K>>>,
) -> openapp_widget::ForEach<K> {
    let source = issues.clone();
    openapp_widget::for_each(
        move || source.get(),
        |i| i.field.clone(),
        move |issue| {
            let key = issue.field.clone();
            let read = issues.clone();
            let label = derived(move || {
                read.get()
                    .iter()
                    .find(|i| i.field == key)
                    .map(|i| {
                        crate::bundled_i18n::tr!(
                            "form-validation-summary-row",
                            label = i.label.clone(),
                            message = i.message.clone()
                        )
                        .into_owned()
                    })
                    .unwrap_or_default()
            });
            let task = openapp_widget::scoped_task(
                openapp_widget::ProgressDelivery::Latest,
                {
                    let issues = issues.clone();
                    let key = issue.field.clone();
                    move |(), _| {
                        let issues = issues.clone();
                        let key = key.clone();
                        async move {
                            if let Some(issue) = issues.peek().into_iter().find(|i| i.field == key)
                            {
                                activate(issues, issue).await;
                            }
                            Ok::<(), std::convert::Infallible>(())
                        }
                    }
                },
                |_: ()| {},
            );
            // The visible row keeps the catalog's direction isolates around the
            // field's name and its message; the spoken name is the same row
            // without them.
            let name = {
                let label = label.clone();
                derived(move || crate::collection_a11y::ax_readout(label.get().into()))
            };
            let button = crate::button(label)
                .accessibility_label(name)
                .disabled(task.pending_signal());
            button.clicked().listen(move |_| {
                task.submit(());
            });
            button
        },
    )
}
