//! The size vocabulary of the one connected solve: the leaf-size door's
//! answers ([`IntrinsicSize`], [`MeasureInput`] / [`Measured`]), the
//! per-node measure context ([`WindowNodeCtx`]) and the contribution shapes
//! a widget declares to the per-window taffy tree.
//!
//! # `BoxConstraints` canonical home
//!
//! Per CRATES.md the canonical home for `BoxConstraints` is `openapp-layout`
//! (Crate 5), which re-exports it (`openapp_layout::BoxConstraints`).
//! **Do NOT re-export `BoxConstraints` from `openapp-widget`** — keep
//! imports transparent so consumers reach it through its canonical crate.

use std::collections::HashMap;

use openapp_geo::{
    AlignItems, FlexDirection, Insets, JustifyContent, LayoutDirection, Size, WidgetId,
};
use openapp_style::ComputedStyle;

// A2-08 (audit 2026-09) — the `use crate::WidgetArena;` import was removed
// with the dead `LayoutCtx::arena` field + `arena()` accessor it typed.

pub use openapp_geo::{MeasureInput, Measured};

/// **A width-independent leaf's answer through the one
/// leaf-size door** ([`crate::Widget::intrinsic_size`]): its size, and whether
/// a `Stretch` cross axis may stretch it.
///
/// The default ([`Self::new`], also `From<Size>`) stretches like any measured
/// leaf: the box grows on a `Stretch` cross axis and may shrink on the main
/// axis, the size being its preferred extent. [`Self::rigid`] is a leaf whose
/// box is exactly its size — a definite `Length × Length` that neither grows
/// nor shrinks and does not reach a stretching parent's content box (an
/// avatar circle, a spinner), and the whole viewport only as the window root.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntrinsicSize {
    size: Size,
    rigid: bool,
}
impl IntrinsicSize {
    /// A size a stretching parent may grow (the default).
    pub fn new(size: Size) -> Self {
        Self { size, rigid: false }
    }
    /// A size that is exactly the leaf's box: it neither grows nor shrinks.
    pub fn rigid(size: Size) -> Self {
        Self { size, rigid: true }
    }
    /// The leaf's width-independent size.
    pub fn size(&self) -> Size {
        self.size
    }
    /// Whether the leaf's box is exactly its size.
    pub fn is_rigid(&self) -> bool {
        self.rigid
    }
}
impl From<Size> for IntrinsicSize {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}

/// **The inputs of one leaf-size query** through the one
/// leaf-size door ([`crate::Widget::measure_context`], with
/// [`crate::Widget::intrinsic_size`] as its constant shorthand): the cascade
/// the leaf measures under, the window's resolved layout direction and its
/// device scale. Every runtime caller supplies all three; there is no default.
#[derive(Clone, Copy)]
pub struct MeasureCtx<'a> {
    theme: &'a ComputedStyle,
    direction: LayoutDirection,
    scale_factor: f32,
}
impl<'a> MeasureCtx<'a> {
    /// One leaf-size query's inputs.
    pub fn new(theme: &'a ComputedStyle, direction: LayoutDirection, scale_factor: f32) -> Self {
        Self {
            theme,
            direction,
            scale_factor,
        }
    }
    /// The cascade the leaf measures under (its covering scope's root, the
    /// window root when unscoped).
    pub fn theme(&self) -> &'a ComputedStyle {
        self.theme
    }
    /// The window's resolved layout direction.
    pub fn direction(&self) -> LayoutDirection {
        self.direction
    }
    /// The window's device scale.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }
}

/// Sparse per-node context for the connected layout engine.
/// Text and measured leaves provide one callback for size and first baseline.
pub struct WindowNodeCtx {
    /// The node's sole measurement callback, absent for context-free nodes.
    pub measure: Option<Box<dyn Fn(MeasureInput) -> Measured>>,
    /// Replaced-leaf content ratio and reserved box bands. The engine, not
    /// the widget's measure closure, derives the missing outer axis.
    pub content_aspect: Option<(f32, Insets)>,
}
type MeasureMemoEntry = ((u32, u32), Measured);

/// **The measure-memo short-circuit sidecar.**
///
/// Records, per content-sized leaf [`WidgetId`], the raw `(MeasureInput →
/// Measured)` pairs the leaf's measure closure produced during the
/// **most recent real solve**. The flush-time short-circuit in
/// [`crate::Runtime::apply_pending_signal_dirty`]'s `LayoutAffecting` arm
/// re-measures the NEW content at the leaf's committed
/// `bounds[id].size.width`, looks up the memo entry recorded at that exact
/// width, and — on a raw `f32::to_bits` all-fields equality — downgrades the
/// edit to `paint_dirty` only (no `layout_dirty`, no ancestor cascade), so
/// the nothing-dirty skip gate skips the whole next
/// pass (an O(0) same-size edit).
///
/// **Populated ONLY at solve time** (the measure-closure wrapper in
/// [`crate::shadow::ShadowTree::reconcile`], `shadow.rs:991-1000`) and
/// **rotated in lockstep with `bounds`** (cleared by [`Self::begin_pass`] at
/// the start of every real solve, UNTOUCHED on a skip). Its validity is tied
/// to the SAME solve that writes `bounds` — the flush checks
/// `populated_frame == last_populated_layout_frame` (the last NON-skipped
/// solve) + `populated_direction == self.direction` before any lookup — so no
/// parallel map can drift out of sync with the solve (the
/// parallel-sidecar-staleness bug class is designed out; the revoked
/// `layout_constraints`-sidecar revision was a zombie-empty map, Ruling R1).
///
/// A leaf sees ≤2 widths per solve in practice (the MaxContent/`None` probe +
/// the whole-pixel `ceil` re-measure, `shadow.rs:2690/:2722`), so a small
/// `Vec` is right-sized. `f32` widths are keyed by bits (`u32`) for exact
/// equality; a `None`/MaxContent probe uses a reserved sentinel key so it
/// never collides with a definite width.
#[derive(Default)]
pub(crate) struct MeasureMemo {
    /// Per widget: the raw `((width-bits, height-bits), Measured)` pairs its measure closure
    /// produced during the last real solve. `width-bits` is
    /// `proposed.map(f32::to_bits)` mapped through [`Self::width_key`] (the
    /// `None`/MaxContent probe → [`Self::SENTINEL_WIDTH_KEY`]).
    entries: HashMap<WidgetId, Vec<MeasureMemoEntry>>,
    /// The `last_populated_layout_frame` stamp of the pass that populated
    /// `entries`. Set by [`Self::begin_pass`]; matched at flush against the
    /// runtime's last non-skipped solve frame.
    populated_frame: u64,
    /// The base layout direction that pass solved under (RTL flips logical
    /// shaping); a direction change since ⇒ the flush forces a miss.
    populated_direction: LayoutDirection,
}

impl MeasureMemo {
    /// Reserved width key for a `None`/MaxContent probe (an
    /// `f32::to_bits`-impossible value: no finite/`NaN`/`Inf` f32 maps to
    /// `u32::MAX` — `f32::NAN.to_bits()` is `0x7fc00000`), so it never
    /// collides with a definite proposed width.
    const SENTINEL_WIDTH_KEY: u32 = u32::MAX;

    /// Map a proposed width to the exact-equality key: `None`/MaxContent →
    /// the sentinel; a definite width → its `f32::to_bits`.
    fn width_key(proposed: Option<f32>) -> u32 {
        match proposed {
            Some(w) => {
                let bits = w.to_bits();
                // A definite width can never legitimately equal the sentinel
                // key; guard the astronomically-unlikely collision by nudging
                // it off the sentinel so a real width never reads as a probe.
                if bits == Self::SENTINEL_WIDTH_KEY {
                    Self::SENTINEL_WIDTH_KEY - 1
                } else {
                    bits
                }
            }
            None => Self::SENTINEL_WIDTH_KEY,
        }
    }

    /// Rotate the memo for a new REAL solve: clear all entries and install
    /// the fresh `(frame, direction)` stamp. Called ONCE at the top of the
    /// real-solve branch (never on a skip). Lockstep with the `bounds`
    /// rotation.
    pub(crate) fn begin_pass(&mut self, frame: u64, direction: LayoutDirection) {
        self.entries.clear();
        self.populated_frame = frame;
        self.populated_direction = direction;
    }

    /// Record one `(proposed → size)` pair for a widget during the solve.
    /// Called from the measure-closure wrapper AFTER `m(proposed)`. Later
    /// widths at the SAME key overwrite (the last measure at a width wins —
    /// they are equal by taffy's per-node determinism anyway).
    pub(crate) fn record(&mut self, id: WidgetId, proposed: MeasureInput, size: Measured) {
        let key = (
            Self::width_key(proposed.width),
            Self::width_key(proposed.height),
        );
        let slot = self.entries.entry(id).or_default();
        if let Some(pair) = slot.iter_mut().find(|(k, _)| *k == key) {
            pair.1 = size;
        } else {
            slot.push((key, size));
        }
    }

    /// The freshness + direction epoch check the flush runs before any
    /// lookup. `last_populated` is the runtime's last NON-skipped solve frame
    /// (`Runtime::last_populated_layout_frame`); `direction` is the runtime's
    /// current base direction. A mismatch ⇒ miss ⇒ today's cascade path.
    pub(crate) fn is_fresh(&self, last_populated: u64, direction: LayoutDirection) -> bool {
        self.populated_frame == last_populated && self.populated_direction == direction
    }

    /// Look up the raw `Size` this widget's closure measured at EXACTLY
    /// `width` during the last real solve. `None` ⇒ no entry at that width
    /// (e.g. the solve only probed MaxContent, or the leaf's committed width
    /// differs from any width its closure saw — the conservative miss).
    pub(crate) fn lookup(&self, id: WidgetId, input: MeasureInput) -> Option<Measured> {
        let key = (Self::width_key(input.width), Self::width_key(input.height));
        self.entries
            .get(&id)
            .and_then(|pairs| pairs.iter().find(|(k, _)| *k == key).map(|(_, s)| *s))
    }

    /// The complete set of proposals used by the last solve. A constrained
    /// result can stay unchanged while an intrinsic/min-content result grows;
    /// every observed result must agree before an edit can skip layout.
    /// Nonfinite definite proposals fail closed rather than becoming a probe.
    pub(crate) fn measurements(&self, id: WidgetId) -> Option<Vec<(MeasureInput, Measured)>> {
        let dimension = |key| {
            if key == Self::SENTINEL_WIDTH_KEY {
                Some(None)
            } else {
                let value = f32::from_bits(key);
                value.is_finite().then_some(Some(value))
            }
        };
        self.entries
            .get(&id)?
            .iter()
            .map(|((width, height), measured)| {
                Some((
                    MeasureInput::new(dimension(*width)?, dimension(*height)?),
                    *measured,
                ))
            })
            .collect()
    }

    /// Whether this solve actually queried the widget's current callback.
    pub(crate) fn has_measurements(&self, id: WidgetId) -> bool {
        self.entries.contains_key(&id)
    }

    /// Drop a disposed widget's entry (teardown clear in
    /// `Runtime::remove_widget_now`), so a recycled `WidgetId` cannot inherit
    /// a stale memo pair.
    pub(crate) fn remove(&mut self, id: &WidgetId) {
        self.entries.remove(id);
    }
}

/// **How a structural container's children COMBINE into the floor under its
/// own box.**
///
/// A [`TaffyStyleContribution::StructuralContainer`] places its children out
/// of flow. They solve in flow on the FIRST solve of fresh topology only: the
/// post-solve structural-placement pass re-stamps them `position: Absolute` on
/// the shadow node and that stamp PERSISTS, so from the second solve the
/// container has no in-flow content and its `Auto` size is content-ZERO. The
/// runtime depends on that — a `.fill()` container has to compress to its flex
/// share rather than to its content (`9796d7a01`, the Support-Desk defect).
///
/// In a HUGGING parent that same fact becomes a FIXPOINT AT ZERO.
/// [`crate::shadow::ShadowTree::own_size_pin_size`] (G59) frees a
/// stretch-inheriting cross axis to `Percent(1.0)`, reasoning that the box then
/// tracks its parent and "never collapses (a definite fraction of a NON-ZERO
/// parent)". When the parent HUGS, its extent comes from this very child: the
/// child tracks the parent, the parent measures the child, the children
/// contribute nothing, and the pair settles at zero and stays there. Measured
/// on twelve widgets; it is why a `NumberField` that declares
/// `own_size: Some(120×28)` lays out 0×28.
///
/// A `size` pin cannot fix it — that is the value being freed. A `min_size`
/// FLOOR can: it composes with the freeing instead of being replaced by it,
/// which is how `Sidebar` (`resizable_width`) and `TabPanel` (its tab strip)
/// have always stayed off zero, by hand.
///
/// This enum is how a widget states the RULE its children follow; the runtime
/// does the measuring. **A widget never reports a number here**, which is what
/// keeps a container that echoes its own solved box (`DisclosureGroup` returns
/// `own_size.width = own_solved_size.width`) from feeding its own floor — an
/// echo cannot be laundered into a floor if there is nothing to echo.
///
/// The floor is stamped ONLY on an axis the container HUGS. Where it FILLS,
/// its parent hands it a box and there is nothing to floor; flooring it there
/// would re-create the Support-Desk defect, in the very field whose
/// `Length(0)` cured it. In one sentence: **a hug structural container is
/// floored by its content.**
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ContentFloor {
    /// The floor is the [`FloorNode`] tree over the container's children,
    /// held on `FloorAxes` of the ROOT node's axis. One representation for
    /// every shape: a flat `Stack` is an [`FloorNode::Overlay`] of its
    /// children, a `Toolbar` a [`FloorNode::Sequence`], and a container whose
    /// children combine in more than one way (a `Wizard`: its pages overlap,
    /// its chrome sits below them) nests the two. Build the common flat
    /// shapes with [`ContentFloor::overlay`] and [`ContentFloor::sequence`].
    ///
    /// Every [`FloorNode::Child`] names a child the widget reports in
    /// [`crate::Widget::children`]; the runtime measures those and combines
    /// them by the tree. A child the tree does not name contributes nothing.
    Tree(FloorNode, FloorAxes),
    /// This container's box is the WINDOW's, not its parent's, so there is
    /// nothing for a content floor to hold up; `reason` says why in the
    /// widget's own words.
    ///
    /// Measured: a `FormDialog` mounted inside a zero-width column
    /// lays out at the whole window — a scrim escapes its parent's box
    /// entirely, a posture worth naming in the type rather than an opt-out
    /// worth hiding behind a flag. Its members are `FormDialog` and
    /// `ModalDialog`; for the latter, measured in the support-desk app, a
    /// floor on its main-tree node displaced its siblings and shrank the app
    /// to half the window.
    ///
    /// This is NOT the variant for a container that merely has not been
    /// thought about; a new member has to be argued for, and measured — the
    /// set is pinned by name
    /// (`behav_22::…::window_rooted_is_answered_only_where_it_was_measured`).
    /// A modal's box is the window regardless of its parent, so `FormDialog`
    /// and `AboutDialog` are the same question from two sides.
    ///
    /// Built with [`ContentFloor::window_rooted`].
    #[non_exhaustive]
    WindowRooted {
        /// Why this container's box is not derived from its children.
        /// Non-empty.
        reason: &'static str,
    },
}

impl ContentFloor {
    /// A [`ContentFloor::WindowRooted`] container: its box is the window's,
    /// for the non-empty `reason` given in the widget's own words.
    pub const fn window_rooted(reason: &'static str) -> Self {
        Self::WindowRooted { reason }
    }

    /// Every child occupies the SAME box: the floor is the MAX of the
    /// children's intrinsic sizes on both axes. `Stack`, `ThemeScope`,
    /// `CrossFade` — a container whose children are layers.
    pub fn overlay(children: impl IntoIterator<Item = WidgetId>) -> Self {
        Self::Tree(FloorNode::overlay(children), FloorAxes::Both)
    }

    /// Children sit END TO END along `axis`, `gap` apart: the floor is their
    /// SUM plus the `n − 1` gaps along that axis, and their MAX across it
    /// (`axes` may keep it off the first). `Splitter`,
    /// `Toolbar`, `TabPanel`, `DockPanel`; with `CrossOnly`,
    /// `DisclosureGroup` and `Sidebar` (their extent along the stack is their
    /// own).
    ///
    /// `gap` must be read from the SAME source the widget's own
    /// [`crate::Widget::structural_placement`] carves with (a gutter
    /// thickness, a spacing token) — never written a second time as a
    /// literal, or the floor and the placement drift the moment one moves.
    pub fn sequence(
        axis: FlexDirection,
        gap: f32,
        axes: FloorAxes,
        children: impl IntoIterator<Item = WidgetId>,
    ) -> Self {
        Self::Tree(FloorNode::sequence(axis, gap, children), axes)
    }
}

/// One node of a [`ContentFloor::Tree`]: how a group of a
/// structural container's children combines.
///
/// A node that has no contributing child — every child it names fills, or
/// is not mounted — contributes NOTHING to its parent: no extent, and no gap
/// in a [`FloorNode::Sequence`]. At the root that is a floor of zero, so a
/// container whose children all left drops its old floor.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum FloorNode {
    /// One child's measured intrinsic extent.
    Child(WidgetId),
    /// The items occupy the SAME box: the MAX on both axes.
    Overlay(Vec<FloorNode>),
    /// The items sit END TO END along `axis`, `gap` apart: the SUM plus the
    /// gaps between contributing items along it, the MAX across it. `gap`
    /// comes from the widget's own placement source (see
    /// [`ContentFloor::sequence`]).
    #[non_exhaustive]
    Sequence {
        /// The axis the items pack along.
        axis: FlexDirection,
        /// The space between adjacent contributing items.
        gap: f32,
        /// The items, in placement order.
        items: Vec<FloorNode>,
    },
    /// The items share `axis` by WEIGHT: each is carved `weight / Σweight`
    /// of the extent left after the `n − 1` gaps between ALL items (the
    /// placement carves a slot for every item, contributing or not). The
    /// floor along `axis` is the smallest extent that gives every
    /// contributing item its own — `max(extentᵢ · Σw / wᵢ)` plus the gaps —
    /// and across it the MAX. An item of weight zero is carved nothing, so it
    /// contributes nothing. `DockArea`'s splits.
    ///
    /// The weights are the widget's DATA, read through the SAME helper its
    /// placement carves with (finite, non-negative, the same fallback), never
    /// a second normalisation.
    #[non_exhaustive]
    Weighted {
        /// The axis the items share.
        axis: FlexDirection,
        /// The space between adjacent items.
        gap: f32,
        /// `(weight, item)` in placement order.
        items: Vec<(f32, FloorNode)>,
    },
    /// `item` is placed in a band of fixed `extent` along `axis`: the node is
    /// exactly `extent` along it, whatever the item measures (the placement
    /// clamps the item into the band), and the item's extent across it.
    /// `Wizard`'s footer band.
    ///
    /// `extent` follows the `gap` rule: it is the constant the widget's own
    /// [`crate::Widget::structural_placement`] carves the band with, read from
    /// that same source — never a solved size (the floor must not echo the
    /// box it floors).
    #[non_exhaustive]
    Band {
        /// The axis the band's extent is fixed along.
        axis: FlexDirection,
        /// The band's extent along `axis`.
        extent: f32,
        /// What the band holds.
        item: Box<FloorNode>,
    },
}

impl FloorNode {
    /// An [`FloorNode::Overlay`] of `children`.
    pub fn overlay(children: impl IntoIterator<Item = WidgetId>) -> Self {
        Self::Overlay(children.into_iter().map(Self::Child).collect())
    }

    /// A [`FloorNode::Sequence`] of `items` along `axis`, `gap` apart. An
    /// item is a child's [`WidgetId`] (a [`FloorNode::Child`]) or a nested
    /// node.
    pub fn sequence(
        axis: FlexDirection,
        gap: f32,
        items: impl IntoIterator<Item = impl Into<FloorNode>>,
    ) -> Self {
        Self::Sequence {
            axis,
            gap,
            items: items.into_iter().map(Into::into).collect(),
        }
    }

    /// A [`FloorNode::Weighted`] share of `axis`: `(weight, item)` pairs in
    /// placement order, `gap` apart.
    pub fn weighted(
        axis: FlexDirection,
        gap: f32,
        items: impl IntoIterator<Item = (f32, FloorNode)>,
    ) -> Self {
        Self::Weighted {
            axis,
            gap,
            items: items.into_iter().collect(),
        }
    }

    /// A [`FloorNode::Band`] of fixed `extent` along `axis` holding `item`.
    pub fn band(axis: FlexDirection, extent: f32, item: impl Into<FloorNode>) -> Self {
        Self::Band {
            axis,
            extent,
            item: Box::new(item.into()),
        }
    }

    /// The axis this node packs its items along — `None` for a child, an
    /// overlay or a band, which have none.
    pub fn axis(&self) -> Option<FlexDirection> {
        match self {
            Self::Sequence { axis, .. } | Self::Weighted { axis, .. } => Some(*axis),
            Self::Child(_) | Self::Overlay(_) | Self::Band { .. } => None,
        }
    }
}

impl From<WidgetId> for FloorNode {
    /// The child's own [`FloorNode::Child`].
    fn from(id: WidgetId) -> Self {
        Self::Child(id)
    }
}

/// Which axes a [`ContentFloor::Tree`] floors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FloorAxes {
    /// Both: the SUM along the axis the children pack on, the MAX across it.
    Both,
    /// Only the axis ACROSS the one the children pack on — for a container
    /// that sets its extent ALONG that axis ITSELF, from its content in a
    /// form the floor cannot see. `DisclosureGroup` places its body at the
    /// ANIMATED height and sizes itself to its header plus that height, after
    /// the floor pass; a floor at the body's full extent held a collapsing
    /// group open. Measured: the group stayed 42 high over a body placed at
    /// 0, with its style `Auto` at floor time on every frame
    /// (`behav_22::…::a_disclosure_group_that_collapses_in_a_hugging_parent_closes`).
    /// Nothing OUTSIDE determines that axis, so the hug predicate is right to
    /// call it hugging; it is the widget that must say the axis is its own.
    ///
    /// "The axis" is the ROOT node's ([`FloorNode::axis`]); a root without
    /// one (a child, an overlay) has no cross axis, and the runtime
    /// debug-asserts against the pairing.
    CrossOnly,
}

/// A grid track's sizing function — the [`TaffyStyleContribution`]
/// mirror of `openapp_layout::GridTrack`.
///
/// Defined HERE in `openapp-widget` (not pulled
/// from `openapp-layout`) for the same inverted-dep reason as
/// [`FlexDirection`]: the connected tree + the `taffy_style_contribution` hook live
/// in `openapp-widget`, which cannot depend on `openapp-layout`. A `Grid`
/// widget in `openapp-widgets` maps each of its `openapp_layout::GridTrack`
/// definitions onto this enum when it builds its
/// [`TaffyStyleContribution::GridContainer`] contribution; the
/// connected-tree reconciler ([`crate::shadow::ShadowTree`]) translates it
/// back to the underlying `taffy::TrackSizingFunction` via the SAME CSS
/// shortcut equivalences the bridge's `grid_track_to_taffy` uses
/// (`layout_ctx.rs:1246-1249`), so the connected solve resolves tracks
/// byte-identically. No `taffy::*` type crosses the hook signature (Q38).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum GridTrackContribution {
    /// Fixed extent in logical px — `minmax(Fixed(v), Fixed(v))`.
    Px(f32),
    /// Fractional unit — `minmax(Auto, Fraction(v))` (the standard CSS
    /// `Nfr` desugar).
    Fr(f32),
    /// Content-sized — `minmax(Auto, Auto)`. The only track kind whose
    /// MAX sizing function is `Auto`, so the only kind the per-axis
    /// intrinsic gate ([`GridTrackContribution::max_is_auto`]) treats as
    /// taking the grid child's content floor.
    Auto,
    /// Bounded by `(min, max)` tracks; nested MinMax collapses to the
    /// outer min/max (the bridge's `grid_track_to_minmax` recursion).
    MinMax(Box<GridTrackContribution>, Box<GridTrackContribution>),
}

impl GridTrackContribution {
    /// Whether this track's MAX sizing function is `Auto` — the per-axis
    /// intrinsic gate. Mirrors the bridge's `grid_track_max_is_auto`
    /// (`layout_ctx.rs:1262-1268`): only an `Auto`-max track grows to its
    /// items' content contribution (and is the only kind taffy's "11.8
    /// Stretch auto Tracks" step inflates), so only such a track takes —
    /// and needs — the grid child's content floor. A fixed `Px` (max =
    /// `Fixed`) clamps the child to the cell and an `Fr` (max =
    /// `Fraction`) expands via the separate "11.7 Expand Flexible Tracks"
    /// step, so stamping a content floor on either would push the child
    /// out of its cell or perturb the `Fr` split. `MinMax` inherits its
    /// MAX track's kind, so `MinMax(_, Auto)` is intrinsic.
    /// **FIX (grid_gap-5) — totality.** Rewritten as an explicit linear walk
    /// down the `max` (right) branch with a `GRID_MINMAX_MAX_DEPTH` cap (the
    /// connected-solve twin of the bridge's iterative `grid_track_max_is_auto`),
    /// so a deeply-nested `MinMax` tower cannot stack-overflow the recursive
    /// derived call. The walk visits the same nodes the previous recursion did
    /// for every in-bound depth (identical result); past the cap it returns
    /// `false` (treat the over-deep track as non-intrinsic — conservative: no
    /// content floor is stamped).
    pub fn max_is_auto(&self) -> bool {
        // MUST stay in lockstep with `shadow::GRID_MINMAX_MAX_DEPTH`.
        const GRID_MINMAX_MAX_DEPTH: usize = openapp_geo::grid_limits::MINMAX_MAX_DEPTH;
        let mut cur = self;
        let mut depth = 0usize;
        loop {
            match cur {
                GridTrackContribution::Auto => return true,
                GridTrackContribution::Px(_) | GridTrackContribution::Fr(_) => return false,
                GridTrackContribution::MinMax(_min, max) => {
                    depth += 1;
                    if depth > GRID_MINMAX_MAX_DEPTH {
                        return false;
                    }
                    cur = max;
                }
            }
        }
    }
}

/// One grid child's persistent placement — the cell anchor + per-axis
/// track span, keyed by the child's REAL arena [`WidgetId`].
///
/// Carried on the parent `Grid`'s
/// [`TaffyStyleContribution::GridContainer`] contribution (a grid child's
/// cell is owned by the PARENT grid's `placements` vec, not by the child
/// widget — a `test_box`/`Text` leaf has no idea what cell it sits in).
/// The reconciler reads the parent's contribution to stamp each child's
/// `grid_column` / `grid_row` onto the child's persistent shadow node,
/// keyed by `id` — the connected-tree analogue of the full-bleed
/// parent→child encoding (`shadow.rs`), and the real-id
/// placement contract (the grid path already supplies real ids).
/// 1:1 with the bridge's `grid_helper::GridPlacement`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct GridChildPlacement {
    /// The placed child's REAL arena [`WidgetId`].
    pub id: WidgetId,
    /// 0-based anchor column (cell x).
    pub column: usize,
    /// 0-based anchor row (cell y).
    pub row: usize,
    /// Columns spanned (≥ 1).
    pub col_span: usize,
    /// Rows spanned (≥ 1).
    pub row_span: usize,
}

impl GridChildPlacement {
    /// Place child `id` in the one cell at (`column`, `row`).
    pub const fn new(id: WidgetId, column: usize, row: usize) -> Self {
        Self {
            id,
            column,
            row,
            col_span: 1,
            row_span: 1,
        }
    }
    /// This placement spanning `col_span` columns and `row_span` rows.
    #[must_use]
    pub const fn with_span(mut self, col_span: usize, row_span: usize) -> Self {
        self.col_span = col_span;
        self.row_span = row_span;
        self
    }
}

/// A direct child's solved size and its node-resolved sizing declaration.
/// Passed to structural placement in declaration order. The runtime supplies
/// the same scoped declaration used during reconciliation; no build-time copy.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SolvedChild {
    /// The child's real arena identity.
    pub id: WidgetId,
    /// Size from the connected layout solve.
    pub size: Size,
    /// Sizing resolved against this child's own theme scope; margins are pixels.
    pub sizing: LayoutStyle,
}

impl SolvedChild {
    /// A child's solved `size` and its resolved `sizing`.
    pub const fn new(id: WidgetId, size: Size, sizing: LayoutStyle) -> Self {
        Self { id, size, sizing }
    }
}

/// One structural-container child's per-pass absolutely-placed rect,
/// keyed by the child's REAL arena [`WidgetId`].
///
/// Carried on the parent structural
/// container's [`TaffyStyleContribution::StructuralContainer`]
/// contribution (a structural child's rect is owned by the PARENT —
/// `Sidebar`'s target-width content rect, `Splitter`'s
/// `compute_split_rects` region, `DisclosureGroup`'s animated body rect —
/// not by the child widget, which is an opaque content leaf/subtree).
/// The reconciler reads the parent's contribution and stamps each child's
/// shadow node as an ABSOLUTELY-PLACED node (`position: Absolute` +
/// `inset { left, top }` + `size: Length(width) × Length(height)`),
/// keyed by `id` — the connected-tree successor to today's
/// imperatively-placed box. This is the structural analogue of the
/// [`GridChildPlacement`] parent→child encoding: the per-pass geometry
/// source (`compute_split_rects` / the Sidebar target-width match / the
/// DisclosureGroup `body_rect`) is UNCHANGED; this struct merely carries
/// its output onto the shadow tree (DECISION: Splitter geometry stays in
/// `compute_split_rects`; the style layer EXPRESSES its output, it does
/// NOT re-derive a `Percent` split — taffy `Percent` cannot express
/// leading-floor-wins over-subscription).
/// A native-window rectangle cannot be used as parent-local placement.
/// ```compile_fail
/// use openapp_widget::StructuralChildPlacement;
/// use openapp_geo::{Rect, WidgetId};
/// fn wrong(id: WidgetId, window: Rect) -> StructuralChildPlacement {
///     StructuralChildPlacement::new(id, window)
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StructuralChildPlacement {
    /// The placed child's REAL arena [`WidgetId`].
    pub id: WidgetId,
    /// The child's parent-local rect — the exact per-pass rect the parent
    /// container computed (the same rect its `__lay_out_children` returns
    /// to the live commit walk, so shadow == live byte-for-byte).
    pub rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    /// **The child is mounted but shown nowhere** (a dock's inactive
    /// tab, a wizard's inactive page). The ONE way a container hides a child
    /// it keeps: set here ([`Self::with_hidden`]), by the container that
    /// places it, at placement — nothing re-derives it per frame.
    ///
    /// A hidden child and its whole subtree are skipped by every consumer of
    /// "what is on screen": the paint walk, hit-testing, the accessibility
    /// walk and focus traversal (a focused widget inside it gives up focus,
    /// the way a disabled one does). It is NOT laid out: its node is
    /// `display: None` and nothing under it is solved until it is revealed
    /// (the reveal re-solves it in the same frame, its descendants
    /// un-pinned). It stays REPORTED by [`crate::Widget::children`],
    /// so teardown, the reconcile and the content floors still see it: a
    /// wizard floors itself
    /// by ALL of its pages on purpose, so a step switch never resizes it. That
    /// asymmetry is deliberate — hidden is about sight, not about existence.
    ///
    /// Hiding by NOT REPORTING a child from `children()` is the broken
    /// alternative: the teardown walk reads the same `children()`, so an
    /// unreported child is never torn down.
    pub hidden: bool,
}

impl StructuralChildPlacement {
    /// Place child `id` at the parent-local `rect`, shown.
    pub const fn new(
        id: WidgetId,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            id,
            rect,
            hidden: false,
        }
    }
    /// This placement with the child mounted but shown nowhere (see
    /// [`Self::hidden`]).
    #[must_use]
    pub const fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
}
impl StructuralChildPlacement {
    /// Consume already direction-mapped parent-local artwork at the placement
    /// boundary. This is a final structural record, not a reusable space cast.
    ///
    /// ```compile_fail
    /// use openapp_geo::{WidgetId, space::{Local, Rect}};
    /// use openapp_widget::StructuralChildPlacement;
    /// fn wrong(id: WidgetId, logical: Rect<Local>) {
    ///     StructuralChildPlacement::visual(id, logical, false);
    /// }
    /// ```
    pub fn visual(
        id: WidgetId,
        rect: openapp_geo::space::Rect<openapp_geo::space::Visual>,
        hidden: bool,
    ) -> Self {
        Self {
            id,
            rect: openapp_geo::space::Rect::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ),
            hidden,
        }
    }
}

/// A structural/overflow container's DRIVER-INDEPENDENT per-pass placement,
/// computed from the SOLVED container geometry by the
/// [`crate::Widget::structural_placement`] post-window-solve hook.
///
/// This is the structural twin of the intrinsic-leaf substrate: it gives
/// `Sidebar` / `Splitter` / `DisclosureGroup` / `Toolbar` a child-placement
/// source derived from the box the connected single-solve assigned the
/// container — NOT from the old per-container driver's `parent_size`-staged
/// `pending_*` cells. The hook is called by
/// the post-window-solve structural-placement pass in
/// [`crate::shadow::ShadowTree::solve`] (alongside the scroll-content-root +
/// natural-measure passes) with the container's own SOLVED size; the widget
/// returns its child placements (and its own committed size where it differs
/// from the solved box) via its UNCHANGED geometry function — `Sidebar`'s
/// target-width content match, `Splitter::compute_split_rects`,
/// `DisclosureGroup`'s animated body rect, `Toolbar`'s
/// `decide_overflow`/`resolve_overflow_from_solved_widths`. The geometry
/// formulae are byte-for-byte unchanged; ONLY their INPUT moves from the
/// staged `parent_size` to the solved box (+ the children's solved widths for
/// `Toolbar`, supplied to the hook by the pass).
///
/// The payload shape is identical to the data
/// [`TaffyStyleContribution::StructuralContainer`] already carries (an
/// optional `own_size` + a `Vec<StructuralChildPlacement>`), so the
/// reconcile's existing absolute-placement stamping arm
/// (`shadow.rs::apply_structural_child_placement`) is REUSED — the post-solve
/// pass re-stamps each placement with the SAME `Absolute` + `Length` shape,
/// then re-solves the affected subtree so the children's committed bounds
/// reflect the just-computed placement within the SAME pass (no frame lag).
#[derive(Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct StructuralPlacement {
    /// The container's OWN node size override (the committed rect the group
    /// pins for itself), or `None` to keep the size the connected solve
    /// assigned it. `Sidebar`/`Splitter` use `None` (they fill the box the
    /// parent assigned). Two families use `Some`, with DIFFERENT shapes —
    /// do not mis-read them as one mechanism:
    /// - `DisclosureGroup` pins an IMPERATIVE animated `HEADER_HEIGHT +
    ///   rendered_h` committed height (a value it computes itself, not derived
    ///   from its own solved box).
    /// - `Toolbar` pins its OWN SOLVE-DERIVED box
    ///   (`own_size: Some(own_solved_size)` — the very box the connected solve
    ///   just assigned it, recomputed each pass). It MUST self-pin: it is an
    ///   own-size-only structural container whose children are all re-stamped
    ///   `position: Absolute` (out-of-flow) by the placement pass, so a
    ///   non-root Toolbar left at `Auto` would collapse to 0×0 on
    ///   the post-restamp re-solve. Pinning `Some(own_solved_size)` keeps it a
    ///   definite `Length` box through the re-solve. (`DisclosureGroup` is
    ///   immune to the same collapse precisely because it already pins `Some`.)
    pub own_size: Option<Size>,
    /// Per-child absolutely-placed rects (derived from the solved container
    /// box), keyed by REAL arena [`WidgetId`], in `Widget::children`
    /// declaration order — the SAME payload `StructuralContainer.children`
    /// carries, re-stamped post-solve by the structural-placement pass.
    pub children: Vec<StructuralChildPlacement>,
}

impl StructuralPlacement {
    /// Place `children`, keeping the size the connected solve assigned the
    /// container.
    pub fn new(children: Vec<StructuralChildPlacement>) -> Self {
        Self {
            own_size: None,
            children,
        }
    }
    /// This placement with the container's own node size pinned (`Some`) or
    /// left to the solve (`None`).
    #[must_use]
    pub fn with_own_size(mut self, own_size: impl Into<Option<Size>>) -> Self {
        self.own_size = own_size.into();
        self
    }
}

/// How a [`TaffyStyleContribution::StructuralContainer`] sizes its OWN node.
///
/// Its children are placed out of flow by the container's
/// [`crate::Widget::structural_placement`]; this says where the box they are
/// placed in comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum OwnSize {
    /// The box is exactly this size on both axes (`DisclosureGroup`'s
    /// imperative `HEADER_HEIGHT + rendered_h`, `NumberField`'s declared box).
    Fixed(Size),
    /// The size-unpin rule: the window root is the viewport, any
    /// other node is `Auto` and fills what its parent assigns (`Sidebar`,
    /// `Splitter`, `Stack`).
    Auto,
    /// The box is sized exactly as a MEASURED LEAF: by the widget's own
    /// [`crate::Widget::measure_context`], and it takes part in its parent's
    /// flex line through the same code as a leaf with no contribution (the
    /// leaf family row, the CSZ-1 suppression, the declared margin, min, max
    /// and aspect). Only its children differ: they are placed out of flow and
    /// never size the box.
    ///
    /// taffy measures a node only while it has no children, so the measure
    /// rides one bare internal leaf — the node's only IN-FLOW child, with no
    /// `WidgetId`, never committed, hit or published — and the node is sized
    /// as a container of exactly that one auto child. That is the leaf's box
    /// only while the node has no insets of its own, so a `Measured` node
    /// carries no padding or border (the widget's measure already includes
    /// its insets), and its measure is its content floor: a `Measured`
    /// container declares no [`ContentFloor`]. A widget that declares
    /// `Measured` must return a `measure_context`.
    Measured,
}

impl OwnSize {
    /// The fixed size, if the box is [`Self::Fixed`].
    pub fn fixed(self) -> Option<Size> {
        match self {
            Self::Fixed(size) => Some(size),
            Self::Auto | Self::Measured => None,
        }
    }
}

/// A widget's flex style contribution to its PERSISTENT shadow node in
/// the per-window connected `taffy::TaffyTree`.
///
/// This is the data the
/// [`crate::Widget::taffy_style_contribution`] hook returns; the connected-tree
/// reconciler ([`crate::shadow::ShadowTree::reconcile`]) translates each
/// variant into the underlying `taffy::Style` (applying the size-unpin rule
/// for container nodes) for these widgets. Each variant
/// mirrors 1:1 the `taffy::Style` the live per-container bridge stamps
/// today (`layout_ctx.rs` `compute_flex_inner` + `flex_helper.rs`), so
/// the connected solve reproduces the live driver's committed geometry
/// (the `par_p415_flex_container_styles_parity` seam).
///
/// No `taffy::*` type appears on this surface (Q38): the reconciler — the
/// sole consumer — owns the translation. The enum is pure-std +
/// [`openapp_geo`].
///
/// **Not `Copy`.** The
/// [`TaffyStyleContribution::GridContainer`] variant carries owned `Vec`s
/// (tracks + real-id placements), so the enum is `Clone` (not `Copy`).
/// The reconciler clones the contribution it stamps; the per-pass clone
/// of a grid's small track/placement vecs is negligible beside the solve.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum TaffyStyleContribution {
    /// `Row` / `Column`: a flex container whose node carries
    /// `flex_direction` + both-axes `gap` + `padding` + `align_items` +
    /// `justify_content`. The container's SIZE is governed by the
    /// size-unpin rule (the reconciler sets non-root containers to `Auto`),
    /// NOT by this contribution.
    #[non_exhaustive]
    FlexContainer {
        /// `flex_direction`.
        axis: FlexDirection,
        /// Inter-child gap, applied on BOTH axes (CSS `gap`), matching
        /// `FlexBuilder::gap` (`layout_ctx.rs:318-324`).
        gap: f32,
        /// Container padding.
        padding: Insets,
        /// Cross-axis alignment of THIS container's children (`align_items`).
        align: AlignItems,
        /// Main-axis distribution.
        justify: JustifyContent,
    },
    /// `Container` / `InlineFilePicker`: a single-child FILL — a `Row` flex
    /// container with child-facing `align_items: Start` + `justify_content:
    /// Start` + `padding`, whose own node KEEPS its captured
    /// `Length(content-box) + flex_grow 0 + flex_shrink 1` GROW-FILL size
    /// (NOT size-unpinned), so it shrinks to its flex share exactly like
    /// the live bridge (`container.rs:539-636` placement note;
    /// `layout_ctx.rs:456-526` GROW-FILL discriminator).
    #[non_exhaustive]
    FillContainer {
        /// Physical border band, reserved separately from logical padding.
        border: Insets,
        /// Container padding.
        /// PHYSICAL (direction-invariant); the LOGICAL start/end insets below
        /// stack on top of it.
        padding: Insets,
        /// Additional LOGICAL
        /// leading-edge inset (logical px), resolved against the per-window
        /// base direction by the reconciler: under `Ltr` it adds to the LEFT
        /// physical edge, under `Rtl` to the RIGHT (the mirror). Stacks on top
        /// of [`Self::FillContainer::padding`] (RD4 — `Insets` stays
        /// physical). `0.0` for every full-bleed FILL, whose padding is then
        /// purely physical.
        padding_start: f32,
        /// Additional LOGICAL
        /// trailing-edge inset (logical px). The mirror of
        /// [`Self::FillContainer::padding_start`]: under `Ltr` it adds to the
        /// RIGHT physical edge, under `Rtl` to the LEFT. `0.0` by default.
        padding_end: f32,
        /// `true` ⇒ the single child is sized `Percent(1.0) × Percent(1.0)`
        /// (the `InlineFilePicker` full-bleed child at local `(0,0)`);
        /// `false` ⇒ the child keeps its
        /// intrinsic / measured size at the padding-inset origin
        /// (`Container`).
        full_bleed_child: bool,
        /// **The fill-regime discriminator** (`Container::align` as an
        /// `Option<Alignment>`):
        ///
        /// * `None` — the FILL regime (".fill() means fill"): the emitter
        ///   never opted into an anchor, so the `C::FillContainer` arm stamps
        ///   child-facing `align_items: Stretch` + `justify_content: Start` —
        ///   a sole hug-natural child cross-stretches to the (padded) content
        ///   box, and the reconcile loop's sole-child `flex_grow: 1` BASE
        ///   fills the main axis (declared extents / `.hug()` /
        ///   `IntrinsicLeaf` definite cells keep winning through the existing
        ///   W1b overlay + CSZ-1 precedence). Emitted ONLY by a bare
        ///   `Container` (no `.align()` call) as of `-21`.
        /// * `Some(anchor)` — today's anchored-hug behavior BYTE-IDENTICALLY:
        ///   the `Row`-flex FILL maps the anchor to taffy's child-facing
        ///   `justify_content` (horizontal / main axis ← the alignment's `ax`
        ///   anchor) + `align_items` (vertical / cross axis ← `ay`), via
        ///   `shadow::fill_align_to_taffy`. `Some(TopLeft)` is the exact
        ///   `Start`/`Start` the arm hardcoded pre-amendment. Emitted by
        ///   `Container::align(..)` and by every OTHER fill emitter
        ///   (`Form`/`GroupBox`/`Sticky`/`Dialog`/
        ///   `ContextMenu`/`ReorderableColumn`/`InlineFilePicker`, the
        ///   transparent wrappers — `Dynamic`/`ReactiveBranch`/`CrossFade`/
        ///   `ThemeScope`/`MenuBarGroup`/`BadgedWidget`/`ContextMenuWrapper`),
        ///   conservatively
        ///   `Some(TopLeft)`.
        align: Option<openapp_geo::Alignment>,
        /// **The transparent-wrapper discriminator.**
        /// `true` ⇒ this fill node is a layout-transparent wrapper (a reactive
        /// branch, a cross-fade, a theme scope, a menu-bar group, an attach
        /// wrapper); `false` ⇒ a deliberate fill container
        /// (`Container`/`Form`/`GroupBox`/`Sticky`/
        /// `Dialog`/`ContextMenu`/`ReorderableColumn`/`InlineFilePicker`)
        /// that grows unconditionally.
        ///
        /// **A transparent wrapper IS its child's box.** The
        /// reconciler styles the wrapper's first child as if it sat on the
        /// wrapper's parent line, moves that child's flex-item fields (size,
        /// clamps, flex share, cross alignment, margin, aspect) onto the
        /// topmost wrapper of a chain, and lets the child fill the wrapper; a
        /// further child (a cross-fade's outgoing one) overlays the wrapper's
        /// box. A childless wrapper hugs.
        ///
        /// The rule's three named exceptions — the child fills the wrapper in
        /// each:
        /// 1. **placed by its parent** — a wrapper its grid places in a cell, or
        ///    its structural container places pre-solve, takes that box;
        /// 2. **its own declaration** — what a wrapper declares wins over its
        ///    child: a declared size or clamp keeps the wrapper's whole box
        ///    (`dynamic(..).width(300)` is 300 wide), a declared `align_self` /
        ///    `margin` / flex share keeps that field alone (`.badge(..)
        ///    .align_self(Start)` sits at the start, at its child's size);
        /// 3. **the solve's root** — a wrapper at the window root keeps the
        ///    window (a detached popup root, its measured content box); its
        ///    child grows along and stretches across it and keeps its own size
        ///    and clamps, which the popup's intrinsic measure reads.
        ///
        /// Pinned by behav_31 `behav_w5150_a_transparent_wrapper_takes_its_childs_box`
        /// (the rule, and one row per exception).
        pass_through: bool,
    },
    /// `spacer()`: `size: Length(0,0)` + `flex_grow 1` + `flex_shrink 1`
    /// (`spacer.rs` `None` arm; `flex_helper.rs:436-468` grow arm). Absorbs
    /// main-axis slack; cross axis stays 0.
    GrowSpacer,
    /// `spacer_of(n)`: `size: Length(n,n)` BOTH axes + `flex_grow 0` +
    /// `flex_shrink 0` (`flex_helper.rs:494-500` intrinsic-tight
    /// fall-through). The cross-axis `n` is byte-compat BINDING (today's
    /// row-height contract).
    #[non_exhaustive]
    FixedSpacer {
        /// The fixed extent `n`, applied on BOTH axes.
        size: f32,
    },
    /// `Grid`: a CSS-grid container whose node carries `display: Grid` +
    /// `grid_template_columns` / `grid_template_rows` (mapped from the
    /// `Px` / `Fr` / `Auto` / `MinMax` tracks) + per-axis `column_gap` /
    /// `row_gap` +
    /// `justify_content: Start` (the inline-axis Start-pack that keeps
    /// taffy's "11.8 Stretch auto Tracks" step from re-inflating a
    /// content-sized `Auto` column — `layout_ctx.rs:937-955`); the
    /// block-axis (`align_content`, rows) is DELIBERATELY left at the
    /// stretch default so `Auto` rows still absorb leftover height
    /// (the asymmetry pinned by `par_p415_grid_styles_parity` fixtures
    /// 1/6 heights = 200). The container's SIZE is governed by the
    /// size-unpin rule (root → viewport, non-root → `Auto`), NOT by
    /// this contribution.
    ///
    /// This is the connected-tree successor to the
    /// TRANSIENT per-pass `GridBuilder` style (`layout_ctx.rs:739-769`,
    /// rebuilt + discarded each pass): the tracks/gap live PERSISTENTLY
    /// on the container's real-`WidgetId`-keyed shadow node, mutated in
    /// place across frames. The per-child cell placements ride here too
    /// (`placements`, real-id keyed) because a grid child's cell is owned
    /// by the PARENT grid, not the child widget; the reconciler stamps
    /// each child's `grid_column` / `grid_row` from this list (the
    /// full-bleed parent→child precedent).
    #[non_exhaustive]
    GridContainer {
        /// Default block-axis alignment of the grid items.
        align_items: Option<SelfAlign>,
        /// Column tracks (left-to-right), mapped from `Grid::columns`.
        columns: Vec<GridTrackContribution>,
        /// Row tracks (top-to-bottom), mapped from `Grid::rows`.
        rows: Vec<GridTrackContribution>,
        /// Horizontal (inline / column-to-column) inter-cell gap, stamped into
        /// the Taffy `gap.width` axis (CSS `column-gap`). Set via
        /// `Grid::column_gap`; `Grid::gap` sets it AND `row_gap`.
        column_gap: f32,
        /// Vertical (block / row-to-row) inter-cell gap, stamped into the
        /// Taffy `gap.height` axis (CSS `row-gap`). Set via `Grid::row_gap`;
        /// `Grid::gap` sets it AND `column_gap`.
        row_gap: f32,
        /// Per-child cell placements, keyed by REAL arena `WidgetId`, in
        /// declaration order (parallel to `Grid::child_ids`).
        placements: Vec<GridChildPlacement>,
    },
    /// `Sidebar` / `Splitter` / `DisclosureGroup`: a STRUCTURAL container
    /// whose per-pass measured/animated child geometry is imperative
    /// (not a CSS flex/grid law) and is carried onto the shadow tree as
    /// absolutely-placed child nodes.
    ///
    /// The container node is a normal
    /// participant in its parent's solve — sized per the
    /// size-unpin rule (root → viewport, non-root → `Auto`) EXCEPT a
    /// `DisclosureGroup`, whose own committed height is the imperative
    /// `HEADER_HEIGHT + rendered_h` (carried in the `own_size` field).
    /// Each child in the `children` field is stamped as an
    /// `position: Absolute` + `inset { left, top }` +
    /// `size: Length × Length` node reproducing the exact parent-local
    /// rect the container's `__lay_out_children` computed this pass
    /// (`Sidebar`: target-width content rect; `Splitter`:
    /// `compute_split_rects` regions; `DisclosureGroup`: the animated
    /// body rect at `y = HEADER_HEIGHT`). The geometry SOURCE is
    /// unchanged — this contribution merely EXPRESSES its output (DECISION
    /// baked in: Splitter is NOT modelled as taffy `Percent`; that cannot
    /// express leading-floor-wins over-subscription, which the parity
    /// matrix's over-subscribed cells pin).
    #[non_exhaustive]
    StructuralContainer {
        /// Where the container's OWN box comes from ([`OwnSize`]):
        /// `Sidebar`/`Splitter` use [`OwnSize::Auto`] (they fill the area the
        /// parent assigns — `c.constrain(c.max)` today); `DisclosureGroup`
        /// uses [`OwnSize::Fixed`] to pin its imperative
        /// `HEADER_HEIGHT + rendered_h` committed height (the group's own
        /// committed rect; the parity witness's GROUP leg); `Combobox` uses
        /// [`OwnSize::Measured`] (its trigger box is its measured band, its
        /// field is placed inside it).
        own_size: OwnSize,
        /// Per-child absolutely-placed rects, keyed by REAL arena
        /// `WidgetId`, in `Widget::children` declaration order.
        children: Vec<StructuralChildPlacement>,
    },
    /// `ScrollArea`: a SCROLL VIEWPORT whose inner content is solved as a
    /// SEPARATE `MaxContent`-constrained root of the per-window connected
    /// tree (the "per root" in one-solve-per-root).
    ///
    /// The viewport node is a
    /// normal participant in the WINDOW-root solve — it is the clip box,
    /// sized to FILL the space its parent allocates (the connected-tree
    /// successor to today's `c.constrain(c.max)` return at `scroll.rs:492`);
    /// `viewport ≠ content`. Its inner child (`content_id`) and everything
    /// beneath it is registered as a SEPARATE root and solved with its OWN
    /// `compute_layout_with_measure` under `MaxContent` available space on
    /// BOTH axes, so its `Text` leaves report their natural stacked height
    /// AND their natural width and the content can overflow the viewport
    /// horizontally as well as vertically (the cross-axis `viewport_width`
    /// pin is GONE — pinning the cross axis structurally forbids overflow on
    /// that axis). The
    /// content root's resolved size is the scrollable content extent — handed
    /// to the node's scroll-viewport declaration after the solve and
    /// committed to `controller.content_size` by it.
    ///
    /// The reconciler does NOT wire `content_id`'s node as a taffy child of
    /// the viewport node (the content is its OWN root, not a flex child of
    /// the clip box); it records `(scroll_id, content_id)` as a
    /// scroll-content root for the separate solve. `content_id` is `None`
    /// pre-registration (no inner child id yet) — the reconciler records no
    /// content root and the viewport is an empty clip box.
    ///
    /// Scroll CLIP + 2D `(−offset)` child translation are applied by the
    /// runtime's arena `paint_subtree` recursion (the declared viewport's
    /// child scroll translation), NOT by a Taffy node (Taffy has no clip / scroll-offset
    /// concept); the content root is placed at local origin `(0, 0)`,
    /// offset-free.
    #[non_exhaustive]
    ScrollViewport {
        /// The inner child's REAL arena `WidgetId` (the content-root owner),
        /// or `None` pre-registration. The whole subtree beneath it is the
        /// scroll content, solved as a separate root whose MAIN (Y) axis is
        /// always `MaxContent` and whose CROSS (X) axis is governed by
        /// `horizontal`.
        content_id: Option<WidgetId>,
        /// **scroll opt-in — horizontal-scroll flag threaded into
        /// the content-root solve.** `true` ⇒ the content root's CROSS (X)
        /// axis is solved `MaxContent` (unbounded), so wide/unwrappable
        /// content reports its full natural width, overflows the viewport, and
        /// scrolls horizontally. `false` (the DEFAULT) ⇒ the cross axis is
        /// pinned `Definite(viewport.width)` (the viewport node's solved
        /// width), so a `column(...)` child FILLS the viewport width, its
        /// `Text` leaves wrap, and only Y scrolls (`max_x ≡ 0`). The MAIN (Y)
        /// axis is always `MaxContent` regardless of this flag.
        horizontal: bool,
    },
    /// A LEAF whose intrinsic IS the parent-assigned box on BOTH axes —
    /// a `c.max`-returning fill leaf (`TextArea`). Its `Renderable::layout`
    /// returns `c.max` unconditionally (`text_area.rs:723-728`), so its
    /// size is a *circular* dependency on the parent's assignment: it can
    /// be pinned to NEITHER a definite `Length` (the available HEIGHT is a
    /// hidden runtime input `taffy_style_contribution(&self)` cannot see — the
    /// TextArea case) NOR a width→`Size` measure context (the
    /// width-in fence never receives a proposed HEIGHT).
    ///
    /// **Mechanism A, FILL variant.** Rather than a frozen extent, the
    /// reconciler stamps a
    /// "fill the parent-assigned box on both axes" flex style —
    /// `flex_grow 1` + `flex_shrink 1` + `flex_basis Length(0)` +
    /// `align_self Stretch` + `size Auto × Auto`. In a flex parent the
    /// MAIN axis fills via `flex_grow` (absorbs the parent's free main
    /// extent) and the CROSS axis fills via `align_self: Stretch` — exactly
    /// reproducing the live `c.max` fill the old per-container driver
    /// committed (parity-arbitrated solo + flex-row + grid-cell against the
    /// live bridge, ruling #7). A grid child carrying this variant is
    /// overlaid with the cell-fitting `Auto × Auto` + grid placement by
    /// `apply_grid_child_placement` (the flex facets are inert for grid
    /// items — a grid item's cell, not its fill, is authoritative for its
    /// outer rect), so the grid leg reproduces the live `0 × cell_height`
    /// stretch. Unlike a rigid [`crate::IntrinsicSize`] this carries NO `Size` — the
    /// fill is expressed by the flex/stretch style, not a frozen extent
    /// (the whole point: the parent box is unknown to `taffy_style_contribution`).
    IntrinsicFill,
}

/// Constructors and chainable setters: every struct-like variant is
/// `#[non_exhaustive]`, so a widget outside this crate builds it here and a
/// new field is not a break. A setter applies to the variant(s) whose field it
/// names; on any other variant it is a bug, caught by a debug assertion.
impl TaffyStyleContribution {
    /// A [`TaffyStyleContribution::FlexContainer`] along `axis`: no gap, no
    /// padding, children stretched across and packed at the start. Chain
    /// [`Self::with_gap`], [`Self::with_padding`], [`Self::with_align`] and
    /// [`Self::with_justify`].
    pub const fn flex(axis: FlexDirection) -> Self {
        Self::FlexContainer {
            axis,
            gap: 0.0,
            padding: Insets::ZERO,
            align: AlignItems::Stretch,
            justify: JustifyContent::Start,
        }
    }

    /// A [`TaffyStyleContribution::FillContainer`]: no border, no padding, the
    /// child at its own size, the FILL regime (`align: None`), a deliberate
    /// fill container (not a pass-through wrapper). Chain
    /// [`Self::with_border`], [`Self::with_padding`],
    /// [`Self::with_logical_padding`], [`Self::with_full_bleed_child`],
    /// [`Self::with_anchor`] and [`Self::with_pass_through`].
    pub const fn fill() -> Self {
        Self::FillContainer {
            border: Insets::ZERO,
            padding: Insets::ZERO,
            padding_start: 0.0,
            padding_end: 0.0,
            full_bleed_child: false,
            align: None,
            pass_through: false,
        }
    }

    /// A [`TaffyStyleContribution::FixedSpacer`] of extent `size` on both axes.
    pub const fn fixed_spacer(size: f32) -> Self {
        Self::FixedSpacer { size }
    }

    /// A [`TaffyStyleContribution::GridContainer`] with these tracks, no gaps,
    /// no default item alignment and no placements. Chain
    /// [`Self::with_align_items`], [`Self::with_gaps`] and
    /// [`Self::with_placements`].
    pub const fn grid(
        columns: Vec<GridTrackContribution>,
        rows: Vec<GridTrackContribution>,
    ) -> Self {
        Self::GridContainer {
            align_items: None,
            columns,
            rows,
            column_gap: 0.0,
            row_gap: 0.0,
            placements: Vec::new(),
        }
    }

    /// A [`TaffyStyleContribution::StructuralContainer`]: its own box from
    /// `own_size`, its children absolutely placed at `children`.
    pub const fn structural(own_size: OwnSize, children: Vec<StructuralChildPlacement>) -> Self {
        Self::StructuralContainer { own_size, children }
    }

    /// A [`TaffyStyleContribution::ScrollViewport`] over `content_id`, which
    /// scrolls horizontally too when `horizontal`.
    pub const fn scroll_viewport(content_id: Option<WidgetId>, horizontal: bool) -> Self {
        Self::ScrollViewport {
            content_id,
            horizontal,
        }
    }

    /// The inter-child gap of a [`TaffyStyleContribution::FlexContainer`].
    #[must_use]
    pub fn with_gap(mut self, gap: f32) -> Self {
        match &mut self {
            Self::FlexContainer { gap: g, .. } => *g = gap,
            other => debug_assert!(false, "with_gap on {other:?}"),
        }
        self
    }

    /// The padding of a [`TaffyStyleContribution::FlexContainer`] or a
    /// [`TaffyStyleContribution::FillContainer`].
    #[must_use]
    pub fn with_padding(mut self, padding: Insets) -> Self {
        match &mut self {
            Self::FlexContainer { padding: p, .. } | Self::FillContainer { padding: p, .. } => {
                *p = padding
            }
            other => debug_assert!(false, "with_padding on {other:?}"),
        }
        self
    }

    /// The cross-axis alignment of a [`TaffyStyleContribution::FlexContainer`]'s
    /// children.
    #[must_use]
    pub fn with_align(mut self, align: AlignItems) -> Self {
        match &mut self {
            Self::FlexContainer { align: a, .. } => *a = align,
            other => debug_assert!(false, "with_align on {other:?}"),
        }
        self
    }

    /// The main-axis distribution of a [`TaffyStyleContribution::FlexContainer`].
    #[must_use]
    pub fn with_justify(mut self, justify: JustifyContent) -> Self {
        match &mut self {
            Self::FlexContainer { justify: j, .. } => *j = justify,
            other => debug_assert!(false, "with_justify on {other:?}"),
        }
        self
    }

    /// The physical border band of a [`TaffyStyleContribution::FillContainer`].
    #[must_use]
    pub fn with_border(mut self, border: Insets) -> Self {
        match &mut self {
            Self::FillContainer { border: b, .. } => *b = border,
            other => debug_assert!(false, "with_border on {other:?}"),
        }
        self
    }

    /// The LOGICAL leading and trailing insets of a
    /// [`TaffyStyleContribution::FillContainer`], stacked on its physical
    /// padding and resolved against the window's base direction.
    #[must_use]
    pub fn with_logical_padding(mut self, start: f32, end: f32) -> Self {
        match &mut self {
            Self::FillContainer {
                padding_start,
                padding_end,
                ..
            } => {
                *padding_start = start;
                *padding_end = end;
            }
            other => debug_assert!(false, "with_logical_padding on {other:?}"),
        }
        self
    }

    /// Whether a [`TaffyStyleContribution::FillContainer`]'s single child is
    /// sized to the whole content box.
    #[must_use]
    pub fn with_full_bleed_child(mut self, full_bleed: bool) -> Self {
        match &mut self {
            Self::FillContainer {
                full_bleed_child, ..
            } => *full_bleed_child = full_bleed,
            other => debug_assert!(false, "with_full_bleed_child on {other:?}"),
        }
        self
    }

    /// The child anchor of a [`TaffyStyleContribution::FillContainer`]:
    /// `Some(anchor)` is the anchored-hug regime, `None` the FILL regime.
    #[must_use]
    pub fn with_anchor(mut self, anchor: impl Into<Option<openapp_geo::Alignment>>) -> Self {
        match &mut self {
            Self::FillContainer { align, .. } => *align = anchor.into(),
            other => debug_assert!(false, "with_anchor on {other:?}"),
        }
        self
    }

    /// Whether a [`TaffyStyleContribution::FillContainer`] is a
    /// layout-transparent wrapper that takes its child's box.
    #[must_use]
    pub fn with_pass_through(mut self, pass_through: bool) -> Self {
        match &mut self {
            Self::FillContainer {
                pass_through: p, ..
            } => *p = pass_through,
            other => debug_assert!(false, "with_pass_through on {other:?}"),
        }
        self
    }

    /// The default block-axis alignment of a
    /// [`TaffyStyleContribution::GridContainer`]'s items.
    #[must_use]
    pub fn with_align_items(mut self, align_items: impl Into<Option<SelfAlign>>) -> Self {
        match &mut self {
            Self::GridContainer { align_items: a, .. } => *a = align_items.into(),
            other => debug_assert!(false, "with_align_items on {other:?}"),
        }
        self
    }

    /// The column and row gaps of a [`TaffyStyleContribution::GridContainer`].
    #[must_use]
    pub fn with_gaps(mut self, column_gap: f32, row_gap: f32) -> Self {
        match &mut self {
            Self::GridContainer {
                column_gap: c,
                row_gap: r,
                ..
            } => {
                *c = column_gap;
                *r = row_gap;
            }
            other => debug_assert!(false, "with_gaps on {other:?}"),
        }
        self
    }

    /// The per-child cell placements of a
    /// [`TaffyStyleContribution::GridContainer`], in declaration order.
    #[must_use]
    pub fn with_placements(mut self, placements: Vec<GridChildPlacement>) -> Self {
        match &mut self {
            Self::GridContainer { placements: p, .. } => *p = placements,
            other => debug_assert!(false, "with_placements on {other:?}"),
        }
        self
    }
}

/// A flex CHILD's cross-axis self-alignment — the declarative peer of
/// [`LayoutStyle::align_self`]. A pure, `taffy`-free public surface: this enum
/// carries NO `taffy::*` type, so it never leaks the reconciler's translation
/// target onto the widget API (Q38). The reconciler (the sole consumer) maps it
/// to `taffy::AlignSelf` when it stamps the shadow node.
///
/// The variants mirror the CSS `align-self` values a flex item honors:
/// `Start` / `Center` / `End` place the item at that edge of its line's cross
/// axis; `Stretch` grows the item to fill the cross axis (the fill law
/// `.fill()` requests); `Baseline` aligns the item's first baseline with its
/// siblings'. Absent (`LayoutStyle::align_self == None`) ⇒ the reconciler emits
/// NO `align_self`, so the item inherits its parent's `align_items` — the HEAD
/// behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelfAlign {
    /// Cross-axis start edge (flex-start).
    Start,
    /// Cross-axis center.
    Center,
    /// Cross-axis end edge (flex-end).
    End,
    /// Stretch to fill the cross axis (the fill law).
    Stretch,
    /// Align this item's first baseline with its siblings'.
    Baseline,
}

/// A widget's first-class declarative LAYOUT-BOX contribution — the
/// margin + min/max sizing data the connected-tree reconciler
/// ([`crate::shadow::ShadowTree::reconcile`]) stamps onto this widget's
/// PERSISTENT shadow node, alongside the
/// [`TaffyStyleContribution`] flex/grid contribution.
///
/// Sibling to [`TaffyStyleContribution`]: where that enum expresses a
/// node's CONTAINER law (flex / grid / fill / spacer / structural), this
/// struct expresses the node's own outer-box layout box — its `margin`
/// (outer gap) and `min_*` / `max_*` sizing clamps — for ANY widget,
/// container or leaf. The default (every `Option` `None`) is the empty
/// contribution: no margin, no min/max clamp, so a widget that does not
/// override [`crate::Widget::layout_style`] is BYTE-IDENTICAL to HEAD.
///
/// No `taffy::*` type appears on this surface (Q38): the reconciler — the
/// sole consumer — owns the translation to `taffy::Style`. The struct is
/// pure-std + [`openapp_geo::Insets`] + [`openapp_style::Dimension`] (both
/// already deps of `openapp-widget`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LayoutStyle {
    /// Outer margin (the gap OUTSIDE this node's border box).
    pub margin: Option<openapp_style::SpacingInsets>,
    /// Declarative preferred width (a definite/percent size). `None` ⇒ no
    /// `style.size` override (taffy's `Auto`) — byte-identical to HEAD. Taffy
    /// clamps this PREFERRED size by `min_*`/`max_*` (preferred-size, NOT a
    /// `min == max` hard pin).
    pub width: Option<openapp_style::Dimension>,
    /// Declarative preferred height. Same `None` ⇒ `Auto` semantics as `width`.
    pub height: Option<openapp_style::Dimension>,
    /// Minimum width clamp.
    pub min_width: Option<openapp_style::Dimension>,
    /// Minimum height clamp.
    pub min_height: Option<openapp_style::Dimension>,
    /// Maximum width clamp.
    pub max_width: Option<openapp_style::Dimension>,
    /// Maximum height clamp.
    pub max_height: Option<openapp_style::Dimension>,
    /// Preferred aspect ratio of this node's box, WIDTH ÷ HEIGHT (CSS
    /// `aspect-ratio`). `None` ⇒ no ratio (taffy's default) — byte-identical to
    /// HEAD. When the engine knows one axis — a declared `width`/`height` (px,
    /// or a percent that resolves against the parent) or a min/max clamp — and
    /// the other is open, it derives the other axis from the ratio; with both
    /// axes declared the ratio is inert. A cross-axis STRETCH does not derive
    /// the main axis (flexbox: stretching never changes the main size).
    ///
    /// **Hardened.** A non-finite (`NaN`/`±inf`) or non-positive (`≤ 0`) ratio
    /// resolves to `None` in the reconciler, and so does one outside
    /// `1e-6 ..= 1e6` — finite is not enough, the derived axis could still
    /// overflow (`80 / f32::MIN_POSITIVE` is `inf`). A degenerate ratio lays the
    /// node out exactly as no ratio does.
    ///
    /// Stamped by the W1b overlay, so — like `margin` — it is inert where that
    /// overlay is suppressed: on a `StructuralContainer` / `ScrollViewport`
    /// contribution, and on a structural or grid child (the parent's placement
    /// is its rect).
    ///
    /// The `Icon` widget sets it from its resource's intrinsic size: `.width(..)`
    /// alone or `.height(..)` alone sizes an icon without distortion.
    pub aspect_ratio: Option<f32>,
    /// Opt a replaced leaf into CONTENT-box aspect sizing. Width/height still
    /// declare its outer box; these bands are removed before applying the
    /// ratio and restored afterwards. None preserves ordinary box aspect.
    pub aspect_ratio_insets: Option<Insets>,
    /// Declarative flex-GROW factor for this node AS A FLEX CHILD — how much of
    /// its parent's free main-axis extent it absorbs (CSS `flex-grow`). `None`
    /// ⇒ no override, so the arm's family DEFAULT stands: `1.0` for the FILL
    /// family (`FillContainer`/`ScrollViewport` — a `Container` or `ScrollArea`
    /// grows in a flex line with or without an explicit set), `0.0` for a
    /// measure-context leaf (`Text`, `Button` — the honest non-grower).
    ///
    /// **Read by the reconciler since CARD F2b** (`390232394`), via the ONE
    /// composition point `shadow::resolve_child_sizing` —
    /// routed at the generic W1b overlay plus the `StructuralContainer` /
    /// `ScrollViewport` arms (which are excluded from that overlay and so
    /// route it themselves).
    ///
    /// Inert in exactly two positions, both by design: a `structural_child` (of a
    /// `Stack`/`Sidebar`/`Splitter`) or a `grid_child`, where the parent's
    /// absolute placement — not the flex line — governs this node's rect.
    ///
    /// **CSZ-1 caveat.** `shadow::resolve_child_sizing` (its
    /// `Csz1Policy::Suppress` path) zeroes this field (AND `flex_shrink`) when
    /// the node declares an extent on its PARENT's MAIN axis — width in a
    /// `Row`, height in a `Column`. The declared box wins over the flex
    /// intent, so `.width(248)` + `flex_grow(1)` in a `Row` is 248 wide, not
    /// grown. To absorb free space, declare NO extent on that axis.
    /// `align_self` is untouched by the suppression.
    pub flex_grow: Option<f32>,
    /// Declarative flex-SHRINK factor for this node AS A FLEX CHILD — how much
    /// it shrinks below its basis when the line overflows (CSS `flex-shrink`).
    /// `None` ⇒ no override (taffy's `1.0` default). Read at the same points, and
    /// subject to the same CSZ-1 main-axis zeroing, as [`Self::flex_grow`].
    pub flex_shrink: Option<f32>,
    /// Declarative cross-axis self-alignment for this node AS A FLEX CHILD (CSS
    /// `align-self`). `None` ⇒ no override — the item inherits its parent's
    /// `align_items`. Read at the same points as [`Self::flex_grow`] (mapped
    /// [`SelfAlign`] → `taffy::AlignSelf`), but NOT subject to the CSZ-1
    /// main-axis zeroing: a declared main-axis extent leaves the cross-axis
    /// stretch intact. That pairing is what makes `.width(248).fill()` in a `Row`
    /// the idiomatic fixed-width, full-height sidebar.
    ///
    /// This is the SINGLE channel for cross-axis stretch. A `Row`/`Column` used
    /// to carry a parallel one — a `cross_fill: bool` on
    /// `TaffyStyleContribution::FlexContainer`, set by a `fill_cross()` builder —
    /// which wrote this same taffy field from the contribution instead of from
    /// here; it was removed once the two were proven to produce identical
    /// geometry.
    ///
    /// Note this stretches the node ITSELF within its parent. To stretch a node's
    /// CHILDREN, set that node's own `align`/`align_items` — reaching for one when
    /// you meant the other is the classic silent-failure mode.
    pub align_self: Option<SelfAlign>,
}

impl LayoutStyle {
    /// Set the outer margin.
    #[must_use]
    pub const fn with_margin(mut self, margin: openapp_style::SpacingInsets) -> Self {
        self.margin = Some(margin);
        self
    }
    /// Set the preferred width.
    #[must_use]
    pub const fn with_width(mut self, width: openapp_style::Dimension) -> Self {
        self.width = Some(width);
        self
    }
    /// Set the preferred height.
    #[must_use]
    pub const fn with_height(mut self, height: openapp_style::Dimension) -> Self {
        self.height = Some(height);
        self
    }
    /// Set the minimum width clamp.
    #[must_use]
    pub const fn with_min_width(mut self, min_width: openapp_style::Dimension) -> Self {
        self.min_width = Some(min_width);
        self
    }
    /// Set the minimum height clamp.
    #[must_use]
    pub const fn with_min_height(mut self, min_height: openapp_style::Dimension) -> Self {
        self.min_height = Some(min_height);
        self
    }
    /// Set the maximum width clamp.
    #[must_use]
    pub const fn with_max_width(mut self, max_width: openapp_style::Dimension) -> Self {
        self.max_width = Some(max_width);
        self
    }
    /// Set the maximum height clamp.
    #[must_use]
    pub const fn with_max_height(mut self, max_height: openapp_style::Dimension) -> Self {
        self.max_height = Some(max_height);
        self
    }
    /// Set the preferred aspect ratio (width ÷ height).
    #[must_use]
    pub const fn with_aspect_ratio(mut self, aspect_ratio: f32) -> Self {
        self.aspect_ratio = Some(aspect_ratio);
        self
    }
    /// Set the content-box aspect bands.
    #[must_use]
    pub const fn with_aspect_ratio_insets(mut self, aspect_ratio_insets: Insets) -> Self {
        self.aspect_ratio_insets = Some(aspect_ratio_insets);
        self
    }
    /// Set the flex-grow factor.
    #[must_use]
    pub const fn with_flex_grow(mut self, flex_grow: f32) -> Self {
        self.flex_grow = Some(flex_grow);
        self
    }
    /// Set the flex-shrink factor.
    #[must_use]
    pub const fn with_flex_shrink(mut self, flex_shrink: f32) -> Self {
        self.flex_shrink = Some(flex_shrink);
        self
    }
    /// Set the cross-axis self-alignment.
    #[must_use]
    pub const fn with_align_self(mut self, align_self: SelfAlign) -> Self {
        self.align_self = Some(align_self);
        self
    }

    /// Resolve outer spacing using this node's scoped ramp, retaining pixel edges.
    pub fn resolve_spacing(mut self, spacing: &openapp_style::SpacingScale) -> Self {
        self.margin = self.margin.map(|margin| margin.resolve(spacing).into());
        self
    }
}

#[cfg(test)]
mod structural_visual_placement_tests {
    #[test]
    fn visual_placement_consumes_live_direction_once_in_parent_local_space() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_geo::{
                space::{Committed, Local, Rect},
                LayoutDirection,
            };
            use openapp_signals::{Signal, SignalScope};
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = Signal::new(Some(Rect::<Committed>::new(17.0, 23.0, 101.0, 40.0)));
                let direction = Signal::new(LayoutDirection::Ltr);
                let geometry = crate::GeometryBounds::default();
                geometry.bind_geometry(crate::GeometryBinding::detached(
                    bounds.read_only(),
                    direction.read_only(),
                ));
                // Fixture id: isolated final-placement carrier control.
                let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
                let logical = Rect::<Local>::new(7.0, 3.0, 11.0, 9.0);
                for (value, expected_x) in [
                    (LayoutDirection::Ltr, 7.0),
                    (LayoutDirection::Rtl, 83.0),
                    (LayoutDirection::Ltr, 7.0),
                ] {
                    direction.set(value);
                    let visual = geometry.visual(geometry.local().unwrap(), logical);
                    let placed = super::StructuralChildPlacement::visual(id, visual, false);
                    assert_eq!(placed.id, id);
                    assert!(!placed.hidden);
                    assert_eq!(placed.rect, Rect::<Local>::new(expected_x, 3.0, 11.0, 9.0));
                    assert_eq!(
                        geometry.to_committed_visual_rect(visual),
                        Rect::<Committed>::new(expected_x + 17.0, 26.0, 11.0, 9.0)
                    );
                }
            });
        });
    }
}
