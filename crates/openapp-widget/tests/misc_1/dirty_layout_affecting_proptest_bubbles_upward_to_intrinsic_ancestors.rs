//! P3.7 PLAN §8.4 Test #2 —
//! `dirty_layout_affecting_proptest_bubbles_upward_to_intrinsic_ancestors`.
//!
//! **REAL proptest.** This file was originally three fixed cases with a
//! "future card will make it a proptest" deferral. The deferral is now
//! discharged: a generator over **tree depth (1-7)**, **branching factor
//! (1-4)**, and a **per-node mix of Auto / Px / Percent dimensions**
//! drives the production ancestor-walk and the invariant is checked over
//! every generated shape. The three original fixed cases are kept (they
//! pin the named corners explicitly and the proptest's shrink output is
//! easier to read against them).
//!
//! # The invariant
//!
//! A [`openapp_signals::FieldTag::LayoutAffecting`] write to a signal
//! that the LEAF reads in its `layout()` body bubbles `layout_dirty`
//! UPWARD from the leaf through ancestors, **and STOPS at the first
//! fully-fixed-Px ancestor**:
//!
//! 1. The leaf itself is `layout_dirty` (via `mark_layout`).
//! 2. Walking parent→parent from the leaf
//!    ([`Runtime::ancestor_walk_for_layout`], `runtime.rs:2274`): each
//!    ancestor whose intrinsic size DEPENDS on the child is marked
//!    `layout_dirty` and the walk continues. "Depends" =
//!    [`Runtime::ancestor_intrinsic_dep_check`] (`runtime.rs:2343`)
//!    returns `true` — i.e. NOT (both `width` and `height` are
//!    `Dimension::Px`). Auto, Percent, mixed (one Px one not), and
//!    no-style-override all keep the walk going.
//! 3. The walk `break`s at the FIRST ancestor that is fully-fixed (both
//!    `width` and `height` are `Dimension::Px`). That ancestor is NOT
//!    marked, and NEITHER are any of ITS ancestors (the cascade halts).
//!
//! So along the leaf→root chain there is a (possibly empty) prefix of
//! intrinsic-sized ancestors that ARE marked, terminated by the first
//! fully-fixed-Px ancestor (NOT marked) above which NOTHING on the chain
//! is marked. Sibling subtrees off the marked chain stay clean (they did
//! not subscribe to the written signal).
//!
//! # Why this kills mutants
//!
//! - Revert the fixed-size `break` in `ancestor_walk_for_layout` /
//!   force `ancestor_intrinsic_dep_check` to return `true` always
//!   ("always walk to root") → fixed-Px ancestors and everything above
//!   them spuriously become `layout_dirty` → the generator produces a
//!   shape with a fixed-Px ancestor that has an intrinsic ancestor above
//!   it, and the "stop above the fence" assertion FAILS.
//! - Make the walk `mark_layout` the fixed-Px ancestor itself (off-by-
//!   one: mark THEN check) → the "fence node is NOT marked" assertion
//!   FAILS.
//! - Make the walk stop one level too early → an intrinsic ancestor
//!   below the fence is left clean → the "below-fence is marked"
//!   assertion FAILS.
//!
//! Per ARCH §12.3:4421-4425 the ancestor walk must terminate at fixed-
//! size ancestors to avoid mass-invalidating the world on every leaf
//! write.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use proptest::prelude::*;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Fixture widgets ───────────────────────────────────────────────────

/// A leaf widget that reads a `Signal<u32>` from its layout-feeding
/// surface — the `layout()` body (the bridged per-widget walk) AND the
/// per-pass `taffy_style_contribution()` hook (the connected pass's read surface,
/// P4.15.14-a3 Class-1 mirror per orchestrator ruling #12; `layout()`
/// body UNCHANGED) — registering the SAME `(id, signal_key,
/// LayoutAffecting)` edge through either channel (full-tuple dedup).
struct LayoutReader {
    width_signal: Signal<u32>,
}

impl Renderable for LayoutReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LayoutReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // P4.15.14-a3 (ruling #12) — Class-1 mirror: the `layout()` body's
    // `width_signal.get()` read + its 50×50 size, re-expressed on the
    // connected pass's per-pass `taffy_style_contribution → IntrinsicLeaf` hook
    // (the `WarmColdSignalLeaf` precedent) so the LayoutAffecting edge
    // registers under the re-homed `shadow.rs` reconcile guard once
    // the 14-a deletion retires the per-widget walk.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let _ = self.width_signal.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
}

/// A leaf that reads NOTHING (no signal subscription) — used to fill
/// branching slots so siblings exist but stay clean.
struct InertLeaf;
impl Renderable for InertLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // P4.15.14-a3 (ruling #12) — Class-1 mirror: no signal to read
    // (the leaf is inert BY DESIGN — its cleanliness is the sibling-
    // isolation observable); the hook mirrors only the `layout()`
    // body's 10×10 intrinsic size so the leaf keeps real geometry on
    // the connected pass instead of the `live_bounds`-fallback
    // collapse. `layout()` body UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
}

/// Container with an optional `LayoutStyle` (box-sizing) override — the
/// source the rewired `ancestor_intrinsic_dep_check` reads (refactor #24).
struct StyledContainer {
    layout_override: Option<LayoutStyle>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl StyledContainer {
    fn new() -> Self {
        Self {
            layout_override: None,
            inline: Vec::new(),
            ids: Vec::new(),
        }
    }
    fn with_layout(mut self, s: LayoutStyle) -> Self {
        self.layout_override = Some(s);
        self
    }
    fn with_fixed_size(self, w_px: f32, h_px: f32) -> Self {
        self.with_layout(
            LayoutStyle::default()
                .with_width(Dimension::Px(w_px))
                .with_height(Dimension::Px(h_px)),
        )
    }
    fn child(mut self, c: impl Widget + 'static) -> Self {
        self.inline.push(Box::new(c));
        self
    }
    fn child_box(mut self, c: Box<dyn Widget>) -> Self {
        self.inline.push(c);
        self
    }
}

impl Renderable for StyledContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StyledContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> LayoutStyle {
        self.layout_override.unwrap_or_default()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            self.ids.push(id);
        }
    }
}

// ── Test helpers ──────────────────────────────────────────────────────

fn fresh_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

fn warmup_frame(runtime: &mut Runtime) {
    runtime.layout(Size {
        width: 400.0,
        height: 400.0,
    });
    let mut spy = openapp_paint::test_support::MockPainter::default();
    runtime.paint(&mut spy);
}

// ── Proptest model ─────────────────────────────────────────────────────

/// A node's sizing kind — drives `ancestor_intrinsic_dep_check`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SizeKind {
    /// No style override → both dims default Auto → intrinsic-dep = true
    /// (walk CONTINUES through this node).
    NoStyle,
    /// Both width + height Auto → intrinsic-dep = true (CONTINUES).
    AutoAuto,
    /// width Px, height Auto → NOT both Px → intrinsic-dep = true
    /// (CONTINUES). Pins the mixed case.
    PxAuto,
    /// width Auto, height Px → NOT both Px → intrinsic-dep = true
    /// (CONTINUES). Pins the mixed case the other way.
    AutoPx,
    /// width Percent, height Percent → NOT Px → intrinsic-dep = true
    /// (CONTINUES).
    PercentPercent,
    /// Both width + height Px → intrinsic-dep = FALSE → the walk BREAKS
    /// at this node (this node and everything above it stay clean).
    PxPx,
}

impl SizeKind {
    /// Does the ancestor-walk CONTINUE through (i.e. mark) a node of
    /// this kind? Mirrors `ancestor_intrinsic_dep_check`: true unless
    /// BOTH dims are Px.
    fn is_intrinsic(self) -> bool {
        !matches!(self, SizeKind::PxPx)
    }

    fn to_layout_style(self) -> Option<LayoutStyle> {
        let dim = |k: SizeKind| -> (Option<Dimension>, Option<Dimension>) {
            match k {
                SizeKind::NoStyle => (None, None),
                SizeKind::AutoAuto => (Some(Dimension::Auto), Some(Dimension::Auto)),
                SizeKind::PxAuto => (Some(Dimension::Px(120.0)), Some(Dimension::Auto)),
                SizeKind::AutoPx => (Some(Dimension::Auto), Some(Dimension::Px(80.0))),
                SizeKind::PercentPercent => {
                    (Some(Dimension::Percent(0.5)), Some(Dimension::Percent(0.5)))
                }
                SizeKind::PxPx => (Some(Dimension::Px(120.0)), Some(Dimension::Px(80.0))),
            }
        };
        if matches!(self, SizeKind::NoStyle) {
            return None;
        }
        let (w, h) = dim(self);
        Some({
            let mut v = LayoutStyle::default();
            v.width = w;
            v.height = h;
            v
        })
    }
}

fn size_kind_strategy() -> impl Strategy<Value = SizeKind> {
    prop_oneof![
        Just(SizeKind::NoStyle),
        Just(SizeKind::AutoAuto),
        Just(SizeKind::PxAuto),
        Just(SizeKind::AutoPx),
        Just(SizeKind::PercentPercent),
        Just(SizeKind::PxPx),
    ]
}

/// The generated tree spec: a single straight CHAIN of container
/// `ancestors` (index 0 = outermost/root container, last = innermost =
/// the direct parent of the subscribing leaf), each with a `SizeKind`,
/// and a `branching` factor that adds that many INERT sibling leaves at
/// every chain level (so siblings exist but stay clean). The subscribing
/// `LayoutReader` leaf is the first child of the innermost container.
#[derive(Debug, Clone)]
struct TreeSpec {
    /// Outermost → innermost container size kinds. `len()` = chain depth.
    ancestors: Vec<SizeKind>,
    /// Inert sibling leaves added at each chain level (0-3).
    branching: usize,
}

fn tree_spec_strategy() -> impl Strategy<Value = TreeSpec> {
    // Depth 1-7 containers; branching 0-3 inert siblings per level.
    (
        prop::collection::vec(size_kind_strategy(), 1..=7),
        0usize..=3,
    )
        .prop_map(|(ancestors, branching)| TreeSpec {
            ancestors,
            branching,
        })
}

/// Build the tree described by `spec` into a fresh runtime, returning the
/// runtime plus the leaf→root chain of container ids (index 0 = innermost
/// container = direct parent of the subscribing leaf, last = root
/// container) and the subscribing leaf id.
///
/// The tree is constructed innermost-first so each level wraps the
/// previous. The subscribing leaf is the FIRST child of the innermost
/// container; `branching` inert siblings follow it, and each outer
/// container also carries `branching` inert siblings alongside the inner
/// container.
fn build_tree(
    runtime: &mut Runtime,
    spec: &TreeSpec,
    width_signal: Signal<u32>,
) -> (Vec<WidgetId>, WidgetId) {
    // Innermost container holds the subscribing leaf + inert siblings.
    let innermost_kind = spec.ancestors[0];
    let mut innermost = StyledContainer::new();
    if let Some(s) = innermost_kind.to_layout_style() {
        innermost = innermost.with_layout(s);
    }
    innermost = innermost.child(LayoutReader { width_signal });
    for _ in 0..spec.branching {
        innermost = innermost.child(InertLeaf);
    }

    // Wrap outward. `current` is the innermost-so-far container box.
    let mut current: Box<dyn Widget> = Box::new(innermost);
    for &kind in spec.ancestors.iter().skip(1) {
        let mut wrapper = StyledContainer::new();
        if let Some(s) = kind.to_layout_style() {
            wrapper = wrapper.with_layout(s);
        }
        wrapper = wrapper.child_box(current);
        for _ in 0..spec.branching {
            wrapper = wrapper.child(InertLeaf);
        }
        current = Box::new(wrapper);
    }

    let (root_id, _) = runtime.arena_mut().insert_dyn(current);
    runtime.set_root(root_id);
    warmup_frame(runtime);

    // Resolve the leaf→root chain. `root_id` is the OUTERMOST container
    // (last in spec.ancestors). Walk down the FIRST child each level
    // until we reach the subscribing leaf. The subscribing leaf is the
    // first child of the innermost container.
    //
    // chain_root_to_leaf[0] = root container, ... last = innermost.
    let mut chain_root_to_leaf: Vec<WidgetId> = Vec::with_capacity(spec.ancestors.len());
    let mut buf: Vec<WidgetId> = Vec::new();
    let mut node = root_id;
    chain_root_to_leaf.push(node);
    // There are `spec.ancestors.len()` containers; walk down
    // (len - 1) wrapper levels to reach the innermost container.
    for _ in 1..spec.ancestors.len() {
        buf.clear();
        runtime
            .arena()
            .get(node)
            .expect("container resolves")
            .children(&mut buf);
        // The inner container is the FIRST child (inert siblings follow).
        node = buf[0];
        chain_root_to_leaf.push(node);
    }
    // `node` is now the innermost container; its first child is the leaf.
    buf.clear();
    runtime
        .arena()
        .get(node)
        .expect("innermost resolves")
        .children(&mut buf);
    let leaf_id = buf[0];

    // Return the chain as leaf→root (innermost container first).
    let mut chain_leaf_to_root = chain_root_to_leaf;
    chain_leaf_to_root.reverse();
    (chain_leaf_to_root, leaf_id)
}

fn layout_dirty(runtime: &Runtime, id: WidgetId) -> bool {
    runtime
        .arena()
        .dirty_bits_for(id)
        .expect("sidecar entry")
        .layout_dirty()
}

// ── The REAL proptest ──────────────────────────────────────────────────

proptest! {
    // Each iteration is heavier than a pure-data property (builds a
    // widget tree + drives a layout/paint warmup + a flush). Keep the
    // case count modest so the Skia-linked binary stays fast.
    #![proptest_config(ProptestConfig {
        cases: 96,
        max_shrink_iters: 256,
        ..ProptestConfig::default()
    })]

    /// **THE invariant** over random depth × branching × dimension-mix:
    /// a LayoutAffecting write to the leaf's signal marks `layout_dirty`
    /// on the leaf + on the prefix of intrinsic-sized ancestors, and the
    /// cascade STOPS at (and does NOT mark) the first fully-fixed-Px
    /// ancestor — above which NOTHING on the chain is dirty.
    #[test]
    fn dirty_layout_affecting_bubbles_upward_to_intrinsic_ancestors(spec in tree_spec_strategy()) {
        let spec_for_msg = spec.clone();
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let width_signal = Signal::new(100u32);
                let mut runtime = fresh_runtime();
                let (chain_leaf_to_root, leaf_id) =
                    build_tree(&mut runtime, &spec, width_signal.clone());

                // chain_leaf_to_root[i] corresponds to spec.ancestors[i]
                // (index 0 = innermost = direct parent of the leaf).
                assert_eq!(
                    chain_leaf_to_root.len(),
                    spec.ancestors.len(),
                    "chain length matches spec depth"
                );

                // Fire the LayoutAffecting write.
                width_signal.set(200u32);
                let _ = runtime.flush_signals();

                // (1) The leaf itself is always layout_dirty.
                assert!(
                    layout_dirty(&runtime, leaf_id),
                    "leaf must be layout_dirty after a LayoutAffecting write; spec={spec_for_msg:?}"
                );

                // Find the FENCE: the first fully-fixed-Px ancestor on the
                // leaf→root chain (walking from the leaf upward). The walk
                // marks the intrinsic prefix BELOW it, does NOT mark the
                // fence, and does NOT mark anything ABOVE it.
                let fence_idx = spec
                    .ancestors
                    .iter()
                    .position(|k| !k.is_intrinsic()); // first PxPx

                for (i, (&id, &kind)) in chain_leaf_to_root
                    .iter()
                    .zip(spec.ancestors.iter())
                    .enumerate()
                {
                    let dirty = layout_dirty(&runtime, id);
                    match fence_idx {
                        // No fence anywhere on the chain → EVERY ancestor
                        // is intrinsic → ALL marked (cascade to root).
                        None => {
                            assert!(
                                dirty,
                                "ancestor #{i} ({kind:?}) must be layout_dirty (no fixed-Px \
                                 fence on the chain → cascade reaches root); spec={spec_for_msg:?}"
                            );
                        }
                        Some(f) => {
                            if i < f {
                                // Below the fence: intrinsic prefix, marked.
                                assert!(
                                    dirty,
                                    "ancestor #{i} ({kind:?}) is BELOW the fixed-Px fence at \
                                     #{f} → must be layout_dirty (intrinsic prefix marked); \
                                     spec={spec_for_msg:?}"
                                );
                            } else if i == f {
                                // The fence node itself: NOT marked
                                // (walk breaks BEFORE marking it).
                                assert!(
                                    !dirty,
                                    "ancestor #{i} ({kind:?}) IS the first fully-fixed-Px fence \
                                     → must NOT be layout_dirty (the walk breaks before marking \
                                     it; off-by-one mutant would mark it); spec={spec_for_msg:?}"
                                );
                            } else {
                                // Above the fence: cascade halted → clean.
                                assert!(
                                    !dirty,
                                    "ancestor #{i} ({kind:?}) is ABOVE the fixed-Px fence at \
                                     #{f} → must NOT be layout_dirty (cascade halted; \
                                     'always walk to root' mutant would mark it); \
                                     spec={spec_for_msg:?}"
                                );
                            }
                        }
                    }
                }
            });
        });
    }
}

// ── Retained fixed cases (named corners) ──────────────────────────────
//
// These were the original three cases; they pin the corners explicitly
// and give readable failures independent of the proptest shrinker.

/// **Case 1 — all-Auto chain.** Root[Auto] > Mid[Auto] > Leaf. Writing
/// the leaf's LayoutAffecting signal marks ALL THREE widgets'
/// `layout_dirty`.
#[test]
fn case1_all_auto_chain_cascades_to_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let width_signal = Signal::new(100u32);
            let mut runtime = fresh_runtime();

            let leaf = LayoutReader {
                width_signal: width_signal.clone(),
            };
            let mid = StyledContainer::new().child(leaf);
            let root = StyledContainer::new().child(mid);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            warmup_frame(&mut runtime);

            let mut root_children: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root resolves")
                .children(&mut root_children);
            assert_eq!(root_children.len(), 1, "root has 1 child (Mid)");
            let mid_id = root_children[0];

            let mut mid_children: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(mid_id)
                .expect("mid resolves")
                .children(&mut mid_children);
            assert_eq!(mid_children.len(), 1, "mid has 1 child (Leaf)");
            let leaf_id = mid_children[0];

            width_signal.set(200u32);
            let _ = runtime.flush_signals();

            let leaf_bits = runtime
                .arena()
                .dirty_bits_for(leaf_id)
                .expect("leaf sidecar entry");
            assert!(leaf_bits.layout_dirty(), "case1: leaf.layout_dirty == true");
            assert!(leaf_bits.paint_dirty(), "case1: leaf.paint_dirty == true");
            assert!(
                leaf_bits.accessibility_dirty(),
                "case1: leaf.accessibility_dirty == true"
            );

            assert!(
                layout_dirty(&runtime, mid_id),
                "case1: mid.layout_dirty == true (Auto ancestor depends on child)"
            );
            assert!(
                layout_dirty(&runtime, root_id),
                "case1: root.layout_dirty == true (Auto ancestor walked to root)"
            );
        });
    });
}

/// **Case 2 — fixed-size mid-blocker.** Root[Auto] > MidFixed[Px,Px] >
/// Inner[Auto] > Leaf. Writing the Leaf marks Leaf + Inner but NOT
/// MidFixed (the fence is not marked) and NOT Root (cascade halted).
#[test]
fn case2_fixed_size_mid_blocker_stops_cascade() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let width_signal = Signal::new(100u32);
            let mut runtime = fresh_runtime();

            let leaf = LayoutReader {
                width_signal: width_signal.clone(),
            };
            let inner = StyledContainer::new().child(leaf);
            let mid_fixed = StyledContainer::new()
                .with_fixed_size(100.0, 50.0)
                .child(inner);
            let root = StyledContainer::new().child(mid_fixed);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            warmup_frame(&mut runtime);

            let mut buf: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut buf);
            let mid_fixed_id = buf[0];
            buf.clear();
            runtime
                .arena()
                .get(mid_fixed_id)
                .unwrap()
                .children(&mut buf);
            let inner_id = buf[0];
            buf.clear();
            runtime.arena().get(inner_id).unwrap().children(&mut buf);
            let leaf_id = buf[0];

            width_signal.set(200u32);
            let _ = runtime.flush_signals();

            assert!(
                layout_dirty(&runtime, leaf_id),
                "case2: leaf.layout_dirty == true"
            );
            assert!(
                layout_dirty(&runtime, inner_id),
                "case2: inner.layout_dirty == true (Auto, walk continues)"
            );
            assert!(
                !layout_dirty(&runtime, mid_fixed_id),
                "case2: mid_fixed.layout_dirty == false (fixed-size fence — NOT marked)"
            );
            assert!(
                !layout_dirty(&runtime, root_id),
                "case2 MUTATION-RESISTANCE PIN: root.layout_dirty == false. Revert \
                 `ancestor_intrinsic_dep_check`'s fixed-size branch to unconditionally return \
                 `true` → this assertion FAILS (root.layout_dirty becomes true)."
            );
        });
    });
}

/// **Case 3 — sibling isolation.** Root[Auto] > [LeafA(a_signal),
/// LeafB(b_signal)]. Writing A's signal marks A + Root; B stays clean.
#[test]
fn case3_sibling_isolation_b_stays_clean_when_a_writes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a_signal = Signal::new(100u32);
            let b_signal = Signal::new(200u32);
            let mut runtime = fresh_runtime();

            let leaf_a = LayoutReader {
                width_signal: a_signal.clone(),
            };
            let leaf_b = LayoutReader {
                width_signal: b_signal,
            };
            let root = StyledContainer::new().child(leaf_a).child(leaf_b);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            warmup_frame(&mut runtime);

            let mut buf: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut buf);
            assert_eq!(buf.len(), 2, "root has 2 children");
            let leaf_a_id = buf[0];
            let leaf_b_id = buf[1];

            a_signal.set(300u32);
            let _ = runtime.flush_signals();

            assert!(
                layout_dirty(&runtime, leaf_a_id),
                "case3: leaf_a.layout_dirty == true (it subscribed to a_signal)"
            );

            let b_bits = runtime.arena().dirty_bits_for(leaf_b_id).unwrap();
            assert!(
                !b_bits.layout_dirty(),
                "case3: leaf_b.layout_dirty == false (sibling not subscribed to a_signal)"
            );
            assert!(
                !b_bits.paint_dirty(),
                "case3: leaf_b.paint_dirty == false (sibling isolation)"
            );
            assert!(
                !b_bits.accessibility_dirty(),
                "case3: leaf_b.accessibility_dirty == false (sibling isolation)"
            );

            assert!(
                layout_dirty(&runtime, root_id),
                "case3: root.layout_dirty == true (Auto ancestor walked from leaf_a)"
            );
        });
    });
}
