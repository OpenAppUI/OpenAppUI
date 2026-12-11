//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ MenuBar / NotificationBanner are width-DEPENDENT measures — a       ║
//! ║ full-width strip must NOT displace fixed siblings, AND must still   ║
//! ║ span its container's full width.                                    ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! THE FOOTGUN these pin (the strip half of the `c.max`-fill displacement
//! class): `MenuBar::layout` and `NotificationBanner::layout` returned
//! `constraints.max.width` to span their container, with NO declared size
//! source. A raw `c.max.width` out of a hook-less leaf falls to the
//! reconciler's `no_hook_leaf_measure` arm, which freezes it as a RIGID
//! `Length × Length` min-content floor — so dropped into a Row the strip would
//! shove its fixed siblings off-screen (the ColumnView / Sonata class). "Just
//! don't put a strip in a Row" is a documented-contract footgun, not a fix.
//!
//! THE FIX (this witness): each strip now declares its size through the
//! first-class `measure_context` hook — the `Text`/`Breadcrumb` idiom, "as wide
//! as you offer, one strip tall". The reconciler measures min-content width as
//! `measure(openapp_widget::MeasureInput { width: Some(0), height: None }).size == 0` (`shadow.rs` `MinContent → Some(0.0)`), so the strip
//! can NEVER be a rigid min-content floor — it cannot displace a sibling in ANY
//! placement — while a full-width offer (Row main axis) or cross-axis `Stretch`
//! (the canonical top-of-Column placement) still fills it edge to edge.
//!
//! Two observables per strip, both SOLVED absolute rects from the production
//! `WidgetBounds` sidecar (`Runtime::bounds_for_test_support`):
//!   (A) ROW `[ test_box(80), strip, test_box(120) ]` — the right sibling stays
//!       within the viewport (pre-fix the rigid strip pushed it off-screen);
//!   (B) COLUMN `[ strip ]` — the strip fills the FULL viewport width (proving
//!       the measure did not regress the full-width span the raw `c.max.width`
//!       used to provide), while hugging its short fixed height.
//!
//! # AP#18 revert that re-REDs this
//!
//! Deleting either strip's `measure_context` drops it back to the no-hook-leaf
//! rigid `c.max.width` freeze → (A) the sibling is displaced off-screen. DO NOT
//! delete / `#[ignore]` / weaken the EPS, the fixtures, or the assertions.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_strip_measure_no_sibling_displace
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_widget::{Runtime, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{column, notification_banner, row, MenuBar, NotificationBanner};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const EPS: f32 = 0.5;
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};
const LEFT_W: f32 = 80.0;
const RIGHT_W: f32 = 120.0;
const BOX_H: f32 = 100.0;

fn collect_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        collect_preorder(arena, k, out);
    }
}

fn nodes_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> Vec<WidgetId> {
    let mut all = Vec::new();
    collect_preorder(arena, root, &mut all);
    all.into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect()
}

fn single_node_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> WidgetId {
    let matches = nodes_of_type(arena, root, type_name);
    assert_eq!(
        matches.len(),
        1,
        "strip witness — expected exactly one `{type_name}` node; found {n} \
         (precondition failure).",
        n = matches.len(),
    );
    matches[0]
}

fn rect_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "strip witness — node `{label}` (id {raw}) has NO entry in the \
             WidgetBounds sidecar after layout (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

/// (A) ROW placement: the strip must not displace its fixed siblings.
fn assert_strip_does_not_displace_in_row<W: Widget + 'static>(
    label: &'static str,
    type_name: &'static str,
    build_strip: fn() -> W,
) {
    on_main(move || {
        let mut h = {
            let __w606_mount_app = WidgetApp::new(move || {
                WidgetApp::root(
                    row()
                        .align(AlignItems::Start)
                        .child(test_box(LEFT_W, BOX_H))
                        .child(build_strip())
                        .child(test_box(RIGHT_W, BOX_H)),
                )
            });
            let __w606_mount_size = VIEW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rt = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime present");
        let root = rt.root().expect("root set");
        let (strip_id, box_ids) = {
            let arena = rt.arena();
            (
                single_node_of_type(&arena, root, type_name),
                nodes_of_type(&arena, root, "TestBox"),
            )
        };
        assert_eq!(
            box_ids.len(),
            2,
            "{label}: expected exactly 2 fixed TestBox siblings; found {n}.",
            n = box_ids.len(),
        );
        let strip = rect_of(rt, strip_id, label);
        let mut boxes: Vec<Rect> = box_ids.iter().map(|id| rect_of(rt, *id, "box")).collect();
        boxes.sort_by(|a, b| a.origin.x.partial_cmp(&b.origin.x).expect("finite origins"));
        let (left, right) = (boxes[0], boxes[1]);

        assert!(
            (left.size.width - LEFT_W).abs() <= EPS && (right.size.width - RIGHT_W).abs() <= EPS,
            "{label}: both fixed siblings must keep their widths ({LEFT_W}/{RIGHT_W}); \
             got left {lw}, right {rw}.",
            lw = left.size.width,
            rw = right.size.width,
        );
        // THE anti-displacement pin: the right sibling stays within the viewport.
        // Pre-fix the rigid c.max.width strip pushed it to right edge ~800.
        let right_edge = right.origin.x + right.size.width;
        assert!(
            right_edge <= VIEW.width + EPS,
            "{label}: the RIGHT fixed sibling must stay WITHIN the {vw}-px viewport \
             (right edge ≤ {vw}); got right edge {right_edge}. A value ~800 means the \
             strip froze c.max.width as a rigid min-content floor and displaced the \
             sibling off-screen. right = {right:?}",
            vw = VIEW.width,
        );
        // The strip itself also stays on the line (it hugs its content width in a
        // Row — grow 0 — rather than over-subscribing).
        let strip_edge = strip.origin.x + strip.size.width;
        assert!(
            strip_edge <= VIEW.width + EPS,
            "{label}: the strip must not over-subscribe the Row (right edge ≤ {vw}); \
             got {strip_edge}. strip = {strip:?}",
            vw = VIEW.width,
        );
    });
}

/// (B) COLUMN placement: the strip must still fill the FULL container width
/// (the span the raw `c.max.width` used to provide, now via cross-axis
/// `Stretch`) while hugging its short fixed height.
fn assert_strip_fills_width_in_column<W: Widget + 'static>(
    label: &'static str,
    type_name: &'static str,
    build_strip: fn() -> W,
) {
    on_main(move || {
        // Bare `column()` — its default `align_items` is `Stretch`
        // (sizing-ssot-31), the idiomatic full-width strip placement.
        let mut h = {
            let __w606_mount_app =
                WidgetApp::new(move || WidgetApp::root(column().child(build_strip())));
            let __w606_mount_size = VIEW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rt = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime present");
        let root = rt.root().expect("root set");
        let strip_id = {
            let arena = rt.arena();
            single_node_of_type(&arena, root, type_name)
        };
        let strip = rect_of(rt, strip_id, label);

        assert!(
            (strip.size.width - VIEW.width).abs() <= EPS,
            "{label}: a strip in a Column must FILL the full viewport width \
             ({vw}) via cross-axis Stretch — NOT hug to its content width. A \
             value well below {vw} means the measure regressed the full-width \
             span. strip = {strip:?}",
            vw = VIEW.width,
        );
        assert!(
            strip.size.height > EPS && strip.size.height + EPS < VIEW.height,
            "{label}: the strip must HUG its short fixed height (0 < h < {vh}), \
             NOT grow to fill the column's main axis. got h {h}. strip = {strip:?}",
            vh = VIEW.height,
            h = strip.size.height,
        );
    });
}

// ── MenuBar ──────────────────────────────────────────────────────────────

#[test]
fn menu_bar_in_row_does_not_displace_fixed_siblings() {
    assert_strip_does_not_displace_in_row("MenuBar", "MenuBar", MenuBar::auto);
}

#[test]
fn menu_bar_fills_full_width_in_column() {
    assert_strip_fills_width_in_column("MenuBar", "MenuBar", MenuBar::auto);
}

// ── NotificationBanner ───────────────────────────────────────────────────

fn a_banner() -> NotificationBanner {
    notification_banner("Heads up — a background update finished")
}

#[test]
fn notification_banner_in_row_does_not_displace_fixed_siblings() {
    assert_strip_does_not_displace_in_row("NotificationBanner", "NotificationBanner", a_banner);
}

#[test]
fn notification_banner_fills_full_width_in_column() {
    assert_strip_fills_width_in_column("NotificationBanner", "NotificationBanner", a_banner);
}
