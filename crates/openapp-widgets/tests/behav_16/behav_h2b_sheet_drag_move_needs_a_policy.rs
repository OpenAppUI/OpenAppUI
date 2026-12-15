//! `SheetView::drag_move(true)` needs an interaction policy that prepares the
//! move command; without one every drag is refused. The requirement is loud:
//! a sheet mounted with `drag_move(true)` and no `interaction_policy(..)`
//! raises the `sheet::drag_move_without_policy` diagnostic once (with a
//! debug-build stderr line), and a sheet with a policy raises none.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::SparseGridModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_trace::{TestSubscriber, TraceKind};
use openapp_widget::WidgetApp;
use openapp_widgets::{sheet_view, SheetInteractionPolicy, SheetView};

use crate::common::on_main;

const EVENT: &str = "sheet::drag_move_without_policy";

const WIN: Size = Size {
    width: 480.0,
    height: 320.0,
};

/// A policy that admits nothing it is not asked for (its move preparation is
/// the trait default).
struct Named;
impl SheetInteractionPolicy for Named {}

fn mount(view: SheetView) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(view));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    h
}

fn raised(build: impl FnOnce() -> SheetView) -> usize {
    let installed = TestSubscriber::install();
    let _h = mount(build());
    installed
        .subscriber()
        .records()
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == EVENT)
        .count()
}

/// `drag_move(true)` with no policy is reported once; with a policy, never.
#[test]
fn drag_move_without_a_policy_is_reported_once() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let without = raised(|| sheet_view(SparseGridModel::new()).drag_move(true));
        let with = raised(|| {
            sheet_view(SparseGridModel::new())
                .drag_move(true)
                .interaction_policy(Rc::new(Named))
        });
        let off = raised(|| sheet_view(SparseGridModel::new()));
        assert_eq!(
            without, 1,
            "a sheet with `drag_move(true)` and no `interaction_policy(..)` refuses every \
             drag: the requirement must be reported once at mount (got {without} reports)"
        );
        assert_eq!(with, 0, "a sheet with a policy is not reported");
        assert_eq!(off, 0, "a sheet without drag_move is not reported");
    });
}
