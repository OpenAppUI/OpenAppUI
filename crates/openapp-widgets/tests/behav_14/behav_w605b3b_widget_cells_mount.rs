//! Card `w6-05b3b` — SheetView's `CellContent::Widget` cells mount as real
//! children through a two-axis `ItemRows` band, one per frozen quadrant
//! (`SheetQuadrant`: its band's clip, its scroll translation); the key is
//! `(CellAddr, ContentId)`; a widget cell's grid AX cell parents the mounted
//! cell. `GridWidgetHost` (and with it `AsCellContent` and
//! `ArenaKeyedMounts`) retires: the widget-cell capability lives on
//! SheetView — one door.
//!
//! Measured on sniff 87fd14e5c7 before this card: SheetView paints only
//! `CellContent::Value` cells and mounts no widget cell; `GridWidgetHost`
//! (grid_view.rs, over `ArenaKeyedMounts<CellAddr>`) has no consumer.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

/// Every `.rs` file under `crates/*/src`, as `(repo-relative path, source)`.
fn framework_sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in std::fs::read_dir(&crates).expect("crates/").flatten() {
        walk(&krate.path().join("src"), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let rel = path
                .strip_prefix(&crates)
                .unwrap_or(&path)
                .display()
                .to_string();
            (rel, std::fs::read_to_string(&path).unwrap_or_default())
        })
        .collect()
}

/// AP#15 — the mechanism's sites by source presence.
#[test]
fn the_widget_cells_mount_on_the_sheet_and_the_standalone_host_is_gone() {
    let sources = framework_sources();
    assert!(
        sources.len() > 100,
        "[w6-05b3b] read only {} framework files: the walk is vacuous",
        sources.len()
    );
    let mut findings = Vec::new();
    if sources
        .iter()
        .any(|(p, _)| p.ends_with("openapp-widgets/src/grid_view.rs"))
    {
        findings.push(
            "openapp-widgets/src/grid_view.rs still exists (the standalone widget-cell host)"
                .to_string(),
        );
    }
    for (path, src) in &sources {
        for decl in [
            "pub struct GridWidgetHost",
            "pub trait AsCellContent",
            "pub struct ArenaKeyedMounts",
        ] {
            if src.contains(decl) {
                findings.push(format!(
                    "{path} declares `{decl}` (retired: one widget-cell door, on SheetView)"
                ));
            }
        }
    }
    let sheet = include_str!("../../src/sheet_view.rs");
    for (needle, why) in [
        (
            "pub fn widget_cells<",
            "SheetView has no `widget_cells` door",
        ),
        (
            "struct SheetQuadrant",
            "SheetView has no quadrant node (its band's clip and scroll translation)",
        ),
        (
            "ItemRows<WidgetCellKey>",
            "SheetView's quadrants mount no `ItemRows<WidgetCellKey>` band",
        ),
    ] {
        if !sheet.contains(needle) {
            findings.push(why.to_string());
        }
    }
    assert!(
        findings.is_empty(),
        "[w6-05b3b] {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

// ── Behaviour on a mounted SheetView ───────────────────────────────────────

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_grid::engine::{AxisMetrics, Frozen};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, sheet_view, ScrollController};

use crate::common::on_main;

const WIN: Size = Size {
    width: 420.0,
    height: 300.0,
};
const ROW_H: f32 = 24.0;
const COL_W: f32 = 72.0;
/// An ink no theme paints: a widget cell's own fill.
const PROBE: Color = Color::rgba(0x13, 0xEE, 0x2B, 0xFF);

type Counts = Rc<RefCell<HashMap<(u32, u32), (usize, usize)>>>;

/// A widget cell that fills its box with the probe ink and counts its
/// builds (at construction) and its teardowns (its `Drop`).
struct ProbeCell {
    addr: (u32, u32),
    counts: Counts,
}
impl Drop for ProbeCell {
    fn drop(&mut self) {
        self.counts.borrow_mut().entry(self.addr).or_default().1 += 1;
    }
}
impl Renderable for ProbeCell {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(PROBE));
    }
}
impl Widget for ProbeCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
}

struct Sheet {
    h: HeadlessHarness<WidgetApp>,
    scroll: ScrollController,
    counts: Counts,
}

/// A sheet of value cells in column 0 and widget cells in columns 1.. (rows
/// `0..60`), frozen as `frozen`.
fn mount(rtl: bool, frozen: Frozen) -> Sheet {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let counts: Counts = Rc::default();
    let scroll = ScrollController::new();
    let (c2, s2) = (Rc::clone(&counts), scroll.clone());
    let app = WidgetApp::new(move || {
        let model = SparseGridModel::<CellContent>::new();
        for r in 0..60u32 {
            model.set_cell(
                CellAddr::new(r, 0),
                CellContent::Value(CellValue::Int(i64::from(r))),
            );
            for c in 1..12u32 {
                model.set_cell(CellAddr::new(r, c), model.new_widget_cell());
            }
        }
        let counts = Rc::clone(&c2);
        WidgetApp::root(
            column().child(
                sheet_view(model)
                    .row_axis(AxisMetrics::new(400, ROW_H))
                    .col_axis(AxisMetrics::new(40, COL_W))
                    .frozen(frozen)
                    .scroll(s2.clone())
                    .widget_cells(move |addr, _content, _state| {
                        counts
                            .borrow_mut()
                            .entry((addr.row, addr.col))
                            .or_default()
                            .0 += 1;
                        ProbeCell {
                            addr: (addr.row, addr.col),
                            counts: Rc::clone(&counts),
                        }
                    })
                    .width(WIN.width)
                    .height(WIN.height),
            ),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    if rtl {
        h.app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
    }
    frames(&mut h, 3);
    Sheet { h, scroll, counts }
}

fn frames(h: &mut HeadlessHarness<WidgetApp>, n: u64) {
    let _ = h.now();
    for _ in 0..n {
        let _ = h.tick();
    }
}

fn scroll_to(s: &mut Sheet, x: f32, y: f32, n: u64) {
    s.scroll.scroll_to(openapp_geo::space::Point::new(x, y));
    frames(&mut s.h, n);
}

fn count(s: &Sheet, row: u32, col: u32) -> (usize, usize) {
    s.counts
        .borrow()
        .get(&(row, col))
        .copied()
        .unwrap_or_default()
}

/// The published AX cell `(row, col)`'s window rect.
fn cell_rect(h: &HeadlessHarness<WidgetApp>, row: usize, col: usize) -> Rect {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();
    let b = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(row)
                && n.column_index() == Some(col)
        })
        .and_then(|(_, n)| n.bounds())
        .unwrap_or_else(|| panic!("cell ({row}, {col}) is published with bounds"));
    Rect::new(
        b.x0 as f32,
        b.y0 as f32,
        (b.x1 - b.x0) as f32,
        (b.y1 - b.y0) as f32,
    )
}

fn pixel(h: &mut HeadlessHarness<WidgetApp>, x: f32, y: f32) -> Color {
    let (phys_w, _) = h.physical_size();
    let s = phys_w as f32 / WIN.width;
    let fb = h.framebuffer_rgba();
    let o = (((y * s) as u32 * phys_w + (x * s) as u32) * 4) as usize;
    Color::rgba(fb[o], fb[o + 1], fb[o + 2], fb[o + 3])
}

/// A widget cell scrolled out retires (its `Drop` runs); a cell still in
/// the band keeps its subtree (built once, never torn down).
#[test]
fn a_scroll_out_widget_cell_retires_and_a_survivor_keeps_its_subtree() {
    on_main(|| {
        let mut s = mount(false, Frozen::default());
        assert_eq!(
            count(&s, 0, 1),
            (1, 0),
            "precondition: cell (0, 1) is mounted once"
        );
        assert_eq!(
            count(&s, 5, 2),
            (1, 0),
            "precondition: cell (5, 2) is mounted once"
        );
        // Five rows down: row 0 stays inside the overscan... ten rows down it leaves.
        scroll_to(&mut s, 0.0, 10.0 * ROW_H, 3);
        assert_eq!(
            count(&s, 0, 1),
            (1, 1),
            "[w6-05b3b] cell (0, 1) scrolled out of the band and was not torn down"
        );
        assert_eq!(
            count(&s, 12, 2),
            (1, 0),
            "[w6-05b3b] cell (12, 2), in the band throughout, was re-minted or torn down"
        );
        scroll_to(&mut s, 0.0, 0.0, 3);
        assert_eq!(
            count(&s, 0, 1),
            (2, 1),
            "[w6-05b3b] cell (0, 1) scrolled back in is built afresh, once"
        );
    });
}

/// A widget cell in a frozen quadrant stays mounted through a body scroll.
#[test]
fn a_frozen_quadrant_widget_cell_stays_mounted_through_a_body_scroll() {
    on_main(|| {
        let mut s = mount(false, Frozen::new(1, 2));
        assert_eq!(
            count(&s, 0, 1),
            (1, 0),
            "precondition: the corner cell (0, 1) is mounted"
        );
        assert_eq!(
            count(&s, 30, 1),
            (0, 0),
            "precondition: (30, 1) is far below the window"
        );
        scroll_to(&mut s, 6.0 * COL_W, 30.0 * ROW_H, 3);
        assert_eq!(
            count(&s, 0, 1),
            (1, 0),
            "[w6-05b3b] the corner widget cell (0, 1) was torn down by a body scroll"
        );
        assert_eq!(
            count(&s, 30, 1).1,
            0,
            "[w6-05b3b] the frozen-column cell (30, 1) in view is not mounted"
        );
        assert!(
            count(&s, 30, 1).0 == 1,
            "[w6-05b3b] the frozen-column cell (30, 1) in view was built {} times",
            count(&s, 30, 1).0
        );
    });
}

/// The editing widget cell stays mounted while scrolled out.
#[test]
fn the_editing_widget_cell_stays_mounted_when_scrolled_out() {
    on_main(|| {
        let mut s = mount(false, Frozen::default());
        let r = cell_rect(&s.h, 3, 2);
        s.h.click_at(Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        ));
        s.h.press_key(openapp_platform::Key::F2);
        frames(&mut s.h, 2);
        assert_eq!(
            count(&s, 3, 2),
            (1, 0),
            "precondition: the editing cell (3, 2) is mounted once"
        );
        scroll_to(&mut s, 0.0, 40.0 * ROW_H, 3);
        assert_eq!(
            count(&s, 3, 2),
            (1, 0),
            "[w6-05b3b] the editing widget cell (3, 2) was torn down when scrolled out"
        );
        assert_eq!(count(&s, 3, 3), (1, 1), "[w6-05b3b] its neighbour (3, 3) did not leave the band (the pin is not the editing cell's alone)");
    });
}

/// A widget cell paints in the frame its band first commits.
#[test]
fn a_widget_cell_paints_in_the_frame_its_band_commits() {
    on_main(|| {
        let mut s = mount(false, Frozen::default());
        assert_eq!(
            count(&s, 40, 3),
            (0, 0),
            "precondition: (40, 3) is not mounted"
        );
        s.scroll
            .scroll_to(openapp_geo::space::Point::new(0.0, 40.0 * ROW_H));
        frames(&mut s.h, 1);
        let r = cell_rect(&s.h, 41, 3);
        let p = pixel(
            &mut s.h,
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        assert_eq!(
            p, PROBE,
            "[w6-05b3b] cell (41, 3) committed this frame does not paint in it"
        );
    });
}

/// A body widget cell scrolled under the frozen column is clipped at the
/// seam: none of its ink lies across it, Ltr and Rtl.
#[test]
fn a_body_widget_cell_is_clipped_at_the_frozen_seam() {
    on_main(|| {
        for rtl in [false, true] {
            let dir = if rtl { "Rtl" } else { "Ltr" };
            let mut s = mount(rtl, Frozen::new(0, 1));
            scroll_to(&mut s, COL_W * 0.5, 0.0, 3);
            let frozen = cell_rect(&s.h, 2, 0);
            let y = frozen.origin.y + frozen.size.height * 0.5;
            // The seam: the frozen column's trailing edge.
            let (seam, inside, outside) = if rtl {
                (frozen.origin.x, -1.0, 1.0)
            } else {
                (frozen.origin.x + frozen.size.width, 1.0, -1.0)
            };
            let mut probe_in = 0;
            let mut probe_across = 0;
            for d in 2..30 {
                if pixel(&mut s.h, seam + inside * d as f32, y) == PROBE {
                    probe_in += 1;
                }
                if pixel(&mut s.h, seam + outside * d as f32, y) == PROBE {
                    probe_across += 1;
                }
            }
            assert!(probe_in > 20, "[w6-05b3b] {dir}: the body widget cell paints no probe ink beside the seam ({probe_in})");
            assert_eq!(probe_across, 0, "[w6-05b3b] {dir}: {probe_across} probe pixel(s) of a body widget cell lie across the frozen seam");
        }
    });
}

/// Ruling F4: a button inside a widget cell is an AX descendant of its grid
/// cell and actionable through it.
#[test]
fn a_button_in_a_widget_cell_is_its_grid_cells_actionable_descendant() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let hits = Rc::new(std::cell::Cell::new(0));
        let h2 = Rc::clone(&hits);
        let app = WidgetApp::new(move || {
            let model = SparseGridModel::<CellContent>::new();
            model.set_cell(CellAddr::new(2, 1), model.new_widget_cell());
            let hits = Rc::clone(&h2);
            WidgetApp::root(
                column().child(
                    sheet_view(model)
                        .row_axis(AxisMetrics::new(20, 28.0))
                        .col_axis(AxisMetrics::new(8, 96.0))
                        .widget_cells(move |_, _, _| {
                            let go = openapp_widgets::button("Go");
                            let hits = Rc::clone(&hits);
                            go.clicked().listen(move |_| hits.set(hits.get() + 1));
                            go
                        })
                        .width(WIN.width)
                        .height(WIN.height),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
        frames(&mut h, 3);
        let rt = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        let tree = rt.publish_full_ax_tree().into_accesskit();
        let cell = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(2)
                    && n.column_index() == Some(1)
            })
            .map(|(id, _)| *id)
            .expect("[w6-05b3b] grid cell (2, 1) is published");
        let node = |id: accesskit::NodeId| {
            tree.nodes
                .iter()
                .find(|(nid, _)| *nid == id)
                .map(|(_, n)| n.clone())
        };
        let mut stack = node(cell).expect("cell node").children().to_vec();
        let mut button = None;
        while let Some(id) = stack.pop() {
            let n = node(id).expect("a published child");
            if n.role() == accesskit::Role::Button {
                button = Some(id);
                break;
            }
            stack.extend(n.children().iter().copied());
        }
        let button = button
            .expect("[w6-05b3b] the widget cell's button is no AX descendant of grid cell (2, 1)");
        assert!(
            node(button)
                .expect("button")
                .supports_action(accesskit::Action::Click),
            "[w6-05b3b] the cell's button does not declare Click"
        );
        openapp_widgets_testkit::queue_ax_request(
            rt,
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: button,
                data: None,
            },
        );
        frames(&mut h, 2);
        assert_eq!(
            hits.get(),
            1,
            "[w6-05b3b] clicking the cell's button through AX did not activate it"
        );
    });
}
