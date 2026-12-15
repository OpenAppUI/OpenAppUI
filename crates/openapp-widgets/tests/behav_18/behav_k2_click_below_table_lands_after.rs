//! ══════════════════════════════════════════════════════════════════════════
//! Card K2 (G54) — a click clearly BELOW a table lands the DOCUMENT caret in
//! the block AFTER the table, never in the table's last-row cell.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Mirror of the CoWriterOA acceptance test `fw_click_below_a_table_lands_after_it`
//! (`tests/editing_bugsweep_shipgate.rs`, chip D). The fix is compound and this
//! file pins it band-aid-immune, at two altitudes:
//!
//!   • THE SEAM (`cell_addr_at_point_for_test`): `cell_addr_in_block` used to seed
//!     `hit_row = rows.len()-1` and clamp ANY overshoot below the grid into the
//!     last row. The bound now returns `None` for a point more than `EDGE_SLOP`
//!     below the grid's bottom content edge, while a point INSIDE the grid — the
//!     intra-row gaps and the bottom edge itself included — still resolves to a
//!     row (never a dead zone). Read directly so the contract is pinned without
//!     racing the pointer-routing (edge-drag arming, block-band attribution).
//!
//!   • THE OBSERVABLE (a real `MouseDown`): a click below the grid places the
//!     DOCUMENT caret in the following paragraph, begins NO cell edit, and the
//!     next keystroke lands there — NOT in the last cell, and NOT captured by the
//!     atomic-unit select branch (a table is `is_atomic()` too, but is never
//!     selected as one opaque unit). Continuous AND paged presentation arms.
//!
//! Every assertion reads the real document caret / real model text / the real
//! `editing_cell` SSOT, never an implementation echo.

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// `RichDocModel::new` seeds one paragraph (block 0); `insert_table_block`
/// splices the table (block 1) plus a trailing paragraph (block 2).
const TABLE_BLOCK: usize = 1;
const AFTER_TABLE: usize = 2;
const EDGE_SLOP: f32 = 4.0; // mirrors rich_doc_area.rs::EDGE_SLOP

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    paged: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .paged(paged),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn caret_block(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> usize {
    with_area(h, root, |a| a.probe().doc_caret().block)
}

fn editing_cell(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<CellAddr> {
    with_area(h, root, |a| a.editing_cell_for_test().peek())
}

fn para_text(model: &openapp_text::SharedRichDocModel, idx: usize) -> String {
    model.borrow().paragraph(idx).text().as_str().to_string()
}

/// Lift this owner's local cell through its actual committed root declaration.
fn cell_rect(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let local = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    let owner = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .bounds_for_test_support()
        .get(root)
        .expect("committed editor root");
    openapp_geo::space::Rect::new(
        owner.origin.x + local.origin.x,
        owner.origin.y + local.origin.y,
        local.size.width,
        local.size.height,
    )
}

/// The painted table's committed `(x_center, top, bottom)`.
/// The native click arms use the same numbers because this fixture mounts the
/// editor as the untransformed native root; there are no scrolled ancestors. Continuous reads
/// the cell-rect seam; paged reads the real per-fragment paint geometry (the
/// cell-rect seam is widget-local / not page-transformed, so it is wrong in the
/// paged arm — using it would sample empty page margin).
fn table_window(h: &HeadlessHarness<WidgetApp>, root: WidgetId, paged: bool) -> (f32, f32, f32) {
    if paged {
        let frags = with_area(h, root, |a| a.probe_paged_block_fragments(TABLE_BLOCK));
        assert_eq!(frags.len(), 1, "the 2x2 table fits one fragment on page 0");
        let f = &frags[0];
        let top = f.clip_top_window;
        let bottom = top + f.clip_height;
        // Land x inside the first column's painted band.
        let x = f.paint_origin.x + 20.0;
        (x, top, bottom)
    } else {
        let c00 = cell_rect(h, root, 0, 0);
        let c10 = cell_rect(h, root, 1, 0);
        let x = c10.origin.x + c10.size.width / 2.0;
        // K4: the grid's bottom EDGE (from which EDGE_SLOP is measured) is the
        // block's border-inclusive bottom — one TABLE_BORDER below the last
        // row's content bottom, not the content bottom itself.
        (
            x,
            c00.origin.y,
            c10.origin.y + c10.size.height + table_rule(),
        )
    }
}

// ── SEAM: cell_addr_in_block's below-grid bound ─────────────────────────────

/// The hit-test bound, read at its own seam. A point inside the grid resolves to
/// a cell (the bottom edge and the intra-row gap included); a point past the slop
/// below the grid returns `None`.
fn seam_bound(paged: bool) {
    let model = model_with_table(2, 2);
    let (h, root) = harness(model, paged);
    let (x, _top, bottom) = table_window(&h, root, paged);

    // Interior: the centre of the last cell resolves to (1, 0).
    let c10 = if paged {
        // In paged mode use the fragment-relative interior point.
        openapp_geo::space::Point::new(x, bottom - 8.0)
    } else {
        let r = cell_rect(&h, root, 1, 0);
        openapp_geo::space::Point::new(
            r.origin.x + r.size.width / 2.0,
            r.origin.y + r.size.height / 2.0,
        )
    };
    assert_eq!(
        with_area(&h, root, |a| a
            .cell_addr_at_point_for_test(TABLE_BLOCK, c10)),
        Some(CellAddr::new(1, 0)),
        "(paged={paged}) an interior point in the last row resolves to its cell"
    );

    // The grid's own bottom edge is not a dead zone — it still resolves to the
    // last row (zoom-robust: dy == 0 maps to the edge in any transform).
    assert!(
        with_area(&h, root, |a| a.cell_addr_at_point_for_test(
            TABLE_BLOCK,
            openapp_geo::space::Point::new(x, bottom)
        ))
        .is_some(),
        "(paged={paged}) a point exactly on the grid's bottom edge still resolves to a cell"
    );

    // Clearly below the grid → None (the caller falls through to the doc caret).
    for dy in [10.0f32, 40.0, 200.0] {
        assert_eq!(
            with_area(&h, root, |a| a
                .cell_addr_at_point_for_test(TABLE_BLOCK, openapp_geo::space::Point::new ( x,  bottom + dy ))),
            None,
            "(paged={paged}, dy={dy}) a point clearly below the grid returns None, not the last row"
        );
    }
}

#[test]
fn continuous_seam_bound() {
    seam_bound(false);
}

#[test]
fn paged_seam_bound() {
    seam_bound(true);
}

/// The intra-row gap is never a dead zone: a point strictly between two rows
/// still resolves to a cell (continuous only — the paged fragment probe does not
/// expose per-row bands, and this is a per-row-geometry property of the shared
/// `cell_addr_in_block` walk, presentation-independent).
#[test]
fn intra_row_gap_still_resolves_to_a_cell() {
    let model = model_with_table(2, 2);
    let (h, root) = harness(model, false);
    let r0 = cell_rect(&h, root, 0, 0);
    let r1 = cell_rect(&h, root, 1, 0);
    let gap_mid = (r0.origin.y + r0.size.height + r1.origin.y) / 2.0;
    assert!(
        gap_mid > r0.origin.y + r0.size.height && gap_mid < r1.origin.y,
        "sampled y is strictly inside the inter-row gap"
    );
    let x = r0.origin.x + r0.size.width / 2.0;
    assert!(
        with_area(&h, root, |a| a.cell_addr_at_point_for_test(
            TABLE_BLOCK,
            openapp_geo::space::Point::new(x, gap_mid)
        ))
        .is_some(),
        "a click in the intra-row gap still resolves to a cell (never a dead zone)"
    );
}

// ── OBSERVABLE: a real MouseDown below the grid ─────────────────────────────

/// Scan upward from just past the edge-slop for the window y where a below-grid
/// click still lands in the TABLE block (the residual block-gap band that the
/// pointer routing sends into `cell_addr_in_block`). `None` when the block after
/// the table already owns every below-grid pixel (the paged arm).
fn below_grid_in_table_band(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    x: f32,
    bottom: f32,
) -> Option<f32> {
    let mut y = bottom + EDGE_SLOP + 1.0;
    while y < bottom + 30.0 {
        let hit = with_area(h, root, |a| {
            a.view_hit_for_test(openapp_geo::space::Point::new(x, y))
        });
        if matches!(hit, Some((b, _)) if b == TABLE_BLOCK) {
            return Some(y);
        }
        y += 1.0;
    }
    None
}

fn lands_after(paged: bool) {
    let model = model_with_table(2, 2);
    let (mut h, root) = harness(model.clone(), paged);
    assert_eq!(
        with_area(&h, root, |a| a.presentation_is_paged_for_test()),
        paged,
        "presentation arm set as requested"
    );
    let (x, _top, bottom) = table_window(&h, root, paged);

    // The load-bearing rung: a below-grid click that the routing hands to the
    // table's cell hit-test. At HEAD it clamps into the last cell (a cell edit
    // begins, the caret never reaches the paragraph); the bound makes it fall
    // through to the document caret. Present in the continuous arm.
    if let Some(y) = below_grid_in_table_band(&h, root, x, bottom) {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            editing_cell(&h, root),
            None,
            "(paged={paged}) a click in the below-grid band begins NO cell edit"
        );
        assert_eq!(
            caret_block(&h, root),
            AFTER_TABLE,
            "(paged={paged}) a click in the below-grid band lands the caret after the table"
        );
        let before = para_text(&model, AFTER_TABLE);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = para_text(&model, AFTER_TABLE);
        assert_eq!(
            after.len(),
            before.len() + 1,
            "(paged={paged}) the keystroke landed in the paragraph after the table \
             (not the last cell, not a table-unit replace): before={before:?} after={after:?}"
        );
        assert!(
            after.contains('x'),
            "(paged={paged}) the typed 'x' is in the after-paragraph"
        );
    }

    // Parity with the consumer ladder: clearly-below clicks land after the table.
    for dy in [20.0f32, 40.0, 200.0] {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x, bottom + dy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            editing_cell(&h, root),
            None,
            "(paged={paged}, dy={dy}) a click clearly below the table begins NO cell edit"
        );
        assert_eq!(
            caret_block(&h, root),
            AFTER_TABLE,
            "(paged={paged}, dy={dy}) a click clearly below the table lands the caret after it"
        );
    }
}

#[test]
fn continuous_click_below_table_lands_after() {
    lands_after(false);
}

#[test]
fn paged_click_below_table_lands_after() {
    lands_after(true);
}

/// Guard: the bound did NOT break normal cell entry — a click in a cell's
/// interior still begins a TEXT-mode cell edit.
fn interior_cell_click_still_edits(paged: bool) {
    let model = model_with_table(2, 2);
    let (mut h, root) = harness(model, paged);
    let (_x, _top, _bottom) = table_window(&h, root, paged);
    let r = cell_rect(&h, root, 0, 0);
    // Continuous cell rects are window-accurate; in paged mode fall back to the
    // fragment-relative interior (top-left cell, a little in from the corner).
    let pos = if paged {
        let frags = with_area(&h, root, |a| a.probe_paged_block_fragments(TABLE_BLOCK));
        let f = &frags[0];
        openapp_geo::space::Point::new(f.paint_origin.x + 20.0, f.clip_top_window + 8.0)
    } else {
        openapp_geo::space::Point::new(
            r.origin.x + r.size.width / 2.0,
            r.origin.y + r.size.height / 2.0,
        )
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = pos;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        editing_cell(&h, root).is_some(),
        "(paged={paged}) an interior cell click still begins a cell edit"
    );
}

#[test]
fn continuous_interior_cell_click_still_edits() {
    interior_cell_click_still_edits(false);
}

#[test]
fn paged_interior_cell_click_still_edits() {
    interior_cell_click_still_edits(true);
}
