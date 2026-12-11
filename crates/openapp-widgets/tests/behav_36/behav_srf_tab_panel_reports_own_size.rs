//! WITNESS 2 + 3 (scroll-reactive-fix) — a `TabPanel` with NO explicit
//! `.width()`/`.height()` must report a POSITIVE footprint derived from its
//! ACTIVE BODY, both in a plain column (WITNESS 2) and inside a `scroll_area`
//! (WITNESS 3), and the active body must be placed BELOW the tab bar.
//!
//! # The bug this pins (RED at HEAD)
//!
//! `TabPanel::structural_placement` returns `own_size: None`
//! (tab_panel.rs ~987) and `taffy_style_contribution` returns
//! `StructuralContainer { own_size: None, children: EMPTY }`. TabPanel
//! implements neither `natural_measure_body` nor `measure_context`. So after the
//! structural pass re-stamps the active body ABSOLUTE (removing it from flow),
//! the trailing window-root re-solve finds the TabPanel node has no in-flow
//! children and no own-size pin → Auto×Auto → solves to 0×0. A parent Column's
//! Stretch cannot rescue an Auto item with zero hypothetical content, and a
//! Column never grows a child on its main (Y) axis. Result at HEAD:
//! plain-column TabPanel 0×0 (with the active body mis-placed), and inside
//! scroll 0×0 as well.
//!
//! # What GREEN requires (the fix)
//!
//! `TabPanel::structural_placement` derives `own_size` from the active body's
//! solved size + the reserved bar band (respecting an explicit `.width()`/
//! `.height()` on the declared axis). WITNESS 2 greens with the TabPanel fix
//! alone. WITNESS 3 (inside scroll) additionally needs the shadow.rs
//! second-structural-pass fix so the body is read AFTER the scroll content-root
//! solve gives it a width.
//!
//! # Band-aid resistance
//!
//! The body-placement pin (active body non-zero, `origin.y ~= BAR_THICKNESS`)
//! proves the panel reserves the bar band and hosts the body — a "fix" that
//! just pins a size without hosting the body fails it.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{column, container, scroll_area, tab_panel, text, TabPanel};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const BODY_W: f32 = 180.0;
const BODY_H: f32 = 90.0;
/// The tab bar band: the Body label's R15 line box + 18, never under 32
/// (`tab_panel.rs` `tab_row_thickness`).
fn bar_thickness() -> f32 {
    32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
}
const WARMUP_FRAMES: u64 = 40;

const WINDOW: Size = Size {
    width: 400.0,
    height: 500.0,
};

fn build_panel() -> TabPanel<u8> {
    let sel = Signal::new(0u8);
    tab_panel(sel)
        .tab(
            0u8,
            "General",
            container()
                .body(text("general body"))
                .width(BODY_W)
                .height(BODY_H),
        )
        .tab(
            1u8,
            "Advanced",
            container()
                .body(text("advanced body"))
                .width(BODY_W)
                .height(BODY_H),
        )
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

fn active_body(harness: &HeadlessHarness<WidgetApp>, tp: WidgetId) -> Option<WidgetId> {
    let rt = harness.app().runtime(WindowId::MAIN)?;
    let mut kids = Vec::new();
    rt.arena().get(tp)?.children(&mut kids);
    kids.into_iter().next()
}

/// Return (TabPanel rect, active-body rect).
fn panel_dims(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> (Rect, Rect) {
    let (_reach, bounds) = inspect(harness, root);
    let tp = harness
        .app()
        .runtime(harness.window_id())
        .expect("receiving runtime")
        .find(openapp_platform::query::Query::type_name("TabPanel").in_subtree(root))
        .first()
        .copied()
        .expect("TabPanel present");
    let tp_rect = *bounds.get(&tp).expect("TabPanel bounds present");
    let body = active_body(harness, tp).expect("active body present");
    let body_rect = *bounds.get(&body).expect("active body bounds present");
    (tp_rect, body_rect)
}

#[test]
fn tab_panel_plain_column_reports_own_size() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let (h, root_id) = mount(|| Box::new(column().child(build_panel())));
        let (tp_rect, body_rect) = panel_dims(&h, root_id);

        eprintln!(
            "WITNESS2: plain-column TabPanel = {:?}, body origin {:?} size {:?}",
            tp_rect.size, body_rect.origin, body_rect.size
        );

        // Footprint must be positive (RED at HEAD: 0×0).
        assert!(
            tp_rect.size.width > 1.0,
            "plain-column TabPanel must report POSITIVE width (RED at HEAD: 0), got {:?}",
            tp_rect.size
        );
        assert!(
            tp_rect.size.height > bar_thickness() + 1.0,
            "plain-column TabPanel must report height > bar band (RED at HEAD: 0), got {:?}",
            tp_rect.size
        );
        // The active body must be non-zero AND placed below the (Top) bar band.
        assert!(
            body_rect.size.width > 1.0 && body_rect.size.height > 1.0,
            "active body must be non-zero, got {:?}",
            body_rect.size
        );
        assert!(
            (body_rect.origin.y - bar_thickness()).abs() < 2.0,
            "active body must sit below the bar band (origin.y ~= {}), got {:?}",
            bar_thickness(),
            body_rect.origin
        );
    });
}

#[test]
fn tab_panel_in_scroll_reports_own_size() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let (h, root_id) = mount(|| Box::new(scroll_area(build_panel()).height(240.0)));
        let (tp_rect, body_rect) = panel_dims(&h, root_id);

        eprintln!(
            "WITNESS3: scroll TabPanel = {:?}, body origin {:?} size {:?}",
            tp_rect.size, body_rect.origin, body_rect.size
        );

        assert!(
            tp_rect.size.width > 1.0,
            "TabPanel inside scroll_area must report POSITIVE width (RED at HEAD: 0), got {:?}",
            tp_rect.size
        );
        assert!(
            tp_rect.size.height > bar_thickness() + 1.0,
            "TabPanel inside scroll_area must report height > bar band (RED at HEAD: 0), got {:?}",
            tp_rect.size
        );
        assert!(
            body_rect.size.width > 1.0 && body_rect.size.height > 1.0,
            "active body inside scroll must be non-zero, got {:?}",
            body_rect.size
        );
    });
}
