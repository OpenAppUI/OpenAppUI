//! WITNESS 1 (scroll-reactive-fix) — a `DisclosureGroup` inside a
//! `scroll_area(...)` must report a POSITIVE width for both the group node and
//! its body(Column) child, not the width-0 collapse that made it vanish.
//!
//! sizing-ssot-32: the plain-column no-regression arm carries an EXPLICIT
//! `.align(AlignItems::Start)` opt-out so the S3 bare-`column()` Stretch default
//! does not inflate the group's cross (width) extent past its intrinsic ~200 —
//! an anchor keeping that arm's assertions byte-identical.
//!
//! # The bug this pins (RED at HEAD)
//!
//! `DisclosureGroup::structural_placement` returns
//! `own_size: Some(Size{ width: own_solved_size.width, .. })`, and the body
//! rect's width is likewise `own_solved_size.width` (disclosure_group.rs
//! ~1059-1078). `own_solved_size` is read by the post-window-solve structural
//! pass from `tree.layout(container_node)` (shadow.rs ~4218). But a
//! DisclosureGroup inside a scroll's content subtree is DETACHED from the window
//! root — the ONLY solve that hands its node a width budget is the scroll
//! CONTENT-ROOT solve (`Definite(vp_w)` cross-axis, shadow.rs ~4407-4418), which
//! runs AFTER the structural pass. So at structural-pass time
//! `tree.layout(container_node).size.width == 0`, the pass stamps
//! `own_size.width = 0` + a width-0 body rect, and no later pass re-invokes
//! `structural_placement`. Result at HEAD: DisclosureGroup 0×152, body 0×120 —
//! a 0-width rect paints no header text and clips the body to width 0, so it
//! visually vanishes.
//!
//! # What GREEN requires (the fix)
//!
//! A second, scroll-scoped structural-placement pass runs AFTER the scroll
//! content-root solve, so the DisclosureGroup node is read with the width the
//! content-root solve just assigned → `own_size.width` + the body rect width
//! are correct.
//!
//! # Band-aid resistance
//!
//! The plain-column no-regression pin (`~200×152`, body `~200×120`) is asserted
//! in the SAME test, so a "fix" that hard-codes the scroll case cannot pass
//! without also keeping the plain path intact. The body-height pin
//! (`~N_ROWS*ROW_H`) proves the body is not merely non-zero-width but retains
//! its full solved extent.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, scroll_area, text, DisclosureGroup}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 30.0;
const ROW_W: f32 = 200.0;
const N_ROWS: usize = 4;
const FONT_SIZE: f32 = 14.0;
/// The DisclosureGroup header strip: the Body label's R15 line box + 18
/// (`disclosure_group.rs` `disclosure_header_metrics`), never under 32.
fn header_height() -> f32 {
    32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
}
const WARMUP_FRAMES: u64 = 40;

const WINDOW: Size = Size {
    width: 400.0,
    height: 500.0,
};

fn build_group() -> DisclosureGroup {
    let expanded = Signal::new(true);
    let mut body = column().gap(0.0);
    for i in 0..N_ROWS {
        body = body.child(
            container()
                .body(text(format!("row {i}")).font_size(FONT_SIZE))
                .width(ROW_W)
                .height(ROW_H),
        );
    }
    DisclosureGroup::new("Advanced filters", expanded).body(body)
}

fn mount(root: impl FnOnce() -> Box<dyn Widget>) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new_once(|| WidgetApp::root(root()));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = WARMUP_FRAMES;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let root_id = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (harness, root_id)
}

fn inspect(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
) -> (Vec<(WidgetId, &'static str)>, HashMap<WidgetId, Rect>) {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: HashMap<WidgetId, Rect> = rt.bounds_snapshot_for_test().into_iter().collect();
    let mut reach: Vec<(WidgetId, &'static str)> = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(w) = rt.arena().get(id) {
            reach.push((id, w.type_name()));
            let mut kids = Vec::new();
            w.children(&mut kids);
            for k in kids.into_iter().rev() {
                stack.push(k);
            }
        }
    }
    (reach, bounds)
}

fn body_of(harness: &HeadlessHarness<WidgetApp>, dg: WidgetId) -> Option<WidgetId> {
    let rt = harness.app().runtime(WindowId::MAIN)?;
    let mut kids = Vec::new();
    rt.arena().get(dg)?.children(&mut kids);
    kids.into_iter().next()
}

fn dims(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> (Rect, Rect) {
    let (_reach, bounds) = inspect(harness, root);
    let dg = harness
        .app()
        .runtime(harness.window_id())
        .expect("receiving runtime")
        .find(openapp_platform::query::Query::type_name("DisclosureGroup").in_subtree(root))
        .first()
        .copied()
        .expect("DisclosureGroup present");
    let dg_rect = *bounds.get(&dg).expect("DG bounds present");
    let body = body_of(harness, dg).expect("body present");
    let body_rect = *bounds.get(&body).expect("body bounds present");
    (dg_rect, body_rect)
}

#[test]
fn disclosure_group_in_scroll_reports_positive_width() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        // No-regression pin — the plain-column path must stay ~200×152 / body ~200×120.
        // sizing-ssot-32 re-bless: this arm pins the DisclosureGroup's own
        // INTRINSIC width (~200); pre-S3 a bare `column()` hugged its child on
        // the cross (width) axis (default AlignItems::Start), so post-S3 the
        // Start opt-out is made EXPLICIT to keep measuring the DG's computed
        // width rather than the column's stretched viewport width — an anchor,
        // not a weaken (assertions byte-identical).
        let (plain_group, plain_body) = {
            let (h, root_id) =
                mount(|| Box::new(column().align(AlignItems::Start).child(build_group())));
            dims(&h, root_id)
        };
        assert!(
            (plain_group.size.width - 200.0).abs() < 2.0
                && (plain_group.size.height - (header_height() + N_ROWS as f32 * ROW_H)).abs()
                    < 2.0,
            "plain-column DisclosureGroup must be ~200x{} (header band + rows), got {:?}",
            header_height() + N_ROWS as f32 * ROW_H,
            plain_group.size
        );
        assert!(
            (plain_body.size.width - 200.0).abs() < 2.0
                && (plain_body.size.height - N_ROWS as f32 * ROW_H).abs() < 2.0,
            "plain-column body must be ~200x120, got {:?}",
            plain_body.size
        );

        // The witness: inside scroll_area the group + body must have POSITIVE width.
        let (scroll_group, scroll_body) = {
            let (h, root_id) = mount(|| Box::new(scroll_area(build_group()).height(240.0)));
            dims(&h, root_id)
        };

        eprintln!(
            "WITNESS1: scroll DisclosureGroup = {:?}, body = {:?}",
            scroll_group.size, scroll_body.size
        );

        assert!(
            scroll_group.size.width > 1.0,
            "DisclosureGroup inside scroll_area must report POSITIVE width (RED at HEAD: 0), got {:?}",
            scroll_group.size
        );
        assert!(
            scroll_body.size.width > 1.0,
            "body(Column) inside scroll_area must report POSITIVE width (RED at HEAD: 0), got {:?}",
            scroll_body.size
        );
        // Height must remain the full solved body extent (it was already correct
        // at HEAD; pin it so a fix cannot trade width for height).
        assert!(
            (scroll_body.size.height - N_ROWS as f32 * ROW_H).abs() < 2.0,
            "body height inside scroll must stay ~{}, got {:?}",
            N_ROWS as f32 * ROW_H,
            scroll_body.size
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
