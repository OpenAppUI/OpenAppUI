//! Independent test oracle over original native cell lines and physical receipts.
use openapp_text::{BlockLayout, BlockLayoutKind, BlockSlice};
use std::collections::{BTreeMap, BTreeSet};
const EPS: f32 = 0.05;

pub fn assert_table_coverage<'a>(
    entry: &BlockLayout,
    slices: impl IntoIterator<Item = &'a BlockSlice>,
    context: &str,
) {
    if let Err(error) = check_table_coverage(entry, slices) {
        panic!("{context}: {error}");
    }
}
fn check_table_coverage<'a>(
    entry: &BlockLayout,
    slices: impl IntoIterator<Item = &'a BlockSlice>,
) -> Result<(), String> {
    macro_rules! require {($condition:expr,$($message:tt)+)=>{{let requirement_met=$condition;if !requirement_met{return Err(format!($($message)+));}}};}
    let BlockLayoutKind::Table(rows) = &entry.kind else {
        return Err("table oracle received a non-table".into());
    };
    let slices: Vec<_> = slices.into_iter().collect();
    require!(!slices.is_empty(), "original table {:?} vanished", entry.id);
    if rows.is_empty() {
        require!(
            slices.len() == 1
                && slices[0].block == entry.id
                && slices[0].table_rows == Some(0..0)
                && (slices[0].first_line, slices[0].line_count) == (0, 0)
                && slices[0].repeated_table_rows.is_none()
                && slices[0].table_pieces.as_ref().is_none_or(Vec::is_empty),
            "empty original table membership"
        );
        require!(
            (slices[0].height - entry.height).abs() < EPS,
            "empty original table height"
        );
        return Ok(());
    }
    // The grid-line stride this table was laid out with: its first row sits one
    // rule below the block top (hunt U5-19 — the width is an index input).
    let rule = rows[0].top;
    let mut expected = BTreeMap::new();
    for (row, source) in rows.iter().enumerate() {
        for (column, cell) in source.cells.iter().enumerate() {
            if cell.is_covered() {
                continue;
            }
            for (paragraph, original) in cell.paras.iter().enumerate() {
                expected.insert(
                    (row, column, paragraph),
                    (0..original.shaped.line_count()).collect::<Vec<_>>(),
                );
            }
        }
    }
    let mut actual: BTreeMap<_, Vec<usize>> = expected
        .keys()
        .copied()
        .map(|key| (key, Vec::new()))
        .collect();
    let mut row_events: Vec<Vec<(bool, bool)>> = vec![Vec::new(); rows.len()];
    let mut order = Vec::new();
    for slice in slices {
        require!(slice.block == entry.id, "foreign block in table receipt");
        require!(
            (slice.first_line, slice.line_count) == (0, 0),
            "table used paragraph line indices"
        );
        require!(
            slice.height.is_finite() && slice.height >= 0.0,
            "invalid table fragment height"
        );
        let range = slice
            .table_rows
            .as_ref()
            .ok_or("table lost original row membership")?;
        require!(
            range.start < range.end && range.end <= rows.len(),
            "invalid original row range {range:?}"
        );
        let mut cursor = rule;
        if let Some(prefix) = &slice.repeated_table_rows {
            require!(
                prefix.start == 0 && prefix.start < prefix.end && prefix.end <= range.start,
                "repeated prefix overlaps original body rows"
            );
            for row in &rows[prefix.clone()] {
                cursor += row.height + rule;
            }
        }
        if let Some(pieces) = &slice.table_pieces {
            require!(!pieces.is_empty(), "empty native table-piece receipt");
            let membership: BTreeSet<_> = pieces.iter().map(|piece| piece.row).collect();
            require!(
                membership == range.clone().collect::<BTreeSet<_>>()
                    && membership.len() == pieces.len(),
                "native row pieces differ from original fragment membership"
            );
            for piece in pieces {
                let row = rows.get(piece.row).ok_or("foreign original row")?;
                require!(
                    piece.height.is_finite() && piece.height >= 0.0 && piece.top.is_finite(),
                    "invalid native row geometry"
                );
                require!(
                    (piece.top - cursor).abs() < EPS,
                    "native row top differs from actual border/prefix cursor"
                );
                cursor += piece.height + rule;
                order.push(piece.row);
                row_events[piece.row].push((piece.first, piece.last));
                let mut physical_cells = BTreeSet::new();
                for cell in &piece.cells {
                    let address = (cell.cell.row as usize, cell.cell.col as usize);
                    require!(
                        physical_cells.insert(address),
                        "duplicate original cell in one row piece"
                    );
                    let original = rows
                        .get(address.0)
                        .and_then(|row| row.cells.get(address.1))
                        .ok_or("foreign original cell")?;
                    require!(
                        !original.is_covered(),
                        "covered original acquired a second story"
                    );
                    if let Some(band) = cell.band {
                        require!(
                            band.top.is_finite() && band.height.is_finite() && band.height >= 0.0,
                            "invalid native merged band"
                        );
                    }
                    for window in &cell.paragraphs {
                        let native = original
                            .paras
                            .get(window.paragraph)
                            .ok_or("foreign original paragraph")?;
                        let end = window
                            .first_line
                            .checked_add(window.line_count)
                            .ok_or("native line range overflow")?;
                        require!(
                            end <= native.shaped.line_count() && window.destination_y.is_finite(),
                            "native window exceeds original paragraph"
                        );
                        let key = (address.0, address.1, window.paragraph);
                        actual
                            .get_mut(&key)
                            .ok_or("unknown original paragraph key")?
                            .extend(window.first_line..end);
                    }
                }
                // A disabled row-splitting policy cannot be reinterpreted as
                // permission to emit several physical pieces of that row.
                if !row.can_split {
                    require!(
                        piece.first && piece.last,
                        "non-splittable original row was fragmented"
                    );
                }
            }
        } else {
            for row_index in range.clone() {
                let row = &rows[row_index];
                order.push(row_index);
                row_events[row_index].push((true, true));
                cursor += row.height + rule;
                for (column, cell) in row.cells.iter().enumerate() {
                    if cell.is_covered() {
                        continue;
                    }
                    for (paragraph, native) in cell.paras.iter().enumerate() {
                        actual
                            .get_mut(&(row_index, column, paragraph))
                            .ok_or("unknown whole-row paragraph")?
                            .extend(0..native.shaped.line_count());
                    }
                }
            }
        }
        require!(
            (cursor - slice.height).abs() < EPS,
            "native fragment height differs from actual row/prefix borders"
        );
    }
    require!(
        order.first() == Some(&0) && order.last() == Some(&(rows.len() - 1)),
        "original table endpoints vanished"
    );
    require!(
        order
            .windows(2)
            .all(|pair| pair[1] == pair[0] || pair[1] == pair[0] + 1),
        "original table row order has a gap or regression"
    );
    for (row, events) in row_events.iter().enumerate() {
        require!(!events.is_empty(), "original row {row} vanished");
        for (index, (first, last)) in events.iter().copied().enumerate() {
            require!(
                first == (index == 0),
                "original row {row} first-piece flags overlap or are missing"
            );
            require!(
                last == (index + 1 == events.len()),
                "original row {row} last-piece flags overlap or are missing"
            );
        }
        require!(
            rows[row].can_split || events.len() == 1,
            "non-splittable original row repeated"
        );
    }
    require!(
        actual == expected,
        "native line coverage has a missing, duplicated, reordered or foreign original line"
    );
    Ok(())
}

#[cfg(all(test, feature = "skia"))]
mod controls {
    use super::*;
    fn fixture() -> (BlockLayout, Vec<BlockSlice>) {
        let mut model = openapp_text::RichDocModel::new();
        let table = model.push_table(2, 2);
        for row in 0..2 {
            for column in 0..2 {
                assert!(model.set_table_cell(
                    0,
                    openapp_model::CellAddr::new(row, column),
                    openapp_text::StyledParagraphCell::with_text_and_breaks(
                        "original first\noriginal second",
                        openapp_text::RichStyle::plain(),
                        openapp_text::DocStoredParagraphBreaks::Preserve
                    )
                ));
            }
        }
        let setup = (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(320.0)
            .with_page_height(40.0)
            .with_margin_top(0.0)
            .with_margin_bottom(0.0)
            .with_margin_left(0.0)
            .with_margin_right(0.0)
            .with_column_count(1)
            .with_column_gap(0.0);
        assert!(model.set_page_setup(setup.clone()));
        let mut index = openapp_text::DocLayoutIndex::new();
        let mut pages = openapp_text::DocPageLayout::new();
        index
            .prepare_pages(
                &model,
                &openapp_text::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                &mut pages,
                setup.clone(),
                None,
                None,
            )
            .unwrap();
        let entry = index
            .entries()
            .iter()
            .find(|entry| entry.id == table)
            .unwrap()
            .clone();
        let slices = pages
            .pages()
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| slice.block == table)
            .cloned()
            .collect::<Vec<_>>();
        check_table_coverage(&entry, slices.iter())
            .expect("original native fixture must pass before any corruption");
        assert!(
            slices
                .iter()
                .flat_map(|slice| slice.table_pieces.iter().flatten())
                .any(|piece| !piece.first || !piece.last),
            "non-vacuity: real native original row fragments"
        );
        (entry, slices)
    }
    #[test]
    fn original_native_cell_line_coverage_rejects_omission_and_duplication() {
        let (entry, original) = fixture();
        for duplicate in [false, true] {
            let mut damaged = original.clone();
            let cell = damaged
                .iter_mut()
                .flat_map(|slice| slice.table_pieces.iter_mut().flatten())
                .flat_map(|piece| &mut piece.cells)
                .find(|cell| cell.paragraphs.iter().any(|window| window.line_count > 0))
                .unwrap();
            let index = cell
                .paragraphs
                .iter()
                .position(|window| window.line_count > 0)
                .unwrap();
            if duplicate {
                cell.paragraphs.push(cell.paragraphs[index].clone());
            } else {
                cell.paragraphs[index].line_count -= 1;
            }
            let error = check_table_coverage(&entry, damaged.iter()).unwrap_err();
            assert!(
                error.contains("native line coverage"),
                "intended line-coverage failure, not fixture setup: {error}"
            );
        }
    }
    #[test]
    fn original_native_row_geometry_identity_and_split_policy_have_independent_controls() {
        let (entry, original) = fixture();
        let mut damaged = original.clone();
        damaged
            .iter_mut()
            .flat_map(|s| s.table_pieces.iter_mut().flatten())
            .next()
            .unwrap()
            .top += 10.0;
        assert!(check_table_coverage(&entry, damaged.iter())
            .unwrap_err()
            .contains("native row top"));
        let mut damaged = original.clone();
        damaged
            .iter_mut()
            .flat_map(|s| s.table_pieces.iter_mut().flatten())
            .flat_map(|p| &mut p.cells)
            .next()
            .unwrap()
            .cell
            .col = u32::MAX;
        assert!(check_table_coverage(&entry, damaged.iter())
            .unwrap_err()
            .contains("foreign original cell"));
        let mut damaged = original.clone();
        damaged
            .iter_mut()
            .flat_map(|s| s.table_pieces.iter_mut().flatten())
            .next()
            .unwrap()
            .first = false;
        assert!(check_table_coverage(&entry, damaged.iter())
            .unwrap_err()
            .contains("first-piece"));
        let mut damaged = original.clone();
        damaged[0].repeated_table_rows = Some(0..2);
        assert!(check_table_coverage(&entry, damaged.iter())
            .unwrap_err()
            .contains("repeated prefix"));
        let mut unsplittable = entry.clone();
        let row = original
            .iter()
            .flat_map(|s| s.table_pieces.iter().flatten())
            .find(|p| !p.first || !p.last)
            .unwrap()
            .row;
        let BlockLayoutKind::Table(rows) = &mut unsplittable.kind else {
            unreachable!()
        };
        rows[row].can_split = false;
        assert!(check_table_coverage(&unsplittable, original.iter())
            .unwrap_err()
            .contains("non-splittable"));
    }
}
