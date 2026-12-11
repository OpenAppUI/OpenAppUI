//! [`Dialog`] and [`ModalDialog`] — the dialog primitives.
//!
//! This module ships the two non-form
//! dialog surfaces; the typed-form `FormDialog<F: FormFields>` lives
//! in [`crate::form_dialog`] alongside the `FormFields` trait.
//!
//! # Surface
//!
//! - [`Dialog`] — base, non-modal dialog. Composable inside any layout;
//!   no visibility signal (caller controls visibility by including/
//!   excluding the widget from the tree).
//! - [`ModalDialog`] — modal dialog with `Signal<bool>` visibility +
//!   built-in dismiss policies (Esc + outside-click). Pushes a focus scope
//!   on mount (focus-trap — the WCAG 2.1 SC 2.1.2-inverse a11y category).
//!
//! # Production callers
//!
//! The `support-desk` example (`examples/support-desk/src/newticket.rs`,
//! `admin.rs`) and the `cadence` example (`examples/cadence/src/editor.rs`)
//! instantiate `ModalDialog` directly.
//!
//! # Focus-trap semantics
//!
//! When a `ModalDialog`'s visibility flips `false → true`, the widget
//! pushes a focus scope on the window's focus manager. While the scope is
//! on the stack,
//! Tab cycling is constrained to the dialog's descendant subtree —
//! Tab never leaks to the underlying window's focusable widgets. When
//! visibility flips back to `false`, the dialog pops the scope and the tab
//! ring rebuilds from the
//! window root (releasing the trap).
//!
//! # Nested-stacking invariants
//!
//! Multiple modal dialogs can stack via the per-window
//! [`openapp_widget::Runtime`]'s `dialog_stack`. The topmost dialog
//! (the most recently mounted) receives Esc / outside-click events
//! first. Dismissing the topmost (e.g., via Esc) leaves the dialog
//! underneath open — the per-event semantics are "only the topmost
//! dialog dismisses per event tick". This matches
//! macOS Sheet stacking + iOS `UIPresentationController` behavior.
//!
//! # Dismiss-policy semantics
//!
//! `ModalDialog::dismiss_on_outside_click` and `dismiss_on_escape`
//! default to `true` (platform convention). When both are `false`,
//! the dialog is "must click an action button" — Esc and
//! outside-click are CONSUMED (not passed through to lower stack
//! layers) so the user cannot interact with the dialog underneath
//! (the WCAG-modal contract). Every dismiss
//! path — Esc, outside-click, or the `visible.set(false)` flip from an
//! action button's handler — resolves to ONE write: `visible := false`.
//! The visibility signal is the single source of truth AND the sole
//! close-notification channel: a consumer that wants to know the dialog
//! closed observes the `visible` Signal's falling edge with an `effect`.
//!
//! # Appearance
//!
//! The backdrop scrim and the panel surface come from the painting node's
//! theme (`defaults::scrim` and the dialog surface), so a dialog follows the
//! light / dark cascade. Dialogs appear and disappear without an enter / exit
//! animation.
use openapp_widget::{ChildList, ChildSlot};
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

#[cfg(any(test, feature = "__test-support"))]
use openapp_geo::Rect;
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_signals::ReadSignal;
use openapp_signals::Signal;
use openapp_style::palette;
use openapp_widget::Styled;
use openapp_widget::{MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena}; // CARD A7 — Text/field style-PROPERTY builders come from this trait

// P3.12 — DialogId / OverlayDismissPolicy are only referenced inside the
// test-support-gated `__p3_12_*` accessors and inside the `ModalMount`
// bookkeeping struct that those accessors populate. Gating the import
// keeps the production build's `cargo clippy -D warnings` clean.
#[cfg(any(test, feature = "__test-support"))]
use openapp_widget::{DialogId, OverlayDismissPolicy};

// ─────────────────────────────────────────────────────────────────────────
// Constants
// ─────────────────────────────────────────────────────────────────────────

/// Fallback dialog content-area background, used only when the theme's
/// dialog surface is transparent, so a dialog still renders visibly against
/// the canvas clear color.
const DEFAULT_CONTENT_BG: Color = palette::DIALOG_CONTENT_BG_FALLBACK;

// Card `padding-defaults`: the default padding inside the dialog content rect
// (retired `DEFAULT_CONTENT_PADDING`, 16) — so the title / content / actions do
// not butt up against the content border — is `defaults::dialog_padding`,
// stamped from the covering cascade into each dialog's `content_padding`.

/// A fresh [`Dialog::content_padding`] / [`ModalDialog::content_padding`]
/// cell, seeded with the stock ramp (layout re-stamps it from the cascade).
/// THE default-action key of the dialog tier: a plain Return (no
/// modifier, not an auto-repeat) that reached the dialog UNCONSUMED — every
/// descendant that owns Return (a focused button, a multi-line editor, an
/// open list) handles it first; a single-line field leaves it.
pub(crate) fn is_default_action_key<S>(event: &openapp_platform::UiEvent<S>) -> bool {
    matches!(
        event,
        openapp_platform::UiEvent::KeyDown {
            key: openapp_platform::Key::Enter,
            modifiers,
            repeat: false,
        } if *modifiers == openapp_platform::Modifiers::NONE
    )
}

fn stock_content_padding() -> Rc<Cell<f32>> {
    Rc::new(Cell::new(openapp_style::defaults::dialog_padding(
        &openapp_style::SpacingScale::baseline(),
    )))
}

/// Height (logical px) of a `ModalDialog` action-button row (the
/// `.action(..)` buttons paint at this height along the panel's bottom edge).
/// The fit (every ModalDialog's panel) height math reserves this row
/// — plus a content-padding (`defaults::dialog_padding`) gap above it — as an action BAND below
/// the snug content, so a fit panel with actions does not overlap them onto the
/// content.
const ACTION_ROW_HEIGHT: f32 = 32.0;

/// The floor of an action button's slot width (the pre-measure fixed slot).
pub(crate) const ACTION_MIN_WIDTH: f32 = 80.0;

/// The gap between two action buttons in a ModalDialog action row.
const ACTION_SPACING: f32 = 8.0;

// Card `padding-defaults`: the gap between the title header and the content
// below it (retired `TITLE_GAP`, an off-ramp 10, snapped to `lg`) is
// `defaults::dialog_title_gap`, stamped from the covering cascade into each
// dialog's `title_gap`. The title BAND a titled card reserves is the measured
// header height + this gap.

// ─────────────────────────────────────────────────────────────────────────
// Phase 3.5 P3.5.4 — card-chrome constants (D5×L5 + D7×L5 sub-axes)
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Dialog — base, non-modal
// ─────────────────────────────────────────────────────────────────────────

/// Base, non-modal dialog widget.
///
/// Composable inside any layout; no visibility signal — the caller
/// controls visibility by including/excluding the widget from the
/// tree. A base `Dialog` has no dismissal of its own (it never
/// auto-hides), so it exposes no close notification: the caller
/// that swaps it out of the tree already knows.
///
/// # The dialog family's close channel
///
/// No widget builder takes a callback. For the dialog family the rule
/// resolves per builder as follows (the same rule is applied uniformly
/// to `NotificationBanner`, `Toast`, `FormDialog`, `Wizard`, `TabPanel`):
///
/// * where the information is ALREADY a state, the callback is simply
///   gone and the consumer observes the Signal — a [`ModalDialog`] close
///   IS `visible := false` on every path, so `visible_signal()`'s
///   falling edge is the close notification;
/// * an [`openapp_signals::Event<T>`] accessor survives ONLY where the
///   payload carries what the state does not — `FormDialog::applied()`
///   (the typed values) / `FormDialog::cancelled()` (Apply vs Cancel is
///   not visible in `visible`), `Wizard::finished()` / `cancelled()`
///   (the step Signal does not move on Finish), `TabPanel::closed()` /
///   `detached()` (WHICH tab left the strip);
/// * the base `Dialog` has no dismissal path (it is non-modal), so it has no
///   close event either.
///
/// # Construction + builder methods
///
/// - [`Dialog::new`] — construct with the body `content` (a mandatory
///   constructor arg: the body is adopted into the ambient build session's
///   arena at construction and the dialog stores only its child id, so a
///   `-> Self` `.content()` setter would have no stored value to rebind).
///   There is NO `.content()` builder; pass [`crate::Spacer`] for an
///   actions-only dialog.
/// - [`Dialog::title`] — set the title; accepts `&str`, `String`, or
///   `Signal<String>` via `MaybeSignal<String>`.
/// - `Dialog::actions` — set the action buttons row.
/// - [`Dialog::accessibility`] — opt into AccessKit publishing.
///
/// # Example
///
/// ```ignore
/// use openapp_widgets::{dialog, button, text};
///
/// let d = dialog(text("This is a non-modal dialog."))
///     .title("Item details")
///     .action(button("OK"));
/// ```
///
/// # Use
///
/// `Dialog` (not modal) suits inline item-detail
/// disclosure surfaces.
pub struct Dialog {
    length_context: crate::typography::LengthContext,
    card_style: openapp_widget::SurfaceChrome,
    /// The uniform content padding — the stock pack over the covering
    /// cascade's spacing ramp, stamped by `layout_style_resolved`, layout,
    /// geometry preparation and paint so the cascade-less readers (the taffy
    /// contribution, structural placement, the hit-test mapping) use the same
    /// value.
    content_padding: Rc<Cell<f32>>,
    /// The title→content gap (`defaults::dialog_title_gap`), stamped with the
    /// content padding.
    title_gap: Cell<f32>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Reactive title text. `MaybeSignal<String>` accepts both
    /// literals and reactive bindings (the widget pattern of
    /// Button's label + Sidebar's visible).
    title: MaybeSignal<String>,
    /// Child ownership and mounted references in declaration order.
    content: ChildSlot,
    /// The body's canonical arena id (a typed [`openapp_widget::build_arena::Child`]), established at
    /// cx-live construction or by the drain. `None` only pre-drain (a
    /// direct, never-mounted use) or after [`Widget::forget_child`].
    /// Child ownership and mounted references in declaration order:
    /// ONE child — the action ROW.
    actions: ChildList,
    /// The action ROW `[ flex spacer ][ actions… ]` ([`Self::action`]),
    /// composed when the actions are declared (so a live build session adopts
    /// them then); the default action joins it last when the dialog registers.
    action_row: Option<crate::row::Row>,
    /// The declared DEFAULT action ([`Self::default_action`]), last in
    /// the row.
    default_button: Option<crate::button::Button>,
    /// The default button's activation, run by an unconsumed Return.
    default_activation: Option<crate::button::ButtonActivation>,
    /// The realized actions' arena ids, declaration-ordered. Populated at
    /// cx-live adoption ([`Self::action`]) or by the drain.
    /// Adopted title-header `Text` child (arena node), present when
    /// [`Self::title`] is set to a non-empty value. When titled, the Dialog
    /// switches from its default `FillContainer` to a `StructuralContainer` that
    /// places the header in a top band above the content; an UNTITLED Dialog
    /// keeps the byte-identical `FillContainer`. `Some` cx-live, else held in
    /// [`Self::title_header`]. The `title` `MaybeSignal` is retained for the
    /// a11y name. Shared [`replace_title_header`] with the modal families.
    /// Child ownership and mounted references in declaration order.
    title_header: ChildSlot,
    /// The title header's LABEL part, shared with the header.
    title_style: Rc<RefCell<openapp_widget::LabelStyle>>,
}

impl Dialog {
    /// Override this widget's panel background, border, radius and shadow.
    /// Fields are reactive; unset fields retain the existing theme/state defaults.
    /// Padding overrides participate in the same content insets used by layout,
    /// preparation and overflow mapping.
    pub fn card_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.card_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Construct a `Dialog` with the given content and no actions /
    /// empty title / no-op dismiss handler.
    ///
    /// The `content` parameter is mandatory because a dialog with no
    /// body has no observable purpose (an action-buttons-only
    /// dialog would still need at least a [`crate::Spacer`] or
    /// equivalent body). Callers who want a dialog with only
    /// actions can pass [`crate::Spacer`] as the content.
    ///
    /// **Dual-mode adoption.** With a
    /// live ambient build cx the body is inserted through the `insert_dyn`
    /// funnel AT CONSTRUCTION and only its arena id is stored
    /// (`content_child`); otherwise it is held by value until this Dialog
    /// is itself inserted into a [`WidgetArena`] and the retained
    /// [`Widget::register_children`] compat drain realizes it. Either way
    /// the body ends up a first-class arena node — reachable through the
    /// live `children()` walk, text-model/findable/drop-target registered,
    /// `own_id`-bound — instead of the pre-migration inline-severed value.
    pub fn new(content: impl Widget) -> Self {
        let content = ChildSlot::new(content);
        Self {
            length_context: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            card_style: openapp_widget::SurfaceChrome::default(),
            content_padding: stock_content_padding(),
            title_gap: Cell::new(openapp_style::defaults::dialog_title_gap(
                &openapp_style::SpacingScale::baseline(),
            )),
            title: MaybeSignal::value(String::new()),
            content,

            actions: ChildList::new(),
            action_row: None,
            default_button: None,
            default_activation: None,

            title_header: ChildSlot::default(),
            title_style: Rc::default(),
            // P3.7.8 default `None`; G14 — a non-empty `title` still
            // names + publishes the dialog (name-from-content).
        }
    }

    /// Style the built-in title header — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part: its ink (unset: the
    /// inherited one) and its type size (unset or invalid: the theme's Title
    /// step). Stamped on the header `Text` as DECLARATIONS it resolves at its
    /// own node — never a snapshot of resolved values; reactive fields stay
    /// live after mounting. Order-free with [`Self::title`].
    pub fn title_style(self, style: openapp_widget::LabelStyle) -> Self {
        *self.title_style.borrow_mut() = style;
        self
    }

    /// Set the dialog's title. Accepts `&str`, `String`, or
    /// `Signal<String>` via `MaybeSignal<String>` per the reactive-
    /// widget pattern established by Button's label / Sidebar's
    /// visible.
    ///
    /// **Rendered header (framework-consistent, mirrors [`ModalDialog::title`]).**
    /// A non-empty title is adopted as a real reactive [`crate::Text`] child that
    /// the paint-walk draws in a reserved header band ABOVE the content (the
    /// Dialog switches to a `StructuralContainer` while titled); the `MaybeSignal`
    /// is retained for the a11y name. Empty title → no header, byte-identical
    /// `FillContainer` layout.
    pub fn title(mut self, title: impl Into<MaybeSignal<String>>) -> Self {
        let ms: MaybeSignal<String> = title.into();
        replace_title_header(&mut self.title_header, &ms, self.title_style.clone());
        self.title = ms;
        self
    }

    /// **Append an action** (typically a [`crate::Button`]) to the action row
    /// the dialog renders along the bottom of its content rect, after the
    /// actions declared before it (actions are a LIST).
    ///
    /// **Dual-mode adoption.** Each
    /// action routes through the same adoption boundary as the body (see
    /// [`Self::new`]): cx-live → inserted at construction; otherwise
    /// value-held until the retained `register_children` drain.
    pub fn action(mut self, action: impl Widget + 'static) -> Self {
        // w5-62 (R4) — THE action row, composed now so the build session
        // adopts the actions as they are declared.
        let row = self.action_row.take().unwrap_or_else(|| {
            crate::row::row()
                .gap(openapp_style::SpacingStep::Md)
                .child(crate::spacer::spacer())
        });
        self.action_row = Some(row.child(action));
        self
    }

    /// **Replace every action** with `actions`, in order. The
    /// displaced actions are DROPPED through the arena's deferred drop — none
    /// stays in the arena without a parent. The default action
    /// ([`Self::default_action`]) is not an action-list entry and stays.
    pub fn set_actions<W: Widget + 'static>(
        mut self,
        actions: impl IntoIterator<Item = W>,
    ) -> Self {
        if let Some(old) = self.action_row.take() {
            old.discard_children();
        }
        for action in actions {
            self = self.action(action);
        }
        self
    }

    /// **Declare the DEFAULT action**: `button` joins the action row
    /// last (after the [`Self::action`]s; [`Self::set_actions`] never drops it), and an unconsumed
    /// Return in the dialog (a focused single-line field, the chrome) runs it
    /// — unless it is disabled. A non-modal dialog does not take the window's
    /// focus on its own. Declaring a second default replaces the first.
    pub fn default_action(mut self, button: crate::button::Button) -> Self {
        self.default_activation = Some(button.activation());
        self.default_button = Some(button);
        self
    }
}

/// Free-function shorthand — equivalent to [`Dialog::new`].
///
/// Matches the rest of the `openapp-widgets` convention
/// (`button(...)`, `sidebar(...)`, `context_menu(...)`, ...).
pub fn dialog(content: impl Widget) -> Dialog {
    Dialog::new(content)
}

impl Renderable for Dialog {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        stamp_dialog_spacing(&self.content_padding, &self.title_gap, &ctx.theme);
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return;
        }
        // **Phase 3.5 P3.5.4 (D5×L5 + D7×L5 sub-axes — card chrome
        // closure).** Non-modal `Dialog` paints a 2-layer card chrome:
        //
        //   Layer 1 (drop shadow). A REAL Gaussian drop shadow cast via
        //       `Painter::draw_shadow` (the same blurred primitive
        //       `Container::shadow` uses) from the card's rounded silhouette,
        //       sourced from `ctx.app_theme().dialog.base.shadow` (default
        //       `palette::DIALOG_SHADOW_SOFT`; `Some(Shadow::NONE)` disables).
        //   Layer 2 (card surface). Rounded fill from the resolved
        //       `dialog` sub-theme's surface (the macOS-HIG elevated-pane
        //       palette). Phase 5.7 (Color Wiring, D1/D7, p57-07): reads
        //       `ctx.app_theme().dialog.base.background` via
        //       `theme_aware_dialog_card_bg` (NO luminance guess, NO
        //       `Some|None` dual read in the paint body); the helper
        //       falls back to `DEFAULT_CONTENT_BG` when the sub-theme
        //       carries no surface (matches the existing
        //       `theme_aware_dialog_content_bg` fallback shape).
        //
        // Asymmetric vs `ModalDialog::paint`: **non-modal dialogs do
        // NOT paint a scrim** — by definition the background is NOT
        // dimmed; the user can still interact with the underlying
        // widget tree. The macOS HIG aligns: non-modal popovers /
        // panes ship a card surface + shadow without darkening the
        // backdrop.
        //
        // For the non-modal `Dialog`, `bounds` IS the content rect
        // (the caller positions the dialog inside its parent layout;
        // there is no centered content-rect math like `ModalDialog`).
        // The shadow rect grows OUTWARD from `bounds`.
        paint_card_chrome_around(ctx, bounds, &self.card_style);

        // Content paints through the runtime under its own registered identity.
    }
}

impl openapp_widget::Sizable for Dialog {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Dialog {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Dialog {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// One title/publication policy for regular, modal and form dialogs. Runtime
/// name/role/hidden overrides still apply at the ordinary AX declaration door.
pub(crate) fn dialog_node(
    title: String,
    opted_in: bool,
    modal: bool,
) -> Option<openapp_widget::AccessibilityNode> {
    if !opted_in && title.is_empty() {
        return None;
    }
    Some(
        openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Dialog)
            .with_name((!title.is_empty()).then_some(title))
            .with_state(openapp_widget::AxState::default().with_is_modal(modal)),
    )
}

impl Widget for Dialog {
    /// The DEFAULT action: an unconsumed plain Return (a focused
    /// single-line field, the chrome) activates the declared default button.
    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        if is_default_action_key(event) {
            if let Some(default) = &self.default_activation {
                if default.activate() {
                    return openapp_platform::EventResult::Handled;
                }
            }
        }
        openapp_platform::EventResult::Ignored
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        let border = self
            .card_style
            .style
            .border
            .clone()
            .unwrap_or_else(|| openapp_style::Border::NONE.into());
        let clip = openapp_widget::MappingValue::<openapp_style::Border>::from(border)
            .zip::<Insets>(content_padding_source(
                &self.content_padding,
                &self.card_style.style,
                &self.length_context,
            ))
            .with_bounds(|(border, padding), bounds| {
                openapp_widget::box_overflow_clip(
                    bounds,
                    openapp_geo::BoxInsets::new(border.insets(), padding),
                )
            });
        openapp_widget::Mapping::new().clip(clip)
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        stamp_dialog_spacing(&self.content_padding, &self.title_gap, ctx.theme);
        self.card_style.prepare_box(
            ctx,
            bounds,
            self.card_style.box_insets(
                Insets::uniform(self.content_padding.get()),
                openapp_style::Border::NONE,
                &self.length_context.cascade().spacing,
            ),
            ctx.app_theme.elevation.dialog,
        );
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        stamp_dialog_spacing(&self.content_padding, &self.title_gap, cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "Dialog"
    }
    /// Include both previous and current surface shadow/border footprints.
    fn paint_overflow(&self) -> Insets {
        self.card_style.overflow(palette::DIALOG_SHADOW_SOFT)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        self.card_style.ink_overflow()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-01c` arena-sole-owner migration: report the
        // realized body + actions ids so the live arena `children()` walk
        // reaches them (hit-test / paint / a11y / find / teardown all
        // traverse this surface). Pre-drain (a direct, never-mounted use)
        // both are `None`/empty and the walk sees a leaf — the historical
        // shape.
        // The title header (when present) is reported FIRST — it renders in the
        // top band above the content.
        if let Some(child) = &self.title_header.child() {
            out.push(child.id());
        }
        if let Some(child) = &self.content.child() {
            out.push(child.id());
        }
        for child in self.actions.references() {
            out.push(child.id());
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.title_header.realize(arena);
        self.content.realize(arena);
        // w5-62 (R4) — THE action row: `[ flex spacer ][ actions… ][ default ]`,
        // one row trailing-aligned (the FormDialog / ModalDialog composition),
        // never a vertical stack of full-width buttons. The default joins it
        // LAST here, whatever the builder order. Registration runs outside a
        // build session: compose under the pending-mode session (pending
        // values) and let `realize` insert.
        let row = self.action_row.take();
        let default = self.default_button.take();
        if row.is_some() || default.is_some() {
            let actions = &mut self.actions;
            openapp_widget::build_arena::paint_build(|| {
                let mut row = row.unwrap_or_else(|| {
                    crate::row::row()
                        .gap(openapp_style::SpacingStep::Md)
                        .child(crate::spacer::spacer())
                });
                if let Some(default) = default {
                    row = row.child(default);
                }
                actions.push(row);
            });
        }
        self.actions.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.title_header.forget(id);
        self.content.forget(id);
        self.actions.forget(id);
    }

    /// Position the arena-resident body at the
    /// padded inner content rect: the same single-child FILL shape as
    /// `Container` (`FillContainer`, a `Row` flex with child-facing
    /// `Start`/`Start`), padded by the content padding (`defaults::dialog_padding`) on every side
    /// (the `inner_content_rect` inset the inline paint used). This is what
    /// keeps the HOOK-1 render baseline GREEN post-migration: the runtime
    /// paint-walk paints the body under its own id at a VISIBLE rect inside
    /// the panel chrome. Actions (rare in a plain `Dialog`)
    /// lay out as further row children after the body — an approximation of
    /// the bottom-trailing action row.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        let insets = self.card_style.box_insets(
            Insets::uniform(self.content_padding.get()),
            openapp_style::Border::NONE,
            &self.length_context.cascade().spacing,
        );
        let border = insets.border().edges();
        let padding = insets.padding().edges();
        // **A title is CONTENT, not a layout model** (w3-01 item 4). A titled
        // Dialog used to switch to a `StructuralContainer` and place the header
        // imperatively — which took every child OUT of flow, so the dialog's own
        // node had no in-flow content left and collapsed to `0 × 0` inside a
        // hugging parent: `dialog(body).title("…")` in a start-aligned column
        // painted nothing, where the SAME dialog without the title laid out
        // fine. A stacked header is what a COLUMN is for, so a titled Dialog is
        // a column — header, content, actions — in the ordinary flex solve, and
        // the box grows with what it holds on both axes.
        //
        // The border band folds into the padding (a `FlexContainer` carries one
        // inset): the content box is identical, and the card chrome is painted
        // by `Dialog::paint`, not by a taffy border.
        if self.title_header.child().is_some() {
            return Some(
                openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                    .with_gap(self.title_gap.get())
                    .with_padding(openapp_geo::Insets {
                        top: border.top + padding.top,
                        right: border.right + padding.right,
                        bottom: border.bottom + padding.bottom,
                        left: border.left + padding.left,
                    }), // The header, the content and the action row each span the card
                        // (the header band's own height stays its measured line height —
                        // that is the COLUMN's main axis, which never stretches).
            );
        }
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_border(border)
                .with_padding(padding)
                // sizing-ssot-22: classified ANCHORED (`Some(TopLeft)`), not
                // fill(`None`) — the flip was empirically INERT in BOTH realistic
                // presentations (card -22 dump evidence
                // `s22_dialog_{before,after}.png` inline-column mount and
                // `s22_modal_dialog_{before,after}.png` modal overlay: all
                // byte-identical): dialog content placement is owned by the
                // overlay/ephemeral solve (P4.15.12 §(d)/(f)), so the `None`
                // regime buys nothing here. Keep the byte-identical anchored
                // default. Revisit if dialogs ever join the persistent-tree solve.
                // sizing-ssot-33 (S3, D7): RE-CONFIRMED under the now-fully-flipped
                // column/row tree — NOT re-flipped.
                // Framedump 09_dialog_emitter.png (session scratchpad/ssot33): an
                // untitled dialog's body sits at the padded top-left, unchanged.
                // w5-105b (ruling a): the LOGICAL top start — the top-left in a
                // left-to-right window, the top-right in a right-to-left one.
                // Under Ltr byte-identical.
                .with_anchor(openapp_geo::Alignment::StartTop), // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                                                // reactive wrapper - grows unconditionally.
        )
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` when a declared role /
    /// [`Dialog::accessibility_label`](openapp_widget::Accessible::accessibility_label) opted the dialog into AT publishing
    /// **OR the dialog has a visible `title`** (name-from-content — a titled
    /// dialog names itself with zero a11y calls,
    /// like `<dialog aria-label>` derived from its heading on the web).
    /// The published node carries `state.is_modal = false` (a base `Dialog` is
    /// non-modal — see the `is_modal` note on [`Dialog::accessibility`]); only
    /// [`ModalDialog`] carries the AccessKit modal flag.
    ///
    /// The announced name resolves in priority: the explicit
    /// [`Dialog::accessibility_label`](openapp_widget::Accessible::accessibility_label) override FIRST, else the dialog's
    /// `title` (empty-aware), else `None`. A truly-untitled `Dialog` with
    /// no a11y builder still publishes nothing (nothing to name;
    /// `a11y_audit` flags it).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        dialog_node(self.title.get(), self.ax.opted_in(), false)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ModalDialog — visibility-controlled + focus-trap + dismiss policies
// ─────────────────────────────────────────────────────────────────────────

/// Internal mount-state bookkeeping for a [`ModalDialog`].
///
/// Captures the focus-scope handle, the per-window runtime's dialog
/// id, and the pre-dialog focused widget (for restoration on unmount).
///
/// `#[cfg]`-gated to the __test-support feature because the production
/// mount/unmount path drives through `Renderable::layout`'s
/// `visible.get()` subscription + the runtime's per-frame flush; the
/// test-driven mount path lives in the
/// `__p3_12_mount` / `__p3_12_unmount` __test-support hooks, which are
/// the canonical exercise surface for the boundary tests.
#[cfg(any(test, feature = "__test-support"))]
struct ModalMount {
    /// The root the hook mounted on — the key of the runtime's owner record
    /// (`Runtime::mount_hook_dialog`), which holds the focus scope, the
    /// dialog-stack entry and the pre-dialog focus.
    ///
    /// The record lives in the runtime, so the removal of
    /// the root runs the hook dialog's one ending
    /// (`Runtime::unmount_hook_dialog`).
    root: WidgetId,
    /// Dialog id minted by `Runtime::push_dialog` on mount.
    dialog_id: DialogId,
    /// Cleared by the runtime's ending — however the dialog ended.
    live: Rc<Cell<bool>>,
}

/// Modal dialog with built-in focus-trap + dismiss policies.
///
/// The `visible` signal is owned by the caller; when it flips
/// `false → true` the dialog mounts (pushes the focus scope +
/// registers on the runtime's dialog stack); when it flips
/// `true → false` the dialog unmounts (pops the scope + dialog-stack
/// entry).
///
/// # Close notification — the `visible` Signal IS the channel
///
/// `visible` is the single source of truth, and a `true → false` flip IS a close, however
/// it is driven — so the close notification is the Signal's falling edge,
/// observed with an `effect` on [`Self::visible_signal`] (or on the caller's
/// own handle). Every path resolves to that ONE write:
///
/// 1. **Esc key** while topmost AND `dismiss_on_escape == true` → the runtime's
///    [`openapp_widget::Runtime::dispatch_event`] KeyDown arm writes
///    `visible.set(false)`.
/// 2. **Outside-click** (MouseDown outside the panel rect) while topmost AND
///    `dismiss_on_outside_click == true` → the runtime's MouseDown arm writes
///    `visible.set(false)`.
/// 3. **Programmatic `visible.set(false)`** — an action-button `clicked()`
///    subscriber, a controller, or any caller code flipping the signal; the
///    runtime's modal reconcile observes the flip on the next frame and
///    unmounts.
///
/// A close is therefore exactly one falling edge — never zero, never two —
/// on every path; an observer that re-asserts `visible.set(false)` from
/// inside its own handling writes the value it already holds and provokes no
/// second edge. A structural teardown (the subtree dropped from the arena
/// while mounted) is NOT a close and writes nothing.
///
/// # Panel size — fit by default
///
/// The panel FITS its content: the content's intrinsic extent + the title band
/// + the action row (never narrower than the row), plus chrome, clamped to the
/// window. **Fit means the content's intrinsic extent; greedy content keeps
/// the panel:** an axis on which the content solved at the full available
/// extent (a `scroll_area`, a fill widget — no intrinsic there) keeps the
/// [`openapp_widget::DEFAULT_DIALOG_FRACTION`] share of the window, and the
/// other axis still fits. A declared `.width()` / `.height()` wins its axis;
/// `.min_*` / `.max_*` clamp — a 60 % panel is
/// `.min_width(Dimension::Percent(0.6))` / `.min_height(..)`.
///
/// # Blocking semantics (Pitfall 3 BINDING)
///
/// A `ModalDialog` with `dismiss_on_outside_click(false)` SWALLOWS
/// outside clicks — they do NOT pass through to the underlying
/// widgets. This matches macOS Sheet / iOS `UIPresentationController`
/// modal semantics and aligns with WCAG modal expectations. The
/// runtime's MouseDown arm consumes the event regardless of
/// dismiss policy.
pub struct ModalDialog {
    geometry_bounds: openapp_widget::GeometryBounds,
    length_context: crate::typography::LengthContext,
    card_style: openapp_widget::SurfaceChrome,
    /// See [`Dialog::content_padding`].
    content_padding: Rc<Cell<f32>>,
    /// The title→content gap (`defaults::dialog_title_gap`), stamped with the
    /// content padding.
    title_gap: Cell<f32>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Reactive title.
    title: MaybeSignal<String>,
    /// Child ownership and mounted references in declaration order.
    content: ChildSlot,
    /// The body's canonical arena id (a typed [`openapp_widget::build_arena::Child`]), established at
    /// cx-live construction or by the drain. `None` only pre-drain (a
    /// direct, never-mounted use) or after [`Widget::forget_child`].
    /// Child ownership and mounted references in declaration order.
    actions: ChildList,
    /// The realized actions' arena ids, declaration-ordered. Populated at
    /// cx-live adoption ([`Self::action`]) or by the drain.

    /// Reactive visibility flag. Caller-owned; the widget reads it
    /// via subscription in `layout()` to drive mount/unmount.
    visible: openapp_signals::SignalBinding<bool>,
    /// Dismiss-on-Esc bit. Default `true` per platform convention.
    dismiss_on_escape: bool,
    /// Dismiss-on-outside-click bit. Default `true`.
    dismiss_on_outside_click: bool,
    /// This dialog is the chrome of a WRAPPER that is itself the
    /// modal (`AboutDialog`, see [`Self::into_wrapped`]): it does not answer
    /// [`Widget::as_modal_control`], so the runtime mounts and
    /// window-anchors the wrapper, and exactly one modal is registered.
    wrapped: bool,
    /// A wrapped dialog that still FITS its own panel
    /// ([`Self::into_wrapped_fitting`]): its wrapper lays nothing over the
    /// panel, so this dialog measures its content and writes the shared fit
    /// cache itself (an `AboutDialog`-wrapped dialog reads its wrapper's).
    fits_itself: bool,
    /// Per-frame cache of the resolved fit-panel SIZE. Written by
    /// [`Renderable::layout`]'s / [`Widget::structural_placement`]'s content
    /// measure (the ONLY site with the content's `solved_children` intrinsic
    /// size), read same-frame by [`Renderable::paint`] + the
    /// [`Widget::as_modal_control`] `panel_sizing` feed. The tick order
    /// (`anchor_modal_overlays` runs `structural_placement` BEFORE `feed` +
    /// `paint`) guarantees a warm cache for both readers with zero frame-lag; a
    /// cold cache (`None`, pre-first-solve) falls the readers back to
    /// [`openapp_widget::dialog_panel_rect`]. Recomputed every frame from the
    /// fresh detached-solve measure, so it never drifts.
    fit_resolved: Signal<Option<Size>>,
    /// The declared DEFAULT action button ([`Self::default_action`]),
    /// held until the dialog registers its children, then appended LAST to
    /// the actions — so `set_actions(..)` before or after cannot drop it.
    default_button: Option<crate::button::Button>,
    /// The default button's activation, run by an unconsumed Return.
    default_activation: Option<crate::button::ButtonActivation>,
    initial_focus_override: Option<openapp_widget::InitialFocus>,
    /// Adopted title-header text child (an arena `Text` node) — present when
    /// [`Self::title`] is set to a NON-EMPTY value at set time. The paint-walk
    /// draws it in a reserved header band above the content
    /// ([`Self::structural_placement`]). `Some` when adopted cx-live; otherwise
    /// held in [`Self::title_header`] until the `register_children` drain. The
    /// `title` `MaybeSignal` is STILL kept (in [`Self::title`]) for the a11y
    /// name — the header child is the VISIBLE half, the MaybeSignal the a11y half.
    /// Child ownership and mounted references in declaration order.
    title_header: ChildSlot,
    /// The title header's LABEL part, shared with the header.
    title_style: Rc<RefCell<openapp_widget::LabelStyle>>,
    /// In-flight mount bookkeeping. `Some(_)` while the dialog is
    /// mounted (visibility == true); `None` while hidden. The
    /// transition is driven by the `layout()` body's
    /// `visible.get()` subscription.
    ///
    /// `#[cfg]`-gated to the __test-support feature because only the
    /// test-driven `__p3_12_mount` / `__p3_12_unmount` path reads it
    /// (production mounts through the runtime's modal reconcile). Gating the
    /// field keeps the production build's
    /// `cargo clippy -D warnings` clean.
    #[cfg(any(test, feature = "__test-support"))]
    mount: RefCell<Option<ModalMount>>,
    /// Lazy-init flag — first paint pass after construction may
    /// observe an inconsistent state if `visible.peek()` is `true`
    /// at construction time but no scope was pushed yet. The
    /// `layout()` body handles the case explicitly.
    #[allow(dead_code)]
    initial_visible_handled: Cell<bool>,
}

impl ModalDialog {
    /// The runtime's mount / unmount state for this dialog (see
    /// [`Widget::as_modal_control`]).
    fn modal_control(&self) -> openapp_widget::ModalControl {
        openapp_widget::ModalControl::new(self.visible.clone())
            .dismiss_on_escape(self.dismiss_on_escape)
            .dismiss_on_outside_click(self.dismiss_on_outside_click)
            .initial_focus({
                let default = self.default_activation.clone();
                let target = self.initial_focus_override.clone();
                Rc::new(move |arena: &WidgetArena| {
                    target
                        .as_ref()
                        .and_then(|resolve| resolve(arena))
                        .or_else(|| default.as_ref().and_then(|d| d.focus_target()))
                })
            })
    }

    /// **Hand the modal role to a wrapper** (`AboutDialog`, ruling
    /// (a)). The returned dialog no longer answers
    /// [`Widget::as_modal_control`]; the wrapper answers with the returned
    /// control instead (the same `visible` signal and dismiss policy), and
    /// derives the outside-click panel from the returned panel `LayoutStyle` — the
    /// one [`Widget::mapping`] would. So the runtime mounts, window-anchors
    /// and overlay-paints the WRAPPER, the wrapper places this dialog over its
    /// whole box, and exactly one modal is registered. The wrapped
    /// dialog FITS like every panel; the fourth value is its fit cache, which
    /// the wrapper's panel surface reads so painted panel and outside-click
    /// boundary stay one rect.
    pub(crate) fn into_wrapped(
        mut self,
    ) -> (
        Self,
        openapp_widget::ModalControl,
        openapp_widget::LayoutStyle,
        Signal<Option<Size>>,
    ) {
        let control = self.modal_control();
        self.wrapped = true;
        let sizing = self.sizing;
        // w5-62 — the wrapped dialog fits like every card; the wrapper reads
        // the SAME fit cache for its card surface, so the painted card and the
        // outside-click boundary stay one rect.
        let fit = self.fit_resolved.clone();
        (self, control, sizing, fit)
    }

    /// [`Self::into_wrapped`] for a wrapper that lays nothing
    /// over the panel (`alert` / `confirm`): the modal role moves to the
    /// wrapper exactly as there, but this dialog keeps fitting its panel to
    /// its own content and writes the returned fit cache, which the wrapper's
    /// outside-click surface reads.
    pub(crate) fn into_wrapped_fitting(
        mut self,
    ) -> (
        Self,
        openapp_widget::ModalControl,
        openapp_widget::LayoutStyle,
        Signal<Option<Size>>,
    ) {
        self.fits_itself = true;
        self.into_wrapped()
    }

    /// Override this widget's panel background, border, radius and shadow.
    /// Fields are reactive; unset fields retain the existing theme/state defaults.
    /// Padding overrides participate in the same content insets used by layout,
    /// preparation and overflow mapping.
    pub fn card_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.card_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Construct a `ModalDialog` with the given visibility signal +
    /// content widget.
    ///
    /// Defaults: empty title, no actions, no-op dismiss handler,
    /// `dismiss_on_escape = true`, `dismiss_on_outside_click = true`.
    /// The dialog mounts (pushes the focus scope + dialog stack
    /// entry) the first time `layout()` observes `visible == true`.
    ///
    /// **Dual-mode adoption.** With a
    /// live ambient build cx the body is inserted through the `insert_dyn`
    /// funnel AT CONSTRUCTION and only its arena id is stored
    /// (`content_child`); otherwise it is held by value until this
    /// ModalDialog is itself inserted into a [`WidgetArena`] and the
    /// retained [`Widget::register_children`] compat drain realizes it.
    /// Either way the body ends up a first-class arena node — reachable
    /// through the live `children()` walk, text-model/findable/drop-target
    /// registered, `own_id`-bound. Mirrors [`Dialog::new`].
    pub fn new(
        visible: impl Into<openapp_signals::SignalBinding<bool>>,
        content: impl Widget,
    ) -> Self {
        let visible = visible.into();
        let content = ChildSlot::new(content);
        Self {
            geometry_bounds: Default::default(),
            length_context: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            card_style: openapp_widget::SurfaceChrome::default(),
            content_padding: stock_content_padding(),
            title_gap: Cell::new(openapp_style::defaults::dialog_title_gap(
                &openapp_style::SpacingScale::baseline(),
            )),
            title: MaybeSignal::value(String::new()),
            content,

            actions: ChildList::new(),

            visible,
            dismiss_on_escape: true,
            dismiss_on_outside_click: true,
            wrapped: false,
            fits_itself: false,
            fit_resolved: Signal::new(None),
            default_button: None,
            default_activation: None,
            initial_focus_override: None,

            title_header: ChildSlot::default(),
            title_style: Rc::default(),
            #[cfg(any(test, feature = "__test-support"))]
            mount: RefCell::new(None),
            initial_visible_handled: Cell::new(false),
            // P3.7.8 default `None`; G14 — a non-empty `title` still
            // names + publishes the modal (name-from-content).
        }
    }

    /// Style the built-in title header — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part: its ink (unset: the
    /// inherited one) and its type size (unset or invalid: the theme's Title
    /// step). Stamped on the header `Text` as DECLARATIONS it resolves at its
    /// own node — never a snapshot of resolved values; reactive fields stay
    /// live after mounting. Order-free with [`Self::title`].
    pub fn title_style(self, style: openapp_widget::LabelStyle) -> Self {
        *self.title_style.borrow_mut() = style;
        self
    }

    /// Set the dialog's title — see [`Dialog::title`] for signature rationale.
    ///
    /// **Rendered header (framework-consistent).** A non-empty title is adopted
    /// as a real arena [`crate::Text`] child that the paint-walk draws in a
    /// reserved header band ABOVE the content (see
    /// [`Widget::structural_placement`]); a reactive `Signal<String>` title
    /// updates the rendered header live. The `MaybeSignal` is ALSO retained for
    /// the AccessKit name (name-from-content). An empty title renders no header
    /// (and reserves no band). Whether a header exists is decided from the value
    /// at set time: a title that starts empty and later becomes non-empty gets
    /// no header.
    pub fn title(mut self, title: impl Into<MaybeSignal<String>>) -> Self {
        let ms: MaybeSignal<String> = title.into();
        // Replace any prior header (replace semantics);
        // `adopt_title_header` is the shared dialog-family header adoption.
        replace_title_header(&mut self.title_header, &ms, self.title_style.clone());
        self.title = ms;
        self
    }

    /// **Append an action** (typically a [`crate::Button`]) after the actions
    /// declared before it (actions are a LIST).
    ///
    /// **Dual-mode adoption.** Each
    /// action routes through the same adoption boundary as the body (see
    /// [`Self::new`]): cx-live → inserted at construction, id stored in
    /// `actions`; otherwise value-held until the retained
    /// `register_children` drain.
    pub fn action(mut self, action: impl Widget + 'static) -> Self {
        self.actions.push(action);
        self
    }

    /// **Replace every action** with `actions`, in order. The
    /// displaced actions are DROPPED through the arena's deferred drop — none
    /// stays in the arena without a parent. The default action
    /// ([`Self::default_action`]) is not an action-list entry and stays.
    pub fn set_actions<W: Widget + 'static>(
        mut self,
        actions: impl IntoIterator<Item = W>,
    ) -> Self {
        self.actions.discard();
        for action in actions {
            self.actions.push(action);
        }
        self
    }

    /// **Declare the DEFAULT action**: `button` joins the action row
    /// (last, after the [`Self::action`]s — [`Self::set_actions`] never drops it) and is the
    /// dialog's default: it takes the initial focus when the dialog opens (a
    /// keyboard-opened dialog shows its focus ring, a click-opened one none),
    /// so Return activates it, and an unconsumed Return anywhere in the dialog
    /// (a single-line field, the chrome) runs it too — unless it is disabled.
    /// Rank, label and style are the ordinary [`crate::Button`] API. Declaring
    /// a second default replaces the first. [`Self::initial_focus`] can choose
    /// an input instead while retaining default activation.
    pub fn default_action(mut self, button: crate::button::Button) -> Self {
        self.default_activation = Some(button.activation());
        self.default_button = Some(button);
        self
    }

    /// Choose a descendant to focus whenever this modal opens.
    ///
    /// Resolve the target's canonical arena id at open time, for example from
    /// a text-field handle. Return `None` to fall back to the declared default
    /// action. This changes initial focus only; Return/default activation and
    /// focus restoration when the modal closes retain their usual behavior.
    pub fn initial_focus(
        mut self,
        target: impl Fn(&WidgetArena) -> Option<openapp_widget::WidgetId> + 'static,
    ) -> Self {
        self.initial_focus_override = Some(Rc::new(target));
        self
    }

    /// Configure the dismiss-on-Esc bit. Default `true` (platform
    /// convention). Pass `false` for "must click an action button"
    /// dialogs.
    pub fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.dismiss_on_escape = dismiss;
        self
    }

    /// Configure the dismiss-on-outside-click bit. Default `true`.
    /// Pass `false` to swallow outside-clicks (the click is
    /// consumed; the dialog stays open).
    pub fn dismiss_on_outside_click(mut self, dismiss: bool) -> Self {
        self.dismiss_on_outside_click = dismiss;
        self
    }

    // Content is measured at its intrinsic (max-content) width — give
    // width-dependent content a definite width.

    /// Returns the visibility signal. `Signal<T>` is an owning handle;
    /// `clone()` shares the cell, so the return is a cheap by-value
    /// handle (the reactive-signal contract).
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        self.visible.read_only()
    }
}

/// Free-function shorthand — equivalent to [`ModalDialog::new`].
pub fn modal_dialog(
    visible: impl Into<openapp_signals::SignalBinding<bool>>,
    content: impl Widget,
) -> ModalDialog {
    let visible = visible.into();
    ModalDialog::new(visible, content)
}

// ─────────────────────────────────────────────────────────────────────────
// ModalDialog — fit-content resolution (internal)
// ─────────────────────────────────────────────────────────────────────────

impl ModalDialog {
    /// Whether an action-button row is present (realized or still-pending).
    /// Each action's slot width: its SOLVED width (the button's intrinsic
    /// measure), floored at the old 80px slot — a fixed 80 crushed any label
    /// longer than ~9 characters flush against the button edges (the
    /// Support-Desk "Create ticket" finding). ONE measure for the placement
    /// and the fit.
    fn action_widths(&self, solved_children: &[openapp_widget::SolvedChild]) -> Vec<f32> {
        self.actions
            .references()
            .map(|child| {
                solved_children
                    .iter()
                    .find(|solved| solved.id == child.id())
                    .map(|child| child.size.width)
                    .filter(|w| w.is_finite() && *w > 0.0)
                    .unwrap_or(ACTION_MIN_WIDTH)
                    .max(ACTION_MIN_WIDTH)
            })
            .collect()
    }

    fn has_actions(&self) -> bool {
        !self.actions.ids().is_empty()
            || !self.actions.pending().is_empty()
            || self.default_button.is_some()
    }

    /// The action-row BAND reserved below the content in fit mode: the
    /// [`ACTION_ROW_HEIGHT`] plus a content-padding (`defaults::dialog_padding`) gap above it, or
    /// `0` when there are no actions.
    fn fit_action_band(&self, padding: f32) -> f32 {
        if self.has_actions() {
            ACTION_ROW_HEIGHT + padding
        } else {
            0.0
        }
    }

    /// Grow a measured content-intrinsic size by the dialog chrome — the
    /// content-padding (`defaults::dialog_padding`) inset on all sides, the `title_band` (the
    /// measured header + title gap (`defaults::dialog_title_gap`), or `0` when untitled) on top, and the
    /// action band on the bottom — into the fit TARGET fed to
    /// [`openapp_widget::dialog_fit_panel_rect`].
    ///
    /// The padding and the ramp are the HANDED cascade's
    /// (`structural_placement`'s argument), never the `LengthContext` stash.
    fn fit_target(
        &self,
        content: Size,
        title_band: f32,
        padding: f32,
        spacing: &openapp_style::SpacingScale,
    ) -> Size {
        self.card_style
            .box_insets(
                Insets::uniform(padding),
                openapp_style::Border::NONE,
                spacing,
            )
            .expand(Size {
                width: content.width,
                height: title_band + content.height + self.fit_action_band(padding),
            })
    }
}

/// **Fit means the content's INTRINSIC extent; greedy content
/// keeps the panel.** A content that solved at the full available extent on an
/// axis (a `scroll_area`, a fill widget — it has no intrinsic extent there)
/// would otherwise size the panel to the window; on that axis the panel keeps
/// the [`openapp_widget::DEFAULT_DIALOG_FRACTION`] share of the window, and
/// fits everywhere else. Returns `(width_greedy, height_greedy)`.
///
/// The dialog's measure solve lays its children out in ONE row (cross axis
/// `Start`, [`Widget::structural_children_align`]): on the HEIGHT (cross) axis
/// the content's own extent reaching the dialog's is greedy; on the WIDTH
/// (main) axis the children share the extent, so the row being FULL — the
/// solved widths summing to the dialog's — is greedy (a content wider than
/// the whole window shrinks to fill the row too, and keeps the panel likewise).
pub(crate) fn greedy_axes(
    content: Size,
    solved_children: &[openapp_widget::SolvedChild],
    available: Size,
) -> (bool, bool) {
    let row: f32 = solved_children.iter().map(|c| c.size.width).sum();
    (
        row >= available.width - 0.5,
        content.height >= available.height - 0.5,
    )
}

/// Replace each greedy axis of a fit `target` by the default
/// share of `window` (see [`greedy_axes`]).
pub(crate) fn cap_greedy(target: Size, greedy: (bool, bool), window: Size) -> Size {
    Size {
        width: if greedy.0 {
            window.width * openapp_widget::DEFAULT_DIALOG_FRACTION
        } else {
            target.width
        },
        height: if greedy.1 {
            window.height * openapp_widget::DEFAULT_DIALOG_FRACTION
        } else {
            target.height
        },
    }
}

/// The fit TARGET of a wrapped dialog's panel (`AboutDialog`): the
/// wrapper's own measured `content` grown by the stock chrome a
/// [`ModalDialog`] with actions reserves — the content padding on every side
/// plus the action band below — so the wrapper's panel fits exactly as a
/// ModalDialog's would.
pub(crate) fn wrapped_fit_target(content: Size, padding: f32) -> Size {
    Size {
        width: content.width + 2.0 * padding,
        height: content.height + 2.0 * padding + ACTION_ROW_HEIGHT + padding,
    }
}

/// Center a `size` in `window` — the exact centering
/// [`openapp_widget::dialog_panel_rect`] applies, so the fit READ sites land the
/// cached panel on the identical rect the WRITE site
/// ([`openapp_widget::dialog_fit_panel_rect`]) produced.
///
/// `pub(crate)` — shared with [`crate::FormDialog`]'s fit READ sites,
/// so both dialog families center their cached fit panel identically.
pub(crate) fn center_card_in<S>(
    window: openapp_geo::space::Rect<S>,
    size: Size,
) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            window.origin.x + (window.size.width - size.width) * 0.5,
            window.origin.y + (window.size.height - size.height) * 0.5,
        ),
        size,
    }
}

/// Replace the rendered title header through the dialog's one typed child slot.
/// A displaced mounted header is queued for the arena's normal teardown; an
/// empty title clears that same slot without reserving a header band.
pub(crate) fn replace_title_header(
    slot: &mut ChildSlot,
    ms: &MaybeSignal<String>,
    part: Rc<RefCell<openapp_widget::LabelStyle>>,
) {
    if ms.peek().is_empty() {
        slot.clear();
        return;
    }
    slot.replace(
        crate::text(ms.clone())
            .semantic_label(openapp_style::TypeStep::Title, part, None)
            .font_weight(openapp_style::FontWeight::Bold)
            .into_boxed_widget(),
    );
}

impl Renderable for ModalDialog {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        stamp_dialog_spacing(&self.content_padding, &self.title_gap, &ctx.theme);
        if !self.visible.peek() {
            return;
        }
        // **Phase 3.5 P3.5.4 (D5×L5 + D7×L5 sub-axes — FormDialog /
        // ModalDialog scrim + card chrome closure).** ModalDialog
        // paints a 3-layer card chrome:
        //
        //   Layer 1 (scrim). The theme's scrim (`defaults::scrim` of the
        //       painting node's theme) across the FULL bounds. The
        //       card-surface layer below
        //       overpaints the central region — visually the scrim
        //       shows only OUTSIDE the content rect.
        //
        //   Layer 2 (drop shadow). A REAL Gaussian drop shadow cast via
        //       `Painter::draw_shadow` (the same blurred primitive
        //       `Container::shadow` uses) from the card's rounded silhouette,
        //       sourced from `ctx.app_theme().dialog.base.shadow` (default
        //       `palette::DIALOG_SHADOW_SOFT`; `Some(Shadow::NONE)` disables).
        //
        //   Layer 3 (card surface). Rounded fill from the resolved
        //       `dialog` sub-theme's surface (the macOS-HIG elevated-pane
        //       palette, distinct from `theme.background`). Phase 5.7
        //       (Color Wiring, D1/D7, p57-07): reads
        //       `ctx.app_theme().dialog.base.background` via
        //       `theme_aware_dialog_card_bg` (NO luminance guess, NO
        //       `Some|None` dual read in the paint body); the helper
        //       falls back to `DEFAULT_CONTENT_BG` when the sub-theme
        //       carries no surface.
        //
        // Pre-P3.5.4 (main HEAD `82be6fa`) the body painted a flat
        // scrim + a flat opaque content-rect fill reading
        // `ctx.theme.background`. The 3-layer stack closes Gap A
        // (square corners), Gap B (no drop shadow), and Gap C
        // (theme.background was the wrong surface).
        //
        // **Fit (w5-62: always)** — the card rect comes from the mapping: the
        // same-frame-warm fit cache (the WRITE happened in
        // `structural_placement`, which the tick order runs before paint), else
        // — only on a cold, unmeasured frame — the declared/60%
        // `dialog_panel_rect`.
        let content_rect = ctx
            .mapping(self, bounds)
            .surface
            .expect("dialog declares its card surface");
        paint_modal_chrome(ctx, bounds, content_rect, &self.card_style);

        // Registered content and actions paint through the runtime traversal.
    }
}

impl openapp_widget::Sizable for ModalDialog {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl ModalDialog {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for ModalDialog {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for ModalDialog {
    /// The DEFAULT action: an unconsumed plain Return (a focused
    /// single-line field, the chrome) activates the declared default button.
    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        if is_default_action_key(event) && self.visible.peek() {
            if let Some(default) = &self.default_activation {
                if default.activate() {
                    return openapp_platform::EventResult::Handled;
                }
            }
        }
        openapp_platform::EventResult::Ignored
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        stamp_dialog_spacing(&self.content_padding, &self.title_gap, ctx.theme);
        if self.visible.get() {
            let card = match self.fit_resolved.get() {
                Some(size) => center_card_in(bounds, size),
                None => openapp_widget::dialog_panel_rect(bounds, &self.sizing),
            };
            self.card_style.prepare_box(
                ctx,
                card,
                self.card_style.box_insets(
                    Insets::uniform(self.content_padding.get()),
                    openapp_style::Border::NONE,
                    &self.length_context.cascade().spacing,
                ),
                ctx.app_theme.elevation.dialog,
            );
        }
    }

    fn paint_overflow(&self) -> Insets {
        self.card_style.overflow(palette::DIALOG_SHADOW_SOFT)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        self.card_style.ink_overflow()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// A mounted `ModalDialog` is WINDOW-anchored — its own box is always the
    /// full-window SCRIM (`anchor_modal_overlays` pins it to the window and the
    /// detached solve sizes it from this style). So its declared `LayoutStyle`
    /// describes the CARD, not the scrim box, and is consumed EXCLUSIVELY by
    /// [`openapp_widget::dialog_panel_rect`] (paint + `structural_placement` +
    /// the runtime outside-click feed). This override therefore returns the
    /// fill-window DEFAULT rather than delegating to
    /// `Sizable::into_layout_style` — exporting the panel `width`/`height` to
    /// taffy would DOUBLE-APPLY it (shrinking the scrim box, which then
    /// re-centers a second time in `structural_placement`). The `Sizable`
    /// builders still write `self.sizing`; only their taffy export is
    /// intercepted here.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        stamp_dialog_spacing(&self.content_padding, &self.title_gap, cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "ModalDialog"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-10` arena-sole-owner migration: report the
        // realized title + body + actions ids so the live arena `children()`
        // walk reaches them (hit-test / paint / a11y / find / teardown all
        // traverse this surface). The title header is reported FIRST (it renders
        // at the top band). Pre-drain (a direct, never-mounted use) all are
        // `None`/empty and the walk sees a leaf — the historical shape.
        if let Some(child) = &self.title_header.child() {
            out.push(child.id());
        }
        if let Some(child) = &self.content.child() {
            out.push(child.id());
        }
        for child in self.actions.references() {
            out.push(child.id());
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.title_header.realize(arena);
        self.content.realize(arena);
        // w5-62 — the default action joins the row last.
        if let Some(default) = self.default_button.take() {
            // Outside a build session: push as a pending value, then realize.
            let actions = &mut self.actions;
            openapp_widget::build_arena::paint_build(|| actions.push(default));
        }
        self.actions.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.title_header.forget(id);
        self.content.forget(id);
        self.actions.forget(id);
    }

    /// **The visibility gate for the arena-resident
    /// body (the ModalDialog-specific nuance).** The body +
    /// actions paint themselves down the runtime's `paint_subtree` walk
    /// under their own arena ids — which recurses regardless of this
    /// ModalDialog's own `!visible.peek()` paint early-return. So a HIDDEN
    /// modal would leak its registered children onto the screen. This
    /// clips the child subtree to an EMPTY band while hidden (the exact
    /// `FormDialog::clip_children` mechanism, `form_dialog.rs`), so the
    /// walk draws nothing for them; when visible it returns `None` and
    /// they paint at their `structural_placement` rects.
    ///
    /// PAINT-ONLY by design. `children()` stays unconditional (the body
    /// remains in the shadow/layout tree) so a visibility flip is a cheap
    /// re-paint, not a subtree rebuild. The HIT-TEST counterpart is
    /// [`Self::mapping`] (a closed modal must be pointer-transparent
    /// too, or it swallows clicks meant for the content beneath).
    fn mapping(&self) -> openapp_widget::Mapping {
        let surface = openapp_widget::MappingValue::<Option<Size>>::from(self.fit_resolved.clone())
            .zip::<openapp_widget::LayoutStyle>(self.sizing)
            .with_bounds(|(fit, sizing), bounds| {
                Some(match fit {
                    Some(size) => center_card_in(bounds, size),
                    None => openapp_widget::dialog_panel_rect(bounds, &sizing),
                })
            });
        let border = self
            .card_style
            .style
            .border
            .clone()
            .unwrap_or_else(|| openapp_style::Border::NONE.into());
        let clip = surface
            .clone()
            .zip::<openapp_style::Border>(border)
            .zip::<Insets>(content_padding_source(
                &self.content_padding,
                &self.card_style.style,
                &self.length_context,
            ))
            .with_bounds(|((surface, border), padding), _| {
                surface.and_then(|card| {
                    openapp_widget::box_overflow_clip(
                        card,
                        openapp_geo::BoxInsets::new(border.insets(), padding),
                    )
                })
            });
        openapp_widget::Mapping::new()
            .surface(surface)
            .clip(clip)
            .visible(self.visible.read_only())
    }

    /// **Pointer-transparency when closed (mirrors `FormDialog::hit_test_skip`).**
    /// A CLOSED `ModalDialog` left mounted in the tree still fills the window
    /// in committed bounds (`layout` returns `c.constrain(c.max)` regardless of
    /// visibility) and its body/action children are still hit-testable, so
    /// without this hook hit-testing would resolve every click to the invisible
    /// modal instead of the content beneath. Returning `!visible` makes
    /// `hit_test` skip the closed modal and its subtree; an OPEN modal returns
    /// `false` so its scrim captures clicks modally. The paint-side twin is
    /// [`Self::mapping`].
    /// **Modal lifecycle opt-in.** Returns the
    /// reactive state the runtime's per-frame
    /// [`openapp_widget::Runtime::reconcile_modal_dialogs`] needs to mount /
    /// unmount this dialog off its `visible` signal: the SINGLE-SOURCE-OF-
    /// TRUTH `visible` handle, the two dismiss-policy bits, a no-op every-close
    /// relay (a `ModalDialog` has nothing to relay — its close IS the `visible`
    /// write; `FormDialog` uses the relay for its cancel semantics), and this
    /// dialog's declared panel `LayoutStyle`
    /// (the runtime feeds it through [`openapp_widget::dialog_panel_rect`] to
    /// derive the centered-panel outside-click hit-test rect — the SAME
    /// derivation [`Self::paint`] + [`Self::structural_placement`] use). This is
    /// the production counterpart of the `__p3_12_mount`
    /// __test-support hook — the runtime reconcile reproduces its logic on the
    /// real frame loop.
    fn as_modal_control(&self) -> Option<openapp_widget::ModalControl> {
        if self.wrapped {
            return None;
        }
        Some(self.modal_control())
    }

    /// `WindowRooted`, and MEASURED twice. A modal's box is the
    /// WINDOW's: the runtime solves its panel in its own per-frame overlay
    /// tree and commits it at the window rect (`dialog_stack` /
    /// `modal_mounts`), wherever it is mounted.
    ///
    /// It declares no `Sequence` floor: on the dialog's MAIN-tree node a floor
    /// is a real `min_height` that displaces the dialog's siblings (two
    /// floored ModalDialogs in an app's main tree can shrink the whole app
    /// to a fraction of the window), and the dialog renders identically
    /// without one.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::window_rooted(
            "a modal scrim; the runtime commits its box at the window rect and solves its card in its own overlay tree, so a floor on its main-tree node only displaces its siblings",
        ))
    }

    /// Declare ModalDialog as a structural
    /// container (the `FormDialog` template): its body/action children are
    /// placed at an IMPERATIVE modal-panel rect (a function of this
    /// ModalDialog's own SOLVED box — the centered `dialog_content_rect`),
    /// so it returns an own-size-only `StructuralContainer` here (children
    /// EMPTY) and supplies the child placement POST-solve via
    /// [`Self::structural_placement`]. Pre-registration there is no child
    /// to place.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        if self.content.child().is_none()
            && self.actions.ids().is_empty()
            && self.title_header.child().is_none()
        {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **Stop the cross-axis stretch so `solved_children` reports each child's
    /// TRUE intrinsic size.** A `StructuralContainer` defaults to taffy's
    /// `Stretch` `align_items`, which fills its in-flow children to the
    /// container's (full-window) cross extent — so `structural_placement`'s
    /// `solved_children` would report a stretched size, not the intrinsic. This
    /// returns `Some(Start)` — the fit (every panel) needs the content's
    /// intrinsic, and a title header its measured line height (the
    /// [`crate::Toolbar`] `Some(Center)` idiom), so those reads are genuine.
    /// Inert once children are re-stamped `Absolute` by the post-solve pass, so
    /// it affects ONLY the `solved_children` measure.
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        // w5-62 — fit is always on, so the content's intrinsic is always read.
        Some(openapp_widget::AlignItems::Start)
    }

    /// **Driver-independent child placement at the
    /// modal panel rect.** The connected solve assigns this ModalDialog its
    /// own box (`own_solved_size`, the overlay area); this hook derives the
    /// body's inner rect + the action-row rects from it via the UNCHANGED
    /// `dialog_content_rect` + `inner_content_rect` geometry the inline
    /// paint used (behavior identical — only the INPUT moves from the
    /// paint-time `bounds` to the solved box). The post-window-solve
    /// structural-placement pass re-stamps each child `Absolute` at these
    /// rects; the runtime paint-walk then paints each under its own id.
    /// Declaration order matches [`Self::children`] (body, then actions).
    ///
    /// **Fit (every panel).** When the content
    /// child's intrinsic size is available in `solved_children` (guaranteed by
    /// the [`Self::structural_children_align`] `Start` override), the panel rect
    /// is derived from that measured size via
    /// [`openapp_widget::dialog_fit_panel_rect`] (content + chrome, clamped by
    /// the declared `min_*`/`max_*` + window) instead of the declared/60%
    /// `dialog_panel_rect`, and the resolved size is cached into
    /// `Self::fit_resolved` for the same-frame paint + outside-click feed
    /// readers. The content is then placed SNUG (its measured height, above the
    /// action band) so a fit panel with actions never overlaps them.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        if self.content.child().is_none()
            && self.actions.ids().is_empty()
            && self.title_header.child().is_none()
        {
            return None;
        }
        // Heat 1 / U5-14 — the insets are the HANDED cascade's ramp (the
        // `Widget::structural_placement` contract), not the stash the last
        // `layout_style_resolved` wrote.
        let spacing = &cascade.spacing;
        let padding = openapp_style::defaults::dialog_padding(spacing);
        let title_gap = openapp_style::defaults::dialog_title_gap(spacing);
        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        let solved = |id: WidgetId| {
            solved_children
                .iter()
                .find(|child| child.id == id)
                .map(|child| child.size)
        };

        // Title header — its measured line height (intrinsic, via the
        // `structural_children_align` `Start` override) + a title gap is the
        // BAND reserved at the top of the card, above the content. `0` untitled.
        let title_h = self
            .title_header
            .child()
            .and_then(|t| solved(t.id()))
            .map(|s| s.height)
            .unwrap_or(0.0);
        let title_band = if self.title_header.child().is_some() {
            title_h + title_gap
        } else {
            0.0
        };

        // Fit-content: measure the content intrinsic from `solved_children`,
        // resolve the fit card (chrome INCLUDES the title band), and cache it for
        // the same-frame READ sites (paint + the outside-click feed). Falls back
        // to the declared/60% card when fit is off or the content is unmeasured.
        let content_intrinsic = self.content.child().and_then(|c| solved(c.id()));
        // w5-62 — a WRAPPED dialog's card is its wrapper's (`AboutDialog`
        // lays its own rows over the card): the wrapper measures and writes the
        // shared fit cache, this dialog reads it.
        let content_rect = if self.wrapped && !self.fits_itself {
            match self.fit_resolved.peek() {
                Some(size) => center_card_in(bounds, size),
                None => openapp_widget::dialog_panel_rect(bounds, &self.sizing),
            }
        } else {
            match content_intrinsic {
                Some(ci) => {
                    // w5-62 — the fitted card holds its ACTION ROW too: its
                    // width is at least the row's (the measured slots + gaps),
                    // never a content-width card the buttons stick out of.
                    let widths = self.action_widths(solved_children);
                    let row_w = widths.iter().sum::<f32>()
                        + (widths.len().saturating_sub(1) as f32) * ACTION_SPACING;
                    let greedy = greedy_axes(ci, solved_children, own_solved_size);
                    let ci = Size {
                        width: ci.width.max(row_w),
                        height: ci.height,
                    };
                    let card = openapp_widget::dialog_fit_panel_rect(
                        bounds,
                        &self.sizing,
                        cap_greedy(
                            self.fit_target(ci, title_band, padding, spacing),
                            greedy,
                            bounds.size,
                        ),
                    );
                    self.fit_resolved.set_if_changed(Some(card.size));
                    card
                }
                // No content to measure — the declared/60% card (a cold frame).
                None => openapp_widget::dialog_panel_rect(bounds, &self.sizing),
            }
        };

        let inner = inner_content_rect(content_rect, &self.card_style, padding, spacing);
        let mut children = Vec::new();
        // Title header at the top of the inner rect (its own measured height).
        if let Some(child) = &self.title_header.child() {
            children.push(openapp_widget::StructuralChildPlacement::new(
                child.id(),
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: inner.origin,
                    size: Size {
                        width: inner.size.width,
                        height: title_h,
                    },
                },
            ));
        }
        // Content below the title band. Fit mode ALSO reserves the action band
        // at the bottom so content + actions never overlap; an untitled non-fit
        // modal keeps the full inner rect (byte-identical to HEAD).
        if let Some(child) = &self.content.child() {
            let action_band = self.fit_action_band(padding);
            let avail_h = (inner.size.height - title_band - action_band).max(0.0);
            children.push(openapp_widget::StructuralChildPlacement::new(
                child.id(),
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                        inner.origin.x,
                        inner.origin.y + title_band,
                    ),
                    size: Size {
                        width: inner.size.width,
                        height: avail_h,
                    },
                },
            ));
        }
        if !self.actions.ids().is_empty() {
            let action_inner = inner_content_rect(content_rect, &self.card_style, padding, spacing);
            let action_h = ACTION_ROW_HEIGHT;
            let action_y = action_inner.origin.y + action_inner.size.height - action_h;
            let action_spacing = ACTION_SPACING;
            let widths = self.action_widths(solved_children);
            let total_w: f32 = widths.iter().sum::<f32>()
                + ((self.actions.ids().len() - 1) as f32) * action_spacing;
            let mut x = action_inner.origin.x + action_inner.size.width - total_w;
            for (child, action_w) in self.actions.references().zip(widths) {
                children.push(openapp_widget::StructuralChildPlacement::visual(
                    child.id(),
                    direction.visual(
                        action_inner,
                        openapp_geo::space::Rect::<openapp_geo::space::Local> {
                            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                x, action_y,
                            ),
                            size: Size {
                                width: action_w,
                                height: action_h,
                            },
                        },
                    ),
                    false,
                ));
                x += action_w + action_spacing;
            }
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` when a declared role /
    /// [`ModalDialog::accessibility_label`](openapp_widget::Accessible::accessibility_label) opted the modal dialog into AT
    /// publishing **OR the dialog has a visible `title`**
    /// (name-from-content — a titled modal names itself with zero a11y
    /// calls). The published node carries
    /// `state.is_modal = true` per the AccessKit modal-flag semantic —
    /// load-bearing for AT focus traversal confinement.
    ///
    /// The announced name resolves in priority: the explicit
    /// [`ModalDialog::accessibility_label`](openapp_widget::Accessible::accessibility_label) override FIRST, else the
    /// dialog's `title` (empty-aware), else `None`. A truly-untitled
    /// `ModalDialog` with no a11y builder still publishes nothing (nothing
    /// to name; `a11y_audit` flags it).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        dialog_node(self.title.get(), self.ax.opted_in(), true)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Test-support runtime-integration hooks
// ─────────────────────────────────────────────────────────────────────────

#[cfg(any(test, feature = "__test-support"))]
impl ModalDialog {
    /// **Test-support — mount the dialog on a runtime.**
    ///
    /// Production code drives mount/unmount via the
    /// `Renderable::layout` body's `visible.get()` subscription +
    /// the runtime's per-frame flush. Tests that exercise the
    /// dismissal infrastructure directly call this hook to push the
    /// scope + dialog-stack entry without spinning a full frame
    /// loop.
    ///
    /// The mount records a [`ModalMount`] on the widget; subsequent
    /// [`Self::__p3_12_unmount`] calls reverse it (pop the scope +
    /// dialog-stack entry).
    ///
    /// `#[doc(hidden) pub` per the same discipline as Sidebar's
    /// `__p3_11_*` accessors.
    // api-plumbing-drop: `Runtime` is off the app surface; these hooks were
    // documented as __test-support and are now gated so.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn __p3_12_mount(&self, runtime: &mut openapp_widget::Runtime, dialog_widget_id: WidgetId) {
        if self.__p3_12_is_mounted() {
            return;
        }
        let visible_handle = self.visible.clone();
        // Card `w5-179`: the runtime keeps the owner record (scope, dialog
        // entry, pre-dialog focus) — one delegation.
        let Some((dialog_id, live)) = runtime.mount_hook_dialog(
            dialog_widget_id,
            OverlayDismissPolicy::new(self.dismiss_on_escape, self.dismiss_on_outside_click),
            Box::new(move || {
                // Set the visibility signal to false — the canonical
                // single-source-of-truth dismissal AND the close
                // notification (owner ruling #1).
                visible_handle.set(false);
            }),
        ) else {
            return;
        };
        *self.mount.borrow_mut() = Some(ModalMount {
            root: dialog_widget_id,
            dialog_id,
            live,
        });
    }

    /// **Test-support — unmount the dialog from a runtime.**
    ///
    /// Pops the focus scope + dialog-stack entry minted by
    /// [`Self::__p3_12_mount`]. Idempotent — no-op if not currently
    /// mounted.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p3_12_unmount(&self, runtime: &mut openapp_widget::Runtime) {
        let Some(mount) = self.mount.borrow_mut().take() else {
            return;
        };
        // Card `w5-179`: the runtime's one ending — the scope + dialog-stack
        // entry by id, and the focus-restore-on-dismiss (P4.9.7 / restore-8:
        // the pre-dialog widget, when it is still resident). A no-op when
        // the root's removal already ended it.
        let _ = runtime.unmount_hook_dialog(mount.root);
    }

    /// **Test-support — register the dialog's content rect with the
    /// runtime's dialog stack.** Tests call this to seed the
    /// outside-click hit-test bounds without driving a full layout
    /// pass.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __p3_12_set_content_bounds(&self, runtime: &openapp_widget::Runtime, bounds: Rect) {
        let mount_ref = self.mount.borrow();
        if let Some(mount) = mount_ref.as_ref().filter(|m| m.live.get()) {
            runtime.set_dialog_bounds(mount.dialog_id, bounds);
        }
    }

    /// **Test-support — is the dialog currently mounted (scope pushed)?**
    #[doc(hidden)]
    pub fn __p3_12_is_mounted(&self) -> bool {
        self.mount.borrow().as_ref().is_some_and(|m| m.live.get())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Geometry helpers (v0.1 fixed layout — see paint() rustdoc)
// ─────────────────────────────────────────────────────────────────────────

/// Inner-content rect inset from the dialog content rect by the content
/// `padding` on all sides.
fn inner_content_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
    style: &openapp_widget::SurfaceChrome,
    padding: f32,
    spacing: &openapp_style::SpacingScale,
) -> openapp_geo::space::Rect<S> {
    style
        .box_insets(
            Insets::uniform(padding),
            openapp_style::Border::NONE,
            spacing,
        )
        .content_rect(bounds)
}

/// The resolved part padding as a mapping input (read on every evaluation).
fn content_padding_source(
    cell: &Rc<Cell<f32>>,
    style: &openapp_widget::SurfaceStyle,
    context: &crate::typography::LengthContext,
) -> MaybeSignal<Insets> {
    let cell = Rc::clone(cell);
    let style = style.clone();
    let context = context.clone();
    MaybeSignal::computed(move || {
        style.resolve_padding(Insets::uniform(cell.get()), &context.cascade().spacing)
    })
}

/// Stamp a dialog's content padding and title gap from the covering cascade's
/// spacing ramp.
fn stamp_dialog_spacing(
    padding: &Cell<f32>,
    title_gap: &Cell<f32>,
    style: &openapp_style::ComputedStyle,
) {
    padding.set(openapp_style::defaults::dialog_padding(&style.spacing));
    title_gap.set(openapp_style::defaults::dialog_title_gap(&style.spacing));
}

/// Dialog content rect for a `ModalDialog` at the DEFAULT (unsized) panel —
/// centered + sized to 60% of the bounds.
///
/// This is the no-sizing case of the shared
/// [`openapp_widget::dialog_panel_rect`] derivation (the SINGLE source of truth
/// for the panel rect, honored by paint + child placement + the runtime
/// outside-click feed). A `ModalDialog` / `FormDialog` that declares a `LayoutStyle`
/// (`.width()/.height()/.min_*()/.max_*()`) routes through `dialog_panel_rect`
/// with that sizing; this helper is the `LayoutStyle::default()` slice, kept
/// for callers (e.g. `AboutDialog`) that mirror the default panel geometry.
pub fn dialog_content_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    openapp_widget::dialog_panel_rect(bounds, &openapp_widget::LayoutStyle::default())
}

// **Phase 3.5 P3.5.4 retirement note.** The historical
// `theme_aware_dialog_content_bg` helper (P3.3.7d Class E #25 widget-
// paint sub-axis closure) was retired in P3.5.4 because all three
// dialog families now paint the card surface via the new
// `theme_aware_dialog_card_bg` chrome path. (Phase 5.7 / p57-07
// further moved that path's surface SOURCE from the cascade-root
// `theme.surface` to the resolved `dialog` sub-theme
// `ctx.app_theme().dialog.base.background` — see the helper rustdoc.)
// The P3.3.7d theme.background read no longer has a call site. The
// retirement is closure-sharing-protocol-compatible: the chrome
// closure SUPERSEDES the prior pure-fill cascade (the new card
// surface IS the theme-aware fill, but routed through `theme.surface`
// rather than `theme.background` per macOS-HIG elevation distinction).
// Pre-fix callers (Dialog / ModalDialog / FormDialog) now route
// through `paint_card_chrome_around` / `paint_modal_chrome` instead.
// See the seam_d3_l5_* test atomic updates for the closure-sharing
// expected-value flips per protocol §5.

/// Compute the panel-surface `Paint` for a dialog's content rect from a
/// dialog-surface `Paint`.
///
/// Returns `Paint::Solid(theme_surface)` when an opaque surface is
/// present; falls back to the legacy `DEFAULT_CONTENT_BG = #FAFAFCFF`
/// when the surface is `Paint::TRANSPARENT`.
///
/// The `theme_surface`
/// argument is now sourced from the resolved `dialog` sub-theme —
/// `ctx.app_theme().dialog.base.background` (mapped to
/// `Paint::TRANSPARENT` when the sub-theme carries no surface) — NOT
/// the (since retired) cascade-root copy of the `surface` role. This wires the
/// previously-dead `DialogTheme` sub-theme + accent half. The fallback
/// arm (→ `DEFAULT_CONTENT_BG`) covers a sub-theme with a transparent /
/// absent surface.
/// For the default `Theme::light()/dark()` the resolved dialog
/// surface (`NEUTRAL_SURFACE_WHITE/DARK`) equals
/// `theme.surface`, so the default panel pixel is the surface role's.
///
/// Used by:
/// - [`Dialog::paint`] via [`paint_card_chrome_around`]
/// - [`ModalDialog::paint`] via [`paint_card_chrome_around`]
/// - `FormDialog::paint` via [`paint_card_chrome_around`]
///   (`crates/openapp-widgets/src/form_dialog.rs`)
pub(crate) fn theme_aware_dialog_card_bg(theme_surface: &Paint) -> Paint {
    if theme_surface.solid_color().is_some_and(|c| c.a() != 0) {
        theme_surface.clone()
    } else {
        Paint::Solid(DEFAULT_CONTENT_BG)
    }
}

/// Paint the modal-dialog 3-layer chrome stack — scrim across full
/// `bounds`, then drop shadow + rounded panel surface around
/// `card_rect`.
///
/// Composition surface
/// for [`ModalDialog::paint`] and `FormDialog::paint`
/// (`crates/openapp-widgets/src/form_dialog.rs`) — both modal
/// surfaces share identical chrome so their visual contracts stay
/// byte-equivalent. The scrim is `defaults::scrim` of the painting node's
/// theme; the panel chrome delegates to
/// [`paint_card_chrome_around`].
pub(crate) fn paint_modal_chrome(
    ctx: &mut PaintCtx<'_>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    card_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    style: &openapp_widget::SurfaceChrome,
) {
    let scrim = Paint::Solid(openapp_style::defaults::scrim(ctx.app_theme()));
    ctx.painter.fill_rect(bounds, &scrim);
    paint_card_chrome_around(ctx, card_rect, style);
}

/// Paint the dialog panel using its theme defaults and reactive part overrides.
/// One resolved radius feeds the shadow silhouette, fill and border. The default
/// surface retains its opaque fallback; an explicit background is honored as-is.
pub(crate) fn paint_card_chrome_around(
    ctx: &mut PaintCtx<'_>,
    card_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    style: &openapp_widget::SurfaceChrome,
) {
    let defaults = openapp_style::defaults::dialog_surface(ctx.app_theme());
    let radius = style.radius(
        defaults
            .corner_radius
            .map_or(0.0, |radius| radius.resolve(&ctx.theme.radius)),
        &ctx.theme.radius,
    );
    let default_surface = defaults
        .background
        .map_or(Paint::TRANSPARENT, |b| b.resolve(ctx.app_theme()));
    let background = style.background(
        theme_aware_dialog_card_bg(&default_surface),
        ctx.app_theme(),
    );
    let border = style.resolved_border(
        defaults.border.unwrap_or(openapp_style::Border::NONE),
        ctx.app_theme(),
    );
    style.paint_shadow(
        ctx,
        card_rect,
        radius,
        defaults
            .shadow
            .unwrap_or(palette::DIALOG_SHADOW_SOFT.into()),
    );
    ctx.painter.fill_rrect(card_rect, radius, &background);
    style.paint_border(ctx, card_rect, radius, border);
}

#[cfg(test)]
mod content_region_characterization {
    use super::*;
    #[test]
    fn region_baseline_dialog_padding_is_symmetric() {
        assert_eq!(
            inner_content_rect(
                Rect::new(10.0, 20.0, 100.0, 80.0),
                &openapp_widget::SurfaceChrome::default(),
                openapp_style::defaults::dialog_padding(&openapp_style::SpacingScale::baseline()),
                &openapp_style::SpacingScale::baseline()
            ),
            Rect::new(26.0, 36.0, 68.0, 48.0)
        );
    }
    #[test]
    fn region_baseline_dialog_empty_content_stays_in_bounds() {
        assert_eq!(
            inner_content_rect(
                Rect::new(0.0, 0.0, 4.0, 4.0),
                &openapp_widget::SurfaceChrome::default(),
                openapp_style::defaults::dialog_padding(&openapp_style::SpacingScale::baseline()),
                &openapp_style::SpacingScale::baseline()
            ),
            Rect::new(4.0, 4.0, 0.0, 0.0)
        );
    }
}

#[cfg(test)]
mod unified_dialog_node_tests {
    #[test]
    fn publication_gate_name_and_modal_flag_are_independent() {
        for modal in [false, true] {
            assert!(super::dialog_node(String::new(), false, modal).is_none());
            let opted = super::dialog_node(String::new(), true, modal).unwrap();
            assert_eq!(opted.name, None);
            assert_eq!(opted.role, openapp_a11y::AxRole::Dialog);
            assert_eq!(opted.state.is_modal, modal);
            let titled = super::dialog_node("Title".into(), false, modal).unwrap();
            assert_eq!(titled.name.as_deref(), Some("Title"));
            assert_eq!(titled.state.is_modal, modal);
        }
    }
}
