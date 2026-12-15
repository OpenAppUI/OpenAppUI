//! Scrolling: the [`ScrollController`] state and the single-child
//! [`ScrollArea`] viewport widget.
//!
//! [`ScrollController`] is pure state — three signals (offset, content size,
//! viewport size) plus imperative convenience methods. [`ScrollArea`] and
//! the [`scroll_area`] free function consume a controller and render a
//! scrollable viewport with an auto-hiding overlay scrollbar.
//!
//! # Scope
//!
//! - **Vertical scroll by default; horizontal is an opt-in.** A bare
//!   `scroll_area(child)` is vertical-only — it lays out the child at
//!   the viewport width and never translates horizontally.
//!   `ScrollArea::horizontal(true)` makes the content's cross (X) axis
//!   unbounded, so the [`ScrollController`]'s 2D offset drives a real
//!   `offset.x` (wheel-X delta, draggable bottom X-thumb, X overlay strip).
//! - **Single-child only.** Composition over multi-child specialization:
//!   wrap several children in a [`crate::Column`] or [`crate::Row`].
//! - **No animated scrolling.** A sudden content-size change (the child
//!   appends 50 items) redraws at the current offset.
//! - **No "rubber band" overscroll.** The offset is hard-clamped to
//!   `[0, max_offset]`.
//! - **No inertia of its own.** [`openapp_platform::UiEvent::Scroll`] is
//!   applied as delivered; trackpad momentum comes from the OS's own
//!   momentum scroll events.
//! - **Nested scroll chains.** The wheel is the runtime's
//!   declared-viewport step: the innermost viewport under the cursor takes
//!   it, and at its edge a [`ScrollArea`] (`EdgePolicy::Chain`) hands it on
//!   to the next enclosing viewport. A latched gesture stays on the viewport
//!   it started in.

use openapp_widget::ChildSlot;

use openapp_geo::{Alignment, WidgetId};
use openapp_style::Styleable;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Sizable, Widget, WidgetArena};

// w5-14a — the scroll controller lives in `openapp-widget` (the runtime drives
// the declared viewport's wheel through it); re-exported here unchanged.
pub use openapp_widget::ScrollController;

// ─────────────────────────────────────────────────────────────────────────
// ScrollArea (Phase 1.8 — viewport widget)
// ─────────────────────────────────────────────────────────────────────────

// w5-14c — `ScrollbarMode` moved down to openapp-widget (the declaration's
// bar), re-exported here unchanged.
pub use openapp_widget::ScrollbarMode;

/// Single-child scrollable container with viewport clipping, mouse
/// wheel input, drag-thumb scrollbar, keyboard navigation
/// (PgUp / PgDn / Home / End), and a macOS-pattern auto-hiding
/// scrollbar overlay.
///
/// Owns its [`ScrollController`] by default. Multi-area-shared-scroll
/// scenarios pass an external controller via
/// [`ScrollArea::with_controller`].
///
/// # Example
///
/// ```no_run
/// use openapp_widgets::{column, scroll_area, text};
///
/// let _scrollable = scroll_area(
///     column().children((0..100).map(|i| text(format!("Item {i}")))),
/// );
/// ```
///
/// # Magic numbers (per AC #9)
///
/// - **12px** — right-edge scrollbar overlay strip width.
/// - **2s** — scrollbar auto-hide timeout after the last scroll event.
/// - **24px** — minimum thumb height (so very long content always has
///   a grabbable thumb).
/// - track / thumb inks — `defaults::scroll_track` / `defaults::scroll_thumb`
///   (`on_background` at ~6% / 47%; the thumb clears 3:1 over the track).
///
/// # Scope
///
/// Vertical by default (`.horizontal(true)` opts into 2D scrolling),
/// single-child only, no rubber-band overscroll, no inertia beyond the OS's
/// own momentum events; at its edge the wheel chains to the enclosing
/// viewport. See the module documentation for details.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct ScrollArea<C: Widget> {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot<C>,
    /// Arena id of the migrated child, set by
    /// [`Widget::register_children`]. `None` pre-registration (the
    /// child is still inline in [`Self::child`]); `Some` after
    /// migration, at which point [`Widget::children`] emits it and the
    /// runtime descends into the child via the arena. Cleared by
    /// [`Widget::forget_child`] on arena removal.
    /// Owned scroll controller. Replaceable via
    /// [`ScrollArea::with_controller`].
    controller: ScrollController,
    /// The scrollbar TRACK part ([`Self::track_style`]).
    track_part: openapp_widget::SurfaceChrome,
    /// The scrollbar THUMB part ([`Self::thumb_style`]).
    thumb_part: openapp_widget::SurfaceChrome,
    /// The VIEWPORT's own surface (`Styleable`): its background and corner
    /// radius paint under the content, its border over it. Undeclared, the
    /// viewport paints nothing (the stock look).
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    /// **The public horizontal-scroll
    /// GATE (governs LAYOUT + input + paint).**
    ///
    /// **DEFAULT `false`** (horizontal scrolling is opt-in): a no-setter
    /// `scroll_area(child)` is fully VERTICAL-ONLY. The flag drives THREE
    /// surfaces at once:
    ///  - **LAYOUT** — threaded into the `ScrollViewport` contribution's
    ///    `horizontal` field, it governs the content-root CROSS (X) axis:
    ///    `false` ⇒ `Definite(viewport.width)` (a `column(...)` FILLS the
    ///    width, its `Text` leaves WRAP, `content.width == viewport.width`,
    ///    `max_x ≡ 0`); `true` ⇒ `MaxContent` (wide content reports its full
    ///    natural width and overflows). A constraint-IGNORING leaf still
    ///    overflows under `false` and is CLIPPED (not reflowed).
    ///  - **INPUT** — `false` drops the wheel-X delta and forbids the X-thumb
    ///    drag (so the MouseMove X-arm is transitively unreachable).
    ///  - **PAINT** — `false` suppresses the bottom X-overlay strip.
    ///
    /// `true` (via [`ScrollArea::horizontal`]`(true)`) opts INTO 2D
    /// scroll on all three surfaces. Y-axis scroll is UNAFFECTED by this flag
    /// (the content-root MAIN axis is always `MaxContent`).
    horizontal_enabled: bool,
    /// **scroll-cleanup — when the scrollbar overlay is painted.**
    ///
    /// Build-time-fixed (set via [`ScrollArea::show_scrollbar`], default
    /// [`ScrollbarMode::Auto`]). Read by value (no `Signal`) in
    /// the runtime scrollbar's visibility gate:
    /// - `Auto` (default): shown while dragged or inside the autohide window
    ///   (the runtime's bar).
    /// - `Always`: paint regardless of the autohide deadline (still bounded by
    ///   the runtime's per-axis overflow gate).
    /// - `Never`: never paint the overlay (the gate returns early).
    scrollbar_mode: ScrollbarMode,
    /// Read-only binding to the runtime's committed viewport bounds.
    /// Pointer handling does not depend on an intervening paint.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// **The declared viewport sizing carrier.** A single
    /// [`LayoutStyle`] holding the optional definite
    /// `width`/`height` + min/max clamps the per-axis [`Sizable`] builders
    /// write (`width`/`height`/`min_width`/`min_height`/`max_width`/`max_height`
    /// on [`ScrollArea`]). Surfaced via the [`Widget::layout_style`]
    /// delegate so the `C::ScrollViewport` reconciler arm
    /// (`openapp-widget/src/shadow.rs`) can pin the viewport clip box.
    ///
    /// **W1b suppression / in-arm honoring (do NOT "fix" the arm read as
    /// redundant).** The generic `Widget::layout_style()` overlay STAMP
    /// (`shadow.rs` W1b block) is EXPLICITLY SUPPRESSED for the
    /// `ScrollViewport` contribution (the viewport is the size-authoritative
    /// clip box). So this `sizing` does NOT reach the viewport via the overlay;
    /// the `C::ScrollViewport` arm itself reads `layout_style()` and honors the
    /// declared size/min/max, Some-gated per axis (an unset axis is
    /// byte-identical to the pre-A7 grow-fill selection). Default
    /// ([`LayoutStyle::default`], every `Option` `None`) ⇒ the unchanged grow-fill.
    sizing: LayoutStyle,
    /// **Placement of a child that FITS the viewport.**
    ///
    /// The [`Alignment`] anchor applied to a child whose committed content
    /// extent is SMALLER than the viewport on an axis (there is positive
    /// slack). Build-time-fixed via [`ScrollArea::content_align`], read once
    /// per axis in [`Widget::mapping`], where the resolved placement
    /// [`Point`] (`Alignment::resolve(viewport, content)`) is subtracted from
    /// the scroll offset so `paint`'s `translate(−offset)` shifts the child
    /// into place. Because the pad flows through the ONE `scroll_offset`
    /// reader, paint / events / damage / cursor / window-mapping all honor it
    /// by construction (the event-space re-contract folds the SAME offset).
    ///
    /// **DEFAULT [`Alignment::TopLeft`] — a fitting child sits at the
    /// top-left** (note [`Alignment::default`] is [`Alignment::Center`], so
    /// this field MUST be defaulted explicitly to `TopLeft` in
    /// [`Self::new_finalized`]). `TopLeft` resolves to a zero anchor on both
    /// axes ⇒ pad `(0, 0)` ⇒ no shift.
    ///
    /// **Per-axis, fit-only.** The pad applies INDEPENDENTLY per axis and ONLY
    /// where the child fits (slack `> 0` AND content extent `> 0`, guarding the
    /// pre-first-commit `content_size == 0` case). On an axis where the content
    /// OVERFLOWS the viewport the pad is `0` (alignment ignored — the axis
    /// scrolls normally); a `.content_align(Center)` viewport with a wide child
    /// still left-anchors + scrolls on X while it may center a shorter child on
    /// Y. Each pad is PIXEL-SNAPPED (`.round()`) — a fractional translate blurs
    /// content (house whole-pixel discipline).
    ///
    /// Logical Start/End alignment resolves against the mapping's runtime direction.
    /// Physical alignment variants retain their declared physical anchor.
    ///
    /// **Untested edge.** Sticky-on-scroll combined with a centered
    /// shorter-than-viewport child is untested: sticky only engages under
    /// overflow, where the pad is `0`.
    content_align: Alignment,
    /// **stick-to-bottom (follow-tail) — the public GATE.** Build-time-fixed via
    /// [`ScrollArea::stick_to_bottom`], **default `false`** (a no-setter area is
    /// byte-identical to today across layout / input / paint). When `true` the
    /// viewport follows its growing child to the bottom while the user is parked
    /// there, and stops following the instant the user scrolls away — the
    /// chat / log / terminal / streaming-output pattern. See the builder for the
    /// full contract. The following itself is the ENGINE's: the
    /// declaration carries `ScrollViewport::stick_to_end()` when this is set.
    stick_to_bottom: bool,
    /// The cumulative height inserted at the content's leading edge
    /// ([`ScrollArea::anchor_leading`]); `None`: no anchoring.
    anchor_leading: Option<openapp_signals::ReadSignal<f64>>,
}

/// Free-function constructor — mirrors the
/// `column()` / `row()` / `text()` precedent.
///
/// **Direct-`Widget` ergonomic (no builder).** Returns a fully-constructed
/// [`ScrollArea<C>`] directly — there is NO `ScrollAreaBuilder` and NO
/// terminal `.build()`. The configuration setters are `self`-consuming
/// methods ON the returned [`ScrollArea`]:
/// [`ScrollArea::with_controller`], [`ScrollArea::horizontal`],
/// [`ScrollArea::show_scrollbar`], plus the [`Sizable`] size builders (`.width` / `.height` / `.min_width` /
/// `.min_height` / `.max_width` / `.max_height`). So
/// `scroll_area(child).height(200.0).with_controller(c)` chains directly
/// and the result is usable wherever a `Widget` is expected
/// (e.g. `column().child(scroll_area(content))`).
pub fn scroll_area<C: Widget>(child: C) -> ScrollArea<C> {
    ScrollArea::new_finalized(child)
}

impl<C: Widget> ScrollArea<C> {
    /// Construct a [`ScrollArea`] over `child`. Mirrors [`scroll_area`]
    /// for callers who prefer the `T::new()` form; returns `Self`
    /// directly (there is no builder). Chain the `self`-consuming
    /// setters — [`Self::with_controller`], [`Self::horizontal`],
    /// [`Self::show_scrollbar`], and the [`Sizable`] size builders — then use
    /// the result as a `Widget`.
    pub fn new(child: C) -> Self {
        scroll_area(child)
    }

    /// Finalize a [`ScrollArea`] over `child` with every configurable
    /// field at its DEFAULT (`ScrollController::default()`,
    /// `horizontal_enabled = false`, `ScrollbarMode::Auto`, no
    /// accessibility, `LayoutStyle::default()`). The public constructors
    /// [`scroll_area`] / [`Self::new`] funnel through here; the
    /// `self`-consuming setters then mutate the returned area in place.
    ///
    /// Initial scrollbar visibility window is `Some(now + 2s)` per AC #9
    /// ("Initial state = visible for 2s after construction").
    fn new_finalized(child: C) -> Self {
        let child = ChildSlot::adopt(child);
        ScrollArea {
            ax: openapp_widget::AxDecl::default(),
            child,

            controller: ScrollController::default(),
            // scroll opt-in (ARCH §3.9) — default `false`: a no-setter
            // `scroll_area(child)` is fully VERTICAL-ONLY. `.horizontal(true)`
            // opts INTO 2D scroll.
            horizontal_enabled: false,
            // scroll-cleanup — default `Auto`: reproduces the shipped 2s
            // auto-hide-on-scroll-activity overlay byte-for-byte.
            scrollbar_mode: ScrollbarMode::Auto,
            track_part: openapp_widget::SurfaceChrome::default(),
            thumb_part: openapp_widget::SurfaceChrome::default(),
            slots: openapp_style::StyleSlots::default(),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            // A7 — default: no declared size (byte-identical grow-fill viewport).
            sizing: LayoutStyle::default(),
            // Card A — default `TopLeft` (NOT `Alignment::default()`, which is
            // `Center`): a no-`.content_align()` area is byte-identical to
            // pre-Card-A behavior (zero anchor ⇒ zero pad).
            content_align: Alignment::TopLeft,
            // stick-to-bottom — default OFF: a no-`.stick_to_bottom()` area
            // declares no `stick_to_end` (byte-identical to today).
            stick_to_bottom: false,
            anchor_leading: None,
        }
    }

    /// Borrow the underlying [`ScrollController`]. Useful for
    /// `ensure_visible` / `scroll_to_top` / etc. when the consumer kept
    /// its own [`ScrollController`] reference but wants to reach the
    /// widget-owned one (default case where `with_controller` was not
    /// called).
    pub fn controller(&self) -> &ScrollController {
        &self.controller
    }

    /// Pass an external [`ScrollController`] for multi-area-shared-
    /// scroll scenarios. By default [`ScrollArea`] owns its controller.
    pub fn with_controller(mut self, controller: ScrollController) -> Self {
        self.controller = controller;
        self
    }

    /// **scroll opt-in — enable horizontal scrolling.**
    ///
    /// **DEFAULT `false`** (opt-in flip): the content root is solved with the
    /// viewport width as DEFINITE cross-axis available space, so a
    /// `column(...)` FILLS the width (its `Text` leaves wrap) and only Y
    /// scrolls (`max_x ≡ 0`). `.horizontal(true)` makes the content-root cross
    /// (X) axis `MaxContent` (unbounded): wide content overflows and scrolls
    /// horizontally, the wheel-X delta advances the offset, the bottom X-thumb
    /// is draggable, and the bottom X-overlay strip paints. This single flag
    /// governs LAYOUT (the cross-axis budget), INPUT (the wheel-X + X-thumb
    /// gates), and PAINT (the X-overlay strip) together. Y-axis scroll is
    /// unaffected by this flag.
    pub fn horizontal(mut self, enabled: bool) -> Self {
        self.horizontal_enabled = enabled;
        self
    }

    /// **Place a child that FITS the viewport.**
    ///
    /// Sets the [`Alignment`] used to position the child on any axis where its
    /// committed content extent is SMALLER than the viewport (positive slack).
    /// The classic use is the document-editor pattern: a fixed-width page
    /// centered in a wide workspace via
    /// `scroll_area(page).horizontal(true).content_align(Alignment::Center)`.
    ///
    /// **DEFAULT [`Alignment::TopLeft`] — byte-identical to a no-call area.**
    /// (Note [`Alignment::default`] is [`Alignment::Center`]; this builder's
    /// DEFAULT is the explicit `TopLeft`, resolving to a zero pad on both axes.)
    ///
    /// **Both axes, fit-only.** The alignment pad applies INDEPENDENTLY per
    /// axis and ONLY where the content fits. On an axis where the content
    /// OVERFLOWS the viewport the pad is `0` — the alignment is ignored and the
    /// axis scrolls normally. So `.content_align(Center)` over a page WIDER than
    /// the viewport left-anchors + scrolls on X while it may still center a
    /// shorter page on Y. Each pad is pixel-snapped to whole logical pixels.
    ///
    /// Logical Start/End variants follow the runtime direction. Physical
    /// TopLeft/BottomRight variants retain their physical meaning.
    pub fn content_align(mut self, align: Alignment) -> Self {
        self.content_align = align;
        self
    }

    /// **stick-to-bottom (follow-the-tail) — pin the viewport to its growing
    /// child's bottom edge.** The one-liner for a chat / log / terminal /
    /// streaming-output transcript: `scroll_area(transcript).stick_to_bottom(true)`.
    ///
    /// **DEFAULT `false` — byte-identical to a no-call area.** When `true`:
    ///
    /// - **Follows growth while parked at the bottom.** Whenever the child's
    ///   content extent grows (a new message / log line / output chunk) AND the
    ///   view is currently "stuck", the offset snaps to the new bottom. This
    ///   holds across a content jump LARGER than the re-arm slop — the exact case
    ///   the naive hand-roll fails (it reads "am I at the bottom?" from the
    ///   PRE-growth offset against the POST-growth max, so the first message that
    ///   overflows the viewport reads *not-at-bottom* and latches following OFF
    ///   forever). Here the stuck state is decided only by where a USER scroll
    ///   left the offset, against the extents the user saw, so a large jump
    ///   cannot self-disarm.
    /// - **Does not yank a user who scrolled up.** The instant the user scrolls
    ///   away from the bottom (wheel / PageUp / Home / thumb-drag — each bumps
    ///   the controller's `user_scroll` generation), following disarms; subsequent growth leaves
    ///   their position untouched so they can read back.
    /// - **Re-arms on return to the bottom.** Scrolling back to within
    ///   24 px of the bottom re-engages following.
    /// - **Re-pins on viewport resize.** A real window/viewport resize while
    ///   stuck re-snaps to the (moved) bottom.
    ///
    /// **No guard hack.** The classic hand-roll needs an `Rc<Cell<bool>>`
    /// one-shot to keep its own programmatic snap from being mistaken for a user
    /// scroll. That guard is unnecessary here: the engine's snap is not a user
    /// scroll, and only a user scroll re-decides the stuck state
    /// (`ScrollViewport::stick_to_end`). A snap never moves an
    /// enclosing viewport.
    ///
    /// **Reactive-by-design, not a callback.** This is a declarative build-time
    /// MODE whose following is driven internally by the controller's own signals
    /// — it is not a scroll callback (the framework has none). Observe the
    /// scroll position through `controller().offset`.
    ///
    /// **Interaction with `content_align`.** The follow snap only moves the Y
    /// offset and only engages while the content OVERFLOWS (there is a scroll
    /// range); the `content_align` pad is fit-only (engages only while the
    /// content FITS), so the two never fight. Programmatic
    /// [`ScrollController`] writes (`scroll_to` / `ensure_visible`) are not user
    /// scrolls and so do NOT change the stuck state — a `.scroll_to_bottom()`
    /// jumps the offset but does not by itself resume following; scrolling
    /// naturally to the bottom does.
    pub fn stick_to_bottom(mut self, enabled: bool) -> Self {
        self.stick_to_bottom = enabled;
        self
    }

    /// **Keep a reader's rows in place when content is inserted
    /// ABOVE them** (a newest-at-top log or feed). `inserted` is the
    /// CUMULATIVE height (logical px) the app has inserted at the content's
    /// top so far — add each batch's height to it. While the reader is
    /// scrolled away from the top, the engine moves the offset with the
    /// growth at its next commit (clamped against the new extent), so the
    /// rows on screen stay on screen; at the top the area stays at the top
    /// and the newest content shows. Not a reveal: no enclosing viewport
    /// moves (`ScrollViewport::anchor_leading`).
    pub fn anchor_leading(mut self, inserted: openapp_signals::ReadSignal<f64>) -> Self {
        self.anchor_leading = Some(inserted);
        self
    }

    /// **scroll-cleanup — configure when the scrollbar overlay is painted.**
    ///
    /// Sets the [`ScrollArea`]'s [`ScrollbarMode`]:
    /// - [`ScrollbarMode::Auto`] (the DEFAULT — a no-call `scroll_area(child)`
    ///   is byte-identical): transient 2s auto-hide-on-scroll-activity overlay.
    /// - [`ScrollbarMode::Always`]: keep the overlay shown (ignore the autohide
    ///   window) whenever content overflows the axis.
    /// - [`ScrollbarMode::Never`]: never paint the overlay (non-interactive).
    ///
    /// The runtime's per-axis overflow gate still applies under `Always`, so a
    /// non-scrollable area paints no scrollbar.
    pub fn show_scrollbar(mut self, mode: ScrollbarMode) -> Self {
        self.scrollbar_mode = mode;
        self
    }

    /// **Style the scrollbar TRACK** (the strip the thumb runs in). A
    /// [`openapp_widget::SurfaceStyle`] part, like
    /// [`crate::RangeSlider::track_style`]: `background` recolors it, `corner_radius`
    /// replaces the pill rounding, `border` / `shadow` add chrome. Stock look:
    /// the `defaults::scroll_track` ink as a pill. Every field is reactive (a
    /// `Signal` repaints).
    pub fn track_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.track_part = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// **Style the scrollbar THUMB.** A
    /// [`openapp_widget::SurfaceStyle`] part; see [`Self::track_style`]. Stock
    /// look: the `defaults::scroll_thumb` ink as a pill.
    pub fn thumb_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.thumb_part = openapp_widget::SurfaceChrome::new(style);
        self
    }
}

impl<C: Widget> Renderable for ScrollArea<C> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The runtime owns clipping/translation; the overlay hook paints the
        // scrollbars from prepared viewport metrics after the child subtree.
        // The body paints only the viewport's declared fill: it stays put
        // while the content scrolls over it.
        let resolved = self.resolved_surface(&ctx.theme);
        let fill = resolved.fill(ctx.app_theme());
        if !matches!(fill, openapp_paint::Paint::Solid(c) if c.a() == 0) {
            ctx.painter
                .fill_rrect(bounds, resolved.corner_radius, &fill);
        }
    }
}

impl<C: Widget> ScrollArea<C> {
    /// The viewport's declared surface through the one resolver (no stock
    /// pack: an undeclared viewport resolves a transparent fill and no
    /// border, so it paints nothing).
    fn resolved_surface(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_style::ComputedStyle {
        openapp_style::resolve_style_slots(
            cascade,
            &self.slots,
            &openapp_style::StyleSlots::default(),
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::new(),
        )
    }
}

/// The viewport's own surface: a `background` and `corner_radius` painted
/// under the scrolled content (they do not scroll) and a `border` framing the
/// viewport over it. The content is not inset (a scroll viewport has no
/// padding of its own: pad the content), the viewport casts no shadow and
/// draws no outline, and it resolves no pseudo-state, so those targets are
/// rejected.
impl<C: Widget> Styleable for ScrollArea<C> {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        matches!(
            target,
            openapp_style::StyleTarget::Background
                | openapp_style::StyleTarget::Border
                | openapp_style::StyleTarget::CornerRadius
        )
    }
}

/// **ScrollArea participates in [`Sizable`].** Supplies the two
/// accessors over the `sizing` field; the 6 size builders + the
/// `into_layout_style` runtime read point are the trait DEFAULTS. Callers
/// declare the size through the [`Sizable`] per-axis builders directly on the
/// `scroll_area(child)` value (the `self`-consuming construction surface), and
/// the [`Widget::layout_style`] delegate below surfaces the resolved sizing to
/// the
/// reconciler. Because the W1b overlay is suppressed for the viewport node, the
/// `C::ScrollViewport` arm reads this directly — the arm read is load-bearing.
impl<C: Widget> Sizable for ScrollArea<C> {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl<C: Widget> openapp_widget::Accessible for ScrollArea<C> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<C: Widget> Widget for ScrollArea<C> {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    /// The declared border frames the viewport OVER its content (the
    /// content is not inset, so a border painted under it would be covered).
    fn paint_over_children(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let resolved = self.resolved_surface(&ctx.theme);
        let border = resolved.border(ctx.app_theme());
        if border.color.a() != 0 {
            openapp_paint::paint_box_border(
                ctx.painter,
                rect,
                resolved.corner_radius,
                &openapp_paint::Paint::Solid(border.color),
                &border.stroke(),
            );
        }
    }

    /// The scrollbar parts' declared shadow / border reach (no stock
    /// shadow: an unstyled bar reaches nothing, exactly as before).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        openapp_widget::union_overflow(
            crate::surface_fallback::declared_part_reach(&self.track_part),
            crate::surface_fallback::declared_part_reach(&self.thumb_part),
        )
    }

    fn ink_overflow(&self) -> openapp_geo::Insets {
        openapp_widget::union_overflow(
            crate::surface_fallback::declared_part_ink(&self.track_part),
            crate::surface_fallback::declared_part_ink(&self.thumb_part),
        )
    }

    fn is_focusable(&self) -> bool {
        // ScrollArea is structural — focused widget lives inside the
        // child subtree. Keyboard PgUp/PgDn/Home/End are dispatched to
        // the ScrollArea by the runtime when no inner widget consumes
        // the key (default-bubble per ARCH §5.1).
        false
    }

    fn type_name(&self) -> &'static str {
        "ScrollArea"
    }

    /// **Surface the declared viewport sizing.** Delegates to
    /// [`Sizable::into_layout_style`] (`*self.sizing()`), reusing the EXISTING
    /// [`Widget::layout_style`] hook (zero new runtime-dispatched trait
    /// methods). The generic W1b overlay STAMP that consumes this for most
    /// widgets is SUPPRESSED for the `ScrollViewport` contribution, so this read
    /// reaches the viewport ONLY through the `C::ScrollViewport` reconciler arm
    /// (`openapp-widget/src/shadow.rs`), which Some-gates the size/min/max onto
    /// the viewport node. Do NOT "simplify" the arm read as redundant.
    fn layout_style(&self) -> LayoutStyle {
        Sizable::into_layout_style(self)
    }

    /// **Accessibility node.** Published only when the app declared a role
    /// or a label through [`Accessible`](openapp_widget::Accessible).
    ///
    /// **Compliance-by-default re-justification (opt-out doctrine).** This
    /// opt-in-`None`-by-default shape is CORRECT under the doctrine that every
    /// perceivable widget must publish with zero dev effort, and is exempt from
    /// the default-on emission gate (`behav_a11y_default_on_emission_gate`'s
    /// `STRUCTURAL_EXEMPT`). A scroll VIEWPORT is a TRANSPORT, not a semantic
    /// node: its scrollable content publishes its OWN nodes independently (the
    /// runtime's publish walk descends through this non-publishing wrapper and
    /// floats the content's nodes up), so an AT user perceives + operates the
    /// content with zero effort while the viewport itself contributes no
    /// announcement. Publishing an unconditional `AXGroup` here would add a
    /// nameless "group" the AT must step through for no semantic gain — the
    /// anti-pattern the doctrine also forbids. A viewport that IS a named
    /// landmark opts IN via `.accessibility_label(..)`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER a declared role (`Accessible::accessibility_role`) OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Generic`
        // scrollable-region role when only a name was supplied. A plain
        // `scroll_area(..)` with no a11y builder still returns `None` (the v0.1
        // opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Generic;
        Some(openapp_widget::AccessibilityNode::new(role))
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // **P4.13 arena migration.** Emit the registered child id, if
        // any. Pre-registration this is `None` (the child is still
        // inline in `self.child`) and the runtime's traversal sees an
        // empty children list while `Renderable::{layout,paint}` honor
        // the inline child via the legacy path. After
        // `register_children` runs, `child_id` is `Some` and the
        // runtime's layout / paint subtree walks descend into the
        // (now arena-resident) child — which is the inner Column,
        // itself registered with its N Text leaves. Mirrors
        // `Container::children`.
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    /// This viewport's scroll is the runtime's: the wheel,
    /// the gesture latch and chaining (`EdgePolicy::Chain`, the platform
    /// rule); the extents (the content root's solved extent, the bounds); the
    /// child translation (clamped, the X axis pinned unless horizontal scroll
    /// is enabled, `content_align` placing fitting content, mirrored in RTL);
    /// and the reveal of a focused descendant.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let axes = if self.horizontal_enabled {
            openapp_widget::ScrollAxes::Both
        } else {
            openapp_widget::ScrollAxes::Vertical
        };
        let mut declaration = openapp_widget::ScrollViewport::new(
            &self.controller,
            axes,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .fit_align(self.content_align)
        .scrollbar(
            openapp_widget::ScrollbarKind::Interactive,
            self.scrollbar_mode,
        )
        .track_part(|area: &Self| &area.track_part)
        .thumb_part(|area: &Self| &area.thumb_part)
        // w7-15b — PageUp / PageDown / Home / End the focused descendant
        // leaves are the engine's (the arrows stay unbound, AC #7).
        .keyboard();
        if self.stick_to_bottom {
            // w7-15b — the follow-tail is the engine's.
            declaration = declaration.stick_to_end();
        }
        if self.anchor_leading.is_some() {
            declaration = declaration.anchor_leading(|area: &Self| {
                area.anchor_leading
                    .as_ref()
                    .map_or(0.0, |inserted| inserted.get())
            });
        }
        mount.scroll_viewport(declaration);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }

    // P4.15.14-a — `ScrollArea::__lay_out_children` (the SA32 hook the
    // deleted old per-container driver called: it pre-measured the content
    // child and wrote `content_size`) is RETIRED. Under the connected tree
    // the content subtree is a separate root (recorded by the reconcile from
    // `taffy_style_contribution`'s `ScrollViewport`), solved `MaxContent` on
    // the MAIN (Y) axis and — per the threaded `horizontal` flag (scroll
    // opt-in, §3.9) — `Definite(viewport.width)` on the CROSS (X) axis by
    // default (`.horizontal(true)` selects `MaxContent` on X). The
    // `content_size` side-effect fires ONCE from the commit walk's
    // change-guarded `commit_scroll_content_size` method (ADR §(f), the G5
    // witness `redx_p415_scrollarea-content-size-write-during-layout`).

    /// **Declare
    /// this ScrollArea as a SCROLL VIEWPORT.** The connected-tree reconciler
    /// reads this to solve the inner content (`child_id`) as a SEPARATE root
    /// rather than as a flex child of the viewport node (the clip box). The
    /// content root's MAIN (Y) axis is always `MaxContent` (unbounded), so the
    /// content reports its natural stacked height and scrolls vertically. The
    /// CROSS (X) axis is governed by the threaded `horizontal` flag
    /// (`self.horizontal_enabled`, the `.horizontal(enabled)` builder value):
    /// `true` ⇒ `MaxContent` (unbounded — wide content overflows and scrolls
    /// horizontally); `false` (the DEFAULT) ⇒ `Definite(viewport.width)` (the
    /// content `column(...)` fills the viewport width, its `Text` leaves wrap,
    /// and `max_x ≡ 0` — vertical-only). Horizontal scrolling is opt-in:
    /// the same `horizontal_enabled` flag that gates the X-axis input +
    /// paint sites ALSO governs the content-root cross axis, so a no-setter
    /// `scroll_area(child)` (default `false`) is fully vertical-only across
    /// layout, input, and paint. `None` `content_id` pre-registration ⇒ the
    /// reconciler
    /// records no content root. The `content_size` side-effect is the
    /// change-guarded commit-walk `commit_scroll_content_size` method.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::scroll_viewport(
            self.child.id(),
            self.horizontal_enabled,
        ))
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl<C: Widget> ScrollArea<C> {}

// ─────────────────────────────────────────────────────────────────────────
// Inline unit tests
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    //! ScrollArea unit tests.
    //!
    //! Tests run on a singleton worker thread so the
    //! `openapp-signals` `OnceLock<ThreadId>` debug-assert is
    //! satisfied across multiple `#[test]`s in this binary.
    //! Mirrors `tests/scroll_methods.rs`.

    use super::*;
    use crate::test_worker::on_main;
    use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
    use openapp_geo::Size;
    use openapp_signals::{Signal, SignalScope};
    use openapp_widget::{EventCtx, EventResult, UiEvent};

    /// Run `f` on the singleton openapp-widgets test worker thread
    /// inside a fresh [`SignalScope`]. Mirrors the pattern in
    /// `tests/scroll_methods.rs::run_in_scope`.
    fn run_in_scope<F>(f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        on_main(move || {
            let scope = SignalScope::new();
            // p7-3-06a: these unit tests construct-then-dispatch/paint on the
            // VALUE (never inserted) — run under a pending-mode detached
            // session so construction is in-session with value-box pendings
            // (the ADR §10.5 class these tests exercise).
            openapp_widget::build_arena::paint_build(|| scope.run(f));
        });
    }

    /// Explicit detached preparation; the signal is owned by the read-only
    /// geometry binding, never seeded through a paint cache.
    fn prepare_area_geometry<C: Widget>(area: &ScrollArea<C>, bounds: SpaceRect<Committed>) {
        let source = Signal::new(Some(bounds));
        area.geometry_bounds.bind(source.read_only());
        let theme = openapp_style::ComputedStyle::root_default();
        let app_theme = openapp_style::Theme::light();
        let arena = openapp_widget::WidgetArena::new();
        let ctx = {
            // Detached geometry preparation over the FRESH empty arena above
            // (this `#[cfg(test)]` helper's `WidgetArena::new()`): `GeometryCtx`
            // requires a `widget_id` but no live widget is addressed.
            // Fixture id: inert placeholder — labels no slot in any
            // live arena and is never published, not an arena round-trip.
            let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                openapp_geo::space::Window,
            > = openapp_geo::Rect::new(
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            );
            let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &theme;
            let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app_theme;
            let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
            // Fixture id: inert detached test identity; no live arena slot is addressed or published.
            let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId =
                openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let __geometry_ctx_migration_0_scale_factor: f32 = 1.0;
            let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection =
                openapp_geo::LayoutDirection::Ltr;
            openapp_widget::GeometryCtx::new_detached(
                __geometry_ctx_migration_0_theme,
                __geometry_ctx_migration_0_app_theme,
                __geometry_ctx_migration_0_arena,
                __geometry_ctx_migration_0_widget_id,
                __geometry_ctx_migration_0_viewport,
                __geometry_ctx_migration_0_scale_factor,
                __geometry_ctx_migration_0_direction,
            )
        };
        area.prepare_geometry(&ctx, bounds);
    }

    /// Tiny leaf widget reporting a fixed (width, height). Used to
    /// drive the ScrollArea's content_size through layout.
    struct FixedSize {
        sizing: openapp_widget::LayoutStyle,
        size: Size,
    }
    impl Renderable for FixedSize {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl openapp_widget::Sizable for FixedSize {
        fn sizing(&self) -> &openapp_widget::LayoutStyle {
            &self.sizing
        }

        fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
            &mut self.sizing
        }
    }

    impl Widget for FixedSize {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(self.size))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn layout_style(&self) -> openapp_widget::LayoutStyle {
            openapp_widget::Sizable::into_layout_style(self)
        }

        fn type_name(&self) -> &'static str {
            "FixedSize"
        }
    }

    /// Helper — make an EventCtx wired against a fresh interception
    /// stack, returning the closure result.
    ///
    /// Repaints route through `openapp_signals::Signal::set`, so this
    /// helper threads no repaint bool. The `(R, bool)` shape keeps every
    /// caller's tuple destructure (the `bool` is always `false`); no caller
    /// asserts on the bool.
    fn with_event_ctx<R>(f: impl FnOnce(&mut EventCtx<'_>) -> R) -> (R, bool) {
        let signals = openapp_signals::SignalScope::new();
        let mut interception = openapp_widget::InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let r = signals.run(|| {
            let mut ctx = EventCtx::new(&signals, &mut interception, &mut focus_request);
            f(&mut ctx)
        });
        (r, false)
    }

    #[test]
    fn scroll_area_constructs_with_owned_controller() {
        run_in_scope(|| {
            let area = scroll_area(FixedSize {
                sizing: openapp_widget::LayoutStyle::default(),
                size: Size {
                    width: 100.0,
                    height: 5000.0,
                },
            });
            // Default controller starts at zero — write a content_size
            // and read it back to confirm the owned controller is
            // wired.
            area.controller().set_content_size_for_test(Size {
                width: 100.0,
                height: 5000.0,
            });
            assert_eq!(
                area.controller().content_size_signal().get(),
                Size {
                    width: 100.0,
                    height: 5000.0,
                }
            );
        });
    }

    #[test]
    fn scroll_area_constructs_with_external_controller() {
        run_in_scope(|| {
            let external = ScrollController::new();
            external.offset_for_test_set(SpacePoint::<openapp_geo::space::Content>::new(0.0, 42.0));
            let area = scroll_area(FixedSize {
                sizing: openapp_widget::LayoutStyle::default(),
                size: Size {
                    width: 100.0,
                    height: 1000.0,
                },
            })
            .with_controller(external);
            // The external controller's prior offset must survive the
            // builder hand-off.
            assert_eq!(area.controller().offset_signal().get().y, 42.0);
        });
    }

    #[test]
    fn scroll_outside_bounds_bubbles() {
        run_in_scope(|| {
            let area = scroll_area(FixedSize {
                sizing: openapp_widget::LayoutStyle::default(),
                size: Size {
                    width: 100.0,
                    height: 1000.0,
                },
            });
            area.controller().set_viewport_size_for_test(Size {
                width: 100.0,
                height: 200.0,
            });
            area.controller().set_content_size_for_test(Size {
                width: 100.0,
                height: 1000.0,
            });
            prepare_area_geometry(
                &area,
                SpaceRect {
                    origin: SpacePoint::ZERO,
                    size: Size {
                        width: 100.0,
                        height: 200.0,
                    },
                },
            );

            // Scroll at a point outside our bounds → Ignored, offset
            // stays at 0.
            let (result, _) = with_event_ctx(|ctx| {
                area.handle(
                    ctx,
                    &UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: SpacePoint::new(9999.0, 9999.0),
                        delta_x: 0.0,
                        delta_y: 100.0,
                        modifiers: Default::default(),
                    },
                )
            });
            assert!(matches!(result, EventResult::Ignored));
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        });
    }

    // w5-14c: `drag_thumb_linearly_maps_to_offset` and
    // `drag_offset_pins_start_ratio_when_content_grows_mid_drag` moved, names
    // kept, to behav_35 `behav_scrollbar_runtime_drag` — the drag is the
    // runtime's, driven through a mounted area.
}

// w5-14c: `specialized_wave_scroll_contract` (the thumb capped to its track,
// its endpoints and monotonicity) moved with the thumb geometry to
// openapp-widget's `scrollbar.rs`, names kept.
