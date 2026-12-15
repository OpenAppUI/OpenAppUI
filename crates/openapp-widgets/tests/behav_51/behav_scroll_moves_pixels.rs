//! **A scroll step moves the viewport's pixels and repaints only what the
//! move exposed.**
//!
//! Real stack: a `scroll_area` in a `HeadlessHarness` window, wheel events
//! through `scroll_at`, pixels read back from the window's framebuffer. Every
//! scenario holds the same invariant: the frame a scroll step leaves equals a
//! full repaint of the same state, byte for byte. Where the move is expected,
//! the frame's damage must also be a small part of the viewport; where
//! something inside the viewport does not scroll and cannot be bounded, the
//! damage must be the whole viewport.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, WindowId};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Sizable, Widget, WidgetApp};
use openapp_widgets::{
    button, column, container, scroll_area, stack, sticky, Container, Dimension, Styled,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 300.0,
};
const ROW: f32 = 40.0;
const PAGE: Color = Color::rgba(0xF4, 0xF1, 0xEA, 0xFF);

/// A distinct opaque colour per row, so a row in the wrong place shows.
fn row_color(i: usize) -> Color {
    let i = i as u32;
    Color::rgba(
        (40 + i * 37 % 200) as u8,
        (60 + i * 71 % 180) as u8,
        (30 + i * 113 % 210) as u8,
        0xFF,
    )
}

fn row(i: usize) -> Container {
    container()
        .width(Dimension::Px(200.0))
        .height(Dimension::Px(ROW - 8.0))
        .flex_shrink(0.0)
        .background(Paint::Solid(row_color(i)))
}

fn rows(n: usize) -> openapp_widgets::Column {
    let mut col = column().gap(8.0);
    for i in 0..n {
        col = col.child(row(i));
    }
    col
}

fn mount(
    root: impl Fn() -> openapp_widget::build_arena::Child + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widget::build_arena::paint_build(|| {
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(WidgetApp::new(root));
        let _ = h.advance(std::time::Duration::from_millis(16));
        let _ = h.tick();
        h
    })
}

/// A scroll area that takes its size from the box around it.
fn area(content: openapp_widgets::Column, _height: f32) -> impl Widget {
    scroll_area(content)
}

/// A window-sized opaque page around `body`.
fn page(body: impl Widget + 'static) -> Container {
    container()
        .width(Dimension::Px(WIN.width))
        .height(Dimension::Px(WIN.height))
        .background(Paint::Solid(PAGE))
        .body(body)
}

/// The first step of a scenario: it must move the content, or every later
/// comparison would hold for a window that never scrolled.
#[track_caller]
fn first_step(h: &mut HeadlessHarness<WidgetApp>, at: Point) {
    let before = h.framebuffer_rgba();
    let _ = h.scroll_at(at, 0.0, 40.0);
    assert_ne!(
        before,
        h.framebuffer_rgba(),
        "premise: a wheel step at {at:?} scrolls this window"
    );
}

fn middle() -> Point {
    Point::new(WIN.width * 0.5, WIN.height * 0.5)
}

/// The share of the window the last frame repainted.
fn damage_share(h: &HeadlessHarness<WidgetApp>) -> f32 {
    let area: f32 = h
        .last_damage_rects()
        .iter()
        .map(|r| r.size.width * r.size.height)
        .sum();
    area / (WIN.width * WIN.height)
}

/// The shown frame must equal a full repaint of the same state.
#[track_caller]
fn assert_equals_full_repaint(h: &mut HeadlessHarness<WidgetApp>, what: &str) {
    let shown = h.framebuffer_rgba();
    h.faults().force_full_clear_next();
    let _ = h.tick();
    let full = h.framebuffer_rgba();
    let differing = shown.iter().zip(&full).filter(|(a, b)| a != b).count();
    assert_eq!(
        differing, 0,
        "{what}: {differing} bytes differ from a full repaint"
    );
}

fn wheel(h: &mut HeadlessHarness<WidgetApp>, dy: f32) {
    let _ = h.scroll_at(Point::new(WIN.width * 0.5, WIN.height * 0.5), 0.0, dy);
}

/// Rows on an opaque page: the plain case the move exists for.
fn plain() -> HeadlessHarness<WidgetApp> {
    mount(|| WidgetApp::root(page(area(rows(40), WIN.height))))
}

#[test]
fn a_scroll_step_repaints_only_what_it_exposed() {
    on_main(|| {
        let mut h = plain();
        // The first step repaints the viewport whole; that frame is what
        // records what the viewport holds.
        first_step(&mut h, middle());
        assert_equals_full_repaint(&mut h, "first step");
        wheel(&mut h, 40.0);
        let share = damage_share(&h);
        assert!(
            share > 0.0 && share < 0.35,
            "a 40 px step of a 300 px viewport repainted {share:.2} of the window"
        );
        assert_equals_full_repaint(&mut h, "moved step");
    });
}

#[test]
fn chained_steps_in_both_directions_stay_exact() {
    on_main(|| {
        let mut h = plain();
        first_step(&mut h, middle());
        let _ = h.framebuffer_rgba();
        let mut moved = 0;
        for (i, dy) in [
            40.0f32, 13.0, 80.0, -27.0, 120.0, -40.0, 7.0, -300.0, 2000.0, -61.0, -2000.0, 1.0,
        ]
        .into_iter()
        .enumerate()
        {
            wheel(&mut h, dy);
            let share = damage_share(&h);
            if share > 0.0 && share < 0.5 {
                moved += 1;
            }
            // Compare every third step, so moved frames build on moved frames.
            if i % 3 == 2 {
                assert_equals_full_repaint(&mut h, &format!("after step {i} ({dy})"));
            }
        }
        assert_equals_full_repaint(&mut h, "end of the chain");
        assert!(moved >= 5, "only {moved} of 12 steps moved pixels");
    });
}

#[test]
fn content_that_changes_in_the_same_frame_is_repainted() {
    on_main(|| {
        let paint = Signal::new(Paint::Solid(row_color(4)));
        let source = paint.clone();
        let mut h = mount(move || {
            let mut col = column().gap(8.0);
            for i in 0..40 {
                col = if i == 4 {
                    col.child(
                        container()
                            .width(Dimension::Px(200.0))
                            .height(Dimension::Px(ROW - 8.0))
                            .flex_shrink(0.0)
                            .background(source.clone()),
                    )
                } else {
                    col.child(row(i))
                };
            }
            WidgetApp::root(page(area(col, WIN.height)))
        });
        first_step(&mut h, middle());
        paint.set(Paint::Solid(Color::rgba(0xFF, 0x00, 0xAA, 0xFF)));
        wheel(&mut h, 40.0);
        assert_equals_full_repaint(&mut h, "colour change with a step");
        paint.set(Paint::Solid(row_color(4)));
        wheel(&mut h, -40.0);
        assert_equals_full_repaint(&mut h, "colour change with a step back");
    });
}

#[test]
fn content_removed_in_the_same_frame_leaves_no_trace() {
    on_main(|| {
        // The marker box is rebuilt as a different widget when the key flips:
        // the old one is removed in the frame that also scrolls, and the
        // frame still has to come out exact.
        let wide = Signal::new(true);
        let source = wide.clone();
        let mut h = mount(move || {
            let mut col = column().gap(8.0);
            for i in 0..40 {
                col = if i == 3 {
                    col.child(openapp_widget::dynamic(
                        source.clone(),
                        (),
                        |wide: &bool, _| {
                            container()
                                .width(Dimension::Px(if *wide { 220.0 } else { 60.0 }))
                                .height(Dimension::Px(ROW - 8.0))
                                .flex_shrink(0.0)
                                .background(Paint::Solid(Color::rgba(0xFF, 0x00, 0xAA, 0xFF)))
                        },
                    ))
                } else {
                    col.child(row(i))
                };
            }
            WidgetApp::root(page(area(col, WIN.height)))
        });
        first_step(&mut h, middle());
        wide.set(false);
        wheel(&mut h, 40.0);
        assert_equals_full_repaint(&mut h, "marker narrowed with a step");
        wide.set(true);
        wheel(&mut h, -27.0);
        assert_equals_full_repaint(&mut h, "marker widened with a step back");
    });
}

#[test]
fn ink_drawn_over_the_viewport_stays_where_it_is() {
    on_main(|| {
        let mut h = mount(|| {
            WidgetApp::root(
                stack().child(page(area(rows(40), WIN.height))).child(
                    container()
                        .width(Dimension::Px(90.0))
                        .height(Dimension::Px(50.0))
                        .background(Paint::Solid(Color::rgba(0x10, 0x10, 0x10, 0xC0))),
                ),
            )
        });
        // Away from the box, which takes the wheel where it lies.
        let at = Point::new(20.0, 280.0);
        first_step(&mut h, at);
        for dy in [40.0f32, 40.0, -80.0, 13.0] {
            let _ = h.scroll_at(at, 0.0, dy);
        }
        assert_equals_full_repaint(&mut h, "a translucent box over the rows");
    });
}

/// Paints two colours side by side under whatever is stacked on it.
struct TwoTone;
impl Renderable for TwoTone {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let half = bounds.size.height * 0.5;
        ctx.painter.fill_rect(
            openapp_geo::space::Rect::new(
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                half,
            ),
            &Paint::Solid(Color::rgba(0xC0, 0xE0, 0xFF, 0xFF)),
        );
        ctx.painter.fill_rect(
            openapp_geo::space::Rect::new(
                bounds.origin.x,
                bounds.origin.y + half,
                bounds.size.width,
                bounds.size.height - half,
            ),
            &Paint::Solid(Color::rgba(0xFF, 0xE0, 0xC0, 0xFF)),
        );
    }
}
impl Widget for TwoTone {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(WIN))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "TwoTone"
    }
}

#[test]
fn a_backdrop_that_is_not_one_colour_rules_the_move_out() {
    on_main(|| {
        let mut h = mount(|| {
            WidgetApp::root(
                stack().child(TwoTone).child(
                    container()
                        .width(Dimension::Px(WIN.width))
                        .height(Dimension::Px(WIN.height))
                        .body(area(rows(40), WIN.height)),
                ),
            )
        });
        first_step(&mut h, middle());
        wheel(&mut h, 40.0);
        let share = damage_share(&h);
        assert!(
            share > 0.6,
            "rows over a two-colour backdrop were moved (damage {share:.2}): the backdrop does not scroll"
        );
        assert_equals_full_repaint(&mut h, "rows over a two-colour backdrop");
        wheel(&mut h, 27.0);
        assert_equals_full_repaint(&mut h, "second step over the backdrop");
    });
}

#[test]
fn a_pinned_header_rules_the_move_out_and_stays_exact() {
    on_main(|| {
        let mut h = mount(|| {
            let mut col = column().gap(8.0);
            col = col.child(row(0));
            col = col.child(sticky(
                container()
                    .width(Dimension::Px(200.0))
                    .height(Dimension::Px(24.0))
                    .flex_shrink(0.0)
                    .background(Paint::Solid(Color::rgba(0x20, 0x40, 0xE0, 0xFF))),
            ));
            for i in 1..40 {
                col = col.child(row(i));
            }
            WidgetApp::root(page(area(col, WIN.height)))
        });
        first_step(&mut h, middle());
        for dy in [40.0f32, 40.0, 90.0, -30.0, 200.0] {
            wheel(&mut h, dy);
            assert_equals_full_repaint(&mut h, &format!("pinned header after {dy}"));
        }
    });
}

#[test]
fn hover_follows_the_content_under_a_still_pointer() {
    on_main(|| {
        let mut h = mount(|| {
            let mut col = column().gap(4.0);
            for i in 0..40 {
                col = col.child(button(format!("Row {i}")).flex_shrink(0.0));
            }
            WidgetApp::root(page(area(col, WIN.height)))
        });
        let at = Point::new(60.0, 150.0);
        let _ = h.mouse_move(at);
        let _ = h.tick();
        first_step(&mut h, at);
        for dy in [40.0f32, 40.0, 23.0, -60.0, 40.0] {
            let _ = h.scroll_at(at, 0.0, dy);
        }
        assert_equals_full_repaint(&mut h, "hovered rows under a still pointer");
    });
}

#[test]
fn a_viewport_inside_a_viewport_stays_exact() {
    on_main(|| {
        let mut h = mount(|| {
            let inner = container()
                .width(Dimension::Px(200.0))
                .height(Dimension::Px(120.0))
                .flex_shrink(0.0)
                .background(Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)))
                .body(area(rows(20), 120.0));
            let mut col = column().gap(8.0);
            for i in 0..4 {
                col = col.child(row(i));
            }
            col = col.child(inner);
            for i in 4..30 {
                col = col.child(row(i));
            }
            WidgetApp::root(page(area(col, WIN.height)))
        });
        let inner_at = Point::new(100.0, 230.0);
        let outer_at = Point::new(100.0, 40.0);
        first_step(&mut h, outer_at);
        let _ = h.scroll_at(outer_at, 0.0, -40.0);
        first_step(&mut h, inner_at);
        for (at, dy) in [
            (inner_at, 40.0f32),
            (inner_at, 40.0),
            (outer_at, 40.0),
            (outer_at, 40.0),
            (inner_at, 20.0),
            (outer_at, -30.0),
            (inner_at, 20.0),
            (outer_at, 60.0),
        ] {
            let _ = h.scroll_at(at, 0.0, dy);
            assert_equals_full_repaint(&mut h, &format!("nested, {dy} at {at:?}"));
        }
    });
}

#[test]
fn a_scroll_write_asks_for_a_frame() {
    on_main(|| {
        let mut h = plain();
        first_step(&mut h, middle());
        let _ = h.tick();
        assert!(
            !h.app_mut().window_needs_redraw(WindowId::MAIN),
            "premise: the window is idle after the step's frame"
        );
        // The offset moved, nothing was painted yet: the window must ask.
        let _ = h.dispatch_event(&openapp_platform::UiEvent::Scroll {
            pos: Point::new(WIN.width * 0.5, WIN.height * 0.5),
            delta_x: 0.0,
            delta_y: 40.0,
            modifiers: openapp_platform::Modifiers::NONE,
            phase: openapp_platform::ScrollPhase::Moved,
        });
        assert!(
            h.app_mut().window_needs_redraw(WindowId::MAIN),
            "a scroll write left the window idle: the moved content would never be shown"
        );
    });
}
