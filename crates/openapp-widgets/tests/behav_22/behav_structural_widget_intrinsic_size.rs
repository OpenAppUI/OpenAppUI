//! ===========================================================================
//! **A structural widget in a HUGGING parent sizes itself from its CONTENT.**
//! ===========================================================================
//!
//! w3-01 items 4 + 8 — one rule for one family. A `StructuralContainer`
//! places its children ABSOLUTELY (out of flow), so the container's own taffy
//! node has no in-flow content: an `Auto`-sized structural node inside a
//! hugging parent solves to `0 × 0` unless the widget pins its own footprint.
//! Two widgets fall into that hole:
//!
//! * **`Dialog`** switches layout model when it is given a TITLE
//!   (`FillContainer` → `StructuralContainer`), so `dialog(body).title("…")`
//!   in a start-aligned column collapses where the SAME dialog without the
//!   title lays out fine. A title is content; it must not be able to shrink
//!   the box it is added to.
//! * **`TabPanel`** pins its footprint from the ACTIVE BODY's solved size and
//!   falls back to "no own size" when that body is zero-area — so a panel
//!   whose bodies are empty paints nothing at all, tab strip included. The
//!   strip is the panel's OWN chrome: it is content, and it is never zero.
//!
//! The rule both arms pin: **a widget that can only FILL reports an intrinsic
//! size from its content — never nothing.** (A widget that genuinely cannot
//! size itself must refuse LOUDLY; silently painting nothing is the one
//! answer that is never allowed.)
//!
//! Each arm goes through the mounted runtime — layout, paint and hit-test on
//! real frames — because the defect only exists in the connected solve
//! (`Renderable::layout` fills the parent's box and would hide it).
//!
//! RED before the card: the titled dialog paints no ink, and the tab panel
//! paints no ink (the `e2e_1::e2e_geometry_paint_coherence` roster reports
//! the same TabPanel collapse).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::fs;
use std::path::{Path, PathBuf};

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, dialog, spacer_of, tab_panel, text, Splitter};

use crate::common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 240.0,
};
/// Keeps the widget off the window origin, so a widget that paints at `(0, 0)`
/// instead of at its bounds cannot pass by accident.
const INSET: f32 = 40.0;
/// Card `w5-206` — the item width the sweep's list cases declare (a list's
/// width is its declared item width; an undeclared list is a fill).
const SWEEP_ITEM_WIDTH: f32 = 96.0;
/// Anti-alias slack: a 1 px stroke on a fractional bounds edge inks one
/// partial row past the edge.
const AA_SLACK: f32 = 2.0;

/// A named widget constructor.
type WidgetCtor = fn() -> Box<dyn Widget>;

/// Mount `build` inside a HUGGING column (the parent that exposes the
/// defect — it gives its child no size, so the child must bring its own).
fn mount(build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::row()
                .child(spacer_of(INSET))
                .child(column().child(spacer_of(INSET)).child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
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

/// Bounding box of every pixel that differs from the window clear colour, as
/// `[x0, y0, x1, y1)` in logical pixels (scale factor 1).
fn ink_bbox(h: &mut HeadlessHarness<WidgetApp>) -> Option<(u32, u32, u32, u32)> {
    let (w, hgt) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let bg = [rgba[0], rgba[1], rgba[2]];
    let stride = w as usize * 4;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..hgt {
        for x in 0..w {
            let o = y as usize * stride + x as usize * 4;
            if [rgba[o], rgba[o + 1], rgba[o + 2]] != bg {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x0 != u32::MAX).then_some((x0, y0, x1, y1))
}

/// Card `w6-05b2-ii` — the bbox of the pixels where `h`'s frame differs from
/// `baseline`'s (same window): the ink `h`'s case ADDS over its baseline.
fn ink_added_bbox(
    h: &mut HeadlessHarness<WidgetApp>,
    baseline: &mut HeadlessHarness<WidgetApp>,
) -> Option<(u32, u32, u32, u32)> {
    let (w, hgt) = h.physical_size();
    assert_eq!(
        (w, hgt),
        baseline.physical_size(),
        "the baseline renders the same window"
    );
    let (a, b) = (h.framebuffer_rgba(), baseline.framebuffer_rgba());
    let stride = w as usize * 4;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..hgt {
        for x in 0..w {
            let o = y as usize * stride + x as usize * 4;
            if a[o..o + 3] != b[o..o + 3] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x0 != u32::MAX).then_some((x0, y0, x1, y1))
}

fn bbox_center(b: (u32, u32, u32, u32)) -> Point {
    openapp_geo::space::Point::new((b.0 + b.2) as f32 / 2.0, (b.1 + b.3) as f32 / 2.0)
}

fn bbox_inside<S>(b: (u32, u32, u32, u32), r: openapp_geo::space::Rect<S>, slack: f32) -> bool {
    b.0 as f32 + slack >= r.origin.x
        && b.1 as f32 + slack >= r.origin.y
        && b.2 as f32 - slack <= r.origin.x + r.size.width
        && b.3 as f32 - slack <= r.origin.y + r.size.height
}

/// Card `w6-05b2-ii` — a two-row, one-column table for the TableView /
/// TableRowCells cases (a table's rows are mounted nodes, its cells placed
/// out of flow by the row's cell container).
#[derive(Clone)]
struct SweepTable {
    rows: usize,
    columns: Vec<openapp_model::ColumnSpec<u32>>,
    changes: openapp_model::Notifier<openapp_model::TableChange>,
}

impl SweepTable {
    fn new(rows: usize, label: &str, width: openapp_model::ColumnWidth) -> Self {
        Self {
            rows,
            columns: vec![openapp_model::ColumnSpec::new(0, label, width)],
            changes: openapp_model::Notifier::new(),
        }
    }
}

impl openapp_model::TableModel for SweepTable {
    type Item = String;
    type ColumnId = u32;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u32>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _: u32) -> Option<String> {
        Some(format!("cell {row}"))
    }
}

impl openapp_model::ModelPublisher for SweepTable {
    type Change = openapp_model::TableChange;
    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.changes.clone()
    }
}

fn sweep_table() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::table_view(SweepTable::new(
            2,
            "Name",
            openapp_model::ColumnWidth::Fixed(80.0),
        ))
        .cell_template(|_, _, s: &String| text(s.clone())),
    )
}

/// The TableRowCells case's oracle is the frame's ink, so its host table
/// paints none of its own: one row, a blank header label, a clear ground,
/// and a flex column (a fixed one wider than the table shows the table's
/// horizontal scroll indicator). What ink is left is the row's cells — the
/// target's own.
fn sweep_table_row() -> Box<dyn Widget> {
    use openapp_widget::Styled as _;
    Box::new(
        openapp_widgets::table_view(SweepTable::new(1, "", openapp_model::ColumnWidth::Flex(1)))
            .cell_template(|_, _, s: &String| text(s.clone()))
            .background(openapp_paint::Paint::TRANSPARENT),
    )
}

/// Card `w6-05b3b` — a 3×3 sheet of widget cells, frozen 1×1, so each of its
/// four quadrant nodes holds a cell. Only the corner's cell (0, 0) — in the
/// quadrant the sweep finds first — paints; the other quadrants' cells are
/// blank, so the ink the baseline (every cell blank) lacks is that quadrant's
/// own.
fn sweep_sheet_cells(blank: bool) -> Box<dyn Widget> {
    let model = openapp_model::SparseGridModel::<openapp_model::CellContent>::new();
    for r in 0..3u32 {
        for c in 0..3u32 {
            model.set_cell(openapp_model::CellAddr::new(r, c), model.new_widget_cell());
        }
    }
    Box::new(
        openapp_widgets::sheet_view(model)
            .row_axis(openapp_grid::engine::AxisMetrics::new(3, 24.0))
            .col_axis(openapp_grid::engine::AxisMetrics::new(3, 48.0))
            .frozen(openapp_grid::engine::Frozen::new(1, 1))
            .widget_cells(move |addr, _, _| {
                text(if blank || (addr.row, addr.col) != (0, 0) {
                    String::new()
                } else {
                    "w00".to_string()
                })
            }),
    )
}

fn sweep_sheet() -> Box<dyn Widget> {
    sweep_sheet_cells(false)
}

fn sweep_sheet_blank_cells() -> Box<dyn Widget> {
    sweep_sheet_cells(true)
}

/// Card `w6-05b2-ii` — an OPEN Combobox results body with a custom renderer
/// (its rows are mounted nodes it places), mounted in flow.
fn sweep_combobox_body() -> Box<dyn Widget> {
    let body = openapp_widgets::combobox::<String>(Signal::new(String::new()))
        .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
        .option_label(|s: &String| s.clone())
        .option_renderer(|s: &String, _| Box::new(text(s.clone())))
        .fresh_body_for_test();
    body.set_open_for_test(true);
    Box::new(body)
}

/// Card `w6-05b2-ii` (F4) — an OPEN CommandPalette with a custom renderer:
/// its body places the search field and the results host, the host places
/// the mounted custom rows.
fn sweep_palette() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::command_palette::<String>(Signal::new(true))
            .items(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
            .item_renderer(|s: &String, _| Box::new(text(s.clone()))),
    )
}

/// [`sweep_palette`] whose custom rows paint nothing (the PaletteRows case's
/// ink baseline).
fn sweep_palette_blank_rows() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::command_palette::<String>(Signal::new(true))
            .items(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
            .item_renderer(|_: &String, _| Box::new(openapp_widgets::spacer())),
    )
}

/// The hit-chain entry whose short `type_name` is `segment` (or
/// `segment<..>`), at `p`.
fn find_target(
    h: &HeadlessHarness<WidgetApp>,
    p: Point,
    segment: &str,
) -> Option<(WidgetId, Rect)> {
    h.hit_chain(p).into_iter().find_map(|e| {
        let short = e.type_name.rsplit("::").next().unwrap_or(e.type_name);
        (short == segment || short.starts_with(&format!("{segment}<")))
            .then_some((e.widget, e.bounds))
    })
}

/// The ink reach the widget itself DECLARES outside its bounds
/// (`Widget::ink_overflow` — a `Dialog`'s drop shadow is legitimately there).
fn declared_ink_reach<S>(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bounds: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let over = rt
        .arena()
        .get(id)
        .map(|w| w.ink_overflow())
        .unwrap_or_default();
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bounds.origin.x - over.left,
            bounds.origin.y - over.top,
        ),
        size: Size {
            width: bounds.size.width + over.left + over.right,
            height: bounds.size.height + over.top + over.bottom,
        },
    }
}

fn names_at(h: &HeadlessHarness<WidgetApp>, p: Point) -> Vec<&'static str> {
    h.hit_chain(p).iter().map(|e| e.type_name).collect()
}

/// Every laid-out widget in the window as `(type name, committed bounds)`, in
/// arena-walk order from the root.
fn laid_out(
    h: &HeadlessHarness<WidgetApp>,
) -> Vec<(
    &'static str,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let root = rt.root().expect("root set");
    let mut out = Vec::new();
    let arena = rt.arena();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else {
            continue;
        };
        if let Some(r) = bounds.get(&id) {
            out.push((w.type_name(), *r));
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    out
}

fn first_rect(
    all: &[(
        &'static str,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    )],
    name: &str,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    all.iter().find(|(n, _)| *n == name).map(|(_, r)| *r)
}

/// `inner` lies inside `outer` (half-pixel tolerance on each edge).
fn rect_inside<S>(inner: openapp_geo::space::Rect<S>, outer: openapp_geo::space::Rect<S>) -> bool {
    inner.origin.x + 0.5 >= outer.origin.x
        && inner.origin.y + 0.5 >= outer.origin.y
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + 0.5
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + 0.5
}

/// An inline dialog with a single, self-sizing body — the shape an app writes
/// inside a column.
fn untitled_dialog() -> Box<dyn Widget> {
    Box::new(dialog(button("OK")))
}
fn titled_dialog() -> Box<dyn Widget> {
    Box::new(dialog(button("OK")).title("Settings"))
}

#[test]
fn a_title_never_shrinks_the_dialog_it_is_added_to() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut plain = mount(untitled_dialog);
        let plain_ink = ink_bbox(&mut plain).expect("an untitled inline dialog paints its card");
        let (_, plain_bounds) = find_target(&plain, bbox_center(plain_ink), "Dialog")
            .unwrap_or_else(|| {
                panic!(
                    "hit names the Dialog; chain = {:?}",
                    names_at(&plain, bbox_center(plain_ink))
                )
            });

        let mut titled = mount(titled_dialog);
        let titled_ink = ink_bbox(&mut titled).expect(
            "a TITLED inline dialog paints its card — a title is CONTENT; it \
             must not switch the layout model and collapse the box (w3-01 item 4)",
        );
        let centre = bbox_center(titled_ink);
        let (titled_id, titled_bounds) =
            find_target(&titled, centre, "Dialog").unwrap_or_else(|| {
                panic!(
                    "hit names the titled Dialog at its ink centroid {centre:?}; \
                 chain = {:?}",
                    names_at(&titled, centre)
                )
            });

        // Width is the HUGGING axis for both (the column's cross axis), so it
        // compares: adding a title may only widen the card, never narrow it.
        assert!(
            titled_bounds.size.width >= plain_bounds.size.width - 0.5,
            "a title must not make the dialog NARROWER: untitled \
             {plain_bounds:?}, titled {titled_bounds:?}"
        );

        // The rule itself: the card is sized FROM its content. Both the title
        // header and the body lie inside it, and it is at least as tall as the
        // two of them stacked.
        let titled_committed = titled
            .app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .bounds_for_test_support()
            .get(titled_id)
            .expect("committed Dialog bounds");
        let all = laid_out(&titled);
        let title = first_rect(&all, "Text")
            .unwrap_or_else(|| panic!("the titled dialog mounts a header Text; tree = {all:?}"));
        let body = first_rect(&all, "Button")
            .unwrap_or_else(|| panic!("the titled dialog mounts its body; tree = {all:?}"));
        assert!(
            rect_inside(title, titled_committed) && rect_inside(body, titled_committed),
            "the card contains what it holds: title {title:?}, body {body:?}, \
             card {titled_bounds:?}"
        );
        assert!(
            titled_bounds.size.height >= title.size.height + body.size.height - 0.5,
            "a titled dialog is at least its title band PLUS its body: title \
             {title:?}, body {body:?}, card {titled_bounds:?}"
        );
        assert!(
            title.origin.y + title.size.height <= body.origin.y + 0.5,
            "the header band sits ABOVE the content, it does not overlap it: \
             title {title:?}, body {body:?}"
        );
        // measure == paint. A `Dialog` casts a drop shadow, which it DECLARES
        // through `ink_overflow` — so the ink must lie inside the bounds grown
        // by exactly that declared reach, and nowhere else.
        let reach = declared_ink_reach(&titled, titled_id, titled_bounds);
        assert!(
            bbox_inside(titled_ink, reach, AA_SLACK),
            "measure == paint: the titled dialog's ink {titled_ink:?} must lie \
             inside the bounds layout gave it {titled_bounds:?} grown by the \
             reach it declares itself ({reach:?})"
        );
    });
}

#[test]
fn a_tab_panel_sizes_itself_from_its_own_tab_strip() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        // Empty bodies: the ONLY content is the panel's own chrome — the tab
        // strip. It is still content, and it is never zero-sized.
        let mut h = mount(|| {
            Box::new(tab_panel(Signal::new(0u8)).tab(0u8, "One", column()).tab(
                1u8,
                "Two",
                column(),
            ))
        });
        let ink = ink_bbox(&mut h).expect(
            "a TabPanel whose bodies are empty still paints its tab strip — a \
             widget that can only FILL takes its intrinsic size from its \
             content, and the strip is content (w3-01 item 8)",
        );
        let centre = bbox_center(ink);
        let (_, bounds) = find_target(&h, centre, "TabPanel").unwrap_or_else(|| {
            panic!(
                "hit names the TabPanel at its ink centroid {centre:?}; chain \
                 = {:?}",
                names_at(&h, centre)
            )
        });
        assert!(
            bbox_inside(ink, bounds, AA_SLACK),
            "measure == paint: the strip's ink {ink:?} must lie inside the \
             bounds layout gave the panel {bounds:?}"
        );
    });
}

/// Discriminator control: the two arms measure a HUGGING parent, and a widget
/// that has always sized itself from its content passes them. A `text` in the
/// same column paints ink inside its own bounds — so a failure above is the
/// structural collapse, not a broken probe.
#[test]
fn the_probe_passes_a_widget_that_has_an_intrinsic_size() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(|| Box::new(text("Anchor")));
        let ink = ink_bbox(&mut h).expect("a Text paints ink");
        assert!(
            ink.0 as f32 >= INSET - 1.0 && ink.1 as f32 >= INSET - 1.0,
            "the probe reads the LAID-OUT position, not the window origin: {ink:?}"
        );
        let (_, bounds) = find_target(&h, bbox_center(ink), "Text").unwrap_or_else(|| {
            panic!(
                "hit names the Text; chain = {:?}",
                names_at(&h, bbox_center(ink))
            )
        });
        assert!(
            bbox_inside(ink, bounds, AA_SLACK),
            "ink {ink:?} ⊆ bounds {bounds:?}"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// w3-12 — THE ROSTER SWEEP over every `StructuralContainer` widget.
// ═════════════════════════════════════════════════════════════════════════════
//
// The two arms above pin the two widgets w3-01 fixed, by name and by their own
// contract. This sweep asks the SAME question of every widget in the family,
// derived from the source so a new one cannot join it unnoticed.
//
// Three invariants, no numbers and no exemption list:
//
// * **(a) ink ⊆ own box** — every pixel a widget paints lies inside the bounds
//   layout gave it, widened by the reach the widget itself DECLARES
//   (`ink_overflow`: a dialog's drop shadow is legitimately outside). Ink
//   beyond that is a damage and hit-test bug, not only a layout one.
// * **(b) non-empty content ⇒ a box on BOTH axes** — every case below is built
//   with real content, so a zero extent is the structural collapse.
// * **(c) the cross extent is the widget's own** — mounted alone, without the
//   sibling that sets the hugging column's cross axis, the widget keeps the
//   same width. A widget that takes its siblings' extent is not sized by its
//   content; it is sized by its neighbours.
//
// A widget whose contract is FILL is not exempt from any of the three: it
// either brings a documented minimum or refuses LOUDLY. Silently painting
// nothing is the one answer that is never allowed.

/// One `StructuralContainer` widget, built with NON-EMPTY content.
#[derive(Clone, Copy)]
struct Structural {
    /// The implementing type as the source spells it (no generic parameters).
    impl_type: &'static str,
    build: WidgetCtor,
    setup: StructuralSetup,
}
#[derive(Clone, Copy)]
enum StructuralSetup {
    Plain,
    RestingToast,
    HoveredTooltip,
    OpenFindBar,
    /// Card `w6-05b2-ii` — mounted as `Plain`, but the ink arm's oracle is the
    /// ink the TARGET adds: the pixels that differ from the same case built by
    /// this baseline, whose target content paints nothing. For a target nested
    /// in a host that paints its own chrome around it (the frame-wide oracle
    /// would read the host's ink as the target's).
    InkAgainst(WidgetCtor),
}
impl Structural {
    fn plain(impl_type: &'static str, build: WidgetCtor) -> Self {
        Self {
            impl_type,
            build,
            setup: StructuralSetup::Plain,
        }
    }
    fn mount(self, sibling: bool) -> HeadlessHarness<WidgetApp> {
        let mut h = if matches!(self.setup, StructuralSetup::OpenFindBar) {
            use openapp_widget::Styled;
            openapp_text::install_default_text_model_registry_factory();

            let receiving_viewport = Size {
                width: 640.0,
                height: WIN.height,
            };
            let app = WidgetApp::new_once(move || {
                // A real searchable recipient; its unrelated chrome contributes
                // no ink to the presenter's unchanged whole-frame oracle.
                let recipient = openapp_widgets::container().opacity(0.0).body(
                    openapp_widgets::text_field(openapp_text::EditHistory::new(
                        openapp_text::GapBuffer::new(),
                    ))
                    .build(),
                );
                let content = if sibling {
                    column().child(spacer_of(INSET))
                } else {
                    column()
                };
                WidgetApp::root(content.child(recipient))
            })
            .with_find_bar(openapp_widgets::find_bar_surface)
            .theme(Signal::new(Theme::light()));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = receiving_viewport;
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
            assert!(
                box_of(&h, "FindBar").is_none(),
                "closed presenter is not a live root"
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Tab,
                    modifiers: openapp_platform::Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Character("f".into()),
                    modifiers: openapp_platform::Modifiers::NONE
                        .with_cmd(true)
                        .with_accelerator(true),
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (id, bar) =
                box_of(&h, "FindBar").expect("actual installed and opened FindBar root");
            let runtime = h.app().runtime(WindowId::MAIN).expect("receiving runtime");
            assert!(runtime.live_geometry_roots_for_test().contains(&id));
            let matching_roots = {
                let arena = runtime.arena();
                runtime
                    .live_geometry_roots_for_test()
                    .into_iter()
                    .filter(|root| {
                        arena.get(*root).is_some_and(|widget| {
                            widget.type_name().rsplit("::").next() == Some("FindBar")
                        })
                    })
                    .count()
            };
            assert_eq!(matching_roots, 1, "one actually installed FindBar root");
            let viewport = runtime
                .bounds_for_test_support()
                .get(runtime.root().unwrap())
                .unwrap();
            assert_eq!(
                viewport.size, receiving_viewport,
                "actual receiving-window viewport"
            );
            assert!(
                rect_inside(bar, viewport),
                "opened bar must be anchored inside its receiving viewport"
            );
            h
        } else if matches!(self.setup, StructuralSetup::HoveredTooltip) {
            let build = self.build;
            let app = WidgetApp::new_once(move || {
                let content = if sibling {
                    column().child(spacer_of(INSET))
                } else {
                    column()
                };
                // The hover producer is outside the measured column. It paints
                // no ink, so the existing whole-frame containment oracle still
                // measures only the structural presenter, without a crop/mask.
                WidgetApp::root(
                    openapp_widgets::row()
                        .child(StructuralTooltipOwner)
                        .child(spacer_of(INSET))
                        .child(content.child(build())),
                )
            })
            .theme(Signal::new(Theme::light()));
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
            let owner = h
                .find(openapp_platform::query::Query::label(
                    STRUCTURAL_TOOLTIP_OWNER,
                ))
                .unique_ax()
                .expect("real tooltip producer");
            assert!(
                owner.widget_id().is_some(),
                "physical owner has canonical arena identity"
            );
            let rect = owner.bounds.expect("committed physical tooltip owner");
            assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
            let pos = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width * 0.5,
                rect.origin.y + rect.size.height * 0.5,
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert!(
                h.find(openapp_platform::query::Query::label(
                    STRUCTURAL_TOOLTIP_TEXT
                ))
                .unique_ax()
                .is_some(),
                "authoritative hover exposes real bubble content"
            );
            let (_, presenter) = box_of(&h, self.impl_type).expect("ordinary presenter");
            assert!(
                rect.origin.x + rect.size.width <= presenter.origin.x,
                "producer is outside the measured hugging subtree"
            );
            h
        } else if sibling {
            mount(self.build)
        } else {
            mount_alone(self.build)
        };
        match self.setup {
            StructuralSetup::Plain | StructuralSetup::InkAgainst(_) => {}
            StructuralSetup::RestingToast => {
                let (id, _) = box_of(&h, self.impl_type).expect("actual mounted queue");
                let queue = {
                    let runtime = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .expect("real receiving runtime");
                    let arena = runtime.arena();
                    (arena.get(id).expect("resident queue") as &dyn std::any::Any)
                        .downcast_ref::<openapp_widgets::ToastQueue>()
                        .expect("typed queue case")
                        .clone()
                };
                assert_eq!(
                    queue.visible_count(),
                    1,
                    "the roster case owns one real notification"
                );
                let (_, target) = queue
                    .slide_in_endpoints(0)
                    .expect("real mounted slide plan");
                queue.pin_slide_coordinate_for_test(0, target);
                h.tick();
                assert_eq!(
                    queue.slide_in_value(0),
                    Some(target),
                    "declared resting pose, not an offscreen animation"
                );
                assert!(
                    box_of(&h, "ToastRow").is_some() && box_of(&h, "ToastPill").is_some(),
                    "the public Queue fixture uses its real row and pill"
                );
            }
            StructuralSetup::HoveredTooltip | StructuralSetup::OpenFindBar => {}
        }
        if !matches!(
            self.setup,
            StructuralSetup::Plain | StructuralSetup::InkAgainst(_)
        ) {
            assert!(
                ink_bbox(&mut h).is_some(),
                "live presenter setup must paint nonempty content"
            );
        }
        h
    }
}
const STRUCTURAL_TOOLTIP_OWNER: &str = "Structural tooltip owner";
const STRUCTURAL_TOOLTIP_TEXT: &str = "Structural tooltip content";
/// A genuine accessible hover target with no unrelated painted decoration.
/// Its explicit extent belongs to another subtree, never the presenter's floor.
struct StructuralTooltipOwner;
impl openapp_widget::Renderable for StructuralTooltipOwner {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StructuralTooltipOwner {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.tooltip(openapp_widget::MaybeSignal::value(
            STRUCTURAL_TOOLTIP_TEXT.to_owned(),
        ));
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 16.0,
            height: 16.0,
        }))
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Generic)
                .with_name(Some(STRUCTURAL_TOOLTIP_OWNER.into())),
        )
    }
}

/// A minimal `FormFields` carrying one real field, so the dialog has content.
struct OneField(Signal<String>);

impl openapp_widget::Renderable for OneField {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OneField {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl openapp_widgets::FormFields for OneField {
    type Values = ();
    fn fields(&self) -> Vec<openapp_widgets::FormField> {
        vec![openapp_widgets::FormField::new(
            "Name",
            openapp_widgets::FormFieldKind::text(self.0.clone()),
            false,
        )]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), openapp_widgets::FormError> {
        Ok(())
    }
}

fn sweep_kanban(card: bool) -> Box<dyn Widget> {
    let cards = if card {
        vec![openapp_widgets::KanbanCard::new(
            openapp_widgets::KanbanCardId::new(10),
            openapp_widgets::KanbanColumnId::new(1),
            "Review",
        )]
    } else {
        Vec::new()
    };
    Box::new(
        openapp_widgets::KanbanBoard::new(Signal::new(openapp_widgets::KanbanDocument::new(
            vec![
                openapp_widgets::KanbanColumn::new(openapp_widgets::KanbanColumnId::new(1), "Todo"),
                openapp_widgets::KanbanColumn::new(openapp_widgets::KanbanColumnId::new(2), "Done"),
            ],
            cards,
        )))
        .expect("a valid board"),
    )
}

fn sweep_schedule(event: bool) -> Box<dyn Widget> {
    let day = openapp_civil::CalendarDate::from_ymd(2026, 11, 1);
    let events = if event {
        vec![openapp_widgets::ScheduleEvent::new(
            openapp_widgets::ScheduleEventId::new(1),
            "Review",
            openapp_widgets::ScheduleRange::AllDay(
                day,
                openapp_civil::CalendarDate::from_ymd(2026, 11, 2),
            ),
        )]
    } else {
        Vec::new()
    };
    let view = openapp_widgets::SchedulerView::new(
        Signal::new(openapp_widgets::ScheduleDocument::new(events)),
        day,
        openapp_widgets::CivilTimeZone::named("America/Los_Angeles").unwrap(),
    )
    .expect("a valid schedule");
    // The agenda lists its events from the top of the surface, so the tile is
    // inside the strip this small window leaves the board's scroll area.
    view.handle()
        .set_mode(openapp_widgets::ScheduleMode::Agenda);
    Box::new(view)
}

fn structural_cases() -> Vec<Structural> {
    use openapp_widget::Styled as _;
    use openapp_widgets::{
        about_dialog, date_time_picker, disclosure_group, dock_area, dock_panel, form_dialog,
        modal_dialog, number_field, sidebar, splitter, stack, toolbar, wizard, CalendarDate,
        DateTime, DockLayout, DockPanelId, Time, WizardPage,
    };
    vec![
        // The boards' scroll content places its cards and events itself. Each
        // board paints its own chrome (title, toolbar, status) around the
        // surface, so the ink oracle is what the placed content ADDS over the
        // same board with nothing to place.
        Structural {
            impl_type: "KanbanSurface",
            build: || sweep_kanban(true),
            setup: StructuralSetup::InkAgainst(|| sweep_kanban(false)),
        },
        Structural {
            impl_type: "ScheduleSurface",
            build: || sweep_schedule(true),
            setup: StructuralSetup::InkAgainst(|| sweep_schedule(false)),
        },
        Structural::plain("NotificationBanner", || {
            Box::new(
                openapp_widgets::notification_banner("Banner")
                    .action("Save")
                    .dismissible(true),
            )
        }),
        Structural::plain("MenuBar", || {
            Box::new(openapp_widgets::MenuBar::new(
                openapp_platform_services::MenuDef::new(
                    "root",
                    vec![openapp_platform_services::MenuItem::submenu(
                        openapp_platform_services::MenuDef::new("File", vec![]),
                    )],
                ),
            ))
        }),
        Structural::plain("Menu", || {
            Box::new(openapp_widgets::Menu::new(vec![
                openapp_platform_services::MenuItem::submenu(
                    openapp_platform_services::MenuDef::new(
                        "Recent",
                        vec![openapp_platform_services::MenuItem::disabled("Report")],
                    ),
                ),
            ]))
        }),
        Structural {
            impl_type: "ChipGroup",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(
                    openapp_widgets::ChipGroup::new(Signal::new(vec!["Alpha", "Bravo"]))
                        .chip_builder(|label| openapp_widgets::chip(*label)),
                )
            },
        },
        Structural {
            // The body variant is out of flow; measure its expanded rest pose,
            // with the same public no-animation setting on the no-ink control.
            impl_type: "DisclosureContentHost",
            build: || {
                Box::new(
                    disclosure_group("More", Signal::new(true))
                        .animate(false)
                        .body(text("disclosed body")),
                )
            },
            setup: StructuralSetup::InkAgainst(|| {
                Box::new(
                    disclosure_group("More", Signal::new(true))
                        .animate(false)
                        .body(text("disclosed body").opacity(0.0)),
                )
            }),
        },
        Structural {
            impl_type: "Splitter",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(Splitter::new_boxed(vec![
                    (column().child(text("leading"))).into_boxed_widget(),
                    (column().child(text("trailing"))).into_boxed_widget(),
                ]))
            },
        },
        Structural {
            impl_type: "Splitter",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(splitter(vec![
                    column().child(text("L")),
                    column().child(text("R")),
                ]))
            },
        },
        Structural {
            impl_type: "Wizard",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(
                    wizard(Signal::new(0usize))
                        .page(WizardPage::new("Step one", text("page body"))),
                )
            },
        },
        Structural {
            impl_type: "AboutDialog",
            setup: StructuralSetup::Plain,
            build: || Box::new(about_dialog(Signal::new(true))),
        },
        Structural {
            impl_type: "Stack",
            setup: StructuralSetup::Plain,
            build: || Box::new(stack().child(text("stacked"))),
        },
        // w3-16 addendum (openapp-65, sheet 3): its one child is sized to the
        // row, so a row in a hugging parent has nothing to size itself from.
        Structural {
            impl_type: "SelectableRow",
            setup: StructuralSetup::Plain,
            build: || Box::new(openapp_widgets::selectable_row(text("row"))),
        },
        Structural {
            impl_type: "Toolbar",
            setup: StructuralSetup::Plain,
            build: || Box::new(toolbar().child(button("A")).child(button("B"))),
        },
        Structural {
            impl_type: "Sidebar",
            setup: StructuralSetup::Plain,
            build: || Box::new(sidebar(column().child(text("nav")))),
        },
        Structural {
            impl_type: "ModalDialog",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(modal_dialog(
                    Signal::new(true),
                    column().child(text("modal body")),
                ))
            },
        },
        Structural {
            impl_type: "TabPanel",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(
                    tab_panel(Signal::new(0u8))
                        .tab(0u8, "One", text("body one"))
                        .tab(1u8, "Two", text("body two")),
                )
            },
        },
        Structural {
            impl_type: "DisclosureGroup",
            setup: StructuralSetup::Plain,
            build: || Box::new(disclosure_group("More", Signal::new(true)).body(text("disclosed"))),
        },
        Structural {
            impl_type: "DateTimePicker",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(date_time_picker(Signal::new(DateTime::new(
                    CalendarDate::from_ymd(2026, 1, 15),
                    Time::from_hms(10, 30, 0),
                ))))
            },
        },
        Structural {
            impl_type: "NumberField",
            setup: StructuralSetup::Plain,
            build: || Box::new(number_field(Signal::new(Some(7i32)))),
        },
        // Launch-widgets lane A — the NumberField shape: the embedded text
        // field placed out of flow inside its own measured band.
        Structural {
            impl_type: "SearchField",
            setup: StructuralSetup::Plain,
            build: || Box::new(openapp_widgets::search_field(Signal::new(String::new()))),
        },
        // Card `w3-33` — the trigger IS its editable field, placed out of flow
        // inside a box that is its own measured band (`OwnSize::Measured`).
        // w6-05b2-i: a list's rows are mounted nodes placed out of flow; the
        // list's own box is its measured content extent, a row's its child's.
        Structural {
            impl_type: "VirtualList",
            setup: StructuralSetup::Plain,
            // w5-206: A list's width is a
            // declared fact: its item width.
            build: || {
                Box::new(
                    openapp_widgets::virtual_list(
                        openapp_model::VecModel::from(vec!["one".to_string(), "two".to_string()]),
                        |s: &String, _| text(s.clone()),
                    )
                    .item_width(SWEEP_ITEM_WIDTH),
                )
            },
        },
        Structural {
            impl_type: "ColumnView",
            setup: StructuralSetup::Plain,
            build: || {
                let mut model = openapp_model::MapTreeModel::new(0u32, "root".to_owned());
                model.insert_child(0, 1, "first".to_owned()).unwrap();
                model.insert_child(1, 2, "second".to_owned()).unwrap();
                Box::new(
                    openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
                        .selection(Signal::new(openapp_model::Selection::single(1u32))),
                )
            },
        },
        Structural {
            impl_type: "ListView",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(
                    openapp_widgets::list_view(
                        openapp_model::VecModel::from(vec!["one".to_string(), "two".to_string()]),
                        |s: &String, _| text(s.clone()),
                    )
                    .item_width(SWEEP_ITEM_WIDTH),
                )
            },
        },
        Structural {
            impl_type: "ItemRow",
            setup: StructuralSetup::Plain,
            // w5-206: a row is placed at its host's width, so it takes the
            // host's declared item width.
            build: || {
                Box::new(
                    openapp_widgets::list_view(
                        openapp_model::VecModel::from(vec!["row".to_string()]),
                        |s: &String, _| text(s.clone()),
                    )
                    .item_width(SWEEP_ITEM_WIDTH),
                )
            },
        },
        // w6-05b2-ii: a table's rows are mounted nodes; a row's cell
        // container places its cells at their column bands.
        Structural {
            impl_type: "TableView",
            setup: StructuralSetup::Plain,
            build: sweep_table,
        },
        Structural {
            impl_type: "TableRowCells",
            setup: StructuralSetup::Plain,
            build: sweep_table_row,
        },
        // w6-05b3b: a sheet with widget cells places its four quadrant
        // nodes on its content bands; a quadrant places its mounted cells.
        // The quadrant sits inside the sheet's chrome: its ink is what its
        // cells add over a sheet whose cells paint nothing.
        Structural {
            impl_type: "SheetView",
            setup: StructuralSetup::Plain,
            build: sweep_sheet,
        },
        Structural {
            impl_type: "SheetQuadrant",
            setup: StructuralSetup::InkAgainst(sweep_sheet_blank_cells),
            build: sweep_sheet,
        },
        // w6-05b2-ii: a Combobox's custom rows are mounted nodes its results
        // body places.
        Structural {
            impl_type: "ComboboxBody",
            setup: StructuralSetup::Plain,
            build: sweep_combobox_body,
        },
        // w6-05b2-ii (F4): the palette body places its search field and its
        // results host; the host places the mounted custom rows.
        Structural {
            impl_type: "PaletteBody",
            setup: StructuralSetup::Plain,
            build: sweep_palette,
        },
        // The results host sits inside the palette's chrome: its ink is what
        // its rows add over a palette whose rows paint nothing.
        Structural {
            impl_type: "PaletteRows",
            setup: StructuralSetup::InkAgainst(sweep_palette_blank_rows),
            build: sweep_palette,
        },
        Structural {
            impl_type: "Combobox",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(
                    openapp_widgets::combobox::<String>(Signal::new("Bravo".to_string()))
                        .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
                        .option_label(|s: &String| s.clone()),
                )
            },
        },
        Structural {
            impl_type: "FormDialog",
            setup: StructuralSetup::Plain,
            build: || {
                Box::new(form_dialog(
                    Signal::new(true),
                    OneField(Signal::new(String::new())),
                ))
            },
        },
        // ToastQueue, TooltipOverlay and FindBar stay below.
        Structural {
            impl_type: "DockArea",
            setup: StructuralSetup::Plain,
            build: || {
                let id: DockPanelId = openapp_widgets::DockPanelId::named("1");
                Box::new(dock_area(DockLayout::leaf(id)).panel(dock_panel(id, text("docked"))))
            },
        },
        Structural {
            impl_type: "DockPanel",
            setup: StructuralSetup::Plain,
            build: || Box::new(dock_panel(DockPanelId::named("2"), text("panel body"))),
        },
        // Reconciled: w5-150 retires transparent wrappers, not these live
        // structural presenters. Keep their nonempty, authoritative setup paths.
        Structural {
            impl_type: "ToastQueue",
            setup: StructuralSetup::RestingToast,
            build: || {
                let queue = openapp_widgets::ToastQueue::new();
                queue.push(openapp_widgets::Toast::info("Structural notification"));
                Box::new(queue)
            },
        },
        Structural {
            impl_type: "TooltipOverlay",
            setup: StructuralSetup::HoveredTooltip,
            build: || {
                let mut tooltip = openapp_widgets::TooltipOverlay::new();
                tooltip.set_delay(std::time::Duration::ZERO);
                Box::new(tooltip)
            },
        },
        Structural {
            impl_type: "FindBar",
            setup: StructuralSetup::OpenFindBar,
            build: || {
                panic!("FindBar is installed through its actual findable registry, never inline")
            },
        },
    ]
}

// ── the discriminator: an UNDECLARED structural container still collapses ────

/// A structural container that says NOTHING — `Widget::content_floor` takes its
/// `None` default. It exists so the sweep cannot be vacuous: if the arms above
/// ever go green for the wrong reason, this one goes green too and says so.
struct UndeclaredStructural {
    pending: Vec<Box<dyn Widget>>,
    placed: Vec<WidgetId>,
}

impl openapp_widget::Renderable for UndeclaredStructural {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for UndeclaredStructural {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "UndeclaredStructural"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.placed.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        for child in std::mem::take(&mut self.pending) {
            let (id, _h) = arena.insert_dyn(child);
            self.placed.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.placed.first()?;
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    // NO `content_floor` override — that is the whole point.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(
            self.placed
                .iter()
                .map(|&id| {
                    openapp_widget::StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local> {
                            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                0.0, 0.0,
                            ),
                            size: own_solved_size,
                        },
                    )
                })
                .collect(),
        ))
    }
}

/// **The sweep is not vacuous.** A structural container that declares no
/// content floor STILL collapses in a hugging parent — so a green sweep above
/// means the declarations reached the pixels, not that the probe stopped
/// looking.
///
/// This is the negative control for `w3-12`: it reproduces the zero fixpoint on
/// demand, with a widget whose only distinguishing feature is the missing
/// declaration.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_undeclared_structural_container_still_collapses() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(|| {
            Box::new(UndeclaredStructural {
                pending: vec![Box::new(text("wide enough to measure"))],
                placed: Vec::new(),
            })
        });
        let (_, bounds) =
            box_of(&h, "UndeclaredStructural").expect("the control is laid out at all");
        assert!(
            bounds.size.width <= INSET + 0.5,
            "CONTROL — a structural container that declares no `content_floor` must STILL \
             take its width from its sibling ({INSET}px), not from its content. It measured \
             {}px, which means the floor is reaching containers that never asked for one and \
             every green in this file is suspect.",
            bounds.size.width
        );
        let _ = ink_bbox(&mut h);
    });
}

/// The SAME hugging parent as [`mount`], minus the sibling inside the column —
/// so the column's cross extent can only come from the widget itself. The
/// `(c)` half of the sweep: the two mounts must agree.
fn mount_alone(build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::row()
                .child(spacer_of(INSET))
                .child(column().child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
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

/// The laid-out box of the widget whose SHORT type name is `segment` (generic
/// parameters ignored — `Sidebar<Column>` answers to `Sidebar`).
fn box_of(
    h: &HeadlessHarness<WidgetApp>,
    segment: &str,
) -> Option<(
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    // One Rust enum host exposes distinct header/body debug names. Only its
    // actual body variant is structural; resolve that mounted node explicitly.
    let segment = if segment == "DisclosureContentHost" {
        "DisclosureBodyHost"
    } else {
        segment
    };
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut stack = rt.live_geometry_roots_for_test();
    let mut visited = std::collections::HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(w) = arena.get(id) else {
            continue;
        };
        let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
        let short = short.split('<').next().unwrap_or(short);
        if short == segment {
            if let Some(r) = bounds.get(&id) {
                return Some((id, *r));
            }
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    None
}

/// The production source this sweep reads, stated POSITIVELY: the two crates
/// whose widgets ship in every app.
///
/// `openapp-widgets/src` is the widget library; `openapp-widget/src` is the
/// runtime (it ships no structural container since w5-150 made `CrossFade` a
/// transparent wrapper; it is read so a new one cannot go unseen). A
/// third crate, `openapp-devtools`, also has them — nine of them — but its
/// widgets are the developer tools, not an app's widget set, and the owner
/// gave DevTools its own latitude. They are NOT silently dropped: they are
/// printed by the report-only arm below, so the set cannot grow unseen.
fn scanned_crate_roots() -> Vec<PathBuf> {
    let widgets = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let widget = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .join("openapp-widget")
        .join("src");
    vec![widgets, widget]
}

/// Every `impl … Widget for X` in [`scanned_crate_roots`] whose body
/// CONSTRUCTS a `TaffyStyleContribution::StructuralContainer`, mapped to
/// whether that same impl block also overrides `content_floor`. Comment-blind,
/// and `#[cfg(test)]` modules are skipped so an in-crate test fixture is not
/// mistaken for a shipped widget.
/// Every non-comment line of the shipped widget sources, with the widget type
/// whose `impl … Widget for` block it sits in. `#[cfg(test)]` modules are
/// skipped: an in-crate fixture is not a shipped widget (`runtime.rs`'s
/// `PlacingContainer`).
// Follow declarations, including #[path], so an external cfg(test) module
// cannot re-enter the production census merely because its file lives in src.
fn production_module_files(file: &Path, out: &mut std::collections::BTreeSet<PathBuf>) {
    fn modules(
        items: &[syn::Item],
        source_dir: &Path,
        module_dir: &Path,
        out: &mut std::collections::BTreeSet<PathBuf>,
    ) {
        for item in items {
            let syn::Item::Mod(module) = item else {
                continue;
            };
            if module.attrs.iter().any(|attr| {
                attr.path().is_ident("cfg")
                    && attr
                        .parse_args::<syn::Path>()
                        .is_ok_and(|path| path.is_ident("test"))
            }) {
                continue;
            }
            let child_dir = module_dir.join(module.ident.to_string());
            if let Some((_, children)) = &module.content {
                modules(children, &child_dir, &child_dir, out);
                continue;
            }
            let explicit = module.attrs.iter().find_map(|attr| {
                if !attr.path().is_ident("path") {
                    return None;
                }
                let syn::Meta::NameValue(meta) = &attr.meta else {
                    return None;
                };
                let syn::Expr::Lit(value) = &meta.value else {
                    return None;
                };
                let syn::Lit::Str(path) = &value.lit else {
                    return None;
                };
                Some(source_dir.join(path.value()))
            });
            let file = explicit.unwrap_or_else(|| {
                let flat = module_dir.join(format!("{}.rs", module.ident));
                if flat.exists() {
                    flat
                } else {
                    child_dir.join("mod.rs")
                }
            });
            production_module_files(&file, out);
        }
    }
    if !out.insert(file.to_owned()) {
        return;
    }
    let source = fs::read_to_string(file)
        .unwrap_or_else(|error| panic!("module {}: {error}", file.display()));
    let parsed = syn::parse_file(&source).expect("parse declared source module");
    let parent = file.parent().expect("source parent");
    let stem = file.file_stem().unwrap().to_str().unwrap();
    let module_dir = if matches!(stem, "lib" | "mod" | "main") {
        parent.to_owned()
    } else {
        parent.join(stem)
    };
    modules(&parsed.items, parent, &module_dir, out);
}

#[test]
fn structural_module_census_excludes_test_modules_but_keeps_production_siblings() {
    let dir =
        std::env::temp_dir().join(format!("openapp-structural-modules-{}", std::process::id()));
    fs::create_dir_all(dir.join("production")).unwrap();
    fs::write(
        dir.join("lib.rs"),
        "#[cfg(test)] mod tests; mod production; #[path = \"renamed.rs\"] mod renamed;",
    )
    .unwrap();
    fs::write(dir.join("tests.rs"), "mod absent_test_dependency;").unwrap();
    fs::write(dir.join("production.rs"), "mod child;").unwrap();
    fs::write(dir.join("production/child.rs"), "struct ActualProduction;").unwrap();
    fs::write(dir.join("renamed.rs"), "struct PathMappedProduction;").unwrap();
    let mut files = std::collections::BTreeSet::new();
    production_module_files(&dir.join("lib.rs"), &mut files);
    let actual: std::collections::BTreeSet<_> = files
        .iter()
        .map(|file| file.strip_prefix(&dir).unwrap().to_owned())
        .collect();
    assert_eq!(
        actual,
        [
            "lib.rs",
            "production.rs",
            "production/child.rs",
            "renamed.rs"
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect()
    );
    fs::remove_dir_all(dir).unwrap();
}

fn for_each_production_line(mut on_line: impl FnMut(&str, Option<&str>)) {
    let mut files = std::collections::BTreeSet::new();
    for root in scanned_crate_roots() {
        production_module_files(&root.join("lib.rs"), &mut files);
    }
    for path in files {
        let src = fs::read_to_string(&path).expect("read source");
        let mut current: Option<String> = None;
        let mut test_depth: Option<usize> = None;
        let mut depth = 0usize;
        let mut pending_cfg_test = false;
        for line in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
        {
            let code = line.trim();
            if code.starts_with("#[cfg(test)]") {
                pending_cfg_test = true;
            }
            let opens = code.matches('{').count();
            let closes = code.matches('}').count();
            if pending_cfg_test && opens > 0 {
                test_depth = Some(depth);
                pending_cfg_test = false;
            }
            depth = depth + opens - closes.min(depth + opens);
            if let Some(td) = test_depth {
                if depth <= td {
                    test_depth = None;
                }
                continue;
            }
            if code.starts_with("impl") {
                if let Some(at) = code.find(" Widget for ") {
                    let name: String = code[at + " Widget for ".len()..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    current = (!name.is_empty()).then_some(name);
                }
            }
            on_line(code, current.as_deref());
        }
    }
}

fn structural_impls_in_source() -> std::collections::BTreeMap<String, bool> {
    let mut structural = std::collections::BTreeSet::new();
    let mut declares = std::collections::BTreeSet::new();
    for_each_production_line(|code, current| {
        // The CONSTRUCTION, not a `match` arm: the constructor call (or, in
        // openapp-widget's own sources, the struct literal) opens here.
        if code.contains("TaffyStyleContribution::structural(")
            || code.contains("TaffyStyleContribution::StructuralContainer {")
        {
            if let Some(name) = current {
                structural.insert(name.to_string());
            }
        }
        if code.starts_with("fn content_floor(") {
            if let Some(name) = current {
                declares.insert(name.to_string());
            }
        }
    });
    structural
        .into_iter()
        .map(|n| {
            let d = declares.contains(&n);
            (n, d)
        })
        .collect()
}

#[test]
fn every_structural_container_widget_is_in_the_sweep() {
    let impls = structural_impls_in_source();
    assert!(
        impls.contains_key("TabPanel")
            && impls.contains_key("Splitter")
            && impls.contains_key("Sidebar"),
        "SANITY: the source scan found no `impl Widget for TabPanel/Splitter/Sidebar` that \
         constructs a `StructuralContainer` — the scan is broken, not the widgets: {impls:?}"
    );
    let named: std::collections::BTreeSet<String> = impls.keys().cloned().collect();
    let cased: std::collections::BTreeSet<String> = structural_cases()
        .iter()
        .map(|c| c.impl_type.to_string())
        .collect();
    let missing: Vec<_> = named.difference(&cased).collect();
    let stale: Vec<_> = cased.difference(&named).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "every widget that places its children out of flow has to answer this sweep — a \
         structural container is sized by its own content or it collapses, and there is no \
         exemption list:\n  places out of flow, no case: {missing:?}\n  case without a \
         structural impl: {stale:?}"
    );
}

/// **Every structural container DECLARES how its children combine.**
///
/// The `Widget::content_floor` default is `None`, and an empty trait default is
/// the house's "vacuous assertion" hazard: a new structural widget that says
/// nothing would silently rejoin the zero fixpoint and the behavioural sweep
/// would blame its innermost child. This arm closes that by reading the source
/// — a widget that constructs a `StructuralContainer` overrides
/// `content_floor` in the same impl block, or it is named here.
///
/// RED by design on the four the flat combinator cannot serve (card `w3-16`):
/// `Wizard` and `DockArea`, whose floors are TREES (a wizard overlays its pages
/// and stacks the chrome row under them; a dock area carves a `DockLayout` tree
/// with floats overlaying docked panels), and `NumberField` and
/// `DateTimePicker`, which are controls made of parts rather than containers at
/// all. Each has a card; none has an exemption.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn every_structural_container_declares_how_its_children_combine() {
    let impls = structural_impls_in_source();
    let silent: Vec<&String> = impls
        .iter()
        .filter(|(_, declares)| !**declares)
        .map(|(n, _)| n)
        .collect();
    assert!(
        silent.is_empty(),
        "{} structural container(s) place their children out of flow and say NOTHING about \
         how those children combine, so nothing floors them and they collapse to zero in a \
         hugging parent (w3-12). Each must override `Widget::content_floor`:\n  {:?}\n\
         Wizard / DockArea need a floor shaped like a TREE, NumberField / DateTimePicker \
         are controls made of parts, and AboutDialog is MODAL-ROOTED (its visual is the \
         inner modal the runtime commits at the window rect) — all five are card `w3-16` \
         (boxes not derived from their children), and this arm stays RED until it lands \
         rather than listing them as exempt.",
        silent.len(),
        silent
    );
}

/// **REPORT-ONLY — the structural containers in `openapp-devtools`.**
///
/// The developer tools are not an app's widget set and the owner gave them
/// their own latitude, so this arm asserts nothing about them. It PRINTS them
/// with whether each declares a `content_floor`, so the set cannot grow unseen
/// — the alternative, leaving them out of the scan, would be green by
/// omission, which is how a feature-gated corner rots.
#[test]
fn report_devtools_structural_containers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .join("openapp-devtools")
        .join("src");
    if !root.exists() {
        println!("openapp-devtools/src not present — nothing to report");
        return;
    }
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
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
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut rows: Vec<(String, bool)> = Vec::new();
    for path in files {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let mut current: Option<String> = None;
        let mut structural: Option<String> = None;
        let mut declared = false;
        for line in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
        {
            let code = line.trim();
            if code.starts_with("impl") {
                if let Some(at) = code.find(" Widget for ") {
                    if let Some(prev) = structural.take() {
                        rows.push((prev, declared));
                    }
                    declared = false;
                    let name: String = code[at + " Widget for ".len()..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    current = (!name.is_empty()).then_some(name);
                }
            }
            if code.contains("TaffyStyleContribution::structural(")
                || code.contains("TaffyStyleContribution::StructuralContainer {")
            {
                structural = current.clone();
            }
            if code.starts_with("fn content_floor(") {
                declared = true;
            }
        }
        if let Some(prev) = structural.take() {
            rows.push((prev, declared));
        }
    }
    rows.sort();
    println!(
        "openapp-devtools structural containers ({}) — out of scope for the asserting arms \
         by design (dev-only widgets, owner latitude), printed so the set cannot grow unseen:",
        rows.len()
    );
    for (name, declares) in &rows {
        println!(
            "  {name}: content_floor {}",
            if *declares { "declared" } else { "ABSENT" }
        );
    }
}

#[test]
fn a_structural_widget_is_sized_by_its_content_not_by_its_siblings() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut failures = Vec::new();
        for case in structural_cases() {
            let name = case.impl_type;
            let mut h = case.mount(true);
            let Some((id, bounds)) = box_of(&h, name) else {
                failures.push(format!(
                    "{name}: never laid out — the sweep cannot see its box"
                ));
                continue;
            };

            // (b) non-empty content ⇒ a box on both axes.
            if !(bounds.size.width > 0.0 && bounds.size.height > 0.0) {
                failures.push(format!(
                    "{name}: built with content, laid out {:?}×{:?} — a structural container \
                     in a hugging parent must bring its own extent (a FILL contract states a \
                     documented minimum or refuses loudly; painting nothing is not an answer)",
                    bounds.size.width, bounds.size.height
                ));
            }

            // (a) ink ⊆ own box + the reach the widget itself declares.
            let ink = match case.setup {
                StructuralSetup::InkAgainst(baseline) => {
                    let mut base = Structural::plain(name, baseline).mount(true);
                    let added = ink_added_bbox(&mut h, &mut base);
                    if added.is_none() {
                        failures.push(format!(
                            "{name}: adds no ink over its baseline — the ink oracle would be vacuous"
                        ));
                    }
                    added
                }
                _ => ink_bbox(&mut h),
            };
            if let Some(ink) = ink {
                let reach = declared_ink_reach(&h, id, bounds);
                if !bbox_inside(ink, reach, AA_SLACK) {
                    failures.push(format!(
                        "{name}: paints ink {ink:?} OUTSIDE the box layout gave it \
                         {bounds:?} (declared reach {reach:?}) — ink beyond the declared \
                         overflow is a damage and hit-test bug, not decoration"
                    ));
                }
            }

            // (c) WITHOUT the sibling it still brings an extent of its own.
            //
            // MEASURED CORRECTION (w3-12) — the card states this as "removing
            // the sibling does not change the widget's cross extent", and that
            // wording is wrong: flex CROSS-STRETCH means a correct widget in a
            // wider line legitimately takes the line's width, exactly as a
            // `text()` does. Written that way the arm failed `Splitter` for
            // being 40 wide beside a 40px sibling and 19 wide alone — which is
            // the mechanism WORKING. The defect it was written to catch is
            // narrower and sharper, and every one of the twelve had it: alone,
            // the widget brought ZERO. So that is what it asks. This is not a
            // weakening — the original wording caught nothing the beside-mount
            // did not, and failed widgets that were behaving.
            let alone = case.mount(false);
            match box_of(&alone, name) {
                None => failures.push(format!(
                    "{name}: laid out beside a sibling but NOT alone — its box depends on \
                     what stands next to it"
                )),
                Some((_, solo)) => {
                    if !(solo.size.width > 0.0 && solo.size.height > 0.0) {
                        failures.push(format!(
                            "{name}: {}x{} beside a {INSET}px sibling but {}x{} ALONE — with \
                             nothing to borrow an extent from it brings none of its own, \
                             which is the zero fixpoint",
                            bounds.size.width,
                            bounds.size.height,
                            solo.size.width,
                            solo.size.height
                        ));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} structural container(s) are sized by their surroundings instead of by their \
             content (w3-12):\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// The OTHER direction — the thing w3-12 can break.
// ─────────────────────────────────────────────────────────────────────────────

/// A `.fill()` structural container takes its box from its PARENT and
/// compresses below its content, and the content floor w3-12 adds must never
/// reach it.
///
/// This is the Support-Desk "the ticket queue ignored every wheel until
/// something was clicked" defect (`9796d7a01`): a `.fill()` `SplitView`
/// holding a tall measured leaf solved CONTENT-tall through taffy's automatic
/// minimum, the placement pass carved THAT stale box into pane rects, and the
/// committed table believed `viewport == content`. The cure was an explicit
/// `Length(0)` min on a filling structural container — precisely the field
/// w3-12's content floor writes into.
///
/// The shipped regression witness for it is
/// `examples/support-desk/tests/misc/scroll_probe.rs::queue_scrolls_without_click`,
/// which is in an EXAMPLE crate and therefore outside the five-crate gate this
/// card runs. This arm states the same invariant where the gate can see it,
/// with no app behind it: fill parent, less room than content, compress.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_filling_structural_container_compresses_below_its_content() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        // A pane far taller than the window it has to fit in.
        const TALL: f32 = 840.0;
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column().child(openapp_widget::Sizable::fill(Splitter::new_boxed(vec![
                    (column().child(spacer_of(TALL))).into_boxed_widget(),
                    (column().child(text("trailing"))).into_boxed_widget(),
                ]))),
            )
        })
        .theme(Signal::new(Theme::light()));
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

        let (_, bounds) = box_of(&h, "Splitter").expect("the filling SplitView is laid out");
        assert!(
            bounds.size.height <= WIN.height + 0.5,
            "a `.fill()` structural container takes the box its PARENT assigns and \
             compresses below its content: the split holds a {TALL}px pane in a \
             {}px window and solved {}px. A content floor must be stamped ONLY on an \
             axis the container HUGS — this is the Support-Desk defect \
             (`queue_scrolls_without_click`), and w3-12 writes into the very field \
             whose `Length(0)` cured it.",
            WIN.height,
            bounds.size.height
        );
        assert!(
            bounds.size.height > 0.0,
            "…and it still has a box: {bounds:?}"
        );
    });
}

// ── composition, dynamics and the scrim's hit-test ───────────────────────────

/// **A container's chrome floor and its content floor COMPOSE.**
///
/// The pair above already pins the chrome half (a `TabPanel` whose bodies are
/// empty still paints its strip). This is the other half: give it a body wider
/// than its strip and the panel is as wide as the BODY. Neither floor
/// arbitrates — both are `min_size`, and the larger wins.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_chrome_floor_and_a_content_floor_compose() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let narrow = mount(|| Box::new(tab_panel(Signal::new(0u8)).tab(0u8, "A", text("x"))));
        let (_, narrow_box) = box_of(&narrow, "TabPanel").expect("the narrow panel is laid out");

        let wide = mount(|| {
            Box::new(tab_panel(Signal::new(0u8)).tab(
                0u8,
                "A",
                text("a body far wider than the one-letter tab label above it"),
            ))
        });
        let (_, wide_box) = box_of(&wide, "TabPanel").expect("the wide panel is laid out");

        assert!(
            wide_box.size.width > narrow_box.size.width + 0.5,
            "the CONTENT floor has to reach a TabPanel whose body is wider than its strip: \
             narrow body {:?}, wide body {:?}. If these are equal the panel is floored by its \
             chrome alone and the content floor never composed.",
            narrow_box.size,
            wide_box.size
        );
        assert!(
            narrow_box.size.width > 0.0 && narrow_box.size.height > 0.0,
            "…and the CHROME floor still holds the narrow one up: {narrow_box:?}"
        );
    });
}

/// **A hugging container RE-FLOORS when its child changes size**, in the same
/// pass — the floor is a function of the children, so it cannot be computed
/// once and cached against a stale subtree.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_hugging_container_refloors_when_its_child_grows_and_shrinks() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let label = Signal::new("short".to_string());
        let app = WidgetApp::new_once({
            let label = label.clone();
            move || {
                WidgetApp::root(openapp_widgets::row().child(spacer_of(INSET)).child(
                    column().child(Splitter::new_boxed(vec![
                        (column().child(text(label))).into_boxed_widget(),
                        (column().child(text("t"))).into_boxed_widget(),
                    ])),
                ))
            }
        })
        .theme(Signal::new(Theme::light()));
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
        let (_, before) = box_of(&h, "Splitter").expect("laid out");

        label.set("a very much longer leading pane label indeed".to_string());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (_, grown) = box_of(&h, "Splitter").expect("laid out after growing");
        assert!(
            grown.size.width > before.size.width + 0.5,
            "the floor follows the child: {before:?} → {grown:?} after the pane's label grew"
        );

        label.set("short".to_string());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (_, shrunk) = box_of(&h, "Splitter").expect("laid out after shrinking");
        assert!(
            (shrunk.size.width - before.size.width).abs() < 0.5,
            "…and BACK: a floor that only ever rises is a ratchet, not a floor. \
             {before:?} → {grown:?} → {shrunk:?}"
        );
    });
}

/// **No oscillation.** Two solves in a row with nothing dirty give identical
/// boxes. The floor is stamped inside the solve and feeds the next one, so a
/// rule that measured its own output would wobble forever.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_floored_container_settles_after_one_solve() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut h = mount(|| {
            Box::new(Splitter::new_boxed(vec![
                (column().child(text("leading"))).into_boxed_widget(),
                (column().child(text("trailing"))).into_boxed_widget(),
            ]))
        });
        let (_, settled) = box_of(&h, "Splitter").expect("laid out");
        for round in 0..3 {
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (_, again) = box_of(&h, "Splitter").expect("laid out");
            assert!(
                (again.size.width - settled.size.width).abs() < 0.01
                    && (again.size.height - settled.size.height).abs() < 0.01,
                "idle tick {round} moved a settled floored container: {settled:?} → {again:?}. \
                 The floor must not measure its own output."
            );
        }
    });
}

/// **The about box's card is hit-testable.** An `AboutDialog` paints a
/// window-centred modal card; a click on that card must reach it (card item
/// 3: ink outside the box is a hit-test bug, not decoration). It declares no
/// content floor — its visual is MODAL-ROOTED (card `w3-16`) — so this arm
/// pins the part that already holds: the card answers a click.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_click_on_the_about_card_reaches_it() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut h = mount(|| Box::new(openapp_widgets::about_dialog(Signal::new(true))));
        let ink = ink_bbox(&mut h).expect("an open AboutDialog paints its card");
        let centre = bbox_center(ink);
        let chain = names_at(&h, centre);
        assert!(
            chain.iter().any(|n| {
                let short = n.rsplit("::").next().unwrap_or(n);
                short.starts_with("AboutDialog") || short.starts_with("ModalDialog")
            }),
            "a click at the painted card's centre {centre:?} must reach the dialog that drew \
             it — chain = {chain:?}. A widget whose ink is outside its own box has to own \
             that ink on the hit-test path too."
        );
    });
}

// ── w3-15 — the other end of the same disease: a CAP, not a floor ───────────

/// **A `MenuBar` paints a strip of its OWN height, whatever box it is handed.**
///
/// Found by openapp-46 in w3-06: the no-theme fallback harness hands the bar
/// the whole window, its backdrop filled the window, and once label centring
/// became honest its titles floated down the middle. w3-06 worked around the
/// SYMPTOM by centring titles in the bar's own strip band; this pins the cause.
///
/// It is the w3-12 defect on the other end. There, a widget whose extent is its
/// own content accepted zero; here, a widget whose extent is its own CHROME
/// accepts everything. `measure_context` already says "one strip tall", but a
/// measure is an OFFER and a fill parent overrides it — only a `max_height`
/// cap cannot be overridden.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_menu_bar_paints_one_strip_however_big_the_box_it_is_handed() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let strip =
            openapp_widget::menu_bar_strip_height(&openapp_style::ComputedStyle::root_default());
        // The parent that exposes it: one that FILLS, so the bar is offered
        // the whole window rather than asked what it wants.
        // The bar is INSET from the window origin on both axes — not for
        // looks: `ink_bbox` reads the background colour from pixel (0, 0), so
        // a bar sitting ON the origin makes its own strip the "background"
        // and every other pixel in the window reads as ink. The first run of
        // this arm measured exactly that and reported the window as ink.
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                openapp_widgets::row().child(spacer_of(INSET)).child(
                    column().child(spacer_of(INSET)).child(
                        openapp_widget::Sizable::fill(openapp_widgets::MenuBar::new(
                            openapp_platform_services::MenuDef::new(
                                "File",
                                vec![openapp_platform_services::MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_22.behav_structural_widget_intrinsic_size.rs:1761", openapp_signals::Event::new())],
                            ),
                        )),
                    ),
                ),
            )
        })
        .theme(Signal::new(Theme::light()));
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

        let (_, bounds) = box_of(&h, "MenuBar").expect("the MenuBar is laid out");
        assert!(
            (bounds.size.height - strip).abs() < 0.5,
            "a MenuBar offered the whole {WIN:?} window must still be ONE STRIP tall \
             ({strip}px): it laid out {bounds:?}. A widget whose extent is its own chrome \
             declares it — `measure_context` is an offer a fill parent overrides, a \
             `max_height` cap is not."
        );
        if let Some(ink) = ink_bbox(&mut h) {
            assert!(
                bbox_inside(ink, bounds, AA_SLACK),
                "…and its ink stays inside that strip: ink {ink:?}, strip {bounds:?}. The \
                 backdrop covering the window is what made the titles float down the middle \
                 (w3-06)."
            );
        }
    });
}

/// **A structural container NESTED in another is floored before its parent
/// measures it.**
///
/// The roster above mounts every container ALONE, which is the wrong shape for
/// the one defect nesting causes: the container list is built parents-first, so
/// an outer container measuring a pane that is ITSELF an unfloored structural
/// container reads that pane as zero and trails the inner floor by a frame.
/// Nothing in the roster would have shown it (DevTools' nested SplitViews
/// would, in production).
///
/// The invariant is the same one, one level down: the outer split is at least
/// as wide as the inner split it holds.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_nested_structural_container_is_floored_before_its_parent_measures_it() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut h = mount(|| {
            Box::new(Splitter::new_boxed(vec![
                (
                    // The leading pane is itself a structural container.
                    Splitter::new_boxed(vec![
                        (column().child(text("inner leading pane label"))).into_boxed_widget(),
                        (column().child(text("inner trailing"))).into_boxed_widget(),
                    ])
                )
                .into_boxed_widget(),
                (column().child(text("outer trailing"))).into_boxed_widget(),
            ]))
        });
        let (_, outer) = box_of(&h, "Splitter").expect("the outer split is laid out");
        assert!(
            outer.size.width > INSET + 0.5 && outer.size.height > 0.0,
            "a split holding a SPLIT must still be floored by it: outer {outer:?}. Zero (or \
             the sibling's {INSET}px) means the inner container was measured before it had a \
             floor of its own — the containers are floored parents-first instead of \
             deepest-first."
        );
        if let Some(ink) = ink_bbox(&mut h) {
            assert!(
                bbox_inside(ink, outer, AA_SLACK),
                "…and both levels paint inside the outer box: ink {ink:?}, outer {outer:?}"
            );
        }
    });
}

// ── the MEASURE leaves no layout record behind ──────────────────────────────

/// A no-hook leaf whose 40x40 lives only in `Renderable::layout` — the shape
/// `behav_22::stack_two_children_overlap_at_same_origin` caught the measure
/// on (its record read 0x0 after the measure, and the placement carved it).
struct FixedBox;

impl openapp_widget::Renderable for FixedBox {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedBox {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// **The content-floor pass measures on the LIVE tree, and the measure must
/// leave no trace.** Measuring a child overwrites its LAYOUT RECORD — size and
/// location, final and unrounded — while its style comes back byte-exact; the
/// structural-placement pass then reads that record as the child's solved
/// size. Measured before the fix: two `FixedBox`-shaped children committed
/// 0x0 instead of 40x40 and 20x20, and a fill probe 24 instead of 180.
///
/// The invariant, pinned for every roster widget, a no-hook leaf, a
/// structural container that IS a scroll area's content, one INSIDE a scroll
/// area's content (a detached subtree the window solve never reaches), and
/// the nested case: **after the floor pass and its re-solve, every node's
/// style, final layout, unrounded layout and dirty bit equals what a solve
/// that never measured produces.** The __test-support witness runs each solve
/// twice — production, then from scratch with the measure suppressed — and
/// names every node and field that differs. The next person to add a measure
/// on the live tree without its repair is caught here, by name.
///
/// RED by design until `w3-18`: it names `DisclosureGroup` — DIRTY BITS ONLY,
/// its layout records equal — because the PRE-EXISTING P4.15.13
/// natural-measure pass also measures on the live tree and restores without
/// a re-solve (a witness placed before that pass reads clean). That is the
/// same mechanism this arm exists to catch, found in an older pass.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn the_content_floor_measure_leaves_no_layout_record_behind() {
    on_main(|| {
        use openapp_widget::test_support::{
            content_floor_witness_for_test, content_floor_witness_violations_for_test,
        };
        use openapp_widgets::{scroll_area, stack};
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut cases = structural_cases();
        cases.push(Structural::plain("Stack of no-hook leaves", || {
            Box::new(stack().child(FixedBox).child(FixedBox))
        }));
        cases.push(Structural::plain(
            "Stack that IS a scroll area's content",
            || {
                Box::new(scroll_area(
                    stack().child(text("over")).child(text("under")),
                ))
            },
        ));
        cases.push(Structural::plain(
            "SplitView INSIDE a scroll area's content",
            || {
                Box::new(scroll_area(column().child(text("above")).child(
                    Splitter::new_boxed(vec![
                        (column().child(text("L"))).into_boxed_widget(),
                        (column().child(text("R"))).into_boxed_widget(),
                    ]),
                )))
            },
        ));
        cases.push(Structural::plain("SplitView holding a SplitView", || {
            Box::new(Splitter::new_boxed(vec![
                (Splitter::new_boxed(vec![
                    (column().child(text("inner leading pane label"))).into_boxed_widget(),
                    (column().child(text("inner trailing"))).into_boxed_widget(),
                ]))
                .into_boxed_widget(),
                (column().child(text("outer trailing"))).into_boxed_widget(),
            ]))
        }));

        let mut named: Vec<String> = Vec::new();
        for case in cases {
            let name = case.impl_type;
            // On BEFORE the first frame: fresh topology (children still in
            // flow) is where the first measure happens.
            content_floor_witness_for_test(true);
            let mut h = case.mount(true);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            content_floor_witness_for_test(false);
            named.extend(
                content_floor_witness_violations_for_test()
                    .into_iter()
                    .map(|line| format!("{name}: {line}")),
            );
        }
        assert!(
            named.is_empty(),
            "the content-floor measure left layout records behind — each line is a node whose \
             state after the floor pass differs from a solve that never measured:\n{}",
            named.join("\n")
        );
    });
}

/// **An idle frame measures nothing and re-solves nothing.** The content-floor
/// pass re-measures a container only when it or something under it changed,
/// and the repair solve after it runs only when something was measured — so a
/// frame in which nothing changed must read `(0 measured, 0 re-solves)` on the
/// pass's own counters. A pass that re-measured (or re-solved) on every tick
/// would undo Phase 7.1's incremental layout for every window holding a
/// structural container.
///
/// Every roster widget, and a declared container holding a `DisclosureGroup`
/// (whose natural-measure pass leaves its path dirty every frame — the case
/// that would make an ancestor look changed when nothing did).
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_idle_frame_measures_nothing_and_re_solves_nothing() {
    on_main(|| {
        use openapp_widget::test_support::content_floor_counts_for_test;
        use openapp_widgets::disclosure_group;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut cases = structural_cases();
        cases.push(Structural::plain(
            "SplitView holding a DisclosureGroup",
            || {
                Box::new(Splitter::new_boxed(vec![
                    (disclosure_group("Details", Signal::new(true))
                        .body(column().child(text("body"))))
                    .into_boxed_widget(),
                    (column().child(text("trailing"))).into_boxed_widget(),
                ]))
            },
        ));

        let mut named: Vec<String> = Vec::new();
        for case in cases {
            let name = case.impl_type;
            let mut h = case.mount(true);
            // Settle, then count only the idle ticks.
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = content_floor_counts_for_test();
            {
                let __w606_frame_count: u64 = 5;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (measured, resolved) = content_floor_counts_for_test();
            if measured != 0 || resolved != 0 {
                named.push(format!(
                    "{name}: {measured} children measured, {resolved} re-solves over 5 idle ticks"
                ));
            }
        }
        assert!(
            named.is_empty(),
            "an idle frame must neither measure nor re-solve:\n{}",
            named.join("\n")
        );
    });
}

/// **The hug predicate, as a truth table.** A content floor is stamped on an
/// axis the container HUGS and never on one it FILLS — and "fills" must mean
/// the axis is determined from OUTSIDE the container, or the floor either
/// fails to break the zero fixpoint (a hug read as a fill) or re-creates the
/// Support-Desk defect `9796d7a01` (a fill read as a hug: a `.fill()`
/// container that can no longer compress below its content).
///
/// A `Stack` holding one 40x40 no-hook leaf is mounted under three parents on
/// both flex directions:
/// * **sized** — the parent declares 20x20;
/// * **sized from outside** — the parent declares NOTHING (style `Auto`) but
///   is 20x20 because it fills a 20x20 grandparent (grow on one axis, stretch
///   on the other). Its style says `Auto`; its box is not the child's to set;
/// * **hugging** — the parent declares nothing and nothing sizes it (a
///   start-aligned column), so its box comes from the child.
///
/// …and four container variants: default (stretch, no grow), `.flex_grow(1)`,
/// `.align_self(Start)`, and both. The rule, per axis: the MAIN axis fills
/// only if the container grows AND the parent's main extent is determined from
/// outside; the CROSS axis fills only if it stretches AND the parent's cross
/// extent is. Everything else hugs and must hold the 40px floor.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn the_hug_predicate_floors_exactly_the_axes_nothing_outside_determines() {
    on_main(|| {
        use openapp_widget::{SelfAlign, Sizable};
        use openapp_widgets::{row, stack};
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        const FLOOR: f32 = 40.0;
        const BOX: f32 = 20.0;

        #[derive(Clone, Copy, Debug)]
        enum Parent {
            Sized,
            SizedFromOutside,
            Hugging,
        }
        #[derive(Clone, Copy, Debug)]
        struct Variant {
            grow: bool,
            stretch: bool,
        }

        fn probe(v: Variant) -> openapp_widgets::Stack {
            let mut s = stack().child(FixedBox);
            if v.grow {
                s = s.flex_grow(1.0);
            }
            if !v.stretch {
                s = s.align_self(SelfAlign::Start);
            }
            s
        }

        let variants = [
            Variant {
                grow: false,
                stretch: true,
            },
            Variant {
                grow: true,
                stretch: true,
            },
            Variant {
                grow: false,
                stretch: false,
            },
            Variant {
                grow: true,
                stretch: false,
            },
        ];
        let mut wrong: Vec<String> = Vec::new();
        for parent in [Parent::Sized, Parent::SizedFromOutside, Parent::Hugging] {
            for parent_is_row in [true, false] {
                for v in variants {
                    let app = WidgetApp::new_once(move || {
                        let flex: Box<dyn Widget> = if parent_is_row {
                            let r = row().child(probe(v));
                            match parent {
                                Parent::Sized => Box::new(r.width(BOX).height(BOX)),
                                Parent::SizedFromOutside => Box::new(r.fill()),
                                Parent::Hugging => Box::new(r),
                            }
                        } else {
                            let c = column().child(probe(v));
                            match parent {
                                Parent::Sized => Box::new(c.width(BOX).height(BOX)),
                                Parent::SizedFromOutside => Box::new(c.fill()),
                                Parent::Hugging => Box::new(c),
                            }
                        };
                        // The grandparent: 20x20 for "sized from outside" (the
                        // parent fills it), otherwise a start-aligned column
                        // that hugs whatever it holds.
                        let grand = match parent {
                            Parent::SizedFromOutside => {
                                column().width(BOX).height(BOX).child_boxed(flex)
                            }
                            _ => column()
                                .align(openapp_layout::AlignItems::Start)
                                .child_boxed(flex),
                        };
                        WidgetApp::root(
                            openapp_widgets::row()
                                .align(openapp_layout::AlignItems::Start)
                                .child(spacer_of(INSET))
                                .child(grand),
                        )
                    })
                    .theme(Signal::new(Theme::light()));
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
                    let Some((_, b)) = box_of(&h, "Stack") else {
                        wrong.push(format!(
                            "{parent:?} {} {v:?}: the Stack is not laid out",
                            if parent_is_row { "row" } else { "column" }
                        ));
                        continue;
                    };
                    let determined = !matches!(parent, Parent::Hugging);
                    let main_fills = v.grow && determined;
                    let cross_fills = v.stretch && determined;
                    let (main, cross) = if parent_is_row {
                        (b.size.width, b.size.height)
                    } else {
                        (b.size.height, b.size.width)
                    };
                    for (axis, extent, fills) in
                        [("main", main, main_fills), ("cross", cross, cross_fills)]
                    {
                        let ok = if fills {
                            (extent - BOX).abs() <= 0.5
                        } else {
                            extent >= FLOOR - 0.5
                        };
                        if !ok {
                            wrong.push(format!(
                                "{parent:?} parent, {} direction, grow={} stretch={}: {axis} axis \
                                 should {} but laid out {extent}",
                                if parent_is_row { "row" } else { "column" },
                                v.grow,
                                v.stretch,
                                if fills {
                                    format!("FILL the parent's {BOX}px")
                                } else {
                                    format!("HUG and hold the {FLOOR}px floor")
                                },
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "the content floor landed on the wrong axes ({} of 48 cells):\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    });
}

/// **A disclosure group that collapses in a HUGGING parent closes.** The
/// group's body is ANIMATED: its placed height runs from the body's full
/// extent down to zero. A content floor that measured the body at its full
/// extent would hold a hugging group open at the expanded height however far
/// the animation had run — the failure the card's notes predicted ("the floor
/// follows the CURRENT body extent, not the expanded one").
///
/// The invariant, pinned with no geometry of its own: while the collapse
/// animates, the group passes through heights strictly between its open and
/// closed extents (a floor holding it open would keep it at the open height
/// until the body leaves, then snap it shut); after it settles, it lays out
/// EXACTLY like the same group mounted collapsed from the start.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_disclosure_group_that_collapses_in_a_hugging_parent_closes() {
    on_main(|| {
        use openapp_widgets::disclosure_group;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        fn mount_group(open: Signal<bool>) -> HeadlessHarness<WidgetApp> {
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    openapp_widgets::row()
                        .align(openapp_layout::AlignItems::Start)
                        .child(spacer_of(INSET))
                        .child(
                            column().align(openapp_layout::AlignItems::Start).child(
                                disclosure_group("More", open.clone()).body(
                                    column()
                                        .child(text("first line of the body"))
                                        .child(text("second line"))
                                        .child(text("third line")),
                                ),
                            ),
                        ),
                )
            })
            .theme(Signal::new(Theme::light()));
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
            h.settle(std::time::Duration::from_millis(16), 120);
            h
        }

        let control = mount_group(Signal::new(false));
        let (_, closed) = box_of(&control, "DisclosureGroup").expect("the control is laid out");

        let open = Signal::new(true);
        let mut h = mount_group(open.clone());
        let (_, expanded) = box_of(&h, "DisclosureGroup").expect("the group is laid out");
        assert!(
            expanded.size.height > closed.size.height + 0.5,
            "precondition: the expanded group ({expanded:?}) is taller than a closed one \
             ({closed:?}) — otherwise this arm proves nothing"
        );
        open.set(false);
        // Frame by frame: the group must actually ANIMATE closed — pass
        // through heights strictly between open and closed — not be held at
        // the expanded height and snap shut when the body finally leaves.
        // And in every frame the group ENDS WHERE ITS BODY ENDS: a floor holding
        // it open shows as empty space below a body that has already shrunk.
        let mut heights = Vec::new();
        let mut overhang: Vec<(f32, f32)> = Vec::new();
        for _ in 0..120 {
            h.advance(std::time::Duration::from_millis(16));
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let Some((id, b)) = box_of(&h, "DisclosureGroup") else {
                continue;
            };
            heights.push(b.size.height);
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let bounds: std::collections::HashMap<
                WidgetId,
                openapp_geo::space::Rect<openapp_geo::space::Committed>,
            > = rt.bounds_snapshot_for_test().into_iter().collect();
            let mut kids = Vec::new();
            if let Some(w) = rt.arena().get(id) {
                w.children(&mut kids);
            }
            let body_bottom = kids
                .iter()
                .filter_map(|k| bounds.get(k))
                .map(|r| r.origin.y + r.size.height)
                .fold(f32::NEG_INFINITY, f32::max);
            let group_bottom = b.origin.y + b.size.height;
            if body_bottom.is_finite() && group_bottom > body_bottom + 0.5 {
                overhang.push((group_bottom, body_bottom));
            }
        }
        assert!(
            overhang.is_empty(),
            "while collapsing in a hugging parent the group reached below its body \
             (group bottom, body bottom): {overhang:?} — a content floor measured the body at \
             its FULL extent and held the group open"
        );
        let between = heights
            .iter()
            .filter(|&&y| y < expanded.size.height - 0.5 && y > closed.size.height + 0.5)
            .count();
        assert!(
            between > 0,
            "a group collapsing in a hugging parent never passed between its open height {} \
             and its closed height {}: {heights:?}. Held at the open height and then snapped \
             shut means a content floor measured the body at its FULL extent while the \
             animation ran.",
            expanded.size.height,
            closed.size.height
        );
        h.settle(std::time::Duration::from_millis(16), 120);
        let (_, collapsed) = box_of(&h, "DisclosureGroup").expect("the group is laid out");
        assert!(
            (collapsed.size.height - closed.size.height).abs() <= 0.5
                && (collapsed.size.width - closed.size.width).abs() <= 0.5,
            "a group that collapsed in a hugging parent must lay out like one that started \
             closed: collapsed {collapsed:?}, started closed {closed:?} (expanded was \
             {expanded:?}). Taller means a content floor measured the body at its FULL extent \
             and held the group open."
        );
    });
}

/// **A pane whose height depends on its width floors its container at the
/// height it has at the width it is GIVEN.** A text that fits on one line at
/// its natural width wraps when the split carves its pane narrower; a floor
/// measured at `MaxContent` reports the one-line height and the wrapped lines
/// then paint below the container's box. Measured on the nested case: the
/// outer split floored to 14px while its wrapped text inked 42px.
///
/// The invariant, with no geometry of its own: every widget inside the
/// split lies inside the split's box.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_wrapping_pane_floors_its_split_at_its_wrapped_height() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let h = mount(|| {
            Box::new(Splitter::new_boxed(vec![
                (column().child(text(
                    "a pane label long enough that it must wrap once the split carves it",
                )))
                .into_boxed_widget(),
                (column().child(text("short"))).into_boxed_widget(),
            ]))
        });
        let (id, split) = box_of(&h, "Splitter").expect("the split is laid out");
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let bounds: std::collections::HashMap<
            WidgetId,
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
        > = rt.bounds_snapshot_for_test().into_iter().collect();
        let mut outside = Vec::new();
        let mut stack = vec![id];
        let arena = rt.arena();
        while let Some(at) = stack.pop() {
            let Some(w) = arena.get(at) else {
                continue;
            };
            if at != id {
                if let Some(r) = bounds.get(&at) {
                    if r.size.width > 0.0 && r.size.height > 0.0 && !rect_inside(*r, split) {
                        outside.push((w.type_name(), *r));
                    }
                }
            }
            let mut kids = Vec::new();
            w.children(&mut kids);
            stack.extend(kids);
        }
        assert!(
            outside.is_empty(),
            "every widget inside the split must lie inside its box {split:?}; outside: \
             {outside:?}. A pane whose text wraps at the width the split gives it was \
             measured at MaxContent (one line) and floored the split too short."
        );
    });
}

/// **`ContentFloor::WindowRooted` is a door shaped like an opt-out, so it has
/// a named set.** A container that answers it gets NO content floor, on the
/// claim that its box is the window's and not its parent's. That claim is
/// measured, once per member: a `FormDialog` mounted in a zero-width column
/// lays out at the whole window; a `ModalDialog` is committed at the window
/// rect, and a floor on its main-tree node shrank the support-desk app to
/// ~410 of an 832px window (it renders pixel-identically in the roster
/// sweep with and without one). Anything else that answers it has not been
/// measured yet — and "we have not thought about it" must never be able to
/// hide behind this variant.
///
/// The set, read from the shipped sources, is exactly `{AboutDialog,
/// FormDialog, ModalDialog}`. `AboutDialog` joined with card `w3-16`
/// (ruling (a)): the about box IS its modal, and `an_about_box_is_its_modal`
/// measures its committed box at the window rect from a hugging column. Growth
/// is argued with a MEASUREMENT (the new member's box is the window's
/// wherever it is mounted), and this set is edited only together with that
/// measurement. Card `w3-16` (modal-rooted boxes: AboutDialog, and "a modal's
/// box is the window regardless of its parent") may retire the variant
/// altogether — FormDialog and AboutDialog are the same question seen from
/// two sides.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn window_rooted_is_answered_only_where_it_was_measured() {
    let mut rooted = std::collections::BTreeSet::new();
    for_each_production_line(|code, current| {
        if code.contains("ContentFloor::window_rooted(")
            || code.contains("ContentFloor::WindowRooted {")
        {
            if let Some(name) = current {
                rooted.insert(name.to_string());
            }
        }
    });
    let measured: std::collections::BTreeSet<String> = [
        "AboutDialog".to_string(),
        // Launch lane B: the alert / confirm templates are their modal,
        // measured by `conf_8::conf_launch_b_alert_confirm::an_alert_and_a_confirm_are_their_modal`.
        "Alert".to_string(),
        "Confirm".to_string(),
        "FormDialog".to_string(),
        "ModalDialog".to_string(),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        rooted, measured,
        "the set of widgets answering `ContentFloor::WindowRooted` changed. That variant \
         removes a container's content floor on the claim that its box is the WINDOW's; a \
         new member must come with a measurement of that claim (its box is the window's \
         wherever it is mounted), and a member that left must be floored by its content \
         instead. Update this set only together with that measurement."
    );
}

/// **The panes of a split never overlap — however the floor of a pane that
/// is ITSELF a split came out.** A structural container its parent PLACES
/// gets its box from that placement; its own content floor reaches the parent
/// through the parent's measure and must never be written back over the
/// placed rect. Measured before the fix: an inner SplitView placed ~150 wide
/// re-floored itself to 226 (x 40..266) and covered its parent's trailing
/// pane (x 192..344) — "inner trailing" printed over "outer trailing".
///
/// The invariant, with no geometry of its own: the children of every
/// SplitView lie side by side, never over each other.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn the_panes_of_a_nested_split_never_overlap() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for alone in [false, true] {
            let build: fn() -> Box<dyn Widget> = || {
                Box::new(Splitter::new_boxed(vec![
                    (Splitter::new_boxed(vec![
                        (column().child(text("inner leading pane label"))).into_boxed_widget(),
                        (column().child(text("inner trailing"))).into_boxed_widget(),
                    ]))
                    .into_boxed_widget(),
                    (column().child(text("outer trailing"))).into_boxed_widget(),
                ]))
            };
            let h = if alone {
                mount_alone(build)
            } else {
                mount(build)
            };
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let bounds: std::collections::HashMap<
                WidgetId,
                openapp_geo::space::Rect<openapp_geo::space::Committed>,
            > = rt.bounds_snapshot_for_test().into_iter().collect();
            let arena = rt.arena();
            let mut overlaps = Vec::new();
            let mut stack = vec![rt.root().expect("root set")];
            while let Some(at) = stack.pop() {
                let Some(w) = arena.get(at) else {
                    continue;
                };
                let mut kids = Vec::new();
                w.children(&mut kids);
                if w.type_name().ends_with("Splitter") {
                    let rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> =
                        kids.iter().filter_map(|k| bounds.get(k).copied()).collect();
                    for (i, a) in rects.iter().enumerate() {
                        for b in &rects[i + 1..] {
                            let x = (a.origin.x + a.size.width).min(b.origin.x + b.size.width)
                                - a.origin.x.max(b.origin.x);
                            let y = (a.origin.y + a.size.height).min(b.origin.y + b.size.height)
                                - a.origin.y.max(b.origin.y);
                            if x > 0.5 && y > 0.5 {
                                overlaps.push((*a, *b));
                            }
                        }
                    }
                }
                stack.extend(kids);
            }
            assert!(
                overlaps.is_empty(),
                "the panes of a split overlap ({}): {overlaps:?}. A pane that is itself a \
                 structural container was re-floored over the rect its parent placed it at.",
                if alone { "alone" } else { "beside a sibling" }
            );
        }
    });
}

/// **An idle frame lays out nothing — the whole pass, not only the floor**
/// (card `w3-18`). The content-floor counters above see only w3-12's own
/// pass; this reads the FRAME: after the tree settled (animations run to
/// completion on the injected clock), every idle frame must re-solve no
/// subtree (`FrameReport::layout_solved == 0`), must not ask for the next frame
/// (`NextWake::Soon` or a timed wake within 50 ms — in the live loop that is a
/// `layout::pass` every vsync),
/// no shadow tree may be solved and no widget measured (`layout_work_counts`),
/// and the floor pass must measure / re-solve nothing. Every structural
/// container of the roster, a `DisclosureGroup` open and closed, and a declared
/// container holding one.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_idle_frame_solves_no_layout_and_requests_no_frame() {
    on_main(|| {
        use openapp_widget::test_support::{
            content_floor_counts_for_test, layout_work_counts_for_test,
        };
        use openapp_widgets::disclosure_group;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut cases = structural_cases();
        cases.push(Structural::plain("DisclosureGroup (expanded)", || {
            Box::new(
                disclosure_group("Details", Signal::new(true)).body(column().child(text("body"))),
            )
        }));
        cases.push(Structural::plain("DisclosureGroup (collapsed)", || {
            Box::new(
                disclosure_group("Details", Signal::new(false)).body(column().child(text("body"))),
            )
        }));
        cases.push(Structural::plain(
            "SplitView holding a DisclosureGroup",
            || {
                Box::new(Splitter::new_boxed(vec![
                    (disclosure_group("Details", Signal::new(true))
                        .body(column().child(text("body"))))
                    .into_boxed_widget(),
                    (column().child(text("trailing"))).into_boxed_widget(),
                ]))
            },
        ));

        let mut named: Vec<String> = Vec::new();
        for case in cases {
            let name = case.impl_type;
            let mut h = case.mount(true);
            for _ in 0..3 {
                let _ = h.advance(std::time::Duration::from_millis(250));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            let _ = content_floor_counts_for_test();
            let _ = layout_work_counts_for_test();
            let mut solved = Vec::new();
            let mut soon = 0;
            for _ in 0..5 {
                h.tick();
                let report = h.last_frame().expect("a ticked harness reports its frame");
                solved.push(report.layout_solved);
                if asks_for_a_frame(&report.wake) {
                    soon += 1;
                }
            }
            let (measured, resolved) = content_floor_counts_for_test();
            let (solves, leaf_measures) = layout_work_counts_for_test();
            if solves != 0 || leaf_measures != 0 {
                named.push(format!(
                    "{name}: {solves} shadow-tree solves and {leaf_measures} widget measures over 5 idle frames"
                ));
            }
            if solved.iter().any(|&n| n != 0) {
                named.push(format!(
                    "{name}: layout re-solved {solved:?} subtrees over 5 idle frames"
                ));
            }
            if soon != 0 {
                named.push(format!(
                    "{name}: {soon} of 5 idle frames asked for the next frame"
                ));
            }
            if measured != 0 || resolved != 0 {
                named.push(format!(
                    "{name}: the floor pass measured {measured} / re-solved {resolved} over 5 idle frames"
                ));
            }
        }
        assert!(
            named.is_empty(),
            "an idle frame still lays out:\n{}",
            named.join("\n")
        );
    });
}

/// **A local change re-measures only its own subtree** (card `w3-18`, items 1
/// and 3). A settled `DisclosureGroup` costs nothing on a frame whose change is
/// ELSEWHERE: after a solve its spine must be left clean, so the next solve —
/// caused by an unrelated sibling — measures exactly what the same window
/// WITHOUT the group measures. A group whose natural-measure pass (item 1) or
/// re-stamp (item 3) leaves its spine dirty is re-measured by every unrelated
/// solve. The window: a column of [the group, a text bound to a signal]; the
/// change: the signal's new value, in a column of DEFINITE width (so the change
/// cannot resize the group's box). Control: the same column without the group.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_local_change_re_measures_only_its_own_subtree() {
    on_main(|| {
        use openapp_widget::test_support::layout_work_counts_for_test;
        use openapp_widgets::disclosure_group;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        // `(solves, leaf measures)` of the frames that follow one sibling
        // text change, with or without a settled group beside it.
        let cost = |with_group: Option<bool>| -> (u64, u64) {
            let label = Signal::new(String::from("before"));
            let bound = label.clone();
            let app = WidgetApp::new_once(move || {
                // A DEFINITE width: the text change cannot resize the column, so
                // nothing about the group's box changes — any re-measure of it
                // is a spine left dirty.
                let mut col = openapp_widget::Sizable::width(column(), 300.0);
                if let Some(expanded) = with_group {
                    col = col.child(
                        disclosure_group("Details", Signal::new(expanded)).body(
                            column()
                                .child(text("body line one"))
                                .child(text("body line two")),
                        ),
                    );
                }
                WidgetApp::root(col.child(text(bound.clone())))
            })
            .theme(Signal::new(Theme::light()));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            for _ in 0..3 {
                let _ = h.advance(std::time::Duration::from_millis(250));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            let _ = layout_work_counts_for_test();
            label.set(String::from("after, and longer"));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            layout_work_counts_for_test()
        };
        let control = cost(None);
        let mut named = Vec::new();
        for expanded in [true, false] {
            let with = cost(Some(expanded));
            if with.1 != control.1 {
                named.push(format!(
                    "DisclosureGroup (expanded: {expanded}) beside the changed text: {} widget \
                     measures and {} solves, where the same window without it measures {} \
                     ({} solves)",
                    with.1, with.0, control.1, control.0
                ));
            }
        }
        assert!(
            named.is_empty(),
            "a settled group was re-measured by a change elsewhere:\n{}",
            named.join("\n")
        );
    });
}

/// **An animating group advances every frame; a settled one costs nothing**
/// (card `w3-18`, the risk named with item 3). The idle-frame fixes must not
/// freeze a `DisclosureGroup`'s expand animation: while it runs, every frame
/// re-solves layout, grows the group, and asks for the next frame; once it
/// has settled, idle frames solve nothing, measure nothing and ask for no
/// frame.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_animating_group_advances_every_frame_and_a_settled_one_costs_nothing() {
    on_main(|| {
        use openapp_widget::test_support::layout_work_counts_for_test;
        use openapp_widgets::disclosure_group;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let expanded = Signal::new(false);
        let flag = expanded.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column().child(
                    disclosure_group("Details", flag.clone()).body(
                        column()
                            .child(text("body line one"))
                            .child(text("body line two"))
                            .child(text("body line three")),
                    ),
                ),
            )
        })
        .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        for _ in 0..3 {
            let _ = h.advance(std::time::Duration::from_millis(250));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        let height = |h: &HeadlessHarness<WidgetApp>| -> f32 {
            h.hit_chain(openapp_geo::space::Point::new(4.0, 4.0))
                .into_iter()
                .find(|e| e.type_name.rsplit("::").next() == Some("DisclosureGroup"))
                .map(|e| e.bounds.size.height)
                .expect("the group is on the hit chain at its header")
        };
        let collapsed = height(&h);

        // Expand: the animation must advance on every frame it runs.
        expanded.set(true);
        h.tick();
        let mut heights = vec![height(&h)];
        let mut frames_without_progress = Vec::new();
        for frame in 0..6 {
            let _ = layout_work_counts_for_test();
            let _ = h.advance(std::time::Duration::from_millis(16));
            let report = h.last_frame().expect("a ticked harness reports its frame");
            let now = height(&h);
            let (solves, _) = layout_work_counts_for_test();
            let wake_soon = asks_for_a_frame(&report.wake);
            if now <= *heights.last().unwrap() || solves == 0 || !wake_soon {
                frames_without_progress.push(format!(
                    "frame {frame}: height {} → {now}, {solves} solves, wake {:?}",
                    heights.last().unwrap(),
                    report.wake
                ));
            }
            heights.push(now);
        }
        assert!(
            *heights.last().unwrap() > collapsed,
            "control: expanding must grow the group ({collapsed} → {heights:?})"
        );
        assert!(
            frames_without_progress.is_empty(),
            "the expand animation stalled — an animating group must re-solve, grow and ask \
             for the next frame on every frame it runs:\n{}",
            frames_without_progress.join("\n")
        );

        // Settle, then idle: nothing.
        for _ in 0..4 {
            let _ = h.advance(std::time::Duration::from_millis(250));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        let settled = height(&h);
        let _ = layout_work_counts_for_test();
        let mut idle = Vec::new();
        for _ in 0..5 {
            h.tick();
            let report = h.last_frame().expect("a ticked harness reports its frame");
            idle.push((report.layout_solved, asks_for_a_frame(&report.wake)));
        }
        let (solves, measures) = layout_work_counts_for_test();
        assert!(
            idle.iter().all(|&(solved, soon)| solved == 0 && !soon) && solves == 0 && measures == 0,
            "a settled group (height {settled}) still costs frames: per idle frame \
             (subtrees solved, asked for the next frame) = {idle:?}; {solves} solves and \
             {measures} measures in total"
        );
    });
}

/// Whether a wake decision asks for a FRAME (card `w3-18`): `Soon`, or a timed
/// wake due within 50 ms — an animation asks for its next frame as
/// `At(now + 16 ms)`; a caret blink or a toast's lifetime is a timer.
fn asks_for_a_frame(wake: &openapp_platform::NextWake) -> bool {
    wake.is_soon()
        || wake.deadline().is_some_and(|t| {
            t.saturating_duration_since(openapp_platform::clock::now())
                <= std::time::Duration::from_millis(50)
        })
}
/// Every box in the MAIN window whose short type name is `segment`, in
/// pre-order, with the box of its FIRST child.
fn boxes_with_first_child(
    h: &HeadlessHarness<WidgetApp>,
    segment: &str,
) -> Vec<(
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut out = Vec::new();
    let mut stack = vec![rt.root().expect("root set")];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else {
            continue;
        };
        let mut kids = Vec::new();
        w.children(&mut kids);
        let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
        if short.split('<').next() == Some(segment) {
            if let Some(r) = bounds.get(&id) {
                out.push((*r, kids.first().and_then(|k| bounds.get(k).copied())));
            }
        }
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    out
}

/// **A SelectableRow in a HUGGING parent is as tall as its content** (w3-16
/// addendum, measured by openapp-65 on sheet 3).
///
/// Three rows stacked in a column that hugs them, inside a fixed-width
/// container: each row takes its content's height and none overlaps the
/// next. Before the fix the full-bleed child is sized `Percent(1.0)` of a
/// row whose own size comes from that child, so the rows solve to a sliver
/// each and their labels overprint. And the full-bleed contract itself: a
/// DEFINITELY-sized row lays its child out over exactly its own box.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_selectable_row_in_a_hugging_parent_is_as_tall_as_its_content() {
    use openapp_widget::Sizable;
    use openapp_widgets::{container, selectable_row};
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    .child(
                        // A small sibling: the row's cross extent must come from the
                        // rows, not from it.
                        openapp_widgets::row().child(spacer_of(4.0)).child(
                            container().width(420.0).body(
                                column()
                                    .child(selectable_row(text("first")))
                                    .child(selectable_row(text("second")))
                                    .child(selectable_row(text("third"))),
                            ),
                        ),
                    )
                    .child(spacer_of(INSET))
                    .child(selectable_row(text("sized")).width(200.0).height(40.0))
                    // The label height a row has to bring: the same text, in flow.
                    .child(text("reference")),
            )
        })
        .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 640.0,
                height: 400.0,
            };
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

        let rows = boxes_with_first_child(&h, "SelectableRow");
        assert_eq!(
            rows.len(),
            4,
            "three stacked rows and one sized row: {rows:?}"
        );
        let (stacked, sized) = rows.split_at(3);
        let label = boxes_with_first_child(&h, "Text")
            .last()
            .map(|(r, _)| r.size.height)
            .expect("the reference label laid out");

        let mut failures = Vec::new();
        for (i, (row, _)) in stacked.iter().enumerate() {
            if row.size.height + 0.5 < label {
                failures.push(format!(
                    "row {i}: {:.2} px tall for a {label:.2} px label — a hugging column gives \
                     the row no size, so the row must bring its content's",
                    row.size.height
                ));
            }
        }
        for pair in stacked.windows(2) {
            let (a, b) = (pair[0].0, pair[1].0);
            if b.origin.y + 0.5 < a.origin.y + a.size.height {
                failures.push(format!("rows overlap: {a:?} then {b:?}"));
            }
        }
        let (row, child) = sized[0];
        if child != Some(row) {
            failures.push(format!(
                "a 200 × 40 row lays its child out at {child:?}, not over its own box {row:?} \
                 — the full-bleed contract"
            ));
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

/// **A control made of parts is as wide as its declared box — alone, in a
/// hugging column** (card `w3-16`). Before its floor a `NumberField` alone in a
/// hugging column laid out 0×28 although it declares 120×28, and a
/// `DateTimePicker` 0×28 — the zero fixpoint. The floor must break it WITHOUT
/// overruling a declaration: the stock field is 120 wide, a caller's
/// `.width(200)` is honoured and a `.width(60)` gets the field's 120 floor
/// (w3-34: a minimum beats a declared width below it; was "`.width(60)` …
/// honoured"), and a `DateTimePicker` is its two halves plus the gap between
/// them.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_control_made_of_parts_is_as_wide_as_its_declared_box_in_a_hugging_column() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        // `(type, width)` of every node on the hit chain at the control's
        // leading edge, mounted alone in the hugging column.
        let widths = |build: fn() -> Box<dyn Widget>| -> Vec<(&'static str, f32)> {
            let h = mount(build);
            h.hit_chain(openapp_geo::space::Point::new(INSET + 2.0, INSET + 5.0))
                .into_iter()
                .map(|e| {
                    (
                        e.type_name.rsplit("::").next().unwrap_or(""),
                        e.bounds.size.width,
                    )
                })
                .collect()
        };
        let width_of = |chain: &[(&'static str, f32)], ty: &str| {
            chain
                .iter()
                .find(|(t, _)| t.starts_with(ty))
                .map(|(_, w)| *w)
        };
        let mut named = Vec::new();
        for (name, build, want) in [
            (
                "NumberField (stock)",
                (|| Box::new(openapp_widgets::number_field(Signal::new(Some(5.0_f64)))))
                    as fn() -> Box<dyn Widget>,
                120.0,
            ),
            (
                "NumberField .width(60)",
                || {
                    Box::new(openapp_widget::Sizable::width(
                        openapp_widgets::number_field(Signal::new(Some(5.0_f64))),
                        60.0,
                    ))
                },
                // w3-34: a declared width below the field's 120 floor gets
                // the floor (a minimum beats a declared width, CSS; an author
                // declares `.min_width(..)` to go lower).
                120.0,
            ),
            (
                "NumberField .width(200)",
                || {
                    Box::new(openapp_widget::Sizable::width(
                        openapp_widgets::number_field(Signal::new(Some(5.0_f64))),
                        200.0,
                    ))
                },
                200.0,
            ),
        ] {
            let got = width_of(&widths(build), "NumberField");
            if got != Some(want) {
                named.push(format!("{name}: laid out {got:?} wide, declared {want}"));
            }
        }
        let chain = widths(|| {
            Box::new(openapp_widgets::date_time_picker(Signal::new(
                openapp_widgets::DateTime::new(
                    openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                    openapp_widgets::Time::from_hms(10, 30, 0),
                ),
            )))
        });
        let composite = width_of(&chain, "DateTimePicker").unwrap_or(0.0);
        let date = width_of(&chain, "DatePicker").unwrap_or(0.0);
        if composite <= date || date <= 0.0 {
            named.push(format!(
                "DateTimePicker: laid out {composite} wide with its date half {date} — it must \
                 hold both halves (the date half and the time half past the gap)"
            ));
        }
        assert!(
            named.is_empty(),
            "a control made of parts lost its declared box in a hugging column:\n{}",
            named.join("\n")
        );
    });
}

/// **A full-bleed single-child container is floored by its child** (card
/// `w3-16`, the `full_bleed_child` retirement). `InlineFilePicker` and `Form`
/// were `FillContainer { full_bleed_child: true }`: their one child is sized
/// `Percent(1.0)` of them, so in a HUGGING column they bring no extent of
/// their own and borrow their sibling's (both laid out exactly 40 wide beside
/// a 40 px spacer, the Form's Grid squeezing its field onto it). Each must be
/// as wide as its content: the picker wider than the 40 px it would borrow,
/// the Form's field text at least as wide as the same text measured alone.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_full_bleed_single_child_container_is_floored_by_its_child() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        const FIELD: &str = "a long field value here";
        let node_width = |h: &HeadlessHarness<WidgetApp>, ty: &str| -> Option<f32> {
            h.hit_chain(openapp_geo::space::Point::new(INSET + 2.0, INSET + 5.0))
                .into_iter()
                .find(|e| {
                    e.type_name
                        .rsplit("::")
                        .next()
                        .unwrap_or("")
                        .starts_with(ty)
                })
                .map(|e| e.bounds.size.width)
        };
        let text_width = |h: &HeadlessHarness<WidgetApp>, label: &str| -> Option<f32> {
            let hit = h
                .find(openapp_platform::query::Query::label(label))
                .unique_ax()?;
            hit.bounds
                .or_else(|| hit.widget_id().and_then(|id| h.widget_bounds(id)))
                .map(|r| r.size.width)
        };
        let mut named = Vec::new();

        let h = mount(|| Box::new(openapp_widgets::inline_file_picker(std::env::temp_dir())));
        let picker = node_width(&h, "InlineFilePicker").unwrap_or(0.0);
        if picker <= INSET {
            named.push(format!(
                "InlineFilePicker: laid out {picker} wide beside a {INSET} px sibling — it \
                 borrows its sibling's width and brings none of its own"
            ));
        }

        let alone = mount(|| Box::new(text(FIELD)));
        let want = text_width(&alone, FIELD).unwrap_or(0.0);
        let h = mount(|| Box::new(openapp_widgets::form().row("Name", text(FIELD))));
        let form = node_width(&h, "Form").unwrap_or(0.0);
        let got = text_width(&h, FIELD).unwrap_or(0.0);
        if want <= 0.0 {
            named.push("control: the field text measured alone has no width".to_string());
        } else if got + 0.5 < want {
            named.push(format!(
                "Form: laid out {form} wide; its field text got {got} of the {want} it needs \
                 alone — the Grid is squeezed onto a borrowed width"
            ));
        }
        assert!(
            named.is_empty(),
            "a full-bleed single-child container is not floored by its child:\n{}",
            named.join("\n")
        );
    });
}

// ── w3-16: floors shaped like trees ─────────────────────────────────────────

/// [`mount`] for a build that captures state (a step or tab signal).
fn mount_state(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::row()
                .child(spacer_of(INSET))
                .child(column().child(spacer_of(INSET)).child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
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

/// The reported children of the first widget named `segment`, with each
/// child's laid-out rect.
fn kids_of(
    h: &HeadlessHarness<WidgetApp>,
    segment: &str,
) -> Vec<(
    WidgetId,
    Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
)> {
    let (id, _) = box_of(h, segment).unwrap_or_else(|| panic!("no {segment} laid out"));
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let mut kids = Vec::new();
    rt.arena().get(id).expect("laid out").children(&mut kids);
    kids.into_iter()
        .map(|k| (k, bounds.get(&k).copied()))
        .collect()
}

/// A content box of exactly `width × height` that does not grow (a growing
/// child fills what it is given and floors nothing, by w3-12's rule).
fn fixed(width: f32, height: f32) -> openapp_widgets::Container {
    use openapp_widget::Sizable as _;
    openapp_widgets::container()
        .width(width)
        .height(height)
        .hug()
}

/// **A wizard in a hugging column shows every page whole** (card `w3-16`).
///
/// A wizard overlays its pages in one band and puts its chrome buttons in a
/// footer band below them, so its floor is a TREE: the largest page, then
/// the footer band. Two fixed-size pages (60 and 100 high): on either step
/// the active page is placed at its full height, no chrome button overlaps
/// it, every button lies inside the wizard's box, and the box does not
/// change when the step does (the floor overlays ALL pages, so switching
/// pages cannot resize the wizard under the pointer).
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_wizard_in_a_hugging_column_shows_every_page_whole() {
    use openapp_widgets::{wizard, WizardPage};
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let step = Signal::new(0usize);
        let s = step.clone();
        let mut h = mount_state(move || {
            Box::new(
                wizard(s)
                    .page(WizardPage::new("One", fixed(120.0, 60.0)))
                    .page(WizardPage::new("Two", fixed(90.0, 100.0))),
            )
        });
        let mut out = Vec::new();
        let mut boxes = Vec::new();
        for (at, want_h) in [(0usize, 60.0f32), (1, 100.0)] {
            step.set(at);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (_, wizard_box) = box_of(&h, "Wizard").expect("the wizard is laid out");
            boxes.push(wizard_box);
            let kids = kids_of(&h, "Wizard");
            let page = kids[at].1.unwrap_or_default();
            if (page.size.height - want_h).abs() > 0.5 {
                out.push(format!(
                    "step {at}: the page is placed {} high, its content is {want_h} — the \
                     wizard's box ({wizard_box:?}) does not hold it",
                    page.size.height
                ));
            }
            for (i, (_, button)) in kids.iter().enumerate().skip(2) {
                let b = button.unwrap_or_default();
                if b.origin.y + 0.5 < page.origin.y + page.size.height {
                    out.push(format!(
                        "step {at}: chrome button {i} ({b:?}) overlaps the page ({page:?})"
                    ));
                }
                if !rect_inside(b, wizard_box) {
                    out.push(format!(
                        "step {at}: chrome button {i} ({b:?}) lies outside the wizard \
                         ({wizard_box:?})"
                    ));
                }
            }
        }
        if boxes[0] != boxes[1] {
            out.push(format!(
                "switching the step resized the wizard: {:?} → {:?}",
                boxes[0], boxes[1]
            ));
        }
        assert!(
            out.is_empty(),
            "a wizard does not hold its pages:\n  {}",
            out.join("\n  ")
        );
    });
}

/// **A dock is floored by its layout tree** (card `w3-16`).
///
/// A `DockArea` carves its box by its `DockLayout`: a split by the
/// children's WEIGHTS, a tabbed slot shows one panel in the whole slot, and a
/// floating panel sits where the user put it. So its floor is that tree:
///
/// * a 0.2 / 0.8 split gives EACH panel at least its content — a sum of the
///   two would hand the 0.2 panel a fifth of it (the negative control);
/// * a tabbed slot is as large as its largest tab, and switching tabs does
///   not resize the dock;
/// * a floating panel floors nothing: the dock is exactly as large as the
///   same dock without it.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_dock_is_floored_by_its_layout_tree() {
    use openapp_widgets::{dock_area, dock_panel, DockArea, DockLayout, DockNode, DockPanelId};
    const A: DockPanelId = openapp_widgets::DockPanelId::named("1");
    const B: DockPanelId = openapp_widgets::DockPanelId::named("2");
    let panel_rect = |h: &HeadlessHarness<WidgetApp>,
                      panel: DockPanelId|
     -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        let (dock, _) = box_of(h, "DockArea").expect("the dock is laid out");
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = DockArea::panel_node_id_for_test_support(rt, dock, panel).expect("registered");
        rt.bounds_snapshot_for_test()
            .into_iter()
            .find(|(k, _)| *k == id)
            .map(|(_, r)| r)
            .unwrap_or_default()
    };
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();

        // A weighted split.
        let h = mount_state(|| {
            Box::new(
                dock_area(DockLayout::horizontal(vec![
                    DockNode::new(DockLayout::leaf(A), 0.2),
                    DockNode::new(DockLayout::leaf(B), 0.8),
                ]))
                .panel(dock_panel(A, fixed(40.0, 30.0)))
                .panel(dock_panel(B, fixed(60.0, 50.0))),
            )
        });
        for (panel, w, hgt) in [(A, 40.0f32, 30.0f32), (B, 60.0, 50.0)] {
            let r = panel_rect(&h, panel);
            if r.size.width + 0.5 < w || r.size.height + 0.5 < hgt {
                out.push(format!(
                    "split 0.2 / 0.8: panel {panel} is placed {}×{}, its content is {w}×{hgt}",
                    r.size.width, r.size.height
                ));
            }
        }

        // A tabbed slot: the largest tab, whichever is active.
        let active = Signal::new(0usize);
        let a = active.clone();
        let mut h = mount_state(move || {
            Box::new(
                dock_area(DockLayout::tabbed(vec![A, B], a))
                    .panel(dock_panel(A, fixed(40.0, 30.0)))
                    .panel(dock_panel(B, fixed(60.0, 90.0))),
            )
        });
        let before = box_of(&h, "DockArea").map(|(_, r)| r).unwrap_or_default();
        if before.size.width + 0.5 < 60.0 || before.size.height + 0.5 < 90.0 {
            out.push(format!(
                "tabbed: the dock is {}×{} with its inactive tab's content 60×90",
                before.size.width, before.size.height
            ));
        }
        active.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = box_of(&h, "DockArea").map(|(_, r)| r).unwrap_or_default();
        if after != before {
            out.push(format!(
                "tabbed: switching the active tab resized the dock: {before:?} → {after:?}"
            ));
        }

        // A floating panel floors nothing.
        let floated = mount_state(|| {
            let mut layout = DockLayout::horizontal(vec![
                DockNode::new(DockLayout::leaf(A), 1.0),
                DockNode::new(DockLayout::leaf(B), 1.0),
            ]);
            layout.float_panel(B, openapp_geo::space::Rect::new(0.0, 0.0, 150.0, 150.0));
            Box::new(
                dock_area(layout)
                    .panel(dock_panel(A, fixed(40.0, 30.0)))
                    .panel(dock_panel(B, fixed(150.0, 150.0))),
            )
        });
        let docked_only = mount_state(|| {
            Box::new(dock_area(DockLayout::leaf(A)).panel(dock_panel(A, fixed(40.0, 30.0))))
        });
        let with_float = box_of(&floated, "DockArea").map(|(_, r)| r.size);
        let without = box_of(&docked_only, "DockArea").map(|(_, r)| r.size);
        // Non-vacuity: the docked panel alone holds its 40×30 content.
        let holds = without.is_some_and(|s| s.width + 0.5 >= 40.0 && s.height + 0.5 >= 30.0);
        if with_float != without || !holds {
            out.push(format!(
                "float: the dock is {with_float:?} with a floating panel, {without:?} without \
                 it — a panel the user placed must not floor the docked grid"
            ));
        }
        assert!(
            out.is_empty(),
            "a dock is not floored by its layout tree:\n  {}",
            out.join("\n  ")
        );
    });
}

/// **A torn-off tab does not floor its panel** (card `w3-16`).
///
/// Tearing a tab out of a `TabPanel` turns its body into an in-window float;
/// it must not floor the docked panel any more than a `DockArea` float floors
/// the dock. A panel showing a 40×30 body tears off its OTHER, 150×150 tab:
/// its box is then exactly the box of the same panel built with the shown
/// tab alone (measured before the fix: 150×180, the float summed under the
/// docked body).
///
/// With EVERY tab torn off there is no docked body left: the panel pins
/// nothing and its floats are carved from its frame, so they keep flooring
/// it — each float still has a positive area (excluding them there collapses
/// the panel, and the floats with it, to nothing).
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_torn_off_tab_does_not_floor_its_panel() {
    use openapp_widgets::{tab_panel, TabPanel};
    fn tear(h: &mut HeadlessHarness<WidgetApp>, idx: usize) {
        let (panel, _) = box_of(h, "TabPanel").expect("the panel is laid out");
        {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let arena = rt.arena();
            let w = arena.get(panel).expect("the panel is mounted");
            (w as &dyn std::any::Any)
                .downcast_ref::<TabPanel<u8>>()
                .expect("a TabPanel<u8>")
                .detach_for_test(idx);
        }
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount_state(|| {
            Box::new(
                tab_panel(Signal::new(0u8))
                    .detachable(true)
                    .tab(0u8, "Shown", fixed(40.0, 30.0))
                    .tab(1u8, "Torn", fixed(150.0, 150.0)),
            )
        });
        let alone = mount_state(|| {
            Box::new(tab_panel(Signal::new(0u8)).detachable(true).tab(
                0u8,
                "Shown",
                fixed(40.0, 30.0),
            ))
        });
        let want = box_of(&alone, "TabPanel")
            .expect("the control panel is laid out")
            .1;
        tear(&mut h, 1);
        assert_eq!(
            kids_of(&h, "TabPanel").len(),
            2,
            "control: the torn tab's body is reported as a float child"
        );
        let (_, got) = box_of(&h, "TabPanel").expect("the panel is laid out");
        assert_eq!(
            got.size, want.size,
            "a panel with one tab torn off is {:?}, the same panel built with its shown tab \
             alone is {:?}: the float floored the docked panel",
            got.size, want.size
        );
        tear(&mut h, 0);
        let floats = kids_of(&h, "TabPanel");
        assert_eq!(floats.len(), 2, "control: both bodies float");
        for (id, rect) in floats {
            let r = rect.unwrap_or_default();
            assert!(
                r.size.width > 1.0 && r.size.height > 1.0,
                "with every tab torn off, float {id:?} is placed {r:?}: the panel collapsed and \
                 took its floats with it"
            );
        }
    });
}

/// **An inactive dock tab paints nothing** (card `w3-16`).
///
/// A tabbed dock slot shows ONE panel; every other tab is placed at a
/// zero-extent rect, and a zero-extent panel must paint nothing. Measured
/// before: the inactive tab's text laid out at width zero and painted one
/// word per line over the active tab. The frame of a dock whose inactive tab
/// holds three lines of text is pixel-identical to the frame of the same
/// dock whose inactive tab is empty; the control is the same comparison
/// with that tab ACTIVE, which must differ (the content does paint when it
/// is shown).
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_inactive_dock_tab_paints_nothing() {
    use openapp_widget::Sizable as _;
    use openapp_widgets::{dock_area, dock_panel, DockLayout};
    fn frame(active: usize, inactive_has_text: bool) -> Vec<u8> {
        let mut h = mount_state(move || {
            let hidden: Box<dyn Widget> = if inactive_has_text {
                Box::new(
                    column()
                        .child(text("a taller tab"))
                        .child(text("line 2"))
                        .child(text("line 3")),
                )
            } else {
                Box::new(column())
            };
            Box::new(
                openapp_widgets::container()
                    .width(200.0)
                    .height(120.0)
                    .body(
                        dock_area(DockLayout::tabbed(
                            vec![
                                openapp_widgets::DockPanelId::named("1"),
                                openapp_widgets::DockPanelId::named("2"),
                            ],
                            Signal::new(active),
                        ))
                        .panel(dock_panel(
                            openapp_widgets::DockPanelId::named("1"),
                            text("short"),
                        ))
                        .panel(dock_panel(openapp_widgets::DockPanelId::named("2"), hidden)),
                    ),
            )
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.framebuffer_rgba()
    }
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        assert_ne!(
            frame(1, true),
            frame(1, false),
            "control: the second tab's text paints when that tab is active"
        );
        assert!(
            frame(0, true) == frame(0, false),
            "an INACTIVE dock tab painted: the frame changes with the content of a tab placed \
             at a zero-extent rect"
        );
    });
}

/// **An about box IS its modal** (card `w3-16`, ruling (a)).
///
/// `AboutDialog` wraps a `ModalDialog` and adds its template rows. Before,
/// the INNER dialog was the modal the runtime mounted and window-anchored,
/// and the wrapper stayed in the main tree: in a hugging column it laid out
/// 40×0 while its ink covered the window. Now the wrapper answers as the
/// modal and the inner one does not, so in a hugging column:
///
/// * the about box's committed box is the WINDOW and all of its ink lies
///   inside it;
/// * the dialog stack holds exactly ONE entry, and it is the about box;
/// * a click on its card (a template row) leaves it open, a click on the
///   scrim outside the card closes it — the outside-click card is the one
///   it paints;
/// * clicking OK closes it: `visible` falls and the stack empties.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_about_box_is_its_modal() {
    use openapp_widgets::about_dialog;
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let visible = Signal::new(true);
        let v = visible.clone();
        let mut h = mount_state(move || Box::new(about_dialog(v).app_name("Acme").version("1.0")));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut out = Vec::new();
        let (about, bounds) = box_of(&h, "AboutDialog").expect("the about box is laid out");
        let window = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: WIN,
        };
        if bounds != window {
            out.push(format!(
                "the about box is committed at {bounds:?}, not the window {window:?}"
            ));
        }
        if let Some(ink) = ink_bbox(&mut h) {
            if !bbox_inside(ink, bounds, AA_SLACK) {
                out.push(format!("its ink {ink:?} lies outside its box {bounds:?}"));
            }
        } else {
            out.push("the about box painted nothing".to_string());
        }
        let stack = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .dialog_stack_ids_for_test();
        if stack != vec![about] {
            out.push(format!(
                "the dialog stack is {stack:?}; it must hold exactly the about box {about:?}"
            ));
        }
        let row = h
            .find(openapp_platform::query::Query::label("Acme"))
            .unique_ax()
            .expect("the app-name row is published");
        let row_rect = row
            .bounds
            .or_else(|| row.widget_id().and_then(|id| h.widget_bounds(id)))
            .expect("the app-name row is laid out");
        h.click_at(openapp_geo::space::Point::new(
            row_rect.origin.x + 4.0,
            row_rect.origin.y + row_rect.size.height / 2.0,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if !visible.peek() {
            out.push("a click on the card's app-name row closed the about box".to_string());
        }
        h.click_at(openapp_geo::space::Point::new(4.0, 4.0));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if visible.peek() {
            out.push("a click on the scrim outside the card left the about box open".to_string());
        }
        visible.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let ok = h
            .find(openapp_platform::query::Query::label("OK"))
            .unique_ax()
            .expect("the OK action is published");
        let ok_rect = ok
            .bounds
            .or_else(|| ok.widget_id().and_then(|id| h.widget_bounds(id)))
            .expect("the OK action is laid out");
        h.click_at(openapp_geo::space::Point::new(
            ok_rect.origin.x + ok_rect.size.width / 2.0,
            ok_rect.origin.y + ok_rect.size.height / 2.0,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if visible.peek() {
            out.push("clicking OK left the about box visible".to_string());
        }
        let left = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .dialog_stack_ids_for_test();
        if !left.is_empty() {
            out.push(format!("after OK the dialog stack still holds {left:?}"));
        }
        assert!(
            out.is_empty(),
            "an about box is not its modal:\n  {}",
            out.join("\n  ")
        );
    });
}

/// **An inactive dock tab is not published to the accessibility tree**
/// (card `w3-16`) — the a11y face of the zero-extent panel: a screen reader
/// must not read the content of a tab the user cannot see. Control: the same
/// content IS published once its tab is active.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn an_inactive_dock_tab_is_not_published_to_accessibility() {
    use openapp_widgets::{dock_area, dock_panel, DockLayout};
    const HIDDEN: &str = "content of the hidden tab";
    fn published(active: usize) -> bool {
        let h = mount_state(move || {
            Box::new(
                dock_area(DockLayout::tabbed(
                    vec![
                        openapp_widgets::DockPanelId::named("1"),
                        openapp_widgets::DockPanelId::named("2"),
                    ],
                    Signal::new(active),
                ))
                .panel(dock_panel(
                    openapp_widgets::DockPanelId::named("1"),
                    text("shown tab"),
                ))
                .panel(dock_panel(
                    openapp_widgets::DockPanelId::named("2"),
                    column().child(text(HIDDEN)),
                )),
            )
        });
        h.find(openapp_platform::query::Query::label(HIDDEN))
            .unique_ax()
            .is_some()
    }
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        assert!(
            published(1),
            "control: the tab's content is published while it is active"
        );
        assert!(
            !published(0),
            "the content of an INACTIVE dock tab ({HIDDEN:?}) is published to the \
             accessibility tree — a screen reader reads a tab the user cannot see"
        );
    });
}

// ── w3-16: a HIDDEN placement is out of sight for every consumer ────────────

const HIDDEN_LABEL: &str = "content nobody should see";

/// The content a container hides: a label and a focusable text field, in a
/// fixed 220×80 box. The empty variant is the same box with nothing in it,
/// so the two differ ONLY in ink — a container that floors itself by a hidden
/// child (a wizard overlays ALL of its pages, deliberately) lays out the same.
fn hideable(with_content: bool) -> Box<dyn Widget> {
    let content = column();
    let content = if with_content {
        content.child(text(HIDDEN_LABEL)).child(
            openapp_widgets::text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("hidden field".to_string()),
            ))
            .build(),
        )
    } else {
        content
    };
    Box::new(fixed(220.0, 80.0).body(content))
}

/// Whether the focused widget (if any) is a `TextField`.
fn focus_is_text_field(h: &HeadlessHarness<WidgetApp>) -> bool {
    let Some(id) = h.focused_widget() else {
        return false;
    };
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.arena().get(id).is_some_and(|w| {
        w.type_name()
            .rsplit("::")
            .next()
            .unwrap_or("")
            .starts_with("TextField")
    })
}

/// The offender lines for one container that hides `hideable(true)`:
/// `build(true)` hides the content, `build(false)` hides an empty column,
/// and `shown` builds the same container with the content VISIBLE (the
/// control: there it paints, is published and takes focus).
fn hidden_verdict(
    name: &str,
    build: fn(bool) -> Box<dyn Widget>,
    shown: fn() -> Box<dyn Widget>,
) -> Vec<String> {
    let mut out = Vec::new();
    let frame = |with: bool| -> Vec<u8> {
        let mut h = mount_state(move || build(with));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.framebuffer_rgba()
    };
    if frame(true) != frame(false) {
        out.push(format!(
            "{name}: the hidden content PAINTS (the frame changes with it)"
        ));
    }
    let mut h = mount_state(move || build(true));
    if h.find(openapp_platform::query::Query::label(HIDDEN_LABEL))
        .unique_ax()
        .is_some()
    {
        out.push(format!(
            "{name}: the hidden content is PUBLISHED to accessibility"
        ));
    }
    for _ in 0..8 {
        let _ = h.press_key(openapp_platform::Key::Tab);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if focus_is_text_field(&h) {
            out.push(format!(
                "{name}: Tab traversal FOCUSES the hidden text field"
            ));
            break;
        }
    }
    // Control: shown, the same content is published and reachable.
    let mut c = mount_state(shown);
    if c.find(openapp_platform::query::Query::label(HIDDEN_LABEL))
        .unique_ax()
        .is_none()
    {
        out.push(format!(
            "{name}: control — the SHOWN content is not published"
        ));
    }
    let mut reached = false;
    for _ in 0..8 {
        let _ = c.press_key(openapp_platform::Key::Tab);
        {
            let __w606_frame_count: u64 = 1;
            let _ = c.now();
            for _ in 0..__w606_frame_count {
                let _ = c.tick();
            }
        };
        if focus_is_text_field(&c) {
            reached = true;
            break;
        }
    }
    if !reached {
        out.push(format!(
            "{name}: control — Tab never reaches the SHOWN text field"
        ));
    }
    out
}

/// **A hidden child is out of sight for every consumer** (card `w3-16`,
/// the HIDDEN placement fact). A container that keeps a child mounted but
/// shows it nowhere — a dock's inactive tab, a wizard's inactive page, a
/// collapsed disclosure group's body — marks it hidden where it places it,
/// and then it is not painted, not published to accessibility and not
/// reachable by Tab. Control: the same content shown is published and
/// reachable.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_hidden_child_is_out_of_sight_for_every_consumer() {
    use openapp_widgets::{dock_area, dock_panel, wizard, DockLayout, WizardPage};
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        out.extend(hidden_verdict(
            "DockArea (inactive tab)",
            |with| {
                Box::new(
                    dock_area(DockLayout::tabbed(
                        vec![
                            openapp_widgets::DockPanelId::named("1"),
                            openapp_widgets::DockPanelId::named("2"),
                        ],
                        Signal::new(0usize),
                    ))
                    .panel(dock_panel(
                        openapp_widgets::DockPanelId::named("1"),
                        text("shown tab"),
                    ))
                    .panel(dock_panel(
                        openapp_widgets::DockPanelId::named("2"),
                        hideable(with),
                    )),
                )
            },
            || {
                Box::new(
                    dock_area(DockLayout::tabbed(
                        vec![
                            openapp_widgets::DockPanelId::named("1"),
                            openapp_widgets::DockPanelId::named("2"),
                        ],
                        Signal::new(1usize),
                    ))
                    .panel(dock_panel(
                        openapp_widgets::DockPanelId::named("1"),
                        text("shown tab"),
                    ))
                    .panel(dock_panel(
                        openapp_widgets::DockPanelId::named("2"),
                        hideable(true),
                    )),
                )
            },
        ));
        out.extend(hidden_verdict(
            "Wizard (inactive page)",
            |with| {
                Box::new(
                    wizard(Signal::new(0usize))
                        .page(WizardPage::new("One", text("first page")))
                        .page(WizardPage::new("Two", hideable(with))),
                )
            },
            || {
                Box::new(
                    wizard(Signal::new(1usize))
                        .page(WizardPage::new("One", text("first page")))
                        .page(WizardPage::new("Two", hideable(true))),
                )
            },
        ));
        // A COLLAPSED disclosure group places its body at zero height; the
        // body used to lay itself out at its own size and paint over the
        // group's next sibling (framedumped).
        out.extend(hidden_verdict(
            "DisclosureGroup (collapsed body)",
            |with| {
                Box::new(
                    openapp_widgets::disclosure_group("Group", Signal::new(false))
                        .animate(false)
                        .body(hideable(with)),
                )
            },
            || {
                Box::new(
                    openapp_widgets::disclosure_group("Group", Signal::new(true))
                        .animate(false)
                        .body(hideable(true)),
                )
            },
        ));
        assert!(
            out.is_empty(),
            "a hidden child is still in sight:\n  {}",
            out.join("\n  ")
        );
    });
}

/// **A focused child that becomes hidden gives up focus** (card `w3-16`) —
/// the way a disabled one does: a dock whose active tab holds the focused
/// text field switches to another tab, and the field no longer has focus.
/// Control: before the switch it does.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_focused_child_that_becomes_hidden_gives_up_focus() {
    use openapp_widgets::{dock_area, dock_panel, DockLayout};
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let active = Signal::new(1usize);
        let a = active.clone();
        let mut h = mount_state(move || {
            Box::new(
                dock_area(DockLayout::tabbed(
                    vec![
                        openapp_widgets::DockPanelId::named("1"),
                        openapp_widgets::DockPanelId::named("2"),
                    ],
                    a,
                ))
                .panel(dock_panel(
                    openapp_widgets::DockPanelId::named("1"),
                    text("other tab"),
                ))
                .panel(dock_panel(
                    openapp_widgets::DockPanelId::named("2"),
                    hideable(true),
                )),
            )
        });
        for _ in 0..8 {
            if focus_is_text_field(&h) {
                break;
            }
            let _ = h.press_key(openapp_platform::Key::Tab);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        assert!(
            focus_is_text_field(&h),
            "control: Tab reaches the field while its tab is active"
        );
        active.set(0);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !focus_is_text_field(&h),
            "the text field kept focus after its tab became hidden — typing now goes to a \
             field nobody can see"
        );
    });
}

// ── the HIDDEN fact at a REAL rect ──────────────────────────────────────────

/// A test container that places two children over the SAME non-zero 240×120
/// rect — a plain label BEHIND, and `front` on top — and marks `front`
/// HIDDEN while `hide` is true. Every production producer hides at a
/// zero-extent rect today (which hit-testing prunes on its own), so this is
/// the fixture that gives each consumer its own line: the hidden child keeps
/// a real rect, and only the fact can keep it out of sight.
struct HidesOverASibling {
    hide: Signal<bool>,
    pending: Vec<Box<dyn Widget>>,
    placed: Vec<WidgetId>,
}

const OVER: Size = Size {
    width: 240.0,
    height: 120.0,
};

impl openapp_widget::Renderable for HidesOverASibling {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for HidesOverASibling {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "HidesOverASibling"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.placed.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        for child in std::mem::take(&mut self.pending) {
            let (id, _h) = arena.insert_dyn(child);
            self.placed.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Fixed(OVER),
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(
            self.placed.iter().copied(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let hide = self.hide.get();
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: OVER,
        };
        Some(
            openapp_widget::StructuralPlacement::new(
                self.placed
                    .iter()
                    .enumerate()
                    .map(|(i, &id)| {
                        openapp_widget::StructuralChildPlacement::new(id, rect)
                            .with_hidden(i == 1 && hide)
                    })
                    .collect(),
            )
            .with_own_size(OVER),
        )
    }
}

fn hides_over(hide: Signal<bool>, with_content: bool) -> Box<dyn Widget> {
    Box::new(HidesOverASibling {
        hide,
        pending: vec![
            Box::new(fixed(240.0, 120.0).body(text("behind"))),
            hideable(with_content),
        ],
        placed: Vec::new(),
    })
}

/// The rect of the (only) `TextField` in the window.
fn text_field_rect(
    h: &HeadlessHarness<WidgetApp>,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut stack = vec![rt.root()?];
    while let Some(id) = stack.pop() {
        let w = arena.get(id)?;
        if w.type_name()
            .rsplit("::")
            .next()
            .unwrap_or("")
            .starts_with("TextField")
        {
            return bounds.get(&id).copied();
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids);
    }
    None
}

/// **The hidden fact holds at a real rect** (card `w3-16`). A child placed
/// HIDDEN over a visible sibling, at the same non-zero rect, is out of sight
/// for every consumer ON ITS OWN — nothing about its geometry helps:
///
/// * paint: the frame is identical to the same container hiding an empty box;
/// * hit-test: a point on the hidden text field reaches the sibling behind,
///   never the field;
/// * accessibility: its label is not published;
/// * focus: Tab never reaches the field, and a field that had focus when it
///   was shown gives it up when it is hidden;
/// * layout (w3-32): a resize solves nothing inside the hidden subtree — the
///   same work as hiding an empty box.
///
/// Control: shown (`hide` false), the same child paints, is hit, is
/// published and takes focus.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_hidden_child_at_a_real_rect_is_out_of_sight_for_every_consumer() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();

        // Control: shown.
        let shown = Signal::new(false);
        let s = shown.clone();
        let mut h = mount_state(move || hides_over(s, true));
        let field = text_field_rect(&h).expect("control: the shown field is laid out");
        assert!(
            field.size.width > 0.0 && field.size.height > 0.0,
            "control: the field has a real rect ({field:?})"
        );
        let centre = openapp_geo::space::Point::new(
            field.origin.x + field.size.width / 2.0,
            field.origin.y + field.size.height / 2.0,
        );
        let hits_field = |h: &HeadlessHarness<WidgetApp>| {
            h.hit_chain(centre).iter().any(|e| {
                e.type_name
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .starts_with("TextField")
            })
        };
        assert!(
            hits_field(&h),
            "control: a point on the shown field hits it"
        );
        assert!(
            h.find(openapp_platform::query::Query::label(HIDDEN_LABEL))
                .unique_ax()
                .is_some(),
            "control: the shown label is published"
        );
        for _ in 0..8 {
            if focus_is_text_field(&h) {
                break;
            }
            let _ = h.press_key(openapp_platform::Key::Tab);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        assert!(
            focus_is_text_field(&h),
            "control: Tab reaches the shown field"
        );

        // Now hide it: focus must go, and it must be out of sight.
        shown.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if focus_is_text_field(&h) {
            out.push("focus: the field kept focus after it was hidden".to_string());
        }
        if hits_field(&h) {
            out.push("hit-test: a point on the hidden field still hits it".to_string());
        }
        if h.find(openapp_platform::query::Query::label(HIDDEN_LABEL))
            .unique_ax()
            .is_some()
        {
            out.push("accessibility: the hidden label is still published".to_string());
        }
        for _ in 0..8 {
            let _ = h.press_key(openapp_platform::Key::Tab);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if focus_is_text_field(&h) {
                out.push("focus: Tab reaches the hidden field".to_string());
                break;
            }
        }
        let frame = |with: bool| -> Vec<u8> {
            let mut h = mount_state(move || hides_over(Signal::new(true), with));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.framebuffer_rgba()
        };
        if frame(true) != frame(false) {
            out.push("paint: the hidden child paints over its sibling".to_string());
        }
        // Layout (w3-32): a resize solves nothing inside a hidden subtree —
        // the work is the same whether the hidden child holds content or an
        // empty box of the same size.
        let resize_work = |with: bool| -> u64 {
            let mut h = mount_state(move || hides_over(Signal::new(true), with));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = openapp_widget::test_support::layout_work_counts_for_test();
            h.resize(Size {
                width: WIN.width + 40.0,
                height: WIN.height,
            });
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            openapp_widget::test_support::layout_work_counts_for_test().1
        };
        let (with, without) = (resize_work(true), resize_work(false));
        if with != without {
            out.push(format!(
                "layout: a resize measures inside the hidden subtree ({with} leaf measures with \
                 its content, {without} with an empty box)"
            ));
        }
        assert!(
            out.is_empty(),
            "a child hidden at a REAL rect is still in sight:\n  {}",
            out.join("\n  ")
        );
    });
}

/// **A revealed tab is painted in the same frame** (card `w3-32`). A hidden
/// body is not laid out (the HIDDEN fact's layout consumer), so revealing it
/// must lay it out in the SAME pass: one tick after a tab switch the new
/// body's text is published at a real rect and its ink is on screen.
/// Control: before the switch it is neither.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn a_revealed_tab_is_painted_in_the_same_frame() {
    use openapp_widgets::tab_panel;
    const SECOND: &str = "the second tab's body";
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let selected = Signal::new(0u8);
        let s = selected.clone();
        let mut h = mount_state(move || {
            Box::new(
                tab_panel(s)
                    .tab(0u8, "One", column().child(text("the first tab's body")))
                    .tab(1u8, "Two", column().child(text(SECOND))),
            )
        });
        assert!(
            h.find(openapp_platform::query::Query::label(SECOND))
                .unique_ax()
                .is_none(),
            "control: the hidden body is not published"
        );
        let before = h.framebuffer_rgba();
        selected.set(1);
        h.tick();
        let hit = h
            .find(openapp_platform::query::Query::label(SECOND))
            .unique_ax()
            .expect("one tick after the switch the revealed body is published");
        let r = hit
            .bounds
            .or_else(|| hit.widget_id().and_then(|id| h.widget_bounds(id)))
            .expect("the revealed body is laid out");
        assert!(
            r.size.width >= 1.0 && r.size.height >= 1.0,
            "one tick after the switch the revealed body's text is {r:?} — not laid out yet"
        );
        let after = h.framebuffer_rgba();
        let scale = ((after.len() / 4) as f32 / (WIN.width * WIN.height)).sqrt();
        let width = (WIN.width * scale).round() as usize;
        let inked = (r.origin.y * scale) as usize..((r.origin.y + r.size.height) * scale) as usize;
        let cols = (r.origin.x * scale) as usize..((r.origin.x + r.size.width) * scale) as usize;
        let changed = inked
            .flat_map(|y| cols.clone().map(move |x| (y * width + x) * 4))
            .filter(|&i| i + 4 <= after.len() && after[i..i + 4] != before[i..i + 4])
            .count();
        assert!(
            changed > 0,
            "one tick after the switch no pixel inside the revealed text {r:?} changed"
        );
    });
}

// w4-07 regression controls: ordinary presenters are still ordinary Widgets.
// The source WindowRooted roster is intentionally unchanged. These fixtures
// put real content in a hugging, inset parent rather than the detached window
// tree, and measure the actual child membership/geometry/ink.
const INLINE_PRESENTER_WINDOW: Size = Size {
    width: 1024.0,
    height: 600.0,
};

fn inline_presenter_nodes(
    h: &HeadlessHarness<WidgetApp>,
) -> Vec<(
    WidgetId,
    &'static str,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let window = h.app().primary_window();
    let runtime = h.app().runtime(window).expect("receiving runtime");
    let bounds: std::collections::HashMap<_, _> =
        runtime.bounds_snapshot_for_test().into_iter().collect();
    let arena = runtime.arena();
    let mut pending = vec![runtime.root().expect("real root")];
    let mut found = Vec::new();
    while let Some(id) = pending.pop() {
        let widget = arena.get(id).expect("real live child");
        if let Some(rect) = bounds.get(&id) {
            found.push((id, widget.type_name(), *rect));
        }
        widget.children(&mut pending);
    }
    found
}
fn inline_presenter_rect(
    nodes: &[(
        WidgetId,
        &'static str,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    )],
    name: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let found: Vec<_> = nodes.iter().filter(|(_, ty, _)| *ty == name).collect();
    assert_eq!(
        found.len(),
        1,
        "one real {name} in the mounted fixture: {nodes:?}"
    );
    found[0].2
}
// Pixel sampling consumes the actual projected native bounds.
fn inline_presenter_ink(h: &mut HeadlessHarness<WidgetApp>, rect: Rect) -> usize {
    let (width, height) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    assert_eq!(rgba.len(), width as usize * height as usize * 4);
    // Both fixtures keep the bottom-right corner clear of all their content.
    let background = &rgba[rgba.len() - 4..rgba.len() - 1];
    let x0 = rect.origin.x.floor().max(0.0) as u32;
    let y0 = rect.origin.y.floor().max(0.0) as u32;
    let x1 = (rect.origin.x + rect.size.width)
        .ceil()
        .max(0.0)
        .min(width as f32) as u32;
    let y1 = (rect.origin.y + rect.size.height)
        .ceil()
        .max(0.0)
        .min(height as f32) as u32;
    let mut count = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let offset = (y as usize * width as usize + x as usize) * 4;
            count += usize::from(&rgba[offset..offset + 3] != background);
        }
    }
    count
}
fn inline_toast_fixture(count: usize, cross_sibling: bool) -> HeadlessHarness<WidgetApp> {
    use std::{cell::RefCell, rc::Rc};
    let handle = Rc::new(RefCell::new(None));
    let output = handle.clone();
    let app = WidgetApp::new_once(move || {
        let queue = openapp_widgets::ToastQueue::new();
        for index in 0..count {
            queue.push(openapp_widgets::Toast::info(format!(
                "Inline notification {index}"
            )));
        }
        *output.borrow_mut() = Some(queue.clone());
        let mut content = column();
        if cross_sibling {
            content = content.child(spacer_of(INSET));
        }
        WidgetApp::root(
            openapp_widgets::row()
                .child(spacer_of(INSET))
                .child(content.child(queue)),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = INLINE_PRESENTER_WINDOW;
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
    }; // This is the existing structural settled-layout contract.
    let queue = handle
        .borrow_mut()
        .take()
        .expect("factory-owned queue handle");
    assert_eq!(
        queue.visible_count(),
        count,
        "real visible rows, not empty presenter chrome"
    );
    // A declared static pose for this content-floor test, not an animation or
    // first-frame test. The real mounted row and its Mapping remain in use.
    for index in 0..count {
        let (_, target) = queue
            .slide_in_endpoints(index)
            .expect("actual row endpoints");
        queue.pin_slide_coordinate_for_test(index, target);
    }
    h.tick();
    for index in 0..count {
        let (_, target) = queue.slide_in_endpoints(index).unwrap();
        assert_eq!(
            queue.slide_in_value(index),
            Some(target),
            "resting pose premise"
        );
    }
    h
}
#[test]
fn ordinary_inline_toasts_floor_the_queue_and_real_rows_in_a_hugging_parent() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for count in [1, 3] {
            let mut widths = Vec::new();
            for sibling in [false, true] {
                let mut h = inline_toast_fixture(count, sibling);
                let nodes = inline_presenter_nodes(&h);
                let queue = inline_presenter_rect(&nodes, "ToastQueue");
                let rows: Vec<_> = nodes
                    .iter()
                    .filter(|(_, ty, _)| *ty == "ToastRow")
                    .collect();
                let pills: Vec<_> = nodes
                    .iter()
                    .filter(|(_, ty, _)| *ty == "ToastPill")
                    .collect();
                assert_eq!(rows.len(), count);
                assert_eq!(pills.len(), count);
                assert!(
                    queue.origin.x > 0.0,
                    "measure the inset ordinary parent, not the window origin"
                );
                assert!(
                    queue.size.width > 0.0 && queue.size.height > 0.0,
                    "nonempty inline ToastQueue must have its own content box: {queue:?}"
                );
                assert_ne!(
                    queue.size, INLINE_PRESENTER_WINDOW,
                    "this is not a detached window root"
                );
                for (_, _, row) in &rows {
                    assert!(
                        row.size.width > 0.0 && row.size.height > 0.0,
                        "real row content"
                    );
                    assert!(
                        rect_inside(*row, queue),
                        "resting ToastRow {row:?} must fit its Queue {queue:?}"
                    );
                }
                for (pill_id, _, pill) in &pills {
                    assert!(
                        rows.iter().any(|(_, _, row)| rect_inside(*pill, *row)),
                        "real pill must fit a real row"
                    );
                    assert!(
                        rect_inside(*pill, queue),
                        "pill {pill:?} may not escape the Queue {queue:?}"
                    );
                    let painted_pill = h.widget_bounds(*pill_id).expect("projected pill bounds");
                    assert!(
                        inline_presenter_ink(&mut h, painted_pill) > 0,
                        "ordinary ToastPill must paint real ink"
                    );
                }
                widths.push(queue.size.width);
            }
            assert!(
                (widths[0] - widths[1]).abs() <= 0.5,
                "queue's cross extent comes from its own rows, not its spacer sibling: {widths:?}"
            );
        }
    });
}
fn inline_tooltip_fixture(cross_sibling: bool) -> HeadlessHarness<WidgetApp> {
    use openapp_widget::Sizable;
    let app = WidgetApp::new_once(move || {
        let mut tooltip = openapp_widgets::TooltipOverlay::new();
        tooltip.set_delay(std::time::Duration::ZERO);
        let mut content = column();
        if cross_sibling {
            content = content.child(spacer_of(INSET));
        }
        // The real hover producer is a DIFFERENT subtree. Its width cannot
        // floor the Tooltip's hugging parent or masquerade as tooltip ink.
        WidgetApp::root(
            openapp_widgets::row()
                .child(
                    column().child(
                        button("Inline tooltip owner")
                            .width(120.0)
                            .height(32.0)
                            .tooltip("An independently measured inline tooltip"),
                    ),
                )
                .child(spacer_of(INSET))
                .child(content.child(tooltip)),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = INLINE_PRESENTER_WINDOW;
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
    let owner = h
        .find(openapp_platform::query::Query::label(
            "Inline tooltip owner",
        ))
        .unique_ax()
        .expect("real accessible Button owner");
    assert!(owner.widget_id().is_some());
    let bounds = owner.bounds.expect("committed Button geometry");
    let pos = openapp_geo::space::Point::new(
        bounds.origin.x + bounds.size.width * 0.5,
        bounds.origin.y + bounds.size.height * 0.5,
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // No synthetic target publication or manual timer drive.
    h
}
#[test]
fn a_live_inline_tooltip_floors_its_bubble_without_borrowing_the_target_width() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut widths = Vec::new();
        for sibling in [false, true] {
            let mut h = inline_tooltip_fixture(sibling);
            let nodes = inline_presenter_nodes(&h);
            let tooltip = inline_presenter_rect(&nodes, "TooltipOverlay");
            let bubble = inline_presenter_rect(&nodes, "TooltipBubble");
            let target = inline_presenter_rect(&nodes, "Button");
            assert!(
                bubble.size.width > 0.0 && bubble.size.height > 0.0,
                "authoritative physical hover must reveal a measured bubble: {nodes:?}"
            );
            assert!(
                tooltip.size.width > 0.0 && tooltip.size.height > 0.0,
                "visible inline Tooltip must have its own content box: {tooltip:?}"
            );
            assert_ne!(
                tooltip.size, INLINE_PRESENTER_WINDOW,
                "ordinary parent, not a detached root"
            );
            assert!(
                target.origin.x + target.size.width <= tooltip.origin.x,
                "the producer is outside the measured subtree/ink region: {target:?}, {tooltip:?}"
            );
            assert!(
                rect_inside(bubble, tooltip),
                "bubble {bubble:?} must fit its ordinary parent {tooltip:?}"
            );
            let visible = h
                .find(openapp_platform::query::Query::label(
                    "An independently measured inline tooltip",
                ))
                .unique_ax()
                .expect("real visible bubble content");
            let painted = visible
                .bounds
                .expect("visible bubble has mapped window geometry");
            assert_eq!(
                painted.size, bubble.size,
                "the ordinary translation preserves the allocated bubble extent"
            );
            let tooltip_id = nodes
                .iter()
                .find(|(_, ty, _)| *ty == "TooltipOverlay")
                .expect("real presenter")
                .0;
            let tooltip_window = h
                .widget_bounds(tooltip_id)
                .expect("projected presenter bounds");
            assert!(
                rect_inside(painted, tooltip_window),
                "mapped bubble {painted:?} stays inside the ordinary parent {tooltip:?}"
            );
            assert!(
                inline_presenter_ink(&mut h, painted) > 0,
                "the bubble paints nonempty ink at its actual mapped bounds"
            );
            widths.push(tooltip.size.width);
            h.dispatch_event(&openapp_platform::UiEvent::MouseLeave);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert!(
                h.find(openapp_platform::query::Query::label(
                    "An independently measured inline tooltip"
                ))
                .into_ax()
                .is_empty(),
                "the same real presenter hides when authoritative hover leaves"
            );
        }
        assert!(
            (widths[0] - widths[1]).abs() <= 0.5,
            "tooltip cross extent must not come from its spacer sibling: {widths:?}"
        );
    });
}

// A generic hidden/revealed structural child whose natural extent changes
// through the ordinary declaration path. No presenter or target metadata.
struct ChangingIntrinsicLeaf(Signal<Size>);
impl openapp_widget::Renderable for ChangingIntrinsicLeaf {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ChangingIntrinsicLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ChangingIntrinsicLeaf"
    }
    fn layout_style_resolved(
        &self,
        _: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let size = self.0.get();
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(size.width))
            .with_height(openapp_widget::Dimension::Px(size.height))
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.0.get().into())
    }
}
struct RevealingNaturalChild {
    child: openapp_widget::ChildSlot<ChangingIntrinsicLeaf>,
    hidden: Signal<bool>,
}
impl openapp_widget::Renderable for RevealingNaturalChild {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RevealingNaturalChild {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "RevealingNaturalChild"
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.child.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.id());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.child.id()))
    }
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        Some(openapp_widget::AlignItems::Start)
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own: Size,
        solved: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let id = self.child.id().expect("realized child");
        let size = solved
            .iter()
            .find(|child| child.id == id)
            .expect("solved child")
            .size;
        Some(
            openapp_widget::StructuralPlacement::new(vec![
                openapp_widget::StructuralChildPlacement::new(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO,
                        size,
                    },
                )
                .with_hidden(self.hidden.get()),
            ])
            .with_own_size(own),
        )
    }
}
fn changing_intrinsic_fixture(
    size: Signal<Size>,
    hidden: Signal<bool>,
) -> HeadlessHarness<WidgetApp> {
    // No wider sibling inside the measured Column: its cross extent must be
    // the child's natural width, including the 24px and 17px controls.
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::row()
                .child(spacer_of(INSET))
                .child(column().child(RevealingNaturalChild {
                    child: openapp_widget::ChildSlot::deferred(ChangingIntrinsicLeaf(size)),
                    hidden,
                })),
        )
    })
    .theme(Signal::new(Theme::light()));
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
fn assert_current_intrinsic_frame(h: &HeadlessHarness<WidgetApp>, expected: Size) {
    let (_, child) = box_of(h, "ChangingIntrinsicLeaf").expect("real child committed");
    let (_, parent) = box_of(h, "RevealingNaturalChild").expect("real parent committed");
    assert_eq!(
        child.size, expected,
        "the first changed frame must use the current natural declaration"
    );
    assert_eq!(
        parent.size, expected,
        "the hugging parent's floor must use that same current extent"
    );
    assert_eq!(
        child.origin, parent.origin,
        "the fixture has zero child-local inset"
    );
}
#[test]
fn a_revealed_structural_child_uses_its_current_intrinsic_extent() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        for before in [
            Size::default(),
            Size {
                width: 24.0,
                height: 11.0,
            },
        ] {
            let size = Signal::new(before);
            let hidden = Signal::new(true);
            let mut h = changing_intrinsic_fixture(size.clone(), hidden.clone());
            let (id, _) = box_of(&h, "ChangingIntrinsicLeaf").expect("retained hidden child");
            assert!(h
                .app()
                .runtime(h.app().primary_window())
                .unwrap()
                .arena()
                .visibility(id)
                .eq(&openapp_widget::Visibility::HiddenSubtree));
            let next = Size {
                width: 73.0,
                height: 29.0,
            };
            size.set(next);
            hidden.set(false);
            h.tick(); // The SAME first reveal; no settling frame can conceal a lag.
            assert_current_intrinsic_frame(&h, next);
            assert!(!h
                .app()
                .runtime(h.app().primary_window())
                .unwrap()
                .arena()
                .visibility(id)
                .eq(&openapp_widget::Visibility::HiddenSubtree));
        }
    });
}
#[test]
fn a_visible_structural_child_refreshes_its_floor_on_growth_and_shrink() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let size = Signal::new(Size {
            width: 24.0,
            height: 11.0,
        });
        let mut h = changing_intrinsic_fixture(size.clone(), Signal::new(false));
        assert_current_intrinsic_frame(&h, size.peek());
        for next in [
            Size {
                width: 73.0,
                height: 29.0,
            },
            Size {
                width: 17.0,
                height: 7.0,
            },
        ] {
            size.set(next);
            h.tick();
            assert_current_intrinsic_frame(&h, next);
        }
    });
}
