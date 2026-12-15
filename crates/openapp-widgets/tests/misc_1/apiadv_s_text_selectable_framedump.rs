//! ===========================================================================
//! Adversarial-conformance **Card S — Cell 2/3** FRAMEDUMP (visual evidence).
//! ===========================================================================
//!
//! Owner-mandated framedump for the visual C2 cell (Text-selectable content
//! mutation). Captures the LOAD-BEARING "before" moment — a valid active
//! selection highlight over the long content — as a real PNG through the
//! `HeadlessHarness` skia raster seam.
//!
//! The "during-adversity / after" frame is DELIBERATELY not dumped here: the
//! defect itself (`apiadv_s_text_selectable_content_mutation.rs`) makes the
//! post-mutation paint panic on the stale out-of-bounds selection range, so no
//! valid raster of the corrupted state exists — the panic IS the finding, and
//! that programmatic witness is the primary oracle. This dump is corroborating
//! visual evidence of the coherent selection the mutation destroys.
//!
//! Isolation: this is the ONLY `HeadlessHarness` in this test file (and nextest
//! runs each `#[test]` in its own process), honoring the single-live-harness
//! rule.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton};
use openapp_widget::WidgetApp;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

const LONG: &str = "Selectable content that gets truncated live";
const BOX_H: f32 = 24.0;
const VIEWPORT: Size = Size {
    width: 360.0,
    height: 48.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("adversarial_framedumps/S");
    std::fs::create_dir_all(&d).ok();
    d
}

#[test]
fn framedump_selectable_text_valid_selection_before_mutation() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(text(LONG).font_size(14.0).selectable(true)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Frame 0 (full-clear) — stamps the widget's cached bounds/paragraph
        // (the drag hit-test reads them) and gives a NO-selection baseline.
        harness.tick();
        let dir = dumpdir();
        let before = dir.join("text_selectable_00_no_selection/frame.png");
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/S/text_selectable_00_no_selection",
        )
        .expect("scenario dump");

        // Real press + drag left→right → select ~the whole long content. Each
        // step ticks so the selection Signal write repaints the highlight into
        // the persistent surface (mirrors the live-drag repaint seam).
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(4.0, BOX_H / 2.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(VIEWPORT.width / 2.0, BOX_H / 2.0),
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(VIEWPORT.width - 6.0, BOX_H / 2.0),
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            harness.tick()
        };

        // The load-bearing "before" evidence: the coherent selection band the
        // content mutation later corrupts.
        let after = dir.join("text_selectable_01_valid_selection_before/frame.png");
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/S/text_selectable_01_valid_selection_before",
        )
        .expect("scenario dump");

        // Both PNGs must have rastered to disk.
        assert!(
            std::fs::metadata(&before)
                .map(|m| m.len() > 0)
                .unwrap_or(false)
                && std::fs::metadata(&after)
                    .map(|m| m.len() > 0)
                    .unwrap_or(false),
            "both framedump PNGs must be written and non-empty"
        );
        // The selection band must actually change the raster — visual proof the
        // coherent selection geometry exists (the state the content mutation
        // later renders out-of-bounds).
        let a = std::fs::read(&before).unwrap();
        let b = std::fs::read(&after).unwrap();
        assert_ne!(
            a, b,
            "the valid-selection frame must differ from the no-selection frame — \
             the selection highlight painted"
        );
    });
}
