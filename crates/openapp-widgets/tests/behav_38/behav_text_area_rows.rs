//! **TextArea `.min_rows()` / `.max_rows()` — HEIGHT-clamp witnesses (CARD 4).**
//!
//! A base `TextArea` is a `TaffyStyleContribution::IntrinsicFill` leaf: its
//! `Renderable::layout` returns `c.max` and it FILLS the parent-assigned box on
//! both axes (`text_area.rs`). `.min_rows(n)` / `.max_rows(Some(n))` opt into a
//! row-based HEIGHT floor / ceiling that rides `Widget::layout_style` (an
//! `ls.min_height` / `ls.max_height` the reconciler's W1b overlay stamps onto
//! this leaf's Taffy `min_size.height` / `max_size.height`) so it COEXISTS with
//! `IntrinsicFill` — no `Renderable::layout` / contract change.
//!
//! Each witness places the area inside a fixed-height `container()` (the parent
//! box the `IntrinsicFill` leaf fills) sized to make the target clamp the binding
//! constraint. The row extent is the resolved line box `resolved_font_size *
//! line_height_factor` = `14 * 1.4 = 19.6` for the default theme font.
//!
//! - **W1 min floor** — a 3-line body with `.min_rows(5)` inside a 40px-tall
//!   container reserves exactly 5 rows (`5 * 19.6 = 98`): the box holds its floor
//!   even though the parent is far shorter ("below min_rows pad to min").
//! - **W2 max cap** — a 10-line body with `.max_rows(Some(4))` inside a 300px
//!   container grows only to 4 rows (`4 * 19.6 = 78.4`) instead of filling 300;
//!   the over-tall content clips (no scroll-to-caret yet — a v0.1 limitation).
//! - **W3 unset unchanged** — an unset area inside the SAME 300px container
//!   still FILLS all 300px (pure `IntrinsicFill`): the clamps are inert.
//!
//! # AP#18 revert anchor
//!
//! Deleting the `if self.min_rows > 0 || self.max_rows.is_some()` stamp block in
//! `TextArea::layout_style` makes both builders inert — the area fills its parent
//! and W1 (expects 98, would read 40) + W2 (expects 78.4, would read 300) flip
//! RED, while W3 (expects the 300 fill) stays green. Band-aid-immune: every
//! assertion reads the widget's COMMITTED bounds height off the live runtime.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{container, text_area, TextAreaBuilder, TextAreaHandle};

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// The default-theme resolved line box — the per-row extent min_rows/max_rows
/// multiply: the 14pt line at the prose editor's DECLARED line height (card
/// `w5-172`, ruling Q2(b): one editor-kind default in the cascade), shaped and
/// snapped as the engine does.
fn row_h() -> f32 {
    openapp_widgets_testkit::line_box_at(
        14.0,
        openapp_widgets_testkit::editor_line_height(
            openapp_style::defaults::LineBoxRole::ProseEditor,
        ),
    )
}

/// Build a `WidgetApp` whose root is a fixed `container(width, container_h)`
/// holding a single `TextArea` child seeded with `body`. The `IntrinsicFill`
/// area fills the container's box; `configure` applies the row builders.
fn build_in_container(
    body: &str,
    container_h: f32,
    configure: impl FnOnce(
        TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
    ) -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> (
    WidgetApp,
    TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::from(body.to_string()));
    let builder = configure(text_area(model));
    let handle = builder.handle();
    let area = builder.build();
    let app = WidgetApp::new_once(|| {
        WidgetApp::root(container().width(300.0).height(container_h).body(area))
    });
    (app, handle)
}

/// The widget's committed HEIGHT off the live runtime bounds map.
fn committed_height(
    h: &mut HeadlessHarness<WidgetApp>,
    handle: &TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) -> f32 {
    let id = handle.widget_id().expect("area id after first layout");
    h.app_mut()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(id)
        .expect("area has committed bounds")
        .size
        .height
}

#[test]
fn w1_min_rows_reserves_the_floor_even_in_a_short_parent() {
    common::on_main(|| {
        // Parent (40px) is far shorter than 5 rows — the floor must still win.
        let (app, handle) = openapp_widget::build_arena::paint_build(|| {
            build_in_container("one\ntwo\nthree", 40.0, |b| b.min_rows(5))
        });
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let height = committed_height(&mut h, &handle);
        let want =
            row_h() * 5.0 + 16.0 + 2.0 * openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
        assert!(
            (height - want).abs() < 1.0,
            "W1: a 3-line `.min_rows(5)` area must reserve 5 rows ({want:.1}px) \
             even inside a 40px parent, got {height:.1}px. If it equals the 40px \
             container, `min_rows` did not floor the box (the `ls.min_height` \
             stamp is missing)."
        );
    });
}

#[test]
fn w2_max_rows_caps_the_growing_box() {
    common::on_main(|| {
        let body = "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10"; // 10 lines
        let (app, handle) = openapp_widget::build_arena::paint_build(|| {
            build_in_container(body, 300.0, |b| b.max_rows(Some(4)))
        });
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let height = committed_height(&mut h, &handle);
        let want =
            row_h() * 4.0 + 16.0 + 2.0 * openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
        assert!(
            (height - want).abs() < 1.0,
            "W2: a 10-line `.max_rows(Some(4))` area must cap at 4 rows \
             ({want:.1}px), got {height:.1}px. If it equals the 300px container \
             fill, `max_rows` did not cap the box (the `ls.max_height` stamp is \
             missing)."
        );
    });
}

#[test]
fn w3_unset_still_fills_the_parent() {
    common::on_main(|| {
        // Same 300px container, but NO row builders: the area must keep its pure
        // `IntrinsicFill` fill-the-parent behavior (300px), NOT collapse. Guards
        // the unset case against the new layout_style path.
        let (app, handle) = openapp_widget::build_arena::paint_build(|| {
            build_in_container("one\ntwo\nthree", 300.0, |b| b)
        });
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let height = committed_height(&mut h, &handle);
        assert!(
            (height - 300.0).abs() < 1.0,
            "W3: an UNSET area must still FILL the 300px container \
             (IntrinsicFill), got {height:.1}px — the min/max_rows code path \
             leaked into the unset case."
        );
    });
}
