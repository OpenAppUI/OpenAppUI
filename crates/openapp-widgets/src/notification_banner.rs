//! [`NotificationBanner`] — a page-level inline banner that reports a message
//! at a severity.
//!
//! `NotificationBanner` is the in-content-flow notification surface a pro
//! app reaches for: a wide, short band placed inline at the top of a page
//! ("You have unsaved changes. [Save] [Discard]", persistent error info
//! bars), distinct from the window-level [`crate::ToastQueue`] overlay
//! (`toast.rs`). It carries a reactive `message`, a [`Severity`] `level`
//! that selects the accent color, a self-managed `visible: openapp_signals::SignalBinding<bool>`
//! show/hide gate, and optional dismiss / inline-action affordances.
//!
//! # State model (state lives in signals)
//!
//! The show/hide bit is held in a [`Signal<bool>`] handle, NOT a
//! `bool`/`Cell<bool>` widget field — all three trait methods take
//! `&self`. The banner reads `visible.get()` at the TOP of its own
//! [`Renderable::paint`] (the self-managing `RadioGroup`/`DisclosureGroup`/
//! `Checkbox` idiom) and early-returns — recording ZERO drawing primitives
//! — when it is `false`. It is **NOT** wrapped in a `dynamic()`/`show()`
//! reactive-swap node: those are DEAD on the real prod mount path (the
//! react-gap P0 fence), so visibility MUST be a `Signal` read in the
//! widget's own paint.
//!
//! # Entrance / exit animation (the Toast slide-in lifecycle)
//!
//! Showing or hiding the banner (a `visible` flip during the session) plays a
//! ~250ms EaseOut slide: the band drops DOWN into its layout slot on show and
//! slides back UP off the top edge on hide, mirroring the `Toast` slide-in
//! (`toast.rs`, `ActiveToast::slide_in`). The slide is an
//! [`openapp_widget::Animated<f32>`] fraction (`0.0` off-slot / invisible →
//! `1.0` resting) minted lazily on the first `paint` inside a widget-owned
//! [`openapp_signals::SignalScope`] — so the wrapped `Signal<f32>` cell is
//! swept when the banner drops (the TOAST-LEAK #4 lifetime discipline) and the
//! framework animation tick self-heals a torn-down target scope (416254f99), so
//! a banner removed mid-slide never panics.
//!
//! Two properties keep the animation unobtrusive and regression-safe:
//!
//! - **Reduce-motion honored.** `Animated::animate_to` snaps under the
//!   `reduce_motion` accessibility pref, so the show/hide is instant for users
//!   who ask for it.
//! - **No entrance flourish on initial mount.** The FIRST paint SNAPS the
//!   slide to the resting fraction for the starting visibility; a banner
//!   constructed already-visible renders byte-identically to the pre-animation
//!   widget (only a genuine mid-session `visible` transition animates). The
//!   slide offsets only the painted BAND — the layout slot and the dismiss /
//!   action hit-test bounds are unchanged.
//!
//! # Severity accent (reuse the shipped [`Severity`])
//!
//! The `level` is the ALREADY-shipped [`Severity`] enum (`badge.rs`),
//! NOT a redundant `BannerLevel`. The accent band and its ink are the
//! theme's severity role pair — the SAME `Severity::fill_and_ink` mapping
//! the Badge uses, so the Badge / Toast / Banner "notification" surfaces
//! share one colour identity and follow the painting theme:
//!
//! - [`Severity::Info`]    → `info` / `on_info`
//! - [`Severity::Success`] → `success` / `on_success`
//! - [`Severity::Warning`] → `warning` / `on_warning`
//! - [`Severity::Error`]   → `error` / `on_error`
//!
//! # Accessibility — reuses the existing `AxRole::Alert`
//!
//! The banner publishes [`openapp_a11y::AxRole::Alert`] (the same role
//! `Toast` publishes — there is no `AxRole::Status`) with the message as
//! the AT name and `AxState.live_region` keyed by severity (Polite for
//! Info/Success, Assertive for Warning/Error). NO new `AxRole` variant +
//! NO `openapp-a11y` edit. A hidden banner (`visible == false`) suppresses
//! its AT node (returns `None`), consistent with the paint gate.
//!
//! # Construct
//!
//! Via [`notification_banner`] (free-fn shorthand) or
//! [`NotificationBanner::new`]:
//!
//! ```ignore
//! use openapp_widgets::{notification_banner, Severity};
//! use openapp_signals::Signal;
//!
//! let visible = Signal::new(true);
//! notification_banner("You have unsaved changes.")
//!     .level(Severity::Warning)
//!     .visible(visible)
//!     .dismissible(true);
//! ```

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Insets, Size};
use openapp_paint::{Color, Paint, Paragraph, ParagraphPlacement as _, TextBox};
use openapp_signals::{Signal, SignalScope};
use openapp_text::LaidOutParagraph;
use openapp_widget::{
    motion_animated, Animated, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent,
    Widget,
};

// Re-use the shipped Severity vocabulary (badge.rs:125) — NO `BannerLevel`.
use crate::badge::Severity;

/// A page-level inline severity banner.
///
/// The show/hide bit is signal-backed ([`Signal<bool>`], bound via
/// [`Self::visible`]); the widget holds the
/// signal handle, not a `bool` field, and all trait methods take `&self`.
/// See the module docs for the self-managing `visible` gate (the
/// react-gap P0 fence), the [`Severity`] → accent mapping, and the
/// `AxRole::Alert` a11y publish.
///
/// Construct via [`notification_banner`] (free-fn shorthand) or
/// [`NotificationBanner::new`].
pub struct NotificationBanner {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The message part ([`Self::card_style`]) — the same anatomy and
    /// name as `Toast::card_style`.
    card_style: openapp_widget::SurfaceStyle,
    /// The ACTION part ([`Self::action_style`]): the pill and
    /// its label's ink + type size — one part, one door.
    action_style: openapp_widget::InkSurfaceStyle,
    /// Reactive message text. `impl Into<MaybeSignal<String>>`.
    /// Read via `.get()` in paint to auto-subscribe.
    message: MaybeSignal<String>,

    /// Severity → accent color. The shipped [`Severity`] (`badge.rs:125`),
    /// NOT a `BannerLevel`. Default [`Severity::Info`].
    level: Severity,

    /// The show/hide gate. Caller-owned when [`Self::visible`] is called,
    /// else an internally-minted `Signal::new(true)`. Read at the TOP of
    /// `paint` — the self-managing idiom (NOT a reactive-swap node).
    visible: openapp_signals::SignalBinding<bool>,

    /// Show the dismiss affordance (the trailing X). Clicking it sets
    /// `visible` → false. Default `false`.
    dismissible: bool,
    /// Optional single inline action LABEL (the Toast `.action` idiom); a
    /// banner has at most one action. The press is the
    /// [`Self::action_activated`] event, not a stored closure.
    action_label: Option<openapp_widget::MaybeSignal<String>>,
    /// The lazily-minted event behind [`Self::action_activated`].
    action_activated: crate::lazy_event::LazyEvent<()>,
    action_button: openapp_widget::ChildSlot<crate::button::Button>,
    dismiss_button: openapp_widget::ChildSlot<crate::button::Button>,
    control_subscriptions: Vec<openapp_signals::EventSubscription>,

    /// Per-paint paragraph cache for the message (mirrors
    /// `Checkbox::cached_label`). `RefCell` per the framework's
    /// interior-mutability discipline — `paint` is `&self`.
    cached_message: crate::typography::LabelCache,

    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_actions: Rc<openapp_widget::PreparedGeometry<(SpaceRect<Local>, SpaceRect<Local>)>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// **Entrance / exit slide animation (the Toast slide-in lifecycle,
    /// `toast.rs` `ActiveToast`).** Lazily minted on the first `paint`
    /// (`animated()` needs the animation-registry scope, which the runtime
    /// installs around the paint pass — the SegmentedControl / DisclosureGroup
    /// paint-mint precedent, `runtime.rs:18318`). Holds an [`Animated<f32>`]
    /// slide fraction `0.0` (fully off the top edge, invisible) → `1.0`
    /// (resting in its layout slot), driven ~250ms EaseOut. The fraction is
    /// minted inside a widget-owned [`SignalScope`] so the wrapped `Signal<f32>`
    /// cell is swept when the banner drops (mirrors `ActiveToast::scope`, the
    /// TOAST-LEAK #4 fix) rather than leaking into the outer app scope. `None`
    /// until the first paint. See [`BannerAnim`] for the drop-order contract.
    anim: RefCell<Option<BannerAnim>>,

    /// The visibility bit as of the PREVIOUS paint (`None` before the first
    /// paint). `paint` compares `visible.get()` against this to detect a
    /// genuine show/hide *transition* and kick the slide — the banner never
    /// receives a callback when its caller-owned `visible` signal flips, so
    /// the transition edge is recovered from the paint-observed value. On the
    /// first paint the slide is SNAPPED to the resting fraction for the
    /// current visibility (no entrance flourish on initial mount), so a banner
    /// constructed already-visible renders byte-identically to the
    /// pre-animation widget.
    last_prepared_visible: Cell<Option<bool>>,

    /// The band height as of the last layout / measure (theme-derived), cached
    /// so [`Widget::paint_overflow`] can report the band's max upward slide
    /// travel WITHOUT a theme handle.
    ///
    /// **LOAD-BEARING (the settled-hidden-cull fence).** A settled-hidden
    /// banner collapses its layout slot to ZERO height, and the
    /// runtime's damage-skip fast filter culls a ZERO-AREA rect — it intersects
    /// nothing — which would suppress the hidden banner's paint body entirely.
    /// A never-painted banner cannot record its hidden state (`last_prepared_visible`)
    /// nor mint the slide, so a later show would SNAP to rest instead of
    /// animating the entrance (the `CommandPalette` zero-slot-overlay
    /// precedent, `command_palette.rs`: "its paint never ran at all, so it
    /// could not even establish the visibility-signal subscription"). Reporting
    /// a NON-ZERO `paint_overflow` inflates the skip filter's bounds so the
    /// paint body still runs while the slot is collapsed. The value doubles as
    /// the correct slide-ink outset: the entrance/exit band inks up to a full
    /// band-height ABOVE its slot, so `band_h` is exactly the max travel.
    /// Seeded at the message-independent inset floor; refined to the real band
    /// on every layout / measure (both run before paint).
    last_band_h: Cell<f32>,
}

/// The banner's entrance/exit slide state — an [`Animated<f32>`] fraction plus
/// the [`SignalScope`] its wrapped `Signal<f32>` cell is minted under.
///
/// **Drop order is load-bearing (mirrors `ActiveToast`, `toast.rs`).** `slide`
/// is declared BEFORE `scope` so the [`Animated<f32>`] handle drops FIRST — its
/// `Drop` deregisters the animation-registry tickable — BEFORE `scope`'s
/// [`SignalScope::drop`] sweeps the underlying `Signal<f32>` graph cell. Nothing
/// holds a handle to the freed cell at sweep time. Reversing the order would let
/// the scope reclaim the cell while the tickable is still registered.
struct BannerAnim {
    /// Slide fraction `0.0` (off-slot, invisible) → `1.0` (resting). Drops FIRST.
    slide: Animated<f32>,
    /// Owns the disposable scope the `slide` `Signal<f32>` cell is bound to.
    /// `#[allow(dead_code)]`: load-bearing purely for its `Drop` (the cell
    /// sweep) — never read, which the dead-code lint cannot see through.
    #[allow(dead_code)]
    scope: SignalScope,
}

impl NotificationBanner {
    fn action_geometry(&self) -> (SpaceRect<Local>, SpaceRect<Local>) {
        self.prepared_actions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn action_rect_for_test(&self) -> SpaceRect<Local> {
        self.action_geometry().1
    }

    /// Construct a banner with the given message.
    ///
    /// Provisions an **internal** `Signal<bool>` defaulting to `true`
    /// ("shown" on first paint). Supply [`Self::visible`] to bind a
    /// caller-owned signal instead. Default [`Severity::Info`].
    pub fn new(message: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            card_style: openapp_widget::SurfaceStyle::new(),
            action_style: openapp_widget::InkSurfaceStyle::new(),
            message: message.into(),
            level: Severity::Info,
            // Self-managed default — internal signal seeded "shown". A
            // subsequent `.visible(sig)` replaces this with the caller's
            // signal (the old internal signal is then dropped with the
            // owning scope).
            visible: Signal::new(true).into(),
            dismissible: false,

            action_label: None,
            action_activated: crate::lazy_event::LazyEvent::new(),
            action_button: Default::default(),
            dismiss_button: Default::default(),
            control_subscriptions: Vec::new(),
            cached_message: crate::typography::LabelCache::default(),
            geometry_bounds: Default::default(),
            prepared_actions: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            // Lazily minted on the first paint (needs the paint-pass animation
            // scope). `None` until then.
            anim: RefCell::new(None),
            last_prepared_visible: Cell::new(None),
            // Seeded at the message-independent band floor (`2·CONTENT_INSET`,
            // always ≤ the real `band_h = line_h + 2·CONTENT_INSET`) so the
            // very first paint is never culled even before a theme-bearing
            // layout / measure has refined it.
            last_band_h: Cell::new(
                2.0 * openapp_style::defaults::banner_padding(
                    &openapp_style::SpacingScale::baseline(),
                ),
            ),
        }
    }

    /// Style the message CARD — the rounded band the banner paints — through
    /// the shared fill kind (the same part name as `Toast::card_style`, whose
    /// box does take a padding). Stock look: the severity role's fill, a 1 px
    /// [`openapp_style::defaults::border`] boundary (some severity fills fail
    /// 3:1 against the page by themselves), and a corner of 18% of the band
    /// height. Unset fields keep the stock values; every field is reactive.
    /// A [`FillStyle`](openapp_widget::FillStyle): the banner's content inset
    /// is its own, so the kind has no padding.
    pub fn card_style(mut self, style: openapp_widget::FillStyle) -> Self {
        self.card_style = style.into();
        self
    }

    /// Style the inline ACTION — one [`InkSurfaceStyle`](openapp_widget::InkSurfaceStyle)
    /// part: the pill behind the label (stock: the severity
    /// band's own ink at `stock_literals::BANNER_ACTION_FILL_ALPHA`, a capsule, no
    /// border, no shadow) and the label's ink (stock: the band's) and type size
    /// (stock: the live Body step), the size read by the pill's
    /// measure AND the label's paint. Unset fields keep the stock values; every
    /// field is reactive. An [`InkFillStyle`](openapp_widget::InkFillStyle):
    /// the pill's inset is its label's, so the kind has no padding.
    pub fn action_style(mut self, style: openapp_widget::InkFillStyle) -> Self {
        self.action_style = style.into();
        self
    }

    /// Set the severity level → accent color (REUSE the shipped
    /// [`Severity`], no `BannerLevel`). Default [`Severity::Info`].
    pub fn level(mut self, level: Severity) -> Self {
        self.level = level;
        self
    }

    /// Bind the show/hide gate to a caller-owned `Signal<bool>`. The
    /// supplied signal IS the source of truth: `paint()` reads it (the
    /// self-managing gate) and the dismiss affordance writes `false` back
    /// to it, so any other reader observes the dismiss.
    pub fn visible(mut self, visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self {
        let visible = visible.into();
        self.visible = visible;
        self
    }

    /// Show the dismiss affordance (the trailing X). Clicking it sets the
    /// bound `visible` → false — the falling edge of that Signal is the
    /// dismiss notification (observe the Signal you bound via
    /// [`Self::visible`] with an `effect`).
    /// Default `false`.
    pub fn dismissible(mut self, dismissible: bool) -> Self {
        self.dismissible = dismissible;
        self
    }

    /// Register an optional inline action button labelled `label` (the Toast
    /// `.action` idiom). ONE action slot — a second call replaces the
    /// label. Observe the press through
    /// [`Self::action_activated`].
    pub fn action(mut self, label: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        self.action_label = Some(label.into());
        self
    }

    /// **The inline action's event.** Fires once
    /// per press inside the DRAWN action button (the trailing `action_rect`,
    /// never the whole band). Delivered at the next flush like every
    /// `Event`; every call returns the same handle (lazily minted on the
    /// first call). Take it before the banner enters the tree and `listen`
    /// (or hold the guard `subscribe` returns, for an earlier end).
    pub fn action_activated(&self) -> openapp_signals::Event<()> {
        self.action_activated.get()
    }

    /// The accent (background) colour and its ink for this banner's
    /// severity — the theme's role pair (`Severity::fill_and_ink`).
    fn accent_and_ink(&self, theme: &openapp_style::Theme) -> (Color, Color) {
        self.level.fill_and_ink(theme)
    }

    /// Lazily mint the entrance/exit slide [`Animated<f32>`], seeded at
    /// `initial`, inside a fresh widget-owned [`SignalScope`]. A no-op once
    /// minted (the fraction persists across every show/hide toggle so
    /// `animate_to` reverses in place — NO per-toggle allocation). Mirrors the
    /// `ActiveToast::new` mint (`toast.rs`): `animated()` calls `Signal::new`,
    /// which binds the wrapped `Signal<f32>` cell to whatever `SignalScope` is
    /// on the thread-local stack at mint time; running the mint inside
    /// `scope.run(...)` binds it to THIS banner's disposable scope so the cell
    /// is swept when the banner drops instead of leaking into the outer app
    /// scope. Called from `paint`, where the runtime has the animation-registry
    /// scope installed (`runtime.rs:18318`) so the new track registers and
    /// ticks.
    fn ensure_slide(&self, initial: f32) {
        let mut slot = self.anim.borrow_mut();
        if slot.is_none() {
            let scope = SignalScope::new();
            let slide = scope.run(|| motion_animated::<f32>(initial));
            *slot = Some(BannerAnim { slide, scope });
        }
    }

    /// Test-only: the current entrance/exit slide fraction (`0.0` fully off the
    /// top edge → `1.0` resting), or the resting fraction for the current
    /// visibility before the first paint mints the slide. Read via non-
    /// subscribing `peek()` so a test probe does not perturb the reactive
    /// graph. Mirrors `ToastQueue::slide_in_value`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn slide_fraction_for_test(&self) -> f32 {
        self.anim
            .borrow()
            .as_ref()
            .map(|a| a.slide.value_signal().peek())
            .unwrap_or(if self.visible.peek() { 1.0 } else { 0.0 })
    }

    /// Test-only: whether the entrance/exit slide is currently running (a
    /// show/hide toggle in flight, not yet settled). `false` before the first
    /// paint mints the slide, and `false` once settled. Mirrors
    /// `Switch::slide_animating_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn slide_animating_for_test(&self) -> bool {
        self.anim
            .borrow()
            .as_ref()
            .is_some_and(|a| a.slide.is_animating())
    }
}

/// Shorthand free fn — equivalent to
/// [`NotificationBanner::new`]. The documented
/// example surface (`notification_banner(message)`), shipped per the house
/// free-fn constructor convention alongside `NotificationBanner::new`.
pub fn notification_banner(message: impl Into<MaybeSignal<String>>) -> NotificationBanner {
    NotificationBanner::new(message)
}

// Card `padding-defaults`: the banner content sits inside the stock inset
// `defaults::banner_padding` (retired `CONTENT_INSET`, 12) from the band edges
// so the message + affordances do not touch the rounded-rect border.
fn content_inset(theme: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::banner_padding(&theme.spacing)
}
// The dismiss affordance occupies a square at the trailing edge.
const AFFORDANCE_W: f32 = 24.0;
// w5-146 — the side of the dismiss mark's box. `OpenIcon::CloseX`'s strokes
// span half its box: 20 draws a 10-px ×, the extent of the retired bars
// (24 − 2 × 0.28 × 24 ≈ 10.6).
const DISMISS_GLYPH_SIZE: f32 = 20.0;
// The horizontal padding INSIDE the inline-action button, each side of the
// label (so the drawn button reads as a tappable affordance, not bare text) —
// `defaults::banner_action_padding_x` (card `padding-defaults`; the retired
// `ACTION_PAD_X` was an off-ramp 10, snapped to `lg`).
fn action_pad_x(theme: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::banner_action_padding_x(&theme.spacing)
}
// The gap between the inline-action button and the dismiss X (when both
// present) — the stock pack `defaults::banner_affordance_gap` (retired
// `AFFORDANCE_GAP`, 8).
fn affordance_gap(theme: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::banner_affordance_gap(&theme.spacing)
}
// Fixed font size the inline-action label is shaped + drawn at. Kept fixed
// (NOT theme-derived) so `action_rect` is a pure function of `bounds` +
// `self.action` callable identically from `paint` and `handle` (the paint↔
// hit-test lockstep contract — `handle` has no `ctx.theme`).
const ACTION_VERTICAL_SPACE: f32 = AFFORDANCE_W - openapp_style::DEFAULT_FONT_SIZE_BODY;
// The band slides DOWN into its layout slot on show and back UP off the top
// edge on hide.
// Below this slide fraction a HIDDEN banner records ZERO drawing primitives
// (the settled-hidden arm of the paint gate). Kept tiny so the exit slide
// paints right up until it has visually cleared its slot.
const SLIDE_HIDDEN_EPS: f32 = 0.001;

/// `true` iff the entrance/exit slide has cleared the layout slot — the
/// fraction has settled at/below [`SLIDE_HIDDEN_EPS`] (the slot fully vacated,
/// or never entered). The SSOT for the settled-hidden threshold, shared by the
/// paint gate, `Renderable::layout`, and the `measure_context` connected-solve
/// source so the single-leaf driver and the reconciled solve collapse the slot
/// in lockstep. Callers gate this behind `!visible` (a shown banner never
/// collapses, whatever the slide reads) so a shown banner never subscribes to
/// the slide fraction.
fn slide_cleared_slot(slide: f32) -> bool {
    slide <= SLIDE_HIDDEN_EPS
}

impl Renderable for NotificationBanner {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: SpaceRect<Committed>) {
        let Some((vbounds, y_shift)) = self.slid_bounds(bounds) else {
            return;
        };
        // The affordance rects are placed HERE, through the prepared-paint door
        // (`crate::prepared_paint`) the w6-01b source audit reads on `paint`;
        // the layers below paint into the rects they are handed.
        //
        // The severity's role pair: the band's fill and the ink every run on it
        // takes (message, action label, dismiss mark).
        let (accent, ink) = self.accent_and_ink(ctx.app_theme());
        self.paint_card(ctx, vbounds, accent);
        self.paint_message(ctx, vbounds, ink);
        if self.action_label.is_some() {
            let a_rect = crate::prepared_paint::rect_with_offset(
                ctx,
                &self.geometry_bounds,
                self.prepared_actions.is_reactive(),
                self.action_geometry().1,
                0.0,
                -y_shift,
            );
            let a_rect = crate::prepared_paint::place_committed(
                ctx,
                &self.geometry_bounds,
                self.prepared_actions.is_reactive(),
                vbounds,
                a_rect,
            );
            self.paint_action(ctx, vbounds, a_rect, ink);
        }
        if self.dismissible {
            let x_rect = crate::prepared_paint::rect_with_offset(
                ctx,
                &self.geometry_bounds,
                self.prepared_actions.is_reactive(),
                self.action_geometry().0,
                0.0,
                -y_shift,
            );
            let x_rect = crate::prepared_paint::place_committed(
                ctx,
                &self.geometry_bounds,
                self.prepared_actions.is_reactive(),
                vbounds,
                x_rect,
            );
            self.paint_dismiss(ctx, x_rect, ink);
        }

        // Cache the bounds for the hit-test (the Checkbox/Slider idiom).
    }
}

// Card `w3-28b` — the layers `Renderable::paint` runs, in order.
impl NotificationBanner {
    /// ── (1) Self-managing visibility gate + entrance/exit slide ──
    /// Read the caller-owned `visible` Signal via the subscribing `get()`
    /// (NOT `peek()`) so a later `visible.set(_)` repaints. The banner gets
    /// NO callback when its `visible` signal flips, so the show/hide
    /// *transition* edge is recovered here by comparing against the value
    /// observed on the previous paint (`last_prepared_visible`).
    ///
    /// OWNS the paint SUBSCRIPTIONS on `visible` and the slide
    /// fraction (the transition-edge read). Returns the slid visual bounds and
    /// their upward shift, or `None` when the banner is settled hidden (the
    /// paint records nothing).
    fn slid_bounds(&self, bounds: SpaceRect<Committed>) -> Option<(SpaceRect<Committed>, f32)> {
        let now_visible = self.visible.get();

        // Lazily mint the slide `Animated<f32>` (bound to a widget-owned
        // SignalScope) at the RESTING fraction for the current visibility. On
        // the very first paint this snaps — no entrance flourish on initial
        // mount — so a banner constructed already-visible paints
        // byte-identically to the pre-animation widget.
        // Read the live slide fraction via the SUBSCRIBING `get()` so each
        // animation tick re-damages the banner (this is what keeps the exit
        // slide painting after `visible` has already flipped false, until it
        // has visually cleared its slot).
        let slide = self
            .anim
            .borrow()
            .as_ref()
            .map(|a| a.slide.value_signal().get())
            .unwrap_or(if now_visible { 1.0 } else { 0.0 });

        // Settled-hidden arm (Observable 3, the AP#18 no-op shape): a banner
        // that is logically hidden AND has finished sliding out records ZERO
        // drawing primitives. Cache the REAL bounds first so a re-show maps a
        // dismiss hit-test correctly even without an intervening paint.
        if !now_visible && slide_cleared_slot(slide) {
            return None;
        }

        // Visual bounds = the layout slot slid UP off the top edge by the
        // remaining travel: at `slide == 1.0` (resting) the offset is exactly
        // zero so `vbounds == bounds` and the whole paint is byte-identical to
        // the pre-animation widget; at `slide == 0.0` the band sits a full
        // band-height above its slot (invisible). Only the paint POSITION
        // moves — the layout slot (and thus the cached hit-test bounds) is
        // unchanged.
        let t = slide.clamp(0.0, 1.0);
        let y_shift = (1.0 - t) * bounds.size.height;
        let vbounds = SpaceRect::<Committed> {
            origin: SpacePoint::<Committed>::new(bounds.origin.x, bounds.origin.y - y_shift),
            size: bounds.size,
        };
        Some((vbounds, y_shift))
    }

    /// ── (2) Severity accent band ──
    /// Fill the banner background rounded-rect with the severity role
    /// (`Severity::fill_and_ink`, shared with the Badge). This is
    /// Observable 2 — pinned EXACT (the `warning` role for Warning).
    /// Painted through the `card_style` part: the stock boundary is THE
    /// derived border ink (owner-look), overridable field by field.
    fn paint_card(
        &self,
        ctx: &mut PaintCtx<'_>,
        vbounds: SpaceRect<Committed>,
        accent: openapp_paint::Color,
    ) {
        // w3-02: the band rounds on the ramp's generous step (7.34 -> 8.0 at
        // the stock ramp) — a radius proportional to the band's own height moved
        // with nothing a themer can reach.
        let corner = ctx.app_theme().radius.xl;
        let fill = self
            .card_style
            .resolve_background(Paint::Solid(accent), ctx.app_theme());
        let stock_border = openapp_style::Border::new(
            1.0,
            openapp_style::BorderStyle::Solid,
            openapp_style::defaults::border(ctx.app_theme()),
        );
        self.card_style
            .paint_box_with_border(ctx, vbounds, &fill, corner, stock_border);
    }

    /// ── (3) Message paragraph ──
    /// Shape + draw the message in the role's own ink.
    ///
    /// OWNS the paint SUBSCRIPTION on `message` and the
    /// `cached_message` write (rebuilt only on a signature change); draws
    /// inside the clip that ends at the affordances.
    fn paint_message(
        &self,
        ctx: &mut PaintCtx<'_>,
        vbounds: SpaceRect<Committed>,
        ink: openapp_paint::Color,
    ) {
        let message = self.message.get();
        let font_size = crate::typography::font_size(&ctx.theme, ctx.theme.type_scale.body, None);
        let text_color = ink;

        let paragraph = self.cached_message.paragraph(
            &ctx.theme,
            ctx.direction,
            &message,
            font_size,
            text_color,
        );
        // Degenerate-bounds fence (the harden_p64 inside-bounds property):
        // a banner narrower than its content inset has NO room for the
        // message — skip the draw instead of emitting a paragraph whose
        // origin exits the trailing edge. A banner SHORTER than one line
        // box clamps the centered origin to its top edge (the glyphs clip;
        // the origin never floats above the banner). All draw geometry is
        // relative to `vbounds` so the message rides the entrance/exit slide.
        let inset = content_inset(&ctx.theme);
        if vbounds.size.width > inset {
            let band = SpaceRect::<Committed> {
                origin: SpacePoint::<Committed>::new(vbounds.origin.x + inset, vbounds.origin.y),
                size: Size {
                    width: (vbounds.size.width - inset).max(0.0),
                    height: vbounds.size.height,
                },
            };
            // w5-105a: the message starts at the window's start; its clip
            // runs to the affordances at the end. The geometry is written
            // left-to-right and mirrored once (the prepared affordance rects
            // are visual, so they mirror back to their written form).
            let mut message_origin = paragraph.origin_in(
                {
                    let mut placed = band;
                    placed.origin.x = vbounds.origin.x
                        + ctx.direction.leading_offset(
                            vbounds.size.width - placed.size.width,
                            placed.origin.x - vbounds.origin.x,
                        );
                    placed
                },
                TextBox::CapBand,
                crate::mirror::align(ctx.direction, Alignment::CenterLeft),
            );
            // The degenerate-bounds fence: a banner shorter than its text
            // clamps to the top edge, so the origin never floats above it.
            message_origin.y = message_origin.y.max(vbounds.origin.y);
            let reserved_left = if self.action_label.is_some() {
                self.action_geometry().1.origin.x - affordance_gap(&ctx.theme)
            } else if self.dismissible {
                self.action_geometry().0.origin.x - affordance_gap(&ctx.theme)
            } else {
                vbounds.size.width
            };
            let clip = SpaceRect::<Committed>::new(
                message_origin.x,
                vbounds.origin.y,
                (reserved_left - inset).max(0.0),
                vbounds.size.height,
            );
            if clip.size.width > 0.0 {
                ctx.painter.save();
                ctx.painter.clip_rect(clip);
                ctx.painter
                    .draw_paragraph_cached(Arc::clone(&paragraph), message_origin);
                ctx.painter.restore();
            }
        }
    }

    /// ── (4a) Optional inline-action BUTTON ──
    /// Draw the action label into `action_rect` (the SAME rect `handle`
    /// hit-tests) so the visible labeled button and the clickable region
    /// coincide — the dismiss-X affordance idiom, but a labeled button.
    /// A subtle contrast-tinted pill backs the label so it reads as a
    /// tappable affordance; the band-aid-immune observable is the label
    /// DrawParagraph at the trailing edge.
    fn paint_action(
        &self,
        ctx: &mut PaintCtx<'_>,
        vbounds: SpaceRect<Committed>,
        a_rect: SpaceRect<Committed>,
        ink: openapp_paint::Color,
    ) {
        if a_rect.size.width > 0.0 && a_rect.size.height > 0.0 {
            let glyph = ink;
            // Pill backing — the `action_style` part over its DECLARED
            // stock fill (card `w3-03`): the severity band's own ink at
            // `BANNER_ACTION_FILL_ALPHA`, a role (it was the label ink
            // re-alpha'd by hand; the stock pixels are the same).
            // w3-02: the affordance behind the action label is a PILL, so it
            // is spelled as one — `0.3 * height` was neither a token nor a
            // capsule, just a number that looked round enough.
            let pill = self.action_style.surface.resolve_background(
                openapp_style::defaults::banner_action_fill(self.level.ground()),
                ctx.app_theme(),
            );
            self.action_style.surface.paint_box_with_border(
                ctx,
                a_rect,
                &pill,
                a_rect.capsule_radius(),
                openapp_style::Border::NONE,
            );
            // Label paragraph, vertically centered in the button rect.
            // Card `w3-21`: the `action_style` part's ink overrides the
            // band's.
            let label_ink = self.action_style.resolve_color(glyph, ctx.app_theme());
            let label_para = self
                .action_paragraph(&ctx.theme, label_ink, ctx.direction)
                .expect("action label");
            let label_x = a_rect.origin.x + action_pad_x(&ctx.theme);
            let label_band = SpaceRect::<Committed> {
                origin: SpacePoint::<Committed>::new(label_x, a_rect.origin.y),
                size: Size {
                    width: (a_rect.origin.x + a_rect.size.width - label_x).max(0.0),
                    height: a_rect.size.height,
                },
            };
            // The label starts at the pill's start (w5-105a).
            let mut label_origin = label_para.origin_in(
                {
                    let mut placed = label_band;
                    placed.origin.x = a_rect.origin.x
                        + ctx.direction.leading_offset(
                            a_rect.size.width - placed.size.width,
                            placed.origin.x - a_rect.origin.x,
                        );
                    placed
                },
                TextBox::CapBand,
                crate::mirror::align(ctx.direction, Alignment::CenterLeft),
            );
            label_origin.y = label_origin.y.max(vbounds.origin.y);
            #[allow(clippy::arc_with_non_send_sync)]
            let arc: Arc<dyn Paragraph> = Arc::new(label_para);
            ctx.painter.save();
            ctx.painter.clip_rect(a_rect);
            ctx.painter.draw_paragraph_cached(arc, label_origin);
            ctx.painter.restore();
        }
    }

    /// ── (4b) Optional dismiss affordance ──
    /// Painted inline within `bounds`; their rects (derived from
    /// `bounds`) drive the `Widget::handle` hit-test. The dismiss
    /// mark is the icon set's close glyph at the trailing edge.
    fn paint_dismiss(
        &self,
        ctx: &mut PaintCtx<'_>,
        x_rect: SpaceRect<Committed>,
        ink: openapp_paint::Color,
    ) {
        // w5-146: the icon set's close mark — the one dismiss mark every
        // widget draws (TabPanel, Chip, FindBar).
        crate::glyph_icon::draw_glyph_icon(
            ctx.painter,
            ctx.scale_factor,
            openapp_icons::OpenIcon::CloseX,
            SpacePoint::<Committed>::new(
                x_rect.origin.x + x_rect.size.width * 0.5,
                x_rect.origin.y + x_rect.size.height * 0.5,
            ),
            DISMISS_GLYPH_SIZE,
            ink,
            false,
        );
    }
}

impl NotificationBanner {
    /// The banner's size formula — SSOT for both `Renderable::layout` and the
    /// `measure_context` connected-tree source. Returns `(band_height,
    /// hug_width)`:
    /// * `band_height` — one text line-box + vertical insets, derived purely
    ///   from the cascaded theme (message-INDEPENDENT);
    /// * `hug_width` — the message's intrinsic width + insets + the dismiss
    ///   affordance, used ONLY as the unbounded / max-content fallback (a
    ///   full-width offer or cross-axis Stretch fills the band instead).
    ///
    /// Peeks the message (no subscription): `layout` subscribes explicitly, and
    /// the reconciler re-reads `measure_context` on the dirty spine.
    fn band_metrics(&self, theme: &openapp_style::ComputedStyle) -> (f32, f32) {
        let font_size = crate::typography::font_size(theme, theme.type_scale.body, None);
        let line_h = (font_size * theme.line_height).max(font_size);
        let action_size = self.action_size(theme).unwrap_or_default();
        let inset = content_inset(theme);
        let band_h = (line_h + 2.0 * inset).max(action_size.height + 2.0 * inset);
        let message = self.message.peek();
        let hug_w = crate::typography::label_size(theme, &message, font_size).width
            + 2.0 * inset
            + AFFORDANCE_W
            + if self.action_label.is_some() {
                action_size.width + 2.0 * action_pad_x(theme) + affordance_gap(theme)
            } else {
                0.0
            };
        (band_h, hug_w)
    }

    /// Shape one resolved action face for measurement, preparation and paint.
    fn action_paragraph(
        &self,
        theme: &openapp_style::ComputedStyle,
        color: Color,
        direction: openapp_geo::LayoutDirection,
    ) -> Option<LaidOutParagraph> {
        self.action_label.as_ref().map(|label| {
            crate::typography::paragraph(
                theme,
                direction,
                &label.get(),
                self.action_font(theme),
                color,
            )
        })
    }

    /// The action label's size, for a caller that measures.
    fn action_size(&self, theme: &openapp_style::ComputedStyle) -> Option<Size> {
        self.action_label.as_ref().map(|label| {
            crate::typography::label_size(theme, &label.get(), self.action_font(theme))
        })
    }

    fn action_font(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        action_label_font(theme, &self.action_style)
    }
}

/// The trailing-edge dismiss-affordance rect derived from the banner
/// bounds (the cached-bounds hit-test idiom). Shared by `paint` and
/// `handle` so the drawn X and the clickable region coincide.
fn banner_dismiss_rect<S>(
    bounds: SpaceRect<S>,
    theme: &openapp_style::ComputedStyle,
) -> SpaceRect<S> {
    let band = openapp_geo::ContentInsets::new(openapp_geo::Insets {
        right: content_inset(theme),
        ..openapp_geo::Insets::ZERO
    })
    .content_rect(bounds);
    let mut rect = band
        .split_edge(openapp_geo::RectEdge::Right, AFFORDANCE_W, 0.0)
        .0;
    let h = AFFORDANCE_W.min(rect.size.height);
    rect.origin.y += (rect.size.height - h) * 0.5;
    rect.size.height = h;
    rect
}

/// The trailing-edge inline-action BUTTON rect derived from the banner
/// bounds (the cached-bounds hit-test idiom). Sits to the LEFT of the
/// dismiss X when `dismissible`, else flush to the trailing inset.
/// Shared by `paint` (draws the label here) and `handle` (hit-tests
/// here) so the drawn button and the clickable region coincide — the
/// `dismiss_rect` sibling idiom. Pure + total: a degenerate / non-finite
/// `bounds` yields a clamped, never-NaN rect (the finitize-SSOT idiom).
///
/// **Load-bearing.** `handle` gates the action closure on
/// `rect_contains(self.action_rect(bounds), pos)`; reverting that gate to
/// the whole `bounds` re-fires the action on a message-area click.
fn banner_action_rect<S>(
    bounds: SpaceRect<S>,
    theme: &openapp_style::ComputedStyle,
    label: Option<&str>,
    label_style: &openapp_widget::InkSurfaceStyle,
    dismissible: bool,
) -> SpaceRect<S> {
    // The button width = the label box + symmetric inner padding, never
    // wider than the available band (degenerate / non-finite → 0).
    let size = label
        .map(|label| {
            let font = action_label_font(theme, label_style);
            crate::typography::label_size(theme, label, font)
        })
        .unwrap_or_default();
    let label_w = size.width;
    let avail = bounds.size.width.max(0.0);
    let btn_w =
        openapp_geo::ContentInsets::new(openapp_geo::Insets::symmetric(0.0, action_pad_x(theme)))
            .expand(Size {
                width: label_w,
                height: 0.0,
            })
            .width
            .min(avail);
    let h = (size.height + ACTION_VERTICAL_SPACE)
        .max(AFFORDANCE_W)
        .min(bounds.size.height.max(0.0));
    // Right edge: left of the dismiss X (+ gap) when dismissible, else
    // flush to the trailing content inset.
    let right = if dismissible {
        bounds.origin.x + bounds.size.width
            - content_inset(theme)
            - AFFORDANCE_W
            - affordance_gap(theme)
    } else {
        bounds.origin.x + bounds.size.width - content_inset(theme)
    };
    let x = right - btn_w;
    // Degenerate-bounds fence (the harden_p64 inside-bounds property):
    // a narrow banner pushes `right` past the LEADING edge — intersect
    // the horizontal span with `bounds` so the drawn button (and the
    // click region that must coincide with it) can never escape; an
    // empty intersection collapses to width 0 (paint skips, hits miss).
    let bx0 = bounds.origin.x;
    let bx1 = bounds.origin.x + bounds.size.width.max(0.0);
    let x0 = x.max(bx0);
    let x1 = (x + btn_w).min(bx1);
    let (x, btn_w) = if x1 > x0 { (x0, x1 - x0) } else { (bx0, 0.0) };
    SpaceRect {
        origin: SpacePoint::new(x, bounds.origin.y + (bounds.size.height - h) / 2.0),
        size: Size {
            width: btn_w,
            height: h,
        },
    }
}
impl openapp_widget::Sizable for NotificationBanner {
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
impl openapp_widget::Accessible for NotificationBanner {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for NotificationBanner {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let label = self.action_label.clone();
        let label_style = self.action_style.clone();
        let dismissible = self.dismissible;
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = Rc::clone(&self.geometry_evaluations);
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_actions, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let style = inputs.style()?;
                            let local = SpaceRect::<Local>::new(
                                0.0,
                                0.0,
                                bounds.size.width,
                                bounds.size.height,
                            );
                            // w5-159: the action label is reactive — read here, so a
                            // live language change re-derives the action band.
                            let label = label.as_ref().map(|label| label.get());
                            Some((
                                banner_dismiss_rect(local, &style),
                                banner_action_rect(
                                    local,
                                    &style,
                                    label.as_deref(),
                                    &label_style,
                                    dismissible,
                                ),
                            ))
                        },
                    )
                }),
            ),
        )
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            let local = SpaceRect::<Local>::new(0.0, 0.0, bounds.size.width, bounds.size.height);
            self.prepared_actions.set_detached((
                banner_dismiss_rect(local, ctx.theme),
                banner_action_rect(
                    local,
                    ctx.theme,
                    self.action_label
                        .as_ref()
                        .map(|label| label.get())
                        .as_deref(),
                    &self.action_style,
                    self.dismissible,
                ),
            ));
        }
        let now_visible = self.visible.get();
        self.ensure_slide(if now_visible { 1.0 } else { 0.0 });

        // Detect a genuine show/hide transition and kick the slide toward the
        // new resting fraction. `animate_to` continues from the CURRENT
        // fraction, so a rapid re-toggle mid-slide reverses instead of jumping
        // (and honors reduce-motion by snapping). The framework animation tick
        // self-heals a torn-down target scope (416254f99), so a banner removed
        // mid-slide never panics.
        let prev = self.last_prepared_visible.replace(Some(now_visible));
        if let Some(was_visible) = prev {
            if was_visible != now_visible {
                if let Some(a) = self.anim.borrow().as_ref() {
                    a.slide.animate_to_with(
                        if now_visible { 1.0 } else { 0.0 },
                        // Card `w3-25` — the `SlideIn` motion role of the
                        // cascade this band is prepared under.
                        openapp_style::defaults::motion(
                            &ctx.theme.motion,
                            openapp_style::defaults::MotionRole::SlideIn,
                        ),
                    );
                }
            }
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // Ordinary native Button children are the sole pointer/key/AX activation
    // owner. The parent retains its existing part paint and message alert.
    fn handle(&self, _ctx: &mut EventCtx<'_>, _event: &UiEvent<Committed>) -> EventResult {
        EventResult::Ignored
    }

    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        use openapp_style::Styleable;
        use openapp_widget::Accessible;
        fn control(
            label: MaybeSignal<String>,
            visible: openapp_signals::SignalBinding<bool>,
        ) -> crate::button::Button {
            // The parent's established part paints the label/icon/fill. The
            // real button supplies activation, focus, AX and its native ring;
            // the transparent overlay leaves the focus outline unspecified.
            let clear = openapp_style::Style::default()
                .with_background(Paint::TRANSPARENT)
                .with_color(openapp_style::ThemeColor::TRANSPARENT);
            crate::button::Button::new("")
                .accessibility_label(label)
                .variant(crate::button::ButtonVariant::Toolbar)
                .style(clear.clone())
                .hover_style(clear.clone())
                .focus_style(clear.clone())
                .active_style(clear.clone())
                .disabled_style(clear)
                .disabled(openapp_signals::derived(move || !visible.get()))
        }
        if let Some(label) = self.action_label.clone() {
            let button = control(label, self.visible.clone());
            let event = self.action_activated.get();
            let visible = self.visible.clone();
            self.control_subscriptions
                .push(button.clicked().subscribe(move |_| {
                    if visible.peek() {
                        event.fire(());
                    }
                }));
            self.action_button = openapp_widget::ChildSlot::deferred(button);
            self.action_button.realize(arena);
        }
        if self.dismissible {
            let visible = self.visible.clone();
            let button = control(
                openapp_signals::derived(|| {
                    openapp_i18n::tr!("notification-banner-dismiss").into_owned()
                })
                .into(),
                visible.clone(),
            );
            self.control_subscriptions
                .push(button.clicked().subscribe(move |_| visible.set(false)));
            self.dismiss_button = openapp_widget::ChildSlot::deferred(button);
            self.dismiss_button.realize(arena);
        }
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        if !self.visible.peek() {
            return;
        }
        if let Some(child) = self.action_button.child() {
            out.push(child.id());
        }
        if let Some(child) = self.dismiss_button.child() {
            out.push(child.id());
        }
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.action_button.forget(id);
        self.dismiss_button.forget(id);
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        // This is a measured control made of parts, like SearchField. The
        // existing band_metrics measure already includes message, action and
        // dismiss ink. Its transparent Button children supply input/focus over
        // that same band; adding their intrinsic sizes would count it twice
        // and would hold up a settled-hidden banner's zero-height measure.
        None
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        size: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let local = SpaceRect::<Local>::new(0.0, 0.0, size.width, size.height);
        let slide = self
            .anim
            .borrow()
            .as_ref()
            .map_or(1.0, |a| a.slide.value_signal().get())
            .clamp(0.0, 1.0);
        let shift = (1.0 - slide) * size.height;
        let mut children = Vec::new();
        let mut place = |id: Option<openapp_geo::WidgetId>, mut rect: SpaceRect<Local>| {
            if let Some(id) = id {
                rect.origin.y -= shift;
                children.push(openapp_widget::StructuralChildPlacement::visual(
                    id,
                    direction.visual(local, rect),
                    false,
                ));
            }
        };
        if self.visible.get() {
            place(
                self.action_button.child().map(|child| child.id()),
                banner_action_rect(
                    local,
                    cascade,
                    self.action_label
                        .as_ref()
                        .map(|label| label.get())
                        .as_deref(),
                    &self.action_style,
                    self.dismissible,
                ),
            );
            place(
                self.dismiss_button.child().map(|child| child.id()),
                banner_dismiss_rect(local, cascade),
            );
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The band's max slide-ink outset beyond its layout slot — the cached
    /// band height (`last_band_h`). Two jobs, one value:
    ///
    /// 1. **Un-cull the collapsed hidden slot.** A settled-hidden banner
    ///    reserves ZERO layout height, and the runtime's
    ///    damage-skip fast filter culls a zero-area rect. Without a non-zero
    ///    overflow the hidden banner's paint body would never run, so it could
    ///    never record its hidden state / mint the slide, and a later show
    ///    would snap instead of animating (see `Self::last_band_h`).
    /// 2. **Cover the slide ink.** The entrance / exit band inks up to a full
    ///    band-height ABOVE its slot, so `band_h` is exactly the upward travel
    ///    the incremental-damage region must include.
    fn paint_overflow(&self) -> Insets {
        Insets::uniform(self.last_band_h.get())
    }

    /// The connected-tree size SOURCE — a WIDTH-DEPENDENT measure (the
    /// `Text`/`Breadcrumb` Mechanism-B idiom): the banner is "as wide as you
    /// offer, one text-band tall". Declaring it here (rather than leaking a raw
    /// `constraints.max.width` out of `Renderable::layout`) is what makes the
    /// banner hardened-by-construction: the reconciler measures MIN-CONTENT
    /// WIDTH as `measure(openapp_widget::MeasureInput { width: Some(0), height: None }).size == 0` (`shadow.rs` `MinContent → Some(0.0)`),
    /// so the band can NEVER be frozen as a rigid min-content floor that
    /// displaces fixed flex siblings — in ANY placement, however the caller
    /// misuses it. A full-width offer (or cross-axis `Stretch` in a Column)
    /// still fills the band edge-to-edge; the width fallback is the message hug
    /// used only under an unbounded / max-content parent. Same `band_metrics`
    /// SSOT as `Renderable::layout`.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let (band_h, hug_w) = self.band_metrics(theme);
        // Cache the band height for `paint_overflow` (the settled-hidden-cull
        // fence) — the connected solve runs this ahead of paint.
        self.last_band_h.set(band_h);
        // Capture the show/hide gate + the (possibly-yet-to-be-minted) slide
        // fraction cell so a settled-hidden banner collapses its band to ZERO
        // height in the connected solve too — otherwise the reconciled source
        // and the single-leaf `Renderable::layout` driver would disagree
        // (a hidden banner in a real `Column` would still strand a dead
        // band-tall hole). Both are read via the SUBSCRIBING `.get()` INSIDE
        // the closure: the reconciler invokes it under the per-leaf
        // `(id, LayoutAffecting)` tracking guard (`shadow.rs`), so a `visible`
        // flip — and each exit-slide settling tick — dirties THIS node's
        // layout and re-solves, collapsing / restoring the slot. Short-circuits
        // on `visible` so a shown banner never subscribes to the slide (no
        // per-tick relayout on the entrance slide). `slide == None` (cold
        // banner not yet painted) reads as `0.0` → a cold-hidden banner
        // collapses from the first solve.
        let visible = self.visible.clone();
        let slide = self.anim.borrow().as_ref().map(|a| a.slide.value_signal());
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    let cleared = !visible.get()
                        && slide_cleared_slot(slide.as_ref().map(|s| s.get()).unwrap_or(0.0));
                    Size {
                        width: match width {
                            Some(w) if w.is_finite() => w,
                            _ => hug_w,
                        },
                        height: if cleared { 0.0 } else { band_h },
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn type_name(&self) -> &'static str {
        "NotificationBanner"
    }

    /// AccessKit accessibility node. Publishes the
    /// existing [`openapp_a11y::AxRole::Alert`] (NO new role variant, NO
    /// `openapp-a11y` edit — there is no `AxRole::Status`) with the message
    /// as the AT name and `AxState.live_region` keyed by severity (Polite
    /// for Info/Success, Assertive for Warning/Error) — the Toast
    /// `toast.rs:868` precedent. A hidden banner (`visible == false`)
    /// suppresses its node so it is AT-inert, consistent with the paint
    /// gate.
    ///
    /// the announced name resolves in priority: the explicit
    /// [`Self::accessibility_label`](openapp_widget::Accessible::accessibility_label) override FIRST, else the banner's
    /// `message`. The role + severity-keyed `live_region` are unchanged.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        if !self.visible.peek() {
            return None;
        }
        let live = match self.level {
            Severity::Info | Severity::Success => openapp_a11y::AxLiveRegion::Polite,
            Severity::Warning | Severity::Error => openapp_a11y::AxLiveRegion::Assertive,
        };
        let state = openapp_widget::AxState::default().with_live_region(Some(live));
        // The message names the alert; a declared name wins in the runtime's
        // fold (w5-160).
        let name = Some(self.message.get());
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Alert)
                .with_name(name)
                .with_state(state),
        )
    }
}

/// The action label's type, read by the pill's measure
/// ([`banner_action_rect`]) and the label's paint alike: the
/// `action_style` part's size over the Body step.
fn action_label_font(
    theme: &openapp_style::ComputedStyle,
    part: &openapp_widget::InkSurfaceStyle,
) -> f32 {
    crate::typography::part_font_size(theme, theme.type_scale.body, |step| {
        part.resolve_font_size(step, &theme.type_scale)
    })
}

#[cfg(test)]
mod cowriter_g246_checks {
    use super::*;
    use openapp_widget::{Sizable as _, WidgetApp};
    #[test]
    fn native_banner_actions_have_real_keyboard_and_ax_delivery_once() {
        openapp_widgets_testkit::on_main(|| {
            crate::install_bundled_widget_catalog_if_absent();
            let visible = Signal::new(true);
            let count = Rc::new(Cell::new(0));
            let received = count.clone();
            let banner = notification_banner("Pending native work")
                .action("Details")
                .dismissible(true)
                .visible(visible.clone());
            let _sub = banner
                .action_activated()
                .subscribe(move |_| received.set(received.get() + 1));
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 600.0,
                height: 200.0,
            })
            .install(WidgetApp::new_once(move || {
                WidgetApp::root(banner.height(70.0))
            }));
            h.tick_until_idle();
            assert!(h.ax_focus("Details"));
            openapp_widgets_testkit::key_down(&mut h, openapp_platform::Key::Enter);
            h.tick_until_idle();
            assert_eq!(count.get(), 1);
            h.ax_press("Details").unwrap();
            h.tick_until_idle();
            assert_eq!(count.get(), 2);
            assert!(h.ax_focus("Dismiss"));
            openapp_widgets_testkit::key_down(&mut h, openapp_platform::Key::Space);
            h.advance(std::time::Duration::from_secs(1));
            h.tick_until_idle();
            assert!(!visible.peek());
            assert_eq!(count.get(), 2);
            assert!(h
                .ax_hits()
                .iter()
                .all(|hit| hit.announced_label.as_deref() != Some("Details")));
            openapp_widgets_testkit::dump(&mut h, "g246-native-banner-controls").unwrap();
        });
    }
}
