//! [`FontPicker`] — a font-family picker that wraps a
//! [`Combobox<String>`](crate::Combobox) bound to the caller's chosen family
//! name (a `Signal<String>`, or any `SignalBinding<String>` such as a field
//! projected out of a larger app state).
//!
//! `FontPicker` is a THIN adapter, not a re-implementation: it inherits the
//! `Combobox`'s entire popup/list/keyboard/write-back machinery and adds only
//! the three pieces a font picker genuinely needs:
//!
//! 1. **The DEFAULT options list is the host enumeration — computed lazily.**
//!    The default source CALLS
//!    [`openapp_text::available_font_families()`](openapp_text::available_font_families)
//!    never a hardcoded `vec![…]` stub — but LAZILY: [`FontPicker::new`]
//!    installs it as a one-shot and runs it on FIRST OPEN (or the first read of
//!    the accessor), never eagerly in `new`. An app that wants a curated
//!    vocabulary instead of the machine's whole font folder overrides the list
//!    with [`FontPicker::families`] (a `Vec` or a reactive `Signal`), which
//!    cancels the lazy default. A `#[doc(hidden)]`
//!    [`options_signal`](FontPicker::options_signal) accessor (mirroring
//!    `Combobox::options_signal`) exposes the
//!    bound snapshot — reading it realizes a pending default — so a behavioral
//!    oracle can assert the default EQUALS `available_font_families()`.
//! 2. **Per-row PER-FACE preview.** Each dropdown row is labelled with the
//!    family NAME via the inherited `ComboboxBody` row renderer (the
//!    `option_label` builder), AND shaped in the FACE it names via the
//!    [`Combobox::option_typeface`](crate::Combobox::option_typeface) per-row
//!    hook (FontPicker sets it to the identity — row family = the family it
//!    names). The row renderer threads that family into
//!    [`LaidOutParagraph::from_simple_string_in_family`](openapp_text::LaidOutParagraph::from_simple_string_in_family),
//!    so "Menlo" is drawn in Menlo, "Arial" in Arial — NO new Painter
//!    primitive. The painted row paragraph's `PaintCacheKey` carries the
//!    `font_family`, so the rendered face is assertable. The closed TRIGGER
//!    label stays in the system-default UI font (the trigger is the shared
//!    Combobox input, not a previewed row).
//! 3. **Selection is state.** A select writes the chosen family back through
//!    the caller's binding; observe the bound signal with an `effect` (the
//!    binding is the only change channel), and a write to it shows in the
//!    picker.
//!
//! # Self-managing (REACTIVE-SWAP P0)
//!
//! `FontPicker` is SELF-MANAGING: it reads its selection `Signal` in its own
//! `layout`/`paint` (delegated to the inner combobox) and opens its family list
//! via the live `ctx.mount_popup` overlay path (the Combobox idiom) — `children()`
//! stays empty, NO `dynamic()`/`show` reactive node (the reactive subtree-swap
//! mechanism is not on the prod mount path; this widget never relies on it).
//!
//! # a11y
//!
//! `FontPicker` configures the inner combobox with
//! [`openapp_a11y::AxRole::ComboBox`] — a font picker IS a combobox; no new
//! `AxRole` variant.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_signals::{guarded_root_effect, EffectHandle, ReadSignal, Signal, SignalBinding};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget,
    WidgetArena,
};
use openapp_widget::{Accessible, ChildSlot};

use crate::Combobox;

/// The lazily-computed default source: a boxed closure that yields the family
/// list the FIRST time the picker actually needs it (first open, or a read of
/// the `#[doc(hidden)]` [`FontPicker::options_signal`] accessor), NEVER in
/// [`FontPicker::new`]. `Some(..)` = still pending; taken to `None` the moment it
/// realizes (so it runs at most once), and cleared to `None` outright by a
/// [`FontPicker::families`] override.
///
/// Cell classification: `RefCell` (interior mutability behind a shared
/// `Rc`) so BOTH the realize-on-open `effect` AND the `&self` options accessor
/// can consume the one-shot source. It holds only a builder closure — no widget
/// state, no signal — and is emptied on first use, so it participates in no
/// reactive edge and cannot leak.
type LazyFamilies = Rc<RefCell<Option<Box<dyn Fn() -> Vec<String>>>>>;

/// A self-managing font-family picker wrapping [`Combobox<String>`](crate::Combobox).
///
/// Construct it over the caller's chosen family name (a `Signal<String>` or
/// any `SignalBinding<String>`) via [`font_picker`] or [`FontPicker::new`];
/// its options are populated from the live host enumeration
/// [`openapp_text::available_font_families()`](openapp_text::available_font_families).
/// Observe the bound value to react to a selection.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct FontPicker {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    combobox: ChildSlot<Combobox<String>>,
    /// The inner combobox's canonical arena id (a typed [`openapp_widget::build_arena::Child`]), established
    /// by the [`Widget::register_children`] drain at this `FontPicker`'s insert.
    /// `None` pre-drain (a direct, never-mounted use — the shape every
    /// construction-time unit test observes) or after [`Widget::forget_child`].

    /// The bound options snapshot — the cell the inner combobox filters over and
    /// [`options_signal`](FontPicker::options_signal) exposes. Starts EMPTY: for
    /// the DEFAULT source it is filled lazily from [`Self::lazy_families`] on
    /// first open (or first accessor read); a [`Self::families`] override fills /
    /// binds it eagerly instead.
    families: Signal<Vec<String>>,
    /// The pending lazy DEFAULT source (`|| available_font_families()`), consumed
    /// at most once. `None` once realized, or once a [`Self::families`] override
    /// cancels it. See [`LazyFamilies`].
    lazy_families: LazyFamilies,
    /// The single active reactive family source. Replacing the source drops
    /// its binding immediately, including when switching to a lazy source.
    source_effect: Option<EffectHandle>,
    /// The two-way sync between the caller's binding and the combobox's text
    /// cell (the field's own editing model): a pick or an edit writes the
    /// binding, a write to the binding shows in the field. Both writes are
    /// change-guarded, so the pair settles.
    _binding_sync: [EffectHandle; 2],
    // Read only by the __test-support `selection_signal` observer.
    #[cfg(any(test, feature = "__test-support"))]
    selection: openapp_signals::ReadSignal<String>,
}

impl FontPicker {
    /// Treat family names as content text, preserving their own preview face.
    pub fn content(mut self) -> Self {
        self.combobox.update_pending(Combobox::content);
        self
    }

    /// Style the family-preview rows' label — the hosted combobox's
    /// [`Combobox::row_label_style`](crate::Combobox::row_label_style) part
    /// (resting ink + type size); each row keeps its own font family.
    pub fn row_label_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.combobox
            .update_pending(|combobox| combobox.row_label_style(style));
        self
    }

    /// Observe the same selected-family cell used by the hosted combobox.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<String> {
        self.selection.clone()
    }

    /// Construct a `FontPicker` bound to the caller's `selected` family — a
    /// `Signal<String>` or any `SignalBinding<String>` (the binding contract
    /// every picker takes).
    ///
    /// The chosen-family write the combobox performs on select lands in the
    /// caller's binding, and a write to the binding shows in the picker.
    ///
    /// **The default options list is the host enumeration**
    /// [`openapp_text::available_font_families()`](openapp_text::available_font_families)
    /// — NOT a hardcoded stub — but it is computed LAZILY: `new` installs the
    /// enumeration as a one-shot source and calls it on FIRST OPEN (or the first
    /// read of [`options_signal`](Self::options_signal)), never eagerly here. An
    /// app that wants a curated vocabulary overrides the list with
    /// [`Self::families`], which also cancels the lazy default.
    // The enumeration must stay a CALL (`available_font_families()`), not the
    // bare fn clippy suggests: Guard 1 of `behav_p63_font_picker_options_from_enumeration`
    // pins the `available_font_families(` call token in widget source, and the
    // bare-fn form would drop the paren and re-RED it.
    #[allow(clippy::redundant_closure)]
    pub fn new(selected: impl Into<SignalBinding<String>>) -> Self {
        let selected: SignalBinding<String> = selected.into();
        // The combobox edits its own text cell; the two change-guarded
        // effects keep it and the caller's binding equal.
        let text = Signal::new(selected.peek());
        let binding_sync = [
            {
                let (text, selected) = (text.clone(), selected.clone());
                guarded_root_effect(move || {
                    let _ = selected.set_if_changed(text.get());
                })
            },
            {
                let (text, selected) = (text.clone(), selected.clone());
                guarded_root_effect(move || {
                    let _ = text.set_if_changed(selected.get());
                })
            },
        ];
        // The default source is installed LAZILY below via `families_lazy`
        // (the same public mechanism an app would use) — it is NOT run now.
        let lazy_families: LazyFamilies = Rc::new(RefCell::new(None));
        // The shared options cell starts EMPTY; the lazy source fills it on first
        // open (via the effect below) or on first accessor read (via `realize`).
        let families: Signal<Vec<String>> = Signal::new(Vec::new());
        #[cfg(any(test, feature = "__test-support"))]
        let selection = selected.read_only();
        let combobox = Combobox::new(text)
            .options(families.clone())
            // Realize-on-first-open-ATTEMPT (card `w3-33`): the combobox runs
            // this just before its open gate on every open path, so the lazy
            // default fills the options cell and the gate — no empty list,
            // ever — sees the real families; the list opens in the same
            // gesture. `realize` is a one-shot: later attempts are no-ops.
            .before_open({
                let lazy = lazy_families.clone();
                let cell = families.clone();
                move || Self::realize(&lazy, &cell)
            })
            // Per-row LABEL = the family name (the stored value).
            .option_label(|family: &String| family.clone())
            // Per-row TYPEFACE = that SAME family — each row's name is shaped in
            // the face it names (the per-face preview), via the Combobox
            // `option_typeface` hook + the text layer's `font_family` shaping.
            .option_typeface(|family: &String| Some(family.clone()))
            // a11y — a font picker IS a combobox.
            .accessibility_role(openapp_a11y::AxRole::ComboBox);
        let picker = Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            combobox: ChildSlot::deferred(combobox),

            families,
            lazy_families,
            source_effect: None,
            _binding_sync: binding_sync,
            #[cfg(any(test, feature = "__test-support"))]
            selection,
        };
        // Install the DEFAULT host enumeration as the lazy source — computed on
        // first open, never here. The `available_font_families(` call token (the
        // enumeration-source pin) lives in this one-shot closure.
        picker.families_lazy(|| openapp_text::available_font_families())
    }

    /// Consume the pending lazy default (if any) exactly once, filling the shared
    /// options cell. Takes the closure OUT of the `RefCell` before calling it, so
    /// the borrow is released across the (possibly re-entrant) enumeration + the
    /// `families.set` write.
    fn realize(lazy: &LazyFamilies, families: &Signal<Vec<String>>) {
        let pending = lazy.borrow_mut().take();
        if let Some(build) = pending {
            families.set(build());
        }
    }

    /// Override the offered family list — the opt-in escape from the host
    /// enumeration a word processor needs (its own curated vocabulary, e.g.
    /// Word's families, so the menu is not a font browser of every face
    /// installed on the machine). Cancels the lazy host default.
    ///
    /// Takes `impl Into<MaybeSignal<Vec<String>>>`: a plain `Vec<String>`
    /// (a static curated list), or a `Signal` / `ReadSignal` / `derived(..)`
    /// (a reactive list the picker mirrors into its options cell — so the menu
    /// tracks the app's live vocabulary). The bound-family write-back is
    /// unchanged: picking a row stores that family NAME, whatever face renders
    /// it.
    pub fn families(mut self, families: impl Into<MaybeSignal<Vec<String>>>) -> Self {
        // An explicit list cancels the lazy host default (`realize` becomes a
        // no-op; the enumeration is never called).
        self.source_effect = None;
        *self.lazy_families.borrow_mut() = None;
        match families.into().into_static() {
            Ok(list) => self.families.set(list),
            // Every REACTIVE source mirrors the same way — subscribe through
            // `get()` and write the cell. The arms differ only in where the
            // subscriber edge lands, which is `MaybeSignal`'s business and not
            // the picker's, so this stays one branch as arms are added.
            Err(reactive) => {
                let cell = self.families.clone();
                self.source_effect = Some(guarded_root_effect(move || cell.set(reactive.get())));
            }
        }
        self
    }

    /// `#[doc(hidden)]` — install a custom LAZY default source (a closure run at
    /// most once, on first open / first accessor read), replacing the built-in
    /// host enumeration. The mechanism [`Self::new`] uses for the host default;
    /// exposed so a witness can pin the laziness with a call counter (and useful
    /// to an app whose own font source is expensive to enumerate). An eager
    /// [`Self::families`] override cancels it. Each source setter replaces the
    /// previous source, disposing any reactive binding immediately.
    #[doc(hidden)]
    pub fn families_lazy(mut self, source: impl Fn() -> Vec<String> + 'static) -> Self {
        self.source_effect = None;
        *self.lazy_families.borrow_mut() = Some(Box::new(source));
        self
    }

    /// Test-only: a freshly-built inner-combobox popup body, so a witness can
    /// observe a family row's per-face render (see
    /// [`crate::ComboboxBody::row_label_cache_key_for_test`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn fresh_body_for_test(&self) -> crate::ComboboxBody<String> {
        // A fresh body shares the options cell, so it must see the realized list:
        // realize a still-pending lazy default first (the same one-shot a real
        // open would run), so a body built from a default picker filters over the
        // host enumeration exactly as the mounted dropdown does.
        Self::realize(&self.lazy_families, &self.families);
        // Test-only: only ever called on a construction-time (pre-drain)
        // `FontPicker`, so the combobox is still the PENDING value box.
        self.combobox.pending()
            .expect("fresh_body_for_test is a pre-insert test seam — the inner combobox is still the pending value box")
            .fresh_body_for_test()
    }

    /// `#[doc(hidden)]` — read the bound options snapshot.
    ///
    /// Mirrors [`Combobox::options_signal`](crate::Combobox::options_signal) —
    /// the read seam a behavioral oracle uses to assert the options EQUAL
    /// [`openapp_text::available_font_families()`](openapp_text::available_font_families).
    ///
    /// Reading through this accessor REALIZES a still-pending lazy default (the
    /// same one-shot the first open would run), so the returned snapshot is the
    /// host enumeration for a default picker — the accessor is a genuine
    /// first-need read, not a peek that pretends the list is already there.
    #[doc(hidden)]
    pub fn options_signal(&self) -> ReadSignal<Vec<String>> {
        Self::realize(&self.lazy_families, &self.families);
        self.families.read_only()
    }

    /// **Test-support writer** (the options cell goes out
    /// read-only) — an adversarial write of the options from outside; an app
    /// binds a reactive list through [`Self::families`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_options_for_test(&self, options: Vec<String>) {
        Self::realize(&self.lazy_families, &self.families);
        self.families.set(options);
    }
}

/// House free-fn constructor (consuming-builder idiom — `combobox` /
/// `segmented_control` / `chip`). See [`FontPicker::new`].
pub fn font_picker(selected: impl Into<SignalBinding<String>>) -> FontPicker {
    FontPicker::new(selected)
}

/// Flat-toolbar styling — `FontPicker` adopts the shared [`Styleable`]
/// surface by DELEGATING to the wrapped combobox's one [`StyleSlots`]
/// carrier (one carrier, no copy): `.style(..)` on the picker styles the
/// inner trigger chrome directly (see `Combobox`'s `Styleable` impl — any
/// explicit slot opts the trigger out of the built-in bordered input
/// chrome, the Docs-flat-toolbar look). Pre-mount builder surface, like
/// every other consuming builder here: the slots live on the still-PENDING
/// value box.
impl Styleable for FontPicker {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        self.combobox
            .pending()
            .expect(
                "FontPicker's Styleable surface is a pre-mount builder seam — \
                 the inner combobox is still the pending value box",
            )
            .style_slots()
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        self.combobox
            .pending_mut()
            .expect(
                "FontPicker's Styleable surface is a pre-mount builder seam — \
                 the inner combobox is still the pending value box",
            )
            .style_slots_mut()
    }

    /// Exactly what the wrapped combobox honours (its slots are the ones
    /// written).
    fn supports(&self, target: StyleTarget) -> bool {
        self.combobox
            .pending()
            .expect(
                "FontPicker's Styleable surface is a pre-mount builder seam — \
                 the inner combobox is still the pending value box",
            )
            .supports(target)
    }
}

impl Renderable for FontPicker {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for FontPicker {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl FontPicker {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for FontPicker {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for FontPicker {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // phase7.3 `p7-3-15` dual-mode. PRE-drain (`combobox` Some): delegate to
        // the inner combobox — the select path writes `selected` via the
        // already-shipped `text.set` arm; the popup opens through the live
        // `ctx.mount_popup` overlay
        // path (anchored to the widget the runtime dispatched to). NO
        // `finalize()` / reactive node. POST-drain (`combobox` None): the
        // combobox is an arena node of its own, so the runtime's hit-test
        // dispatches pointer/keyboard events to it DIRECTLY by id — the wrapper
        // has nothing to forward to (and its own popup mounts anchored to the
        // combobox's own rect).
        match self.combobox.pending() {
            Some(combobox) => combobox.handle(ctx, event),
            None => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        // PRE-drain: delegate to the inner combobox (the delegation seam the
        // coverage witness pins). POST-drain: the arena-resident combobox reports
        // its own focusability to the runtime; the wrapper is not the focus
        // surface.
        self.combobox.pending().is_some_and(|cb| cb.is_focusable())
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "FontPicker"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-15` arena-sole-owner migration: report the realized
        // inner combobox's OWN arena id (the typed `Child`) so the live arena
        // `children()` walk reaches it — hit-test / paint / a11y / find /
        // teardown all traverse this surface. Pre-drain (a direct, never-mounted
        // use — the shape every construction-time unit test observes)
        // `combobox_child` is `None` and the walk sees a leaf: the historical
        // self-managing-leaf shape (the dropdown itself still lives on the
        // runtime popup stack via `ctx.mount_popup`, never in the child set).
        if let Some(child) = &self.combobox.child() {
            out.push(child.id());
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // w5-160 — the picker's node IS its combobox's: what the picker's
        // builder declared (a name, a role, hidden) goes onto the combobox —
        // into its pending declaration before insert, or, when the combobox
        // was already arena-resident at construction (the ambient build
        // context), into its arena record.
        let ax = self.ax.clone();
        if let Some(child) = self.combobox.child() {
            arena.declare_ax(child.id(), &ax);
        } else {
            self.combobox.update_pending(|mut combobox| {
                ax.declare_onto(combobox.ax_decl_mut());
                combobox
            });
        }
        self.combobox.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.combobox.forget(id);
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // PRE-drain: publish the inner combobox's configured `AxRole::ComboBox`
        // node (fully-qualified: the inherent consuming builder shadows the
        // trait method). Post-drain (the combobox lives in the arena under its
        // own id) this wrapper publishes nothing (mirrors `BadgedWidget`).
        self.combobox.pending().and_then(Widget::accessibility)
    }
}

impl openapp_widget::__private::WidgetProbes for FontPicker {
    /// **a popup-trigger capability.** A `FontPicker` opens the
    /// wrapped [`Combobox`]'s font list on a primary press, so it is a menu-bar
    /// session PARTICIPANT when enrolled in a
    /// [`menu_bar_group`](crate::menu_bar_group) scope. POST-drain the inner
    /// combobox is the arena node the runtime reads directly (and the popup
    /// anchor / hit target), so this wrapper override matters only for the
    /// pre-drain direct-use shape — it delegates to the inner combobox, exactly
    /// as [`Widget::is_focusable`] does.
    fn opens_popup_on_press(&self) -> bool {
        self.combobox
            .pending()
            .is_some_and(openapp_widget::__private::WidgetProbes::opens_popup_on_press)
    }
}
