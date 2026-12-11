//! **A scroll area does not make every layout pass re-read the whole window**
//! (a work witness).
//!
//! A layout pass re-reads only the widgets that changed, and falls back to
//! re-reading every widget when its bookkeeping names a widget that is gone.
//! A scroll area's content is laid out in a tree of its own, so it is never
//! among the widgets of the window's tree. The check read that as "gone", and
//! every pass of every window holding a scroll area took the fallback: each
//! menu button, disclosure group and toolbar was styled and placed again, and
//! the window was solved again for each of them.
//!
//! Tree: a label written every frame (so every frame lays out) above a scroll
//! area of rows. No frame may take the fallback, and a frame re-reads fewer
//! widgets than the window holds.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_trace::TestSubscriber;
use openapp_widget::test_support::{arm_reconcile_walk_log_for_test, reconcile_walks_for_test};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button, row, scroll_area, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 600.0,
    height: 400.0,
};
const ROWS: usize = 12;
const BUTTONS: usize = 4;

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=work-count; mechanism=a scroll area's content lives in its own layout tree, so its absence from the window's tree is not a dead widget
#[test]
fn a_window_with_a_scroll_area_keeps_its_layout_pass_scoped() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let label = Signal::new(String::from("frame 0"));
        let lab = label.clone();
        let app = WidgetApp::new_once(move || {
            let mut bar = row();
            for i in 0..BUTTONS {
                bar = bar.child(menu_button(openapp_platform_services::MenuDef::new(
                    format!("Menu {i}"),
                    Vec::new(),
                )));
            }
            let mut rows = column();
            for i in 0..ROWS {
                rows = rows.child(text(format!("row {i}")));
            }
            WidgetApp::root(
                column()
                    .child(bar)
                    .child(text(lab.clone()))
                    .child(scroll_area(rows)),
            )
        })
        .theme(Signal::new(Theme::light()));
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }

        arm_reconcile_walk_log_for_test(true);
        let installed = TestSubscriber::install();
        let _ = reconcile_walks_for_test();
        const FRAMES: usize = 4;
        for n in 1..=FRAMES {
            label.set("x".repeat(n));
            let _ = h.tick();
        }
        let walks = reconcile_walks_for_test();
        let fallbacks = installed
            .subscriber()
            .count_events_named("widget::reconcile_fallback");
        drop(installed);
        arm_reconcile_walk_log_for_test(false);

        assert_eq!(
            fallbacks, 0,
            "a frame that changed one label fell back to re-reading every widget ×{fallbacks} \
             — the scroll area's content is laid out in its own tree, not gone"
        );
        assert!(
            !walks.is_empty(),
            "the frames that changed the label laid nothing out"
        );
        for (walked, visited) in &walks {
            assert!(
                visited.len() < walked.len(),
                "a frame that changed one label re-read {} of the {} widgets it walked",
                visited.len(),
                walked.len()
            );
        }
    });
}
