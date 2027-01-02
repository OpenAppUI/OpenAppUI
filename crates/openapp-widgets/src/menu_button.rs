//! [`MenuButton`] — a labelled trigger, placed inside the app's own layout,
//! that opens an anchored command menu.
//!
//! Opening writes one open signal; the popup mounts fresh content on each
//! open and stays anchored to the trigger while it is open.
//!
//! The missing middle between [`standard_menu_bar`](openapp_platform_services)
//! (the native, window-top menu bar) and the hand-rolled
//! `button + Popup<Menu>`: a labeled trigger you place INSIDE your own
//! layout (a header, a toolbar, a hamburger corner) that opens a
//! [`MenuDef`]-defined command dropdown anchored directly below itself —
//! the Google-Docs / VS-Code / Figma in-chrome "File / Edit" pattern.
//!
//! # What it reuses (nothing new below the trigger)
//!
//! The dropdown body is the EXISTING [`Menu`](crate::Menu) widget
//! (`Menu::from_def`), mounted as the canonical `Popup<Menu>` via
//! `PopupWhen` with [`PopupAnchor::below()`] — so keyboard nav
//! (Arrow/Enter), the submenu cascade, in-menu accelerator routing
//! (`Menu::try_accelerator`), and Esc / outside-click dismissal all come
//! from the substrate verbatim. The trigger shell mirrors
//! [`Dropdown`](crate::Dropdown) (`dropdown.rs`): a self-managed
//! `is_open: Signal<bool>`, the MouseDown hit-test taken from the runtime's
//! committed bounds (`Widget::geometry`), and a fresh popup minted per open.
//!
//! # Close-on-activate
//!
//! Selecting a command must CLOSE the menu (NSMenu semantics). The popup
//! binds a per-open `Signal<bool>` through BOTH
//! [`openapp_widget::PopupWhen`] and [`Menu::with_activation_dismiss`]: a
//! successful activation (pointer, Enter, or accelerator; any submenu
//! depth) flags it false and the runtime's self-managed reconcile
//! dismisses the popup, and the popup's dismiss handler writes `is_open`
//! back to `false`, restoring the trigger's closed chrome.
//!
//! # State model (reactive, no event callbacks)
//!
//! The widget adds NO `on_*` handler surface: command sinks live in the
//! caller's [`MenuDef`] items (`MenuItem::item` / `Command` /
//! `Predefined`), exactly as they do for the native menu bar — one menu
//! definition can serve both. Open state is the self-managed
//! `is_open` signal (readable by a11y + paint), never a callback.
//!
//! # Styling
//!
//! By default the trigger paints the built-in surface-pill chrome
//! (`ctx.app_theme().surface` fill + border + open wash). [`MenuButton::style`] /
//! [`MenuButton::hover_style`] / [`MenuButton::open_style`] mirror the
//! [`Button`](crate::Button) / [`ToggleButton`](crate::ToggleButton)
//! pseudo-state style surface: calling any of them opts the trigger
//! out of the built-in chrome and paints from the resolved [`Style`] slots
//! instead — so an in-chrome trigger can match its host band (e.g. flat white
//! text on a transparent base over a colored header). `open_style` is the
//! open-menu affordance, the analog of `ToggleButton`'s latched slot. The slots
//! control the trigger *chrome* (`background`, `corner_radius`, label `color`);
//! the fixed control metrics (height, padding, label font size) are unchanged
//! so `layout()` never drifts from `paint()`.
//!
//! # Icon trigger
//!
//! [`MenuButton::icon`] paints an [`openapp_paint::Icon`] LEADING of the label
//! (icon-before-label), and [`MenuButton::icon_only`] paints the icon with NO
//! text label — the icon-first-toolbar case (an in-chrome menu trigger that
//! matches surrounding icon toggles / an icon-only [`SegmentedControl`](crate::SegmentedControl)).
//! Both mirror [`ToggleButton::icon`](crate::ToggleButton::icon): the glyph is
//! sized to the trigger's line metrics (the shared `button_icon_box` /
//! `ICON_LABEL_GAP` tokens) and rasterized through the resource's own cache, so
//! the trigger learns nothing about SVG/Skia. Pre-tint the glyph via the
//! resource's own `.tint(Color)` for a themed monochrome icon. For an icon-only
//! trigger, the accessible name falls back to the `MenuDef` label (or a
//! `.label(..)` override), an explicit [`accessibility_label`](Self::accessibility_label),
//! or an in-house glyph's baked-in semantic name — so it stays named for AT.
//!
//! # Construct
//!
//! ```ignore
//! use openapp_widgets::menu_button;
//! use openapp_platform_services::{MenuDef, MenuItem};
//!
//! let activated = openapp_signals::Event::new();
//! let _subscription = activated.subscribe(|id: &openapp_platform_services::ActionId| { /* app dispatch */ });
//! // The MenuDef's label ("File") is the trigger label.
//! menu_button(MenuDef::new("File", vec![
//!     MenuItem::item("New", None, "app.new", activated.clone()),
//!     MenuItem::separator(),
//!     MenuItem::item("Close", None, "app.close", activated),
//! ]));
//! ```

use std::rc::Rc;

use openapp_geo::space::{Committed, Point, Rect as SpaceRect};
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, MouseButton};
use openapp_platform_services::MenuDef;
use openapp_signals::{guarded_root_effect, ReadSignal, Signal};
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, PseudoStates, Style, StyleProps, StyleSlots,
    StyleTarget, Styleable,
};

use openapp_widget::{
    EventCtx, EventResult, HairlineStyle, InkSurfaceStyle, MaybeSignal, PaintCtx, Popup,
    PopupAnchor, Renderable, SurfaceStyle, UiEvent, Widget,
};

use crate::Menu;

// Trigger chrome metrics — the [`Dropdown`](crate::Dropdown) trigger
// vocabulary (28px control height, 8px horizontal padding) so a MenuButton
// sits flush beside a Dropdown in the same header row.
//
// GAPS G70 — the trigger label's TYPE SIZE is no longer a private constant: it
// is the cascaded [`ComputedStyle::font_size`](openapp_style::ComputedStyle),
// read through [`MenuButton::trigger_font_size`] (a `with_theme` scope's
// `font_size`, or a per-widget `.style(Style { font_size, .. })` base slot).
// The default context resolves to the framework's `14.0` body size — the exact
// value the retired `const TRIGGER_FONT_SIZE: f32 = 14.0` pinned — so an
// unstyled trigger is pixel-unchanged.

/// An in-chrome anchored command-menu trigger: a labeled button that opens
/// its [`MenuDef`] as a `Popup<Menu>` directly below itself. See the
/// module docs; construct via [`menu_button`] or [`MenuButton::new`].
pub struct MenuButton {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: openapp_widget::SurfacePaintState,
    /// The trigger label. Defaults to the `MenuDef`'s own `label` (the
    /// "File" in `MenuDef::new("File", …)`); override via [`Self::label`]
    /// (static or reactive).
    label: MaybeSignal<String>,
    /// The command-menu definition rendered by the mounted
    /// [`Menu`](crate::Menu) body. Cloned per open (cheap — `MenuItem`
    /// callbacks are `Rc`-wrapped) so each open gets a fresh body.
    def: MenuDef,
    /// **SELF-MANAGED open state** (the Dropdown idiom): `handle` flips it
    /// true + mounts the popup; the popup's dismiss handler (outside-click /
    /// Esc / close-on-activate alike) flips it back false. Read by paint
    /// (open wash) via the subscribing `.get()` and by a11y (`expanded`).
    is_open: Signal<bool>,
    opened_by: Signal<OpenedBy>,
    popup_host: crate::owner_popup::OwnerPopup,
    /// `.disabled(..)` — static or reactive; a disabled trigger dims and
    /// never opens (the RadioGroup/Dropdown builder mirror).
    is_disabled: MaybeSignal<bool>,
    /// The runtime's committed bounds for this node — the MouseDown
    /// hit-test source, so a press lands on the FIRST frame (a PAINT-cached
    /// trigger rect would read empty on the first click after the button
    /// appears). The Dropdown pattern verbatim.
    cached_label: crate::typography::LabelCache,
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The trigger's row (`field_chrome::trigger_row`),
    /// stamped at layout; paint (the box and the icon) and the press hit-test
    /// read it.
    trigger_row: Rc<std::cell::Cell<f32>>,

    // ── G15 (UI-parity) — user styling overrides. `with_theme` C3 (SPEC §Q9)
    //    folded the four `Style` fields + the `theme_default_styles` gate into
    //    ONE `StyleSlots` carrier; card `styleable-adoption` folded the
    //    domain-named `open_style` engaged extra into that same carrier's
    //    `selected` slot. An in-chrome trigger can be themed to its host band
    //    (flat white-on-transparent over a colored header); a trigger touching
    //    NONE of the styling builders keeps its bespoke built-in surface-pill
    //    fast path (`ctx.app_theme().surface`, already scope/theme-coherent). ──
    /// The declaration per state (base / hover / focus / active / SELECTED =
    /// the open dropdown / disabled). A `Some(_)` slot opts the trigger OUT of
    /// the built-in surface-pill chrome and drives the resolved paint; with no
    /// slot set ([`StyleSlots::any_explicit`] is `false`) the bespoke fast path
    /// renders the earlier surface pill. Written by the [`Styleable`] builders.
    /// (The STOCK `:active` is inert — a menu trigger opens on `MouseDown`, so
    /// it has no held-press look of its own — but a declared `.active_style(..)`
    /// does reach the pixels.)
    slots: StyleSlots<StyleProps>,

    // ── Icon trigger — optional leading glyph (mirrors ToggleButton::icon). ──
    /// Optional LEADING icon glyph painted to the LEFT of the label. `None`
    /// (default) ⇒ a label-only trigger, byte-identical to pre-icon (both the
    /// paint arm and the intrinsic-width reservation are fully short-circuited
    /// when `None`). Set via [`Self::icon`] (leading icon + label) or
    /// [`Self::icon_only`] (icon, no label). Holds the [`openapp_paint::Icon`]
    /// resource by value (Debug-not-Clone — it owns a retained `usvg::Tree` +
    /// per-`(size, scale_factor, tint)` raster cache), read through its `&self`
    /// rasterize entry in `paint`. Mirrors [`crate::ToggleButton::icon`]
    /// (leading-only: a menu trigger has no trailing-icon catalog need).
    icon: Option<openapp_paint::Icon>,
    /// **Icon-only trigger.** When `true` (set via [`Self::icon_only`]), the
    /// trigger paints ONLY the [icon](Self::icon) — the text label is not drawn
    /// (nor reserved in the intrinsic width) — the icon-first-toolbar case (a
    /// glyph menu trigger matching surrounding icon toggles). `false` (default)
    /// draws the label as before. The `MenuDef` label still resolves the
    /// accessible name (see [`Self::accessibility_label`]), so an icon-only
    /// trigger stays named for AT even with no visible text. Inert when `icon`
    /// is `None` (there is nothing to draw instead of the label).
    hide_label: bool,

    // ── CARD B7 (GAPS G84) — the app-facing side-open surface. ──
    /// **The stable reactive highlighted-row-anchor surface.** `MenuButton` owns
    /// this cell for its whole life; [`Self::highlighted_row_anchor_signal`] hands the
    /// app an owning clone. Each open wires a `root_effect` (owned by the mounted
    /// [`Menu`] body) that mirrors the LIVE menu's hovered row + its window-local
    /// anchor rect into here (deriving from the menu's `cursor_signal` +
    /// `anchor_geometry_handles`); every dismissal resets it to `None`. Because
    /// the cell is the BUTTON's — not the per-open menu's — the app's own
    /// side-`Popup` binding survives menu rebuilds: a fresh open re-points the
    /// bridge at the new menu and the same signal re-tracks. `Some((row, rect))`
    /// = "row `row` is hot, its band is `rect` in the button's window-local
    /// space"; `None` = closed or nothing highlighted.
    hot_row: Signal<Option<(usize, openapp_widget::PopupRegion)>>,

    // ── CARD B7 (GAPS G84) — the B6 menu PART overrides, reachable app-wide
    //    through the trigger that builds the dropdown privately. Four thin
    //    pass-throughs mirroring `Menu`'s own part builders 1:1 (same kinds, same
    //    names) rather than a separate `MenuStyle` bundle — one vocabulary whether
    //    you style via the button or a hand-built `Menu`. Each is the all-unset
    //    identity by default, so an un-styled trigger's dropdown paints
    //    byte-identically to pre-B7 (every field resolves to its token default). ──
    /// Menu PANEL surface override (see [`Self::menu_panel_style`]).
    menu_panel_style: SurfaceStyle,
    /// Resting menu ROW ink-surface override (see [`Self::menu_row_style`]).
    menu_row_style: InkSurfaceStyle,
    /// Highlighted menu ROW ink-surface override (see [`Self::menu_row_highlighted_style`]).
    menu_row_highlighted_style: openapp_widget::InkStateStyle,
    /// Menu SEPARATOR hairline override (see [`Self::menu_separator_style`]).
    menu_separator_style: HairlineStyle,
}

/// How a menu was opened — native menus differ: a keyboard open starts on the
/// first enabled row, a pointer open highlights nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenedBy {
    /// A press on the trigger, or the menu-bar hover-slide.
    Pointer,
    /// Space / Enter / ArrowDown on the focused trigger.
    Keyboard,
}

impl MenuButton {
    /// Construct a `MenuButton` whose trigger label is the `MenuDef`'s own
    /// `label` and whose dropdown renders the def's `items`.
    pub fn new(def: MenuDef) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            label: def.label.clone(),
            def,
            is_open: Signal::new(false),
            opened_by: Signal::new(OpenedBy::Pointer),
            popup_host: Default::default(),
            is_disabled: MaybeSignal::value(false),
            cached_label: crate::typography::LabelCache::default(),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            trigger_row: Rc::new(std::cell::Cell::new(
                openapp_style::stock_literals::CLOSED_FIELD_ROW,
            )),
            // `with_theme` C3 — empty slots + no open override; a trigger that
            // touches no styling builder keeps the bespoke surface-pill fast
            // path. The disabled rung + the open-fallback `:active` live in
            // the styled path's fallback (`styled_fallback`), NOT in a seeded
            // slot (a seeded slot would flip `any_explicit` and disable the fast
            // path).
            slots: StyleSlots::default(),
            // GAPS G14 — no AT-name override by default.
            // Icon trigger — no glyph by default; `None` short-circuits the
            // paint arm + intrinsic reservation so a label-only trigger is
            // byte-identical to pre-icon. `hide_label` is inert without an icon.
            icon: None,
            hide_label: false,
            // CARD B7 — the stable reactive anchor surface starts closed; the
            // per-open bridge + on_dismiss keep it in sync with the live menu.
            hot_row: Signal::new_shared_payload(None),
            // CARD B7 — all-unset part identities: an un-styled dropdown paints
            // byte-identically to pre-B7 (each field resolves to its token default).
            menu_panel_style: SurfaceStyle::new(),
            menu_row_style: InkSurfaceStyle::new(),
            menu_row_highlighted_style: openapp_widget::InkStateStyle::new(),
            menu_separator_style: HairlineStyle::new(),
        }
    }

    /// Override the trigger label (static or reactive) — the `MenuDef`'s
    /// `label` stays the menu's own name (e.g. for a `"⋯"` overflow
    /// trigger over a def labeled "More actions").
    pub fn label(mut self, label: impl Into<MaybeSignal<String>>) -> Self {
        self.label = label.into();
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive), mirroring the Dropdown/RadioGroup sibling.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// **Icon trigger — attach a LEADING glyph (icon before the label).** The
    /// trigger paints the given [`openapp_paint::Icon`] resource to the LEFT of
    /// the label, sized to the trigger's line metrics and vertically centred,
    /// then the label shifts right by `icon_box + gap` (the SAME reservation
    /// the size door adds to the intrinsic width, so the glyph never
    /// clips the label). Mirrors [`crate::ToggleButton::icon`] (leading-only —
    /// a menu trigger has no trailing-icon catalog need) and composes with the
    /// [`Styleable`] slots + `Self::open_style` (the icon draws inside the
    /// same dim/chrome path as the label).
    ///
    /// Pre-tint the glyph via the resource's own `.tint(Color)` before passing
    /// it here for a themed monochrome icon (there is intentionally no per-icon
    /// tint override on `MenuButton` — the resource is the fence). Takes the
    /// resource by value (it is `Debug`-but-NOT-`Clone` — it owns its
    /// `usvg::Tree` + raster cache). For an icon with no visible text, use
    /// [`Self::icon_only`]. Consuming-self builder.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self.hide_label = false;
        self
    }

    /// **Icon-only trigger — paint the glyph with NO text label.** Sets the
    /// leading [icon](Self::icon) AND suppresses the label, for an icon-first
    /// toolbar whose menu-button control should read as a glyph (+ the mounted
    /// dropdown's own affordance) beside icon-only toggles / an icon-only
    /// [`SegmentedControl`](crate::SegmentedControl). The glyph is centred in
    /// the trigger's padding box (intrinsic width `icon_box + 2·padding`).
    ///
    /// The trigger stays named for assistive tech: the accessible name resolves
    /// from an explicit [`accessibility_label`](openapp_widget::Accessible::accessibility_label), else
    /// the `MenuDef` label (or a [`label`](Self::label) override), else an
    /// in-house glyph's baked-in semantic name (`openapp_icons::owned_icon`) —
    /// so a `MenuDef::new("List", …).…icon_only(glyph)` still announces "List".
    /// Pass a raw user SVG (which carries no semantic name) together with
    /// `.accessibility_label(..)` (or keep a meaningful `MenuDef` label).
    /// Consuming-self builder.
    pub fn icon_only(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self.hide_label = true;
        self
    }

    // `with_theme` C3 (SPEC §Q9 / B3): the inherent `style` / `hover_style`
    // builders are DELETED — superseded by the shared [`Styleable`] trait
    // (`impl Styleable for MenuButton` below). Setting a slot writes `Some(_)`
    // into [`Self::slots`] and opts the trigger out of the built-in surface-pill
    // chrome; the `focus` / `active` / `disabled` slots (no public builder
    // pre-C3) are now inert-by-default `Styleable` slots too.

    /// **the reactive highlighted-row-anchor surface.**
    ///
    /// Returns an owning clone of the trigger's stable
    /// The highlighted row and its live owner-bound attachment. Pass the
    /// descriptor to Popup::anchor_region or PopupWhen::anchor_region; use
    /// trailing_point() for the same side-opening policy as a native submenu.
    /// No native coordinate is fabricated before the receiving runtime resolves
    /// the owner's frame. The signal resets to None when the menu dismisses.
    pub fn highlighted_row_anchor_signal(
        &self,
    ) -> ReadSignal<Option<(usize, openapp_widget::PopupRegion)>> {
        self.hot_row.read_only()
    }

    /// **the activation-dismiss chain door.**
    ///
    /// The exact DUAL of [`Self::highlighted_row_anchor_signal`]: where that hands the
    /// app the door to OPEN a peer [`openapp_widget::Popup<W>`] beside a hot
    /// dropdown row, this hands it the door to CLOSE the whole menu chain when
    /// that peer commits: [`MenuDismiss::close`] collapses the button's
    /// dropdown through the same two-way flag [`openapp_widget::PopupWhen`] and
    /// [`Menu::with_activation_dismiss`] bind (minted once in [`Self::new`],
    /// surviving every per-open menu rebuild), and the runtime's per-frame
    /// popup reconcile tears it down as an item activation, Esc or an
    /// outside-click would. The peer joins the activation-dismiss chain the way
    /// a submenu inherits it — a command activation "at any depth", including
    /// the app's own peer, collapses the whole chain in ONE sweep.
    ///
    /// There is deliberately no programmatic open: opening is a
    /// pointer/keyboard gesture through the trigger.
    pub fn dismiss_chain(&self) -> MenuDismiss {
        MenuDismiss(self.is_open.clone())
    }

    /// **style the dropdown PANEL** (the popup surface
    /// behind the rows). Takes a [`SurfaceStyle`] (SURFACE — a filled box:
    /// `background` / `border` / `corner_radius` / `shadow` / `padding`); only
    /// the fields you set deviate from the token default. The panel has no text,
    /// so it CANNOT be handed a font size — a compile error, by kind. Threads
    /// straight into the [`Menu`] the trigger builds privately
    /// ([`Menu::panel_style`](crate::Breadcrumb::panel_style)). Consuming-self builder.
    pub fn menu_panel_style(mut self, style: SurfaceStyle) -> Self {
        self.menu_panel_style = style;
        self
    }

    /// **style the resting dropdown ROW.** Takes an
    /// [`InkSurfaceStyle`] (INK SURFACE — box fields plus `color` / font
    /// vocabulary). Threads into [`Menu::row_style`]. See [`Self::menu_panel_style`].
    pub fn menu_row_style(mut self, style: InkSurfaceStyle) -> Self {
        self.menu_row_style = style;
        self
    }

    /// **style the HIGHLIGHTED dropdown row** (the hover /
    /// keyboard highlight wash). Threads into
    /// `Menu::row_highlighted_style`. See [`Self::menu_panel_style`].
    ///
    /// An [`InkStateStyle`](openapp_widget::InkStateStyle): a box and ink with
    /// no type size — a highlighted row cannot change height on highlight, so
    /// the kind cannot carry one. Size the rows with [`Self::menu_row_style`].
    pub fn menu_row_highlighted_style(mut self, style: openapp_widget::InkStateStyle) -> Self {
        self.menu_row_highlighted_style = style;
        self
    }

    /// **style the dropdown SEPARATOR.** Takes a
    /// [`HairlineStyle`] (`color` / `thickness` / `inset`); a separator is a
    /// rule, not a box, so it cannot be handed a fill or a font. Threads into
    /// [`Menu::separator_style`]. See [`Self::menu_panel_style`].
    pub fn menu_separator_style(mut self, style: HairlineStyle) -> Self {
        self.menu_separator_style = style;
        self
    }
    /// Capture final builder data once; PopupWhen builds fresh content on each open.
    /// The host child supplies the live parent target and runtime-owned dismissal.
    fn build_menu_popup(&self) -> impl Fn() -> Popup + 'static + use<> {
        let def = self.def.clone();
        let hot_row = self.hot_row.clone();
        let is_open = self.is_open.clone();
        let menu_panel_style = self.menu_panel_style.clone();
        let menu_row_highlighted_style = self.menu_row_highlighted_style.clone();
        let menu_row_style = self.menu_row_style.clone();
        let menu_separator_style = self.menu_separator_style.clone();
        let opened_by_source = self.opened_by.clone();
        move || {
            let opened_by = opened_by_source.peek();
            // W5 (A6-15): the button's own `is_open` IS the popup's two-way open
            // flag — item activation flags it, the runtime resets it on every
            // dismissal path, and an app-side / a11y `is_open := false` now tears
            // the popup down through the same reconcile (no closure anywhere).
            let body = Menu::from_def(def.clone())
                .with_activation_dismiss(is_open.clone())
                // B7 — thread the B6 part overrides into the privately-built dropdown
                // (all-unset identities resolve to the token default, so an un-styled
                // trigger's dropdown is byte-identical to pre-B7).
                // styleable-adoption family 4: the menu's panel and highlighted
                // row are its base / `selected` slots; this button's popup PARTS
                // thread into them field for field.
                .style(crate::menu_chrome::panel_props(&menu_panel_style))
                .selected_style(crate::menu_chrome::highlight_props(
                    &menu_row_highlighted_style,
                ))
                .row_style(menu_row_style.clone())
                .separator_style(menu_separator_style.clone());
            // Native: a keyboard open starts on the first enabled row; a pointer
            // open highlights nothing.
            let body = match opened_by {
                OpenedBy::Keyboard => body.with_first_row_highlighted(),
                OpenedBy::Pointer => body,
            };

            // B7 — the highlighted-row-anchor bridge. Capture G67's reactive
            // hovered-row signal + the live geometry handles off THIS menu (before it
            // moves into the popup), plus the item list the button already owns; a
            // `root_effect` recomputes `(row, window-local rect)` whenever the hover
            // moves and publishes it into the button's stable surface. `root_effect`
            // (never swept by the ambient open-time scope) OWNED by the menu body, so
            // its lifetime is exactly the open menu's.
            let hl = body.cursor_signal();
            let geometry = body.anchor_geometry_handles();
            let items = Rc::new(def.items.clone());
            let hot = hot_row.clone();
            let bridge = guarded_root_effect(move || {
                let anchor = hl.get().and_then(|idx| {
                    items.get(idx)?;
                    Some((
                        idx,
                        crate::menu_widget::menu_row_region(items.clone(), geometry.clone(), idx),
                    ))
                });
                hot.set(anchor);
            });
            let body = body.with_anchor_bridge(bridge);

            // The `Below` anchor auto-targets this trigger: `PopupWhen`
            // defaults a directional popup's `anchor_target` to the mounting widget,
            // so the dropdown drops below the LIVE trigger rect with no per-widget
            // id plumbing.
            Popup::new(body)
                .anchor(PopupAnchor::below())
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true)
                // B7 — a closed menu has no hot row: the anchor surface is cleared
                // SYNCHRONOUSLY in the dismiss relay for every dismissal route
                // (outside-click / Esc / close-on-activate), declared as DATA
                // (`reset_on_dismiss`) — a peer side-popup never sees a stale row
                // for a closed menu.
                .reset_on_dismiss(hot_row.clone(), None)
                .reset_on_dismiss(opened_by_source.clone(), OpenedBy::Pointer)
        }
    }

    /// Open the menu through the LIVE runtime popup stack (idempotent —
    /// a second open request while already open is a no-op, matching the
    /// Dropdown `already_open` guard).
    fn open(&self, _ctx: &mut EventCtx<'_>, opened_by: OpenedBy) {
        if !self.is_open.peek() {
            self.opened_by.set(opened_by);
            self.is_open.set(true);
        }
    }

    /// **the trigger's shaped TYPE SIZE.** The base slot's
    /// `font_size` override (a per-widget `.style(Style::default().with_font_size(..))` —
    /// the band's cascaded type size) when set, else the cascaded
    /// `theme.font_size` (which carries any `with_theme` scope, and is `14.0` in
    /// the default context — byte-identical to the retired `TRIGGER_FONT_SIZE`).
    /// Read by BOTH size paths ([`Self::trigger_intrinsic`] via
    /// `Renderable::layout` / `Widget::intrinsic_size`) and the styled/default
    /// paint paths, so the reserved box and the painted label never drift.
    ///
    /// Only the BASE slot is consulted (the resting size): a trigger box does
    /// not reflow on hover/focus/open, and the paint's resting `computed`
    /// resolution agrees with it (an unset hover/focus/open `font_size` inherits
    /// the base's).
    fn trigger_font_size(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        // The resting resolve through the ONE resolver, with the process
        // accessibility prefs (card `w5-82`: the label used to be resolved
        // without the reading scale — a 1.5 text scale left it at 14 px while
        // a Dropdown trigger beside it grew). The styled pack has no base slot
        // (the paint's `styled_fallback`), so an empty pack resolves the same
        // resting size the paint shapes at.
        crate::pseudo_state_paint::resolve_declared_for_layout(theme, &self.slots).font_size
    }

    /// The intrinsic trigger box: `[icon]( gap )[label]` plus the horizontal
    /// padding pair, at the trigger row (`field_chrome::trigger_row`). Reserves
    /// `icon_box` when a
    /// leading [icon](Self::icon) is set (the SAME box `paint` draws) and the
    /// `icon↔label` gap only when BOTH a glyph AND a drawn label are present, so
    /// an icon-only trigger hugs `icon_box + 2·padding` and a label-only trigger
    /// is byte-identical to pre-icon. Shared by `Renderable::layout` and
    /// `measure_context` (subscribing to the reactive label) so the live measure
    /// and the first-class style source never drift.
    fn trigger_intrinsic(&self, theme: &openapp_style::ComputedStyle, font_size: f32) -> Size {
        // Subscribe to the (possibly reactive) label; measure its width unless
        // the label is hidden (icon-only), in which case it contributes 0.
        let label = self.label.get();
        let label_w = if self.hide_label {
            0.0
        } else {
            crate::typography::label_size(theme, &label, font_size).width
        };
        let geometry = crate::button_content::ContentGeometry::new(
            label_w,
            label_w,
            if self.icon.is_some() {
                crate::button::button_icon_box(font_size)
            } else {
                0.0
            },
            None,
            crate::button::icon_label_gap(theme),
        );
        Size {
            width: trigger_insets(&theme.spacing)
                .expand(Size {
                    width: geometry.intrinsic_width(),
                    height: 0.0,
                })
                .width,
            height: self.stamp_trigger_row(theme),
        }
    }

    /// The height of the trigger with the user's text size, kept for the paint
    /// and the pointer.
    fn stamp_trigger_row(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        let row = crate::field_chrome::trigger_row(cascade, &self.slots);
        self.trigger_row.set(row);
        row
    }

    /// The built-in surface-pill chrome (the earlier paint, verbatim): a
    /// `ctx.app_theme().surface` fill, an open-state wash, a themed border, and the
    /// label at `ctx.theme.color`. A disabled one is dimmed by the runtime's
    /// one layer at the theme's `disabled_opacity`, not here.
    /// Rendered when no styling builder was called (`theme_default_styles`).
    fn default_chrome(&self, ctx: &PaintCtx<'_>) -> TriggerChrome {
        // DISABLED is the runtime's bit (card w3-05: the own `.disabled(..)`
        // input OR a disabled ancestor). Subscribing read: an open/close flip
        // re-paints the trigger chrome on the next frame.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let open = self.is_open.get();
        let fg = ctx.theme.ink(ctx.app_theme());

        // w5-70 — the surface pill and its OPEN wash ("active menu title"
        // while the dropdown is up) through the ONE surface sequence: the
        // built-in pack (the `surface` fill on the stock silhouette + the
        // stock rungs, the open wash being `styled_fallback`'s `selected`)
        // resolved with `selected: open`. No hand-mixed wash.
        let computed = resolve_style_slots(
            &ctx.theme,
            &StyleSlots::default(),
            &builtin_chrome_pack(ctx.app_theme()),
            AccessibilityPreferences::default(),
            PseudoStates::new().with_selected(open),
        );
        // Card `radius-tokens` — the trigger's silhouette is a RAMP STEP: the
        // pack's base declares `radius.md`, the SAME step
        // `paint_styled_chrome`'s fallback base declares, so the two paths
        // round the trigger alike.
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        TriggerChrome {
            computed,
            ink: fg,
            outline: ring,
            border: true,
        }
    }

    /// The user-styled chrome: resolve `base → hover → focus → open →
    /// disabled` (in that order) from the `Style` slots and paint a filled
    /// rrect + the label from the result; the disabled dim folds the whole
    /// trigger as one unit in the runtime's state layer (via
    /// `state_opacity`). No border is drawn — a flat in-chrome
    /// trigger opts in to one via `background`/overlays, matching the
    /// `Button`/`ToggleButton` styled paint.
    fn styled_chrome(&self, ctx: &PaintCtx<'_>) -> TriggerChrome {
        // HOVER/FOCUS/DISABLED come from the single pseudo-state reader
        // (DISABLED is the runtime's bit, card w3-05); OPEN is our own
        // subscribed signal. MenuButton is the `hovered && !disabled` gate —
        // NOT a wash widget.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let disabled = psr.disabled();
        let hovered = !disabled && psr.hovered();
        let focused = psr.focused();
        let open = self.is_open.get();

        // `with_theme` C3 (SPEC §Q9 / §Mechanism item 8 / B5) — the ONE shared
        // paint composition, replacing the hand-rolled 3-call cascade. Unlike
        // `Button`/`ToggleButton`, MenuButton has NO per-variant `ButtonTheme`
        // palette: its styled fallback is its OWN pre-C3 default overlays — an
        // empty base/hover/focus, an inert `:active`, and THE disabled rung
        // (the theme's `disabled_opacity`, the SAME dim the runtime gives the
        // bespoke surface-pill chrome) — so a `.style(..)`-only trigger keeps its no-hover /
        // no-focus / dim-when-disabled look. The STOCK `:active` is an inert
        // overlay (a menu trigger opens on `MouseDown`, so it has no held-press
        // look of its own) — but the live press bits ARE fed to the resolver
        // now, so a caller's own `.active_style(..)` reaches the pixels. The
        // OPEN state is the `selected` rung — the stock open wash (card
        // `w3-03`), painted by the one surface sequence below (w5-70). A `default()`
        // prefs (text_scale 1.0) keeps `cascade_with_accessibility` == the plain
        // cascade. GAPS G70 — the trigger label now shapes at the resolved
        // `computed.font_size` (below), so a band that sets `Style::font_size`
        // grows the title (the fixed-size posture is retired).
        let styled_fallback = styled_fallback(ctx.app_theme());
        let computed = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &styled_fallback,
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(hovered)
                .with_focus(focused)
                .with_focus_visible(!disabled && psr.focus_ring())
                // styleable-adoption family 1 — these stay `false`, and
                // `supports` now REJECTS `StyleTarget::Active` so the builder
                // says so instead of storing a look nothing reads. See there
                // for why a menu trigger is never observed held.
                .with_disabled(disabled)
                // OPEN is this trigger's persistent ON state: the dropdown is
                // up until it is dismissed, which is not the same thing as
                // the pointer being held down on it.
                .with_selected(open),
        );

        let ink = computed.ink(ctx.app_theme());
        let outline = computed.outline(ctx.app_theme());
        TriggerChrome {
            computed,
            ink,
            outline,
            border: false,
        }
    }

    /// Draw the trigger content — the optional leading [icon](Self::icon) then
    /// the (non-empty, non-hidden) label at `label_color` — left-padded by
    /// `TRIGGER_HORIZ_PAD` and vertically centered. This is the fixed trigger
    /// content geometry shared by both paint paths so `layout()` never drifts
    /// from `paint()`: `[icon]( gap )[label]`, flush to the left padding, the
    /// EXACT box `trigger_intrinsic` reserved.
    ///
    /// The leading glyph is tinted to `label_color` (the follow-foreground
    /// blit) and is drawn with NO per-glyph dim of its own: on both paths the
    /// disabled dim is the runtime's one layer around the whole trigger,
    /// so glyph + label dim as one unit. A per-glyph dim would
    /// double-dim the glyph (fainter than its own label).
    fn draw_content(
        &self,
        ctx: &mut PaintCtx<'_>,
        trigger_rect: SpaceRect<Committed>,
        label_color: Color,
        font_size: f32,
    ) {
        let content_x = trigger_insets(&ctx.theme.spacing)
            .content_rect(trigger_rect)
            .origin
            .x;
        let mut label_x = content_x;
        // Leading icon arm — rasterize the glyph through the resource's own
        // per-(size, scale_factor, tint) cache at the fixed line-metrics box and
        // blit via the EXISTING `Painter::draw_image` (the widget learns nothing
        // about SVG/Skia). Mirror of `ToggleButton::paint`'s leading arm.
        if let Some(icon) = self.icon.as_ref() {
            let icon_box = crate::button::button_icon_box(font_size);
            let icon_y = trigger_rect.origin.y + (self.trigger_row.get() - icon_box) * 0.5;
            let dest = SpaceRect {
                origin: Point::new(content_x, icon_y),
                size: Size {
                    width: icon_box,
                    height: icon_box,
                },
            };
            if let Some(image) = icon.rasterized_image_or_tinted(
                icon_box,
                icon_box,
                ctx.scale_factor,
                openapp_paint::IconInk::inherited(label_color),
            ) {
                // No local dim layer: the glyph is tinted to `label_color`, so it
                // already carries the caller's dim (the built-in path's
                // alpha-folded `fg`, or the styled path's enclosing whole-widget
                // layer) exactly as the label does — a second dim would
                // double-dim the glyph relative to its label.
                // w5-105a: icon and label run from the trigger's start.
                ctx.painter.draw_image(&image, {
                    let mut placed = dest;
                    placed.origin.x = trigger_rect.origin.x
                        + ctx.direction.leading_offset(
                            trigger_rect.size.width - placed.size.width,
                            placed.origin.x - trigger_rect.origin.x,
                        );
                    placed
                });
            }
            // Only shift the label past the icon when it is actually drawn.
            if !self.hide_label {
                let label = self.label.get();
                let label_width = self
                    .cached_label
                    .paragraph(&ctx.theme, ctx.direction, &label, font_size, label_color)
                    .intrinsic_size()
                    .width;
                let geometry = crate::button_content::ContentGeometry::new(
                    label_width,
                    label_width,
                    icon_box,
                    None,
                    crate::button::icon_label_gap(&ctx.theme),
                );
                label_x = content_x + geometry.icon + geometry.gap;
            }
        }
        // Label arm — skipped entirely for an icon-only trigger (`hide_label`).
        if !self.hide_label {
            let label = self.label.get();
            if !label.is_empty() {
                let band = SpaceRect {
                    origin: Point::new(label_x, trigger_rect.origin.y),
                    size: Size {
                        width: (trigger_rect.origin.x + trigger_rect.size.width - label_x).max(0.0),
                        height: trigger_rect.size.height,
                    },
                };
                let mut placed = band;
                placed.origin.x = trigger_rect.origin.x
                    + ctx.direction.leading_offset(
                        trigger_rect.size.width - placed.size.width,
                        placed.origin.x - trigger_rect.origin.x,
                    );
                self.cached_label
                    .paint(ctx, &label, font_size, label_color, placed, false);
            }
        }
    }

    /// Test-only: the self-managed open state.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn is_open_for_test(&self) -> bool {
        self.is_open.peek()
    }

    /// Test-only: a handle on the two-way open flag (the one
    /// `openapp_widget::PopupWhen` / `Menu::with_activation_dismiss` bind), so
    /// a witness can play the "app-side / a11y `is_open := false`" arm the
    /// W5 comment in `Self::build_menu_popup` describes without going
    /// through the AccessKit `Collapse` action. There is deliberately no
    /// production accessor: the open flag is the button's own state.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn open_signal_for_test(&self) -> ReadSignal<bool> {
        self.is_open.read_only()
    }

    /// **Test-support detached writer** for the open flag —
    /// for a fixture that opens the menu after the button has moved into the
    /// tree (closing has the production door, [`Self::dismiss_chain`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn open_writer_for_test(&self) -> impl Fn(bool) + 'static + use<> {
        let cell = self.is_open.clone();
        move |value| cell.set(value)
    }
}

/// Shorthand free fn — equivalent to [`MenuButton::new`] (the house
/// free-fn constructor convention beside `dropdown` / `combobox`).
pub fn menu_button(def: MenuDef) -> MenuButton {
    MenuButton::new(def)
}

/// The two fallback policies feed one surface/content/outline sequence.
struct TriggerChrome {
    computed: openapp_style::ComputedStyle,
    ink: Color,
    outline: openapp_style::ResolvedOutline,
    border: bool,
}

impl Renderable for MenuButton {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The trigger box is style-independent: ONE formula, shared by both
        // paint paths and by the MouseDown hit-test (which reads it off the
        // committed bounds — paint publishes no input state).
        let trigger_rect = trigger_rect_for_bounds(bounds, self.trigger_row.get());

        // `with_theme` C3 (SPEC §Q9) — the declared-chrome gate (the
        // `theme_default_styles` bool's successor,
        // [`StyleSlots::declares_painted_style`]). A trigger that declares no
        // painted field keeps its bespoke built-in surface-pill fast path
        // (`ctx.app_theme().surface`, byte-identical to pre-G15 and already
        // scope/theme-coherent); any declaration renders from the resolved
        // slots. The open-state declaration is one of those slots now
        // (`selected`), so the gate asks ONE question again.
        let chrome = if self.slots.declares_painted_style() {
            self.styled_chrome(ctx)
        } else {
            self.default_chrome(ctx)
        };
        let corner = chrome.computed.corner_radius;
        openapp_widget::paint_resolved_surface(
            ctx,
            trigger_rect,
            corner,
            &openapp_widget::ResolvedSurface::of(&chrome.computed, ctx.app_theme())
                .without_border(),
        );
        if chrome.border {
            let border = openapp_style::defaults::border(ctx.app_theme());
            let border_rect = crate::prepared_paint::place_committed(
                ctx,
                &self.geometry_bounds,
                self.geometry_bounds.is_bound(),
                trigger_rect,
                // Half a pixel in, so the line is the last pixel of the trigger.
                ctx.snap_stroke_rect(trigger_rect.inset(0.5)),
            );
            ctx.painter.stroke_rect(
                border_rect,
                &Paint::Solid(border),
                &openapp_paint::Stroke::default(),
            );
        }
        self.draw_content(
            ctx,
            trigger_rect,
            chrome.ink,
            self.trigger_font_size(&ctx.theme),
        );
        self.effects.paint_outline(
            ctx,
            trigger_rect,
            corner,
            chrome.outline,
            self.armed_ring_reach(ctx.app_theme()),
        );
    }
}

/// `MenuButton` adopts the shared
/// [`Styleable`] surface — `.style()` / `.hover_style()` / `.focus_style()` /
/// `.active_style()` / `.disabled_style()` write the widget's one
/// [`StyleSlots`] carrier (the deleted inherent `style`/`hover_style` builders'
/// successor). The domain-named `MenuButton::open_style` engaged builder
/// survives alongside it.
impl Styleable for MenuButton {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Its trigger fill, corner radius and focus ring — including SELECTED,
        // which for a menu trigger is the OPEN dropdown (the retired
        // `open_style`); no padding, border band or shadow of its own.
        //
        // `:active` is REJECTED, and the reason is structural rather than a
        // matter of taste: this trigger opens its menu on `MouseDown`, so the
        // instant the pointer goes down the control is OPEN — it is never
        // observed in a held-press state, and the `selected` rung above
        // `:active` is what it wears from then on. Before this card the slot
        // was hard-coded `false` in the resolve, so the builder ACCEPTED
        // `.active_style(..)`, stored it, and nothing ever painted it. Feeding
        // the real arena bits was tried and MEASURED: still zero declared
        // pixels under a real press, because by the time the frame is drawn the
        // open panel is what it shows. So the honest answer is to say NO at the
        // builder — the silent-ignore class `supports` exists to kill.
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Border | StyleTarget::Shadow | StyleTarget::Active
        )
    }
}

impl openapp_widget::Sizable for MenuButton {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl MenuButton {}

/// The trigger box inside `bounds`: full width, capped at the stamped trigger
/// `row`. THE formula — paint draws it, the MouseDown arm
/// hit-tests it.
fn trigger_rect_for_bounds<S>(bounds: SpaceRect<S>, row: f32) -> SpaceRect<S> {
    SpaceRect {
        origin: bounds.origin,
        size: Size {
            width: bounds.size.width,
            height: row.min(bounds.size.height),
        },
    }
}

/// The pack the BUILT-IN chrome resolves over: the trigger's stock
/// rungs (THE open wash among them, one definition — [`trigger_pack`]) over a
/// base on the trigger's `surface` ground.
fn builtin_chrome_pack(theme: &openapp_style::Theme) -> StyleSlots {
    trigger_pack(
        theme,
        Style::default()
            .with_background(openapp_style::ColorRole::Surface)
            .with_corner_radius(theme.radius.md),
    )
}

/// The pack a STYLED trigger resolves over (`paint_styled_chrome`, and the
/// state-layer hook): the trigger's own silhouette + the stock focus ring,
/// an inert press rung, THE open wash (`selected`), and THE disabled dim.
fn styled_fallback(theme: &openapp_style::Theme) -> StyleSlots {
    trigger_pack(
        theme,
        // Card `radius-tokens` — the trigger's silhouette. Before this the
        // fallback base was EMPTY, so `computed.corner_radius` fell to the
        // cascade default `0.0` and a `.style(Style { background, .. })`
        // that said nothing about corners SQUARED the trigger, while the
        // un-styled path kept rounding it. The chrome's own step belongs to
        // the widget, not to the caller's declaration: it is the same
        // `radius.md` the built-in chrome's base declares, and a caller's own
        // `corner_radius` still layers over it.
        Style::default().with_corner_radius(theme.radius.md),
    )
}

/// THE trigger rungs both chrome paths share (the stock ring, an
/// inert press, THE open wash, THE disabled dim) over the path's `base`.
fn trigger_pack(theme: &openapp_style::Theme, base: Style) -> StyleSlots {
    StyleSlots::default()
        .with_base(base)
        // focus-outline — the stock keyboard focus ring.
        .with_focus(openapp_style::defaults::focus_slot(theme))
        .with_active(Style::default())
        // The stock OPEN look — this trigger's persistent ON state: THE
        // pressed state layer on the trigger's `surface` ground (card
        // `w3-03`; it was the inherited text ink @ 30, painted by the
        // built-in chrome only). A styled trigger now shows it too.
        .with_selected(openapp_style::defaults::wash_slot(
            theme,
            openapp_style::GroundRole::Surface,
            openapp_style::defaults::WashState::Pressed,
        ))
        // THE disabled dim (card `w3-03`), like every stock pack.
        .with_disabled(openapp_style::defaults::disabled_slot(theme))
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for MenuButton {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl MenuButton {
    /// The ring reach the trigger is ARMED with under `theme`, as the
    /// chrome path its paint takes computes it (the declared-chrome gate of
    /// `paint`): ONE function for the paint's `armed` and the geometry
    /// preparation, so the menu anchors past the ring of THIS frame's theme.
    fn armed_ring_reach(&self, theme: &openapp_style::Theme) -> openapp_geo::Insets {
        if self.slots.declares_painted_style() {
            openapp_style::armed_outline_reach(&self.slots, &styled_fallback(theme))
        } else {
            crate::pseudo_state_paint::stock_ring_armed_reach(theme)
        }
    }
}

impl Widget for MenuButton {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if !self.popup_host.registered() {
            let factory = self.build_menu_popup();
            self.popup_host.register(
                arena,
                openapp_widget::PopupWhen::from_popup(self.is_open.clone(), factory),
            );
        }
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.popup_host.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_host.contribution()
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_host.placement(own.width)
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        let Some(expanded) = self.accessibility().and_then(|node| node.state.expanded) else {
            return openapp_widget::AxActionTable::default();
        };
        let table =
            openapp_widget::AxActionTable::default().expansion(
                expanded,
                |action, ctx| match action {
                    openapp_a11y::AxExpandAction::Expand => self.open(ctx, OpenedBy::Pointer),
                    openapp_a11y::AxExpandAction::Collapse => self.is_open.set(false),
                },
            );
        if !expanded {
            table.click(|ctx| {
                self.open(ctx, OpenedBy::Pointer);
            })
        } else {
            table
        }
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // styled pack, for the states `paint_styled_chrome` resolves — on BOTH
    // chrome paths: a declared rung opacity (an opacity-only slot keeps the
    // built-in chrome) and the stock disabled token reach the runtime's
    // layer either way.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let psr = state;
        let disabled = psr.disabled();
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &styled_fallback(theme),
            openapp_style::PseudoStates::new()
                .with_hover(!disabled && psr.hovered())
                .with_focus(psr.focused())
                .with_focus_visible(!disabled && psr.focus_ring())
                .with_disabled(disabled)
                .with_selected(self.is_open.get()),
        )
    }
    /// The MouseDown hit-test reads the runtime's committed bounds, so a press
    /// lands on the first frame — before any paint has run.
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    /// Record the armed ring under the frame's theme before the menu
    /// anchors (the same computation the paint hands `paint_outline`).
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.effects
            .prepare_outline(self.armed_ring_reach(ctx.app_theme));
    }

    /// focus-outline — the keyboard focus ring sits outside the trigger.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// The menu anchors past the ring the trigger is ARMED with under
    /// this frame's theme (prepared above), not past the damage union.
    fn anchor_reach(&self) -> openapp_geo::Insets {
        self.effects.armed_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled trigger never opens (the Dropdown gate idiom).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        // Pointer open: a left press inside the cached trigger bounds.
        // (A press while the menu is already up never reaches here — the
        // popup stack's outside-click arm dismisses + consumes it first,
        // so press-to-close comes from the substrate.)
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            let row = self.trigger_row.get();
            if let Some(trigger_rect) = self
                .geometry_bounds
                .peek()
                .map(|b| trigger_rect_for_bounds(b, row))
            {
                if trigger_rect.contains(*pos) {
                    self.open(ctx, OpenedBy::Pointer);
                    return EventResult::Handled;
                }
            }
        }
        // Keyboard open on the FOCUSED CLOSED trigger: Space/Enter (the
        // activation keys — `activates_on_space_enter` consents to the
        // runtime's :pressed arm) and ArrowDown (the native menu-title
        // "open and enter the menu" key). While open, keys route to the
        // popup body (Menu owns Arrow/Enter/Esc there).
        if let UiEvent::KeyDown { key, repeat, .. } = event {
            if !*repeat
                && !self.is_open.peek()
                && matches!(key, Key::Space | Key::Enter | Key::ArrowDown)
            {
                self.open(ctx, OpenedBy::Keyboard);
                return EventResult::Handled;
            }
        }
        // GAPS G64 — menu-bar HOVER-SLIDE. While a SIBLING trigger's menu is
        // open, moving the pointer onto THIS (closed) trigger slides the open
        // menu to it (the NSMenu bar convention; the same hover semantic the
        // substrate already ships for submenu ROWS, `menu_widget.rs`). The
        // runtime is the sole owner of the popup stack + arena `parent_of`, so
        // it computes the verdict — "this MouseMove is over a sibling trigger
        // while a menu-bar session is open" — and hands it to us via
        // `EventCtx::menu_bar_slide_armed`; we open, and `open`'s
        // `begin_menu_bar_session` takeover dismisses the prior chain. A hover
        // that is NOT over a sibling trigger leaves the flag false, so hovering
        // empty content / the editor does nothing. Like the Menu submenu-row
        // arm, hover is a SIDE EFFECT — never claimed (`Ignored`), so the event
        // keeps flowing to the runtime's own hover / cursor plumbing.
        if let UiEvent::MouseMove { .. } = event {
            if ctx.menu_bar_slide_armed() && !self.is_open.peek() {
                self.open(ctx, OpenedBy::Pointer);
            }
            return EventResult::Ignored;
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "MenuButton"
    }

    /// **Intrinsic-SSOT.** The trigger hugs its (icon +) label — a
    /// width-INDEPENDENT box — so it declares `Self::trigger_intrinsic` (the
    /// same per-type formula `Renderable::layout` resolves) and lets the default
    /// `Widget::measure_context` derive the connected tree's measure closure
    /// (the intrinsic-SSOT law, widget.rs). the box is sized at the
    /// cascaded type size (`Self::trigger_font_size`): a `with_theme` scope
    /// reaches it through `theme.font_size`, and a per-widget `.style` base slot
    /// through `self.slots`, so both channels widen the box the connected tree
    /// reserves (not just the paint).
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        Some(
            self.trigger_intrinsic(theme, self.trigger_font_size(theme))
                .into(),
        )
    }

    /// Space/Enter on the focused trigger enters the :pressed state and
    /// reaches the KeyDown open arm — the Button/Dropdown contract.
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// A button that pops a menu: [`openapp_a11y::AxRole::Button`] with
    /// `expanded` tracking the live open state (AccessKit maps
    /// role=Button + expanded to the has-popup announcement), `name` = the
    /// trigger label, and the disabled state carried for AT parity with
    /// the visual dim.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Resolve the announced name in priority order (mirrors
        // `ToggleButton::accessibility`, button.rs):
        //   1. explicit `.accessibility_label(..)` override (always wins);
        //   2. the (non-empty) trigger label — the `MenuDef` label or a
        //      `.label(..)` override; for a normal trigger this is the visible
        //      text, and for an icon-only trigger it is still the menu's name
        //      (e.g. "List"), so an icon-only trigger stays named with no extra
        //      call;
        //   3. an in-house icon's baked-in semantic name
        //      (`OpenIcon::accessible_name`, threaded by `owned_icon`) — names an
        //      icon-only trigger built over an EMPTY `MenuDef` label;
        //   4. the (possibly empty) label — preserves the pre-icon `Some(label)`.
        // A raw user SVG carries no `semantic_name`, so it falls through to (4)
        // and still needs an explicit label / `.accessibility_label(..)`.
        let label = self.label.get();
        let label_name = (!label.is_empty()).then(|| label.clone());
        let icon_name = self
            .icon
            .as_ref()
            .and_then(|i| i.semantic_name())
            .map(str::to_owned);
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                // The label, else the glyph's semantic name, else the (possibly
                // empty) label; a declared name wins in the runtime's fold (w5-160).
                .with_name(label_name.or(icon_name).or(Some(label)))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_disabled(self.is_disabled.get())
                        .with_expanded(Some(self.is_open.peek())),
                ),
        )
    }
}

impl openapp_widget::__private::WidgetProbes for MenuButton {
    /// **a menu-bar tracking-session member.** The runtime reads
    /// this off the arena `&dyn Widget` to run the NSMenu-bar click-through +
    /// hover-slide: while one trigger's menu is open, a press on / hover onto a
    /// SIBLING trigger (same `parent_of`) switches the open menu. A `MenuButton`
    /// is always a trigger; the sibling scoping (bounded to one bar) is the
    /// runtime's `menu_bar_switch_target` responsibility, not this flag's.
    fn is_menu_bar_trigger(&self) -> bool {
        true
    }
    /// **a popup-trigger capability.** A `MenuButton` opens its menu
    /// popup on a primary press, so it is a menu-bar session PARTICIPANT when
    /// enrolled in a [`menu_bar_group`](crate::menu_bar_group) scope (and, via
    /// `Self::is_menu_bar_trigger`, an unconditional member without one). The
    /// runtime reads this to confirm a delivered switching press will open a
    /// popup here.
    fn opens_popup_on_press(&self) -> bool {
        true
    }
}

/// The trigger's content padding — the stock pack over the cascade's spacing
/// ramp.
fn trigger_insets(spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
    openapp_geo::ContentInsets::new(openapp_style::defaults::trigger_padding(spacing))
}

/// **The door that closes a [`MenuButton`]'s dropdown chain** (a door, not
/// the writable flag): handed out by
/// [`MenuButton::dismiss_chain`] to an app peer opened off a hot row, which
/// calls [`Self::close`] on its commit. Cheap to clone.
#[derive(Clone)]
pub struct MenuDismiss(Signal<bool>);

impl MenuDismiss {
    /// Close the whole chain (the button's dropdown and every peer bound to it).
    pub fn close(&self) {
        self.0.set(false);
    }

    /// Whether the chain is up — `true` while the button's dropdown is open.
    pub fn open_signal(&self) -> ReadSignal<bool> {
        self.0.read_only()
    }
}
