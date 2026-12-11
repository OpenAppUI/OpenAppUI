//! Menu data types and the menu-bar runtime API: [`MenuDef`] / [`MenuItem`] /
//! [`MenuRole`], the [`MenuBackend`] boundary trait, and the
//! `MenuPolicy`-keyed [`set_menu_policy`] / [`set_menu_bar`] entry points.
//!
//! - [`MenuDef`] + [`MenuItem`] — the data description of a menu. `MenuItem`
//!   covers actions (a stable `ActionId` plus the typed event it fires),
//!   separators, static and reactive submenus, disabled rows,
//!   framework-defined roles (`Predefined(MenuRole)`) and `Command(ActionId)`
//!   rows resolved through [`crate::commands`].
//! - [`MenuBackend`] — the boundary trait between the menu-bar dispatch and a
//!   backend: [`MenuBackend::set_app_global`] + [`MenuBackend::set_per_window`].
//!   `MockMenuBackend` (`__test-support`) records both.
//! - [`set_menu_policy`] + [`set_menu_bar`] — the app-global policy setter and
//!   the policy-keyed dispatch entry point.
//!
//! The in-canvas `MenuPolicy::Drawn` rendering lives in `openapp-widgets`
//! (`MenuBar` + `Menu`, each inside a `Popup`); this module owns only the data
//! types and the dispatch. The native backends (`NSMenu` on macOS, an `HMENU`
//! bar on Windows, the desktop menu export on Linux) are referenced only from
//! the `MenuPolicy::Native` arm of [`set_menu_bar`], so a binary that never
//! selects the native policy does not link them.
//!
//! # `MenuPolicy` is application-global
//!
//! `set_menu_policy(policy)` sets a one-shot process-global policy.
//! Subsequent calls with the same policy are no-ops; calls with a different
//! policy return a [`MenuPolicyConflict`].
//! `MenuPolicy::Drawn` is the implicit default (no `set_menu_policy` call
//! required); the first `set_menu_bar` invocation under the implicit default
//! freezes the policy.

use crate::commands::ActionId;
use openapp_signals::Event;
use std::sync::{Mutex, OnceLock};

use openapp_platform::{MenuPolicy, PlatformError, Shortcut, WindowId};

// NOTE: `MenuDef` carries reactive event/state handles → `!Send + !Sync`.
// The per-window registry therefore lives in a `thread_local!` cell
// rather than a `static Mutex` — production callers register +
// consume from the main thread; the menu surface is main-thread-only. `set_menu_policy` itself stores
// only `MenuPolicy` (`Copy + Send + Sync`), so its storage cell can
// safely be a `static Mutex<Option<MenuPolicy>>`.

// ─────────────────────────────────────────────────────────────────────────
// MenuDef + MenuItem
// ─────────────────────────────────────────────────────────────────────────

/// Data-driven menu description, used by the menu bar, context menus and
/// the tray.
///
/// The `label` is the top-level menu's display label (e.g. `"File"`,
/// `"Edit"`); for the root menu bar the label is informational
/// (rendered nowhere on macOS NSMenu — the root bar's items are the
/// labels users see). The `items` vector holds the menu's entries in
/// display order.
///
/// `Clone` is derived; each [`MenuItem::Action`]'s callback is wrapped
/// in `Rc` so cloning a `MenuDef` is cheap (no callback cloning,
/// reference-count bumps only).
#[derive(Clone)]
#[non_exhaustive]
pub struct MenuDef {
    /// Display label for this menu. The framework's in-canvas
    /// `Popup<MenuBar>` renderer paints this
    /// as the top-of-window menu-bar entry; the Native NSMenu
    /// backend assigns it to `NSMenu::title`. Reactive: read where
    /// shown — the strip paints it, the native menu's re-install effect
    /// touches it ([`MenuDef::touch_reactive_state`]).
    pub label: openapp_signals::MaybeSignal<String>,
    /// Items rendered inside this menu, in display order. Empty
    /// vectors render an empty dropdown (or empty NSMenu on the
    /// Native path) — the framework does NOT auto-hide empty menus.
    pub items: Vec<MenuItem>,
}

impl MenuDef {
    /// Construct a [`MenuDef`] with the given label and items.
    pub fn new(
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        items: Vec<MenuItem>,
    ) -> Self {
        Self {
            label: label.into(),
            items,
        }
    }
}

impl std::fmt::Debug for MenuDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuDef")
            .field("label", &self.label.peek())
            .field("items", &self.items)
            .finish()
    }
}

/// One entry in a [`MenuDef`].
///
/// `Action` carries a stable `ActionId` and typed `Event<ActionId>`
/// (Clone-able, in place of a central `ActionRegistry`), `Command`
/// provides the spec's `ActionId` indirection (resolved through
/// [`crate::commands`]), and `Predefined(MenuRole)` supplies the
/// framework-defined standard operations — the edit roles (Undo / Redo /
/// Cut / Copy / Paste / Select All), the window roles (Close Window /
/// Minimize / Zoom), and `Quit` — see [`MenuItem::Predefined`] and
/// [`MenuItem::Command`]. (About / Hide / Hide Others / Show All are not
/// [`MenuRole`]s: they are supplied by the synthesized application menu
/// on the native path.)
///
/// # No custom-widget variant (by design)
///
/// There is deliberately **no** `MenuItem::custom(impl Widget)` /
/// content-slot variant, and one is not planned. A `MenuDef` is a *data*
/// description, not a widget tree, for two load-bearing reasons:
///
/// - **It lowers to a native `NSMenu`.** Under
///   [`MenuPolicy::Native`] a `MenuDef`
///   installs as `NSApp.mainMenu` (`NSMenuItem` per entry — see
///   `crate::macos::menu`). An arbitrary Skia-painted OpenApp widget
///   (a hoverable/drag cell grid, a color wheel, a live search field) has
///   no `NSMenuItem` representation, so a `custom` variant could only ever
///   work under the in-canvas `Drawn` policy — a variant that
///   silently no-ops or panics on the native path is exactly the kind of
///   policy-dependent partial API this crate avoids.
/// - **It is `Clone + Debug` and re-installed on every reactive change.**
///   `WidgetApp`'s native-menu effect clones the whole `MenuDef` and
///   re-translates it whenever a Tier-2 signal ([`MenuItem::enabled_when`]
///   / [`MenuItem::checked`]) flips. `Box<dyn Widget>` is neither `Clone`
///   nor cheap to re-instantiate; hosting one here would break the data
///   model the whole menu pipeline (native + in-canvas + mock backend)
///   depends on.
///
/// **When you need a bespoke interactive picker that opens like a menu**
/// (the Google-Docs / Word "Insert ▸ Table" cell-grid sizer, a color
/// well, a date grid), use the primitive that is already generic over
/// content: `openapp_widget::Popup<W>`. It anchors to a trigger,
/// dismisses on outside-click / Escape / programmatic close, focus-scopes
/// its content, and paints on the same overlay z-layer the menus do — so a
/// custom picker sits as a **peer** of your `MenuDef`-based menus, not
/// nested inside them. See the `examples/table-size-picker` crate for a
/// worked drag-to-size grid, and the `openapp_widget::popup` module docs
/// for the full pattern writeup. A keyed menu event subscriber cannot open
/// such a popup itself (it receives no `EventCtx`); anchor the picker to
/// its own trigger widget instead.
///
/// ## Side-opening a picker from a hovered menu ROW (G67)
///
/// When the trigger is not a standalone toolbar button but a **row inside
/// an open in-canvas menu** — "Insert ▸ Table" cascading a cell-grid on
/// hover, the way a native submenu row cascades — you still do NOT get a
/// custom-widget `MenuItem`. The refusal above stands: `MenuDef` remains
/// pure `Clone + Debug` data that can lower to an `NSMenu`. Instead the
/// in-canvas `Menu` body widget exposes the two primitives your peer
/// `Popup<W>` needs, and you attach the picker to a named row yourself:
///
/// - **`Menu::cursor_signal()`** — the reactive hovered/highlighted-
///   row read surface (a `Signal<Option<usize>>`, written by both pointer
///   hover and keyboard Arrow-nav; there is deliberately no `on_hover`
///   callback). Watch it; when it names your trigger row's index, open
///   the picker.
/// - **`Menu::row_anchor_region(idx)`** — a live owner-bound row attachment.
///   Pass `region.trailing_point()` to `Popup::anchor_region`; the receiving
///   runtime resolves the owner's current frame before native placement.
///   `Menu::row_anchor_rect(idx)` exposes Local geometry for inspection only.
///
/// The custom picker still sits as a **peer** `Popup<W>` on the overlay
/// z-layer, not nested inside the `MenuDef`. This keeps the data model
/// intact while giving a row-triggered bespoke surface the exact anchor a
/// native submenu would get.
///
/// **When the menu is opened by a `MenuButton`** (the usual in-chrome
/// "Insert ▸ …" trigger), you do NOT reach the two `Menu` accessors above —
/// the button builds a fresh `Menu` on every open and holds it privately.
/// Instead the button hands you the two, pre-combined, as ONE stable reactive
/// surface: `MenuButton::highlighted_row_anchor_signal() -> Signal<Option<(usize,
/// PopupRegion)>>`. Watch it; when it names your trigger row's
/// index, mount your peer with `anchor_region(region.trailing_point())`. The
/// signal is the button's, so it survives the per-open menu rebuild — bind your
/// side-popup to it once. The raw `Menu` accessors remain for a hand-built
/// `Popup<Menu>` you own directly.
///
/// `#[non_exhaustive]` so further variants can be added non-breakingly.
#[derive(Clone)]
#[non_exhaustive]
pub enum MenuItem {
    /// An actionable item — clickable label with an optional
    /// keyboard shortcut and a callback. `enabled = false` renders the
    /// item disabled (grayed-out) without removing it from the menu.
    #[non_exhaustive]
    Action {
        /// Display label — reactive, read where shown.
        label: openapp_signals::MaybeSignal<String>,
        /// Keyboard accelerator shown alongside the label (macOS
        /// convention: `⌘N`, `⌘⇧Z`). `Display` impl on [`Shortcut`]
        /// renders the label form.
        shortcut: Option<Shortcut>,
        /// Stable row identity, shared with registered action metadata when present.
        id: ActionId,
        /// Typed activation channel. A selected, enabled row fires its id once.
        sink: Event<ActionId>,
        /// Whether the item is enabled. `false` ⇒ rendered disabled
        /// (gray) and no activation is emitted on click.
        /// The STATIC arm; composes with `enabled_when` through
        /// [`MenuItem::is_enabled`].
        enabled: bool,
        /// Tier-2 REACTIVE enabled arm (menu buildout 2026-07-06; set
        /// via [`MenuItem::enabled_when`]): when `Some`, the item's
        /// effective enabled state is `enabled && enabled_when.get()`.
        /// The read happens at render/translation time, so it
        /// subscribes whatever reactive scope is active — the
        /// in-canvas strip's paint pass, or the `WidgetApp` native
        /// re-install effect.
        enabled_when: Option<openapp_signals::ReadSignal<bool>>,
        /// Tier-2 reactive checkmark (set via [`MenuItem::checked`]):
        /// when `Some`, the item renders checked iff the signal reads
        /// `true` (NSMenuItem `state` natively; a leading "✓" in-canvas).
        checked: Option<openapp_signals::ReadSignal<bool>>,
        /// **G92 — side-opening row (set via [`MenuItem::side_opening`]).**
        /// When `true` the drawn (in-canvas) row painter draws the SAME
        /// trailing stroked chevron a [`Self::Submenu`] row draws, marking
        /// a row that cascades an app-owned peer surface (a `Popup<W>`
        /// anchored via
        /// [`MenuButton::highlighted_row_anchor_signal`](../../openapp_widgets/struct.MenuButton.html)),
        /// so the user sees a side menu exists even though the framework
        /// does not own its content. It is a STATIC structural property of
        /// the row (like `Submenu`-vs-`Command`), carried in the item data,
        /// so it survives every per-open menu rebuild. The native NSMenu
        /// backend IGNORES it (AppKit has no per-item side-open disclosure
        /// short of a real `setSubmenu:`).
        side_opening: bool,
    },
    /// A visual separator (horizontal rule on macOS NSMenu; gray hr
    /// in-canvas).
    Separator,
    /// A nested submenu. The submenu's [`MenuDef::label`] is the
    /// submenu trigger's display label (e.g. `"File"` opens a submenu
    /// containing `"New"` / `"Quit"` / etc.).
    Submenu(MenuDef),
    /// A disabled (greyed-out) display-only label with no shortcut /
    /// action. Useful for section headers inside a menu (e.g.
    /// `"Recent Files"` heading above the list of recents). Distinct
    /// from `Action { enabled: false }` because the disabled variant
    /// has no shortcut column / callback at all.
    #[non_exhaustive]
    Disabled {
        /// Display label — reactive, read where shown.
        label: openapp_signals::MaybeSignal<String>,
    },
    /// A FRAMEWORK-DEFINED item: label, canonical shortcut,
    /// and BEHAVIOR are all supplied by the framework, keyed on
    /// [`MenuRole`]. Apps add e.g. `MenuItem::predefined(MenuRole::Copy)`
    /// and the framework routes the action to the focused widget (edit
    /// roles) or the key window (window roles) — no app-side closure.
    ///
    /// Selection paths converge on [`dispatch_menu_role`]: the native
    /// NSMenu backend attaches a target-action that queues the role
    /// (window roles use pure AppKit selectors instead); the in-canvas
    /// dropdown queues it directly. `WidgetApp` drains the queue each
    /// loop turn and performs the role.
    Predefined(MenuRole),
    /// A REGISTRY-RESOLVED row (the `ActionId` indirection): title, shortcut, and enabled state
    /// resolve through [`crate::commands`] at render/translation/
    /// activation time, and selection fires
    /// [`crate::commands::run_action`]. Late-binding: an id registered
    /// AFTER the menu installs resolves on the next render; an
    /// unresolved id renders as a disabled `⟨id⟩` label (traced — no
    /// silent breakage). Add via `MenuSection::command("note.new")` or
    /// [`MenuItem::command`].
    #[non_exhaustive]
    Command {
        /// The registry key resolved through [`crate::commands`] at
        /// render / translation / activation time.
        id: crate::commands::ActionId,
        /// **G92 — side-opening row (set via [`MenuItem::side_opening`]).**
        /// When `true` the drawn (in-canvas) row painter draws the SAME
        /// trailing stroked chevron a [`Self::Submenu`] row draws, marking
        /// a `Command` row that cascades an app-owned peer surface beside
        /// itself (paired with
        /// [`MenuButton::highlighted_row_anchor_signal`](../../openapp_widgets/struct.MenuButton.html)).
        /// A STATIC structural property carried in the item data, so it
        /// survives every per-open menu rebuild. The native NSMenu backend
        /// IGNORES it (AppKit has no per-item side-open disclosure short of
        /// a real `setSubmenu:`).
        side_opening: bool,
    },
    /// A submenu whose ROWS are reactive — the items are carried by a
    /// [`ReadSignal`](openapp_signals::ReadSignal), so an "Open Recent" /
    /// "Reopen Tab" list can update live without the app rebuilding and
    /// re-installing the whole menu bar. The sibling of [`Self::Submenu`]
    /// (whose `Vec<MenuItem>` is frozen at build time). Add via
    /// [`MenuItem::submenu_dynamic`].
    ///
    /// # Native path — per-submenu re-materialisation (G108)
    ///
    /// Under [`MenuPolicy::Native`](openapp_platform::MenuPolicy) the
    /// NSMenu backend (`crate::macos::menu`) subscribes exactly ONE effect
    /// to `items` when it builds this row and, on every `set()`, rebuilds
    /// **only this submenu's** `NSMenu` in place (`removeAllItems` +
    /// re-add) — it does NOT re-install `NSApp.mainMenu`. Rebuilds happen
    /// once per `set()` (a reactive effect, deduped on the dirty edge), not
    /// once per frame; a row dropped from the signal drops its
    /// `NSMenuItem` — and therefore its AppKit key equivalent — so no stale
    /// accelerator survives a rebuild.
    ///
    /// # Drawn (in-canvas) path
    ///
    /// The framework-drawn `Menu` widget paints this row like a static
    /// [`Self::Submenu`] trigger (its title and the cascade chevron) and
    /// materialises the CURRENT rows when the cascade opens, through
    /// [`Self::submenu_items`]. The in-canvas accelerator dispatcher
    /// (`openapp-widget`'s `try_menu_accelerator`) recurses into the current
    /// rows too, read through [`Self::submenu_dynamic_snapshot`].
    ///
    /// # `items` is `!Send` — build it with `new_shared_payload`
    ///
    /// `Vec<MenuItem>` is `!Send` (each [`Self::Action`] holds an
    /// reactive event handles), so the source cell is minted with
    /// [`Signal::new_shared_payload`](openapp_signals::Signal::new_shared_payload),
    /// not `Signal::new` (whose `T: Send` bound rejects it), or produced by
    /// [`derived_with_eq`](openapp_signals::derived_with_eq). A writable
    /// `Signal<Vec<MenuItem>>` coerces to the stored `ReadSignal` through
    /// [`MenuItem::submenu_dynamic`]'s `Into` bound.
    ///
    /// # Reactive depth
    ///
    /// A dynamic submenu nested DIRECTLY inside another dynamic submenu is
    /// materialised as a snapshot at each parent rebuild (it does not get
    /// its own independent live effect); a dynamic submenu nested inside
    /// static [`Self::Submenu`]s at any depth is fully live. The real
    /// consumer shape (a single "Open Recent" list) is fully reactive.
    #[non_exhaustive]
    SubmenuDynamic {
        /// The submenu trigger's display label (e.g. `"Open Recent"`) —
        /// reactive, read where shown.
        title: openapp_signals::MaybeSignal<String>,
        /// The reactive row source. Read (subscribing the reading scope)
        /// via [`ReadSignal::get`](openapp_signals::ReadSignal::get); the
        /// native rebuild effect is the canonical subscriber.
        items: openapp_signals::ReadSignal<Vec<MenuItem>>,
    },
}

/// The framework-defined menu-item vocabulary consumed by
/// [`MenuItem::Predefined`] — the standard operations "basically every
/// app" carries, with framework-supplied labels, canonical shortcuts,
/// and behavior.
///
/// # Behavior routing
///
/// - **Edit roles** (`Undo`/`Redo`/`Cut`/`Copy`/`Paste`/`SelectAll`)
///   are performed by SYNTHESIZING the role's canonical keystroke into
///   the focused window's event dispatch — the same path the physical
///   keyboard shortcut takes, so selection-aware clipboard semantics,
///   editor undo stacks, and focus discipline all come from the one
///   existing implementation. (On the native path AppKit intercepts
///   the physical ⌘C *because* the menu item claims it as a key
///   equivalent, fires the item's action, and the action synthesizes
///   the same ⌘C back into widget dispatch — click and keystroke are
///   indistinguishable downstream.)
/// - **Window roles** (`CloseWindow`/`Minimize`/`Zoom`) map to the
///   stock AppKit selectors (`performClose:`/`performMiniaturize:`/
///   `performZoom:`) on the native macOS path. Everywhere else they are
///   queued like edit roles and the drain performs them through
///   [`MenuRole::perform_window_role`]: Close Window goes through the
///   window's close policy, Minimize and Zoom through the platform's
///   window-op queue.
/// - **App roles** (`Quit`) are performed by the widget layer's role
///   drain resolving the selection to
///   [`openapp_platform::request_quit`], the framework's graceful
///   cross-platform shutdown (windows close through their normal
///   teardown, then the loop exits — not a hard process termination).
///   Both the native NSMenu item and the in-canvas dropdown queue it
///   through [`dispatch_menu_role`] like edit roles, so a single drain
///   arm owns the behavior on every platform — letting an app's OWN File → "Exit" trigger the same graceful path
///   the synthesized macOS app-menu "Quit *App*" (`terminate:`) does.
///
/// `#[non_exhaustive]`: new roles are non-breaking additions.
///
/// # Labels + i18n
///
/// **macOS supplies no titles for these roles** (nor for the synthesized
/// application menu's About / Hide / Hide Others / Show All / Quit): every
/// word is ours. [`MenuRole::label`] titles a row through the one door
/// [`menu_word`](crate::menu_word): the framework catalog's
/// `menu-*` word in the active language once the umbrella has installed the
/// word source, else the English word — never a key literal, never nothing.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuRole {
    /// Undo — ⌘Z on macOS, Ctrl+Z on Windows and Linux; routed to the
    /// focused widget's editing surface.
    Undo,
    /// Redo — ⇧⌘Z on macOS, Ctrl+Shift+Z on Windows and Linux (the
    /// accelerator plus Y also redoes on every host); routed to the focused
    /// widget's editing surface.
    Redo,
    /// Cut — ⌘X on macOS, Ctrl+X on Windows and Linux; selection-aware,
    /// routed to the focused widget.
    Cut,
    /// Copy — ⌘C on macOS, Ctrl+C on Windows and Linux; selection-aware,
    /// routed to the focused widget.
    Copy,
    /// Paste — ⌘V on macOS, Ctrl+V on Windows and Linux; routed to the
    /// focused widget.
    Paste,
    /// Select All — ⌘A on macOS, Ctrl+A on Windows and Linux; routed to the
    /// focused widget.
    SelectAll,
    /// Close Window — ⌘W on macOS, Ctrl+W on Windows and Linux;
    /// `performClose:` on the native macOS path, elsewhere the user closing
    /// the window through its close policy.
    CloseWindow,
    /// Minimize — ⌘M on macOS, Ctrl+M on Windows and Linux;
    /// `performMiniaturize:` on the native macOS path, elsewhere the
    /// platform's minimize window op.
    Minimize,
    /// Zoom — no chord on any host; `performZoom:` on the native macOS path,
    /// elsewhere the platform's toggle-zoom window op.
    Zoom,
    /// Quit — ⌘Q on macOS, Ctrl+Q on Windows and Linux; the application's
    /// own "Exit"/"Quit" item. Resolved by
    /// the widget layer's role drain to
    /// [`openapp_platform::request_quit`], the framework's graceful
    /// cross-platform shutdown (every window closes through its normal
    /// teardown, then the loop exits). Unlike the window roles it is
    /// NOT a stock AppKit selector: it queues through [`dispatch_menu_role`]
    /// on both the native and in-canvas paths so the one drain arm owns
    /// the behavior everywhere.
    Quit,
}

impl MenuRole {
    /// The row's title in the active language, through the one door
    /// [`menu_word`](crate::menu_word) (macOS supplies no title; see the
    /// type-level i18n note). Read inside a reactive scope it
    /// follows a live language change.
    pub fn label(self) -> String {
        crate::menu_word(&crate::MenuWord::Role(self))
    }

    /// The role's canonical accelerator, if it has one, authored with the
    /// virtual accelerator (⌘ on macOS, Ctrl on Windows and Linux). This is
    /// BOTH the rendered shortcut and — for edit roles — the keystroke
    /// [`dispatch_menu_role`]'s drain synthesizes into widget dispatch.
    pub fn shortcut(self) -> Option<Shortcut> {
        use openapp_platform::{Key, Modifiers};
        // Windows-port Wave 2 (svc-07): authored with the VIRTUAL accelerator
        // (⌘ on macOS, Ctrl elsewhere — `Modifiers::ACCELERATOR`), never the
        // concrete `CMD` bit, so the in-canvas chord matcher and the
        // collision guard resolve the same physical key on every host.
        // `Shortcut`'s `Display` still renders ⌘ on macOS.
        // U5-3 — the edit half delegates to the one EditCommand table.
        if let Some(command) = self.edit_command() {
            return Some(command.shortcut());
        }
        let accel = Modifiers::ACCELERATOR;
        let chr = |m: Modifiers, c: &str| Some(Shortcut::new(m, Key::Character(c.to_string())));
        match self {
            Self::Undo | Self::Redo | Self::Cut | Self::Copy | Self::Paste | Self::SelectAll => {
                None
            }
            Self::CloseWindow => chr(accel, "w"),
            Self::Minimize => chr(accel, "m"),
            Self::Zoom => None,
            Self::Quit => chr(accel, "q"),
        }
    }

    /// Whether this role is performed by keystroke synthesis into the
    /// focused widget (edit roles) as opposed to a window-level
    /// operation (window roles).
    pub fn is_edit_role(self) -> bool {
        self.edit_command().is_some()
    }

    /// Perform an APP or WINDOW role on `window` (the menu-focused window):
    /// [`Self::Quit`] requests the graceful quit
    /// ([`openapp_platform::request_quit`]). [`Self::CloseWindow`] is the
    /// user closing `window`: it is queued for the next close drain, where
    /// the window's [`ClosePolicy`](openapp_platform::ClosePolicy) decides it
    /// as it decides the window's close button. [`Self::Minimize`] and
    /// [`Self::Zoom`] go through the platform's window-op queue. Returns
    /// `false` for an edit role, which the caller performs by keystroke
    /// synthesis ([`Self::edit_command`]).
    pub fn perform_window_role(self, window: WindowId) -> bool {
        use openapp_platform::WindowOp;
        match self {
            Self::Quit => openapp_platform::request_quit(),
            Self::CloseWindow => openapp_platform::__private::request_user_window_close(window),
            Self::Minimize => openapp_platform::request_window_op(window, WindowOp::Minimize),
            Self::Zoom => openapp_platform::request_window_op(window, WindowOp::ToggleZoom),
            Self::Undo | Self::Redo | Self::Cut | Self::Copy | Self::Paste | Self::SelectAll => {
                return false
            }
        }
        true
    }

    /// The edit command this role performs, if it is an edit role (the one
    /// [`openapp_platform::EditCommand`] table owns the chord).
    pub fn edit_command(self) -> Option<openapp_platform::EditCommand> {
        use openapp_platform::EditCommand;
        match self {
            Self::Undo => Some(EditCommand::Undo),
            Self::Redo => Some(EditCommand::Redo),
            Self::Cut => Some(EditCommand::Cut),
            Self::Copy => Some(EditCommand::Copy),
            Self::Paste => Some(EditCommand::Paste),
            Self::SelectAll => Some(EditCommand::SelectAll),
            Self::CloseWindow | Self::Minimize | Self::Zoom | Self::Quit => None,
        }
    }
}

impl std::fmt::Debug for MenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Action {
                label,
                shortcut,
                enabled,
                side_opening,
                id,
                ..
            } => f
                .debug_struct("Action")
                .field("label", label)
                .field("shortcut", shortcut)
                .field("enabled", enabled)
                .field("side_opening", side_opening)
                .field("id", id)
                .finish(),
            Self::Separator => f.write_str("Separator"),
            Self::Submenu(def) => f.debug_tuple("Submenu").field(def).finish(),
            Self::Disabled { label } => f.debug_struct("Disabled").field("label", label).finish(),
            Self::Predefined(role) => f.debug_tuple("Predefined").field(role).finish(),
            Self::Command { id, side_opening } => f
                .debug_struct("Command")
                .field("id", id)
                .field("side_opening", side_opening)
                .finish(),
            Self::SubmenuDynamic { title, .. } => f
                .debug_struct("SubmenuDynamic")
                .field("title", title)
                .field("items", &"<ReadSignal<Vec<MenuItem>>>")
                .finish(),
        }
    }
}

impl MenuItem {
    /// Construct a keyed row whose activation is delivered through `sink`.
    pub fn item(
        label: impl Into<openapp_signals::MaybeSignal<String>>,
        shortcut: Option<Shortcut>,
        id: impl Into<ActionId>,
        sink: Event<ActionId>,
    ) -> Self {
        Self::Action {
            label: label.into(),
            shortcut,
            id: id.into(),
            sink,
            enabled: true,
            enabled_when: None,
            checked: None,
            side_opening: false,
        }
    }

    /// Activate a data row after checking its current local and registered gates.
    /// All drawn, native and accelerator routes share this operation.
    pub fn activate(&self) -> bool {
        if !self.is_enabled() {
            return false;
        }
        match self {
            Self::Action { id, sink, .. } => {
                sink.fire(id.clone());
                true
            }
            Self::Command { id, .. } => crate::commands::run_action(id),
            Self::Predefined(role) => {
                dispatch_menu_role(*role);
                true
            }
            _ => false,
        }
    }

    /// Convenience constructor for a separator.
    pub fn separator() -> Self {
        Self::Separator
    }

    /// Convenience constructor for a submenu.
    pub fn submenu(def: MenuDef) -> Self {
        Self::Submenu(def)
    }

    /// Convenience constructor for a submenu whose ROWS are reactive — the
    /// items come from a [`ReadSignal`](openapp_signals::ReadSignal), so an
    /// "Open Recent" / "Reopen Tab" list updates live without the app
    /// re-installing the whole menu bar. See [`MenuItem::SubmenuDynamic`] for
    /// the native re-materialisation contract, the drawn-path (G108-W)
    /// follow-on, and the `!Send`-payload note.
    ///
    /// The `items` bound accepts a writable
    /// [`Signal<Vec<MenuItem>>`](openapp_signals::Signal) (minted with
    /// [`Signal::new_shared_payload`](openapp_signals::Signal::new_shared_payload)
    /// — `Vec<MenuItem>` is `!Send`), a `ReadSignal`, or a
    /// [`derived_with_eq`](openapp_signals::derived_with_eq) output — the same
    /// `impl Into<ReadSignal<_>>` shape [`MenuItem::enabled_when`] uses. (An
    /// `openapp_widget::MaybeSignal` is not reachable here — that type lives in
    /// `openapp-widget`, which sits ABOVE this crate — so the reactive-only
    /// `ReadSignal` is the equivalent; a STATIC row list uses
    /// [`MenuItem::submenu`].)
    // G108-W repaid the AP#11 deferral: the framework example caller is
    // examples/widget-showcase's in-header File menu ("Open Recent", the
    // menu-bar-group band), which drives the SAME shared row signal the drawn
    // strip materialises. Also the live app caller is CoWriterOA's "Open Recent"
    // (GAPS G108).
    pub fn submenu_dynamic(
        title: impl Into<openapp_signals::MaybeSignal<String>>,
        items: impl Into<openapp_signals::ReadSignal<Vec<MenuItem>>>,
    ) -> Self {
        Self::SubmenuDynamic {
            title: title.into(),
            items: items.into(),
        }
    }

    /// **G108 / G108-W — the ONE materialisation point for a dynamic
    /// submenu's rows.** Returns `Some(current_rows)` for a
    /// [`Self::SubmenuDynamic`] by reading its `items`
    /// [`ReadSignal`](openapp_signals::ReadSignal) — a REACTIVE read
    /// ([`ReadSignal::get`](openapp_signals::ReadSignal::get)), so a call
    /// inside a reactive scope subscribes that scope to the row source; a call
    /// in a bare event/dispatch path (no active tracking scope) is a plain
    /// snapshot. `None` for every other variant.
    ///
    /// This is the SINGLE reader both surfaces share: the native NSMenu rebuild
    /// effect (`crate::macos::menu`) and the drawn `openapp-widgets` `Menu`
    /// cascade both materialise the submenu's rows through here, so there are
    /// never two independent readers of the one signal (G108-W).
    pub fn submenu_dynamic_items(&self) -> Option<Vec<MenuItem>> {
        match self {
            Self::SubmenuDynamic { items, .. } => Some(items.get()),
            _ => None,
        }
    }

    /// The same rows as [`Self::submenu_dynamic_items`], read WITHOUT
    /// subscribing (`peek`): the one-shot materialisation a native realizer
    /// uses where the row source is followed elsewhere (a dynamic submenu
    /// nested in a dynamic submenu's rebuild; a tray menu, which its installed
    /// item's re-install effect follows).
    ///
    /// Also the in-canvas accelerator dispatcher's read: a one-shot dispatch
    /// lookup must not subscribe.
    pub fn submenu_dynamic_snapshot(&self) -> Option<Vec<MenuItem>> {
        match self {
            Self::SubmenuDynamic { items, .. } => Some(items.peek()),
            Self::Action { .. }
            | Self::Separator
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::Command { .. } => None,
        }
    }

    /// Convenience constructor for a disabled-label item.
    pub fn disabled(label: impl Into<openapp_signals::MaybeSignal<String>>) -> Self {
        Self::Disabled {
            label: label.into(),
        }
    }

    /// Convenience constructor for a framework-defined item — see
    /// [`MenuRole`] for the vocabulary and routing.
    pub fn predefined(role: MenuRole) -> Self {
        Self::Predefined(role)
    }

    /// Convenience constructor for a registry-resolved row (Tier 3a) —
    /// see [`MenuItem::Command`] and [`crate::commands`].
    pub fn command(id: impl Into<crate::commands::ActionId>) -> Self {
        Self::Command {
            id: id.into(),
            side_opening: false,
        }
    }

    /// Tier-2 builder — gate this item's enabled state on a
    /// `Signal<bool>` / `ReadSignal<bool>` / `derived(..)` (effective enabled
    /// = static `enabled` AND the signal). Stored read-only: the menu only
    /// reads it. Renderers read the signal per frame/translation, so
    /// state flips propagate reactively (the in-canvas strip through
    /// its paint subscription; the native menu through `WidgetApp`'s
    /// re-install effect).
    ///
    /// No-op on non-`Action` variants (separators/submenus/predefined
    /// items carry no app-controlled enabled state); debug builds
    /// assert to catch the misuse.
    pub fn enabled_when(mut self, signal: impl Into<openapp_signals::ReadSignal<bool>>) -> Self {
        if let Self::Action { enabled_when, .. } = &mut self {
            *enabled_when = Some(signal.into());
        } else {
            debug_assert!(false, "MenuItem::enabled_when only applies to Action items");
        }
        self
    }

    /// Tier-2 builder — render this item with a leading checkmark
    /// whenever the signal reads `true` (NSMenuItem `state` natively;
    /// a "✓" prefix in-canvas). Same reactive propagation as
    /// [`Self::enabled_when`].
    ///
    /// No-op on non-`Action` variants; debug builds assert.
    pub fn checked(mut self, signal: impl Into<openapp_signals::ReadSignal<bool>>) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = Some(signal.into());
        } else {
            debug_assert!(false, "MenuItem::checked only applies to Action items");
        }
        self
    }

    /// **G92 builder — mark this actionable row as SIDE-OPENING.**
    ///
    /// A side-opening row cascades a bespoke, app-owned peer surface (a
    /// `Popup<W>` anchored beside the row via
    /// [`MenuButton::highlighted_row_anchor_signal`](../../openapp_widgets/struct.MenuButton.html))
    /// rather than a framework-owned [`Self::Submenu`]. The framework
    /// cannot see that peer's content, so it cannot infer that the row is a
    /// cascade — this flag TELLS it, and the drawn (in-canvas) row painter
    /// then draws the SAME trailing stroked chevron a `Submenu` row draws,
    /// and the row publishes the SAME `expanded` disclosure semantics to
    /// AT. The canonical caller is a Word / Docs "Insert ▸ Table" grid
    /// sizer: `MenuItem::command("insert.table").side_opening()`.
    ///
    /// The flag is a STATIC structural property (like `Command`-vs-`Submenu`),
    /// carried in the item data, so it survives the per-open menu rebuild a
    /// [`MenuButton`](../../openapp_widgets/struct.MenuButton.html) performs.
    /// It applies to the actionable variants [`Self::Action`] and
    /// [`Self::Command`]; on any other variant it is a no-op (debug builds
    /// assert, matching [`Self::enabled_when`] / [`Self::checked`]). The
    /// native NSMenu backend ignores it (AppKit has no per-item side-open
    /// disclosure short of a real `setSubmenu:`).
    pub fn side_opening(mut self) -> Self {
        match &mut self {
            Self::Action { side_opening, .. } | Self::Command { side_opening, .. } => {
                *side_opening = true;
            }
            _ => debug_assert!(
                false,
                "MenuItem::side_opening only applies to Action / Command items"
            ),
        }
        self
    }

    /// The item's EFFECTIVE enabled state: the static `enabled` flag
    /// AND'd with the reactive `enabled_when` signal when present.
    /// Reading this inside a reactive scope subscribes that scope to
    /// the signal. Non-`Action` variants: `Separator`/`Disabled` are
    /// never enabled targets (`false`), `Submenu`/`Predefined` are
    /// always interactive (`true`).
    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Action {
                enabled,
                enabled_when,
                id,
                ..
            } => {
                *enabled
                    && enabled_when.as_ref().is_none_or(|s| s.get())
                    && crate::commands::action(id).is_none_or(|action| action.is_enabled())
            }
            Self::Separator | Self::Disabled { .. } => false,
            Self::Submenu(_) => true,
            // A dynamic submenu is an interactive trigger, exactly like the
            // static `Submenu` — its enabled state is not app-gated (its
            // ROWS carry their own enablement).
            Self::SubmenuDynamic { .. } => true,
            Self::Predefined(_) => true,
            // Registry-resolved: enabled iff the action exists AND its
            // gate reads true (an unresolved id renders disabled).
            Self::Command { id, .. } => crate::commands::action(id).is_some_and(|a| a.is_enabled()),
        }
    }

    /// The item's reactive checkmark state (`false` when no `checked`
    /// signal is attached or on non-`Action` variants). Reading inside
    /// a reactive scope subscribes it.
    pub fn is_checked(&self) -> bool {
        match self {
            Self::Action { checked, .. } => checked.as_ref().is_some_and(|s| s.get()),
            // Registry-resolved: checked iff the action exists AND its
            // `checked_when` reads true (an unresolved id / an action
            // with no checked_when reads unchecked) — the exact shape
            // `is_enabled` uses for `enabled_when`.
            Self::Command { id, .. } => crate::commands::action(id).is_some_and(|a| a.is_checked()),
            _ => false,
        }
    }

    /// **G92 — whether this row is SIDE-OPENING** (set via
    /// [`Self::side_opening`]). `true` only on an [`Self::Action`] /
    /// [`Self::Command`] row so marked; `false` on every other variant.
    /// The drawn row painter reads this to draw the trailing cascade
    /// chevron, and the AX node builder reads it to publish the disclosure
    /// (`expanded`) state a real [`Self::Submenu`] row carries.
    pub fn is_side_opening(&self) -> bool {
        matches!(
            self,
            Self::Action {
                side_opening: true,
                ..
            } | Self::Command {
                side_opening: true,
                ..
            }
        )
    }

    /// The STATIC enabled arm of a keyed [`Self::Action`] row (default
    /// `true`): `false` renders it disabled and suppresses its activation.
    /// Composes with [`Self::enabled_when`] through [`Self::is_enabled`].
    ///
    /// No-op on the other variants; debug builds assert, matching
    /// [`Self::enabled_when`] / [`Self::checked`].
    pub fn enabled(mut self, enabled: bool) -> Self {
        if let Self::Action { enabled: slot, .. } = &mut self {
            *slot = enabled;
        } else {
            debug_assert!(false, "MenuItem::enabled only applies to Action items");
        }
        self
    }

    // ── api-h2 lane E2: the row reads every surface shares ──────────────────
    //
    // A `MenuItem` is matched only here (P1 "growable enums are matched only
    // at home"): the drawn menu, the menu bar strip, the accelerator
    // dispatchers and the AX rows ask these questions instead of matching the
    // variants, and every match below is exhaustive, so a new variant is
    // classified once, in this file.

    /// Whether this row is a [`Self::Separator`] rule.
    pub fn is_separator(&self) -> bool {
        match self {
            Self::Separator => true,
            Self::Action { .. }
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::Command { .. }
            | Self::SubmenuDynamic { .. } => false,
        }
    }

    /// Whether this row is a keyed data row built by [`Self::item`]
    /// ([`Self::Action`]): an app label, shortcut and activation event.
    pub fn is_item(&self) -> bool {
        match self {
            Self::Action { .. } => true,
            Self::Separator
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::Command { .. }
            | Self::SubmenuDynamic { .. } => false,
        }
    }

    /// Whether this row cascades a framework-owned submenu: a static
    /// [`Self::Submenu`] or a reactive [`Self::SubmenuDynamic`]. A
    /// side-opening row ([`Self::is_side_opening`]) cascades an app-owned
    /// peer surface instead and answers `false`.
    pub fn is_submenu(&self) -> bool {
        match self {
            Self::Submenu(_) | Self::SubmenuDynamic { .. } => true,
            Self::Action { .. }
            | Self::Separator
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::Command { .. } => false,
        }
    }

    /// The static submenu this row opens ([`Self::Submenu`]); `None` for
    /// every other row, a dynamic submenu included.
    pub fn submenu_def(&self) -> Option<&MenuDef> {
        match self {
            Self::Submenu(def) => Some(def),
            Self::Action { .. }
            | Self::Separator
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::Command { .. }
            | Self::SubmenuDynamic { .. } => None,
        }
    }

    /// The rows a submenu trigger cascades, read now: a static submenu's
    /// rows (cloned) or a dynamic submenu's CURRENT rows, read through
    /// [`Self::submenu_dynamic_items`] (subscribing the reading scope).
    /// `None` for a row that opens no submenu.
    pub fn submenu_items(&self) -> Option<Vec<MenuItem>> {
        match self {
            Self::Submenu(def) => Some(def.items.clone()),
            Self::SubmenuDynamic { items, .. } => Some(items.get()),
            Self::Action { .. }
            | Self::Separator
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::Command { .. } => None,
        }
    }

    /// The row's authored label, read where shown (a reactive label
    /// subscribes the reading scope): an [`Self::Action`] / [`Self::Disabled`]
    /// label, a submenu's [`MenuDef::label`], a dynamic submenu's title, a
    /// [`Self::Predefined`] role's word, a [`Self::Command`]'s registered
    /// title (an unresolved id reads as the `⟨id⟩` diagnostic). `None` for a
    /// separator. Mnemonic markup (`&File`) is left in; see
    /// [`Self::display_label`].
    pub fn label(&self) -> Option<String> {
        match self {
            Self::Action { label, .. } | Self::Disabled { label } => Some(label.get()),
            Self::Submenu(def) => Some(def.label.get()),
            Self::SubmenuDynamic { title, .. } => Some(title.get()),
            Self::Predefined(role) => Some(role.label()),
            Self::Command { id, .. } => Some(
                crate::commands::action(id)
                    .map(|def| def.title.get())
                    .unwrap_or_else(|| format!("⟨{id}⟩")),
            ),
            Self::Separator => None,
        }
    }

    /// The text a drawn row and its accessibility node show: [`Self::label`]
    /// with the mnemonic markup of an app-authored row label
    /// ([`Self::Action`], [`Self::Disabled`], [`Self::Submenu`]) parsed away
    /// through [`crate::mnemonic::parse`]. A dynamic submenu's title, a
    /// registered command title and a predefined role's word are shown
    /// verbatim. `None` for a separator.
    pub fn display_label(&self) -> Option<String> {
        let label = self.label()?;
        Some(crate::mnemonic::parse(&label).text)
    }

    /// The accelerator a row shows in its trailing column and that the
    /// in-canvas accelerator dispatchers match: an [`Self::Action`]'s own
    /// shortcut, a [`Self::Command`]'s REGISTERED shortcut, a
    /// [`Self::Predefined`] role's canonical chord. `None` for every other
    /// row.
    pub fn accelerator(&self) -> Option<Shortcut> {
        match self {
            Self::Action { shortcut, .. } => shortcut.clone(),
            Self::Command { id, .. } => {
                crate::commands::action(id).and_then(|def| def.shortcut.clone())
            }
            Self::Predefined(role) => role.shortcut(),
            Self::Separator
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::SubmenuDynamic { .. } => None,
        }
    }

    /// The registry key a [`Self::Command`] row resolves through
    /// ([`crate::commands`]); `None` for every other row.
    pub fn command_id(&self) -> Option<&crate::commands::ActionId> {
        match self {
            Self::Command { id, .. } => Some(id),
            Self::Action { .. }
            | Self::Separator
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::SubmenuDynamic { .. } => None,
        }
    }

    /// The framework role a [`Self::Predefined`] row performs; `None` for
    /// every other row.
    pub fn predefined_role(&self) -> Option<MenuRole> {
        match self {
            Self::Predefined(role) => Some(*role),
            Self::Action { .. }
            | Self::Separator
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::Command { .. }
            | Self::SubmenuDynamic { .. } => None,
        }
    }

    /// The row's checkmark as an accessibility tri-state, read WITHOUT
    /// subscribing: `None` for a row that cannot be checked, `Some(state)`
    /// for an [`Self::Action`] carrying a [`Self::checked`] signal or a
    /// [`Self::Command`] whose registered action carries `checked_when`.
    pub fn check_state(&self) -> Option<bool> {
        match self {
            Self::Action { checked, .. } => checked.as_ref().map(|signal| signal.peek()),
            Self::Command { id, .. } => crate::commands::action(id)
                .and_then(|def| def.checked_when.as_ref().map(|signal| signal.peek())),
            Self::Separator
            | Self::Submenu(_)
            | Self::Disabled { .. }
            | Self::Predefined(_)
            | Self::SubmenuDynamic { .. } => None,
        }
    }
}

impl MenuDef {
    /// Read every reactive `enabled_when` / `checked` signal in this
    /// def (recursively through submenus). Calling this inside a
    /// reactive effect subscribes the effect to ALL of the def's
    /// Tier-2 state — `WidgetApp`'s native-menu re-install effect is
    /// the canonical caller (the in-canvas strip subscribes naturally
    /// through its per-frame paint reads instead).
    pub fn touch_reactive_state(&self) {
        // w5-159 — the menu's own label (the bar entry / NSMenu title).
        let _ = self.label.get();
        for item in &self.items {
            match item {
                MenuItem::Action { label, .. } => {
                    let _ = label.get();
                    let _ = item.is_enabled();
                    let _ = item.is_checked();
                }
                MenuItem::Disabled { label } => {
                    let _ = label.get();
                }
                // Tier 3a — a Command row's enabled AND checked state
                // live on the registered ActionDef; `is_enabled` /
                // `is_checked` resolve + read them, subscribing the
                // surrounding effect so the native menu re-installs on
                // either flip.
                MenuItem::Command { id, .. } => {
                    let _ = item.is_enabled();
                    let _ = item.is_checked();
                    // w5-159 — and its display title (a live language change
                    // re-titles the native row).
                    if let Some(def) = crate::commands::action(id) {
                        let _ = def.title.get();
                    }
                }
                // w5-164 — a predefined row's title is the active language's
                // word (a live language change re-titles the native row).
                MenuItem::Predefined(role) => {
                    let _ = role.label();
                }
                MenuItem::Submenu(sub) => sub.touch_reactive_state(),
                // G108 — a dynamic submenu is DELIBERATELY not touched here.
                // Subscribing this (whole-bar re-install) effect to the items
                // signal would rebuild the ENTIRE menu bar on every "Open
                // Recent" change; instead the native NSMenu backend owns a
                // per-submenu effect that re-materialises only that submenu's
                // items in place (`crate::macos::menu_realize`, `DynamicRows`).
                MenuItem::SubmenuDynamic { .. } => {}
                _ => {}
            }
        }
    }
}

/// **The re-install effect of a menu installed outside the
/// widget layer** (a status item's, a tray's). Touches the def's reactive
/// state ([`MenuDef::touch_reactive_state`] — its live labels, the predefined
/// rows' words, enabled / checked) and re-applies the def with `apply` when
/// any of it changes, so a live language switch re-titles the native tray
/// menu as the menu bar's own effect re-titles the bar. The first run only
/// subscribes: the install that created the effect has already applied the
/// def. Dropping the returned handle disposes the effect.
///
/// The effect also follows every dynamic submenu's rows
/// ([`follow_dynamic_rows`]), so a tray's "Open Recent" is live like the menu
/// bar's: one re-apply per `set()` on the row source, owned by the installed
/// item. (The menu bar keeps its per-submenu rebuild effect instead, which
/// never re-installs the whole bar — see [`MenuDef::touch_reactive_state`].)
pub(crate) fn follow_menu(
    def: MenuDef,
    apply: impl Fn(&MenuDef) + 'static,
) -> openapp_signals::EffectHandle {
    let installed = std::cell::Cell::new(false);
    let window = crate::commands::current_action_window();
    openapp_signals::guarded_root_effect(move || {
        let _action_window = crate::commands::ActionWindowContext::enter(window);
        def.touch_reactive_state();
        follow_dynamic_rows(&def);
        if installed.replace(true) {
            apply(&def);
        }
    })
}

/// Subscribe the running effect to every dynamic submenu
/// in `def` (through static submenus): its title, its rows through the ONE
/// reader [`MenuItem::submenu_dynamic_items`], and the rows' own reactive
/// state, recursively.
fn follow_dynamic_rows(def: &MenuDef) {
    for item in &def.items {
        match item {
            MenuItem::Submenu(sub) => follow_dynamic_rows(sub),
            MenuItem::SubmenuDynamic { title, .. } => {
                let _ = title.get();
                let rows = MenuDef::new(
                    String::new(),
                    item.submenu_dynamic_items().unwrap_or_default(),
                );
                rows.touch_reactive_state();
                follow_dynamic_rows(&rows);
            }
            _ => {}
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Predefined-role dispatch queue — drained by `WidgetApp` each loop turn
// ─────────────────────────────────────────────────────────────────────────

thread_local! {
    /// Pending [`MenuRole`] selections awaiting the widget layer's
    /// drain. Thread-local for the same reason as the registry: menu
    /// interaction is main-thread-only.
    static PENDING_ROLES: std::cell::RefCell<Vec<MenuRole>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Queue a [`MenuRole`] selection for the widget layer to perform.
///
/// EVERY selection path for [`MenuItem::Predefined`] converges here:
/// the native NSMenu target-action (edit roles) and the in-canvas
/// dropdown's click arm. The role is queued (not performed inline)
/// because performing it needs the widget runtime (`&mut` access to
/// dispatch a synthesized keystroke), which no menu callback can
/// borrow — the same queue-and-drain shape as the DevTools hotkey
/// seam. `wake_event_loop()` schedules the drain promptly; headless
/// (no loop) the wake is a no-op and tests drain explicitly.
#[cfg_attr(debug_assertions, inline(never))]
pub fn dispatch_menu_role(role: MenuRole) {
    PENDING_ROLES.with(|q| q.borrow_mut().push(role));
    openapp_platform::wake_event_loop();
}

/// Drain the pending [`MenuRole`] queue (FIFO). Called by `WidgetApp`
/// before later input or at loop quiescence; each drained role is performed
/// against the window focused before that boundary.
///
/// This is the framework's own drain, and the queue has one reader. An
/// application that calls it takes the queued roles away from the framework,
/// and the menu rows that queued them then do nothing. `openapp` does not
/// re-export it.
#[cfg_attr(debug_assertions, inline(never))]
pub fn take_pending_menu_roles() -> Vec<MenuRole> {
    PENDING_ROLES.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

// ─────────────────────────────────────────────────────────────────────────
// MenuBackend trait — the test-substrate boundary
// ─────────────────────────────────────────────────────────────────────────

/// Test-substrate trait separating menu-policy dispatch from concrete
/// backend wiring.
///
/// Production-side: the [`MenuPolicy::Native`] arm of [`set_menu_bar`]
/// routes to the macOS `crate::macos::menu::NSMenuBackend`; the
/// [`MenuPolicy::Drawn`] arm registers the menu into the
/// per-window in-canvas registry consumed by `openapp-widgets`'s
/// `MenuBar` widget.
///
/// Test-side: `MockMenuBackend` (cfg-gated to `__test-support`) records
/// every `set_app_global` / `set_per_window` invocation so a test can
/// assert the policy-dispatch routing.
pub trait MenuBackend: Send + Sync {
    /// Install the platform's own menu bar — fired when
    /// [`set_menu_bar`] is called under `MenuPolicy::Native`.
    /// On macOS this assigns `NSApp.mainMenu`.
    fn set_app_global(&self, def: &MenuDef) -> Result<(), PlatformError>;

    /// Install a per-window menu — fired when [`set_menu_bar`] is
    /// called for a window under `MenuPolicy::Drawn` (each window's
    /// runtime renders its own MenuBar widget).
    fn set_per_window(&self, window: WindowId, def: &MenuDef) -> Result<(), PlatformError>;
}

// ─────────────────────────────────────────────────────────────────────────
// MockMenuBackend — __test-support recording double
// ─────────────────────────────────────────────────────────────────────────

/// Recording mock backend exposed under the `__test-support` feature.
///
/// Captures every `set_app_global` / `set_per_window` invocation
/// (label-only, since `MenuItem` actions carry local event handles and would
/// require `Eq` for full payload assertions). A test uses
/// this to assert `MenuPolicy::Native` + `set_menu_bar(...)`
/// produces exactly one `set_app_global` call with the user's
/// [`MenuDef`].
///
/// The mock is `Send + Sync` so production-side single-threaded code +
/// future cross-thread test harnesses both compose.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, Default)]
pub struct MockMenuBackend {
    /// Mutex-protected log of `set_app_global` invocations
    /// (label-only — full callback payload assertions require `Eq`,
    /// which local event handles do not implement).
    app_global_log: Mutex<Vec<String>>,
    /// Mutex-protected log of `set_per_window` invocations as
    /// `(WindowId, label)` pairs.
    per_window_log: Mutex<Vec<(WindowId, String)>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockMenuBackend {
    /// Construct a fresh mock backend with empty invocation logs.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return the captured `set_app_global` invocation labels in order.
    pub fn app_global_invocations(&self) -> Vec<String> {
        self.app_global_log.lock().unwrap().clone()
    }

    /// Return the captured `set_per_window` invocations in order.
    pub fn per_window_invocations(&self) -> Vec<(WindowId, String)> {
        self.per_window_log.lock().unwrap().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl MenuBackend for MockMenuBackend {
    fn set_app_global(&self, def: &MenuDef) -> Result<(), PlatformError> {
        self.app_global_log.lock().unwrap().push(def.label.peek());
        Ok(())
    }

    fn set_per_window(&self, window: WindowId, def: &MenuDef) -> Result<(), PlatformError> {
        self.per_window_log
            .lock()
            .unwrap()
            .push((window, def.label.peek()));
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// MenuPolicy storage — Path A app-global one-shot setter
// ─────────────────────────────────────────────────────────────────────────

/// Process-global storage cell for the current [`MenuPolicy`].
///
/// `OnceLock<Mutex<Option<MenuPolicy>>>` shape gives:
///
/// - One-shot init via `OnceLock` for the outer cell (zero-cost
///   read after first init).
/// - `Mutex<Option<MenuPolicy>>` interior so [`set_menu_policy`] can
///   write once + subsequent same-policy calls are idempotent + a
///   conflicting policy returns an error rather than panicking.
///
/// The implicit default when no `set_menu_policy` has been called is
/// [`MenuPolicy::Drawn`].
fn policy_cell() -> &'static Mutex<Option<MenuPolicy>> {
    static CELL: OnceLock<Mutex<Option<MenuPolicy>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

/// Read the currently-installed [`MenuPolicy`], or
/// [`MenuPolicy::Drawn`] if `set_menu_policy` has not been
/// called.
fn current_policy() -> MenuPolicy {
    *policy_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .unwrap_or(&MenuPolicy::Drawn)
}

/// Install the application-global [`MenuPolicy`] (Path A).
///
/// First call freezes the policy; subsequent calls with the SAME
/// policy are idempotent no-ops; calls with a DIFFERENT policy return a
/// [`MenuPolicyConflict`] naming both (an error rather than a panic, so the
/// caller can report it).
///
/// Set it once, before the first `set_menu_bar` call. `set_menu_bar` does NOT itself freeze the
/// policy on the first call — it reads the current policy (defaulting
/// to `Drawn`) and dispatches.
///
/// # Test-support reset (`OPENAPP_RESET_MENU_POLICY_FOR_TEST`)
///
/// Tests covering policy-dispatch behavior call this function multiple
/// times across the test suite. The implementation honors an opt-in
/// reset under the `__test-support` feature via
/// `reset_menu_policy_for_test`.
pub fn set_menu_policy(policy: MenuPolicy) -> Result<(), MenuPolicyConflict> {
    let mut guard = policy_cell().lock().unwrap_or_else(|p| p.into_inner());
    match *guard {
        None => {
            *guard = Some(policy);
            Ok(())
        }
        Some(existing) if existing == policy => Ok(()),
        Some(existing) => Err(MenuPolicyConflict {
            requested: policy,
            committed: existing,
        }),
    }
}

/// A [`set_menu_policy`] call that asked for a different policy than the one
/// the process already committed (the policy is set once per process).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuPolicyConflict {
    /// The policy the refused call asked for.
    pub requested: MenuPolicy,
    /// The policy the process committed first, still in force.
    pub committed: MenuPolicy,
}

impl std::fmt::Display for MenuPolicyConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "menu policy `{:?}` refused: the process already committed `{:?}`",
            self.requested, self.committed
        )
    }
}

impl std::error::Error for MenuPolicyConflict {}

/// Reset the process-global menu-policy cell. Test-support only.
///
/// Tests for [`set_menu_policy`] / [`set_menu_bar`] need to reset the
/// once-set policy between cases; production code never calls this.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_menu_policy_for_test() {
    let mut guard = policy_cell().lock().unwrap_or_else(|p| p.into_inner());
    *guard = None;
}

/// Tag identifying the host in the `backend` field of the menu-bar
/// [`PlatformError::Unsupported`] errors.
fn platform_tag() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

// ─────────────────────────────────────────────────────────────────────────
// set_menu_bar — policy-keyed dispatch
// ─────────────────────────────────────────────────────────────────────────

/// Install a menu bar for the given window, in the presentation the
/// application chose.
///
/// A caller holding a `&WindowHandle` passes `handle.id()`.
///
/// The presentation is one choice for the whole application, made with
/// `WidgetApp::menu_bar_presentation` (`MenuBarPresentation::Native`,
/// `Drawn` or `Custom`); without that call the bar is drawn. This function
/// follows it:
///
/// - Drawn (the default, and `Custom`) → registers the menu
///   into the per-window in-canvas registry consumed by
///   `openapp-widgets`'s `MenuBar` widget. The widget reads the
///   registered `MenuDef` on its next paint and renders it inside a
///   `Popup<MenuBar>` BINDING.
/// - Native on macOS → routes to the
///   `#[cfg(target_os = "macos")]`-gated `crate::macos::menu::set_app_global_menu`
///   path, which assigns `NSApp.mainMenu` via objc2.
/// - Native on Windows → a per-window native HMENU bar
///   once `WidgetApp::window_created` binds its live owner. The registry retains
///   the drawn fallback before creation and native activation suppresses its strip.
/// - Native on Linux → the existing desktop-menu export,
///   with drawn fallback when the desktop cannot host it. Any other target
///   retains the drawn fallback and its one-time degradation trace.
///
/// Inside the workspace the choice is the process-global [`MenuPolicy`]
/// ([`set_menu_policy`]); an application sets it only through
/// `WidgetApp::menu_bar_presentation`.
///
/// # Native backends are linked only when used
///
/// The native arm references the native backend through a
/// `cfg`-gated module path. On drawn-only call paths (the default), that
/// module is unreferenced and the linker drops its symbols.
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_menu_bar(window: WindowId, def: &MenuDef) -> Result<(), PlatformError> {
    let _action_window = crate::commands::ActionWindowContext::enter(window);
    // The policy is classified at home (`MenuPolicy::is_native`): the
    // platform's own bar, or the drawn bar.
    if !current_policy().is_native() {
        // In-canvas path: stash the def in the per-window registry
        // for the MenuBar widget to consume. The registry lives
        // in this crate (not in `openapp-widget`) to avoid the
        // platform-services ↔ widget cycle.
        registry::register_menu_bar(window, def.clone());
        #[cfg(target_os = "linux")]
        crate::linux::menu::install(window, def);
        return Ok(());
    }
    crate::menu_spec::validate_menu(&def.items)?;
    #[cfg(target_os = "macos")]
    {
        crate::macos::menu::set_app_global_menu(def)
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        {
            // Retain a drawn fallback until a live HWND is bound or if native installation fails.
            registry::register_menu_bar(window, def.clone());
            if crate::windows::menu::install(window, def)? {
                return Ok(());
            }
        }
        #[cfg(target_os = "linux")]
        if crate::linux::menu::install(window, def) {
            registry::register_menu_bar(window, def.clone());
            return Ok(());
        }
        // No live native host yet: preserve the svc-06 drawn fallback
        // and trace the degradation once. Windows retries after binding
        // the HWND; Linux retries when its desktop host is available.
        thread_local! {
            static DEGRADED_ONCE: std::cell::Cell<bool> =
                const { std::cell::Cell::new(false) };
        }
        if !DEGRADED_ONCE.with(|c| c.replace(true)) {
            openapp_trace::event!(
                "menu::app_global::degraded_to_in_canvas",
                "platform" => platform_tag(),
            );
        }
        registry::register_menu_bar(window, def.clone());
        Ok(())
    }
}

/// Test-support — drive the dispatch against a caller-supplied
/// [`MenuBackend`] (e.g., [`MockMenuBackend`]). Production callers use
/// [`set_menu_bar`], which routes through the per-window in-canvas
/// registry or the cfg-isolated NSMenu backend; tests use this entry
/// point to assert dispatch routing.
///
/// `Some(WindowId)` → routes to [`MenuBackend::set_per_window`] under
/// `Drawn`; `Native` → routes to [`MenuBackend::set_app_global`].
#[cfg(any(test, feature = "__test-support"))]
pub fn set_menu_bar_via_backend(
    backend: &dyn MenuBackend,
    window: Option<WindowId>,
    def: &MenuDef,
) -> Result<(), PlatformError> {
    let policy = current_policy();
    // Every policy that is not the platform's own bar attaches per window.
    if policy.is_native() {
        crate::menu_spec::validate_menu(&def.items)?;
        backend.set_app_global(def)
    } else if let Some(w) = window {
        backend.set_per_window(w, def)
    } else {
        Err(PlatformError::Unsupported {
            capability: "menu-bar-without-window",
            backend: platform_tag(),
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Per-window in-canvas registry — consumed by `openapp-widgets::MenuBar`
// ─────────────────────────────────────────────────────────────────────────

/// Per-window in-canvas menu-bar registry. Populated by
/// [`set_menu_bar`] under `MenuPolicy::Drawn`; consumed by
/// `openapp-widgets`'s `MenuBar` widget on its next paint.
///
/// The widget reads via [`registry::get_menu_bar`] — `Option<MenuDef>`.
/// Empty default; cleared by [`registry::clear_menu_bar`] when a
/// window closes.
///
/// # Thread-local storage
///
/// `MenuDef::items: Vec<MenuItem>` carries local event/state handles
/// which are `!Send + !Sync`; the registry therefore lives in a
/// `thread_local!` cell rather than a `static Mutex`. Production
/// callers register and consume from the main thread; menu manipulation
/// is main-thread-only.
pub mod registry {
    use super::MenuDef;
    use openapp_platform::WindowId;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        /// Thread-local per-window menu-bar registry. Populated by
        /// `set_menu_bar(Drawn)`; read by the MenuBar widget.
        /// Membership publication includes windows without an installed menu.
        static MEMBERSHIP: openapp_signals::Signal<u64> = openapp_signals::Signal::new(0);
        static REGISTRY: RefCell<HashMap<WindowId, openapp_signals::Signal<Option<MenuDef>>>> =
            RefCell::new(HashMap::new());
    }

    #[cfg(any(test, feature = "__test-support"))]
    thread_local! {
        /// Test-support install counter — bumped on every
        /// `register_menu_bar`. The Tier-2 re-install-effect witness
        /// asserts a reactive `enabled_when`/`checked` write re-fires
        /// the install (the registry CONTENT is signal-carried and so
        /// indistinguishable before/after; the re-install count is the
        /// observable).
        static INSTALL_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    /// Test-support — how many times `register_menu_bar` has run on
    /// this thread.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn install_count_for_test() -> u64 {
        INSTALL_COUNT.with(|c| c.get())
    }

    /// Test-support — number of retained per-window definitions on this thread.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn entry_count_for_test() -> usize {
        REGISTRY.with(|r| r.borrow().len())
    }

    /// Register a [`MenuDef`] for the given window. Replaces any
    /// existing entry. Fired by [`super::set_menu_bar`] under
    /// `MenuPolicy::Drawn`.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn register_menu_bar(window: WindowId, def: MenuDef) {
        openapp_platform::__private::register_window_close_hook(clear_menu_bar);
        #[cfg(any(test, feature = "__test-support"))]
        INSTALL_COUNT.with(|c| c.set(c.get() + 1));
        // The registry owns the publication handle. Existing mounted title
        // geometry, enabled state and AX declarations subscribe through the
        // same definition read; replacing a static definition invalidates them
        // just like changing one of its live labels.
        let existing = REGISTRY.with(|r| r.borrow().get(&window).cloned());
        if let Some(source) = existing {
            source.set(Some(def));
        } else {
            let source = openapp_signals::Signal::new_shared_payload(Some(def));
            REGISTRY.with(|r| {
                r.borrow_mut().insert(window, source);
            });
            MEMBERSHIP.with(|revision| revision.update(|v| *v = v.wrapping_add(1)));
        }
        // First installation has no mounted subscribers yet. Request the
        // receiving window's frame so its normal layout mounts the chrome.
        openapp_signals::SignalRuntime::mark_pending_paint_for(window.raw().get());
    }

    /// Read the registered [`MenuDef`] for the given window, if any.
    /// Consumed by `openapp-widgets`'s `MenuBar` widget on paint.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn get_menu_bar(window: WindowId) -> Option<MenuDef> {
        MEMBERSHIP.with(|revision| {
            revision.get();
        });
        let source = REGISTRY.with(|r| r.borrow().get(&window).cloned());
        source.and_then(|source| source.get())
    }

    /// Whether a [`MenuDef`] is registered for `window` — the PRESENCE-only
    /// question, without [`get_menu_bar`]'s clone.
    ///
    /// `get_menu_bar` clones the whole `MenuDef` (a `Vec<MenuItem>` of `Rc`
    /// callbacks). Callers that only need the yes/no — the runtime's per-layout
    /// and per-tick menu-bar inset — were paying that allocation on a hot path
    /// every frame. This is the allocation-free answer for them.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn has_menu_bar(window: WindowId) -> bool {
        #[cfg(target_os = "linux")]
        if crate::linux::menu::is_active(window) {
            return false;
        }
        #[cfg(windows)]
        if crate::windows::menu::is_active(window) {
            return false;
        }
        REGISTRY.with(|r| r.borrow().contains_key(&window))
    }

    /// Menu definition for the drawn fallback; a registered native menu suppresses it.
    pub fn get_drawn_menu_bar(window: WindowId) -> Option<MenuDef> {
        has_menu_bar(window).then(|| get_menu_bar(window)).flatten()
    }

    /// Remove the registered [`MenuDef`] for the given window. Fired
    /// by the platform's window-close observer fan-out, registered on install.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn clear_menu_bar(window: WindowId) {
        #[cfg(windows)]
        crate::windows::menu::clear_window_menu(window);
        #[cfg(target_os = "linux")]
        crate::linux::menu::closed(window);
        let outgoing = REGISTRY.with(|r| r.borrow_mut().remove(&window));
        if let Some(source) = outgoing {
            source.set(None);
            MEMBERSHIP.with(|revision| revision.update(|v| *v = v.wrapping_add(1)));
        }
    }

    /// Test-support — clear the entire registry.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn clear_all_for_test() {
        INSTALL_COUNT.with(|c| c.set(0));
        let outgoing = REGISTRY.with(|r| {
            r.borrow_mut()
                .drain()
                .map(|(_, source)| source)
                .collect::<Vec<_>>()
        });
        for source in outgoing {
            source.set(None);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializing lock so the three policy-mutation tests don't race
    /// on the process-global `OnceLock<Mutex<Option<MenuPolicy>>>` cell.
    static POLICY_LOCK: Mutex<()> = Mutex::new(());

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=setter→consequence-witness; mechanism=set_menu_policy first-call freezes the policy AND the frozen policy then GOVERNS set_menu_bar dispatch
    #[test]
    fn set_menu_policy_first_call_succeeds() {
        let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        reset_menu_policy_for_test();
        // Freeze Native, then DRIVE dispatch: the frozen policy must
        // route `set_menu_bar` to `set_app_global` (ARCH §11.3 L4465 —
        // the frozen policy GOVERNS every later `set_menu_bar` call).
        // A pure setter-witness (`is_ok()` + `current_policy()==policy`)
        // would stay green even if `set_menu_bar` ignored the stored
        // policy and read a hard-coded default; this couples the setter
        // to its downstream consequence.
        assert!(set_menu_policy(MenuPolicy::Native).is_ok());
        assert_eq!(current_policy(), MenuPolicy::Native);
        let b = MockMenuBackend::new();
        set_menu_bar_via_backend(&b, None, &MenuDef::new("A", vec![]))
            .expect("Native dispatch must succeed");
        assert_eq!(
            b.app_global_invocations().len(),
            1,
            "frozen Native policy must route set_menu_bar to set_app_global"
        );
        assert!(
            b.per_window_invocations().is_empty(),
            "no per-window dispatch under the frozen Native policy"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=cross-caller-consequence-witness; mechanism=same-policy second call is an idempotent no-op AND the frozen Native policy governs a LATER caller's set_menu_bar (Native-freezes-everyone)
    #[test]
    fn set_menu_policy_same_policy_second_call_idempotent() {
        let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        reset_menu_policy_for_test();
        assert!(set_menu_policy(MenuPolicy::Native).is_ok());
        // Same policy → no-op success.
        assert!(set_menu_policy(MenuPolicy::Native).is_ok());
        assert_eq!(current_policy(), MenuPolicy::Native);

        // Cross-caller contamination consequence (ARCH §11.3 L4465 set-
        // once): a LATER caller "B" that wants per-window dispatch does
        // NOT re-set the policy — the prior Native freeze forces its
        // `set_menu_bar` down the app_global path, DROPPING the
        // `Some(window)`. `set_menu_bar_via_backend` matches
        // `(Native, _) => set_app_global`, so the Some(window) is
        // ignored. This FAILS if the frozen policy stops governing
        // later callers.
        let b = MockMenuBackend::new();
        set_menu_bar_via_backend(&b, Some(WindowId::MAIN), &MenuDef::new("B", vec![]))
            .expect("Native dispatch must succeed for caller B");
        assert_eq!(
            b.app_global_invocations().len(),
            1,
            "Native freeze governs every later caller — window B inherits window A's frozen policy"
        );
        assert!(
            b.per_window_invocations().is_empty(),
            "the Some(window) is dropped under the frozen Native policy"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=set_menu_policy conflicting second-call returns MenuPolicyConflict via mismatch arm
    #[test]
    fn set_menu_policy_conflicting_second_call_errors() {
        let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        reset_menu_policy_for_test();
        assert!(set_menu_policy(MenuPolicy::Drawn).is_ok());
        // Different policy → conflict error.
        let r = set_menu_policy(MenuPolicy::Native);
        assert_eq!(
            r,
            Err(MenuPolicyConflict {
                requested: MenuPolicy::Native,
                committed: MenuPolicy::Drawn,
            })
        );
        // First policy stays installed.
        assert_eq!(current_policy(), MenuPolicy::Drawn);
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=MenuRole::Quit metadata (label/shortcut accelerator+Q (⌘Q on macOS, Ctrl+Q elsewhere)/non-edit) is the app-role vocabulary the widget drain resolves to request_quit
    #[test]
    fn menu_role_quit_metadata_is_app_role_with_accelerator_q() {
        use openapp_platform::{Key, Modifiers};
        assert_eq!(MenuRole::Quit.label(), "Quit");
        // Quit is an APP role, not an edit role — the widget drain must
        // NOT synthesize a keystroke for it (it calls request_quit).
        assert!(!MenuRole::Quit.is_edit_role());
        let sc = MenuRole::Quit
            .shortcut()
            .expect("Quit carries accelerator+Q");
        assert_eq!(sc.key, Key::Character("q".to_string()));
        // svc-07: the VIRTUAL accelerator (⌘ on macOS, Ctrl elsewhere), never
        // the concrete CMD bit.
        assert_eq!(sc.modifiers, Modifiers::ACCELERATOR);
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=dispatch_menu_role(Quit) enqueues onto PENDING_ROLES; take drains it FIFO — the same sink the native NSMenu item + in-canvas dropdown feed and the widget layer drains
    #[test]
    fn quit_role_queues_and_drains_through_the_shared_role_sink() {
        // Fresh thread → clear any prior queue defensively.
        let _ = take_pending_menu_roles();
        dispatch_menu_role(MenuRole::Quit);
        assert_eq!(
            take_pending_menu_roles(),
            vec![MenuRole::Quit],
            "Quit rides the shared predefined-role queue"
        );
        // Drained — a second take is empty.
        assert!(take_pending_menu_roles().is_empty());
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=MenuItem::action constructor populates Action variant with enabled=true + Rc-wrapped on_select
    #[test]
    fn menu_item_action_constructor_sets_enabled_true() {
        let item = MenuItem::item(
            "New",
            None,
            "u48.fixture.crates.openapp-platform-services.src.menu.rs:1496",
            openapp_signals::Event::new(),
        );
        if let MenuItem::Action { enabled, label, .. } = item {
            assert!(enabled);
            assert_eq!(label.peek(), "New");
        } else {
            panic!("expected Action variant");
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=MenuDef::new constructor populates label + items via Into<String> coercion
    #[test]
    fn menu_def_new_builds_with_label_and_items() {
        let def = MenuDef::new("File", vec![MenuItem::separator()]);
        assert_eq!(def.label.peek(), "File");
        assert_eq!(def.items.len(), 1);
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=registry::register_menu_bar + get_menu_bar roundtrip via OnceLock-backed HashMap
    #[test]
    fn registry_roundtrip_returns_registered_def() {
        registry::clear_all_for_test();
        let win = WindowId::MAIN;
        let def = MenuDef::new("App", vec![]);
        registry::register_menu_bar(win, def.clone());
        let read = registry::get_menu_bar(win).expect("registered def must read back");
        assert_eq!(read.label.peek(), "App");
        registry::clear_menu_bar(win);
        assert!(registry::get_menu_bar(win).is_none());
    }
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform_services::menu::policy",
        Affinity::AnyThread,
        &["openapp_platform_services::menu::policy_cell::CELL"],
        reset_menu_policy_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_platform_services::menu::registry",
        Affinity::OwnerThread,
        &[
            "openapp_platform_services::menu::registry::REGISTRY",
            "openapp_platform_services::menu::registry::INSTALL_COUNT",
        ],
        registry::clear_all_for_test,
    ))?;
    Ok(())
}

#[cfg(test)]
#[test]
fn w606_registered_menu_policy_and_registry_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        *policy_cell().lock().unwrap() = Some(MenuPolicy::Native);
        registry::register_menu_bar(WindowId::MAIN, MenuDef::new("Fixture", Vec::new()));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&[
                "openapp_platform_services::menu::policy",
                "openapp_platform_services::menu::registry",
            ])
            .unwrap();
        assert!(policy_cell().lock().unwrap().is_none());
        assert!(!registry::has_menu_bar(WindowId::MAIN));
        assert_eq!(registry::install_count_for_test(), 0);
    });
}
