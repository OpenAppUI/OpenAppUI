//! Real value/storage/anchor/story controls for the metadata-only dependency.
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    Affinity, AnchorGravity, BytePos, CellCaret, DocCaret, DocCellBorder, DocCellBorders,
    DocCellProps, DocCellVerticalAlign, DocSelection, DocTextEdit, ResolvedDocAddress,
    RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
fn seed() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_table(2, 2);
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("aé🙂z", RichStyle::plain())
    ));
    m.push_paragraph("receiving", RichStyle::plain());
    m
}
fn authored() -> DocCellProps {
    DocCellProps::default()
        .with_fill(Some(Color::rgb(7, 90, 180)))
        .with_vertical_align(DocCellVerticalAlign::Bottom)
        .with_borders(
            DocCellBorders::default()
                .with_top(DocCellBorder::Solid {
                    color: Color::rgb(220, 0, 0),
                    width: 40.0,
                })
                .with_right(DocCellBorder::None)
                .with_bottom(DocCellBorder::Inherit)
                .with_left(DocCellBorder::Solid {
                    color: Color::rgb(0, 130, 20),
                    width: 3.0,
                }),
        )
}
fn props(m: &RichDocModel, row: u32, col: u32) -> DocCellProps {
    m.block(0)
        .as_table()
        .unwrap()
        .cell_or_default(row, col)
        .props
}
fn cell(m: &RichDocModel, byte: usize) -> openapp_text::DocAddress {
    m.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret::new(0, 0, 0, BytePos(byte)),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
#[test]
fn cell_properties_normalize_once_and_noops_invalid_targets_and_empty_defaults_are_version_silent()
{
    let mut m = seed();
    let addr = CellAddr::new(0, 0);
    let before = m.version();
    let sibling = m.block(1).version();
    assert_eq!(props(&m, 0, 0), DocCellProps::default());
    assert!(m.set_table_cell_props(0, addr, DocCellProps::default()));
    assert_eq!(m.version(), before);
    assert!(m
        .block(0)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(1, 1))
        .is_none());
    assert!(m.set_table_cell_props(0, CellAddr::new(1, 1), DocCellProps::default()));
    assert!(m
        .block(0)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(1, 1))
        .is_none());
    assert!(m.set_table_cell_props(0, addr, authored()));
    assert!(m.version() > before);
    let p = props(&m, 0, 0);
    assert_eq!(p.fill, Some(Color::rgb(7, 90, 180)));
    assert_eq!(p.vertical_align, DocCellVerticalAlign::Bottom);
    assert_eq!(
        p.borders.top,
        DocCellBorder::Solid {
            color: Color::rgb(220, 0, 0),
            width: 32.0
        }
    );
    assert_eq!(p.borders.right, DocCellBorder::None);
    let table = m.block(0).as_table().unwrap();
    assert_eq!(table.row_version(0), table.version());
    assert_eq!(table.col_version(0), table.version());
    assert_eq!(m.block(1).version(), sibling);
    let version = m.version();
    assert!(m.set_table_cell_props(0, addr, authored()));
    for block in [1, 2, usize::MAX] {
        assert!(!m.set_table_cell_props(block, addr, authored()));
    }
    for addr in [CellAddr::new(2, 0), CellAddr::new(0, u32::MAX)] {
        assert!(!m.set_table_cell_props(0, addr, authored()));
    }
    assert_eq!(m.version(), version);
    assert_eq!(m.block(1).version(), sibling);
    for width in [0.0, -0.0, -9.0] {
        let p = DocCellProps::default().with_borders(DocCellBorders::default().with_left(
            DocCellBorder::Solid {
                color: Color::rgb(1, 2, 3),
                width,
            },
        ));
        assert_eq!(p.normalized().unwrap().borders.left, DocCellBorder::None);
    }
}
#[test]
fn property_only_commands_preserve_text_anchors_and_invalid_raw_import_refuses_before_anchor_splices(
) {
    let mut m = seed();
    let at = cell(&m, 3);
    let anchor = m.create_anchor(at, AnchorGravity::After).unwrap();
    let saved = m.anchor(anchor);
    assert!(m.set_table_cell_props(0, CellAddr::new(0, 0), authored()));
    assert_eq!(m.anchor(anchor), saved);
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "aé🙂z"
    );
    let before = m.version();
    let expected = props(&m, 0, 0);
    for width in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut invalid = authored();
        invalid.borders.bottom = DocCellBorder::Solid {
            color: Color::rgb(0, 0, 0),
            width,
        };
        assert!(invalid.normalized().is_none());
        assert!(!m.set_table_cell_props(0, CellAddr::new(0, 0), invalid));
        let mut replacement =
            StyledParagraphCell::with_text("replacement content", RichStyle::plain());
        replacement.props = invalid;
        assert!(!m.set_table_cell(0, CellAddr::new(0, 0), replacement));
        assert_eq!(m.version(), before);
        assert_eq!(m.anchor(anchor), saved);
        assert_eq!(props(&m, 0, 0), expected);
        assert_eq!(
            m.block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "aé🙂z"
        );
    }
    let mut imported = StyledParagraphCell::with_text("new raw cell", RichStyle::plain());
    imported.props = authored();
    assert!(m.set_table_cell(0, CellAddr::new(1, 1), imported));
    assert_eq!(props(&m, 1, 1), expected);
}
#[test]
fn text_paste_split_merge_and_clear_preserve_receiving_outer_properties_and_empty_styled_cells() {
    let mut m = seed();
    assert!(m.set_table_cell_props(0, CellAddr::new(0, 0), authored()));
    let expected = props(&m, 0, 0);
    let at = DocSelection::new(cell(&m, 3));
    let split = m.edit_text(at, DocTextEdit::Split).unwrap();
    assert_eq!(props(&m, 0, 0), expected);
    m.edit_text(split, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(props(&m, 0, 0), expected);
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "aé🙂z"
    );
    let clip = m.slice_in_range(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        DocCaret {
            block: 1,
            pos: BytePos(4),
        },
    );
    let at = DocSelection::new(cell(&m, 0));
    m.paste_selection(at, &clip).unwrap();
    assert_eq!(props(&m, 0, 0), expected);
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "receaé🙂z"
    );
    assert_eq!(m.block_flat_text(1), "receiving");
    let len = m
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .flat_len();
    let all = DocSelection::new(cell(&m, len)).with_anchor(Some(cell(&m, 0)));
    m.edit_text(all, DocTextEdit::Insert("")).unwrap();
    let stored = m
        .block(0)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(0, 0))
        .unwrap();
    assert_eq!(stored.flat_text(), "");
    assert_eq!(stored.props, expected);
}
#[test]
fn snapshots_structure_and_whole_table_clipboard_keep_properties_and_original_row_policy_without_aliasing(
) {
    let mut m = seed();
    assert!(m.set_table_cell_props(0, CellAddr::new(0, 0), authored()));
    assert!(m.set_table_row_can_split(0, 0, false));
    let expected = props(&m, 0, 0);
    let snapshot = m.clone();
    let row = m.block(0).as_table().unwrap().row_id(0);
    let col = m.block(0).as_table().unwrap().col_id(0);
    assert!(m.insert_row(0, 0));
    assert!(m.insert_col(0, 0));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_id(1), row);
    assert_eq!(t.col_id(1), col);
    assert_eq!(t.cell_or_default(1, 1).props, expected);
    assert!(!t.row_can_split(1));
    m.restore(&snapshot);
    assert_eq!(props(&m, 0, 0), expected);
    let clip = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
    );
    assert!(clip.has_atomic_blocks());
    m.insert_slice(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        &clip,
    );
    let indices: Vec<_> = (0..m.block_count())
        .filter(|&i| m.block(i).as_table().is_some())
        .collect();
    assert_eq!(indices.len(), 2);
    let copied = indices[1];
    let original = m.block(0).as_table().unwrap();
    let copy = m.block(copied).as_table().unwrap();
    assert_ne!(copy.id(), original.id());
    assert_ne!(copy.row_id(0), row);
    assert_ne!(copy.col_id(0), col);
    assert_eq!(copy.cell_or_default(0, 0).props, expected);
    assert!(!copy.row_can_split(0));
    assert!(m.set_table_cell_props(copied, CellAddr::new(0, 0), DocCellProps::default()));
    assert_eq!(props(&m, 0, 0), expected);
    assert_eq!(
        snapshot
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .props,
        expected
    );
}
#[test]
fn managed_property_writes_use_the_existing_revision_and_same_normalized_value_stays_silent() {
    let m = SharedRichDocModel::new(seed());
    let before = m.revision();
    {
        let mut edit = m.borrow_mut();
        assert!(edit.set_table_cell_props(0, CellAddr::new(0, 0), authored()));
    }
    let changed = m.revision();
    assert!(changed > before);
    {
        let mut edit = m.borrow_mut();
        assert!(edit.set_table_cell_props(0, CellAddr::new(0, 0), authored()));
        assert!(!edit.set_table_cell_props(1, CellAddr::new(0, 0), authored()));
    }
    assert_eq!(m.revision(), changed);
    assert_eq!(
        props(&m.borrow_untracked(), 0, 0),
        authored().normalized().unwrap()
    );
}
