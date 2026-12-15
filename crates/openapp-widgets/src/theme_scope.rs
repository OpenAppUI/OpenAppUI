//! [`ThemeScope`] — the `with_theme(spec, child)` cascade scope.
//!
//! A `ThemeScope` re-roots BOTH theme cascade channels for the subtree it
//! wraps: the structural cascade re-roots at the scope's
//! [`openapp_style::ScopedTheme::root`] (channel 1) and
//! `PaintCtx::app_theme` swaps to the scope's resolved
//! [`openapp_style::ScopedTheme::theme`] (channel 2). The mechanism is a
//! dual-channel bracket the runtime's `paint_subtree` installs at any node
//! whose [`openapp_widget::WidgetInternals::theme_scope`] hook returns `Some(_)` —
//! `ThemeScope` is the SOLE production implementor of that hook.
//!
//! # Resolution model (signals-first, resolve-exactly-once)
//!
//! The payload is a [`MaybeSignal<ThemeSpec>`](openapp_widget::MaybeSignal).
//! ONE widget-owned effect (installed at
//! [`openapp_widget::Widget::register_children`] — the NumberField
//! precedent, an [`EffectHandle`] field disposed with the widget) reads the
//! payload, dedups on [`ThemeSpec`]'s `PartialEq`, resolves via the SOLE
//! resolver ([`openapp_style::ScopedTheme::resolve`]), caches the resulting
//! `Rc<ScopedTheme>`, then classifies the delta with
//! [`openapp_style::theme_diff_tag`] and bumps two rev signals —
//! `scope_paint_rev` on ANY visible change, `scope_layout_rev` only on a
//! `LayoutAffecting` change. The hook ([`Self::theme_scope`]) is a pure PEEK of
//! that cache (no signal reads); the scope's own `paint()` body reads
//! `scope_paint_rev` under the runtime's `PaintOnly` tracking guard so a future
//! rev bump paint-dirties this node. Resolution happens ONCE per distinct spec
//! (never per frame) — witnessed by `seam_theme_scope_exact_once_resolution`.
//!
//! # Arena-parented, layout-transparent
//!
//! `ThemeScope` is an **arena-parented** wrapper (Entry-1 trap: the child is
//! drained into the [`WidgetArena`] at `register_children`, NOT held inline —
//! so arena-only reactive `dynamic`/`for_each` descendants are NOT severed) and
//! a **layout-transparent** one: its contribution is the transparent
//! pass-through (`FillContainer { pass_through: true }`), so the layout styles
//! its child as if it sat on the scope's parent line, the scope takes the
//! child's flex-item style, and the child fills the scope — the scope IS its
//! child's box. It forwards
//!
//! # Effect install site
//!
//! The effect install lives in ONE private
//! [`Self::install_resolve_effect`] fn called from `register_children`, so
//! the call site can move to construction without touching the effect.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_signals::{guarded_root_effect, EffectHandle, Signal};
use openapp_style::{deliver_theme_delta, AccessibilityPreferences, ScopedTheme, Theme, ThemeSpec};
use openapp_widget::{
    LayoutStyle, MaybeSignal, PaintCtx, Renderable, TaffyStyleContribution, Widget, WidgetArena,
};

use openapp_widget::ChildSlot;

/// A cascade scope: re-roots BOTH theme channels of its wrapped subtree to a
/// [`ThemeSpec`], resolved once behind an [`openapp_style::ScopedTheme`].
///
/// Build via [`with_theme`]. Place it anywhere in a widget tree — a header
/// band, a side panel, a whole window region — to give everything inside a
/// self-contained theme (dark chrome over a light window, a branded surface
/// color, …) with pseudo-states (hover/press/disabled) recoloring coherently
/// for free. Explicit per-widget `.style(..)` still wins.
///
/// ```no_run
/// use openapp_widgets::{with_theme, container};
/// use openapp_style::ThemeSpec;
///
/// let _band = with_theme(
///     ThemeSpec::for_surface(openapp_paint::Color::rgb(0x3f, 0x76, 0xb6)),
///     container(),
/// );
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct ThemeScope {
    /// The theme payload, taken into the resolve effect at
    /// [`Self::install_resolve_effect`]. `None` after the effect is installed
    /// (or if this scope was never registered).
    payload: Option<MaybeSignal<ThemeSpec>>,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,
    /// The registered arena id of the wrapped child (`None` until
    /// `register_children` runs, or if the scope wraps nothing).
    /// The cached resolved theme — written by the resolve effect, PEEKED by
    /// [`Self::theme_scope`]. `None` until the effect first runs (which happens
    /// at `register_children`, before any paint), so a mounted scope always
    /// yields `Some`.
    resolved: Rc<RefCell<Option<Rc<ScopedTheme>>>>,
    /// Paint-dirty rev — bumped by the effect on ANY visible theme change; read
    /// by [`Self::paint`] under the runtime's `PaintOnly` guard so a bump
    /// paint-dirties this node; the damage is then what the scoped subtree
    /// paints (every descendant's bounds and overflow — the runtime's
    /// `DescendantReach::ThemeScope` walk).
    scope_paint_rev: Signal<u64>,
    /// Layout-dirty rev — bumped by the effect only on a `LayoutAffecting`
    /// change. The reconcile-side tracked read that consumes it is C7; C6 only
    /// writes it.
    scope_layout_rev: Signal<u64>,
    /// Number of REAL resolutions this scope has performed (post-dedup). Read
    /// by the `#[doc(hidden)]` [`Self::__resolve_count`] test accessor; pinned
    /// by `seam_theme_scope_exact_once_resolution`.
    resolve_count: Rc<Cell<u64>>,
    /// This scope's own canonical [`WidgetId`], bound by the arena at insert
    /// time via `the retired widget_id_sink` (the SceneView scar). Its one reader is
    /// the arena-sole-owner paint tripwire (`PaintCtx::dispatch_paint`).
    /// Keeps the resolve effect alive for this widget's lifetime; disposed on
    /// drop (the NumberField pattern).
    _resolve_effect: Option<EffectHandle>,
    /// Declared sizing — default-empty, so a bare
    /// `with_theme(..)` stays the transparent own-size-none wrapper.
    sizing: openapp_widget::LayoutStyle,
}

/// Wrap `child` in a cascade [`ThemeScope`] driven by `spec`. Everything inside
/// re-roots BOTH theme channels to the resolved [`ThemeSpec`].
///
/// `spec` accepts a static [`ThemeSpec`], a `Signal<ThemeSpec>`, or any
/// `impl Into<MaybeSignal<ThemeSpec>>` — a reactive payload re-resolves the
/// scope on change (paint-only for a color change, re-measure for a
/// layout-affecting one).
///
/// # Inside popups, dialogs, and virtualized rows
///
/// A `with_theme` placed **inside** detached overlay content is honoured: the
/// migrated overlay passes (the popup non-find-bar pass, the modal-dialog pass,
/// the grid-cell-editor pass) descend their committed subtree through the same
/// scope-aware `paint_subtree` walk the connected tree uses, so a registered
/// `ThemeScope` in that subtree installs both channels exactly as in-tree. The
/// rows of a virtualized `list_view` / `table_view` / `combobox` /
/// `command_palette` are MOUNTED nodes and take the same
/// walk. Composite fixtures mount their nodes to observe the same two channels.
///
/// # Around an overlay's declaring site
///
/// An overlay inherits the scope of the node that DECLARED it (overlay-cascade:
/// a modal's parent, a popup's mount site, a tooltip's owner, the host of a
/// find bar or grid cell editor) — for its measure, geometry and paint alike.
/// So a `with_theme` around a `Dropdown` themes the dropdown's list too, and a
/// `with_theme` around a subtree themes every modal and popup declared in it.
/// Wrap the overlay's CONTENT instead to theme just that content.
///
/// # What the scope re-roots
///
/// Colour ROLES (`surface`, `primary`, `error`, …) are read from the resolved
/// theme only (`ctx.app_theme()`), so inside the scope every role is the
/// scope's. The cascade root (`ctx.theme`) is rebuilt from the scope's theme
/// too, which also RESETS the INHERITED properties to the scope root: a
/// `color`, font family, font size or other text property set on an ancestor
/// OUTSIDE the scope does not reach a child inside it — the child sees the
/// scope theme's `on_background` ink and type ramp. This is intended: a scope
/// is a fresh theme root. Set such a property inside the scope (on the child or
/// a wrapper within it) to keep it.
pub fn with_theme(spec: impl Into<MaybeSignal<ThemeSpec>>, child: impl Widget) -> ThemeScope {
    // A2-03 — erase via `into_boxed_widget()`, NOT `Box::new(child)`. When
    // `child` is ITSELF a `Box<dyn Widget>` (the natural shape when the themed
    // subtree comes from a helper returning `Box<dyn Widget>`), `Box::new`
    // mints a `Box<Box<dyn Widget>>`: the arena slot is the OUTER box, whose
    // blanket `register_children` is the NON-forwarded no-op, so the inner
    // container's own children are never drained into the arena (they silently
    // lose committed bounds — the double-box severance the sibling erasure
    // sites already avoid). `into_boxed_widget()`'s `Box<dyn Widget>` override
    // returns `self` (single box), so a concrete child boxes once and an
    // already-erased child passes through unwrapped.
    let child = ChildSlot::deferred(child.into_boxed_widget());
    ThemeScope {
        payload: Some(spec.into()),
        child,
        resolved: Rc::new(RefCell::new(None)),
        scope_paint_rev: Signal::new(0),
        scope_layout_rev: Signal::new(0),
        resolve_count: Rc::new(Cell::new(0)),

        _resolve_effect: None,
        sizing: openapp_widget::LayoutStyle::default(),
    }
}

impl ThemeScope {
    /// Install the ONE resolve effect (the NumberField pattern). Idempotent —
    /// a no-op if already installed or if the payload was already taken.
    ///
    /// The effect reads the payload (subscribing when it is a `Signal`/computed
    /// variant), dedups on [`ThemeSpec`]'s `PartialEq`, resolves + caches, then
    /// classifies the delta ([`openapp_style::theme_diff_tag`], through
    /// [`deliver_theme_delta`]) and bumps `scope_paint_rev`
    /// (any diff) + `scope_layout_rev` (`LayoutAffecting` only). The FIRST run
    /// (no prior resolution) bumps nothing — the fresh subtree is already
    /// insert-dirty (SPEC Q5 "At mount"), so first paint/layout renders scoped.
    ///
    /// Kept as ONE private fn so the call site can move from
    /// `register_children` to construction without touching the effect.
    fn install_resolve_effect(&mut self) {
        if self._resolve_effect.is_some() {
            return;
        }
        let Some(payload) = self.payload.take() else {
            return;
        };
        let resolved = Rc::clone(&self.resolved);
        let paint_rev = self.scope_paint_rev.clone();
        let layout_rev = self.scope_layout_rev.clone();
        let count = Rc::clone(&self.resolve_count);
        // Effect-internal dedup memory (persists across the effect's re-runs;
        // NOT shared with the widget — the widget compares nothing).
        let last_spec: RefCell<Option<(ThemeSpec, AccessibilityPreferences)>> = RefCell::new(None);

        let effect = guarded_root_effect(move || {
            // Subscribe the payload (Signal/computed variants) — a write
            // re-runs this effect on the next flush.
            let spec = payload.get();
            // Subscribe the process-global accessibility preferences too — the
            // window root adapts every theme to them (runtime.rs
            // subscribe_theme), so a scope must re-resolve when they flip.
            let prefs = AccessibilityPreferences::signal().get();
            // C4-style PartialEq dedup (mirrors runtime.rs subscribe_theme):
            // a value-equal rewrite is a no-op — no resolve, no rev bump.
            {
                let last = last_spec.borrow();
                if last
                    .as_ref()
                    .is_some_and(|(s, p)| *s == spec && *p == prefs)
                {
                    return;
                }
            }
            // Snapshot the PRIOR resolved theme (for the diff) BEFORE the
            // overwrite. `None` on the first run (mount).
            let old_theme: Option<Rc<Theme>> =
                resolved.borrow().as_ref().map(|st| Rc::clone(&st.theme));
            // SOLE p57 resolver — once per distinct spec.
            let new = Rc::new(ScopedTheme::resolve(spec.clone(), &prefs));
            count.set(count.get().wrapping_add(1));
            let new_theme = Rc::clone(&new.theme);
            *resolved.borrow_mut() = Some(new);
            *last_spec.borrow_mut() = Some((spec, prefs));
            // Deliver invalidation through the two rev signals (they ride the
            // existing runtime tracking guards — no per-descendant fan-out),
            // classified by `theme_diff_tag`, the classifier the window's theme
            // edge shares (w5-131); the delivery is the scope's own.
            deliver_theme_delta(old_theme.as_deref(), &new_theme, &paint_rev, &layout_rev);
        });
        self._resolve_effect = Some(effect);
    }

    /// `#[doc(hidden)]` test accessor — a clone of the shared resolve-count
    /// cell, so a witness can grab it BEFORE moving the scope into the arena
    /// and read the count after paint/flush cycles.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __resolve_count_cell(&self) -> Rc<Cell<u64>> {
        Rc::clone(&self.resolve_count)
    }
}

impl Renderable for ThemeScope {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.scope_paint_rev.get();
    }
}

impl openapp_widget::Sizable for ThemeScope {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for ThemeScope {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ThemeScope"
    }

    fn layout_style(&self) -> LayoutStyle {
        // Transparent wrapper by DEFAULT — an empty `LayoutStyle` delegates to the
        // same `LayoutStyle::default()` shape, so the child's intrinsic size
        // still flows through the own-size-none structural node; a declared
        // `.width()`/`.height()` (phase6.6 A-sizing) now participates.
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// A `ThemeScope` is a PASS-THROUGH: it places its one child over
    /// its whole box and changes nothing but the cascade, so its floor is that
    /// child. `Overlay` (the max over one child) says exactly that.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.child.id()))
    }
    /// The transparent pass-through when a child is registered: the
    /// scope takes its child's flex-item style and the child fills it (see the
    /// module docs). Zero padding, no own visual. `None` when the scope wraps
    /// nothing.
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.child.id().is_none() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(TaffyStyleContribution::IntrinsicFill);
        }
        Some(
            TaffyStyleContribution::fill()
                .with_anchor(openapp_geo::Alignment::TopLeft)
                .with_pass_through(true),
        )
    }

    // The scope is a transparent pass-through; it places nothing.

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Entry-1 trap: drain the child into the ARENA (children-first via
        // `insert_dyn`'s recursive pre-insert hook), NOT held inline — so
        // arena-only reactive `dynamic`/`for_each` descendants stay live.
        self.child.realize(arena);
        // The runtime brackets the mounted subtree with both theme channels.
        // Keep one resolve effect for the scope's reactive payload.
        self.install_resolve_effect();
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}

impl openapp_widget::__private::WidgetProbes for ThemeScope {
    /// The PURE-PEEK theme-scope hook. Returns the
    /// cached [`ScopedTheme`] the effect maintains — NO signal read here.
    /// `paint_subtree` installs the dual-channel bracket when this is `Some`.
    fn theme_scope(&self) -> Option<Rc<ScopedTheme>> {
        self.resolved.borrow().clone()
    }
    /// The reconcile-side TRACKED read of `scope_layout_rev`.
    /// Unlike `Self::theme_scope`
    /// (a signal-free peek), this DOES read the signal — the reconcile calls it
    /// for a covered scope node under a `FieldTag::LayoutAffecting` tracking
    /// guard, so a future LayoutAffecting theme change (the effect bumps
    /// `scope_layout_rev`) marks THIS scope node `layout_dirty` and the layout
    /// pass re-measures the scoped subtree instead of the nothing-dirty skip
    /// gate freezing it. The returned value is the reconcile's per-scope change
    /// discriminant (a bump vs the last pass ⇒ re-measure the descendants).
    fn theme_scope_layout_rev(&self) -> u64 {
        self.scope_layout_rev.get()
    }
    fn theme_scope_paint_rev(&self) -> u64 {
        self.scope_paint_rev.get()
    }
}
