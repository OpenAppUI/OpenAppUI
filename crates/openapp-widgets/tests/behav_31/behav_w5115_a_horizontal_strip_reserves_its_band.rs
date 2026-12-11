//! **w5-115 — a horizontal Interactive strip reserves its band.**
//!
//! Measured on sniff b4e455d9f before this card: a 12 px Interactive strip
//! paints OVER the content and takes the pointer while it is shown. On a
//! viewport exactly as tall as its rows with its columns overflowing (an
//! unsized SheetView, a horizontal ScrollArea that hugs its rows, a CodeArea of
//! N lines) the last row lies under the bottom strip and nothing can scroll it
//! out: a press on its lower half goes to the bar.
//!
//! The rule (ruled (B), 2026-09-29): while a viewport's horizontal axis
//! overflows and its bar is Interactive with a mode other than `Never`, the
//! content has a TRAILING BAND of vertical scroll range, the strip's
//! thickness, and a reveal stops clear of it (a reveal inset); a viewport that
//! sizes itself from its rows adds the band to its natural height. Paint and
//! hit keep the full body. The band is stated once, by the viewport's
//! declaration, and read through its controller
//! (`ScrollController::horizontal_bar_band`).
//!
//! Pinned elsewhere: the vertical overlay stays (R2 — w5-14c
//! `a_hidden_thumb_takes_no_pointer`, `a_strip_press_moves_no_focus`, w6-05a
//! `a_pointer_over_a_shown_scrollbar_hovers_no_row`); the vertical track still
//! ends where the horizontal strip begins (w5-110
//! `the_two_tracks_never_share_the_corner`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::time::Duration;

use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::{MapTreeModel, Selection, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{ScrollbarMode, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    button, code_area, column, container, scroll_area, ScrollController, SheetView, TreeCell,
};

use crate::common::on_main;

const ROW: f32 = 20.0;
const HEADER: f32 = 22.0;

thread_local! {
    static CLICKS: Cell<u32> = const { Cell::new(0) };
}

fn clicks() -> u32 {
    CLICKS.with(Cell::get)
}

fn harness(
    window: Size,
    dir: LayoutDirection,
    root: impl Fn() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    install_default_text_model_registry_factory();
    CLICKS.with(|c| c.set(0));
    let app = WidgetApp::new(move || WidgetApp::root(column().child_boxed(root())));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = window;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    if dir == LayoutDirection::Rtl {
        let w = h.window_id();
        h.app_mut().set_layout_direction(w, LayoutDirection::Rtl);
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The first mounted node whose type is `name` (its path's last segment).
fn node(h: &HeadlessHarness<WidgetApp>, name: &str) -> WidgetId {
    let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
    let arena = rt.arena();
    let (generic, plain) = (format!("::{name}<"), format!("::{name}"));
    let root = rt.root().expect("a root");
    std::iter::once(root)
        .chain(rt.descendants(root))
        .find(|id| {
            arena.get(*id).is_some_and(|w| {
                let tn = w.type_name();
                tn == name || tn.contains(&generic) || tn.ends_with(&plain)
            })
        })
        .unwrap_or_else(|| panic!("a mounted {name}"))
}

/// `(bounds, body, bar shown, vertical (track, thumb), horizontal (track,
/// thumb))` of the viewport `id` declared.
type Bars = (Rect, Rect, bool, Option<(Rect, Rect)>, Option<(Rect, Rect)>);

fn bars(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Bars {
    let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
    let bounds = h.widget_bounds(id).expect("laid out");
    let body = crate::scroll_geometry_fixture::body(rt, id).expect("a declared viewport");
    let (shown, [v, hz]) = crate::scroll_geometry_fixture::bars(rt, id).expect("a declared bar");
    (bounds, body, shown, v, hz)
}

fn offset(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
) -> openapp_geo::space::Point<openapp_geo::space::Content> {
    h.app()
        .runtime(h.window_id())
        .expect("the app's runtime")
        .scroll_viewport_offset_for_test(id)
        .expect("a declared viewport")
}

fn let_it_hide(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.advance(Duration::from_secs(3));
    h.tick();
}

/// An unsized sheet of `rows` × 12 columns of 80 px (the columns overflow
/// any window under 1004 px).
fn sheet(rows: usize, selection: Signal<Selection2D>) -> SheetView {
    SheetView::new(SparseGridModel::new())
        .row_axis(AxisMetrics::new(rows, ROW))
        .col_axis(AxisMetrics::new(12, 80.0))
        .selection(selection)
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=a sheet that sizes itself from its rows adds the band when its columns overflow: its last row is not under its shown strip, and a press on that row's lower half picks its cell (LTR and RTL)
#[test]
fn an_unsized_sheet_keeps_its_last_row_clear_of_its_shown_strip() {
    on_main(|| {
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let sel: Signal<Selection2D> = Signal::new(Selection2D::default());
            let s = sel.clone();
            let mut h = harness(
                Size {
                    width: 400.0,
                    height: 400.0,
                },
                dir,
                move || Box::new(sheet(3, s.clone())),
            );
            let id = node(&h, "SheetView");
            let (_, body, shown, _, hz) = bars(&h, id);
            let Some((track, _)) = hz.filter(|_| shown) else {
                failures.push(format!("{dir:?}: precondition — the horizontal strip is shown (shown {shown}, bar {hz:?})"));
                continue;
            };
            let last_bottom = body.origin.y + 3.0 * ROW;
            if last_bottom > track.origin.y + 0.5 {
                failures.push(format!(
                    "{dir:?}: the last row's bottom {last_bottom} lies under the shown strip (its top {}), body {body:?}",
                    track.origin.y
                ));
            }
            let at = Point::new(body.origin.x + body.size.width * 0.5, last_bottom - 3.0);
            h.mouse_down(at);
            h.mouse_up(at);
            h.tick();
            let active = sel.peek().active();
            if active.row != 2 {
                failures.push(format!("{dir:?}: a press on the last row's lower half must pick a cell of row 2; the active cell is {active:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-115] sheet:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=a horizontal ScrollArea exactly as tall as its rows gains the band of vertical range: scrolled to its end (programmatically, or by the wheel) its last row's lower half is clear of the strip and a press there clicks the row (LTR and RTL)
#[test]
fn a_horizontal_scroll_area_that_hugs_its_rows_lets_its_last_row_be_pressed() {
    on_main(|| {
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for by_wheel in [false, true] {
                let ctrl = ScrollController::new();
                let c = ctrl.clone();
                let mut h = harness(
                    Size {
                        width: 400.0,
                        height: 400.0,
                    },
                    dir,
                    move || {
                        let mut rows = column();
                        for i in 0..5 {
                            let b = button(format!("row {i}")).width(800.0).height(30.0);
                            b.clicked().listen(|_| CLICKS.with(|c| c.set(c.get() + 1)));
                            rows = rows.child(b);
                        }
                        Box::new(
                            container().width(300.0).height(150.0).body(
                                scroll_area(rows)
                                    .with_controller(c.clone())
                                    .horizontal(true)
                                    .show_scrollbar(ScrollbarMode::Always),
                            ),
                        )
                    },
                );
                let id = node(&h, "ScrollArea");
                if by_wheel {
                    let (_, body, ..) = bars(&h, id);
                    let _ = openapp_widgets_testkit::wheel(
                        &mut h,
                        Point::new(body.origin.x + 100.0, body.origin.y + 50.0),
                        0.0,
                        400.0,
                    );
                } else {
                    ctrl.scroll_to_bottom();
                }
                h.tick();
                let (_, body, _, vt, hz) = bars(&h, id);
                let Some((track, _)) = hz else {
                    failures.push(format!(
                        "{dir:?}: precondition — the horizontal axis overflows"
                    ));
                    continue;
                };
                let o = offset(&h, id);
                // The bar's range is the range the user can scroll: at the
                // end of the band's range the vertical thumb reaches its
                // track's end.
                match vt {
                    Some((vtrack, vthumb)) if ((vthumb.origin.y + vthumb.size.height) - (vtrack.origin.y + vtrack.size.height)).abs() < 0.5 => {}
                    other => failures.push(format!(
                        "{dir:?}: scrolled to the end of the band's range (offset {o:?}), the vertical bar must exist and its \
                         thumb reach its track's end: {other:?}"
                    )),
                }
                // The last row spans content 120 .. 150; its lower half in the
                // window, scrolled by `o`.
                let y = body.origin.y + 150.0 - o.y - 4.0;
                let x = body.origin.x + body.size.width * 0.5;
                let under = y >= track.origin.y - 0.5;
                h.mouse_down(Point::new(x, y));
                h.mouse_up(Point::new(x, y));
                h.tick();
                if under || clicks() != 1 {
                    failures.push(format!(
                        "{dir:?} ({}): the last row's lower half at y {y} {} the strip (its top {}); clicks {}; offset {o:?}",
                        if by_wheel { "wheel" } else { "scroll_to_bottom" },
                        if under { "lies under" } else { "is clear of" },
                        track.origin.y,
                        clicks()
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-115] horizontal ScrollArea:\n{}",
            failures.join("\n")
        );
    });
}

/// `(harness, the CodeArea's id, its line height, its text)` of a CodeArea
/// exactly `lines` lines tall, its first line overflowing.
fn code_of(lines: usize) -> (HeadlessHarness<WidgetApp>, WidgetId, f32, String) {
    let text = std::iter::once("x".repeat(200))
        .chain((1..lines).map(|i| format!("line {i}")))
        .collect::<Vec<_>>()
        .join("\n");
    // Phase 1 — the line height, off the committed extent.
    let t = text.clone();
    let h = harness(
        Size {
            width: 400.0,
            height: 600.0,
        },
        LayoutDirection::Ltr,
        move || {
            Box::new(
                code_area(EditHistory::new(openapp_text::GapBuffer::from(t.clone())))
                    .width(300.0)
                    .height(400.0),
            )
        },
    );
    let id = node(&h, "CodeArea");
    let content = h
        .app()
        .runtime(h.window_id())
        .expect("the app's runtime")
        .scroll_viewport_content_for_test(id)
        .expect("a committed extent");
    let lh = content.height / lines as f32;
    let t = text.clone();
    let h = harness(
        Size {
            width: 400.0,
            height: 600.0,
        },
        LayoutDirection::Ltr,
        move || {
            Box::new(
                code_area(EditHistory::new(openapp_text::GapBuffer::from(t.clone())))
                    .width(300.0)
                    .height(lh * lines as f32),
            )
        },
    );
    let id = node(&h, "CodeArea");
    (h, id, lh, text)
}

fn caret_line(h: &HeadlessHarness<WidgetApp>, id: WidgetId, text: &str) -> usize {
    let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
    let arena = rt.arena();
    let w = arena.get(id).expect("mounted");
    let caret = (w as &dyn std::any::Any)
        .downcast_ref::<openapp_widgets::CodeArea<EditHistory<openapp_text::GapBuffer>>>()
        .expect("a CodeArea over EditHistory<openapp_text::GapBuffer>")
        .handle()
        .caret();
    text[..caret.min(text.len())].matches('\n').count()
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=a CodeArea exactly N lines tall with a long line: the keyboard reveals its last line clear of the strip, and scrolled to its end a press on the last line's lower half puts the caret there
#[test]
fn a_code_area_of_n_lines_keeps_its_last_line_reachable_past_its_strip() {
    on_main(|| {
        let mut failures = Vec::new();
        const N: usize = 4;
        // (a) the keyboard: Down to the last line reveals it clear.
        let (mut h, id, lh, text) = code_of(N);
        let (_, body, ..) = bars(&h, id);
        let at = Point::new(body.origin.x + 20.0, body.origin.y + lh * 0.5);
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        for _ in 1..N {
            h.press_key(Key::ArrowDown);
        }
        h.tick();
        let (_, body, _, _, hz) = bars(&h, id);
        match hz {
            None => {
                failures.push("precondition — the long line overflows the CodeArea".to_string())
            }
            Some((track, _)) => {
                let o = offset(&h, id);
                let bottom = body.origin.y + N as f32 * lh - o.y;
                if caret_line(&h, id, &text) != N - 1 || bottom > track.origin.y + 0.5 {
                    failures.push(format!(
                        "the keyboard on the last line: caret line {}, the line's bottom {bottom} vs the strip's top {} (offset {o:?})",
                        caret_line(&h, id, &text),
                        track.origin.y
                    ));
                }
            }
        }
        // (b) the pointer: scrolled to the end, a press on the last line's
        // lower half puts the caret on it.
        let (mut h, id, lh, text) = code_of(N);
        h.app()
            .runtime(h.window_id())
            .expect("the app's runtime")
            .scroll_viewport_scroll_to_for_test(
                id,
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 1.0e6),
            );
        h.tick();
        let (_, body, ..) = bars(&h, id);
        let o = offset(&h, id);
        let at = Point::new(
            body.origin.x + 20.0,
            body.origin.y + N as f32 * lh - o.y - 3.0,
        );
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        if caret_line(&h, id, &text) != N - 1 {
            failures.push(format!(
                "scrolled to the end (offset {o:?}), a press on the last line's lower half at y {} puts the caret on line {}, not {}",
                at.y,
                caret_line(&h, id, &text),
                N - 1
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-115] CodeArea:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=the keyboard reveal on a sheet as tall as four rows with its columns overflowing: Down to the fourth row stops with it clear of the strip
#[test]
fn a_sheet_reveals_a_row_at_its_bottom_clear_of_its_strip() {
    on_main(|| {
        let sel: Signal<Selection2D> = Signal::new(Selection2D::default());
        let s = sel.clone();
        let mut h = harness(
            Size {
                width: 400.0,
                height: 400.0,
            },
            LayoutDirection::Ltr,
            move || Box::new(sheet(10, s.clone()).width(360.0).height(HEADER + 4.0 * ROW)),
        );
        let id = node(&h, "SheetView");
        let (_, body, ..) = bars(&h, id);
        let at = Point::new(body.origin.x + 30.0, body.origin.y + ROW * 0.5);
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        for _ in 0..3 {
            h.press_key(Key::ArrowDown);
        }
        h.tick();
        let (_, body, _, _, hz) = bars(&h, id);
        let (track, _) = hz.expect("precondition — the columns overflow");
        let o = offset(&h, id);
        let active = sel.peek().active();
        let bottom = body.origin.y + (active.row as f32 + 1.0) * ROW - o.y;
        assert!(
            active.row == 3 && bottom <= track.origin.y + 0.5,
            "[w5-115] Down to row 3 must reveal it clear of the strip: active {active:?}, its bottom {bottom} vs the strip's top {} \
             (offset {o:?})",
            track.origin.y
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=pin; mechanism=ColumnView's horizontal bar is an Indicator: it lets the pointer through, reserves no band, and a press on its last row's lower half inside the shown Indicator strip picks that row
#[test]
fn a_press_under_column_views_shown_indicator_picks_the_row() {
    on_main(|| {
        let sel: Signal<Selection<u32>> = Signal::new(Selection::default());
        let s = sel.clone();
        let ctrl_slot: std::rc::Rc<std::cell::RefCell<Option<ScrollController>>> =
            std::rc::Rc::default();
        let sink = std::rc::Rc::clone(&ctrl_slot);
        let mut h = harness(
            Size {
                width: 400.0,
                height: 400.0,
            },
            LayoutDirection::Ltr,
            move || {
                let mut model = MapTreeModel::new(0u32, "root".to_owned());
                for id in 1..=10u32 {
                    model.insert_child(0, id, format!("row {id}")).unwrap();
                }
                for id in 101..=110u32 {
                    model.insert_child(1, id, format!("child {id}")).unwrap();
                }
                let view = openapp_widgets::column_view(model, TreeCell::display)
                    .selection(s.clone())
                    .width(300.0)
                    .height(4.5 * 22.0);
                *sink.borrow_mut() = Some(view.controller().clone());
                Box::new(view)
            },
        );
        // Open node 1's column: two columns (400 px) overflow 300.
        sel.set(Selection::single(1u32));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = node(&h, "ColumnView");
        let (_, body, shown, _, hz) = bars(&h, id);
        let (track, _) = hz.expect("precondition — the two columns overflow the view");
        // The band the declaration committed — what a self-sizing reader would add.
        let controller_band = ctrl_slot
            .borrow()
            .as_ref()
            .expect("built")
            .horizontal_bar_band();
        let at = Point::new(
            body.origin.x + 30.0,
            track.origin.y + track.size.height * 0.5,
        );
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let picked = sel.peek().anchor().copied();
        assert!(
            shown && controller_band.abs() < 0.5 && picked == Some(5),
            "[w5-115] ColumnView's Indicator (shown {shown}) reserves no band ({controller_band}) and lets a press inside it \
             pick the row beneath: picked {picked:?}, want Some(5)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=the band is a function of "overflows or not" only and equals the painted strip: a self-sizing sheet is one band taller at any overflowing width and not at a fitting one; a Never bar reserves none; an Auto bar's band stays while it is hidden
#[test]
fn the_band_depends_on_overflow_only_and_a_never_bar_reserves_none() {
    on_main(|| {
        let mut failures = Vec::new();
        let height_at = |width: f32| {
            let mut h = harness(
                Size {
                    width,
                    height: 400.0,
                },
                LayoutDirection::Ltr,
                || Box::new(sheet(3, Signal::new(Selection2D::default()))),
            );
            let id = node(&h, "SheetView");
            let (bounds, _, _, _, hz) = bars(&h, id);
            let shown_height = bounds.size.height;
            let_it_hide(&mut h);
            let hidden_height = h.widget_bounds(id).expect("laid out").size.height;
            (shown_height, hidden_height, hz.map(|(t, _)| t.size.height))
        };
        let (fit, _, fit_bar) = height_at(1200.0);
        let (wide, wide_hidden, wide_bar) = height_at(400.0);
        let (narrow, _, _) = height_at(300.0);
        if fit_bar.is_some() || (fit - (HEADER + 3.0 * ROW)).abs() > 0.5 {
            failures.push(format!(
                "fitting columns: no strip ({fit_bar:?}) and the rows' own height {} — got {fit}",
                HEADER + 3.0 * ROW
            ));
        }
        match wide_bar {
            None => failures.push("precondition — at 400 px the columns overflow".to_string()),
            Some(strip) => {
                if (wide - fit - strip).abs() > 0.5 {
                    failures.push(format!("overflowing columns: the sheet is one band taller — the band {} must equal the painted strip {strip}", wide - fit));
                }
            }
        }
        if (narrow - wide).abs() > 0.5 {
            failures.push(format!("the band depends on overflowing, not on how far: 400 px → {wide}, 300 px → {narrow}"));
        }
        if (wide_hidden - wide).abs() > 0.5 {
            failures.push(format!(
                "an Auto bar's band stays while it is hidden: shown {wide}, hidden {wide_hidden}"
            ));
        }
        // A Never bar reserves no band.
        let mut h = harness(
            Size {
                width: 400.0,
                height: 400.0,
            },
            LayoutDirection::Ltr,
            || {
                Box::new(
                    container().width(300.0).height(150.0).body(
                        scroll_area(button("wide").width(800.0).height(150.0))
                            .horizontal(true)
                            .show_scrollbar(ScrollbarMode::Never),
                    ),
                )
            },
        );
        let id = node(&h, "ScrollArea");
        let (_, body, ..) = bars(&h, id);
        let viewport = h
            .app()
            .runtime(h.window_id())
            .expect("the app's runtime")
            .scroll_viewport_viewport_for_test(id)
            .expect("committed");
        if (viewport.height - body.size.height).abs() > 0.5 {
            failures.push(format!(
                "a Never bar reserves no band: body {} vs scroll viewport {}",
                body.size.height, viewport.height
            ));
        }
        let _ = h.tick();
        assert!(
            failures.is_empty(),
            "[w5-115] the band:\n{}",
            failures.join("\n")
        );
    });
}

/// A 400 × 400 window holding an unsized sheet of 3 rows whose 12 columns
/// overflow, before any frame.
fn unticked_sheet() -> (HeadlessHarness<WidgetApp>, WidgetId) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let app = WidgetApp::new(|| {
        WidgetApp::root(column().child(sheet(3, Signal::new(Selection2D::default()))))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 400.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.tick();
    let id = node(&h, "SheetView");
    (h, id)
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=the convergence frame, RED and named (closer w5-112): a self-sizing sheet whose columns overflow must paint its SETTLED height in its first painted frame — today the band is stated by its first commit and its measure (which cannot ask "do I overflow at my final width") takes it one frame later
#[test]
fn a_self_sizing_sheet_paints_its_settled_height_in_its_first_frame() {
    on_main(|| {
        let (mut h, id) = unticked_sheet();
        let first = h.widget_bounds(id).expect("laid out").size.height;
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rest = h.widget_bounds(id).expect("laid out").size.height;
        assert!(
            (first - rest).abs() < 0.5,
            "[w5-115 → w5-112] a self-sizing sheet whose columns overflow paints {first} px in its first frame and \
             {rest} px at rest — the band its first commit states reaches its measure one frame later"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=pin; mechanism=after its one convergence frame a self-sizing sheet moves no more: its height holds frame after frame, and across a resize that keeps its columns overflowing (the band is a function of "overflows or not" only)
#[test]
fn after_its_convergence_frame_a_self_sizing_sheet_moves_no_more() {
    on_main(|| {
        let (mut h, id) = unticked_sheet();
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rest = h.widget_bounds(id).expect("laid out").size.height;
        let mut heights = Vec::new();
        for _ in 0..3 {
            h.tick();
            heights.push(h.widget_bounds(id).expect("laid out").size.height);
        }
        for width in [350.0, 300.0, 400.0] {
            h.resize(Size {
                width,
                height: 400.0,
            });
            for _ in 0..3 {
                h.tick();
                heights.push(h.widget_bounds(id).expect("laid out").size.height);
            }
        }
        assert!(
            heights.iter().all(|x| (x - rest).abs() < 0.5),
            "[w5-115] after its convergence frame the sheet's height ({rest}) must hold, still and across resizes \
             that keep its columns overflowing (400 → 350 → 300 → 400): {heights:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=guard; mechanism=w5-81's appearance rule survives the band: a CodeArea whose long line starts to overflow after its first paint (its width is known from the paint) flashes its bar — the band that appears with the overflow changes the scroll viewport, not the body, so it is no resize
#[test]
fn a_code_area_whose_line_starts_to_overflow_flashes_its_bar_as_its_band_appears() {
    on_main(|| {
        let (h, id, _, _) = code_of(4);
        let (_, body, shown, _, hz) = bars(&h, id);
        let band = body.size.height
            - h.app()
                .runtime(h.window_id())
                .expect("the app's runtime")
                .scroll_viewport_viewport_for_test(id)
                .expect("committed")
                .height;
        assert!(
            hz.is_some() && band > 0.0 && shown,
            "[w5-115 / w5-81] the long line overflows (bar {hz:?}), its band is reserved ({band}), and the Auto bar \
             flashes as the overflow starts: shown {shown}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLLBAR-BAND × L8; kind=mechanism-witness; mechanism=the band is empty by the rule: with the bar hidden, a self-sizing sheet paints no ink of its own in the band under its last row (no gridline or header divider says "a row is here") — every pixel of the band is the ground, light and dark
#[test]
fn a_self_sizing_sheets_band_holds_no_ink_while_its_bar_is_hidden() {
    on_main(|| {
        let mut failures = Vec::new();
        for dark in [false, true] {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let theme = if dark {
                openapp_style::Theme::dark()
            } else {
                openapp_style::Theme::light()
            };
            let app = WidgetApp::new(|| {
                WidgetApp::root(column().child(sheet(3, Signal::new(Selection2D::default()))))
            })
            .theme(Signal::new(theme));
            let win = Size {
                width: 400.0,
                height: 200.0,
            };
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = win;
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
            let_it_hide(&mut h);
            let id = node(&h, "SheetView");
            let b = h.widget_bounds(id).expect("laid out");
            let rows_bottom = b.origin.y + HEADER + 3.0 * ROW;
            let band_h = b.origin.y + b.size.height - rows_bottom;
            if band_h < 4.0 {
                failures.push(format!("dark {dark}: precondition — the sheet reserves its band ({band_h} px under its rows)"));
                continue;
            }
            let (w, _) = h.physical_size();
            let fb = h.framebuffer_rgba();
            let s = w as f32 / win.width;
            let px = |x: f32, y: f32| {
                let (px, py) = ((x * s) as u32, (y * s) as u32);
                let o = ((py * w + px) * 4) as usize;
                [fb[o], fb[o + 1], fb[o + 2]]
            };
            // The ground: the band's own pixel at its right end.
            let y = rows_bottom + band_h * 0.5;
            let ground = px(b.origin.x + b.size.width - 3.0, y);
            let inked: Vec<f32> = (1..(b.size.width as i32 - 3))
                .map(|x| b.origin.x + x as f32)
                .filter(|&x| {
                    px(x, y)
                        .iter()
                        .zip(ground.iter())
                        .any(|(a, g)| a.abs_diff(*g) > 8)
                })
                .collect();
            if !inked.is_empty() {
                failures.push(format!(
                    "dark {dark}: the band ({band_h} px under the rows) holds the sheet's ink at x {:?} (ground {ground:?})",
                    &inked[..inked.len().min(6)]
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-115] the band:\n{}",
            failures.join("\n")
        );
    });
}
