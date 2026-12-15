//! [`Button`] — tappable widget with a text label.
//!
//! There are no per-widget `Signal<bool>` hover / press / focus
//! fields (`is_hovered` / `is_pressed` / `is_focused`): pseudo-state is
//! read at paint time from the canonical arena sidecar via
//! `ctx.arena.pseudo_state_bits(ctx.widget_id)`. The runtime's 5
//! transition arms in `dispatch_event` are the single canonical writers
//! to those bits. Style cascading is additive — each
//! active pseudo-state's `Style` overlays on top of the accumulated
//! result via the [`openapp_style::apply_pseudo_states`] pure
//! function.
//!
//! # State machine
//!
//! The state machine lives in the runtime (the transition arms in
//! `Runtime::dispatch_event`). Pointer events reach those arms, which flip
//! the arena bits and mark paint-dirty; Button's paint body then reads the
//! bits and applies overlays. The visible transitions are:
//!
//! - [`UiEvent::MouseMove`] over the widget bounds → arena's HOVER bit set
//!   on the leaf widget (cleared on the prior hovered widget).
//! - [`UiEvent::MouseLeave`] (window-level) → arena's HOVER cleared.
//! - [`UiEvent::MouseDown`]  → arena's ACTIVE bit set on the press target.
//! - [`UiEvent::MouseUp`]    → arena's ACTIVE cleared; the click handler
//!   is invoked through Button's `Widget::handle`.
//! - Focus transitions → arena's FOCUS bit flip on loser + gainer.
//! - Space/Enter on a focused, keyboard-activatable Button → arena's
//!   PRESSED bit (the runtime's keyboard pressed state).
//!
//! When `is_disabled` is `true`, Button's `Widget::handle` short-
//! circuits to [`EventResult::Ignored`] without invoking the click
//! handler. The runtime reads the flag through `Widget::disabled_source`
//! and produces the arena DISABLED bit before paint; the paint
//! body only reads the bit.
//!
//! # Pseudo-state cascade
//!
//! [`Renderable::paint`] resolves the active state via
//! [`openapp_style::apply_pseudo_states`] in the canonical
//! order:
//!
//! ```text
//! base → hover → focus → active → disabled
//! ```
//!
//! # Surface
//!
//! Besides the label, a button carries the
//! [`Button::disabled`] builder and the `tooltip` builder ([`Button::tooltip`]),
//! which registers a hover-delayed overlay bubble.
//!
//! **`:loading`.** The `loading` builder +
//! `:loading` style hook: [`Button::loading`] binds a reactive `is_loading`
//! `MaybeSignal<bool>` that the paint body reads to draw a
//! [`crate::ProgressSpinner`] in place of the label and the handle body
//! reads to short-circuit clicks (beside the existing `is_disabled` gate).
//!
//! **`icon` / `icon_position`.** The
//! [`Button::icon`] + [`Button::icon_position`] builders + the
//! [`IconPosition`] enum (`Leading` / `Trailing`): a
//! [`Button`] paints an [`openapp_paint::Icon`] resource (the SVG-backed
//! primitive) on the leading or trailing side of the label
//! within the button bounds. There is NO `IconButton` type and NO
//! `icon_button()` free function — icon-only buttons are
//! `Button::new(label).variant(ButtonVariant::Toolbar).icon(...)`.
//!
//! **Size, shortcut and tooltip.** The [`Button::size`] builder and the
//! shared [`ControlSize`](openapp_style::ControlSize) step (`Small` / `Medium` /
//! `Large`, a padding / font-scale lever), the [`Button::shortcut`] builder (a `KeyDown` accelerator that
//! fires `clicked`, a right-aligned hint paragraph, and the shortcut folded
//! into the accessibility node, over [`openapp_platform::Shortcut`]), and
//! `tooltip`.

use crate::{MenuDefaults, MenuRequest};
use openapp_signals::SignalBinding;
use std::sync::Arc;

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Point, Size, WidgetId};
type CommittedPoint = SpacePoint<Committed>;
type CommittedRect = SpaceRect<Committed>;
use openapp_paint::{Paragraph, ParagraphPlacement as _, TextBox};

// Phase 4.6 (P4.6.1) — ToggleButton's latching bit lives in a
// `Signal<bool>` per ARCH §3.2 (state in signals, not widget fields).
use openapp_signals::Event;

use openapp_signals::ReadSignal;
use openapp_style::{
    resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences, PseudoStates,
    Style, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_text::LaidOutParagraph;
use openapp_widget::{
    ClickEvent, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget,
};

// P4.8-fix2 — right-click dispatch needs the `MouseButton::Right`
// discriminant for the handler arm.
use openapp_platform::MouseButton;

// P1.6.4: `ClickEvent` migrated to `openapp-widget` (alongside
// `EventCtx`) per ARCH §3.2 / §5.1 type-ownership story. The previous
// `pub struct ClickEvent;` definition that lived here is gone; the
// `use openapp_widget::ClickEvent` above plus the `pub use
// openapp_widget::ClickEvent` re-export from `crates/openapp-widgets/
// src/lib.rs` keep `openapp_widgets::ClickEvent` resolving to the
// canonical type for backward compat.

/// Visual variant of a [`Button`] — one of five theme-driven looks.
///
/// Each variant reads its colors from the active theme's roles, so it follows
/// the light / dark cascade without a per-theme table.
///
/// # Variants
///
/// - [`ButtonVariant::Primary`] — filled with the theme's `primary` role,
///   labelled in `on_primary`. The default — construct via
///   `Button::new(...)` without calling [`Button::variant`].
/// - [`ButtonVariant::Secondary`] — the quieter `secondary` fill, for
///   non-primary actions that need less visual weight than Primary.
/// - [`ButtonVariant::Destructive`] — filled with the theme's `error` role;
///   for delete, clear and discard actions.
/// - [`ButtonVariant::Toolbar`] — transparent at rest with a hover wash; for
///   borderless, minimal-chrome actions (toolbar buttons, find-replace bar,
///   DevTools panel headers).
/// - [`ButtonVariant::Link`] — no fill, the label in the theme's link ink:
///   a button that reads as a link — an icon or image link, or a link that
///   needs the button's padded hit target. It publishes `AxRole::Link` (a
///   link navigates; a button acts); pair it with [`Button::link_target`].
///
/// # Stability
///
/// `#[non_exhaustive]`: a `match` in downstream code needs a `_ => ...` arm.
/// The semantic type and its defaults are owned by `openapp-style`.
///
/// # Example
///
/// ```ignore
/// use openapp_widgets::{Button, ButtonVariant};
///
/// let cancel  = Button::new("Cancel").variant(ButtonVariant::Secondary);
/// let delete  = Button::new("Delete").variant(ButtonVariant::Destructive);
/// let toolbar = Button::new("⌘I").variant(ButtonVariant::Toolbar);
/// ```
pub use openapp_style::ButtonVariant;

/// Which side of the label a [`Button`]'s [icon](Button::icon) paints on.
///
/// Backs [`Button::icon_position`]. The sides are logical, resolved by the
/// window's layout direction: `Leading` puts the icon before the label in
/// reading order (left of it in a left-to-right window, right of it in a
/// right-to-left one) and `Trailing` after it. Only consulted when
/// [`Button::icon`] has been set; a label-only button ignores it.
///
/// ```ignore
/// use openapp_widgets::{Button, IconPosition};
///
/// // icon before the label (the conventional default):
/// let refresh = Button::new("Refresh").icon(refresh_glyph);
/// // icon after the label:
/// let next = Button::new("Next")
///     .icon(arrow_glyph)
///     .icon_position(IconPosition::Trailing);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum IconPosition {
    /// The icon comes before the label in reading order (the conventional
    /// default). The constructor / `#[default]` value.
    #[default]
    Leading,
    /// The icon comes after the label in reading order.
    Trailing,
}

use openapp_style::ControlSize;

/// Tappable button with a text label.
///
/// The hover/active/focused state machine lives in the runtime's arena
/// pseudo-state bits; the widget
/// itself never holds raw mutable state. Style cascading
/// is additive: each active pseudo-state overlays its [`Style`] on top
/// of the accumulated result.
///
/// # Variants
///
/// Buttons default to [`ButtonVariant::Primary`]. Apply
/// [`Self::variant`] for [`ButtonVariant::Secondary`] /
/// [`ButtonVariant::Destructive`] / [`ButtonVariant::Toolbar`].
///
/// Construct via [`button`] (free function shorthand) or [`Button::new`]:
///
/// ```ignore
/// use openapp_widgets::{button, Button, ButtonVariant};
///
/// let btn = button("Increment");
/// let _sub = btn.clicked().subscribe(|_e| {
///     // ...
/// });
/// let cancel = Button::new("Cancel").variant(ButtonVariant::Secondary);
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Button {
    action: Option<ActionControl>,
    activation_focus: MaybeSignal<openapp_widget::SubmitFocus>,
    sizing: openapp_widget::LayoutStyle,
    // ── Immutable config — set in `Button::new()`, never changed. ──
    /// Reactive label text.
    label: MaybeSignal<String>,
    /// Labels the button HOLDS besides its own: the intrinsic width is
    /// the widest of them, so a label that follows state never resizes the
    /// button. Empty unless [`Self::holds_labels`] was called.
    held_labels: Vec<MaybeSignal<String>>,
    /// **ONE-SHOT: the button was activated** (pointer click, Space/Return,
    /// the local or global `.shortcut(..)` accelerator). A
    /// click has no state to bind, so it is an `Event<ClickEvent>` a consumer
    /// listens to via [`Self::clicked`]. Minted lazily (an unobserved
    /// button costs nothing); shared with the global-shortcut action closure.
    clicked: std::rc::Rc<crate::lazy_event::LazyEvent<ClickEvent>>,
    /// **The declarative click bindings** ([`Self::sets`], [`Self::toggles`],
    /// [`Self::submits`], [`Self::refreshes`]): their `clicked` subscriptions,
    /// owned by the button. They end when the button is dropped (it leaves the
    /// tree), never later — not handed to a surrounding scope.
    bindings: Vec<openapp_signals::EventSubscription>,
    /// The bound targets' pending signals ([`Self::submits`] /
    /// [`Self::refreshes`]), each with its binding kind's default busy look.
    busy: Vec<(ReadSignal<bool>, WhileBusy)>,
    /// [`Self::while_busy`]: one busy look for every binding of this button,
    /// replacing the per-kind defaults. `is_disabled` / `is_loading` hold the
    /// caller's own inputs until mount, where [`Self::fold_busy`] ORs the
    /// bindings' pending signals into them (so builder order never matters).
    while_busy: Option<WhileBusy>,
    /// **Mounted shortcut lifetime.** Present when a
    /// cmd/ctrl `.shortcut(..)` was registered as a window action at
    /// `register_children` (arena-insert) time so the runtime's global
    /// shortcut dispatcher fires it even while the button is UNFOCUSED
    /// (an unfocused button never receives a routed `KeyDown`). Dropped
    /// (unregistered) when the button leaves the arena. `None` for a
    /// no-shortcut button or a plain-key (non-cmd/ctrl) shortcut, which
    /// stays a purely local focused-`KeyDown` accelerator.
    shortcut_registration: Option<openapp_signals::EffectHandle>,
    /// **The DECLARATIVE right-click context
    /// menu.** `Some(menu)` after [`crate::WidgetContextMenu::context_menu`]: [`Widget::handle`]'s
    /// `MouseDown { button: Right, .. }` arm mounts `menu`'s `Popup<Menu>` at
    /// the click point (mapped to window space) through
    /// [`crate::ContextMenuWidget::open_at`]. The canonical production
    /// consumer is `examples/counter`'s increment_button. Other widgets
    /// (TextField / TextArea) inherit right-click behaviour from the
    /// `ContextMenu` trait via a separate trait-dispatch path.
    context_menu_binding: std::rc::Rc<crate::context_menu::ContextMenuBinding>,
    /// **ONE-SHOT: a secondary-button press landed on the button**, fired
    /// with the press point in WINDOW space (the `PopupAnchor::AtPoint`
    /// space, already mapped through `EventCtx::to_window`). Minted lazily
    /// by [`Self::right_clicked`]; a right-click is claimed (Handled) only
    /// when a context menu is set OR this event has a listener — otherwise
    /// it stays `Ignored` (the macOS-native focus conservatism).
    right_clicked: crate::lazy_event::LazyEvent<Point>,
    /// **The context menu's row-activation event**: every
    /// keyed row of the menu a [`crate::WidgetContextMenu::context_menu`] policy returns
    /// ([`MenuDefaults::item`]) fires its id here.

    // ── Pseudo-state style slots (ARCH §8.4 additive overlays). ──
    /// The ONE `Option<Style>`-per-pseudo-state carrier.
    /// A `None` slot means "no explicit
    /// override — fall back to the frame palette for this state" (the fallback
    /// resolved at paint time by [`openapp_style::resolve_style_slots`] from
    /// `StyleSlots::from_palette(&button_palette_for(ctx, self.variant))`); a
    /// `Some(_)` slot REPLACES the palette overlay for that state. The gate's
    /// successor is [`StyleSlots::any_explicit`] — per-slot presence rather
    /// than a whole-widget bool. Written by the [`Styleable`] builders.
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach (armed + last painted ring)
    /// `paint_overflow` reads, so partial repaint draws and erases the ring.
    effects: openapp_widget::SurfacePaintState,

    // ── Reactive disabled flag. ──
    /// Reactive disabled flag. Default [`MaybeSignal::value(false)`].
    ///
    /// The runtime's DISABLED producer reads it through
    /// `Widget::disabled_source` and ORs in any disabled
    /// ancestor; paint reads the resulting arena bit.
    is_disabled: MaybeSignal<bool>,

    // ── Reactive loading flag (Phase 4.6 / P4.6.7). ──
    /// Reactive `:loading` flag (`is_loading`; the `:loading` style hook
    /// shows a spinner and disables the click).
    /// Default [`MaybeSignal::value(false)`]. Set via
    /// [`Self::loading`].
    ///
    /// Read in BOTH trait bodies (the two-body hook), mirroring
    /// the `is_disabled` reactivity path:
    /// - [`Renderable::paint`] reads `is_loading.get()` (auto-subscribing)
    ///   and draws a
    ///   [`crate::ProgressSpinner`] in place of the label when true.
    /// - [`Widget::handle`] reads `is_loading.get()` and
    ///   short-circuits the click path (no `clicked`) when true — the
    ///   sibling short-circuit beside the existing `is_disabled` gate.
    /// Mount-bound identity publication; a dialog reads its current value when
    /// focusing the default button. Severance clears it.
    self_id: openapp_widget::IdPublication,
    is_loading: MaybeSignal<bool>,

    // ── P3.5.2 — per-variant palette cascade ──
    /// Selected visual variant. Default [`ButtonVariant::Primary`]. Flip via
    /// [`Self::variant`]. Keys the paint-time frame palette
    /// ([`button_palette_for`] → `ctx.app_theme().buttons.<variant>`)
    /// that [`openapp_style::resolve_style_slots`] uses as the fallback for
    /// every UNSET [`Self::slots`] slot — see [`ButtonVariant`] for the
    /// per-variant palette anchors.
    variant: ButtonVariant,
    /// Where activating this button goes
    /// ([`Self::link_target`]); `None` for a button that only acts.
    link_target: Option<crate::text::LinkTarget>,

    // P3.7b M2 — the legacy per-widget `Signal<bool>` fields for
    // `is_hovered` / `is_pressed` / `is_focused` are REMOVED. The
    // pseudo-state sidecar on [`WidgetArena`] is the single canonical
    // source of truth per P3.3 Decision 5 ("Runtime owns transition
    // detection; widgets consume the bits"). Paint reads the bits via
    // `ctx.arena.pseudo_state_bits(ctx.widget_id)`; the runtime's 5
    // transition arms in `dispatch_event` are the sole writers. Pitfall
    // 4 documents why this is "remove now, not deprecate" — leaving
    // the legacy fields constructible would split the canonical paint-
    // body preamble that future v0.2 widgets inherit.
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,

    /// When `true`, this button opts OUT of ⌘F
    /// page-scope find (its [`openapp_widget::Widget::find_participation`]
    /// returns [`openapp_widget::FindParticipation::Excluded`], so the page walk
    /// skips it entirely). Set via [`Button::find_exclude`]. Default `false` —
    /// a labeled button is findable by default.
    find_exclude: bool,

    // ── SA32 per-paint paragraph cache. ──
    /// Cached label paragraph + the (text, font_size_centipx, color)
    /// signature it was built from. `paint` rebuilds the paragraph
    /// only when any input changes; otherwise it reuses the cached
    /// `LaidOutParagraph` and avoids a per-frame Skia allocation.
    ///
    /// Without this cache, `Button::paint` builds a fresh
    /// `LaidOutParagraph` (which transitively allocates a Skia
    /// `textlayout::Paragraph`) per frame. A steady repaint must keep the
    /// resident set flat; `from_simple_string`-per-frame inflates the resident
    /// set by ~5 MB over 1000 paints (the Skia internal pool retains
    /// pages even after the user-side `Drop`). The cache keeps
    /// post-warmup growth at ~0 because every paint after the first
    /// reuses the existing paragraph.
    ///
    /// `RefCell` per the framework's interior-mutability discipline
    /// `paint` is `&self`. The single mutable
    /// borrow lifetime is bounded by the `paint` body.
    cached_label: crate::typography::LabelCache,

    // ── Phase 6.1 (C1c, card p61-13) — optional leading/trailing glyph. ──
    /// Optional leading/trailing icon glyph. Default `None` ⇒ a label-only
    /// button whose paint + intrinsic size are byte-identical to pre-C1c (the
    /// icon paint arm and the intrinsic-width reservation are fully short-
    /// circuited when `None`). Set via [`Button::icon`]. Holds the
    /// [`openapp_paint::Icon`] resource by value (the resource carries its own
    /// retained `usvg::Tree` + per-`(size, scale_factor, tint)` raster cache
    /// and is NOT `Clone`, so the button owns it and the `&self` paint body
    /// reads it through the resource's `&self` rasterize entry). `None` by
    /// default, like the other optional configuration.
    icon: Option<ButtonIcon>,
    /// Which side of the label the icon paints on. Default
    /// [`IconPosition::Leading`]. Only consulted when `icon.is_some()`. Set via
    /// [`Button::icon_position`].
    icon_position: IconPosition,

    // ── Phase 6.4 (card p64-16) — presentational size + keyboard shortcut. ──
    /// Presentational size scale. Default [`ControlSize::Medium`] ⇒ a button
    /// whose intrinsic size + paint keep the historical box (the
    /// `Medium` lever reproduces the historical `+12/+6` box + `1.0` font
    /// scale). Set via [`Button::size`]; threaded into BOTH the
    /// `Renderable::layout` intrinsic path AND `Renderable::paint`'s
    /// `label_origin` padding so the reserved slack and the painted layout
    /// never drift.
    size: ControlSize,
    /// Optional keyboard accelerator. Default `None` ⇒ a button with no
    /// shortcut adds no dispatch and no paint (the
    /// `KeyDown` arm short-circuits and no hint paragraph is drawn). Set via
    /// [`Button::shortcut`]. When `Some(sc)`: a matching non-repeat
    /// `UiEvent::KeyDown` through [`Widget::handle`] fires `clicked`;
    /// `Renderable::paint` draws the `sc.to_string()` glyph string
    /// as a right-aligned hint; and the accelerator folds into the AT node.
    shortcut: Option<openapp_platform::Shortcut>,
    /// The shortcut hint's LABEL part (colour + type size).
    shortcut_style: openapp_widget::LabelStyle,

    // ── Phase 6.4 (card p64-17) — hover tooltip. ──
    /// The tooltip text, declared from `mount` through `MountCtx::tooltip`.
    /// The runtime supplies prepared targets to the window-local overlay.
    tooltip: Option<MaybeSignal<String>>,

    // ── Button-center amendment — label alignment within the content box. ──
    /// Alignment of the icon+label GROUP within the button's content box
    /// (bounds minus the size-adjusted padding). Default [`Alignment::Center`]
    /// ⇒ the label (and, when present, the leading/trailing icon) is centered
    /// BOTH horizontally and vertically — the app-kit default that makes the
    /// common case "just look right" without per-button tuning. Set via
    /// [`Button::label_align`] for the handful of layouts that want a
    /// non-centered label (e.g. a left-flush toolbar button). Physical
    /// cardinals (`TopLeft` … `BottomRight`) anchor exactly; the logical
    /// `Start*` / `End*` variants follow the layout direction (start = left in
    /// a left-to-right window, right in a right-to-left one).
    label_align: Alignment,
}

/// Resolve the base content box once for measurement and label placement.
/// Transient visual state overlays do not redefine the control's layout padding.
///
/// The padding is the RESTING padding through the one resolver: the base slot
/// over the stock pack for `Medium` (derived from the
/// cascade's spacing ramp), per field; the size then adds its DELTA over
/// `Medium`, so `Medium` adds zero and an explicit padding keeps the size lever.
fn button_content_insets(
    slots: &StyleSlots<StyleProps>,
    size: ControlSize,
    parent: &openapp_style::ComputedStyle,
) -> openapp_geo::ContentInsets {
    let spacing = &parent.spacing;
    let sized = openapp_style::defaults::button_padding(spacing, size);
    let medium = openapp_style::defaults::button_padding(spacing, ControlSize::Medium);
    let stock = StyleSlots::default().with_base(Style::default().with_padding(medium));
    let p = resolve_style_slots_for_layout(
        parent,
        slots,
        &stock,
        AccessibilityPreferences::default(),
        PseudoStates::default(),
    )
    .padding;
    openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: p.left + sized.left - medium.left,
        right: p.right + sized.right - medium.right,
        top: p.top + sized.top - medium.top,
        bottom: p.bottom + sized.bottom - medium.bottom,
    })
}

/// A [`Button`]'s icon: one fixed resource, or a disclosure chevron picked at
/// paint from reactive state and the layout direction.
enum ButtonIcon {
    Fixed(openapp_paint::Icon),
    Disclosure {
        expanded: std::rc::Rc<dyn Fn() -> bool>,
        collapsed_ltr: openapp_paint::Icon,
        collapsed_rtl: openapp_paint::Icon,
        open: openapp_paint::Icon,
    },
}

impl ButtonIcon {
    /// The resource to draw now. A disclosure reads its expanded state here.
    fn resolve(&self, direction: openapp_geo::LayoutDirection) -> &openapp_paint::Icon {
        match self {
            Self::Fixed(icon) => icon,
            Self::Disclosure {
                expanded,
                collapsed_ltr,
                collapsed_rtl,
                open,
            } => {
                if expanded() {
                    open
                } else if direction.is_rtl() {
                    collapsed_rtl
                } else {
                    collapsed_ltr
                }
            }
        }
    }

    /// The icon's accessible name. A disclosure has none: its state is the
    /// row's expanded state, and its host names the toggle.
    fn semantic_name(&self) -> Option<&str> {
        match self {
            Self::Fixed(icon) => icon.semantic_name(),
            Self::Disclosure { .. } => None,
        }
    }
}

/// Horizontal spacing (logical px) between a
/// control's leading glyph and its label — the stock pack
/// [`openapp_style::defaults::icon_label_gap`] over the cascade's spacing ramp
/// (the `sm` step). Shared by `Renderable::layout` (the intrinsic-width
/// reservation) and `Renderable::paint` (the icon/label placement) so the
/// reserved slack and the painted layout never drift, and by every control
/// that sets a glyph beside a label (Chip, SegmentedControl, MenuButton,
/// Breadcrumb, DisclosureGroup, Tree, ColumnView) — one gap, one source. It is
/// also the gap between a button's label and its shortcut hint.
pub(crate) fn icon_label_gap(style: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::icon_label_gap(&style.spacing)
}

/// The logical side-length of a [`Button`]'s
/// icon glyph box: a square tracking the label's line metrics (the cascaded
/// `font_size`), the SAME size lever the `:loading` spinner uses
/// (`computed.font_size.max(2.0)`). Sizing the glyph to `font_size` makes it
/// track the label's size — and the accessibility `text_scale` already folded
/// into `font_size` — with zero new sizing API.
// `pub(crate)` so the Phase-6.2 icon-sweep (card p62-08) `Chip::icon` arm in
// `chip/chip_widget.rs` sizes its glyph box from the SAME font-metrics square
// `Button`/`ToggleButton` use (no second sizing lever).
pub(crate) fn button_icon_box(font_size: f32) -> f32 {
    font_size.max(2.0)
}

/// The VERTICAL half of `align` as a physical cardinal — the axis
/// [`openapp_paint::ParagraphPlacement::origin_in`] places the label's cap band
/// on. The horizontal anchor stays with [`label_align_anchors`]: it positions
/// the icon+label GROUP, which is wider than the paragraph, and it is the half
/// the window's direction flips.
fn label_band_anchor(align: Alignment) -> Alignment {
    match label_align_vertical(align) {
        ay if ay <= 0.25 => Alignment::TopLeft,
        ay if ay >= 0.75 => Alignment::BottomLeft,
        _ => Alignment::CenterLeft,
    }
}

/// The same for a trailing paragraph the button right-aligns itself.
fn hint_band_anchor(align: Alignment) -> Alignment {
    match label_align_vertical(align) {
        ay if ay <= 0.25 => Alignment::TopRight,
        ay if ay >= 0.75 => Alignment::BottomRight,
        _ => Alignment::CenterRight,
    }
}

/// An `Alignment`'s normalized `(ax, ay)` anchor in `[0.0, 1.0]` (`0.0` = left /
/// top, `1.0` = right / bottom) in a window of `direction`, read from
/// [`Alignment::resolve_directed`] against a unit parent and a zero child
/// (`(1 - 0) * a == a`). A logical `Start*` / `End*` anchors at the reading
/// start / end — the right / left edge in a right-to-left window; the physical
/// variants ignore the direction. Geo's exhaustive matches anchor every variant,
/// so the paint bodies never special-case one.
fn label_align_anchors(align: Alignment, direction: openapp_geo::LayoutDirection) -> (f32, f32) {
    let p = align.resolve_directed(
        Size {
            width: 1.0,
            height: 1.0,
        },
        Size {
            width: 0.0,
            height: 0.0,
        },
        direction,
    );
    (p.x, p.y)
}

/// The vertical anchor of `align`; the vertical band never depends on the
/// window's direction.
fn label_align_vertical(align: Alignment) -> f32 {
    label_align_anchors(align, openapp_geo::LayoutDirection::Ltr).1
}

// **Phase 6.4 (card p64-16, AIRTIGHT #22).** The gap between the label and the
// right-aligned shortcut hint (reserved in the intrinsic width so the hint
// never overdraws the label at the button's hugging size) is the icon↔label
// gap, [`icon_label_gap`] — the button has ONE content gap. The retired
// `SHORTCUT_HINT_GAP` constant aliased the retired `ICON_LABEL_GAP`.

#[derive(Clone)]
struct ActionControl {
    handle: openapp_platform_services::ActionHandle,
    window: openapp_signals::Signal<Option<openapp_platform::WindowId>>,
}
impl ActionControl {
    fn new(handle: openapp_platform_services::ActionHandle) -> Self {
        Self {
            handle,
            window: openapp_signals::Signal::new(None),
        }
    }
    fn mount(&self, arena: &openapp_widget::WidgetArena) {
        self.window.set_if_changed(
            arena
                .owning_window_raw()
                .and_then(std::num::NonZeroU64::new)
                .map(openapp_platform::WindowId::from_raw),
        );
    }
    fn disabled(&self) -> bool {
        let window = self.window.get();
        self.handle.definition().is_none_or(|def| {
            !def.is_enabled()
                || window.is_none()
                || def.owner_window.is_some_and(|owner| Some(owner) != window)
        })
    }
    fn invoke(&self) -> bool {
        self.window
            .peek()
            .is_some_and(|window| self.handle.invoke_in(window))
    }
    fn title(&self) -> openapp_signals::ReadSignal<String> {
        let handle = self.handle.clone();
        openapp_signals::derived(move || {
            handle
                .definition()
                .map(|def| def.title.get())
                .unwrap_or_else(|| format!("⟨{}⟩", handle.id()))
        })
    }
}

/// Project a registered command into a button, without another accelerator or
/// activation subscription. Missing/retired commands are visibly disabled.
///
/// The handle names one registration exactly and never falls back to another
/// scope: `ActionHandle::new(id)` is the application-wide command, and
/// [`ActionHandle::for_window`](openapp_platform_services::ActionHandle::for_window)
/// is a command owned by one window. A button over `ActionHandle::new("save")`
/// stays disabled while the only `"save"` is owned by a window; pass the handle
/// the registration returned, or `ActionHandle::for_window`.
pub fn action_button(handle: openapp_platform_services::ActionHandle) -> Button {
    let action = ActionControl::new(handle);
    let mut button = Button::new(action.title());
    button.action = Some(action);
    button
}

/// Project a checkable command into a toggle. Activation invokes the command;
/// only its handler writes checked state. Uses the ordinary toggle's styling.
pub fn action_toggle(handle: openapp_platform_services::ActionHandle) -> ToggleButton {
    let action = ActionControl::new(handle);
    ToggleButton::with_state(action.title(), ToggleState::Action(action))
}

/// How a button bound with [`Button::submits`] / [`Button::refreshes`] looks
/// and acts while its target is busy (a run pending, a re-read in flight).
/// Each binding kind has a default (see the two builders); [`Button::while_busy`]
/// replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhileBusy {
    /// Disabled: no press, the disabled look.
    Disabled,
    /// Loading: a spinner in place of the label, no press.
    Loading,
    /// As the caller's own inputs say: presses reach the target, which
    /// decides (a task refuses, a resource supersedes its read).
    Clickable,
}

/// Something a button can submit to with [`Button::submits`]. The valid
/// targets are exactly:
///
/// - a [`ScopedTask`](openapp_widget::ScopedTask) (its `submit`);
/// - a [`ScopedMutation`](openapp_widget::ScopedMutation) (its `submit`);
/// - a `DocumentWorkspace`, with a `DocumentOpenRequest` as the input (its
///   `request_open`).
///
/// Sealed: the supertrait is framework-internal, so an app cannot implement
/// this for its own types. Each target is implemented by the framework crate
/// that owns it.
pub trait SubmitTarget<I>: openapp_widget::__private::SubmitDoor<I> {}
impl<I, S: openapp_widget::__private::SubmitDoor<I>> SubmitTarget<I> for S {}

/// Something a button can refresh with [`Button::refreshes`]. The valid
/// targets are exactly:
///
/// - a [`ScopedResource`](openapp_widget::ScopedResource) (its `refresh`);
/// - a [`PagedCollection`](crate::PagedCollection) (its `refresh`);
/// - a [`DiffViewHandle`](crate::DiffViewHandle) (its `refresh`);
/// - a `DocumentWorkspace` (its `refresh_records`).
///
/// Sealed: the supertrait is framework-internal, so an app cannot implement
/// this for its own types. Each target is implemented by the framework crate
/// that owns it.
pub trait RefreshTarget: openapp_widget::__private::RefreshDoor {}
impl<S: openapp_widget::__private::RefreshDoor> RefreshTarget for S {}

impl<Q, T, K, C, E> openapp_widget::__private::RefreshDoor for crate::PagedCollection<Q, T, K, C, E>
where
    Q: Clone + 'static,
    T: Clone + 'static,
    K: Clone + Eq + std::hash::Hash + 'static,
    C: Clone + Eq + std::hash::Hash + 'static,
    E: Clone + Send + 'static,
{
    fn refresh_door(&self) -> std::rc::Rc<dyn Fn()> {
        let paging = self.clone();
        std::rc::Rc::new(move || {
            let _ = paging.refresh();
        })
    }
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool> {
        self.pending_signal()
    }
}
impl<L: openapp_text::TextModel + 'static, R: openapp_text::TextModel + 'static>
    openapp_widget::__private::RefreshDoor for crate::DiffViewHandle<L, R>
{
    fn refresh_door(&self) -> std::rc::Rc<dyn Fn()> {
        let diff = self.clone();
        std::rc::Rc::new(move || diff.refresh())
    }
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool> {
        let state = self.state_signal();
        openapp_signals::derived(move || state.get() == crate::DiffState::Pending)
    }
}

enum ToggleState {
    Value(SignalBinding<bool>),
    Action(ActionControl),
}
impl ToggleState {
    fn get(&self) -> bool {
        match self {
            Self::Value(value) => value.get(),
            Self::Action(action) => action
                .handle
                .definition()
                .is_some_and(|def| def.is_checked()),
        }
    }
    fn peek(&self) -> bool {
        match self {
            Self::Value(value) => value.peek(),
            _ => self.get(),
        }
    }
    #[cfg(any(test, feature = "__test-support"))]
    fn read_only(&self) -> ReadSignal<bool> {
        match self {
            Self::Value(value) => value.read_only(),
            Self::Action(action) => {
                let handle = action.handle.clone();
                openapp_signals::derived(move || {
                    handle.definition().is_some_and(|def| def.is_checked())
                })
            }
        }
    }
}

impl Button {
    fn disabled_now(&self) -> bool {
        self.is_disabled.get() || self.action.as_ref().is_some_and(ActionControl::disabled)
    }
    fn displayed_shortcut(&self) -> Option<openapp_platform::Shortcut> {
        self.action.as_ref().map_or_else(
            || self.shortcut.clone(),
            |action| action.handle.definition().and_then(|def| def.shortcut),
        )
    }
    /// Construct a button with the given label.
    ///
    /// The label may be a plain string or a reactive [`MaybeSignal`]. Every
    /// style slot starts unset: paint falls each unset state back to the live
    /// palette of the button's variant, so an unstyled button follows the
    /// resolved theme. Hover, pressed and focus are the runtime's
    /// pseudo-state, read at paint; the button holds no signal for them.
    pub fn new(label: impl Into<MaybeSignal<String>>) -> Self {
        // The context-menu attach reads this probe before mount.
        openapp_widget::__private::register_widget_probes::<Self>();
        // The style slots start EMPTY (`StyleSlots::default()`, all `None`):
        // paint falls each unset slot back to the live per-variant frame
        // palette (`button_palette_for(ctx, self.variant)`), so an unset slot
        // follows the resolved theme and scope, light or dark.
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            label: label.into(),
            held_labels: Vec::new(),
            clicked: std::rc::Rc::new(crate::lazy_event::LazyEvent::new()),
            bindings: Vec::new(),
            busy: Vec::new(),
            while_busy: None,
            action: None,
            activation_focus: MaybeSignal::value(openapp_widget::SubmitFocus::Keep),
            shortcut_registration: None,
            // Owner ruling #1 — no context menu, no right-click listener by
            // default: a right press stays `Ignored`.
            context_menu_binding: crate::context_menu::ContextMenuBinding::new(
                crate::editor::caret_edit::ContextMenuChoice::None,
            ),
            right_clicked: crate::lazy_event::LazyEvent::new(),
            // `with_theme` C3 — empty slots; unset states fall back to the frame
            // palette at paint time (SPEC §Q9). Written by the `Styleable`
            // builders.
            slots: StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            is_disabled: MaybeSignal::value(false),
            self_id: openapp_widget::IdPublication::new(),
            // Phase 4.6 (P4.6.7) — default not-loading; flip via
            // `Button::loading(...)`.
            is_loading: MaybeSignal::value(false),
            // SA32 — empty until the first paint shapes it.
            cached_label: crate::typography::LabelCache::default(),
            // P3.5.2 — default Primary variant per `ButtonVariant`'s
            // `#[default]` arm. Flip via `Button::variant(...)`.
            variant: ButtonVariant::Primary,
            link_target: None,
            // P4.4 — default `None` ⇒ widget skipped from AT tree.
            ax: openapp_widget::AxDecl::default(),
            // findable-v2 Card C4 — default findable (opt out via
            // `Button::find_exclude`).
            find_exclude: false,
            // Phase 6.1 (C1c) — default: no icon ⇒ label-only button,
            // byte-identical paint + intrinsic size to pre-C1c. Set via
            // `Button::icon(...)` / `Button::icon_position(...)`.
            icon: None,
            icon_position: IconPosition::Leading,
            // Phase 6.4 (p64-16) — default `Medium` ⇒ byte-identical box + font
            // scale to a no-`.size()` button. Flip via `Button::size(...)`.
            size: ControlSize::Medium,
            // Phase 6.4 (p64-16) — default `None` ⇒ no accelerator dispatch and
            // no hint paragraph. Set via `Button::shortcut(...)`.
            shortcut: None,
            shortcut_style: openapp_widget::LabelStyle::new(),
            // Phase 6.4 (p64-17) — default `None` ⇒ no tooltip registration,
            // paint-identical to a no-`.tooltip()` button. Set via
            // `Button::tooltip(...)`.
            tooltip: None,
            // Button-center amendment — default `Center` ⇒ label centered H+V
            // within the content box. Flip via `Button::label_align(...)`.
            label_align: Alignment::Center,
        }
    }

    /// Select a visual variant — `Primary` (default,
    /// filled accent), `Secondary` (subtle grey), `Destructive` (red),
    /// or `Toolbar` (transparent base, hover overlay). The variant
    /// drives the per-paint cross-product palette lookup in the paint
    /// body; user-explicit `.style(...)` / `.hover_style(...)` /
    /// `.active_style(...)` / `.focus_style(...)` / `.disabled_style(...)`
    /// overrides take precedence (the additive-API discipline).
    ///
    /// # Example
    ///
    /// ```ignore
    /// use openapp_widgets::{Button, ButtonVariant};
    ///
    /// let delete = Button::new("Delete").variant(ButtonVariant::Destructive);
    /// // The click is an `Event` — take it BEFORE the button
    /// // enters the tree and listen for the life of the current scope.
    /// delete.clicked().listen(|_| { /* ... */ });
    /// ```
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// **Make this button a link to `target`**. Every
    /// activation — a click, Return / Space, the assistive technology's press,
    /// the `.shortcut()` accelerator, a dialog's default action — still fires
    /// [`Self::clicked`] once, and then follows the link: a
    /// [`LinkTarget::Url`](crate::LinkTarget::Url) opens through the runtime
    /// URL door, an [`App`](crate::LinkTarget::App) target is the app's to
    /// route from `clicked`. The button announces `AxRole::Link`. Pair it with
    /// [`ButtonVariant::Link`] for the link look.
    ///
    /// ```no_run
    /// use openapp_widgets::{button, ButtonVariant};
    /// let _docs = button("Documentation").variant(ButtonVariant::Link).link_target("https://example.com/docs");
    /// ```
    pub fn link_target(mut self, target: impl Into<crate::text::LinkTarget>) -> Self {
        self.link_target = Some(target.into());
        self
    }

    /// **Opt this button OUT of ⌘F page-scope find.**
    ///
    /// Page-scope find is opt-out: a labeled button is findable by
    /// default (the engine synthesizes matches from its accessible name). Call
    /// `.find_exclude()` to remove this specific button from the page walk — its
    /// [`openapp_widget::Widget::find_participation`] then returns
    /// [`openapp_widget::FindParticipation::Excluded`] and neither its accessible
    /// text is searched nor is it ever engine-highlighted. Mirrors the
    /// [`Self::accessibility_label`](openapp_widget::Accessible::accessibility_label) consuming-self builder shape.
    pub fn find_exclude(mut self) -> Self {
        self.find_exclude = true;
        self
    }

    /// **ONE-SHOT event: the button was activated** — a left-button click
    /// released inside the bounds, Space/Return on the focused button, or the
    /// `.shortcut(..)` accelerator (local or global). A click has no
    /// state to bind, so it is an
    /// [`Event<ClickEvent>`] the consumer `listen`s to; delivery is in the
    /// flush's effect phase (never synchronously inside dispatch — see
    /// `openapp_signals::Event`). `listen` keeps the listener for the life of
    /// the current scope; `subscribe` returns a guard for an earlier end.
    ///
    /// ```ignore
    /// let save = button("Save");
    /// save.clicked().listen(move |_| model.save());
    /// column().child(save)
    /// ```
    ///
    /// A disabled / loading button never fires. A subscriber that panics
    /// follows the runtime's effect panic policy: the panic
    /// surfaces from the flush, the dispatch that fired the event already
    /// returned `Handled`, and the runtime stays usable.
    pub fn clicked(&self) -> Event<ClickEvent> {
        self.clicked.get()
    }

    /// Own one click effect for the button's lifetime.
    fn bind_click(mut self, effect: impl Fn() + 'static) -> Self {
        let subscription = self.clicked.get().subscribe(move |_| effect());
        self.bindings.push(subscription);
        self
    }

    /// **Every activation writes `value` to `target`** — a [`Signal`](openapp_signals::Signal)
    /// or any [`SignalBinding`]. The binding lives exactly as long as the
    /// button: no subscription to keep, nothing left behind when the button
    /// leaves the tree.
    ///
    /// ```ignore
    /// let pane = Signal::new(0);
    /// row().child(button("Pivot").sets(pane.clone(), 0)).child(button("Schedule").sets(pane, 1))
    /// ```
    pub fn sets<T: Clone + 'static>(self, target: impl Into<SignalBinding<T>>, value: T) -> Self {
        let target = target.into();
        self.bind_click(move || target.set(value.clone()))
    }

    /// **Every activation flips `target`.** Same lifetime as [`Self::sets`].
    /// A button whose label shows the state is a [`ToggleButton`]; this is
    /// for a plain button that switches something else.
    pub fn toggles(self, target: impl Into<SignalBinding<bool>>) -> Self {
        let target = target.into();
        self.bind_click(move || target.set(!target.peek()))
    }

    /// **Every activation submits `input` to `task`** — a
    /// [`ScopedTask`](openapp_widget::ScopedTask), a
    /// [`ScopedMutation`](openapp_widget::ScopedMutation) or a
    /// `DocumentWorkspace` (whose input is a `DocumentOpenRequest`); see
    /// [`SubmitTarget`]. `input` is a value, or a `Signal` /
    /// `ReadSignal` / computed `MaybeSignal` whose current value is read at
    /// the press (the current selection, a chosen record). Same lifetime as
    /// [`Self::sets`].
    ///
    /// **Busy by default: [`WhileBusy::Disabled`]** while the task runs. A
    /// task refuses a submission while it is pending, whichever control
    /// started the run, so the button says "not now" — and it would be wrong
    /// to show a spinner on a button whose press did not start the work (two
    /// buttons often submit to one task). [`Self::while_busy`] changes it; a
    /// caller's own [`Self::disabled`] / [`Self::loading`] still apply.
    pub fn submits<I: Clone + 'static>(
        self,
        task: &impl SubmitTarget<I>,
        input: impl Into<MaybeSignal<I>>,
    ) -> Self {
        let input = input.into();
        self.submits_from(task, move || Some(input.peek()))
    }

    /// **Every activation submits the input `source` produces at the press**
    /// to `task` — the input-source form of [`Self::submits`], for input that
    /// cannot be a standing value: a payload validated and captured at the
    /// moment of the press (`FormDraft::snapshot`), never on every edit.
    /// `source` runs once per press, in the press's delivery; `None` submits
    /// nothing (the button stays enabled: a press finds out). It is an input source, not a click handler: keep it
    /// free of effects and let the task do the work. Busy state and lifetime
    /// as [`Self::submits`].
    pub fn submits_from<I: 'static>(
        self,
        task: &impl SubmitTarget<I>,
        source: impl Fn() -> Option<I> + 'static,
    ) -> Self {
        let pending = openapp_widget::__private::SubmitDoor::pending_door(task);
        let task = openapp_widget::__private::SubmitDoor::submit_door(task);
        self.busy_with(pending, WhileBusy::Disabled)
            .bind_click(move || {
                if let Some(input) = source() {
                    let _ = task(input);
                }
            })
    }

    /// **Every activation refreshes `source`** — a
    /// [`ScopedResource`](openapp_widget::ScopedResource), a
    /// [`PagedCollection`](crate::PagedCollection), a
    /// [`DiffViewHandle`](crate::DiffViewHandle) or a `DocumentWorkspace` (its
    /// record list); see [`RefreshTarget`]. Same lifetime as [`Self::sets`].
    ///
    /// For a `ScopedResource` (and a workspace's record list) the press is
    /// [`ScopedResource::refresh`](openapp_widget::ScopedResource::refresh): the
    /// state returns to `Loading`, so a `loadable` view over it shows its
    /// loading arm, not the value it had. To keep that value on screen, listen
    /// to [`Self::clicked`] and call
    /// [`refresh_keep_prior`](openapp_widget::ScopedResource::refresh_keep_prior)
    /// instead. A `PagedCollection` keeps its rows until the new first page lands.
    ///
    /// **Busy by default: [`WhileBusy::Loading`]** while the source re-reads.
    /// A re-read is the source's own visible activity — the spinner says it
    /// is already reloading — and a loading button takes no second press.
    /// [`Self::while_busy`] changes it; a caller's own [`Self::disabled`] /
    /// [`Self::loading`] still apply.
    pub fn refreshes(self, source: &impl RefreshTarget) -> Self {
        let pending = openapp_widget::__private::RefreshDoor::pending_door(source);
        let source = openapp_widget::__private::RefreshDoor::refresh_door(source);
        self.busy_with(pending, WhileBusy::Loading)
            .bind_click(move || source())
    }

    /// **How this button looks and acts while a bound target is busy** —
    /// replacing the per-kind defaults of [`Self::submits`]
    /// ([`WhileBusy::Disabled`]) and [`Self::refreshes`]
    /// ([`WhileBusy::Loading`]) for every binding of this button.
    /// [`WhileBusy::Clickable`] opts out: the button stays as the caller's own
    /// inputs say, and a press during a run reaches the target, which decides
    /// (a task refuses, a resource supersedes its running read).
    pub fn while_busy(mut self, busy: WhileBusy) -> Self {
        self.while_busy = Some(busy);
        self
    }

    fn busy_with(mut self, pending: ReadSignal<bool>, default: WhileBusy) -> Self {
        self.busy.push((pending, default));
        self
    }

    /// The effective `(disabled, loading)`: the caller's own input OR every
    /// bound target's pending signal routed by its busy look. Read where the
    /// flags leave the button: its mount ([`Self::fold_busy`]) and a dialog's
    /// default-activation seam taken before mount ([`Self::activation`]).
    fn busy_composed(&self) -> (MaybeSignal<bool>, MaybeSignal<bool>) {
        fn route(
            want: WhileBusy,
            mode: Option<WhileBusy>,
            busy: &[(ReadSignal<bool>, WhileBusy)],
            own: &MaybeSignal<bool>,
        ) -> MaybeSignal<bool> {
            let pending: Vec<ReadSignal<bool>> = busy
                .iter()
                .filter(|(_, default)| mode.unwrap_or(*default) == want)
                .map(|(signal, _)| signal.clone())
                .collect();
            if pending.is_empty() {
                return own.clone();
            }
            let own = own.clone();
            MaybeSignal::computed(move || own.get() | pending.iter().any(ReadSignal::get))
        }
        (
            route(
                WhileBusy::Disabled,
                self.while_busy,
                &self.busy,
                &self.is_disabled,
            ),
            route(
                WhileBusy::Loading,
                self.while_busy,
                &self.busy,
                &self.is_loading,
            ),
        )
    }

    /// Fold the bindings' busy state into `is_disabled` / `is_loading` once,
    /// at mount, before any reader (paint, input, AX, the shortcut) sees them.
    fn fold_busy(&mut self) {
        if self.busy.is_empty() {
            return;
        }
        let (disabled, loading) = self.busy_composed();
        self.is_disabled = disabled;
        self.is_loading = loading;
        self.busy.clear();
    }

    /// **ONE-SHOT event: a secondary-button press landed on the button**,
    /// fired with the press point in WINDOW space (the space a
    /// `PopupAnchor::AtPoint` wants — a subscriber that opens its own
    /// surface can hand it straight to `popup_when` / a `PopupAnchor`). The
    /// press is claimed (`Handled`) whenever this event has a listener.
    /// For the common "open a context menu" case prefer the declarative
    /// [`crate::WidgetContextMenu::context_menu`].
    pub fn right_clicked(&self) -> Event<Point> {
        self.right_clicked.get()
    }

    // `with_theme` C3 (SPEC §Q9 / B3): the five inherent slot builders
    // (`style` / `hover_style` / `active_style` / `focus_style` /
    // `disabled_style`) are DELETED — superseded by the shared
    // [`openapp_style::Styleable`] consuming-builder trait (the `Sizable`
    // precedent), source-compatible modulo the prelude import. Setting a slot
    // now writes `Some(_)` into [`Self::slots`]; an unset (`None`) slot falls
    // back to the frame palette at paint time (no more whole-widget
    // `theme_default_styles` gate — per-slot presence via
    // [`StyleSlots::any_explicit`]).

    /// Disable the button — click handler is not invoked; pseudo-states
    /// are suppressed; [`Self::disabled_style`] overlays.
    ///
    /// Default `MaybeSignal::value(false)`. Pass any `bool`, `Signal<bool>`,
    /// or `MaybeSignal<bool>` (via `From` impls).
    /// Composes with a binding's busy state ([`Self::submits`] /
    /// [`Self::refreshes`]): the button is disabled while either holds, in
    /// whichever order the builders run.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// `:loading` style hook — shows a spinner and
    /// disables click while `loading` is true.
    ///
    /// Binds the `is_loading` `MaybeSignal<bool>` exactly mirroring
    /// [`Self::disabled`] (`is_loading` is part of
    /// Button's internal state). When `is_loading.get()` is true:
    ///
    /// - **Paint** draws a [`crate::ProgressSpinner`] in
    ///   place of the label glyphs (the spinner color resolves from the
    ///   cascaded theme — no inline literal).
    /// - **Handle** short-circuits the click path so a loading button fires
    ///   no `clicked` (the sibling short-circuit beside the existing
    ///   `is_disabled` gate).
    ///
    /// Reactive: an external write to a bound `Signal<bool>` flips the
    /// button between loading/idle and re-renders (the same subscription
    /// edge the `is_disabled` read uses). Default
    /// `MaybeSignal::value(false)`. Pass any `bool`, `Signal<bool>`, or
    /// `MaybeSignal<bool>` (via `From` impls).
    pub fn loading(mut self, loading: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_loading = loading.into();
        self
    }

    /// Attach a leading/trailing icon glyph.
    /// The button paints the given
    /// [`openapp_paint::Icon`] resource (the SVG-backed primitive)
    /// on the [side](IconPosition) chosen by [`Self::icon_position`]
    /// (default [`IconPosition::Leading`]), sized to the label's line metrics
    /// and vertically centred, within the button bounds.
    ///
    /// A `Template` glyph FOLLOWS the button's resolved foreground:
    /// the paint body blits through
    /// [`openapp_paint::Icon::rasterized_image_or_tinted`] with the SAME
    /// `computed.color` the adjacent label paragraph uses, so a monochrome
    /// glyph is legible on every theme (a dark-authored glyph is no longer
    /// invisible on a dark button). The resource's intent overrides that: a
    /// pre-tinted glyph ([`openapp_paint::Icon::tint`]) keeps its tint and
    /// artwork built with [`openapp_paint::Icon::original`] keeps its authored
    /// colours. There is still NO per-icon SIZE
    /// override on `Button`: the glyph is sized to
    /// the label's line metrics.
    ///
    /// Default (no call): no icon ⇒ a label-only button whose paint +
    /// intrinsic size are byte-identical to pre-C1c. Consuming-self builder,
    /// mirroring [`Self::variant`].
    ///
    /// The one-`Button`-type binding is preserved: this does NOT introduce an
    /// `IconButton` type or an `icon_button()` free fn.
    ///
    /// Takes `impl Into<openapp_paint::Icon>`, so a bundled glyph goes in
    /// directly — `button("Refresh").icon(OpenIcon::Refresh)` (via
    /// `openapp_icons`' `From<OpenIcon>`) — as does any owned `Icon`.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(ButtonIcon::Fixed(icon.into()));
        self
    }

    /// A disclosure chevron as the button's icon: `expanded` is read where the
    /// icon paints (a tracked read, so a change repaints the glyph). Collapsed
    /// points toward the inline end (right in a left-to-right window, left in a
    /// right-to-left one); expanded points down. The crate's hierarchical
    /// collections (TreeGrid) use it for their row toggles.
    pub(crate) fn disclosure_icon(mut self, expanded: impl Fn() -> bool + 'static) -> Self {
        use openapp_icons::OpenIcon;
        self.icon = Some(ButtonIcon::Disclosure {
            expanded: std::rc::Rc::new(expanded),
            collapsed_ltr: OpenIcon::ChevronRight.into(),
            collapsed_rtl: OpenIcon::ChevronLeft.into(),
            open: OpenIcon::ChevronDown.into(),
        });
        self
    }

    /// Choose which side of the label the
    /// [icon](Self::icon) paints on — [`IconPosition::Leading`] (default,
    /// before the label in reading order) or [`IconPosition::Trailing`]
    /// (after it); both follow the window's layout direction.
    /// Only takes effect when an icon has been set via
    /// [`Self::icon`]; on a label-only button it is inert. Consuming-self
    /// builder, mirroring [`Self::variant`].
    pub fn icon_position(mut self, pos: IconPosition) -> Self {
        self.icon_position = pos;
        self
    }

    /// **Button-center amendment.** Align the icon+label group within the
    /// button's content box (the bounds minus the size-adjusted padding).
    ///
    /// Default (no call): [`Alignment::Center`] ⇒ the label — and, when set,
    /// the [leading/trailing icon](Self::icon) — is centered BOTH horizontally
    /// and vertically. Pass a physical cardinal (`TopLeft` … `BottomRight`) to
    /// anchor the label group to that corner/edge instead — e.g.
    /// `.label_align(Alignment::CenterLeft)` for a left-flush toolbar button.
    /// The 6 logical `Start*` / `End*` variants anchor at the reading start /
    /// end of the content box: `StartCenter` is the left edge in a
    /// left-to-right window and the right edge in a right-to-left one.
    /// Overrides the label's horizontal AND vertical anchor together.
    /// Consuming-self builder, mirroring [`Self::variant`].
    pub fn label_align(mut self, align: Alignment) -> Self {
        self.label_align = align;
        self
    }

    /// The button HOLDS these labels too: its intrinsic width is
    /// the widest of its own label and `labels` (the label paints at its
    /// [alignment](Self::label_align) inside), so a label that follows state —
    /// the Wizard's Next, then Finish on the last page — never resizes the
    /// button or the row it sits in. The Wizard overlays its pages for the
    /// same reason. Crate-internal: the Wizard's primary is its one reader.
    pub(crate) fn holds_labels(mut self, labels: Vec<MaybeSignal<String>>) -> Self {
        self.held_labels = labels;
        self
    }

    /// Select the presentational size scale —
    /// [`ControlSize::Small`] / [`ControlSize::Medium`] (default) /
    /// [`ControlSize::Large`]. A larger size means larger
    /// padding around the label AND a larger shaped font, so the laid-out
    /// control (and its painted label origin) grow for the SAME label. The size
    /// is read in BOTH the size door (`Widget::measure_context`: the intrinsic
    /// box + the shaped font) and [`Renderable::paint`] (the `label_origin` padding offset), so
    /// the reserved slack and the painted layout never drift.
    ///
    /// Default (no call): [`ControlSize::Medium`] ⇒ the historical `+12/+6` box +
    /// `1.0` font-scale. Consuming-self builder,
    /// mirroring [`Self::variant`].
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    /// Attach a keyboard accelerator.
    /// The stored [`openapp_platform::Shortcut`] (a
    /// `{ modifiers, key }` pair) has two self-managed effects:
    ///
    /// - **Local dispatch:** a matching non-repeat [`UiEvent::KeyDown`] routed to
    ///   this button through [`Widget::handle`] fires the registered
    ///   [`Self::clicked`] closure (the SAME closure the `MouseUp` click arm
    ///   fires); a non-matching `KeyDown` (or any `KeyDown` when no shortcut is
    ///   set) is ignored. A disabled / loading button fires no accelerator
    ///   (matching the click gate).
    /// - **GLOBAL dispatch (Cmd/Ctrl chords only, as menu shortcuts).** A
    ///   `KeyDown` is only *routed* to a widget when it is focused (or on the
    ///   focused ancestor chain) — an UNFOCUSED button would never receive its
    ///   chord, so the local arm alone would leave `.shortcut(⌘S)` decorative in
    ///   a real tree. So when the shortcut is an ACCELERATOR-class chord
    ///   (`cmd` or `ctrl`), [`Widget::register_children`] (fired once at
    ///   arena-insert time, after the full builder chain) registers it as an
    ///   app action ([`openapp_platform_services::ActionDef`]) so the runtime's
    ///   global shortcut dispatcher fires `clicked` for the chord dispatched
    ///   ANYWHERE in the window (re-checking the disabled / loading gate at fire
    ///   time). The registration is dropped when the button leaves the arena.
    ///   A side effect of riding the action registry (its "define once, project
    ///   everywhere" contract): the button's action also appears as a row in an
    ///   `action_palette` projection, titled with the button's label. The
    ///   action belongs to the button's window, so it obeys the registry's one
    ///   rule for a window: one chord, one command. A second mounted button
    ///   with the same accelerator chord in the same window, or a
    ///   window-owned action on that chord, is an accelerator collision and
    ///   panics in a debug build when the second one registers. Give the two
    ///   controls different chords, or register the command once and build
    ///   each control with [`action_button`]. **Plain-key**
    ///   shortcuts (no cmd/ctrl — mnemonics) are NOT registered globally and
    ///   stay purely local focused-`KeyDown` accelerators.
    /// - **Hint:** [`Renderable::paint`] draws the `shortcut.to_string()` glyph
    ///   string (e.g. `⌘S`) as a right-aligned hint paragraph (the menu-renderer
    ///   idiom), and the accelerator folds into the AT node so a keyboard user
    ///   can discover it.
    ///
    /// Default (no call): `None` ⇒ no dispatch arm, no registration, no hint —
    /// nothing changes. Consuming-self
    /// builder, mirroring [`Self::variant`].
    pub fn shortcut(mut self, shortcut: openapp_platform::Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Style the shortcut hint — a [`LabelStyle`](openapp_widget::LabelStyle)
    /// part: its ink (unset: the muted ink on the button's ground) and its type
    /// size (unset or invalid: the Small step), independently of the main label
    /// and [`ControlSize`]. The size is read by the button's measure AND paint.
    pub fn shortcut_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.shortcut_style = style;
        self
    }

    /// Attach tooltip text to this button, declared at mount through
    /// `MountCtx::tooltip` (the one tooltip door). The framework
    /// selects it using prepared physical hover, independently of painting.
    /// Mount a [`crate::TooltipOverlay`] in the button's window to render the
    /// bubble after its dwell delay: `WidgetApp::with_detached` for the app's
    /// own window, `WidgetApp::with_per_window_detached` for every window
    /// opened later. Empty text publishes no target.
    /// Accepts a static text or a signal: a live language change
    /// re-words the bubble.
    pub fn tooltip(mut self, text: impl Into<MaybeSignal<String>>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Fire [`Self::clicked`] — the SINGLE click path shared by the
    /// `MouseUp` arm and the `.shortcut()` `KeyDown` accelerator arm in
    /// [`Widget::handle`], so a keyboard accelerator fires exactly the same
    /// event a pointer click does.
    ///
    /// **Panic recovery moved to the flush boundary.** No user code runs
    /// here any more: the subscriber runs in the effect phase of the next
    /// `SignalRuntime::flush`, so this method needs no `catch_unwind` of its
    /// own. The "user-supplied handler panics must not hard-crash the
    /// framework" contract is honoured by the
    /// widget runtime's effect-panic recovery boundary —
    /// `Runtime::flush_for_guarded` in `crates/openapp-widget/src/runtime.rs`,
    /// the choke point every production flush goes through: it catches the
    /// unwind, `log::error!`s, emits ONE `signal::effect_panic` trace event
    /// (`panic_msg` + `origin` / `computation_id` / `event_id` — the
    /// delivering event's `id().as_u64()` replaces the old `widget_kind`),
    /// and keeps the frame alive. The signals crate itself keeps its own rule
    /// (a subscriber IS an effect; the panic propagates out of the flush).
    /// The dialog tier's DEFAULT ACTION seam: a handle that activates
    /// this button exactly as Return on it would (its `clicked` event), for a
    /// dialog whose unconsumed Return bubbled up to it. Honours the button's
    /// own `disabled` / `loading` inputs: an unavailable default does nothing.
    pub(crate) fn activation(&self) -> ButtonActivation {
        let (disabled, loading) = self.busy_composed();
        ButtonActivation {
            clicked: std::rc::Rc::clone(&self.clicked),
            action: self.action.clone(),
            link_target: self.link_target.clone(),
            disabled,
            loading,
            self_id: self.self_id.read_only(),
        }
    }

    /// Focus policy after pointer or routed keyboard activation. Keep is the
    /// default. Global shortcut/default-dialog event activation keeps its own
    /// focus policy. Targets use the runtime's mounted/enabled validation.
    pub fn activation_focus(
        mut self,
        focus: impl Into<MaybeSignal<openapp_widget::SubmitFocus>>,
    ) -> Self {
        self.activation_focus = focus.into();
        self
    }

    fn fire_on_click(&self, ctx: &mut EventCtx<'_>) {
        if self.disabled_now() || self.is_loading.peek() {
            return;
        }
        if self.action.as_ref().is_some_and(|action| !action.invoke()) {
            return;
        }
        ctx.apply_submit_focus(self.activation_focus.peek());
        // Owner ruling #1: the activation is an `Event<ClickEvent>` fire —
        // no user code runs inside dispatch any more (the E3 catch_unwind wrap
        // around the old closure is gone with the closure; a subscriber panic
        // follows the effect panic policy at the flush, ARCH §14.2).
        // P1.6.4: `ClickEvent` is `#[non_exhaustive]`; construct via `Default`.
        fire_click(&self.clicked, self.link_target.as_ref());
    }

    fn shortcut_paragraph(
        &self,
        theme: &openapp_style::ComputedStyle,
        color: openapp_paint::Color,
        direction: openapp_geo::LayoutDirection,
    ) -> Option<LaidOutParagraph> {
        self.displayed_shortcut().as_ref().map(|shortcut| {
            crate::typography::paragraph(
                theme,
                direction,
                &shortcut.to_string(),
                self.shortcut_font(theme),
                color,
            )
        })
    }

    /// The shortcut hint's size, for a caller that measures.
    fn shortcut_size(&self, theme: &openapp_style::ComputedStyle) -> Option<Size> {
        self.displayed_shortcut().as_ref().map(|shortcut| {
            crate::typography::label_size(theme, &shortcut.to_string(), self.shortcut_font(theme))
        })
    }

    fn shortcut_font(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        crate::typography::part_font_size(theme, theme.type_scale.small, |step| {
            self.shortcut_style
                .resolve_font_size(step, &theme.type_scale)
        })
    }

    /// **Intrinsic-SSOT.** The ONE formula for this button's intrinsic box —
    /// the shaped label plus EVERY width reservation `paint` will spend:
    ///
    /// - the icon box + gap when an icon is set,
    /// - the right-aligned shortcut hint + gap when a shortcut is set
    ///   (via the [`Self::shortcut_paragraph`] SSOT),
    /// - the [`ControlSize`] padding box + font scale,
    ///
    /// with the `font_size * line_height` floor guarding a zero-glyph
    /// paragraph. Called by BOTH size paths: `Renderable::layout` (which
    /// already shaped the label for its paint cache and passes that
    /// `shaped_label` — no second shaping, the Pitfall-3/7 constraint) and
    /// `Widget::intrinsic_size` (which passes `None` and shapes here; the
    /// default `Widget::measure_context` derives the connected tree's
    /// measure closure from it). Before this method existed the two paths
    /// carried two formulas, and all three reservations above were missing
    /// from the connected one — an icon-only `.shortcut()` toolbar button
    /// committed 24 px and painted its hint at x = −23.4, outside the
    /// button (`harden_button_intrinsic_connected_parity` pins the class).
    ///
    /// `shaped_label`, when `Some`, MUST be the label shaped at this
    /// button's SCALED font (`theme.font_size * font_scale`) — exactly what
    /// `Renderable::layout` shapes for the cache.
    fn intrinsic_box(
        &self,
        theme: &openapp_style::ComputedStyle,
        shaped_label: Option<Size>,
    ) -> Size {
        let font_size = crate::typography::font_size(theme, theme.type_scale.body, None)
            * self.size.font_scale();
        let label_size = shaped_label
            .unwrap_or_else(|| crate::typography::label_size(theme, &self.label.get(), font_size));
        let held_width = self
            .held_labels
            .iter()
            .fold(label_size.width, |width, held| {
                width.max(crate::typography::label_size(theme, &held.get(), font_size).width)
            });
        let hint_size = self.shortcut_size(theme);
        let geometry = crate::button_content::ContentGeometry::new(
            label_size.width,
            held_width,
            if self.icon.is_some() {
                button_icon_box(font_size)
            } else {
                0.0
            },
            hint_size.map(|size| size.width),
            icon_label_gap(theme),
        );
        button_content_insets(&self.slots, self.size, theme).expand(Size {
            width: geometry.intrinsic_width(),
            height: label_size
                .height
                .max(font_size * theme.line_height)
                .max(hint_size.map_or(0.0, |size| size.height)),
        })
    }
}

/// `Button` adopts the shared
/// [`Styleable`] surface — `.style()` / `.hover_style()` / `.focus_style()` /
/// `.active_style()` / `.disabled_style()` write the widget's one
/// [`StyleSlots`] carrier (the deleted per-widget inherent builders'
/// successor). Two accessors; the five consuming builders default from the
/// trait.
impl Styleable for Button {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        button_supports(target)
    }
}

/// The style targets a push button honours: its fill, padding, corner radius
/// and focus ring, in every pseudo-state. It paints no border band and no
/// shadow, and it has no persistent ON state — a push button is never
/// "selected", so `.selected_style(..)` is rejected here and accepted on
/// [`ToggleButton`].
fn button_supports(target: StyleTarget) -> bool {
    !matches!(
        target,
        StyleTarget::Border | StyleTarget::Shadow | StyleTarget::Selected
    )
}

/// [`ToggleButton`]'s targets: a push button's, PLUS the persistent ON state
/// its latch is (`.selected_style(..)`, the retired `latched_style`).
fn toggle_button_supports(target: StyleTarget) -> bool {
    button_supports(target) || target == StyleTarget::Selected
}

/// Does an incoming `KeyDown`'s `(modifiers, key)`
/// match a stored [`openapp_platform::Shortcut`]?
///
/// The `key` is compared exactly. Modifiers are compared on the
/// **accelerator-normalized** command bit (`cmd || accelerator`) so a portable
/// `Modifiers::ACCELERATOR`-built shortcut matches a real `⌘`-translated event
/// (`translate_modifiers` maps a held ⌘ to BOTH `cmd` AND `accelerator`,
/// `shortcut.rs:82-90`), while `shift` / `ctrl` / `alt` are compared exactly.
/// This is a robustness nicety; the witness's exact
/// `CMD == CMD` path is matched by it directly (both sides set `cmd`, neither
/// sets `accelerator`, so the command bit and the exact bits all agree).
// `pub(crate)`: shared with `command_palette.rs`'s §30
// `shortcut_palette` KeyDown arm — ONE accelerator-normalization
// discipline for every stored-Shortcut consumer in this crate.
pub(crate) fn shortcut_matches(
    sc: &openapp_platform::Shortcut,
    modifiers: &openapp_platform::Modifiers,
    key: &openapp_platform::Key,
) -> bool {
    sc.matches(
        key,
        *modifiers,
        openapp_geo::Platform::current(),
        openapp_platform::ModifierMatch::Exact,
    )
}

/// Shorthand free fn — equivalent to [`Button::new`].
pub fn button(label: impl Into<MaybeSignal<String>>) -> Button {
    Button::new(label)
}

// ════════════════════════════════════════════════════════════════════════════
// ToggleButton — Phase 4.6 (P4.6.1)
// ════════════════════════════════════════════════════════════════════════════

/// A latching on/off button — a [`Button`] that
/// *"remains 'on' or 'off' after click"*. Unlike
/// [`Button`] (whose pressed visual is momentary), `ToggleButton`'s
/// on/off bit persists between activations; the "on" state is rendered as
/// the pressed/selected pseudo-state of the selected [`ButtonVariant`]
/// palette.
///
/// # State model
///
/// The latching bit lives in a [`SignalBinding<bool>`],
/// **not** in a widget field — all three trait methods take `&self` and
/// state lives in signals. ONE binding mode: the caller passes its own
/// `Signal<bool>` to [`Self::new`] / [`toggle_button`]; that signal IS the
/// source of truth. `paint()` reads it (auto-subscribing through the
/// read-tracking model) and `handle()` writes `!current` back to it, so an
/// external reader of the same signal observes the flip.
///
/// Paint invalidation flows through the signal write itself
/// (a handler that writes a
/// `Signal` enqueues on `SignalRuntime`'s dirty queue; there is no
/// explicit repaint call); there is no `Cell<T>` + repaint pattern.
///
/// # Interaction
///
/// - **Pointer.** A primary-button click inside the widget bounds toggles
///   the state (`!current`) — the post-toggle boolean is written to the bound
///   Signal, which is the ONLY change channel (observe the Signal with an
///   `effect`).
/// - **Keyboard.** The widget is focusable
///   ([`Widget::is_focusable`] returns `true`) and Space / Return
///   activate it (toggle = Signal write) — the same activation
///   contract [`Button`] implements.
///
/// # Construct
///
/// Via [`toggle_button`] (free-fn shorthand) or [`ToggleButton::new`]:
///
/// ```ignore
/// use openapp_widgets::{toggle_button, ToggleButton, ButtonVariant};
/// use openapp_signals::Signal;
///
/// // The app owns the bit; the button reads and writes it.
/// let bold = Signal::new(false);
/// let btn = toggle_button("Bold", bold.clone()).variant(ButtonVariant::Toolbar);
/// let italic = ToggleButton::new("Italic", Signal::new(false));
/// ```
pub struct ToggleButton {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    // ── Immutable config — set in `ToggleButton::new()`, never changed. ──
    /// Reactive label text (`impl Into<MaybeSignal<String>>`).
    label: MaybeSignal<String>,

    /// The latching on/off bit. State lives in a
    /// `Signal<bool>`, NOT a `bool`/`Cell<bool>` widget field: the
    /// caller's signal, passed to [`Self::new`].
    state: ToggleState,

    /// Selected visual variant. Default [`ButtonVariant::Primary`]. The
    /// variant selects the base palette via the per-paint cross-product
    /// lookup (mirroring [`Button`]'s palette cascade); the "on"
    /// state renders as that palette's pressed/selected overlay.
    variant: ButtonVariant,

    /// Reactive disabled
    /// flag, mirroring [`Button::is_disabled`] (`MaybeSignal<bool>`, default
    /// `Static(false)`). Bound via [`Self::disabled`].
    ///
    /// Consumed by all three disabled paths: paint (through the runtime's
    /// DISABLED bit → the 0.4 opacity wash),
    /// the handle-time gate (`if self.disabled_now() { return
    /// EventResult::Ignored; }` at the top of
    /// `<ToggleButton as Widget>::handle`), and the AxState carry
    /// (`disabled: self.disabled_now()` in [`Widget::accessibility`]).
    is_disabled: MaybeSignal<bool>,

    /// Per-paint paragraph cache (mirrors [`Button::cached_label`]).
    /// `RefCell` per the framework's interior-mutability discipline
    /// `paint` is `&self`.
    cached_label: crate::typography::LabelCache,

    /// Optional LEADING glyph painted
    /// before the label in reading order, mirroring [`Button::icon`] (default
    /// [`IconPosition::Leading`] — ToggleButton ships leading-only). Default
    /// `None` ⇒ label-only (both the paint arm
    /// and the intrinsic-width reservation are fully short-circuited when
    /// `None`). Set via [`Self::icon`]. Holds the [`openapp_paint::Icon`]
    /// resource by value (Debug-not-Clone — it carries a retained `usvg::Tree`
    /// + per-`(size, scale_factor, tint)` raster cache), read through its
    /// `&self` rasterize entry in `paint`. Mirrors [`Button::icon`]
    /// (button.rs:363).
    icon: Option<openapp_paint::Icon>,

    // ── Button-center amendment — label alignment within the content box. ──
    /// Alignment of the icon+label group within the content box (bounds minus
    /// padding). Default [`Alignment::Center`] ⇒ the label (and, when present,
    /// the leading icon) is centered BOTH horizontally and vertically. Set via
    /// [`ToggleButton::label_align`]. Physical cardinals anchor exactly; the
    /// logical `Start*` / `End*` variants follow the layout direction. Mirrors
    /// [`Button::label_align`].
    label_align: Alignment,

    // ── G8 (UI-parity) — user styling overrides. `with_theme` C3 (SPEC §Q9)
    //    folded the five `Style` fields + the `theme_default_styles` gate into
    //    ONE `StyleSlots` carrier (base/hover/focus/active/disabled) plus the
    //    domain-named `latched_style` engaged extra. Empty slots fall each unset
    //    state back to the live per-variant frame palette at paint time — so a
    //    toggle overriding only `base` keeps a scope/theme-coherent
    //    hover/focus/disabled, and an unset slot follows the resolved theme
    //    instead of a stale light seed (the B7 dark-mode fix). ──
    /// The `Option<Style>`-per-pseudo-state carrier (base/hover/focus/active/
    /// disabled) — a `None` slot falls back to the frame palette
    /// (`button_palette_for(ctx, self.variant)`), a `Some(_)` slot REPLACES it
    /// for that state. Written by the [`Styleable`] builders.
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach (see [`Button`]'s field).
    effects: openapp_widget::SurfacePaintState,
}

impl ToggleButton {
    fn disabled_now(&self) -> bool {
        self.is_disabled.get()
            || matches!(&self.state, ToggleState::Action(action) if action.disabled() || action.handle.definition().is_none_or(|def| def.checked_when.is_none()))
    }
    /// Construct a toggle button with the given label, bound to the app's
    /// latching bit `value`. The supplied signal is the source of truth:
    /// `paint()` reads it and a user activation writes `!current` back to it.
    /// The button mints no cell of its own.
    pub fn new(
        label: impl Into<MaybeSignal<String>>,
        value: impl Into<SignalBinding<bool>>,
    ) -> Self {
        let value: SignalBinding<bool> = value.into();
        Self::with_state(label, ToggleState::Value(value))
    }

    fn with_state(label: impl Into<MaybeSignal<String>>, value: ToggleState) -> Self {
        // `with_theme` C3 (SPEC §Q9 / B2 / B4): the constructor no longer seeds
        // the style slots from `ButtonTheme::primary_light()`. The slots start
        // EMPTY (all `None`) and paint falls each unset slot back to the live
        // per-variant frame palette — so a toggle overriding only `base` keeps a
        // scope/theme-coherent hover/focus/disabled and an unset slot follows
        // the resolved theme (the B7 dark-mode fix). The engaged `latched_style`
        // defaults to `None`: an ON toggle then falls its engaged overlay back
        // to the frame palette's `:active` overlay ([AMEND-2]), the SAME overlay
        // the pre-G8 theme-default path rendered the latch as.
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            label: label.into(),
            state: value,
            variant: ButtonVariant::Primary,
            // Phase 4.12 — enabled by default (mirrors Button).
            is_disabled: MaybeSignal::value(false),
            cached_label: crate::typography::LabelCache::default(),
            // Phase 6.2 icon-sweep (card p62-08) — no leading glyph by default;
            // `None` short-circuits the paint arm + intrinsic reservation so a
            // label-only ToggleButton is byte-identical to pre-icon-sweep.
            icon: None,
            // Button-center amendment — default `Center` ⇒ label centered H+V
            // within the content box. Flip via `ToggleButton::label_align(...)`.
            label_align: Alignment::Center,
            // GAPS G14 — no AT-name override by default; the label drives the
            // announced name (byte-identical to pre-G14). Set via
            // `ToggleButton::accessibility_label(..)`.
            // `with_theme` C3 — empty slots + no engaged override; unset states
            // fall back to the frame palette at paint time (SPEC §Q9).
            slots: StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
        }
    }

    /// The bound latching bit, read-only — a test observer: the app holds the
    /// signal it passed in (the NumberField precedent).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn value_signal(&self) -> ReadSignal<bool> {
        self.state.read_only()
    }

    /// Set a LEADING glyph painted
    /// before the label in reading order (left of it in a left-to-right
    /// window, right of it in a right-to-left one), mirroring
    /// [`Button::icon`]. ToggleButton ships leading-only (no `icon_position`
    /// builder; [`Button`] is the only Leading/Trailing surface). Takes the [`openapp_paint::Icon`] resource by value (it is
    /// Debug-not-Clone — it owns its `usvg::Tree` + raster cache). Pre-tint the
    /// glyph via the resource's own `.tint(Color)` before passing it for a
    /// themed monochrome icon.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// **Button-center amendment.** Align the icon+label group within the
    /// content box (bounds minus padding). Default [`Alignment::Center`] ⇒ the
    /// label (and, when set, the leading icon) is centered BOTH horizontally
    /// and vertically. Pass a physical cardinal to anchor the group elsewhere;
    /// the logical `Start*` / `End*` variants anchor at the reading start / end
    /// (they mirror in a right-to-left window). Mirrors
    /// [`Button::label_align`]. Consuming-self builder.
    pub fn label_align(mut self, align: Alignment) -> Self {
        self.label_align = align;
        self
    }

    /// Select the visual variant — `Primary` (default), `Secondary`,
    /// `Destructive`, or `Toolbar`. The variant drives the per-paint
    /// palette cross-product (mirroring [`Button::variant`]); the
    /// "on" latch renders as the variant palette's pressed/selected
    /// overlay.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    // `with_theme` C3 (SPEC §Q9 / B3): the inherent `style` / `hover_style` /
    // `active_style` builders are DELETED — superseded by the shared
    // [`Styleable`] trait (`impl Styleable for ToggleButton` below). Setting a
    // slot writes `Some(_)` into [`Self::slots`]; an unset slot falls back to
    // the frame palette at paint time. `focus_style` / `disabled_style` (no
    // public builder pre-C3) are now inert-by-default `Styleable` slots too.

    /// Disable the toggle
    /// — a disabled ToggleButton renders dimmed (the 0.4 opacity wash from
    /// the variant's `disabled` style), IGNORES pointer click + Space/Return
    /// (the latch `Signal<bool>` stays put), and
    /// publishes `AxState.disabled == true` so AT announces it "unavailable".
    ///
    /// Default `MaybeSignal::value(false)`. Pass any `bool`, `Signal<bool>`,
    /// or `MaybeSignal<bool>` (via `From` impls). Mirrors [`Button::disabled`]
    /// and the Checkbox/Switch siblings: paint poll + handle gate + AxState
    /// carry all read this field's live `.get()` value.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Internal: perform one activation — flip the latching bit (the Signal
    /// write IS the change notification). Shared by the
    /// pointer (`MouseUp`) and keyboard (Space/Return `KeyDown`) arms of
    /// [`Widget::handle`].
    ///
    /// **Load-bearing.** Reverting the `self.state.set_if_changed(next)` write
    /// below drives the controlled-binding (AC#4) + uncontrolled-default
    /// (AC#5) behavioral tests RED — the signal flip is the real
    /// mechanism the tests assert.
    fn activate(&self) {
        if self.disabled_now() {
            return;
        }
        match &self.state {
            ToggleState::Value(value) => {
                value.set_if_changed(!value.peek());
            }
            ToggleState::Action(action) => {
                action.invoke();
            }
        }
    }

    /// **Intrinsic-SSOT** — ToggleButton's one intrinsic formula: the shaped
    /// label + the icon reservation (the EXACT `Button` mirror) in
    /// the Medium 6/12 padding box. Called by BOTH `Renderable::layout`
    /// (passing its cache-shaped `shaped_label`) and `Widget::intrinsic_size`
    /// (passing `None`), exactly like [`Button::intrinsic_box`] — see that
    /// method for the drift class this closes (pre-SSOT the measure path was
    /// label-only, so an icon toggle under-committed by `icon_box + gap` in
    /// every real tree).
    fn intrinsic_box(
        &self,
        theme: &openapp_style::ComputedStyle,
        shaped_label: Option<Size>,
    ) -> Size {
        let font_size = crate::typography::font_size(theme, theme.type_scale.body, None);
        let label_size = shaped_label
            .unwrap_or_else(|| crate::typography::label_size(theme, &self.label.get(), font_size));
        let geometry = crate::button_content::ContentGeometry::new(
            label_size.width,
            label_size.width,
            if self.icon.is_some() {
                button_icon_box(font_size)
            } else {
                0.0
            },
            None,
            icon_label_gap(theme),
        );
        button_content_insets(&self.slots, ControlSize::Medium, theme).expand(Size {
            width: geometry.intrinsic_width(),
            height: label_size.height.max(font_size * theme.line_height),
        })
    }
}

/// `ToggleButton` adopts the shared
/// [`Styleable`] surface — `.style()` / `.hover_style()` / `.focus_style()` /
/// `.active_style()` / `.disabled_style()` write the widget's one
/// [`StyleSlots`] carrier (the deleted inherent `style`/`hover_style`/
/// `active_style` builders' successor). The domain-named
/// `ToggleButton::latched_style` engaged builder survives alongside it.
impl Styleable for ToggleButton {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        toggle_button_supports(target)
    }
}

/// Shorthand free fn — equivalent to
/// [`ToggleButton::new`] (`toggle_button("Bold", on)`), shipped per the house free-fn
/// constructor convention alongside `ToggleButton::new` (every shipped
/// `openapp-widgets` widget ships a lowercase free fn next to
/// `Type::new`).
pub fn toggle_button(
    label: impl Into<MaybeSignal<String>>,
    value: impl Into<SignalBinding<bool>>,
) -> ToggleButton {
    let value: SignalBinding<bool> = value.into();
    ToggleButton::new(label, value)
}

impl Renderable for ToggleButton {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let (computed, fallback) =
            resolve_button_frame(ctx, &self.slots, self.variant, self.state.get());

        // Card `w3-03` — this body paints UNDIMMED: every state rung's opacity
        // (the disabled dim included) is the runtime's STATE layer, which
        // composites the whole node — fill, label, icon, caret — once
        // (`Widget::state_opacity`).
        paint_button_frame(
            ctx,
            bounds,
            &computed,
            &self.slots,
            &fallback,
            &self.effects,
            |ctx| {
                // Paint the label paragraph (signature-cached, mirroring
                // Button::paint). Subscribing to the label signal keeps the
                // widget re-painted on reactive label changes.
                let label_text = self.label.get();
                let font_size = computed.font_size;
                let color = computed.ink(ctx.app_theme());
                // Button-center amendment — the content box (ToggleButton has no
                // size lever, so the box is the raw cascaded padding; the Phase 6.4
                // size DELTA is a constant 0 here). `label_origin` is filled in
                // below once the cached paragraph's intrinsic size is known.
                let content = button_content_insets(&self.slots, ControlSize::Medium, &ctx.theme)
                    .content_rect(bounds);
                let (content_x, content_y) = (content.origin.x, content.origin.y);
                let (content_w, content_h) = (content.size.width, content.size.height);
                let mut label_origin = CommittedPoint::new(content_x, content_y);

                let paragraph = self.cached_label.paragraph(
                    &ctx.theme,
                    ctx.direction,
                    &label_text,
                    font_size,
                    color,
                );

                // Button-center amendment — anchor the icon+label GROUP within the
                // content box per `self.label_align` (default `Center` ⇒ H+V
                // centered). Mirror of `Button::paint`'s group anchoring (leading
                // icon only — ToggleButton ships no `Trailing`). For a hug-fit
                // no-icon toggle `content_w == ls.width`, so `label_origin.x ==
                // content_x` (horizontally byte-identical to the legacy padding-box
                // origin); the label drops by `(content_h - ls.height) * ay`
                // vertically (the intended centering).
                let ls = paragraph.intrinsic_size();
                let (ax, ay) = label_align_anchors(self.label_align, ctx.direction);
                let has_icon = self.icon.is_some();
                // Reserve the icon↔label GAP only when there is actually a label to
                // separate from. For an icon-ONLY toggle (`label == ""` ⇒
                // `ls.width == 0`) the gap would widen the centered group by
                // `icon_label_gap`, landing the lone glyph `GAP/2` off-center toward
                // the (nonexistent) label. Gating it keeps the labelled path
                // byte-identical while centering the glyph-only case.
                let geometry = crate::button_content::ContentGeometry::new(
                    ls.width,
                    ls.width,
                    if has_icon {
                        button_icon_box(font_size)
                    } else {
                        0.0
                    },
                    None,
                    icon_label_gap(&ctx.theme),
                );
                let label_gap = geometry.gap;
                let group_left = geometry.left(content_x, content_w, ax, ctx.direction.is_rtl());
                // The label's CAP BAND takes the anchor, not its line box: a
                // capital-only label centred by the box rides high by half the
                // font's descent.
                label_origin.y = paragraph
                    .origin_in(
                        content,
                        TextBox::CapBand,
                        label_band_anchor(self.label_align),
                    )
                    .y;
                // No-icon default: the label IS the group, flush to `group_left`.
                label_origin.x = group_left;

                // Phase 6.2 icon-sweep (card p62-08) — leading icon arm. When an
                // icon is set, place the glyph at the group's reading-start edge and
                // move the label past it by `icon_box + gap` (the SAME reservation
                // `layout` added to the intrinsic width). When `None`, this whole arm
                // is skipped and the label paints at the anchored `group_left`. The
                // icon draws INSIDE the node's state layer (card `w3-03`) so it dims
                // as one unit with the background + label (p58-06). Mirror of
                // `Button::icon`'s Leading arm.
                if let Some(icon) = self.icon.as_ref() {
                    let icon_box = button_icon_box(font_size);
                    // Vertically anchor the icon box against the content height with
                    // the SAME `ay` as the label (default `ay == 0.5` reproduces the
                    // historical `(content_h - icon_box) / 2.0` vertical center).
                    let icon_y = content_y + (content_h - icon_box).max(0.0) * ay;
                    // The icon leads the label in reading order: left of it in a
                    // left-to-right window, right of it in a right-to-left one.
                    let icon_x = if crate::mirror::start_is_left(ctx.direction) {
                        label_origin.x = group_left + icon_box + label_gap;
                        group_left
                    } else {
                        label_origin.x = group_left;
                        group_left + ls.width + label_gap
                    };
                    let dest = CommittedRect {
                        origin: CommittedPoint::new(icon_x, icon_y),
                        size: Size {
                            width: icon_box,
                            height: icon_box,
                        },
                    };
                    // Rasterize through the resource's per-(size, scale_factor, tint)
                    // cache at the resolved logical box + `ctx.scale_factor` and blit
                    // via the EXISTING `Painter::draw_image` — ToggleButton learns
                    // nothing about SVG/Skia (the walker lives in openapp-paint). A
                    // degenerate raster (`None`) is a no-op paint.
                    if let Some(image) = icon.rasterized_image_or_tinted(
                        icon_box,
                        icon_box,
                        ctx.scale_factor,
                        openapp_paint::IconInk::inherited(color),
                    ) {
                        ctx.painter.draw_image(&image, dest);
                    }
                }

                ctx.painter
                    .draw_paragraph_cached(Arc::clone(&paragraph), label_origin);
            },
        );
    }
}

impl openapp_widget::Sizable for ToggleButton {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for ToggleButton {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for ToggleButton {
    fn accessibility_name_suffix(&self) -> Option<String> {
        match &self.state {
            ToggleState::Action(action) => action
                .handle
                .definition()
                .and_then(|def| def.shortcut.map(|s| s.to_string())),
            ToggleState::Value(_) => None,
        }
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if let ToggleState::Action(action) = &self.state {
            action.mount(arena);
        }
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                self.activate();
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::button_slots(theme, self.variant),
            // The LATCH is this widget's persistent ON state (`selected`).
            crate::pseudo_state_paint::selected_states(state, self.state.get()),
        )
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    /// focus-outline — the ring outside the bounds (armed + last painted).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        crate::control_activation::dispatch(
            e,
            self.disabled_now(),
            ctx.press_released_outside(),
            crate::control_activation::ActivationKeys::SpaceEnter,
            || self.activate(),
        )
        .unwrap_or(EventResult::Ignored)
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ToggleButton"
    }

    /// **Intrinsic-SSOT.**
    /// Mirrors [`Button`]'s posture: declare `Self::intrinsic_box` and let
    /// the default `Widget::measure_context` derive the connected tree's
    /// measure closure — the deleted label-only override dropped the icon
    /// reservation from every real tree
    /// (`harden_button_intrinsic_connected_parity`).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let font = crate::typography::font_size(theme, theme.type_scale.body, None);
        let paragraph = crate::typography::shared_paragraph(
            theme,
            ctx.direction(),
            &self.label.get(),
            font,
            crate::typography::MEASURE_INK,
        );
        let preferred = self.intrinsic_box(
            theme,
            Some(openapp_paint::Paragraph::intrinsic_size(&*paragraph)),
        );
        let insets = button_content_insets(&self.slots, ControlSize::Medium, theme);
        let anchor = label_band_anchor(self.label_align);
        Some(crate::button_content::measure_label(
            paragraph, preferred, insets, anchor,
        ))
    }

    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// AccessKit accessibility node. A `ToggleButton`
    /// is, in AccessKit terms, *a button with a pressed/checked state*: it
    /// publishes `AxRole::Button` with the latch exposed as the
    /// `checked`/toggled value (`AxState.checked = Some(self.state)`) so
    /// AT announces on/off. The checked value tracks the state signal so
    /// AT re-reads the latch as it flips.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Non-subscribing read (`peek`) for the AT-publish step — the
        // paint-side `state.get()` already registers the repaint edge;
        // the framework's accessibility_dirty propagation republishes the
        // node when the latch flips. Mirrors Button::accessibility's
        // `is_disabled.peek()` rationale.
        let state = openapp_widget::AxState::default()
            .with_checked(Some(self.state.peek().into()))
            // P4.12 a11y carry — publish the live disabled flag so AT
            // announces a `.disabled(true)` toggle as "unavailable"
            // (ax_node_to_accesskit → set_disabled, openapp-a11y/src/lib.rs).
            // `.get()` (NOT `.peek()` — MaybeSignal has no peek), mirroring
            // Checkbox checkbox.rs:612 / Switch switch.rs:623.
            .with_disabled(self.disabled_now());
        // The one name order of Button, ToggleButton and Chip:
        //   1. explicit `.accessibility_label(..)` override (always wins — a
        //      chevron glyph that means "Next page" is named at the call site);
        //   2. the visible text label (name-from-content);
        //   3. an in-house icon's baked-in name (`OpenIcon::accessible_name`,
        //      threaded onto the resource by `owned_icon`) — so an icon-only
        //      toggle names itself with no `.accessibility_label` call;
        //   4. the (possibly empty) label.
        // A raw user SVG icon carries no `semantic_name`, so it falls through to
        // (4) and still needs an explicit label (opaque, like `<svg>` on web).
        // The label read stays subscribing so a reactive label republishes.
        let label = self.label.get();
        let label_name = (!label.is_empty()).then(|| label.clone());
        let icon_name = self
            .icon
            .as_ref()
            .and_then(|i| i.semantic_name())
            .map(str::to_owned);
        let name = label_name.or(icon_name).or(Some(label));
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(name)
                .with_state(state),
        )
    }
}

impl Renderable for Button {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let ButtonPaintStyle {
            computed,
            fallback,
            is_loading,
        } = self.paint_style(ctx);

        // Card `w3-03` — this body paints UNDIMMED: every state rung's opacity
        // (the disabled dim included) is the runtime's STATE layer, which
        // composites the whole node — fill, label, icon, caret — once
        // (`Widget::state_opacity`).
        //
        // Paint background — through THE resolved-surface sequence (card
        // `w3-13`): shadow, fill, the state wash over it, then the border.
        // The fill resolves against the painting node's theme at that one
        // door (`role-valued-colors`).
        paint_button_frame(
            ctx,
            bounds,
            &computed,
            &self.slots,
            &fallback,
            &self.effects,
            |ctx| {
                if is_loading {
                    self.paint_loading(ctx, bounds, &computed);
                } else {
                    self.paint_content(ctx, bounds, &computed);
                }
            },
        );
    }
}

/// Surface, host content and outline always paint in this order, within the
/// runtime's single opacity layer. Loading and latch state remain host-owned.
fn paint_button_frame(
    ctx: &mut PaintCtx<'_>,
    bounds: CommittedRect,
    computed: &openapp_style::ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    effects: &openapp_widget::SurfacePaintState,
    content: impl FnOnce(&mut PaintCtx<'_>),
) {
    openapp_widget::paint_resolved_surface(
        ctx,
        bounds,
        computed.corner_radius,
        &openapp_widget::ResolvedSurface::of(computed, ctx.app_theme()),
    );
    content(ctx);
    let armed = openapp_style::armed_outline_reach(slots, fallback);
    effects.paint_outline(
        ctx,
        bounds,
        computed.corner_radius,
        computed.outline(ctx.app_theme()),
        armed,
    );
}

/// Resolve the common push/toggle frame. Persistent selection remains a host input.
fn resolve_button_frame(
    ctx: &PaintCtx<'_>,
    slots: &StyleSlots<StyleProps>,
    variant: ButtonVariant,
    selected: bool,
) -> (openapp_style::ComputedStyle, StyleSlots) {
    let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
    let fallback = button_slots_for(ctx, variant);
    let computed = resolve_style_slots(
        &ctx.theme,
        slots,
        &fallback,
        AccessibilityPreferences::signal().get(),
        PseudoStates::new()
            .with_hover(psr.hovered())
            .with_focus(psr.focused())
            .with_focus_visible(psr.focus_ring())
            .with_active(psr.active())
            .with_disabled(psr.disabled())
            .with_pressed(psr.pressed())
            .with_selected(selected),
    );
    (computed, fallback)
}

/// The paint body's resolved cascade.
struct ButtonPaintStyle {
    /// The slot stack resolved for this paint's pseudo-states.
    computed: openapp_style::ComputedStyle,
    /// The variant's frame palette (the outline's armed reach reads it).
    fallback: StyleSlots,
    /// The `:loading` hook, read as a paint subscription.
    is_loading: bool,
}

/// The anchored icon+label group the icon arm places into.
#[derive(Clone, Copy)]
struct LabelGroup {
    /// The group's left edge after the horizontal anchor.
    left: f32,
    /// The icon↔label gap (0 for an icon-only button).
    gap: f32,
    /// The label paragraph's intrinsic width.
    label_width: f32,
    /// The vertical anchor the icon shares with the label.
    ay: f32,
}

// Card `w3-28a` — the layers `Renderable::paint` runs, in order.
impl Button {
    /// The paint body's cascade. OWNS the paint SUBSCRIPTIONS
    /// (the pseudo-state bits, `is_loading`, the accessibility prefs) and the
    /// ONE slot resolution every layer reads.
    fn paint_style(&self, ctx: &PaintCtx<'_>) -> ButtonPaintStyle {
        let is_loading = self.is_loading.get();
        let (computed, fallback) = resolve_button_frame(ctx, &self.slots, self.variant, false);
        ButtonPaintStyle {
            computed,
            fallback,
            is_loading,
        }
    }

    /// The `:loading` hook ("shows
    /// spinner, click disabled"). When loading, the label is REPLACED by
    /// a `ProgressSpinner` centered in the button bounds.
    /// The spinner is `drawn by` the ProgressSpinner primitive, not
    /// by Button itself — Button constructs one and paints it through the
    /// same `PaintCtx`/theme. The spinner color resolves from the
    /// cascaded `computed.color` (the theme-driven label foreground) so
    /// the controls-foundation "paint reads ctx.theme, no inline literal"
    /// contract holds. We leave the body early so
    /// the label paragraph below is skipped while loading (the focus
    /// ring after the body still paints).
    ///
    /// It OWNS the spinner draw that replaces the label, icon
    /// and hint while loading.
    fn paint_loading(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: CommittedRect,
        computed: &openapp_style::ComputedStyle,
    ) {
        // Diameter ≈ the cascaded font_size, centered in the button.
        let diameter = computed.font_size.max(2.0);
        // Card `w3-03`: the track is the rule of the BUTTON's ground
        // (a spinner's stock track is the page's rule), as the
        // shortcut hint is the muted ink of that ground.
        let ground = openapp_style::defaults::button_ground(self.variant);
        let spinner = crate::ProgressSpinner::new()
            .size(diameter)
            .arc_style(openapp_widget::RingStyle::new().color(computed.ink(ctx.app_theme())))
            .track_style(
                openapp_widget::RingStyle::new()
                    .color(openapp_style::defaults::rule_on(ctx.app_theme(), ground)),
            );
        <crate::ProgressSpinner as Renderable>::paint(&spinner, ctx, bounds);
    }

    /// The label, its icon and the shortcut hint, anchored as
    /// one group in the content box. OWNS the paint SUBSCRIPTION on the label
    /// (`self.label`), the `cached_label` write (rebuilt only on a signature
    /// change) and the label draw, between the icon and the hint.
    fn paint_content(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: CommittedRect,
        computed: &openapp_style::ComputedStyle,
    ) {
        // SA32: Paint the actual label paragraph. Pre-SA32 this body
        // hardcoded `LaidOutParagraph::new_empty()` and discarded the
        // label string into `_label_text` — the comment claimed real
        // shaping arrived in Phase 2, but Phase 2 shipped
        // `LaidOutParagraph::from_simple_string` and nobody updated
        // Button. Result: button labels were invisible since Phase 1.
        //
        // Mirrors `Text::build_paragraph` (the working fast path at
        // `crates/openapp-widgets/src/text.rs:275`); both now route
        // through the same `from_simple_string` constructor so the Skia
        // backend's shaped-glyph rasterization fires for both Text and
        // Button labels.
        //
        // Subscribing to the label signal via `self.label.get()` keeps
        // the button re-painted when reactive labels change.
        //
        // The cache (`self.cached_label`) keeps the
        // `phase1_counter_e2e` ship-gate's post-warmup RSS bound
        // satisfied: rebuilding a fresh `LaidOutParagraph` per paint
        // would inflate RSS by ~5 MB over 1000 paints (Skia retains
        // internal pool pages); the cache rebuild fires only on
        // (text, font_size, color) signature change, so steady-state
        // paint allocates nothing.
        let label_text = self.label.get();
        // Phase 6.4 (p64-16) — the size lever. `(h_pad, v_pad, font_scale)`
        // come from `self.size`; for `Medium` (the default) this is
        // `(12, 6, 1.0)`, so a no-`.size()` button is byte-identical.
        let size_font_scale = self.size.font_scale();
        // P3.7b — read `font_size` from `computed` (the post-M1
        // cascade output that ran through `cascade_with_accessibility`)
        // so the accessibility `text_scale` multiplier reaches the
        // rendered paragraph. Pre-P3.7b this read `ctx.theme.font_size`
        // — the upstream cascade's scaled value was correctly computed
        // but Button silently bypassed it for text shaping, leaving
        // `text_scale: 1.5` with NO visible effect (the structural
        // half of the AP#11 silent-failure smell the card closes).
        //
        // Phase 6.4 (p64-16): the size's `font_scale` ALSO multiplies the
        // shaped font here, EXACTLY as the `Renderable::layout` intrinsic
        // path scales it — so the painted glyphs match the resolved
        // intrinsic AND the signature-keyed cache (which keys on
        // `font_size_centipx`) stays coherent between layout and paint.
        // `Medium`'s `1.0` scale leaves `computed.font_size` unchanged.
        let font_size = computed.font_size * size_font_scale;
        let color = computed.ink(ctx.app_theme());
        // Button-center amendment — the CONTENT BOX. The historical
        // "label origin" was the padding-box top-left; the icon+label group
        // is now anchored WITHIN this content box per `self.label_align`
        // (default `Center`). The box is the cascaded padding shifted by the
        // Phase 6.4 (p64-16) size DELTA — the size's `(h_pad, v_pad)`
        // relative to `Medium`'s `(12, 6)` — so `Medium` adds ZERO (the
        // content box is byte-identical to a no-`.size()` button). All four
        // edges take the delta so the box stays centered in the grown bounds.
        let content =
            button_content_insets(&self.slots, self.size, &ctx.theme).content_rect(bounds);
        let (content_x, content_y) = (content.origin.x, content.origin.y);
        let content_w = content.size.width;
        // `label_origin` is FILLED IN below once the cached paragraph's
        // intrinsic size is known (the group width depends on the label
        // width + any icon). Kept `mut` so the icon arm can adjust the
        // label's x within the anchored group.
        let mut label_origin = CommittedPoint::new(content_x, content_y);

        let paragraph =
            self.cached_label
                .paragraph(&ctx.theme, ctx.direction, &label_text, font_size, color);

        // Button-center amendment — anchor the icon+label GROUP within the
        // content box per `self.label_align` (default `Center` ⇒ H+V
        // centered). The group is `[icon][gap][label]` treated as one unit
        // of width `group_w`; `group_left` is its left edge after applying
        // the horizontal anchor `ax` to the horizontal slack, and the
        // label's y applies the vertical anchor `ay` to the vertical slack.
        //
        // Byte-identical invariant: for a hug-fit `Medium` no-icon button
        // `content_w == ls.width`, so `(content_w - group_w) * ax == 0` and
        // `label_origin.x == content_x` (HORIZONTALLY unchanged vs the
        // legacy padding-box origin). Vertically the label drops by
        // `(content_h - ls.height) * ay` within the line-height floor — the
        // intended, more-correct centering.
        let ls = paragraph.intrinsic_size();
        let (ax, ay) = label_align_anchors(self.label_align, ctx.direction);
        let has_icon = self.icon.is_some();
        // Reserve the icon↔label GAP only when there is actually a label to
        // separate from. For an icon-ONLY button (`label == ""` ⇒
        // `ls.width == 0`) the gap would widen the centered group by
        // `icon_label_gap`, landing the lone glyph `GAP/2` off-center toward
        // the (nonexistent) label — a `Leading` glyph shifts left, a
        // `Trailing` glyph right. Gating it keeps the labelled path
        // byte-identical while centering the glyph-only case.
        // Button-center amendment — the shortcut hint (drawn RIGHT-aligned
        // to `bounds` below) occupies a reserved trailing slice of the
        // content box: `layout` grows the intrinsic width by
        // `button_shortcut_hint_width(sc) + icon_label_gap` (button.rs
        // ~1895) exactly parallel to the icon reservation. The icon+label
        // GROUP must anchor only within the region LEFT of that reservation
        // — otherwise a `Center` anchor pushes the label rightward into the
        // hint (AIRTIGHT #22's `hint.origin.x >= label.origin.x +
        // label.width` invariant). Subtract the same reservation from the
        // horizontal anchoring width so the group centers in the label
        // region and the hint keeps its trailing slack. Vertical anchoring
        // uses each paragraph's own metrics.
        // Card `w3-03`: the shortcut hint is THE secondary ink on the
        // BUTTON's ground (a Primary button's is `on_primary` at the muted
        // token) — it was the label ink @ 160.
        // Card `w3-21`: the `shortcut_style` part's ink overrides it.
        let hint_color = self.shortcut_style.resolve_color(
            openapp_style::defaults::muted_ink(
                ctx.app_theme(),
                openapp_style::defaults::button_ground(self.variant),
            ),
            ctx.app_theme(),
        );
        let hint_paragraph = self.shortcut_paragraph(&ctx.theme, hint_color, ctx.direction);
        let geometry = crate::button_content::ContentGeometry::new(
            ls.width,
            ls.width,
            if has_icon {
                button_icon_box(font_size)
            } else {
                0.0
            },
            hint_paragraph.as_ref().map(|p| p.intrinsic_size().width),
            icon_label_gap(&ctx.theme),
        );
        let label_gap = geometry.gap;
        let group_left = geometry.left(content_x, content_w, ax, ctx.direction.is_rtl());
        // The label's CAP BAND takes the anchor, not its line box: a
        // capital-only label centred by the box rides high by half the
        // font's descent.
        label_origin.y = paragraph
            .origin_in(
                content,
                TextBox::CapBand,
                label_band_anchor(self.label_align),
            )
            .y;
        // No-icon default: the label IS the group, flush to `group_left`.
        label_origin.x = group_left;

        let group = LabelGroup {
            left: group_left,
            gap: label_gap,
            label_width: ls.width,
            ay,
        };
        self.paint_icon(ctx, content, font_size, color, group, &mut label_origin);

        // P1.9.3 QW3: route through `draw_paragraph_cached` so the
        // per-window painter LRU also sees this Arc. Anti-pattern #8
        // closure: this is the second production caller of the new
        // trait method (Text::paint is the first), satisfying the
        // reachability discipline for QW3's API surface.
        ctx.painter
            .draw_paragraph_cached(Arc::clone(&paragraph), label_origin);

        self.paint_shortcut_hint(ctx, content, hint_paragraph.as_ref());
    }

    /// Icon arm. When an icon is set,
    /// place the glyph on the leading/trailing side of the label WITHIN
    /// the anchored group (both share `group_left`): `Leading` puts the
    /// icon at `group_left` and shifts the label right by
    /// `icon_box + gap`; `Trailing` keeps the label at `group_left` and
    /// puts the icon after the label (the SAME `icon_box + gap`
    /// reservation `layout` added to the intrinsic width, so the icon
    /// does not eat label space). When `None`, this whole arm is skipped
    /// and the label paints at the anchored `group_left`. The icon draws
    /// INSIDE the node's state layer so it dims as one
    /// unit with the background + label, and AFTER the
    /// `if is_loading { … return; }` short-circuit above so a loading
    /// button shows ONLY the spinner (no icon + spinner).
    ///
    /// It OWNS the icon draw and the label's x within the group
    /// (`label_origin.x`, moved past a leading icon).
    fn paint_icon(
        &self,
        ctx: &mut PaintCtx<'_>,
        content: CommittedRect,
        font_size: f32,
        color: openapp_paint::Color,
        group: LabelGroup,
        label_origin: &mut CommittedPoint,
    ) {
        let Some(icon) = self.icon.as_ref().map(|icon| icon.resolve(ctx.direction)) else {
            return;
        };
        let (content_y, content_h) = (content.origin.y, content.size.height);
        let LabelGroup {
            left: group_left,
            gap: label_gap,
            label_width,
            ay,
        } = group;
        let icon_box = button_icon_box(font_size);
        // Vertically anchor the icon box against the content height with
        // the SAME `ay` as the label, so the glyph tracks the label
        // rather than sitting at the padding top. (Default `ay == 0.5`
        // reproduces the historical `(content_h - icon_box) / 2.0`
        // vertical center.)
        let icon_y = content_y + (content_h - icon_box).max(0.0) * ay;
        // The sides are logical: Leading is the reading start of the
        // label (its left in a left-to-right window, its right in a
        // right-to-left one), Trailing the reading end.
        let start_is_left = crate::mirror::start_is_left(ctx.direction);
        let icon_left_of_label = match self.icon_position {
            IconPosition::Leading => start_is_left,
            IconPosition::Trailing => !start_is_left,
        };
        let icon_x = if icon_left_of_label {
            // Icon at the group's left edge; the label shifts right by
            // icon_box + gap (within the group).
            label_origin.x = group_left + icon_box + label_gap;
            group_left
        } else {
            // The label stays at the group's left edge; the icon sits to
            // its RIGHT (label-right-edge + gap). With an empty label
            // (`label_width == 0`, `label_gap == 0`) the icon sits flush
            // at `group_left`, centering the lone glyph.
            label_origin.x = group_left;
            group_left + label_width + label_gap
        };
        let dest = CommittedRect {
            origin: CommittedPoint::new(icon_x, icon_y),
            size: Size {
                width: icon_box,
                height: icon_box,
            },
        };
        // Rasterize through the C1a per-(size, scale_factor, tint) cache
        // at the resolved logical box + `ctx.scale_factor` (the existing
        // pixel-snap/scale machinery) and blit via the EXISTING
        // `Painter::draw_image` — `Button` learns nothing about SVG/Skia
        // paths (the walker lives in openapp-paint). A degenerate raster
        // (`None`) is a no-op paint, matching the `Image`/`Icon` widgets.
        if let Some(image) = icon.rasterized_image_or_tinted(
            icon_box,
            icon_box,
            ctx.scale_factor,
            openapp_paint::IconInk::inherited(color),
        ) {
            ctx.painter.draw_image(&image, dest);
        }
    }

    /// The shortcut HINT. When a shortcut is set,
    /// draw its glyph string (`sc.to_string()` → e.g. `⌘S`) as an
    /// ADDITIONAL right-aligned paragraph (the `menu_widget.rs:318-330`
    /// precedent). It draws INSIDE the node's state layer
    /// (so it dims as one unit with the background + label) and
    /// AFTER the `if is_loading { … return; }` short-circuit above (so a
    /// loading button shows ONLY the spinner, no hint). When `None`, no
    /// extra paragraph is drawn — byte-identical paint to a no-shortcut
    /// button. Shaped at the live Small role or explicit hint size in
    /// the cascaded dim/secondary color (the color is a presentation choice — it does
    /// not affect the intrinsic size the witness pins).
    ///
    /// It OWNS the hint draw inside its content-box clip.
    fn paint_shortcut_hint(
        &self,
        ctx: &mut PaintCtx<'_>,
        content: CommittedRect,
        hint_paragraph: Option<&LaidOutParagraph>,
    ) {
        let Some(hint_para) = hint_paragraph else {
            return;
        };
        let (content_x, content_y) = (content.origin.x, content.origin.y);
        let (content_w, content_h) = (content.size.width, content.size.height);
        // Right-aligned within the content box (the menu-hint idiom);
        // vertically on the same band as the label.
        let hint_origin = hint_para.origin_in(
            content,
            TextBox::CapBand,
            hint_band_anchor(self.label_align),
        );
        ctx.painter.save();
        ctx.painter.clip_rect(CommittedRect::new(
            content_x, content_y, content_w, content_h,
        ));
        ctx.painter.draw_paragraph(hint_para, hint_origin);
        ctx.painter.restore();
    }
}

impl openapp_widget::Sizable for Button {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Button {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// See [`Button::activation`].
#[derive(Clone)]
pub(crate) struct ButtonActivation {
    action: Option<ActionControl>,
    clicked: std::rc::Rc<crate::lazy_event::LazyEvent<ClickEvent>>,
    link_target: Option<crate::text::LinkTarget>,
    disabled: MaybeSignal<bool>,
    loading: MaybeSignal<bool>,
    self_id: openapp_signals::ReadSignal<Option<WidgetId>>,
}

impl ButtonActivation {
    /// The button's arena id once inserted (a dialog focuses its default
    /// button by it when it opens); `None` before insertion or while disabled
    /// (a disabled button cannot take focus).
    pub(crate) fn focus_target(&self) -> Option<WidgetId> {
        if self.disabled.peek() || self.action.as_ref().is_some_and(ActionControl::disabled) {
            return None;
        }
        self.self_id.peek()
    }

    /// Activate the button (fire its `clicked`), unless it is disabled or
    /// loading. Returns whether it activated.
    pub(crate) fn activate(&self) -> bool {
        if self.disabled.peek()
            || self.loading.peek()
            || (self.action.is_some() && self.self_id.peek().is_none())
        {
            return false;
        }
        if self.action.as_ref().is_some_and(|action| !action.invoke()) {
            return false;
        }
        fire_click(&self.clicked, self.link_target.as_ref());
        true
    }
}

impl Widget for Button {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|ctx| {
                self.fire_on_click(ctx);
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        mount.publish_id(&self.self_id);
        // w5-31 — the tooltip is declared through the one door.
        if let Some(text) = &self.tooltip {
            mount.tooltip(text.clone());
        }
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::button_slots(theme, self.variant),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }
    /// focus-outline — the ring outside the bounds (armed + last painted).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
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

    /// A11y shortcut fold. `AccessibilityNode` exposes no
    /// keyboard-shortcut field and macOS reads none (accesskit_macos 0.26.3),
    /// so a `.shortcut()`'s glyph string rides the announced name (the
    /// menu-renderer idiom, e.g. `"Save  ⌘S"`) and an AT user can discover the
    /// accelerator — appended by the runtime to whichever name won.
    fn accessibility_name_suffix(&self) -> Option<String> {
        self.displayed_shortcut()
            .as_ref()
            .map(|shortcut| format!("{shortcut}"))
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.disabled_now() {
            // ARCH §8.4:1481 — disabled buttons never see hover/press;
            // hit-test still routes events here, but we ignore them.
            return EventResult::Ignored;
        }
        // Phase 4.6 (P4.6.7) — `:loading` gate (WIDGETS.md §2 L151 — "click
        // disabled"). A loading button fires no `on_click`: the sibling
        // short-circuit beside the `is_disabled` gate above (logically OR-ed
        // with it). Reverting this line drives the loading-differential
        // behavioral test RED (AP#18 revert-replay arm). The `loading(false)`
        // path falls through and fires `on_click` as normal — the test pins
        // the differential.
        if self.is_loading.get() {
            return EventResult::Ignored;
        }
        // P4.8-fix2 — right-click (secondary button) dispatch BEFORE
        // the main left-click arm. Only fires when a handler was
        // installed via [`crate::WidgetContextMenu::context_menu`] / [`Self::right_clicked`]; otherwise falls
        // through to `EventResult::Ignored` per the framework's
        // existing macOS-native conservatism (runtime.rs:3540).
        if let UiEvent::MouseDown {
            button: MouseButton::Right,
            pos,
            modifiers,
            ..
        } = e
        {
            // Owner ruling #1: the declarative context menu mounts here (the
            // widget has the `EventCtx`; a deferred subscriber would not), and
            // the one-shot `right_clicked` event carries the WINDOW-space
            // point (G12: the press arrives in committed-bounds space; the
            // `AtPoint` anchor is a window artifact). A press with neither
            // stays `Ignored` — the macOS-native focus conservatism
            // (runtime.rs "right-click and middle-click preserve current
            // focus"). No `ctx.request_repaint()` (P4.2.2): Button owns no
            // per-widget paint Signal; the consumer's own Signal writes and
            // the runtime's pseudo-state arms carry any repaint.
            let window_pos = ctx.to_window(*pos);
            let mut claimed = false;
            if let crate::editor::caret_edit::ContextMenuChoice::Custom(policy) =
                self.context_menu_binding.choice()
            {
                let state =
                    crate::ContextMenuCtx::new(false, false, true).with_modifiers(*modifiers);
                let request = MenuRequest::new(&state, false, window_pos, crate::MenuTarget::Host);
                let defaults =
                    MenuDefaults::new(Vec::new(), std::rc::Rc::clone(&self.context_menu_binding));
                if let Some(menu) = policy(&request, defaults) {
                    crate::correction_menu::present_context_menu(ctx, window_pos, menu);
                }
                claimed = true;
            }
            if self.right_clicked.is_armed() {
                self.right_clicked.fire(window_pos);
                claimed = true;
            }
            return if claimed {
                EventResult::Handled
            } else {
                EventResult::Ignored
            };
        }
        if let Some(result) = crate::control_activation::dispatch(
            e,
            false,
            ctx.press_released_outside(),
            crate::control_activation::ActivationKeys::SpaceEnter,
            || self.fire_on_click(ctx),
        ) {
            return result;
        }
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat: false,
        } = e
        {
            if self
                .shortcut
                .as_ref()
                .is_some_and(|shortcut| shortcut_matches(shortcut, modifiers, key))
            {
                self.fire_on_click(ctx);
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// **Global cmd/ctrl-shortcut registration.**
    ///
    /// Fired ONCE by [`WidgetArena::insert_dyn`](openapp_widget::WidgetArena)
    /// when the button enters the arena — AFTER the whole `.shortcut(..)` /
    /// `.disabled(..)` builder chain, so the captured
    /// closure + gates are final (order-independent). When the shortcut is an
    /// accelerator-class chord (`cmd` or `ctrl`), register it as an app action
    /// so the runtime's global dispatcher fires it while the button is
    /// UNFOCUSED. The registration is torn down with its owned registration handle.
    ///
    /// The arena supplies the receiving window before registration; detached
    /// unstamped arenas install no action.
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.fold_busy();
        if let Some(action) = &self.action {
            action.mount(arena);
            return;
        }
        // A detached, unstamped arena owns no receiving window and therefore
        // installs no global action. Runtime stamps its arena before adoption.
        let Some(raw) = arena.owning_window_raw() else {
            return;
        };
        let owner = openapp_platform::WindowId::from_raw(
            std::num::NonZeroU64::new(raw).expect("a stamped arena window is non-zero"),
        );
        // Only an accelerator-class (cmd/ctrl, or the portable
        // `accelerator` bit) chord routes through the global dispatcher;
        // a plain-key mnemonic stays a local focused-KeyDown accelerator.
        let Some(sc) = self.shortcut.as_ref() else {
            return;
        };
        let is_accel = sc.modifiers.accelerator_class();
        if !is_accel || self.shortcut_registration.is_some() {
            return;
        }
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let id: openapp_platform_services::ActionId = format!("openapp.button_shortcut.{n}").into();
        // Fire the SAME click the local arms fire; re-check the disabled /
        // loading gate at FIRE time (the global dispatcher bypasses `handle`,
        // so it does not benefit from the gates the routed-KeyDown arm sits
        // behind). Clone the reactive gate handles into the listener so later
        // updates remain visible. The listener shares the button's
        // lazily-minted `clicked` slot (an `Rc`), so a listener that
        // subscribes AFTER the registration is still reached — the slot is
        // minted on first use by whichever side (accessor or fire) comes
        // first. It lives in the scope that mounts the button.
        let clicked = std::rc::Rc::clone(&self.clicked);
        let link_target = self.link_target.clone();
        let is_disabled = self.is_disabled.clone();
        let is_loading = self.is_loading.clone();
        let enabled = openapp_signals::derived(move || !is_disabled.get() && !is_loading.get());
        let (_, registration) = openapp_platform_services::commands::owned_action(
            openapp_platform_services::ActionDef::new(id, self.label.clone())
                .shortcut(sc.clone())
                .owner_window(owner)
                .enabled_when(enabled),
            move || fire_click(&clicked, link_target.as_ref()),
        );
        self.shortcut_registration = Some(registration);
    }

    fn type_name(&self) -> &'static str {
        "Button"
    }

    /// **Intrinsic-SSOT.**
    /// Button's intrinsic is width-INDEPENDENT (a single-line label never
    /// reflows), so it declares `Self::intrinsic_box` here and lets the
    /// default `Widget::measure_context` derive the connected tree's
    /// measure closure — ONE formula for both size paths. The deleted
    /// per-type `measure_context` override carried a label-ONLY formula,
    /// which silently dropped the icon / shortcut-hint / size-lever
    /// reservations from every real tree (the
    /// `harden_button_intrinsic_connected_parity` bug class).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let font = crate::typography::font_size(theme, theme.type_scale.body, None)
            * self.size.font_scale();
        let paragraph = crate::typography::shared_paragraph(
            theme,
            ctx.direction(),
            &self.label.get(),
            font,
            crate::typography::MEASURE_INK,
        );
        let preferred = self.intrinsic_box(
            theme,
            Some(openapp_paint::Paragraph::intrinsic_size(&*paragraph)),
        );
        let insets = button_content_insets(&self.slots, self.size, theme);
        let anchor = label_band_anchor(self.label_align);
        Some(crate::button_content::measure_label(
            paragraph, preferred, insets, anchor,
        ))
    }

    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// Page-scope find participation. A labeled button
    /// is findable by default (the engine synthesizes matches from its
    /// accessible name); `Button::find_exclude` flips this to
    /// [`openapp_widget::FindParticipation::Excluded`] so the page walk skips it.
    fn find_participation(&self) -> openapp_widget::FindParticipation {
        if self.find_exclude {
            openapp_widget::FindParticipation::Excluded
        } else {
            openapp_widget::FindParticipation::Auto
        }
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when a role or name was declared (`Accessible`)
    /// to opt the button into AT publishing. Reads `is_disabled.peek()`
    /// (non-subscribing) for the `state.disabled` field; subscription
    /// to `is_disabled` happens through the framework's existing paint-
    /// side path. AT clients announce the role + name on focus; the
    /// `Action::Click` `ActionRequest` from an AT client routes through
    /// the accessibility action channel → the framework's normal event
    /// dispatch → `clicked`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Name-from-content: a Button's VISIBLE LABEL is its accessible name,
        // exactly like `<button>Save</button>` on the web, so a labelled
        // button names and publishes itself with no accessibility call. The
        // one name order of Button, ToggleButton and Chip: an explicit
        // `.accessibility_label` (folded by the runtime) > the visible label >
        // an in-house icon's baked-in name (`owned_icon(OpenIcon::Save)` →
        // `Icon::semantic_name`). The spoken name then contains the visible
        // text, which a voice-control user says (WCAG 2.5.3 "label in name").
        // A truly-empty button (no text, no named icon, nothing declared)
        // publishes `None` — there is nothing to name. A raw user SVG icon
        // carries no name, so an icon-only raw button also falls through.
        let icon_name = self.icon.as_ref().and_then(ButtonIcon::semantic_name);
        let label = self.label.get();
        let base_name = (!label.is_empty())
            .then(|| label.clone())
            .or_else(|| icon_name.map(str::to_owned));
        if !self.ax.opted_in() && base_name.is_none() {
            return None;
        }
        // Launch lane C: a link navigates, a button acts — a link-looking or
        // link-targeted button announces itself as a link.
        let role = if self.variant == ButtonVariant::Link || self.link_target.is_some() {
            openapp_a11y::AxRole::Link
        } else {
            openapp_a11y::AxRole::Button
        };
        // `MaybeSignal::get` reads the current value; in the
        // `Runtime::publish_ax` step-10 call site no
        // `SignalRuntime::push_widget_tracking` guard is active so
        // this read is non-subscribing. See Text::accessibility for
        // the full rationale on subscription scope.
        // Phase 4.6 (P4.6.7) — a `:loading` button publishes as
        // not-actionable (the AT "busy/disabled" presentation): the existing
        // `{ let mut sync_init=AxState::default();sync_init.disabled=disabled;sync_init }` field carries it (no net-new "busy" AxRole
        // — there is none documented in §2). A loading OR disabled button is
        // "not currently actionable" to AT, matching the handle gate.
        let state = openapp_widget::AxState::default()
            .with_disabled(self.disabled_now() || self.is_loading.get());
        // Phase 6.4 (p64-16) — the `.shortcut()` glyphs ride the published
        // name as its SUFFIX (`Widget::accessibility_name_suffix`, composed by
        // the runtime after the declared-name fold — w5-160), so they follow a
        // declared name as well as this content name.
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(base_name)
                .with_state(state),
        )
    }
}

impl openapp_widget::__private::WidgetProbes for Button {
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}

// ─── Crate-private helpers ────────────────────────────────────────────────

// **Phase 5.7 (Color Wiring, D6/D8 — eradication complete, p57-12).** The
// background-luminance dark-mode GUESS that `Button`/`ToggleButton` once used
// (the former crate-local copy here + the shared `pseudo_state_paint` helper)
// has been ERADICATED crate-wide. Both paint bodies read the RESOLVED
// per-variant palette (`ctx.app_theme().buttons.<variant>`, via
// [`button_palette_for`]) — the resolved `Theme` already knows light-vs-dark
// (whichever `Theme::light()/dark()/system()` produced it). The pure
// __test-support helper `computed_style_for_test` derives the mode directly from
// the `parent` ComputedStyle's resolved backdrop constant
// (`palette::NEUTRAL_BACKDROP_DARK`) since it has no `PaintCtx` in scope. There
// is no longer any luminance guess anywhere in this crate.

/// The SINGLE resolved per-variant button
/// palette read.
///
/// Maps a [`ButtonVariant`] onto the matching slot of the RESOLVED
/// [`openapp_style::ButtonThemeSet`] the runtime threaded onto
/// [`PaintCtx::app_theme`] (built once per theme change at the
/// `Runtime::subscribe_theme` ingestion edge). This is the ONE place
/// `Button::paint` / `ToggleButton::paint` select their palette — with **no**
/// override-vs-derive branch and **no** luminance guess. The resolver fed
/// the default `Theme::light()/dark()` byte-identical palettes, so default
/// fills are unchanged.
///
/// Returns the token-driven default five-slot [`openapp_style::StyleSlots`] pack
/// for `variant`, resolved on read from the app [`openapp_style::Theme`]'s tokens
/// by [`openapp_style::defaults::button_slots`] (CARD B1). This is the fallback
/// pack the paint body composes the button's own slots over — no
/// override-vs-derive branch and no luminance guess (the resolved theme already
/// knows light-vs-dark), and byte-identical to the retired resolved
/// `ButtonThemeSet` at the default token sets.
fn button_slots_for(ctx: &PaintCtx<'_>, variant: ButtonVariant) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(ctx.app_theme(), variant)
}

/// Fire a button's `clicked` once, then follow its link target (launch lane
/// C) — the ONE activation every path (click, keys, AX press, accelerator,
/// dialog default) goes through.
fn fire_click(
    clicked: &crate::lazy_event::LazyEvent<ClickEvent>,
    link_target: Option<&crate::text::LinkTarget>,
) {
    clicked.fire(ClickEvent::default());
    if let Some(target) = link_target {
        crate::text::follow_link(target);
    }
}

// Phase 5.8 p58-06 — the per-element `paint_with_opacity` background-only fold
// is RETIRED, and since card `w3-03` so is the body-local group bracket that
// replaced it: a state dim is the RUNTIME's state layer, composited over the
// whole node once. Do NOT re-add a background-only `paint_with_opacity` fold
// or a per-widget dim — it under-dims or double-dims.

// ─── Doc-hidden test accessors ────────────────────────────────────────────
//
// Per `docs/build/README.md` §"Public API discipline" Q18 __test-support
// exemption: these accessors expose openapp-internal types only (no
// foreign types in the signatures), so we ship them as `#[doc(hidden)]
// pub fn` rather than gating behind a `__test-support` Cargo feature. The
// runtime pseudo-state cascade integration test (PLAN §8.2 style #2 —
// the seam from P1.2 per Phase 1 INDEX line 102) reaches them from
// `crates/openapp-widgets/tests/`. Mirrors P1.3's `#[doc(hidden)] pub fn`
// pattern for `EventCtx::new` etc.

impl Button {
    /// The button's current label text.
    ///
    /// Test-support only. Workspace witnesses (e.g. the todo wiring
    /// witnesses in `tests/`) resolve a button's live rect by its visible
    /// label, read straight from the widget rather than from its accessibility
    /// node. Reads the `MaybeSignal` via `.get()`
    /// — non-subscribing at the test call sites (no paint/tracking guard
    /// active), mirroring `Button::accessibility`'s own `self.label.get()`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn label_for_test(&self) -> String {
        self.label.get()
    }

    /// Compute the effective [`openapp_style::ComputedStyle`] given a
    /// parent theme + an explicit pseudo-state bitmask + disabled flag.
    /// Pure function; does not require a `PaintCtx`.
    ///
    /// Callers (the
    /// `button_pseudo_state_cascade` runtime integration test) pass the
    /// pseudo-state bitmask they observe on the arena sidecar via
    /// `runtime.arena().pseudo_state_bits(id)`, plus the disabled flag
    /// they wrote to the Button's `is_disabled` MaybeSignal. The pure
    /// function then mirrors the paint-body cascade arithmetic.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn computed_style_for_test(
        &self,
        parent: &openapp_style::ComputedStyle,
        bits: openapp_widget::PseudoBits,
        disabled: bool,
    ) -> openapp_style::ComputedStyle {
        // Mirror the paint body: `disabled` short-circuits the other
        // pseudo-states (so the disabled overlay wins per ARCH §8.4).
        let hovered = !disabled && (bits & openapp_widget::pseudo::HOVER) != 0;
        let active = !disabled && (bits & openapp_widget::pseudo::ACTIVE) != 0;
        let focused = !disabled && (bits & openapp_widget::pseudo::FOCUS) != 0;
        let pressed = !disabled && (bits & openapp_widget::pseudo::PRESSED) != 0;

        // `with_theme` C3 (SPEC §Q9 / B5) — DELEGATE to the shared
        // [`openapp_style::resolve_style_slots`], exactly as the paint body
        // does, so the test helper can never drift from the live composition.
        //
        // The one difference from the paint body: this pure helper has no
        // `PaintCtx` in scope, so it cannot read the authoritative
        // `ctx.app_theme()` frame palette. It derives the mode from the
        // built-in dark backdrop constant on `parent` (the 12 button-test
        // callers pass a `parent` built from `ComputedStyle::from_theme(
        // &Theme::light()/dark())`, so `palette::NEUTRAL_BACKDROP_DARK` is the
        // authoritative dark-mode signal) and builds the same
        // `StyleSlots::from_palette(&variant_theme)` fallback the paint body
        // gets from `button_palette_for`. Passing `AccessibilityPreferences::
        // default()` (text_scale 1.0) makes the resolver's
        // `cascade_with_accessibility` byte-identical to the plain `cascade`
        // this helper used to call — deterministic (the text_scale multiply
        // path is exercised by `seam_button_paints_text_scale_1_5x_visible`).
        // PaintCtx-less __test-support helper — there is no `ctx.app_theme()`
        // here, so the mode is derived from the `parent` backdrop constant the
        // button-test callers pass (the p57 documented pattern), NOT read off a
        // resolved `Theme` (hence the per-line B2-ALLOW-IS-DARK exemption).
        // Build the frame-palette fallback pack from the token-driven default
        // (`defaults::button_slots`) at the mode `parent` encodes — byte-
        // identical to the paint body's `button_slots_for` (CARD B1). The mode
        // test feeds the `if` DIRECTLY: a separate `let is_dark = ..;` binding
        // put a SECOND mode read on its own line, and a trailing `//` marker
        // cannot ride there — this repo's `style_edition = "2021"` rustfmt
        // reflows a trailing comment on an `if` head onto the next line, which
        // is exactly how that read lost its B2 exemption. One read, one marker.
        // The backdrop this helper reads is a LITERAL, so the theme passed to
        // `fill` does not change the answer; a role-valued backdrop is out of
        // this PaintCtx-less helper's scope.
        let theme = if matches!( // B2-ALLOW-IS-DARK: PaintCtx-less test helper; mode from parent backdrop
            parent.fill(&openapp_style::Theme::light()),
            openapp_paint::Paint::Solid(c)
                if c == openapp_style::palette::NEUTRAL_BACKDROP_DARK
        ) {
            openapp_style::Theme::dark()
        } else {
            openapp_style::Theme::light()
        };
        let fallback = openapp_style::defaults::button_slots(&theme, self.variant);
        resolve_style_slots(
            parent,
            &self.slots,
            &fallback,
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(hovered)
                .with_focus(focused)
                .with_focus_visible(focused && (bits & openapp_widget::pseudo::FOCUS_POINTER) == 0)
                .with_active(active)
                .with_disabled(disabled)
                .with_pressed(pressed), // No persistent ON state of its own.
        )
    }
}

// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl crate::context_menu::binding::Bound for Button {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
