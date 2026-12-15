//! **w5-154 — a horizontally scrolling widget starts at its reading start, and
//! its bar, its wheel and its reveal agree with what it shows.**
//!
//! Two owners of a horizontal axis (rulings of 2026-10-01):
//! - a VIEWPORT of laid-out children (ScrollArea, ColumnView, SheetView): the
//!   WINDOW's direction owns the axis — in a right-to-left window the content
//!   starts at the right, the thumb starts at the right end of its track, and a
//!   wheel toward the reading end moves the content right;
//! - TEXT: the CONTENT owns it, whatever the window. A single-line field
//!   (TextField, RichTextField) scrolls its value from the value's own start
//!   (a Latin value from the left, an Arabic one from the right). A code
//!   editor's lines are STRUCTURALLY left-to-right (CodeArea pins every line's
//!   base to LTR; an Arabic run reorders inside its left-anchored line — the
//!   code-editor convention, ruling a1′): its line origin is the left, and its
//!   bar and wheel run left-to-right in every window (its chrome — the gutter's
//!   side, the bar's strips — still mirrors).
//!
//! Measured at the painted / hit level, never on a committed rect (committed
//! child rects are offset-free by design): published AX bounds, the painted
//! caret (the IME anchor: the caret's painted sliver composed with its scroll),
//! the scrollbar's track and thumb, and the painted text band's shift.
//!
//! Measured on f399f369c (window 480×300): CodeArea's bar and wheel mirror with
//! a right-to-left window while its text paints left-to-right physics; a
//! RichTextField's End never reveals the end of an overflowing value (any
//! script, either direction). ScrollArea, ColumnView, SheetView and TextField
//! hold.
//!
//! **w5-157 — a TableView wider than its view has a horizontal axis** (a
//! viewport: the window owns it). Measured on 76526393f: a table whose fixed
//! columns run past its box declared only a vertical axis — no horizontal bar,
//! the wheel moved nothing, ← / → revealed nothing, and the columns past the
//! box were unreachable. The rows: at rest the first header at the reading
//! start; a thumb at its track's start; a wheel step toward the end moves
//! offset, header and thumb one step; ← / → are PHYSICAL — each reveals what
//! is to its side of the view, a column at a time (under Rtl "the left" is the
//! logical end), and is Ignored when nothing is left there; with rows past the
//! view too, both bars show and their tracks leave the corner to each other; a
//! table whose (Flex) columns fit has no horizontal bar.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_model::{
    ColumnSpec, ColumnWidth, MapTreeModel, Notifier, Selection, TableChange, TableModel,
};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{Styled, WidgetApp};
use openapp_widgets::{
    code_area, container, rich_text_field, row, scroll_area, spacer_of, table_view, text,
    text_field, TreeCell,
};

use crate::common::on_main;

const W: Size = Size {
    width: 480.0,
    height: 300.0,
};
/// One wheel step, in px.
const STEP: f32 = 60.0;
/// How far from its box's edge a "start side" / "end side" caret may stand.
const EDGE: f32 = 80.0;

const LATIN: &str = "first aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp qqqq rrrr ssss tttt last";
const ARABIC: &str = "أول ألف باء تاء ثاء جيم حاء خاء دال ذال راء زاي سين شين صاد ضاد طاء ظاء عين غين فاء قاف كاف لام ميم نون آخر";

/// Which way a row's content reads.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Reads {
    LeftToRight,
    RightToLeft,
}

impl Reads {
    fn of(direction: LayoutDirection) -> Self {
        if direction.is_rtl() {
            Reads::RightToLeft
        } else {
            Reads::LeftToRight
        }
    }
    /// The physical wheel delta that scrolls toward the reading end.
    fn wheel_toward_end(self) -> f32 {
        match self {
            Reads::LeftToRight => STEP,
            Reads::RightToLeft => -STEP,
        }
    }
    /// The physical shift of the content when it scrolls one step toward its
    /// reading end.
    fn shift_toward_end(self) -> f32 {
        -self.wheel_toward_end()
    }
}

type Build = Rc<dyn Fn() -> openapp_widget::build_arena::Child>;

/// What a row measures.
enum Kind {
    /// A viewport of laid-out children; `start` is the AX label of its
    /// reading-start item (`None`: no AX item — SheetView, measured by its
    /// active cell's accent ink).
    Viewport {
        start: Option<&'static str>,
        band: (f32, f32),
    },
    /// A text widget; `bar`: it has a horizontal scrollbar (CodeArea);
    /// `structural`: its lines are structurally left-to-right (CodeArea) — the
    /// line ORIGIN (the text area's left) is its reading start, not the caret
    /// at the value's logical start (an Arabic run's logical start stands at
    /// the run's right, inside its left-anchored line).
    Text {
        bar: bool,
        structural: bool,
        band: (f32, f32),
    },
    /// A TableView (w5-157): `overflow` — its fixed columns run past its box
    /// (the last one painted solid red); else its Flex columns fit.
    Table { overflow: bool },
}

struct Row {
    name: String,
    direction: LayoutDirection,
    /// Who owns the axis' direction: the window (viewports) or the content.
    reads: Reads,
    kind: Kind,
    build: Build,
}

fn chain() -> MapTreeModel<u32, String> {
    let mut m = MapTreeModel::new(0u32, "root".to_owned());
    for id in 1..=8u32 {
        m.insert_child(id - 1, id, format!("level{id}")).unwrap();
    }
    m
}

/// The w5-157 table: `COLUMNS` columns, "first" … "last"; fixed 100 px wide
/// (800 px in a 480-px window) or Flex (they fit).
const COLUMNS: u8 = 8;
const TABLE_ROWS: usize = 30;
const RED: Color = Color::rgb(230, 20, 20);

#[derive(Clone)]
struct Columns {
    specs: Rc<Vec<ColumnSpec<u8>>>,
    notifier: Notifier<TableChange>,
}

impl Columns {
    fn new(fixed: bool) -> Self {
        let specs = (0..COLUMNS)
            .map(|c| {
                ColumnSpec::new(
                    c,
                    match c {
                        0 => "first".into(),
                        c if c == COLUMNS - 1 => "last".into(),
                        c => format!("c{c}"),
                    },
                    if fixed {
                        ColumnWidth::Fixed(100.0)
                    } else {
                        ColumnWidth::Flex(1)
                    },
                )
            })
            .collect();
        Self {
            specs: Rc::new(specs),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}

impl TableModel for Columns {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        TABLE_ROWS
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.specs
    }
    fn cell_untracked(&self, row: usize, col: u8) -> Option<String> {
        (row < TABLE_ROWS).then(|| format!("r{row}c{col}"))
    }
}

impl openapp_model::ModelPublisher for Columns {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

fn table(fixed: bool) -> openapp_widget::build_arena::Child {
    WidgetApp::root(
        table_view(Columns::new(fixed)).cell_template(|_row, col, item: &String| {
            let cell = container().body(text(item.clone()));
            if col == COLUMNS - 1 {
                cell.background(Paint::Solid(RED))
            } else {
                cell
            }
        }),
    )
}

fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
        let window = Reads::of(direction);
        let d = if direction.is_rtl() { "rtl" } else { "ltr" };
        out.push(Row {
            name: format!("TableView {d}"),
            direction,
            reads: window,
            kind: Kind::Table { overflow: true },
            build: Rc::new(|| table(true)),
        });
        out.push(Row {
            name: format!("TableView of Flex columns {d}"),
            direction,
            reads: window,
            kind: Kind::Table { overflow: false },
            build: Rc::new(|| table(false)),
        });
        out.push(Row {
            name: format!("ScrollArea {d}"),
            direction,
            reads: window,
            kind: Kind::Viewport {
                start: Some("first"),
                band: (0.0, 16.0),
            },
            build: Rc::new(|| {
                WidgetApp::root(
                    scroll_area(
                        row()
                            .child(text("first"))
                            .child(spacer_of(900.0))
                            .child(text("last")),
                    )
                    .horizontal(true),
                )
            }),
        });
        out.push(Row {
            name: format!("ColumnView {d}"),
            direction,
            reads: window,
            kind: Kind::Viewport {
                start: Some("level1"),
                band: (2.0, 20.0),
            },
            build: Rc::new(|| {
                WidgetApp::root(
                    openapp_widgets::column_view(chain(), TreeCell::display)
                        .selection(Signal::new(Selection::single(8u32))),
                )
            }),
        });
        out.push(Row {
            name: format!("SheetView {d}"),
            direction,
            reads: window,
            kind: Kind::Viewport {
                start: None,
                band: (2.0, 18.0),
            },
            build: Rc::new(|| {
                WidgetApp::root(
                    openapp_widgets::SheetView::new(openapp_model::SparseGridModel::new())
                        .row_axis(openapp_grid::engine::AxisMetrics::new(10, 20.0))
                        .col_axis(openapp_grid::engine::AxisMetrics::new(20, 80.0)),
                )
            }),
        });
        for (script, value, reads) in [
            ("Latin", LATIN, Reads::LeftToRight),
            ("Arabic", ARABIC, Reads::RightToLeft),
        ] {
            out.push(Row {
                name: format!("CodeArea {script} {d}"),
                direction,
                // Structurally left-to-right, whatever the script (ruling a1′).
                reads: Reads::LeftToRight,
                kind: Kind::Text {
                    bar: true,
                    structural: true,
                    band: (2.0, 20.0),
                },
                build: Rc::new(move || {
                    WidgetApp::root(code_area(EditHistory::new(openapp_text::GapBuffer::from(
                        value.to_owned(),
                    ))))
                }),
            });
            out.push(Row {
                name: format!("TextField {script} {d}"),
                direction,
                reads,
                kind: Kind::Text {
                    bar: false,
                    structural: false,
                    band: (4.0, 22.0),
                },
                build: Rc::new(move || {
                    WidgetApp::root(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            value.to_owned(),
                        )))
                        .build(),
                    )
                }),
            });
            out.push(Row {
                name: format!("RichTextField {script} {d}"),
                direction,
                reads,
                kind: Kind::Text {
                    bar: false,
                    structural: false,
                    band: (4.0, 22.0),
                },
                build: Rc::new(move || {
                    WidgetApp::root(
                        rich_text_field(openapp_text::StyledString::with_text(
                            value,
                            openapp_text::RichStyle::default(),
                        ))
                        .build(),
                    )
                }),
            });
        }
    }
    out
}

/// A mounted row: its harness, its scrolling node, and the painted caret.
struct Mounted {
    h: HeadlessHarness<WidgetApp>,
    node: WidgetId,
    caret: Rc<Cell<Option<Rect>>>,
}

fn mount(row: &Row) -> Mounted {
    openapp_text::caret::install_default_text_model_registry_factory();
    let build = row.build.clone();
    let app = WidgetApp::new(move || build());
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = W;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, row.direction);
    let caret = Rc::new(Cell::new(None));
    {
        let sink = caret.clone();
        h.app_mut()
            .runtime_mut(window)
            .expect("the window's runtime")
            .bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                        Rc::new(move |r: Rect| sink.set(Some(r)));
                    std::rc::Rc::new(move |event| match event {
                        openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                            callback(value);
                            true
                        }
                        _ => true,
                    })
                }),
            ));
    }
    {
        let __w606_frame_count: u64 = 8;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt = h.app().runtime(window).expect("the window's runtime");
    let root = rt.root().expect("mounted");
    let node = std::iter::once(root)
        .chain(rt.descendants(root))
        .find(|&id| rt.scroll_viewport_offset_for_test(id).is_some())
        .unwrap_or(root);
    Mounted { h, node, caret }
}

impl Mounted {
    fn bounds(&self) -> Rect {
        self.h.widget_bounds(self.node).expect("laid out")
    }
    fn offset(&self) -> Option<openapp_geo::space::Point<openapp_geo::space::Content>> {
        self.h
            .app()
            .runtime(self.h.window_id())
            .expect("rt")
            .scroll_viewport_offset_for_test(self.node)
    }
    /// The horizontal bar's `(track, thumb)`, when one is declared and shown.
    fn thumb(&self) -> Option<(Rect, Rect)> {
        let rt = self.h.app().runtime(self.h.window_id()).expect("rt");
        let allocation = rt
            .bounds_for_test_support()
            .get(self.node)
            .expect("committed viewport allocation");
        let (track, thumb) = rt
            .scroll_viewport_bars_for_test(self.node, allocation)
            .and_then(|(_, [_, horizontal])| horizontal)?;
        // Native pixel/caret observations use the actual viewport owner's mapping.
        Some((
            rt.committed_rect_to_window_for_test(self.node, track)?,
            rt.committed_rect_to_window_for_test(self.node, thumb)?,
        ))
    }
    fn ax_x(&self, label: &str) -> Option<Rect> {
        self.h
            .find(openapp_platform::query::Query::label(label))
            .into_ax()
            .into_iter()
            .find_map(|hit| hit.bounds)
    }
    /// The luminance of the painted band `y0..y1` (whole width), one row per y.
    fn band(&mut self, (y0, y1): (f32, f32)) -> Vec<Vec<u8>> {
        (y0 as u32..y1 as u32)
            .map(|y| {
                (0..W.width as u32)
                    .map(|x| {
                        let [r, g, b, _] = self.h.pixel_at(x, y);
                        ((r as u32 * 3 + g as u32 * 6 + b as u32) / 10) as u8
                    })
                    .collect()
            })
            .collect()
    }
    /// The x extent of the red last column's ink in the band `y0..y1`.
    fn red_x(&mut self, (y0, y1): (u32, u32)) -> Option<(f32, f32)> {
        let mut xs = Vec::new();
        for y in y0..y1 {
            for x in 0..W.width as u32 {
                let [r, g, b, _] = self.h.pixel_at(x, y);
                if r as i32 > g as i32 + 80 && r as i32 > b as i32 + 80 {
                    xs.push(x as f32);
                }
            }
        }
        Some((
            *xs.iter().min_by(|a, b| a.total_cmp(b))?,
            *xs.iter().max_by(|a, b| a.total_cmp(b))?,
        ))
    }
    /// The vertical bar's `(track, thumb)`, when one is declared and shown.
    fn vertical(&self) -> Option<(Rect, Rect)> {
        // Reconciled onto w6-01 like `thumb`: the committed allocation in,
        // the owner's mapping out to window space.
        let rt = self.h.app().runtime(self.h.window_id()).expect("rt");
        let allocation = rt
            .bounds_for_test_support()
            .get(self.node)
            .expect("committed viewport allocation");
        let (track, thumb) = rt
            .scroll_viewport_bars_for_test(self.node, allocation)
            .and_then(|(_, [vertical, _])| vertical)?;
        Some((
            rt.committed_rect_to_window_for_test(self.node, track)?,
            rt.committed_rect_to_window_for_test(self.node, thumb)?,
        ))
    }
    /// The x extent of the active cell's accent ink in the band `y0..y1`.
    fn accent_x(&mut self, (y0, y1): (u32, u32)) -> Option<(f32, f32)> {
        let mut xs = Vec::new();
        for y in y0..y1 {
            for x in 0..W.width as u32 {
                let [r, g, b, _] = self.h.pixel_at(x, y);
                if b as i32 > r as i32 + 60 && b as i32 > g as i32 + 20 {
                    xs.push(x as f32);
                }
            }
        }
        Some((
            *xs.iter().min_by(|a, b| a.total_cmp(b))?,
            *xs.iter().max_by(|a, b| a.total_cmp(b))?,
        ))
    }
}

/// The physical shift (px, `after` relative to `before`) that best aligns two
/// painted bands — the content's painted motion.
fn shift(before: &[Vec<u8>], after: &[Vec<u8>]) -> f32 {
    let width = before.first().map_or(0, Vec::len) as i32;
    let (lo, hi) = (100, width - 100);
    let mut best = (f64::MAX, 0i32);
    for s in -100..=100i32 {
        let mut sum = 0u64;
        let mut n = 0u64;
        for (b, a) in before.iter().zip(after) {
            for x in lo..hi {
                let bx = x - s;
                if bx >= 0 && bx < width {
                    sum += (a[x as usize] as i32 - b[bx as usize] as i32).unsigned_abs() as u64;
                    n += 1;
                }
            }
        }
        let mean = sum as f64 / n.max(1) as f64;
        if mean < best.0 - 1e-9 {
            best = (mean, s);
        }
    }
    best.1 as f32
}

/// The mean per-pixel luminance difference of two painted bands, the columns
/// within 4 px of a painted caret left out (a caret alone is no text motion).
fn mean_difference(a: &[Vec<u8>], b: &[Vec<u8>], carets: &[Option<Rect>]) -> f64 {
    let near_caret = |x: usize| {
        carets.iter().flatten().any(|c| {
            (x as f32) >= c.origin.x - 4.0 && (x as f32) <= c.origin.x + c.size.width + 4.0
        })
    };
    let (mut sum, mut n) = (0u64, 0u64);
    for (ra, rb) in a.iter().zip(b) {
        for (x, (pa, pb)) in ra.iter().zip(rb).enumerate() {
            if near_caret(x) {
                continue;
            }
            sum += (*pa as i32 - *pb as i32).unsigned_abs() as u64;
            n += 1;
        }
    }
    sum as f64 / n.max(1) as f64
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2.0
}

/// The start / end side test: `x` within `EDGE` of the box's start / end edge.
fn on_side(reads: Reads, start: bool, b: Rect, x: f32) -> bool {
    let left = b.origin.x;
    let right = b.origin.x + b.size.width;
    let at_left = (reads == Reads::LeftToRight) == start;
    if at_left {
        x >= left - 0.5 && x <= left + EDGE
    } else {
        x <= right + 0.5 && x >= right - EDGE
    }
}

/// Measurements 1–3 on a viewport row.
fn viewport_row(row: &Row, start: Option<&'static str>, band: (f32, f32), out: &mut Vec<String>) {
    let mut m = mount(row);
    let b = m.bounds();
    let capture = row.name.starts_with("ColumnView ").then(|| {
        let tag = format!(
            "u4-abcd-integration/column-reading-start/{}",
            row.name.replace(' ', "-")
        );
        openapp_widgets_testkit::dump(&mut m.h, &format!("{tag}-rest")).expect("scenario dump");
        tag
    });
    // 1. At rest the reading-start item stands at the reading-start side.
    match start {
        Some(label) => match m.ax_x(label) {
            Some(r) => {
                let edge = if row.reads == Reads::LeftToRight {
                    r.origin.x
                } else {
                    r.origin.x + r.size.width
                };
                if !on_side(row.reads, true, b, edge) {
                    out.push(format!("{}: at rest the reading-start item {label:?} stands at {r:?}, not at the {:?} start of {b:?}", row.name, row.reads));
                }
            }
            None => out.push(format!("{}: no AX item {label:?}", row.name)),
        },
        None => match m.accent_x((20, 42)) {
            Some((x0, x1)) => {
                let edge = if row.reads == Reads::LeftToRight {
                    x0
                } else {
                    x1
                };
                // The row headers stand at the start side: allow their width.
                if !on_side(row.reads, true, b, edge)
                    && !on_side(
                        row.reads,
                        true,
                        b,
                        edge - if row.reads == Reads::LeftToRight {
                            60.0
                        } else {
                            -60.0
                        },
                    )
                {
                    out.push(format!("{}: at rest the active cell's ink spans {x0}..{x1}, not at the {:?} start of {b:?}", row.name, row.reads));
                }
            }
            None => out.push(format!("{}: no active-cell accent ink at rest", row.name)),
        },
    }
    // 2. The thumb starts at the reading-start end of its track.
    let thumb0 = m.thumb();
    match thumb0 {
        Some((track, thumb)) => {
            if !thumb_at_start(row.reads, track, thumb) {
                out.push(format!("{}: at rest the thumb {thumb:?} is not at the {:?} start of its track {track:?}", row.name, row.reads));
            }
        }
        None => out.push(format!("{}: no horizontal thumb at rest", row.name)),
    }
    // 3. One wheel step toward the reading end: the offset moves one step, the
    //    content moves toward its start side by one step, the thumb toward the end.
    let before = m.band(band);
    let start_before = start.and_then(|l| m.ax_x(l));
    let offset0 = m.offset().unwrap_or_default().x;
    m.h.scroll_at(Point::new(240.0, 60.0), row.reads.wheel_toward_end(), 0.0);
    {
        let __w606_frame_count: u64 = 4;
        let _ = m.h.now();
        for _ in 0..__w606_frame_count {
            let _ = m.h.tick();
        }
    };
    if let Some(tag) = capture {
        openapp_widgets_testkit::dump(&mut m.h, &format!("{tag}-wheel")).expect("scenario dump");
    }
    let after = m.band(band);
    let offset1 = m.offset().unwrap_or_default().x;
    let moved = match (start_before, start.and_then(|l| m.ax_x(l))) {
        (Some(a), Some(b)) => b.origin.x - a.origin.x,
        _ => shift(&before, &after),
    };
    if !near(offset1 - offset0, STEP) {
        out.push(format!("{}: a wheel toward the reading end moved the offset {offset0} → {offset1}, not by {STEP}", row.name));
    }
    if !near(moved, row.reads.shift_toward_end()) {
        out.push(format!(
            "{}: a wheel toward the reading end moved the painted content by {moved}, not {}",
            row.name,
            row.reads.shift_toward_end()
        ));
    }
    thumb_moved(row, thumb0, m.thumb(), out);
}

fn thumb_at_start(reads: Reads, track: Rect, thumb: Rect) -> bool {
    match reads {
        Reads::LeftToRight => thumb.origin.x - track.origin.x <= 2.0,
        Reads::RightToLeft => {
            (track.origin.x + track.size.width) - (thumb.origin.x + thumb.size.width) <= 2.0
        }
    }
}

fn thumb_moved(
    row: &Row,
    before: Option<(Rect, Rect)>,
    after: Option<(Rect, Rect)>,
    out: &mut Vec<String>,
) {
    if let (Some((_, t0)), Some((_, t1))) = (before, after) {
        let dx = t1.origin.x - t0.origin.x;
        let toward_end = match row.reads {
            Reads::LeftToRight => dx > 0.5,
            Reads::RightToLeft => dx < -0.5,
        };
        if !toward_end {
            out.push(format!("{}: after a wheel toward the reading end the thumb moved by {dx} ({:?} → {:?}), not toward the {:?} end", row.name, t0, t1, row.reads));
        }
    }
}

/// Measurements 1–4 on a text row.
fn text_row(row: &Row, bar: bool, band: (f32, f32), out: &mut Vec<String>) {
    // 1. At rest the text's own start is in view: focusing puts the caret at
    //    the start, at the start side, and moves no text.
    {
        let mut m = mount(row);
        let b = m.bounds();
        let before = m.band(band);
        m.h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
        let after = m.band(band);
        match m.caret.get() {
            Some(c) => {
                if !on_side(row.reads, true, b, c.origin.x) {
                    out.push(format!("{}: focused, the caret at the text's start stands at {c:?}, not at the {:?} start of {b:?}", row.name, row.reads));
                }
            }
            None => out.push(format!(
                "{}: focused, no painted caret was published",
                row.name
            )),
        }
        let s = shift(&before, &after);
        if s != 0.0 {
            out.push(format!("{}: at rest the text's start was not in view — focusing its start moved the text by {s}", row.name));
        }
        // 4. End reveals the text's end: every value overflows its box, so the
        //    painted text moves, and the caret stands at the end side, inside
        //    the box (a caret clamped to the box over unmoved text is no reveal).
        let focused_caret = m.caret.get();
        m.h.press_key(Key::End);
        {
            let __w606_frame_count: u64 = 4;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
        let revealed = m.band(band);
        let carets = [focused_caret, m.caret.get()];
        if mean_difference(&after, &revealed, &carets) < 5.0 {
            out.push(format!("{}: after End the painted text did not move — the end of an overflowing value is not revealed", row.name));
        }
        match m.caret.get() {
            Some(c) => {
                if !on_side(row.reads, false, b, c.origin.x) {
                    out.push(format!("{}: after End the caret stands at {c:?}, not at the {:?} end of {b:?} (the end is not revealed)", row.name, row.reads));
                }
            }
            None => out.push(format!(
                "{}: after End, no painted caret was published",
                row.name
            )),
        }
    }
    if bar {
        bar_and_wheel(row, band, out);
    }
}

/// Measurements 1′, 4′ and 2–3 on a STRUCTURALLY left-to-right text row
/// (CodeArea): the line origin is in view at rest; End leaves the caret inside
/// the text area; the bar and the wheel run left-to-right.
fn structural_row(row: &Row, band: (f32, f32), out: &mut Vec<String>) {
    {
        let mut m = mount(row);
        let Some((track, _)) = m.thumb() else {
            out.push(format!(
                "{}: no horizontal bar — the line does not overflow",
                row.name
            ));
            return;
        };
        let rest = m.band(band);
        // The line's ORIGIN, measured: in a left-to-right line the leftmost
        // caret of the line stands at its origin — the caret at the value's
        // start for a Latin line, at its end for an Arabic run (its logical end
        // is its visual left). Both carets taken back to offset 0. The text
        // column runs from there one viewport (the track) wide.
        m.h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
        let start = m.caret.get();
        let start_offset = m.offset().unwrap_or_default().x;
        m.h.press_key(Key::End);
        {
            let __w606_frame_count: u64 = 4;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
        let end = m.caret.get();
        let end_offset = m.offset().unwrap_or_default().x;
        let (Some(start), Some(end)) = (start, end) else {
            out.push(format!(
                "{}: focused, no painted caret was published",
                row.name
            ));
            return;
        };
        let origin = (start.origin.x + start_offset).min(end.origin.x + end_offset);
        let column = (origin, origin + track.size.width);
        // 1′. At rest the line's ink begins at its origin.
        let first = ((origin - 2.0).max(0.0).floor() as usize..W.width as usize)
            .find(|&x| rest.iter().any(|r| r[x] < 128));
        match first {
            Some(x) if (x as f32) <= origin + 24.0 => {}
            other => out.push(format!(
                "{}: at rest the line's first ink stands at {other:?}, not at its origin {origin}",
                row.name
            )),
        }
        // 4′. End leaves the caret inside the text column.
        if end.origin.x < column.0 - 0.5 || end.origin.x > column.1 + 0.5 {
            out.push(format!(
                "{}: after End the caret stands at {end:?}, outside the text column {column:?}",
                row.name
            ));
        }
    }
    bar_and_wheel(row, band, out);
}

/// Measurements 2–3 on a text row with a horizontal bar: the thumb starts at
/// its track's reading-start end; one wheel step toward the reading end moves
/// the offset, the painted text and the thumb by one step the right way.
fn bar_and_wheel(row: &Row, band: (f32, f32), out: &mut Vec<String>) {
    let mut m = mount(row);
    let thumb0 = m.thumb();
    match thumb0 {
        Some((track, thumb)) => {
            if !thumb_at_start(row.reads, track, thumb) {
                out.push(format!("{}: at rest the thumb {thumb:?} is not at the {:?} start of its track {track:?}", row.name, row.reads));
            }
        }
        None => out.push(format!("{}: no horizontal thumb at rest", row.name)),
    }
    let before = m.band(band);
    let offset0 = m.offset().unwrap_or_default().x;
    m.h.scroll_at(Point::new(240.0, 60.0), row.reads.wheel_toward_end(), 0.0);
    {
        let __w606_frame_count: u64 = 4;
        let _ = m.h.now();
        for _ in 0..__w606_frame_count {
            let _ = m.h.tick();
        }
    };
    let after = m.band(band);
    let offset1 = m.offset().unwrap_or_default().x;
    if !near(offset1 - offset0, STEP) {
        out.push(format!("{}: a wheel toward the text's end moved the offset {offset0} → {offset1}, not by {STEP}", row.name));
    }
    let moved = shift(&before, &after);
    if !near(moved, row.reads.shift_toward_end()) {
        out.push(format!(
            "{}: a wheel toward the text's end moved the painted text by {moved}, not {}",
            row.name,
            row.reads.shift_toward_end()
        ));
    }
    thumb_moved(row, thumb0, m.thumb(), out);
}

/// The header band (the sticky header's labels) and a body band (row 2).
const HEADER_BAND: (f32, f32) = (4.0, 24.0);
const BODY_BAND: (u32, u32) = (80, 92);

/// The physical arrow key that reveals what lies toward `end` (true) or
/// toward the start of the row's reading direction.
fn arrow_toward(reads: Reads, end: bool) -> Key {
    if (reads == Reads::LeftToRight) == end {
        Key::ArrowRight
    } else {
        Key::ArrowLeft
    }
}

/// w5-157 — the TableView rows.
fn table_row(row: &Row, overflow: bool, out: &mut Vec<String>) {
    let mut m = mount(row);
    let b = m.bounds();
    if !overflow {
        // Flex columns fit: no horizontal bar, the arrows reveal nothing.
        if let Some((track, thumb)) = m.thumb() {
            out.push(format!(
                "{}: its columns fit, yet a horizontal bar shows ({track:?} / {thumb:?})",
                row.name
            ));
        }
        m.h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
        for key in [Key::ArrowLeft, Key::ArrowRight] {
            let result = m.h.press_key(key.clone());
            {
                let __w606_frame_count: u64 = 2;
                let _ = m.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = m.h.tick();
                }
            };
            if result == EventResult::Handled {
                out.push(format!(
                    "{}: its columns fit, yet {key:?} was handled",
                    row.name
                ));
            }
        }
        return;
    }
    // 1. At rest the first column's header stands at the reading-start side,
    //    and the last (red) column is out of view.
    let header = m.band(HEADER_BAND);
    let inked: Vec<usize> = (0..W.width as usize)
        .filter(|&x| header.iter().any(|r| r[x] < 128))
        .collect();
    let start_ink = if row.reads == Reads::LeftToRight {
        inked.first()
    } else {
        inked.last()
    };
    match start_ink {
        Some(&x) if on_side(row.reads, true, b, x as f32) => {}
        other => out.push(format!("{}: at rest the header's reading-start ink stands at {other:?}, not at the {:?} start of {b:?}", row.name, row.reads)),
    }
    if let Some(red) = m.red_x(BODY_BAND) {
        out.push(format!(
            "{}: precondition — at rest the last column is already in view at {red:?}",
            row.name
        ));
    }
    // 2. A horizontal thumb at its track's start; 5. with rows past the view
    //    too, a vertical bar beside it, the two tracks clear of each other.
    let thumb0 = m.thumb();
    match thumb0 {
        Some((track, thumb)) => {
            if !thumb_at_start(row.reads, track, thumb) {
                out.push(format!("{}: at rest the thumb {thumb:?} is not at the {:?} start of its track {track:?}", row.name, row.reads));
            }
            match m.vertical() {
                Some((vtrack, _)) if vtrack.intersects(track) => {
                    out.push(format!("{}: the vertical track {vtrack:?} runs into the horizontal track {track:?} — no corner", row.name));
                }
                Some(_) => {}
                None => out.push(format!("{}: {TABLE_ROWS} rows past the view, yet no vertical bar beside the horizontal one", row.name)),
            }
        }
        None => out.push(format!(
            "{}: no horizontal thumb at rest — 800 px of columns in a {}-px view",
            row.name, b.size.width
        )),
    }
    // 3. One wheel step toward the reading end.
    let before = m.band(HEADER_BAND);
    let offset0 = m.offset().unwrap_or_default().x;
    m.h.scroll_at(Point::new(240.0, 150.0), row.reads.wheel_toward_end(), 0.0);
    {
        let __w606_frame_count: u64 = 4;
        let _ = m.h.now();
        for _ in 0..__w606_frame_count {
            let _ = m.h.tick();
        }
    };
    let after = m.band(HEADER_BAND);
    let offset1 = m.offset().unwrap_or_default().x;
    if !near(offset1 - offset0, STEP) {
        out.push(format!("{}: a wheel toward the reading end moved the offset {offset0} → {offset1}, not by {STEP}", row.name));
    }
    let moved = shift(&before, &after);
    if !near(moved, row.reads.shift_toward_end()) {
        out.push(format!(
            "{}: a wheel toward the reading end moved the header by {moved}, not {}",
            row.name,
            row.reads.shift_toward_end()
        ));
    }
    thumb_moved(row, thumb0, m.thumb(), out);
    // 4. The arrows, a fresh table: toward the start nothing is left (Ignored);
    //    toward the end each press reveals the next column until the last one
    //    stands whole at the end side, then Ignored; back toward the start
    //    returns to the reading start.
    let mut m = mount(row);
    m.h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = m.h.now();
        for _ in 0..__w606_frame_count {
            let _ = m.h.tick();
        }
    };
    let toward_start = arrow_toward(row.reads, false);
    if m.h.press_key(toward_start.clone()) == EventResult::Handled {
        out.push(format!(
            "{}: at the reading start {toward_start:?} was handled — nothing lies that way",
            row.name
        ));
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = m.h.now();
        for _ in 0..__w606_frame_count {
            let _ = m.h.tick();
        }
    };
    let toward_end = arrow_toward(row.reads, true);
    let mut presses = 0;
    let mut last_offset = m.offset().unwrap_or_default().x;
    loop {
        let result = m.h.press_key(toward_end.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
        let offset = m.offset().unwrap_or_default().x;
        if result != EventResult::Handled {
            break;
        }
        presses += 1;
        if offset <= last_offset + 0.5 {
            out.push(format!(
                "{}: {toward_end:?} was handled but the view did not move (offset {offset})",
                row.name
            ));
            break;
        }
        last_offset = offset;
        if presses > COLUMNS as usize {
            out.push(format!(
                "{}: {toward_end:?} kept revealing past the last column",
                row.name
            ));
            break;
        }
    }
    if presses == 0 {
        out.push(format!(
            "{}: {toward_end:?} revealed nothing toward the reading end",
            row.name
        ));
    }
    match m.red_x(BODY_BAND) {
        Some((x0, x1)) => {
            if !near(x1 - x0 + 1.0, 100.0) {
                out.push(format!(
                    "{}: after the reveal the last column shows {x0}..{x1}, not whole (100 px)",
                    row.name
                ));
            }
            let end_edge = if row.reads == Reads::LeftToRight {
                x1
            } else {
                x0
            };
            if !on_side(row.reads, false, b, end_edge) {
                out.push(format!("{}: after the reveal the last column ({x0}..{x1}) is not at the {:?} end of {b:?}", row.name, row.reads));
            }
        }
        None => out.push(format!(
            "{}: after {presses} press(es) of {toward_end:?} the last column is not in view",
            row.name
        )),
    }
    for _ in 0..=presses {
        m.h.press_key(toward_start.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = m.h.now();
            for _ in 0..__w606_frame_count {
                let _ = m.h.tick();
            }
        };
    }
    let back = m.offset().unwrap_or_default().x;
    if back.abs() > 0.5 {
        out.push(format!(
            "{}: {toward_start:?} back did not return to the reading start (offset {back})",
            row.name
        ));
    }
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-VIEWPORT × L8; kind=finding; mechanism=every horizontally scrolling widget (ScrollArea, ColumnView, SheetView, TableView — fixed columns past its box, and a Flex table that fits; CodeArea, TextField, RichTextField with a Latin and an Arabic value) in a left-to-right and a right-to-left window, measured on the painted caret (the IME anchor), the published AX bounds, the bar's thumb and the painted band's shift: at rest the reading start is in view at its side (CodeArea: its structurally left-to-right line origin), the thumb at its track's start, a wheel toward the reading end moves offset, content and thumb by one step the right way, and End reveals an overflowing value's end; a TableView's physical ← / → reveal a column at a time toward their side (Ignored when nothing is left there), its two bars leave the corner to each other, and a table whose columns fit has no horizontal bar — the window owns a viewport's axis, the content a text widget's; RED on f399f369c — CodeArea's bar and wheel mirror with the window while its lines do not, and RichTextField's End reveals nothing — closed by w5-154; RED on 76526393f — a TableView declares only a vertical axis — closed by w5-157
#[test]
fn a_horizontal_scroll_starts_at_its_reading_start_and_agrees_with_what_it_shows() {
    on_main(|| {
        let mut out = Vec::new();
        for row in rows() {
            match row.kind {
                Kind::Viewport { start, band } => viewport_row(&row, start, band, &mut out),
                Kind::Text {
                    bar,
                    structural: false,
                    band,
                } => text_row(&row, bar, band, &mut out),
                Kind::Text {
                    structural: true,
                    band,
                    ..
                } => structural_row(&row, band, &mut out),
                Kind::Table { overflow } => table_row(&row, overflow, &mut out),
            }
        }
        assert!(
            out.is_empty(),
            "[w5-154] {} problem(s):\n{}",
            out.len(),
            out.join("\n")
        );
    });
}

fn src(file: &str) -> String {
    std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).expect(file)
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-VIEWPORT × L2; kind=source-shape-arm; mechanism=closed both ways: every openapp-widgets source that declares a horizontal ScrollViewport axis (`ScrollAxes::Horizontal` / `ScrollAxes::Both`) or calls the single-line reveal (`reveal_scroll(`) is on the roster, and every roster widget's source has such a site; field_paragraph_cache.rs (the reveal's home) is the mechanism, not a widget
#[test]
fn every_horizontal_axis_is_on_the_roster() {
    // G179's physical paper canvas is structurally LTR in either window
    // direction. Its mounted painted-caret/reveal/content/hit witnesses live in
    // rich_4::cowriter_g172_g179 alongside the paged document geometry controls.
    const ROSTER: [&str; 7] = [
        "scroll.rs",
        "column_view.rs",
        "sheet_view.rs",
        "table_view.rs",
        "code_area.rs",
        "editor/field_scroll.rs",
        "rich_doc_area/widget.rs",
    ];
    let dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(&dir)];
    while let Some(p) = stack.pop() {
        for entry in std::fs::read_dir(&p).expect("src dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(&dir)
                    .expect("under src")
                    .to_string_lossy()
                    .replace('\\', "/");
                if rel == "field_paragraph_cache.rs" {
                    continue;
                }
                let s = std::fs::read_to_string(&path).expect("source");
                let s = &s[..s.find("#[cfg(test)]\nmod tests").unwrap_or(s.len())];
                if s.contains("ScrollAxes::Horizontal")
                    || s.contains("ScrollAxes::Both")
                    || s.contains("reveal_scroll(")
                {
                    found.push(rel);
                }
            }
        }
    }
    let mut problems = Vec::new();
    for f in &found {
        if !ROSTER.contains(&f.as_str()) {
            problems.push(format!(
                "{f}: declares a horizontal axis / reveal but is not on the w5-154 roster"
            ));
        }
    }
    for f in ROSTER {
        if !found.iter().any(|x| x == f) {
            problems.push(format!(
                "{f}: on the roster but declares no horizontal axis / reveal (precondition: {})",
                src(f).len()
            ));
        }
    }
    for host in ["text_field.rs", "rich_text_field.rs"] {
        assert!(
            src(host).contains("editor::field_scroll::viewport("),
            "{host} must declare the shared horizontal viewport"
        );
    }
    assert!(
        problems.is_empty(),
        "[w5-154] the roster is not closed:\n{}",
        problems.join("\n")
    );
}
