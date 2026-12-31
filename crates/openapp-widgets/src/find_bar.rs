//! [`FindBar`] — in-canvas FindBar overlay widget + the framework's
//! [`openapp_widget::FindBarFactory`].
//!
//! Two pieces live in this file:
//!
//! 1. **[`find_bar_surface`]** — the framework's [`openapp_widget::FindBarFactory`]:
//!    what a window opens on the find chord (Cmd+F on macOS, Ctrl+F on
//!    Windows and Linux; `openapp::WidgetApp::new` sets it).
//! 2. **[`FindBar`] / [`FindBarBuilder`] / [`find_bar()`]** — the
//!    user-facing widget surface. Constructs an in-canvas overlay
//!    (the in-canvas-overlay rendering pattern) anchored to
//!    the focused window's top-right corner. Surfaces on the find chord
//!    (Cmd+F / Ctrl+F). The bar implements
//!    [`openapp_widget::FindBarOverlay`] so the runtime can drive it
//!    without naming the concrete type.
//!
//! # Layout (left-to-right)
//!
//! search input (TextField) → match-counter label → prev / next
//! buttons → replace input (hidden until the chevron click, or Cmd+Opt+F on
//! macOS; Ctrl+Alt is AltGr on Windows and Linux, so there the chevron is
//! the way) → Replace / Replace All buttons → close button.
//!
//! The bar uses opaque target storage (`Rc<dyn FindableTarget>`). The
//! live target holds only ids; each find/replace operation re-resolves
//! the live `&dyn Findable` from the per-window arena (threaded in via
//! the [`openapp_widget::FindBarOverlay`] method's `arena` parameter)
//! so an open bar always searches the focused field's CURRENT content
//! (opened with Cmd+F on macOS, Ctrl+F on Windows and Linux).
//!
//! # Right-to-left replace-all ordering
//!
//! Replace All MUST iterate matches right-to-left; left-to-right
//! shifts later byte indices invalidly; a ship-gate regression test pins
//! the order.

type FindParticipantInput = (MatchOwner, Option<u64>, Option<String>);

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::bundled_i18n::tr;
use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Insets, Size, WidgetId};
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_paint::{BackdropMaterial, Color, Paint, ParagraphPlacement as _, Shadow, TextBox};
use openapp_signals::Signal;
use openapp_signals::SignalSetFallback;
use openapp_text::{EditHistory, FindMatch, FindOptions, Findable, FontWeight};
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, FindBarOverlay, FindBarRegion, FindParticipation,
    FindScope, PaintCtx, Renderable, Styled, UiEvent, Widget, WidgetArena,
};

use crate::text_field::{text_field, TextField, TextFieldHandle};

/// The framework find bar for `target_widget_id` in `arena` — the
/// [`openapp_widget::FindBarFactory`] a window opens on ⌘F (
/// `openapp::WidgetApp::new` sets it; a bare `openapp_widget::WidgetApp` opts
/// in with `.with_find_bar(openapp_widgets::find_bar_surface)`).
///
/// A target that is absent, not findable, or excluded from find gets the
/// no-target bar: it surfaces but reports "No matches" (Pitfall 16).
pub fn find_bar_surface(
    arena: &WidgetArena,
    target_widget_id: Option<WidgetId>,
) -> Box<dyn Widget> {
    let Some(target_id) = target_widget_id else {
        return Box::new(FindBar::new_no_target());
    };
    if !arena.get(target_id).is_some_and(|widget| {
        widget.as_findable().is_some() && widget.find_participation() != FindParticipation::Excluded
    }) {
        return Box::new(FindBar::new_no_target());
    }
    let target = Rc::new(LiveFindableTarget {
        target_widget_id: target_id,
        owner: arena.findable_registry().identity(),
    });
    Box::new(FindBar::new(target))
}

// ─────────────────────────────────────────────────────────────────────────
// FindableTarget — internal indirection so the FindBar's operations
// re-resolve the Findable through the registry on every call.
// ─────────────────────────────────────────────────────────────────────────

/// Internal trait the FindBar uses to fetch `&dyn Findable` on each
/// operation. The `LiveFindableTarget` impl re-fetches through the
/// registry; the `NoTarget` impl returns `None` (the bar surfaces
/// but every operation is a no-op).
///
/// Object-safe: `with_findable` takes a closure-of-mutable-reference
/// (no generic return type). The FindBar's call sites either ignore
/// the closure's return value or capture it via mutable borrow into
/// surrounding state.
trait FindableTarget {
    fn belongs_to(&self, _arena: &WidgetArena) -> bool {
        true
    }

    /// Run `f` against the bound `&dyn Findable`, resolved live from
    /// `arena` on THIS call. Returns `true` if the closure ran (target
    /// reachable); `false` otherwise (no target / dangling). The
    /// closure may capture mutable state via surrounding `&mut`
    /// borrows.
    fn with_findable(&self, arena: &WidgetArena, f: &mut dyn FnMut(&dyn Findable)) -> bool;

    /// The arena [`WidgetId`] this target anchors to,
    /// if known. [`LiveFindableTarget`] returns `Some(its widget id)` — the
    /// Page-scope start anchor (`find_target_id`'s widget) and the mapping used
    /// to resolve replace ops against the anchor's live findable. The arena-free
    /// `DirectTarget` test shim returns `None` (no arena identity — resolution
    /// then falls back to [`Self::with_findable`]).
    fn anchor_widget_id(&self) -> Option<WidgetId>;
}

/// Non-owning target, resolved through the canonical live capability on each use.
struct LiveFindableTarget {
    target_widget_id: WidgetId,
    owner: std::rc::Weak<()>,
}

impl FindableTarget for LiveFindableTarget {
    fn belongs_to(&self, arena: &WidgetArena) -> bool {
        self.owner.ptr_eq(&arena.findable_registry().identity())
    }

    fn with_findable(&self, arena: &WidgetArena, f: &mut dyn FnMut(&dyn Findable)) -> bool {
        if !self.belongs_to(arena) {
            return false;
        }
        let Some(widget) = arena.get(self.target_widget_id) else {
            return false;
        };
        if widget.find_participation() == FindParticipation::Excluded {
            return false;
        }
        let Some(findable) = widget.as_findable() else {
            return false;
        };
        f(findable);
        true
    }

    fn anchor_widget_id(&self) -> Option<WidgetId> {
        Some(self.target_widget_id)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// MatchOwner — how the FindBar resolves the `&dyn Findable` for one flat
// match (findable-v2 Card C3, Page-scope engine).
// ─────────────────────────────────────────────────────────────────────────

/// How the FindBar resolves the live `&dyn Findable` that owns one flat match.
///
/// The bar stores a FLAT concatenation of every searched widget's matches
/// (`matches`) plus a parallel `Vec<MatchOwner>` (`match_owners`) recording, per
/// flat index, how to reach the owning findable. `find_next` / `find_previous`
/// walk the flat index (naturally crossing widget boundaries + wrapping); each
/// presentation / replace op resolves the owner through
/// [`FindBar::with_findable_for`].
#[derive(Clone, Debug, PartialEq, Eq)]
enum MatchOwner {
    /// Resolve via `self.target.with_findable` — the single bound target. Used
    /// under [`FindScope::FocusedTarget`] (today's semantics, unchanged) AND as
    /// the [`FindScope::Page`] fallback when the arena walk finds no page
    /// findables (the arena-free `_for_test` harness / a dangling root).
    Target,
    /// Resolve via `arena.get(id).as_findable()` — a specific page widget
    /// enumerated by the [`FindScope::Page`] document-order walk.
    Widget(WidgetId),
    /// A FALLBACK page widget: it has no precise
    /// `as_findable` view, so the engine synthesized this match from the
    /// widget's ACCESSIBLE text ([`Widget::accessibility`] name/value). There is
    /// no `Findable` to resolve — presentation is the engine's own ring
    /// (recorded in [`FindBar::fallback_highlight`]); replace / scroll are no-ops
    /// (a fallback widget is not editable). Each per-occurrence match anchors an
    /// [`FindMatch::index`], which the ENGINE (its own producer) interprets.
    Fallback(WidgetId),
}

/// **The accessible text a FALLBACK widget is searched
/// over.**
///
/// Reads the widget's [`openapp_widget::Widget::accessibility`] node (the exact
/// source the a11y publisher reads) and returns its searchable text: the
/// accessible NAME (the label an AT announces), falling back to the VALUE. Both
/// are NOT concatenated — a widget whose name equals its value would otherwise
/// double-count. Returns `None` when the widget publishes no node or the text is
/// empty (so a labeled-but-blank widget contributes zero matches).
fn fallback_search_text(arena: &WidgetArena, id: WidgetId) -> Option<String> {
    let node = arena.get(id).and_then(|w| w.accessibility())?;
    let text = node.name.or(node.value).unwrap_or_default();
    (!text.is_empty()).then_some(text)
}

// ─────────────────────────────────────────────────────────────────────────
// FindBar widget
// ─────────────────────────────────────────────────────────────────────────

/// In-canvas FindBar overlay widget. One per window
/// (`Runtime`-owned); surfaced by the find chord (Cmd+F on macOS, Ctrl+F on
/// Windows and Linux).
///
/// Layout (left-to-right): search input → match counter →
/// prev/next buttons → replace input (hidden until the chevron click, or
/// Cmd+Opt+F on macOS; Ctrl+Alt is AltGr on Windows and Linux) →
/// Replace/Replace All buttons → close button.
/// Anchored to the focused window's top-right corner with a 16-px
/// margin (the in-canvas-overlay rendering pattern). Esc
/// dismisses (via [`FindBarOverlay::dismiss`] called by the runtime).
/// The bar is NOT a context menu; the in-canvas-overlay code path is
/// shared for layering, not for event semantics.
///
/// # State
///
/// The bar holds the match list from the most recent `Findable::find`
/// call so `find_next` / `find_previous` can advance the current
/// index. The list is REFRESHED on each resolving op: `set_search_query`
/// (and `find_next` / `find_previous` / `replace_all` via
/// `highlight_current`) re-resolve the live `&dyn Findable` from the
/// arena through the `FindableTarget::with_findable` indirection (a
/// crate-private trait — see this module's source) so every operation
/// reflects the target's current content.
///
/// The search query is backed by a real
/// embedded `TextField<EditHistory<openapp_text::GapBuffer>>` (`Self::search_field` /
/// `Self::search_handle`). The field is owned inline until the
/// actual `FindBar::register_children` forwards to
/// [`FindBarOverlay::overlay_register_children`], which drains it into the
/// arena under the find-bar popup scope (`insert_dyn` → `register_text_model`
/// → live `Caret`); `overlay_children` exposes it to the popup-scope tab
/// ring, and `surface_find_bar` AUTO-FOCUSES it on ⌘F. The query SSOT is the
/// embedded field's `text_signal()`, reached through the
/// `set_search_query`/`current_search_query` forwarding methods. The
/// embedded field is constructed `exclude_from_find()` so it
/// never clobbers `find_target_id`.
///
/// The *replace* input is a SECOND embedded
/// `TextField<EditHistory<openapp_text::GapBuffer>>` (`Self::replace_field` /
/// `Self::replace_handle`) — the symmetric counterpart of the search field.
/// It rides the identical embed (`exclude_from_find()` + `insert_dyn` drain in
/// `overlay_register_children` + exposed AFTER the search field in
/// `overlay_children`, so Tab cycles search → replace). The replace-text SSOT
/// is its `text_signal()`: `apply_pending_action`'s Replace-All arm reads
/// `replace_handle.text()`, so a focus-driven IME commit into the replace
/// field is the value Replace-All writes. The `replace_text:
/// Signal<String>` field is not the replace SSOT (it is a one-state field
/// nothing production-reads).
pub struct FindBar {
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    // Source handles flow only from this carrier into its embedded fields;
    // neither the payload nor its sources captures this carrier.
    labels: Signal<FindBarLabels>,
    // Resolved before child layout, shared by both unscaled editor font closures.
    typography_cascade: Rc<RefCell<openapp_style::ComputedStyle>>,
    replace_button_style: openapp_widget::SurfaceChrome,
    replace_field_style: openapp_widget::SurfaceChrome,
    search_field_style: openapp_widget::SurfaceChrome,
    panel_style: openapp_widget::SurfaceChrome,
    /// The pane's drop shadow as last PAINTED — the `elevation.floating`
    /// token of the painting theme. The theme-less damage
    /// report ([`FindBarOverlay::overlay_paint_overflow`]) reads it, so the
    /// halo it reports is exactly the halo on screen.
    pane_shadow: Cell<Shadow>,
    /// The pressable regions' pointer state (Disclosure,
    /// NavPrev, NavNext, Close, Replace, Replace all): written by the runtime
    /// through the item host [`Widget::mount`] declares, read by paint
    /// through `pseudo_state_paint::over_items` — the door every item
    /// host uses.
    region_pointer: openapp_widget::ItemPointerState<FindBarRegion>,
    target: Option<Rc<dyn FindableTarget>>,
    /// **The embedded search `TextField`, owned inline
    /// until drained into the arena.**
    ///
    /// The bespoke append-only `query: Signal<String>` field is RETIRED:
    /// the query SSOT is now this embedded `TextField<EditHistory<openapp_text::GapBuffer>>`'s
    /// bound text model, observed through [`Self::search_handle`]'s
    /// `text_signal()`. The widget is constructed `exclude_from_find()`
    /// so it never clobbers `find_target_id`, and held in this
    /// `RefCell<Option<…>>` slot until [`Self::overlay_register_children`]
    /// drains it into the per-window arena via `insert_dyn` (the `Column`
    /// register-children pattern) — which fires its `register_text_model`,
    /// allocating the live `Caret`. After the drain the slot is `None` and the
    /// field lives in the arena under the find-bar popup scope.
    ///
    /// DELIBERATELY kept a value slot (no cx-live
    /// adoption at construction) — the field must mount under the find-bar
    /// POPUP scope, which exists only at the `surface_find_bar` mount; see
    /// [`Self::overlay_register_children`].
    search_field: RefCell<Option<TextField<EditHistory<openapp_text::GapBuffer>>>>,
    /// **Handle onto the embedded search field's bound
    /// model (the query SSOT).**
    ///
    /// Captured from the builder BEFORE `.build()`, so it shares the same
    /// `Rc<RefCell<EditHistory<openapp_text::GapBuffer>>>` model, `widget_id_cell`, `caret`,
    /// and observation `Signal`s as the drained widget. `set_search_query`
    /// WRITES the model through this handle (`set_text`); `current_search_query`
    /// / `recompute_matches` / `match_counter_label` / `accessibility` READ it
    /// (`text()`); the paint body subscribes reactively via `text_signal()`.
    /// This is the SSOT behind the public `set_search_query` /
    /// `current_search_query` forwarding methods.
    search_handle: TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    /// **The drained search field's arena id.**
    ///
    /// `None` until [`Self::overlay_register_children`] mounts the field;
    /// thereafter the canonical id `surface_find_bar` reads via
    /// [`FindBarOverlay::overlay_search_field_id`] to AUTO-FOCUS the embedded
    /// search field on ⌘F, and the id `overlay_children` exposes to the
    /// popup-scope tab ring.
    search_field_id: Cell<Option<WidgetId>>,
    search_field_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// **The embedded *replace* `TextField`, owned inline
    /// until drained into the arena.**
    ///
    /// The symmetric counterpart of [`Self::search_field`] for the
    /// replacement input. A
    /// real `TextField<EditHistory<openapp_text::GapBuffer>>` constructed `exclude_from_find()`
    /// so it never registers as a Findable target, held in this
    /// `RefCell<Option<…>>` slot until [`Self::overlay_register_children`]
    /// drains it into the per-window arena via `insert_dyn` (the `Column`
    /// register-children pattern) — which fires its `register_text_model`,
    /// allocating the live `Caret` (so it has a real cursor + editing + IME).
    /// After the drain the slot is `None` and the field lives in the arena
    /// under the find-bar popup scope, joining the tab ring AFTER the search
    /// field (Tab: search → replace).
    ///
    /// DELIBERATELY kept a value slot (no cx-live
    /// adoption at construction) — same popup-scope rationale as
    /// [`Self::search_field`]; see [`Self::overlay_register_children`].
    replace_field: RefCell<Option<TextField<EditHistory<openapp_text::GapBuffer>>>>,
    /// **Handle onto the embedded replace field's bound
    /// model (the replace-text SSOT).**
    ///
    /// Captured from the builder BEFORE `.build()`, so it shares the same
    /// `Rc<RefCell<EditHistory<openapp_text::GapBuffer>>>` model + observation `Signal`s as the
    /// drained widget. [`FindBarOverlay::apply_pending_action`]'s Replace-All
    /// arm READS the replacement string through this handle (`text()`) — the
    /// SSOT that makes a focus-driven IME commit into the replace field the
    /// value Replace-All writes. The [`Self::replace_text`] Signal is NOT the
    /// replace SSOT (it is only a one-state field); the production read is here.
    replace_handle: TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    /// **The drained replace field's arena id.**
    ///
    /// `None` until [`Self::overlay_register_children`] mounts the field;
    /// thereafter [`Self::overlay_children`] exposes it to the popup-scope tab
    /// ring so `collect_focusable` admits it (Tab from the search field reaches
    /// the replace field).
    replace_field_id: Cell<Option<WidgetId>>,
    replace_field_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// Current replace text (used by Replace All).
    ///
    /// The production path consumes it via the FindBar's "Replace All"
    /// button click which routes through
    /// [`FindBarOverlay::replace_all`]. The trait
    /// method takes the replace string as a parameter directly so
    /// test fixtures can drive it without a child-TextField.
    ///
    /// A `Signal<String>`, like the rest of the FindBar's state, for one-state
    /// consistency.
    ///
    /// **Not the replace SSOT.** The replacement string is the
    /// embedded replace field's bound model, read through
    /// [`Self::replace_handle`]; `apply_pending_action`'s Replace-All arm does
    /// not read this field. It stays ONLY as a one-state field (its
    /// `Signal<String>` form is a pinned structural invariant) — it is
    /// neither paint-read nor production-read.
    #[allow(dead_code)]
    replace_text: Signal<String>,
    /// Find options (case_sensitive / whole_word / regex).
    options: Cell<FindOptions>,
    query_validation: Signal<openapp_platform::FindQueryStatus>,
    /// Cached match list — the byte ranges from the most recent
    /// `Findable::find` call. `find_next` / `find_previous` walk this
    /// vec.
    ///
    /// **One-state.** An `openapp_signals::Signal<Vec<…>>`, so the rewrite in
    /// `recompute_matches` — which drives the painted match counter
    /// (`find-bar-match-counter`) indirectly via `match_counter_label` (read by
    /// `paint`) — enqueues onto `dirty_signals` and flips
    /// `SignalRuntime::has_pending()` true. A `RefCell` rewritten through
    /// `borrow_mut` would write no Signal, and the painted counter would go
    /// stale silently.
    matches: Signal<Vec<FindMatch>>,
    /// 0-based index of the current "highlighted" match. `None` when
    /// no query / no matches.
    ///
    /// A `Signal<Option<usize>>` so `find_next` / `find_previous` /
    /// `recompute_matches` enqueue on the dirty-signals queue (the
    /// counter it drives is paint-affecting).
    current_index: Signal<Option<usize>>,
    /// Whether replace mode is currently visible. Toggled by the chevron,
    /// or Cmd+Opt+F on macOS (Ctrl+Alt is AltGr on Windows and Linux).
    ///
    /// A `Signal<bool>`, like the rest of the FindBar's state, for one-state
    /// consistency. NOTE: this
    /// field is NOT currently paint-read — no paint body reads it; today
    /// it is only written by `toggle_replace_mode` and read by tests via
    /// `replace_mode_for_test`. The Signal form is forward-looking, not
    /// because a paint body subscribes to it today.
    replace_mode: Signal<bool>,
    /// One-shot dismiss-request flag set by the
    /// Close-button branch of [`FindBarOverlay::hit_test_click`] and
    /// drained by [`FindBarOverlay::wants_dismiss`]. The runtime
    /// polls `wants_dismiss` after every `hit_test_click` and routes
    /// through `Runtime::dismiss_find_bar` to drop the boxed bar from
    /// the per-window slot when set.
    dismiss_requested: Cell<bool>,
    /// One-shot pending find/replace action requested by a button click
    /// in [`FindBarOverlay::hit_test_click`]. `hit_test_click` has no
    /// arena (the trait keeps its `-> bool` shape), so a Prev / Next /
    /// Replace-All button click cannot resolve the live target inline;
    /// it records the action here and the runtime drains it via
    /// [`FindBarOverlay::apply_pending_action`] (which it then re-routes
    /// through the arena-aware resolving op). This keeps the
    /// button-driven find path on the SAME per-call live-resolution
    /// machinery as the keyboard/dispatcher path.
    pending_action: Cell<Option<PendingFindAction>>,
    /// Query and participant revisions for the currently published matches.
    /// The dispatch tail and every navigation/replacement use the same refresh
    /// path. Targets without revisions are searched again before reuse.
    last_recomputed_query: RefCell<Option<String>>,
    last_find_inputs: RefCell<Vec<FindParticipantInput>>,
    /// **The ⌘F search reach.**
    ///
    /// Defaults to [`FindScope::Page`]: each recompute enumerates every findable
    /// widget reachable from the window root (document order) and aggregates a
    /// page-wide counter + cross-widget navigation. [`FindScope::FocusedTarget`]
    /// (opt-in) searches the single bound target only.
    /// `Cell` for interior mutability.
    scope: Cell<FindScope>,
    /// **Per-flat-match owner map, parallel to
    /// [`Self::matches`].**
    ///
    /// `match_owners[i]` records how to resolve the `&dyn Findable` that owns
    /// `matches[i]` (see [`MatchOwner`]). Rewritten in lock-step with `matches`
    /// at every `recompute_matches` chokepoint (and by
    /// `install_match_snapshot_for_test`). NOT paint-read — the painted counter
    /// reads `matches.len()` + `current_index` only — so a plain `RefCell` (not
    /// a `Signal`) is correct: no paint subscription rides this field.
    match_owners: RefCell<Vec<MatchOwner>>,
    highlighted_owner: RefCell<Option<MatchOwner>>,
    /// **The current-match FALLBACK-widget highlight
    /// target (the engine-drawn ring).**
    ///
    /// A fallback participant (a labeled widget with no precise
    /// [`openapp_widget::Widget::as_findable`] view — e.g. a `Button`) has no
    /// `Findable` to store its own highlight, so the ENGINE indicates the
    /// current match itself. When the current match's owner is
    /// [`MatchOwner::Fallback`], `highlight_current` writes that widget's id
    /// here; when the current match is a precise widget (which paints its own
    /// highlight) or there is no match, this is `None`. It is the presentation
    /// SSOT the runtime's overlay ring-paint + a scroll-into-view reveal read
    /// (surfaced through [`FindBarOverlay::fallback_highlight_id`]). `Cell` for
    /// interior mutability.
    fallback_highlight: Cell<Option<WidgetId>>,
}

/// A find/replace action deferred from a [`FindBar`] button click until
/// the runtime can supply the per-window arena. Drained by
/// [`FindBarOverlay::apply_pending_action`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PendingFindAction {
    Next,
    Previous,
    /// Replace the CURRENT match with the replace-field
    /// text, then advance to the next match (the editor "Replace & Find"
    /// behavior). Recorded by a click in the row-2 "Replace" button.
    ReplaceOne,
    ReplaceAll,
}

/// One box-and-text part ([`InkSurfaceStyle`](openapp_widget::InkSurfaceStyle))
/// split into the box its chrome paints and the text run its field / label
/// reads; no field is dropped.
fn split_part(
    part: openapp_widget::InkSurfaceStyle,
) -> (openapp_widget::SurfaceChrome, openapp_widget::LabelStyle) {
    let openapp_widget::InkSurfaceStyle {
        surface,
        color,
        font_size,
        ..
    } = part;
    (openapp_widget::SurfaceChrome::new(surface), {
        let mut v = openapp_widget::LabelStyle::new();
        v.color = color;
        v.font_size = font_size;
        v
    })
}

/// The bar's four text runs, each a
/// [`LabelStyle`](openapp_widget::LabelStyle) part (ink + type size) read by
/// its measure AND paint.
#[derive(Clone, Default)]
struct FindBarLabels {
    search: openapp_widget::LabelStyle,
    replace: openapp_widget::LabelStyle,
    counter: openapp_widget::LabelStyle,
    replace_button: openapp_widget::LabelStyle,
}

#[derive(Clone, Copy)]
enum FindBarTextPart {
    Search,
    Replace,
    Counter,
    ReplaceButton,
}

impl FindBar {
    fn part_font(&self, part: FindBarTextPart, theme: &openapp_style::ComputedStyle) -> f32 {
        let labels = self.labels.get();
        let (role, part) = match part {
            FindBarTextPart::Search => (theme.type_scale.small, &labels.search),
            FindBarTextPart::Replace => (theme.type_scale.small, &labels.replace),
            FindBarTextPart::Counter => (theme.type_scale.caption, &labels.counter),
            FindBarTextPart::ReplaceButton => (theme.type_scale.body, &labels.replace_button),
        };
        crate::typography::part_font_size(theme, role, |step| {
            part.resolve_font_size(step, &theme.type_scale)
        })
    }
    fn replace_button_widths(&self) -> (f32, f32) {
        let size = self.part_font(
            FindBarTextPart::ReplaceButton,
            &self.typography_cascade.borrow(),
        );
        let bands = self
            .replace_button_style
            .box_insets(
                openapp_geo::Insets::ZERO,
                openapp_style::Border::NONE,
                &self.typography_cascade.borrow().spacing,
            )
            .combined()
            .horizontal();
        let mut medium = self.typography_cascade.borrow().clone();
        medium.font_weight = FontWeight::Medium;
        let width =
            |label: &str| crate::typography::label_size(&medium, label, size).width + 12.0 + bands;
        (
            width(&tr!("find-bar-replace")).max(REPLACE_BTN_WIDTH),
            width(&tr!("find-bar-replace-all")).max(REPLACE_ALL_BTN_WIDTH),
        )
    }
    /// The match counter's paragraph, as `paint` draws it — the one builder
    /// the paint and [`Self::counter_paragraph_for_test`] share.
    fn counter_paragraph(
        &self,
        theme: &openapp_style::ComputedStyle,
        text: &str,
        color: openapp_paint::Color,
        direction: openapp_geo::LayoutDirection,
    ) -> openapp_text::LaidOutParagraph {
        crate::typography::paragraph(
            theme,
            direction,
            text,
            self.part_font(FindBarTextPart::Counter, theme),
            color,
        )
    }

    /// Test-support: the match counter's paragraph in a window of
    /// `direction`, built by the paint's own builder against the bar's
    /// typography cascade, in the counter's ink under the light theme — lets a
    /// witness read where each character of the painted counter stands.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn counter_paragraph_for_test(
        &self,
        direction: openapp_geo::LayoutDirection,
    ) -> openapp_text::LaidOutParagraph {
        let theme = openapp_style::Theme::light();
        let ink = openapp_style::defaults::muted_ink(&theme, openapp_style::GroundRole::Surface)
            .resolve(&theme);
        let text = self.match_counter_label();
        self.counter_paragraph(&self.typography_cascade.borrow(), &text, ink, direction)
    }

    fn counter_reserve(&self) -> f32 {
        let text = self.match_counter_label();
        let size = self.part_font(FindBarTextPart::Counter, &self.typography_cascade.borrow());
        SEARCH_FIELD_COUNTER_RESERVE.max(
            crate::typography::label_size(&self.typography_cascade.borrow(), &text, size).width
                + 28.0,
        )
    }
    fn structural_field_region(
        &self,
        direction: openapp_geo::LayoutDirection,
        bar: SpaceRect<openapp_geo::space::Local>,
        replace: bool,
    ) -> SpaceRect<openapp_geo::space::Visual> {
        let content = self.panel_content_rect(bar);
        let surface = if replace {
            compute_replace_field_rect(content, self.replace_button_widths(), self.spacing())
        } else {
            compute_search_field_rect(content, self.spacing())
        };
        let style = if replace {
            &self.replace_field_style
        } else {
            &self.search_field_style
        };
        // Surface padding is physical in the old nested layout. Pull it back
        // before the final reflection rather than reflecting asymmetric padding.
        let physical = style
            .box_insets(
                openapp_geo::Insets::ZERO,
                find_bar_border(),
                &self.typography_cascade.borrow().spacing,
            )
            .content_rect(surface);
        let leading = physical.origin.x - surface.origin.x;
        // Include the actual clamped content width: merely swapping padding
        // edges is wrong when the physical insets exhaust a narrow surface.
        let leading = if direction.is_rtl() {
            surface.size.width - physical.size.width - leading
        } else {
            leading
        };
        let mut field = SpaceRect::<openapp_geo::space::Local>::new(
            surface.origin.x + leading,
            physical.origin.y,
            physical.size.width,
            physical.size.height,
        );
        if !replace {
            field.size.width = (field.size.width - self.counter_reserve()).max(0.0);
        }
        let editor = openapp_geo::ContentInsets::new(openapp_geo::Insets {
            left: FIELD_TEXT_LEFT_INSET,
            right: self.spacing().gap,
            ..openapp_geo::Insets::ZERO
        })
        .content_rect(field);
        // w5-172: the field's LINE BOX, as `embedded_field_layout_rect`.
        let height = self
            .field_line_box(replace)
            .min(editor.size.height)
            .max(0.0);
        direction.visual(
            content,
            SpaceRect::new(
                editor.origin.x,
                editor.origin.y + (editor.size.height - height) * 0.5,
                editor.size.width,
                height,
            ),
        )
    }

    fn panel_content_rect<S>(&self, bar: SpaceRect<S>) -> SpaceRect<S> {
        self.panel_style
            .box_insets(
                openapp_geo::Insets::ZERO,
                find_bar_border(),
                &self.typography_cascade.borrow().spacing,
            )
            .content_rect(bar)
    }
    /// The bar's insets and gaps at its resolved typography cascade's spacing
    /// ramp.
    fn spacing(&self) -> FindBarMetrics {
        let mut metrics = FindBarMetrics::from_ramp(&self.typography_cascade.borrow().spacing);
        // One resolved projection, passed to every geometry helper. The field
        // line keeps the shared closed-row padding; the bar adds its existing
        // chrome reservation. Nothing is stored beside the live cascade.
        let chrome = BAR_HEIGHT - openapp_style::stock_literals::CLOSED_FIELD_ROW;
        metrics.search_row = crate::field_chrome::row_height(self.field_line_box(false)) + chrome;
        let action_font = self.part_font(
            FindBarTextPart::ReplaceButton,
            &self.typography_cascade.borrow(),
        );
        let action_line = crate::typography::line_box(
            &self.typography_cascade.borrow(),
            openapp_style::defaults::LineBoxRole::Text,
            action_font,
        );
        metrics.replace_row =
            crate::field_chrome::row_height(self.field_line_box(true).max(action_line)) + chrome;
        metrics
    }

    fn bar_rect(
        &self,
        _direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        replace: bool,
    ) -> Rect {
        self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(viewport),
                self.geometry_bounds.to_local_rect(compute_bar_rect(
                    viewport,
                    replace,
                    self.spacing(),
                )),
            ),
        )
    }
    fn search_surface_rect(&self, _direction: openapp_geo::LayoutDirection, bar: Rect) -> Rect {
        let content = self.panel_content_rect(bar);
        self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(content),
                self.geometry_bounds
                    .to_local_rect(compute_search_field_rect(content, self.spacing())),
            ),
        )
    }
    fn replace_surface_rect(&self, _direction: openapp_geo::LayoutDirection, bar: Rect) -> Rect {
        let content = self.panel_content_rect(bar);
        self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(content),
                self.geometry_bounds
                    .to_local_rect(compute_replace_field_rect(
                        content,
                        self.replace_button_widths(),
                        self.spacing(),
                    )),
            ),
        )
    }
    fn field_content_rect<S>(&self, field: SpaceRect<S>, replace: bool) -> SpaceRect<S> {
        let style = if replace {
            &self.replace_field_style
        } else {
            &self.search_field_style
        };
        style
            .box_insets(
                openapp_geo::Insets::ZERO,
                find_bar_border(),
                &self.typography_cascade.borrow().spacing,
            )
            .content_rect(field)
    }
    fn replace_text_field_rect(&self, direction: openapp_geo::LayoutDirection, bar: Rect) -> Rect {
        self.field_content_rect(self.replace_surface_rect(direction, bar), true)
    }
    fn search_text_field_rect(&self, direction: openapp_geo::LayoutDirection, bar: Rect) -> Rect {
        let mut field = self.field_content_rect(self.search_surface_rect(direction, bar), false);
        let original = field;
        field.size.width = (field.size.width - self.counter_reserve()).max(0.0);
        self.geometry_bounds
            .to_committed_visual_rect(self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(original),
                self.geometry_bounds.to_local_rect(field),
            ))
    }
    fn region_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        bar: Rect,
        region: FindBarRegion,
        replace: bool,
    ) -> Option<Rect> {
        if matches!(region, FindBarRegion::Counter) {
            let field = self.field_content_rect(self.search_surface_rect(direction, bar), false);
            let width = self.counter_reserve().min(field.size.width);
            return Some(SpaceRect::new(
                self.geometry_bounds
                    .to_committed_visual_rect(self.geometry_bounds.visual(
                        self.geometry_bounds.to_local_rect(field),
                        self.geometry_bounds.to_local_rect(SpaceRect::new(
                            field.origin.x + field.size.width - width,
                            field.origin.y,
                            width,
                            0.0,
                        )),
                    ))
                    .origin
                    .x,
                field.origin.y,
                width,
                field.size.height,
            ));
        }
        let content = self.panel_content_rect(bar);
        compute_region_rect(
            content,
            region,
            replace,
            self.replace_button_widths(),
            self.spacing(),
        )
        .map(|rect| {
            self.geometry_bounds
                .to_committed_visual_rect(self.geometry_bounds.visual(
                    self.geometry_bounds.to_local_rect(content),
                    self.geometry_bounds.to_local_rect(rect),
                ))
        })
        .and_then(|rect| rect.intersection(content))
    }
    /// The embedded field's line box: its font under the one
    /// line-height rule (role `Text`) over the bar's cascade — the height the
    /// field's paragraph paints, so its layout rect holds its line.
    fn field_line_box(&self, replace: bool) -> f32 {
        crate::typography::line_box(
            &self.typography_cascade.borrow(),
            openapp_style::defaults::LineBoxRole::Text,
            self.field_font(replace),
        )
    }

    fn field_font(&self, replace: bool) -> f32 {
        self.part_font(
            if replace {
                FindBarTextPart::Replace
            } else {
                FindBarTextPart::Search
            },
            &self.typography_cascade.borrow(),
        )
    }

    /// Build the embedded search `TextField` +
    /// capture its [`TextFieldHandle`] (the query SSOT). The field is
    /// `exclude_from_find()` so it never registers as a
    /// Findable target and cannot clobber `find_target_id` when ⌘F
    /// auto-focuses it. The handle is captured BEFORE `.build()` so it shares
    /// the same model / observation Signals as the built widget. Returned as
    /// `(field, handle)` so the constructors seed both fields atomically.
    fn build_search_field(
        labels: Signal<FindBarLabels>,
        cascade: Rc<RefCell<openapp_style::ComputedStyle>>,
    ) -> (
        TextField<EditHistory<openapp_text::GapBuffer>>,
        TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    ) {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .exclude_from_find()
            .chromeless()
            .padding(openapp_geo::Insets::ZERO)
            // w5-172: the empty state is the FIELD's placeholder (p5i18n-15
            // C8a's "Find", read live), shaped in the field's own line box.
            .placeholder(openapp_widget::MaybeSignal::computed(|| {
                tr!("find-bar-placeholder").into_owned()
            }))
            // Card `w3-21`: the `search` text part's ink — a DECLARATION the
            // field resolves at its own node; unset, the field pack's stock
            // ink (`on_background`, the role its base slot declares).
            .color(openapp_widget::MaybeSignal::computed({
                let labels = labels.clone();
                move || {
                    labels.get().search.color.as_ref().map_or(
                        openapp_style::ThemeColor::from(openapp_style::ColorRole::OnBackground),
                        openapp_widget::MaybeSignal::get,
                    )
                }
            }))
            .font_size(openapp_widget::MaybeSignal::computed(move || {
                let labels = labels.get();
                let cascade = cascade.borrow();
                let inherited = crate::typography::type_step(&cascade, cascade.type_scale.small);
                crate::typography::positive_or(
                    labels
                        .search
                        .resolve_font_size(inherited, &cascade.type_scale),
                    inherited,
                )
            }));
        let handle = builder.handle();
        (builder.build(), handle)
    }

    /// Build the embedded *replace* `TextField` +
    /// capture its [`TextFieldHandle`] (the replace-text SSOT). Identical embed
    /// shape to [`Self::build_search_field`]: `exclude_from_find()`
    /// so it never registers as a Findable target, and the handle
    /// captured BEFORE `.build()` so it shares the same model / observation
    /// Signals as the built widget.
    fn build_replace_field(
        labels: Signal<FindBarLabels>,
        cascade: Rc<RefCell<openapp_style::ComputedStyle>>,
    ) -> (
        TextField<EditHistory<openapp_text::GapBuffer>>,
        TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    ) {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .exclude_from_find()
            .chromeless()
            .padding(openapp_geo::Insets::ZERO)
            // w5-172: the empty state is the FIELD's placeholder ("Replace with",
            // read live), shaped in the field's own line box.
            .placeholder(openapp_widget::MaybeSignal::computed(|| {
                tr!("find-bar-replace-with").into_owned()
            }))
            // Card `w3-21`: the `replace` text part's ink — a DECLARATION the
            // field resolves at its own node; unset, the field pack's stock
            // ink (`on_background`, the role its base slot declares).
            .color(openapp_widget::MaybeSignal::computed({
                let labels = labels.clone();
                move || {
                    labels.get().replace.color.as_ref().map_or(
                        openapp_style::ThemeColor::from(openapp_style::ColorRole::OnBackground),
                        openapp_widget::MaybeSignal::get,
                    )
                }
            }))
            .font_size(openapp_widget::MaybeSignal::computed(move || {
                let labels = labels.get();
                let cascade = cascade.borrow();
                let inherited = crate::typography::type_step(&cascade, cascade.type_scale.small);
                crate::typography::positive_or(
                    labels
                        .replace
                        .resolve_font_size(inherited, &cascade.type_scale),
                    inherited,
                )
            }));
        let handle = builder.handle();
        (builder.build(), handle)
    }

    /// The bar owns its embedded chromeless fields' surfaces. Observe each
    /// actual child's canonical source, including query-to-replace transfers
    /// which do not change the parent's FOCUS_WITHIN bit. Unmounted explicit
    /// fixtures have no focused child; never borrow the bar's own focus bits.
    fn paint_field_focus(&self, ctx: &mut PaintCtx<'_>, rect: Rect, replace: bool) {
        let source = if replace {
            &self.replace_field_states
        } else {
            &self.search_field_states
        };
        let bits = source.get().unwrap_or(0);
        let focus = crate::pseudo_state_paint::text_family_focus(
            crate::pseudo_state_paint::PseudoStateRead::from_bits(bits),
            ctx.app_theme(),
        );
        let surface = if replace {
            &self.replace_field_style
        } else {
            &self.search_field_style
        };
        surface.paint_outline(
            ctx,
            rect,
            rect.capsule_radius(),
            focus.ring.inside(),
            Insets::ZERO,
        );
    }

    fn with_embedded_field<R>(
        &self,
        arena: &WidgetArena,
        replace: bool,
        f: impl FnOnce(&TextField<EditHistory<openapp_text::GapBuffer>>) -> R,
    ) -> Option<R> {
        let id = if replace {
            self.replace_field_id.get()
        } else {
            self.search_field_id.get()
        };
        if let Some(id) = id {
            let widget = arena.get(id)?;
            let field = (widget as &dyn std::any::Any)
                .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()?;
            Some(f(field))
        } else {
            let slot = if replace {
                &self.replace_field
            } else {
                &self.search_field
            };
            slot.borrow().as_ref().map(f)
        }
    }

    /// Caret phase is owned by the registered editor, as for a normal field.
    fn field_caret_visible(&self, ctx: &PaintCtx<'_>, replace: bool) -> bool {
        let id = if replace {
            self.replace_field_id.get()
        } else {
            self.search_field_id.get()
        };
        id.and_then(|id| {
            ctx.arena
                .caret_view_for(id, |caret| caret.visible_signal().get())
        })
        .unwrap_or(false)
    }

    fn search_field_has_focus(&self, ctx: &PaintCtx<'_>) -> bool {
        let Some(id) = self.search_field_id.get() else {
            return false;
        };
        crate::pseudo_state_paint::read_pseudo_state_id(ctx, id).focused()
    }

    /// **Does the embedded *replace* field hold focus?**
    ///
    /// The symmetric counterpart of [`Self::search_field_has_focus`] for the
    /// row-2 replace field: reads the production `pseudo::FOCUS` bit on the
    /// drained replace field's arena node (keyed on `replace_field_id`). Gates
    /// the row-2 focus ring + visible caret. Returns `false` before the field
    /// is mounted (`replace_field_id == None`) or when the bit is clear.
    fn replace_field_has_focus(&self, ctx: &PaintCtx<'_>) -> bool {
        let Some(id) = self.replace_field_id.get() else {
            return false;
        };
        crate::pseudo_state_paint::read_pseudo_state_id(ctx, id).focused()
    }

    fn new(target: Rc<dyn FindableTarget>) -> Self {
        // api-h3 W: detached find-bar surfaces read this probe before mount.
        openapp_widget::__private::register_widget_probes::<Self>();
        let labels = Signal::new_shared_payload(FindBarLabels::default());
        let typography_cascade =
            Rc::new(RefCell::new(openapp_style::ComputedStyle::root_default()));
        let (search_field, search_handle) =
            Self::build_search_field(labels.clone(), typography_cascade.clone());
        let (replace_field, replace_handle) =
            Self::build_replace_field(labels.clone(), typography_cascade.clone());
        Self {
            geometry_bounds: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            labels,
            typography_cascade,
            panel_style: openapp_widget::SurfaceChrome::default(),
            pane_shadow: Cell::new(openapp_style::ElevationScale::baseline().floating),
            region_pointer: openapp_widget::ItemPointerState::new(),
            search_field_style: openapp_widget::SurfaceChrome::default(),
            replace_field_style: openapp_widget::SurfaceChrome::default(),
            replace_button_style: openapp_widget::SurfaceChrome::default(),

            target: Some(target),
            search_field: RefCell::new(Some(search_field)),
            search_handle,
            search_field_id: Cell::new(None),
            search_field_states: openapp_widget::MountBound::new(),
            replace_field: RefCell::new(Some(replace_field)),
            replace_handle,
            replace_field_id: Cell::new(None),
            replace_field_states: openapp_widget::MountBound::new(),
            replace_text: Signal::new(String::new()),
            options: Cell::new(FindOptions::default()),
            query_validation: Signal::new(openapp_platform::FindQueryStatus::Unavailable),
            matches: Signal::new(Vec::new()),
            current_index: Signal::new(None),
            replace_mode: Signal::new(false),
            dismiss_requested: Cell::new(false),
            pending_action: Cell::new(None),
            last_recomputed_query: RefCell::new(None),
            last_find_inputs: RefCell::new(Vec::new()),
            scope: Cell::new(FindScope::default()),
            match_owners: RefCell::new(Vec::new()),
            highlighted_owner: RefCell::new(None),
            fallback_highlight: Cell::new(None),
        }
    }

    fn new_no_target() -> Self {
        // api-h3 W: detached find-bar surfaces read this probe before mount.
        openapp_widget::__private::register_widget_probes::<Self>();
        let labels = Signal::new_shared_payload(FindBarLabels::default());
        let typography_cascade =
            Rc::new(RefCell::new(openapp_style::ComputedStyle::root_default()));
        let (search_field, search_handle) =
            Self::build_search_field(labels.clone(), typography_cascade.clone());
        let (replace_field, replace_handle) =
            Self::build_replace_field(labels.clone(), typography_cascade.clone());
        Self {
            geometry_bounds: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            labels,
            typography_cascade,
            panel_style: openapp_widget::SurfaceChrome::default(),
            pane_shadow: Cell::new(openapp_style::ElevationScale::baseline().floating),
            region_pointer: openapp_widget::ItemPointerState::new(),
            search_field_style: openapp_widget::SurfaceChrome::default(),
            replace_field_style: openapp_widget::SurfaceChrome::default(),
            replace_button_style: openapp_widget::SurfaceChrome::default(),

            target: None,
            search_field: RefCell::new(Some(search_field)),
            search_handle,
            search_field_id: Cell::new(None),
            search_field_states: openapp_widget::MountBound::new(),
            replace_field: RefCell::new(Some(replace_field)),
            replace_handle,
            replace_field_id: Cell::new(None),
            replace_field_states: openapp_widget::MountBound::new(),
            replace_text: Signal::new(String::new()),
            options: Cell::new(FindOptions::default()),
            query_validation: Signal::new(openapp_platform::FindQueryStatus::Unavailable),
            matches: Signal::new(Vec::new()),
            current_index: Signal::new(None),
            replace_mode: Signal::new(false),
            dismiss_requested: Cell::new(false),
            pending_action: Cell::new(None),
            last_recomputed_query: RefCell::new(None),
            last_find_inputs: RefCell::new(Vec::new()),
            scope: Cell::new(FindScope::default()),
            match_owners: RefCell::new(Vec::new()),
            highlighted_owner: RefCell::new(None),
            fallback_highlight: Cell::new(None),
        }
    }

    /// Test-support: install a snapshot of matches directly. Used by
    /// inline tests + integration tests that don't drive the
    /// registry resolution.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn install_match_snapshot_for_test(&self, matches: Vec<core::ops::Range<usize>>) {
        let count = matches.len();
        // findable-v2: wrap the raw ranges as opaque FindMatch anchors (test
        // shim: these snapshots stand in for a text widget's find() output).
        self.matches
            .set(matches.into_iter().map(FindMatch::bytes).collect());
        // findable-v2 Card C3: keep the owner map parallel to `matches`. A
        // snapshot has no page identity → all matches resolve through the bound
        // target (owner `Target`), the single-target semantics these snapshots
        // model.
        *self.match_owners.borrow_mut() = vec![MatchOwner::Target; count];
        if count == 0 {
            self.current_index.set(None);
        } else {
            self.current_index.set(Some(0));
        }
    }

    /// __test-support: set the ⌘F search scope.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_find_scope_for_test(&self, scope: FindScope) {
        self.scope.set(scope);
    }

    /// __test-support: read the ⌘F search scope.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn find_scope_for_test(&self) -> FindScope {
        self.scope.get()
    }

    /// Test-support: install a target directly. Used by inline tests
    /// that need to drive find/replace against a specific
    /// `Box<dyn Findable>` without going through the registry.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn install_target_for_test<T: Findable + 'static>(&mut self, target: Rc<T>) {
        struct DirectTarget<T: Findable + 'static> {
            inner: Rc<T>,
        }
        impl<T: Findable + 'static> FindableTarget for DirectTarget<T> {
            fn with_findable(
                &self,
                _arena: &WidgetArena,
                f: &mut dyn FnMut(&dyn Findable),
            ) -> bool {
                // Direct test shim: the target is held inline, so the
                // arena is ignored (the live-resolution path is the
                // `LiveFindableTarget` impl).
                f(&*self.inner);
                true
            }
            fn anchor_widget_id(&self) -> Option<WidgetId> {
                // The inline shim has no arena identity — Page-scope resolution
                // falls back to `with_findable` (owner `Target`).
                None
            }
        }
        self.target = Some(Rc::new(DirectTarget { inner: target }));
    }

    /// Test-support: read the current options.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn options_for_test(&self) -> FindOptions {
        self.options.get()
    }

    /// Test-support: set the options + re-run find. Supplies an empty
    /// arena (the `DirectTarget` test shim ignores it).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_options_for_test(&self, opts: FindOptions) {
        self.options.set(opts);
        self.recompute_matches(&WidgetArena::new());
    }

    /// Test-support: read the current search query.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn query_for_test(&self) -> String {
        // D1 (p6-7-20): the query SSOT is the embedded search field's bound
        // model, read through its handle.
        self.search_handle.text().with(str::to_owned)
    }

    /// __test-support: write the replacement text (the
    /// replace SSOT — the embedded replace field's bound model, written
    /// through its handle). The ReplaceOne / ReplaceAll paths read this same
    /// `replace_handle.text()`, so this is the value those ops write. Lets a
    /// witness seed the replacement string without driving a focus-then-type
    /// sequence into the embedded field.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_replace_text_for_test(&self, with: &str) {
        self.replace_handle.set_text(with);
    }

    // ── Inherent arena-free test shims ──────────────────────────────
    //
    // The ~18 bare-bar tests drive find/replace against a `DirectTarget`
    // (installed via `install_target_for_test`) or a snapshot, neither
    // of which consults the arena. These shims supply an empty
    // `WidgetArena` so those tests do not each spell out an arena. The
    // live-arena production path is `FindBarOverlay::*` (arena-aware) +
    // `Runtime::find_bar_view`.

    /// Test-support: set the search query (empty arena — `DirectTarget`
    /// / snapshot paths ignore it).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn set_search_query_for_test(&mut self, q: &str) {
        self.set_search_query(&WidgetArena::new(), q)
    }

    /// Test-support: advance to the next match (empty arena).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn find_next_for_test(&mut self) {
        self.find_next(&WidgetArena::new())
    }

    /// Test-support: step to the previous match (empty arena).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn find_previous_for_test(&mut self) {
        self.find_previous(&WidgetArena::new())
    }

    /// Test-support: Replace All (empty arena).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn replace_all_for_test(&mut self, find: &str, with: &str) -> usize {
        self.replace_all(&WidgetArena::new(), find, with)
    }

    /// Test-support: dismiss the bar (empty arena).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn dismiss_for_test(&mut self) {
        self.dismiss(&WidgetArena::new())
    }

    /// Test-support: read the current replace mode visibility.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn replace_mode_for_test(&self) -> bool {
        self.replace_mode.peek()
    }

    /// Re-run the find engine with the current query + options and refresh the
    /// aggregate state. Under [`FindScope::Page`] (default) this enumerates
    /// every findable widget reachable from the window root (document order) and
    /// concatenates their matches into `matches` + the parallel `match_owners`;
    /// under [`FindScope::FocusedTarget`] it searches the single bound target
    /// (the pre-C3 path). Sets `current_index` to the start anchor
    /// ([`Self::compute_start_anchor`]) when there are matches, `None`
    /// otherwise, then highlights the anchor match on its owner.
    fn recompute_matches(&self, arena: &WidgetArena) {
        let query = self.current_search_query();
        let inputs = self.find_inputs(arena);
        let (matches, owners) = self.enumerate_matches(arena, &query, self.options.get());
        self.publish_matches(arena, query, inputs, matches, owners, None);
    }

    fn publish_matches(
        &self,
        arena: &WidgetArena,
        query: String,
        inputs: Vec<(MatchOwner, Option<u64>, Option<String>)>,
        matches: Vec<FindMatch>,
        owners: Vec<MatchOwner>,
        kept: Option<usize>,
    ) {
        self.update_query_validation(arena, &query);
        self.clear_current_highlight(arena);
        *self.last_recomputed_query.borrow_mut() = Some(query);
        *self.last_find_inputs.borrow_mut() = inputs;
        let count = matches.len();
        // Start anchor: `find_target_id`'s widget's first match if it is a page
        // findable with matches, else the page's first match (index 0).
        let anchor = self.compute_start_anchor(&owners);
        self.matches.set(matches);
        *self.match_owners.borrow_mut() = owners;
        if count == 0 {
            self.current_index.set(None);
        } else {
            self.current_index.set(Some(kept.unwrap_or(anchor)));
        }
        // Highlight the anchor match on its owner.
        self.show_highlight(arena);
        if kept.is_none() {
            self.scroll_current_into_view(arena);
        }
    }

    /// **Enumerate the page's matches, flattened.**
    ///
    /// Returns `(flat_matches, owners)` — `matches[i]` is owned by `owners[i]`.
    /// Under [`FindScope::FocusedTarget`] (and the [`FindScope::Page`] fallback
    /// when the document walk yields nothing — the arena-free `_for_test`
    /// harness / a dangling root) this is exactly today's single bound target,
    /// so every owner is [`MatchOwner::Target`]. Under [`FindScope::Page`] with
    /// a live document tree it walks the window root in document order and
    /// aggregates each findable widget's matches, tagging each with
    /// [`MatchOwner::Widget`].
    fn enumerate_matches(
        &self,
        arena: &WidgetArena,
        query: &str,
        opts: FindOptions,
    ) -> (Vec<FindMatch>, Vec<MatchOwner>) {
        if query.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let mut matches = Vec::new();
        let mut owners = Vec::new();
        for owner in self.search_owners(arena) {
            let found = if let MatchOwner::Fallback(id) = owner {
                fallback_search_text(arena, id)
                    .map(|text| {
                        crate::findable_impls::find_in(&text, query, opts)
                            .iter()
                            .enumerate()
                            .map(|(i, _)| FindMatch::index(i))
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                let mut found = Vec::new();
                self.with_findable_for(arena, &owner, &mut |f| found = f.find(query, opts));
                found
            };
            for m in found {
                matches.push(m);
                owners.push(owner.clone());
            }
        }
        (matches, owners)
    }

    fn update_query_validation(&self, arena: &WidgetArena, query: &str) {
        use openapp_platform::FindQueryStatus as Status;
        if query.is_empty() {
            self.query_validation.set_if_changed(Status::Empty);
            return;
        }
        let mut result = None;
        for owner in self.search_owners(arena) {
            let mut status = Status::Unavailable;
            if matches!(owner, MatchOwner::Fallback(_)) {
                status = crate::prepared_find_query::query_status(query, self.options.get());
            } else {
                self.with_findable_for(arena, &owner, &mut |provider| {
                    status = provider.query_status(query, self.options.get())
                });
            }
            if status == Status::Unavailable || result.as_ref().is_some_and(|old| old != &status) {
                result = Some(Status::Unavailable);
                break;
            }
            result = Some(status);
        }
        self.query_validation
            .set_if_changed(result.unwrap_or(Status::Unavailable));
    }

    // One participant policy for revision snapshots, searching and mutation owners.
    fn search_owners(&self, arena: &WidgetArena) -> Vec<MatchOwner> {
        if self.target.as_ref().is_some_and(|t| !t.belongs_to(arena)) {
            return Vec::new();
        }
        if self.scope.get().is_page_wide() {
            let participants = arena.find_participants_in_document_order();
            if !participants.is_empty() {
                return participants
                    .into_iter()
                    .map(|(id, precise)| {
                        if precise {
                            MatchOwner::Widget(id)
                        } else {
                            MatchOwner::Fallback(id)
                        }
                    })
                    .collect();
            }
        }
        let Some(target) = &self.target else {
            return Vec::new();
        };
        if target.anchor_widget_id().is_some_and(|id| {
            arena.get(id).map(|w| w.find_participation()) == Some(FindParticipation::Excluded)
        }) {
            return Vec::new();
        }
        vec![MatchOwner::Target]
    }

    fn find_inputs(&self, arena: &WidgetArena) -> Vec<(MatchOwner, Option<u64>, Option<String>)> {
        self.search_owners(arena)
            .into_iter()
            .map(|owner| {
                let mut revision = None;
                let text = if let MatchOwner::Fallback(id) = owner {
                    fallback_search_text(arena, id)
                } else {
                    self.with_findable_for(arena, &owner, &mut |f| revision = f.find_revision());
                    None
                };
                (owner, revision, text)
            })
            .collect()
    }

    fn refresh_matches(&self, arena: &WidgetArena) -> bool {
        let query = self.current_search_query();
        self.update_query_validation(arena, &query);
        let inputs = self.find_inputs(arena);
        let query_same = self.last_recomputed_query.borrow().as_ref() == Some(&query);
        let known = inputs.iter().all(|(owner, revision, _)| {
            matches!(owner, MatchOwner::Fallback(_)) || revision.is_some()
        });
        if query_same && known && *self.last_find_inputs.borrow() == inputs {
            return false;
        }
        let (matches, owners) = self.enumerate_matches(arena, &query, self.options.get());
        if query_same && matches == self.matches.peek() && owners == *self.match_owners.borrow() {
            *self.last_find_inputs.borrow_mut() = inputs;
            return false;
        }
        // Over a text that was edited the bar stays at the current match and
        // scrolls nowhere: the user is where they are typing.
        let kept = query_same.then(|| self.kept(&matches, &owners)).flatten();
        self.publish_matches(arena, query, inputs, matches, owners, kept);
        true
    }

    /// Where the current match is among the `matches` found after an edit: the
    /// matches before the edit are where they were, and those after it moved
    /// together. When the edit took the current match itself, the next one. In a
    /// list, whose matches are rows and not places in a text, only the same row.
    fn kept(&self, matches: &[FindMatch], owners: &[MatchOwner]) -> Option<usize> {
        fn of<'a>(
            owners: &[MatchOwner],
            matches: &'a [FindMatch],
            owner: &MatchOwner,
        ) -> (usize, &'a [FindMatch]) {
            let own = |at: &MatchOwner| at == owner;
            let from = owners.iter().position(own).unwrap_or(0);
            let count = owners[from..].iter().take_while(|at| own(at)).count();
            (from, &matches[from..from + count])
        }
        let current = self.current_index.peek()?;
        let old_owners = self.match_owners.borrow();
        let owner = old_owners.get(current)?;
        let (to, new) = of(owners, matches, owner);
        let last = new.len().checked_sub(1)?;
        let old = self.matches.peek();
        let (from, old) = of(&old_owners, &old, owner);
        let at = current.checked_sub(from)?;
        let before = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        if at < before {
            return Some(to + at);
        }
        if old[at].byte_range().is_none() {
            return Some(to + new.iter().position(|found| *found == old[at])?);
        }
        let behind = &old[at..];
        let moved = new.len().checked_sub(behind.len()).filter(|moved| {
            let start = |found: &FindMatch| Some(found.byte_range()?.start);
            let by = |(old, new)| Some(start(new)?.wrapping_sub(start(old)?));
            let mut by = behind.iter().zip(&new[*moved..]).map(by);
            let first = by.next().flatten();
            *moved >= before && first.is_some() && by.all(|by| by == first)
        });
        Some(to + moved.unwrap_or(before.min(last)))
    }

    /// **The start-anchor flat index.**
    ///
    /// The first flat match owned by `find_target_id`'s widget
    /// (`self.target.anchor_widget_id()`) if it is a page findable with matches;
    /// otherwise the page's first match (index 0). Under FocusedTarget / the
    /// fallback (owners all `Target`), the `Widget` lookup finds nothing and
    /// this returns 0 — byte-identical to today's "land on the first match".
    fn compute_start_anchor(&self, owners: &[MatchOwner]) -> usize {
        if let Some(anchor_id) = self.target.as_ref().and_then(|t| t.anchor_widget_id()) {
            if let Some(i) = owners
                .iter()
                .position(|o| matches!(o, MatchOwner::Widget(id) if *id == anchor_id))
            {
                return i;
            }
        }
        0
    }

    /// **Resolve `f` against the `&dyn Findable` for one
    /// match `owner`.**
    ///
    /// `Target` → `self.target.with_findable` (today's path — arena-live
    /// `LiveFindableTarget` or the inline `DirectTarget` test shim);
    /// `Widget(id)` → `arena.get(id).as_findable()`. Returns `true` if `f` ran.
    fn with_findable_for(
        &self,
        arena: &WidgetArena,
        owner: &MatchOwner,
        f: &mut dyn FnMut(&dyn Findable),
    ) -> bool {
        if self
            .target
            .as_ref()
            .is_some_and(|target| !target.belongs_to(arena))
        {
            return false;
        }
        match owner {
            MatchOwner::Target => match &self.target {
                Some(t) => t.with_findable(arena, f),
                None => false,
            },
            MatchOwner::Widget(id) => match arena
                .get(*id)
                .filter(|w| w.find_participation() != FindParticipation::Excluded)
                .and_then(|w| w.as_findable())
            {
                Some(fd) => {
                    f(fd);
                    true
                }
                None => false,
            },
            // findable-v2 Card C4: a fallback widget has no `Findable`. The
            // engine draws its highlight itself (see `highlight_current` /
            // `fallback_highlight`); there is nothing to resolve `f` against, so
            // the clear / highlight / replace loops treat it as a no-op.
            MatchOwner::Fallback(_) => false,
        }
    }

    // Retire the previous highlight even when its owner no longer has matches
    // or has opted out of searching. Cleanup does not grant mutation eligibility.
    fn clear_current_highlight(&self, arena: &WidgetArena) {
        let previous = self.highlighted_owner.borrow_mut().take();
        self.fallback_highlight.set(None);
        if self
            .target
            .as_ref()
            .is_some_and(|target| !target.belongs_to(arena))
        {
            return;
        }
        let id = match previous {
            Some(MatchOwner::Widget(id)) => Some(id),
            Some(MatchOwner::Target) => {
                let Some(target) = &self.target else {
                    return;
                };
                if let Some(id) = target.anchor_widget_id() {
                    Some(id)
                } else {
                    target.with_findable(arena, &mut |f| f.clear_find_highlights());
                    None
                }
            }
            _ => None,
        };
        if let Some(findable) = id
            .and_then(|id| arena.get(id))
            .and_then(|widget| widget.as_findable())
        {
            findable.clear_find_highlights();
        }
    }

    /// Retire the previous owner, then highlight and scroll to the new current
    /// match. Target, page and fallback search share this single lifecycle.
    fn highlight_current(&self, arena: &WidgetArena) {
        self.show_highlight(arena);
        self.scroll_current_into_view(arena);
    }

    fn show_highlight(&self, arena: &WidgetArena) {
        let cur = self.current_index.peek();
        let owners = self.match_owners.borrow();
        let cur_owner = cur.and_then(|idx| owners.get(idx).cloned());
        drop(owners);
        // The same owner can update its match idempotently. Clearing it first
        // creates false paint debt even when navigation wraps to the same match.
        if *self.highlighted_owner.borrow() != cur_owner {
            self.clear_current_highlight(arena);
        }
        *self.highlighted_owner.borrow_mut() = cur_owner.clone();
        // findable-v2 Card C4 — the current match's owner determines the ENGINE
        // ring: a `Fallback` owner has no `Findable`, so record its widget id as
        // the engine highlight target; any other owner (precise `Widget` /
        // `Target`) paints its own highlight, so clear the engine ring.
        match &cur_owner {
            Some(MatchOwner::Fallback(id)) => self.fallback_highlight.set(Some(*id)),
            _ => self.fallback_highlight.set(None),
        }
        // Highlight the current match on its owner (precise / target path).
        if let (Some(idx), Some(owner)) = (cur, cur_owner) {
            let m = self.matches.peek().get(idx).cloned();
            if let Some(m) = m {
                self.with_findable_for(arena, &owner, &mut |f: &dyn Findable| {
                    f.highlight_match(m.clone());
                });
            }
        }
    }

    fn scroll_current_into_view(&self, arena: &WidgetArena) {
        let Some(index) = self.current_index.peek() else {
            return;
        };
        let Some(owner) = self.match_owners.borrow().get(index).cloned() else {
            return;
        };
        let Some(anchor) = self.matches.peek().get(index).cloned() else {
            return;
        };
        self.with_findable_for(arena, &owner, &mut |findable| {
            findable.scroll_to(anchor.clone());
        });
    }

    /// **The owner to run a Replace / Replace-All against.**
    ///
    /// Replace stays scoped to the CURRENT match's widget (there is no
    /// page-wide replace-all). Under FocusedTarget → `Target` (today's path).
    /// Under Page → the current match's owner if one exists, else the anchor
    /// widget (`find_target_id`'s field) when it is a live page findable, else
    /// the bound `Target` (arena-free harness / dangling).
    fn replace_owner(&self, arena: &WidgetArena) -> Option<MatchOwner> {
        if self
            .target
            .as_ref()
            .is_some_and(|target| !target.belongs_to(arena))
        {
            return None;
        }
        // `FindScope::FocusedTarget` → the bound target (today's path).
        if !self.scope.get().is_page_wide() {
            self.target.as_ref().map(|_| MatchOwner::Target)
        } else {
            // `FindScope::Page` (default): replace the CURRENT match's widget.
            if let Some(idx) = self.current_index.peek() {
                if let Some(o) = self.match_owners.borrow().get(idx).cloned() {
                    return Some(o);
                }
            }
            if let Some(id) = self.target.as_ref().and_then(|t| t.anchor_widget_id()) {
                if arena.get(id).and_then(|w| w.as_findable()).is_some() {
                    return Some(MatchOwner::Widget(id));
                }
            }
            self.target.as_ref().map(|_| MatchOwner::Target)
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// P1.10.9 / SA52: in-canvas overlay anchoring constants
// ─────────────────────────────────────────────────────────────────────────

/// The bar's wished width in logical pixels; a narrower window gives it less
/// ([`compute_bar_rect`]). The match counter sits INSIDE the search field, so
/// the field needs the extra room; a wider bar also breathes like a native
/// find bar instead of reading cramped.
const BAR_WIDTH: f32 = 400.0;
/// Single-row (find-mode) bar height in logical pixels. Every find-mode
/// geometry and the row-1 layout read it; the
/// replace-mode two-row height is `compute_bar_height(replace_mode)` below.
const BAR_HEIGHT: f32 = 36.0;
/// Height of the SECOND (replace) row added when replace mode is open; row 2
/// paints inside it, against the taller bar rect.
const REPLACE_ROW_HEIGHT: f32 = 36.0;
/// The bar's height as a function of replace mode: a single row (find mode,
/// `== BAR_HEIGHT`) or two rows (replace mode, row 2 inside the extra
/// `REPLACE_ROW_HEIGHT` band).
/// LayoutDirection a [`draw_chevron`] points: the apex side.
#[derive(Clone, Copy)]
enum ChevronDir {
    Up,
    Down,
    Right,
    Left,
}

/// **draw a crisp chevron from two rounded-rect arms.**
/// The unicode arrowheads / triangles have asymmetric em-box metrics (so a glyph
/// pair renders visibly staggered, and ▶ even rasterizes as the play-button
/// emoji), whereas composed strokes center exactly + give the whole bar ONE
/// chevron language (disclosure ›/⌄ + nav ^/v) matching the blessed mockup.
/// Pure decoration: `translate`/`rotate`/`fill_rrect` here record as
/// `MockPainter::Other`, so this is judged by frame-dump, never a glyph witness.
fn draw_chevron(
    painter: &mut dyn openapp_paint::Painter,
    cx: f32,
    cy: f32,
    dir: ChevronDir,
    half: f32,
    color: Color,
) {
    // `half` = the chevron's half-extent along its long axis; the short
    // (apex-depth) axis is ~0.6× that, giving the familiar chevron proportions.
    let depth = half * 0.6;
    let thick = (half * 0.36).max(1.6);
    // Round 8b — LAYER-COMPOSITE the two arms: the glyph colors are
    // translucent (dimmed theme fg), and painting two overlapping
    // translucent arms directly double-composites the apex overlap into a
    // DARK KNOT (the "pixelated" look at the joins). Draw the arms OPAQUE
    // inside a `push_layer(alpha)` group so the translucency applies to the
    // finished glyph ONCE — clean joins, smooth AA edges.
    let layer_alpha = color.a() as f32 / 255.0;
    let opaque = color.with_alpha(0xFF);
    painter.push_layer(layer_alpha);
    // apex point + the two base endpoints, per direction.
    let (apex, bases): ((f32, f32), [(f32, f32); 2]) = match dir {
        ChevronDir::Up => (
            (cx, cy - depth),
            [(cx - half, cy + depth), (cx + half, cy + depth)],
        ),
        ChevronDir::Down => (
            (cx, cy + depth),
            [(cx - half, cy - depth), (cx + half, cy - depth)],
        ),
        ChevronDir::Right => (
            (cx + depth, cy),
            [(cx - depth, cy - half), (cx - depth, cy + half)],
        ),
        ChevronDir::Left => (
            (cx - depth, cy),
            [(cx + depth, cy - half), (cx + depth, cy + half)],
        ),
    };
    for base in bases {
        let dx = apex.0 - base.0;
        let dy = apex.1 - base.1;
        let len = (dx * dx + dy * dy).sqrt();
        let angle = dy.atan2(dx);
        painter.save();
        painter.translate(base.0, base.1);
        painter.rotate(angle);
        painter.fill_rrect(
            Rect {
                origin: Point::new(0.0, -thick * 0.5),
                // Extend each arm slightly past the apex so the two arms overlap
                // at the join (no gap / notch at the chevron point).
                size: Size {
                    width: len + thick * 0.5,
                    height: thick,
                },
            },
            thick * 0.5,
            &Paint::Solid(opaque),
        );
        painter.restore();
    }
    painter.pop_layer();
}

/// **Icon-set leading glyph** — draws an [`openapp_icons::OpenIcon`] tinted
/// `color`, centered at `(cx, cy)` in a `size`-square box, via the
/// rasterize → `draw_image` idiom (`SegmentedControl`/`Button::icon`). The
/// find bar's field leading icons (search magnifier, replace swap) come
/// from the shared set so app toolbars and framework chrome draw ONE glyph
/// vocabulary.
fn draw_set_icon(
    painter: &mut dyn openapp_paint::Painter,
    scale_factor: f32,
    cx: f32,
    cy: f32,
    size: f32,
    glyph: openapp_icons::OpenIcon,
    color: Color,
) {
    // The shared, parse-once resource (one per glyph per thread, one raster
    // cache for every consumer), coloured by the find bar's OWN chrome ink —
    // the top rung of the icon colour ladder. Building `owned_icon(g)` here
    // re-parsed the SVG on every paint.
    let icon = openapp_icons::shared_icon(glyph);
    let ink = openapp_paint::IconInk::inherited(color).with_own(Some(color));
    if let Some(image) = icon.rasterized_image_or_tinted(size, size, scale_factor, ink) {
        painter.draw_image(
            &image,
            Rect {
                origin: Point::new(cx - size * 0.5, cy - size * 0.5),
                size: Size {
                    width: size,
                    height: size,
                },
            },
        );
    }
}

fn compute_bar_height(replace_mode: bool, sp: FindBarMetrics) -> f32 {
    if replace_mode {
        sp.search_row + sp.replace_row
    } else {
        sp.search_row
    }
}
/// Margin from top + right edges of the viewport.
// Card `padding-defaults`: the retired `MARGIN` (12) is a `FindBarMetrics` field.
/// Inter-element padding within the bar.
// Card `padding-defaults`: the retired `BAR_PAD` (4) is a `FindBarMetrics` field.
/// Search-field SUB-rect insets (the box the focus
/// ring bounds). Left inset from the pill edge; vertical inset top + bottom so
/// the box sits inside the pill with a 2px breathing gap; and the right reserve
/// keeps the box clear of the match-counter + nav/close cluster.
///
/// The left inset is now large enough
/// to clear the far-left disclosure chevron glyph (`[DISCLOSURE_LEFT_INSET,
/// DISCLOSURE_LEFT_INSET + DISCLOSURE_GLYPH_SIZE)` = bar-local `[4, 16)`): the box
/// starts at `DISCLOSURE_LEFT_INSET + DISCLOSURE_GLYPH_SIZE + 6 == 22`, so the
/// inset box (and the query / placeholder text + caret, whose origins are
/// re-anchored to the box) no longer render UNDER the chevron, and a click in the
/// disclosure glyph toggles replace mode without also landing in the field box
/// (the VISUAL-DESIGN-FIDELITY P1 #2 + the toggle+focus double-fire fix). The
/// clearance is gated by `seam_p67_findbar_search_field_box_distinct_from_backdrop`
/// (probe derived from the live `SearchField` region SSOT) + the new
/// `region_rect_for_test(SearchField).left >= region_rect_for_test(Disclosure)
/// .right` clearance witness.
// Card `padding-defaults`: the retired `SEARCH_FIELD_LEFT_INSET` is
// `FindBarMetrics::search_field_left_inset`.
// Card `padding-defaults`: the retired `SEARCH_FIELD_VERT_INSET` (4) is a `FindBarMetrics` field.
/// Right reserve from the bar's right edge: `BAR_PAD` clear + the find-mode
/// right cluster (NavPrev / NavNext / Close, `FINDMODE_CLUSTER_COUNT *
/// FINDMODE_CLUSTER_BTN_WIDTH`) + a small gutter.
/// the match counter moved INSIDE the field (right-aligned, the Xcode/Safari
/// idiom), so the field runs right up to the gutter before the nav cluster —
/// no external counter band.
// Card `padding-defaults`: the retired `SEARCH_FIELD_RIGHT_RESERVE` is
// `FindBarMetrics::search_field_right_reserve`.
/// Width of the counter band INSIDE the search field's right end (the
/// right-aligned "3/12" home; the `Counter` region in `compute_region_rect`
/// mirrors this same band).
const SEARCH_FIELD_COUNTER_RESERVE: f32 = 52.0;

/// **Disclosure chevron glyph size (matches
/// `disclosure_group.rs` `CHEVRON_GLYPH_SIZE` family).** The far-left ▶/▼
/// toggle that opens/closes replace mode.
const DISCLOSURE_GLYPH_SIZE: f32 = 15.0;
/// **Left inset of the disclosure chevron from the bar's
/// left edge.** Small so the chevron sits at the FAR LEFT (the macOS find-bar
/// idiom). The chevron's hit/glyph region is `[DISCLOSURE_LEFT_INSET,
/// DISCLOSURE_LEFT_INSET + DISCLOSURE_GLYPH_SIZE)` (bar-local `[4, 16)`); the
/// inset search-field box is shifted right (`SEARCH_FIELD_LEFT_INSET`) so its
/// left edge clears this glyph — the disclosure no longer overlaps the box / the
/// query text (the VISUAL-DESIGN-FIDELITY P1 fix), so a click in the disclosure
/// toggles replace mode without also focusing the field.
// Card `padding-defaults`: the retired `DISCLOSURE_LEFT_INSET` (4) is a `FindBarMetrics` field.
/// **per-glyph hit-cell width of the
/// borderless find-mode right cluster (NavPrev ‹ / NavNext › / Close ×).**
///
/// The find-mode right cluster is a CONTIGUOUS, right-anchored 3-cell strip — NOT
/// the legacy 5-slot `compute_button_rect` grid (whose unpainted slots 2/3 left a
/// ~48px dead void between the nav glyphs and the far-right close, which was both
/// visually broken AND a hit-active invisible destructive Replace-All zone). Each
/// cell is `FINDMODE_CLUSTER_BTN_WIDTH` wide; Close is right-anchored at
/// `bar.right - BAR_PAD`, NavNext sits immediately left of it, NavPrev immediately
/// left of NavNext. The value matches the legacy `BUTTON_WIDTH` so the Close
/// glyph's center stays at `bar.right - BAR_PAD - W/2 == bar.right - 16` (the
/// `seam_findbar_renders_on_cmd_f` Close-click coordinate is preserved).
const FINDMODE_CLUSTER_BTN_WIDTH: f32 = 24.0;
/// **The side of the close mark's box** (px). `OpenIcon::CloseX`'s
/// strokes span half its box: 18 draws a 9-px ×, the extent of the retired
/// composed cross (2 × 6.5 × cos 45° ≈ 9.2).
const CLOSE_GLYPH_SIZE: f32 = 18.0;
/// **number of cells in the find-mode right
/// cluster** (NavPrev / NavNext / Close). The Counter sits to the LEFT of this
/// cluster.
const FINDMODE_CLUSTER_COUNT: usize = 3;

// ── phase6.7 (Card 2) — replace-mode (row 2) geometry constants ──────────────
//
// Row 2 is the band `[bar.top + BAR_HEIGHT, bar.top + BAR_HEIGHT +
// REPLACE_ROW_HEIGHT)` that opens beneath row 1 when replace mode is on. It
// holds (left → right): the inset REPLACE-FIELD box (left-aligned under the
// search field), then the "Replace" + "Replace all" TEXT buttons right-anchored
// to the bar's right edge. The button widths FIT their localized labels (the
// blessed design's ~64 / ~84px). All three live in row 2 ONLY — find mode
// returns `None` for these regions.

/// **"Replace" text-button width** (px). Sized to FIT the
/// localized label (~64px for "Replace"); the label paints centered inside it.
const REPLACE_BTN_WIDTH: f32 = 64.0;
/// **"Replace all" text-button width** (px). Wider to fit
/// the longer localized label (~84px for "Replace all").
const REPLACE_ALL_BTN_WIDTH: f32 = 84.0;
// **phase6.7 (Card 2) — horizontal gap between the two row-2 text buttons.**
// Card `padding-defaults`: the retired `REPLACE_BTN_GAP` (6) is a `FindBarMetrics` field.

/// The find bar's insets and gaps — the stock pack over the covering
/// cascade's spacing ramp, resolved from the bar's
/// typography cascade ([`FindBar::spacing`]). One value threads every region
/// helper, so layout, paint and hit-testing share it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FindBarMetrics {
    /// The bar's margin from the viewport's top + right edges (`lg`).
    margin: f32,
    /// Inter-element padding within the bar (`sm`).
    pad: f32,
    /// A field box's vertical inset within its row (`sm`).
    field_inset_y: f32,
    /// The disclosure chevron's left inset from the bar edge (`sm`).
    disclosure_inset: f32,
    /// The gap between the two row-2 text buttons, and the clearance past the
    /// chevron / before the find-mode cluster (`half(lg)`).
    gap: f32,
    search_row: f32,
    replace_row: f32,
}

impl FindBarMetrics {
    fn from_ramp(spacing: &openapp_style::SpacingScale) -> Self {
        Self {
            margin: spacing.lg,
            pad: spacing.sm,
            field_inset_y: spacing.sm,
            disclosure_inset: spacing.sm,
            gap: openapp_style::SpacingScale::half(spacing.lg),
            search_row: BAR_HEIGHT,
            replace_row: REPLACE_ROW_HEIGHT,
        }
    }

    /// The search / replace field boxes' left edge, past the disclosure glyph
    /// (`4 + 15 + 6 = 25` at the stock ramp).
    fn search_field_left_inset(self) -> f32 {
        self.disclosure_inset + DISCLOSURE_GLYPH_SIZE + self.gap
    }

    /// The search box's right reserve for the find-mode cluster.
    fn search_field_right_reserve(self) -> f32 {
        self.pad + (FINDMODE_CLUSTER_COUNT as f32) * FINDMODE_CLUSTER_BTN_WIDTH + self.gap
    }
}

fn bar_chrome_size(replace_mode: bool, sp: FindBarMetrics) -> Size {
    Size {
        width: BAR_WIDTH,
        height: compute_bar_height(replace_mode, sp),
    }
}

fn compute_bar_rect<S>(
    viewport: SpaceRect<S>,
    replace_mode: bool,
    sp: FindBarMetrics,
) -> SpaceRect<S> {
    let width = crate::window_overlay::overlay_width_in(viewport.size.width, BAR_WIDTH, sp.margin);
    let bar_origin = SpacePoint::<S>::new(
        viewport.origin.x + viewport.size.width - width - sp.margin,
        viewport.origin.y + sp.margin,
    );
    SpaceRect {
        origin: bar_origin,
        size: Size {
            width,
            height: compute_bar_height(replace_mode, sp),
        },
    }
}

/// **the CONTIGUOUS right-anchored find-mode
/// nav/close cluster rect for `slot` (0 = NavPrev ‹, 1 = NavNext ›, 2 = Close ×).**
///
/// Close is right-anchored at `bar.right - BAR_PAD`; NavNext sits immediately
/// left of Close; NavPrev immediately left of NavNext — NO gap between adjacent
/// cells (the `region_rect_for_test` contiguity witness pins this). This REPLACES
/// the legacy `compute_button_rect` 5-slot grid for the painted find-mode glyphs:
/// that grid placed NavPrev/NavNext at slots 0/1 and Close at slot 4, leaving the
/// unpainted slots 2/3 as a ~48px dead void between the nav glyphs and the
/// far-right close (visually broken AND a hit-active invisible destructive
/// Replace-All zone). Right-anchoring the 3 cells makes the cluster contiguous;
/// the Close cell stays at `[bar.right - BAR_PAD - W, bar.right - BAR_PAD)` so its
/// center is `bar.right - 16` (the preserved `seam_findbar_renders_on_cmd_f`
/// Close-click coordinate). Vertically centered in row 1, at the
/// find-mode slot height.
fn compute_findmode_cluster_rect<S>(
    bar_rect: SpaceRect<S>,
    slot: usize,
    sp: FindBarMetrics,
) -> SpaceRect<S> {
    let cluster_right = bar_rect.origin.x + bar_rect.size.width - sp.pad;
    let cluster_width = (FINDMODE_CLUSTER_COUNT as f32) * FINDMODE_CLUSTER_BTN_WIDTH;
    let cluster_left = cluster_right - cluster_width;
    let cell_x = cluster_left + (slot as f32) * FINDMODE_CLUSTER_BTN_WIDTH;
    let cell_y = bar_rect.origin.y + (sp.search_row - FINDMODE_CLUSTER_BTN_WIDTH) * 0.5;
    SpaceRect {
        origin: SpacePoint::<S>::new(cell_x, cell_y),
        size: Size {
            width: FINDMODE_CLUSTER_BTN_WIDTH,
            height: FINDMODE_CLUSTER_BTN_WIDTH,
        },
    }
}

/// **The geometry SSOT both paint AND hit-test read.**
///
/// Return the absolute rect of `region` inside the bar anchored at `bar_rect`,
/// or `None` for a replace-only region when `!replace_mode`. The find-mode
/// nav/close glyphs read the CONTIGUOUS right-anchored cluster
/// (`compute_findmode_cluster_rect`) — NavPrev / NavNext / Close form a gapless
/// 3-cell strip, with the Counter to the LEFT of the cluster — so there is ONE
/// geometry source for both paint + hit-test and no dead void (the
/// VISUAL-DESIGN-FIDELITY P1 #1 fix). `bar_rect` must be `compute_bar_rect(
/// viewport, replace_mode)`; the replace-only regions read the second
/// `REPLACE_ROW_HEIGHT` row beneath `BAR_HEIGHT`.
fn compute_region_rect<S>(
    bar_rect: SpaceRect<S>,
    region: FindBarRegion,
    replace_mode: bool,
    widths: (f32, f32),
    sp: FindBarMetrics,
) -> Option<SpaceRect<S>> {
    match region {
        FindBarRegion::Disclosure => {
            // Far-left chevron, vertically centered in row 1.
            Some(SpaceRect {
                origin: SpacePoint::<S>::new(
                    bar_rect.origin.x + sp.disclosure_inset,
                    bar_rect.origin.y + (sp.search_row - DISCLOSURE_GLYPH_SIZE) * 0.5,
                ),
                size: Size {
                    width: DISCLOSURE_GLYPH_SIZE,
                    height: DISCLOSURE_GLYPH_SIZE,
                },
            })
        }
        FindBarRegion::SearchField => Some(compute_search_field_rect(bar_rect, sp)),
        FindBarRegion::Counter => {
            // Round 6: the counter band sits INSIDE the search field's right
            // end (the right-aligned "3/12", the Xcode/Safari idiom) — the
            // right `SEARCH_FIELD_COUNTER_RESERVE` slice of the field box
            // (mirrors the right-aligned counter origin in `paint`).
            let field = compute_search_field_rect(bar_rect, sp);
            let band = SEARCH_FIELD_COUNTER_RESERVE.min(field.size.width);
            Some(SpaceRect {
                origin: SpacePoint::<S>::new(
                    field.origin.x + field.size.width - band,
                    field.origin.y,
                ),
                size: Size {
                    width: band,
                    height: field.size.height,
                },
            })
        }
        // The find-mode glyph controls read the CONTIGUOUS right-anchored
        // cluster: NavPrev (slot 0) ‹ NavNext (slot 1) Close (slot 2), gapless.
        FindBarRegion::NavPrev => Some(compute_findmode_cluster_rect(bar_rect, 0, sp)),
        FindBarRegion::NavNext => Some(compute_findmode_cluster_rect(bar_rect, 1, sp)),
        FindBarRegion::Close => Some(compute_findmode_cluster_rect(bar_rect, 2, sp)),
        // **phase6.7 (Card 2) — replace-only regions.** `None` in find mode;
        // in replace mode they resolve to their row-2 rects (the band beneath
        // row 1, `[bar.top + BAR_HEIGHT, …)`).
        FindBarRegion::ReplaceField => {
            if replace_mode {
                Some(compute_replace_field_rect(bar_rect, widths, sp))
            } else {
                None
            }
        }
        FindBarRegion::ReplaceBtn => {
            if replace_mode {
                Some(compute_replace_btn_rect(bar_rect, widths, sp))
            } else {
                None
            }
        }
        FindBarRegion::ReplaceAllBtn => {
            if replace_mode {
                Some(compute_replace_all_btn_rect(bar_rect, widths, sp))
            } else {
                None
            }
        }
    }
}

/// **The "Replace all" text-button rect (row 2).**
///
/// Right-anchored to the bar's right edge (`BAR_PAD` clear), vertically centered
/// in the row-2 band `[bar.top + BAR_HEIGHT, bar.top + BAR_HEIGHT +
/// REPLACE_ROW_HEIGHT)`. `REPLACE_ALL_BTN_WIDTH` wide.
fn replace_regions<S>(
    bar_rect: SpaceRect<S>,
    widths: (f32, f32),
    sp: FindBarMetrics,
) -> (SpaceRect<S>, SpaceRect<S>, SpaceRect<S>) {
    let row = bar_rect
        .split_edge(openapp_geo::RectEdge::Top, sp.search_row, 0.0)
        .1
        .split_edge(openapp_geo::RectEdge::Top, sp.replace_row, 0.0)
        .0;
    let buttons = openapp_geo::ContentInsets::new(openapp_geo::Insets {
        top: sp.field_inset_y,
        bottom: sp.field_inset_y,
        right: sp.pad,
        left: 0.0,
    })
    .content_rect(row);
    let (all, rest) = buttons.split_edge(openapp_geo::RectEdge::Right, widths.1, sp.gap);
    let (replace, rest) = rest.split_edge(openapp_geo::RectEdge::Right, widths.0, sp.pad);
    let field = openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: sp.search_field_left_inset(),
        ..openapp_geo::Insets::ZERO
    })
    .content_rect(rest);
    (all, replace, field)
}

fn compute_replace_all_btn_rect<S>(
    bar_rect: SpaceRect<S>,
    widths: (f32, f32),
    sp: FindBarMetrics,
) -> SpaceRect<S> {
    replace_regions(bar_rect, widths, sp).0
}

/// **The "Replace" text-button rect (row 2).**
///
/// Sits immediately to the LEFT of the "Replace all" button (a `REPLACE_BTN_GAP`
/// gutter between them), so the two text buttons form a right-anchored cluster.
/// `REPLACE_BTN_WIDTH` wide.
fn compute_replace_btn_rect<S>(
    bar_rect: SpaceRect<S>,
    widths: (f32, f32),
    sp: FindBarMetrics,
) -> SpaceRect<S> {
    replace_regions(bar_rect, widths, sp).1
}

/// **The inset REPLACE-FIELD box rect (row 2).**
///
/// The symmetric counterpart of [`compute_search_field_rect`] for the
/// replacement input: left-aligned under the search field (same left inset), in
/// the row-2 band, ending to the LEFT of the "Replace" / "Replace all" button
/// cluster. Filled + focus-ring-stroked by `paint` exactly like the search box.
fn compute_replace_field_rect<S>(
    bar_rect: SpaceRect<S>,
    widths: (f32, f32),
    sp: FindBarMetrics,
) -> SpaceRect<S> {
    replace_regions(bar_rect, widths, sp).2
}

/// **The search-field SUB-rect inside the bar pill.**
///
/// Compute the inset rectangle the embedded search `TextField` occupies in the
/// bar's left region: a small inset from the pill's left edge to the left of
/// the match-counter / button cluster, vertically centered with a 2px gap top
/// and bottom. This is the rect [`FindBar::paint`] rings with the focus-ring
/// stroke when the search field holds `pseudo::FOCUS` (FB6) — strictly inset
/// inside `bar_rect` (narrower, and `x > bar_rect.x`), so the ring bounds the
/// SEARCH FIELD, not the whole pill.
///
/// The cluster left edge mirrors the counter-origin geometry in `paint` (the
/// match counter reserves ~80px to the left of the find-mode glyph cluster,
/// whose left edge is `bar_rect.right - BAR_PAD - FINDMODE_CLUSTER_COUNT *
/// FINDMODE_CLUSTER_BTN_WIDTH`). The search box ends `SEARCH_FIELD_RIGHT_RESERVE`
/// left of the bar's right edge so it never overlaps the counter / nav cluster.
fn compute_search_field_rect<S>(bar_rect: SpaceRect<S>, sp: FindBarMetrics) -> SpaceRect<S> {
    let row = bar_rect
        .split_edge(openapp_geo::RectEdge::Top, sp.search_row, 0.0)
        .0;
    openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: sp.search_field_left_inset(),
        right: sp.search_field_right_reserve(),
        top: sp.field_inset_y,
        bottom: sp.field_inset_y,
    })
    .content_rect(row)
}

/// **left text inset of the query / replace glyphs inside a field
/// box** (past the leading magnifier / swap icon). The visible caret rule and
/// the query text share this origin so the caret tracks the glyphs.
const FIELD_TEXT_LEFT_INSET: f32 = 26.0;

/// Field content placement belongs to the find-bar chrome. The editor owns
/// the padding conversion, paragraph shaping, hit testing and caret geometry.
fn find_bar_border() -> openapp_style::Border {
    openapp_style::Border::new(1.0, openapp_style::BorderStyle::Solid, Color::default())
}

fn embedded_field_layout_rect(
    owner: &openapp_widget::GeometryBounds,
    _direction: openapp_geo::LayoutDirection,
    field: Rect,
    line_box: f32,
    sp: FindBarMetrics,
) -> Rect {
    // The host reserves its surface border. Embedded editors are chromeless
    // with zero padding, so the supplied rectangle is their actual content box.
    let content = openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: FIELD_TEXT_LEFT_INSET,
        right: sp.gap,
        ..openapp_geo::Insets::ZERO
    })
    .content_rect(field);
    // w5-172: the field's LINE BOX.
    let height = line_box.min(content.size.height).max(0.0);
    owner.to_committed_visual_rect(owner.visual(
        owner.to_local_rect(field),
        owner.to_local_rect(SpaceRect::new(
            content.origin.x,
            content.origin.y + (content.size.height - height) * 0.5,
            content.size.width,
            height,
        )),
    ))
}

// **P4-theme-fix4 Sub-E.1** — the `solid_or_fallback` helper is the shared
// `crate::surface_fallback::solid_or_fallback` (single source of truth across
// the chrome widgets); FindBar passes it the shared `surface_floor`.
use crate::surface_fallback::solid_or_fallback;

/// **glass specular edge.** The thin bright
/// highlight hugging a glass pane's top inner edge (the light source above).
/// A 1px white rule at `alpha`, inset by `radius` left + right so it never
/// pokes outside the rounded corners. Near-invisible over a pure-white
/// surface (harmless), load-bearing over dark surfaces. Small capsules bake
/// their specular into the gradient's first stop instead — a separate rule
/// reads as a floating sticker at that size.
fn draw_specular(painter: &mut dyn openapp_paint::Painter, rect: Rect, radius: f32, alpha: u8) {
    let width = (rect.size.width - 2.0 * radius).max(0.0);
    if width <= 0.0 {
        return;
    }
    painter.fill_rect(
        Rect {
            origin: Point::new(rect.origin.x + radius, rect.origin.y + 1.0),
            size: Size { width, height: 1.0 },
        },
        // PALETTE-EXEMPT: glass specular highlight — pure white at computed
        // alpha (light-source pole, not a theme hue).
        &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, alpha)),
    );
}

impl FindBarOverlay for FindBar {
    fn query_status(&self) -> openapp_platform::FindQueryStatus {
        self.query_validation.peek()
    }

    fn overlay_geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }
    fn resolve_typography(&self, cascade: &openapp_style::ComputedStyle) {
        *self.typography_cascade.borrow_mut() = cascade.clone();
        for part in [
            FindBarTextPart::Search,
            FindBarTextPart::Replace,
            FindBarTextPart::Counter,
            FindBarTextPart::ReplaceButton,
        ] {
            let _ = self.part_font(part, cascade);
        }
    }

    fn set_styles(&mut self, styles: openapp_widget::FindBarStyles) -> bool {
        // Card `w3-21`: each box-and-text part splits into the box its
        // chrome paints and the text run the fields / labels read (live).
        let (search_chrome, search) = split_part(styles.search_field);
        let (replace_chrome, replace) = split_part(styles.replace_field);
        let (button_chrome, replace_button) = split_part(styles.replace_button);
        self.panel_style = openapp_widget::SurfaceChrome::new(styles.panel);
        self.search_field_style = search_chrome;
        self.replace_field_style = replace_chrome;
        self.replace_button_style = button_chrome;
        self.labels.set(FindBarLabels {
            search,
            replace,
            counter: styles.counter,
            replace_button,
        });
        true
    }

    /// the bar's drop shadow reaches
    /// the resolved surface footprint px outside its bounds; report it so partial
    /// repaint inflates the popup's damage rect (relayed through
    /// `FindBar::paint_overflow` → `Popup::paint_overflow`).
    fn overlay_paint_overflow(&self) -> Insets {
        let mut overflow = self.panel_style.overflow(self.pane_shadow.get());
        for part in [
            &self.search_field_style,
            &self.replace_field_style,
            &self.replace_button_style,
        ] {
            overflow = openapp_widget::union_overflow(overflow, part.overflow(Shadow::NONE));
        }
        overflow
    }

    fn find_next(&mut self, arena: &WidgetArena) {
        let refreshed = self.refresh_matches(arena);
        let count = self.matches.peek().len();
        if count == 0 {
            return;
        }
        let next = match self.current_index.peek() {
            None => 0,
            // Wrap from last match back to first (Pitfall: §8.3 #17).
            Some(i) => (i + 1) % count,
        };
        if !refreshed && self.current_index.peek() == Some(next) {
            self.scroll_current_into_view(arena);
            return;
        }
        self.current_index.set(Some(next));
        self.highlight_current(arena);
    }

    fn find_previous(&mut self, arena: &WidgetArena) {
        let refreshed = self.refresh_matches(arena);
        let count = self.matches.peek().len();
        if count == 0 {
            return;
        }
        let prev = match self.current_index.peek() {
            None => count - 1,
            Some(0) => count - 1,
            Some(i) => i - 1,
        };
        if !refreshed && self.current_index.peek() == Some(prev) {
            self.scroll_current_into_view(arena);
            return;
        }
        self.current_index.set(Some(prev));
        self.highlight_current(arena);
    }

    fn toggle_replace_mode(&mut self) {
        self.replace_mode.set(!self.replace_mode.peek());
    }

    fn dismiss(&mut self, arena: &WidgetArena) {
        self.clear_current_highlight(arena);
    }

    fn set_search_query(&mut self, arena: &WidgetArena, query: &str) {
        // D1 (p6-7-20) forwarding shim: WRITE the embedded search field's
        // bound model (the query SSOT) — `set_text` publishes the
        // observation `text_signal()` the paint body subscribes to, so the
        // one-state dirty edge is preserved (it now rides the TextField's own
        // model-mutation publish instead of a bespoke `query` Signal). Then
        // re-run matches against the live arena (Design A per-call resolution).
        self.search_handle.set_text(query);
        self.recompute_matches(arena);
    }

    fn current_search_query(&self) -> String {
        // P3.5.9 — read counterpart of `set_search_query` for the
        // dispatcher's TextInput intercept arm at
        // `openapp_widget::Runtime::dispatch_event`. Returns a cloned
        // owned `String` so the runtime can release the borrow before
        // mutating via `set_search_query`.
        //
        // D1 (p6-7-20) forwarding shim: the query SSOT is the embedded
        // search field's bound model, read through its handle. Signature
        // byte-unchanged.
        self.search_handle.text().with(str::to_owned)
    }

    fn match_counter_label(&self) -> String {
        match self.query_validation.get() {
            openapp_platform::FindQueryStatus::Invalid { .. } => {
                return tr!("find-bar-invalid-pattern").into_owned()
            }
            openapp_platform::FindQueryStatus::Incomplete { .. } => {
                return tr!("find-bar-incomplete-pattern").into_owned()
            }
            openapp_platform::FindQueryStatus::Limited { .. } => {
                return tr!("find-bar-pattern-limit").into_owned()
            }
            _ => {}
        }

        // COUNTER PAINT SUBSCRIPTION. `match_counter_label` is read on the
        // paint path (the overlay `paint` body at the `(c) Match counter`
        // block, bracketed by the runtime's `push_widget_tracking(body_id,
        // PaintOnly)`), so these two reads MUST be tracking `Signal::get`
        // (the same subscription mechanism as `self.replace_mode.get()` at
        // the top of `paint`) — NOT `peek`. The primary write path is PURE
        // NAVIGATION: `find_next` / `find_previous` (Cmd+G / Cmd+Shift+G, the
        // NavNext/NavPrev click drain) do `current_index.set(..)` and then
        // `highlight_current` (RefCell-only). A nav flip marks NO widget
        // dirty, so a non-tracking `peek` here established no reactive edge:
        // under engaged partial repaint the flip produced zero damage and the
        // painted "{i} of {n}" counter went STALE. `matches` is likewise
        // stale on the replace path (`replace_all` / `replace_current`
        // recompute `matches` with no query change). Reading both via `get`
        // subscribes the paint to the counter's inputs so either edge damages
        // the counter. `get` outside a paint-tracking scope (the `FindBarView`
        // accessor / `accessibility`) records nothing — it just returns the
        // value — so this is safe on every caller.
        let count = self.matches.get().len();
        if count == 0 {
            // Empty query OR no matches. D1 (p6-7-20): query SSOT = the
            // embedded search field's model.
            if self.search_handle.text().is_empty() {
                String::new()
            } else {
                // phase6.7 UI-polish: compact "0/0" (via the same slash-format
                // counter key) instead of the wide "No matches" string, which
                // clipped the counter region. Still routed through `tr!` so the
                // locale paint-subscription / reactivity channel is preserved.
                // Card w5-120b: the counts cross as numbers; the catalog's
                // NUMBER() writes them for the format locale.
                tr!("find-bar-match-counter", current = 0u64, total = 0u64).into_owned()
            }
        } else {
            // Tracking read (see the COUNTER PAINT SUBSCRIPTION note above):
            // a `find_next` / `find_previous` `current_index.set(..)` must
            // damage this paint under engaged partial repaint.
            let idx = self.current_index.get().unwrap_or(0);
            // p5i18n-15 (C8a, D-C8.5): the "{} of {}" counter becomes the Fluent
            // message `find-bar-match-counter` with `$current` / `$total` args.
            // Card w5-120b: numbers, formatted by the catalog's NUMBER() in
            // the format locale (its digits, its grouping).
            tr!(
                "find-bar-match-counter",
                current = (idx + 1) as u64,
                total = count as u64
            )
            .into_owned()
        }
    }

    fn replace_all(&mut self, arena: &WidgetArena, find: &str, with: &str) -> usize {
        self.refresh_matches(arena);
        // SA19 #10 binding: bracket the replacement loop with the
        // transaction pair so EditHistory<M>-bound models record ONE
        // undo entry, not N. Walk matches RIGHT-TO-LEFT (Pitfall 6).
        let opts = self.options.get();
        // p64-19: regex now ships — a regex `replace_all` reaches `f.find()`
        // and replaces each matched RANGE with the literal `with` string (the
        // same loop the literal path uses). Capture-group `$1` templating in
        // the replacement is a documented v0.1 simplification (out of scope).
        // findable-v2 Card C3: Replace-All stays scoped to the CURRENT match's
        // widget (page-wide replace-all is out of scope in v0.1). The owner is
        // resolved LIVE from `arena` so the model written is that widget's
        // current content.
        let Some(owner) = self.replace_owner(arena) else {
            return 0;
        };
        let mut count = 0;
        self.with_findable_for(arena, &owner, &mut |f: &dyn Findable| {
            let matches = f.find(find, opts);
            let txn = f.begin_replace_all_transaction();
            for m in matches.into_iter().rev() {
                // phase6.4-airtight [FINDBAR-REGEX] (bug #2, P0) defense-in-
                // depth: never treat a zero-width range as an insertion. The
                // root fix in `find_in` (findable_impls.rs) already filters
                // empty regex matches, but this guard ensures NO `f.find`
                // implementation can drive a buffer-corrupting insert loop.
                // findable-v2: an opaque anchor is "empty" only when it is a
                // byte anchor with an empty range; non-byte anchors are never
                // skipped here (they never reach a text widget's replace).
                if m.byte_range().is_some_and(|r| r.is_empty()) {
                    continue;
                }
                if f.replace(m, with) {
                    count += 1;
                }
            }
            f.commit_replace_all_transaction(txn);
        });
        // Recompute matches against the new state. D1 (p6-7-20): write the
        // query SSOT (the embedded search field's model) so the post-replace
        // recompute + the counter label reflect `find`.
        self.search_handle.set_text(find);
        self.recompute_matches(arena);
        count
    }

    fn replace_one(&mut self, arena: &WidgetArena) -> bool {
        self.refresh_matches(arena);
        // **phase6.7 (Card 2) — replace the CURRENT match, then advance.**
        //
        // The editor "Replace & Find" step: replace the byte range of the
        // currently-highlighted match with the replace-field text, recompute
        // matches against the now-mutated live arena, and leave the current
        // index on the NEXT occurrence so repeated clicks step through.
        //
        // Reuse the `replace_all` transaction machinery scoped to ONE range:
        // begin/commit the replace-all transaction pair (so an
        // `EditHistory<M>`-bound model records ONE undo entry for the single
        // edit) and run a single `f.replace(range, with)`. The replacement
        // string is the embedded REPLACE field's model (`replace_handle`, the
        // p6-7-21 SSOT) — the same source Replace-All reads — so a focus-driven
        // IME commit into the replace field is the value written.
        let Some(idx) = self.current_index.peek() else {
            // No current match (empty query / no matches) — nothing to replace.
            return false;
        };
        let matches = self.matches.peek();
        let Some(m) = matches.get(idx).cloned() else {
            return false;
        };
        // Defense-in-depth (mirrors `replace_all`): never replace a zero-width
        // range (a regex empty match) — that would be a buffer-corrupting
        // insertion, not a replacement. findable-v2: emptiness is a byte-anchor
        // property (non-byte anchors are never skipped here).
        if m.byte_range().is_some_and(|r| r.is_empty()) {
            return false;
        }
        let with = self.replace_handle.text().with(str::to_owned);
        // findable-v2 Card C3: resolve the CURRENT match's OWNER (owners[idx]) —
        // under FocusedTarget / the fallback this is `Target` (today's path);
        // under Page it is the widget holding the current match, so a
        // cross-widget-navigated Replace edits the right field.
        let owner = self.match_owners.borrow().get(idx).cloned();
        let Some(owner) = owner else {
            return false;
        };
        let mut replaced = false;
        let mut endpoint = None;
        let participants = self.search_owners(arena);
        let successor = matches
            .get(idx + 1)
            .cloned()
            .zip(self.match_owners.borrow().get(idx + 1).cloned());
        self.with_findable_for(arena, &owner, &mut |f: &dyn Findable| {
            if !f
                .find(&self.current_search_query(), self.options.get())
                .contains(&m)
            {
                return;
            }
            let before = f.find_text_len();
            let txn = f.begin_replace_all_transaction();
            replaced = f.replace(m.clone(), &with);
            if replaced {
                endpoint = m
                    .byte_range()
                    .map(|range| match (before, f.find_text_len()) {
                        (Some(before), Some(after)) => {
                            range.end.saturating_add(after).saturating_sub(before)
                        }
                        _ => range.start.saturating_add(with.len()),
                    });
            }
            f.commit_replace_all_transaction(txn);
        });
        if !replaced {
            self.refresh_matches(arena);
            return false;
        }
        self.recompute_matches(arena);
        let matches = self.matches.peek();
        let owners = self.match_owners.borrow();
        let next_same = endpoint.and_then(|end| {
            matches
                .iter()
                .zip(owners.iter())
                .position(|(m, o)| o == &owner && m.byte_range().is_some_and(|r| r.start >= end))
        });
        let next_owner = participants
            .iter()
            .position(|o| o == &owner)
            .and_then(|position| {
                participants[position + 1..]
                    .iter()
                    .find_map(|o| owners.iter().position(|candidate| candidate == o))
            });
        let opaque_successor = if endpoint.is_none() {
            successor.and_then(|(m, o)| {
                matches
                    .iter()
                    .zip(owners.iter())
                    .position(|(candidate, owner)| candidate == &m && owner == &o)
            })
        } else {
            None
        };
        let next = next_same
            .or(opaque_successor)
            .or(next_owner)
            .or_else(|| (!matches.is_empty()).then_some(0));
        drop(owners);
        self.current_index.set(next);
        self.highlight_current(arena);
        true
    }

    fn recompute_if_query_changed(&mut self, arena: &WidgetArena) -> bool {
        self.refresh_matches(arena)
    }

    fn set_find_options(&mut self, arena: &WidgetArena, options: FindOptions) {
        if self.options.replace(options) != options {
            self.recompute_matches(arena);
        }
    }

    fn set_find_scope(&mut self, scope: FindScope) {
        // findable-v2 Card C3: the app-facing scope opt-in. Does NOT recompute
        // here — the next query change / `set_search_query` re-runs the engine
        // under the new scope (a fresh bar is surfaced per ⌘F, so scope set at
        // surface time takes effect on the first query).
        self.scope.set(scope);
    }

    fn find_scope(&self) -> FindScope {
        self.scope.get()
    }

    fn fallback_highlight_id(&self) -> Option<WidgetId> {
        // findable-v2 Card C4 — the current-match fallback-widget ring target
        // (set by `highlight_current` when the current owner is a `Fallback`).
        self.fallback_highlight.get()
    }

    fn current_match_index_for_test(&self) -> Option<usize> {
        self.current_index.peek()
    }

    fn match_count_for_test(&self) -> usize {
        self.matches.peek().len()
    }

    /// **REAL region-rect SSOT for the find-mode witnesses.**
    /// Return `region`'s absolute rect straight from the production geometry
    /// `compute_region_rect(self.bar_rect(direction, viewport, replace_mode), region,
    /// replace_mode)` — the identical SSOT [`Self::paint`] / [`Self::
    /// hit_test_click`] drive. Replace-only regions return `None` in find mode.
    /// Witnesses read this instead of mirroring layout constants, so a
    /// layout drift moves the witness in lock-step (band-aid-immune). This is the
    /// canonical find-mode geometry seam.
    #[cfg(any(test, feature = "__test-support"))]
    fn region_rect_for_test(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        region: FindBarRegion,
        replace_mode: bool,
    ) -> Option<Rect> {
        let bar_rect = self.bar_rect(direction, viewport, replace_mode);
        self.region_rect(direction, bar_rect, region, replace_mode)
    }

    /// The runtime's click-to-focus gate: `pos` is on a find-mode glyph
    /// (each read against the find-mode bar) or a row-2 replace button (read
    /// against the replace-mode bar, so only resolving in replace mode) — the
    /// same regions, in the same modes, the runtime walked before the region
    /// seam became __test-support.
    fn overlay_control_contains(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        pos: Point,
    ) -> bool {
        [
            (FindBarRegion::Disclosure, false),
            (FindBarRegion::NavPrev, false),
            (FindBarRegion::NavNext, false),
            (FindBarRegion::Close, false),
            (FindBarRegion::ReplaceBtn, true),
            (FindBarRegion::ReplaceAllBtn, true),
        ]
        .into_iter()
        .filter_map(|(region, replace_mode)| {
            let bar_rect = self.bar_rect(direction, viewport, replace_mode);
            self.region_rect(direction, bar_rect, region, replace_mode)
        })
        .any(|r| r.contains(pos))
    }

    /// **Drain the embedded search `TextField` into the
    /// arena.**
    ///
    /// The `FindBar` carrier forwards its `Widget::register_children` to
    /// this hook (the layer-crossing forwarding pair). Drain the owned-inline
    /// search field by value into `arena` via `insert_dyn` — the verbatim
    /// `Column` register-children pattern (`column.rs:493`). `insert_dyn`'s
    /// pre-insert hook fires the field's `register_text_model`, which
    /// allocates its live `Caret` (the ONLY path that gives the field a real
    /// cursor). Record the minted id so `overlay_children` can expose it to
    /// the popup-scope tab ring and `surface_find_bar` can AUTO-FOCUS it.
    ///
    /// Idempotent: once drained the slot is `None`, so a re-register no-ops
    /// (the field already lives in the arena under the popup scope).
    ///
    /// **DELIBERATE realize-hook deferral (no cx-live
    /// adoption).** The find bar is a special case: its embedded
    /// fields must NOT be inserted at `FindBar::new` time even under a live
    /// ambient build cx, because they belong UNDER THE FIND-BAR POPUP SCOPE
    /// — the scope `surface_find_bar` establishes only when it
    /// `insert_dyn`-mounts the `FindBar` carrier on ⌘F (`runtime.rs`,
    /// inside the build cx). A construction-time
    /// self-insert would register the fields under whatever scope is
    /// ambient at the bar's registry-factory construction (no popup scope
    /// exists yet), severing them from the popup tab ring
    /// (`overlay_children` → `collect_focusable`) and the ⌘F auto-focus
    /// wiring. So the `RefCell<Option<…>>` slots + this drain remain the
    /// deliberate insert-time realize path — correct under both a raw mount and
    /// a mount wrapped in the build cx (inside it, any adoption would take the
    /// value-box fallback anyway). This hook is the popup-scope twin of the
    /// reactive nodes' initial-mint realize path.
    fn overlay_register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(field) = self.search_field.borrow_mut().take() {
            let (id, _handle) = arena.insert_dyn(Box::new(field));
            self.search_field_id.set(Some(id));
        }
        // phase6.7 (p6-7-21) — drain the embedded *replace* field too (same
        // pattern). `insert_dyn` fires its `register_text_model` → live `Caret`
        // so it has a real cursor + editing + IME; `overlay_children` exposes
        // it AFTER the search field so Tab cycles search → replace.
        if let Some(field) = self.replace_field.borrow_mut().take() {
            let (id, _handle) = arena.insert_dyn(Box::new(field));
            self.replace_field_id.set(Some(id));
        }
    }

    /// **Expose the drained search field to the
    /// popup-scope tab ring.**
    ///
    /// The `FindBar` carrier forwards its `Widget::children` to this hook
    /// so `collect_focusable` (`focus.rs:559`) reaches the embedded search
    /// field and — because `TextField::is_focusable() == true`
    /// (`text_field.rs:1733`) — admits it to the find-bar popup-scope tab
    /// ring. Pushes nothing before the drain (id still `None`).
    fn overlay_children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.search_field_id.get() {
            out.push(id);
        }
        // phase6.7 (p6-7-21) — expose the replace field AFTER the search field
        // so `collect_focusable` builds the popup-scope tab ring in
        // search → replace order (Tab from Find moves to Replace).
        if let Some(id) = self.replace_field_id.get() {
            out.push(id);
        }
    }

    /// **The auto-focus target on ⌘F.**
    ///
    /// `surface_find_bar` reads this immediately after `insert_dyn`-mounting
    /// the body to AUTO-FOCUS the embedded search field, so the user types
    /// into the query with no manual focus step (the native find-bar
    /// "type immediately" behavior). `None` until `overlay_register_children`
    /// drains the field.
    fn overlay_search_field_id(&self) -> Option<WidgetId> {
        self.search_field_id.get()
    }

    /// **the embedded search field's absolute SUB-rect.**
    ///
    /// Return the inset search-box rectangle for `viewport`, derived from the
    /// REAL production geometry `compute_search_field_rect(compute_bar_rect(
    /// viewport))` — the SAME SSOT [`Self::paint`] strokes the FB6 focus ring /
    /// fills the inset box at, so a click that lands inside it lands on exactly
    /// the box the user sees. The runtime's find-bar MouseDown arm reads this to
    /// click-to-focus the embedded search field (`overlay_search_field_id`); the
    /// rect is strictly inset clear of the right-side button cluster
    /// (`SEARCH_FIELD_RIGHT_RESERVE`), so the focus injection never overlaps a
    /// button click.
    fn overlay_search_field_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        let bar_rect = self.bar_rect(direction, viewport, self.replace_mode.peek());
        Some(self.search_surface_rect(direction, bar_rect))
    }

    /// **The embedded *replace* field's arena id.**
    ///
    /// The symmetric counterpart of [`Self::overlay_search_field_id`]: the
    /// canonical id the runtime's row-2 click-to-focus branch focuses. `None`
    /// until [`Self::overlay_register_children`] mounts the field.
    fn overlay_replace_field_id(&self) -> Option<WidgetId> {
        self.replace_field_id.get()
    }

    /// **The embedded *replace* field's absolute SUB-rect.**
    ///
    /// The symmetric counterpart of [`Self::overlay_search_field_rect`]: the
    /// row-2 inset replace-box rect for `viewport`, derived from the REAL
    /// production geometry `compute_replace_field_rect(compute_bar_rect(viewport,
    /// true))` — the SAME SSOT [`Self::paint`] fills + focus-ring-strokes. `None`
    /// when the bar is NOT in replace mode (row 2 hidden — nothing to focus).
    fn overlay_replace_field_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        if !self.replace_mode.peek() {
            return None;
        }
        let bar_rect = self.bar_rect(direction, viewport, true);
        Some(self.replace_surface_rect(direction, bar_rect))
    }

    /// The visible caret and IME anchor read the embedded field's prepared
    /// paragraph. No second text shaper or USV-to-byte conversion lives here.
    fn overlay_focused_field_caret_rect(
        &self,
        arena: &WidgetArena,
        _viewport: Rect,
        focused_id: WidgetId,
    ) -> Option<Rect> {
        let replace = if self.search_field_id.get() == Some(focused_id) {
            false
        } else if self.replace_mode.peek() && self.replace_field_id.get() == Some(focused_id) {
            true
        } else {
            return None;
        };
        self.with_embedded_field(arena, replace, |field| {
            field.prepared_caret_committed_rect()
        })
        .flatten()
    }

    fn overlay_structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        bar_size: Size,
    ) -> Option<openapp_widget::StructuralPlacement> {
        let bar =
            SpaceRect::<openapp_geo::space::Local>::new(0.0, 0.0, bar_size.width, bar_size.height);
        let replace = self.replace_mode.get();
        let mut children = Vec::new();
        if let Some(id) = self.search_field_id.get() {
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id,
                self.structural_field_region(direction, bar, false),
                false,
            ));
        }
        if let Some(id) = self.replace_field_id.get() {
            children.push(openapp_widget::StructuralChildPlacement::visual(
                id,
                if replace {
                    self.structural_field_region(direction, bar, true)
                } else {
                    SpaceRect::new(0.0, 0.0, 0.0, 0.0)
                },
                !replace,
            ));
        }
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(bar_size))
    }

    fn overlay_search_field_layout_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        Some(embedded_field_layout_rect(
            &self.geometry_bounds,
            direction,
            self.search_text_field_rect(
                direction,
                self.bar_rect(direction, viewport, self.replace_mode.peek()),
            ),
            self.field_line_box(false),
            self.spacing(),
        ))
    }

    fn overlay_replace_field_layout_rect(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
    ) -> Option<Rect> {
        self.replace_mode.peek().then(|| {
            embedded_field_layout_rect(
                &self.geometry_bounds,
                direction,
                self.replace_text_field_rect(direction, self.bar_rect(direction, viewport, true)),
                self.field_line_box(true),
                self.spacing(),
            )
        })
    }

    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, viewport: Rect) {
        let direction = ctx.direction;
        self.resolve_typography(ctx.theme);
        let replace_mode = self.replace_mode.get();
        let bar = self.bar_rect(direction, viewport, replace_mode);
        // Mounted fields are prepared by the normal child traversal after the
        // runtime commits the layout hooks. Detached overlay fixtures prepare
        // their still-inline fields explicitly through the same painterless seam.
        if let Some(field) = self.search_field.borrow().as_ref() {
            ctx.prepare_detached(
                field,
                embedded_field_layout_rect(
                    &self.geometry_bounds,
                    direction,
                    self.search_text_field_rect(direction, bar),
                    self.field_line_box(false),
                    self.spacing(),
                ),
            );
        }
        if replace_mode {
            if let Some(field) = self.replace_field.borrow().as_ref() {
                ctx.prepare_detached(
                    field,
                    embedded_field_layout_rect(
                        &self.geometry_bounds,
                        direction,
                        self.replace_text_field_rect(direction, bar),
                        self.field_line_box(true),
                        self.spacing(),
                    ),
                );
            }
        }
    }

    /// The bar's anchored rect (top-right corner), the SAME rect
    /// `hit_test_click` / `paint` self-anchor to.
    /// The runtime uses this to set the find-bar popup's content-bounds so a
    /// click on the bar is treated as an inside-click (and falls through to
    /// the bespoke find-bar hit-test intercept) rather than swallowed by the
    /// popup-stack outside-click arm.
    fn anchored_bar_region(
        &self,
        direction: openapp_geo::LayoutDirection,
        viewport: Size,
    ) -> SpaceRect<openapp_geo::space::Visual> {
        let local =
            SpaceRect::<openapp_geo::space::Local>::new(0.0, 0.0, viewport.width, viewport.height);
        direction.visual(
            local,
            compute_bar_rect(local, self.replace_mode.peek(), self.spacing()),
        )
    }

    /// Hit-test a click
    /// position against the FindBar's anchored bounds.
    ///
    /// Returns `true` when `pos` falls inside the bar's outer rect
    /// (regardless of whether the click landed on a control or just on
    /// the backdrop) — the bar consumes ALL clicks within its bounds
    /// to prevent the underlying widget tree from receiving them
    /// (z-order discipline: the bar paints on top of widget content,
    /// so clicks within its bounds belong to the bar).
    ///
    /// **Find-mode clickable controls** (every rect from the
    /// `compute_region_rect` SSOT, the SAME source `paint` reads):
    ///   - Disclosure (▶/▼) → [`FindBarOverlay::toggle_replace_mode`]
    ///   - NavPrev (‹)       → records `Previous`; drained via
    ///     `apply_pending_action` to [`FindBarOverlay::find_previous`]
    ///   - NavNext (›)       → records `Next`; drained to
    ///     [`FindBarOverlay::find_next`]
    ///   - Close (×)         → sets `dismiss_requested`; the runtime polls
    ///     [`Self::wants_dismiss`] and routes through `Runtime::dismiss_find_bar`
    ///
    /// **Replace-mode-only clickable controls** (row 2; `compute_region_rect`
    /// returns `None` for these in find mode, so they are unreachable there —
    /// this is what removes the former user-reachable invisible destructive
    /// Replace-All zone):
    ///   - ReplaceBtn ("Replace")     → records `ReplaceOne` (replace current +
    ///     advance) → [`FindBarOverlay::replace_one`]
    ///   - ReplaceAllBtn ("Replace all") → records `ReplaceAll` →
    ///     [`FindBarOverlay::replace_all`] via the `apply_pending_action` drain
    ///     (reads `find` from the embedded search field's `text_signal()` /
    ///     `with` from the embedded replace field's `text_signal()`).
    ///
    /// The far-left disclosure is the ONLY find-mode toggle for replace mode;
    /// there is no find-mode Replace / Replace-All control.
    fn hit_test_click(
        &mut self,
        direction: openapp_geo::LayoutDirection,
        viewport: Rect,
        pos: Point,
    ) -> bool {
        // phase6.7 — derive every control rect from the geometry SSOT
        // (`compute_region_rect`), the SAME source `paint` reads, so a click
        // lands on exactly the painted control. The legacy 5-slot
        // `compute_button_rect` grid is fully retired: in find mode the only
        // clickable controls are the Disclosure + the CONTIGUOUS NavPrev /
        // NavNext / Close cluster (+ the search-field focus the runtime drives);
        // Replace / Replace-All are clickable ONLY in replace mode (row-2
        // ReplaceBtn / ReplaceAllBtn). There is NO find-mode back-compat arm —
        // the former unpainted slot-2/slot-3 hit zone (the invisible destructive
        // Replace-All) is DELETED.
        let replace_mode = self.replace_mode.peek();
        let bar_rect = self.bar_rect(direction, viewport, replace_mode);
        if !bar_rect.contains(pos) {
            return false;
        }

        // Region helper — the find-mode controls, resolved from the SSOT.
        let in_region = |region: FindBarRegion| {
            self.region_rect(direction, bar_rect, region, replace_mode)
                .is_some_and(|r| r.contains(pos))
        };

        // (1) Disclosure → toggle replace mode. (Far-left; disjoint from every
        // other control, so it is checked first.)
        if in_region(FindBarRegion::Disclosure) {
            self.toggle_replace_mode();
            return true;
        }
        // (2) NavPrev / NavNext → record the find action; the runtime drains it
        // via `apply_pending_action(arena)` (Design A live resolution), keeping
        // the click path on the SAME per-call machinery as the keyboard path.
        if in_region(FindBarRegion::NavPrev) {
            self.pending_action.set(Some(PendingFindAction::Previous));
            return true;
        }
        if in_region(FindBarRegion::NavNext) {
            self.pending_action.set(Some(PendingFindAction::Next));
            return true;
        }
        // (3) Close → request dismissal. The runtime polls `wants_dismiss` after
        // this returns and routes through `dismiss_find_bar`.
        if in_region(FindBarRegion::Close) {
            self.dismiss_requested.set(true);
            return true;
        }

        // (3.5) **phase6.7 (Card 2) — row-2 replace-mode buttons.** Gated on
        // `replace_mode` via the SSOT (`compute_region_rect` returns `None` for
        // these regions in find mode, so `in_region` is false there).
        //   * ReplaceBtn → record ReplaceOne (replace current + advance); the
        //     runtime drains it via `apply_pending_action(arena)` (Design A).
        //   * ReplaceAllBtn → record ReplaceAll (the existing wired action).
        if in_region(FindBarRegion::ReplaceBtn) {
            self.pending_action.set(Some(PendingFindAction::ReplaceOne));
            return true;
        }
        if in_region(FindBarRegion::ReplaceAllBtn) {
            self.pending_action.set(Some(PendingFindAction::ReplaceAll));
            return true;
        }

        // Click landed inside bar bounds but outside every control — still
        // "handled" so the underlying widget tree doesn't see the click (z-order
        // discipline). The runtime's find-bar MouseDown arm routes an in-bar
        // non-control click in the SearchField region to focus-the-search-field
        // (`overlay_search_field_rect`); other backdrop clicks are inert.
        true
    }

    fn wants_dismiss(&mut self) -> bool {
        // One-shot semantics: replace-with-false on read.
        self.dismiss_requested.replace(false)
    }

    fn apply_pending_action(&mut self, arena: &WidgetArena) -> bool {
        // One-shot: take the recorded button action and run it through
        // the arena-aware resolving op.
        match self.pending_action.take() {
            Some(PendingFindAction::Next) => {
                self.find_next(arena);
                true
            }
            Some(PendingFindAction::Previous) => {
                self.find_previous(arena);
                true
            }
            Some(PendingFindAction::ReplaceOne) => {
                // **phase6.7 (Card 2).** Replace the CURRENT match with the
                // replace-field text + advance to the next remaining match
                // (the "Replace & Find" step). Routes through the arena-aware
                // `replace_one` (Design A live resolution).
                self.replace_one(arena);
                true
            }
            Some(PendingFindAction::ReplaceAll) => {
                // Canonical production Replace All. D1 (p6-7-20): query SSOT =
                // the embedded SEARCH field's model. p6-7-21: replace-text SSOT
                // = the embedded REPLACE field's model — read through
                // `replace_handle.text()`, so a focus-driven IME commit into
                // the replace field is the value Replace-All writes (the
                // bespoke `replace_text` Signal is retired as the SSOT).
                let find = self.search_handle.text().with(str::to_owned);
                let with = self.replace_handle.text().with(str::to_owned);
                let _ = self.replace_all(arena, &find, &with);
                true
            }
            None => false,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// The factory returns this actual Widget. Its controller capability carries
// find/replace operations; the ordinary Renderable method is its sole paint path.
// ─────────────────────────────────────────────────────────────────────────

impl Renderable for FindBar {
    /// Paint the FindBar
    /// in viewport coordinates, anchored to the top-right corner of
    /// the viewport with the bar's margin.
    ///
    /// Z-order: this paint pass runs AFTER `paint_subtree` in
    /// `Runtime::paint`, so the bar renders ON TOP of widget content.
    /// All FindBar internals stay through interior mutability per the
    /// `&self` contract on this method (matches `Renderable::paint`'s
    /// read-only-vs-widget-state constraint).
    ///
    /// **Visual elements** (the macOS find-bar idiom):
    ///
    /// *Find mode (single row), in render order bottom to top:*
    ///   1. Backdrop pill — the glass material tinted with the theme's
    ///      `surface` role (theme-aware).
    ///   2. **Inset search-field box** — a smaller rounded rect at
    ///      `compute_search_field_rect(bar_rect, sp)` (the focus-ring sub-rect),
    ///      strictly contained in + smaller than the backdrop pill, shifted right
    ///      of the disclosure chevron. Filled with the embedded search field's
    ///      resolved chrome background so the query reads as a real inset field.
    ///   3. **Disclosure chevron** (▶ closed / ▼ open) — far-left glyph that
    ///      toggles replace mode. A `draw_paragraph` whose origin sits in the
    ///      `Disclosure` region.
    ///   4. Search query / placeholder text — the embedded search field's model
    ///      (or the localized `tr!(find-bar-placeholder)` when empty), drawn
    ///      INSIDE the inset box (a small pad from its left edge), plus a visible
    ///      caret rule when the search field holds focus.
    ///   5. **Dim match counter** — the catalog's `find-bar-match-counter`
    ///      ("3/7"; "0/0" for none), its numbers in the format locale's digits, in
    ///      the resolved Caption font, to the LEFT of the nav/close cluster.
    ///   6. **Borderless nav chevrons** (‹ prev / › next) + **borderless × close**
    ///      — a CONTIGUOUS right-anchored 3-cell cluster (NO plates, NO text-button
    ///      labels), each a `draw_paragraph` in its `NavPrev` / `NavNext` / `Close`
    ///      region.
    ///   7. Bottom border — single-pixel separator (dimmed `ctx.theme.color`).
    ///
    /// *Replace mode adds a second row:* the inset **replace-field box** (+ its
    /// focus ring / caret / `tr!(find-bar-replace-with)` placeholder) and the two
    /// right-anchored **"Replace" / "Replace all"** TEXT buttons (a subtle plate
    /// `fill_rrect` + a centered `tr!(find-bar-replace)` / `tr!(find-bar-replace-all)`
    /// label). The disclosure chevron shows ▼ while replace mode is open.
    ///
    /// **Theme adoption.** The body
    /// reads the theme's `surface` role for the backdrop and the cascaded
    /// ink for its text; the fallbacks for an alpha-0 `surface` / a
    /// transparent ink are the mode's surface pole and the `on_background`
    /// role — no literal colour anywhere in the bar.
    fn paint(&self, ctx: &mut PaintCtx<'_>, viewport: Rect) {
        let direction = ctx.direction;
        // phase6.7 (Card 1) — the bar grows to two rows in replace mode; read
        // the current mode (reactive `Signal::get` so a `toggle_replace_mode`
        // flip marks this paint dirty + re-lays the bar). Card 1 only paints
        // row 1 (find mode); Card 2 adds the row-2 paint.
        let replace_mode = self.replace_mode.get();
        let bar_rect = self.bar_rect(direction, viewport, replace_mode);

        // w5-120: tr! registers the strings/format locale dependencies in
        // this paint scope. No separate locale read is needed here.

        let inks = FindBarInks::read(ctx);
        self.paint_panel(ctx, bar_rect, &inks);

        ctx.painter.save();
        ctx.painter.clip_rect(self.panel_content_rect(bar_rect));

        self.paint_search_row(ctx, bar_rect, &inks);

        self.paint_glyph_controls(ctx, bar_rect, replace_mode, inks.counter);

        // (d.4) **phase6.7 (Card 2) — REPLACE-MODE ROW 2.** When replace mode is
        // open the bar grows to two rows; paint the row-2 chrome: the inset
        // replace-field box (FillRrect) + its focus ring (StrokeRrect when the
        // replace field holds focus) + its visible caret + "Replace with"
        // placeholder, mirroring the search-field paint exactly; and the two
        // "Replace" / "Replace all" TEXT buttons (subtle plate FillRrect +
        // localized label DrawParagraph). The disclosure glyph already shows ▼
        // (open) above (d.1) when `replace_mode`. The overlay paint pass never
        // descends into the embedded replace `TextField` (p6-7-21), so the BODY
        // paints this row itself — identical architecture to the row-1 search
        // field (p6-7-51).
        if replace_mode {
            self.paint_replace_field(ctx, bar_rect, replace_mode, &inks);
            self.paint_replace_buttons(ctx, bar_rect, replace_mode);
        }

        // (e) phase6.7 UI-polish — the old full-width 1px bottom rule is RETIRED:
        // the pill outline (a.0) already borders the bottom edge and the drop
        // shadow (a.-1) supplies the separation, so a third bottom line just read
        // as a doubled / heavy edge.
        ctx.painter.restore();
    }
}

// Card `w3-28a` — the paint layers `Renderable::paint` runs, in order.
impl FindBar {
    /// Layer (a): the panel. OWNS the pane shadow under the
    /// backdrop (and the `pane_shadow` cell it publishes), the backdrop fill —
    /// the explicit `panel` fill, else glass on a themed surface, else the
    /// opaque floor, all at ONE radius — the outline, and the specular rim an
    /// explicit fill retires. Paints before (under) every other layer.
    fn paint_panel(&self, ctx: &mut PaintCtx<'_>, bar_rect: Rect, inks: &FindBarInks) {
        let FindBarInks {
            backdrop: backdrop_color,
            material_tint,
            hairline,
            ..
        } = *inks;
        // The panel uses the same style-driven graph material as ordinary widgets.
        // (a.-1) Pane drop shadow — UNDER the backdrop so the glass/floor fill
        // paints over the blurred footprint (the Container step-1 idiom). The
        // casting path is the pane's own ROUNDED rect — a square-cornered
        // rect would poke square shadow corners out past the rrect pane.
        let radius = self
            .panel_style
            .radius(ctx.app_theme().radius.xl, &ctx.theme.radius);
        let pane_shadow = ctx.app_theme().elevation.floating;
        self.pane_shadow.set(pane_shadow);
        self.panel_style
            .paint_shadow(ctx, bar_rect, radius, pane_shadow);
        let surface_is_themed = ctx.app_theme().surface.a() > 0;
        if self.panel_style.style.background.is_some() {
            let background = self
                .panel_style
                .background(Paint::Solid(backdrop_color), ctx.app_theme());
            ctx.painter.fill_rrect(bar_rect, radius, &background);
        } else if surface_is_themed {
            let tint = material_tint.resolve(ctx.app_theme());
            openapp_widget::__private::paint_surface_material(
                &self.panel_style,
                ctx,
                bar_rect,
                radius,
                BackdropMaterial::new(5.0, 1.0, tint, backdrop_color),
            );
        } else {
            ctx.painter
                .fill_rrect(bar_rect, radius, &Paint::Solid(backdrop_color));
        }
        self.panel_style.paint_border(
            ctx,
            bar_rect,
            radius,
            self.panel_style.resolved_border(
                openapp_style::Border::new(1.0, openapp_style::BorderStyle::Solid, hairline),
                ctx.app_theme(),
            ),
        );
        // An explicit fill replaces the material, including its specular rim.
        if self.panel_style.style.background.is_none() {
            draw_specular(ctx.painter, bar_rect, radius, 0x59);
        }
    }

    /// Row 1's search field, inside the panel's content clip.
    /// OWNS the field box + focus ring, the field-content clip (save/restore
    /// pair) holding the magnifier, the query paragraph, the caret and the
    /// counter; and the paint SUBSCRIPTIONS on the search text (its
    /// `text_signal`) and on the counter part (`labels`). The caret paints only
    /// while the field holds the FOCUS bit.
    fn paint_search_row(&self, ctx: &mut PaintCtx<'_>, bar_rect: Rect, inks: &FindBarInks) {
        let direction = ctx.direction;
        let FindBarInks {
            text: text_color,
            counter: counter_color,
            ..
        } = *inks;
        // (a.05) **phase6.7 (p6-7-51) — FB6 inset search-field box.** A
        // normal native find bar draws its query inside a *visible inset
        // search field* — its own rounded background rect, strictly contained
        // within and smaller than the backdrop pill, sitting in the bar's
        // LEFT/search region where the query text lives. Painting the query as
        // bare text directly on the backdrop reads as an unfinished overlay,
        // not a field.
        //
        // The bar's pixels come from THIS body's overlay paint pass
        // (`Renderable::paint`); the popup overlay pass paints
        // the body widget DIRECTLY and never descends into its popup-scope
        // children, so the embedded search `TextField` (drained into the arena
        // for FOCUS + caret + editing, p6-7-20) does NOT paint its own pixels
        // through this pass. The body therefore paints the inset box itself, at
        // the SAME `compute_search_field_rect` sub-rect the FB6 focus ring
        // (p6-7-50) bounds. This is a SEPARATE `fill_rrect` instance from the
        // backdrop pill — strictly inset (`x > bar.x`, narrower) and covering
        // the query origin — so the search region reads as a distinct field,
        // not a bare backdrop.
        let search_field_rect = self.search_surface_rect(direction, bar_rect);
        // Round 6 — FILLED capsule (the modern input), the owner's always-on
        // resting border (2026-07-04). Heat 1 / U5-7 — the well IS the filled
        // text-field pack (`defaults::filled_text_field_slots`: the quiet
        // resting fill framed by THE derived border ink), so a brand, a scope,
        // increase-contrast and the line tokens move it like every field.
        self.search_field_style.paint(
            ctx,
            search_field_rect,
            Self::field_well(ctx, search_field_rect),
        );

        self.paint_field_focus(ctx, search_field_rect, false);

        let search_content = self.field_content_rect(search_field_rect, false);
        ctx.painter.save();
        ctx.painter.clip_rect(search_content);

        // **phase6.7 UI-polish — search (magnifier) icon** at the field's left,
        // drawn from the shared icon set (`OpenIcon::Search`). Decorative
        // (`draw_image` — unwitnessed by the control witnesses), judged by
        // frame-dump only.
        draw_set_icon(
            ctx.painter,
            ctx.scale_factor,
            // +14 clears the capsule's left curve (radius 14) at mid-height.
            self.geometry_bounds
                .to_committed_visual_rect(self.geometry_bounds.visual(
                    self.geometry_bounds.to_local_rect(search_content),
                    self.geometry_bounds.to_local_rect(SpaceRect::new(
                        search_content.origin.x + 14.0,
                        search_content.origin.y,
                        0.0,
                        0.0,
                    )),
                ))
                .origin
                .x,
            search_content.origin.y + search_content.size.height * 0.5,
            14.0,
            openapp_icons::OpenIcon::Search,
            counter_color,
        );
        // (b) Search query text. v0.1: render as a single line,
        // truncated by the bar's left-side area (the painter clips
        // implicitly via the bar_rect; long queries overflow into the
        // counter region — v0.2 polish adds an ellipsis path).
        // D1 (p6-7-20): the query SSOT is the embedded search field's bound
        // model; the paint body subscribes reactively via its
        // `text_signal()` (`Signal::get` records the paint dependency,
        // re-firing on every model mutation — keystroke / IME / programmatic
        // `set_search_query`). This preserves the genuine one-state paint
        // read that previously paired with the bespoke `query` Signal. (The
        // dispatcher / __test-support paths read via `text()`/`peek` to avoid
        // recording a paint subscription from non-paint code.)
        // w5-172: the empty state's "Find" is the field's own placeholder
        // (`build_search_field`); this read only subscribes the bar's paint.
        // ONE paragraph for both states — the field shapes its placeholder
        // (empty) or its text in its own line box, so the line does not move on
        // the first keystroke.
        let _query = self.search_handle.text_signal().get();
        if let Some((paragraph, origin)) = self
            .with_embedded_field(ctx.arena, false, |field| field.prepared_ink())
            .flatten()
        {
            ctx.painter.save();
            ctx.painter
                .clip_rect(self.search_text_field_rect(direction, bar_rect));
            // not-a-boxed-label: the embedded search FIELD's own ink —
            // `prepared_ink()` hands over the editor's line origin, scrolled by
            // its caret; it is body text, not a label placed in a box.
            ctx.painter.draw_paragraph_cached(paragraph, origin);
            ctx.painter.restore();
        }

        // (b.1) **phase6.7 (p6-7-50b) — VISIBLE text caret.** The embedded
        // search `TextField` is drained into the arena for FOCUS + editing, but
        // the popup overlay pass paints the body widget DIRECTLY and never
        // descends into popup-scope children (the same architectural fact the
        // p6-7-51 inset box + p6-7-50 focus ring address) — so the embedded
        // field paints NO pixels of its own through this pass, and the user
        // would see a focused query box with NO cursor. A native find bar shows
        // a blinking caret in its focused search field; the binding mandate
        // requires a VISIBLE caret, not only a model caret. The body therefore
        // paints the caret itself: a thin vertical rule at the search model's
        // caret offset, gated on the field holding the production `pseudo::FOCUS`
        // bit (the SAME `search_field_has_focus` gate as the ring) so it appears
        // only on the focused/live path. Reactive: reading the bound caret's
        // `position()` Signal records a paint dependency, so an arrow-key /
        // click caret move (no text change) repaints the rule at the new offset;
        // the `text_signal().get()` read above already covers typing.
        if self.search_field_has_focus(ctx) && self.field_caret_visible(ctx, false) {
            // Caret offset within the ACTUAL query string (USV count) — a
            // REACTIVE read so an arrow-key / click caret move (no text change)
            // repaints the rule at the new offset. Resolve the window-space
            // caret rule through the shared prepared TextField caret query
            // (Card AN) — the SAME geometry the IME candidate-window publisher
            // anchors the OS candidate window at, so the visible caret and the
            // IME anchor cannot drift. `caret_rect` lays out the REAL query (not
            // the placeholder), so an empty query yields a caret at the field
            // start.
            if let Some(caret_rule) = self
                .with_embedded_field(ctx.arena, false, |field| {
                    field.prepared_caret_committed_rect()
                })
                .flatten()
            {
                ctx.painter.fill_rect(caret_rule, &Paint::Solid(text_color));
            }
        }

        // (c) Match counter label.
        let counter_text = self.match_counter_label();
        if !counter_text.is_empty() {
            // Card `w3-21`: the `counter` text part's ink overrides it.
            let counter_ink = self
                .labels
                .get()
                .counter
                .resolve_color(counter_color, ctx.app_theme());
            let counter_paragraph =
                self.counter_paragraph(&ctx.theme, &counter_text, counter_ink, ctx.direction);
            // Round 6 — the counter renders INSIDE the search field,
            // RIGHT-aligned (the Xcode/Safari idiom): measured via
            // `intrinsic_size` and anchored `14px` (the capsule curve
            // clearance) off the field's right edge. Lands inside the
            // `Counter` region band `compute_region_rect` mirrors.
            let counter_band = Rect {
                origin: search_content.origin,
                size: Size {
                    width: (search_content.size.width - 14.0).max(0.0),
                    height: search_content.size.height,
                },
            };
            let counter_band =
                self.geometry_bounds
                    .to_committed_visual_rect(self.geometry_bounds.visual(
                        self.geometry_bounds.to_local_rect(search_content),
                        self.geometry_bounds.to_local_rect(counter_band),
                    ));
            let counter_origin = counter_paragraph.origin_in(
                counter_band,
                TextBox::CapBand,
                if direction.is_rtl() {
                    Alignment::CenterLeft
                } else {
                    Alignment::CenterRight
                },
            );
            ctx.painter
                .draw_paragraph(&counter_paragraph, counter_origin);
        }

        ctx.painter.restore();
    }

    /// Layer (d): the find-mode glyph controls.
    ///
    /// (d) **FIND-MODE GLYPH CONTROLS**, the macOS find-bar idiom: a far-left
    /// disclosure chevron, borderless previous/next nav chevrons, and a
    /// borderless × close — NO plates, NO text-button labels
    /// in find mode. Every glyph is a `draw_paragraph` whose origin sits in
    /// its region rect (the SSOT `compute_region_rect`), so the MockPainter
    /// records it as a `DrawParagraph` with a non-empty intrinsic size — the
    /// observable the tests read. The glyphs paint in the dimmed-foreground
    /// color, matching `disclosure_group.rs` / `breadcrumb.rs` / `tab_panel.rs`.
    ///
    /// OWNS one draw per present region (disclosure, previous, next, close),
    /// each centred in its `region_rect`; `glyph_color` is the counter ink.
    fn paint_glyph_controls(
        &self,
        ctx: &mut PaintCtx<'_>,
        bar_rect: Rect,
        replace_mode: bool,
        glyph_color: Color,
    ) {
        let direction = ctx.direction;
        // Heat 1 / U5-7 — every glyph region is a borderless TOOLBAR button
        // (`button_slots(Toolbar)`: a transparent base, the page-ink washes):
        // its hover / press wash is painted under the glyph, and a region with
        // nothing to act on dims (the pack's disabled rung). A resting region
        // paints no plate at all.
        let has_matches = !self.matches.get().is_empty();
        let toolbar = openapp_style::defaults::button_slots(
            ctx.app_theme(),
            openapp_style::defaults::ButtonVariantKind::Toolbar,
        );
        // The region's pointer layer through THE item paint door; its state
        // opacity (the disabled dim) is composited around its glyph below.
        let region_plate = |ctx: &mut PaintCtx<'_>, region: FindBarRegion, rect: Rect| -> f32 {
            let look = self.region_look(ctx, region, has_matches, &toolbar);
            openapp_widget::paint_item(
                ctx,
                rect,
                rect.capsule_radius(),
                look.state,
                &look.surfaces,
                |_| {},
            );
            look.opacity
        };
        let dimmed =
            |ctx: &mut PaintCtx<'_>, opacity: f32, draw: &mut dyn FnMut(&mut PaintCtx<'_>)| {
                if opacity < 1.0 {
                    ctx.painter.push_layer(opacity);
                    draw(ctx);
                    ctx.painter.pop_layer();
                } else {
                    draw(ctx);
                }
            };

        // (d.1) Disclosure chevron — ▶ closed / ▼ open (matches
        // `disclosure_group.rs` exactly: U+25B6 / U+25BC). Clicking it toggles
        // replace mode (wired in `hit_test_click`). Far-left, vertically
        // centered in row 1.
        if let Some(disc_rect) =
            self.region_rect(direction, bar_rect, FindBarRegion::Disclosure, replace_mode)
        {
            // **phase6.7 UI-polish — composed disclosure chevron**: › (right,
            // collapsed) → ⌄ (down, expanded), the macOS disclosure rotate idiom.
            // Composed (not a glyph) for two reasons: (1) the full-size ▶ (U+25B6)
            // rasterizes as the multi-color ▶️ play-button EMOJI (a gray plate +
            // blue triangle, ignoring text color); (2) it shares ONE chevron
            // language + exact centering with the nav ^/v.
            let disc_cx = disc_rect.origin.x + disc_rect.size.width * 0.5;
            let disc_cy = disc_rect.origin.y + disc_rect.size.height * 0.5;
            let disc_dir = if replace_mode {
                ChevronDir::Down
            } else if direction.is_rtl() {
                ChevronDir::Left
            } else {
                ChevronDir::Right
            };
            let opacity = region_plate(ctx, FindBarRegion::Disclosure, disc_rect);
            dimmed(ctx, opacity, &mut |ctx| {
                draw_chevron(ctx.painter, disc_cx, disc_cy, disc_dir, 5.5, glyph_color)
            });
        }

        // (d.2) Borderless nav chevrons — ⌃ previous (U+2303, up) / ⌄ next
        // (U+2304, down). UP = previous match, DOWN = next match (the document
        // scroll metaphor, matching the blessed mockup). NO plate, NO border;
        // each glyph origin sits in its region rect so a click anywhere in the
        // region resolves to find_previous / find_next.
        if let Some(prev_rect) =
            self.region_rect(direction, bar_rect, FindBarRegion::NavPrev, replace_mode)
        {
            let cx = prev_rect.origin.x + prev_rect.size.width * 0.5;
            let opacity = region_plate(ctx, FindBarRegion::NavPrev, prev_rect);
            dimmed(ctx, opacity, &mut |ctx| {
                draw_chevron(
                    ctx.painter,
                    cx,
                    prev_rect.origin.y + prev_rect.size.height * 0.5,
                    ChevronDir::Up,
                    5.0,
                    glyph_color,
                )
            });
        }
        if let Some(next_rect) =
            self.region_rect(direction, bar_rect, FindBarRegion::NavNext, replace_mode)
        {
            let cx = next_rect.origin.x + next_rect.size.width * 0.5;
            let opacity = region_plate(ctx, FindBarRegion::NavNext, next_rect);
            dimmed(ctx, opacity, &mut |ctx| {
                draw_chevron(
                    ctx.painter,
                    cx,
                    next_rect.origin.y + next_rect.size.height * 0.5,
                    ChevronDir::Down,
                    5.0,
                    glyph_color,
                )
            });
        }

        // (d.3) Borderless × close — the icon set's close mark (w5-146: the one
        // dismiss mark every widget draws), far-right, centered in row 1. Its
        // side keeps the retired composed cross's visible extent (CloseX's
        // strokes span half its box).
        if let Some(close_rect) =
            self.region_rect(direction, bar_rect, FindBarRegion::Close, replace_mode)
        {
            let close_cx = close_rect.origin.x + close_rect.size.width * 0.5;
            let close_cy = close_rect.origin.y + close_rect.size.height * 0.5;
            let opacity = region_plate(ctx, FindBarRegion::Close, close_rect);
            dimmed(ctx, opacity, &mut |ctx| {
                draw_set_icon(
                    ctx.painter,
                    ctx.scale_factor,
                    close_cx,
                    close_cy,
                    CLOSE_GLYPH_SIZE,
                    openapp_icons::OpenIcon::CloseX,
                    glyph_color,
                )
            });
        }
    }

    /// Row 2's replace field (replace mode only): the twin of
    /// [`Self::paint_search_row`]'s field. OWNS the field box + focus ring, the
    /// field-content clip holding the swap icon, the replace paragraph and the
    /// caret, and the paint SUBSCRIPTION on the replace text (`text_signal`).
    fn paint_replace_field(
        &self,
        ctx: &mut PaintCtx<'_>,
        bar_rect: Rect,
        replace_mode: bool,
        inks: &FindBarInks,
    ) {
        let direction = ctx.direction;
        let FindBarInks {
            text: text_color,
            counter: counter_color,
            ..
        } = *inks;
        // (d.4.a) Inset replace-field box — its own rounded background rect
        // at the ReplaceField region, filled with the embedded field's
        // resolved chrome background (the SAME `search_field_bg` authority as
        // the search box, so row 1 + row 2 read as the same field family).
        if let Some(replace_field_rect) = self.region_rect(
            direction,
            bar_rect,
            FindBarRegion::ReplaceField,
            replace_mode,
        ) {
            // The replace well is the search well's twin: the same filled
            // text-field pack (heat 1 / U5-7).
            self.replace_field_style.paint(
                ctx,
                replace_field_rect,
                Self::field_well(ctx, replace_field_rect),
            );
            self.paint_field_focus(ctx, replace_field_rect, true);
            let replace_content = self.field_content_rect(replace_field_rect, true);
            ctx.painter.save();
            ctx.painter.clip_rect(replace_content);
            draw_set_icon(
                ctx.painter,
                ctx.scale_factor,
                self.geometry_bounds
                    .to_committed_visual_rect(self.geometry_bounds.visual(
                        self.geometry_bounds.to_local_rect(replace_content),
                        self.geometry_bounds.to_local_rect(SpaceRect::new(
                            replace_content.origin.x + 14.0,
                            replace_content.origin.y,
                            0.0,
                            0.0,
                        )),
                    ))
                    .origin
                    .x,
                replace_content.origin.y + replace_content.size.height * 0.5,
                14.0,
                openapp_icons::OpenIcon::SwapHorizontal,
                counter_color,
            );

            // (d.4.c) Replace-field text / "Replace with" placeholder. The
            // replace-text SSOT is the embedded replace field's model;
            // subscribe reactively via its `text_signal()` (`Signal::get`)
            // so a keystroke / IME / programmatic edit repaints.
            // w5-172: "Replace with" is the field's own placeholder
            // (`build_replace_field`); this read only subscribes the paint.
            let _replace = self.replace_handle.text_signal().get();
            if let Some((paragraph, origin)) = self
                .with_embedded_field(ctx.arena, true, |field| field.prepared_ink())
                .flatten()
            {
                ctx.painter.save();
                ctx.painter.clip_rect(replace_content);
                // not-a-boxed-label: the embedded replace FIELD's own ink —
                // one paragraph for both states (w5-172, as the search
                // field above).
                ctx.painter.draw_paragraph_cached(paragraph, origin);
                ctx.painter.restore();
            }

            if self.replace_field_has_focus(ctx) && self.field_caret_visible(ctx, true) {
                // Reactive caret read; the window-space rule comes from the
                // shared prepared TextField caret query (Card AN — the
                // same geometry the IME candidate-window publisher anchors
                // at). Mirrors the search-field caret (b.1).
                if let Some(caret_rule) = self
                    .with_embedded_field(ctx.arena, true, |field| {
                        field.prepared_caret_committed_rect()
                    })
                    .flatten()
                {
                    ctx.painter.fill_rect(caret_rule, &Paint::Solid(text_color));
                }
            }
            ctx.painter.restore();
        }
    }

    /// Row 2's two text buttons (replace mode only). OWNS each
    /// present button's plate (the accent for "Replace all", the quiet mix for
    /// "Replace"), its label clip, and the paint SUBSCRIPTION on the
    /// `replace_button` part (`labels`).
    fn paint_replace_buttons(&self, ctx: &mut PaintCtx<'_>, bar_rect: Rect, replace_mode: bool) {
        let direction = ctx.direction;
        // (d.4.e) "Replace" + "Replace all" TEXT buttons — subtle plate
        // (a `fill_rrect` in the SAME inset-field background, so it reads as
        // a quiet pressable chip, not a loud Primary button) + a CENTERED
        // localized label `draw_paragraph`. The labels resolve through
        // `tr!(find-bar-replace)` / `tr!(find-bar-replace-all)` (the locale
        // subscription above marks paint dirty on a switch). `tr!` requires a
        // STRING-LITERAL key (macro-time catalog validation), so the labels
        // are resolved with literal keys, not a loop variable.
        // Round 6 — button HIERARCHY: "Replace all" is the row's primary
        // action (accent capsule, on-accent text; `Theme.primary`/
        // `on_primary`, the same role slots `ButtonThemeSet` derives its
        // Primary variant from); "Replace" is the quiet secondary. Labels
        // are TRULY centered via `intrinsic_size`. Round 7 — both become
        // RAISED glass (lighter top → denser bottom + specular edge); the
        // accent is softened from the flat system blue into a glass
        // gradient (+30% white at the top → deepened toward navy at the
        // bottom), so the visible mass reads airier than the raw
        // `#007AFF` slab while still deriving from the theme role.
        // Round 8 (owner directive, post-glass) — FLAT chrome on the
        // glass pane. The round-7 3-stop "glass blue" gradient (+55%
        // white lit edge → +28% white body → navy base) distorted the
        // accent into a dated bubble; on the real liquid-glass material
        // the pane itself carries the depth, so controls go FLAT: the
        // primary is the unmixed theme accent, the secondary a flat
        // quiet fill, the fields flat wells.
        // Heat 1 / U5-7 — each plate is a stock button: Replace resolves
        // `button_slots(Secondary)`, Replace all `button_slots(Primary)`, over
        // the region's own pointer state and its enabled state (a region with
        // nothing to act on is disabled — the pack's disabled rung dims it).
        let has_matches = !self.matches.get().is_empty();
        let theme = ctx.app_theme_handle();
        for (region, label, kind) in [
            (
                FindBarRegion::ReplaceBtn,
                tr!("find-bar-replace").into_owned(),
                openapp_style::defaults::ButtonVariantKind::Secondary,
            ),
            (
                FindBarRegion::ReplaceAllBtn,
                tr!("find-bar-replace-all").into_owned(),
                openapp_style::defaults::ButtonVariantKind::Primary,
            ),
        ] {
            if let Some(btn_rect) = self.region_rect(direction, bar_rect, region, replace_mode) {
                let look = self.region_look(
                    ctx,
                    region,
                    has_matches,
                    &openapp_style::defaults::button_slots(&theme, kind),
                );
                let label_color = look.resting.ink(&theme);
                let dim = look.opacity < 1.0;
                if dim {
                    ctx.painter.push_layer(look.opacity);
                }
                // The retained part paints the pack's resting fill (a declared
                // part background wins); the region's pointer layer composes
                // over it through THE item paint door.
                let radius = btn_rect.capsule_radius();
                self.replace_button_style.paint(
                    ctx,
                    btn_rect,
                    openapp_style::Style::default()
                        .with_background(look.resting.fill(&theme))
                        .with_corner_radius(radius),
                );
                openapp_widget::paint_item(
                    ctx,
                    btn_rect,
                    self.replace_button_style.radius(radius, &ctx.theme.radius),
                    look.state,
                    &look.surfaces,
                    |_| {},
                );
                // Round 8b — Medium weight (native macOS button text);
                // Regular read spindly inside the filled capsules.
                let label_para = crate::typography::weighted_paragraph(
                    &ctx.theme,
                    ctx.direction,
                    &label,
                    self.part_font(FindBarTextPart::ReplaceButton, &ctx.theme),
                    // Card `w3-21`: the `replace_button` text part's ink.
                    self.labels
                        .get()
                        .replace_button
                        .resolve_color(label_color, ctx.app_theme()),
                    FontWeight::Medium,
                );
                let label_box = self
                    .replace_button_style
                    .box_insets(
                        openapp_geo::Insets::ZERO,
                        openapp_style::Border::NONE,
                        &self.typography_cascade.borrow().spacing,
                    )
                    .content_rect(btn_rect);
                let mut label_origin =
                    label_para.origin_in(label_box, TextBox::CapBand, Alignment::Center);
                // A button narrower than its label keeps a leading gutter.
                label_origin.x = label_origin.x.max(label_box.origin.x + 6.0);
                ctx.painter.save();
                ctx.painter.clip_rect(label_box);
                ctx.painter.draw_paragraph(&label_para, label_origin);
                ctx.painter.restore();
                if dim {
                    ctx.painter.pop_layer();
                }
            }
        }
    }

    /// The pressable regions, in display order: row 1's
    /// glyph controls, then (replace mode) row 2's buttons.
    fn pressable_regions(replace: bool) -> Vec<FindBarRegion> {
        let mut regions = vec![
            FindBarRegion::Disclosure,
            FindBarRegion::NavPrev,
            FindBarRegion::NavNext,
            FindBarRegion::Close,
        ];
        if replace {
            regions.extend([FindBarRegion::ReplaceBtn, FindBarRegion::ReplaceAllBtn]);
        }
        regions
    }

    /// The pressable regions' committed rects, aligned with
    /// [`Self::pressable_regions`], from the SAME region SSOT paint and
    /// `hit_test_click` read. `bounds` is the node's committed bounds, which
    /// the anchored overlay root places AT the bar rect — so they are the bar,
    /// not a viewport to anchor a bar in.
    fn pressable_region_rects(&self, bounds: Rect) -> Rc<[Rect]> {
        let replace = self.replace_mode.peek();
        let direction = self
            .geometry_bounds
            .direction()
            .unwrap_or(openapp_geo::LayoutDirection::Ltr);
        Self::pressable_regions(replace)
            .into_iter()
            .map(|region| {
                self.region_rect(direction, bounds, region, replace)
                    .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
            })
            .collect::<Vec<_>>()
            .into()
    }

    /// Whether a region has something to act on: the match
    /// navigation and the replace actions need a match; the disclosure and
    /// Close always act.
    fn region_enabled(region: FindBarRegion, has_matches: bool) -> bool {
        match region {
            FindBarRegion::NavPrev
            | FindBarRegion::NavNext
            | FindBarRegion::ReplaceBtn
            | FindBarRegion::ReplaceAllBtn => has_matches,
            _ => true,
        }
    }

    /// `region`'s look over `pack`, read with the pointer
    /// bits taken from the region's OWN item state
    /// (`pseudo_state_paint::over_items`) and the region's
    /// enabled state: its resting style, its item surfaces (the pointer LAYER
    /// is resolved over the pack WITHOUT its base, so it composes over
    /// whatever fill the part painted), its item state, and its STATE-rung
    /// opacity (`resolve_state_opacity`, the pack's disabled dim — the
    /// runtime's state layer composites a NODE, so an item region composites
    /// its own).
    fn region_look(
        &self,
        ctx: &PaintCtx<'_>,
        region: FindBarRegion,
        has_matches: bool,
        pack: &openapp_style::StyleSlots,
    ) -> RegionLook {
        let pointer = self.region_pointer.peek();
        let mine = openapp_widget::ItemPointer::new(
            pointer.hovered.filter(|key| *key == region),
            pointer.active.filter(|key| *key == region),
        );
        let psr = crate::pseudo_state_paint::over_items(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            &mine,
        );
        let disabled = psr.disabled() || !Self::region_enabled(region, has_matches);
        let states = |pointer: bool| {
            openapp_style::PseudoStates::new()
                .with_hover(pointer && psr.hovered())
                .with_active(pointer && psr.active())
                .with_pressed(pointer && psr.active())
                .with_disabled(disabled)
        };
        let slots = openapp_style::StyleSlots::<openapp_style::StyleProps>::default();
        let prefs = openapp_style::AccessibilityPreferences::signal().get();
        let resting =
            openapp_style::resolve_style_slots(&ctx.theme, &slots, pack, prefs, states(false));
        let mut layer_pack = pack.clone();
        layer_pack.base = None;
        let layer = openapp_style::resolve_style_slots(
            &ctx.theme,
            &slots,
            &layer_pack,
            prefs,
            states(true),
        );
        RegionLook {
            opacity: openapp_style::resolve_state_opacity(&slots, pack, states(true))
                .unwrap_or(1.0),
            state: openapp_widget::ItemState::default()
                .with_hovered(psr.hovered() && !disabled)
                .with_active(psr.active() && !disabled)
                .with_disabled(disabled),
            surfaces: openapp_widget::ItemSurfaces::new(
                resting.clone(),
                Some(layer),
                resting.clone(),
            ),
            resting,
        }
    }

    /// A field well's stock box: the filled text-field pack's
    /// base (quiet fill, the always-on resting border) at the well's capsule.
    fn field_well(ctx: &PaintCtx<'_>, well: Rect) -> openapp_style::Style {
        let base = openapp_style::defaults::filled_text_field_slots(ctx.app_theme())
            .base
            .unwrap_or_default();
        base.with_corner_radius(well.capsule_radius())
    }
}

/// One pressable region's look (see `FindBar::region_look`).
struct RegionLook {
    resting: openapp_style::ComputedStyle,
    surfaces: openapp_widget::ItemSurfaces,
    state: openapp_widget::ItemState,
    opacity: f32,
}

/// The FindBar's pressable regions as item-host keys.
struct RegionKeys(Vec<FindBarRegion>);

impl openapp_widget::RowKeys<FindBarRegion> for RegionKeys {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn key_at(&self, position: usize) -> Option<FindBarRegion> {
        self.0.get(position).copied()
    }
    fn position(&self, key: &FindBarRegion) -> Option<usize> {
        self.0.iter().position(|region| region == key)
    }
}

/// The bar's inks, read ONCE per paint from the painting
/// node's theme and cascade and handed to every layer. Owns the theme rule:
/// every ink is a role (or a mix of roles), never a literal.
#[derive(Clone, Copy)]
struct FindBarInks {
    /// The backdrop: the `surface` role, floored at the mode's surface pole.
    backdrop: Color,
    /// Stock material tint declares the surface role independently of label ink.
    material_tint: openapp_style::ThemeColor,
    /// The text: the cascaded ink, else the `on_background` role.
    text: Color,
    /// The secondary ink on the bar's surface (counter, icons, glyphs).
    counter: Color,
    /// THE rule ink: the bar's one outline.
    hairline: openapp_style::ThemeColor,
}

impl FindBarInks {
    fn read(ctx: &PaintCtx<'_>) -> Self {
        // **Theme reads (card w3-04 — the fallbacks are roles too).** The
        // backdrop is the `surface` role, floored — for an alpha-0 `surface`
        // token — at the mode's surface pole; the text is the cascaded ink,
        // falling back — for a transparent ink — to the `on_background` role.
        // Never a literal a dark theme cannot read (the retired `FALLBACK_*`
        // pair was black-on-white whatever the mode).
        let app_theme = ctx.app_theme();
        let backdrop_color = solid_or_fallback(
            &crate::surface_fallback::surface_paint(app_theme),
            crate::surface_fallback::surface_floor(app_theme),
        );
        let text_color =
            crate::surface_fallback::ink_or_on_background(ctx.theme.ink(app_theme), app_theme);
        // Card `w3-03`: the match counter is THE secondary ink on the bar's
        // surface (it was the text ink re-alpha'd to `DIM_TEXT_ALPHA`).
        let counter_color =
            openapp_style::defaults::muted_ink(app_theme, openapp_style::GroundRole::Surface)
                .resolve(app_theme);

        // **phase6.7 UI-polish round 6 — FILLED-INPUT chrome (the modern macOS
        // idiom).** Fields and buttons are delineated by a FILL, not borders
        // alone. `hairline` is the single outline around the floating bar —
        // THE rule ink, DECLARED as a role (card w3-04), so a parent's
        // `.color(..)` recolours the text and never the line. The fields' fill
        // and resting border and the buttons' plates come from the packs
        // (heat 1 / U5-7: `filled_text_field_slots`, `button_slots`).
        let hairline = openapp_style::ThemeColor::RoleAlpha(
            openapp_style::ColorRole::OnBackground,
            app_theme.lines.rule,
        );
        Self {
            backdrop: backdrop_color,
            // The glass keeps the bar legible over any content. The compositor
            // lays the tint over the blur in linear light, where a white page
            // outweighs a dark tint: 90 % of the surface keeps a dark-mode slab
            // dark (and a light-mode slab light) over a white or black page.
            material_tint: openapp_style::ThemeColor::RoleAlpha(
                openapp_style::ColorRole::Surface,
                0xE6,
            ),
            text: text_color,
            counter: counter_color,
            hairline,
        }
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for FindBar {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for FindBar {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        // Heat 1 / U5-7 — the pressable regions are this node's items: the
        // runtime resolves hover / press onto them (and skips a disabled one).
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.region_pointer,
                |bar: &Self| {
                    Rc::new(RegionKeys(Self::pressable_regions(bar.replace_mode.peek())))
                        as Rc<dyn openapp_widget::RowKeys<FindBarRegion>>
                },
                |bar: &Self, bounds| {
                    openapp_widget::ItemGeometry::rects(bar.pressable_region_rects(bounds))
                },
            )
            .enabled::<Self>(|bar, region| {
                Self::region_enabled(*region, !bar.matches.peek().is_empty())
            }),
        );
        for (child, target) in [
            (self.search_field_id.get(), &self.search_field_states),
            (self.replace_field_id.get(), &self.replace_field_states),
        ] {
            let child = child.expect("FindBar fields register before mount");
            let source = mount
                .arena()
                .pseudo_state_source(child)
                .expect("live FindBar field pseudo source");
            mount.bind(target, source);
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Editing belongs to the actual focused field, never the presenter.
        EventResult::Ignored
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_platform::CursorIcon> {
        None
    }

    fn is_focusable(&self) -> bool {
        // The bar itself isn't focusable (its search-input child
        // widget is, in v0.2). v0.1 returns false.
        false
    }

    // FindBar placement is owned by its anchored root. As for the retired
    // carrier, the Widget layout contribution is the empty default.

    // w6-01: the actual presenter retains the former arena owner's structural
    // declaration; no unrelated width-dependent leaf measure competes with it.

    /// AccessKit accessibility-node override.
    ///
    /// Opt-in: the bar publishes when its builder declared a name or a role
    /// (`Accessible` — the runtime folds them in); the role
    /// is the find-bar's natural `AxRole::Generic` unless declared. A bar
    /// with neither → `None`.
    ///
    /// The published `value` carries the current search query so AT
    /// clients announce typed text in real time.
    fn accessibility(&self) -> Option<AccessibilityNode> {
        let status = self.query_validation.get();
        if !self.ax.opted_in() && !status.is_error() {
            return None;
        }
        let role = openapp_a11y::AxRole::Generic;
        let name = None;
        // D1 (p6-7-20): the announced value is the query SSOT — the embedded
        // search field's bound model.
        let value = Some(if status.is_error() {
            status
                .message()
                .map(str::to_owned)
                .unwrap_or_else(|| self.match_counter_label())
        } else {
            self.search_handle.text().with(str::to_owned)
        });
        Some(
            AccessibilityNode::new(role)
                .with_name(name)
                .with_value(value),
        )
    }

    // A measured chrome band is the box's own floor; out-of-flow fields do
    // not add their intrinsic widths to that band.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.resolve_typography(theme);
        let preferred = bar_chrome_size(self.replace_mode.get(), self.spacing());
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width
                        .map_or(preferred.width, |width| width.max(0.0).min(preferred.width)),
                    height: preferred.height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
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
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.overlay_structural_placement(direction, own_solved_size)
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.resolve_typography(cascade);
        self.layout_style()
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(
            FindBarOverlay::overlay_geometry(self)
                .unwrap_or_else(openapp_widget::GeometryMount::prepare),
        )
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let viewport = match ctx.committed_bounds.as_ref() {
            Some(frame) => match frame.window_rect_to_committed(ctx.viewport) {
                Some(viewport) => viewport,
                None => return,
            },
            None => bounds, // explicit detached allocation, no mounted frame
        };
        FindBarOverlay::prepare_geometry(self, ctx, viewport);
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.overlay_register_children(arena);
    }

    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.overlay_children(out);
    }

    fn paint_overflow(&self) -> Insets {
        self.overlay_paint_overflow()
    }

    fn ink_overflow(&self) -> Insets {
        self.overlay_paint_overflow()
    }
}

impl openapp_widget::__private::WidgetProbes for FindBar {
    fn as_find_bar_overlay(&self) -> Option<openapp_widget::FindBarOverlayRef<'_>> {
        Some(openapp_widget::__private::find_bar_overlay_ref(self))
    }
    fn as_find_bar_overlay_mut(&mut self) -> Option<openapp_widget::FindBarOverlayMut<'_>> {
        Some(openapp_widget::__private::find_bar_overlay_mut(self))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Builder + free-fn constructor
// ─────────────────────────────────────────────────────────────────────────

/// Fluent builder for a [`FindBar`], started by [`find_bar`].
///
/// It styles the bar's four parts (panel, search field, replace buttons,
/// counter) and seeds its query and options; [`FindBarBuilder::build`] returns
/// the bar. A bar built here has no find target: it shows and takes input like
/// the window's bar but reports no matches. The bar a window opens on the find
/// chord is built by the window's find-bar factory ([`find_bar_surface`] by
/// default), which binds it to the focused findable widget.
pub struct FindBarBuilder {
    labels: FindBarLabels,
    replace_button_style: openapp_widget::SurfaceChrome,
    search_field_style: openapp_widget::SurfaceChrome,
    panel_style: openapp_widget::SurfaceChrome,
    query: String,
    options: FindOptions,
}

/// Start a [`FindBarBuilder`] with the stock styles, an empty query and the
/// default [`FindOptions`].
///
/// The bar it builds has no find target (see [`FindBarBuilder`]). The window's
/// own searching bar comes from [`find_bar_surface`] on the find chord (Cmd+F
/// on macOS, Ctrl+F on Windows and Linux), and an app drives that one through
/// its window's find-bar controller.
pub fn find_bar() -> FindBarBuilder {
    FindBarBuilder {
        labels: FindBarLabels::default(),
        query: String::new(),
        panel_style: openapp_widget::SurfaceChrome::default(),
        search_field_style: openapp_widget::SurfaceChrome::default(),
        replace_button_style: openapp_widget::SurfaceChrome::default(),

        options: FindOptions::default(),
    }
}

impl FindBarBuilder {
    /// Style the match counter — a [`LabelStyle`](openapp_widget::LabelStyle)
    /// part (unset: its muted ink, the Caption step).
    ///
    /// The bar's four parts (panel, search field, replace buttons, counter)
    /// are styled here, on the builder [`find_bar`] returns; the built
    /// [`FindBar`] carries them. The replace field has no door on this
    /// builder and keeps its stock look on a bar built here; the bar the
    /// framework owns takes one through
    /// [`FindBarStyles::with_replace_field`](openapp_widget::FindBarStyles::with_replace_field).
    pub fn counter_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.labels.counter = style;
        self
    }

    /// Style the replace buttons — one
    /// [`InkSurfaceStyle`](openapp_widget::InkSurfaceStyle) part: their capsule
    /// (background, border, radius, shadow) and their labels' ink and type size
    /// (stock: the Body step; read by the buttons' measure AND paint). Unset
    /// fields retain their defaults; supplied fields can be reactive.
    pub fn replace_button_style(mut self, style: openapp_widget::InkSurfaceStyle) -> Self {
        let (chrome, label) = split_part(style);
        self.replace_button_style = chrome;
        self.labels.replace_button = label;
        self
    }

    /// Style the search field — one
    /// [`InkSurfaceStyle`](openapp_widget::InkSurfaceStyle) part: its capsule
    /// (background, border, radius, shadow) and its query / placeholder text's
    /// ink and type size (stock: the field's ink, the Small step). Unset fields
    /// retain their defaults; supplied fields can be reactive.
    pub fn search_field_style(mut self, style: openapp_widget::InkSurfaceStyle) -> Self {
        let (chrome, label) = split_part(style);
        self.search_field_style = chrome;
        self.labels.search = label;
        self
    }

    /// Override the panel style background, border, radius and shadow.
    /// Unset fields retain their defaults; supplied fields can be reactive.
    pub fn panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.panel_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Set the initial query string. Default: empty.
    pub fn query(mut self, query: impl Into<String>) -> Self {
        self.query = query.into();
        self
    }

    /// Set the initial find options. Default
    /// `FindOptions::default()` (case-insensitive substring).
    pub fn options(mut self, opts: FindOptions) -> Self {
        self.options = opts;
        self
    }

    /// Build the bar: the styles, query and options given here, and no find
    /// target, so every query reports no matches.
    pub fn build(self) -> FindBar {
        let mut bar = FindBar::new_no_target();
        bar.labels.set(self.labels);
        bar.panel_style = self.panel_style;
        bar.search_field_style = self.search_field_style;
        bar.replace_button_style = self.replace_button_style;

        // D1 (p6-7-20): seed the query SSOT (the embedded search field's
        // model) from the builder's `.query(...)` seed at build time.
        bar.search_handle.set_text(&self.query);
        bar.options.set(self.options);
        // `new_no_target()` has no bound target, so the find re-run is a
        // no-op regardless of arena; supply an empty one.
        bar.recompute_matches(&WidgetArena::new());
        bar
    }
}

impl Default for FindBarBuilder {
    fn default() -> Self {
        find_bar()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_widget::WidgetInternals;

    struct MutableFindTarget {
        text: RefCell<String>,
        revision: Cell<u64>,
        scrolls: Cell<usize>,
    }
    impl Findable for MutableFindTarget {
        fn find(&self, q: &str, opts: FindOptions) -> Vec<FindMatch> {
            crate::findable_impls::find_in(&self.text.borrow(), q, opts)
                .into_iter()
                .map(FindMatch::bytes)
                .collect()
        }
        fn find_revision(&self) -> Option<u64> {
            Some(self.revision.get())
        }
        fn scroll_to(&self, _: FindMatch) {
            self.scrolls.set(self.scrolls.get() + 1);
        }
        fn find_text_len(&self) -> Option<usize> {
            Some(self.text.borrow().len())
        }
        fn replace(&self, m: FindMatch, text: &str) -> bool {
            self.text
                .borrow_mut()
                .replace_range(m.byte_range().unwrap(), text);
            self.revision.set(self.revision.get() + 1);
            true
        }
    }
    #[test]
    fn replacement_refreshes_changed_targets_and_advances_past_accepted_text() {
        openapp_test_worker::on_main(|| {
            let target = Rc::new(MutableFindTarget {
                text: RefCell::new("foo foo".into()),
                revision: Cell::new(0),
                scrolls: Cell::new(0),
            });
            let mut bar = find_bar().build();
            bar.install_target_for_test(target.clone());
            bar.set_search_query_for_test("foo");
            bar.set_replace_text_for_test("foo!");
            let arena = WidgetArena::new();
            assert!(bar.replace_one(&arena));
            assert!(bar.replace_one(&arena));
            assert_eq!(&*target.text.borrow(), "foo! foo!");
            *target.text.borrow_mut() = "bar bar".into();
            target.revision.set(99);
            assert!(!bar.replace_one(&arena));
            assert_eq!(&*target.text.borrow(), "bar bar");
            assert_eq!(bar.match_count_for_test(), 0);
            *target.text.borrow_mut() = "foo".into();
            target.revision.set(100);
            assert!(bar.recompute_if_query_changed(&arena));
            assert_eq!(bar.match_count_for_test(), 1);
        });
    }

    /// A find bar stays open while the user goes on writing.
    #[test]
    fn an_edit_of_the_text_keeps_the_current_match() {
        openapp_test_worker::on_main(|| {
            for (edited, current) in [
                // Before the match, behind it, in it, and over the ones before it.
                ("x one one one one", Some((2, 10..13))),
                ("one one one one x", Some((2, 8..11))),
                ("one one oxne one", Some((2, 13..16))),
                ("one one one oxne", Some((2, 8..11))),
                ("two one one", Some((0, 4..7))),
                ("one new one one one", Some((2, 12..15))),
                ("one one", Some((1, 4..7))),
                ("none", Some((0, 1..4))),
                ("two", None),
            ] {
                let target = Rc::new(MutableFindTarget {
                    text: RefCell::new("one one one one".into()),
                    revision: Cell::new(0),
                    scrolls: Cell::new(0),
                });
                let mut bar = find_bar().build();
                bar.install_target_for_test(target.clone());
                bar.set_search_query_for_test("one");
                bar.find_next_for_test();
                bar.find_next_for_test();
                let scrolls = target.scrolls.get();
                *target.text.borrow_mut() = edited.into();
                target.revision.set(1);
                bar.recompute_if_query_changed(&WidgetArena::new());
                let found = bar.current_index.peek().map(|at| {
                    let range = bar.matches.peek()[at].byte_range();
                    (at, range.expect("a place in the text"))
                });
                assert_eq!(found, current, "{edited}");
                assert_eq!(target.scrolls.get(), scrolls, "{edited}");
            }
        });
    }

    /// Smoke test: builder constructs a FindBar. (No widget signals;
    /// FindBar itself does not allocate signals — the `version`
    /// signal is on the bound TextField/TextArea, not on the bar.)
    #[test]
    fn find_bar_constructs_via_builder() {
        let bar = find_bar().build();
        assert_eq!(bar.options_for_test(), FindOptions::default());
        assert_eq!(bar.query_for_test(), "");
    }

    /// Builder reachability: `query` propagates to the constructed bar.
    #[test]
    fn find_bar_initial_query_renders_in_search_input() {
        let bar = find_bar().query("foo").build();
        assert_eq!(bar.query_for_test(), "foo");
    }

    /// Esc dismisses the bar — the FindBarOverlay's `dismiss` is the
    /// runtime-side hook. This test asserts it's a no-panic path
    /// even with no target installed.
    #[test]
    fn find_bar_esc_key_signals_dismiss() {
        let mut bar = find_bar().build();
        bar.dismiss_for_test();
        // No target — dismiss is a no-op path.
    }

    /// Default `FindOptions` is case-insensitive, no whole-word, no regex.
    #[test]
    fn find_options_default_is_case_insensitive_no_whole_word_no_regex() {
        let opts = FindOptions::default();
        assert!(!opts.case_sensitive);
        assert!(!opts.whole_word);
        assert!(!opts.regex);
    }

    /// `regex: true` compiles the
    /// query as a regular expression and matches via the production `find_in`
    /// engine.
    ///
    /// The target is a REAL `Text` widget whose `Findable::find` routes through
    /// the production `find_in` chokepoint — NOT a literal `match_indices`
    /// double — so the regex is genuinely compiled and matched here, not faked.
    #[test]
    fn find_options_regex_matches_via_production_engine() {
        let mut bar = find_bar().build();
        // `text("abc")`'s `Findable::find` routes through the production engine.
        bar.install_target_for_test(Rc::new(crate::text::text("abc")));

        // regex=true: the pattern `a.c` (`.` = any char) matches `abc` once.
        bar.set_options_for_test(FindOptions::default().with_regex(true));
        bar.set_search_query_for_test("a.c");
        assert_eq!(
            bar.match_count_for_test(),
            1,
            "p64-19: regex `a.c` must match `abc` exactly once via the \
             production engine"
        );

        // Counter-arm: the SAME query as a LITERAL is absent from `abc`, so the
        // non-regex path must find 0 — proving the regex match came from genuine
        // regex compilation, not a substring leak.
        bar.set_options_for_test(FindOptions::default().with_regex(false));
        bar.set_search_query_for_test("a.c");
        assert_eq!(
            bar.match_count_for_test(),
            0,
            "p64-19 counter-arm: literal `a.c` does not occur in `abc`, so \
             regex:false must find 0 matches"
        );
    }

    /// By default, bare-`String`-bound widgets get a no-op
    /// transaction. The bracket pair is harmless.
    #[test]
    fn replace_all_transaction_noop_for_bare_string_model() {
        struct BareString {
            text: RefCell<String>,
        }
        impl Findable for BareString {
            fn find(&self, q: &str, _o: FindOptions) -> Vec<FindMatch> {
                self.text
                    .borrow()
                    .match_indices(q)
                    .map(|(i, _)| FindMatch::bytes(i..i + q.len()))
                    .collect()
            }
            fn replace(&self, m: FindMatch, with: &str) -> bool {
                let range = m.byte_range().expect("bytes anchor");
                let mut t = self.text.borrow_mut();
                if range.end > t.len() {
                    return false;
                }
                t.replace_range(range, with);
                true
            }
            // findable-v2: highlight_match / scroll_to / clear_find_highlights
            // + transaction methods all default (no-op).
        }
        let target = Rc::new(BareString {
            text: RefCell::new("foo bar foo bar foo".to_string()),
        });
        let mut bar = find_bar().build();
        bar.install_target_for_test(target.clone());
        let count = bar.replace_all_for_test("foo", "X");
        assert_eq!(count, 3);
        assert_eq!(target.text.borrow().as_str(), "X bar X bar X");
    }

    // w5-148: the registry-only tests (§9.9.1 double-map lockstep, repeated
    // registration) moved with the type to `openapp_widget::findable_registry`.

    struct DirectProbe {
        text: Rc<RefCell<String>>,
        excluded: Rc<Cell<bool>>,
    }
    impl Renderable for DirectProbe {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for DirectProbe {
        // Heat 3 / U5-1 c — no size of its own.
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn as_findable(&self) -> Option<&dyn Findable> {
            Some(self)
        }
        fn find_participation(&self) -> FindParticipation {
            if self.excluded.get() {
                FindParticipation::Excluded
            } else {
                FindParticipation::Auto
            }
        }
    }
    impl Findable for DirectProbe {
        fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
            crate::findable_impls::find_in(&self.text.borrow(), query, opts)
                .into_iter()
                .map(FindMatch::bytes)
                .collect()
        }
        fn replace(&self, anchor: FindMatch, with: &str) -> bool {
            let Some(range) = anchor.byte_range() else {
                return false;
            };
            self.text.borrow_mut().replace_range(range, with);
            true
        }
    }
    fn probe_arena() -> WidgetArena {
        WidgetArena::with_registry(Box::new(openapp_widget::NoopTextModelRegistry))
    }
    fn add_probe(
        arena: &mut WidgetArena,
        excluded: bool,
    ) -> (WidgetId, Rc<RefCell<String>>, Rc<Cell<bool>>) {
        let text = Rc::new(RefCell::new("one two one".to_string()));
        let excluded = Rc::new(Cell::new(excluded));
        let (id, _) = arena.insert(Box::new(DirectProbe {
            text: text.clone(),
            excluded: excluded.clone(),
        }));
        (id, text, excluded)
    }
    #[test]
    fn direct_capability_is_indexed_without_widget_hook() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, _, _) = add_probe(&mut arena, false);
            assert!(arena.findable_registry().findable_id_for(id).is_some());
            assert_eq!(arena.findable_registry().count(), 1);
        });
    }
    #[test]
    fn excluded_direct_capability_is_indexed_but_not_searchable() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, _) = add_probe(&mut arena, true);
            assert!(arena.findable_registry().findable_id_for(id).is_some());
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            bar.set_search_query(&arena, "one");
            assert_eq!(bar.match_count_for_test(), 0);
            assert_eq!(bar.replace_all(&arena, "one", "leaked"), 0);
            assert_eq!(&*text.borrow(), "one two one");
        });
    }
    #[test]
    fn changing_find_participation_preserves_identity_and_controls_live_replacement() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, excluded) = add_probe(&mut arena, true);
            let identity = arena.findable_registry().findable_id_for(id).unwrap();
            excluded.set(false);
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            bar.set_search_query(&arena, "one");
            assert_eq!(bar.match_count_for_test(), 2);
            excluded.set(true);
            assert_eq!(bar.replace_all(&arena, "one", "blocked"), 0);
            assert_eq!(&*text.borrow(), "one two one");
            excluded.set(false);
            assert_eq!(bar.replace_all(&arena, "one", "allowed"), 2);
            assert_eq!(&*text.borrow(), "allowed two allowed");
            assert_eq!(
                arena.findable_registry().findable_id_for(id),
                Some(identity)
            );
            assert_eq!(arena.findable_registry().count(), 1);
            drop(arena.remove(id));
            assert_eq!(arena.findable_registry().count(), 0);
        });
    }
    #[test]
    fn removing_direct_capability_retires_identity() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, _, _) = add_probe(&mut arena, false);
            drop(arena.remove(id));
            assert_eq!(arena.findable_registry().count(), 0);
            assert!(arena.findable_registry().findable_id_for(id).is_none());
        });
    }
    #[test]
    fn cold_direct_custom_target_can_replace_without_selected_match() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, _) = add_probe(&mut arena, false);
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            assert_eq!(bar.replace_all(&arena, "one", "three"), 2);
            assert_eq!(&*text.borrow(), "three two three");
        });
    }
    #[test]
    fn live_find_target_observes_edits_after_creation() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, _) = add_probe(&mut arena, false);
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            *text.borrow_mut() = "new new new".to_string();
            bar.set_search_query(&arena, "new");
            assert_eq!(bar.match_count_for_test(), 3);
        });
    }
    #[test]
    fn live_find_target_respects_changed_exclusion() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, excluded) = add_probe(&mut arena, false);
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            excluded.set(true);
            assert_eq!(bar.replace_all(&arena, "one", "secret"), 0);
            assert_eq!(&*text.borrow(), "one two one");
        });
    }
    #[test]
    fn live_find_target_does_not_keep_removed_widget_alive() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, _) = add_probe(&mut arena, false);
            let weak = Rc::downgrade(&text);
            drop(text);
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            drop(arena.remove(id));
            assert!(weak.upgrade().is_none());
            assert_eq!(bar.replace_all(&arena, "one", "gone"), 0);
        });
    }
    #[test]
    fn remounted_widget_does_not_revive_old_target() {
        crate::test_worker::on_main(|| {
            let mut arena = probe_arena();
            let (id, text, _) = add_probe(&mut arena, false);
            let mut owner = find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            let widget = arena.remove(id).unwrap();
            let (new_id, _) = arena.insert_dyn(widget);
            assert_ne!(id, new_id);
            assert_eq!(bar.replace_all(&arena, "one", "gone"), 0);
            assert_eq!(&*text.borrow(), "one two one");
            assert_eq!(arena.findable_registry().count(), 1);
        });
    }
    #[test]
    fn find_target_cannot_resolve_in_another_arena() {
        crate::test_worker::on_main(|| {
            let mut first = probe_arena();
            let mut second = probe_arena();
            let (id, _, _) = add_probe(&mut first, false);
            let (_, text, _) = add_probe(&mut second, false);
            let mut owner = find_bar_surface(&first, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner
                    .as_mut()
                    .as_find_bar_overlay_mut()
                    .expect("factory widget exposes its controller"),
            );
            assert_eq!(bar.replace_all(&second, "one", "wrong"), 0);
            assert_eq!(&*text.borrow(), "one two one");
        });
    }
}

#[cfg(test)]
mod direct_region_contract {
    use super::*;
    fn bounds(w: f32, h: f32) -> Rect {
        Rect {
            origin: Point::new(17.0, 23.0),
            size: Size {
                width: w,
                height: h,
            },
        }
    }
    fn inside(parent: Rect, child: Rect) {
        assert!(child.origin.x >= parent.origin.x && child.origin.y >= parent.origin.y);
        assert!(child.size.width >= 0.0 && child.size.height >= 0.0);
        assert!(child.origin.x + child.size.width <= parent.origin.x + parent.size.width + 0.001);
        assert!(child.origin.y + child.size.height <= parent.origin.y + parent.size.height + 0.001);
    }

    #[test]
    fn direct_region_replace_order() {
        let b = bounds(700.0, BAR_HEIGHT + REPLACE_ROW_HEIGHT);
        let sp = FindBarMetrics::from_ramp(&openapp_style::SpacingScale::baseline());
        let (a, r, f) = replace_regions(b, (REPLACE_BTN_WIDTH, REPLACE_ALL_BTN_WIDTH), sp);
        assert_eq!(a.size.width, REPLACE_ALL_BTN_WIDTH);
        assert_eq!(r.size.width, REPLACE_BTN_WIDTH);
        assert_eq!(r.origin.x + r.size.width + sp.gap, a.origin.x);
        assert_eq!(f.origin.x + f.size.width + sp.pad, r.origin.x);
        inside(b, a);
        inside(b, r);
        inside(b, f);
    }
    #[test]
    fn direct_region_find_tiny() {
        for w in [0.0, 3.0, 50.0, 100.0] {
            for h in [0.0, 3.0, BAR_HEIGHT, 80.0] {
                let b = bounds(w, h);
                let sp = FindBarMetrics::from_ramp(&openapp_style::SpacingScale::baseline());
                let (a, r, f) = replace_regions(b, (REPLACE_BTN_WIDTH, REPLACE_ALL_BTN_WIDTH), sp);
                for c in [a, r, f, compute_search_field_rect(b, sp)] {
                    inside(b, c);
                }
            }
        }
    }
}

#[cfg(test)]
mod border_integration_tests {
    use super::*;
    fn edge(width: f32) -> openapp_widget::SurfaceStyle {
        openapp_widget::SurfaceStyle::new()
            .border(openapp_style::Border::solid(width, Color::default()))
    }
    #[test]
    fn search_content_reserves_live_surface_border() {
        crate::test_worker::on_main(|| {
            let bar = Rect::new(10.0, 20.0, 650.0, 90.0);
            let a = find_bar()
                .search_field_style(openapp_widget::InkSurfaceStyle::default().surface(edge(0.0)))
                .build();
            let b = find_bar()
                .search_field_style(openapp_widget::InkSurfaceStyle::default().surface(edge(6.0)))
                .build();
            let source = Signal::new(Some(bar));
            a.geometry_bounds.bind(source.read_only());
            b.geometry_bounds.bind(source.read_only());
            let a = a.search_text_field_rect(openapp_geo::LayoutDirection::Ltr, bar);
            let b = b.search_text_field_rect(openapp_geo::LayoutDirection::Ltr, bar);
            assert_eq!(b.origin.x, a.origin.x + 6.0);
            assert_eq!(b.size.width, a.size.width - 12.0);
        });
    }
    #[test]
    fn panel_border_moves_search_region_and_cannot_be_clicked_as_content() {
        crate::test_worker::on_main(|| {
            let bar = Rect::new(10.0, 20.0, 650.0, 90.0);
            let a = find_bar().panel_style(edge(0.0)).build();
            let b = find_bar().panel_style(edge(6.0)).build();
            let source = Signal::new(Some(bar));
            a.geometry_bounds.bind(source.read_only());
            b.geometry_bounds.bind(source.read_only());
            let a = a
                .region_rect(
                    openapp_geo::LayoutDirection::Ltr,
                    bar,
                    FindBarRegion::SearchField,
                    true,
                )
                .unwrap();
            let b = b
                .region_rect(
                    openapp_geo::LayoutDirection::Ltr,
                    bar,
                    FindBarRegion::SearchField,
                    true,
                )
                .unwrap();
            assert_eq!(b.origin.x, a.origin.x + 6.0);
            assert_eq!(b.size.width, a.size.width - 12.0);
        });
    }
}

#[cfg(test)]
mod border_ink_followup_tests {
    use super::*;
    fn edge(width: f32) -> openapp_widget::SurfaceStyle {
        openapp_widget::SurfaceStyle::new()
            .border(openapp_style::Border::solid(width, Color::default()))
    }
    #[test]
    fn replacement_button_border_reserves_space_for_the_label() {
        crate::test_worker::on_main(|| {
            let a = find_bar()
                .replace_button_style(openapp_widget::InkSurfaceStyle::default().surface(edge(0.0)))
                .build();
            let b = find_bar()
                .replace_button_style(
                    openapp_widget::InkSurfaceStyle::default().surface(edge(50.0)),
                )
                .build();
            let a = a.replace_button_widths();
            let b = b.replace_button_widths();
            assert!(
                b.0 > a.0 + 60.0 && b.1 > a.1 + 60.0,
                "a thick border must not consume the label's whole reservation: {a:?} -> {b:?}"
            );
        });
    }
    #[test]
    fn counter_part_size_is_what_the_counter_reserve_measures() {
        crate::test_worker::on_main(|| {
            let big = || openapp_widget::LabelStyle::new().font_size(40.0);
            let reserve = |mut bar: FindBar| {
                bar.set_search_query_for_test("missing");
                bar.counter_reserve()
            };
            let unset = reserve(FindBar::new_no_target());
            let built = reserve(find_bar().counter_style(big()).build());
            assert!(
                built > unset,
                "the counter part's 40 pt size must widen its reserve: {unset} -> {built}"
            );
        });
    }
    #[test]
    fn counter_ink_centers_in_the_same_bordered_field_as_its_region() {
        crate::test_worker::on_main(|| {
            use openapp_paint::test_support::mock::MockPainter;
            let mut bar = find_bar()
                .panel_style(edge(8.0))
                .search_field_style(openapp_widget::InkSurfaceStyle::default().surface(edge(6.0)))
                .build();
            bar.set_search_query_for_test("missing");
            bar.replace_mode.set(true);
            let viewport = Rect::new(0.0, 0.0, 900.0, 180.0);
            let source = Signal::new(Some(viewport));
            let owner = openapp_widget::DetachedPaintFixture::new(
                openapp_widget::GeometryBinding::detached(
                    source.read_only(),
                    Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
                ),
            );
            let _geometry_binding = bar.overlay_geometry().unwrap().bind(owner.binding());
            let outer = compute_bar_rect(viewport, true, bar.spacing());
            let field = bar.field_content_rect(
                bar.search_surface_rect(openapp_geo::LayoutDirection::Ltr, outer),
                false,
            );
            let arena = WidgetArena::new();
            let id = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let mut painter = MockPainter::new();
            let mut ctx = PaintCtx::new(
                &mut painter,
                openapp_style::ComputedStyle::root_default(),
                1.0,
                id,
                &arena,
            );
            owner.paint(&mut ctx, &bar);
            let record = painter
                .paragraph_records
                .first()
                .expect("counter is the first painted paragraph while embedded fields are cold");
            let (origin, size) = (record.origin, record.intrinsic_size);
            // w3-06 RE-POINT (not a weakening): the counter centres its CAP
            // BAND in the field, so that is the band to compare.
            let (trim_top, trim_bottom) = record.trim_insets;
            let cap_centre = origin.y + trim_top + (size.height - trim_top - trim_bottom) * 0.5;
            assert!(
                (cap_centre - (field.origin.y + field.size.height * 0.5)).abs() < 0.01,
                "counter cap band {cap_centre} vs field centre {}",
                field.origin.y + field.size.height * 0.5
            );
            // Within half a text-grid step: `origin_in` snaps the origin.
            let (right, want) = (
                origin.x + size.width,
                field.origin.x + field.size.width - 14.0,
            );
            assert!(
                (right - want).abs() <= openapp_paint::TEXT_GRID_STEP * 0.5,
                "counter right edge {right} vs {want}"
            );
        });
    }
}

#[cfg(test)]
mod visual_phase_controls {
    use super::*;
    use openapp_geo::space::{Local, Rect as LocalRect};
    use openapp_geo::LayoutDirection;
    fn old_reflect(
        direction: LayoutDirection,
        region: LocalRect<Local>,
        rect: LocalRect<Local>,
    ) -> LocalRect<Local> {
        if !direction.is_rtl() {
            return rect;
        }
        LocalRect::new(
            region.origin.x
                + (region.size.width - rect.size.width - (rect.origin.x - region.origin.x)),
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        )
    }
    #[test]
    fn actual_child_focus_transfer_moves_the_stock_ring_without_parent_focus_change() {
        use openapp_platform::UiEvent;
        use openapp_widget::WidgetApp;
        openapp_widgets_testkit::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            crate::install_bundled_widget_catalog_if_absent();
            let theme = openapp_style::Theme::light();
            let app = WidgetApp::new(|| {
                WidgetApp::root(
                    crate::text_area(EditHistory::new(openapp_text::GapBuffer::new())).build(),
                )
            })
            .theme(Signal::new(theme.clone()))
            .with_find_bar(crate::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 800.0,
                    height: 300.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.press_key(openapp_platform::Key::Tab);
            let window = h.app().primary_window();
            openapp_platform::window::empty_window_handle_for_test_support(window)
                .find_bar()
                .show_replace();
            let _ = h.dispatch_event(&UiEvent::FocusGained);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (bar_id, query, replace, query_box, replace_box) = {
                let rt = h.app().runtime(window).unwrap();
                let arena = rt.arena();
                let roots: Vec<_> = rt
                    .live_geometry_roots_for_test()
                    .into_iter()
                    .filter(|id| {
                        arena
                            .get(*id)
                            .is_some_and(|node| (node as &dyn std::any::Any).is::<FindBar>())
                    })
                    .collect();
                assert_eq!(roots.len(), 1);
                let id = roots[0];
                let bar = (arena.get(id).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<FindBar>()
                    .unwrap();
                assert!(bar.replace_mode.get());
                let bounds = rt.bounds_for_test_support().get(id).unwrap();
                let query_box = bar.search_surface_rect(LayoutDirection::Ltr, bounds);
                let replace_box = bar
                    .region_rect(
                        LayoutDirection::Ltr,
                        bounds,
                        FindBarRegion::ReplaceField,
                        true,
                    )
                    .unwrap();
                (
                    id,
                    bar.search_field_id.get().unwrap(),
                    bar.replace_field_id.get().unwrap(),
                    rt.committed_rect_to_window_for_test(id, query_box).unwrap(),
                    rt.committed_rect_to_window_for_test(id, replace_box)
                        .unwrap(),
                )
            };
            let ink = crate::pseudo_state_paint::text_family_focus(
                crate::pseudo_state_paint::PseudoStateRead::from_bits(
                    openapp_widget::pseudo::FOCUS,
                ),
                &theme,
            )
            .ring
            .color;
            let count = |bytes: &[u8], rect: openapp_geo::Rect| {
                let mut pixels = 0;
                for y in rect.origin.y.ceil() as usize
                    ..(rect.origin.y + rect.size.height).floor() as usize
                {
                    for x in rect.origin.x.ceil() as usize
                        ..(rect.origin.x + rect.size.width).floor() as usize
                    {
                        let p = &bytes[(y * 800 + x) * 4..(y * 800 + x) * 4 + 4];
                        if p == [ink.r(), ink.g(), ink.b(), ink.a()] {
                            pixels += 1;
                        }
                    }
                }
                pixels
            };
            let mut parent_bits = None;
            for (target, active, inactive) in [
                (query, query_box, replace_box),
                (replace, replace_box, query_box),
                (query, query_box, replace_box),
            ] {
                let field = h.widget_bounds(target).expect("actual field allocation");
                let _ = h.click_at(openapp_geo::Point::new(
                    field.origin.x + field.size.width * 0.5,
                    field.origin.y + field.size.height * 0.5,
                ));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(h.focused_widget(), Some(target));
                let bytes = h.framebuffer_rgba();
                assert!(
                    count(&bytes, active) > 0,
                    "actual focused child's canonical ring must paint"
                );
                assert_eq!(
                    count(&bytes, inactive),
                    0,
                    "old child ring must disappear on transfer"
                );
                let rt = h.app().runtime(window).unwrap();
                let arena = rt.arena();
                let bits = crate::pseudo_state_paint::PseudoStateRead::read_arena(&arena, bar_id)
                    .focus_within();
                assert!(bits, "bar remains focus-within during child transfer");
                if let Some(old) = parent_bits {
                    assert_eq!(bits, old);
                }
                parent_bits = Some(bits);
            }
        });
    }

    #[test]
    fn first_solve_fields_preserve_nested_physical_padding_without_a_bound_owner() {
        openapp_widgets_testkit::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            let mut bar = FindBar::new_no_target();
            let style = openapp_widget::SurfaceStyle::new().padding(openapp_geo::Insets {
                left: 11.0,
                right: 37.0,
                top: 3.0,
                bottom: 5.0,
            });
            bar.search_field_style = openapp_widget::SurfaceChrome::new(style.clone());
            bar.replace_field_style = openapp_widget::SurfaceChrome::new(style);
            assert!(
                bar.geometry_bounds.get().is_none(),
                "first solve has no fabricated mounted owner"
            );
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                for width in [0.0, 20.0, 75.0, 600.0] {
                    for origin in [0.0, 13.25] {
                        let bounds = LocalRect::new(origin, 7.5, width, 90.0);
                        let content = bar.panel_content_rect(bounds);
                        for replace in [false, true] {
                            let logical = if replace {
                                compute_replace_field_rect(
                                    content,
                                    bar.replace_button_widths(),
                                    bar.spacing(),
                                )
                            } else {
                                compute_search_field_rect(content, bar.spacing())
                            };
                            let surface = old_reflect(direction, content, logical);
                            let mut field = bar.field_content_rect(surface, replace);
                            if !replace {
                                let original = field;
                                field.size.width =
                                    (field.size.width - bar.counter_reserve()).max(0.0);
                                field = old_reflect(direction, original, field);
                            }
                            let inset = openapp_geo::ContentInsets::new(openapp_geo::Insets {
                                left: FIELD_TEXT_LEFT_INSET,
                                right: bar.spacing().gap,
                                ..openapp_geo::Insets::ZERO
                            })
                            .content_rect(field);
                            // w5-172: the field's line box.
                            let height =
                                bar.field_line_box(replace).min(inset.size.height).max(0.0);
                            let expected = old_reflect(
                                direction,
                                field,
                                LocalRect::new(
                                    inset.origin.x,
                                    inset.origin.y + (inset.size.height - height) * 0.5,
                                    inset.size.width,
                                    height,
                                ),
                            );
                            let actual = bar.structural_field_region(direction, bounds, replace);
                            assert_eq!((actual.origin.x, actual.origin.y, actual.size),
                                (expected.origin.x, expected.origin.y, expected.size),
                                "first solve {direction:?} width={width} origin={origin} replace={replace}");
                        }
                    }
                }
            }
        });
    }
    #[test]
    fn pre_solve_bar_region_is_directional_before_binding_and_explicit_binding_uses_real_offset() {
        openapp_widgets_testkit::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            let bar = FindBar::new_no_target();
            let viewport = Size {
                width: 800.0,
                height: 500.0,
            };
            let ltr = bar.anchored_bar_region(LayoutDirection::Ltr, viewport);
            let rtl = bar.anchored_bar_region(LayoutDirection::Rtl, viewport);
            assert_eq!(rtl.origin.x, viewport.width - ltr.size.width - ltr.origin.x);
            assert_eq!(rtl.origin.y, ltr.origin.y);
            assert_eq!(rtl.size, ltr.size);
            assert!(bar.geometry_bounds.get().is_none());
            let bounds = Signal::new(Some(Rect::new(
                31.0 + rtl.origin.x,
                47.0 + rtl.origin.y,
                rtl.size.width,
                rtl.size.height,
            )));
            let direction = Signal::new(LayoutDirection::Rtl);
            let lifetime =
                bar.overlay_geometry()
                    .unwrap()
                    .bind(openapp_widget::GeometryBinding::detached(
                        bounds.read_only(),
                        direction.read_only(),
                    ));
            let actual = bar.bar_rect(
                LayoutDirection::Rtl,
                Rect::new(31.0, 47.0, viewport.width, viewport.height),
                false,
            );
            assert_eq!(
                actual,
                bounds.peek().unwrap(),
                "real offset allocation agrees with pre-solve region placement"
            );
            // Retain the actual binding owner for the fixture lifetime. Production
            // withdrawal is tested by the shared GeometryMount retirement controls.
            drop(lifetime);
        });
    }
    #[test]
    fn chrome_floor_is_fixed_band_not_child_width_plus_chrome_and_layout_respects_constraints() {
        openapp_widgets_testkit::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            let bar = FindBar::new_no_target();
            let style = openapp_style::ComputedStyle::root_default();
            for (replace, expected_h) in [(false, 36.0), (true, 72.0)] {
                bar.replace_mode.set(replace);
                let expected = Size {
                    width: 400.0,
                    height: expected_h,
                };
                assert!(
                    matches!(
                        bar.taffy_style_contribution(),
                        Some(
                            openapp_widget::TaffyStyleContribution::StructuralContainer {
                                own_size: openapp_widget::OwnSize::Measured,
                                ..
                            }
                        )
                    ),
                    "FindBar owns its chrome measurement, not a hard minimum"
                );
                assert!(
                    bar.content_floor().is_none(),
                    "measured chrome is its own floor"
                );
                let measure = bar
                    .measure_context(&openapp_widget::MeasureCtx::new(
                        &style,
                        openapp_geo::LayoutDirection::Ltr,
                        1.0,
                    ))
                    .expect("actual chrome producer");
                assert_eq!(
                    measure(openapp_widget::MeasureInput::new(None, None)).size,
                    expected
                );
                for width in [0.0_f32, 120.0, 296.0, 336.0, 400.0, 800.0] {
                    assert_eq!(
                        measure(openapp_widget::MeasureInput::new(Some(width), None)).size,
                        Size {
                            width: width.min(400.0),
                            height: expected_h
                        }
                    );
                    let placement = bar
                        .overlay_structural_placement(
                            LayoutDirection::Rtl,
                            measure(openapp_widget::MeasureInput::new(Some(width), None)).size,
                        )
                        .expect("actual structural producer");
                    assert_eq!(
                        placement.own_size,
                        Some(measure(openapp_widget::MeasureInput::new(Some(width), None)).size)
                    );
                }
                // w5-143 preserves the chrome preference above but constrains
                // its actual anchored allocation to the two 12px margins.
                let viewport = Size {
                    width: 320.0,
                    height: 240.0,
                };
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    let region = bar.anchored_bar_region(direction, viewport);
                    assert_eq!(
                        region.size,
                        Size {
                            width: 296.0,
                            height: expected_h
                        }
                    );
                    assert_eq!(region.origin.x, 12.0);
                    assert_eq!(viewport.width - region.origin.x - region.size.width, 12.0);
                }
            }
        });
    }
}

// One participant receipt combines original owner, revision and fallback text.
