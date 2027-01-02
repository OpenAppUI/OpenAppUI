//! [`Toolbar`] — a horizontal strip of actions that moves the ones that do
//! not fit into an overflow menu.
//!
//! # Surface
//!
//! [`toolbar`] / [`Toolbar::new`], then [`Toolbar::child`] (any widget —
//! typically `button(..).variant(ButtonVariant::Toolbar)`),
//! [`Toolbar::separator`], [`Toolbar::flexible_space`],
//! [`Toolbar::bar_height`], the [`CollapsePriority`] setter,
//! [`Toolbar::overflow_icon`] and [`Toolbar::sticky`]. Padding and background
//! come from the [`Styled`] builders; the role and name from `Accessible`.
//!
//! # Overflow
//!
//! Every layout pass measures the children and spacings; when they exceed
//! the available width, the excess moves into an overflow drawer — a popup,
//! opened from a trailing "More" pill, that lists the overflowed items in a
//! column. Which children move first follows [`CollapsePriority`]:
//!
//! - [`CollapsePriority::RightToLeft`] (default) — trailing children first.
//! - [`CollapsePriority::LeftToRight`] — leading children first.
//! - [`CollapsePriority::IconsFirst`] — icon-shaped children first (a
//!   `Button` at most 48 px wide); falls back to right-to-left when no child
//!   matches.
//!
//! A flexible space consumes residual width and shrinks to zero before any
//! child moves into the overflow.
//!
//! # Theme
//!
//! The backdrop fill derives from the active app [`openapp_style::Theme`]
//! (`theme.background`), so a themed app's chrome follows the theme; override
//! it with the `background` style builder (a static or reactive
//! `Signal<Paint>`). The bottom edge rule and the group separators read
//! `defaults::rule` (the `edge_rule_style` / `separator_style` parts).

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]
use openapp_widget::ChildList;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{Insets, Size, WidgetId};
type Rect = SpaceRect<Committed>;
use openapp_paint::Paint;
use openapp_platform::MouseButton;
use openapp_signals::Signal;
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Popup, PopupAnchor, Renderable, UiEvent, Widget, WidgetArena,
};

use crate::column::Column;

// ─────────────────────────────────────────────────────────────────────
// CollapsePriority — which children to drop first when overflowing
// ─────────────────────────────────────────────────────────────────────

/// Strategy for choosing which children go into overflow first when
/// the toolbar is narrower than its total content width.
///
/// `#[non_exhaustive]` per the framework-wide enum-additivity
/// discipline. Default [`CollapsePriority::RightToLeft`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CollapsePriority {
    /// Drop trailing children first (right-to-left in LTR locales).
    /// Default — matches macOS NSToolbar overflow behavior where
    /// the rightmost item is the first to be hidden.
    #[default]
    RightToLeft,
    /// Drop leading children first (left-to-right in LTR locales).
    LeftToRight,
    /// Prefer dropping icon-shaped children (heuristic: small Button
    /// widgets) before text-shaped ones. The heuristic: a child whose
    /// `Widget::type_name() == "Button"` AND whose measured width is
    /// ≤ 48 logical pixels is treated as icon-shaped. Falls back to
    /// `RightToLeft` for ties.
    IconsFirst,
}

// ─────────────────────────────────────────────────────────────────────
// ToolbarChildKind — internal marker for the special child types
// ─────────────────────────────────────────────────────────────────────

/// Marker for the "special" children — flexible_space and separator —
/// that the toolbar treats differently from user-supplied widgets.
/// Internal; not part of the public surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolbarChildKind {
    /// Regular user-supplied child widget.
    Regular,
    /// `.flexible_space()` sentinel — consumes residual horizontal
    /// space; shrinks to zero before any other child overflows.
    FlexibleSpace,
    /// `.separator()` sentinel — visual divider between groups.
    /// Renders as a 1px vertical rule in `defaults::rule` (painted by the
    /// placeholder itself).
    Separator,
}

// ─────────────────────────────────────────────────────────────────────
// Toolbar — public struct
// ─────────────────────────────────────────────────────────────────────

/// Width allocated for the overflow "More" button when overflow fires.
const OVERFLOW_BUTTON_WIDTH: f32 = 32.0;
/// Width of a separator child (1px hairline + 16px breathing room).
const SEPARATOR_WIDTH: f32 = 9.0;
/// Stock length of a group separator's rule (logical px): about a toolbar
/// control's label height, centred in the band. A band shorter than this
/// gets a full-height rule.
const SEPARATOR_RULE_LENGTH: f32 = 16.0;

/// Top-of-window horizontal action bar with overflow handling.
///
/// Construct via [`Toolbar::new`] or the free fn [`toolbar`]; chain
/// `.child(...)` / `.separator()` / `.flexible_space()` to add
/// children. The layout pass measures every child against the
/// available width and pulls excess into the overflow popup per
/// [`CollapsePriority`].
///
/// # Examples
///
/// ```ignore
/// // NOTE: this example does not compile against the current API (the
/// // text_field shorthand returns TextFieldBuilder<M>, not a Widget). It
/// // demonstrates the *intent* of the Toolbar builder pattern.
/// use openapp_widgets::{toolbar, button, ButtonVariant, text_field};
/// use openapp_text::EditHistory;
/// use openapp_widget::Widget;
///
/// // AMEND Option 1 — Button::variant(ButtonVariant::Toolbar)
/// // is the canonical toolbar button shape (no separate IconButton).
/// let model = EditHistory::new(openapp_text::GapBuffer::new());
/// let _ = toolbar()
///     .child(button("Add").variant(ButtonVariant::Toolbar))
///     .child(button("Filter").variant(ButtonVariant::Toolbar))
///     .child(button("Settings").variant(ButtonVariant::Toolbar))
///     .flexible_space()
///     .child(text_field(model).placeholder("Search"));
/// ```
pub struct Toolbar {
    length_context: crate::typography::LengthContext,
    overflow_style: Rc<RefCell<openapp_widget::SurfaceChrome>>,
    /// styleable-adoption family 4 — whether the live pointer is on the
    /// overflow pill: `None` until a pointer move reached the bar (a
    /// synthetic pseudo-state drive knows no position, so the pill takes the
    /// node's pointer bits — the pseudo-state golden cells), `Some(on)` after. The
    /// pill's pointer rungs apply only while `Some(true)`: the bar is not a
    /// control, so a pointer on its bare band paints nothing.
    pointer_on_pill: Signal<Option<bool>>,
    /// Read-only handle to the runtime's committed node bounds — the frame
    /// the overflow pill is placed in ([`Self::overflow_pill_rect`]), in the
    /// delivered pointer's space.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The window's layout direction at the last geometry prepare:
    /// the pointer arm maps the overflow pill through it
    /// ([`Self::pill_rect`]), as paint does through `ctx.direction`.
    /// The group separators' rule part ([`Self::separator_style`]). Shared
    /// with every `ToolbarSeparator` placeholder, which paints the rule inside
    /// its own committed bounds (the builder may run after `.separator()`).
    separator_rule: Rc<RefCell<openapp_widget::HairlineStyle>>,
    /// The bottom edge rule part ([`Self::edge_rule_style`]).
    edge_rule: openapp_widget::HairlineStyle,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    drawer: Rc<ToolbarDrawer>,
    /// Per-child kind in declaration order. Length always matches
    /// `children` (or `child_ids` after registration). Stored
    /// separately so the special markers (`FlexibleSpace`,
    /// `Separator`) don't need to be Widget impls — they are
    /// represented by zero-sized placeholder widgets in `children`
    /// PLUS this parallel slice that tags their behavior.
    child_kinds: Vec<ToolbarChildKind>,
    /// The realized arena ids in declaration order — established AT
    /// CONSTRUCTION under a live ambient build cx, or
    /// appended by the retained `register_children` drain at this toolbar's
    /// own insert (the value-box fallback). Mode-stable:
    /// cx-adopted ids always precede drained ids, so declaration order — the
    /// index parity `child_kinds`/`child_popup_builders` zip against —
    /// survives mixed modes. Mirrors `Row::child_ids`.
    /// Inter-child gap, RESOLVED from the covering cascade's spacing ramp
    /// (`defaults::toolbar_gap`) whenever the layout
    /// reconcile reads [`Widget::layout_style_resolved`] (and when the legacy
    /// `Renderable::layout` runs) — the TabPanel `resolve_labels` precedent —
    /// because the post-solve [`Widget::structural_placement`] and the
    /// overflow decision that consume it see no cascade. There is no public
    /// `gap(...)` setter.
    gap: Cell<f32>,
    /// **The ONE style storage** (there are no discrete `padding: Insets` or
    /// `background:
    /// Option<MaybeSignal<Paint>>` fields). `padding` resolves through the one
    /// resolver at layout/paint time. The band fill keeps its theme-fill
    /// lineage as the stock pack: an UNDECLARED background is the active app
    /// `Theme`'s backdrop (`toolbar-theme-fill`, `D8b`), a declared one wins.
    slots: StyleSlots<StyleProps>,
    /// The declared toolbar height ([`Toolbar::bar_height`]); `None` is the
    /// stock band, the cascade's heading row pitch ([`Self::stock_bar_height`]).
    height: Option<f32>,
    /// Which children to drop first on overflow. Default
    /// [`CollapsePriority::RightToLeft`].
    collapse_priority: CollapsePriority,
    /// **nw12b — stripped-child-width STABILISER (connected-tree overflow
    /// decision robustness).** The last-known INTRINSIC (in-flow solved)
    /// main-axis width of each Regular child, indexed by declaration order.
    ///
    /// The connected-tree overflow re-decision in
    /// [`Self::structural_placement`] reads each child's solved width from the
    /// per-window taffy solve. But once a child overflows, this hook stamps it
    /// `position: Absolute` (out-of-flow); on ANY subsequent re-solve (a popup
    /// mounting, a resize, any layout-dirtying event) an out-of-flow child
    /// solves back to ~0 width. Feeding those stripped 0-widths straight into
    /// the overflow decision makes it sum only the surviving inline widths,
    /// spuriously conclude "everything fits", DISSOLVE the overflow chip, and
    /// — because the PopupWhen parent guard derives from that
    /// decision — tear the overflow drawer down on the SAME tick the chevron
    /// click mounted it (capstone blocker 3 / `apinw_nw12b`).
    ///
    /// The decision is not idempotent under its own restamp. The fix: REMEMBER
    /// each Regular child's intrinsic width the last time it solved in-flow
    /// (`> EPS`), and when a child reads back a stripped ~0 width, substitute
    /// the remembered value. The decision then depends on stable intrinsic
    /// widths, not on which children happen to be stamped out-of-flow this
    /// pass — so `available_width` (the window width) is the sole discriminant
    /// between "still overflowing → keep the drawer" and "genuinely widened so
    /// everything fits → dismiss the drawer" (`apinw_nw12b` arm 1 vs arm 2).
    ///
    /// `RefCell` because the update is a `&self` structural-placement read.
    remembered_child_widths: RefCell<Vec<f32>>,
    /// The size of the text that [`Self::remembered_child_widths`] were
    /// measured with.
    remembered_type_size: std::cell::Cell<f32>,
    /// **C2 — CONTAINER-width STABILISER (the sibling of
    /// [`Self::remembered_child_widths`], one level up).** The last-known
    /// GENUINE solved main-axis width of the toolbar's OWN box, i.e. the last
    /// `own_solved_size.width` that was a real measurement rather than the
    /// artifact of a PARTIAL re-solve. `0.0` until the first genuine solve.
    ///
    /// The per-CHILD widths are stabilised across the out-of-flow restamp
    /// (`remembered_child_widths`), but the CONTAINER's own width was not —
    /// and [`Self::structural_placement`] re-decides overflow from it every
    /// pass. [`Toolbar::taffy_style_contribution`] returns `own_size: None` on
    /// EVERY pass (the size-unpin rule ⇒ a NON-ROOT toolbar's node
    /// goes back to `Auto`), and the post-solve pass stamps every child
    /// `position: Absolute`. The own-box pin the post-solve pass writes is NOT
    /// persistent: a reconcile that re-visits the toolbar node WITHOUT
    /// re-visiting its children — the arena's ancestor cascade marks a
    /// container `layout_dirty` LAYOUT-ONLY when a DESCENDANT is self-dirty,
    /// and the reconcile only pulls a container's parent-owned children into
    /// the visit set for a SELF-dirty container — resets the node to `Auto`
    /// while its children still carry the previous pass's `Absolute` stamps.
    /// An `Auto` node whose children are (nearly all) out-of-flow solves to
    /// the width of the FEW still in flow, so `corrected_width` collapses,
    /// `decide_overflow` drops children that fit comfortably one frame ago,
    /// and the toolbar's own committed box collapses with them (a reactive
    /// label inside a 599px-wide toolbar re-rendered it at 36px with all eight
    /// children in the overflow drawer). ROOT toolbars are immune — the root
    /// branch of the size-unpin rule pins the node to the viewport.
    ///
    /// The fix mirrors the blessed per-child pattern: REMEMBER the last
    /// genuine width and substitute it when this pass's solve is a partial-set
    /// artifact (see the `degenerate_solve` discriminant in
    /// [`Self::structural_placement`] for exactly how a partial solve is
    /// recognised WITHOUT swallowing a genuine narrow constraint).
    ///
    /// The remembered value is the CORRECTED post-gap-fold width — the actual
    /// `decide_overflow` budget SSOT — NOT the raw solve. For a
    /// parent-constrained solve the two coincide; for a bare-content solve the
    /// raw child-width sum undershoots the budget by the toolbar's own
    /// gap+padding, and remembering the undershoot re-opened the collapse this
    /// field exists to prevent (the F4 Arm-5 sub-epsilon-drift hole). See
    /// [`Self::remembered_solved_to_bare_content`] for which of the two cases
    /// the value came from.
    ///
    /// `RefCell` because the update is a `&self` structural-placement read.
    remembered_available_width: RefCell<f32>,
    /// **C2 / F4 Arm 5 — the CLASSIFICATION that produced
    /// [`Self::remembered_available_width`]:** `true` when the last genuine
    /// pass solved to its bare intrinsic content (the gap-fold case), `false`
    /// when the solved width was a parent constraint. A degenerate pass cannot
    /// re-derive this by comparing the remembered width against its own
    /// `real_sum` — those are from different moments, and a sub-epsilon
    /// content drift (whole-px taffy rounding makes it a 1px solved delta)
    /// breaks the equality, misfiling a bare-content toolbar as
    /// parent-constrained and dropping trailing children that fit. So the
    /// classification is made once, while the solve is fresh, and REMEMBERED
    /// alongside the width. `false` until the first genuine solve (unused
    /// before it: the `degenerate_solve` discriminant cannot fire while the
    /// remembered width is `0.0`).
    remembered_solved_to_bare_content: RefCell<bool>,
    /// **C2 — the CROSS-axis half of the container stabiliser.** The last
    /// genuine `own_solved_size.height`, substituted under the SAME
    /// `degenerate_solve` discriminant as
    /// [`Self::remembered_available_width`]. The partial re-solve collapses the
    /// band's HEIGHT too (it solves to the height of whichever children are
    /// still in flow — a 32px band re-rendered at the 14px line height of a
    /// lone reactive label), and the own-box pin writes BOTH axes, so both
    /// must be stabilised or the fixed width would merely pin a squashed band.
    /// `0.0` until the first genuine solve.
    remembered_own_height: RefCell<f32>,
    /// **C2 — the per-child widths this hook STAMPED on the previous pass**
    /// (`StructuralChildPlacement::rect.size.width`, in declaration order;
    /// empty before the first pass).
    ///
    /// The `degenerate_solve` discriminant in [`Self::structural_placement`]
    /// needs to know which children are still carrying that stamp (out of flow,
    /// therefore NOT contributing to the container's `Auto` content size) and
    /// which the reconcile re-styled back INTO flow this pass. A stamped child
    /// reads back EXACTLY the width it was stamped at, so a child whose solved
    /// width MOVED off this record was necessarily re-styled — which is exactly
    /// the "re-flowed subset" the partial-solve signature is computed over.
    /// Recorded at the END of every `structural_placement` (alongside the rects
    /// it returns) so the next pass compares against what the solve actually
    /// applied.
    last_placed_child_widths: RefCell<Vec<f32>>,
    /// **Bounded-re-solve counter.**
    /// The number of re-solves the SHADOW-side overflow protocol
    /// ([`Self::resolve_overflow_from_solved_widths`]) performed on the
    /// most recent invocation: `0` when the no-reserve probe (pass A) fit
    /// outright (no indicator, no drop), `1` when the bounded ONE re-solve
    /// (pass B — reserve the indicator + drop per priority) was required.
    /// The bounded-ONE convergence contract is exactly `<= 1`; the
    /// `guard_p415_toolbar_overflow_set_stability.rs` re-solve-counter leg
    /// (gate #2) reads this via [`Self::__overflow_resolve_count`].
    /// `RefCell` because the protocol is a `&self` read.
    overflow_resolve_count: RefCell<u32>,
    /// Optional custom glyph for the overflow ("More") pill. Default `None` ⇒
    /// the three-dot affordance (the pill paint arm is short-circuited to the dots).
    /// The `openapp_paint::Icon` resource is Debug-only / NOT `Clone`,
    /// so the toolbar OWNS it by value; the `&self` paint reads it
    /// through the resource's own `&self` rasterize entry
    /// (`Icon::rasterized_image`, `paint/src/icon.rs`) and blits the
    /// resulting `Image` via `Painter::draw_image` — the verbatim
    /// `Button::icon` ownership discipline (`button.rs:363`).
    overflow_icon: Option<openapp_paint::Icon>,
    /// **STICKY-ON-SCROLL (v1)** — when `true`, [`Widget::mapping`] returns
    /// `Some(StickyEdge::Top)` so the runtime pins this toolbar to the top of
    /// the nearest enclosing scroll viewport while it is scrolled (the CSS
    /// `position: sticky; top: 0` idiom). Default `false` (plain in-flow
    /// toolbar, byte-identical to the pre-`sticky` path). A PLAIN `bool` (not a
    /// `Cell`/`RefCell`) — set once at build time, read `&self` in
    /// `sticky_edge()`; no interior mutability, so no field
    /// classification is required. The flag drives the REAL sticky-paint path
    /// (see [`Toolbar::sticky`]).
    sticky: bool,
    // **Theme-tracking backdrop (toolbar-theme-fill).** The former
    // `background: Option<MaybeSignal<Paint>>` field now lives in `slots`
    // (CARD A8 / `style-one-storage`). Its semantics are UNCHANGED: undeclared
    // ⇒ [`Toolbar::paint`]'s stock pack fills from the active app
    // [`openapp_style::Theme`] (`ctx.app_theme().background`), byte-identical
    // to the pre-fix `palette::NEUTRAL_BACKDROP_*` lookup for the built-in
    // light/dark themes (D8b); declared ⇒ the caller-supplied paint (a
    // `Signal<Paint>` reactively re-fills). Set via the `Styled::background`
    // trait builder.
    // One internal trigger identity, separate from the user item budget.
    overflow_node: openapp_widget::ChildSlot<ToolbarOverflowChip>,
    // Keyboard memory only; the FocusManager owns all focus and tab membership.
    roving: crate::RovingFocus,
}

// One owner of the item collection, overflow decision and drawer lifecycle.
// Host and trigger share it; rows and builders are never copied for activation.
struct ToolbarDrawer {
    /// Child ownership and mounted references in declaration order.
    children: RefCell<ChildList>,
    /// Per-Regular-child popup
    /// replica builder. Length matches `child_kinds`; entries for
    /// `Separator` / `FlexibleSpace` sentinels are always `None`
    /// (sentinels never overflow into the popup per
    /// `decide_overflow`'s exclusion semantics). Entries for
    /// `Regular` children are `Some(builder)` IFF the caller wired
    /// the child via [`Toolbar::child_with_popup_builder`], else
    /// `None` (the ergonomic `.child(widget)` callers that did not
    /// provide a replica leave the popup row empty for that index —
    /// the rustdoc on [`Toolbar::child`] documents the contract).
    ///
    /// **Why per-child builders, not Clone-the-widget?** Widgets are not
    /// `Clone`, so the builder closure is the way through: callers wire a
    /// closure that constructs a fresh widget (same label, same `clicked()`
    /// wiring) on demand. The inline
    /// path consumes the original widget; the popup path calls the
    /// builder. The two paths are mutually exclusive per
    /// `decide_overflow` (a child is in EITHER `visible` or
    /// `overflowed`, never both), so no widget is ever rendered twice.
    child_popup_builders: RefCell<Vec<Option<Box<dyn Fn() -> Box<dyn Widget>>>>>,
    /// Cached overflow decision from the most recent layout pass —
    /// populated by `decide_overflow` and consumed by `paint` /
    /// `__lay_out_children`. The decision is (visible_indices,
    /// overflowed_indices, overflow_visible).
    overflow_state: RefCell<OverflowDecision>,
    /// Trigger liveness from the current layout decision. More's PopupWhen
    /// reads it through the shared within guard, ending the drawer when every
    /// item fits. Mapping uses the same Signal for the real trigger's visibility.
    overflow_indicator_live: Signal<bool>,
    /// Whether this toolbar's drawer is open. Pointer, keyboard, AX and model
    /// routes write this one Signal; More's PopupWhen builds fresh content and
    /// resets it on every ending. Repeated opening is a defined no-op.
    drawer_open: Signal<bool>,
    anchor: openapp_widget::IdPublication,
    // Prepared logical offset, derived from the host's one pill rectangle.
    offset: Cell<f32>,
}
impl Default for ToolbarDrawer {
    fn default() -> Self {
        Self {
            children: RefCell::new(ChildList::new()),
            child_popup_builders: RefCell::new(Vec::new()),
            overflow_state: Default::default(),
            overflow_indicator_live: Signal::new(false),
            drawer_open: Signal::new(false),
            anchor: openapp_widget::IdPublication::new(),
            offset: Cell::new(0.0),
        }
    }
}
impl ToolbarDrawer {
    /// The same Popup panel, original lent rows / optional replicas, Below
    /// anchor, dismiss/reset policy and initial focus for every activation.
    fn popup(&self) -> Popup {
        let overflowed = self.overflow_state.borrow().overflowed.clone();
        // w3-38 LOOK (Start vs Stretch, varied labels, pointer at a row's
        // trailing edge): stretched rows are full-width hit + hover targets; a
        // Start-aligned row hugs its label and ignores the pointer over the rest
        // of the drawer's width.
        let mut column = Column::new();
        let children = self.children.borrow();
        let ids = children.ids();
        let builders = self.child_popup_builders.borrow();
        for idx in overflowed {
            if let Some(builder) = builders.get(idx).and_then(|b| b.as_ref()) {
                // The caller's replica overrides the lent child.
                column = column.child_boxed(builder());
            } else if let Some(&child) = ids.get(idx) {
                // Card `w7-01b2b` — the child ITSELF, lent to the drawer for
                // its life (separators / flexible space never overflow).
                column = column.child(DrawerSlot::new(child));
            }
        }
        // w3-38 — the drawer occludes the page: it paints THE popup panel.
        let drawer =
            crate::popup_panel::PopupPanel::new(column, openapp_widget::SurfaceChrome::default());
        Popup::new(drawer)
            .anchor(
                PopupAnchor::below().with_offset(openapp_geo::Point::new(self.offset.get(), 0.0)),
            )
            .anchor_target(self.anchor.read_only())
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true)
            .autofocus()
    }
    fn open(&self) -> EventResult {
        if self.overflow_indicator_live.peek() {
            self.drawer_open.set_if_changed(true);
        }
        EventResult::Handled
    }
}

/// Snapshot of the last layout pass's overflow decision. Populated by
/// [`Toolbar::decide_overflow`] inside `Renderable::layout` and
/// consumed by the paint + child-lay-out hooks later in the same
/// frame.
#[derive(Default, Clone)]
struct OverflowDecision {
    /// Indices into the original `children` / `child_ids` order that
    /// are visible inline (rendered in the toolbar's main bar).
    visible: Vec<usize>,
    /// Indices that overflow into the popup.
    overflowed: Vec<usize>,
    /// `true` when at least one child overflowed AND the overflow
    /// mode renders an indicator (Popup or Wrap; not Truncate).
    show_overflow_indicator: bool,
    /// Available width snapshotted at decide time. Used by
    /// `__lay_out_children` to honor the same width without a
    /// second pre-measure pass.
    #[allow(dead_code)]
    available_width: f32,
    /// Per-child measured width snapshot (intrinsic; not yet trimmed
    /// for flexible-space). Indexed by original declaration order.
    measured_widths: Vec<f32>,
}

impl Toolbar {
    /// Add a command with the same live presentation and invocation in the
    /// toolbar and its overflow drawer. Registration stays with its owner.
    pub fn action(self, action: openapp_platform_services::ActionHandle) -> Self {
        self.child(crate::action_button(action).variant(crate::ButtonVariant::Toolbar))
    }

    /// Add a checkable command to both inline and overflow presentations.
    pub fn toggle_action(self, action: openapp_platform_services::ActionHandle) -> Self {
        self.child(crate::action_toggle(action).variant(crate::ButtonVariant::Toolbar))
    }

    /// Override the overflow button background, border, radius and shadow.
    /// Unset fields retain their defaults; supplied fields can be reactive.
    pub fn overflow_style(self, style: openapp_widget::SurfaceStyle) -> Self {
        *self.overflow_style.borrow_mut() = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Style the vertical GROUP SEPARATORS ([`Self::separator`]) through the
    /// shared hairline kind. Stock look: a 1 px rule in
    /// [`openapp_style::defaults::rule`], trimmed to a 16 px length centred in
    /// the band. Each field is reactive (a `Signal` repaints) and applies to
    /// every separator of this toolbar, whether added before or after this
    /// call. The rule is painted through `HairlineStyle::rule_rect` inside the
    /// separator's reserved width (`thickness` is clamped to it).
    pub fn separator_style(self, style: openapp_widget::HairlineStyle) -> Self {
        *self.separator_rule.borrow_mut() = style;
        self
    }

    /// Style the BOTTOM EDGE rule — the line between the toolbar band and the
    /// content below — through the shared hairline kind. Stock look: a
    /// full-width 1 px rule in [`openapp_style::defaults::rule`]; `thickness`
    /// grows it upward from the band's bottom edge, `inset` trims both ends,
    /// and a `thickness` of `0` removes it. Each field is reactive.
    pub fn edge_rule_style(mut self, style: openapp_widget::HairlineStyle) -> Self {
        self.edge_rule = style;
        self
    }

    /// Construct an empty toolbar with default settings.
    pub fn new() -> Self {
        let drawer = Rc::new(ToolbarDrawer::default());
        let overflow_style = Rc::new(RefCell::new(openapp_widget::SurfaceChrome::default()));
        // The one private trigger is realized by the ordinary insertion funnel.
        let overflow_node = openapp_widget::ChildSlot::deferred(ToolbarOverflowChip {
            live: drawer.overflow_indicator_live.clone(),
            drawer: Rc::clone(&drawer),
            chrome: Rc::clone(&overflow_style),
            effects: Default::default(),
            popup_host: Default::default(),
        });
        Self {
            length_context: Default::default(),
            separator_rule: Rc::new(RefCell::new(openapp_widget::HairlineStyle::new())),
            edge_rule: openapp_widget::HairlineStyle::new(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            child_kinds: Vec::new(),

            gap: Cell::new(openapp_style::defaults::toolbar_gap(
                &openapp_style::SpacingScale::baseline(),
            )),
            // Nothing declared: padding resolves to `Insets::default()`, the
            // background to the theme fill (the stock pack in `paint`).
            slots: StyleSlots::default(),
            height: None,
            overflow_style,
            pointer_on_pill: Signal::new(None),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            collapse_priority: CollapsePriority::default(),
            remembered_child_widths: RefCell::new(Vec::new()),
            remembered_type_size: std::cell::Cell::new(0.0),
            remembered_available_width: RefCell::new(0.0),
            remembered_solved_to_bare_content: RefCell::new(false),
            remembered_own_height: RefCell::new(0.0),
            last_placed_child_widths: RefCell::new(Vec::new()),
            overflow_resolve_count: RefCell::new(0),
            overflow_icon: None,
            sticky: false,
            // nw12 — no chip until a layout pass overflows. Republished
            // from `show_overflow_indicator` at the end of every layout.
            overflow_node,
            drawer,
            roving: crate::RovingFocus::new(openapp_geo::Orientation::Horizontal),
        }
    }

    /// **nw12 — republish the live overflow-indicator liveness flag.**
    ///
    /// Called at the tail of every layout commit (both the direct
    /// [`Renderable::layout`] estimate path AND the connected-tree
    /// real-solved-width path) with the just-decided
    /// `show_overflow_indicator`. The open overflow [`Popup`] binds
    /// `overflow_indicator_live` via
    /// [`openapp_widget::PopupWhen`]; flipping it `false`
    /// when the chip dissolves lets the shared binding controller
    /// dismiss the orphaned drawer on the receiving frame.
    ///
    /// Guarded by a `peek()` value-compare so an unchanged decision writes
    /// nothing — no redundant trigger update on steady-state frames where
    /// overflow membership is stable. The guard keeps the
    /// steady-state path quiet and matches the memoized-write
    /// discipline).
    fn sync_overflow_indicator_live(&self, show_indicator: bool) {
        if self.drawer.overflow_indicator_live.peek() != show_indicator {
            self.drawer.overflow_indicator_live.set(show_indicator);
        }
    }

    /// Set a custom glyph for the overflow ("More") pill, replacing the
    /// three-dot affordance.
    ///
    /// Default `None` ⇒ the pill paints the neutral three dots. When set, the overflow pill rasterizes
    /// the configured `openapp_paint::Icon` at `ctx.scale_factor` and
    /// blits it centered in the pill — the verbatim `Button::icon`
    /// mechanism (`button.rs:737`): an `Option<openapp_paint::Icon>`
    /// field + a consuming-self builder + a paint arm that routes through
    /// `Icon::rasterized_image(...)` → `Painter::draw_image(...)`. The
    /// `Icon` resource is Debug-only / NOT `Clone`, so the toolbar owns
    /// it by value (no `Clone` bound). To draw a themed monochrome glyph
    /// pre-`.tint(Color)` the resource before handing it here (exactly as
    /// `Button::icon` callers do).
    pub fn overflow_icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.overflow_icon = Some(icon.into());
        self
    }

    /// **Pin this toolbar to the viewport top while it is scrolled.** Set
    /// `sticky = true` and, inside the nearest enclosing
    /// [`crate::ScrollArea`], the toolbar scrolls with the content until its top
    /// reaches the viewport top, then PINS there while content scrolls under it
    /// (clamped to its parent's bounds — the containing-block push-out
    /// semantics). `false` (the default) is a plain in-flow toolbar.
    ///
    /// When set, [`Widget::mapping`] reports `StickyEdge::Top`; paint,
    /// hit-testing and damage all follow the pin.
    pub fn sticky(mut self, sticky: bool) -> Self {
        self.sticky = sticky;
        self
    }

    // CARD A8 — the inherent `background(impl Into<MaybeSignal<Paint>>)` builder
    // is REPLACED by the `Styled::background` trait default (a static `Paint`
    // AND a `Signal<Paint>` both coerce in). Semantics are UNCHANGED: an
    // UNDECLARED background makes [`Toolbar::paint`] fill from the active app
    // theme (`ctx.app_theme().background`, its stock pack) — the theme-fill
    // lineage — while a declared one paints the caller's fill (a
    // `Signal<Paint>` reactively re-fills; a disabled toolbar dims — any
    // paint — in the runtime's one layer, card w3-03).

    /// Append a single regular child.
    ///
    /// When this child overflows, the overflow drawer
    /// shows the child ITSELF — the arena lends it to the drawer while the
    /// drawer is open and every dismissal returns it — so its state, its
    /// signals and its actions are the toolbar's own. The `decide_overflow`
    /// algorithm keeps the inline and drawer paths mutually exclusive (a
    /// child is in EITHER `visible` or `overflowed`, never both).
    /// [`Toolbar::child_with_popup_builder`] overrides the drawer row with a
    /// replica of the caller's choosing.
    //
    pub fn child(mut self, child: impl Widget + 'static) -> Self {
        self.drawer
            .children
            .borrow_mut()
            .push(child.into_boxed_widget());
        self.child_kinds.push(ToolbarChildKind::Regular);
        self.drawer.child_popup_builders.borrow_mut().push(None);
        self
    }

    /// Append a regular child AND
    /// register its overflow-popup replica builder.
    ///
    /// At narrow viewport widths where the toolbar's
    /// `Self::decide_overflow` picks this child to overflow, the
    /// `ToolbarDrawer::popup` body invokes `popup_builder` to
    /// construct a fresh widget for the popup [`Column`]. The closure
    /// MUST return a widget that mirrors the inline child's
    /// label + `clicked()` semantics. The replica is a DIFFERENT widget with
    /// its own `Event`, so the builder closure subscribes it to the same
    /// business logic the inline button's event is subscribed to — e.g. for
    /// a Settings button wired as
    /// ```ignore
    /// let settings = button("Settings");
    /// settings.clicked().listen(open_settings.clone());
    /// .child_with_popup_builder(
    ///     settings,
    ///     move || {
    ///         let replica = button("Settings");
    ///         replica.clicked().listen(open_settings.clone());
    ///         Box::new(replica)
    ///     },
    /// )
    /// ```
    /// clicking either inline or popup-replica invokes the same logic
    /// (no builder takes a callback; the subscription is
    /// persisted into the scope current at `subscribe()`).
    ///
    /// The closure is `Box<dyn Fn() -> Box<dyn Widget>>` (not
    /// `FnOnce`) so the popup can be re-opened across many overflow-
    /// indicator clicks within a single session — each click
    /// constructs a fresh popup widget tree.
    ///
    /// **Inline ↔ popup mutual exclusion.** Per the
    /// `Self::decide_overflow` contract, a child is either visible
    /// inline OR overflowed into the popup — never both. So `child`
    /// and the `popup_builder` closure's product never co-exist in the
    /// rendered widget tree; the user's business handler may safely
    /// share state (signals, mutable cells) across the two
    /// constructions.
    ///
    /// See [`Toolbar::child`] for the default path (the drawer shows the
    /// child itself, lent).
    pub fn child_with_popup_builder<W, B>(mut self, child: W, popup_builder: B) -> Self
    where
        W: Widget + 'static,
        B: Fn() -> Box<dyn Widget> + 'static,
    {
        self.drawer
            .children
            .borrow_mut()
            .push(child.into_boxed_widget());
        self.child_kinds.push(ToolbarChildKind::Regular);
        self.drawer
            .child_popup_builders
            .borrow_mut()
            .push(Some(Box::new(popup_builder)));
        self
    }

    /// Append every child from an iterator.
    /// Children added via this path follow the same no-popup-replica
    /// contract as [`Toolbar::child`].
    pub fn children<I, W>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = W>,
        W: Widget + 'static,
    {
        for child in children {
            self.drawer
                .children
                .borrow_mut()
                .push(child.into_boxed_widget());
            self.child_kinds.push(ToolbarChildKind::Regular);
            self.drawer.child_popup_builders.borrow_mut().push(None);
        }
        self
    }

    /// Append a visual separator (1px vertical hairline divider).
    pub fn separator(mut self) -> Self {
        // The separator is represented by a placeholder widget that
        // reserves `SEPARATOR_WIDTH` and paints the group rule inside the
        // bounds the Toolbar commits for it. (The placeholder IS an arena
        // node — today via the drain, under a live cx at construction — so
        // the id/kind zip holds.)
        self.drawer.children.borrow_mut().push(ToolbarSeparator {
            sizing: openapp_widget::LayoutStyle::default(),
            rule: Rc::clone(&self.separator_rule),
        });
        self.child_kinds.push(ToolbarChildKind::Separator);
        self.drawer.child_popup_builders.borrow_mut().push(None);
        self
    }

    /// Append a flexible-space sentinel — consumes residual width and
    /// shrinks first before any other child overflows.
    pub fn flexible_space(mut self) -> Self {
        self.drawer
            .children
            .borrow_mut()
            .push(ToolbarFlexibleSpace {
                sizing: openapp_widget::LayoutStyle::default(),
            });
        self.child_kinds.push(ToolbarChildKind::FlexibleSpace);
        self.drawer.child_popup_builders.borrow_mut().push(None);
        self
    }

    // CARD A8 — the inherent `padding(Insets)` builder is REPLACED by the
    // [`Styled::padding`] trait default (`impl Into<MaybeSignal<Insets>>`). A
    // plain `Insets` still coerces in (the `examples/widget-showcase`
    // `section_button_gallery` caller compiles unchanged); a `Signal<Insets>`
    // is newly accepted. Read through [`Self::resolved_padding`]. Default
    // `Insets::default()` per `docs/WIDGETS.md:1305`.

    /// Set the toolbar's height. Undeclared, the band is at least its row
    /// pitch — the cascade's `heading` step × the density (43 px
    /// at the stock ramps) — and grows to fit a taller child.
    /// Production caller in
    /// `examples/text-playground::section_find_bar`.
    pub fn bar_height(mut self, h: f32) -> Self {
        self.height = Some(h.max(0.0));
        self
    }

    /// **The stock toolbar band**: the row
    /// pitch of the cascade's `heading` step — `round(heading × density.row)`
    /// under the reading scale, through the one row rule
    /// (`openapp_style::defaults::row_pitch`).
    fn stock_bar_height(cascade: &openapp_style::ComputedStyle) -> f32 {
        crate::typography::row(
            cascade,
            cascade.type_scale.heading,
            crate::typography::RowType::Declared(None),
        )
        .pitch
    }

    /// The stock band at the framework-default cascade (the root `ComputedStyle`:
    /// baseline ramps, regular density) — what an undeclared toolbar measures
    /// under the stock theme. Witnesses read it instead of mirroring a pixel.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn stock_bar_height_for_test() -> f32 {
        Self::stock_bar_height(&openapp_style::ComputedStyle::root_default())
    }

    /// Set the collapse priority for overflow handling. Default
    /// [`CollapsePriority::RightToLeft`].
    ///
    /// The `examples/todo` `toolbar_user_binary.rs` test calls
    /// `tb.__decide_overflow(...)` (the public overflow snapshot
    /// accessor) to assert overflow semantics at narrow widths.
    pub fn collapse_priority(mut self, priority: CollapsePriority) -> Self {
        self.collapse_priority = priority;
        self
    }

    /// `#[doc(hidden)]` accessor — count of children added before
    /// registration (__test-support). The total is the
    /// cx-adopted ids PLUS any still-pending value boxes — correct in
    /// pure-drain (`child_ids` empty pre-insert), pure-cx (`children`
    /// always empty), and mode-stable mixed forms alike.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __child_count(&self) -> usize {
        self.drawer.children.borrow().len()
    }

    /// Snapshot of the last layout pass's overflow decision. Returns
    /// `(visible_indices, overflowed_indices, show_indicator)`.
    ///
    /// Test-only observation of the existing overflow engine for parity controls.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn overflow_snapshot(&self) -> (Vec<usize>, Vec<usize>, bool) {
        let s = self.drawer.overflow_state.borrow();
        (
            s.visible.clone(),
            s.overflowed.clone(),
            s.show_overflow_indicator,
        )
    }

    /// Decide which children fit at the given `available_width` and
    /// which overflow. Pure function over `(measured_widths,
    /// kinds, available_width, gap, padding, priority)`
    /// — consumed by [`Renderable::layout`] AND the
    /// `toolbar_overflow.rs` ship-gate.
    ///
    /// Algorithm:
    /// 1. Sum every child's measured width + gaps + padding.
    /// 2. If total ≤ available, ALL children visible; no indicator.
    /// 3. Otherwise: reserve `OVERFLOW_BUTTON_WIDTH` for the
    ///    overflow indicator and drop children per
    ///    [`CollapsePriority`] until the remaining children fit.
    /// 4. FlexibleSpace + Separator children participate in the
    ///    measure pass but are never themselves overflowed —
    ///    FlexibleSpace shrinks to zero residual; Separator is
    ///    dropped (taking its small width with it) only as a last
    ///    resort after every regular child has been dropped per
    ///    priority.
    pub(crate) fn decide_overflow(
        measured_widths: &[f32],
        kinds: &[ToolbarChildKind],
        available_width: f32,
        gap: f32,
        padding_x: f32,
        priority: CollapsePriority,
    ) -> OverflowDecisionSnapshot {
        let n = measured_widths.len();
        debug_assert_eq!(kinds.len(), n, "kinds slice length must match widths slice");
        if n == 0 {
            return OverflowDecisionSnapshot {
                visible: Vec::new(),
                overflowed: Vec::new(),
                show_indicator: false,
            };
        }
        let usable = (available_width - padding_x).max(0.0);
        let total_gap = if n > 0 {
            gap * (n.saturating_sub(1) as f32)
        } else {
            0.0
        };
        let sum: f32 = measured_widths.iter().sum();
        // Try the no-overflow path: does everything fit?
        if sum + total_gap <= usable {
            return OverflowDecisionSnapshot {
                visible: (0..n).collect(),
                overflowed: Vec::new(),
                show_indicator: false,
            };
        }
        // Overflow path: reserve the indicator's width.
        let reserve = OVERFLOW_BUTTON_WIDTH + gap;
        let budget = (usable - reserve).max(0.0);
        // Drop order per priority. We construct a Vec of "drop
        // candidates" — original indices in the order they should be
        // pulled into overflow first.
        let drop_order = drop_order_for_priority(priority, kinds, measured_widths);
        let mut visible_flags = vec![true; n];
        let mut running_sum = sum + total_gap;
        for idx in drop_order {
            if running_sum <= budget {
                break;
            }
            // Skip FlexibleSpace from explicit drop — it shrinks via
            // residual-width consumption rather than being pulled
            // into overflow. Skip Separator too (last-resort path).
            if matches!(kinds[idx], ToolbarChildKind::FlexibleSpace) {
                continue;
            }
            if visible_flags[idx] {
                visible_flags[idx] = false;
                running_sum -= measured_widths[idx];
                if n > 1 {
                    running_sum -= gap;
                }
            }
        }
        let mut visible = Vec::new();
        let mut overflowed = Vec::new();
        for (i, &v) in visible_flags.iter().enumerate() {
            if v {
                visible.push(i);
            } else if !matches!(
                kinds[i],
                ToolbarChildKind::FlexibleSpace | ToolbarChildKind::Separator
            ) {
                overflowed.push(i);
            }
        }
        let show_indicator = !overflowed.is_empty();
        OverflowDecisionSnapshot {
            visible,
            overflowed,
            show_indicator,
        }
    }

    /// `#[doc(hidden)]` overflow-decision entrypoint convenience
    /// wrapper exposing the algorithm against `(self.drawer.children kinds,
    /// available_width)` without re-measuring. Used by the V-22
    /// painted-pixel ship-gate to assert the overflow snapshot at a
    /// chosen width.
    ///
    /// `measured_widths` must already account for each child's
    /// intrinsic (un-trimmed) width.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __decide_overflow(
        &self,
        measured_widths: &[f32],
        available_width: f32,
    ) -> (Vec<usize>, Vec<usize>, bool) {
        let content_insets = openapp_geo::ContentInsets::new(self.resolved_padding());
        let snapshot = Self::decide_overflow(
            measured_widths,
            &self.child_kinds,
            available_width,
            self.gap.get(),
            content_insets.horizontal(),
            self.collapse_priority,
        );
        (
            snapshot.visible,
            snapshot.overflowed,
            snapshot.show_indicator,
        )
    }

    /// **The bounded-one-re-solve overflow protocol.**
    ///
    /// Computes the overflow MEMBERSHIP from the children's REAL solved
    /// widths (the connected per-window taffy tree's solve output), not a
    /// per-child width estimate.
    /// `solved_widths[i]` is child `i`'s real solved main-axis extent, in
    /// declaration order (parallel to `self.child_kinds`).
    ///
    /// # The bounded ONE re-solve + its convergence argument (recorded)
    ///
    /// The classic toolbar feedback loop (showing the indicator reserves
    /// `OVERFLOW_BUTTON_WIDTH + gap`, which can change which children fit,
    /// which can change whether the indicator is needed) is bounded at ONE
    /// re-solve:
    ///
    /// - **Pass A (no-reserve probe):** does the full inline run fit `usable`
    ///   with NO indicator reserve? This is exactly `decide_overflow`'s
    ///   `sum + total_gap <= usable` no-overflow branch (`toolbar.rs:677`).
    ///   If it fits, ALL children are visible, no indicator — DONE, ZERO
    ///   re-solves.
    /// - **Pass B (the bounded ONE re-solve):** if pass A does not fit,
    ///   reserve the indicator and drop children per [`CollapsePriority`]
    ///   until the remaining inline run + reserve fits — exactly
    ///   `decide_overflow`'s budget loop (`toolbar.rs:695-719`), now fed REAL
    ///   solved widths. ONE re-solve.
    /// - **Convergence:** pass B's budget `usable − reserve` is monotonically
    ///   `<=` pass A's budget `usable`, and dropping a child only ever FREES
    ///   width, so the published decision is a fixed point: re-running the
    ///   budget loop on pass B's published visible set cannot drop a further
    ///   child (it already fits) and cannot re-admit one (re-admission
    ///   requires recovering the freed indicator reserve, but the reserve is
    ///   still needed iff anything overflowed). The protocol therefore
    ///   terminates at ONE re-solve; the knife-edge boundary
    ///   (`STRADDLE = OVERFLOW_BUTTON_WIDTH + gap`) is the only candidate
    ///   oscillation point and `guard_p415_toolbar_overflow_set_stability.rs`
    ///   pins the published state is a non-oscillating fixed point there.
    ///
    /// The pure [`Self::decide_overflow`] core is UNCHANGED in body — it
    /// already runs pass A then pass B in one call; this method records the
    /// re-solve count (`0` iff pass A fit, `1` iff pass B ran) into
    /// `overflow_resolve_count` for the bounded-ONE counter contract
    /// (`<= 1`, read via [`Self::__overflow_resolve_count`]).
    ///
    /// # Side effects
    ///
    /// This computes membership only. It does NOT mutate `overflow_state`;
    /// `publish_overflow` publishes what the post-solve pass computes.
    ///
    /// # Hidden
    ///
    /// Production-internal API — the `lay_out` re-solve path calls it.
    /// Crate-private; the parity corpus drives it through the __test-support
    /// twin [`Self::resolve_overflow_from_solved_widths_for_test`].
    pub(crate) fn resolve_overflow_from_solved_widths(
        &self,
        solved_widths: &[f32],
        available_width: f32,
    ) -> ToolbarOverflowResolve {
        let content_insets = openapp_geo::ContentInsets::new(self.resolved_padding());
        // Pass A — the no-reserve probe. `decide_overflow` runs this fit
        // check first (`toolbar.rs:677`); we replicate the SAME predicate
        // here purely to classify the re-solve count (it does NOT change the
        // decision — `decide_overflow` is the single source of the
        // membership). usable + total_gap mirror `decide_overflow` exactly.
        let n = solved_widths.len();
        let padding_x = content_insets.horizontal();
        let usable = (available_width - padding_x).max(0.0);
        let total_gap = if n > 0 {
            self.gap.get() * (n.saturating_sub(1) as f32)
        } else {
            0.0
        };
        let sum: f32 = solved_widths.iter().sum();
        let pass_a_fits = n == 0 || sum + total_gap <= usable;
        // Pass B runs iff pass A did not fit — the bounded ONE re-solve.
        let resolves: u32 = if pass_a_fits { 0 } else { 1 };

        // The membership decision — the pure core, fed REAL solved widths.
        // (When pass A fit, `decide_overflow` returns all-visible from its
        // own no-overflow branch; when it did not, it runs the reserve +
        // drop budget loop. Either way it is the AUTHORITY on membership;
        // the `pass_a_fits` classification above only counts the re-solve.)
        let snapshot = Self::decide_overflow(
            solved_widths,
            &self.child_kinds,
            available_width,
            self.gap.get(),
            padding_x,
            self.collapse_priority,
        );
        let resolve = ToolbarOverflowResolve {
            visible: snapshot.visible,
            overflowed: snapshot.overflowed,
            show_indicator: snapshot.show_indicator,
            resolves,
        };
        // The counter records the returned decision's re-solve count.
        *self.overflow_resolve_count.borrow_mut() = resolve.resolves;
        resolve
    }

    /// Test-support twin of [`Self::resolve_overflow_from_solved_widths`] for
    /// the parity corpus (`par_p415_toolbar_overflow_parity.rs`) and the
    /// bounded-re-solve guard (`guard_p415_toolbar_overflow_set_stability.rs`).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn resolve_overflow_from_solved_widths_for_test(
        &self,
        solved_widths: &[f32],
        available_width: f32,
    ) -> ToolbarOverflowResolve {
        self.resolve_overflow_from_solved_widths(solved_widths, available_width)
    }

    /// __test-support door onto the connected solve's
    /// overflow publish ([`Self::publish_overflow`], after the gap resolve
    /// `layout_style_resolved` runs): detached-paint fixtures seed the
    /// decision the solve publishes from the given child widths, now that
    /// no `Renderable::layout` estimate pass populates `overflow_state`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn publish_overflow_for_test(
        &self,
        cascade: &openapp_style::ComputedStyle,
        solved_widths: Vec<f32>,
        available_width: f32,
    ) {
        self.resolve_gap(cascade);
        self.publish_overflow(solved_widths, available_width);
    }

    /// **The bounded-re-solve counter accessor.**
    /// The number of re-solves the most recent
    /// [`Self::resolve_overflow_from_solved_widths`] performed: `0` (pass A
    /// fit) or `1` (the bounded ONE re-solve, pass B). The bounded-ONE
    /// convergence contract is `<= 1`; the
    /// `guard_p415_toolbar_overflow_set_stability.rs` fourth test reads this.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __overflow_resolve_count(&self) -> u32 {
        *self.overflow_resolve_count.borrow()
    }
}

/// The result of the shadow-side bounded-one-re-solve
/// overflow protocol (`Toolbar::resolve_overflow_from_solved_widths`):
/// the membership computed from REAL solved widths, plus the bounded-ONE
/// re-solve count. Mirrors `OverflowDecisionSnapshot` (the membership it
/// publishes is the SAME pure-`decide_overflow` output) with the protocol's
/// re-solve count added. Reaches the crate root only under `__test-support`
/// (the parity corpus); production consumes it inside the crate.
#[derive(Debug, Clone)]
pub struct ToolbarOverflowResolve {
    /// Visible indices (original declaration order).
    pub visible: Vec<usize>,
    /// Overflowed indices (original declaration order). Separator +
    /// FlexibleSpace sentinels are excluded (the `decide_overflow`
    /// exclusion semantics).
    pub overflowed: Vec<usize>,
    /// Whether the overflow indicator would show (`Popup` mode + a
    /// non-empty overflow set).
    pub show_indicator: bool,
    /// The bounded-ONE re-solve count: `0` (pass A fit, no reserve needed)
    /// or `1` (pass B — the single reserve-and-drop re-solve).
    pub resolves: u32,
}

/// Snapshot returned by `Toolbar::decide_overflow` — the layout-time
/// overflow decision.
#[derive(Debug, Clone)]
pub(crate) struct OverflowDecisionSnapshot {
    /// Visible indices (original declaration order).
    pub visible: Vec<usize>,
    /// Overflowed indices (original declaration order). Separator
    /// + FlexibleSpace sentinels are excluded.
    pub overflowed: Vec<usize>,
    /// Whether the toolbar's paint pass should render the overflow
    /// indicator button.
    pub show_indicator: bool,
}

/// Compute the drop-order for the given collapse priority. Pure
/// function — consumed by [`Toolbar::decide_overflow`].
fn drop_order_for_priority(
    priority: CollapsePriority,
    kinds: &[ToolbarChildKind],
    widths: &[f32],
) -> Vec<usize> {
    let n = kinds.len();
    let mut indices: Vec<usize> = (0..n).collect();
    match priority {
        CollapsePriority::RightToLeft => {
            indices.reverse();
        }
        CollapsePriority::LeftToRight => {
            // already left-to-right
        }
        CollapsePriority::IconsFirst => {
            // Sort by: icon-shaped first (width ≤ 48px AND not
            // FlexibleSpace/Separator), then right-to-left for ties.
            indices.sort_by(|a, b| {
                let a_icon = is_icon_shaped(kinds[*a], widths[*a]);
                let b_icon = is_icon_shaped(kinds[*b], widths[*b]);
                match (a_icon, b_icon) {
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    _ => b.cmp(a), // right-to-left fallback
                }
            });
        }
    }
    indices
}

/// Heuristic — is the child at `kind/width` an icon-shaped button?
/// The heuristic: kind == Regular AND width ≤ 48px.
fn is_icon_shaped(kind: ToolbarChildKind, width: f32) -> bool {
    matches!(kind, ToolbarChildKind::Regular) && width <= 48.0
}

impl Default for Toolbar {
    fn default() -> Self {
        Self::new()
    }
}

/// Free-fn shorthand — equivalent to [`Toolbar::new`].
pub fn toolbar() -> Toolbar {
    Toolbar::new()
}

// ─────────────────────────────────────────────────────────────────────
// ToolbarSeparator + ToolbarFlexibleSpace — placeholder leaf widgets
// ─────────────────────────────────────────────────────────────────────

/// Placeholder widget for a separator child. Layout reports the
/// separator's intrinsic width ([`SEPARATOR_WIDTH`]); paint draws the
/// group rule inside the bounds the Toolbar committed for it (the Toolbar
/// cannot read a child's bounds during its own paint, so the rule is the
/// placeholder's — the same shape as `SplitButton`'s `Divider` child).
struct ToolbarSeparator {
    sizing: openapp_widget::LayoutStyle,
    /// The owning toolbar's [`Toolbar::separator_style`] part.
    rule: Rc<RefCell<openapp_widget::HairlineStyle>>,
}

impl Renderable for ToolbarSeparator {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The hairline kind's ONE rule geometry: a vertical rule centred in
        // the reserved slot. Stock: 1 px, trimmed at both ends to
        // `SEPARATOR_RULE_LENGTH` so it reads as a divider between control
        // groups rather than a wall, whatever the band height. Part fields
        // win (SUBSCRIBING reads — a bound signal repaints).
        let rule = self.rule.borrow();
        let stock_inset = ((bounds.size.height - SEPARATOR_RULE_LENGTH) / 2.0).max(0.0);
        let line = openapp_widget::HairlineStyle::rule_rect(
            bounds,
            crate::Orientation::Vertical,
            rule.resolve_thickness(1.0),
            rule.resolve_inset(stock_inset),
        );
        let ink = rule.resolve_color(
            openapp_style::defaults::rule(ctx.app_theme()),
            ctx.app_theme(),
        );
        openapp_widget::HairlineStyle::fill_rule(ctx, line, ink);
    }
}

impl openapp_widget::Sizable for ToolbarSeparator {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for ToolbarSeparator {
    // Heat 3 / U5-1 c — the rule width; the bar stretches its height.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SEPARATOR_WIDTH,
            height: 0.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ToolbarSeparator"
    }
}

/// Placeholder widget for a flexible-space child. Layout reports
/// `Size::default()` (zero intrinsic size); the Toolbar's
/// `__lay_out_children` allocates the residual horizontal space at
/// layout time after the regular children have been measured.
struct ToolbarFlexibleSpace {
    sizing: openapp_widget::LayoutStyle,
}

impl Renderable for ToolbarFlexibleSpace {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No-op — pure layout sentinel.
    }
}

impl openapp_widget::Sizable for ToolbarFlexibleSpace {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for ToolbarFlexibleSpace {
    // Heat 3 / U5-1 c — no box of its own; the toolbar distributes the slack.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ToolbarFlexibleSpace"
    }
}

// ─────────────────────────────────────────────────────────────────────
// Renderable / Widget impls for Toolbar
// ─────────────────────────────────────────────────────────────────────

impl Renderable for Toolbar {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        // P4.22 D8 BINDING — pseudo-state-bit read at the top of the
        // paint body (canonical pattern per `button.rs:585-590`).
        // Pre-P4.22 Toolbar paint was pseudo-state-blind; the V-22
        // ship-gate only witnessed "non-background pixel", not
        // distinct pseudo-state pixels. See
        // `docs/build/phase4-cleanup/INVESTIGATION.md` #D-PSEUDO-1.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        // Background — theme-aware backdrop matching the macOS
        // title-bar / toolbar fill. The Toolbar surface is one of
        // the canonical "chrome" regions in a macOS app per
        // `docs/build/phase4/INDEX.md` § D9.
        //
        // **toolbar-theme-fill:** the default fill is derived from the ACTIVE
        // app `Theme` — `ctx.app_theme().background` — NOT a `is_dark`-keyed
        // pick between `palette::NEUTRAL_BACKDROP_{LIGHT,DARK}`. For the
        // built-in light/dark themes `theme.background` EQUALS those two
        // constants (`Theme::light().background == NEUTRAL_BACKDROP_LIGHT`,
        // `Theme::dark().background == NEUTRAL_BACKDROP_DARK`), so the default
        // appearance is byte-identical to the pre-fix lookup (D8b). But a
        // custom-tinted theme installed via `WidgetApp::theme(Signal<Theme>)`
        // now paints its OWN backdrop color, so the toolbar no longer renders
        // a generic light/dark neutral that clashes with themed panes (the
        // reported "light grey strip on a dark theme" bug — which the boolean
        // lookup produced whenever a custom theme's colors or `is_dark` bit
        // diverged from the built-in pins). `Toolbar::background(...)`
        // overrides the derived fill entirely (static or reactive `Paint`).
        //
        // **SHIP_AUDIT row 460 closure (P4.13-fix2):** the deleted
        // `docs/build/phase4/SHIP_AUDIT.md` row 460 (`e6cfadd`
        // 2026-05-19) claimed Toolbar consumes
        // `openapp_paint::GradientCache` for its backdrop. Forensic
        // audit `ab15df2de5d6d4b1c` 2026-05-19 + audit
        // `acf92e32940790785` 2026-05-19 both confirmed the claim was
        // FABRICATED (`rg "Gradient|gradient_cache"
        // crates/openapp-widgets/src/toolbar.rs` → 0 hits). v0.1
        // ships a solid-color backdrop per AppKit's NSToolbar
        // solid-material convention. The chrome paints exactly once per
        // frame against a stable palette so GradientCache wins (which
        // accrue on repeated identical-gradient fills, e.g. scroll
        // content) do not accrue meaningfully here. GradientCache
        // adoption for Toolbar/Toast is registered as v0.2 polish per
        // AP#10 deferral doctrine; see CRITICAL.md row 460 closure
        // annotation + the module-head rustdoc above for the full
        // closure narrative.
        // The theme-fill lineage is the stock pack: an UNDECLARED background
        // is the active app `Theme`'s backdrop (see
        // `behav_toolbar_theme_fill.rs`); a declared one wins, read through the
        // one resolver's subscribing `.get()` so a `set()` on a reactive paint
        // signal repaints the band. The disabled dim is the runtime's layer
        // (card w3-03), for a solid and a gradient fill alike.
        let stock = StyleSlots::default()
            .with_base(openapp_style::Style::default().with_background(ctx.app_theme().background));
        let resolved = openapp_style::resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &stock,
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::default(),
        );
        let bg_paint = resolved.fill(ctx.app_theme());
        ctx.painter.fill_rect(bounds, &bg_paint);
        // styleable-adoption family 4 — the bar is NOT a control: it paints no
        // pointer wash over its band (the P4.22 whole-toolbar overlay is gone;
        // the pointer states wash the ONE thing under the pointer — a child
        // button, or the overflow pill below) and no focus ring (the bar is
        // never focusable, so the whole-bar ring was dead paint).

        // Bottom hairline divider — 1px line at the bottom edge,
        // matches the macOS title-bar / toolbar separator
        // convention. The line is painted regardless of overflow
        // state (the toolbar always has a visual boundary against
        // the content area).
        //
        // The `edge_rule_style` part through the hairline kind's ONE rule
        // geometry: a horizontal rule in a strip of its own thickness at the
        // band's bottom edge, stock ink THE derived rule color of the theme
        // in scope. Part fields win (SUBSCRIBING reads).
        let thickness = self.edge_rule.resolve_thickness(1.0);
        let strip = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                bounds.origin.x,
                bounds.origin.y + bounds.size.height - thickness,
            ),
            size: Size {
                width: bounds.size.width,
                height: thickness,
            },
        };
        let line = openapp_widget::HairlineStyle::rule_rect(
            strip,
            crate::Orientation::Horizontal,
            thickness,
            self.edge_rule.resolve_inset(0.0),
        );
        let ink = self.edge_rule.resolve_color(
            openapp_style::defaults::rule(ctx.app_theme()),
            ctx.app_theme(),
        );
        openapp_widget::HairlineStyle::fill_rule(ctx, line, ink);

        // Overflow indicator — done via the cached overflow_state from
        // layout. The regular widgets AND the group separators (their
        // placeholders paint their own rule) are painted via the standard
        // arena-walk path; this method only paints the toolbar's OWN
        // decorations (background, bottom rule, overflow indicator).
        let state = self.drawer.overflow_state.borrow();
        if state.show_overflow_indicator {
            // Overflow indicator — a small "More" pill anchored to
            // the trailing edge. v0.1 paints it as a rounded-rect
            // background plus the configured label text.
            let bound = self.geometry_bounds.is_bound();
            let local = crate::prepared_paint::local(ctx, &self.geometry_bounds, bound);
            let visual = crate::prepared_paint::visual(
                ctx,
                &self.geometry_bounds,
                bound,
                local,
                self.overflow_pill_rect(local),
            );
            let overflow_rect =
                crate::prepared_paint::visual_rect(ctx, &self.geometry_bounds, bound, visual);
            let overflow_origin_y = overflow_rect.origin.y;
            // Subtle background — the pill reads as a hovered toolbar button
            // at rest, so it IS the toolbar's hover layer
            // (`defaults::toolbar_overflow_wash`: the `Theme::wash` token on
            // the background ground since card `w3-13`), with zero mode logic
            // here.
            // The toolbar-button stock radius, through the ONE resolver.
            let stock_radius = openapp_style::resolve_style_slots(
                &ctx.theme,
                &openapp_style::StyleSlots::default(),
                &openapp_style::defaults::button_slots(
                    ctx.app_theme(),
                    openapp_style::ButtonVariantKind::Toolbar,
                ),
                openapp_style::AccessibilityPreferences::default(),
                openapp_style::PseudoStates::default(),
            )
            .corner_radius;
            let radius = self
                .overflow_style
                .borrow()
                .radius(stock_radius, &ctx.theme.radius);
            // P4.22 §3.1 / §3.14 AP#15 — the pill's hover / press feedback is
            // its pack's pointer rungs through the ONE resolver, live only
            // while the pointer is ON the pill; the layer composes in the
            // shared surface painter. The `overflow_style` part's fill wins.
            let look = openapp_style::resolve_style_slots(
                &ctx.theme,
                &StyleSlots::default(),
                &overflow_pill_slots(ctx.app_theme()),
                openapp_style::AccessibilityPreferences::default(),
                self.pill_states(self.overflow_node.id().map_or(psr, |id| {
                    crate::pseudo_state_paint::PseudoStateRead::read_id(ctx, id)
                })),
            );
            let mut surface =
                openapp_widget::ResolvedSurface::of(&look, ctx.app_theme()).without_border();
            surface.fill = self
                .overflow_style
                .borrow()
                .background(surface.fill, ctx.app_theme());
            self.overflow_style.borrow().paint_shadow(
                ctx,
                overflow_rect,
                radius,
                openapp_paint::Shadow::NONE,
            );
            openapp_widget::paint_resolved_surface(ctx, overflow_rect, radius, &surface);
            // The real trigger paints its own ring and owns its damage reach.
            // Only an explicitly styled border paints.
            self.overflow_style.borrow().paint_border(
                ctx,
                overflow_rect,
                radius,
                self.overflow_style
                    .borrow()
                    .resolved_border(openapp_style::Border::NONE, ctx.app_theme()),
            );
            // Icon-sweep C / phase6.2 (p62-10): when a custom overflow
            // glyph is configured, rasterize it through the resource's
            // `&self` cache at `ctx.scale_factor` and blit it centered in
            // the pill via the EXISTING `Painter::draw_image` — the
            // verbatim `Button::icon` pair (`button.rs:1705-1706`). The
            // toolbar learns nothing about SVG/Skia: the usvg/Skia path
            // walk lives in `openapp-paint`. A degenerate raster (`None`)
            // is a no-op paint, matching `Button::icon`. When no glyph is
            // set the `else` branch draws the v0.1 three dots
            // (byte-identical), so the additive field is fully
            // short-circuited by default.
            // The overflow indicator's resolved foreground — the SAME ink the
            // three-dots `else` fallback paints with. Bound ONCE here so a
            // themed overflow glyph (which now FOLLOWS this foreground via
            // `rasterized_image_or_tinted`) and the dots can never diverge.
            // CARD B2 — the overflow glyph/dots ink is the `on_background` role
            // (`NEUTRAL_SURFACE_WHITE` on dark / `NEUTRAL_TEXT_BLACK` on light —
            // exactly that role), byte-identical with zero mode logic.
            let clip = self.overflow_style.borrow().content_clip(
                overflow_rect,
                radius,
                openapp_style::Border::NONE,
                &ctx.theme.radius,
            );
            ctx.painter.save();
            ctx.painter.clip_rrect(clip.band, clip.corner_radius);
            let content = self
                .overflow_style
                .borrow()
                .box_insets(
                    openapp_geo::Insets::ZERO,
                    openapp_style::Border::NONE,
                    &ctx.theme.spacing,
                )
                .content_rect(overflow_rect);
            let indicator_fg = ctx.app_theme().on_background;
            if let Some(icon) = self.overflow_icon.as_ref() {
                // Square glyph box ≈ the pill's content height (22px tall)
                // inset 3px each side so the glyph does not touch the
                // rounded corners → a 16px square centered in the 32×22
                // pill. Fixed inset constant (not a public sizing API).
                const GLYPH_INSET: f32 = 3.0;
                let glyph_side =
                    (content.size.height.min(content.size.width) - GLYPH_INSET * 2.0).max(0.0);
                let glyph_rect = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        content.origin.x + (content.size.width - glyph_side) * 0.5,
                        content.origin.y + (content.size.height - glyph_side) * 0.5,
                    ),
                    size: Size {
                        width: glyph_side,
                        height: glyph_side,
                    },
                };
                if let Some(image) = icon.rasterized_image_or_tinted(
                    glyph_side,
                    glyph_side,
                    ctx.scale_factor,
                    openapp_paint::IconInk::inherited(indicator_fg),
                ) {
                    ctx.painter.draw_image(&image, glyph_rect);
                }
            } else {
                // Three horizontal dots — ASCII shorthand for the
                // overflow ellipsis (real `…` glyph requires the text
                // layout engine; v0.1 paints three small filled
                // circles centered in the pill which matches the
                // common "More" affordance).
                // Reuse the hoisted `indicator_fg` (SSOT) so the dots and a
                // themed overflow glyph never diverge.
                // w3-40 — centred on the content box like the glyph branch
                // (they sat 2px toward the leading edge, which a mirrored pill
                // turned into a 4px mis-mirror): a symmetric mark centred in
                // its box is direction-invariant, with no mirror path of its own.
                let dot_color = indicator_fg;
                let dot_r = 1.5;
                let cy = overflow_origin_y + 11.0;
                let mid_x = content.origin.x + content.size.width * 0.5;
                for i in 0..3 {
                    let cx = mid_x + (i as f32 - 1.0) * 6.0;
                    ctx.painter.fill_circle(
                        openapp_geo::space::Point::new(cx, cy),
                        dot_r,
                        &Paint::Solid(dot_color),
                    );
                }
            }
            ctx.painter.restore();
        }
    }
}

impl openapp_widget::Sizable for Toolbar {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// **CARD A8 / `style-one-storage`** — Toolbar's one style storage; the
/// property builders come with it. It honours `padding` (read through
/// `Self::resolved_padding`) and `background` (the band fill, over the
/// theme-fill stock pack in `paint`). The band is a full-bleed rect, not a
/// control (never focusable; its pointer states wash only the overflow pill
/// or a child button), so border, radius, shadow, outline and the state
/// slots are rejected.
impl Styleable for Toolbar {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        matches!(target, StyleTarget::Background | StyleTarget::Padding)
    }
}

/// styleable-adoption family 4 — the overflow pill's stock pack: at rest the
/// pill reads as a hovered toolbar button ([`openapp_style::defaults::toolbar_overflow_wash`]
/// is its fill, a declared fill); its pointer rungs are the stock layers on
/// the bar's background ground. No disabled rung: the runtime's layer dims a
/// disabled bar.
fn overflow_pill_slots(theme: &openapp_style::Theme) -> StyleSlots {
    use openapp_style::defaults::{wash_slot, WashState};
    let ground = openapp_style::GroundRole::Background;
    StyleSlots::default()
        .with_base(
            openapp_style::Style::default()
                .with_background(openapp_style::defaults::toolbar_overflow_wash(theme)),
        )
        .with_hover(wash_slot(theme, ground, WashState::Hover))
        .with_active(wash_slot(theme, ground, WashState::Pressed))
}

// The trigger is a real child; the host paints its existing part. A zero
// first-solve footprint keeps it out of the item budget; the host's structural
// placement stamps the same 32x22 pill rect, and Mapping hides it when absent.
struct ToolbarOverflowChip {
    live: Signal<bool>,
    drawer: Rc<ToolbarDrawer>,
    chrome: Rc<RefCell<openapp_widget::SurfaceChrome>>,
    effects: openapp_widget::SurfacePaintState,
    popup_host: crate::owner_popup::OwnerPopup,
}
impl Renderable for ToolbarOverflowChip {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let stock = openapp_style::resolve_style_slots(
            &ctx.theme,
            &StyleSlots::default(),
            &openapp_style::defaults::button_slots(
                ctx.app_theme(),
                openapp_style::ButtonVariantKind::Toolbar,
            ),
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::default(),
        );
        let radius = self
            .chrome
            .borrow()
            .radius(stock.corner_radius, &ctx.theme.radius);
        let (ring, armed) = crate::pseudo_state_paint::default_focus_ring(
            crate::pseudo_state_paint::PseudoStateRead::read(ctx),
            ctx.app_theme(),
        );
        self.effects.paint_outline(ctx, bounds, radius, ring, armed);
    }
}
impl Widget for ToolbarOverflowChip {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node || !self.live.peek() {
            return openapp_widget::AxActionTable::default();
        }
        let expanded = self.drawer.drawer_open.peek();
        let table =
            openapp_widget::AxActionTable::default().expansion(
                expanded,
                |action, _| match action {
                    openapp_a11y::AxExpandAction::Expand => {
                        self.drawer.open();
                    }
                    openapp_a11y::AxExpandAction::Collapse => {
                        self.drawer.drawer_open.set(false);
                    }
                },
            );
        if expanded {
            table
        } else {
            table.click(|_| {
                self.drawer.open();
            })
        }
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, _bounds: Rect) {
        self.effects
            .prepare_outline(crate::pseudo_state_paint::stock_ring_armed_reach(
                ctx.app_theme,
            ));
    }
    fn paint_overflow(&self) -> Insets {
        self.effects.outline_reach()
    }
    fn ink_overflow(&self) -> Insets {
        self.effects.painted_outline_reach()
    }
    fn anchor_reach(&self) -> Insets {
        self.effects.armed_reach()
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new()
            .skip_hits(openapp_widget::MappingValue::<bool>::from(self.live.clone()).map(|on| !on))
    }
    fn type_name(&self) -> &'static str {
        "ToolbarOverflowChip"
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                // Heat 1 / U6-9 — the catalog's word.
                .with_name(Some(crate::collection_a11y::ax_readout(
                    crate::bundled_i18n::tr!("toolbar-overflow-label"),
                )))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_expanded(Some(self.drawer.drawer_open.get())),
                ),
        )
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.popup_host.registered() {
            return;
        }
        let drawer = Rc::clone(&self.drawer);
        let live = self.live.read_only();
        let owner = drawer.anchor.read_only();
        // Trigger visibility and the actual toolbar publication share the same
        // within controller. A cleared reactive anchor cannot retain an orphan.
        let eligible =
            openapp_signals::MaybeSignal::computed(move || live.get() && owner.get().is_some());
        let host = openapp_widget::PopupWhen::from_popup(drawer.drawer_open.clone(), move || {
            drawer.popup()
        })
        .within_read(eligible);
        self.popup_host.register(arena, host);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.popup_host.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_host.contribution()
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: 0.0,
            })
        }))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_host.placement(own.width)
    }
}

impl Toolbar {
    fn open_overflow(&self) -> EventResult {
        self.drawer.open()
    }

    /// The overflow pill's box inside the bar's `bounds` — the ONE placement
    /// paint and the pointer arm share: anchored to the trailing edge inside
    /// the declared padding, vertically centred.
    /// The "…" chip's x inside the toolbar (its prepared rect's offset
    /// from the committed box): the drawer's `Below` offset. `0` before geometry.
    fn overflow_chip_offset_x(&self) -> f32 {
        self.geometry_bounds.peek().map_or(0.0, |bounds| {
            self.overflow_pill_rect(bounds).origin.x - bounds.origin.x
        })
    }

    /// __test-support — the "…" overflow chip's VISUAL rect in the
    /// toolbar's committed space (mirrored under RTL), from the
    /// prepared bounds (`None` before geometry or while nothing overflows).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn overflow_chip_rect_for_test(&self) -> Option<Rect> {
        let shown = self.drawer.overflow_state.borrow().show_overflow_indicator;
        self.geometry_bounds
            .peek()
            .filter(|_| shown)
            .map(|_| self.pill_rect())
    }

    /// The overflow pill's VISUAL box: the logical placement
    /// ([`Self::overflow_pill_rect`], the trailing edge) mirrored within the
    /// bar under RTL. The ONE rect paint (`ctx.direction`) and the pointer arm
    /// (the bound direction source) share. The drawer's `Below` offset stays
    /// logical ([`Self::overflow_chip_offset_x`]): `resolve_anchor` mirrors
    /// the popup within its target itself.
    fn pill_rect(&self) -> Rect {
        let local = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds
                .visual(local, self.overflow_pill_rect(local)),
        )
    }

    fn overflow_pill_rect<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
    ) -> openapp_geo::space::Rect<S> {
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                bounds.origin.x + bounds.size.width
                    - self.resolved_padding().right
                    - OVERFLOW_BUTTON_WIDTH,
                bounds.origin.y + centred_offset(bounds.size.height, 22.0),
            ),
            size: Size {
                width: OVERFLOW_BUTTON_WIDTH,
                height: 22.0,
            },
        }
    }

    /// The pill's live states: the node's pointer bits only while the
    /// pointer is on the pill (or, with no pointer position known, the
    /// node's bits as driven). A disabled bar takes no pointer layer.
    fn pill_states(
        &self,
        psr: crate::pseudo_state_paint::PseudoStateRead,
    ) -> openapp_style::PseudoStates {
        let on_pill = self.pointer_on_pill.get().unwrap_or(true) && !psr.disabled();
        openapp_style::PseudoStates::new()
            .with_hover(on_pill && psr.hovered())
            .with_active(on_pill && psr.active())
            .with_pressed(on_pill && psr.pressed())
            .with_disabled(psr.disabled())
    }

    /// The declared `padding` through the one resolver, else
    /// `Insets::default()`; a bound `Signal<Insets>` subscribes the measure.
    fn resolved_padding(&self) -> Insets {
        openapp_geo::ContentInsets::new(
            crate::pseudo_state_paint::resolve_declared_for_layout(
                &self.length_context.cascade(),
                &self.slots,
            )
            .padding,
        )
        .edges()
    }

    /// Resolve the inter-child gap from the covering cascade (see the `gap`
    /// field).
    fn resolve_gap(&self, cascade: &openapp_style::ComputedStyle) {
        self.gap
            .set(openapp_style::defaults::toolbar_gap(&cascade.spacing));
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Toolbar {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Toolbar {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.drawer.anchor);
    }
    fn prepare_geometry(&self, _ctx: &openapp_widget::GeometryCtx<'_>, _bounds: Rect) {
        self.drawer.offset.set(self.overflow_chip_offset_x());
    }
    fn paint_overflow(&self) -> Insets {
        self.overflow_style
            .borrow()
            .overflow(openapp_paint::Shadow::NONE)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        self.overflow_style.borrow().ink_overflow()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds)
                .and(openapp_widget::GeometryMount::prepare()),
        )
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { key, modifiers, .. } = event {
            if !(modifiers.accelerator_class() || modifiers.alt) {
                if matches!(self.roving.handle(ctx, event), EventResult::Handled) {
                    return EventResult::Handled;
                }
                if self.overflow_node.id() == ctx.target()
                    && matches!(
                        key,
                        openapp_platform::Key::Space | openapp_platform::Key::Enter
                    )
                {
                    return self.open_overflow();
                }
            }
        }
        // styleable-adoption family 4 — track whether the live pointer is on
        // the overflow pill, so the pill's pointer rungs paint only there.
        // The committed bounds share the delivered pointer's space.
        if let UiEvent::MouseMove { pos, .. } = event {
            let on = self.drawer.overflow_state.borrow().show_overflow_indicator
                && self
                    .geometry_bounds
                    .peek()
                    .is_some_and(|_| self.pill_rect().contains(*pos));
            if self.pointer_on_pill.peek() != Some(on) {
                self.pointer_on_pill.set(Some(on));
            }
            return EventResult::Ignored;
        }
        // D4 BINDING (card spec p4-13-toolbar-and-badge.md:65-70) — the
        // Toolbar's overflow drawer instantiates a `Popup` (the popup panel
        // around a `Column`) from P4.3 on overflow-indicator click. No
        // parallel popup implementation; the structural witness is the
        // `Popup::new(..)` call inside
        // `ToolbarDrawer::popup`. The runtime-side
        // `push_popup` mount path lands once a consumer card wires
        // it (the same shape as `command_palette.rs` /
        // `menu_widget.rs`'s Popup-owning surfaces).
        //
        // Hit-test scoping: Toolbar's `handle` only receives a
        // `MouseDown` when the runtime's hit-test routed it to the
        // toolbar's bounds AND no child consumed it. The runtime
        // routes by widget bounds; child buttons consume their own
        // `MouseDown`/`MouseUp`. The remaining surface is the
        // toolbar's chrome — predominantly the overflow indicator
        // when one is shown. v0.1 invokes the Popup instantiation
        // when (a) the overflow indicator is visible AND (b) the
        // overflow mode is `Popup` — Wrap/Truncate do not open a
        // popup. The per-pixel bounds check for the indicator's
        // rect is a v0.2 polish (currently any left-click on toolbar
        // chrome with an active indicator opens the popup).
        if let UiEvent::MouseDown {
            button: MouseButton::Left,
            ..
        } = event
        {
            let state = self.drawer.overflow_state.borrow();
            let has_overflow = state.show_overflow_indicator;
            drop(state);
            if has_overflow {
                // The real More trigger owns the PopupWhen child. Opening only
                // writes drawer_open; the controller mounts after dispatch, so
                // its factory does not re-enter the handler's arena borrows.
                // w3-39 — the drawer anchors below the bar at the chip's x
                // (from the prepared chip rect), never at the press position.
                // Idempotent: nothing to mount while the drawer is open. The
                // mounting site owns the open fact; the drawer's dismissal
                // resets it.
                return self.open_overflow();
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        false
    }
    fn roving_tab_stop(
        &self,
        arena: &WidgetArena,
        focused: Option<WidgetId>,
        members: &mut Vec<WidgetId>,
    ) -> Option<usize> {
        if members.is_empty() {
            return Some(self.roving.tab_stop(focused, members));
        }
        let state = self.drawer.overflow_state.borrow();
        let roots: Vec<_> = state
            .visible
            .iter()
            .filter_map(|i| self.drawer.children.borrow().ids().get(*i).copied())
            .chain(self.overflow_node.id())
            .collect();
        let visible: Vec<_> = roots
            .into_iter()
            .flat_map(|root| openapp_widget::FocusManager::focus_members_in(arena, root))
            .collect();
        members.retain(|member| visible.contains(member));
        if members.is_empty() {
            return Some(0);
        }
        Some(self.roving.tab_stop(focused, members))
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.resolve_gap(cascade);
        let mut style = self.layout_style().resolve_spacing(&cascade.spacing);
        // Configured chrome belongs to the connected declaration too. Empty
        // toolbars have no children from which a solver could infer this band.
        // An explicit Sizable height remains the stronger caller declaration.
        // Card api-tuning-consts — a DECLARED `bar_height` is exact (the app's
        // call); the undeclared stock band is a FLOOR: the heading row pitch as
        // the minimum, so a child taller than the pitch (a theme whose body type
        // outgrows its heading step, a tall control) keeps its natural height and
        // the band grows to fit it instead of squashing it.
        // Heat 3 / U5-1 c — an EMPTY toolbar is still a bar: it takes the full
        // available width (its parent's content box) unless a width is
        // declared.
        if style.width.is_none() && self.drawer.children.borrow().ids().is_empty() {
            style.width = Some(openapp_style::Dimension::Percent(1.0));
        }
        if style.height.is_none() {
            match self.height {
                Some(declared) => style.height = Some(openapp_style::Dimension::Px(declared)),
                None if style.min_height.is_none() => {
                    style.min_height = Some(openapp_style::Dimension::Px(Self::stock_bar_height(
                        cascade,
                    )));
                }
                None => {}
            }
        }
        style
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        let items = self.drawer.children.borrow();
        out.extend(items.ids().iter().copied());
        // Once realized, More remains declared even while item removal empties
        // the pool. Its PopupWhen host must retire with the outgoing toolbar.
        // A bar born empty never realizes More and remains a measured leaf.
        out.extend(self.overflow_node.id());
    }
    fn type_name(&self) -> &'static str {
        "Toolbar"
    }

    /// **STICKY-ON-SCROLL (v1) — the first-class hook the runtime reads.**
    /// Returns `Some(StickyEdge::Top)` when [`Toolbar::sticky`] set the flag, so
    /// `paint_subtree` defers + pins this toolbar to the top of the nearest
    /// enclosing scroll viewport (and `hit_test` mirrors with the `−pin_y` point
    /// map). `None` (the default) is a plain in-flow toolbar. This is the REAL
    /// sticky-paint path.
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new()
            .sticky(self.sticky.then_some(openapp_widget::StickyEdge::Top))
    }

    /// **Accessibility node.** Published only when the app declared a role
    /// or a label through [`Accessible`](openapp_widget::Accessible); the node
    /// is the `AxRole::Toolbar` landmark. The toolbar's buttons publish their
    /// own nodes either way.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER a declared role (`Accessible::accessibility_role`) OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Toolbar` landmark
        // when only a name was supplied. A plain `toolbar()` with no a11y
        // builder still returns `None` (the v0.1 opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Toolbar;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
    /// The RETAINED compat drain: realizes any still-PENDING value-boxed
    /// children at this
    /// toolbar's own insert, appending their ids AFTER the cx-adopted ones
    /// (mode-stable declaration order). A fully cx-built toolbar
    /// has nothing pending — this visits nothing.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.drawer.children.borrow_mut().realize(arena);
        if !self.drawer.children.borrow().ids().is_empty() {
            self.overflow_node.realize(arena);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.overflow_node.forget(id);
        if let Some(index) = self.drawer.children.borrow_mut().forget(id) {
            self.child_kinds.remove(index);
            self.drawer.child_popup_builders.borrow_mut().remove(index);
            self.remembered_child_widths.get_mut().clear();
            self.last_placed_child_widths.get_mut().clear();
            *self.drawer.overflow_state.borrow_mut() = OverflowDecision::default();
        }
    }

    // P4.15.14-a — `Toolbar::__lay_out_children` (the SA32 hook the deleted
    // old per-container driver called: it pre-measured the children, ran the
    // swap-active real-width overflow recompute, computed the inline-run
    // placement, and staged `pending_child_rects`) is RETIRED. Under the
    // connected tree the Toolbar's `structural_placement` (P4.15.14-a1)
    // runs the SAME bounded-one-re-solve overflow protocol
    // (`resolve_overflow_from_solved_widths`) fed the children's SOLVED
    // widths + the solved Toolbar box, and the post-solve structural pass
    // stamps each child's real placement; the `pending_child_rects` staging
    // channel is gone.

    /// Toolbar items sit END TO END along the bar with the resolved
    /// item gap between them. `gap` reads the SAME `self.gap` cell the item
    /// placement carves with (stamped from `defaults::toolbar_gap` by
    /// `Self::resolve_gap`), so the floor follows a spacing-ramp change
    /// exactly as the layout does.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::sequence(
            openapp_widget::FlexDirection::Row,
            self.gap.get(),
            openapp_widget::FloorAxes::Both,
            self.drawer.children.borrow().ids().iter().copied(),
        ))
    }
    /// An EMPTY toolbar (its contribution below is `None`
    /// until a child registers) measures as a bar: the available width (zero
    /// at a min-content probe), and no height of its own — the band is its
    /// `layout_style_resolved` floor (or declared height). A populated
    /// toolbar answers nothing here.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        if !self.drawer.children.borrow().ids().is_empty() {
            return None;
        }
        Some(Box::new(|input: openapp_widget::MeasureInput| {
            openapp_widget::Measured::new(Size {
                width: input
                    .width
                    .filter(|w| w.is_finite())
                    .unwrap_or(0.0)
                    .max(0.0),
                height: 0.0,
            })
        }))
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // P4.15.14-a1 — the per-child REAL placement is now supplied
        // POST-solve by `structural_placement` (overflow membership from the
        // children's SOLVED widths + the solved Toolbar box), NOT the old
        // driver's `pending_child_rects` stage. `taffy_style_contribution` returns an
        // own-size-only `StructuralContainer` (children EMPTY): the children
        // stay in-flow so the window-root solve sizes them naturally (the
        // intrinsic-width input the structural pass reads for the overflow
        // decision), then the post-solve pass re-stamps each child Absolute at
        // its REAL placement rect — greening the G8 narrow-fitting-children
        // family ON the substrate. This retires the `pending_child_rects` read
        // as the authoritative source. `None` only pre-registration (no
        // children) so the reconcile does not record a childless Toolbar.
        if self.drawer.children.borrow().ids().is_empty() {
            return None;
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            // None HERE (the `taffy_style_contribution` first-solve contribution) → the
            // ADR §(a) size-unpin rule (root → viewport, non-root → Auto), so
            // the children solve IN-FLOW on the first window-root solve and
            // supply the intrinsic-width input the post-solve pass reads.
            // P4.15.21 — note: the POST-solve `structural_placement` then
            // returns `own_size: Some(own_solved_size)` to PIN the toolbar to
            // its solved box; a non-root own-size-only container left at this
            // `Auto` after every child is re-stamped Absolute would collapse
            // to 0×0 on the re-solve. So the toolbar does NOT merely "fill the
            // box its parent assigns" like Sidebar/Splitter — it self-pins
            // post-solve (see `structural_placement`).
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **Cross-axis CENTER for the toolbar band.** The Toolbar's node lays its
    /// children along a horizontal band, so the CROSS axis is vertical. The
    /// default (`Stretch`) would size every in-flow child to the band height —
    /// erasing the intrinsic height difference between a tall child (a button,
    /// whose intrinsic height drives the band) and a short one (a plain
    /// `text(...)` label, ~ its font line height). [`Self::structural_placement`]
    /// then reads those SOLVED per-child heights to center each child in the
    /// band; with `Stretch` every height equals the band, so the short label
    /// stayed top-anchored and CLIPPED against the band's top edge.
    ///
    /// Returning `Center` keeps each in-flow child at its intrinsic height in
    /// the connected solve, so `structural_placement` sees the real per-child
    /// heights and centers the label — while a child that already solved to the
    /// band height (the tallest button) centers to a zero offset, keeping its
    /// appearance byte-identical. `separator()` / `flexible_space()` sentinels
    /// are re-stamped to the full band height in `structural_placement`
    /// regardless (the hairline must span the band).
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        Some(openapp_widget::AlignItems::Center)
    }

    /// **The DRIVER-INDEPENDENT
    /// structural-placement source.**
    ///
    /// Computes each child's REAL placement rect from the SOLVED Toolbar box
    /// (`own_solved_size`) + the children's SOLVED widths (`solved_children`,
    /// supplied by the post-window-solve pass from the connected tree — NOT
    /// the old driver's pre-measure). The overflow membership is recomputed
    /// from the REAL solved widths via the UNCHANGED
    /// `Self::resolve_overflow_from_solved_widths` (the
    /// bounded-one-re-solve protocol), so narrow children that genuinely fit
    /// get their REAL placements (non-degenerate) instead of
    /// `Rect::default()` — the fix ON the substrate. The per-child
    /// placement arithmetic is byte-for-byte the `__lay_out_children` body,
    /// fed the solved box + the real-width membership. `own_size` is
    /// `Some` of the CORRECTED box (the Toolbar PINS
    /// itself to its solve-derived box, with the WIDTH raised to its true
    /// content extent `padding_x + Σ real_widths + gap*(n-1)` ONLY WHEN the
    /// node solved to its bare intrinsic content sum (the fit-content
    /// undershoot), since the Toolbar's own gap+padding are never expressed
    /// on its empty-children `StructuralContainer` node; when the solved
    /// width is instead a parent CONSTRAINT (root viewport / narrow or wide
    /// slot) it is honored UNCHANGED. An own-size-only structural container
    /// left at the non-root `Auto` after every child is re-stamped `Absolute`
    /// collapses to 0×0 on the post-restamp re-solve. This mirrors
    /// `DisclosureGroup`'s `own_size: Some`, but pins the SOLVE-DERIVED own
    /// box, not an imperative animated height). The decision is
    /// PUBLISHED into `overflow_state` so the paint indicator (LEG 2) +
    /// popup-click path consume the SAME real-width membership — exactly as
    /// the swap-active `__lay_out_children` arm does today. This retires the
    /// `pending_child_rects` stage as the authoritative placement source.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let content_insets = openapp_geo::ContentInsets::new(self.resolved_padding());
        let padding = content_insets.edges();
        if self.drawer.children.borrow().ids().is_empty() {
            return None;
        }
        // Card `w7-01b2b` — pair a child with its solve BY ID: the solve lists
        // the toolbar's structural view, which omits a child lent to the open
        // drawer, so positions no longer line up.
        let children = self.drawer.children.borrow();
        let ids = children.ids();
        let solved_of = |i: usize| {
            ids.get(i)
                .and_then(|id| solved_children.iter().find(|c| c.id == *id))
        };

        // Card `w3-28a` — MEASURE (the two stabilisers, then the budget),
        // DISTRIBUTE (the overflow decision), PLACE (the rects, then the stamp
        // and the pin), in that order: each step reads what the one before it
        // wrote.
        self.forget_widths_of_larger_type(cascade);
        let real_widths = self.stabilised_child_widths(&solved_of);
        let own_box = self.stabilised_own_box(own_solved_size, &solved_of);
        let real_heights = self.solved_child_heights(&solved_of);
        let corrected_width = self.budget_width(
            own_solved_size,
            own_box,
            &real_widths,
            content_insets.horizontal(),
        );
        self.publish_overflow(real_widths, corrected_width);
        let rects = self.place_children(
            direction,
            padding,
            corrected_width,
            own_box.effective,
            &real_heights,
        );
        let mut placement = self.stamp_placement(rects, corrected_width, own_box.effective);
        if let Some(id) = self.overflow_node.id() {
            let own = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0,
                0.0,
                corrected_width,
                own_box.effective.height,
            );
            let rect = direction.visual(own, self.overflow_pill_rect(own));
            placement
                .children
                .push(openapp_widget::StructuralChildPlacement::visual(
                    id,
                    rect,
                    !self.drawer.overflow_indicator_live.peek(),
                ));
        }
        Some(placement)
    }
}

/// Where an `own`-high child starts inside a `band`-high band it is centred
/// in: half the slack, on a whole pixel. An odd slack (a 28 px control in the
/// stock 43 px band) would otherwise start the child on a half pixel, and
/// everything it draws (a hairline border, an icon's raster) would be
/// resampled across two rows. The spare half pixel goes below the child.
fn centred_offset(band: f32, own: f32) -> f32 {
    ((band - own) * 0.5).max(0.0).floor()
}

/// The stabilisers' width epsilon (nw12b / C2): a read within it of zero is a
/// stripped (out-of-flow) child, and two reads within it are the same width.
const W_EPS: f32 = 0.5;

/// The C2 stabiliser's verdict on THIS pass's solved box.
#[derive(Clone, Copy)]
struct StabilisedBox {
    /// The box the rest of the pass measures against: the solve, or the last
    /// genuine box (degenerate width), or the solve's width with the last
    /// genuine band height (degenerate height).
    effective: Size,
    /// The solve shrank to a proper re-flowed subset (or to ~0).
    degenerate_solve: bool,
    /// Width pinned by the parent, band height collapsed to a re-flowed subset.
    degenerate_height: bool,
}

// Card `w3-28a` — the steps `structural_placement` runs, in order.
impl Toolbar {
    /// Forgets the widths when the text got smaller. An item in the More menu
    /// is not measured in the bar, so its remembered width would stay the one
    /// of the larger text. With no width it goes back to the bar, which
    /// measures it and then decides again. Larger text gives no item more room,
    /// so an item in the menu stays there.
    fn forget_widths_of_larger_type(&self, theme: &openapp_style::ComputedStyle) {
        let size = crate::typography::scaled_content_size(theme.font_size);
        if size < self.remembered_type_size.replace(size) {
            self.remembered_child_widths.borrow_mut().fill(0.0);
        }
    }

    /// The children's REAL widths, by kind: Regular → its solved width;
    /// Separator/FlexibleSpace keep their concrete/sentinel widths (the
    /// SAME `real_widths` shape the swap-active `__lay_out_children` arm
    /// builds). `solved_children` is in `children()` (= `child_ids`)
    /// declaration order, so we pair positionally; a missing entry
    /// (defensive) reads 0.0.
    ///
    /// **nw12b — stripped-child-width stabiliser.** A Regular child that
    /// has overflowed was stamped `position: Absolute` by a prior pass, so
    /// on this re-solve it reads back a stripped ~0 width. Feeding that 0
    /// straight into the overflow decision would make it sum only the
    /// surviving inline widths and spuriously conclude "everything fits",
    /// dissolving the chip and tearing the open drawer down (blocker 3).
    /// Instead REMEMBER each child's intrinsic width the last time it
    /// solved in-flow (`> W_EPS`), and substitute the remembered value when
    /// the current solve reads a stripped ~0. The decision then turns on
    /// stable intrinsic widths + `available_width`, not on which children
    /// happen to be out-of-flow this pass. See `remembered_child_widths`.
    ///
    /// OWNS the `remembered_child_widths` write (an in-flow
    /// solve refreshes its entry; a stripped one reads it).
    fn stabilised_child_widths<'s>(
        &self,
        solved_of: &dyn Fn(usize) -> Option<&'s openapp_widget::SolvedChild>,
    ) -> Vec<f32> {
        let mut remembered = self.remembered_child_widths.borrow_mut();
        if remembered.len() != self.child_kinds.len() {
            remembered.resize(self.child_kinds.len(), 0.0);
        }
        let real_widths: Vec<f32> = self
            .child_kinds
            .iter()
            .enumerate()
            .map(|(i, k)| match k {
                ToolbarChildKind::Separator => SEPARATOR_WIDTH,
                ToolbarChildKind::FlexibleSpace => 0.0,
                ToolbarChildKind::Regular => {
                    // A child lent to the open drawer is absent from this
                    // solve (card `w7-01b2b`): it reads 0 and keeps its
                    // remembered width, so the decision cannot flap.
                    let solved = solved_of(i).map(|child| child.size.width).unwrap_or(0.0);
                    if solved > W_EPS {
                        // In-flow this pass — the solve is authoritative; refresh
                        // the remembered intrinsic width.
                        remembered[i] = solved;
                        solved
                    } else {
                        // Stripped (out-of-flow / drawer-resident) — the ~0
                        // read is an artifact, not a genuine shrink. Fall back
                        // to the last in-flow width so the overflow decision
                        // stays stable across the popup-mount restamp.
                        remembered[i]
                    }
                }
            })
            .collect();
        drop(remembered);
        real_widths
    }

    /// ── C2 — the CONTAINER-width stabiliser (one level up from the nw12b
    ///    per-child one above) ──────────────────────────────────────────
    ///
    /// `own_solved_size` is the box the connected solve assigned the toolbar
    /// node THIS pass, and every overflow read below derives from it. It is
    /// trustworthy only when the pass actually solved the toolbar over its
    /// WHOLE child set. It does not when the reconcile re-visited the
    /// toolbar node (resetting it to the size-unpin `Auto`) but NOT its
    /// children (which keep the previous pass's `position: Absolute`
    /// stamps) — the arena's ancestor cascade marks a container
    /// `layout_dirty` LAYOUT-ONLY when a DESCENDANT is self-dirty, and the
    /// reconcile pulls a container's parent-owned children into the visit
    /// set only for a SELF-dirty container. The `Auto` node then solves to
    /// the width of whichever few children are still in flow, and feeding
    /// that into `decide_overflow` drops children that fit comfortably.
    ///
    /// DISCRIMINANT (the "how do we know THIS solve is an artifact"
    /// question). Two facts about what an out-of-flow child reads back
    /// shape it — both MEASURED, not assumed:
    ///
    ///   * a child still carrying our previous pass's `Absolute` stamp
    ///     reads back EXACTLY the width we stamped it at (the stamp is
    ///     `Length`), NOT `~0`. So "some child read 0" is NOT the signal;
    ///     the observed collapses were `own_solved` = 123px and 36px while
    ///     every child still read its full 60px.
    ///   * an `Auto` node's content size is the sum of its IN-FLOW children
    ///     only. So on a partial pass the node's own width is EXACTLY the
    ///     sum of the children the reconcile re-flowed this pass — the
    ///     "fit-content over a PROPER SUBSET" signature.
    ///
    /// A pass is therefore degenerate iff the node reports a SHRINK below
    /// the last genuine width AND either
    ///   (a) it solved to ~0 (every child out of flow — the total collapse),
    ///       or
    ///   (b) its own width equals the summed widths of exactly the children
    ///       whose solved width MOVED this pass (`last_placed_child_widths`
    ///       is the previous pass's stamp, so a child whose read differs was
    ///       necessarily re-styled back into flow), while at least one child
    ///       did NOT move (i.e. the re-flowed set is a PROPER subset).
    ///
    /// Why this cannot swallow a genuine narrow window:
    ///   * a resize / direction flip reconciles with a FULL walk, so EVERY
    ///     child is back in flow and an undeclared node's width IS the full
    ///     content sum — (b)'s proper-subset term is false;
    ///   * a parent-assigned or declared definite box reads the CONSTRAINT,
    ///     which does not coincide with the re-flowed subtotal — (b)'s
    ///     equality term is false (witnessed by a 300px
    ///     regression arm: own=300 vs re-flowed subtotal 36);
    ///   * on the FIRST pass the remembered width is `0.0`, so the shrink
    ///     term is false and the solve is taken as genuine.
    /// In every ambiguous case the guard does NOT fire and the raw solve is
    /// used — the fail-safe direction (today's behavior).
    ///
    /// READS the remembered width and band height (written
    /// only by [`Self::budget_width`], after this step); writes nothing.
    fn stabilised_own_box<'s>(
        &self,
        own_solved_size: Size,
        solved_of: &dyn Fn(usize) -> Option<&'s openapp_widget::SolvedChild>,
    ) -> StabilisedBox {
        let raw_solved_widths: Vec<f32> = (0..self.child_kinds.len())
            .map(|i| solved_of(i).map(|child| child.size.width).unwrap_or(0.0))
            .collect();
        // Which children measurably MOVED off the width we stamped them at last
        // pass ⇒ the reconcile re-styled them, so they are back IN FLOW and
        // feeding the node's content size. An absent entry (first pass) counts
        // as moved; the remembered-width term below keeps that pass genuine.
        let last_placed = self.last_placed_child_widths.borrow();
        let reflowed: Vec<bool> = raw_solved_widths
            .iter()
            .enumerate()
            .map(|(i, w)| match last_placed.get(i) {
                Some(prev) => (w - prev).abs() > W_EPS,
                None => true,
            })
            .collect();
        drop(last_placed);
        let reflowed_sum: f32 = raw_solved_widths
            .iter()
            .zip(reflowed.iter())
            .filter(|(_, moved)| **moved)
            .map(|(w, _)| *w)
            .sum();
        let partial_subset_fit = reflowed.iter().any(|m| *m)
            && reflowed.iter().any(|m| !*m)
            && (own_solved_size.width - reflowed_sum).abs() <= W_EPS;
        // sizing-ssot-33 fix-tail: the HEIGHT-axis analogue of `partial_subset_fit`.
        // Post-`-31`, a bare `column()`/`row()` PARENT stretches the toolbar to
        // its cross extent, so a toolbar hosted in one (the common case now)
        // has its WIDTH PINNED by the parent — `own_solved_size.width` no
        // longer shrinks to the re-flowed subtotal on a partial re-visit, so
        // the width-keyed `degenerate_solve` above can NOT see the partial
        // pass. But the band's own HEIGHT is fit-content and still collapses to
        // the in-flow subset (a re-visited `Auto` node solves its cross extent
        // over only the children still in flow; the tall out-of-flow children
        // keep their `Absolute` stamps and drop out of the parent's
        // fit-content), so a 32px band re-renders at the 14px line height of
        // the one re-flowed `text(...)` leaf. `behav_c2_toolbar_sibling_
        // relayout_no_spurious_overflow::descendant_relayout_does_not_
        // spuriously_overflow_toolbar` (:233) pins that collapse (1200x32 ->
        // 1200x14). Symmetric discriminant: a PROPER re-flowed subset whose own
        // solved height equals the MAX height among exactly the re-flowed
        // children (fit-content over the moved subset). On a GENUINE full walk
        // every child is in flow, so `own_height == max(ALL heights)` while the
        // moved subset's max is smaller (or the subset is not proper) — the
        // equality/proper-subset terms are false and the guard does not fire.
        // dump evidence: session scratchpad ssot33_fixtail/red1_*.png.
        let raw_solved_heights: Vec<f32> = (0..self.child_kinds.len())
            .map(|i| solved_of(i).map(|child| child.size.height).unwrap_or(0.0))
            .collect();
        let reflowed_max_height: f32 = raw_solved_heights
            .iter()
            .zip(reflowed.iter())
            .filter(|(_, moved)| **moved)
            .map(|(h, _)| *h)
            .fold(0.0_f32, f32::max);
        let partial_subset_height_fit = reflowed.iter().any(|m| *m)
            && reflowed.iter().any(|m| !*m)
            && (own_solved_size.height - reflowed_max_height).abs() <= W_EPS;
        let remembered_width = *self.remembered_available_width.borrow();
        let remembered_height = *self.remembered_own_height.borrow();
        let solved_width = own_solved_size.width;
        let degenerate_solve = remembered_width > W_EPS
            && solved_width + W_EPS < remembered_width
            && (solved_width <= W_EPS || partial_subset_fit);
        // sizing-ssot-33 fix-tail: fires ONLY on the width-pinned partial pass
        // the width-keyed `degenerate_solve` cannot see — a genuine HEIGHT
        // shrink below the remembered band height over a proper re-flowed
        // subset. Independent of `degenerate_solve` (mutually exclusive in
        // practice: `degenerate_solve` needs a width shrink, this needs the
        // width pinned) so it never double-counts.
        let degenerate_height = !degenerate_solve
            && remembered_height > W_EPS
            && own_solved_size.height + W_EPS < remembered_height
            && partial_subset_height_fit;
        let effective_own_size = if degenerate_solve {
            // Substitute the last GENUINE box — the CORRECTED post-gap-fold
            // budget (the overflow-decision SSOT), NOT the raw solve. The two
            // differ only when the last genuine pass solved to bare content:
            // there the raw solve UNDERSHOOTS by the toolbar's own
            // gap+padding (never expressed on its empty-children node), and
            // substituting it would feed `decide_overflow` a budget below the
            // content it must hold — a sub-epsilon width drift then drops
            // trailing children that fit (the F4 Arm-5 hole: raw 480
            // substituted where the 536 budget was owed). When the last
            // genuine width was instead a parent constraint (a narrow slot),
            // corrected == raw and the toolbar keeps overflowing against
            // that constraint unchanged. Which of the two cases the
            // remembered width came from is `remembered_solved_to_bare_content`,
            // consumed by the gap-fold branch below (a degenerate pass cannot
            // re-derive the classification: comparing the remembered width
            // against THIS pass's content is exactly the stale-vs-fresh
            // mismatch that opened the hole).
            Size {
                width: remembered_width,
                height: remembered_height,
            }
        } else if degenerate_height {
            // sizing-ssot-33 fix-tail: the parent LEGITIMATELY pinned the width
            // (the `-31` cross-stretch — the toolbar SHOULD span its column/row
            // parent, so the wide box is the intended new look, not a
            // regression); only the band HEIGHT collapsed. Keep the pinned
            // width, restore the stabilised band height.
            Size {
                width: own_solved_size.width,
                height: remembered_height,
            }
        } else {
            own_solved_size
        };
        StabilisedBox {
            effective: effective_own_size,
            degenerate_solve,
            degenerate_height,
        }
    }

    /// Per-child SOLVED cross-axis (height) extents for a Regular child —
    /// the input to the CROSS-AXIS CENTER placement below. A plain
    /// `text(...)` label solves to roughly its font line height (well under
    /// the band), so top-anchoring it (the pre-fix `y = padding.top` for
    /// every child) sat it flush against the band's top edge and clipped;
    /// centering each Regular child by its OWN solved height fixes that.
    /// Sentinels (`Separator`/`FlexibleSpace`) are stretched to the full
    /// band (hairline spans the band; flexible space is zero-width), so
    /// their entry here is unused (`0.0` placeholder).
    fn solved_child_heights<'s>(
        &self,
        solved_of: &dyn Fn(usize) -> Option<&'s openapp_widget::SolvedChild>,
    ) -> Vec<f32> {
        let real_heights: Vec<f32> = self
            .child_kinds
            .iter()
            .enumerate()
            .map(|(i, k)| match k {
                ToolbarChildKind::Regular => {
                    solved_of(i).map(|child| child.size.height).unwrap_or(0.0)
                }
                _ => 0.0,
            })
            .collect();
        real_heights
    }

    /// Fold the toolbar's OWN gap+padding into its
    /// available_width budget WHEN (and only when) the node solved to its
    /// bare intrinsic content.
    ///
    /// The Toolbar applies its `gap` + `padding` ONLY in this hook's
    /// placement arithmetic; its `taffy_style_contribution` carries `children:`
    /// `Vec::new()` and NO gap/padding on the node, so when the node is
    /// FREE to size to its content (a NON-ROOT, content-sized toolbar in
    /// an `Auto`/fit-content slot), the in-flow solve hands back
    /// `own_solved_size.width` = the RAW child-width SUM (no gaps, no
    /// padding). That value UNDERSHOOTS the real layout extent by
    /// `total_gap + padding_x` — which makes the overflow fit-check at
    /// `decide_overflow` (`toolbar.rs:703`) spuriously fire and DROP the
    /// trailing child (col: 180 + gap 16 > available 180).
    ///
    /// The DISTINGUISHING signal between "the node sized to bare content
    /// and we owe it its own gap+padding" and "a parent assigned a
    /// definite box (a narrow root viewport that GENUINELY overflows, or a
    /// wide flex slot)" is exactly whether the solved width equals the raw
    /// child sum. When `own_solved_size.width ≈ raw_sum` the node was free
    /// to fit-content (and the gaps/padding it always intended were never
    /// expressed on the node) → its true intrinsic is `padding_x + raw_sum
    /// + total_gap`, so we use that. Otherwise the solved width IS the
    /// parent's constraint (root viewport, a too-narrow slot that must
    /// overflow, or a stretched-wider slot) and we honor it UNCHANGED —
    /// keeping ROOT-toolbar overflow (par_p415 (a)/(b)/(c), the ap11_3
    /// golden) a strict no-op. This corrects ONLY the CONTAINER-level
    /// available_width budget; it does NOT touch the per-child measured
    /// widths (the bounded re-solve protocol owns those) and is orthogonal
    /// to it. The protocol contract
    /// (usable = available_width − padding_x, with total_gap inside
    /// `decide_overflow`) is unchanged.
    ///
    /// OWNS the three remembered-value writes; only a GENUINE
    /// pass (neither degenerate flag, a non-zero solve) writes them.
    fn budget_width(
        &self,
        own_solved_size: Size,
        own_box: StabilisedBox,
        real_widths: &[f32],
        padding_x: f32,
    ) -> f32 {
        let StabilisedBox {
            effective: effective_own_size,
            degenerate_solve,
            degenerate_height,
        } = own_box;
        let solved_width = own_solved_size.width;
        let mut remembered_width = self.remembered_available_width.borrow_mut();
        let mut remembered_height = self.remembered_own_height.borrow_mut();
        let mut remembered_bare = self.remembered_solved_to_bare_content.borrow_mut();
        let real_sum: f32 = real_widths.iter().sum();
        let real_total_gap = if !real_widths.is_empty() {
            self.gap.get() * (real_widths.len().saturating_sub(1) as f32)
        } else {
            0.0
        };
        let content_extent = padding_x + real_sum + real_total_gap;
        // Did the node solve to its bare intrinsic content (the undershoot
        // signature)? Whole-px structural arithmetic; a 0.5px epsilon absorbs
        // taffy's fractional rounding without admitting a genuine constraint.
        //
        // C2 — classify against the STABILISED own width, never the raw
        // per-pass solve (on a degenerate pass the raw solve is the width of
        // the few in-flow children, which would make this test fire spuriously
        // and collapse the budget). On a GENUINE pass the equality test runs
        // against this pass's fresh solve. On a DEGENERATE pass the equality
        // test is unusable — the remembered width and this pass's `real_sum`
        // are from DIFFERENT moments, so a sub-epsilon content drift (taffy's
        // whole-px rounding turns +0.25px into a 1px `real_sum` delta) breaks
        // the equality and misfiles a bare-content toolbar as
        // parent-constrained (the F4 Arm-5 hole). Use the remembered
        // CLASSIFICATION instead — made when the width was fresh — and, for
        // the bare-content case, re-derive the budget from THIS pass's
        // stabilised `content_extent` (the per-child nw12b stabiliser keeps
        // `real_widths` genuine), so the budget tracks the drifted content
        // instead of holding a stale extent one pixel short of it.
        let solved_to_bare_content = if degenerate_solve {
            *remembered_bare
        } else {
            (effective_own_size.width - real_sum).abs() <= 0.5
        };
        let corrected_width = if solved_to_bare_content {
            content_extent
        } else {
            effective_own_size.width
        };
        // Remember the budget SSOT for the next partial pass: the CORRECTED
        // post-gap-fold width (== the raw solve when it was a parent
        // constraint) + the classification that produced it. Only a GENUINE
        // solve may refresh the memory — a degenerate pass's numbers are
        // artifacts of the partial child set. sizing-ssot-33 fix-tail: a
        // width-pinned partial pass (`degenerate_height`) is ALSO degenerate —
        // its `own_solved_size.height` is the collapsed 14px line, so it must
        // NOT overwrite the stabilised 32px band height (that would ratchet the
        // band down one partial pass at a time).
        if !degenerate_solve && !degenerate_height && solved_width > W_EPS {
            *remembered_width = corrected_width;
            *remembered_height = own_solved_size.height;
            *remembered_bare = solved_to_bare_content;
        }
        drop(remembered_width);
        drop(remembered_height);
        drop(remembered_bare);
        corrected_width
    }

    /// Recompute overflow from the REAL solved widths (the
    /// bounded-one-re-solve protocol) at the CORRECTED width + PUBLISH it
    /// into `overflow_state` so paint + popup consume the real-width
    /// membership (the SAME publish the swap-active `__lay_out_children`
    /// arm performs).
    ///
    /// OWNS the `overflow_state` write and the indicator
    /// liveness it republishes.
    fn publish_overflow(&self, real_widths: Vec<f32>, corrected_width: f32) {
        let resolve = self.resolve_overflow_from_solved_widths(&real_widths, corrected_width);
        let real_show_indicator = resolve.show_indicator;
        *self.drawer.overflow_state.borrow_mut() = OverflowDecision {
            visible: resolve.visible,
            overflowed: resolve.overflowed,
            show_overflow_indicator: resolve.show_indicator,
            available_width: corrected_width,
            measured_widths: real_widths,
        };
        // nw12 — republish indicator liveness from the REAL-solved-width
        // decision too (the connected-tree path), mirroring the direct
        // `Renderable::layout` estimate path, so the popup auto-dismiss holds
        // regardless of which layout driver is authoritative this frame.
        self.sync_overflow_indicator_live(real_show_indicator);
    }

    /// ── Per-child placement — byte-for-byte the `__lay_out_children`
    /// body, fed `own_solved_size` in place of the staged `parent_size`
    /// and the real-width `overflow_state` just published. ───────────
    ///
    /// READS the `overflow_state` just published; writes nothing.
    fn place_children(
        &self,
        direction: openapp_geo::LayoutDirection,
        padding: openapp_geo::Insets,
        corrected_width: f32,
        effective_own_size: Size,
        real_heights: &[f32],
    ) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Visual>> {
        let state = self.drawer.overflow_state.borrow();
        let mut rects = vec![
            openapp_geo::space::Rect::<openapp_geo::space::Visual>::default();
            self.drawer.children.borrow().ids().len()
        ];
        let mut x = padding.left;
        // Use the CORRECTED width (own gap+padding folded in) so the flex
        // residual matches the budget the overflow decision used — and so
        // the placed children's right edge lands inside the pinned box.
        let avail_width = corrected_width
            - padding.left
            - padding.right
            - if state.show_overflow_indicator {
                OVERFLOW_BUTTON_WIDTH + self.gap.get()
            } else {
                0.0
            };
        let mut visible_non_flex_width: f32 = 0.0;
        let mut visible_non_flex_count: usize = 0;
        let mut visible_flex_count: usize = 0;
        for &i in &state.visible {
            match self.child_kinds[i] {
                ToolbarChildKind::FlexibleSpace => visible_flex_count += 1,
                _ => {
                    visible_non_flex_width += state.measured_widths[i];
                    visible_non_flex_count += 1;
                }
            }
        }
        let visible_count = state.visible.len();
        let total_gap = if visible_count > 0 {
            self.gap.get() * (visible_count.saturating_sub(1) as f32)
        } else {
            0.0
        };
        let residual = (avail_width - visible_non_flex_width - total_gap).max(0.0);
        let per_flex = if visible_flex_count > 0 {
            residual / (visible_flex_count as f32)
        } else {
            0.0
        };
        let band_top = padding.top;
        // C2 — the STABILISED band height (see `remembered_own_height`): on a
        // degenerate pass the raw solve is the height of whichever children are
        // still in flow, which would squash the band (and every child rect
        // carved against it).
        let child_h = (effective_own_size.height - padding.top - padding.bottom).max(0.0);
        // w3-40 — the item flow is carved LOGICALLY (leading → trailing, the
        // overflow decision included) and each visible rect is mirrored within
        // the pinned own box under RTL, through the direction door.
        let own_box = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0,
            0.0,
            corrected_width,
            effective_own_size.height,
        );
        for &i in &state.visible {
            let kind = self.child_kinds[i];
            let w = match kind {
                ToolbarChildKind::FlexibleSpace => per_flex,
                _ => state.measured_widths[i],
            };
            // CROSS-AXIS CENTER (consistent for ALL children). A Regular child
            // keeps its OWN solved height and is centered vertically in the
            // band, so a short child (plain `text(...)` label) sits centered
            // instead of top-anchored/clipped. A child that solved to the full
            // band height (e.g. the tallest button, which drives the band's own
            // height) centers to a zero offset — its rect is byte-identical to
            // the pre-fix stretched rect, so button appearance is unchanged.
            // The `Separator`/`FlexibleSpace` sentinels keep the full band
            // height (the hairline must span the band; flexible space is
            // zero-width), so their cross-axis placement is unchanged.
            let (h, cy) = match kind {
                ToolbarChildKind::Regular => {
                    let own_h = real_heights[i].clamp(0.0, child_h);
                    (own_h, band_top + centred_offset(child_h, own_h))
                }
                _ => (child_h, band_top),
            };
            rects[i] = direction.visual(
                own_box,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, cy),
                    size: Size {
                        width: w,
                        height: h,
                    },
                },
            );
            x += w + self.gap.get();
            let _ = visible_non_flex_count;
        }
        // Overflowed children get zero-sized rects far off-screen.
        for &i in &state.overflowed {
            rects[i] = openapp_geo::space::Rect::<openapp_geo::space::Visual>::default();
        }
        drop(state);
        rects
    }

    /// The stamp and the pin. OWNS the `last_placed_child_widths`
    /// write (the widths about to be stamped, which the NEXT pass's reflow test
    /// reads) and the own-size pin.
    fn stamp_placement(
        &self,
        rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Visual>>,
        corrected_width: f32,
        effective_own_size: Size,
    ) -> openapp_widget::StructuralPlacement {
        let overflowed = self.drawer.overflow_state.borrow().overflowed.clone();
        let children: Vec<openapp_widget::StructuralChildPlacement> = self
            .drawer
            .children
            .borrow()
            .ids()
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                openapp_widget::StructuralChildPlacement::visual(
                    id,
                    rects.get(i).copied().unwrap_or_default(),
                    overflowed.contains(&i),
                )
            })
            .collect();
        // C2 — record the widths we are about to stamp, so the NEXT pass can
        // tell a child still carrying this stamp (out of flow) from one the
        // reconcile re-styled back into flow. See `last_placed_child_widths`.
        {
            let mut last_placed = self.last_placed_child_widths.borrow_mut();
            last_placed.clear();
            last_placed.extend(children.iter().map(|c| c.rect.size.width));
        }
        // P4.15.21 — PIN the toolbar to the box it solved THIS pass.
        //
        // The Toolbar is an own-size-only structural container: its
        // `taffy_style_contribution` returns `children: Vec::new()`, so the children
        // solve IN-FLOW on the first window-root solve, then THIS pass
        // re-stamps every child `position: Absolute` (out-of-flow). With no
        // in-flow children left and the `StructuralContainer` Taffy-style arm
        // carrying no grow/stretch, a NON-ROOT toolbar whose node is at the
        // ADR §(a) size-unpin `Auto` collapses to 0×0 on the post-restamp
        // re-solve (the root branch pins the viewport, which masked the
        // collapse for a root toolbar). Returning `Some(own_solved_size)` pins
        // the node to a definite `Length` box — the SAME box the connected
        // single-solve just assigned it — so the honoring path
        // (`shadow.rs::solve`) keeps it through the re-solve instead of
        // collapsing the Auto box. This mirrors `DisclosureGroup`'s
        // `own_size: Some`, but with a DIFFERENT shape: the Toolbar pins its
        // OWN SOLVE-DERIVED box (`own_solved_size`, recomputed each pass from
        // the current-pass solved box passed in — NOT a frozen capture),
        // whereas DisclosureGroup pins an IMPERATIVE animated `HEADER_HEIGHT +
        // rendered_h`.
        //
        // P4.15.21 follow-on — pin the CORRECTED width (`own_solved_size`
        // raised to the toolbar's true content extent = `padding_x + Σ`
        // `real_widths + gap*(n-1)` ONLY when the node solved to its bare
        // intrinsic content sum), so the committed box's right edge agrees
        // with where the placement loop lands the trailing child
        // (`x += w + self.gap`). Pinning the raw undershoot would render the
        // fitting children OUTSIDE the box. When the solved width is a parent
        // constraint, `corrected_width == own_solved_size.width` and this is
        // the prior P4.15.21 `Some(own_solved_size)` pin verbatim. The height
        // is unchanged (`own_solved_size.height`); only the width budget folds
        // in the toolbar's own gap+padding it always applied.
        //
        // C2 — BOTH axes come from the STABILISED box: `corrected_width` is
        // derived from `effective_own_size.width` above, and the height is
        // `effective_own_size.height`. The pin this hook writes is NOT
        // persistent (the next reconcile that re-visits the node resets it to
        // the size-unpin `Auto`), so pinning a degenerate partial-set solve
        // does not merely mis-place ONE frame — it is the input the NEXT
        // partial pass measures against. Stabilising here is what keeps the
        // committed box (and the overflow decision derived from it) from
        // ratcheting downward.
        openapp_widget::StructuralPlacement::new(children).with_own_size(Size {
            width: corrected_width,
            height: effective_own_size.height,
        })
    }
}

// Phase 5.7 (Color Wiring, p57-11 / D8): the file-local `is_dark_theme`
// exact-dark GUESS helper that previously lived here was ERADICATED.
// `Toolbar::paint` now reads the AUTHORITATIVE mode bit on the resolved
// `Theme` directly via `ctx.app_theme().is_dark()` (guess->fact;
// byte-identical for the built-in themes per D8b/D5), so the helper has
// no callers and is removed.

/// **One row of the overflow drawer.** It BORROWS one
/// overflowed toolbar child at its mount (the arena's loan): a one-child
/// column stretching it across the row, so the drawer shows, lays out, hits
/// and publishes the child ITSELF. It declares no child of its own: the lent
/// child reaches every walker through the arena's one structural view, and
/// the drawer's dismissal returns the loan before the drawer drops.
struct DrawerSlot {
    child: WidgetId,
    sizing: openapp_widget::LayoutStyle,
}

impl DrawerSlot {
    fn new(child: WidgetId) -> Self {
        Self {
            child,
            sizing: openapp_widget::LayoutStyle::default(),
        }
    }
}

impl openapp_widget::Sizable for DrawerSlot {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl openapp_widget::Renderable for DrawerSlot {
    fn paint(&self, _ctx: &mut openapp_widget::PaintCtx<'_>, _bounds: SpaceRect<Committed>) {}
}

impl Widget for DrawerSlot {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ToolbarDrawerSlot"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // The toolbar lends only its own overflowed children, and only to
        // its one open drawer (the shared factory is idempotent): no
        // refusal is reachable, by design rather than by assertion.
        let _ = mount.borrow_children(&[self.child]);
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    /// A one-child column, its child stretched across the drawer's row.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::flex(
            openapp_layout::FlexDirection::Column,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Helper for tests — build kinds vec mirroring widths vec.
    fn regular_kinds(n: usize) -> Vec<ToolbarChildKind> {
        vec![ToolbarChildKind::Regular; n]
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-no-overflow-when-fits
    #[test]
    fn decide_overflow_no_overflow_when_everything_fits() {
        let widths = vec![80.0, 80.0, 80.0];
        let snapshot = Toolbar::decide_overflow(
            &widths,
            &regular_kinds(3),
            1200.0,
            8.0,
            0.0,
            CollapsePriority::RightToLeft,
        );
        assert_eq!(snapshot.visible, vec![0, 1, 2]);
        assert!(snapshot.overflowed.is_empty());
        assert!(!snapshot.show_indicator);
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-right-to-left-drops-trailing
    #[test]
    fn decide_overflow_right_to_left_drops_trailing_first() {
        let widths = vec![80.0, 80.0, 80.0, 80.0, 80.0];
        let snapshot = Toolbar::decide_overflow(
            &widths,
            &regular_kinds(5),
            200.0,
            8.0,
            0.0,
            CollapsePriority::RightToLeft,
        );
        // 200px - 32 (overflow button) - 8 (gap) = 160 budget.
        // Two 80px children + gap = 168 (over budget); one child
        // fits at 80px (no gap, since only one child remains).
        // The trailing children should be dropped first.
        assert!(!snapshot.visible.is_empty());
        assert!(!snapshot.overflowed.is_empty());
        // Index 0 should remain visible (leftmost survives RtL drop).
        assert!(snapshot.visible.contains(&0));
        // Index 4 should be overflowed (rightmost drops first).
        assert!(snapshot.overflowed.contains(&4));
        assert!(snapshot.show_indicator);
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-left-to-right-drops-leading
    #[test]
    fn decide_overflow_left_to_right_drops_leading_first() {
        let widths = vec![80.0, 80.0, 80.0, 80.0, 80.0];
        let snapshot = Toolbar::decide_overflow(
            &widths,
            &regular_kinds(5),
            200.0,
            8.0,
            0.0,
            CollapsePriority::LeftToRight,
        );
        assert!(!snapshot.overflowed.is_empty());
        // Index 0 (leftmost) should overflow first.
        assert!(snapshot.overflowed.contains(&0));
        // Trailing children survive.
        assert!(snapshot.visible.contains(&4));
        assert!(snapshot.show_indicator);
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-flex-space-shrinks-instead-of-overflowing
    #[test]
    fn decide_overflow_flexible_space_never_overflows() {
        let widths = vec![80.0, 80.0, 0.0, 80.0, 80.0];
        let mut kinds = regular_kinds(5);
        kinds[2] = ToolbarChildKind::FlexibleSpace;
        let snapshot = Toolbar::decide_overflow(
            &widths,
            &kinds,
            200.0,
            8.0,
            0.0,
            CollapsePriority::RightToLeft,
        );
        // FlexibleSpace at index 2 must NOT appear in overflowed.
        assert!(!snapshot.overflowed.contains(&2));
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-builder-records-kinds
    #[test]
    fn toolbar_builder_tracks_kinds_in_declaration_order() {
        let t = Toolbar::new();
        // Empty toolbar — no children, no overflow state.
        assert_eq!(t.__child_count(), 0);

        // Build a small toolbar with mixed kinds.
        // (We can't build with real buttons without a SignalScope;
        // use empty Spacer-style placeholders instead.)
        use crate::spacer::spacer;
        // p7-3-06a: pending-mode session — this test reads BUILDER-state
        // vectors off the never-inserted value (ADR §10.5 class).
        let t = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .child(spacer())
                .separator()
                .child(spacer())
                .flexible_space()
                .child(spacer())
        });
        assert_eq!(t.__child_count(), 5);
        assert_eq!(t.child_kinds[0], ToolbarChildKind::Regular);
        assert_eq!(t.child_kinds[1], ToolbarChildKind::Separator);
        assert_eq!(t.child_kinds[2], ToolbarChildKind::Regular);
        assert_eq!(t.child_kinds[3], ToolbarChildKind::FlexibleSpace);
        assert_eq!(t.child_kinds[4], ToolbarChildKind::Regular);
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-defaults
    #[test]
    fn toolbar_defaults_match_spec() {
        let t = Toolbar::new();
        // Undeclared: the band is the heading row pitch (card api-tuning-consts).
        assert_eq!(t.height, None);
        let cascade = openapp_style::ComputedStyle::root_default();
        assert_eq!(
            openapp_widget::Widget::layout_style_resolved(&t, &cascade).min_height,
            Some(openapp_style::Dimension::Px(
                openapp_style::defaults::row_pitch(cascade.type_scale.heading, &cascade.density)
            ))
        );
        assert_eq!(Toolbar::new().bar_height(50.0).height, Some(50.0));
        // P4.13-fix2 — the pre-fix `t.gap` public setter is DELETED;
        // the internal default is the stock ramp's toolbar gap.
        assert_eq!(
            t.gap.get(),
            openapp_style::defaults::toolbar_gap(&openapp_style::SpacingScale::baseline())
        );
        assert_eq!(t.collapse_priority, CollapsePriority::RightToLeft);
        // P4.13-fix2 — the pre-fix `t.sticky` field + `t.overflow_label`
        // field are DELETED. No default-state assertion remains for
        // the removed surfaces.
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-child-with-popup-builder-registers-builder
    //
    // P4.13-fix2 Sub-deliverable A witness — `child_with_popup_builder`
    // populates the per-index slot in `child_popup_builders` so the
    // popup body can produce a real replica widget. The `.child(...)`
    // path leaves the slot `None` per the contract documented on the
    // builder method's rustdoc.
    #[test]
    fn child_with_popup_builder_registers_per_index_builder() {
        use crate::spacer::spacer;
        // p7-3-06a: pending-mode session (see above).
        let t = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .child(spacer())
                .child_with_popup_builder(spacer(), || Box::new(spacer()))
                .child(spacer())
        });
        // 3 entries, one per declaration order.
        assert_eq!(t.drawer.child_popup_builders.borrow().len(), 3);
        // Index 0 — bare `.child(...)` — None.
        assert!(t.drawer.child_popup_builders.borrow()[0].is_none());
        // Index 1 — `.child_with_popup_builder(...)` — Some.
        assert!(t.drawer.child_popup_builders.borrow()[1].is_some());
        // Index 2 — bare `.child(...)` — None.
        assert!(t.drawer.child_popup_builders.borrow()[2].is_none());
    }

    /// An actual binding reuses one drawer and one set of loans across repeated
    /// programmatic open writes, then can reopen after canonical dismissal.
    #[test]
    fn a_second_open_reuses_the_same_actual_drawer() {
        openapp_test_worker::on_main(|| {
            use openapp_widget::Sizable as _;
            let app = openapp_widget::WidgetApp::new(|| {
                let mut bar = Toolbar::new().width(160.0);
                for label in ["A", "B", "C", "D", "E", "F", "G"] {
                    bar = bar.child(crate::button(label));
                }
                openapp_widget::WidgetApp::root(crate::column().child(crate::row().child(bar)))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 480.0,
                height: 240.0,
            })
            .install(app);
            let drawer = {
                let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
                let id = rt.find(openapp_platform::query::Query::type_name("Toolbar"))[0];
                let arena = rt.arena();
                let bar = (arena.get(id).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<Toolbar>()
                    .unwrap();
                Rc::clone(&bar.drawer)
            };
            drawer.open();
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 1);
            let first = h
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .popup_stack_topmost_id()
                .unwrap();
            drawer.open();
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 1);
            assert_eq!(
                h.app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .popup_stack_topmost_id(),
                Some(first)
            );
            drawer.drawer_open.set(false);
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 0);
            drawer.open();
            h.tick_until_idle();
            assert_eq!(h.open_popup_count(), 1);
            assert_ne!(
                h.app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .popup_stack_topmost_id(),
                Some(first)
            );
            drawer.drawer_open.set(false);
            h.tick_until_idle();
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D4×L8; kind=mechanism-witness; mechanism=toolbar-overflow-popup-instantiates-popup-column-per-d4-binding
    //
    // The shared drawer factory
    // returns a `Popup<Column>` constructed via `Popup::new(Column)` —
    // the exact shape the card spec § Sub-deliverable A and Phase 4
    // INDEX line 213 require. Type-asserts the return signature (so
    // any future refactor that swaps `Popup<W>` for a parallel popup
    // implementation will fail to compile this assertion).
    #[test]
    fn overflow_popup_instantiates_popup_column_per_d4_binding() {
        // Build a 5-child toolbar narrow enough that overflow fires.
        // We seed the overflow snapshot by calling `decide_overflow`
        // directly (which `Renderable::layout` would call on a real
        // paint pass). That populates `overflow_state.overflowed` so
        // the shared factory has work to do.
        let widths = vec![80.0, 80.0, 80.0, 80.0, 80.0];
        let snapshot = Toolbar::decide_overflow(
            &widths,
            &regular_kinds(5),
            200.0,
            8.0,
            0.0,
            CollapsePriority::RightToLeft,
        );
        assert!(
            !snapshot.overflowed.is_empty(),
            "fixture must drive overflow (otherwise the popup has nothing to wrap)"
        );
        let toolbar = Toolbar::new();
        *toolbar.drawer.overflow_state.borrow_mut() = OverflowDecision {
            visible: snapshot.visible.clone(),
            overflowed: snapshot.overflowed.clone(),
            show_overflow_indicator: snapshot.show_indicator,
            available_width: 200.0,
            measured_widths: widths,
        };
        // D4 BINDING witness — type-asserts the `Popup` return
        // (phase7.3-popup-arena-migration collapsed `Popup<Column>` → `Popup`).
        let popup: openapp_widget::Popup = toolbar.drawer.popup();
        // Verify dismiss policies match the canonical menu-dropdown
        // shape from P4.8.
        assert!(popup.dismiss_on_outside_click);
        assert!(popup.dismiss_on_escape);
        // w3-39 — the anchor is `Below` the toolbar at the "…" chip's x
        // (from the prepared chip rect; 0 on this unmounted fixture), never a
        // pointer position. The committed geometry — top at the bar's bottom
        // past its reach, x at the chip's — is pinned by behav_45
        // `behav_w339_toolbar_drawer_below_the_chip`.
        assert_eq!(
            popup.anchor_source().peek(),
            openapp_widget::PopupAnchor::below().with_offset(openapp_geo::Point::new(
                toolbar.overflow_chip_offset_x(),
                0.0
            )),
            "expected PopupAnchor::Below at the chip's x",
        );
    }
}
