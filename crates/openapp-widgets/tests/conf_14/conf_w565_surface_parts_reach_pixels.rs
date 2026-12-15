//! **w5-65 — every new surface axis reaches the pixels.**
//!
//! The conf_3 arm `surface_painters_without_any_style_axis` named six widgets
//! that paint a surface but expose no override path. w5-65 gave each the axis
//! its surface calls for: ScrollArea `track_style` / `thumb_style`, Avatar
//! `impl Styleable` (its disc), DockPanel `header_style`, ReorderableColumn
//! `lift_style`, SheetView `cell_style` / `header_style` / `grid_rule_style`.
//! A builder whose value never reaches the screen is a documented-but-silent
//! door, so each one is declared here with a SENTINEL colour (no theme or
//! palette carries it), the widget is mounted through the real runtime (and,
//! for the lift, really dragged), and the framebuffer is scanned for it.
//!
//! Card `w5-122` adds the TimePicker's `active_field_style`: its fill and its
//! text ink, on a picker the keyboard focused (the mark shows only then).
//!
//! One failure line per (widget, part) whose sentinel never reached the
//! pixels. The stock looks are pinned elsewhere (their goldens, the
//! virtualization / gridline observables, and the 4x before/after dumps of
//! the card): an unstyled axis changes nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{
    HairlineStyle, InkSurfaceStyle, Sizable, Styled, SurfaceStyle, Widget, WidgetApp,
};
use openapp_widgets::{
    avatar, column, container, dock_area, dock_panel, reorderable_column, scroll_area, spacer_of,
    text, DockAxis, DockLayout, DockNode, ScrollbarMode, SheetView,
};

const WIN: Size = Size {
    width: 360.0,
    height: 240.0,
};

/// Sentinels: saturated, off-palette, distinct from each other.
const S1: Color = Color::rgb(0x12, 0xE4, 0x7B);
const S2: Color = Color::rgb(0xE4, 0x12, 0xB8);
const S3: Color = Color::rgb(0x7B, 0x21, 0xE4);

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let app = WidgetApp::new(move || WidgetApp::root(column().child_boxed(build())));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

/// How many framebuffer pixels carry `c` (per channel within 2).
fn count(h: &mut HeadlessHarness<WidgetApp>, c: Color) -> usize {
    let fb = h.framebuffer_rgba();
    fb.chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(c.r()) <= 2 && p[1].abs_diff(c.g()) <= 2 && p[2].abs_diff(c.b()) <= 2
        })
        .count()
}

fn sheet() -> SheetView {
    let model = openapp_model::SparseGridModel::new();
    model.set_cell(
        openapp_model::CellAddr::new(1, 1),
        openapp_model::CellContent::Value(openapp_model::CellValue::Text("cell".into())),
    );
    SheetView::new(model)
        .row_axis(openapp_grid::engine::AxisMetrics::new(6, 24.0))
        .col_axis(openapp_grid::engine::AxisMetrics::new(4, 60.0))
        .width(320.0)
        .height(200.0)
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=each w5-65 surface axis (ScrollArea track/thumb, Avatar disc, DockPanel header, ReorderableColumn lift, SheetView cell/header/grid rule, and w5-122's TimePicker active field on a keyboard-focused picker) is declared with an off-palette sentinel and the sentinel is found in the framebuffer of the really mounted (and, for the lift, really dragged) widget
#[test]
fn every_new_surface_axis_reaches_the_pixels() {
    crate::common::on_main(|| {
        let mut failures = Vec::new();
        let mut check = |what: &str, found: usize| {
            if found == 0 {
                failures.push(format!(
                    "{what}: the declared sentinel never reached the pixels"
                ));
            }
        };

        // ScrollArea — the bar is always shown so no scroll input is needed.
        let mut h = mount(|| {
            Box::new(
                scroll_area(column().child(text("a")).child(spacer_of(900.0)))
                    .show_scrollbar(ScrollbarMode::Always)
                    .track_style(SurfaceStyle::new().background(S1))
                    .thumb_style(SurfaceStyle::new().background(S2))
                    .width(200.0)
                    .height(200.0),
            )
        });
        check("ScrollArea track_style", count(&mut h, S1));
        check("ScrollArea thumb_style", count(&mut h, S2));

        // Avatar — its disc through the STYLE axis.
        let mut h = mount(|| Box::new(avatar("JS").size(64.0).background(S1)));
        check("Avatar .background (Styleable disc)", count(&mut h, S1));

        // DockPanel — the title header.
        let mut h = mount(|| {
            let tree = DockLayout::Split {
                axis: DockAxis::Horizontal,
                children: [
                    openapp_widgets::DockPanelId::named("1"),
                    openapp_widgets::DockPanelId::named("2"),
                ]
                .into_iter()
                .map(|id| DockNode::new(DockLayout::leaf(id), 1.0))
                .collect(),
            };
            Box::new(
                dock_area(tree)
                    .panel(
                        dock_panel(openapp_widgets::DockPanelId::named("1"), text("left"))
                            .title("A")
                            .header_style(SurfaceStyle::new().background(S1)),
                    )
                    .panel(
                        dock_panel(openapp_widgets::DockPanelId::named("2"), text("right"))
                            .title("B"),
                    )
                    .width(340.0)
                    .height(200.0),
            )
        });
        check("DockPanel header_style", count(&mut h, S1));

        // ReorderableColumn — the PICKED row's lift, under a real drag.
        let mut h = mount(|| {
            Box::new(
                reorderable_column(
                    Signal::new(vec![1u32, 2, 3]),
                    |x: &u32| *x,
                    |x: &u32| container().width(300.0).body(text(format!("item {x}"))),
                )
                .row_height(28.0)
                .lift_style(SurfaceStyle::new().background(S1)),
            )
        });
        let before = count(&mut h, S1);
        let at = Point::new(20.0, 14.0);
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: at,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        for dy in [4.0, 8.0, 12.0] {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 14.0 + dy),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let lifted = count(&mut h, S1);
        check(
            &format!("ReorderableColumn lift_style (at rest {before} px — the lift is the picked row's only)"),
            if before == 0 { lifted } else { 0 },
        );

        // SheetView — cells, header cells, gridlines.
        let mut h = mount(|| Box::new(sheet().cell_style(InkSurfaceStyle::new().background(S1))));
        check("SheetView cell_style", count(&mut h, S1));
        let mut h = mount(|| Box::new(sheet().header_style(InkSurfaceStyle::new().background(S2))));
        check("SheetView header_style", count(&mut h, S2));
        let mut h = mount(|| Box::new(sheet().grid_rule_style(HairlineStyle::new().color(S3))));
        check("SheetView grid_rule_style", count(&mut h, S3));
        // Card w5-122: the active field's mark and its text ink, on a picker
        // the keyboard focused.
        let mut h = mount(|| {
            Box::new(
                openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::from_hms(
                    14, 5, 0,
                )))
                .width(160.0)
                .active_field_style(InkSurfaceStyle::new().background(S1).color(S2)),
            )
        });
        let _ = h.press_key(openapp_platform::Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check("TimePicker active_field_style (fill)", count(&mut h, S1));
        check("TimePicker active_field_style (ink)", count(&mut h, S2));

        let mut h = mount(|| {
            Box::new(
                openapp_widgets::calendar_view(Signal::new(
                    openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                ))
                .selected_day_style(InkSurfaceStyle::new().background(S1).color(S2)),
            )
        });
        check("CalendarView selected_day_style (fill)", count(&mut h, S1));
        check("CalendarView selected_day_style (ink)", count(&mut h, S2));

        assert!(failures.is_empty(), "[w5-65]\n{}", failures.join("\n"));
    });
}
