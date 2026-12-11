//! Typed, staged property editing composed from existing controls.
use crate::{button, column, form_field, row, text, Column, EditorPreparation};
use openapp_signals::{derived, effect, Event, Signal, SignalBinding};
use openapp_widget::{MaybeSignal, Widget};
use std::{cell::RefCell, rc::Rc};

/// The value shared by the inspected targets, distinct from optional values.
///
/// `Value` when every target agrees, `Mixed` when they differ and `Unavailable`, with its reason, when there is nothing to read; see [`Property::current`].
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValueState<T> {
    /// All targets agree on this value.
    Value(T),
    /// Targets have different values; an untouched editor writes nothing.
    Mixed,
    /// The property cannot currently be read.
    Unavailable(String),
}
/// Why an edit, command or document was refused; see [`PropertyError::kind`].
///
/// Shared by [`Property`], the document widgets (kanban board,
/// node graph, timeline, scheduler, filter builder) and their `validate_*`
/// functions, so an app matches the cause instead of parsing the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropertyErrorKind {
    /// The editor or widget is read-only.
    ReadOnly,
    /// The widget's owner was retired; nothing more is applied.
    Retired,
    /// The source or its revision changed since the edit began: reload and retry.
    Stale,
    /// There is no value to edit yet (loading, unavailable or an incomplete window).
    Unavailable,
    /// Reset was asked for but no reset was supplied.
    NoDefault,
    /// A referenced item (a kanban card or lane, a graph node, port or edge, a timeline clip,
    /// track or marker, a scheduled event) no longer exists.
    Missing,
    /// The item, or a lane/track it moves into or out of, is locked.
    Locked,
    /// The document or request is structurally invalid (duplicate or out-of-range
    /// IDs, dangling references, non-positive or non-finite values, unknown zone).
    Invalid,
    /// The document's own rules refuse the change (port type mismatch,
    /// duplicate connection, port capacity, cycle, a non-empty track).
    Rule,
    /// A civil time does not resolve in its zone (skipped date, gap, unresolved fold).
    LocalTime,
    /// A size, ID-space, time or duration limit would be exceeded.
    Limit,
    /// Serialized data (graph JSON, clipboard payload) is malformed, oversized or of an unknown version.
    Malformed,
    /// The command has nothing to act on: no selection, no active gesture, an empty clipboard.
    NoTarget,
    /// Another edit or gesture is still in progress; finish it first.
    Busy,
    /// The editor's draft could not be prepared (for example unparsable text).
    InvalidDraft,
    /// The platform refused the operation (for example a clipboard write).
    Platform,
    /// The application's own apply, validate or policy callback refused the change.
    Rejected,
}
/// An edit was rejected without changing the inspected source.
///
/// [`kind`](Self::kind) says why; [`Display`](std::fmt::Display) gives the message shown beside the editor.
/// Returned by [`Property::apply`], [`Property::reset`]
/// and the document widgets' commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyError {
    kind: PropertyErrorKind,
    message: String,
}
impl PropertyError {
    /// A refusal of `kind`, carrying `message`, the text shown beside the property.
    /// An application's own apply callback usually passes [`PropertyErrorKind::Rejected`].
    pub fn new(kind: PropertyErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    /// Why the change was refused.
    pub const fn kind(&self) -> PropertyErrorKind {
        self.kind
    }
    /// The message, as text.
    pub const fn message(&self) -> &str {
        self.message.as_str()
    }
}
impl std::fmt::Display for PropertyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for PropertyError {}
type ResetOperation = Rc<dyn Fn() -> Result<(), PropertyError>>;
type VersionReader = Rc<dyn Fn() -> u64>;
type Reader<T> = Rc<dyn Fn() -> PropertyValueState<T>>;
type Apply<T> = Rc<dyn Fn(&PropertyValueState<T>, T) -> Result<(), PropertyError>>;
struct Session<T: Clone + PartialEq + Send + 'static> {
    read: Reader<T>,
    version: RefCell<Option<(VersionReader, u64)>>,
    gate: std::rc::Rc<crate::editor::EditGate>,
    focus: RefCell<Option<(openapp_widget::FocusRequester, openapp_geo::WidgetId)>>,
    apply: Apply<T>,
    baseline: RefCell<PropertyValueState<T>>,
    draft: Signal<T>,
    /// The last loaded editor value. A Signal because the on-screen dirty marker
    /// compares it with the draft: a refresh that only moves the seed must repaint.
    seed: Signal<T>,
    error: Signal<Option<PropertyError>>,
    applied: crate::lazy_event::LazyEvent<T>,
    prepare: RefCell<Option<EditorPreparation>>,
    default: RefCell<Option<ResetOperation>>,
}
/// A typed property session. The source callback reads existing reactive state;
/// the apply callback validates and atomically updates every target. It must
/// check the expected snapshot (and host version when needed) before writing.
///
/// `T: Send` is the payload rule of [`Signal`] and [`Event`], which hold the
/// draft and carry [`applied`](Self::applied): a value that is `Send` cannot
/// own a reactive handle, so it cannot form a reference cycle through them.
/// The session itself stays on the UI thread; nothing is sent anywhere.
#[derive(Clone)]
pub struct Property<T: Clone + PartialEq + Send + 'static> {
    id: String,
    label: MaybeSignal<String>,
    help: Option<MaybeSignal<String>>,
    state: Rc<Session<T>>,
}
impl<T: Clone + PartialEq + Send + 'static> Property<T> {
    /// Describe a property. `initial` seeds the editor for mixed/unavailable
    /// values but is never committed unless the user changes the draft.
    pub fn new(
        id: impl Into<String>,
        label: impl Into<MaybeSignal<String>>,
        initial: T,
        read: impl Fn() -> PropertyValueState<T> + 'static,
        apply: impl Fn(&PropertyValueState<T>, T) -> Result<(), PropertyError> + 'static,
    ) -> Self {
        let baseline = read();
        let initial = match &baseline {
            PropertyValueState::Value(v) => v.clone(),
            _ => initial,
        };
        Self {
            id: id.into(),
            label: label.into(),
            help: None,
            state: Rc::new(Session {
                read: Rc::new(read),
                version: RefCell::new(None),
                gate: crate::editor::EditGate::new(),
                focus: RefCell::new(None),
                apply: Rc::new(apply),
                baseline: RefCell::new(baseline),
                seed: Signal::new(initial.clone()),
                draft: Signal::new(initial),
                error: Signal::new(None),
                applied: crate::lazy_event::LazyEvent::new(),
                prepare: RefCell::new(None),
                default: RefCell::new(None),
            }),
        }
    }
    /// Adapt an existing writable projection without a bridge signal.
    pub fn bound(
        id: impl Into<String>,
        label: impl Into<MaybeSignal<String>>,
        binding: impl Into<SignalBinding<T>>,
    ) -> Self {
        let binding = binding.into();
        let reader = binding.clone();
        let initial = binding.peek();
        Self::new(
            id,
            label,
            initial,
            move || PropertyValueState::Value(reader.get()),
            move |expected, next| {
                if *expected != PropertyValueState::Value(binding.peek()) {
                    return Err(PropertyError::new(
                        PropertyErrorKind::Stale,
                        crate::bundled_i18n::tr!("property-error-source-changed"),
                    ));
                }
                binding.set_if_changed(next);
                Ok(())
            },
        )
    }
    /// Include a host-owned revision/selection generation in conflict checks.
    /// This prevents stale edits after A→B→A changes or target selection changes
    /// whose displayed values happen to be equal.
    pub fn versioned(self, version: impl Fn() -> u64 + 'static) -> Self {
        let initial = version();
        *self.state.version.borrow_mut() = Some((Rc::new(version), initial));
        self
    }
    /// Present the value without allowing apply/reset operations.
    pub fn read_only(self, read_only: bool) -> Self {
        self.state.gate.set_read_only(read_only.into());
        self
    }
    pub(crate) fn check_access(&self) -> Result<(), PropertyError> {
        if self.state.gate.is_read_only() {
            return Err(PropertyError::new(
                PropertyErrorKind::ReadOnly,
                crate::bundled_i18n::tr!("property-error-read-only"),
            ));
        }
        if self
            .state
            .version
            .borrow()
            .as_ref()
            .is_some_and(|(read, version)| read() != *version)
        {
            return Err(PropertyError::new(
                PropertyErrorKind::Stale,
                crate::bundled_i18n::tr!("property-error-revision-changed"),
            ));
        }
        Ok(())
    }
    /// Add reactive explanatory text.
    pub fn help(mut self, help: impl Into<MaybeSignal<String>>) -> Self {
        self.help = Some(help.into());
        self
    }
    /// Supply a host-owned atomic reset. It may restore different defaults on
    /// different selected targets, leaving the property mixed.
    pub fn reset_with(self, reset: impl Fn() -> Result<(), PropertyError> + 'static) -> Self {
        *self.state.default.borrow_mut() = Some(Rc::new(reset));
        self
    }
    /// The stable semantic property identity, independent of its label.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The deliberately uncommitted value, read-only. A custom editor binds
    /// `SignalBinding::with_writer(property.draft_signal(), ..)` over
    /// [`Self::set_draft`].
    pub fn draft_signal(&self) -> openapp_signals::ReadSignal<T> {
        self.state.draft.read_only()
    }
    /// Replace the uncommitted value; nothing reaches the source before Apply.
    pub fn set_draft(&self, value: T) {
        self.state.draft.set_if_changed(value);
    }
    /// Edit the uncommitted value in place; nothing reaches the source before Apply.
    pub fn update_draft(&self, update: impl FnOnce(&mut T)) {
        self.state.draft.update_if_changed(update);
    }
    /// The draft cell the crate's own editors bind.
    pub(crate) fn draft_cell(&self) -> Signal<T> {
        self.state.draft.clone()
    }
    /// Whether a draft differs from the last loaded editor value.
    pub fn is_dirty(&self) -> bool {
        self.state.draft.peek() != self.state.seed.peek()
    }
    /// Read the current validation/conflict message.
    /// `None` while there is nothing to report.
    pub fn error_signal(&self) -> openapp_signals::ReadSignal<Option<PropertyError>> {
        self.state.error.read_only()
    }
    /// The current error's message, empty when there is none: what the
    /// crate's own form rows and summaries display.
    pub(crate) fn error_text(&self) -> openapp_signals::ReadSignal<String> {
        let error = self.state.error.read_only();
        openapp_signals::derived(move || {
            error
                .get()
                .map(|e| e.message().to_owned())
                .unwrap_or_default()
        })
    }
    /// Successful effective edits; notifications run at the ordinary flush.
    pub fn applied(&self) -> Event<T> {
        self.state.applied.get()
    }
    fn refresh(&self) {
        let next = (self.state.read)();
        if let PropertyValueState::Value(value) = &next {
            self.state.draft.set_if_changed(value.clone());
            self.state.seed.set_if_changed(value.clone());
        } else {
            self.state.seed.set_if_changed(self.state.draft.peek());
        }
        *self.state.baseline.borrow_mut() = next;
        if let Some((reader, version)) = self.state.version.borrow_mut().as_mut() {
            *version = reader();
        }
        self.state.error.set_if_changed(None);
    }
    /// Read the authoritative source through its existing tracked callback.
    pub fn current(&self) -> PropertyValueState<T> {
        (self.state.read)()
    }

    /// Refresh an untouched draft from its tracked source; preserve dirty edits
    /// so Apply can reject a conflicting source or target generation.
    pub fn sync_if_clean(&self) -> bool {
        let next = (self.state.read)();
        let version_changed = self
            .state
            .version
            .borrow()
            .as_ref()
            .is_some_and(|(read, old)| read() != *old);
        let changed = next != *self.state.baseline.borrow() || version_changed;
        if !self.is_dirty() && changed {
            self.refresh();
            true
        } else {
            false
        }
    }
    /// Show `error` beside the editor. An empty message (the transitional
    /// message-only constructor's way to clear) clears it.
    pub(crate) fn report_error(&self, error: PropertyError) {
        let error = (!error.message.is_empty()).then_some(error);
        self.state.error.set_if_changed(error);
    }
    pub(crate) fn clear_error(&self) {
        self.state.error.set_if_changed(None);
    }
    pub(crate) fn rollback_after_failure(&self) {
        let error = self.state.error.peek();
        self.refresh();
        self.state.error.set_if_changed(error);
    }

    /// Cancel the draft and reload the current source.
    pub fn cancel(&self) {
        if let Some(p) = self.state.prepare.borrow().as_ref() {
            p.cancel();
        }
        self.refresh();
    }
    /// Prepare and atomically apply this session. Conflicts and invalid drafts
    /// retain the draft and return an error; untouched mixed values write nothing.
    ///
    /// `Ok(true)` when the source was written, `Ok(false)` when the draft was
    /// untouched. An error is also published on
    /// [`error_signal`](Self::error_signal) and, for a mounted editor, moves
    /// focus to it.
    pub fn apply(&self) -> Result<bool, PropertyError> {
        let result = (|| {
            self.check_access()?;
            if let Some(prepare) = self.state.prepare.borrow().as_ref() {
                prepare.prepare().map_err(|e| {
                    PropertyError::new(PropertyErrorKind::InvalidDraft, e.to_string())
                })?;
            }
            if !self.is_dirty() {
                return Ok(false);
            }
            let expected = self.state.baseline.borrow().clone();
            if matches!(expected, PropertyValueState::Unavailable(_)) {
                return Err(PropertyError::new(
                    PropertyErrorKind::Unavailable,
                    crate::bundled_i18n::tr!("property-error-unavailable"),
                ));
            }
            if (self.state.read)() != expected {
                return Err(PropertyError::new(
                    PropertyErrorKind::Stale,
                    crate::bundled_i18n::tr!("property-error-source-changed"),
                ));
            }
            let value = self.state.draft.peek();
            (self.state.apply)(&expected, value.clone())?;
            self.refresh();
            self.state.applied.fire(value);
            Ok(true)
        })();
        if let Err(e) = &result {
            self.state.error.set_if_changed(Some(e.clone()));
            if let Some((requester, target)) = *self.state.focus.borrow() {
                requester.request(target);
            }
        }
        result
    }
    /// Explicitly accept the shown value even when it equals the mixed-value
    /// seed. Useful for false, zero and empty string in a mixed editor.
    ///
    /// This is the one call that writes an untouched draft: on a
    /// [`Mixed`](PropertyValueState::Mixed) property it gives every target the
    /// value the editor shows. The editor's own Apply button calls
    /// [`apply`](Self::apply), which writes nothing there; wire this to a
    /// separate, explicit action. Refusals carry the same
    /// [kinds](PropertyError::kind) as `apply`, but the caller shows them:
    /// this neither sets [`error_signal`](Self::error_signal) nor moves focus.
    pub fn accept_value(&self) -> Result<(), PropertyError> {
        self.check_access()?;
        if let Some(p) = self.state.prepare.borrow().as_ref() {
            p.prepare()
                .map_err(|e| PropertyError::new(PropertyErrorKind::InvalidDraft, e.to_string()))?;
        }
        let expected = self.state.baseline.borrow().clone();
        if matches!(expected, PropertyValueState::Unavailable(_)) {
            return Err(PropertyError::new(
                PropertyErrorKind::Unavailable,
                crate::bundled_i18n::tr!("property-error-unavailable"),
            ));
        }
        if (self.state.read)() != expected {
            return Err(PropertyError::new(
                PropertyErrorKind::Stale,
                crate::bundled_i18n::tr!("property-error-source-changed"),
            ));
        }
        let value = self.state.draft.peek();
        if expected == PropertyValueState::Value(value.clone()) {
            return Ok(());
        }
        (self.state.apply)(&expected, value.clone())?;
        self.refresh();
        self.state.applied.fire(value);
        Ok(())
    }
    /// Reset through the host transaction, then reload the source.
    pub fn reset(&self) -> Result<(), PropertyError> {
        self.check_access()?;
        let reset = self.state.default.borrow().clone().ok_or_else(|| {
            PropertyError::new(
                PropertyErrorKind::NoDefault,
                crate::bundled_i18n::tr!("property-error-no-default"),
            )
        })?;
        if (self.state.read)() != *self.state.baseline.borrow() {
            return Err(PropertyError::new(
                PropertyErrorKind::Stale,
                crate::bundled_i18n::tr!("property-error-source-changed"),
            ));
        }
        match reset() {
            Ok(()) => {
                self.refresh();
                Ok(())
            }
            Err(e) => {
                self.state.error.set(Some(e.clone()));
                Err(e)
            }
        }
    }
    /// Render a custom ordinary widget against the draft, retaining its preparation.
    ///
    /// The column holds the labelled editor, a status line and the Apply,
    /// Cancel and (with [`reset_with`](Self::reset_with)) Reset buttons. Apply
    /// calls [`apply`](Self::apply): an untouched draft writes nothing, and a
    /// refusal is shown beside the editor, which takes focus.
    pub fn editor(
        &self,
        editor: impl Widget + 'static,
        preparation: Option<EditorPreparation>,
    ) -> Column {
        *self.state.prepare.borrow_mut() = preparation;
        let source = self.state.clone();
        let disabled = MaybeSignal::computed(move || {
            source.gate.is_read_only()
                || matches!((source.read)(), PropertyValueState::Unavailable(_))
        });
        let field = form_field(
            self.label.clone(),
            self.help.clone(),
            self.error_text(),
            column().disabled(disabled.clone()).child(editor),
        );
        let window = openapp_widget::build_arena::current_build_arena().and_then(|a| {
            a.try_borrow()
                .ok()
                .and_then(|arena| arena.owning_window_raw())
        });
        if window.is_some_and(|id| id != 0) {
            if let Some(target) = field.focus_click_target {
                *self.state.focus.borrow_mut() = Some((openapp_widget::focus_requester(), target));
            }
        }
        let state = self.clone();
        effect(move || {
            state.sync_if_clean();
        });
        let apply = button(crate::bundled_i18n::tr!("property-apply").into_owned());
        let session = self.clone();
        apply.clicked().listen(move |_| {
            // `apply` shows its own refusal beside the editor and focuses it.
            let _ = session.apply();
        });
        let cancel = button(crate::bundled_i18n::tr!("property-cancel").into_owned());
        let session = self.clone();
        cancel.clicked().listen(move |_| session.cancel());
        let mut actions = row().child(apply).child(cancel);
        if self.state.default.borrow().is_some() {
            let reset = button(crate::bundled_i18n::tr!("property-reset").into_owned());
            let session = self.clone();
            reset.clicked().listen(move |_| {
                let _ = session
                    .reset()
                    .map_err(|e| session.state.error.set(Some(e)));
            });
            actions = actions.child(reset);
        }
        let source = self.state.clone();
        let status = derived(move || match (source.read)() {
            PropertyValueState::Mixed => crate::bundled_i18n::tr!("property-mixed").into_owned(),
            PropertyValueState::Unavailable(reason) => reason,
            _ => String::new(),
        });
        column()
            .child(field)
            .child(text(status))
            .child(actions.disabled(disabled))
    }
}
impl<T: Clone + Eq + Send + 'static> Property<T> {
    /// Build a closed choice editor preserving typed IDs and localized labels.
    pub fn choice(&self, choices: Vec<(T, MaybeSignal<String>)>) -> Column {
        self.editor(crate::dropdown(self.draft_cell()).options(choices), None)
    }
}
impl<T: crate::Number + Send> Property<Option<T>> {
    /// Edit an optional primitive number; None remains distinct from Mixed.
    pub fn optional_number(&self) -> Column {
        let field = crate::number_field(self.draft_cell());
        let p = field.preparation();
        self.editor(field, Some(p))
    }
}
impl Property<String> {
    /// Build the existing bound text editor with IME-safe preparation.
    pub fn text(&self) -> Column {
        let builder = crate::text_field_bound(self.draft_cell());
        let handle = builder.handle();
        self.editor(builder.build(), Some(handle.preparation()))
    }
}
impl Property<bool> {
    /// Build the existing checkbox against this draft.
    pub fn checkbox(&self) -> Column {
        self.editor(crate::checkbox(self.label.clone(), self.draft_cell()), None)
    }
}
impl<T: crate::Number + Send> Property<T> {
    /// Build the typed locale-aware numeric editor without an f64 conversion.
    pub fn number(&self) -> Column {
        let field = crate::number_field(self.draft_cell());
        let prepare = field.preparation();
        self.editor(field, Some(prepare))
    }
}
impl Property<openapp_paint::Color> {
    /// Build the existing color picker against this draft.
    pub fn color(&self) -> Column {
        self.editor(crate::color_picker(self.draft_cell()), None)
    }
}
/// Bounded searchable inspector composition. Each property's draft owner lives
/// outside its keyed row, so removing a search result does not lose its draft.
type InspectorRow = (
    String,
    MaybeSignal<String>,
    Rc<dyn Fn() -> Column>,
    Rc<dyn Fn() -> bool>,
);

/// A searchable bounded collection of ordinary property editors.
///
/// Started by [`property_inspector`](fn@crate::property_inspector); each row is bound to one [`Property`].
pub struct PropertyInspector {
    rows: Vec<InspectorRow>,
    search: openapp_signals::SignalBinding<String>,
}
impl Default for PropertyInspector {
    fn default() -> Self {
        Self::new()
    }
}
impl PropertyInspector {
    /// Start an empty inspector.
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            search: Signal::new(String::new()).into(),
        }
    }
    /// Refuse an ID another row of this inspector already uses.
    fn check_unique(&self, id: &str) -> Result<(), PropertyError> {
        if self.rows.iter().any(|r| r.0 == id) {
            return Err(PropertyError::new(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("property-error-duplicate-id", id = id.to_owned())
                    .into_owned(),
            ));
        }
        Ok(())
    }
    /// Add a stable property row. A duplicate ID is refused.
    pub fn property(
        mut self,
        id: impl Into<String>,
        label: impl Into<MaybeSignal<String>>,
        view: impl Fn() -> Column + 'static,
    ) -> Result<Self, PropertyError> {
        let id = id.into();
        self.check_unique(&id)?;
        self.rows
            .push((id, label.into(), Rc::new(view), Rc::new(|| false)));
        Ok(self)
    }
    /// Add a typed session and keep its dirty row visible during search.
    pub fn property_session<T: Clone + PartialEq + Send + 'static>(
        mut self,
        property: Property<T>,
        view: impl Fn(&Property<T>) -> Column + 'static,
    ) -> Result<Self, PropertyError> {
        let id = property.id().to_owned();
        self.check_unique(&id)?;
        let label = property.label.clone();
        let dirty = property.clone();
        self.rows.push((
            id,
            label,
            Rc::new(move || view(&property)),
            Rc::new(move || dirty.state.draft.get() != dirty.state.seed.get()),
        ));
        Ok(self)
    }
    /// Add a titled group of ordinary property rows. A duplicate ID is refused.
    pub fn group(
        self,
        id: impl Into<String>,
        title: impl Into<MaybeSignal<String>>,
        view: impl Fn() -> Column + 'static,
    ) -> Result<Self, PropertyError> {
        let title = title.into();
        let header = title.clone();
        self.property(id, title, move || {
            column().child(crate::group_box(header.clone()).body(view()))
        })
    }
    /// Share the inspector's search state with application chrome.
    pub fn search(mut self, search: impl Into<openapp_signals::SignalBinding<String>>) -> Self {
        let search = search.into();
        self.search = search;
        self
    }
    /// Build real child widgets through the framework's existing keyed mount.
    pub fn build(self) -> Column {
        let search = self.search.clone();
        let rows = Rc::new(self.rows);
        let source = rows.clone();
        let visible = move || {
            let query = search.get().to_lowercase();
            source
                .iter()
                .filter(|r| (r.3)() || r.1.get().to_lowercase().contains(&query))
                .map(|r| r.0.clone())
                .collect()
        };
        column()
            .child(crate::labeled(
                crate::bundled_i18n::tr!("property-search").into_owned(),
                crate::text_field_bound(self.search).build(),
            ))
            .child(crate::keyed_form(visible, Clone::clone, move |id| {
                let row = rows.iter().find(|r| &r.0 == id).expect("visible property");
                (row.2)()
            }))
    }
}
/// Start a searchable property inspector.
///
/// Add rows with its property builders and finish with `build`; each row edits one [`Property`].
pub fn property_inspector() -> PropertyInspector {
    PropertyInspector::new()
}

/// The refusal a document-widget handle gives before any widget given it has
/// mounted: there is nothing to command yet.
pub(crate) fn unattached_handle_error() -> PropertyError {
    PropertyError::new(
        PropertyErrorKind::Unavailable,
        crate::bundled_i18n::tr!("property-error-unavailable"),
    )
}

/// The one-shot event a handle hands out while no widget is attached: it
/// follows the first attach and every re-attach, so a subscription taken on a
/// handle made before its widget hears that widget's occurrences. While a
/// widget is attached the handle returns that widget's own event instead.
pub(crate) struct HandleEvent<T: Clone + Send + 'static> {
    event: crate::lazy_event::LazyEvent<T>,
    /// The followed widget's event, keyed by its control's address.
    link: std::cell::RefCell<Option<(usize, openapp_signals::EventSubscription)>>,
}
impl<T: Clone + Send + 'static> HandleEvent<T> {
    pub(crate) fn new() -> Rc<Self> {
        Rc::new(Self {
            event: crate::lazy_event::LazyEvent::new(),
            link: std::cell::RefCell::new(None),
        })
    }
    /// The event an unattached handle hands out.
    pub(crate) fn event(&self) -> Event<T> {
        self.event.get()
    }
    /// Relay `source` (the event of the control at `key`), replacing any
    /// earlier widget's relay. Following the same control again is a no-op.
    /// Nothing is subscribed while nobody took the unattached event.
    pub(crate) fn follow(self: &Rc<Self>, key: usize, source: impl FnOnce() -> Event<T>) {
        if !self.event.is_armed() || self.link.borrow().as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let weak = Rc::downgrade(self);
        let subscription = source().subscribe(move |value: &T| {
            if let Some(relay) = weak.upgrade() {
                relay.event.fire(value.clone());
            }
        });
        *self.link.borrow_mut() = Some((key, subscription));
    }
}
