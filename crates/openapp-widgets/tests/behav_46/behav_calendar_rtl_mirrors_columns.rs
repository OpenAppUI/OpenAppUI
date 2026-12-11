//! ===========================================================================
//! **Under RTL the calendar mirrors its column axis: navigation and days.**
//! ===========================================================================
//!
//! Card `icon-aspect-size` (item 5). `CalendarView` never read the layout
//! direction: under RTL the previous-month arrow stayed at the LEFT pointing
//! left, the next-month arrow at the right, and the week ran Sunday → Saturday
//! left to right. An RTL reader's "back" is to the right: the previous-month
//! control sits at the right edge pointing right, the next-month control at the
//! left edge pointing left, the week runs right to left (Sunday at the right),
//! and the arrow keys step through the days the way they are drawn. One column
//! mapping in the widget's prepared geometry drives all of it.
//!
//! Observed through the real pipeline (`WidgetApp` → `HeadlessHarness`, real
//! clicks and key presses): which date a click selects, which month a header
//! click pages to, which day an arrow key moves to, and which way the painted
//! month chevrons point.
//!
//! RED before the card: under RTL a click on the first week's visual column 4
//! selected Thursday September 3, the right header cell paged FORWARD, and
//! ArrowRight stepped to the next day (drawn on the left once mirrored).
//! The chevrons only LOOKED right — the unswapped next-month `>` sat at the
//! right edge; the chevron arm guards that the swapped arrows are mirrored
//! too, not merely moved (moved alone, both would point inward).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Runtime, WidgetApp};
use openapp_widgets::{calendar_view, CalendarDate};

use crate::common::on_main;

const WIN: Size = Size {
    width: 280.0,
    height: 320.0,
};

/// The grid: 7 columns; 2 header rows (navigation, weekday names) + 6 weeks.
const COLS: f32 = 7.0;
const ROWS: f32 = 8.0;

fn mount(dir: LayoutDirection, selected: Signal<CalendarDate>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(calendar_view(selected.clone())))
        .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn calendar_bounds(h: &HeadlessHarness<WidgetApp>) -> Rect {
    let id = {
        let rt: &Runtime = h.app().runtime(WindowId::MAIN).expect("main runtime");
        let arena = rt.arena();
        let mut stack = vec![rt.root().expect("runtime has a root")];
        let mut found = None;
        while let Some(id) = stack.pop() {
            if let Some(w) = arena.get(id) {
                if w.type_name() == "CalendarView" {
                    found = Some(id);
                    break;
                }
                let mut ch = Vec::new();
                w.children(&mut ch);
                stack.extend(ch);
            }
        }
        found.expect("a CalendarView in the live arena")
    };
    h.widget_bounds(id).expect("committed bounds")
}

/// The rect of VISUAL column `col` (0 = leftmost), grid row `row` (0 = the
/// navigation header).
fn cell(b: Rect, col: u32, row: u32) -> Rect {
    let (w, hh) = (b.size.width / COLS, b.size.height / ROWS);
    Rect {
        origin: Point::new(b.origin.x + col as f32 * w, b.origin.y + row as f32 * hh),
        size: Size {
            width: w,
            height: hh,
        },
    }
}

fn centre(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

fn ymd(y: i32, m: u8, d: u8) -> CalendarDate {
    CalendarDate::from_ymd(y, m, d)
}

/// September 2026 starts on a Tuesday (weekday column 2). Under RTL the week
/// runs right to left, so September 1 sits in VISUAL column 4 of the first
/// week row — and a click there selects it.
#[test]
fn rtl_day_grid_runs_right_to_left() {
    on_main(|| {
        let selected = Signal::new(ymd(2026, 9, 18));
        let mut h = mount(LayoutDirection::Rtl, selected.clone());
        let b = calendar_bounds(&h);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 4, 2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            selected.get(),
            ymd(2026, 9, 1),
            "under RTL the first week's visual column 4 is Tuesday September 1"
        );
        // Saturday September 5 is the LEFTMOST cell of that row.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 0, 2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(selected.get(), ymd(2026, 9, 5), "RTL: Saturday is leftmost");
    });
}

/// Under RTL the right header cell is "previous month" and the left one is
/// "next month".
#[test]
fn rtl_header_pages_back_on_the_right() {
    on_main(|| {
        let selected = Signal::new(ymd(2026, 9, 18));
        let mut h = mount(LayoutDirection::Rtl, selected.clone());
        let b = calendar_bounds(&h);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 6, 0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        // August 2026 starts on a Saturday: under RTL, visual column 0 of the
        // first week row.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 0, 2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            selected.get(),
            ymd(2026, 8, 1),
            "under RTL the right header arrow pages BACK to August"
        );
        // Two pages forward from August: October 2026 starts on a Thursday —
        // visual column 2 under RTL.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 0, 0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 0, 0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 2, 2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            selected.get(),
            ymd(2026, 10, 1),
            "under RTL the left header arrow pages FORWARD"
        );
    });
}

/// The arrow keys move the selection the way the grid is drawn: under RTL
/// ArrowRight steps to the day on the RIGHT — the previous day.
#[test]
fn rtl_arrow_keys_follow_the_mirrored_grid() {
    on_main(|| {
        let selected = Signal::new(ymd(2026, 9, 18));
        let mut h = mount(LayoutDirection::Rtl, selected.clone());
        let b = calendar_bounds(&h);
        // Friday September 18: week row 2 (grid row 4), weekday column 5 →
        // visual column 1 under RTL. Clicking it focuses the calendar.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = cell(b, 1, 4);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let _ = h.click_at(centre(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            selected.get(),
            ymd(2026, 9, 18),
            "precondition: the click hit the 18th"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            selected.get(),
            ymd(2026, 9, 17),
            "under RTL ArrowRight moves to the day drawn on the right: the 17th"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowLeft;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowLeft;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            selected.get(),
            ymd(2026, 9, 19),
            "under RTL ArrowLeft moves to the day drawn on the left: the next day"
        );
    });
}

/// Which way the chevron painted in a header cell points: `true` when its apex
/// (the ink on the glyph's middle row) is RIGHT of its arm ends (the ink on its
/// top row).
fn chevron_points_right(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> bool {
    let (pw, _) = h.physical_size();
    let sf = pw as f32 / WIN.width;
    let (x0, x1) = (
        (r.origin.x * sf) as u32,
        ((r.origin.x + r.size.width) * sf) as u32,
    );
    let (y0, y1) = (
        (r.origin.y * sf) as u32,
        ((r.origin.y + r.size.height) * sf) as u32,
    );
    let fb = h.framebuffer_rgba();
    let ink = |x: u32, y: u32| {
        let i = ((y * pw + x) * 4) as usize;
        let (r, g, b) = (fb[i] as u32, fb[i + 1] as u32, fb[i + 2] as u32);
        (r + g + b) / 3 < 110
    };
    let rows: Vec<(u32, Vec<u32>)> = (y0..y1)
        .map(|y| (y, (x0..x1).filter(|&x| ink(x, y)).collect::<Vec<_>>()))
        .filter(|(_, xs)| !xs.is_empty())
        .collect();
    assert!(!rows.is_empty(), "no chevron ink in header cell {r:?}");
    let mean = |xs: &[u32]| xs.iter().sum::<u32>() as f32 / xs.len() as f32;
    let top = mean(&rows[0].1);
    let mid = mean(&rows[rows.len() / 2].1);
    mid > top
}

/// The previous-month chevron points "back" in the reading direction: left
/// under LTR (at the left edge), right under RTL (at the right edge).
#[test]
fn previous_month_chevron_points_back_in_the_reading_direction() {
    on_main(|| {
        for (dir, prev_col, next_col) in
            [(LayoutDirection::Ltr, 0, 6), (LayoutDirection::Rtl, 6, 0)]
        {
            let mut h = mount(dir, Signal::new(ymd(2026, 9, 18)));
            let b = calendar_bounds(&h);
            let prev_right = chevron_points_right(&mut h, cell(b, prev_col, 0));
            let next_right = chevron_points_right(&mut h, cell(b, next_col, 0));
            let rtl = dir == LayoutDirection::Rtl;
            assert_eq!(
                prev_right,
                rtl,
                "{dir:?}: the previous-month chevron (column {prev_col}) must point \
                 {}",
                if rtl { "right" } else { "left" }
            );
            assert_eq!(
                next_right,
                !rtl,
                "{dir:?}: the next-month chevron (column {next_col}) must point \
                 {}",
                if rtl { "left" } else { "right" }
            );
        }
    });
}
