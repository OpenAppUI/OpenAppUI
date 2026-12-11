//! **The axis-asymmetric pin of the transparent wrapper (sizing-ssot-02 →
//! w5-150): a wrapped child that fills ACROSS its parent's line but not along
//! it takes, behind a `dynamic`, exactly the box it takes bare — in a column
//! and in a row.**
//!
//! Why the asymmetric child: every other wrapper fixture's terminal child is
//! axis-SYMMETRIC (`test_box` fills neither axis, `container()` both), so a
//! wrapper that confused the parent's main axis with its cross axis would pass
//! them all. This child — a hug-family `row()` around a 60×40 leaf with a
//! declared `.fill_cross()` (`align_self: Stretch`, no definite height) —
//! fills across only, so each parent axis gives a different answer:
//!
//!  a. COLUMN parent: across is the width. Bare, the child stretches to the
//!     column's 200 and hugs its 40 height; the trailing sibling sits at
//!     y ≈ 40. Behind the wrapper: the same box, the sibling at the same y.
//!  b. ROW parent: across is the height. Bare and wrapped, the child hugs its
//!     60 width beside the 100-wide sibling.
//!
//! The wrapper takes its child's flex-item style (`FlexItem`, shadow.rs); it
//! does not map the child's fill intent onto its own main-axis grow.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the assertions.
#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{dynamic, Dimension, Runtime, Sizable, WidgetApp};
use openapp_widgets::{column, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy rounds to
/// whole pixels; far smaller than every signal here (the 500-vs-40/60 fills
/// and hugs).
const EPS: f32 = 1.0;

/// The first DIRECT child of `parent` whose `type_name()` is `"TestBox"` — the
/// declared sibling leaf (NOT the leaf nested inside the `Dynamic`'s built
/// `row()`, which is not a DIRECT child of `parent`).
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

/// The axis-ASYMMETRIC terminal child: a hug-family `row()` wrapping a 60×40
/// leaf, with a declared `.fill_cross()` (`align_self: Stretch`, no definite
/// height) — it fills across its parent's line, not along it.
fn asymmetric_child() -> impl openapp_widget::Widget {
    row().child(test_box(60.0, 40.0)).fill_cross()
}

/// The committed rects of `root`'s first child and of its trailing / leading
/// `TestBox` sibling, in a 200×600 column holding `child` then an 80×100 box.
fn in_a_column(wrapped: bool) -> (Rect, Rect) {
    on_main(move || {
        let app = WidgetApp::new(move || {
            let column = column()
                .width(Dimension::Px(200.0))
                .height(Dimension::Px(600.0));
            let column = if wrapped {
                column.child(dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
                    asymmetric_child()
                }))
            } else {
                column.child(asymmetric_child())
            };
            WidgetApp::root(column.child(test_box(80.0, 100.0)))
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
        let mut kids = Vec::new();
        rt.arena().get(root_id).expect("root").children(&mut kids);
        let first = *kids.first().expect("the column's first child");
        let trail_id = direct_testbox_child(rt, root_id).expect("trailing sibling TestBox");
        (bounds_of(rt, first), bounds_of(rt, trail_id))
    })
}

/// ARM A — COLUMN parent. Behind a `dynamic`, the asymmetric child's box is
/// the box it takes bare (the column's 200 wide, its own 40 high), and the
/// trailing sibling sits where it sits bare. RED under the retired
/// sizing-ssot-02 mapping: the wrapper filled the free 500 of the height.
#[test]
fn column_parent_wrapper_takes_the_asymmetric_childs_bare_box() {
    let (bare, bare_trail) = in_a_column(false);
    let (dyn_r, trail_r) = in_a_column(true);
    assert!(
        (bare.size.height - 40.0).abs() <= EPS && (bare.size.width - 200.0).abs() <= EPS,
        "precondition: bare, the `.fill_cross()` row stretches across the column (200) and hugs \
         its 40 height; got {bare:?}"
    );
    assert_eq!(
        (dyn_r, trail_r),
        (bare, bare_trail),
        "[w5-150] behind a `dynamic` in a column, the asymmetric child's wrapper took {dyn_r:?} \
         (trailing sibling {trail_r:?}); bare the child takes {bare:?} (sibling {bare_trail:?})"
    );
}

/// ARM B — ROW parent consumes `fills_width` (`.0`). The SAME `(false, true)`
/// child under a 600×200 row: the bare `dynamic` must HUG its 60px intrinsic
/// width (`.0` = false) beside the 100px leading sibling. The axis-swap mutant
/// (Row ⇒ `.1` = `fills_height` = true) makes the wrapper absorb the free
/// ≈ 500 ⇒ RED. Dual assert (60 + 100) keeps the uniform-collapse band-aid
/// immunity of the acceptance REDs.
#[test]
fn row_parent_consumes_fills_width() {
    let (dyn_r, sib_r) = on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                row()
                    .width(Dimension::Px(600.0))
                    .height(Dimension::Px(200.0))
                    .child(test_box(100.0, 40.0))
                    .child(dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
                        asymmetric_child()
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
        "amendment-1 axis mapping: a ROW parent must consume the child's \
         fills_WIDTH intent (tuple .0 = false — hug-family row), so the \
         wrapper HUGS its 60px intrinsic width. An axis-swap (Row -> .1 = \
         fills_height = true) absorbs the free ~500px instead. got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must keep its intrinsic 100px (uniform-collapse \
         band-aid immunity). got {}",
        sib_r.size.width,
    );
}
