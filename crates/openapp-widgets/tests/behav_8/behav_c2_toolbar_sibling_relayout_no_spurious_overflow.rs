//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ BEHAVIORAL WITNESS — Card C2: a NON-ROOT Toolbar must NOT collapse     ║
//! ║ into spurious overflow when a PARTIAL relayout re-visits its node.     ║
//! ║ RED at HEAD -> GREEN with this card. DO NOT `#[ignore]`, DO NOT relax. ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # The defect this pins
//!
//! `Toolbar::structural_placement` re-decides overflow POST-solve from the
//! container's per-pass solved width (`own_solved_size.width` ->
//! `corrected_width` -> `resolve_overflow_from_solved_widths`). Per-CHILD
//! widths are stabilised across the out-of-flow restamp by
//! `remembered_child_widths`, but the CONTAINER's own width is NOT.
//!
//! `taffy_style_contribution` returns `own_size: None` on EVERY pass (the ADR
//! §(a) size-unpin rule -> non-root `Auto`), and the post-solve pass stamps
//! every child `position: Absolute`. The own-box pin the post-solve pass writes
//! is NOT persistent: any relayout that re-visits the toolbar node WITHOUT
//! re-visiting its children resets the toolbar's taffy size back to `Auto`
//! while the children still carry their `Absolute` stamps. An `Auto` node whose
//! children are (nearly all) out-of-flow solves to the width of the FEW that
//! are still in flow => `corrected_width` collapses => `decide_overflow` drops
//! children that fit comfortably one frame earlier, and the toolbar's own
//! committed box collapses with them.
//!
//! ## WHICH relayout shape reproduces it (documented per the card)
//!
//! A pure SIBLING content swap does NOT reproduce it: the reconcile's
//! dirty-scoped visit set does not include the toolbar at all (it keeps the
//! previous pass's `Length` pin), so nothing collapses. The shape that DOES is
//! a relayout driven from INSIDE the toolbar: a reactive leaf child (here a
//! `text(Signal<String>)`) is `layout_dirty` + self-dirty, and the arena's
//! ancestor cascade marks the toolbar `layout_dirty` LAYOUT-ONLY (not
//! self-dirty). The reconcile's visit set (`shadow.rs`) adds a container's
//! parent-owned children only `if self_dirty && owns_children_shadow(id)` — so
//! the CASCADE-marked toolbar is re-styled (back to `Auto`) while its other
//! children are left at their prior-pass `Absolute` stamps. Observed at HEAD:
//!
//! ```text
//! visit=[text, toolbar, column]   dirty(layout, self)=[(text,true), (toolbar,false), ...]
//! structural_placement own_solved=36x14  real_sum=456  corrected=36
//! => indicator=true, overflowed=[0..8), committed box 36x14
//! ```
//!
//! ROOT toolbars are immune (the root branch of the size-unpin rule pins the
//! node to the viewport), which is why every pre-existing toolbar overflow test
//! passes. Both arms here mount the toolbar NON-ROOT and drive REAL frames
//! (`HeadlessHarness`), because the dirty-scoped reconcile only exists once
//! per-frame dirty bits are cleared — a bare `Runtime::layout` loop leaves
//! every widget dirty forever and therefore always takes the full walk.
//!
//! # The arms
//!
//! 1. `descendant_relayout_does_not_spuriously_overflow_toolbar` — premise /
//!    adversity / idempotence at a CONSTANT 1200x600 viewport. The adversity
//!    SHRINKS the reactive label, so the toolbar's content extent goes DOWN:
//!    there is no width at which dropping children would be legitimate.
//! 2. `narrow_toolbar_still_overflows_after_descendant_relayout` — the
//!    REGRESSION arm (green at HEAD and after): a genuinely narrow (300px)
//!    definite constraint MUST still overflow, before AND after the same
//!    partial relayout. A fix that substitutes a wide last-good width whenever
//!    the solved width looks small fails this.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets \
//!   --test behav_c2_toolbar_sibling_relayout_no_spurious_overflow
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, test_box};
use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Dimension, Runtime, Sizable, WidgetApp};
use openapp_widgets::{column, container, text, toolbar, CollapsePriority, Toolbar};

/// Whole-px structural arithmetic; the defect signal is a WHOLE collapse
/// (599 -> 36 px wide, 0 -> 8 overflowed children), never a rounding nudge.
const TOLERANCE_PX: f32 = 0.5;

/// Number of fixed-width children on the fixture toolbar.
const N_FIXED: usize = 7;
/// Per-child width — 7 x 60 = 420px of content, comfortably inside the
/// content-sized band at 1200px and comfortably OUTSIDE a 300px one.
const CHILD_W: f32 = 60.0;
/// Total child count (fixed boxes + the reactive label).
const N_CHILDREN: usize = N_FIXED + 1;

const LABEL_LONG: &str = "Alpha Beta Gamma";
const LABEL_SHORT: &str = "Alpha";

/// Read the toolbar back off the arena and return its live overflow snapshot
/// `(visible, overflowed, show_indicator)` — the EXACT tuple the paint
/// indicator + the overflow popup consume. (Arena downcast helper lifted from
/// `behav_adv_c2_c4_toolbar_overflow.rs`.)
fn overflow_snapshot(rt: &Runtime, toolbar_id: WidgetId) -> (Vec<usize>, Vec<usize>, bool) {
    let arena = rt.arena();
    let w = arena.get(toolbar_id).expect("toolbar present in arena");
    let any = w as &dyn std::any::Any;
    let tb = any
        .downcast_ref::<Toolbar>()
        .expect("arena widget at toolbar_id must downcast to Toolbar");
    tb.overflow_snapshot()
}

/// `(committed_box, visible, overflowed, show_indicator)` for the fixture's
/// toolbar, read off the live MAIN-window runtime.
fn probe(
    h: &HeadlessHarness<WidgetApp>,
) -> (
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    Vec<usize>,
    Vec<usize>,
    bool,
) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root mounted");
    let tid = {
        (rt).find(openapp_platform::query::Query::of::<Toolbar>().in_subtree(root))
            .first()
            .copied()
    }
    .expect("Toolbar in the arena");
    let bounds = rt
        .bounds_for_test_support()
        .get(tid)
        .expect("committed bounds for the toolbar");
    let (vis, over, ind) = overflow_snapshot(rt, tid);
    (bounds, vis, over, ind)
}

/// The fixture: a NON-ROOT toolbar (7 fixed boxes + one reactive label) above a
/// plain sibling, in a column. `declared_width` pins the toolbar's own box when
/// `Some` (the regression arm's genuine narrow constraint).
fn build_harness(label: Signal<String>, declared_width: Option<f32>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
        for _ in 0..N_FIXED {
            tb = tb.child(test_box(CHILD_W, 32.0));
        }
        tb = tb.child(text(label.clone()));
        if let Some(w) = declared_width {
            tb = tb.width(Dimension::Px(w));
        }
        WidgetApp::root(column().child(tb).child(test_box(100.0, 40.0)))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 1200.0,
            height: 600.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ════════════════════════════════════════════════════════════════════════
// ARM 1 — the partial-relayout collapse.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn descendant_relayout_does_not_spuriously_overflow_toolbar() {
    on_main(|| {
        let label = Signal::new(LABEL_LONG.to_string());
        let mut h = build_harness(label.clone(), None);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // ── PREMISE: at 1200x600 everything fits, no indicator, real box. ──
        let (box0, vis0, over0, ind0) = probe(&h);
        assert!(
            !ind0 && over0.is_empty(),
            "[C2 premise] a content-sized toolbar with {N_CHILDREN} children in a 1200px window \
             must NOT overflow: indicator={ind0}, overflowed={over0:?}, visible={vis0:?}"
        );
        assert_eq!(
            vis0.len(),
            N_CHILDREN,
            "[C2 premise] all {N_CHILDREN} children must be visible; visible={vis0:?}"
        );
        assert!(
            box0.size.width > 500.0,
            "[C2 premise] the toolbar must commit a real (>500px) box; got {box0:?}"
        );

        // ── ADVERSITY: SHRINK the reactive label. The toolbar's content extent
        //    goes DOWN and the viewport is unchanged at 1200x600 — there is no
        //    width at which dropping children would be legitimate. The relayout
        //    is PARTIAL: the label leaf is self-dirty, the toolbar is
        //    cascade-marked layout-only, its other children are not re-visited.
        label.set(LABEL_SHORT.to_string());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box1, vis1, over1, ind1) = probe(&h);
        assert!(
            over1.is_empty(),
            "[C2 RED] a PARTIAL relayout driven from inside the toolbar spuriously overflowed it \
             at an UNCHANGED 1200x600 viewport with SHRINKING content: overflowed={over1:?} \
             (was {over0:?}), visible={vis1:?}, box={box1:?}. The post-solve overflow re-decision \
             reads the container's per-pass solved width; a re-visited node reset to Auto whose \
             children are still stamped Absolute solves to the width of the few still in flow."
        );
        assert!(
            !ind1,
            "[C2 RED] the overflow indicator turned ON after a partial relayout at an UNCHANGED \
             1200x600 viewport with SHRINKING content (indicator={ind1}, box={box1:?})."
        );
        assert_eq!(
            vis1.len(),
            N_CHILDREN,
            "[C2 RED] all {N_CHILDREN} children must stay visible after the partial relayout; \
             visible={vis1:?}"
        );
        assert!(
            box1.size.width > 500.0,
            "[C2 RED] the toolbar's OWN committed box collapsed after the partial relayout: \
             {box1:?} (was {box0:?}) — the own-box pin is not persistent across a re-visit."
        );
        assert!(
            box1.size.height >= box0.size.height - TOLERANCE_PX,
            "[C2 RED] the toolbar's committed band HEIGHT collapsed after the partial relayout: \
             {box1:?} (was {box0:?})."
        );

        // ── IDEMPOTENCE: further frames stay all-visible (the decision is a
        //    pure function of the width, not a path-dependent slide). ──
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (box2, vis2, over2, ind2) = probe(&h);
        assert!(
            !ind2 && over2.is_empty() && vis2.len() == N_CHILDREN,
            "[C2 idempotence] further frames at the same 1200x600 must stay all-visible: \
             indicator={ind2}, overflowed={over2:?}, visible={vis2:?}, box={box2:?}"
        );
        assert!(
            box2.size.width > 500.0,
            "[C2 idempotence] the toolbar box must stay real on later frames; got {box2:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 3 — ADVERSARIAL: the WIDTH-STABLE partial relayout. The reactive text
// is wrapped in a FIXED 60x32 container, so when its content swaps, the
// toolbar-level child that the reconcile re-styles back into flow solves to
// EXACTLY the width it was stamped at last pass. A discriminant keyed on
// "some child's solved width MOVED vs the last stamp" reads all-false here
// (reflowed_sum = 0) even though the toolbar node WAS reset to Auto over a
// proper in-flow subset — the collapse the council predicted survives a
// width-equality guard. Deterministic by construction (no font metrics in
// the discriminant path), unlike an equal-rendered-width string swap.
// ════════════════════════════════════════════════════════════════════════

/// The width-stable fixture: identical to [`build_harness`]'s content-sized
/// shape, except the reactive label is mounted inside a fixed `60x32`
/// container, so the swap dirties layout WITHOUT changing any toolbar-level
/// child width.
fn build_width_stable_harness(label: Signal<String>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
        for _ in 0..N_FIXED {
            tb = tb.child(test_box(CHILD_W, 32.0));
        }
        tb = tb.child(
            container()
                .width(Dimension::Px(CHILD_W))
                .height(Dimension::Px(32.0))
                .body(text(label.clone())),
        );
        WidgetApp::root(column().child(tb).child(test_box(100.0, 40.0)))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 1200.0,
            height: 600.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

#[test]
fn width_stable_descendant_relayout_does_not_spuriously_overflow_toolbar() {
    on_main(|| {
        let label = Signal::new(LABEL_LONG.to_string());
        let mut h = build_width_stable_harness(label.clone());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // ── PREMISE: at 1200x600 everything fits, no indicator, real box. ──
        let (box0, vis0, over0, ind0) = probe(&h);
        assert!(
            !ind0 && over0.is_empty(),
            "[C2-ws premise] a content-sized toolbar with {N_CHILDREN} children in a 1200px \
             window must NOT overflow: indicator={ind0}, overflowed={over0:?}, visible={vis0:?}"
        );
        assert_eq!(
            vis0.len(),
            N_CHILDREN,
            "[C2-ws premise] all {N_CHILDREN} children must be visible; visible={vis0:?}"
        );
        assert!(
            box0.size.width > 500.0,
            "[C2-ws premise] the toolbar must commit a real (>500px) box; got {box0:?}"
        );

        // ── ADVERSITY: swap the label INSIDE its fixed wrapper. The layout
        //    dirt cascades exactly as in ARM 1 (leaf self-dirty, toolbar
        //    cascade-marked layout-only, siblings left at their Absolute
        //    stamps), but EVERY toolbar-level child width is byte-stable:
        //    the re-flowed wrapper re-solves to the same 60px it was stamped
        //    at. There is no width delta for a stamp-comparison discriminant
        //    to see. ──
        label.set(LABEL_SHORT.to_string());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box1, vis1, over1, ind1) = probe(&h);
        assert!(
            over1.is_empty(),
            "[C2-ws] a WIDTH-STABLE partial relayout (reactive dirt inside a fixed-size child) \
             spuriously overflowed the toolbar at an UNCHANGED 1200x600 viewport: \
             overflowed={over1:?} (was {over0:?}), visible={vis1:?}, box={box1:?}. A discriminant \
             keyed on per-child width DELTAS cannot see this pass (reflowed_sum=0)."
        );
        assert!(
            !ind1,
            "[C2-ws] the overflow indicator turned ON after a width-stable partial relayout \
             (indicator={ind1}, box={box1:?})."
        );
        assert_eq!(
            vis1.len(),
            N_CHILDREN,
            "[C2-ws] all {N_CHILDREN} children must stay visible after the width-stable partial \
             relayout; visible={vis1:?}"
        );
        assert!(
            box1.size.width > 500.0,
            "[C2-ws] the toolbar's OWN committed box collapsed after the width-stable partial \
             relayout: {box1:?} (was {box0:?})."
        );

        // ── IDEMPOTENCE: further frames stay all-visible. ──
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (box2, vis2, over2, ind2) = probe(&h);
        assert!(
            !ind2 && over2.is_empty() && vis2.len() == N_CHILDREN,
            "[C2-ws idempotence] further frames at the same 1200x600 must stay all-visible: \
             indicator={ind2}, overflowed={over2:?}, visible={vis2:?}, box={box2:?}"
        );
        assert!(
            box2.size.width > 500.0,
            "[C2-ws idempotence] the toolbar box must stay real on later frames; got {box2:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 4 — ADVERSARIAL: the EQUAL-RENDERED-WIDTH direct-child swap. Same
// fixture as ARM 1 (the reactive text is a DIRECT toolbar child, so the
// dirty cascade DOES reach the toolbar and reset it to Auto — the partial
// pass shape arm 1's doc block records), but the swap is between two
// strings that render to the SAME width: the same ten digit glyphs in a
// different order (digit advances are uniform/tabular in the stack's
// default font, and a digit-digit boundary has no kerning pair). The
// re-flowed text child therefore re-solves to EXACTLY the width it was
// stamped at last pass — a discriminant keyed on "some child's solved
// width MOVED vs the last stamp" reads all-false (reflowed_sum = 0) while
// the toolbar node solves fit-content over the text alone.
//
// The width-stability premise is verified EMPIRICALLY (two throwaway
// full-walk harnesses, one per string) rather than assumed, so a font
// change that breaks the equal-width property fails the PREMISE assert
// loudly instead of silently degrading this arm into arm 1.
// ════════════════════════════════════════════════════════════════════════

const LABEL_DIGITS_A: &str = "0123456789";
const LABEL_DIGITS_B: &str = "9876543210";

/// The toolbar's committed content width for a STATIC label value, measured
/// on a fresh harness after full-walk settle — the empirical width-equality
/// premise probe for ARM 4.
fn settled_toolbar_width(label_value: &str) -> f32 {
    let label = Signal::new(label_value.to_string());
    let mut h = build_harness(label, None);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (b, _, _, _) = probe(&h);
    b.size.width
}

#[test]
fn equal_width_label_swap_does_not_spuriously_overflow_toolbar() {
    on_main(|| {
        // ── PREMISE 0: the two labels render to the SAME toolbar width. ──
        let w_a = settled_toolbar_width(LABEL_DIGITS_A);
        let w_b = settled_toolbar_width(LABEL_DIGITS_B);
        assert!(
            (w_a - w_b).abs() <= 0.25,
            "[C2-eq premise] the two digit labels must render to the same width for this arm to \
             exercise the width-stable pass (got {w_a} vs {w_b}); pick glyph sets with uniform \
             advances if the font changed"
        );

        let label = Signal::new(LABEL_DIGITS_A.to_string());
        let mut h = build_harness(label.clone(), None);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box0, vis0, over0, ind0) = probe(&h);
        assert!(
            !ind0 && over0.is_empty() && vis0.len() == N_CHILDREN,
            "[C2-eq premise] a content-sized toolbar with {N_CHILDREN} children in a 1200px \
             window must NOT overflow: indicator={ind0}, overflowed={over0:?}, visible={vis0:?}"
        );
        assert!(
            box0.size.width > 400.0,
            "[C2-eq premise] the toolbar must commit a real (>400px) box; got {box0:?}"
        );

        // ── ADVERSITY: swap to the SAME-WIDTH permuted label. The partial
        //    pass shape is arm 1's (text self-dirty, toolbar cascade-marked
        //    layout-only, siblings still Absolute-stamped), but NO toolbar
        //    child's solved width moves. ──
        label.set(LABEL_DIGITS_B.to_string());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box1, vis1, over1, ind1) = probe(&h);
        assert!(
            over1.is_empty(),
            "[C2-eq] an EQUAL-WIDTH label swap (a width-stable partial relayout) spuriously \
             overflowed the toolbar at an UNCHANGED 1200x600 viewport: overflowed={over1:?} \
             (was {over0:?}), visible={vis1:?}, box={box1:?}. A discriminant keyed on per-child \
             width DELTAS vs the last stamp cannot see this pass (reflowed_sum=0)."
        );
        assert!(
            !ind1,
            "[C2-eq] the overflow indicator turned ON after an equal-width label swap \
             (indicator={ind1}, box={box1:?})."
        );
        assert_eq!(
            vis1.len(),
            N_CHILDREN,
            "[C2-eq] all {N_CHILDREN} children must stay visible after the equal-width swap; \
             visible={vis1:?}"
        );
        assert!(
            box1.size.width > 400.0,
            "[C2-eq] the toolbar's OWN committed box collapsed after the equal-width swap: \
             {box1:?} (was {box0:?})."
        );

        // ── IDEMPOTENCE. ──
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (box2, vis2, over2, ind2) = probe(&h);
        assert!(
            !ind2 && over2.is_empty() && vis2.len() == N_CHILDREN && box2.size.width > 400.0,
            "[C2-eq idempotence] further frames at the same 1200x600 must stay all-visible: \
             indicator={ind2}, overflowed={over2:?}, visible={vis2:?}, box={box2:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 5 — ADVERSARIAL: the SUB-EPSILON width drift. The two arms above show
// the engine's measure-memo downgrade (`runtime.rs::t1_try_downgrade_same_size`,
// a BIT-EXACT `to_bits` compare) eats any truly width-stable dirty before a
// partial pass can exist. The remaining window is a drift that is NONZERO
// (so the downgrade misses and the partial pass RUNS) but SMALLER than the
// stamp-comparison epsilon (so a `|w - prev| > eps` discriminant reads
// all-false). A leaf whose measured width is a `Signal<f32>` makes that
// drift deterministic: 60.0 -> 60.25 (0.25 < the 0.5 W_EPS).
// ════════════════════════════════════════════════════════════════════════

/// A leaf whose measured width is a live `Signal<f32>` — the deterministic
/// sub-epsilon drift source for ARM 5 (a `TestBox` whose width is reactive;
/// the reconcile's tracking guard wraps `measure_context` construction, so
/// the `.get()` at build time registers the `(leaf, width, LayoutAffecting)`
/// edge exactly like `Text`'s content read).
struct ReactiveWidthBox {
    width: Signal<f32>,
    height: f32,
}

impl openapp_widget::Renderable for ReactiveWidthBox {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for ReactiveWidthBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "ReactiveWidthBox"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // Read the signal at BUILD time (under the caller's tracking guard),
        // like `Text` reads its content — the captured value keeps the
        // closure pure while the read registers the reactive edge.
        let (w, h) = (self.width.get(), self.height);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// ARM 5 fixture: 7 fixed boxes + one `ReactiveWidthBox` as DIRECT children.
fn build_reactive_width_harness(width: Signal<f32>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
        for _ in 0..N_FIXED {
            tb = tb.child(test_box(CHILD_W, 32.0));
        }
        tb = tb.child(ReactiveWidthBox {
            width: width.clone(),
            height: 32.0,
        });
        WidgetApp::root(column().child(tb).child(test_box(100.0, 40.0)))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 1200.0,
            height: 600.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

#[test]
fn sub_epsilon_width_drift_does_not_spuriously_overflow_toolbar() {
    on_main(|| {
        let width = Signal::new(CHILD_W);
        let mut h = build_reactive_width_harness(width.clone());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box0, vis0, over0, ind0) = probe(&h);
        assert!(
            !ind0 && over0.is_empty() && vis0.len() == N_CHILDREN,
            "[C2-drift premise] a content-sized toolbar with {N_CHILDREN} children in a 1200px \
             window must NOT overflow: indicator={ind0}, overflowed={over0:?}, visible={vis0:?}"
        );
        assert!(
            box0.size.width > 500.0,
            "[C2-drift premise] the toolbar must commit a real (>500px) box; got {box0:?}"
        );

        // ── ADVERSITY: drift the reactive leaf's width by +0.25px — NONZERO
        //    (bit-different, so the measure-memo downgrade misses and the
        //    partial relayout RUNS, resetting the toolbar to Auto over the
        //    drifted leaf alone) but BELOW the 0.5px stamp-comparison
        //    epsilon (so a width-delta discriminant reads all-false). ──
        width.set(CHILD_W + 0.25);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box1, vis1, over1, ind1) = probe(&h);
        assert!(
            over1.is_empty(),
            "[C2-drift] a SUB-EPSILON (+0.25px) width drift spuriously overflowed the toolbar at \
             an UNCHANGED 1200x600 viewport: overflowed={over1:?} (was {over0:?}), \
             visible={vis1:?}, box={box1:?}. The partial pass ran (the drift is bit-different, \
             the measure-memo downgrade missed) but every per-child width delta is below the \
             0.5px stamp-comparison epsilon (reflowed_sum=0)."
        );
        assert!(
            !ind1,
            "[C2-drift] the overflow indicator turned ON after a sub-epsilon width drift \
             (indicator={ind1}, box={box1:?})."
        );
        assert_eq!(
            vis1.len(),
            N_CHILDREN,
            "[C2-drift] all {N_CHILDREN} children must stay visible after the sub-epsilon drift; \
             visible={vis1:?}"
        );
        assert!(
            box1.size.width > 500.0,
            "[C2-drift] the toolbar's OWN committed box collapsed after the sub-epsilon drift: \
             {box1:?} (was {box0:?})."
        );

        // ── IDEMPOTENCE. ──
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (box2, vis2, over2, ind2) = probe(&h);
        assert!(
            !ind2 && over2.is_empty() && vis2.len() == N_CHILDREN && box2.size.width > 500.0,
            "[C2-drift idempotence] further frames at the same 1200x600 must stay all-visible: \
             indicator={ind2}, overflowed={over2:?}, visible={vis2:?}, box={box2:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 2 — REGRESSION: a genuinely narrow definite constraint STILL overflows,
// before AND after the same partial relayout. Green at HEAD and after the fix.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn narrow_toolbar_still_overflows_after_descendant_relayout() {
    on_main(|| {
        let label = Signal::new(LABEL_LONG.to_string());
        // A GENUINE 300px definite constraint on the toolbar's own box: 7x60px
        // of fixed children + the label cannot fit, so it MUST overflow.
        let mut h = build_harness(label.clone(), Some(300.0));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box0, _vis0, over0, ind0) = probe(&h);
        assert!(
            (box0.size.width - 300.0).abs() <= TOLERANCE_PX,
            "[C2 regression premise] the declared 300px width must be honored; got {box0:?}"
        );
        assert!(
            ind0 && !over0.is_empty(),
            "[C2 regression] a GENUINE 300px constraint must overflow {N_CHILDREN} children: \
             indicator={ind0}, overflowed={over0:?}"
        );

        // The narrow overflow must SURVIVE the partial relayout — the container
        // stabiliser must not fabricate a wide "last-good" width.
        label.set(LABEL_SHORT.to_string());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let (box1, _vis1, over1, ind1) = probe(&h);
        assert!(
            ind1 && !over1.is_empty(),
            "[C2 regression] the genuine 300px overflow must PERSIST across the partial relayout: \
             indicator={ind1}, overflowed={over1:?}, box={box1:?}"
        );
        assert!(
            (box1.size.width - 300.0).abs() <= TOLERANCE_PX,
            "[C2 regression] the declared 300px width must still be honored after the partial \
             relayout; got {box1:?}"
        );
    });
}
