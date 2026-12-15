//! BEHAVIORAL witness for the `Container::align(Alignment)` ergonomic
//! amendment — anchor a `Container`'s single child within its content box.
//!
//! The band-aid-immune downstream observable is the child's COMMITTED absolute
//! `Rect`, read back from the runtime's `bounds_for_test_support()` sidecar
//! AFTER the genuine production connected solve (`Runtime::layout` →
//! `ShadowTree::solve` → the `FillContainer` `Row`-flex `justify_content` /
//! `align_items` conversion → committed `WidgetBounds`) — the very rects the
//! runtime PAINTS from and hit-tests against. NOT a return value, NOT a config
//! getter, NOT source text, NOT a trace proxy. One case is cross-checked with a
//! REAL pixel readback through `HeadlessHarness` (the child's painted ink
//! centroid) so the observable is doubly downstream of the layout solve.
//!
//! # Fixture
//!
//! A definite `container().width(Px(120)).height(Px(80))` (mounted as the
//! `Runtime` root; the W1b definite-size overlay is the LAST writer of
//! `style.size`, so a definite-sized root FILL solves to its declared box, NOT
//! the viewport — `seam_p66_definite_size_real_geometry`). Its single child is
//! a FIXED-size 20×20 `FixedLeaf` (an `IntrinsicLeaf` contribution — it does
//! NOT grow-fill / cross-stretch like a nested `Container` would, so the
//! parent FILL's `justify_content` / `align_items` genuinely DISPLACE it within
//! the 120×80 − 20×20 = 100×60 slack). With the box exceeding the child on both
//! axes, the alignment anchor is observable as the child's origin:
//!   - `TopLeft`   (default) → origin (  0,  0)
//!   - `Center`             → origin ( 50, 30)   ((120−20)/2, (80−20)/2)
//!   - `TopCenter`          → origin ( 50,  0)   (h-centered, v-top)
//!   - `CenterLeft`         → origin (  0, 30)   (h-left, v-centered)
//!
//! # Why band-aid-immune / RED-at-base TWO ways
//!
//! - **(a) source-presence (AP#15).** With the amendment fully reverted there
//!   is no `Container::align` method, so this file FAILS TO COMPILE — the
//!   genuine signal the feature does not exist.
//! - **(b) mapping-forced-Start.** Keep the `.align()` builder but revert only
//!   the reconciler mapping (force the `FillContainer` arm back to
//!   `align_items: Start, justify_content: Start`) → every child pins to (0,0)
//!   regardless of the requested alignment → `center_*`, `top_center`, and
//!   `center_left` all re-RED on the committed origin (only `default_*`, which
//!   expects (0,0), stays green — the non-breaking pin).
//!
//! The `TopCenter` (50,0) vs `CenterLeft` (0,30) pair is the SWAP GUARD: a
//! reconciler that fed the horizontal anchor to `align_items` and the vertical
//! to `justify_content` (transposed axes) would place `TopCenter` at (0,50)…
//! (clamped) and `CenterLeft` at (30,0), failing both.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_container_align
//! ```

#![forbid(unsafe_code)]
use std::num::NonZeroU64;

use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget, WidgetApp};
use openapp_widgets::container;

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
//    single-worker serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ───────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf — the aligned container's single child. Declares
//    its intrinsic size as `IntrinsicLeaf` (so it solves at its own 20×20 size
//    and is DISPLACED by the parent FILL's align/justify, rather than
//    grow-filling / cross-stretching like a nested Container). Paints a single
//    solid `fill_rect` body in a distinct color for the pixel cross-check. ─────

const CHILD_W: f32 = 20.0;
const CHILD_H: f32 = 20.0;
/// Opaque green — distinct from the transparent-default outer container and the
/// window-clear background, so the child's painted ink is unambiguous.
const CHILD_FILL: u32 = 0x00_C0_40_FF;

struct FixedLeaf;
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(CHILD_FILL)));
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: CHILD_W,
            height: CHILD_H,
        }))
    }
}

// ── Fixture geometry. The outer container box (definite) STRICTLY exceeds the
//    child on both axes, so there is slack to align into. ─────────────────────
const BOX_W: f32 = 120.0;
const BOX_H: f32 = 80.0;
const VIEW: Size = Size {
    width: 300.0,
    height: 200.0,
};
/// Expected child origin under `Center`: the box/child slack, halved.
const CENTER_X: f32 = (BOX_W - CHILD_W) / 2.0; // 50
const CENTER_Y: f32 = (BOX_H - CHILD_H) / 2.0; // 30
/// Every fixture value is even-integral (taffy rounding is disabled on the
/// shadow tree AND these values are exact under the whole-pixel path), so a
/// 0.5 px window admits no real regression: a dropped/forced-Start mapping
/// diverges by 30–50 px on these fixtures.
const EPS: f32 = 0.5;

/// Build the aligned outer container as the connected-tree ROOT, drive it
/// through the production `Runtime::layout` path under a viewport larger than
/// the box, and read back the SINGLE child's committed absolute rect from the
/// runtime's `WidgetBounds` sidecar (the rects paint + hit-test read).
///
/// `align: None` mounts the container WITHOUT calling `.align()` (the
/// non-breaking default). `Some(a)` opts into anchor `a`.
fn child_rect_for(
    align: Option<Alignment>,
    seed: u64,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut outer = container()
            .width(Dimension::Px(BOX_W))
            .height(Dimension::Px(BOX_H));
        if let Some(a) = align {
            outer = outer.align(a);
        }
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(seed).expect("non-zero window seed"),
        ));
        let outer = rt.scope_run(|| outer.body(FixedLeaf));

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(outer));
        rt.set_root(root_id);
        rt.layout(VIEW);

        // The outer container's single registered child.
        let mut child_ids: Vec<WidgetId> = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("outer container root present in arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            1,
            "the aligned container must register exactly ONE child, got {}",
            child_ids.len()
        );

        rt.bounds_for_test_support()
            .get(child_ids[0])
            .expect("the child must have a committed bounds entry after Runtime::layout")
    })
}

// ── (2) DEFAULT (no `.align()`) → TOP-LEFT — the NON-BREAKING pin. ────────────

#[test]
fn container_default_align_is_top_left() {
    let rect = on_main(|| child_rect_for(None, 0xA1_00_01));
    assert!(
        rect.origin.x.abs() <= EPS && rect.origin.y.abs() <= EPS,
        "DEFAULT (no .align()): the child must anchor at the box TOP-LEFT (0, 0) — \
         the pre-amendment Start/Start behavior. A non-(0,0) origin means the \
         default FillContainer anchor was NOT preserved (BREAKING change). \
         child rect = {rect:?}"
    );
    // Sanity: the intrinsic child kept its 20×20 size (was not stretched).
    assert!(
        (rect.size.width - CHILD_W).abs() <= EPS && (rect.size.height - CHILD_H).abs() <= EPS,
        "DEFAULT: the intrinsic child must keep its {CHILD_W}×{CHILD_H} size (not \
         grow-fill), got {sz:?}",
        sz = rect.size
    );
}

// ── (1) CENTER centers the child HORIZONTALLY + VERTICALLY. ──────────────────

#[test]
fn container_align_center_centers_child_h_and_v() {
    let rect = on_main(|| child_rect_for(Some(Alignment::Center), 0xA1_00_02));
    assert!(
        (rect.origin.x - CENTER_X).abs() <= EPS,
        "align(Center): the child must be HORIZONTALLY centered — origin.x must be \
         {CENTER_X} (=(box {BOX_W} − child {CHILD_W})/2), got {x}. A value of ~0 means \
         the reconciler still forces justify_content: Start (mapping not threaded). \
         child rect = {rect:?}",
        x = rect.origin.x
    );
    assert!(
        (rect.origin.y - CENTER_Y).abs() <= EPS,
        "align(Center): the child must be VERTICALLY centered — origin.y must be \
         {CENTER_Y} (=(box {BOX_H} − child {CHILD_H})/2), got {y}. A value of ~0 means \
         the reconciler still forces align_items: Start. child rect = {rect:?}",
        y = rect.origin.y
    );
}

// ── (3) PER-AXIS — TopCenter (h-center, v-top) + CenterLeft (h-left, v-center):
//        the SWAP GUARD (ax→horizontal/justify, ay→vertical/align). ────────────

#[test]
fn container_align_top_center_is_h_center_v_top() {
    let rect = on_main(|| child_rect_for(Some(Alignment::TopCenter), 0xA1_00_03));
    // Horizontal: centered.
    assert!(
        (rect.origin.x - CENTER_X).abs() <= EPS,
        "align(TopCenter): origin.x must be h-centered at {CENTER_X}, got {x}. \
         If this is ~0, the horizontal anchor (ax) was not routed to \
         justify_content; if it is the VERTICAL center it was routed to the WRONG \
         axis (align/justify swapped). child rect = {rect:?}",
        x = rect.origin.x
    );
    // Vertical: top.
    assert!(
        rect.origin.y.abs() <= EPS,
        "align(TopCenter): origin.y must be v-TOP at 0, got {y}. A centered y means \
         the vertical anchor (ay) is wrong or the axes are swapped. child rect = {rect:?}",
        y = rect.origin.y
    );
}

#[test]
fn container_align_center_left_is_h_left_v_center() {
    let rect = on_main(|| child_rect_for(Some(Alignment::CenterLeft), 0xA1_00_04));
    // Horizontal: left.
    assert!(
        rect.origin.x.abs() <= EPS,
        "align(CenterLeft): origin.x must be h-LEFT at 0, got {x}. A centered x means \
         the horizontal anchor (ax) is wrong or the axes are swapped. child rect = {rect:?}",
        x = rect.origin.x
    );
    // Vertical: centered.
    assert!(
        (rect.origin.y - CENTER_Y).abs() <= EPS,
        "align(CenterLeft): origin.y must be v-centered at {CENTER_Y}, got {y}. \
         If this is ~0, the vertical anchor (ay) was not routed to align_items; if \
         it is the HORIZONTAL center the axes are swapped. child rect = {rect:?}",
        y = rect.origin.y
    );
}

// ── (P7.1 boundary-root) `.align()` SURVIVES on a LayoutBoundary container. ──
//    A definite `Px × Px` boundary with a composition-simple interior engages
//    the T4-b separate-root split (the interior solves on a DETACHED inner
//    root). The under-enumerated-consumer trap: the split re-derives the inner
//    root's style via `boundary_inner_root_style`, which must copy the
//    boundary's `align_items` / `justify_content` verbatim — else `.align()` is
//    silently dropped on the split path. Non-root (wrapped in a `column` so the
//    boundary is a non-root, split-eligible node).

#[test]
fn container_align_survives_on_layout_boundary() {
    use openapp_widgets::column;
    let rect = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(
                NonZeroU64::new(0xA1_00_05).expect("non-zero window seed"),
            ));
            let boundary = rt.scope_run(|| {
                container()
                    .width(Dimension::Px(BOX_W))
                    .height(Dimension::Px(BOX_H))
                    .align(Alignment::Center)
                    .layout_boundary()
                    .body(FixedLeaf)
            });
            let root = rt.scope_run(|| column().child(boundary));

            let (root_id, _h) = rt.insert_dyn_scoped(Box::new(root));
            rt.set_root(root_id);
            rt.layout(VIEW);

            // Walk column → boundary container → FixedLeaf child, reading each
            // registered child in declaration order.
            let mut col_kids: Vec<WidgetId> = Vec::new();
            rt.arena()
                .get(root_id)
                .expect("column root present")
                .children(&mut col_kids);
            let boundary_id = col_kids[0];
            let mut b_kids: Vec<WidgetId> = Vec::new();
            rt.arena()
                .get(boundary_id)
                .expect("boundary container present")
                .children(&mut b_kids);
            assert_eq!(b_kids.len(), 1, "boundary must have exactly one child");

            rt.bounds_for_test_support()
                .get(b_kids[0])
                .expect("boundary child must have committed bounds after layout")
        })
    });

    // The child must be centered WITHIN the boundary's 120×80 box. The boundary
    // itself sits at the column's top-left, so the child's absolute origin is
    // the boundary origin (≈0,0) + the in-box center offset (50,30).
    assert!(
        (rect.origin.x - CENTER_X).abs() <= EPS && (rect.origin.y - CENTER_Y).abs() <= EPS,
        "align(Center) + layout_boundary(): the child must STILL be centered within \
         the boundary box (origin ≈ ({CENTER_X}, {CENTER_Y})), got {rect:?}. A top-left \
         origin means the T4-b boundary-root split dropped the FillContainer's \
         align_items/justify_content (boundary_inner_root_style did not carry it)."
    );
}

// ── (1-pixel) REAL painted-ink cross-check for Center — doubly downstream of
//     the layout solve (the child's green ink centroid ≈ the box center). ──────

/// Window-clear background (light-theme platform default).
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

#[test]
fn container_align_center_paints_child_ink_at_box_center() {
    on_main(|| {
        // Mount the aligned container as the app root. Under `Center`, the 20×20
        // child paints its green body centered in the 120×80 box → ink centroid
        // ≈ (BOX_W/2, BOX_H/2) = (60, 40).
        let root = || {
            let outer = container()
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(BOX_H))
                .align(Alignment::Center)
                .body(FixedLeaf);
            WidgetApp::root(outer)
        };
        let app = WidgetApp::new(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: VIEW.width,
                height: VIEW.height,
            };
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

        // Green-ink predicate: the child fill is (0x00, 0xC0, 0x40) opaque —
        // green-dominant, distinct from the near-white window clear.
        let is_child_ink =
            |px: [u8; 4]| -> bool { px[3] > 40 && px[1] > 120 && px[0] < 90 && px[2] < 110 };

        // Bounding box of the green ink over the whole surface.
        let (w, h) = ((VIEW.width) as u32, (VIEW.height) as u32);
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (u32::MAX, 0u32, u32::MAX, 0u32);
        let mut found = false;
        for y in 0..h {
            for x in 0..w {
                if is_child_ink(harness.pixel_at(x, y)) {
                    found = true;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(
            found,
            "align(Center) pixel cross-check: the child's green ink must paint \
             SOMEWHERE on the surface (window-clear={WINDOW_CLEAR:?}). If absent, \
             the child never painted (precondition failure)."
        );

        // Centroid of the ink bbox ≈ the box center (60, 40). Generous ±6 px
        // (glyph-free solid rect; the only slack is the child's own 20 px extent
        // and integer rounding).
        let cx = (min_x + max_x) as f32 / 2.0;
        let cy = (min_y + max_y) as f32 / 2.0;
        let (want_cx, want_cy) = (BOX_W / 2.0, BOX_H / 2.0);
        openapp_widgets_testkit::dump(
            &mut harness,
            "behav_container_align/container_align_center_ink",
        )
        .expect("scenario dump");
        assert!(
            (cx - want_cx).abs() <= 6.0 && (cy - want_cy).abs() <= 6.0,
            "align(Center) pixel cross-check: the child ink centroid must be at the \
             box center (~{want_cx}, ~{want_cy}), got (~{cx}, ~{cy}) [bbox \
             x={min_x}..{max_x} y={min_y}..{max_y}]. A top-left centroid (~10, ~10) \
             means the FillContainer mapping still forces Start/Start (child not \
             centered)."
        );
    });
}
