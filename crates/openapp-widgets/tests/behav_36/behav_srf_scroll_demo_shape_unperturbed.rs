//! WITNESS 4 (scroll-reactive-fix) — the second scroll-scoped structural pass
//! must NOT perturb the plain scroll-demo content shape (fixed-height rows in a
//! definite-width column with `Dimension::Percent(1.0)` row widths).
//!
//! # What it pins (no-regression)
//!
//! A scroll-demo-style content — a `column().width(Px(CONTENT_W))` holding N
//! fixed-height rows whose width is `Percent(1.0)` (pinned to the definite
//! parent) — is solved by the connected scroll-content-root solve. After the
//! fix the controller's `content_size` must still report:
//!  - `content.width == CONTENT_W` (the definite list width; the second
//!    structural pass touches only scroll-DESCENDANT structural containers —
//!    there are NONE here, so the plain scroll path is byte-identical);
//!  - `content.height == N_ROWS * ROW_H` (the stacked natural height);
//!  - `max_x == 0` (X inert — CONTENT_W ≤ viewport width) and `max_y > 0`
//!    (the content overflows the short viewport → Y has genuine range).
//!
//! There is NO DisclosureGroup/TabPanel in this fixture, so the new second pass
//! finds no scroll-descendant structural container and is a no-op: this witness
//! is GREEN at HEAD and MUST stay GREEN after the fix (a regression pin, not a
//! RED→GREEN witness).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, container, scroll_area, text, Dimension, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 150.0,
};
const CONTENT_W: f32 = 260.0;
const ROW_H: f32 = 40.0;
const N_ROWS: usize = 8;

#[test]
fn scroll_demo_shape_content_extent_unperturbed() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // scroll-demo shape: a definite-width column of fixed-height rows,
            // each row `Percent(1.0)` wide (resolves against the definite list).
            let mut list = column().width(Dimension::Px(CONTENT_W)).gap(0.0);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF100004).unwrap()));
            for i in 0..N_ROWS {
                list = runtime.scope_run(|| {
                    list.child(
                        container()
                            .body(text(format!("row {i}")))
                            .width(Dimension::Percent(1.0))
                            .height(ROW_H),
                    )
                });
            }
            let area = runtime.scope_run(|| scroll_area(list).with_controller(controller));

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            let info = skia_safe::ImageInfo::new_n32_premul(
                (VIEWPORT.width as i32, VIEWPORT.height as i32),
                None,
            );
            let mut surface =
                skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
            surface
                .canvas()
                .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);

            let vp = observer.viewport_size_signal().get();
            let content = observer.content_size_signal().get();
            let max_x = (content.width - vp.width).max(0.0);
            let max_y = (content.height - vp.height).max(0.0);

            eprintln!(
                "WITNESS4: viewport {:?} content {:?} max_x {} max_y {}",
                vp, content, max_x, max_y
            );

            assert!(
                (content.width - CONTENT_W).abs() < 1.0,
                "scroll-demo content width must stay {CONTENT_W}, got {:?}",
                content
            );
            assert!(
                (content.height - N_ROWS as f32 * ROW_H).abs() < 1.0,
                "scroll-demo content height must stay {}, got {:?}",
                N_ROWS as f32 * ROW_H,
                content
            );
            assert_eq!(
                max_x, 0.0,
                "X must be inert (CONTENT_W <= viewport), got max_x {max_x}"
            );
            assert!(
                max_y > 0.0,
                "content must overflow the short viewport (max_y > 0), got {max_y}"
            );
        });
    });
}
