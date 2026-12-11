//! **RichTextArea `.min_rows()` / `.max_rows()` — HEIGHT-clamp witnesses
//! (CARD 4, the `behav_text_area_rows` mirror).**
//!
//! `RichTextArea` is a `TaffyStyleContribution::IntrinsicFill` leaf like the
//! `TextArea` it was cloned from (it also carries a `measure_context` reserving a
//! ≈3-line content floor). `.min_rows(n)` / `.max_rows(Some(n))` opt into a
//! row-based HEIGHT floor / ceiling that rides `Widget::layout_style` (an
//! `ls.min_height` / `ls.max_height` the reconciler's W1b overlay stamps onto the
//! leaf's Taffy `min_size.height` / `max_size.height`) — coexisting with
//! `IntrinsicFill`.
//!
//! Each witness places the area inside a fixed-height `container()` (the box the
//! `IntrinsicFill` leaf fills) sized to make the target clamp binding. The row
//! extent is `resolved_font_size * line_height_factor = 14 * 1.4 = 19.6`. Both
//! clamp counts are ABOVE the ≈3-line `measure_context` floor so the rows clamp
//! is the binding constraint.
//!
//! - **W1 min floor** — a 3-line body with `.min_rows(5)` inside a 40px-tall
//!   container reserves exactly 5 rows (`5 * 19.6 = 98`).
//! - **W2 max cap** — a 10-line body with `.max_rows(Some(4))` inside a 300px
//!   container caps at 4 rows (`4 * 19.6 = 78.4`) instead of filling 300.
//! - **W3 unset unchanged** — an unset area inside the same 300px container
//!   still FILLS all 300px (pure `IntrinsicFill`).
//!
//! # AP#18 revert anchor
//!
//! Deleting the `if self.min_rows > 0 || self.max_rows.is_some()` stamp block in
//! `RichTextArea::layout_style` makes both builders inert — the area fills its
//! parent and W1/W2 flip RED while W3 stays green.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{RichStyle, StyledString};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{container, rich_text_area, RichTextAreaBuilder, RichTextAreaHandle};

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

fn styled(content: &str) -> StyledString {
    StyledString::with_text(content, RichStyle::plain())
}

/// Build a `WidgetApp` whose root is a fixed `container(width, container_h)`
/// holding a single `RichTextArea` child seeded with `body`.
fn build_in_container(
    body: &str,
    container_h: f32,
    configure: impl FnOnce(RichTextAreaBuilder<StyledString>) -> RichTextAreaBuilder<StyledString>,
) -> (WidgetApp, RichTextAreaHandle<StyledString>) {
    install_default_text_model_registry_factory();
    let builder = configure(rich_text_area(styled(body)));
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
    handle: &RichTextAreaHandle<StyledString>,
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
        let want = row_h() * 5.0;
        assert!(
            (height - want).abs() < 1.0,
            "W1: a 3-line `.min_rows(5)` RichTextArea must reserve 5 rows \
             ({want:.1}px) even inside a 40px parent, got {height:.1}px. If it \
             equals the 40px container, `min_rows` did not floor the box."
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
        let want = row_h() * 4.0;
        assert!(
            (height - want).abs() < 1.0,
            "W2: a 10-line `.max_rows(Some(4))` RichTextArea must cap at 4 rows \
             ({want:.1}px), got {height:.1}px. If it equals the 300px container \
             fill, `max_rows` did not cap the box."
        );
    });
}

#[test]
fn w3_unset_still_fills_the_parent() {
    common::on_main(|| {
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
            "W3: an UNSET RichTextArea must still FILL the 300px container \
             (IntrinsicFill), got {height:.1}px — the min/max_rows code path \
             leaked into the unset case."
        );
    });
}
