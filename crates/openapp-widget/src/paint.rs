//! [`PaintCtx`] — context handed to [`crate::Renderable::paint`].
//!
//! Internal fields are `pub(crate)`. The
//! `painter` and `theme` borrows are `pub` so widgets can call painter
//! methods + read style fields directly.
//!
//! # Own id and arena
//!
//! `widget_id` + `arena` let widget paint bodies read their own
//! pseudo-state sidecar via [`crate::WidgetArena::pseudo_state_bits`]. (The
//! DISABLED bit is produced by the runtime, not by paint.)

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
type CommittedRect = SpaceRect<Committed>;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_style::{ComputedStyle, Theme};

use crate::arena::WidgetArena;
use crate::hit_test::WidgetBounds;

/// The destination a [`PaintCtx`] is painting into — the on-screen window
/// or a print/PDF surface.
///
/// A single [`crate::Renderable::paint`] impl reads [`PaintCtx::target`] and
/// produces screen output vs. printer-friendly output through the SAME code
/// path: a widget SUPPRESSES on-screen-only decoration (focus rings, hover
/// overlays, animations) when the target is [`PaintTarget::Print`].
///
/// Exhaustive: a further destination (or a `Print` that carries page
/// details) would be a compile error in every paint impl's match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintTarget {
    /// On-screen window. The default for every runtime paint pass.
    Screen,
    /// Print or PDF surface — widgets suppress on-screen-only decoration.
    Print,
}

impl Default for PaintTarget {
    /// [`PaintTarget::Screen`] — the production paint path defaults here so
    /// on-screen behavior (and golden-image parity) is unchanged.
    fn default() -> Self {
        PaintTarget::Screen
    }
}

/// Context handed to [`crate::Renderable::paint`].
///
/// Carries the painter handle, the widget's cascaded style, the scale
/// factor, the layout direction, the frame's damage rect, the paint target,
/// and the current widget's [`WidgetId`] plus a shared borrow of the
/// [`WidgetArena`] for pseudo-state-sidecar reads and disabled-state polling.
///
/// `pub` fields for the painter/theme/scale_factor are deliberate —
/// widget paint code reaches for them on every call. A widget that paints
/// damage-aware reads `damage_rect`; most widgets ignore it.
///
/// `painter` is `pub` so widget code can write
/// `ctx.painter.fill_rect(...)`. The painter's `dyn Painter` shape keeps
/// foreign Skia types behind the `Painter::skia_scope()` sanctioned
/// escape hatch.
///
/// # `widget_id` + `arena`
///
/// `widget_id` carries the [`WidgetId`] of the widget currently being
/// painted; it is overwritten on each recursive `paint_subtree` frame
/// (see `crates/openapp-widget/src/runtime.rs::paint_subtree`). Widget
/// bodies read it to address their own arena sidecars without storing
/// their own `WidgetId`.
///
/// `arena` is a SHARED borrow (`&'a WidgetArena`, not `&'a mut`): paint
/// bodies only READ their sidecars, and the shared borrow composes cleanly
/// with the recursive paint walk where multiple widgets observe the same
/// arena handle.
pub struct PaintCtx<'a> {
    // Actual completed mounted paint walks in this one frame. Detached inline
    // paint never mints another recipient; runtime commits only on success.
    pub(crate) served_paint_nodes:
        Option<&'a std::cell::RefCell<std::collections::HashSet<WidgetId>>>,
    pub(crate) paint_owner: openapp_paint::PaintAuthority,
    pub(crate) detached_paint_frame: Option<crate::local_paint::DetachedPaintState>,
    /// The painter handle. Widgets call methods on this to draw.
    pub painter: &'a mut dyn Painter,
    /// Cascaded [`ComputedStyle`] for this widget: the runtime sets it per
    /// node during the paint walk, so a widget inside a `with_theme` scope
    /// reads that scope's style. The app's resolved [`Theme`] (control
    /// palettes, accent roles) is [`Self::app_theme`].
    pub theme: ComputedStyle,
    /// Device scale factor (1.0 / 2.0 / 3.0 etc.).
    pub scale_factor: f32,
    /// The window's resolved base layout direction for this frame.
    ///
    /// Always a concrete [`LayoutDirection::Ltr`] / [`LayoutDirection::Rtl`]
    /// by the time it reaches a widget — never [`LayoutDirection::Auto`]: the
    /// app resolves the window's direction (an explicit override, else the
    /// locale's) before paint. Widgets read it during paint to mirror their
    /// layout and icons, exactly as they read [`Self::theme`] /
    /// [`Self::scale_factor`].
    pub direction: LayoutDirection,
    /// This frame's damage rect (window coordinates): when `Some`, only that
    /// region is repainted and a widget may skip ink outside it. The runtime
    /// sets it on every frame it drives from its damage tracking (the whole
    /// window when it falls back to a full repaint); `None` means no damage
    /// tracking is active (a standalone paint), so paint everything.
    pub damage_rect: Option<Rect>,
    /// The paint destination: the screen, or a printed page.
    ///
    /// A widget's single [`crate::Renderable::paint`] impl reads
    /// `ctx.target` to produce screen output vs. printer-friendly output
    /// through the same code path — suppressing on-screen-only decoration
    /// (focus rings / hover overlays / animations) when the target is
    /// [`PaintTarget::Print`].
    ///
    /// `pub` (matching `painter` / `theme` / `scale_factor` / `damage_rect`)
    /// so widget paint bodies branch on it directly. Window painting uses
    /// [`PaintTarget::Screen`].
    pub target: PaintTarget,
    /// [`WidgetId`] of the currently-painting widget.
    ///
    /// Set ONCE at top-level [`crate::Runtime::paint`] construction
    /// (to the root id) and overwritten per recursion frame in
    /// `paint_subtree` so widget bodies can call
    /// `ctx.arena.pseudo_state_bits(ctx.widget_id)`.
    pub(crate) widget_id: WidgetId,
    /// Shared borrow of the [`WidgetArena`] sidecars.
    ///
    /// Widget bodies call `WidgetArena::pseudo_state_bits` through this
    /// handle; a shared `&WidgetArena` suffices because paint only reads.
    pub arena: &'a WidgetArena,
    /// Optional shared borrow of the per-window
    /// [`WidgetBounds`] sidecar.
    ///
    /// Populated by the runtime's `paint` entry point via a scoped
    /// direct field assignment (`ctx.widget_bounds = Some(&self.bounds)`
    /// in `Runtime::paint`, attach-call-detach around the DevTools
    /// overlay paint pass) so
    /// the DevTools HitTest overlay's paint pass can resolve a span's
    /// `widget_id` field value to its rasterized `Rect`. `None` for
    /// every other caller (the test sites + the
    /// [`Self::new`] / [`Self::new_with_damage`] entries) — the
    /// canonical accessor [`Self::widget_bounds`] gracefully degrades
    /// to `None` for those callers.
    ///
    /// Hidden from rustdoc with `#[doc(hidden)]` — user widget code
    /// reaches the bounds via [`Self::widget_bounds`], not the field
    /// directly. The pub-with-doc-hidden shape matches the field-level
    /// rustdoc visibility convention used by `painter` / `theme` /
    /// `arena` (all pub for direct field access by widget paint
    /// bodies).
    #[doc(hidden)]
    pub widget_bounds: Option<&'a WidgetBounds>,
    /// Optional [`WindowId`] of the window this
    /// `PaintCtx` is painting into.
    ///
    /// Populated by [`crate::Runtime::paint`] via the
    /// [`Self::with_window_id`] builder so the DevTools overlay-paint
    /// callback can verify it is NOT painting into the DevTools window
    /// itself (overlays paint into the INSPECTED window only). Callers that
    /// never set it (every `PaintCtx::new` / `new_with_damage` site) leave
    /// it `None`; the overlay callback treats `None` as
    /// "treat as inspected window" (conservative fallback — at worst
    /// overlays render in a non-DevTools window that lacks a recorded
    /// `DEVTOOLS_OPENED_WINDOW_ID`, which is the canonical pre-DevTools
    /// scenario).
    #[doc(hidden)]
    pub window_id: Option<WindowId>,
    /// Optional borrow of the [`crate::Runtime`]'s
    /// deferred widget-drop queue.
    ///
    /// During paint (step 8, `&self`) a widget body may record a drop intent
    /// via [`Self::queue_drop`]; it lands in the arena's lifecycle state
    /// (`Dropping`) that `Runtime::remove_widget` writes too, and the
    /// frame-N+1 step-1 drain at the top of `Runtime::tick` consumes it. The
    /// recording does NOT fire the widget's `Drop`.
    ///
    /// `true` only inside `Runtime::paint`'s widget walk (a scoped direct field
    /// assignment, the [`Self::widget_bounds`] attach pattern); `false` for
    /// every other caller (the test sites + the [`Self::new`] /
    /// [`Self::new_with_damage`] constructors), where [`Self::queue_drop`] is a
    /// no-op — no runtime drains their arena.
    #[doc(hidden)]
    pub queues_drops: bool,
    /// **OWNED [`Rc<Theme>`]** — the RESOLVED app [`Theme`] the per-window
    /// [`crate::Runtime`] threads to paint.
    ///
    /// The full rich half of the app `Theme` (`buttons` / `text_field` /
    /// `dialog` sub-themes + the `primary` / `error` / `on_primary` accent
    /// roles) reaches widget paint bodies through this carrier — the
    /// shallow cascade-root [`ComputedStyle`] in [`Self::theme`] drives
    /// generic styling (`background` / `surface` / `color`), while control
    /// palettes flow the RESOLVED-`Theme` path here (the two-source reality;
    /// see [`openapp_style::ComputedStyle::from_theme`]). The runtime
    /// re-resolves the incoming theme's roles + per-variant overrides ONCE
    /// at the INGESTION edge (`subscribe_theme`) into a fully-resolved
    /// `Theme`, then attaches an `Rc` snapshot of it for the paint pass.
    ///
    /// **Why owned `Rc<Theme>`.** The `with_theme`
    /// scope bracket (C6) re-points `ctx.app_theme` per node via
    /// `std::mem::replace` so a scoped subtree paints under the scoped
    /// palette (channel 2). A `&'a` borrow cannot be re-pointed at
    /// scope-owned data mid-walk — `PaintCtx<'a>` is invariant in `'a` (its
    /// `painter: &'a mut dyn Painter` field), so a reassignment is `E0597`
    /// (the same borrow conflict a re-pointed [`Self::theme`] borrow hits). Owning an
    /// `Rc` sidesteps it: the bracket's swap is a refcount bump, never a deep
    /// `Theme` clone (5 `ButtonTheme`s × 5 `Style`s + sub-themes).
    ///
    /// Populated by the runtime's paint pass through
    /// [`Self::replace_app_theme`] (a transient cell borrow released
    /// immediately, no `Ref` held across the paint pass). The
    /// `PaintCtx::new` / `new_with_damage` funnels seed
    /// `Rc::new(Theme::light())` (a fully-resolved default); a hand-built
    /// context attaches its own through [`Self::with_app_theme`].
    ///
    /// Private: paint bodies read it through the [`Self::app_theme`]
    /// accessor (`ctx.app_theme().buttons.<variant>`), the one spelling.
    app_theme: Rc<Theme>,

    /// **G12 W8 (tooltip side-channel)** — the LIVE paint-time
    /// content→window translation for the widget currently painting: the
    /// accumulated INVERSE of every open scroll-viewport
    /// `translate(−off)` scope, plus the deferred sticky repaint's
    /// `translate(0, pin_y)`. `paint_subtree` maintains it incrementally
    /// as it opens/closes those painter scopes, feeding it the SAME
    /// `off`/`pin_y` values it hands the canvas — so the mapping is in
    /// lockstep with the real translate stack by construction (no
    /// re-derived ancestor walk). `(0, 0)` outside any viewport and for
    /// every standalone/test constructor, so
    /// [`Self::map_rect_to_window`] degrades to the identity there.
    ///
    /// `#[doc(hidden)]` — widget code reads the mapping via
    /// [`Self::map_rect_to_window`], never the field.
    #[doc(hidden)]
    pub window_delta: Point,

    /// The accumulated WINDOW-space clip of every open scroll-viewport
    /// scope (each `clip_rect(viewport_bounds)` mirrored into window
    /// coords and intersected) — `None` outside any viewport. Sibling of
    /// [`Self::window_delta`]; consumed by [`Self::map_rect_to_window`]
    /// so a widget scrolled out of its viewport maps to a zero-area rect
    /// (its ink is clipped away, so window-space artifacts registered
    /// from it must not claim pointer space).
    #[doc(hidden)]
    pub window_clip: Option<Rect>,

    /// `false` while a rotating / scaling / shearing ancestor
    /// transform is open: [`Self::window_delta`] then no longer maps this
    /// widget's paint space to the window exactly (the documented v1
    /// limitation), so [`Self::repaint_rect`] answers the whole `bounds`
    /// instead of an inexact (possibly EMPTY) window. `true` everywhere else.
    #[doc(hidden)]
    pub window_map_exact: bool,
    /// The rectangles of this frame's damage (window coordinates) while the
    /// walk is cut to them; see [`Self::repaint_rects`].
    pub(crate) damage_rects: Option<std::rc::Rc<[Rect]>>,
    /// What the tree walk has gathered about the chain above the node it is
    /// at; `None` outside the walk from the window's root.
    pub(crate) walk_chain: Option<WalkChain>,
    /// Per node, the rectangle holding everything its subtree paints (see
    /// `runtime::subtree_ink`), while the walk from the window's root is cut
    /// to damage; a node without one is always descended into.
    pub(crate) subtree_ink: Option<
        std::rc::Rc<
            crate::widget_id_map::WidgetIdMap<
                openapp_geo::space::Rect<openapp_geo::space::Committed>,
            >,
        >,
    >,
}

/// What the paint walk carries down about a node's ancestors, so that the
/// node need not climb them again: the walk comes through every one of them
/// on its way.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WalkChain {
    /// The node whose children this describes; `None` above the root.
    pub(crate) parent: Option<WidgetId>,
    /// The scroll offsets of every ancestor, added up.
    pub(crate) scrolled: Point,
    /// Some ancestor declares a transform.
    pub(crate) transformed: bool,
    /// Some ancestor is sticky.
    pub(crate) sticky: bool,
}

impl<'a> PaintCtx<'a> {
    /// This paint pass's own canonical widget identity.
    pub fn widget_id(&self) -> WidgetId {
        self.widget_id
    }

    /// Runtime-only entry after all widget transforms and native clips restore.
    pub(crate) fn with_native_overlay_frame<R>(
        &mut self,
        viewport: Rect,
        draw: impl FnOnce(&mut crate::NativeOverlayCtx<'_>) -> R,
    ) -> R {
        self.with_native_overlay_theme_frame(viewport, None, draw)
    }

    /// Same native-stage authority check, with the window overlay's resolved
    /// cascade rather than the connected root's widget cascade.
    pub(crate) fn with_native_overlay_theme_frame<R>(
        &mut self,
        viewport: Rect,
        theme: Option<(&ComputedStyle, &Theme)>,
        draw: impl FnOnce(&mut crate::NativeOverlayCtx<'_>) -> R,
    ) -> R {
        assert!(
            self.paint_owner.current().is_none(),
            "native overlay frame entered during widget paint"
        );
        assert!(
            self.window_delta == Point::ZERO && self.window_clip.is_none() && self.window_map_exact,
            "native overlay frame entered before widget mapping restoration"
        );
        let window = self
            .window_id
            .expect("native overlay frame has no receiving window");
        let bounds = self
            .widget_bounds
            .expect("native overlay frame has no mounted bounds publication");
        let (style, app_theme) = theme.unwrap_or((&self.theme, self.app_theme.as_ref()));
        let mut native = crate::NativeOverlayCtx::restored(
            self.painter,
            style,
            app_theme,
            (window, self.direction),
            viewport,
            self.damage_rect,
            (self.arena, bounds),
        );
        draw(&mut native)
    }

    /// Constructor used by the runtime.
    ///
    /// Hidden from rustdoc — user code never instantiates `PaintCtx`;
    /// widgets receive it through [`crate::Renderable::paint`]. Marked
    /// `pub` so the paint / runtime code and this crate's
    /// integration tests can construct values; the rustdoc-hidden gate
    /// signals "internal."
    ///
    /// The `widget_id` + `arena` parameters let widget bodies address their
    /// own pseudo-state sidecar; the runtime's [`crate::Runtime::paint`] entry
    /// passes them.
    #[doc(hidden)]
    pub fn new(
        painter: &'a mut dyn Painter,
        // Phase 5.8 `p58-02` — owned `ComputedStyle`.
        // See the [`Self::theme`] field doc for why the cascade needs it owned.
        theme: ComputedStyle,
        scale_factor: f32,
        widget_id: WidgetId,
        arena: &'a WidgetArena,
    ) -> Self {
        Self {
            served_paint_nodes: None,
            paint_owner: openapp_paint::PaintAuthority::default(),
            detached_paint_frame: None,
            painter,
            theme,
            scale_factor,
            // P5.0-i18n C6/B2a — __test-support `PaintCtx`s default to the
            // conservative `LayoutDirection::default()` (`Ltr`). The runtime
            // constructor `new_with_damage` threads the resolved per-window
            // direction; defaulting here keeps the existing `PaintCtx::new`
            // call sites churn-free (additive field).
            direction: LayoutDirection::default(),
            damage_rect: None,
            // §3.2:498 — default the paint destination to `Screen` (the
            // production paint path inherits this, so on-screen behavior +
            // golden images are unchanged). An owner can write the target
            // directly when a print pipeline is supplied.
            target: PaintTarget::default(),
            widget_id,
            arena,
            widget_bounds: None,
            window_id: None,
            queues_drops: false,
            // Phase 5.7 D4 · with_theme C5 (§B6) — seed a fully-resolved
            // `Rc<Theme>` default (`Theme::light()`), preserving the former
            // `LazyLock<Theme>` accessor-default semantics now that the field
            // is an owned `Rc` (no `Option`). The runtime's `paint` entry
            // overwrites it with the resolved per-window app `Theme` snapshot
            // post-construction; __test-support callers keep this default.
            app_theme: Rc::new(Theme::light()),
            // G12 W8 — identity mapping outside the runtime's arena walk
            // (standalone/test constructors have no viewport scopes).
            window_delta: Point::new(0.0, 0.0),
            window_clip: None,
            window_map_exact: true,
            damage_rects: None,
            walk_chain: None,
            subtree_ink: None,
        }
    }

    /// **Damage-aware constructor variant.** Construct a `PaintCtx` with an
    /// initial `damage_rect` populated from the per-window DamageSet's
    /// bounding box.
    ///
    /// Hidden from rustdoc for the same reason as [`Self::new`] —
    /// widget user code receives `PaintCtx` through `Renderable::paint`
    /// and never constructs it. The runtime constructs via this entry
    /// point so the widget paint walk can fast-skip widgets
    /// outside the bounding damage region.
    ///
    /// **`damage_rect: None` vs `Some(full_window)`** — these are NOT
    /// equivalent semantically. `None` means "no
    /// damage tracking, paint everything"; the widget paint walk does
    /// NOT skip any widget. `Some(full_window)` means "the damage
    /// 80% threshold fell through, full-repaint via DamageSet"; the
    /// walk runs the skip check but `widget.bounds.intersects(full_window)
    /// == always true`, so it functionally paints everything too — but
    /// the trace-stream records the damage_rect was Some(full_window)
    /// for ship-gate assertions.
    ///
    /// **Layout direction:** the constructed `PaintCtx` carries
    /// the defaulted [`LayoutDirection::Ltr`]; the runtime overwrites
    /// [`Self::direction`] with the per-frame RESOLVED base direction (window
    /// override `>` C1 locale-default `Auto`, resolved to a concrete `Ltr`/`Rtl`
    /// by the `App` layer) immediately after construction via a direct field
    /// assignment — the same attach idiom as [`Self::widget_bounds`] /
    /// [`Self::queues_drops`]. The field-assignment shape (vs. a new positional
    /// parameter) keeps the existing `new_with_damage` callers churn-free.
    #[doc(hidden)]
    pub fn new_with_damage(
        painter: &'a mut dyn Painter,
        // Phase 5.8 `p58-02` — owned `ComputedStyle`.
        // See the [`Self::theme`] field doc for why the cascade needs it owned.
        theme: ComputedStyle,
        scale_factor: f32,
        widget_id: WidgetId,
        arena: &'a WidgetArena,
        damage_rect: Option<Rect>,
    ) -> Self {
        Self {
            served_paint_nodes: None,
            paint_owner: openapp_paint::PaintAuthority::default(),
            detached_paint_frame: None,
            painter,
            theme,
            scale_factor,
            // P5.0-i18n C6/B2a — defaulted at construction; the runtime
            // overwrites it with the resolved per-window direction post-construction
            // (see the doc comment above). Test-support callers keep the default.
            direction: LayoutDirection::default(),
            damage_rect,
            // §3.2:498 — default the paint destination to `Screen`; the
            // runtime paint entry inherits this (golden-image parity).
            target: PaintTarget::default(),
            widget_id,
            arena,
            widget_bounds: None,
            window_id: None,
            queues_drops: false,
            // Phase 5.7 D4 · with_theme C5 (§B6) — seed a fully-resolved
            // `Rc<Theme>` default (`Theme::light()`), preserving the former
            // `LazyLock<Theme>` accessor-default semantics (owned `Rc`, no
            // `Option`). The runtime overwrites it with the resolved app
            // `Theme` snapshot immediately after construction via a direct
            // field assignment. Keeps the existing `new_with_damage` callers
            // churn-free.
            app_theme: Rc::new(Theme::light()),
            // G12 W8 — identity mapping outside the runtime's arena walk
            // (standalone/test constructors have no viewport scopes).
            window_delta: Point::new(0.0, 0.0),
            window_clip: None,
            window_map_exact: true,
            damage_rects: None,
            walk_chain: None,
            subtree_ink: None,
        }
    }

    // An explicit test fixture's own-node allocation: no recursive depth and
    // no root declaration clamp, since its literal box is the observation input.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn paint_fixture_body(&mut self, widget: &dyn crate::Widget, bounds: CommittedRect) {
        self.paint_explicit_allocation(widget, bounds);
    }
    /// Paint this leaf at its already-resolved allocation, under the current
    /// mounted or explicit fixture authority. No recursive detached walk or
    /// declaration clamp; nested allocations replace and restore the frame.
    ///
    /// # Panics
    ///
    /// Without a mounted or explicit fixture paint owner.
    #[doc(hidden)]
    pub fn paint_explicit_allocation(&mut self, widget: &dyn crate::Widget, bounds: CommittedRect) {
        let owner = self
            .paint_owner
            .current()
            .expect("explicit leaf allocation requires a mounted or explicit fixture paint owner");
        let cascade = crate::styled::cascade_node_font(
            widget,
            &self.theme,
            crate::styled::StyleRead::Paint,
            false,
        );
        let previous = std::mem::replace(&mut self.theme, cascade);
        // Nested fragments replace this allocation rather than adding origins.
        // The existing unwind boundary restores both borrowed context inputs
        // before resuming a child panic; no signal or arena node is allocated.
        let previous_frame = self
            .detached_paint_frame
            .replace(crate::local_paint::DetachedPaintState { bounds, owner });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.dispatch_paint(widget, bounds);
        }));
        self.theme = previous;
        self.detached_paint_frame = previous_frame;
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    /// The CENTRALIZED per-widget paint dispatch.
    /// Dispatch the body under runtime-entered mounted paint authority or an
    /// explicit detached frame. Public metadata cannot supply that authority.
    /// The authority check is debug-only enforcement; a source guard closes
    /// forbidden inline dispatch in every build profile.
    #[doc(hidden)]
    pub fn dispatch_paint(&mut self, widget: &dyn crate::Widget, bounds: CommittedRect) {
        debug_assert!(
            self.detached_frame().is_some() || self.paint_owner.current().is_some(),
            "arena-sole-owner tripwire: `{}` painted with no bound arena id outside a \
             sanctioned detached scope — an unregistered widget reached paint. Register it \
             through insert_dyn, or use an explicit leaf allocation for a prepared leaf. \
             (phase7.3 T2-4 p7-3-04d)",
            widget.type_name(),
        );
        // Authority is entered only by the runtime's mounted dispatch or an
        // explicit detached fixture. Public context metadata cannot mint it.
        widget.paint(self, bounds);
    }

    /// Mounted body and after-children painting share the same authority door.
    pub(crate) fn dispatch_mounted(
        &mut self,
        arena: &crate::WidgetArena,
        store: &crate::WidgetBounds,
        id: WidgetId,
        rect: CommittedRect,
    ) {
        arena.clear_scroll_bands(id);
        self.with_mounted_paint_authority(arena, store, id, |ctx, widget| {
            ctx.dispatch_paint(widget, rect)
        });
    }
    pub(crate) fn dispatch_mounted_over_children(
        &mut self,
        arena: &crate::WidgetArena,
        store: &crate::WidgetBounds,
        id: WidgetId,
        rect: CommittedRect,
    ) {
        self.with_mounted_paint_authority(arena, store, id, |ctx, widget| {
            widget.paint_over_children(ctx, rect)
        });
    }
    // Private scoped dispatch, not a user drawing callback or an exported capability.
    fn with_mounted_paint_authority(
        &mut self,
        arena: &crate::WidgetArena,
        store: &crate::WidgetBounds,
        id: WidgetId,
        paint: impl FnOnce(&mut Self, &dyn crate::Widget),
    ) {
        assert!(
            self.detached_frame().is_none(),
            "mounted paint entered from explicit leaf allocation"
        );
        let widget = arena.get(id).expect("mounted paint recipient is missing");
        // w6-03a: no pending-drop clause. Drops queued before the pass are
        // drained at the top of the tick; a drop queued DURING the pass
        // (`PaintCtx::queue_drop`) takes effect after it, so the subtree
        // finishes this frame whole instead of losing its later ink.
        assert!(
            store.get(id).is_some(),
            "mounted paint recipient has no live committed bounds"
        );
        let window = WindowId::from_raw(
            std::num::NonZeroU64::new(
                arena
                    .owning_window_raw()
                    .expect("mounted paint arena has no receiving window"),
            )
            .expect("mounted paint window must be nonzero"),
        );
        let key = crate::geometry_mount::GeometryOwner {
            window,
            widget: id,
            bounds_identity: store.identity.clone(),
        }
        .paint_key();
        let _authority = self.paint_owner.enter(Some(key));
        let _window_scope = PaintScope::enter(window);
        let previous_window = self.window_id.replace(window);
        let previous_widget = std::mem::replace(&mut self.widget_id, id);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            paint(self, widget);
        }));
        self.widget_id = previous_widget;
        self.window_id = previous_window;
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    /// Builder-style setter for the [`WindowId`] this
    /// `PaintCtx` is painting into. Returns `self` for chained use at
    /// the [`crate::Runtime::paint`] construction site.
    ///
    /// Hidden from rustdoc (same rationale as [`Self::new`] — user
    /// widget code never instantiates `PaintCtx`).
    ///
    /// The runtime sets this at construction so the DevTools
    /// overlay-paint callback can gate on `ctx.window_id !=
    /// devtools_opened_window_id()` (overlays paint into the INSPECTED
    /// window only). Callers that never set it leave it `None`; the overlay
    /// callback's gate degrades safely.
    #[doc(hidden)]
    #[must_use]
    pub fn with_window_id(mut self, window_id: WindowId) -> Self {
        self.window_id = Some(window_id);
        self
    }

    /// This hand-built context with `theme` as the resolved app theme its
    /// paint bodies read through [`Self::app_theme`] (an offline render, a
    /// print export, a paint fixture). The runtime attaches the window's
    /// theme itself; a `with_theme` scope re-points it per subtree.
    #[must_use]
    pub fn with_app_theme(mut self, theme: impl Into<Rc<Theme>>) -> Self {
        self.app_theme = theme.into();
        self
    }

    /// Swap the resolved app theme for `theme`, returning the previous one
    /// (the runtime's per-window attach and its `with_theme` scope bracket).
    pub(crate) fn replace_app_theme(&mut self, theme: Rc<Theme>) -> Rc<Theme> {
        std::mem::replace(&mut self.app_theme, theme)
    }

    /// Resolve a [`WidgetId`] to its committed
    /// recipient-space rectangle. Returns `None` when no bounds sidecar
    /// borrow is attached (the test sites + the `new` / `new_with_damage`
    /// constructors) or when the widget has no bounds
    /// entry in the sidecar (layout pass hasn't populated it yet).
    ///
    /// The DevTools HitTest overlay's paint pass is the canonical
    /// consumer — it walks a `widget::handle` span chain (each chain
    /// node is a SpanId), resolves each SpanId to a `widget_id` field
    /// value via the trace ring, then calls this accessor to fetch
    /// the inspected widget's rect.
    #[must_use]
    pub fn widget_bounds(&self, id: WidgetId) -> Option<CommittedRect> {
        self.widget_bounds.and_then(|b| b.get(id))
    }

    /// Read a participating direct child's current committed allocation.
    /// Missing publication for a live participating child is an error. This
    /// lookup neither installs a subscription nor exposes a drawing capability.
    ///
    /// # Panics
    ///
    /// If the frame's geometry is unprepared, or the painting owner is not the current one.
    pub fn child_bounds(&self, child: WidgetId) -> Option<CommittedRect> {
        let bounds = self.widget_bounds.expect(crate::UNPREPARED_GEOMETRY_MSG);
        let owner = openapp_paint::PaintOwnerKey::in_domain(
            bounds.identity.clone(),
            self.widget_id.raw().get(),
        );
        self.paint_owner.assert_current(&owner);
        crate::frame::direct_child_bounds(self.arena, bounds, self.widget_id, child, false)
    }

    /// **Paint a self-painting scroll viewport's SCROLLED content**:
    /// `paint` runs cut to the clip the viewport scrolled by `controller`
    /// declared ([`crate::ScrollViewport::clip`], else its body) — the same
    /// rect the runtime cuts a `children` viewport's children to. Where no
    /// declaration made with `controller` is at the node this context paints,
    /// it cuts to `bounds`: a DETACHED or inline paint (a widget painting one
    /// it owns — its context is its owner's), and a node whose mount never ran
    /// (a fixture) are both legitimate, and look the same from here. A widget
    /// that calls this must declare its viewport at mount.
    ///
    /// `bounds` is the painting widget's bounds. No translate: the widget
    /// places its content at the offset itself. What stays fixed while the
    /// content scrolls — a sticky header, the widget's box — is painted
    /// outside this scope. The declaration is found through the controller,
    /// so a widget behind a wrapper that forwards its declaration finds it.
    pub fn scrolled<R>(
        &mut self,
        controller: &crate::ScrollController,
        bounds: CommittedRect,
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let clip = self
            .arena
            .scroll_viewport_for(self.widget_id)
            .filter(|viewport| viewport.controller.offset.id() == controller.offset.id())
            .map_or(bounds, |viewport| viewport.committed_clip(bounds));
        self.painter.save();
        self.painter.clip_rect(clip);
        let painted = paint(self);
        self.painter.restore();
        painted
    }

    /// **Read a scroll offset this widget places its own content by**, for a
    /// widget that paints that content in [`Self::scroll_band`]s. An offset
    /// below zero reads as zero. The read asks for a frame when the offset
    /// changes and marks the widget for no repaint: the runtime moves the
    /// pixels of each band and has the widget repaint what the move exposed.
    /// Where it cannot, and for a widget that declares no band, it repaints
    /// the widget whole.
    ///
    /// Every pixel the widget places by the offset must be painted inside a
    /// band; what it paints outside one must not depend on the offset. Its
    /// geometry preparation reads the offset through
    /// [`crate::GeometryCtx::band_offset`].
    ///
    /// The offset comes back on the device pixel grid: the nearest offset
    /// that is a whole number of device pixels, and never below zero. Banded
    /// content therefore moves a pixel at a time, and an offset change too
    /// small to reach the next pixel repaints nothing.
    #[must_use]
    pub fn band_offset(
        &self,
        controller: &crate::ScrollController,
    ) -> openapp_geo::space::Point<openapp_geo::space::Content> {
        let offset = self
            .arena
            .scoped_scroll_read(self.widget_id, &controller.offset_signal());
        crate::arena::ScrollBand::snapped(offset, self.scale_factor)
    }

    /// **Paint one band of scrolled content**: `paint` runs cut to `clip`,
    /// and what it draws is content that sits at the offset
    /// [`Self::band_offset`] read from `controller`, moved by `motion` per
    /// unit of offset on each axis (`-1`: against the offset, the usual
    /// scroll; `0`: pinned on that axis; `1`: with it, mirrored content). A
    /// frozen pane is a band of its own with a `0`.
    ///
    /// `index` numbers the widget's bands; a number names the same band in
    /// every paint. Bands must not overlap. No translate: the widget places
    /// the content itself.
    pub fn scroll_band<R>(
        &mut self,
        controller: &crate::ScrollController,
        index: u8,
        motion: (i8, i8),
        clip: CommittedRect,
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let key = self.arena.add_scroll_band(
            self.widget_id,
            index,
            &controller.offset_signal(),
            motion,
            clip,
            self.scale_factor,
        );
        self.painter.save();
        self.painter.clip_rect(clip);
        if key.is_some() {
            openapp_paint::__private::ink_scope(self.painter, key);
        }
        let painted = paint(self);
        if key.is_some() {
            openapp_paint::__private::ink_scope(self.painter, None);
        }
        self.painter.restore();
        painted
    }

    /// Map `rect`, expressed in THIS
    /// widget's committed-bounds (content) space, into WINDOW space — where
    /// its ink actually lands on screen once every enclosing scroll
    /// viewport's `translate(−off)`, the deferred sticky repaint's
    /// `translate(0, pin_y)`, and the viewport clips are applied.
    ///
    /// The mapping reads the [`Self::window_delta`] / [`Self::window_clip`]
    /// accumulators `paint_subtree` maintains from the LIVE painter scopes
    /// (the same `off`/`pin_y` values the canvas receives — lockstep by
    /// construction). Paint bodies that register WINDOW-space artifacts
    /// from their committed `bounds` argument must pass them through this —
    /// for example a rect registered with an overlay that hit-tests
    /// ON-SCREEN rects: the raw committed rect is anchored offset-free at the
    /// viewport origin and is NOT where the ink lands once scrolled.
    ///
    /// A rect scrolled fully outside its viewport collapses to a zero-area
    /// rect at the clip origin (no visible ink ⇒ no pointer claim), the
    /// same convention as the damage-side
    /// `Runtime::map_content_rect_to_window`.
    ///
    /// Graceful degradation: outside the runtime's arena paint walk
    /// (standalone/test `PaintCtx` constructors, detached-inline item
    /// paints) the accumulators sit at their identity defaults and the
    /// rect is returned UNCHANGED — correct for every unscrolled tree.
    /// Limitation: intermediate `clip_children` bands between the widget and
    /// its viewport are not folded in.
    #[must_use]
    pub fn map_rect_to_window(&self, rect: CommittedRect) -> Rect {
        // This existing paint-walk door is the actual Committed -> Window
        // translation. The ancestor CTM has already accumulated window_delta.
        let mut mapped = Rect {
            origin: Point::new(
                rect.origin.x + self.window_delta.x,
                rect.origin.y + self.window_delta.y,
            ),
            size: rect.size,
        };
        if let Some(clip) = self.window_clip {
            mapped = mapped.intersection(clip).unwrap_or(Rect {
                origin: clip.origin,
                size: Size {
                    width: 0.0,
                    height: 0.0,
                },
            });
        }
        mapped
    }

    /// The parts of `bounds` (in the widget's paint space) this frame
    /// repaints, one rectangle for each rectangle of the frame's damage that
    /// reaches it; they may overlap. Drawing that lies outside all of them
    /// changes no pixel. A widget with many items reads this to skip the
    /// ones no rectangle reaches, where [`Self::repaint_rect`] would answer
    /// the box around all of them (a strip at the bottom and a sliver down
    /// the side: nearly everything).
    ///
    /// Over-approximates like [`Self::repaint_rect`], which is the answer
    /// whenever the frame is not cut to a list of rectangles.
    #[must_use]
    pub fn repaint_rects(&self, bounds: CommittedRect) -> Vec<CommittedRect> {
        let Some(rects) = self.damage_rects.as_ref().filter(|_| self.window_map_exact) else {
            return vec![self.repaint_rect(bounds)];
        };
        let within = self.repaint_rect(bounds);
        rects
            .iter()
            .filter_map(|rect| {
                CommittedRect {
                    origin: SpacePoint::<Committed>::new(
                        rect.origin.x - self.window_delta.x,
                        rect.origin.y - self.window_delta.y,
                    ),
                    size: rect.size,
                }
                .intersection(within)
            })
            .collect()
    }

    /// **THE door for paint-walk culling.** The part of `bounds` (a
    /// rect in THIS widget's paint space — its committed bounds, as `paint`
    /// receives them) that this frame both SHOWS and REPAINTS, in that SAME
    /// space: `bounds` ∩ the frame's damage ∩ every open scroll-viewport
    /// clip. [`Self::damage_rect`] and the viewport clip are WINDOW-space;
    /// under a scrolled parent the committed bounds are content-space, so
    /// comparing them raw culls the wrong band (a virtualizing editor painted
    /// NOTHING on a narrow damage frame). This maps the window rects back
    /// through the same lockstep accumulators [`Self::map_rect_to_window`]
    /// maps forward with.
    ///
    /// A widget that culls its paint walk (only lines / blocks inside this
    /// rect are shaped and issued) reads THIS, never `damage_rect`.
    ///
    /// Over-approximates, never under: no damage = the whole frame repaints;
    /// under a rotating / scaling ancestor transform (where the window mapping
    /// is not exact) the answer is `bounds` itself; intermediate
    /// `clip_children` bands are not folded in. A `bounds` fully culled
    /// answers a zero-area rect at its clamped edge.
    #[must_use]
    pub fn repaint_rect(&self, bounds: CommittedRect) -> CommittedRect {
        if !self.window_map_exact {
            return bounds;
        }
        let to_paint = |r: Rect| CommittedRect {
            origin: SpacePoint::<Committed>::new(
                r.origin.x - self.window_delta.x,
                r.origin.y - self.window_delta.y,
            ),
            size: r.size,
        };
        let empty = CommittedRect {
            origin: bounds.origin,
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        };
        let mut visible = bounds;
        for window_rect in [self.damage_rect, self.window_clip].into_iter().flatten() {
            visible = match visible.intersection(to_paint(window_rect)) {
                Some(r) => r,
                None => return empty,
            };
        }
        visible
    }

    /// The RESOLVED app [`Theme`] the runtime threads to paint — the one
    /// in effect for this widget (inside a `with_theme` scope, that scope's).
    /// A single branch-free read for widget paint bodies
    /// (`ctx.app_theme().buttons.<variant>`, and the `text_field` / `dialog`
    /// equivalents).
    ///
    /// Every value it can hold is already resolved (the runtime's snapshot,
    /// or a resolved light theme for a standalone paint), so the accessor
    /// never re-derives a palette.
    #[must_use]
    pub fn app_theme(&self) -> &Theme {
        &self.app_theme
    }

    /// A shared handle to the same theme [`Self::app_theme`] reads (a
    /// refcount bump, never a deep copy), for a paint body that needs the
    /// theme while it holds a mutable borrow of `painter`.
    #[must_use]
    pub fn app_theme_handle(&self) -> Rc<Theme> {
        Rc::clone(&self.app_theme)
    }

    /// Snapshot every `(WidgetId, Rect)` in the per-window bounds sidecar,
    /// sorted by `WidgetId` for stable iteration. Empty when no bounds sidecar
    /// is attached (standalone `PaintCtx` callers).
    ///
    /// Used by the Cmd+Shift+B layout-bounds debug overlay
    /// (`debug-bounds-overlay`) to outline + label EVERY widget box on the
    /// page, vs [`Self::widget_bounds`]'s single-id lookup. This reads the
    /// inspected window's OWN already-computed bounds during its OWN paint —
    /// it is NOT a cross-window arena subscription, so it cannot feed back
    /// into the inspected window.
    #[must_use]
    pub fn iter_widget_bounds(&self) -> Vec<(WidgetId, CommittedRect)> {
        let mut pairs: Vec<(WidgetId, CommittedRect)> = match self.widget_bounds {
            Some(b) => b.iter_pairs().collect(),
            None => Vec::new(),
        };
        pairs.sort_by_key(|(id, _)| id.raw());
        pairs
    }

    /// **Record a widget for deferred drop.**
    ///
    /// The canonical paint-time drop-recording entry point: a widget
    /// paint body (step 8, `&self`) calls `ctx.queue_drop(widget_id)`
    /// to record the intent to drop `id`. This pushes `id` into the
    /// arena's `Dropping` state through `WidgetArena::enqueue_drop` — the
    /// SAME producer `Runtime::remove_widget` uses — and returns WITHOUT
    /// firing the widget's `Drop` or removing its arena slot. Step 1
    /// of frame N+1 (the drain at the top of `Runtime::tick`) runs the
    /// genuine teardown, preserving the `&self` invariant during paint.
    ///
    /// No-op outside `Runtime::paint` ([`Self::queues_drops`] false:
    /// standalone `PaintCtx::new` callers / test fixtures) — no runtime
    /// drains their arena.
    pub fn queue_drop(&self, id: WidgetId) {
        if self.queues_drops {
            self.arena.enqueue_drop(id);
        }
    }

    /// **Read the [`WindowId`] of the window this paint pass is targeting.**
    ///
    /// Widget paint bodies that need to address per-window registries
    /// (e.g., the `MenuBar::auto()` widget reading
    /// `openapp_platform_services::menu::registry::get_menu_bar`) call
    /// this method to recover the window-keyed identifier without
    /// threading `WindowId` through every constructor parameter.
    ///
    /// # Mechanism
    ///
    /// The runtime's per-window [`crate::Runtime::paint`] sets a
    /// thread-local cell to `self.window_id()` via
    /// [`PaintScope::enter`] before dispatching paint, and clears it
    /// on scope exit via the RAII `Drop`. Calls outside an active
    /// paint scope (test fixtures that construct a `PaintCtx`
    /// standalone without entering a [`PaintScope`]) fall through to
    /// `WindowId::MAIN`, the single-window value — a convenience for
    /// standalone widget paint tests.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn window_id(&self) -> WindowId {
        PAINT_SCOPE_WINDOW_ID.with(|cell| cell.get().unwrap_or(WindowId::MAIN))
    }

    /// **Round-to-pixel snap a FILLED thin [`Rect`]** (divider /
    /// separator) so it rasterizes on whole device pixels at the
    /// current [`Self::scale_factor`].
    ///
    /// Thin convenience wrapper over [`openapp_paint::snap_fill_rect`]
    /// that supplies the per-frame device scale. Widget paint bodies
    /// snap the rect right before `ctx.painter.fill_rect(...)` so the
    /// filled band lands crisp instead of AA-blurred. Passthrough at
    /// degenerate scale (see the `snap` module's defensive band).
    #[must_use]
    pub fn snap_fill_rect(&self, r: CommittedRect) -> CommittedRect {
        openapp_paint::snap_fill_rect(r, self.scale_factor)
    }

    /// **Round-to-pixel snap a SQUARE stroke [`Rect`]** (border / ring)
    /// so its 1px-logical centered outline tiles whole device pixels at
    /// the current [`Self::scale_factor`].
    ///
    /// Thin convenience wrapper over [`openapp_paint::snap_stroke_rect`]
    /// with the public-stroke-API logical width of `1.0`. Widget paint
    /// bodies snap the rect right before `ctx.painter.stroke_rect(..., &openapp_paint::Stroke::default())`
    /// — or, for a SQUARE (`corner_radius == 0.0`) outline, before
    /// `stroke_rrect(rect, 0.0, ..., &Stroke::default())` (the `Container`
    /// border path: a radius-0 rrect stroke rasterizes identically to a
    /// square one, so the same Rule-B snap keeps its 1px hairline crisp on
    /// the device grid regardless of the box's fractional logical edge).
    /// ROUNDED-rect borders (`corner_radius > 0`) are not snapped
    /// (see the `snap` module docs — snapping the four edges does nothing for
    /// the corner arc pixels and is not radius-preserving). Passthrough at
    /// degenerate scale.
    #[must_use]
    pub fn snap_stroke_rect(&self, r: CommittedRect) -> CommittedRect {
        openapp_paint::snap_stroke_rect(r, self.scale_factor, 1.0)
    }

    /// **Round-to-pixel snap a single LOGICAL edge** to the nearest
    /// device integer at the current [`Self::scale_factor`].
    ///
    /// Thin convenience wrapper over [`openapp_paint::snap_edge`] for
    /// paint bodies that snap one coordinate (e.g. a divider's `y`)
    /// rather than a whole rect. Passthrough at degenerate scale.
    #[must_use]
    pub fn snap_edge(&self, v: f32) -> f32 {
        openapp_paint::snap_edge(v, self.scale_factor)
    }
}

/// The committed scrolled-content clip declared by this node, or its bounds
/// when it declares no viewport. Shared by painting and hit descent.
pub(crate) fn scroll_clip(
    arena: &WidgetArena,
    id: WidgetId,
    bounds: CommittedRect,
) -> Result<CommittedRect, CommittedRect> {
    arena
        .scroll_viewport_for(id)
        .map(|v| v.committed_clip(bounds))
        .ok_or(bounds)
}

#[cfg(any(test, feature = "__test-support"))]
fn resolve_declared_axis(dim: openapp_style::Dimension, parent_extent: f32) -> Option<f32> {
    dim.resolve(parent_extent).map(openapp_geo::finitize_length)
}

/// Resolve a standalone leaf fixture's declared extent once, before preparation
/// and paint. Fixed and percentage sizes can shrink the supplied allocation;
/// auto axes preserve it. Mounted nodes use the arena's solved allocation.
#[cfg(any(test, feature = "__test-support"))]
pub fn resolve_leaf_fixture_allocation<S>(
    widget: &dyn crate::Widget,
    bounds: SpaceRect<S>,
) -> SpaceRect<S> {
    let ls = widget.layout_style();
    let mut size = bounds.size;
    if let Some(w) = ls
        .width
        .and_then(|d| resolve_declared_axis(d, bounds.size.width))
    {
        size.width = size.width.min(w);
    }
    if let Some(h) = ls
        .height
        .and_then(|d| resolve_declared_axis(d, bounds.size.height))
    {
        size.height = size.height.min(h);
    }
    SpaceRect {
        origin: bounds.origin,
        size,
    }
}

thread_local! {
    /// Thread-local cell holding the [`WindowId`] of the paint scope
    /// currently executing on this thread, or `None` outside any
    /// active scope. Set by [`PaintScope::enter`] at the runtime's
    /// per-window paint kickoff; cleared by the RAII `Drop`.
    ///
    /// Read via [`PaintCtx::window_id`] from inside widget paint
    /// bodies.
    static PAINT_SCOPE_WINDOW_ID: Cell<Option<WindowId>> = const { Cell::new(None) };
}

/// **RAII scope guard establishing the
/// [`PaintCtx::window_id`] thread-local for the duration of one
/// per-window paint pass.**
///
/// Constructed at the top of [`crate::Runtime::paint`] (via
/// [`PaintScope::enter`]); dropped at the end of the paint body so
/// the thread-local returns to `None` between paint passes. The
/// scope is per-thread; multi-window paint serialization on a single
/// thread (the canonical macOS main-thread shape) re-enters the scope
/// with a fresh `WindowId` per window — RAII drop restores the prior
/// value rather than clearing unconditionally so nested entries
/// (multi-window runtime paint with re-entrancy) compose cleanly.
///
/// # Why a scope rather than a `PaintCtx` field
///
/// Adding `window_id: WindowId` to `PaintCtx` directly would require
/// updating the ~72 `PaintCtx::new(...)` call sites in the
/// `openapp-widgets` test suite (each test fixture constructs a
/// standalone `PaintCtx` to assert a widget's paint output without
/// the runtime). The thread-local scope avoids that breaking change
/// while preserving the same observability inside widget paint bodies
/// — and standalone test fixtures that never enter the scope receive
/// the `WindowId::MAIN` default, the single-window convention.
pub struct PaintScope {
    /// Previous thread-local value, restored on drop.
    prev: Option<WindowId>,
}

impl PaintScope {
    /// **Enter a paint scope for `window`.** Stores `window` in the
    /// thread-local cell so subsequent [`PaintCtx::window_id`] reads
    /// return `window`. Restores the prior value on drop.
    ///
    /// Hidden from rustdoc — only the runtime's paint kickoff
    /// constructs this. Production widget code reads via
    /// [`PaintCtx::window_id`].
    #[doc(hidden)]
    // AP#11-DEFERRED: production caller is `crates/openapp-widget/src/runtime.rs::Runtime::paint` (`let _paint_scope = crate::paint::PaintScope::enter(self.window_id);`); the audit-ap11 AST-walker's token scope for the `enter` token misses the in-crate path-qualified call. Wiring IS load-bearing per `tests/v22_p4_8_fix1_counter_menu_bar_painted_pixel.rs` AP#18 revert-replay. P4.8-fix2 ships the audit-tool upgrade per the parent card spec §7.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn enter(window: WindowId) -> Self {
        let prev = PAINT_SCOPE_WINDOW_ID.with(|cell| cell.replace(Some(window)));
        Self { prev }
    }
}

impl Drop for PaintScope {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        PAINT_SCOPE_WINDOW_ID.with(|cell| cell.set(self.prev));
    }
}

impl PaintCtx<'_> {
    /// Resolve this paint recipient's shared mapping. Standalone and detached
    /// recipients use the same declaration with their supplied bounds.
    pub fn mapping(
        &self,
        widget: &dyn crate::Widget,
        bounds: CommittedRect,
    ) -> crate::ResolvedMapping {
        if self
            .arena
            .get(self.widget_id)
            .is_some_and(|mounted| std::ptr::addr_eq(mounted, widget))
        {
            self.arena.mapping_for(self.widget_id, bounds)
        } else {
            widget.mapping().resolve(self.direction, bounds)
        }
    }
}

#[cfg(test)]
mod native_overlay_stage_controls {
    use super::*;
    #[test]
    fn native_overlay_refuses_active_widget_owner_and_unrestored_mapping() {
        crate::runtime::tests_support::on_main(|| {
            let mut painter = openapp_paint::test_support::MockPainter::new();
            let arena = crate::WidgetArena::new();
            // Fixture id: isolated wrong-stage fixture, not a mounted owner.
            let id = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let mut ctx = PaintCtx::new(
                &mut painter,
                ComputedStyle::from_theme(&Theme::light()),
                1.0,
                id,
                &arena,
            );
            let guard = ctx
                .paint_owner
                .enter(Some(openapp_paint::PaintOwnerKey::unique()));
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || ctx.with_native_overlay_frame(Rect::new(0.0, 0.0, 100.0, 100.0), |_| {})
            ))
            .is_err());
            drop(guard);
            ctx.window_delta = Point::new(10.0, 20.0);
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || ctx.with_native_overlay_frame(Rect::new(0.0, 0.0, 100.0, 100.0), |_| {})
            ))
            .is_err());
            drop(ctx);
            assert_eq!(painter.call_count(), 0, "wrong stage touches no backend");
        });
    }
}

#[cfg(test)]
mod mounted_authority_controls {
    use super::*;
    struct OwnerProbe {
        entered: Rc<Cell<bool>>,
        panic_after_entry: Rc<Cell<bool>>,
        window: WindowId,
    }
    impl crate::Renderable for OwnerProbe {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: CommittedRect) {
            assert!(
                ctx.paint_owner.current().is_some(),
                "no entered paint authority"
            );
            assert_eq!(ctx.window_id, Some(self.window));
            assert_eq!(ctx.window_id(), self.window);
            self.entered.set(true);
            assert!(
                !self.panic_after_entry.get(),
                "intentional mounted-body unwind"
            );
        }
    }
    impl crate::Widget for OwnerProbe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    struct MountedReentry {
        id: WidgetId,
        bounds: Rc<crate::WidgetBounds>,
    }
    impl crate::Renderable for MountedReentry {
        fn paint(&self, ctx: &mut PaintCtx<'_>, rect: CommittedRect) {
            ctx.dispatch_mounted(ctx.arena, &self.bounds, self.id, rect);
        }
    }
    impl crate::Widget for MountedReentry {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    // SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=negative-control; mechanism=real explicit leaf allocation cannot enter mounted dispatch without a recursive depth flag
    #[test]
    fn explicit_leaf_allocation_refuses_mounted_dispatch_and_restores_authority() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_signals::Signal;
            let window = WindowId::from_raw(std::num::NonZeroU64::new(40794).unwrap());
            let mut arena = crate::WidgetArena::new();
            arena.set_owning_window_raw(window.raw().get());
            let entered = Rc::new(Cell::new(false));
            let id = arena
                .insert(Box::new(OwnerProbe {
                    entered: entered.clone(),
                    panic_after_entry: Rc::new(Cell::new(false)),
                    window,
                }))
                .0;
            let rect = CommittedRect::new(4.0, 8.0, 40.0, 30.0);
            let mut store = crate::WidgetBounds::new();
            store.insert(id, rect);
            let store = Rc::new(store);
            let fixture = crate::DetachedPaintFixture::new(crate::GeometryBinding::detached(
                Signal::new(Some(rect)).read_only(),
                Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
            ));
            let mut painter = openapp_paint::test_support::MockPainter::new();
            let mut ctx = PaintCtx::new(
                &mut painter,
                ComputedStyle::from_theme(&Theme::light()),
                1.0,
                id,
                &arena,
            );
            let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixture.paint_leaf(
                    &mut ctx,
                    &MountedReentry {
                        id,
                        bounds: store.clone(),
                    },
                );
            }))
            .expect_err("an explicit leaf allocation must reject mounted dispatch");
            let message = failure
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| failure.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("");
            assert!(
                message.contains("mounted paint entered from explicit leaf allocation"),
                "wrong refusal: {message}"
            );
            assert!(
                !entered.get(),
                "mounted recipient cannot run before refusal"
            );
            assert!(ctx.detached_frame().is_none());
            assert!(ctx.paint_owner.current().is_none());
            ctx.dispatch_mounted(&arena, &store, id, rect);
            assert!(
                entered.get(),
                "ordinary mounted dispatch still succeeds after the refusal"
            );
        });
    }
    #[test]
    fn metadata_cannot_mint_authority_and_mounted_unwind_restores_context() {
        crate::runtime::tests_support::on_main(|| {
            let window = WindowId::from_raw(std::num::NonZeroU64::new(40793).unwrap());
            let mut arena = crate::WidgetArena::new();
            arena.set_owning_window_raw(window.raw().get());
            let entered = Rc::new(Cell::new(false));
            let panic_after_entry = Rc::new(Cell::new(false));
            let id = arena
                .insert(Box::new(OwnerProbe {
                    entered: entered.clone(),
                    panic_after_entry: panic_after_entry.clone(),
                    window,
                }))
                .0;
            let mut store = crate::WidgetBounds::new();
            let rect = CommittedRect::new(4.0, 8.0, 40.0, 30.0);
            store.insert(id, rect);
            let mut painter = openapp_paint::test_support::MockPainter::new();
            let mut ctx = PaintCtx::new(
                &mut painter,
                ComputedStyle::from_theme(&Theme::light()),
                1.0,
                id,
                &arena,
            );
            ctx.window_id = Some(window);
            ctx.widget_bounds = Some(&store);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || ctx.dispatch_paint(arena.get(id).unwrap(), rect)
                ))
                .is_err(),
                "writable public metadata is not a mounted dispatch capability"
            );
            assert!(!entered.get());
            assert!(ctx.paint_owner.current().is_none());
            ctx.window_id = None;
            ctx.widget_bounds = None;
            panic_after_entry.set(true);
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || ctx.dispatch_mounted(&arena, &store, id, rect)
            ))
            .is_err());
            assert!(entered.get());
            assert_eq!(ctx.window_id, None);
            assert!(
                ctx.paint_owner.current().is_none(),
                "unwind releases mounted authority"
            );
            assert_eq!(ctx.widget_id(), id);
            panic_after_entry.set(false);
            ctx.dispatch_mounted(&arena, &store, id, rect);
            assert!(ctx.paint_owner.current().is_none());
            assert_eq!(ctx.window_id, None);
        });
    }
}
