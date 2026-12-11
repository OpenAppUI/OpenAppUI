//! **A TabPanel swapped out leaves nothing behind** (card `w3-32`, found in
//! `w3-16`).
//!
//! TabPanel hides an inactive tab by NOT REPORTING its body from
//! `children()` — and the teardown walk discovers descendants through that
//! same `children()`, so every inactive body survives its panel. Measured
//! before the fix: a TabPanel with a four-widget inactive body, mounted and
//! unmounted under `dynamic` three times, grew the arena 3 → 8 → 7 →
//! 12 → 11 → 16 → 15 (+4 per cycle).
//!
//! The invariant: after every unmount the arena is back to its size before
//! the first mount. Control: while mounted it is larger (the panel is there).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, tab_panel, text};

use crate::common::on_main;

#[test]
fn a_tab_panel_swapped_out_leaves_no_inactive_body_behind() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let on = Signal::new(false);
        let flag = on.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().child(openapp_widget::dynamic(
                flag,
                (),
                |on: &bool, _| -> Box<dyn Widget> {
                    if *on {
                        Box::new(
                            tab_panel(Signal::new(0u8)).tab(0u8, "A", text("a")).tab(
                                1u8,
                                "B",
                                column()
                                    .child(text("b1"))
                                    .child(text("b2"))
                                    .child(text("b3")),
                            ),
                        )
                    } else {
                        Box::new(text("off"))
                    }
                },
            )))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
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
        let len = |h: &HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .arena()
                .len()
        };
        let base = len(&h);
        let mut seen = vec![base];
        for _ in 0..3 {
            on.set(true);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let mounted = len(&h);
            assert!(mounted > base, "control: the mounted panel is in the arena");
            seen.push(mounted);
            on.set(false);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            seen.push(len(&h));
        }
        let after: Vec<usize> = seen.iter().skip(2).step_by(2).copied().collect();
        assert!(
            after.iter().all(|&n| n == base),
            "a TabPanel swapped out left widgets in the arena: sizes off/on {seen:?}, \
             {base} before the first mount — its inactive tab bodies are never torn down"
        );
    });
}
