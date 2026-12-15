//! Typed multiple choices composed from the existing Combobox and keyed Chips.
use crate::{chip, chip_group, column, form_field, row, text, ButtonVariant, Column};
use openapp_signals::{Event, MaybeSignal, ReadSignal, Signal, SignalBinding};
use openapp_widget::Accessible;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A suggestion's durable identity and presentation. Labels need not be unique.
///
/// Passed to [`token_field`](crate::token_field) and [`multi_select`](crate::multi_select) as the list a typed query is matched against.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TokenOption<K> {
    /// Application identity; never inferred from its display label.
    pub key: K,
    /// Display/search text.
    pub label: String,
    /// Whether this option can be added. Existing selections are retained.
    pub enabled: bool,
    /// Whether an existing token can be removed.
    pub removable: bool,
}
impl<K> TokenOption<K> {
    /// An enabled, removable suggestion.
    pub fn new(key: K, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            enabled: true,
            removable: true,
        }
    }
}
/// A token operation refused without changing the committed selection.
///
/// Returned by [`TokenFieldHandle::add`](crate::TokenFieldHandle::add), [`TokenFieldHandle::remove`](crate::TokenFieldHandle::remove) and [`TokenFieldHandle::clear`](crate::TokenFieldHandle::clear).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenFieldError {
    /// The field was dropped, or this handle was made with
    /// [`TokenFieldHandle::new`](crate::TokenFieldHandle::new) and no field
    /// given it has mounted yet.
    Retired,
    /// The control is disabled or read-only.
    ReadOnly,
    /// The source contains duplicate selected keys or duplicate option keys.
    InvalidSource,
    /// This identity is already selected.
    Duplicate,
    /// The option disappeared or does not accept this operation.
    Unavailable,
    /// The configured maximum would be exceeded.
    Limit,
    /// An application resolver refused the spelling.
    InvalidInput(String),
}
impl std::fmt::Display for TokenFieldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Retired => crate::bundled_i18n::tr!("token-retired").into_owned(),
            Self::ReadOnly => crate::bundled_i18n::tr!("token-read-only").into_owned(),
            Self::InvalidSource => crate::bundled_i18n::tr!("token-invalid-source").into_owned(),
            Self::Duplicate => crate::bundled_i18n::tr!("token-duplicate").into_owned(),
            Self::Unavailable => crate::bundled_i18n::tr!("token-unavailable").into_owned(),
            Self::Limit => crate::bundled_i18n::tr!("token-limit").into_owned(),
            Self::InvalidInput(message) => message.clone(),
        };
        f.write_str(&message)
    }
}
impl std::error::Error for TokenFieldError {}

type Resolver<K> = Rc<dyn Fn(&str) -> Result<K, TokenFieldError>>;
struct State<K: Clone + Eq + Send + 'static> {
    alive: Cell<bool>,
    bounds: openapp_widget::GeometryBounds,
    selected: SignalBinding<Vec<K>>,
    validity: openapp_signals::ReadObserver,
    valid: Cell<Option<bool>>,
    options: ReadSignal<Vec<TokenOption<K>>>,
    query: Signal<String>,
    gate: std::rc::Rc<crate::editor::EditGate>,
    label: RefCell<MaybeSignal<String>>,
    maximum: Cell<Option<usize>>,
    resolver: RefCell<Option<Resolver<K>>>,
    #[allow(clippy::type_complexity)]
    fallback: RefCell<Rc<dyn Fn(&K) -> String>>,
    error: Signal<Option<TokenFieldError>>,
    /// The visible error (`error`, or an invalid source), minted once.
    shown_error: std::cell::OnceCell<ReadSignal<Option<TokenFieldError>>>,
    /// `selected` as a read signal, minted once (a projected binding's
    /// `read_only` mints a derived per call).
    selected_view: std::cell::OnceCell<ReadSignal<Vec<K>>>,
    status: Signal<String>,
    changed: crate::lazy_event::LazyEvent<Vec<K>>,
    input: RefCell<Option<Rc<RefCell<Option<crate::combobox::InputHandle>>>>>,
    chips: RefCell<Option<crate::chip::ChipFocus<K>>>,
    focus: RefCell<Option<openapp_widget::FocusRequester>>,
}
impl<K: Clone + Eq + Send + 'static> State<K> {
    fn shown_error(&self) -> ReadSignal<Option<TokenFieldError>> {
        self.shown_error
            .get()
            .expect("minted at construction")
            .clone()
    }
    fn selected_view(&self) -> ReadSignal<Vec<K>> {
        self.selected_view
            .get()
            .expect("minted at construction")
            .clone()
    }
    fn valid_source(&self, tracked: bool) -> bool {
        if tracked {
            let _ = self.selected.get();
            let _ = self.options.get();
        }
        if self.valid.get().is_none() || self.validity.is_dirty() {
            let revision = self.validity.revision();
            let valid = self.validity.track(|| {
                let selected = self.selected.get();
                let options = self.options.get();
                !selected
                    .iter()
                    .enumerate()
                    .any(|(i, k)| selected[..i].contains(k))
                    && !options
                        .iter()
                        .enumerate()
                        .any(|(i, o)| options[..i].iter().any(|p| p.key == o.key))
            });
            self.valid.set(Some(valid));
            self.validity.acknowledge(revision);
        }
        self.valid.get().unwrap_or(false)
    }

    fn editable(&self) -> Result<(), TokenFieldError> {
        if !self.alive.get() {
            return Err(TokenFieldError::Retired);
        }
        if !self.gate.permits_edit() {
            return Err(TokenFieldError::ReadOnly);
        }
        if !self.valid_source(false) {
            return Err(TokenFieldError::InvalidSource);
        }
        Ok(())
    }
    fn label_for(&self, key: &K) -> String {
        self.options
            .get()
            .iter()
            .find(|o| &o.key == key)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| (self.fallback.borrow())(key))
    }
    fn removable(&self, key: &K) -> bool {
        self.options
            .get()
            .iter()
            .find(|o| &o.key == key)
            .is_none_or(|o| o.removable)
    }
    fn report<T>(&self, result: Result<T, TokenFieldError>) -> Result<T, TokenFieldError> {
        if self.alive.get() {
            self.error.set_if_changed(result.as_ref().err().cloned());
        }
        result
    }
    fn write(&self, next: Vec<K>) -> Result<bool, TokenFieldError> {
        let changed = self.selected.set_if_changed(next.clone());
        if self.selected.peek() != next {
            return Err(TokenFieldError::Unavailable);
        }
        if changed {
            self.changed.fire(next);
        }
        Ok(changed)
    }
    fn add(&self, key: K, resolved: bool) -> Result<bool, TokenFieldError> {
        self.report((|| {
            self.editable()?;
            let mut next = self.selected.peek();
            if next.contains(&key) {
                return Err(TokenFieldError::Duplicate);
            }
            if self.maximum.get().is_some_and(|max| next.len() >= max) {
                return Err(TokenFieldError::Limit);
            }
            match self.options.peek().iter().find(|o| o.key == key) {
                Some(option) if !option.enabled => return Err(TokenFieldError::Unavailable),
                None if !resolved => return Err(TokenFieldError::Unavailable),
                _ => {}
            }
            let label = self.label_for(&key);
            next.push(key);
            let changed = self.write(next)?;
            if changed {
                self.status
                    .set(crate::bundled_i18n::tr!("token-added", item = label).into_owned());
            }
            Ok(changed)
        })())
    }
    fn remove(&self, key: &K) -> Result<bool, TokenFieldError> {
        self.report((|| {
            self.editable()?;
            if !self.removable(key) {
                return Err(TokenFieldError::Unavailable);
            }
            let mut next = self.selected.peek();
            let Some(index) = next.iter().position(|k| k == key) else {
                return Ok(false);
            };
            let label = self.label_for(key);
            next.remove(index);
            let changed = self.write(next)?;
            if changed {
                self.status
                    .set(crate::bundled_i18n::tr!("token-removed", item = label).into_owned());
            }
            Ok(changed)
        })())
    }
    fn focus_input(&self) {
        if let Some(id) = self
            .input
            .borrow()
            .as_ref()
            .and_then(|input| input.borrow().as_ref().and_then(|h| h.widget_id()))
        {
            if let Some(focus) = *self.focus.borrow() {
                focus.request(id)
            }
        }
    }
}
/// Commands and read-only observations over the original bound selection.
///
/// Create one up front with [`TokenFieldHandle::new`] and give it to a field
/// with [`TokenField::with_handle`](crate::TokenField::with_handle), or take
/// one from a built field with [`TokenField::handle`](crate::TokenField::handle).
///
/// - **A handle taken with [`TokenField::handle`](crate::TokenField::handle)**
///   is attached to that field at once. Its commands edit the bound selection
///   and its signals read it from then on, also before the field is in a
///   window: the selection is the application's own state, so `add`, `remove`
///   and `clear` need no mount.
/// - **A handle made with [`TokenFieldHandle::new`]** is inert until a field
///   given it mounts: commands refuse with
///   [`TokenFieldError::Retired`](crate::TokenFieldError::Retired), and the
///   signals read no keys, an empty query and no error.
/// - **On a rebuild**, the new field given the same handle attaches when it
///   mounts; signals and events taken before the first attach follow it.
/// - **After its field is dropped**, the handle keeps that field, which
///   refuses as retired.
///
/// The `*_signal()` accessors mint nothing per call: attached, they return the
/// field's own signals; before the first attach, one cached signal per
/// accessor that follows the attach. A signal taken while attached belongs to
/// that field: after a rebuild, take it again.
#[derive(Clone)]
pub struct TokenFieldHandle<K: Clone + Eq + Send + 'static> {
    slot: openapp_widget::__private::HandleSlot<State<K>>,
    changed: Rc<crate::property_inspector::HandleEvent<Vec<K>>>,
    /// Bumped on every attach: wakes the unattached `selected_signal`, which
    /// cannot use the slot's cache (`K` is only `Eq`, not `MemoEq`).
    attaches: Signal<u64>,
    selected: Rc<std::cell::OnceCell<ReadSignal<Vec<K>>>>,
}
impl<K: Clone + Eq + Send + 'static> Default for TokenFieldHandle<K> {
    fn default() -> Self {
        Self::new()
    }
}
impl<K: Clone + Eq + Send + 'static> crate::PrepareEditor for TokenFieldHandle<K> {
    /// A typed query that names no option yet is an unfinished edit: the
    /// field takes focus and refuses.
    fn prepare(&self) -> Result<(), crate::EditorPreparationError> {
        if let Some(input) = self.input() {
            if let Err(error) = input.preparation().prepare() {
                self.focus();
                return Err(error);
            }
        }
        if !self.query_signal().peek().is_empty() {
            self.focus();
            return Err(crate::EditorPreparationError::Invalid);
        }
        Ok(())
    }
    fn cancel(&self) {
        if let Some(input) = self.input() {
            input.preparation().cancel();
            input.set_text("");
        }
    }
}

impl<K: Clone + Eq + Send + 'static> TokenFieldHandle<K> {
    /// A handle with no field yet: inert until a field given it with
    /// [`TokenField::with_handle`](crate::TokenField::with_handle) mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            changed: crate::property_inspector::HandleEvent::new(),
            attaches: Signal::new(0),
            selected: Rc::new(std::cell::OnceCell::new()),
        }
    }
    fn attached_to(state: &Rc<State<K>>) -> Self {
        let handle = Self::new();
        handle.attach(state);
        handle
    }
    fn attach(&self, state: &Rc<State<K>>) {
        let same = self
            .slot
            .current()
            .is_some_and(|current| Rc::ptr_eq(&current, state));
        self.slot.attach(state.clone());
        if !same {
            self.attaches.update(|n| *n = n.wrapping_add(1));
        }
        let source = state.clone();
        self.changed
            .follow(Rc::as_ptr(state) as usize, move || source.changed.get());
    }
    fn state(&self) -> Result<Rc<State<K>>, TokenFieldError> {
        self.slot.current().ok_or(TokenFieldError::Retired)
    }
    /// Prepare this field before a form applies: a pending query refuses,
    /// and a cancel discards it.
    pub fn preparation(&self) -> crate::EditorPreparation {
        crate::EditorPreparation::new(self.clone())
    }
    /// Observe committed keys, including application writes.
    pub fn selected_signal(&self) -> ReadSignal<Vec<K>> {
        if let Some(state) = self.slot.current() {
            return state.selected_view();
        }
        self.selected
            .get_or_init(|| {
                let (slot, attaches) = (self.slot.clone(), self.attaches.clone());
                openapp_signals::derived_with_eq(
                    |a: &Vec<K>, b: &Vec<K>| a == b,
                    move || {
                        let _ = attaches.get();
                        slot.current()
                            .map(|s| s.selected_view().get())
                            .unwrap_or_default()
                    },
                )
            })
            .clone()
    }
    /// Observe the native editor's query, independently of committed keys.
    pub fn query_signal(&self) -> ReadSignal<String> {
        self.slot
            .signal("query", |s| s.query.read_only(), String::new)
    }
    /// Read the latest visible validation error; `None` while there is nothing to report.
    pub fn error_signal(&self) -> ReadSignal<Option<TokenFieldError>> {
        self.slot.signal("error", |s| s.shown_error(), || None)
    }
    /// One occurrence per effective user/command selection write.
    pub fn changed(&self) -> Event<Vec<K>> {
        match self.slot.current() {
            Some(state) => state.changed.get(),
            None => self.changed.event(),
        }
    }
    /// Add a current enabled suggestion. Duplicate identities are refused.
    pub fn add(&self, key: K) -> Result<bool, TokenFieldError> {
        self.state()?.add(key, false)
    }
    /// Remove a currently removable token; absent keys are a no-op.
    pub fn remove(&self, key: &K) -> Result<bool, TokenFieldError> {
        self.state()?.remove(key)
    }
    /// Remove all removable tokens in one write, preserving locked identities.
    pub fn clear(&self) -> Result<bool, TokenFieldError> {
        let state = self.state()?;
        state.report((|| {
            state.editable()?;
            let next = state
                .selected
                .peek()
                .into_iter()
                .filter(|k| !state.removable(k))
                .collect();
            let changed = state.write(next)?;
            if changed {
                state
                    .status
                    .set(crate::bundled_i18n::tr!("token-cleared").into_owned());
                state.focus_input();
            }
            Ok(changed)
        })())
    }
    /// Focus the original query editor, when mounted.
    pub fn focus(&self) {
        let Some(state) = self.slot.current() else {
            return;
        };
        if state.alive.get() {
            state.focus_input()
        }
    }
    /// The original editor handle; no additional buffer or history is created.
    pub fn input(
        &self,
    ) -> Option<crate::TextFieldHandle<openapp_text::EditHistory<openapp_text::GapBuffer>>> {
        let state = self.slot.current()?;
        if !state.alive.get() {
            return None;
        }
        state
            .input
            .borrow()
            .as_ref()
            .and_then(|input| input.borrow().clone())
    }
}
/// A labeled group of real removable Chips and a trailing native query Combobox.
/// Construct in a window build session, as with other adopting composites.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct TokenField<K: Clone + Eq + Send + 'static> {
    body: Column,
    state: Rc<State<K>>,
    handle: Option<TokenFieldHandle<K>>,
}
impl<K: Clone + Eq + Send + 'static> TokenField<K> {
    /// Bind ordered unique keys and a reactive suggestion pool. Neither is copied
    /// into a second writable selection/options model. Free-text creation is off.
    pub fn new(
        selected: impl Into<SignalBinding<Vec<K>>>,
        options: impl Into<ReadSignal<Vec<TokenOption<K>>>>,
    ) -> Self {
        let state = Rc::new(State {
            alive: Cell::new(true),
            bounds: openapp_widget::GeometryBounds::default(),
            selected: selected.into(),
            validity: openapp_signals::ReadObserver::new(),
            valid: Cell::new(None),
            options: options.into(),
            query: Signal::new(String::new()),
            gate: crate::editor::EditGate::new(),
            label: RefCell::new(MaybeSignal::value(
                crate::bundled_i18n::tr!("token-title").into_owned(),
            )),
            maximum: Cell::new(None),
            resolver: RefCell::new(None),
            fallback: RefCell::new(Rc::new(|_| {
                crate::bundled_i18n::tr!("token-missing-label").into_owned()
            })),
            error: Signal::new(None),
            shown_error: std::cell::OnceCell::new(),
            selected_view: std::cell::OnceCell::new(),
            status: Signal::new(String::new()),
            changed: Default::default(),
            input: RefCell::new(None),
            chips: RefCell::new(None),
            focus: RefCell::new(None),
        });
        let _ = state.selected_view.set(state.selected.read_only());
        let _ = state.shown_error.set({
            let weak = Rc::downgrade(&state);
            openapp_signals::derived(move || {
                let s = weak.upgrade()?;
                if !s.valid_source(true) {
                    Some(TokenFieldError::InvalidSource)
                } else {
                    s.error.get()
                }
            })
        });
        let combo = crate::Combobox::new(state.query.clone())
            .options(state.options.clone())
            .option_label(|o: &TokenOption<K>| o.label.clone())
            .allow_freeform(true);
        *state.input.borrow_mut() = Some(combo.composite_input());
        let weak = Rc::downgrade(&state);
        let chips = chip_group(state.selected.clone())
            .chip_builder({
                let weak = weak.clone();
                move |key: &K| {
                    let label_key = key.clone();
                    let disabled_key = key.clone();
                    let (label, disabled) = (weak.clone(), weak.clone());
                    chip(MaybeSignal::computed(move || {
                        label
                            .upgrade()
                            .map_or_else(String::new, |s| s.label_for(&label_key))
                    }))
                    .removable(true)
                    .disabled(MaybeSignal::computed(move || {
                        disabled.upgrade().is_none_or(|s| {
                            s.gate.disabled_source().get()
                                || s.gate.is_read_only()
                                || !s.valid_source(true)
                                || !s.removable(&disabled_key)
                        })
                    }))
                }
            })
            .input_exit({
                let weak = weak.clone();
                move || {
                    if let Some(s) = weak.upgrade() {
                        s.focus_input()
                    }
                }
            });
        *state.chips.borrow_mut() = Some(chips.focus_handle());
        chips.removed().listen({
            let weak = weak.clone();
            move |(_, key)| {
                if let Some(s) = weak.upgrade() {
                    if s.remove(key).unwrap_or(false) {
                        if let Some(chips) = s.chips.borrow().as_ref() {
                            chips.after_removal(key)
                        }
                    }
                }
            }
        });
        let (enabled, choice, query, configure) =
            (weak.clone(), weak.clone(), weak.clone(), weak.clone());
        let combo = combo
            .row_enabled(move |option| {
                enabled.upgrade().is_some_and(|s| {
                    let selected = s.selected.get();
                    let disabled = s.gate.disabled_source().get() || s.gate.is_read_only();
                    !disabled
                        && option.enabled
                        && s.editable().is_ok()
                        && !selected.contains(&option.key)
                        && s.maximum.get().is_none_or(|max| selected.len() < max)
                })
            })
            .composite_commits(
                move |option| {
                    choice
                        .upgrade()
                        .is_some_and(|s| s.add(option.key.clone(), false).unwrap_or(false))
                },
                move |raw| {
                    query.upgrade().is_some_and(|s| {
                        let result = (|| {
                            s.editable()?;
                            let resolver = s
                                .resolver
                                .borrow()
                                .clone()
                                .ok_or(TokenFieldError::Unavailable)?;
                            if raw.trim().is_empty() {
                                return Err(TokenFieldError::Unavailable);
                            }
                            let key = resolver(raw)?;
                            s.add(key, true)
                        })();
                        s.report(result).unwrap_or(false)
                    })
                },
                move |field| {
                    let Some(s) = configure.upgrade() else {
                        return field;
                    };
                    let handle = field.handle();
                    let policy = handle.clone();
                    let claim = MaybeSignal::computed(move || {
                        if policy.text().is_empty() && policy.composition_range().is_none() {
                            crate::KeyClaim::Only(vec![
                                openapp_platform::Key::Backspace,
                                openapp_platform::Key::ArrowLeft,
                                openapp_platform::Key::ArrowRight,
                            ])
                        } else {
                            crate::KeyClaim::Observe
                        }
                    });
                    let field = field.keys(claim);
                    let weak = Rc::downgrade(&s);
                    field.key_claimed().listen(move |event| {
                        if event.repeat {
                            return;
                        }
                        if let Some(s) = weak.upgrade() {
                            if s.editable().is_err() {
                                return;
                            }
                            let key = s
                                .bounds
                                .direction()
                                .unwrap_or(openapp_geo::LayoutDirection::Ltr)
                                .horizontal_key(&event.key);
                            let backward = matches!(
                                key,
                                openapp_platform::Key::Backspace | openapp_platform::Key::ArrowLeft
                            );
                            if backward {
                                if let Some(chips) = s.chips.borrow().as_ref() {
                                    chips.last();
                                }
                            }
                        }
                    });
                    let read = Rc::downgrade(&s);
                    field.read_only(MaybeSignal::computed(move || {
                        read.upgrade().is_none_or(|s| s.gate.is_read_only())
                    }))
                },
            )
            .disabled({
                let weak = weak.clone();
                MaybeSignal::computed(move || {
                    weak.upgrade()
                        .is_none_or(|s| s.gate.disabled_source().get())
                })
            })
            .accessibility_label({
                let weak = weak.clone();
                MaybeSignal::computed(move || {
                    weak.upgrade()
                        .map_or_else(String::new, |s| s.label.borrow().get())
                })
            });
        let label = {
            let weak = weak.clone();
            MaybeSignal::computed(move || {
                weak.upgrade()
                    .map_or_else(String::new, |s| s.label.borrow().get())
            })
        };
        let handle = TokenFieldHandle::attached_to(&state);
        let clear = crate::button(crate::bundled_i18n::tr!("token-clear").into_owned())
            .variant(ButtonVariant::Toolbar)
            .disabled({
                let weak = weak.clone();
                MaybeSignal::computed(move || {
                    weak.upgrade().is_none_or(|s| {
                        s.gate.disabled_source().get()
                            || s.gate.is_read_only()
                            || s.selected.get().iter().all(|k| !s.removable(k))
                    })
                })
            });
        clear.clicked().listen(move |_| {
            let _ = handle.clear();
        });
        let body = column()
            .gap(openapp_style::SpacingStep::Sm)
            .accessibility_role(openapp_a11y::AxRole::Generic)
            .accessibility_label(label.clone())
            .child(text(label))
            .child(chips)
            .child(form_field(
                crate::bundled_i18n::tr!("token-query").into_owned(),
                None,
                {
                    let error = state.shown_error();
                    openapp_signals::derived(move || {
                        error.get().map(|e| e.to_string()).unwrap_or_default()
                    })
                },
                combo,
            ))
            .child(row().child(clear))
            .child(text(state.status.clone()).live_region(openapp_a11y::AxLiveRegion::Polite));
        Self {
            body,
            state,
            handle: None,
        }
    }
    /// Visible group label and native query name, both reactive.
    pub fn label(self, label: impl Into<MaybeSignal<String>>) -> Self {
        *self.state.label.borrow_mut() = label.into();
        self
    }
    /// Disable interaction, retaining visible values.
    pub fn disabled(self, value: impl Into<MaybeSignal<bool>>) -> Self {
        self.state.gate.set_disabled(value.into());
        self
    }
    /// Retain readable query/tokens while refusing selection edits.
    pub fn read_only(self, value: impl Into<MaybeSignal<bool>>) -> Self {
        self.state.gate.set_read_only(value.into());
        self
    }
    /// Limit additions; existing over-limit selections are retained and removable.
    pub fn maximum(self, maximum: usize) -> Self {
        self.state.maximum.set(Some(maximum));
        self
    }
    /// Resolve explicit free-text Enter into an application key. Never runs on blur/Tab.
    pub fn resolve_text(
        self,
        resolver: impl Fn(&str) -> Result<K, TokenFieldError> + 'static,
    ) -> Self {
        *self.state.resolver.borrow_mut() = Some(Rc::new(resolver));
        self
    }
    /// Label a selected key absent from the current suggestion pool.
    pub fn fallback_label(self, label: impl Fn(&K) -> String + 'static) -> Self {
        *self.state.fallback.borrow_mut() = Rc::new(label);
        self
    }
    /// A [`TokenFieldHandle`] attached to this field now: its commands work
    /// from this call on, before the field mounts too. For a handle that must
    /// exist before the field (or outlive a rebuild), use [`Self::with_handle`].
    pub fn handle(&self) -> TokenFieldHandle<K> {
        TokenFieldHandle::attached_to(&self.state)
    }
    /// Attach `handle` to this field when it mounts (see [`TokenFieldHandle`]
    /// for the before/after-mount contract).
    pub fn with_handle(mut self, handle: &TokenFieldHandle<K>) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}
impl<K: Clone + Eq + Send + 'static> Drop for TokenField<K> {
    fn drop(&mut self) {
        self.state.alive.set(false);
    }
}
/// Construct the shared typed token selector; free-text creation is opt-in.
///
/// The same widget as [`TokenField::new`](crate::TokenField::new). Typed text is added only through
/// [`TokenField::resolve_text`](crate::TokenField::resolve_text); without a resolver the field
/// offers the listed options alone. [`multi_select`](crate::multi_select) is the same constructor
/// under the name a fixed list of choices reads better with.
pub fn token_field<K: Clone + Eq + Send + 'static>(
    selected: impl Into<SignalBinding<Vec<K>>>,
    options: impl Into<ReadSignal<Vec<TokenOption<K>>>>,
) -> TokenField<K> {
    TokenField::new(selected, options)
}
/// [`token_field`](crate::token_field) under another name, with the exact same implementation.
///
/// Use the name when every choice is known in advance. Nothing closes the list: like `token_field`
/// it accepts only listed options until [`TokenField::resolve_text`](crate::TokenField::resolve_text)
/// is set, and a resolver set on it adds typed text all the same.
pub fn multi_select<K: Clone + Eq + Send + 'static>(
    selected: impl Into<SignalBinding<Vec<K>>>,
    options: impl Into<ReadSignal<Vec<TokenOption<K>>>>,
) -> TokenField<K> {
    TokenField::new(selected, options)
}

use openapp_widget::Widget;
impl<K: Clone + Eq + Send + 'static> openapp_widget::Renderable for TokenField<K> {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(c, b)
    }
}
impl<K: Clone + Eq + Send + 'static> Widget for TokenField<K> {
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.state.gate.disabled_source())
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(handle) = &self.handle {
            handle.attach(&self.state);
        }
        *self.state.focus.borrow_mut() = mount.focus_requester();
        self.body.mount(mount);
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.state.bounds))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn prepare_geometry(
        &self,
        c: &openapp_widget::GeometryCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(c, b)
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn children(&self, o: &mut Vec<openapp_geo::WidgetId>) {
        openapp_widget::Widget::children(&self.body, o)
    }
    fn register_children(&mut self, a: &mut openapp_widget::WidgetArena) {
        self.body.register_children(a)
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.body.forget_child(id)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        c: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.body.layout_style_resolved(c)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
    }
}
impl<K: Clone + Eq + Send + 'static> openapp_widget::Sizable for TokenField<K> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl<K: Clone + Eq + Send + 'static> openapp_style::Styleable for TokenField<K> {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots(&self.body)
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots_mut(&mut self.body)
    }
    fn supports(&self, t: openapp_style::StyleTarget) -> bool {
        openapp_style::Styleable::supports(&self.body, t)
    }
}
impl<K: Clone + Eq + Send + 'static> openapp_widget::Accessible for TokenField<K> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        openapp_widget::Accessible::ax_decl_mut(&mut self.body)
    }
}
