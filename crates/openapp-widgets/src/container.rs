//! [`Container`] — styled rectangular region (HTML `<div>` analogue).
//!
//! The layout/styling primitive. One child; padding, background,
//! `border`, corner_radius, shadow, optional click handler.
//!
//! # Border
//!
//! The `border` builder accepts
//! `impl Into<MaybeSignal<Border>>` (mirroring `background` /
//! `corner_radius`), so a static `border(Border::solid(..))` and a reactive
//! `border(focus_ring_signal)` both compile — a focus ring is a border
//! that changes on focus, and the paint body reads it via a subscribing
//! `MaybeSignal::get()`. The [`openapp_style::Border`] / [`openapp_style::BorderStyle`]
//! types are reused directly — `openapp-widgets` already depends on
//! `openapp-style` (the `Border` field on `Style`, the `palette`
//! constructors, the cascade entry points, and ~28 sibling widget
//! sources all consume it), so there is no deps-surface carve-out keeping
//! it out. The default border is [`Border::NONE`] (zero width,
//! transparent color); the paint body strokes the rounded-rect outline
//! AFTER the background fill and short-circuits when the border is not
//! visible (zero width or zero alpha). `BorderStyle::Dashed` / `Dotted`
//! use the shared painter stroke patterns, scaled by the border width.
//!
//! # Children-storage
//!
//! Container's child is
//! owned by the runtime [`openapp_widget::WidgetArena`] and referenced
//! by [`openapp_widget::WidgetId`]. The builder retains an inline-boxed
//! [`openapp_widget::ChildSlot`] buffer at construction time (since no
//! arena exists yet); when the Container itself is inserted into an
//! arena via [`openapp_widget::WidgetArena::insert_dyn`], the runtime's
//! `register_children` hook drains the buffer (see
//! [`openapp_widget::Widget::register_children`]). After registration
//! `child` is `None` and `child_id` is `Some(_)`; the
//! [`openapp_widget::Widget::children`] impl populates `out` with the
//! single id.
use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::{Key, Modifiers, MouseButton, Shortcut};
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_style::{
    resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences, Border,
    ComputedStyle, PseudoStates, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_widget::{
    ClickEvent, EventCtx, EventResult, KeyEvent, LayoutStyle, PaintCtx, Renderable, Sizable,
    UiEvent, Widget, WidgetArena,
};

use openapp_widget::ChildSlot;

/// **Which keys a [`Container`] CLAIMS** — the declarative half of its
/// keyboard hook (whether a key is consumed or keeps bubbling).
///
/// The keyboard hook is two orthogonal halves: [`Container::key_pressed`]
/// (an [`Event<KeyEvent>`] fired for EVERY `KeyDown` that reaches the
/// container — observation) and this claim (which of those keys the
/// container CONSUMES, i.e. reports [`EventResult::Handled`] so the key
/// stops bubbling). A closure used to decide the claim at dispatch time;
/// under the reactive doctrine the decision is DATA declared up front, so
/// a subscriber can never swallow a key by panicking and the dispatch never
/// runs user code.
///
/// **One matching rule, [`Self::claims`], for every claiming widget** (a
/// container, a text field, a text area, a sheet): [`Self::Only`] and
/// [`Self::All`] claim keys pressed WITHOUT modifiers; a modifier chord is
/// claimed only when declared through [`Self::with_shortcuts`], and then
/// exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyClaim {
    /// Consume no key — observe only ([`Container::key_pressed`] still
    /// fires; every key keeps bubbling to ancestors / framework defaults).
    Observe,
    /// Consume exactly these keys pressed without modifiers; everything else
    /// (a chord of one of them included) keeps bubbling.
    Only(Vec<Key>),
    /// Consume every key pressed without modifiers.
    All,
    /// Add exact modifier chords while retaining the wrapped key policy.
    /// Editors still apply their usual IME and plain-key guards to `fallback`.
    WithShortcuts {
        /// Existing plain-key policy.
        fallback: Box<KeyClaim>,
        /// Exact chords added to that policy.
        shortcuts: Vec<Shortcut>,
    },
}

impl KeyClaim {
    /// Opt in to specific modifier chords without claiming their plain keys.
    pub fn with_shortcuts(self, shortcuts: Vec<Shortcut>) -> Self {
        Self::WithShortcuts {
            fallback: Box::new(self),
            shortcuts,
        }
    }
    /// Whether this policy claims `key` pressed with `modifiers`: a declared
    /// chord matches exactly (a virtual accelerator in the declaration
    /// resolves to the platform key); otherwise only an unmodified key can be
    /// claimed, by [`Self::Only`] / [`Self::All`].
    pub fn claims(&self, key: &Key, modifiers: &Modifiers) -> bool {
        self.claims_chord(key, modifiers)
            || (*modifiers == Modifiers::NONE && self.claims_plain(key))
    }

    /// A declared chord, matched with exact modifier flags.
    fn claims_chord(&self, key: &Key, modifiers: &Modifiers) -> bool {
        match self {
            Self::WithShortcuts {
                fallback,
                shortcuts,
            } => {
                fallback.claims_chord(key, modifiers)
                    || shortcuts.iter().any(|shortcut| {
                        shortcut.matches(
                            key,
                            *modifiers,
                            openapp_geo::Platform::current(),
                            openapp_platform::ModifierMatch::Exact,
                        )
                    })
            }
            _ => false,
        }
    }

    /// Whether the plain-key half of the policy names `key` (a claimed Tab
    /// opts an editor into Tab delivery).
    pub(crate) fn claims_plain(&self, key: &Key) -> bool {
        match self {
            KeyClaim::Observe => false,
            KeyClaim::Only(keys) => keys.contains(key),
            KeyClaim::All => true,
            KeyClaim::WithShortcuts { fallback, .. } => fallback.claims_plain(key),
        }
    }
}

/// **Opt-in handle to a container's reactive committed size.**
///
/// A `Clone` newtype over a [`Signal<Size>`], mirroring [`crate::ScrollController`]'s
/// clone-shares-state shape (`scroll.rs:91-104`): every clone reads/writes the
/// SAME underlying signal. Attach one to a container with
/// [`Container::with_size_reporter`]`(reporter.clone())`, then react via
/// `derived(|| reporter.size_signal().get())` / `dynamic(...)` exactly the way
/// an app reacts off the window's `window_size()`.
///
/// After each real layout pass the runtime publishes the container's committed
/// `Size` (logical pixels) into this signal — change-guarded (a sub-pixel
/// no-op pass writes nothing) and PaintOnly (it never re-dirties layout, so it
/// cannot trigger a relayout storm; the RS-7 no-re-layout-storm gate pins
/// this). The published value equals the size the runtime committed for this
/// container's `WidgetId`.
///
/// **ALWAYS read it from paint/derived, NEVER a `layout()` body**, so its
/// subscription edge stays [`openapp_signals::FieldTag::PaintOnly`] (the
/// no-storm contract). The size is `Size::default()` until the first commit
/// publishes a real value.
#[derive(Clone)]
pub struct SizeReporter(Signal<Size>);

impl SizeReporter {
    /// New reporter, size initialised to zero (no commit observed yet).
    pub fn new() -> Self {
        Self(Signal::new(Size::default()))
    }

    /// The reactive committed size, READ-ONLY (the runtime owns the
    /// report). Reads subscribe (PaintOnly when read from paint/derived); the
    /// runtime updates it after each real layout pass that moved this
    /// container's size beyond the change epsilon.
    pub fn size_signal(&self) -> ReadSignal<Size> {
        self.0.read_only()
    }

    /// The writable cell the container registers for the runtime's commit
    /// walk (`MountCtx::size_reporter`) — crate-internal: only the runtime
    /// writes a committed size.
    pub(crate) fn cell(&self) -> Signal<Size> {
        self.0.clone()
    }

    /// The current committed size value (`signal().get()`). Convenience for
    /// the common `reporter.size()` read; subscribes the calling reactive
    /// context exactly like `signal().get()`.
    pub fn size(&self) -> Size {
        self.0.get()
    }
}

impl Default for SizeReporter {
    fn default() -> Self {
        Self::new()
    }
}

/// **Container hover-within — a read-only view of whether the pointer is
/// inside a container**.
///
/// A `Clone` handle, the pointer-hover sibling of [`SizeReporter`] (every
/// clone reads the same container). Attach one with
/// [`Container::with_hover_reporter`]`(reporter.clone())`, then derive styling
/// off it — e.g. a background that lightens on hover.
///
/// The fact is the runtime's, not the reporter's: it reads the container's
/// pseudo-state bits (`pseudo::HOVER` on the container itself, or
/// `pseudo::HOVER_WITHIN` while the pointer is over a descendant), through
/// the container's mount-bound state source. So it is hover-*within* (the
/// whole padded box), NOT leaf-only: a clickable
/// `container().body(row(..))` reads hovered even though the pointer's
/// leaf-most hit is the inner content. A disabled container reads not
/// hovered. There is nothing to write: [`Self::hovered_signal`] hands out a
/// read-only signal.
///
/// **ALWAYS read it from paint/derived** (via [`Self::hovered`] /
/// `signal().get()`), NEVER a `layout()` body, so its subscription edge stays
/// [`openapp_signals::FieldTag::PaintOnly`]. It reads `false` until the
/// container is mounted. Attach a reporter to ONE container.
///
/// The reporter follows the container it is attached to: a container that is
/// rebuilt (a new node under `dynamic`) re-attaches it at mount, and the
/// old node's removal only unbinds the old node's own source.
#[derive(Clone)]
pub struct HoverReporter(
    openapp_widget::Attached<openapp_widget::MountBound<openapp_widget::PseudoBits>>,
);

impl HoverReporter {
    /// New reporter; `false` (not hovered) until its container mounts.
    pub fn new() -> Self {
        Self(openapp_widget::Attached::new())
    }

    /// The hovered-within flag as a read-only derived signal, owned by the
    /// calling reactive scope. Reads subscribe (PaintOnly when read from
    /// paint/derived); it flips as the pointer enters/leaves the container.
    pub fn hovered_signal(&self) -> ReadSignal<bool> {
        let this = self.clone();
        openapp_signals::derived(move || this.hovered())
    }

    /// The current hovered-within value. Subscribes the calling reactive
    /// context to the container's state source.
    pub fn hovered(&self) -> bool {
        self.0
            .get()
            .and_then(|states| states.get())
            .is_some_and(subtree_hovered)
    }
}

/// Whether `bits` say the pointer is over the node or inside it
/// (`HOVER | HOVER_WITHIN`, with DISABLED dominating).
fn subtree_hovered(bits: openapp_widget::PseudoBits) -> bool {
    crate::pseudo_state_paint::PseudoStateRead::from_bits(bits)
        .with_hover_within()
        .hovered()
}

impl Default for HoverReporter {
    fn default() -> Self {
        Self::new()
    }
}

/// Styled rectangular region. The HTML `<div>` analogue. One child.
///
/// All builder methods are infallible and return `Self` by value.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::container;
/// use openapp_widgets::Styled;
/// use openapp_geo::Insets;
/// use openapp_paint::{Color, Paint};
///
/// let _box = container()
///     .background(Paint::Solid(Color::rgb(0xEE, 0xEE, 0xEE)))
///     .padding(Insets { top: 8.0, right: 12.0, bottom: 8.0, left: 12.0 })
///     .corner_radius(4.0);
/// ```
///
/// # Cross-axis fill — an AUTO-cross-size Container ignores its parent's `align_items`
///
/// A non-root `Container` CROSS-FILLS by default: the reconciler stamps it
/// `align_self: Stretch`, and `align_self` beats a parent's `align_items`. So
/// a Container with an AUTO cross size is never placed by its flex parent's
/// alignment — under a `column().align(AlignItems::Center)`, a `text()` child
/// centers and shrink-wraps while a `Container` sibling spans the full width:
///
/// ```no_run
/// use openapp_widgets::{column, container, text};
/// use openapp_layout::AlignItems;
/// use openapp_style::Dimension;
/// use openapp_widget::{Sizable, SelfAlign};
///
/// let _ = column().align(AlignItems::Center)
///     .child(text("centered"))                              // centered, hugs its text
///     .child(container())                                   // spans 100% — NOT centered
///     .child(container().align_self(SelfAlign::Center))     // centered — the escape hatch
///     .child(container().width(Dimension::Px(120.0)));      // centered — sized, so the
///                                                           // stretch is inert and the
///                                                           // parent's align places it
/// ```
///
/// **A Container that DECLARES a definite cross extent follows its parent's
/// `align_items`** (the inert-family-stretch rule): stretch
/// exists to fill an auto cross size, and with a declared `.width(..)` (under
/// a `Column`) / `.height(..)` (under a `Row`) it could only degenerate to
/// flex-start — silently gluing a sized divider or badge to the start edge
/// while the parent says `Center`. The default stamp is dropped in exactly
/// that case, so the parent's alignment governs, like CSS `align-self: auto`.
///
/// **To place an auto-sized Container ITSELF, use [`Sizable::align_self`]** —
/// a declared value overrides the default stretch. Note the asymmetry is
/// invisible until the Container has a [`Self::background`](openapp_widget::Styled::background) or
/// [`Self::border`](openapp_widget::Styled::border), at which point a full-width band appears where a hugging
/// box was intended.
///
/// Do not reach for [`Self::align`] here: that positions this Container's
/// CHILD *inside* it — the same word on the other side of the box. The two
/// compose (`.align_self(..)` places the box; `.align(..)` places what's in it).
///
/// The stretch default is deliberate — it is what makes a `Container` wrapping
/// a `ScrollArea` fill its parent instead of collapsing to zero on the cross
/// axis. Pinned by the witnesses
/// `behav_container_align_self_vs_parent_align_items` (the auto-cross-size
/// law + escape hatch) and
/// `behav_inert_family_stretch_defers_to_parent_align` (the definite-extent
/// refinement).
///
/// # Main-axis: a non-root Container also GROWS by default — pin it with `.hug()`
///
/// The reconciler likewise stamps a non-root `Container` `flex_grow: 1`, so a
/// bare header/footer/pill fights the body for its flex parent's free MAIN
/// extent (a `Column`'s free height, a `Row`'s free width). To pin one at its
/// content size, use [`Sizable::hug`] — the canonical spelling of the
/// `.flex_grow(0.0)` pin move:
///
/// ```no_run
/// use openapp_widgets::{column, container};
/// use openapp_widget::Sizable;
///
/// let _ = column()
///     .child(container().hug())   // pinned to its content height (header)
///     .child(container());        // grows into the remaining height (body)
/// ```
///
/// `.hug()` touches ONLY the main-axis grow — the cross-axis `Stretch` above is
/// untouched, so `container().hug()` still spans the cross axis. Its inverse
/// (grow-and-fill on both axes) is [`Sizable::fill`].
pub struct Container {
    length_context: crate::typography::LengthContext,
    /// Disables this whole SUBTREE (`.disabled(..)`). `None` =
    /// never set: the runtime's DISABLED producer has nothing to read.
    disabled: Option<openapp_widget::MaybeSignal<bool>>,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,
    /// **The ONE style storage** for `background` / `border` /
    /// `corner_radius` / `shadow` / `padding`. The box builders
    /// (`background` / `padding` / `border` / `corner_radius` / `shadow`, the
    /// `Styled` properties) write its base slot, `.hover_style(..)` its hover
    /// slot; the paint / layout bodies read the resolved value through the one
    /// resolver (no stock pack: an undeclared field is its cascade-reset
    /// default, `Paint::TRANSPARENT` / `0.0` / `Border::NONE` / `Shadow::NONE`
    /// / `Insets::default()`). `opacity` lives here too: the runtime reads it
    /// as the node's GROUP opacity and composites the whole subtree in one
    /// layer (`paint_subtree`).
    slots: StyleSlots<StyleProps>,
    chrome: openapp_widget::SurfacePaintState,
    /// Additional LOGICAL
    /// leading-edge inset (in logical px) resolved against the ctx
    /// [`openapp_geo::LayoutDirection`] at layout time: under `Ltr` it
    /// adds to the LEFT edge, under `Rtl` to the RIGHT edge. Stacks on top
    /// of the physical [`Self::padding`] (RD4 — `Insets` stays physical).
    /// Defaults to `0.0` (no logical inset).
    padding_start: f32,
    /// Additional LOGICAL
    /// trailing-edge inset (in logical px) resolved against the ctx
    /// [`openapp_geo::LayoutDirection`]: under `Ltr` it adds to the RIGHT
    /// edge, under `Rtl` to the LEFT edge. The mirror of
    /// [`Self::padding_start`]. Defaults to `0.0`.
    padding_end: f32,
    /// **ONE-SHOT: a left-button click was released inside the bounds.**
    /// An `Event<ClickEvent>` minted lazily by
    /// [`Self::clicked`]; a container nobody listens to does not claim
    /// `MouseUp` (dispatch-identical to a plain structural container).
    clicked: crate::lazy_event::LazyEvent<ClickEvent>,
    /// **Keyboard hook — the focus-scoped sibling of [`Self::clicked`].**
    /// `None` by default (no key handling; `handle` short-circuits every
    /// `KeyDown` to [`EventResult::Ignored`], so a container without a claim
    /// is dispatch-identical to a plain one). Set via [`Self::keys`]. When
    /// `Some`, a `UiEvent::KeyDown` routed to this container — because the
    /// container is the focus target, or because a focused DESCENDANT left
    /// the key unhandled and it bubbled up the ancestor chain — fires
    /// [`Self::key_pressed`] and reports `Handled` iff the claim covers the
    /// key. A container that carries a claim is also reported
    /// [`Widget::is_focusable`], so an app can focus the container itself
    /// (Tab / click / `request_focus`) and receive keys even when no
    /// focusable descendant is focused.
    keys: Option<openapp_widget::MaybeSignal<KeyClaim>>,
    /// **ONE-SHOT: a `KeyDown` reached this container** (see [`Self::keys`]).
    /// Minted lazily by [`Self::key_pressed`]; fired for every key that
    /// reaches the hook, claimed or not.
    key_pressed: crate::lazy_event::LazyEvent<KeyEvent>,
    /// **Opt-in reactive-size reporter.** `None` by default
    /// (no per-frame signal cost: the runtime's commit walk only does a
    /// single registry lookup per node). Set via
    /// [`Self::with_size_reporter`]; stashed here until
    /// [`Widget::mount`] fires with the container's
    /// canonical [`WidgetId`] and self-registers the reporter's signal into
    /// the arena's size-reporter registry. After registration the runtime
    /// publishes this container's committed size into the reporter's signal
    /// each layout pass (change-guarded, PaintOnly).
    size_reporter: Option<SizeReporter>,
    /// **Container hover-within** — this node's pseudo-state
    /// source, bound at [`Widget::mount`], so a `:hover` slot and an attached
    /// [`HoverReporter`] read the runtime's `HOVER | HOVER_WITHIN` bits (a
    /// flip marks nothing dirty; the read subscribes). `None` unless a hover
    /// slot is declared or a reporter attached. The handle is this node's own,
    /// bound once per mount through `MountCtx::bind`.
    node_states: Option<openapp_widget::MountBound<openapp_widget::PseudoBits>>,
    /// The attached [`HoverReporter`], attached to [`Self::node_states`] at
    /// mount.
    hover_reporter: Option<HoverReporter>,
    /// **The single `LayoutStyle` carrier.** Margin, the definite
    /// `width`/`height` and the min/max clamps all live in ONE
    /// [`openapp_widget::LayoutStyle`] carrier. Surfaced to
    /// the connected layout tree via the [`Widget::layout_style`] delegate
    /// (`Sizable::into_layout_style(self)`). Default ([`LayoutStyle::default`], every
    /// `Option` `None`) contributes nothing. The 6
    /// size builders (`width`/`height`/`min_width`/`min_height`/`max_width`/
    /// `max_height`) come from the [`Sizable`] trait defaults over this field.
    sizing: LayoutStyle,
    /// **Author-declared layout boundary.** When `true`
    /// (set via [`Self::layout_boundary`]), an interior `LayoutAffecting` edit
    /// stops the arena layout dirty cascade at this container instead of
    /// re-marking every ancestor up to the window root — surfaced to the runtime
    /// via the [`Widget::layout_boundary`] override. A safe-by-default
    /// optimization hint, never a correctness lever. Defaults to `false` (not a
    /// boundary).
    layout_boundary: bool,
    /// **".fill() means fill"**: the opt-in child
    /// anchor, `None` unless [`Self::align`] was called.
    ///
    /// * `None` (the default) — the FILL regime: a sole hug-natural child
    ///   fills this container's (padded) content box on BOTH axes (cross via
    ///   the reconciler's `align_items: Stretch`, main via the sole-child
    ///   `flex_grow: 1` base). Declared child extents / `.hug()` /
    ///   `IntrinsicLeaf` definite cells keep winning.
    /// * `Some(anchor)` — the anchored-hug behavior: the child keeps its
    ///   intrinsic size, placed at the anchor within the content box
    ///   (surfaced through the
    ///   [`openapp_widget::TaffyStyleContribution::FillContainer`] `align`
    ///   field; the `Row`-flex FILL maps it to child-facing
    ///   `justify_content` + `align_items`).
    align: Option<Alignment>,
    /// **`Container::clip_content` — opt-in overflow clip honoring
    /// [`Self::corner_radius`].** When `true` (set via
    /// [`Self::clip_content`]), this container declares a child-subtree clip to
    /// the runtime via [`Widget::mapping`]: the child recursion is
    /// bracketed in `save()` → clip → `restore()` at this container's committed
    /// `bounds`, rounded to the current `corner_radius` (an antialiased
    /// `clip_rrect` when the radius is `> 0`, a square `clip_rect` at `0`). A
    /// child pressed into a rounded corner is then trimmed to the arc instead
    /// of squaring it off — the `overflow: hidden`-honoring-`border-radius`
    /// primitive. Defaults to `false` (no clip:
    /// [`Widget::mapping`] returns `None`).
    clip_content: bool,
    /// Typed drop receptions declared through [`Self::drop_target`], each
    /// installed through the one `MountCtx::drop_target` registry on mount.
    transfers: Vec<TransferDeclaration>,
    /// The drag source declared through [`Self::drag_source`], installed
    /// through the one `MountCtx::drag_source` registry on mount.
    drag: Option<TransferDeclaration>,
    /// The accessibility declaration the shared [`openapp_widget::Accessible`]
    /// builders write (a name for an icon-only clickable row, a landmark role,
    /// or opting out).
    ax: openapp_widget::AxDecl,
}

/// One payload-typed drop reception or drag source, re-declared on every
/// mount.
type TransferDeclaration = std::rc::Rc<dyn Fn(&openapp_widget::MountCtx<'_>)>;

impl Container {
    /// Disable this container's whole SUBTREE: every
    /// descendant leaves the Tab ring and gives up focus, stops receiving
    /// activation input (clicks, keys, IME — wheel and pointer motion still
    /// pass, so a parent scrolls and a tooltip still explains why), shows the
    /// default cursor, reports `disabled` to assistive technology, and paints
    /// its disabled look. The same shape as every control's `.disabled(..)`;
    /// a bound signal re-enables the subtree when it flips back.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.disabled = Some(disabled.into());
        self
    }

    /// Empty container with no child, no styling.
    ///
    /// The default background is
    /// [`MaybeSignal::value`](openapp_signals::MaybeSignal::value)`(`[`Paint::TRANSPARENT`]`)` — i.e. no
    /// visible fill. The paint body short-circuits the `fill_rrect`
    /// call when the background is fully transparent, so the default
    /// costs no rasterizer work and no painter
    /// call.
    pub fn new() -> Self {
        Self {
            length_context: Default::default(),
            disabled: None,
            child: ChildSlot::default(),
            // CARD A6: every property `None` — the paint/layout bodies resolve
            // to the cascade-reset defaults (Paint::TRANSPARENT / Border::NONE /
            // 0.0 / Shadow::NONE / Insets::default()), byte-identical to the
            // pre-A6 discrete `MaybeSignal::value(..)` defaults, subscribing no
            // signal.
            slots: StyleSlots::default(),
            chrome: Default::default(),
            padding_start: 0.0,
            padding_end: 0.0,
            clicked: crate::lazy_event::LazyEvent::new(),
            keys: None,
            key_pressed: crate::lazy_event::LazyEvent::new(),
            size_reporter: None,
            node_states: None,
            hover_reporter: None,
            sizing: LayoutStyle::default(),
            layout_boundary: false,
            // sizing-ssot-21 (S2): `None` = the FILL regime — a bare
            // `container()` fills its sole hug-natural child the full padded
            // content box on both axes. `.align(a)` opts into the anchored
            // hug (`Some(a)`).
            align: None,
            // Non-breaking default: no overflow clip (`clip_children` → `None`).
            clip_content: false,
            transfers: Vec::new(),
            drag: None,
            ax: openapp_widget::AxDecl::default(),
        }
    }

    /// **Set the body** — the container's ONE slot (a
    /// single-child decorator has no `.child()`). Replaces any prior body.
    ///
    /// **Dual-mode adoption.** The child
    /// routes through [`openapp_widget::ChildSlot::new`]: when an
    /// ambient build cx is live (a build session — the closure a `WidgetApp`
    /// or a reactive builder runs), the child is
    /// inserted through the `insert_dyn` funnel AT CONSTRUCTION and only its
    /// arena id is stored; otherwise (the value-box
    /// fallback) the child is held inline as a boxed trait-object until this
    /// Container is itself inserted into a [`WidgetArena`], at which point
    /// the retained [`Widget::register_children`] compat drain inserts it
    /// and stores the resulting [`WidgetId`] in `child_id`. The user-facing
    /// API surface (the builder + the post-mount behavior) is unchanged.
    ///
    /// Replace semantics: a prior PENDING body is dropped; a prior
    /// cx-live-adopted body is queued for the arena's deferred drop
    /// ([`ChildSlot::replace`]) — it never stays in the arena without a parent.
    pub fn body(mut self, body: impl Widget + 'static) -> Self {
        self.child.replace(body.into_boxed_widget());
        self
    }

    /// Declare this container a layout boundary: its box does not depend on its
    /// content, so an interior edit stops the layout dirty cascade here instead
    /// of re-marking every ancestor up to the window root.
    ///
    /// A safe-by-default optimization HINT (never a correctness lever): if this
    /// container's own resolved size changes, everything reflows exactly as
    /// today. If interior content outgrows the box it clips/overflows per the
    /// normal overflow semantics ([`Self::corner_radius`](openapp_widget::Styled::corner_radius)); it never corrupts
    /// sibling layout. Default: not a boundary.
    pub fn layout_boundary(mut self) -> Self {
        self.layout_boundary = true;
        self
    }

    /// Clip child content to this container's box, honoring
    /// [`Self::corner_radius`](openapp_widget::Styled::corner_radius) — `overflow: hidden` that respects rounded
    /// corners.
    ///
    /// Off by default. When enabled, the runtime brackets the child paint
    /// recursion in a clip at this container's committed `bounds`: an
    /// antialiased rounded clip when `corner_radius > 0`, a plain square clip
    /// at `0`. A coloured child pressed into a rounded corner is then trimmed
    /// to the arc instead of squaring it off — so the corner integrity of a
    /// rounded surface (a chat bubble, a code block, a panel) no longer depends
    /// on padding staying larger than the radius; padding becomes purely
    /// aesthetic.
    ///
    /// **Reactive `corner_radius`.** The clip reads `corner_radius` through the
    /// same [`MaybeSignal::get`](openapp_signals::MaybeSignal::get) the paint body uses, under the widget's
    /// `PaintOnly` tracking guard — so a `Signal<f32>` radius that animates
    /// (e.g. a panel whose corners round as it expands) re-clips in lockstep
    /// with the background fill, no extra wake.
    ///
    /// **Composition.** The clip is installed OUTSIDE any nested scroll
    /// viewport or child transform, so a `ScrollArea` (or any subtree) inside a
    /// rounded, clipped container is itself trimmed to the rounded corner. The
    /// container's OWN ink — background fill, border stroke, drop shadow — is
    /// painted BEFORE the bracket and is NOT clipped (the border still strokes
    /// the full rounded outline; the shadow still casts outside `bounds`).
    ///
    /// ```no_run
    /// use openapp_widgets::container;
    /// use openapp_widgets::Styled;
    ///
    /// // A rounded panel whose child never squares the corners, even at zero padding.
    /// // (`no_run` like the sibling examples: `.body(..)` outside a build
    /// // session panics under the session-only construction model.)
    /// let panel = container()
    ///     .corner_radius(12.0)
    ///     .clip_content()
    ///     .body(container());
    /// let _ = panel;
    /// ```
    pub fn clip_content(mut self) -> Self {
        self.clip_content = true;
        self
    }

    /// Anchor the single child within this container's (padded) content box —
    /// the opt-in ANCHORED-HUG regime.
    ///
    /// By default (no `.align()` call) a
    /// `Container`'s sole hug-natural child FILLS the padded content box on
    /// both axes — `container().body(text_field)` yields a full-width field
    /// with zero explicit `.fill()`/align hand-work. Calling `.align(a)` opts
    /// OUT of the fill regime on BOTH axes: the child keeps its intrinsic
    /// size, anchored at `a`. `container().align(Alignment::Center).body(x)`
    /// centers `x` horizontally AND vertically — the idiomatic "center
    /// content in a box" (no filling-wrapper widget needed).
    ///
    /// `align` is [`openapp_geo::Alignment`]: the 9 PHYSICAL cardinals
    /// (`TopLeft` / `TopCenter` / `TopRight` / `CenterLeft` / `Center` /
    /// `CenterRight` / `BottomLeft` / `BottomCenter` / `BottomRight`) resolve
    /// identically across base-direction flips; the logical `Start*`/`End*`
    /// variants follow the layout direction (start = left in a left-to-right
    /// window, right in a right-to-left one).
    ///
    /// **Only visible when the box EXCEEDS the child** — a definite
    /// [`Self::width`]/[`Self::height`] larger than the child, or a box the
    /// parent stretches (a `Percent`/flex-grow size). A content-sized container
    /// hugs its child, so there is no slack to align into (same rule as
    /// flexbox). `.align(Alignment::TopLeft)` reproduces the pre-`-21`
    /// default (intrinsic child at the padding-inset origin) exactly.
    ///
    /// # This aligns the CHILD, not the Container
    ///
    /// If you came here to center the Container ITSELF within its parent, this
    /// is the wrong builder and it will silently do nothing visible — reach for
    /// [`Sizable::align_self`] instead:
    ///
    /// ```no_run
    /// use openapp_widgets::container;
    /// use openapp_geo::Alignment;
    /// use openapp_widget::{Sizable, SelfAlign};
    ///
    /// container()
    ///     .align_self(SelfAlign::Center)  // places the CONTAINER in its parent
    ///     .align(Alignment::Center);      // places the CHILD in the container
    /// ```
    ///
    /// A non-root Container cross-fills by default (`align_self: Stretch`) and
    /// therefore does NOT respond to its parent's `align_items` — see the
    /// cross-axis fill section on [`Container`] for the full rule and why.
    pub fn align(mut self, align: Alignment) -> Self {
        self.align = Some(align);
        self
    }

    /// Set this Container's outer margin: a [`SpacingInsets`](openapp_style::SpacingInsets)
    /// — four physical edges, each in pixels or a spacing token resolved
    /// against the cascade's spacing ramp (a plain [`Insets`] converts in).
    /// Surfaced to the layout tree via [`Widget::layout_style`].
    ///
    /// The size builders (`.width()`, `.height()`, their min / max clamps)
    /// come from the [`Sizable`] trait; `margin` stays inherent because
    /// `Sizable` has none.
    pub fn margin(mut self, m: impl Into<openapp_style::SpacingInsets>) -> Self {
        self.sizing.margin = Some(m.into());
        self
    }

    /// LOGICAL leading-edge
    /// padding (in logical px) resolved against the ctx
    /// [`openapp_geo::LayoutDirection`] at layout time.
    ///
    /// Under `Ltr` the logical start IS the LEFT edge (so `padding_start(p)`
    /// insets the left edge by `p`); under `Rtl` the start is the RIGHT edge
    /// (it insets the right edge instead). This stacks on top of the
    /// physical [`Self::padding`](openapp_widget::Styled::padding) — `geo::Insets` stays physical (RD4).
    /// The placement is resolved on the ARENA layout path
    /// (`__lay_out_children`), reading the per-frame direction
    /// the runtime threads into `MeasureCtx::direction`.
    pub fn padding_start(mut self, padding: f32) -> Self {
        self.padding_start = padding;
        self
    }

    /// LOGICAL trailing-edge
    /// padding (in logical px) resolved against the ctx
    /// [`openapp_geo::LayoutDirection`]. The mirror of
    /// [`Self::padding_start`]: under `Ltr` it insets the RIGHT edge, under
    /// `Rtl` the LEFT edge. Stacks on top of the physical [`Self::padding`](openapp_widget::Styled::padding).
    pub fn padding_end(mut self, padding: f32) -> Self {
        self.padding_end = padding;
        self
    }

    /// **ONE-SHOT event: a left-button click was released inside the
    /// bounds** (a press that dragged OUT and released outside is consumed
    /// without firing — `EventCtx::press_released_outside`). It is
    /// an [`Event<ClickEvent>`] the consumer `listen`s to (delivered in the
    /// flush's effect phase). `listen` keeps the listener for the life of the
    /// current scope, with nothing to hold; `subscribe` returns a guard for an
    /// earlier end. Minting the event (calling this) is what makes the container
    /// claim `MouseUp`; a container nobody listens to is dispatch-identical
    /// to a plain structural one.
    ///
    /// A clicked container is a CONTROL, with the contract a [`crate::Button`]
    /// has: it joins the Tab ring, Space or Enter activates it while it has
    /// focus, and assistive technology sees a button (named by its content
    /// child — a `text("Inbox")` body names it "Inbox") whose press action
    /// fires this event. Keyboard focus shows the stock focus ring around it,
    /// as on a Button; pointer focus shows none. Name a container whose
    /// content does not name it with
    /// [`openapp_widget::Accessible::accessibility_label`].
    pub fn clicked(&self) -> Event<ClickEvent> {
        self.clicked.get()
    }

    /// **Keyboard hook — the focus-scoped sibling of [`Self::clicked`]**:
    /// declare which keys this container CLAIMS
    /// (`claim`, a [`KeyClaim`] or a signal of one — the same reactive claim
    /// the editors take, matched by the same [`KeyClaim::claims`] rule) and
    /// observe every key that reaches it through [`Self::key_pressed`]. Whether
    /// a key is consumed or keeps bubbling is the declared [`KeyClaim`]; what
    /// to do with it is the event subscriber.
    ///
    /// A container with a claim is reported [`Widget::is_focusable`], so it
    /// joins the focus/tab ring and an app can focus it directly (Tab, click,
    /// or `request_focus`) — giving it keys even when nothing focusable sits
    /// inside it. A focused editable field consumes the keys it acts on
    /// (typed characters, Backspace, the arrows that move its caret, its
    /// shortcuts) before they can bubble, so those never reach this hook
    /// while the user is typing in a [`crate::TextField`] /
    /// [`crate::TextArea`]. **But a key the focused field reports
    /// [`EventResult::Ignored`] DOES bubble up and reach the hook** — a
    /// single-line field's ArrowUp / ArrowDown (it has no line to move to),
    /// and most importantly **Escape**, which a `TextField`
    /// deliberately leaves unhandled (it has no intrinsic cancel), so
    /// `keys(KeyClaim::Only(vec![Key::Escape]))` + a `key_pressed()`
    /// subscriber is exactly how an enclosing pane implements
    /// revert-on-Escape for an inline editor. Framework-reserved keys
    /// (Tab / Shift+Tab focus cycling, the active FindBar's Esc, and
    /// Cmd/Ctrl menu accelerators) are intercepted before the bubble walk
    /// and do not reach here — bind a Cmd/Ctrl command with
    /// [`crate::Button::shortcut`] instead.
    ///
    /// ```ignore
    /// let pane = container()
    ///     .keys(KeyClaim::Only(vec![Key::Escape]))
    ///     .body(text_field(draft).build());
    /// let _sub = pane.key_pressed().subscribe(move |ev| {
    ///     if matches!(ev.key, Key::Escape) { revert(); }
    /// });
    /// ```
    ///
    /// # Panic isolation
    ///
    /// The dispatch runs no user code: the claim decides `Handled` /
    /// `Ignored` from data, so a panicking subscriber can neither swallow a
    /// key nor unwind the framework's dispatch stack — it follows the effect
    /// panic policy at the flush.
    pub fn keys(mut self, claim: impl Into<openapp_widget::MaybeSignal<KeyClaim>>) -> Self {
        self.keys = Some(claim.into());
        self
    }

    /// **ONE-SHOT event: a `KeyDown` reached this container** — see
    /// [`Self::keys`] (the hook is only wired once a claim is set). Fired
    /// with the [`KeyEvent`] (`{ key, modifiers, repeat }`) for EVERY key
    /// that reaches the hook, claimed or not; delivered in the flush's
    /// effect phase.
    pub fn key_pressed(&self) -> Event<KeyEvent> {
        self.key_pressed.get()
    }

    /// **Attach a [`SizeReporter`] so this container's
    /// committed size is published reactively after each layout pass.**
    ///
    /// Opt-in: only containers with a reporter get a registry entry (the
    /// runtime's commit walk visits every widget every pass, so a default-on
    /// reporter would mint a signal per widget). The reporter's
    /// [`Signal<Size>`] is registered against the arena keyed by THIS
    /// container's [`WidgetId`] — resolved in [`Widget::mount`]
    /// (the existing post-id arena hook, reused; NO new `__` method) once the
    /// container is inserted and its canonical id is minted.
    ///
    /// React via `derived(|| reporter.size_signal().get())` / `dynamic(...)`.
    /// Read the reporter from paint/derived, NEVER from a `layout()` body, so
    /// its edge stays PaintOnly (the no-re-layout-storm contract, RS-7).
    ///
    /// ```no_run
    /// use openapp_widgets::{container, SizeReporter};
    /// let reporter = SizeReporter::new();
    /// let view = container().with_size_reporter(reporter.clone());
    /// // elsewhere: `reporter.size_signal().get()` reacts to this box's size.
    /// ```
    pub fn with_size_reporter(mut self, reporter: SizeReporter) -> Self {
        self.size_reporter = Some(reporter);
        self
    }

    /// **Container hover-within — attach a [`HoverReporter`]**, a read-only
    /// view of whether the pointer is over this container or any descendant.
    ///
    /// The reporter reads this container's pseudo-state bits (the runtime's
    /// `HOVER` / `HOVER_WITHIN`) through the state source bound at
    /// [`Widget::mount`]; nothing publishes into it.
    ///
    /// Derive styling off it — `background(derived(move || if reporter.hovered()
    /// { HOVER } else { IDLE }))` composes with the existing reactive
    /// [`Self::background`](openapp_widget::Styled::background). Read the reporter from paint/derived
    /// ([`HoverReporter::hovered`] / `signal().get()`), NEVER from a `layout()`
    /// body, so its edge stays PaintOnly.
    ///
    /// ```no_run
    /// use openapp_widgets::{container, HoverReporter};
    /// let hovered = HoverReporter::new();
    /// let view = container().with_hover_reporter(hovered.clone());
    /// // elsewhere, from a derived/paint context: `hovered.hovered()` reacts to
    /// // the pointer entering/leaving this container's bounds.
    /// ```
    pub fn with_hover_reporter(mut self, reporter: HoverReporter) -> Self {
        self.node_states
            .get_or_insert_with(openapp_widget::MountBound::new);
        self.hover_reporter = Some(reporter);
        self
    }

    /// **Receive drops of payload `T`** on this container. The
    /// declaration is installed through `MountCtx::drop_target` on every mount
    /// — the same registry a widget's own mount declares into — so its
    /// `resolve` filters, its `hovered` signal tracks the hover, and the
    /// handler commits exactly as for any drop target. OS file drops arrive as
    /// [`openapp_widget::DroppedFiles`]; call this once per payload type.
    ///
    /// ```ignore
    /// let highlight = Signal::new(false);
    /// container().body(content).drop_target(
    ///     DropDecl::new(move |files: DroppedFiles, _| opened.set(files.paths))
    ///         .hovered(highlight.clone()),
    /// )
    /// ```
    pub fn drop_target<T: 'static>(mut self, declaration: openapp_widget::DropDecl<T>) -> Self {
        self.transfers.push(std::rc::Rc::new(move |mount| {
            mount.drop_target(declaration.clone())
        }));
        self
    }

    /// **Make this container draggable, carrying payload `T`** — the sending
    /// twin of [`Self::drop_target`]. The declaration is installed through
    /// `MountCtx::drag_source` on every mount, the one registry a widget's own
    /// mount declares into: a press-and-drag on the container or anything in
    /// it (the source is always composed) snapshots the payload at the press
    /// position and carries it to any [`Self::drop_target`] (or widget drop
    /// target) of type `T`. One source per container; a later call replaces
    /// an earlier one.
    ///
    /// ```ignore
    /// container().body(text(&name)).drag_source(DragSourceDecl::new(move |_| name.clone()));
    /// container().body(trash).drop_target(DropDecl::new(move |name: String, _| delete(&name)));
    /// ```
    pub fn drag_source<T: 'static>(
        mut self,
        declaration: openapp_widget::DragSourceDecl<T>,
    ) -> Self {
        let declaration = declaration.composed(true);
        self.drag = Some(std::rc::Rc::new(move |mount| {
            mount.drag_source(declaration.clone())
        }));
        self
    }

    // **Phase 5.0-i18n C6/B2b (`p5i18n-20`)** — the logical→physical
    // horizontal-padding resolution that used to live here as
    // `resolved_horizontal_padding` was retired with the
    // `__lay_out_children` placement driver (P4.15.14-a). The identical
    // computation (`start→left/end→right` under Ltr, mirrored under Rtl)
    // now runs in the Taffy reconciler against the `FillContainer`
    // contribution emitted by `taffy_style_contribution` — see
    // `openapp-widget/src/shadow.rs` (~L1223). Removing the orphaned copy
    // keeps a single source of truth for the placement.
}

impl Default for Container {
    fn default() -> Self {
        Self::new()
    }
}

/// Shorthand free fn — equivalent to [`Container::new`].
pub fn container() -> Container {
    Container::new()
}

impl Renderable for Container {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        // Reactive corner radius (parity with `background` / `border`). Read
        // ONCE via `MaybeSignal::get()` — the shadow silhouette, the background
        // fill, and the border stroke all consult it, so a single subscribing
        // read registers the `(widget_id, PaintOnly)` auto-tracking edge for a
        // `Signal<f32>` variant (a `set()` then repaints with the new radius).
        // The `Static(0.0)` default clones without subscribing — zero cost for
        // the common square-corner case. MUST be `.get()`, not `.peek()` (the
        // same Pitfall 4 the background read documents below).
        let resolved = self.resolved();
        let corner_radius = resolved.corner_radius;
        self.chrome
            .paint_shadow(ctx, bounds, corner_radius, resolved.shadow(ctx.app_theme()));
        let bg = resolved.fill(ctx.app_theme());
        if !is_fully_transparent(&bg) {
            ctx.painter.fill_rrect(bounds, corner_radius, &bg);
        }
        let stroke = resolved.border(ctx.app_theme());
        self.chrome.paint_border(ctx, bounds, corner_radius, stroke);
        if self.clicked.is_armed() {
            // A clicked container is a control: keyboard focus shows the
            // stock focus ring a Button shows; a pointer-focused one shows none.
            let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
            let (ring, armed) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
            self.chrome
                .paint_outline(ctx, bounds, corner_radius, ring, armed);
        }

        // The runtime paints the registered child at its solved allocation.
        // Sampling this node's body paints only its own chrome.
    }
}

/// The two required [`Sizable`] accessors over Container's
/// single `sizing` field. The 6 size builders (`width`/`height`/`min_width`/
/// `min_height`/`max_width`/`max_height`, each `impl Into<Dimension>`) and the
/// `into_layout_style` runtime read point are the trait DEFAULTS — Container
/// inherits them, so they are NOT re-declared inherently here.
impl Sizable for Container {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_label`,
/// `accessibility_role`, `accessibility_hidden`) for a container: name a
/// clickable row whose content does not name it, declare a landmark, or opt a
/// decorative box out.
impl openapp_widget::Accessible for Container {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// CARD A6 / `style-one-storage` — Container's one style storage; the whole
/// property vocabulary (`openapp_widget::Styled`) comes with it. It paints its
/// box (fill, padding, border, corner radius, shadow) and resolves `:hover` —
/// hover-WITHIN, the pointer anywhere over the container or a descendant. Its
/// outline and its focus, press and disabled states are not styleable, so
/// those are rejected; a clicked container paints the stock keyboard focus
/// ring a Button paints.
impl Styleable for Container {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Padding
                | StyleTarget::Border
                | StyleTarget::CornerRadius
                | StyleTarget::Shadow
                | StyleTarget::Hover
        )
    }

    /// Declare the `:hover` overlay — hover-WITHIN. Resolving it reads the
    /// container's pseudo-state source (`HOVER | HOVER_WITHIN`), so declaring
    /// the slot binds one at mount.
    fn hover_style(mut self, s: impl Into<StyleProps>) -> Self {
        openapp_style::write_style_slot(&mut self, Some(StyleTarget::Hover), s.into());
        self.node_states
            .get_or_insert_with(openapp_widget::MountBound::new);
        self
    }
}

impl Container {
    /// The pseudo-states the container resolves — `:hover` (hover-within) —
    /// observed only where they can change something: the paint reads the
    /// reporter when a hover slot is declared, a measure only when that slot
    /// declares a layout-affecting field (so a hover that only recolours never
    /// re-measures).
    fn states(&self, for_layout: bool) -> PseudoStates {
        let observe = if for_layout {
            self.slots.declares_layout_in(StyleTarget::Hover)
        } else {
            self.slots.declares(StyleTarget::Hover)
        };
        PseudoStates::new().with_hover(
            observe
                && self
                    .node_states
                    .as_ref()
                    .and_then(|s| s.get())
                    .is_some_and(subtree_hovered),
        )
    }

    /// The PAINT read of this container's box through the one resolver (no
    /// stock pack; subscribing, so a bound signal repaints).
    fn resolved(&self) -> ComputedStyle {
        resolve_style_slots(
            &self.length_context.cascade(),
            &self.slots,
            &StyleSlots::default(),
            AccessibilityPreferences::default(),
            self.states(false),
        )
    }

    /// The LAYOUT read of this container's box (a declared padding / border
    /// subscribes the measure; a paint-only field does not).
    fn resolved_for_layout(&self) -> ComputedStyle {
        resolve_style_slots_for_layout(
            &self.length_context.cascade(),
            &self.slots,
            &StyleSlots::default(),
            AccessibilityPreferences::default(),
            self.states(true),
        )
    }

    /// The border DECLARATION (cascade-resolved, colour UNRESOLVED), read for
    /// layout and damage — the questions that have no theme.
    fn declared_border(&self) -> Border {
        self.resolved_for_layout().declared_border().clone()
    }

    /// The resolved `padding`, read for layout (a bound `Signal<Insets>`
    /// subscribes the `LayoutAffecting` edge — a `set()` re-measures).
    fn resolved_padding(&self) -> Insets {
        self.resolved_for_layout().padding
    }

    fn box_insets(&self, direction: openapp_geo::LayoutDirection) -> openapp_geo::BoxInsets {
        let resolved = self.resolved_for_layout();
        openapp_geo::BoxInsets::new(
            resolved.declared_border().insets(),
            openapp_geo::ContentInsets::directed(
                resolved.padding,
                self.padding_start,
                self.padding_end,
                direction,
            )
            .edges(),
        )
    }
}

impl Widget for Container {
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    // Card `w3-05`: the subtree-disable input, for the runtime producer.
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.disabled.clone()
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        _theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let mut states = self.states(false);
        states = states.with_disabled(state.disabled());
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::StyleSlots::default(),
            states,
        )
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        (self.slots.declares_box_geometry() || self.padding_start != 0.0 || self.padding_end != 0.0)
            .then(openapp_widget::GeometryMount::prepare)
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        self.chrome.prepare_box(
            ctx,
            bounds,
            self.box_insets(ctx.direction),
            self.resolved().shadow(ctx.app_theme),
        );
    }

    fn paint_overflow(&self) -> Insets {
        let resolved = self.resolved_for_layout();
        let (shadow, border) = (resolved.declared_shadow(), resolved.declared_border());
        // THEME-FREE damage path: a declared border's colour may be a ROLE,
        // whose alpha belongs to a theme this method has not got and must not
        // acquire. The conservative answer is "assume it inks": over-reporting
        // the antialiasing pixel only widens damage, where under-reporting
        // would clip a border's edge. (GroupBox already answered it this way.)
        openapp_widget::union_overflow(
            openapp_widget::union_overflow(
                self.chrome.shadow_reach(shadow),
                Insets::uniform(if border.insets().left > 0.0 { 1.0 } else { 0.0 }),
            ),
            self.chrome.outline_reach(),
        )
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        let border = self.resolved_for_layout().declared_border().clone();
        // Conservative for the same reason as `paint_overflow` above.
        openapp_widget::union_overflow(
            openapp_widget::union_overflow(
                self.chrome.painted_shadow_reach(),
                Insets::uniform(if border.insets().left > 0.0 { 1.0 } else { 0.0 }),
            ),
            self.chrome.painted_outline_reach(),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Phase-1 click resolution: invoke the handler on `MouseUp`.
        // Three-phase capture/target/bubble (P1.5) routes the event
        // here through the hit-test path; we treat any `MouseUp` over
        // our bounds as a click.
        if self.clicked.is_armed() {
            // A3-01: only a LEFT release activates (mirrors `radio.rs`); a
            // non-left `MouseUp` routed here by fresh hit-test must not click.
            if matches!(
                event,
                UiEvent::MouseUp {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                // Cancel-on-mouse-up-outside (the "Phase-4 enrichment per
                // ARCH §5.1" this arm long deferred): pointer capture now
                // delivers the terminating `MouseUp` even when the release
                // landed OUTSIDE our bounds (press→drag-out). Consume it
                // without firing `on_click` — the release-inside-bounds half
                // of the click contract. See `EventCtx::press_released_outside`.
                if ctx.press_released_outside() {
                    return EventResult::Handled;
                }
                // P1.6.4: `ClickEvent` is `#[non_exhaustive]` in
                // `openapp-widget`; construct via `Default` per the
                // canonical pattern. Fire the one-shot —
                // no user code runs inside dispatch (the E3 catch_unwind
                // wrap went with the closure; a subscriber panic follows the
                // effect panic policy at the flush, ARCH §14.2). The dispatch
                // result is `Handled`: the event WAS routed to a listener.
                self.clicked.fire(ClickEvent::default());
                return EventResult::Handled;
            }
        }
        // Keyboard activation of a clickable container (the Button contract):
        // Space / Enter while the container ITSELF is the focus target. A key a
        // focused descendant left unhandled bubbles past without clicking.
        if self.clicked.is_armed() && ctx.bubbled_from().is_none() {
            if let UiEvent::KeyDown {
                key: Key::Space | Key::Enter,
                repeat: false,
                ..
            } = event
            {
                self.clicked.fire(ClickEvent::default());
                return EventResult::Handled;
            }
        }
        // Keyboard hook (the focus-scoped sibling of the click arm above). A
        // `KeyDown` reaches a Container only via keyboard focus: either this
        // container is the focus target (it IS `is_focusable()` when it carries
        // a claim) or a focused DESCENDANT left the key unhandled and it
        // bubbled up the ancestor chain (`dispatch`'s BUBBLE phase). Owner
        // ruling #1: fire the `key_pressed` one-shot with the `KeyEvent`
        // payload and decide `Handled` / `Ignored` from the DECLARED claim —
        // no user code runs here, so a subscriber can neither swallow a key
        // nor unwind the dispatch stack. Claimed ⇒ `Handled` (stops
        // bubbling); otherwise `Ignored` (keeps bubbling to ancestors /
        // framework defaults).
        if let Some(claim) = self.keys.as_ref() {
            if let UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } = event
            {
                self.key_pressed
                    .fire(KeyEvent::new(key.clone(), *modifiers, *repeat));
                return if claim.peek().claims(key, modifiers) {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                };
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        // A plain structural Container is NOT a focus target. A Container that
        // carries a `keys(..)` claim DOES become one: it joins the focus/tab
        // ring so an app can focus the container itself (Tab / click /
        // `request_focus`) and receive keys even when no focusable descendant
        // is focused — the enabling half of the focus-scoped keyboard hook
        // (`keys` docs). Keys from focused descendants still bubble to a
        // non-focused container regardless; this only widens WHERE focus can
        // land. A CLICKABLE container is a control and a focus target too.
        self.keys.is_some() || self.clicked.is_armed()
    }

    /// A clickable container takes the runtime's Space / Enter `:pressed`
    /// arm like every activating control.
    fn activates_on_space_enter(&self) -> bool {
        self.clicked.is_armed()
    }

    /// The declared accessibility; a clickable container is labelled by its
    /// content child by default (an explicit `accessibility_label` wins).
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        if self.clicked.is_armed() {
            self.ax.clone().with_labelled_by(self.child.id())
        } else {
            self.ax.clone()
        }
    }

    /// A clickable container publishes a button; any other container publishes
    /// only when the app declared a name or role (a named group or landmark).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        if self.clicked.is_armed() {
            Some(openapp_widget::AccessibilityNode::new(
                openapp_a11y::AxRole::Button,
            ))
        } else if self.ax.opted_in() {
            Some(openapp_widget::AccessibilityNode::new(
                openapp_a11y::AxRole::Generic,
            ))
        } else {
            None
        }
    }

    /// The press an assistive technology sends a clickable container fires
    /// [`Container::clicked`].
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node && self.clicked.is_armed() {
            openapp_widget::AxActionTable::default()
                .click(|_ctx| self.clicked.fire(ClickEvent::default()))
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Q39 Path B (post-P1.5.5): populate `out` with the registered
        // arena id, if any. Pre-registration this is `None` (the child
        // is still inline in `self.child`); the runtime's traversal
        // sees an empty children list. Pre-registration layout can measure
        // the pending value; paint draws only this node's chrome. After
        // registration `child_id` is `Some`
        // and the runtime's hit-test / layout / paint traversals
        // descend into the child via the arena.
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    fn type_name(&self) -> &'static str {
        "Container"
    }

    /// Contribute this
    /// Container's single-child FILL style to its persistent shadow node:
    /// [`TaffyStyleContribution::FillContainer`] with this Container's
    /// `padding` and `full_bleed_child: false`. The FILL is a `Row` flex
    /// container. A DEFAULT container (`align: None` — no
    /// `.align()` call) fills its sole hug-natural child the FULL padded
    /// content box on BOTH axes (cross via the reconciler's child-facing
    /// `align_items: Stretch`, main via the sole-child `flex_grow: 1` base);
    /// `.align(a)` (`Some`) opts into the anchored-hug regime — the child
    /// keeps its intrinsic size at the anchor. Declared child extents /
    /// `.hug()` / `IntrinsicLeaf` definite cells keep winning through the
    /// W1b overlay + CSZ-1 precedence.
    ///
    /// [`TaffyStyleContribution::FillContainer`]: openapp_widget::TaffyStyleContribution::FillContainer
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_border(self.declared_border().insets())
                .with_padding(self.resolved_padding())
                // p5i18n-20 — carry the LOGICAL start/end insets onto the
                // contribution; the reconciler resolves them to the physical
                // left/right edges against the per-window base direction (the
                // old `__lay_out_children` placement path the resolution used to
                // live on was retired by the Taffy migration).
                .with_logical_padding(self.padding_start, self.padding_end)
                // sizing-ssot-21 (S2) — the opt-in child anchor: `None` (no
                // `.align()` call) = the fill regime; `Some(a)` = anchored hug.
                .with_anchor(self.align), // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                          // reactive wrapper - grows unconditionally.
        )
    }

    /// **Author-declared layout boundary.** Surfaces the
    /// [`Self::layout_boundary`] opt-in to the runtime's `ancestor_walk_for_layout`
    /// cascade stop. When set, an interior `LayoutAffecting` edit stops the arena
    /// layout dirty cascade at this container (ancestors up to the window root
    /// stay clean) while the boundary + its interior still relayout — a
    /// safe-by-default optimization hint, never a correctness lever.
    fn layout_boundary(&self) -> bool {
        self.layout_boundary
    }

    /// **`Container::clip_content` opt-in** — declare an overflow clip to the
    /// runtime honoring [`Self::corner_radius`](openapp_widget::Styled::corner_radius). Returns `None` (the default)
    /// unless `.clip_content()` was called, so a container that never opts in
    /// changes nothing (the runtime installs no bracket).
    ///
    /// The band is this container's full committed `bounds` (the SAME rounded
    /// rect the background `fill_rrect` uses), so the child is trimmed to the
    /// exact corner arc. `corner_radius` is read via [`MaybeSignal::get`](openapp_signals::MaybeSignal::get) —
    /// under this widget's `PaintOnly` tracking guard at the `paint_subtree`
    /// read site — so a reactive radius re-clips in lockstep with the fill,
    /// mirroring the `.get()` the paint body already performs.
    fn mapping(&self) -> openapp_widget::Mapping {
        let length_context = self.length_context.clone();
        if !self.clip_content
            && !self.slots.declares_box_geometry()
            && self.padding_start == 0.0
            && self.padding_end == 0.0
        {
            return openapp_widget::Mapping::new();
        }
        // The clip reads the same resolved box the paint does (one resolver,
        // over cheap handle clones of the declaration).
        let slots = self.slots.clone();
        let states = self
            .slots
            .declares(StyleTarget::Hover)
            .then(|| self.node_states.clone())
            .flatten();
        let clip = self.clip_content;
        let start = self.padding_start;
        let end = self.padding_end;
        openapp_widget::Mapping::new().clip(openapp_widget::MappingValue::computed(move |bounds| {
            let resolved = resolve_style_slots(
                &length_context.cascade(),
                &slots,
                &StyleSlots::default(),
                AccessibilityPreferences::default(),
                PseudoStates::new().with_hover(
                    states
                        .as_ref()
                        .and_then(|s| s.get())
                        .is_some_and(subtree_hovered),
                ),
            );
            let border = resolved.declared_border().clone();
            // Direction does not change the total shortfall for valid padding.
            let insets = openapp_geo::BoxInsets::new(
                border.insets(),
                openapp_geo::ContentInsets::directed(
                    resolved.padding,
                    start,
                    end,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .edges(),
            );
            let shortfall = insets.shortfall(bounds.size);
            (clip || shortfall.width > 0.0 || shortfall.height > 0.0)
                .then(|| openapp_widget::inner_border_clip(bounds, resolved.corner_radius, &border))
        }))
    }

    /// Contribute this Container's
    /// [`openapp_widget::LayoutStyle`] (margin + definite width/height + min/max
    /// clamps) to the connected layout tree by DELEGATING through
    /// [`Sizable::into_layout_style`] (`*self.sizing()`). Re-uses the EXISTING
    /// [`Widget::layout_style`] hook — zero new runtime-dispatched trait methods
    /// (cross-cutting constraint (a)). A default `LayoutStyle` (every `Option` `None`)
    /// contributes nothing → byte-identical to pre-adopt.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // Self-register an attached `SizeReporter`'s signal
        // into the arena's size-reporter registry, keyed by THIS container's
        // canonical `WidgetId` (`my_id`, just minted by `insert_dyn` after
        // `insert_inner`). This is the opt-in registration seam: the runtime's
        // commit walk reads it back at the `bounds.insert` site and publishes
        // the committed size.
        //
        // We REUSE this existing post-id `&WidgetArena` hook — the first-class
        // `mount` (post hook-removal) — adding NO new Widget
        // method, honoring the "signals/data, not hooks" doctrine, precisely
        // because it fires AFTER the canonical id is known and hands the arena
        // (whose size-reporter registry is interior-mutable). Auto-unregister on widget
        // removal is handled by `WidgetArena::remove`.
        if let Some(reporter) = &self.size_reporter {
            mount.size_reporter(reporter.cell());
        }
        // w5-56 — hover-within is the runtime's HOVER / HOVER_WITHIN bits:
        // bind this node's own state source (once, through the door), and
        // attach an app-held `HoverReporter` to it. A rebuilt container
        // re-attaches the reporter while the old node is still mounted; the
        // old node's removal unbinds only the old node's handle.
        if let Some(states) = &self.node_states {
            if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
                mount.bind(states, source);
            }
            if let Some(reporter) = &self.hover_reporter {
                reporter.0.attach(states.clone());
            }
        }
        // `.drop_target(..)` receptions and the `.drag_source(..)`, through the one registry.
        for declare in &self.transfers {
            declare(mount);
        }
        if let Some(declare) = &self.drag {
            declare(mount);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }

    // P4.15.14-a — `Container::__lay_out_children` (the SA32 single-child
    // placement hook the deleted old per-container driver called) is
    // RETIRED. Under the connected tree the Container contributes its
    // padding + `FillContainer` shape via `taffy_style_contribution` and the single
    // solve places its child inside the padded content box; the re-homed
    // commit-walk side-effects (ADR §(f)) fire the ScrollArea-inside-
    // Container `content_size.set` that this hook's pre-measure used to
    // trigger. The padding-honoring placement is now the
    // `FillContainer { padding }` contribution (`taffy_style_contribution` below).
}

/// __test-support helpers. Gated behind the crate's
/// `__test-support` feature (Q18 exemption — these accessors expose only
/// `openapp-*` types so the gate is for surface-area discipline rather
/// than foreign-type leak prevention).
#[cfg(any(test, feature = "__test-support"))]
impl Container {
    /// Read the configured corner radius (__test-support). Reads the current
    /// [`MaybeSignal<f32>`] value via `get()` — for a `Signal` variant this
    /// returns the live value (and subscribes if called under a tracking
    /// scope, matching the paint-body read).
    #[doc(hidden)]
    pub fn corner_radius_for_test(&self) -> f32 {
        self.resolved().corner_radius
    }

    /// Read the configured padding (__test-support).
    #[doc(hidden)]
    pub fn padding_for_test(&self) -> Insets {
        self.resolved_padding()
    }

    /// Read the configured border (__test-support). Defaults to
    /// [`Border::NONE`] until [`Self::border`] is called. Reads the current
    /// [`MaybeSignal<Border>`] value via `get()` — for a `Signal` variant
    /// this returns the live value (matching the paint-body read).
    #[doc(hidden)]
    pub fn border_for_test(&self) -> Border {
        self.declared_border()
    }

    /// Whether a child is configured (__test-support).
    #[doc(hidden)]
    pub fn has_child_for_test(&self) -> bool {
        self.child.pending().is_some()
    }

    /// Whether a background is configured (__test-support).
    ///
    /// Returns `true` only when the
    /// *current* background paint is NOT fully transparent (the field
    /// is `MaybeSignal<Paint>` defaulting to
    /// `MaybeSignal::value(Paint::TRANSPARENT)`, so calling
    /// `.background(Paint::Solid(Color::rgba(R,G,B,0)))` explicitly
    /// returns `false`).
    #[doc(hidden)]
    pub fn has_background_for_test(&self) -> bool {
        // Theme-free by design: a literal background ignores the argument, and
        // a role-valued one resolves to a real fill under the stock light
        // theme — either way the question this helper answers ("is anything
        // painted here?") is the same.
        !is_fully_transparent(&self.resolved().fill(&openapp_style::Theme::light()))
    }
}

/// `true` when `paint` is a [`Paint::Solid`] with zero alpha (the
/// transparent sentinel). Replaces the prior `Option::None` "no fill"
/// semantics; the paint body short-circuits the `fill_rrect` call when
/// this returns `true`.
///
/// **Pattern-match rather than `==`.** [`Paint`] does NOT implement
/// `PartialEq` workspace-wide. Comparing against
/// `Paint::TRANSPARENT` via `==` would not compile; the match arm
/// `Paint::Solid(c) if c.a() == 0` is the canonical detection shape.
/// Non-`Solid` variants (gradients, image paints) are never the
/// "transparent sentinel" — they always paint.
fn is_fully_transparent(paint: &Paint) -> bool {
    matches!(paint, Paint::Solid(c) if c.a() == 0)
}
