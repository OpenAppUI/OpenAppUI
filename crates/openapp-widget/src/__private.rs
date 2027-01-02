//! Workspace-only plumbing — **OUTSIDE semver**.
//!
//! The release ships ONE package; the sub-crates are internal and pinned
//! with `=`. This module is the seam a sibling crate reaches that an app
//! never sees: the umbrella does not re-export it (pinned by
//! `tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`), it is
//! `#[doc(hidden)]`, and its shape may change in any release.

/// An [`interval`](crate::interval) that belongs to the app: it outlives the
/// window it was started in and runs while any window is visible.
pub fn app_interval(
    period: std::time::Duration,
    action: impl FnMut() + 'static,
) -> crate::IntervalHandle {
    crate::timer::app_interval(period, action)
}

// ── api-plumbing-drop: the find-bar presenter handles ────────────────────
//
// `FindBarOverlay` is the contract the per-window runtime drives and
// `openapp-widgets`' `FindBar` implements; it left the umbrella. The `Widget`
// hook that resolves a mounted presenter therefore returns the opaque
// `FindBarOverlayRef` / `FindBarOverlayMut`, and the one production presenter
// (plus the widgets crate's own fixtures) mints and opens them here.

/// Wrap a presenter for [`crate::WidgetInternals::as_find_bar_overlay`].
pub fn find_bar_overlay_ref<'a>(
    overlay: &'a (dyn crate::FindBarOverlay + 'static),
) -> crate::FindBarOverlayRef<'a> {
    crate::FindBarOverlayRef(overlay)
}

/// Wrap a presenter for [`crate::WidgetInternals::as_find_bar_overlay_mut`].
pub fn find_bar_overlay_mut<'a>(
    overlay: &'a mut (dyn crate::FindBarOverlay + 'static),
) -> crate::FindBarOverlayMut<'a> {
    crate::FindBarOverlayMut(overlay)
}

/// The presenter behind a minted handle (fixtures that drive the ops directly).
pub fn find_bar_overlay_mut_inner<'a>(
    handle: crate::FindBarOverlayMut<'a>,
) -> &'a mut (dyn crate::FindBarOverlay + 'static) {
    handle.0
}

/// The presenter behind a shared handle (fixtures that read the ops directly).
pub fn find_bar_overlay_ref_inner<'a>(
    handle: crate::FindBarOverlayRef<'a>,
) -> &'a (dyn crate::FindBarOverlay + 'static) {
    handle.0
}

/// **A framework widget's synchronous drag-hover hooks.** The public
/// [`crate::DropDecl`] declares its hover as a signal (`hovered`); the
/// reorderable column's drag terminal (collapse every slot, un-pick the row)
/// must instead land inside the dispatch that ends the hover, before the next
/// frame's animation step, or the released row paints lifted for one frame.
/// `enter` runs with the payload when a compatible drag enters the target and
/// every enter is balanced by `leave`.
pub fn drop_hover_hooks<T: 'static>(
    declaration: crate::DropDecl<T>,
    enter: std::rc::Rc<dyn Fn(&T)>,
    leave: std::rc::Rc<dyn Fn()>,
) -> crate::DropDecl<T> {
    declaration.with_hover_hooks(enter, leave)
}

/// **A drop target for its own drags alone.** A collection that reorders its
/// rows in place carries a payload that means something only to itself (a row
/// index, a node id), and every other collection of its type carries the same
/// payload type. Without this, a row dragged onto a second list moves whichever
/// row of that list happens to have the same index.
pub fn own_drags_only<T: 'static>(declaration: crate::DropDecl<T>) -> crate::DropDecl<T> {
    declaration.with_own_drags_only()
}

/// **A drag source that can decline.** `snapshot` answers `None` when the press
/// was not on anything to drag (a disclosure control, the space below the last
/// row), and no drag starts. [`crate::DragSourceDecl::allowed`] cannot say this:
/// it is read before the source has seen the press.
pub fn declining_drag_source<T: 'static>(
    snapshot: impl Fn(openapp_geo::space::Point<openapp_geo::space::Local>) -> Option<T> + 'static,
) -> crate::DragSourceDecl<T> {
    crate::DragSourceDecl::declining(snapshot)
}

/// **The one scope-owned Drop guard.** Homes `guard` in the
/// CURRENTLY-ACTIVE reactive scope: a scope-owned [`openapp_signals::effect`]
/// whose closure owns the guard and reads no signal (so it never re-runs).
/// Disposing that scope — a `dynamic` / `show` / `for_each` rebuild, a
/// subtree's `SignalScope` drop — sweeps the effect, dropping the guard, whose
/// `Drop` does the teardown.
///
/// The users: `SheetView`'s auto-scroll timer canceller,
/// `Resource::new_in_scope`'s disposal guard and the other per-scope guards.
/// It lives here (workspace plumbing, outside semver) because a sibling
/// crate (openapp-widgets) uses it too.
pub fn scope_owned_guard<G: 'static>(guard: G) {
    openapp_signals::effect(move || {
        let _ = &guard;
    });
}

/// [`scope_owned_guard`] whose guard ALSO retires when the returned handle
/// drops (whichever comes first) — `ScrollbarAutohide`'s timer canceller, which
/// its last autohide owner retires.
pub fn guarded_scope_owned_guard<G: 'static>(guard: G) -> openapp_signals::EffectHandle {
    openapp_signals::guarded_effect(move || {
        let _ = &guard;
    })
}

/// Swap `ctx`'s resolved app theme for `theme`, returning the previous one:
/// a frozen document page paints under the theme it was captured with, then
/// restores the caller's.
pub fn replace_paint_app_theme(
    ctx: &mut crate::PaintCtx<'_>,
    theme: std::rc::Rc<openapp_style::Theme>,
) -> std::rc::Rc<openapp_style::Theme> {
    ctx.replace_app_theme(theme)
}

// ── api-h3 lane W (audit A20b): a framework widget's probe answers ─────────
//
// `Widget` carries only the widget author's contract; the framework probes
// are the sealed `WidgetInternals`, which openapp-widget implements once for
// every widget. A framework widget supplies its answers by implementing
// `WidgetProbes` (the bodies it used to write on `Widget`) and registering
// its type from `mount` (and from its constructor when a probe is read
// before mount).
pub use crate::widget_internals::{register_widget_probes, WidgetProbes};

/// Resolve a surface part's style material before its foreground. This is
/// workspace plumbing; apps declare the material on SurfaceStyle.
pub fn paint_surface_material(
    chrome: &crate::SurfaceChrome,
    ctx: &mut crate::PaintCtx<'_>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
    default: openapp_paint::BackdropMaterial,
) {
    let material = chrome
        .style
        .backdrop_material
        .as_ref()
        .map_or(default, |value| value.get());
    if material.is_enabled() {
        let opaque = openapp_style::AccessibilityPreferences::signal()
            .get()
            .reduce_transparency;
        openapp_paint::__private::begin_composition(
            ctx.painter,
            bounds,
            radius,
            material,
            None,
            opaque,
        );
    }
}

// ── The find-bar presenter contract ──────────────────────────────────────
//
// Framework plumbing: the per-window runtime drives it and `openapp-widgets`'
// `FindBar` implements it; it is defined here, in the seam an app never sees.
use crate::arena::WidgetArena;
use crate::find_bar_overlay::*;
use openapp_geo::space::Committed;
use openapp_geo::{Insets, Size};
type Point = openapp_geo::space::Point<Committed>;
type Rect = openapp_geo::space::Rect<Committed>;

/// Abstract surface the per-window [`crate::Runtime`] consumes to
/// drive the FindBar.
///
/// The concrete `FindBar` widget in `openapp-widgets` implements this
/// trait. The runtime resolves the arena-owned Widget controller and
/// invokes the methods from inside [`crate::Runtime::dispatch_event`]
/// when Cmd+F / Cmd+G / Cmd+Shift+G / Cmd+Opt+F / Esc-while-FindBar-
/// visible interception fires.
/// Painting is the owned widget's ordinary `Renderable` implementation, never
/// a callback exposed by this controller capability.
/// ```compile_fail
/// fn raw_paint(bar: &dyn openapp_widget::FindBarOverlay,
///     ctx: &mut openapp_widget::PaintCtx<'_>,
///     rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
///     bar.paint(ctx, rect);
/// }
/// ```
pub trait FindBarOverlay {
    /// Derived status of the current native draft/participants. Unknown custom
    /// presenters retain the honest Unavailable default.
    fn query_status(&self) -> openapp_platform::FindQueryStatus {
        openapp_platform::FindQueryStatus::Unavailable
    }

    /// Resolve inherited typography before embedded-field layout.
    fn resolve_typography(&self, _cascade: &openapp_style::ComputedStyle) {}

    /// Apply the per-window part overrides (boxes and text runs). Returns false
    /// for a custom presenter that does not support this optional capability.
    fn set_styles(&mut self, _styles: FindBarStyles) -> bool {
        false
    }

    /// Advance to the next match. Bound to Cmd+G.
    ///
    /// Takes the per-window [`WidgetArena`] so the bar can re-resolve
    /// the live `&dyn Findable` target on this call (Design A: per-call
    /// live resolution — the bar holds only ids, never a stale borrow).
    fn find_next(&mut self, arena: &WidgetArena);

    /// Step to the previous match. Bound to Cmd+Shift+G.
    ///
    /// Takes the per-window [`WidgetArena`] for the same per-call live
    /// resolution reason as [`Self::find_next`].
    fn find_previous(&mut self, arena: &WidgetArena);

    /// Toggle replace-mode visibility. Bound to Cmd+Opt+F.
    fn toggle_replace_mode(&mut self);

    /// Whether the overlay is currently showing its **replace** row (row 2).
    ///
    /// The runtime reads this to make the `ShowFind` / `ShowReplace` drain
    /// idempotent: `show_replace()` must leave an
    /// already-replace bar in replace mode (and only toggle a find-mode bar
    /// INTO replace), and `show_find()` must toggle an open replace-mode bar
    /// back to find. Because [`FindBarOverlay::toggle_replace_mode`] is the
    /// only lever, the drain needs to know the current mode before toggling.
    ///
    /// # Default
    ///
    /// The default infers the mode from [`Self::overlay_replace_field_rect`],
    /// which returns `Some` iff the bar is in replace mode (it gates on the
    /// mode flag BEFORE computing any geometry, so the boolean is independent
    /// of the viewport passed — a zero viewport is used deliberately). An
    /// overlay with no replace row returns `None` for any viewport and so
    /// reports `false`. Overlays that track replace mode WITHOUT a
    /// replace-field rect override this directly.
    fn is_replace_mode(&self) -> bool {
        self.overlay_replace_field_rect(
            openapp_geo::LayoutDirection::Ltr,
            Rect::new(0.0, 0.0, 0.0, 0.0),
        )
        .is_some()
    }

    /// Dismiss the bar (called by the runtime when Esc is pressed
    /// while the bar is visible). The runtime drops the FindBar from
    /// its `find_bar` slot AFTER calling this method, so the impl is
    /// responsible only for the per-bar cleanup (e.g. clearing find
    /// highlights on the bound target).
    ///
    /// Takes the per-window [`WidgetArena`] so the cleanup
    /// (`Findable::clear_find_highlights`) reaches the live target.
    fn dismiss(&mut self, arena: &WidgetArena);

    /// Set the bar's current search query string.
    ///
    /// The runtime calls this when __test-support code or a
    /// programmatic open with a pre-filled query needs to drive the bar
    /// without simulating per-character `TextInput` events. The
    /// interactive path drives the search query via the dispatcher's
    /// TextInput intercept arm, which reads
    /// the existing query through [`Self::current_search_query`],
    /// appends the typed text, and calls this method.
    ///
    /// Takes the per-window [`WidgetArena`] so the find re-run that this
    /// method triggers resolves the live `&dyn Findable` target on this
    /// call (Design A: per-call live resolution).
    fn set_search_query(&mut self, arena: &WidgetArena, query: &str);

    /// Return the bar's current search query string.
    ///
    /// Read counterpart of
    /// [`Self::set_search_query`]. The dispatcher's TextInput intercept
    /// arm reads the existing query via this accessor, appends the
    /// translated payload, and writes the result back. Without this
    /// accessor the runtime would need to maintain a parallel
    /// `RefCell<String>` (rejected per Sub-deliverable A choice (b);
    /// duplicate state).
    ///
    /// `#[doc(hidden)]` per Q18 __test-support exemption — the canonical
    /// user path is the rendered overlay's search-input region, not a
    /// programmatic query read. The carrier (`openapp_widgets::FindBar`)
    /// already stores the query in `RefCell<String>` at
    /// `find_bar.rs:315`; the accessor is a one-line
    /// `self.query.borrow().clone()`.
    #[doc(hidden)]
    fn current_search_query(&self) -> String;

    /// Return the current match-counter rendered string (e.g.
    /// `"3 of 12"`, `"No matches"`, or empty when no query).
    ///
    /// `#[doc(hidden)]` per Q18 __test-support exemption — the
    /// canonical user path is the rendered overlay, not a
    /// programmatic string read. Tests + ship-gates use this
    /// accessor for wraparound assertions.
    #[doc(hidden)]
    fn match_counter_label(&self) -> String;

    /// Drive a Replace All operation: replace every match of the bar's
    /// current query with the supplied `with` text. Returns the number
    /// of replacements performed. The canonical production call site is
    /// the FindBar's Replace All button; test fixtures
    /// may also drive this method directly.
    ///
    /// Takes the per-window [`WidgetArena`] so the replacement loop
    /// resolves the live `&dyn Findable` target (and writes its model)
    /// on this call (Design A: per-call live resolution).
    fn replace_all(&mut self, arena: &WidgetArena, find: &str, with: &str) -> usize;

    /// **Replace the CURRENT match, then advance.**
    ///
    /// The editor "Replace & Find" step driven by the row-2 "Replace" button:
    /// replace the byte range of the currently-highlighted match with the
    /// embedded REPLACE field's text, recompute matches
    /// against the now-mutated live arena, and advance the current index to the
    /// next occurrence after the accepted replacement endpoint, then the next
    /// participant, wrapping to the first match only at the end — so clicks step through the
    /// matches. Returns `true` iff a replacement was performed (a current match
    /// existed and `Findable::replace` succeeded). Scopes the `replace_all`
    /// transaction machinery to the single current match (one undo entry).
    ///
    /// Takes the per-window [`WidgetArena`] so the replacement resolves + writes
    /// the live `&dyn Findable` target on this call (Design A: per-call live
    /// resolution). The default is a no-op returning `false` (`NoopFindBar` has
    /// no target).
    fn replace_one(&mut self, arena: &WidgetArena) -> bool {
        let _ = arena;
        false
    }

    /// Return the current match index (0-based; the rendered label
    /// shows `index + 1`). `None` when no query or no matches.
    /// `#[doc(hidden)]` __test-support accessor consumed by the
    /// wrap-around tests.
    #[doc(hidden)]
    fn current_match_index_for_test(&self) -> Option<usize>;

    /// Return the total match count for the current query.
    /// `#[doc(hidden)]` __test-support accessor.
    #[doc(hidden)]
    fn match_count_for_test(&self) -> usize;

    /// **__test-support region-rect accessor.**
    ///
    /// Return the absolute screen rect of the find bar's `region` (the find-mode
    /// REDESIGN's control model — disclosure / search field / counter / nav /
    /// close, plus the replace-only regions) for a given `viewport`, derived from
    /// the bar's REAL `compute_region_rect(compute_bar_rect(viewport,
    /// replace_mode), region, replace_mode)` geometry — the SAME SSOT
    /// [`crate::Renderable::paint`] / [`Self::hit_test_click`] use, NOT a re-stated mirror of
    /// the crate-private layout constants. Replace-only regions
    /// ([`FindBarRegion::ReplaceField`] / [`FindBarRegion::ReplaceBtn`] /
    /// [`FindBarRegion::ReplaceAllBtn`]) return `None` while the bar is in find
    /// mode.
    ///
    /// This is the canonical (and now ONLY) find-mode geometry seam the
    /// redesign's witnesses read; the legacy index-based `button_rect_for_test`
    /// 5-slot grid was RETIRED with the find-mode nav/close cluster fix (its dead
    /// slots 2/3 no longer map to any control). `#[doc(hidden)]` per the Q18
    /// __test-support exemption. The default (`NoopFindBar`) returns `None`.
    /// `replace_mode` selects the single-row (find-mode) vs two-row (replace-mode)
    /// bar geometry the rect is computed against, so a witness can request either
    /// mode's layout.
    ///
    /// Gated to `__test-support`: production asks
    /// [`Self::overlay_control_contains`] instead.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    fn region_rect_for_test(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        region: FindBarRegion,
        replace_mode: bool,
    ) -> Option<Rect> {
        let _ = (direction, viewport, region, replace_mode);
        None
    }

    /// `true` when `pos` lands on one of the bar's CONTROLS (the find-mode
    /// disclosure / previous / next / close glyphs, or the replace-mode
    /// Replace / Replace-all buttons) for `viewport`, read from the SAME region
    /// geometry its paint and [`Self::hit_test_click`] use. The runtime's
    /// click-to-focus gate asks this so a control click never focuses a field.
    /// The default (no controls) is `false`.
    fn overlay_control_contains(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        pos: Point,
    ) -> bool {
        let _ = (direction, viewport, pos);
        false
    }

    /// Bind this overlay to its actual mounted Widget owner. The widget
    /// consumes this declaration once; inline fixtures may bind it explicitly.
    /// Preparation still runs through the existing painterless callback.
    fn overlay_geometry(&self) -> Option<crate::GeometryMount> {
        None
    }

    /// Prepare inline field geometry without a painter. Mounted fields receive
    /// their committed bounds through the layout rectangle hooks below.
    fn prepare_geometry(&self, _ctx: &crate::GeometryCtx<'_>, _viewport: Rect) {}

    /// Declare embedded fields in the bar's local coordinates. The shared root
    /// solver owns their sizes and publication; an overlay without fields may omit this.
    fn overlay_structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _bar_size: Size,
    ) -> Option<crate::StructuralPlacement> {
        None
    }

    /// Layout box of the editing substrate inside the visual search field.
    fn overlay_search_field_layout_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        self.overlay_search_field_rect(direction, viewport)
    }

    /// Layout box of the editing substrate inside the visual replace field.
    fn overlay_replace_field_layout_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        self.overlay_replace_field_rect(direction, viewport)
    }

    /// Hit-test a point
    /// within the FindBar's bounds.
    ///
    /// Returns `true` if the FindBar handled the click (the dispatcher
    /// MUST NOT then propagate to the underlying widget tree). Returns
    /// `false` if the click is outside the bar — dispatcher continues
    /// with normal 3-phase walk.
    ///
    /// **Dispatch-time anchoring counterpart of paint-time anchoring:**
    /// the bar self-positions from `viewport` (mirror
    /// of [`crate::Renderable::paint`]'s viewport argument); per-button hit-test is
    /// the bar's responsibility. The runtime's
    /// [`crate::Runtime::dispatch_event`] invokes this BEFORE the
    /// existing KeyDown / 3-phase dispatch arms so a Close-button
    /// click is not stolen by the underlying widget tree.
    ///
    /// **Production caller** (anti-pattern #8 reachability): invoked
    /// from [`crate::Runtime::dispatch_event`] on `UiEvent::MouseDown`
    /// when a FindBar is currently surfaced.
    fn hit_test_click(
        &mut self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        pos: Point,
    ) -> bool;

    /// Has the bar's last click handler requested
    /// dismissal (Close button)?
    ///
    /// Returns `true` exactly once after a Close-button click is
    /// processed by [`Self::hit_test_click`]; the runtime polls this
    /// after each `hit_test_click` and routes through
    /// [`crate::Runtime::dismiss_find_bar`] to drop the bar from the
    /// per-window slot. Implementors clear the flag when this method
    /// is called (one-shot semantics).
    ///
    /// **Why not collapse into [`Self::hit_test_click`]?** That method
    /// returns `bool` (in-bounds vs out-of-bounds). The Close case
    /// also needs the runtime to call its own [`crate::Runtime::
    /// dismiss_find_bar`] (which drops the boxed bar from the slot AND
    /// updates the canonical visibility signal). A separate accessor
    /// keeps the simpler `-> bool` shape on the hit-test method while
    /// letting the runtime drive the slot mutation.
    fn wants_dismiss(&mut self) -> bool;

    /// Drain + apply a find/replace action deferred from a button click
    /// in [`Self::hit_test_click`].
    ///
    /// `hit_test_click` keeps its `-> bool` shape and carries no arena,
    /// so a Prev / Next / Replace-All button click cannot resolve the
    /// live `&dyn Findable` inline — it records the action internally.
    /// The runtime calls this method (with the per-window arena) after
    /// each handled `hit_test_click` so the recorded action runs through
    /// the SAME per-call live-resolution path as the keyboard-driven
    /// `find_next` / `find_previous` / `replace_all`. One-shot: the
    /// pending slot is cleared on drain. Returns `true` if an action was
    /// applied (currently informational; the runtime ignores it).
    fn apply_pending_action(&mut self, arena: &WidgetArena) -> bool;

    /// Return the bar's anchored rect for a given
    /// `viewport` — the SAME rect [`Self::hit_test_click`] /
    /// [`crate::Renderable::paint`] self-anchor to (top-right corner).
    ///
    /// The runtime calls this to set the find-bar popup's
    /// [`crate::Runtime::set_popup_bounds`] content-bounds so the
    /// popup-stack MouseDown arm treats a click ON the bar as an
    /// *inside-click* (falling through to the bespoke find-bar hit-test
    /// intercept) rather than swallowing it as a generic outside-click. The
    /// rect is refreshed each paint pass so it tracks viewport resizes.
    ///
    /// **Default:** the full `viewport` (a degenerate but safe bound — the
    /// `NoopFindBar` has no anchored chrome). The concrete `FindBar`
    /// overrides with its `compute_bar_rect(viewport)`.
    /// Produce the bar's directional region relative to the actual viewport size.
    /// Runtime adds that viewport's committed origin once before root placement.
    fn anchored_bar_region(
        &self,
        _direction: openapp_geo::LayoutDirection,
        viewport: Size,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        openapp_geo::space::Rect::new(0.0, 0.0, viewport.width, viewport.height)
    }

    /// **Embedded-input children forwarding hook.**
    ///
    /// Drain the overlay's owned-inline child widgets (the embedded search /
    /// replace `TextField`s) into `arena` via
    /// [`crate::WidgetArena::insert_dyn`] (the `Column` register-children
    /// pattern), recording their minted ids on the overlay. The
    /// actual [`crate::Widget`] forwards its [`crate::Widget::register_children`] to
    /// this method so the concrete `FindBar` (which lives in `openapp-widgets`
    /// and is the only layer that can OWN a `TextField`) can mount its inputs
    /// under the find-bar popup scope — `insert_dyn`'s pre-insert hook fires
    /// each field's [`crate::EditorMount::ime`], allocating its live
    /// `Caret`.
    ///
    /// **Why a defaulted hook on this trait.** `openapp-widget` cannot depend
    /// on `openapp-widgets` (the crate layer order), so the carrier cannot
    /// name the concrete `FindBar`'s children directly. This mirrors the
    /// [`crate::WidgetInternals::as_find_bar_overlay`] / `as_find_bar_overlay_mut` discovery
    /// idiom Unit A added: a defaulted trait method, object-safe (no generics,
    /// `&mut self` + `&mut WidgetArena`), byte-compatible with the existing
    /// trait surface. The default is a no-op (the `NoopFindBar` + any overlay
    /// with no embedded inputs owns no child widgets).
    fn overlay_register_children(&mut self, arena: &mut WidgetArena) {
        let _ = arena;
    }

    /// **Outward paint reach of the overlay (the pane shadow).**
    ///
    /// The concrete bar paints a drop shadow that extends OUTSIDE its
    /// committed bounds; partial repaint must inflate the bar's damage rect
    /// by this outset or dismissal on a retaining target leaves a stale
    /// shadow halo ([`crate::Widget::paint_overflow`]).
    /// The actual [`crate::Widget`] forwards its `Widget::paint_overflow` to
    /// this hook (same layer-boundary relay as
    /// [`Self::overlay_register_children`]). Default `0.0` — an overlay that
    /// paints strictly inside its bounds (the `NoopFindBar`).
    fn overlay_paint_overflow(&self) -> Insets {
        Insets::ZERO
    }

    /// **Embedded-input children forwarding hook.**
    ///
    /// Push the overlay's already-drained child ids (the embedded search /
    /// replace `TextField`s) into `out`. The actual [`crate::Widget`] forwards
    /// its [`crate::Widget::children`] to this method so `collect_focusable`
    /// (the popup-scope tab-ring DFS) reaches the embedded search field and
    /// — because `TextField::is_focusable() == true` — admits it to the
    /// find-bar popup-scope tab ring. The default pushes nothing.
    fn overlay_children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        let _ = out;
    }

    /// **Auto-focus target accessor.**
    ///
    /// Return the arena id of the overlay's embedded **search** field once it
    /// has been drained by [`Self::overlay_register_children`], or `None`
    /// before the mount / when the overlay owns no search input. The runtime's
    /// [`crate::Runtime::surface_find_bar`] reads this immediately after
    /// `insert_dyn`-mounting the body so it can AUTO-FOCUS the embedded search
    /// field on ⌘F (the native find-bar "type immediately" behavior). The
    /// default returns `None`.
    fn overlay_search_field_id(&self) -> Option<openapp_geo::WidgetId> {
        None
    }

    /// **Outcome-based live-search trigger: re-run the find engine
    /// iff the search query MODEL changed since the last recompute.**
    ///
    /// The find bar's match engine must re-run on ANY change to the search query
    /// model — a typed-character / `Backspace` / forward-`Delete` keystroke
    /// delivered to the focused embedded search `TextField`, an IME
    /// composition/commit, a paste, an undo, or a programmatic
    /// `set_search_query` — regardless of WHICH dispatch arm mutated it. The
    /// keystroke / IME paths mutate the field's bound model (the query SSOT) but
    /// do NOT themselves re-run the recompute, and the IME pre-dispatch arm
    /// early-returns `Handled` BEFORE any per-event editing-key check could fire
    /// — so a per-event enumerated trigger is structurally wrong (it missed the
    /// keystroke path, then `Key::Delete`, then IME, three times running).
    ///
    /// Instead the runtime calls this method from the `dispatch_event` dispatch
    /// tail after EVERY dispatched event (so it is reached even for the IME arm's
    /// early return), while the bar is surfaced. The implementor compares the
    /// current query SSOT against the query it last recomputed for and re-runs
    /// the SAME arena-aware `recompute_matches(arena)` machinery
    /// `set_search_query` uses ONLY on a difference — resolving the live
    /// `&dyn Findable` target on this call (Design A per-call live resolution).
    /// Reading the query from the field's model (not a parameter) keeps it the
    /// single SSOT, and caching the recomputed query means an explicit
    /// `set_search_query` / `replace_all` recompute is not double-run by the
    /// next event's compare. Returns `true` iff a recompute ran (informational;
    /// the runtime ignores it).
    ///
    /// FB1 (focus-scoping) holds by construction: only the SEARCH field's own
    /// query moves this value, so typing into a document field never recomputes
    /// the bar — no enumerated focus gate is needed.
    ///
    /// Takes the per-window [`WidgetArena`] for the live target resolution. The
    /// default is a no-op (the `NoopFindBar` has no query to recompute).
    fn recompute_if_query_changed(&mut self, arena: &WidgetArena) -> bool {
        let _ = arena;
        false
    }

    /// **Set the bar's ⌘F search scope.**
    ///
    /// [`crate::FindScope::Page`] (the framework default) searches every
    /// findable widget reachable from the window root; [`crate::FindScope::
    /// FocusedTarget`] confines the search to the single bound target (the
    /// pre-C3 semantics). This is the app-facing opt-in — an app that wants ⌘F
    /// scoped to the focused field sets `FocusedTarget`. Default no-op (the
    /// `NoopFindBar` has no scope); the concrete `FindBar` overrides.
    /// Apply canonical matcher options and recompute the current query.
    fn set_find_options(&mut self, _arena: &WidgetArena, _options: crate::FindOptions) {}

    /// Set the app-configured widget reach without changing the query.
    fn set_find_scope(&mut self, scope: crate::findable::FindScope) {
        let _ = scope;
    }

    /// **The bar's current ⌘F search scope.**
    ///
    /// `#[doc(hidden)]` __test-support reader (the canonical user path sets scope
    /// via [`Self::set_find_scope`]). Default [`crate::FindScope::Page`] — the
    /// framework default the `NoopFindBar` reports.
    #[doc(hidden)]
    fn find_scope(&self) -> crate::findable::FindScope {
        crate::findable::FindScope::Page
    }

    /// **The CURRENT-match fallback-widget highlight target.**
    ///
    /// Under [`crate::FindScope::Page`] (the default), a widget with no precise
    /// [`crate::Widget::as_findable`] view still participates via the engine's
    /// accessible-text fallback. Such a widget has no `Findable` to store its
    /// own highlight, so the ENGINE indicates the current match itself. This
    /// accessor returns the arena id of the fallback widget the current match
    /// belongs to (`None` when the current match is a precise widget — which
    /// paints its own highlight — or when there is no match).
    ///
    /// This is the presentation SSOT a focus-ring / scroll-into-view reveal
    /// reads — the fallback-widget analogue of the precise path's per-widget
    /// `find_highlight_for_test()` state. `#[doc(hidden)]` per the Q18
    /// __test-support exemption (the same class as
    /// [`Self::current_match_index_for_test`]); the runtime's overlay paint pass
    /// (which owns the committed-bounds map) is the production consumer. Default
    /// `None` (the `NoopFindBar` has no fallback highlight).
    #[doc(hidden)]
    fn fallback_highlight_id(&self) -> Option<openapp_geo::WidgetId> {
        None
    }

    /// **The embedded search field's absolute sub-rect for a given
    /// `viewport`.**
    ///
    /// Return the rectangle the embedded **search** `TextField` occupies inside
    /// the bar (the inset box to the left of the match-counter / button cluster
    /// — the SAME `compute_search_field_rect(compute_bar_rect(viewport))` SSOT
    /// the bar's focus ring / inset-box paint uses), or `None` when the overlay
    /// has no search input (`NoopFindBar`, or any overlay without an embedded
    /// search field).
    ///
    /// The runtime's find-bar-scoped MouseDown arm reads this to CLICK-TO-FOCUS
    /// the embedded search field: a left MouseDown inside this rect (and outside
    /// every button rect) moves focus to [`Self::overlay_search_field_id`] so the
    /// user can click into the query. Without it the in-bar click is consumed as
    /// `Handled` with no focus side-effect (the inert-backdrop behavior) and
    /// focus never reaches the search field. The default returns `None`.
    fn overlay_search_field_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        let _ = (direction, viewport);
        None
    }

    /// **Auto/click-focus target accessor for the REPLACE field.**
    ///
    /// Return the arena id of the overlay's embedded **replace** field once it
    /// has been drained by [`Self::overlay_register_children`], or `None` before
    /// the mount / when the overlay owns no replace input. The runtime's
    /// find-bar-scoped MouseDown arm reads this to CLICK-TO-FOCUS the embedded
    /// replace field (the symmetric counterpart of
    /// [`Self::overlay_search_field_id`]). The default returns `None`.
    fn overlay_replace_field_id(&self) -> Option<openapp_geo::WidgetId> {
        None
    }

    /// **The embedded *replace* field's absolute SUB-rect for a given
    /// `viewport`.**
    ///
    /// The symmetric counterpart of [`Self::overlay_search_field_rect`]: return
    /// the rectangle the embedded **replace** `TextField` occupies inside the
    /// bar's row 2 (the inset box left of the Replace / Replace-all button
    /// cluster — the SAME `compute_replace_field_rect(compute_bar_rect(viewport,
    /// true))` SSOT the bar's row-2 focus ring / inset-box paint uses), or `None`
    /// when the overlay has no replace input OR the bar is NOT in replace mode
    /// (row 2 is hidden, so there is nothing to click-to-focus).
    ///
    /// The runtime's find-bar-scoped MouseDown arm reads this to CLICK-TO-FOCUS
    /// the embedded replace field: a left MouseDown inside this rect moves focus
    /// to [`Self::overlay_replace_field_id`] so the user can click into the
    /// replacement text. The default returns `None`.
    fn overlay_replace_field_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        let _ = (direction, viewport);
        None
    }

    /// Return the prepared embedded field caret in window coordinates.
    /// The same paragraph and caret query drive visible ink and IME placement.
    /// Returns `None` for an unrelated focused node or an unprepared field.
    fn overlay_focused_field_caret_rect(
        &self,
        arena: &WidgetArena,
        viewport: Rect,
        focused_id: openapp_geo::WidgetId,
    ) -> Option<Rect> {
        let _ = (arena, viewport, focused_id);
        None
    }
}

// ── Handles that exist before their widget ───────────────────────────────
//
// A retained handle (`SceneViewHandle`, `CodeAreaHandle`, `DiffViewHandle`, …)
// is a `HandleSlot` over the widget's shared control. The app creates the
// handle first (`XHandle::new()`), gives it to the widget with
// `.with_handle(&h)`, and the widget attaches its control when it MOUNTS.
// Before the first attach the handle is inert (commands refuse, reads give
// the documented empty value); a rebuilt widget given the same handle
// re-attaches and observers follow (the slot's generation is tracked); after
// unmount the handle keeps the last control, whose own liveness keeps it off
// the live tree. Attaching never detaches anything else: an old incarnation
// that unmounts after its replacement mounted leaves the replacement attached.
//
// A handle's `x_signal()` accessors go through [`HandleSlot::signal`], which
// makes them cheap and safe to call anywhere, a computed closure included:
// - ATTACHED: the control's own signal — the same signal on every call for
//   that widget, read immediately, nothing minted.
// - NOT YET ATTACHED: one derived per accessor, minted once and cached in the
//   slot (every later call, on any clone, returns it); it follows the first
//   attach and every re-attach.
// A signal taken while attached is that widget's own (as before handle-first):
// after a rebuild, take it again. Minting a derived per call made a label that
// reads `handle.x_signal().get()` drop that derived right after the read; its
// reclaim dirtied the label every frame and the window never settled.

/// One cached accessor signal: its key and the `ReadSignal<T>` as `Any`.
type SlotSignal = (&'static str, Box<dyn std::any::Any>);

/// The re-attachable control slot behind a widget handle (see above).
pub struct HandleSlot<C: 'static> {
    /// Its own allocation, so a cached derived can hold it strongly (a signal
    /// may outlive every handle) without a cycle through the cache.
    current: std::rc::Rc<std::cell::RefCell<Option<std::rc::Rc<C>>>>,
    /// The unattached-accessor signals, one per key.
    signals: std::rc::Rc<std::cell::RefCell<Vec<SlotSignal>>>,
    generation: openapp_signals::Signal<u64>,
}
impl<C: 'static> Clone for HandleSlot<C> {
    fn clone(&self) -> Self {
        Self {
            current: self.current.clone(),
            signals: self.signals.clone(),
            generation: self.generation.clone(),
        }
    }
}
impl<C: 'static> Default for HandleSlot<C> {
    fn default() -> Self {
        Self::new()
    }
}
impl<C: 'static> HandleSlot<C> {
    /// An empty slot: nothing attached yet.
    pub fn new() -> Self {
        Self {
            current: std::rc::Rc::new(std::cell::RefCell::new(None)),
            signals: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            generation: openapp_signals::Signal::new(0),
        }
    }
    /// A slot already holding `control` (a handle taken from a built widget).
    pub fn attached(control: std::rc::Rc<C>) -> Self {
        let slot = Self::new();
        *slot.current.borrow_mut() = Some(control);
        slot
    }
    /// Attach `control`, replacing any earlier one. Re-attaching the same
    /// control is a no-op; a different one wakes the unattached-accessor
    /// signals.
    pub fn attach(&self, control: std::rc::Rc<C>) {
        let same = self
            .current
            .borrow()
            .as_ref()
            .is_some_and(|c| std::rc::Rc::ptr_eq(c, &control));
        if !same {
            *self.current.borrow_mut() = Some(control);
            self.generation.update(|g| *g = g.wrapping_add(1));
        }
    }
    /// The attached control, untracked.
    pub fn current(&self) -> Option<std::rc::Rc<C>> {
        self.current.borrow().clone()
    }
    /// The accessor signal named `key` (see above): `own(control)` while a
    /// control is attached; otherwise the cached derived that reads `empty()`
    /// until a control attaches and `own(control)` after. `own` must return
    /// the control's existing signal, never mint one. `key` names one
    /// accessor (one value type) per handle type.
    pub fn signal<T: Clone + openapp_signals::MemoEq + 'static>(
        &self,
        key: &'static str,
        own: impl Fn(&C) -> openapp_signals::ReadSignal<T> + 'static,
        empty: impl Fn() -> T + 'static,
    ) -> openapp_signals::ReadSignal<T> {
        if let Some(control) = self.current() {
            return own(&control);
        }
        let cached = self.signals.borrow().iter().find_map(|(k, signal)| {
            (*k == key)
                .then(|| signal.downcast_ref::<openapp_signals::ReadSignal<T>>())
                .flatten()
                .cloned()
        });
        if let Some(signal) = cached {
            return signal;
        }
        let current = self.current.clone();
        let generation = self.generation.clone();
        let signal = openapp_signals::derived(move || {
            let _ = generation.get();
            let control = current.borrow().clone();
            control.map_or_else(&empty, |c| own(&c).get())
        });
        self.signals
            .borrow_mut()
            .push((key, Box::new(signal.clone())));
        signal
    }
}

// ── Button click targets ──────────────────────────────────────────────────
//
// `openapp_widgets::Button::submits` / `refreshes` bind a click to a door
// these traits name. The public `SubmitTarget` / `RefreshTarget` are blanket
// over them; they live here so the crates that own a door — this one
// (scoped tasks, mutations, resources), `openapp-widgets` (paged collections,
// diff views) and the umbrella (document workspaces) — can each implement
// them, while an app, which reaches only the umbrella, cannot.

/// A door that accepts one input at a time (`false` when busy or retired).
pub trait SubmitDoor<I> {
    /// The submit door, taken once as an owned closure.
    fn submit_door(&self) -> std::rc::Rc<dyn Fn(I) -> bool>;
    /// True while the door serves a run (a submission is refused then).
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool>;
}
/// A door that re-reads its source.
pub trait RefreshDoor {
    /// The refresh door, taken once as an owned closure.
    fn refresh_door(&self) -> std::rc::Rc<dyn Fn()>;
    /// True while the source is being re-read.
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool>;
}
impl<I: 'static, P: Send + 'static, T: Send + 'static, E: Send + 'static> SubmitDoor<I>
    for crate::ScopedTask<I, P, T, E>
{
    fn submit_door(&self) -> std::rc::Rc<dyn Fn(I) -> bool> {
        let task = self.clone();
        std::rc::Rc::new(move |input| task.submit(input))
    }
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool> {
        self.pending_signal()
    }
}
impl<I: 'static, T: Send + 'static, E: Send + 'static> SubmitDoor<I>
    for crate::ScopedMutation<I, T, E>
{
    fn submit_door(&self) -> std::rc::Rc<dyn Fn(I) -> bool> {
        let task = self.clone();
        std::rc::Rc::new(move |input| task.submit(input))
    }
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool> {
        self.pending_signal()
    }
}
impl<T: Clone + Send + 'static, E: Send + 'static> RefreshDoor for crate::ScopedResource<T, E> {
    fn refresh_door(&self) -> std::rc::Rc<dyn Fn()> {
        let resource = self.clone();
        std::rc::Rc::new(move || resource.refresh())
    }
    fn pending_door(&self) -> openapp_signals::ReadSignal<bool> {
        self.pending_signal()
    }
}
