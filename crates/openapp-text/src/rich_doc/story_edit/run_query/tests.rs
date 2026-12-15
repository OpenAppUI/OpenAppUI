//! Immutable addressed query and legacy-projection invariants.
use super::*;
use crate::{Affinity, CellCaret};
fn select(caret: DocAddress, anchor: Option<DocAddress>) -> DocSelection {
    DocSelection { caret, anchor }
}
fn body(m: &RichDocModel, byte: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Document {
        caret: DocCaret {
            block: 0,
            pos: BytePos(byte),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn region(m: &RichDocModel, r: regions::RegionId, index: usize, byte: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Region {
        region: r,
        paragraph: index,
        pos: BytePos(byte),
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn cell(m: &RichDocModel, row: u32, byte: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret {
            block: 1,
            row,
            col: 0,
            pos: BytePos(byte),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn seed() -> (RichDocModel, regions::RegionId) {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    let r = m
        .create_region(vec![regions::RegionParagraphContent {
            text: StyledString::with_text(
                "aéz",
                RichStyle {
                    bold: true,
                    ..RichStyle::plain()
                },
            ),
            ..Default::default()
        }])
        .unwrap();
    (m, r)
}
#[test]
fn exact_cross_story_and_non_boundary_query_refuses_without_publication() {
    let (m, r) = seed();
    let version = m.version();
    let at = region(&m, r, 0, 3);
    assert!(query(&m, select(at, Some(body(&m, 0)))).is_none());
    let mut bad = at;
    if let DocAddress::Region { pos, .. } = &mut bad {
        *pos = BytePos(2);
    }
    assert!(query(&m, select(bad, None)).is_none());
    assert_eq!(m.version(), version);
}
#[test]
fn reversed_region_range_votes_once_and_collapsed_typing_is_a_separate_read() {
    let (m, r) = seed();
    let a = region(&m, r, 0, 0);
    let b = region(&m, r, 0, 4);
    let forward = query(&m, select(b, Some(a))).unwrap();
    let backward = query(&m, select(a, Some(b))).unwrap();
    assert_eq!(forward, backward);
    assert_eq!(forward.styles().len(), 1);
    assert!(forward.styles()[0].bold);
    assert!(forward.insertion_style().is_none());
    let collapsed = query(&m, select(b, None)).unwrap();
    assert!(collapsed.styles().is_empty());
    assert!(collapsed.insertion_style().unwrap().bold);
    assert_eq!(collapsed.paragraphs().len(), 1);
}
#[test]
fn retired_source_is_refused_and_equal_text_in_body_never_substitutes_for_it() {
    let (mut m, r) = seed();
    let address = region(&m, r, 0, 0);
    assert!(m.remove_region(r));
    let version = m.version();
    assert!(query(&m, select(address, None)).is_none());
    assert_eq!(m.version(), version);
    assert_eq!(m.full_text(), "body");
}
#[test]
fn object_only_region_range_casts_no_vote_and_mixed_text_retains_its_run() {
    let (mut m, r) = seed();
    let at = region(&m, r, 0, 1);
    let (after, _) = m
        .insert_object_selection(select(at, None), std::rc::Rc::new(9_u32))
        .unwrap();
    let object = query(&m, select(after.caret, Some(at))).unwrap();
    assert!(object.styles().is_empty());
    let text = query(&m, select(after.caret, Some(region(&m, r, 0, 0)))).unwrap();
    assert_eq!(text.styles().len(), 1);
    assert!(text.styles()[0].bold);
}
#[test]
fn sparse_cell_query_stays_virtual_and_preserves_empty_legacy_votes() {
    let (mut m, _) = seed();
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        2,
        1,
    );
    assert!(m.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell {
            props: Default::default(),
            paras: vec![]
        }
    ));
    let version = m.version();
    let value = query(&m, select(cell(&m, 0, 0), None)).unwrap();
    assert!(value.styles().is_empty());
    assert!(value.insertion_style().is_some());
    assert_eq!(value.paragraphs(), &[ParagraphProps::default()]);
    assert!(m
        .block(1)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .paras
        .is_empty());
    assert_eq!(m.version(), version);
    assert!(m
        .cell_run_styles(1, CellAddr::new(0, 0), 0, usize::MAX)
        .is_empty());
    assert!(query(&m, select(cell(&m, 0, 0), Some(cell(&m, 1, 0)))).is_none());
}
#[test]
fn unbound_cell_query_keeps_raw_styles_and_legacy_reversed_empty_contract() {
    let (mut m, _) = seed();
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        1,
        1,
    );
    let raw = RichStyle {
        italic: true,
        font_size: Some(19.0),
        ..RichStyle::plain()
    };
    assert!(m.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("cell", raw.clone())
    ));
    assert_eq!(
        m.cell_run_styles(1, CellAddr::new(0, 0), 0, 4),
        vec![raw.clone()]
    );
    assert!(m.cell_run_styles(1, CellAddr::new(0, 0), 4, 0).is_empty());
    assert!(m
        .cell_run_styles(1, CellAddr::new(0, 0), 4, usize::MAX)
        .is_empty());
    assert_eq!(
        query(&m, select(cell(&m, 0, 4), Some(cell(&m, 0, 0))))
            .unwrap()
            .styles(),
        &[raw]
    );
}
#[test]
fn named_region_defaults_and_explicit_off_are_projected_without_rewriting_stored_runs() {
    let (mut m, r) = seed();
    let selected = select(region(&m, r, 0, 4), Some(region(&m, r, 0, 0)));
    let id = m
        .create_paragraph_style(DocParagraphStyle {
            tab_stops: Default::default(),
            name: "query defaults".into(),
            paragraph: ParagraphProps {
                font_size: Some(25.0),
                ..Default::default()
            },
            character: RichStyle {
                italic: true,
                ..RichStyle::plain()
            },
        })
        .unwrap();
    assert_eq!(m.bind_paragraph_style(selected, Some(&id)), Ok(true));
    let inherited = query(&m, selected).unwrap();
    assert!(inherited.styles()[0].italic);
    assert_eq!(
        super::super::formatting::map_character(&mut m, selected, &|raw| {
            let mut value = raw.clone();
            value.italic = false;
            value.direct.insert(crate::RunStyleField::Italic);
            value
        }),
        Some(true)
    );
    let sample = m.format_at(region(&m, r, 0, 0)).unwrap();
    let version = m.version();
    let value = query(&m, selected).unwrap();
    assert!(!value.styles()[0].italic);
    assert_eq!(value.paragraphs()[0].font_size, Some(25.0));
    assert_eq!(m.format_at(region(&m, r, 0, 0)).unwrap(), sample);
    assert_eq!(m.version(), version);
}
