use openapp_grid::engine::Selection2D;
use openapp_model::CellAddr;

#[test]
fn huge_finite_selection_yields_a_small_prefix_including_coordinate_edges() {
    let mut selection = Selection2D::default();
    selection.click(CellAddr::new(0, 0));
    selection.extend_to(CellAddr::new(u32::MAX, u32::MAX));
    assert_eq!(
        selection.iter_tsv().take(3).collect::<Vec<_>>(),
        vec![
            CellAddr::new(0, 0),
            CellAddr::new(0, 1),
            CellAddr::new(0, 2)
        ]
    );
    selection.click(CellAddr::new(u32::MAX - 1, u32::MAX - 1));
    selection.extend_to(CellAddr::new(u32::MAX, u32::MAX));
    assert_eq!(selection.iter_tsv().count(), 4);
}

#[test]
fn overlapping_rectangles_match_an_eager_row_major_union() {
    for offset in 0..8 {
        let mut selection = Selection2D::default();
        selection.click(CellAddr::new(2, 3));
        selection.extend_to(CellAddr::new(5, 7));
        selection.add_disjoint(CellAddr::new(offset, 1));
        selection.extend_to(CellAddr::new(offset + 3, 5));
        let mut expected = std::collections::BTreeSet::new();
        for r in selection.rects() {
            for row in r.r0..=r.r1.unwrap() {
                for col in r.c0..=r.c1.unwrap() {
                    expected.insert((row, col));
                }
            }
        }
        let actual: Vec<_> = selection.iter_tsv().map(|c| (c.row, c.col)).collect();
        assert_eq!(actual, expected.into_iter().collect::<Vec<_>>());
    }
    let mut selection = Selection2D::default();
    selection.select_all();
    assert_eq!(selection.iter_tsv().next(), None);
}
