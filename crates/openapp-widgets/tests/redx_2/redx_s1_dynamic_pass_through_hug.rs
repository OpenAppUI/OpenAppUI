//! **GREENED by sizing-ssot-02 (2026-08-06) — now a STANDING REGRESSION PIN:
//! transparent reactive wrappers HUG their built child (pass-through sizing),
//! they do NOT absorb the parent's free extent** (card S1 of the sizing-model
//! SSOT deficiency).
//!
//! **w5-150** — the mechanism named below (`resolve_pass_through_fill` and the
//! physical-axis grow mapping) is retired: a transparent wrapper now takes its
//! child's whole flex-item style (`FlexItem`, shadow.rs) and the child fills
//! it. The observable this file pins holds under it unchanged.
//!
//! Authored as an INTENTIONAL RED; flipped GREEN by the real production wiring
//! (`pass_through` discriminator at -01 + the reconciler child-intent resolver
//! `resolve_pass_through_fill` + the `C::FillContainer` physical-axis grow
//! mapping at -02). Assertions are byte-identical to the RED-era file.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `Dynamic<K>` (and the `ReactiveBranch` that `show`/`suspend`/`loadable` wrap
//! it around) contributes `TaffyStyleContribution::FillContainer`
//! (crates/openapp-widget/src/reactive.rs:543 for `Dynamic`, :3309 for
//! `ReactiveBranch`). PRE-02 the `C::FillContainer` reconciler arm
//! UNCONDITIONALLY stamped `flex_grow: 1.0` + `flex_shrink: 1.0` +
//! `align_self: Stretch`, so a TRANSPARENT reactive wrapper absorbed the
//! parent's free MAIN extent regardless of what its built child hugged — the
//! cadence-C3 defect (a content-height header ballooned ~390px until `.hug()`).
//!
//! S1's fix makes a transparent wrapper PASS THROUGH its built child's
//! per-PHYSICAL-axis intent: a `pass_through` discriminator on the
//! `FillContainer` contribution (layout.rs:494-532 variant; `MemoEq for
//! TaffyStyleContribution` at memo_eq_impls.rs:174-195 MUST compare the new
//! field), set `true` at exactly the Dynamic + ReactiveBranch emitter sites and
//! `false` at all 9 openapp-widgets FillContainer emitters (Container /
//! SelectableRow / Form / GroupBox / Sticky / Dialog / ContextMenu /
//! ReorderableColumn / InlineFilePicker keep their deliberate grow-1). The arm
//! resolves the built child's intent (`resolve_pass_through_fill`, recursing
//! through nested pass-through wrappers — `show`/`suspend` are
//! `Dynamic(ReactiveBranch(leaf))`) and maps it onto the wrapper's physical
//! axis (amendment 1: a Dynamic FillContainer is always an inner Row, so
//! fills-width ⇔ grow>0 in the wrapper-Row, fills-height ⇔ align_self≠Start);
//! cross `align_self: Stretch` is preserved (scroll-wrap / severance contracts).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  THE THREE ARMS (all read off the LIVE committed bounds sidecar
//!  `rt.bounds_for_test_support()`, EPS = 1.0 — Taffy rounds to whole pixels,
//!  far below every signal here)
//!
//!  a. ROW pass-through hug — a BARE `dynamic(-> test_box(60x40))` beside a
//!     `test_box(100x40)` in `row().width(600).height(200)` must commit
//!     width ≈ 60 (hugs its content, NO steal) AND the leading sibling must
//!     STILL read ≈ 100. The dual assert defeats a uniform-collapse band-aid: a
//!     band-aid that zeroes every child's width cannot satisfy BOTH the 60 and
//!     the 100. PRE-02 the dynamic committed ≈ 500 (grow-1 absorbs the free
//!     600-100=500) → RED at the width assert.
//!
//!  b. COLUMN pass-through hug (the cadence-C3 physical shape / amendment-1
//!     mapping) — a BARE `dynamic(-> test_box(60x40))` as the FIRST child of
//!     `column().width(200).height(600)`, followed by a `test_box(80x100)`
//!     trailing sibling, must commit height ≈ 40 (hugs) AND the trailing
//!     sibling's y-origin must sit directly below it (≈ 40). PRE-02 the wrapper
//!     absorbs the free 600-40-100 ≈ 460px → dynamic height ≈ 500, trailing
//!     sibling shoved to y ≈ 500 → RED.
//!
//!  c. NESTED `show` pass-through — `show(|| true, || test_box(60x40))` (which
//!     is `Dynamic<bool>(ReactiveBranch(test_box))`) in the ROW shape must ALSO
//!     hug width ≈ 60, exercising the `resolve_pass_through_fill` recursion
//!     through the nested Dynamic→ReactiveBranch host. PRE-02 it committed ≈ 500 →
//!     RED.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHY IT WAS RED (genuine downstream observable — AP#15 band-aid-immune)
//!
//! Each arm reads the PRODUCTION-committed rect out of the runtime bounds
//! sidecar (`rt.bounds_for_test_support()`) after a real `HeadlessHarness`
//! layout tick — never a return-value / trace / `NextWake` proxy. The gap was
//! the unconditional `flex_grow: 1.0` inside the `C::FillContainer` arm; until
//! sizing-ssot-02 made that arm physical-axis-aware for pass-through wrappers,
//! all three arms committed the stolen ≈ 500 extent and failed at the hug
//! assertion.
//!
//!  AP#18 revert-replay (executed + recorded at the -02 landing): reverting the
//!  consumption (or the resolver body) re-REDs this file (the wrapper
//!  re-absorbs the free extent); re-applying greens it.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  CO-EXISTENCE NOTE (declared re-bless, executed at -02 — NOT a weaken)
//!
//! This witness's ROW arm asserts a bare `dynamic` HUGS (width ≈ 60) — the
//! OPPOSITE of what `behav_dynamic_sizable_pin.rs` Arm A pinned pre-S1 (the
//! OLD ≈500 steal, its C1 regression guard). Arm A INVERTED at sizing-ssot-02
//! (per the deficiency doc §S1 "Re-bless: behav_dynamic_sizable_pin.rs Arm A
//! inverts"); both files now pin the SAME hug contract from two angles.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken / invert the assertions.
//!  This is the standing acceptance pin of the S1 pass-through contract.
//!  Registry: docs/build/sizing-ssot/INDEX.md.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{dynamic, show, Dimension, Runtime, Sizable, WidgetApp};
use openapp_widgets::{column, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy rounds to
/// whole pixels; far smaller than every signal here (the 500-vs-60 width steal,
/// the 460px column-height steal, the 100 sibling pin).
const EPS: f32 = 1.0;

/// The first DIRECT child of `parent` whose `type_name()` is `"TestBox"` — the
/// declared trailing/leading leaf sibling (NOT a leaf nested inside the
/// `Dynamic`, which is reached only by recursing into the wrapper).
fn direct_testbox_child(rt: &Runtime, parent: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(parent)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    drop(arena_ref);
    for k in kids {
        let a = rt.arena();
        let is_box = a
            .get(k)
            .map(|c| c.type_name() == "TestBox")
            .unwrap_or(false);
        drop(a);
        if is_box {
            return Some(k);
        }
    }
    None
}

/// Read a node's committed bounds rect from the runtime sidecar.
fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no bounds entry for id {}", id.raw().get()))
}

/// ARM A — ROW pass-through hug. A bare `dynamic(-> test_box(60x40))` beside a
/// `test_box(100x40)` in a 600×200 row must HUG its 60px content width (no
/// steal) while the leading sibling STILL reads 100px. Dual assert = band-aid
/// immunity: a uniform-collapse cannot satisfy both the 60 and the 100.
#[test]
fn row_pass_through_dynamic_hugs_width() {
    let (dyn_r, sib_r) = on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                row()
                    .width(Dimension::Px(600.0))
                    .height(Dimension::Px(200.0))
                    .child(test_box(100.0, 40.0))
                    .child(dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
                        test_box(60.0, 40.0)
                    })),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let dyn_id = {
            (rt).find(openapp_platform::query::Query::type_name("Dynamic").in_subtree(root_id))
                .first()
                .copied()
        }
        .expect("Dynamic node in arena");
        let sib_id = direct_testbox_child(rt, root_id).expect("leading sibling TestBox");
        (bounds_of(rt, dyn_id), bounds_of(rt, sib_id))
    });
    assert!(
        (dyn_r.size.width - 60.0).abs() <= EPS,
        "S1: a transparent `dynamic` wrapper must HUG its 60px built-child width \
         (pass-through), NOT absorb the free 500px. got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must keep its intrinsic 100px (band-aid immunity — a \
         uniform-collapse cannot satisfy both 60 and 100). got {}",
        sib_r.size.width,
    );
}

/// ARM B — COLUMN pass-through hug (cadence-C3 physical shape). A bare
/// `dynamic(-> test_box(60x40))` as the FIRST child of a 200×600 column,
/// followed by a `test_box(80x100)`, must HUG its 40px content HEIGHT and let
/// the trailing sibling sit directly below it (y ≈ 40). Dual assert = the
/// wrapper cannot both hug AND shove the sibling down.
#[test]
fn column_pass_through_dynamic_hugs_height() {
    let (dyn_r, trail_r) = on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    .width(Dimension::Px(200.0))
                    .height(Dimension::Px(600.0))
                    .child(dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
                        test_box(60.0, 40.0)
                    }))
                    .child(test_box(80.0, 100.0)),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let dyn_id = {
            (rt).find(openapp_platform::query::Query::type_name("Dynamic").in_subtree(root_id))
                .first()
                .copied()
        }
        .expect("Dynamic node in arena");
        let trail_id = direct_testbox_child(rt, root_id).expect("trailing sibling TestBox");
        (bounds_of(rt, dyn_id), bounds_of(rt, trail_id))
    });
    assert!(
        (dyn_r.size.height - 40.0).abs() <= EPS,
        "S1: a transparent `dynamic` wrapper in a COLUMN must HUG its 40px \
         built-child HEIGHT (pass-through), NOT absorb the free ~460px. got \
         height = {}",
        dyn_r.size.height,
    );
    assert!(
        (trail_r.origin.y - 40.0).abs() <= EPS,
        "trailing sibling must sit DIRECTLY BELOW the hugged wrapper (y ≈ 40), \
         not be shoved to y ≈ 500 by a grow-1 steal. got y = {}",
        trail_r.origin.y,
    );
    assert!(
        (trail_r.origin.y - (dyn_r.origin.y + dyn_r.size.height)).abs() <= EPS,
        "trailing sibling's y-origin must equal the wrapper's bottom edge \
         (origin.y {} + height {}); got trailing y = {}",
        dyn_r.origin.y,
        dyn_r.size.height,
        trail_r.origin.y,
    );
}

/// ARM C — NESTED `show` pass-through. `show(|| true, || test_box(60x40))` is
/// `Dynamic<bool>(ReactiveBranch(test_box))`; in the 600×200 row shape it must
/// ALSO hug width ≈ 60, exercising the `resolve_pass_through_fill` recursion
/// through the nested Dynamic→ReactiveBranch host.
#[test]
fn row_pass_through_show_hugs_width() {
    let (dyn_r, sib_r) = on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                row()
                    .width(Dimension::Px(600.0))
                    .height(Dimension::Px(200.0))
                    .child(test_box(100.0, 40.0))
                    .child(show(|| true, || test_box(60.0, 40.0))),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let dyn_id = {
            (rt).find(openapp_platform::query::Query::type_name("Dynamic").in_subtree(root_id))
                .first()
                .copied()
        }
        .expect("Dynamic (show) node in arena");
        let sib_id = direct_testbox_child(rt, root_id).expect("leading sibling TestBox");
        (bounds_of(rt, dyn_id), bounds_of(rt, sib_id))
    });
    assert!(
        (dyn_r.size.width - 60.0).abs() <= EPS,
        "S1: `show(..)` (nested Dynamic->ReactiveBranch) must HUG its 60px \
         built-child width through the pass-through recursion, NOT absorb the \
         free 500px. got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must keep its intrinsic 100px. got {}",
        sib_r.size.width,
    );
}
