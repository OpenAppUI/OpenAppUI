//! Shared context-menu capability: one policy, request/default vocabulary and
//! activation owner for generic widgets, editor builders, handles and mounted
//! editors. Native editing/correction rows are internal live producers. Every
//! menu is presented through correction_menu's native/in-canvas policy router.

use openapp_widget::WidgetInternals;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::bundled_i18n::tr;
use crate::Menu;
use openapp_geo::WidgetId;
use openapp_platform::{Clipboard, EventResult, Key, Modifiers, MouseButton, Shortcut, UiEvent};
use openapp_platform_services::ActionId;
use openapp_signals::Event;
use openapp_widget::{
    EventCtx, LayoutStyle, LazyEvent, PaintCtx, Renderable, Sizable, Widget, WidgetArena,
};

use openapp_widget::ChildSlot;

// ─────────────────────────────────────────────────────────────────────────
// ContextMenuCtx — per-open widget state snapshot
// ─────────────────────────────────────────────────────────────────────────

/// Per-open snapshot of widget state passed to [`ContextMenuSource::entries`].
///
/// The trait re-evaluates entries on **every** open — never caches across
/// opens — so a state change between opens (selection added, clipboard
/// populated, content cleared) produces a freshly-correct menu.
///
/// The `ctx` is constructed by the host widget (TextField, TextArea)
/// at the moment the user right-clicks. Production
/// hosts populate the fields from their own `Caret` / `TextModel` /
/// clipboard probe and thread the triggering `MouseDown::Right` (or
/// macOS `Ctrl+Left`) event's [`Modifiers`] into [`Self::modifiers`]
/// via [`Self::with_modifiers`]; tests populate the state fields directly
/// via [`Self::new`] (which defaults `modifiers` to [`Modifiers::NONE`]).
///
/// `#[non_exhaustive]` — new fields may be added
/// (e.g. `cursor_position`, `frame_no`) without breaking
/// external `ContextMenu` impls. The `modifiers` field (below) is the
/// first such additive extension: it carries the modifier-aware-menu seam
/// (e.g. Shift+Right-Click for an alternate menu).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub(crate) struct ContextMenuCtx {
    /// `true` iff the host widget has at least one selection (i.e.
    /// `Caret::selection().is_some()` in production hosts). Drives
    /// Cut / Copy show-or-hide semantics in the default menu.
    pub has_selection: bool,
    /// `true` iff the system clipboard currently holds a plain-text
    /// payload (per [`openapp_platform::Clipboard::has_text`]). Drives
    /// Paste show-or-hide semantics in the default menu.
    pub clipboard_has_text: bool,
    /// `true` iff the host widget's text content is empty (i.e.
    /// `TextModel::text().is_empty()` in production hosts). Drives
    /// Select All show-or-hide semantics in the default menu.
    pub content_empty: bool,
    /// The modifier keys held at right-click time (from the triggering
    /// `MouseDown::Right` — or the macOS `Ctrl+Left` normalization). A
    /// [`ContextMenuSource`] impl can vary its entries by these modifiers, e.g.
    /// offer an *alternate* menu on `modifiers.shift` (Shift+Right-Click).
    ///
    /// Production hosts (TextField / TextArea / the rich variants) thread
    /// the triggering event's [`Modifiers`] into this field via the
    /// right-click dispatch site. The framework default
    /// [`DefaultTextContextMenu`] ignores this field (its entries are
    /// modifier-invariant). Defaults to [`Modifiers::NONE`] when
    /// constructed via the back-compat 3-arg [`Self::new`]; set it
    /// explicitly via [`Self::with_modifiers`].
    pub modifiers: Modifiers,
}

impl ContextMenuCtx {
    /// Construct a context-menu evaluation context with **no** modifiers
    /// held (`modifiers` is [`Modifiers::NONE`]). Public so host widgets
    /// (TextField / TextArea) and tests can supply the fields directly.
    ///
    /// This is the back-compat constructor: existing 3-arg callers keep
    /// compiling and get a modifier-free ctx. To supply the right-click
    /// modifiers, chain [`Self::with_modifiers`].
    ///
    /// Out-of-crate construction goes through this constructor (the
    /// struct is `#[non_exhaustive]`, so brace-literal construction is
    /// not available outside `openapp-widgets`).
    pub fn new(has_selection: bool, clipboard_has_text: bool, content_empty: bool) -> Self {
        Self {
            has_selection,
            clipboard_has_text,
            content_empty,
            modifiers: Modifiers::NONE,
        }
    }

    /// Set the modifier keys held at right-click time and return `self`
    /// (builder style). The production right-click dispatch threads the
    /// triggering `MouseDown::Right` (or macOS `Ctrl+Left`) event's
    /// [`Modifiers`] through this so a [`ContextMenuSource`] impl can offer a
    /// modifier-aware (e.g. Shift+Right-Click alternate) menu.
    #[must_use]
    pub fn with_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ContextMenuEntry — one row in the menu
// ─────────────────────────────────────────────────────────────────────────

/// One entry in a context menu.
///
/// Entries are evaluated lazily on menu-open via [`ContextMenuSource::entries`];
/// the [`Self::enabled`] field is `true` for items that should be shown
/// enabled, `false` for items that should be shown but disabled. Items
/// the host wants to **hide entirely** are omitted from the returned
/// `Vec` rather than included with `enabled = false`.
///
/// [`Self::action`] is `Box<dyn FnOnce(&mut EventCtx)>` (NOT `Fn`)
/// because each menu open produces a fresh `Vec<ContextMenuEntry>` —
/// the action runs at most once per open, then the entry is dropped.
/// The `&mut EventCtx` argument is load-bearing: actions signal
/// repaint / focus / dispatcher behavior through the runtime via the
/// same context the rest of widget-event handling uses. This sidesteps
/// the borrow-checker complications of long-lived `Fn` closures that
/// would otherwise capture the host widget's signal handles.
///
/// `#[non_exhaustive]`, so new fields can be added non-breakingly.
#[non_exhaustive]
pub(crate) struct ContextMenuEntry {
    /// Display label (already localized). The framework default
    /// [`DefaultTextContextMenu`] resolves its "Cut" / "Copy" / "Paste" /
    /// "Select All" labels through `openapp_i18n::tr!` against the per-crate
    /// `crates/openapp-widgets/i18n/<locale>/widgets.ftl` catalogs
    /// (`context-menu-{cut,copy,paste,select-all}`). Custom `ContextMenu` impls
    /// pass whatever already-localized
    /// string they like. Reactive: a `Signal` / `derived` label
    /// follows a live language change — read when the menu is shown.
    pub label: openapp_signals::MaybeSignal<String>,
    /// Optional accelerator. The canonical `Shortcut` type composes
    /// `Modifiers` + `Key` — the same type used by
    /// `MenuItem::shortcut`. Rendered via `Shortcut`'s `Display` impl
    /// (`⌘X`, `⌘C`, `⌘V`, `⌘A`) in the menu's trailing column. In-menu
    /// keyboard ROUTING now SHIPS: while the `Menu` is open, a
    /// cmd/ctrl-modified `KeyDown` whose chord equals an enabled row's
    /// accelerator fires that row's action and consumes the key
    /// (`Menu::try_accelerator`, `menu_widget.rs`; mirrors the
    /// runtime-level `Runtime::try_menu_accelerator`). `Predefined` roles
    /// are skipped so their ⌘C/⌘V keep flowing to the focused editor.
    pub accelerator: Option<Shortcut>,
    /// The row's IDENTITY — the [`ActionId`] the presenting surface's
    /// `activated() -> Event<ActionId>` fires when the user chooses this row
    /// (a menu row is DATA + one event, never a
    /// closure). `None` for separators and submenu triggers. The
    /// `ActionId` is the same identity `MenuItem::Command(id)` / the action
    /// registry key on, so an app can route every menu surface through one
    /// vocabulary (`"note.new"`, `"edit.cut"`).
    pub action: Option<ActionId>,
    /// Whether the entry is enabled (interactive) or shown grayed-out.
    /// Entries the host wants to **hide entirely** are NOT included in
    /// the returned vec; only entries shown grayed-out use `enabled =
    /// false`.
    pub enabled: bool,
    /// The kind of row this entry represents — an actionable command
    /// (the default), a visual separator, or a
    /// nested submenu. Crate-private: external [`ContextMenuSource`]
    /// impls construct entries through the [`ContextMenuEntry::command`]
    /// / [`ContextMenuEntry::command_with_shortcut`] /
    /// [`ContextMenuEntry::separator`] constructors, which set this;
    /// the presentation layer ([`crate::menu_widget`]) matches on it to
    /// map each entry onto the [`crate::Menu`] machinery
    /// ([`MenuItem::Action`] / [`MenuItem::Separator`] /
    /// [`MenuItem::Submenu`]).
    pub(crate) kind: ContextMenuEntryKind,
}

/// The row-kind discriminant carried by a [`ContextMenuEntry`].
///
/// Besides actionable commands, the [`ContextMenu`]
/// builder adds separators and nested submenus, mapped onto the
/// [`crate::Menu`] layer's existing [`MenuItem::Separator`] /
/// [`MenuItem::Submenu`] machinery (the submenu cascade).
pub(crate) enum ContextMenuEntryKind {
    /// An ordinary actionable command row: the entry's `label`,
    /// `accelerator`, `enabled`, and `action` are all live.
    Command,
    /// A crate-INTERNAL one-shot edit row: the editable-text tiers'
    /// framework rows (Cut / Copy / Paste / Select-All through the tier's
    /// [`TextEditOps`]) and the spell-correction rows (`correction_menu`)
    /// retain their operation in the host table. At the event flush boundary
    /// the router performs the edit before application observers see the id.
    /// Never constructible outside
    /// the crate (the kind is `pub(crate)`); not a builder surface.
    Internal(Box<dyn FnOnce()>),
}

impl ContextMenuEntry {
    /// Construct an actionable command entry with no accelerator, shown
    /// enabled. Choosing the row fires `action` (its [`ActionId`]) through the
    /// presenting surface's `activated()` event.
    ///
    /// The canonical constructor for out-of-crate [`ContextMenuSource`]
    /// impls: `ContextMenuEntry` is `#[non_exhaustive]`, so brace-literal
    /// construction is unavailable outside `openapp-widgets`.
    pub fn command(
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        action: impl Into<ActionId>,
    ) -> Self {
        Self {
            label: label.into(),
            accelerator: None,
            action: Some(action.into()),
            enabled: true,
            kind: ContextMenuEntryKind::Command,
        }
    }

    /// Construct an actionable command entry carrying a keyboard
    /// `accelerator` (rendered in the row's trailing column), shown
    /// enabled.
    ///
    /// Stock edit producers use this to retain their shortcut on the canonical row.
    pub fn command_with_shortcut(
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        accelerator: Shortcut,
        action: impl Into<ActionId>,
    ) -> Self {
        Self {
            label: label.into(),
            accelerator: Some(accelerator),
            action: Some(action.into()),
            enabled: true,
            kind: ContextMenuEntryKind::Command,
        }
    }

    // Stock edit/correction rows execute their one-shot operation before activation.
    pub(crate) fn internal(
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        accelerator: Option<Shortcut>,
        action: impl Into<ActionId>,
        run: impl FnOnce() + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            accelerator,
            action: Some(action.into()),
            enabled: true,
            kind: ContextMenuEntryKind::Internal(Box::new(run)),
        }
    }
}

impl std::fmt::Debug for ContextMenuEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match &self.kind {
            ContextMenuEntryKind::Command => "Command",
            ContextMenuEntryKind::Internal(_) => "Internal",
        };
        f.debug_struct("ContextMenuEntry")
            .field("label", &self.label.peek())
            .field("accelerator", &self.accelerator)
            .field("enabled", &self.enabled)
            .field("kind", &kind)
            .field("action", &self.action)
            .finish()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ContextMenuSource trait
// ─────────────────────────────────────────────────────────────────────────

/// User-implemented or framework-provided context-menu *policy* — the
/// source of the entries a right-click presents.
///
/// The host widget (TextField / TextArea, or a
/// [`ContextMenuWrapper`] around any widget) calls [`Self::entries`]
/// every time the user right-clicks — never caches — so menu state
/// matches the widget's *current* selection / clipboard / content state.
///
/// The framework's internal live-row producer. Applications configure the
/// public [`WidgetContextMenu`] capability and compose [`MenuDefaults`] into Menu.
///
/// # Close handling
///
/// The trait is stateless w.r.t. open/close. The host widget owns the
/// open/close lifecycle:
///
/// - Selecting an entry invokes that entry's `action` (with the host's
///   current `EventCtx`) then closes the menu.
/// - Pressing Escape closes the menu without invoking any action.
/// - Clicking outside the menu's bounds closes it without invoking any
///   action.
/// - Re-right-clicking on a different widget closes the current menu and
///   opens a new one (host-widget-level behavior).
///
/// The popup rendering owns the close handling; the trait and its entries
/// are stateless, and the host widget owns the open / close lifecycle.
pub(crate) trait ContextMenuSource: 'static {
    /// Return the list of menu entries to show, in display order.
    ///
    /// Entries to be **hidden** (e.g., "Cut" when
    /// `ctx.has_selection == false`) are OMITTED from the returned vec.
    /// Entries to be shown **disabled** are included with
    /// [`ContextMenuEntry::enabled`]`= false`. The framework default
    /// ([`DefaultTextContextMenu`]) hides Cut / Copy / SelectAll based
    /// on state, never shows them disabled.
    fn entries(&self, ctx: &ContextMenuCtx) -> Vec<ContextMenuEntry>;
}

// ─────────────────────────────────────────────────────────────────────────
// DefaultTextContextMenu — framework default
// ─────────────────────────────────────────────────────────────────────────

/// Framework-default [`ContextMenuSource`] for editable-text widgets.
///
/// Entry semantics:
///
/// | Entry      | Shown when                          | Hidden when                         |
/// |------------|-------------------------------------|-------------------------------------|
/// | Cut        | `ctx.has_selection == true`         | `ctx.has_selection == false`        |
/// | Copy       | `ctx.has_selection == true`         | `ctx.has_selection == false`        |
/// | Paste      | `ctx.clipboard_has_text == true`    | `ctx.clipboard_has_text == false`   |
/// | Select All | `ctx.content_empty == false`        | `ctx.content_empty == true`         |
///
/// All four entries are always evaluated FRESH on every menu-open. There
/// is no internal cache; the menu's [`ContextMenuSource::entries`] is called
/// once per open.
///
/// Construction: [`DefaultTextContextMenu::new`] takes NOTHING.
/// Each row carries its [`ActionId`] — [`Self::CUT`] /
/// [`Self::COPY`] / [`Self::PASTE`] / [`Self::SELECT_ALL`] — and choosing it
/// fires the host's `context_menu_activated() -> Event<ActionId>`. The
/// framework's editable-text tiers additionally attach their edit surface
/// through the crate-private [`TextEditOps`] policy object
/// (`with_ops`), so the row performs the real Cut / Copy / Paste / Select-All
/// synchronously in-dispatch, exactly like the ⌘X / ⌘C / ⌘V / ⌘A keyboard
/// path, and THEN fires the id.
///
/// Editable-text-only — `Button` / `Container` / `Text` (read-only) do
/// NOT receive a default context menu; they may opt in via a custom
/// `ContextMenu` impl.
pub(crate) struct DefaultTextContextMenu {
    /// The host's edit surface (crate-private named policy object, W5). `None`
    /// for an app-constructed menu: rows then carry their ids only and the
    /// host observes `activated()`.
    ops: Option<Rc<dyn TextEditOps>>,
}

/// Crate-private edit surface the framework text tiers hand to
/// [`DefaultTextContextMenu::with_ops`]: a NAMED policy object —
/// each tier's existing `*EditCore` / `RichDocAreaHandle` implements it — so
/// the framework rows stay closure-free AND synchronous. Never a public
/// surface; apps observe `context_menu_activated()` instead.
pub(crate) trait TextEditOps {
    fn can_edit(&self) -> bool;
    fn cut(&self);
    fn copy(&self);
    fn paste(&self);
    fn select_all(&self);
}

impl DefaultTextContextMenu {
    /// [`ActionId`] carried by the Cut row (`"edit.cut"`).
    pub const CUT: &'static str = "edit.cut";
    /// [`ActionId`] carried by the Copy row (`"edit.copy"`).
    pub const COPY: &'static str = "edit.copy";
    /// [`ActionId`] carried by the Paste row (`"edit.paste"`).
    pub const PASTE: &'static str = "edit.paste";
    /// [`ActionId`] carried by the Select-All row (`"edit.select-all"`).
    pub const SELECT_ALL: &'static str = "edit.select-all";

    /// Construct the framework-default editable-text menu. Takes no
    /// callbacks: the rows are DATA carrying the
    /// four [`ActionId`]s above; the host observes `context_menu_activated()`.
    pub fn new() -> Self {
        Self { ops: None }
    }

    /// Attach the host tier's edit surface (crate-private, W5). With ops the
    /// four rows perform the edit synchronously in-dispatch before their id
    /// fires.
    pub(crate) fn with_ops(mut self, ops: Rc<dyn TextEditOps>) -> Self {
        self.ops = Some(ops);
        self
    }

    /// One row: with ops an [`ContextMenuEntryKind::Internal`] row that runs
    /// `op` in-dispatch, otherwise a plain command row — both carry `id`.
    fn row(
        &self,
        label: String,
        key: &str,
        id: &'static str,
        op: fn(&dyn TextEditOps),
    ) -> ContextMenuEntry {
        let accelerator = Shortcut::new(Modifiers::ACCELERATOR, Key::Character(key.to_owned()));
        match self.ops.as_ref() {
            Some(ops) => {
                let ops = Rc::clone(ops);
                ContextMenuEntry::internal(label, Some(accelerator), id, move || op(&*ops))
            }
            None => ContextMenuEntry::command_with_shortcut(label, accelerator, id),
        }
    }
}

impl Default for DefaultTextContextMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextMenuSource for DefaultTextContextMenu {
    fn entries(&self, ctx: &ContextMenuCtx) -> Vec<ContextMenuEntry> {
        let mut out: Vec<ContextMenuEntry> = Vec::new();
        let can_edit = self.ops.as_ref().is_none_or(|ops| ops.can_edit());

        // Cut + Copy: only when there is a selection.
        if ctx.has_selection {
            // Cut mutates the model — omitted on a read-only menu (Copy stays).
            if can_edit {
                out.push(self.row(
                    tr!("context-menu-cut").into_owned(),
                    "X",
                    Self::CUT,
                    |ops| ops.cut(),
                ));
            }
            out.push(self.row(
                tr!("context-menu-copy").into_owned(),
                "C",
                Self::COPY,
                |ops| ops.copy(),
            ));
        }

        // Paste: only when the clipboard has text (and the menu is editable).
        if ctx.clipboard_has_text && can_edit {
            out.push(self.row(
                tr!("context-menu-paste").into_owned(),
                "V",
                Self::PASTE,
                |ops| ops.paste(),
            ));
        }

        // Select All: only when the content is non-empty.
        if !ctx.content_empty {
            out.push(self.row(
                tr!("context-menu-select-all").into_owned(),
                "A",
                Self::SELECT_ALL,
                |ops| ops.select_all(),
            ));
        }

        out
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Helper: probe the system clipboard for a text payload.
// ─────────────────────────────────────────────────────────────────────────

/// Convenience helper: read the current `clipboard_has_text` field for a
/// `ContextMenuCtx` from the system clipboard.
///
/// Wraps [`Clipboard::has_text`] — a constant-time type-availability
/// probe (NOT a payload decode). Host widgets call this once per
/// menu-open to populate the `ContextMenuCtx::clipboard_has_text`
/// field; tests populate the field directly without going through the
/// system clipboard.
pub fn system_clipboard_has_text() -> bool {
    Clipboard::has_text()
}

// ─────────────────────────────────────────────────────────────────────────
// WidgetContextMenu — the attach extension trait + ContextMenuWrapper
// ─────────────────────────────────────────────────────────────────────────

/// One context-menu capability for widgets and editor builders.
/// Policies receive this host's live request and defaults; None suppresses an open.
/// Widgets attach a transparent carrier; editors reuse their own binding and handler.
#[allow(private_bounds)] // sealed type adaptation keeps policy construction private
pub trait WidgetContextMenu: binding::Sealed + Sized {
    /// The configured widget carrier or the same native editor builder/handle.
    type MenuHost;
    /// Configure the host's live menu policy.
    fn context_menu(
        self,
        policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu> + 'static,
    ) -> Self::MenuHost;
    /// Suppress this host's context menu.
    fn no_context_menu(self) -> Self::MenuHost;
    /// The host's activation channel. For plain widgets, observe the returned carrier.
    fn context_menu_activated(&self) -> Event<ActionId>;
}
impl<W: Widget> WidgetContextMenu for W {
    type MenuHost = ContextMenuWrapper<W>;
    fn context_menu(
        self,
        policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu> + 'static,
    ) -> Self::MenuHost {
        binding::Facade::configure_context(
            self,
            crate::editor::caret_edit::ContextMenuChoice::Custom(Rc::new(policy)),
        )
    }
    fn no_context_menu(self) -> Self::MenuHost {
        binding::Facade::configure_context(self, crate::editor::caret_edit::ContextMenuChoice::None)
    }
    fn context_menu_activated(&self) -> Event<ActionId> {
        binding::Facade::context_activation(self).get()
    }
}

// A private implementation template; the public methods are declared only by WidgetContextMenu.
macro_rules! impl_context_menu_facade {
    ($host:ident, $model:path) => {
        impl<M: $model + 'static> $crate::context_menu::binding::Sealed for $host<M> {}
        impl<M: $model + 'static> $crate::WidgetContextMenu for $host<M> {
            type MenuHost = Self;
            fn context_menu(
                self,
                policy: impl Fn(&$crate::MenuRequest, $crate::MenuDefaults) -> Option<$crate::Menu>
                    + 'static,
            ) -> Self {
                $crate::context_menu::binding::Facade::configure_context(
                    self,
                    $crate::editor::caret_edit::ContextMenuChoice::Custom(std::rc::Rc::new(policy)),
                )
            }
            fn no_context_menu(self) -> Self {
                $crate::context_menu::binding::Facade::configure_context(
                    self,
                    $crate::editor::caret_edit::ContextMenuChoice::None,
                )
            }
            fn context_menu_activated(
                &self,
            ) -> openapp_signals::Event<openapp_platform_services::ActionId> {
                $crate::context_menu::binding::Facade::context_activation(self).get()
            }
        }
    };
}
pub(crate) use impl_context_menu_facade;

/// One owner for policy and row activation across builder, handle and mounted host.
pub(crate) struct ContextMenuBinding {
    choice: RefCell<crate::editor::caret_edit::ContextMenuChoice>,
    activated: Rc<LazyEvent<ActionId>>,
    runs: RefCell<std::collections::HashMap<ActionId, Box<dyn FnOnce()>>>,
    run_subscription: RefCell<Option<openapp_signals::EventSubscription>>,
}
impl ContextMenuBinding {
    pub(crate) fn new(choice: crate::editor::caret_edit::ContextMenuChoice) -> Rc<Self> {
        Rc::new(Self {
            choice: RefCell::new(choice),
            activated: Rc::new(LazyEvent::new()),
            runs: RefCell::new(std::collections::HashMap::new()),
            run_subscription: RefCell::new(None),
        })
    }
    pub(crate) fn choice(&self) -> crate::editor::caret_edit::ContextMenuChoice {
        self.choice.borrow().clone()
    }
    pub(crate) fn set_choice(&self, choice: crate::editor::caret_edit::ContextMenuChoice) {
        self.begin_menu();
        *self.choice.borrow_mut() = choice;
    }
    /// Install the edit router before exposing the event to application subscribers.
    /// The subscription holds a weak owner, so capturing a handle still cannot retain the policy.
    pub(crate) fn observe_activated(self: &Rc<Self>) -> Rc<LazyEvent<ActionId>> {
        if self.run_subscription.borrow().is_none() {
            let owner = Rc::downgrade(self);
            let subscription = self.activated.get().subscribe(move |id| {
                if let Some(owner) = owner.upgrade() {
                    let operation = owner.runs.borrow_mut().remove(id);
                    if let Some(operation) = operation {
                        operation();
                    }
                }
            });
            *self.run_subscription.borrow_mut() = Some(subscription);
        }
        self.activated_slot()
    }
    pub(crate) fn begin_menu(&self) {
        self.runs.borrow_mut().clear();
    }
    pub(crate) fn register_run(self: &Rc<Self>, id: ActionId, run: Box<dyn FnOnce()>) {
        self.observe_activated();
        self.runs.borrow_mut().insert(id, run);
    }
    pub(crate) fn activated_slot(&self) -> Rc<LazyEvent<ActionId>> {
        Rc::clone(&self.activated)
    }
}

// Sealed adaptation hooks are implementation details, not additional policy doors.
pub(crate) mod binding {
    use super::*;
    pub trait Sealed {}
    impl<W: Widget> Sealed for W {}
    pub(crate) trait Facade {
        type Host;
        fn configure_context(
            self,
            choice: crate::editor::caret_edit::ContextMenuChoice,
        ) -> Self::Host;
        fn context_activation(&self) -> Rc<LazyEvent<ActionId>>;
    }
    impl<W: Widget> Facade for W {
        type Host = ContextMenuWrapper<W>;
        fn configure_context(
            self,
            choice: crate::editor::caret_edit::ContextMenuChoice,
        ) -> Self::Host {
            Attach::attach_context_menu(self, choice)
        }
        fn context_activation(&self) -> Rc<LazyEvent<ActionId>> {
            self.context_menu_binding()
                .expect(
                    "observe a plain widget's context menu on the carrier returned by attachment",
                )
                .downcast_ref::<Rc<ContextMenuBinding>>()
                .expect("framework context-menu binding type invariant")
                .observe_activated()
        }
    }
    pub(crate) trait Attach {
        type Attached;
        fn attach_context_menu(
            self,
            choice: crate::editor::caret_edit::ContextMenuChoice,
        ) -> Self::Attached;
    }
    pub(crate) trait Bound {
        fn menu_activated(&self) -> Rc<LazyEvent<ActionId>>;
    }
    impl<W: Widget> Attach for W {
        type Attached = ContextMenuWrapper<W>;
        fn attach_context_menu(
            self,
            choice: crate::editor::caret_edit::ContextMenuChoice,
        ) -> Self::Attached {
            let wrapper = ContextMenuWrapper::new(self);
            wrapper.binding.set_choice(choice);
            wrapper
        }
    }
    impl<W: Widget> Bound for ContextMenuWrapper<W> {
        fn menu_activated(&self) -> Rc<LazyEvent<ActionId>> {
            self.binding.observe_activated()
        }
    }
}

/// A transparent single-child wrapper that presents a [`crate::Menu`] at the
/// pointer when a right-click (or macOS `Ctrl`+click) bubbles up to it —
/// the widget returned by [`WidgetContextMenu::context_menu`].
///
/// # Pass-through discipline
///
/// The wrapper is a child-sized, paint-nothing box: layout fills the slot
/// the parent assigns, paint draws nothing, and hit-testing descends into
/// the child (the [`crate::Sticky`] / [`crate::Container`] single-child
/// transparent-FILL idiom). It contributes exactly one thing of its own —
/// a [`Widget::handle`] arm that intercepts the context-menu trigger and
/// presents `menu` through the SAME policy-routed path the editable-text
/// hosts use (native `NSMenu` under the default macOS policy when the menu
/// is flat; the in-canvas `Popup<Menu>` otherwise, or off-macOS).
///
/// The child sees the right-click FIRST (dispatch bubbles child → wrapper):
/// a child that owns its own right-click (a `TextField` with its own
/// context menu) consumes the event and the wrapper never fires; a child
/// that ignores it (a `Text`, `Button`, `Container`) lets it bubble to the
/// wrapper, which presents `menu`.
///
/// `W` is the wrapped widget's type (carried for the `context_menu(self)
/// -> ContextMenuWrapper<Self>` signature); the child itself is owned
/// by the arena by [`WidgetId`] after registration.
pub struct ContextMenuWrapper<W> {
    /// Declarative sizing overrides folded into this node's `LayoutStyle`.
    sizing: LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,
    /// Post-registration arena id for the single child.

    /// The menu popped on right-click. Re-lowered into a fresh entry vec
    /// per open (the fresh-vec-per-open contract).
    binding: Rc<ContextMenuBinding>,
    uses_host_menu: bool,
    /// The ONE activation event every row of
    /// `menu` (submenus included) fires into — lazily minted, shared with each
    /// presented `Popup<Menu>`.
    /// Carries the wrapped widget's type for the `ContextMenuWrapper<Self>`
    /// return shape; the child is owned by the arena, so this is a marker.
    _child_ty: PhantomData<fn() -> W>,
}

impl<W: Widget> ContextMenuWrapper<W> {
    /// Wrap `child` so a right-click that reaches it pops `menu`. Prefer
    /// [`WidgetContextMenu::context_menu`] (the fluent form).
    ///
    /// Construct inside the widget build session. The child is owned by its arena;
    /// native hosts share their existing binding and retain their own open handler.
    pub fn new(child: W) -> Self {
        // api-h3 W: the context-menu attach reads this probe before mount.
        openapp_widget::__private::register_widget_probes::<Self>();
        // The substrate cannot name widgets' Menu/DocMenuTarget vocabulary. Its
        // read-only inversion hook exposes this single binding type, never a
        // per-widget downcast or a second mutable policy store.
        let native = child.context_menu_binding().map(|binding| {
            Rc::clone(
                binding
                    .downcast_ref::<Rc<ContextMenuBinding>>()
                    .expect("framework context-menu binding type invariant"),
            )
        });
        let uses_host_menu = native.is_some();
        let binding = native.unwrap_or_else(|| {
            ContextMenuBinding::new(crate::editor::caret_edit::ContextMenuChoice::None)
        });
        Self {
            sizing: LayoutStyle::default(),
            child: ChildSlot::new(child),
            binding,
            uses_host_menu,
            _child_ty: PhantomData,
        }
    }

    /// Present the menu at window-space `pos` (already `to_window`-mapped)
    /// by re-lowering the builder into a fresh entry vec and routing it
    /// through the shared policy-aware presenter.
    fn present(
        &self,
        ctx: &mut EventCtx<'_>,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
        modifiers: Modifiers,
    ) {
        let anchor = ctx.to_window(pos);
        let state = ContextMenuCtx::new(false, false, true).with_modifiers(modifiers);
        let request = MenuRequest::new(&state, false, anchor, MenuTarget::Host);
        if let crate::editor::caret_edit::ContextMenuChoice::Custom(policy) = self.binding.choice()
        {
            if let Some(menu) = policy(
                &request,
                MenuDefaults::new(Vec::new(), Rc::clone(&self.binding)),
            ) {
                crate::correction_menu::present_context_menu(ctx, anchor, menu);
            }
        }
    }
}

impl<W: Widget> Renderable for ContextMenuWrapper<W> {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — the child is painted by `paint_subtree`'s recursion.
    }
}

impl<W: Widget> Sizable for ContextMenuWrapper<W> {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl<W: Widget> Widget for ContextMenuWrapper<W> {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContextMenuWrapper"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// Single-child transparent FILL contribution (the `Sticky` /
    /// `Container` pass-through shape): the child fills this node's box
    /// with zero padding.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                // sizing-ssot-22: classified ANCHORED (`Some(StartTop)`), not
                // fill(`None`) — flipping REGRESSED the representative dump
                // (card -22 evidence `s22_context_menu_{before,after}.png`): the
                // wrapped right-click target (a hug-natural `text_field`)
                // stretched to this wrapper's whole box — which absorbs free
                // parent extent via the FillContainer-family grow base — so the
                // target ballooned to near-viewport size. A dispatch-transparent
                // attach wrapper must never change its child's geometry.
                // Revisit only with a scene that needs full-width targets.
                .with_anchor(openapp_geo::Alignment::StartTop)
                // w5-118: a TRANSPARENT wrapper (it changes the input channel, never
                // the geometry) — its fill intent derives from the wrapped child, and
                // a structural placement reaches through it to the child. Was
                // (sizing-ssot-01): a deliberate fill that grew unconditionally.
                .with_pass_through(true),
        )
    }

    /// Intercept the context-menu trigger and present the menu. Both the
    /// canonical right-button `MouseDown` and the macOS `Ctrl`+left-click
    /// convention route here, mirroring `TextField` /
    /// `TextArea`. Any other event bubbles (`Ignored`) so the wrapper is
    /// otherwise fully transparent to dispatch.
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Right,
                pos,
                modifiers,
                ..
            } if !self.uses_host_menu => {
                self.present(ctx, *pos, *modifiers);
                EventResult::Handled
            }

            _ => EventResult::Ignored,
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}

impl<W: Widget> openapp_widget::__private::WidgetProbes for ContextMenuWrapper<W> {
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.binding)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────

/// State at the right-click which opened this menu. Defaults already obey
/// the host's read-only policy before an application inspects or extends them.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MenuRequest {
    /// A nonempty selection is active in the host.
    pub has_selection: bool,
    /// The clipboard carries text the host can paste.
    pub clipboard_has_text: bool,
    /// The host has no committed text.
    pub content_empty: bool,
    /// Native mutation rows were removed for this read-only host.
    pub read_only: bool,
    /// Modifier keys held for the triggering press.
    pub modifiers: Modifiers,
    /// The triggering press in receiving-window coordinates.
    pub position: openapp_geo::space::Point<openapp_geo::space::Window>,
    /// What the press hit, as finely as the host can name it.
    pub target: MenuTarget,
}
impl MenuRequest {
    pub(crate) fn new(
        ctx: &ContextMenuCtx,
        read_only: bool,
        position: openapp_geo::space::Point<openapp_geo::space::Window>,
        target: MenuTarget,
    ) -> Self {
        Self {
            has_selection: ctx.has_selection,
            clipboard_has_text: ctx.clipboard_has_text,
            content_empty: ctx.content_empty,
            read_only,
            modifiers: ctx.modifiers,
            position,
            target,
        }
    }
}

/// **What a right-click hit** (one context-menu door): the
/// [`MenuRequest`]'s target. Exhaustive on purpose — a new target is a
/// compile error an application's `match` should see, never a `_` arm that
/// hides it.
#[derive(Clone, Debug)]
pub enum MenuTarget {
    /// The host itself — a field, an area, a code editor, a button: the host
    /// names no finer target.
    Host,
    /// A document editor's block, table cell and inline object under the
    /// press ([`crate::RichDocArea`]).
    Document(crate::DocMenuTarget),
}

/// The host's freshly built edit and correction rows. Consume these to retain
/// native actions while composing an application menu; each open owns its rows.
pub struct MenuDefaults {
    entries: Vec<ContextMenuEntry>,
    binding: Rc<ContextMenuBinding>,
}
impl MenuDefaults {
    pub(crate) fn new(entries: Vec<ContextMenuEntry>, binding: Rc<ContextMenuBinding>) -> Self {
        binding.begin_menu();
        Self { entries, binding }
    }
    /// Whether the host supplies no default rows.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Number of default rows, including separators.
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Current default row labels in their displayed order.
    pub fn labels(&self) -> impl Iterator<Item = String> + '_ {
        self.entries.iter().map(|entry| entry.label.peek())
    }
    /// **A keyed row of THIS host**: choosing it fires `action`
    /// through the host's `context_menu_activated()` — the one channel every
    /// row reports through (a row carries its id, never a
    /// closure). Add it to the menu the policy returns.
    pub fn item(
        &self,
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        action: impl Into<ActionId>,
    ) -> openapp_platform_services::MenuItem {
        crate::menu_widget::lower_entry(ContextMenuEntry::command(label, action), &self.binding)
    }
    /// Preserve the host's actions in an ordinary Menu, ready to extend using
    /// its items. Returning a fresh Menu instead deliberately replaces defaults.
    pub fn into_menu(self) -> crate::Menu {
        crate::Menu::new(
            self.entries
                .into_iter()
                .map(|entry| crate::menu_widget::lower_entry(entry, &self.binding))
                .collect(),
        )
    }
}

pub(crate) type MenuPolicy = dyn Fn(&MenuRequest, MenuDefaults) -> Option<crate::Menu>;

#[cfg(test)]
mod tests {
    use super::*;

    /// Install an en-US `FluentTranslator` over this crate's per-crate catalog
    /// (`crates/openapp-widgets/i18n/`) so the `tr!`-routed labels resolve to
    /// their English source strings. Behavior-preserving: post-migration these
    /// tests assert the SAME English output, now through the production `tr!`
    /// path instead of a hardcoded literal. The translator slot is
    /// `thread_local!`, and `cargo test` runs each `#[test]` on its own thread,
    /// so installing here is sound (no cross-test sharing).
    fn install_en_us_widgets_translator() {
        let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
        let translator =
            openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
                .expect("build the en-US FluentTranslator over crates/openapp-widgets/i18n");
        openapp_i18n::install_translator(std::rc::Rc::new(translator));
    }

    fn make_default_menu() -> DefaultTextContextMenu {
        DefaultTextContextMenu::new()
    }

    #[test]
    fn ctx_constructor_round_trips() {
        let ctx = ContextMenuCtx::new(true, false, true);
        assert!(ctx.has_selection);
        assert!(!ctx.clipboard_has_text);
        assert!(ctx.content_empty);
    }

    #[test]
    fn entries_empty_state_returns_empty_vec() {
        let menu = make_default_menu();
        let ctx = ContextMenuCtx::new(false, false, true);
        let entries = menu.entries(&ctx);
        assert_eq!(entries.len(), 0);
    }

    #[test]
    fn entries_with_selection_includes_cut_and_copy() {
        // Migration (p5i18n-15): the labels now resolve through `tr!`; install an
        // en-US translator so they resolve to the English source strings.
        install_en_us_widgets_translator();
        let menu = make_default_menu();
        let ctx = ContextMenuCtx::new(true, false, false);
        let entries = menu.entries(&ctx);
        let labels: Vec<String> = entries.iter().map(|e| e.label.peek()).collect();
        // No clipboard text and content non-empty: Cut, Copy, Select All.
        assert_eq!(labels, vec!["Cut", "Copy", "Select All"]);
    }

    #[test]
    fn entries_with_clipboard_includes_paste() {
        install_en_us_widgets_translator();
        let menu = make_default_menu();
        let ctx = ContextMenuCtx::new(false, true, true);
        let entries = menu.entries(&ctx);
        let labels: Vec<String> = entries.iter().map(|e| e.label.peek()).collect();
        assert_eq!(labels, vec!["Paste"]);
    }
}
