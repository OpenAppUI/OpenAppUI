//! [P4.13 cov] layout/layout — **a per-widget layout-affecting `Signal`
//! write UPDATES that leaf's bounds across two consecutive
//! `Runtime::layout` passes, while a clean sibling's bounds stay
//! BIT-IDENTICAL.**
//!
//! # The seam (end-to-end dirty-driven relayout, NO viewport resize)
//!
//! `openapp_signals::Signal::set`
//!   -> `Runtime::apply_pending_signal_dirty` (enqueues `(leaf_id,
//!      DirtyKind::LayoutAffecting)`)
//!   -> `ancestor_walk_for_layout` (marks the leaf `layout_dirty`)
//!   -> `Runtime::layout` dirty-bit consultation -> the connected solve
//!   -> `bounds.insert` (read back via the public
//!      `bounds_for_test_support`).
//!
//! A plain leaf reads a `Signal<f32>` from its `layout()` body, so its
//! intrinsic size tracks the signal value. Writing the signal between two
//! `Runtime::layout(viewport)` calls — with the SAME viewport (no resize,
//! no manual dirtying) — must (a) move the leaf's stored bounds to track
//! the new value and (b) leave a never-touched sibling's bounds exactly
//! where they were.
//!
//! # Why this is a NEW probe (DEDUP)
//!
//! - `dirty_layout_affecting_proptest_bubbles_upward_to_intrinsic_ancestors`
//!   asserts only that the `layout_dirty` DirtyBits bubble per ancestor —
//!   it never reads `bounds_for_test_support` to prove the leaf's bounds
//!   actually CHANGE, nor that a clean sibling's bounds stay put.
//! - `seam_d7_l4_theme_font_size_layout_reflow` drives a THEME-font
//!   cascade (a `Signal<Theme>` read by many widgets), not a single
//!   plain per-widget `Signal<f32>` write.
//! - `damage_set_from_dirtied_tree_seam` asserts the PAINT-time damage
//!   set's bounding rect (a `paint::damage_rect` trace) and needs a
//!   paint frame; this probe is a pure two-`layout()`-pass bounds-delta
//!   probe with no paint, no damage set.
//! - `probe_p413_cov_layout_resize_shrink_reflows` /
//!   `seam_resize_reflows_layout` drive a VIEWPORT change (window
//!   resize), not a per-widget signal write at a constant viewport.
//!
//! No existing test asserts "a plain per-widget `Signal` write changes
//! THIS leaf's bounds while a clean sibling stays bit-identical" through
//! `bounds_for_test_support` across two `Runtime::layout` passes.
//!
//! # Band-aid immunity (not vacuous)
//!
//! - Pass-1 sanity pins A on its INITIAL signal value, so "already at the
//!   target" can't pass vacuously.
//! - Pass-2 asserts A tracks the NEW value (≈ the value just written) AND
//!   that A strictly CHANGED from pass 1 — a frozen-cache bug (leaf not
//!   re-laid-out) leaves A on the old value and fails both clauses.
//! - The sibling assertion is `==` (bit-identical `Rect`, which derives
//!   `PartialEq`), so any spurious re-placement / re-layout of B fails.
//! - The sibling is placed at a FIXED origin independent of A's size, so
//!   a correct relayout that only re-runs the dirtied leaf genuinely
//!   leaves B untouched — the `==` is achievable iff the dirty cascade is
//!   precise.
//!
//! Expected: GREEN — the dirty-driven selective relayout works.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker (signal runtime is thread-affine, ARCH §4.3) ──────
//
// `cargo test` runs fns on a parallel worker pool; every signal-touching
// body must funnel onto ONE shared thread. Mirrors the canonical
// `on_main` harness in the sibling dirty/damage seams.

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A leaf whose intrinsic size is driven by a `Signal<f32>` read in its
/// `layout()` body — registering a single `LayoutAffecting` edge. Writing
/// the signal both marks it `layout_dirty` AND changes its measured size,
/// so its stored bounds must move on the next `Runtime::layout`.
struct SignalLeaf {
    side: Signal<f32>,
}
impl Renderable for SignalLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SignalLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SignalLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    // P4.15.14-a2 (Class-1 sweep) — first-class intrinsic source read
    // from the signal at RECONCILE time (the a0 Mechanism A; the
    // contribution is re-read every pass, so the stamped `Length`
    // tracks the CURRENT signal value in BOTH worlds, and the
    // `flex_shrink 0` Length pin keeps the leaf at its exact intrinsic
    // — a measured `Auto` leaf would cross-stretch under the structural
    // root's default align). `Renderable::layout` unchanged.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

const STATIC_SIDE: f32 = 70.0;

/// A fixed-size clean leaf — never reads any signal, so it never goes
/// dirty. Its bounds must be BIT-IDENTICAL across both layout passes.
struct StaticLeaf;
impl Renderable for StaticLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StaticLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "StaticLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    // P4.15.14-a2 (Class-1 sweep) — first-class fixed intrinsic source
    // (the a0 Mechanism A), so the clean sibling keeps its real size in
    // BOTH worlds. `Renderable::layout` unchanged.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: STATIC_SIDE,
            height: STATIC_SIDE,
        }))
    }
}

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 600.0,
};

/// Fixed origin for the static sibling — far from A and INDEPENDENT of
/// A's measured size, so a correct selective relayout (which only re-runs
/// the dirtied leaf) leaves B's rect bit-identical. A places at (0,0);
/// the static leaf places at this corner.
const STATIC_ORIGIN: (f32, f32) = (400.0, 400.0);

/// Root that places its two children itself: the signal leaf at the
/// top-left at its measured size, the static leaf at a FIXED far origin
/// at its measured size. Placing B at a fixed origin (not via flex)
/// guarantees B's rect does not depend on A's size — so the `==`
/// bit-identity assertion is achievable iff the dirty cascade is precise.
struct Root {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Child 0 (signal leaf) at (0,0); child 1 (static leaf) at the
        // fixed far origin — each at the size the connected solve resolved
        // for it (the same measured intrinsic the retired
        // `__lay_out_children` pre-measure produced). B's placement never
        // reads A's size, so the bit-identity assertion stays achievable
        // iff the dirty cascade is precise.
        Some(StructuralPlacement::new(
            solved_children
                .iter()
                .enumerate()
                .map(|(i, &openapp_widget::SolvedChild { id, size, .. })| {
                    let (ox, oy) = if i == 0 { (0.0, 0.0) } else { STATIC_ORIGIN };
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            ox,
                            oy,
                            size.width,
                            size.height,
                        ),
                    )
                })
                .collect(),
        ))
    }
}

/// Approx-equality for logical-pixel sizes (sub-pixel rounding).
fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

// SEAM-TEST-TAXONOMY: cell=layout/layout; kind=correctness-witness;
// mechanism=plain-signal-write-relayouts-dirtied-leaf-clean-sibling-pinned
#[test]
fn signal_write_relayouts_dirtied_leaf_while_clean_sibling_bounds_bit_identical() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const SIDE_INITIAL: f32 = 50.0;
            const SIDE_AFTER: f32 = 180.0;

            let side = Signal::new(SIDE_INITIAL);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let signal_leaf = SignalLeaf { side: side.clone() };
            let static_leaf = StaticLeaf;
            let root = Root::new(vec![Box::new(signal_leaf), Box::new(static_leaf)]);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Resolve child ids (declaration order: A=signal, B=static).
            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            assert_eq!(kids.len(), 2, "root must have 2 children");
            let a_id = kids[0];
            let b_id = kids[1];

            // ── Pass 1: layout at the initial signal value.
            runtime.layout(VIEWPORT);

            let a1 = runtime
                .bounds_for_test_support()
                .get(a_id)
                .expect("signal leaf A has pass-1 bounds");
            let b1 = runtime
                .bounds_for_test_support()
                .get(b_id)
                .expect("static leaf B has pass-1 bounds");

            // Setup sanity: A sits on its INITIAL signal value, so the
            // post-write assertion can't pass vacuously ("already there").
            assert!(
                approx(a1.size.width, SIDE_INITIAL) && approx(a1.size.height, SIDE_INITIAL),
                "setup: signal leaf A must lay out at its INITIAL {SIDE_INITIAL}×{SIDE_INITIAL} \
                 intrinsic size in pass 1; got {a1:?}. If the connected solve did not honor \
                 the measured size, the change-tracking premise fails."
            );
            // Setup sanity: B sits at its fixed size/origin.
            assert!(
                approx(b1.size.width, STATIC_SIDE) && approx(b1.size.height, STATIC_SIDE),
                "setup: static leaf B must be {STATIC_SIDE}×{STATIC_SIDE}; got {b1:?}"
            );

            // ── Write the layout-affecting signal to a STRICTLY DIFFERENT
            //    value. No viewport resize, no manual dirtying.
            assert!(
                (SIDE_AFTER - SIDE_INITIAL).abs() > 1.0,
                "test design: the new value must strictly differ from the initial"
            );
            side.set(SIDE_AFTER);
            let _ = runtime.flush_signals();

            // ── Pass 2: layout again at the SAME viewport. The dirty
            //    cascade must re-run ONLY the dirtied leaf A.
            runtime.layout(VIEWPORT);

            let a2 = runtime
                .bounds_for_test_support()
                .get(a_id)
                .expect("signal leaf A has pass-2 bounds");
            let b2 = runtime
                .bounds_for_test_support()
                .get(b_id)
                .expect("static leaf B has pass-2 bounds");

            // ── (a) A's bounds TRACKED the new signal value.
            assert!(
                approx(a2.size.width, SIDE_AFTER) && approx(a2.size.height, SIDE_AFTER),
                "RELAYOUT FAILED: after writing the layout-affecting signal to {SIDE_AFTER}, \
                 leaf A's bounds must track the new value (≈ {SIDE_AFTER}×{SIDE_AFTER}); got \
                 {a2:?}. If A is stuck at its pass-1 size, the dirty-driven selective relayout \
                 did not re-run A's layout() (frozen cache / missing LayoutAffecting cascade)."
            );
            // Non-vacuity: A STRICTLY changed from pass 1 (in both axes).
            assert!(
                !approx(a2.size.width, a1.size.width) && !approx(a2.size.height, a1.size.height),
                "RELAYOUT FAILED (non-vacuous): leaf A's pass-2 size {:?} must STRICTLY DIFFER \
                 from its pass-1 size {:?}. Equality means the signal write did not move A's \
                 bounds at all.",
                a2.size,
                a1.size,
            );

            // ── (b) The clean sibling B is BIT-IDENTICAL across the two
            //    passes. `Rect` derives `PartialEq`, so this is an exact
            //    equality over origin AND size — any spurious re-placement
            //    or re-layout of the untouched sibling fails here.
            assert_eq!(
                b1, b2,
                "SIBLING ISOLATION FAILED: the clean static sibling B must be BIT-IDENTICAL \
                 across the two layout passes (origin AND size). pass-1 {b1:?} vs pass-2 {b2:?}. \
                 A non-equal B means the per-widget signal write spuriously re-placed / \
                 re-laid-out a widget that never depends on the signal."
            );
        });
    });
}
