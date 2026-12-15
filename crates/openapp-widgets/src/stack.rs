//! [`Stack`] — a container that layers its children on top of each other.
//!
//! Children OVERLAP: every child is placed at the SAME content-box rect, and
//! later-declared children render ON TOP (paint order == declaration order).
//! `Stack` is the simplest member of the structural-placement container family
//! (`Sidebar` / `Splitter` / `DisclosureGroup` / `Toolbar` / `FormDialog`):
//! it reuses the established
//! [`openapp_widget::TaffyStyleContribution::StructuralContainer`] +
//! [`openapp_widget::Widget::structural_placement`] absolute-rect template, but
//! every child receives the IDENTICAL box (whereas `Splitter` splits it). No
//! new layout mechanism, no new `Widget` hook, no new dependency — `Stack` only
//! IMPLEMENTS the existing hooks.
//!
//! # Children-storage (Q39 Path B — mirrors Container/Column/Row)
//!
//! The builder retains an inline-boxed [`openapp_widget::ChildList`]
//! buffer at construction time (since no arena exists yet); when the `Stack`
//! itself is inserted into a [`openapp_widget::WidgetArena`] via
//! [`openapp_widget::WidgetArena::insert_dyn`], the runtime's
//! [`openapp_widget::Widget::register_children`] hook drains the buffer
//! recursively (children-first / post-order) into the arena, preserving
//! DECLARATION ORDER in the resulting `child_ids: Vec<WidgetId>`. After
//! registration the inline buffer is empty and
//! [`openapp_widget::Widget::children`] yields the ids in declaration order —
//! the load-bearing invariant for the z-order contract.
//!
//! # Overlap + z-order (both satisfied by reused substrate)
//!
//! - **Overlap (same rect).** [`Stack::structural_placement`] returns one
//!   [`openapp_widget::StructuralChildPlacement`] per child, ALL sharing the
//!   same content-box origin/extent — each at its own intrinsic size, aligned
//!   within the box per [`Stack::align`] (default [`Alignment::Center`]) via the
//!   canonical [`Alignment::resolve`]. `own_size: None` means the `Stack` fills
//!   the box its parent assigns (the size-unpin rule), and the children solve
//!   their intrinsic sizes IN-FLOW first (the own-size-only `StructuralContainer`
//!   form, exactly as `Sidebar`/`Splitter` do) before the post-solve pass
//!   re-stamps them `Absolute` at these rects.
//! - **Z-order (paint order == declaration order).** Free — the runtime's
//!   `paint_subtree` (`crates/openapp-widget/src/runtime.rs`) walks
//!   [`Stack::children`] in order and paints each in sequence, so the
//!   last-declared child paints last → on top. No `Stack`-specific paint code.

use openapp_geo::{Alignment, Insets, Point, Size, WidgetId};
use openapp_widget::{
    Dimension, LayoutStyle, PaintCtx, Renderable, SelfAlign, Widget, WidgetArena,
};

use openapp_widget::ChildList;

/// Z-layered overlap container. Children occupy the SAME content-box rect and
/// paint in declaration order — the last-declared child renders on top.
///
/// Configure via [`Stack::child`] (single child) / [`Stack::children`]
/// (iterator); chain [`Stack::align`] to position each child's intrinsic-sized
/// rect within the box (default [`Alignment::Center`]).
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{container, stack};
/// use openapp_geo::Alignment;
///
/// let _z = stack()
///     .child(container())
///     .child(container())
///     .align(Alignment::Center);
/// ```
pub struct Stack {
    /// Disables this whole SUBTREE (`.disabled(..)`). `None` =
    /// never set: the runtime's DISABLED producer has nothing to read.
    disabled: Option<openapp_widget::MaybeSignal<bool>>,
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    children: ChildList,
    /// Alignment of each child's intrinsic-sized rect within the shared content
    /// box. Defaults to [`Alignment::Center`] (the enum's own `#[default]`,
    /// matching the documented default).
    align: Alignment,
}

impl Stack {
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

    /// Empty stack. Default alignment [`Alignment::Center`].
    pub fn new() -> Self {
        Self {
            disabled: None,
            sizing: openapp_widget::LayoutStyle::default(),
            children: ChildList::new(),
            align: Alignment::Center,
        }
    }

    /// Append a single child. Later-declared children render ON TOP.
    ///
    /// **Dual-mode adoption (coexistence).** With a
    /// live ambient build cx the child is inserted through the `insert_dyn`
    /// funnel AT CONSTRUCTION — its arena id lands in `child_ids`.
    /// Otherwise it is held inline as a boxed
    /// trait-object until this `Stack` is itself inserted into a
    /// [`WidgetArena`], at which point [`Self::register_children`] drains
    /// the inline buffer recursively into the arena (preserving declaration
    /// order — once a PENDING value-box exists, later children stay pending
    /// too, so cx-adopted ids always precede drained ids). The `impl Widget`
    /// bound already implies `'static` (`Widget: std::any::Any`), so no
    /// explicit `+ 'static` is needed.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.children.push(child);
        self
    }

    /// Append every child from an iterator, in declaration order (each routed
    /// through the same dual-mode adoption as [`Self::child`]); later-declared
    /// children render ON TOP.
    pub fn children(mut self, children: impl IntoIterator<Item = impl Widget>) -> Self {
        for child in children {
            self = self.child(child);
        }
        self
    }

    /// Set how each child's intrinsic-sized rect is positioned within the shared
    /// content box. Default [`Alignment::Center`]. Takes the canonical
    /// [`openapp_geo::Alignment`]; a logical `Start*` /
    /// `End*` anchors at the reading start / end of the window's direction.
    pub fn align(mut self, align: Alignment) -> Self {
        self.align = align;
        self
    }
}

impl Default for Stack {
    fn default() -> Self {
        Self::new()
    }
}

/// Shorthand free fn — equivalent to [`Stack::new`]. Mirrors the rest of the
/// `openapp-widgets` convention (`container()`, `column()`, `row()`,
/// `splitter(...)`).
pub fn stack() -> Stack {
    Stack::new()
}

/// F3 — does this DECLARED [`LayoutStyle`] request filling the parent box on
/// the axis whose preferred dimension is `dim`? (PER AXIS — F3 fix.)
///
/// The AXIS-LESS fill declarations — `.fill()` (which sets `flex_grow 1` +
/// `align_self Stretch`), detected as `flex_grow > 0` OR `align_self Stretch` —
/// fill BOTH axes. A `Percent(1.0)` preferred dimension (100% of the parent
/// extent) fills ONLY its own axis, so a width-only `Percent(1.0)` child (a
/// "full-width banner") keeps its intrinsic height, aligned by
/// [`Stack::align`] on that axis. (A `Percent(p < 1.0)` dimension is not a
/// fill — the child stays intrinsic on that axis.)
fn declares_fill_on_axis(decl: &LayoutStyle, dim: Option<Dimension>) -> bool {
    decl.flex_grow.is_some_and(|g| g > 0.0)
        || decl.align_self == Some(SelfAlign::Stretch)
        || dim == Some(Dimension::Percent(1.0))
}

impl Renderable for Stack {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for Stack {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Stack {
    // Card `w3-05`: the subtree-disable input, for the runtime producer.
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.disabled.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "Stack"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Q39 Path B — populate `out` with the registered arena ids in
        // DECLARATION ORDER. This IS the z-order contract: `paint_subtree`
        // paints each in this sequence, so the last-declared child lands on top.
        out.extend(self.children.ids().iter().copied());
    }

    /// A Stack's children ARE layers: every one occupies the same box,
    /// so the floor under it is the largest of them on each axis.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(
            self.children.ids().iter().copied(),
        ))
    }
    /// **The connected-tree structural-style source.**
    ///
    /// Returns an own-size-only
    /// [`openapp_widget::TaffyStyleContribution::StructuralContainer`]
    /// (`own_size: None`, `children: empty`) when there is ≥1 child, mirroring
    /// `Sidebar`/`Splitter`: the children solve their intrinsic sizes IN-FLOW,
    /// then the post-solve structural-placement pass re-stamps them `Absolute`
    /// at the rects [`Self::structural_placement`] returns. An empty stack
    /// fills its parent's box (`IntrinsicFill`).
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        if self.children.ids().is_empty() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **The driver-independent overlap placement,
    /// honoring a child's declared fill / `Percent(1.0)`.**
    ///
    /// Places each child within the SHARED content box (`own_solved_size`),
    /// deciding fill-vs-intrinsic PER CHILD from its node-resolved sizing
    /// supplied by the runtime in `solved_children`:
    ///
    /// - A **fill** axis — declared via the axis-less `.fill()` (`flex_grow > 0`
    ///   OR `align_self Stretch`, which fills BOTH axes) or a per-axis
    ///   `Percent(1.0)` preferred dimension — spans the full box inset by the
    ///   child's `.margin()` on that axis. A fill child would otherwise
    ///   COLLAPSE: the own-size-only `StructuralContainer` solves its children's
    ///   intrinsic sizes in-flow (no definite box to grow into until the parent
    ///   assigns one post-solve), so `solved_children` carries the child's
    ///   intrinsic — NOT its fill — size.
    /// - An **intrinsic** axis keeps the child's solved size (from
    ///   `solved_children`) on that axis, aligned by the single [`Self::align`]
    ///   via the canonical [`Alignment::resolve`] — resolved WITHIN the
    ///   margin-inset box, so a margin is an inset from whichever edge the
    ///   alignment anchors (`.align(BottomRight)` + `.margin(12)` floats the
    ///   child 12px inside the corner).
    ///
    /// So `stack().align(TopLeft).child(editor.fill()).child(toggle.margin(12))`
    /// fills the editor to the box and floats the 12px-inset toggle at top-left.
    ///
    /// BYTE-IDENTICAL to HEAD when NO child declares fill/`Percent` and no child
    /// has a margin: every child stays intrinsic + aligned by `self.align` (a
    /// zero margin adds `0.0`). Iterates `child_ids` in DECLARATION ORDER
    /// (matching [`Self::children`], which the pass zips against). `own_size:
    /// Some(own_solved_size)` — the CrossFade SELF-PIN: with every child
    /// re-stamped out of flow, an unpinned `Auto` box collapses to 0×0 on the
    /// post-restamp re-solve, so a Stack in a column advanced the flow 0px
    /// (the widget-showcase Theme-Scope band overlap). Pinning the solved box
    /// preserves the first-solve intrinsic (column flow) and is identity for
    /// a flex-assigned box (`.fill()` in a Row — the geometry). `None`
    /// when there are no children.
    ///
    /// This is the structural twin of `Splitter::structural_placement` — the
    /// trivial member of the family: instead of distinct region rects, the
    /// children share the one content-box rect (overlap). Reverting the F3 fill
    /// branch (place a fill child at its intrinsic solved size) collapses the
    /// fill child again.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        if self.children.ids().is_empty() {
            return None;
        }
        let mut children = Vec::with_capacity(self.children.ids().len());
        // DECLARATION ORDER (matches `children()`).
        for &id in self.children.ids() {
            // The child's solved intrinsic size, looked up from the post-solve
            // slice; default to the full box if (defensively) absent.
            let child_size = solved_children
                .iter()
                .find(|child| child.id == id)
                .map(|child| child.size)
                .unwrap_or(own_solved_size);
            // The runtime resolves each child's own scope before this pass.
            let decl = solved_children
                .iter()
                .find(|child| child.id == id)
                .map(|child| child.sizing)
                .unwrap_or_default();
            // The transport carries Px edges; the ramp is immaterial here.
            let margin = decl
                .margin
                .map(|m| m.resolve(&openapp_style::SpacingScale::baseline()))
                .unwrap_or(Insets::ZERO);
            // The AVAILABLE box — the shared content box inset by the child's
            // margin on every edge (zero margin ⇒ avail == box). Clamped to
            // non-negative so an oversized margin cannot produce a negative
            // extent. BOTH the fill extent and the intrinsic alignment resolve
            // against this inset box, so a margin is an INSET from whichever
            // edge the alignment anchors — `.align(BottomRight)` + `.margin(12)`
            // floats the child 12px INSIDE the bottom-right corner, never past
            // the box edge (F3 fix: the former `+left/+top` translate pushed an
            // End-anchored child OUT of the box).
            let avail = Size {
                width: (own_solved_size.width - margin.left - margin.right).max(0.0),
                height: (own_solved_size.height - margin.top - margin.bottom).max(0.0),
            };
            // PER-AXIS fill-vs-intrinsic (F3 fix): an axis-less `.fill()`
            // (`flex_grow > 0` / `align_self Stretch`) fills both axes; a
            // `Percent(1.0)` preferred dimension fills only its own axis, so a
            // width-only `Percent(1.0)` banner keeps its intrinsic height.
            let size = Size {
                width: if declares_fill_on_axis(&decl, decl.width) {
                    avail.width
                } else {
                    child_size.width
                },
                height: if declares_fill_on_axis(&decl, decl.height) {
                    avail.height
                } else {
                    child_size.height
                },
            };
            // Align the (possibly per-axis-filled) rect within the INSET box —
            // a filled axis resolves to offset 0 (avail − avail), an intrinsic
            // axis to the canonical `Alignment::resolve_directed` offset (a
            // logical `Start*` / `End*` anchors at the reading start / end of
            // the window's direction) — then translate by the top-left margin
            // to re-base onto the Stack's local (0,0).
            let Point { x, y, .. } = self.align.resolve_directed(avail, size, direction);
            let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    x + margin.left,
                    y + margin.top,
                ),
                size,
            };
            children.push(openapp_widget::StructuralChildPlacement::new(id, rect));
        }
        // SELF-PIN through the post-restamp re-solve (the CrossFade
        // shape). Once every child is re-stamped `position: Absolute`
        // the Stack's `Auto` box has NO in-flow child left, so an
        // unpinned re-solve collapses it to 0×0 — it paints its ink
        // but advances a column flow 0px and the next sibling paints
        // over it (`behav_structural_column_intrinsic_advance`).
        // `own_solved_size` is the post-window-solve box, so for a
        // flex-assigned (`.fill()`) Stack the pin is identity.
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(own_solved_size))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.children.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.children.forget(id);
    }
}
