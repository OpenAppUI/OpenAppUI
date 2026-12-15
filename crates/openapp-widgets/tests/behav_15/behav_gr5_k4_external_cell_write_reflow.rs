//! ══════════════════════════════════════════════════════════════════════════
//! K4 — THE LAUNCH-BUG PIN: an EXTERNAL model-backed cell write reflows the RDA.
//! Widget-tier e2e behavioral witness, RED-first.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The consumer's AI-tool bridge writes table cells straight through the model
//! (NOT via widget keystrokes). Before K4 the only external write path was
//! `DocTable::grid().set_cell` — a version-SILENT interior-mutable write. The
//! doc-tier layout cache is keyed on `(BlockId, version)`, so the RDA reused
//! the STALE laid-out rows and the new cell content NEVER repainted: the
//! externally-edited cell showed nothing.
//!
//! K4 routes that write through `RichDocModel::set_table_cell`, which bumps the
//! table block's version — invalidating exactly that table in the version-keyed
//! cache — so the RDA re-lays-out the cell on the next sync.
//!
//! ── The contract this witness PINS (band-aid-immune, observes LAYOUT) ─────────
//! Seed a 1×1 table (one empty single-paragraph cell). Read the laid-out cell
//! rect height. Then, from OUTSIDE the widget, `set_table_cell` a FOUR-paragraph
//! cell into it. The RDA's laid-out cell rect must grow to reflect the taller,
//! reflowed content — the observable proof the version-keyed cache re-ran
//! `layout_table` for the externally-written cell.
//!
//! Reading the cell rect through `table_cell_rect_for_test` drives the same
//! `sync_layout` → version-keyed relayout the paint fold rides, so a stale rect
//! IS a stale paint. This observes real reflow, not a `version-changed` proxy:
//! the ONLY way the height can grow is a genuine relayout of the new content.
//!
//! ── Why RED before K4 ────────────────────────────────────────────────────────
//! `set_table_cell` does not exist at the pre-K4 tree, so this file cannot
//! COMPILE — RED for the right reason. AP#18 revert-replay then proves it is
//! the LAUNCH-BUG pin, not a compile artifact: with `set_table_cell` present but
//! its `touch`/version-bump reverted (write-only, i.e. the old `grid().set_cell`
//! behavior), the block version stays flat, the cache reuses the stale one-line
//! rows, and the height does NOT grow — the arm goes RED. Verified at land.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, or invert these assertions.
//!
//! macOS-gated: the drive needs the real text-layout + headless windowing stack
//! (the sibling behavioral modules gate identically).
//! ══════════════════════════════════════════════════════════════════════════

use openapp_widget::Styled as _;

use openapp_geo::{Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{
    CellParagraph, DocCaret, RichDocModel, RichStyle, StyledParagraphCell, StyledString,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// The table block index (`new` seeds para0; `insert_table_block` splices the
/// table at block 1 plus a trailing paragraph at block 2).
const TABLE_BLOCK: usize = 1;

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        WidgetApp::root(area)
    });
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

/// The laid-out height of table cell `(row, col)` — the SSOT the paint fold
/// shares (`table_cell_rect_for_test` drives `sync_layout`).
fn cell_height(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> f32 {
    with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("cell rect published")
    .size
    .height
}

/// A four-paragraph cell — reliably taller (four stacked lines) than the
/// one-empty-paragraph seed, whatever the exact font metrics.
fn four_paragraph_cell() -> StyledParagraphCell {
    let para = |t: &str| {
        CellParagraph::default()
            .with_props(openapp_text::ParagraphProps::default())
            .with_text(StyledString::with_text(t, RichStyle::plain()))
            .unwrap()
    };
    StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(vec![
            para("line one"),
            para("line two"),
            para("line three"),
            para("line four"),
        ])
}

#[test]
fn external_set_table_cell_reflows_the_rendered_cell() {
    let model = model_with_table(1, 1);
    let (h, root) = harness(model.clone());
    let addr = CellAddr::new(0, 0);

    let h0 = cell_height(&h, root, 0, 0);
    assert!(
        h0 > 0.0,
        "precondition: the empty cell has a laid-out height"
    );

    // The consumer's AI-tool path: write straight through the MODEL, not via
    // widget keystrokes.
    let wrote = model
        .borrow_mut()
        .set_table_cell(TABLE_BLOCK, addr, four_paragraph_cell());
    assert!(wrote, "the external write landed");

    let h1 = cell_height(&h, root, 0, 0);
    assert!(
        h1 > h0 * 1.5,
        "LAUNCH BUG: after an external set_table_cell the RDA must re-lay-out \
         the taller four-paragraph content (h0={h0}, h1={h1}); at the pre-fix \
         tree the version-silent grid write left the cache reusing the stale \
         one-line rows"
    );

    // Co-assertion: the model content is what we wrote (sanity — true on both
    // paths; the DISTINGUISHING pin is the reflowed height above).
    let stored = model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .flat_text();
    assert_eq!(stored, "line one\nline two\nline three\nline four");
}
