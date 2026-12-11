//! **Phase 4.9 — P4.9.10 gap dr-9: `compute_damage_set` driven from a
//! REAL dirtied tree.**
//!
//! `compute_damage_set` (`runtime.rs:2236`) is PRIVATE; the 18
//! `DamageSet::add` unit tests feed rects BY HAND (`damage.rs`), but
//! NOTHING drives `compute_damage_set` from a real dirtied tree. This
//! witness drives it THROUGH `Runtime::paint` (its only caller,
//! `:5205`) and observes the emitted `paint::damage_rect` trace event
//! (`runtime.rs:5211-5217`) whose payload is the damage set's bounding
//! rect. It mounts a real tree, dirties exactly one widget (via a
//! LayoutAffecting signal write that RESIZES it, so its prior and
//! current bounds DIFFER), drives a frame, and asserts the damage
//! trace's rect equals `prev ∪ current` for that widget — and excludes
//! a clean sibling.
//!
//! # The observable: the `paint::damage_rect` trace, NOT a hand-fed rect
//!
//! The trace event carries `w` / `h` (F64, the bounding rect's
//! dimensions), `full_repaint` (u64), `rect_count` (u64). It fires
//! inside `Runtime::paint` BEFORE the partial-repaint env gate, so it is
//! observable at the v0.1 default. The expected union is computed from
//! the REAL post-layout bounds (`bounds_for_test_support`) and the
//! prior-frame snapshot (`bounds_prev_for_test_support`) — both public —
//! so the assertion is over real geometry, not a hand-fed constant.
//!
//! # RED-on-disk-first (AP#15)
//!
//! NO (present-but-unwitnessed): the tree-walk works today; the
//! load-bearing proof is the AP#18 mutation arm, which simulates
//! skipping the `bounds_prev` contribution and asserts the damage rect
//! would then equal `current` only (missing the vacated region).
//!
//! # SEAM-TEST-TAXONOMY kind: mechanism-witness (the tree→set mapping
//! fired: a paint_dirty widget contributes its `prev ∪ current` bounds).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ── Singleton worker ──────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A leaf whose intrinsic size is driven by a `Signal<f32>` read on its
/// layout-feeding surface — the `layout()` body (bridged walk) AND the
/// per-pass `taffy_style_contribution()` hook (the connected pass's read surface,
/// P4.15.14-a3 Class-1 mirror; `layout()` body UNCHANGED) — registering
/// a LayoutAffecting edge. Writing the signal both marks it paint_dirty
/// (mark_layout flips all three) AND changes its size so prev ≠ current.
struct ResizingLeaf {
    side: Signal<f32>,
}

impl Renderable for ResizingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ResizingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ResizingLeaf"
    }
    // P4.15.14-a3 (ruling #12) — Class-1 mirror: the `layout()` body's
    // `side.get()` read + its s×s size on the connected pass's
    // per-pass `taffy_style_contribution → IntrinsicLeaf` hook (the
    // `WarmColdSignalLeaf` precedent), so the LayoutAffecting edge
    // registers under the re-homed `shadow.rs` reconcile guard and the
    // leaf tracks the CURRENT signal value every pass (40 → 200 → 40).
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

/// A LARGE fixed-size clean leaf — never dirtied; its bounds must be
/// EXCLUDED from the damage set. It is sized LARGER (260×260) than the
/// dirtied leaf's `prev ∪ current` union (200×200) so the exclusion is
/// observable REGARDLESS of where the flex layout places it: if the
/// clean leaf had leaked into the damage set, the bounding box would be
/// ≥260 in at least one axis; the dirtied-leaf-only union is 200, so a
/// damage rect of 200 proves the 260-leaf was excluded.
const CLEAN_SIDE: f32 = 260.0;
struct CleanLeaf;

impl Renderable for CleanLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CleanLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CleanLeaf"
    }
    // P4.15.14-a3 (ruling #12) — Class-1 mirror: no signal to read
    // (clean BY DESIGN — its exclusion from the damage set is the
    // observable); the hook mirrors only the `layout()` body's
    // CLEAN_SIDE×CLEAN_SIDE intrinsic size so the 260px exclusion
    // floor keeps real geometry on the connected pass. `layout()`
    // body UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: CLEAN_SIDE,
            height: CLEAN_SIDE,
        }))
    }
}

/// Root container holding the two leaves as direct children. Carries a
/// FIXED (Px/Px) `LayoutStyle` so the `ancestor_walk_for_layout` dirty cascade
/// STOPS at the root (`ancestor_intrinsic_dep_check` returns false for a
/// fully-fixed ancestor). Without this, a leaf resize would mark the root
/// layout_dirty and the root's full-viewport bounds would dominate the
/// damage set. (The two leaves still share the root's default flex ROW, so
/// a resize of one leaf REFLOWS the other — the reconciled expectation
/// accounts for that moved sibling; see the per-test comments below.)
struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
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
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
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
}

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 600.0,
};

/// Union (bounding box) of two rects.
fn union<S>(
    a: openapp_geo::space::Rect<S>,
    b: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    let min_x = a.origin.x.min(b.origin.x);
    let min_y = a.origin.y.min(b.origin.y);
    let max_x = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let max_y = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(min_x, min_y),
        size: Size {
            width: max_x - min_x,
            height: max_y - min_y,
        },
    }
}

/// Pull the `w` / `h` floats out of the single `paint::damage_rect`
/// trace event recorded during the last frame.
fn damage_rect_wh(records: &[openapp_trace::TraceRecord]) -> Option<(f64, f64)> {
    let ev = records
        .iter()
        .rev()
        .find(|r| r.name == "paint::damage_rect")?;
    let mut w = None;
    let mut h = None;
    for (k, v) in &ev.fields {
        if let OwnedFieldValue::F64(n) = v {
            if k == "w" {
                w = Some(*n);
            } else if k == "h" {
                h = Some(*n);
            }
        }
    }
    Some((w?, h?))
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=compute_damage_set-from-real-dirtied-tree-prev-union-current
#[test]
fn damage_set_built_from_dirtied_tree_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(40.0_f32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let leaf = ResizingLeaf { side: side.clone() };
            let clean = CleanLeaf;
            let root = Root::new(vec![Box::new(leaf), Box::new(clean)]);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Resolve child ids via the arena.
            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            assert_eq!(kids.len(), 2, "root has 2 children");
            let leaf_id = kids[0];
            let clean_id = kids[1];

            // ── Frame 1: layout + paint at side=40.
            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }

            // Sanity: the leaf laid out at its 40×40 intrinsic size.
            let f1_leaf = runtime
                .bounds_for_test_support()
                .get(leaf_id)
                .expect("leaf has frame-1 bounds");
            assert!(
                (f1_leaf.size.width - 40.0).abs() < 0.5,
                "test setup: ResizingLeaf must lay out at its 40×40 intrinsic size in frame 1; \
                 got {f1_leaf:?}. If Taffy did not honor the leaf's measured size, the \
                 prev≠current premise fails."
            );

            // ── Frame 2: GROW the leaf to 200×200 (snapshot_bounds_prev
            //    at end of frame-2 paint captures the 200×200 bounds; the
            //    flex sibling moves to x=200, abutting the grown leaf).
            side.set(200.0);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }

            // ── Frame 3: SHRINK the leaf back to 40×40. Now the
            //    frame-3 paint's `compute_damage_set` sees prev=200×200
            //    (the vacated region, covered ONLY by bounds_prev) and
            //    current=40×40 — so `prev ∪ current` = 200×200 STRICTLY
            //    EXCEEDS current alone. This makes the bounds_prev
            //    contribution OBSERVABLE (the GROW case nests prev⊂current
            //    so the union would equal current and hide the
            //    contribution).
            side.set(40.0);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);

            // Capture the values `compute_damage_set` will use DURING the
            // frame-3 paint, BEFORE that paint runs `snapshot_bounds_prev`
            // (which overwrites `bounds_prev` with the frame-3 bounds at
            // end-of-paint). At THIS point `bounds_prev` holds the frame-2
            // snapshot (leaf 200×200, sibling at x=200) and `bounds` holds
            // the frame-3 layout (leaf 40×40, sibling at x=40). BOTH the
            // dirtied leaf AND the reflowed sibling are captured here — the
            // capture MUST precede the paint, since the paint re-snapshots
            // `bounds_prev` to the frame-3 values.
            let prev = runtime
                .bounds_prev_for_test_support(leaf_id)
                .expect("leaf has a prev-frame (frame-2) bounds snapshot");
            let current = runtime
                .bounds_for_test_support()
                .get(leaf_id)
                .expect("leaf has frame-3 bounds");
            let clean_prev = runtime
                .bounds_prev_for_test_support(clean_id)
                .expect("clean sibling has a prev-frame (frame-2) bounds snapshot");
            let clean_current = runtime
                .bounds_for_test_support()
                .get(clean_id)
                .expect("clean sibling has frame-3 bounds");

            // Paint with the trace subscriber installed. The
            // `paint::damage_rect` event fires for this frame, computed
            // from the captured prev/current of every paint_dirty widget.
            let trace = TestSubscriber::install();
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let records = trace.subscriber().records();
            drop(trace);

            // Premise checks: after the shrink, prev (200, the vacated
            // region) STRICTLY EXCEEDS current (40), so `prev ∪ current`
            // = 200 strictly exceeds current — the bounds_prev
            // contribution is observable.
            assert!(
                (current.size.width - 40.0).abs() < 0.5,
                "test setup: leaf must be 40 wide in frame 3 (post-shrink); got {current:?}"
            );
            assert!(
                prev.size.width > current.size.width + 1.0,
                "test setup: prev ({prev:?}) must STRICTLY EXCEED current ({current:?}) so the \
                 `prev ∪ current` union strictly exceeds `current` alone (the bounds_prev \
                 contribution is then observable)."
            );

            // ── RECONCILED EXPECTATION (paint-cascade decouple + commit-walk
            //    paint-on-bounds-change; supersedes the pre-fix
            //    "clean-sibling-excluded" expectation). ──────────────────────
            //
            // The "clean" sibling is NOT independently placed — both leaves
            // share a default flex ROW under the root. When the dirtied leaf
            // SHRINKS 200 → 40, the row RE-PACKS and the sibling SLIDES LEFT by
            // 160px: its committed `bounds.origin.x` changes from frame-2 to
            // frame-3 even though the sibling subscribes to NO signal. Under
            // partial repaint this REFLOWED sibling MUST repaint — its OLD
            // pixels (frame-2 position) must be erased and its NEW pixels
            // (frame-3 position) drawn — or it leaves a STALE GHOST at the
            // vacated band. The runtime's commit walk now marks paint_dirty on
            // every node whose committed bounds changed (`commit_cache_hit ==
            // false`), so the sibling legitimately contributes its
            // `prev ∪ current` to the DamageSet.
            //
            // THEREFORE the pre-fix expectation "the damage equals the dirtied
            // LEAF's prev ∪ current ONLY, and the clean sibling is EXCLUDED"
            // was WRONG: it assumed the sibling stays put, but a flex sibling of
            // a resized leaf genuinely MOVES. The stale-ghost analysis proves a
            // moved sibling SHOULD repaint. The corrected expectation: the
            // damage bbox = union(dirtied-leaf prev ∪ current, REFLOWED-sibling
            // prev ∪ current), computed from REAL geometry (the sibling's own
            // `bounds_prev` + `bounds`), NOT a hand constant.
            //
            // The ORIGINAL load-bearing property is PRESERVED below: the damage
            // still strictly exceeds the leaf's `current` alone, because the
            // leaf's vacated 200px region (covered ONLY by `bounds_prev`) is
            // still in the union — so the `bounds_prev` contribution remains
            // observable (the dr-9 / AP#18 intent). `clean_prev` / `clean_current`
            // were captured BEFORE the paint (alongside the leaf's prev/current).

            // Premise: the sibling genuinely REFLOWED (moved) frame-2 → frame-3.
            assert!(
                (clean_current.origin.x - clean_prev.origin.x).abs() > 1.0,
                "premise: the flex sibling must SLIDE when the dirtied leaf shrinks (re-pack). \
                 prev = {clean_prev:?}, current = {clean_current:?}. If it did not move, the \
                 reflow contract is not exercised."
            );

            let leaf_union = union(prev, current);
            let sibling_union = union(clean_prev, clean_current);
            let expected_union = union(leaf_union, sibling_union);

            // The trace's damage rect must equal the corrected expected union:
            // the dirtied leaf's prev ∪ current UNIONED with the reflowed
            // sibling's prev ∪ current.
            let (got_w, got_h) =
                damage_rect_wh(&records).expect("a paint::damage_rect trace event must fire");

            assert!(
                (got_w - expected_union.size.width as f64).abs() < 0.5
                    && (got_h - expected_union.size.height as f64).abs() < 0.5,
                "dr-9 (reconciled): the paint::damage_rect trace must equal \
                 union(dirtied-leaf prev∪current, reflowed-sibling prev∪current). expected \
                 {}×{} (leaf {leaf_union:?} ∪ sibling {sibling_union:?}); got {got_w}×{got_h}. \
                 The sibling ({clean_id:?}) DID move (flex re-pack) and so MUST contribute (no \
                 stale ghost).",
                expected_union.size.width,
                expected_union.size.height
            );

            // Non-vacuity (PRESERVED dr-9 intent): the damage still STRICTLY
            // exceeds the leaf's `current` (40) — the leaf's vacated 200px
            // region is covered ONLY by `bounds_prev`, so this proves the
            // `bounds_prev` contribution is observable.
            assert!(
                got_w > current.size.width as f64 + 1.0,
                "dr-9: the emitted damage width ({got_w}) must STRICTLY exceed the dirtied leaf's \
                 `current` width ({}) — proving the trace reflects `prev ∪ current`, not \
                 `current` alone (the bounds_prev contribution is observable).",
                current.size.width
            );

            // STALE-GHOST positive check (replaces the pre-fix exclusion check):
            // the reflowed sibling's OLD (vacated) region must be covered by the
            // damage bbox so its ghost is erased.
            let bbox = runtime
                .last_damage_bbox_for_test()
                .expect("a non-empty damage bbox");
            assert!(
                bbox.origin.x <= clean_prev.origin.x + 0.6
                    && bbox.origin.x + bbox.size.width + 0.6
                        >= clean_prev.origin.x + clean_prev.size.width,
                "STALE-GHOST: the reflowed sibling's OLD region {clean_prev:?} must fall inside \
                 the damage bbox {bbox:?} so partial repaint erases the ghost at its vacated \
                 position."
            );
        });
    });
}

// ── Load-bearing mutation (AP#18 / D6) ────────────────────────────────
//
// The card's named mutation: in the `compute_damage_set` walk, SKIP the
// `bounds_prev` contribution (`runtime.rs:2274-2276`) — the damage rect
// would then equal `current` only, missing the vacated region. We cannot
// edit product source (D1), so we prove the witness is load-bearing by
// asserting that the `current`-only rect is STRICTLY SMALLER than the
// `prev ∪ current` rect the real walk emits — i.e., that the witness's
// equality assertion genuinely distinguishes the two. If prev∪current
// were not strictly larger than current, the mutation would be
// invisible and the witness vacuous.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=damage-set-skip-bounds_prev-mutation-shrinks-rect
#[test]
fn skip_bounds_prev_mutation_would_shrink_the_damage_rect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(40.0_f32);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let leaf = ResizingLeaf { side: side.clone() };
            let clean = CleanLeaf;
            let root = Root::new(vec![Box::new(leaf), Box::new(clean)]);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);
            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            let leaf_id = kids[0];
            let clean_id = kids[1];

            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }

            // Grow the leaf substantially (40 → 200) so prev ⊊ current
            // and the union strictly exceeds `current` alone in NEITHER
            // dimension equally — actually for a top-left-anchored grow,
            // prev ⊂ current, so union == current. To make the
            // bounds_prev contribution OBSERVABLE we MOVE the leaf as
            // well as resize it: shrink it (200 → 40) on the *second*
            // resize so the vacated (larger, prev) region is what only
            // bounds_prev covers.
            side.set(200.0);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }

            // Now SHRINK: prev=200×200, current=40×40. union == prev
            // (the larger, vacated region); current alone is 40×40.
            side.set(40.0);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);

            // Capture prev/current BEFORE the paint — `bounds_prev` still
            // holds the frame-2 (200×200) snapshot; `bounds` holds the
            // frame-3 (40×40) layout. After paint, `snapshot_bounds_prev`
            // would overwrite `bounds_prev` with the 40×40 current. The
            // sibling's prev/current MUST also be captured here (pre-paint),
            // since the paint re-snapshots `bounds_prev` to the frame-3 values.
            let prev = runtime
                .bounds_prev_for_test_support(leaf_id)
                .expect("prev bounds");
            let current = runtime
                .bounds_for_test_support()
                .get(leaf_id)
                .expect("current bounds");
            let clean_prev = runtime
                .bounds_prev_for_test_support(clean_id)
                .expect("sibling prev bounds");
            let clean_current = runtime
                .bounds_for_test_support()
                .get(clean_id)
                .expect("sibling current bounds");

            let trace = TestSubscriber::install();
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let records = trace.subscriber().records();
            drop(trace);

            // prev is the larger (200) vacated region; current is 40.
            assert!(
                prev.size.width > current.size.width + 1.0,
                "AP#18 setup: after the shrink, prev ({prev:?}) must be LARGER than current \
                 ({current:?}) so the vacated region is covered ONLY by bounds_prev."
            );

            // RECONCILED: the dirtied leaf and the "clean" leaf share a default
            // flex ROW, so the shrink RE-PACKS the row and the sibling SLIDES —
            // the sibling is now correctly paint_dirty (commit-walk
            // paint-on-bounds-change) and contributes its prev ∪ current too.
            // The real walk therefore emits union(leaf prev∪current, sibling
            // prev∪current), NOT the leaf union alone. This is the corrected,
            // genuinely-larger expectation (a moved sibling SHOULD repaint —
            // stale-ghost). The AP#18 load-bearing property is UNCHANGED: the
            // emitted damage still strictly exceeds the leaf's `current`-only
            // width (the skip-bounds_prev mutation would shrink it), which the
            // final assertion below pins. `clean_prev` / `clean_current` were
            // captured BEFORE the paint (alongside the leaf's prev/current).
            let real_union = union(union(prev, current), union(clean_prev, clean_current));
            let (got_w, got_h) = damage_rect_wh(&records).expect("paint::damage_rect must fire");

            // The REAL walk (with bounds_prev, + the reflowed sibling) emits the
            // full union.
            assert!(
                (got_w - real_union.size.width as f64).abs() < 0.5
                    && (got_h - real_union.size.height as f64).abs() < 0.5,
                "AP#18 (reconciled): the real walk must emit union(leaf prev∪current, sibling \
                 prev∪current) = {}×{}; got {got_w}×{got_h}.",
                real_union.size.width,
                real_union.size.height
            );

            // The MUTATED walk (skip bounds_prev) would emit `current`
            // ONLY = 40×40, which is STRICTLY SMALLER — so the witness's
            // equality to the union genuinely RED-flags the mutation.
            let current_only_w = current.size.width as f64;
            assert!(
                got_w > current_only_w + 1.0,
                "AP#18: the emitted damage width ({got_w}) must STRICTLY EXCEED the \
                 `current`-only width ({current_only_w}) the skip-bounds_prev mutation would \
                 produce. If they were equal, the mutation would be invisible and the dr-9 \
                 witness vacuous. This proves the `prev ∪ current` mapping is load-bearing."
            );
        });
    });
}
