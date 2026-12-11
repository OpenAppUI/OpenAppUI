//! **TabPanel HUG fix — the committed box must be at least as wide as its
//! own header strip.**
//!
//! Discovered while framing AX item rects (chip task_a9682f5c): a `TabPanel`
//! left to HUG its content derives its footprint from the ACTIVE BODY's
//! intrinsic size plus the bar band — and IGNORES the header strip's natural
//! main-axis extent (label width + padding + close affordance per on-bar
//! header, the exact math `paint` lays the strip out with). A panel whose
//! body is narrower than its strip (the chip's live repro: 57.0px body under
//! a 67.81px first header) painted the strip OUTSIDE its own box, and —
//! because `TabPanel::handle` gates pointer hits on `cached_bounds` — the
//! overflow was un-clickable too.
//!
//! The fix floors the undeclared-axis footprint in `structural_placement` at
//! the strip's natural extent via the shared [`strip math`] both paint and
//! placement now read (ONE source, so they cannot diverge). An explicitly
//! sized axis still wins (declaration precedence unchanged).
//!
//! Band-aid-immune: asserts the PUBLISHED Tab item frames sit inside their
//! TabList container's published frame through the real mount + publish path
//! (the exact observable that exposed the defect), plus the strip-fits sum.
//! AP#18: reverting the placement floor re-REDs both tests.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, tab_panel, text};

use common::on_main;

/// The chip's exact repro: a HUGGING tab panel (no `.width()`) whose active
/// body is far narrower than its two headers.
#[test]
fn hugging_tab_panel_headers_stay_inside_the_committed_box() {
    on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        openapp_widgets::install_bundled_widget_catalog_if_absent();

        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column().child(
                    tab_panel(Signal::new(0u8))
                        .tab(0u8, "Alpha", text("first body"))
                        .tab(1u8, "Beta", text("second body")),
                ),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 700.0,
                height: 1400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let _ = harness.advance(Duration::from_millis(16));

        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let update = runtime.publish_full_ax_tree().into_accesskit();

        let container = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::TabList)
            .map(|(_, n)| n)
            .expect("the tab panel publishes a TabList container");
        let cbounds = container
            .bounds()
            .expect("the mounted TabList carries committed bounds");

        let tabs: Vec<&accesskit::Node> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Tab)
            .map(|(_, n)| n)
            .collect();
        assert_eq!(tabs.len(), 2, "both headers publish Tab items");

        let mut strip_width = 0.0f64;
        for tab in &tabs {
            let b = tab
                .bounds()
                .expect("a mounted Tab item carries a frame (item-geometry contract)");
            strip_width += b.x1 - b.x0;
            assert!(
                b.x0 >= cbounds.x0 - 0.5
                    && b.x1 <= cbounds.x1 + 0.5
                    && b.y0 >= cbounds.y0 - 0.5
                    && b.y1 <= cbounds.y1 + 0.5,
                "HUG defect: Tab item {:?} frame {b:?} escapes its TabList \
                 container {cbounds:?} — the hugging panel's footprint ignored \
                 its own header strip (body-width-only own_size)",
                tab.label()
            );
        }
        // The whole strip fits: the committed box is at least as wide as the
        // sum of the on-bar headers the SAME frame published.
        assert!(
            (cbounds.x1 - cbounds.x0) + 0.5 >= strip_width,
            "the committed box ({}px) must be at least the header strip's \
             natural extent ({strip_width}px)",
            cbounds.x1 - cbounds.x0
        );
    });
}
