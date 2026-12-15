//! Selection bands over the existing native tab/source row partition.
use super::*;

impl LaidOutParagraph {
    /// Native tab rows share one caret band across fonts and allocations.
    /// Keep the original native x and source row, including a hard newline's
    /// preceding row and an upstream caret's preceding source character.
    pub(super) fn native_tab_caret_band(&self, source: usize, rect: Rect) -> Rect {
        if self.has_native_tabs() && rect != Rect::default() {
            if let Some(index) = self.row_of_byte(source) {
                let row = &self.rows()[index];
                return Rect::new(rect.origin.x, row.top, rect.size.width, row.height);
            }
        }
        self.clamp_to_row(rect)
    }

    pub(super) fn native_tab_selection_bands(
        &self,
        selected: core::ops::Range<usize>,
        rects: Vec<Rect>,
    ) -> Vec<Rect> {
        let rows = self.rows();
        let selected_row =
            |row: &Row| row.range.start < selected.end && selected.start < row.range.end;
        let mut bands = Vec::with_capacity(rects.len());
        for rect in rects {
            let Some(index) = self.row_at_y(rect.origin.y + rect.size.height * 0.5) else {
                continue;
            };
            let row = &rows[index];
            if selected_row(row) {
                // Selection spans the row band even when the native tab's
                // allocation is shorter than its neighboring font boxes.
                // Character boxes, carets and object placements stay native.
                bands.push((
                    index,
                    Rect::new(rect.origin.x, row.top, rect.size.width, row.height),
                ));
            }
        }
        for (index, row) in rows.iter().enumerate() {
            if selected_row(row) && row.ink.is_none() && !bands.iter().any(|(i, _)| *i == index) {
                // A selected empty hard line still has its own zero-width band.
                bands.push((index, Rect::new(row.left, row.top, 0.0, row.height)));
            }
        }
        bands.sort_by(|(a, ra), (b, rb)| a.cmp(b).then(ra.origin.x.total_cmp(&rb.origin.x)));
        let mut joined: Vec<(usize, Rect)> = Vec::with_capacity(bands.len());
        for (index, rect) in bands {
            if let Some((previous_row, previous)) = joined.last_mut() {
                let edge = previous.origin.x + previous.size.width;
                // SAME_STOP is the existing native caret coincidence bound.
                // Real disjoint bidi intervals and different rows never join.
                if *previous_row == index && rect.origin.x <= edge + SAME_STOP {
                    previous.size.width =
                        edge.max(rect.origin.x + rect.size.width) - previous.origin.x;
                    continue;
                }
            }
            joined.push((index, rect));
        }
        joined.into_iter().map(|(_, rect)| rect).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutDirection, ParagraphOptions, TextLayoutEngine, TextStyle};

    fn base(rtl: bool) -> TextStyle {
        TextStyle {
            font_family: "Menlo".into(),
            direction: if rtl {
                LayoutDirection::Rtl
            } else {
                LayoutDirection::Ltr
            },
            ..TextStyle::plain(13.0, Color::rgb(0, 0, 0))
        }
    }
    fn shape(text: &str, width: f32, first: f32, rtl: bool) -> LaidOutParagraph {
        TextLayoutEngine::new().layout_with_paragraph_options(
            text,
            &base(rtl),
            width,
            ParagraphOptions {
                tab_width: Some(40.0),
                first_line: first,
                ..Default::default()
            },
            if rtl {
                crate::LayoutDirection::Rtl
            } else {
                crate::LayoutDirection::Ltr
            },
        )
    }

    // SEAM-TEST-TAXONOMY: cell=TEXT×NativeTabRow; kind=regression; mechanism=the actual emitted slot row owns the original tab byte, even when text follows it
    #[test]
    fn wrapped_native_tab_bytes_belong_to_their_actual_slot_rows() {
        let mut wrapped_tabs = 0;
        for rtl in [false, true] {
            for first in [-18.0, 0.0, 18.0] {
                for text in ["aaaaaa\tZ", "aa\tbb\tאבג cc\tZ", "😀\tbb cc\tZ"] {
                    for width in [60.0, 100.0, 133.6, 149.2] {
                        let p = shape(text, width, first, rtl);
                        let projection = p.source_projection.as_ref().expect("native tab owner");
                        let native = p.native().unwrap();
                        let slots = native.placeholder_slots().unwrap();
                        for (ordinal, source, _, role) in projection.source.slots() {
                            if role != crate::source_projection::SlotRole::TabGap {
                                continue;
                            }
                            let Some(placed) = slots[ordinal.0].geometry else {
                                continue;
                            };
                            wrapped_tabs += usize::from(placed.row > 0);
                            assert_eq!(
                                p.row_of_byte(source.0),
                                Some(placed.row),
                                "rtl={rtl} first={first} width={width} {text:?} tab {}",
                                source.0
                            );
                            assert!(p.line_range(placed.row).contains(&source.0));
                        }
                        let mut end = 0;
                        for row in p.rows() {
                            assert_eq!(row.range.start, end);
                            assert!(text.is_char_boundary(row.range.end));
                            end = row.range.end;
                        }
                        assert_eq!(end, text.len());
                    }
                }
            }
        }
        assert!(
            wrapped_tabs > 0,
            "must exercise actual wrapped native tab allocations"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=TEXT×TabEdge; kind=regression; mechanism=both sides of native tab rows retain original-source end-caret clamping in both directions
    #[test]
    fn native_tab_end_carets_are_hittable_from_their_trailing_side() {
        for rtl in [false, true] {
            for text in [
                "\t",
                "\t\n",
                "\t\r\n",
                "\t\t\t\t",
                "é\tb",
                "😀\tb",
                "אב\tגד",
                "a\tb\r\nc\td",
            ] {
                let p = shape(text, f32::INFINITY, -18.0, rtl);
                for byte in text
                    .char_indices()
                    .map(|(b, _)| b)
                    .chain(core::iter::once(text.len()))
                {
                    let caret = p.caret_rect(BytePos(byte));
                    let hit = p
                        .hit_test(Point::new(
                            caret.origin.x + 0.3,
                            caret.origin.y + caret.size.height * 0.5,
                        ))
                        .expect("tab row remains hittable");
                    let actual = p.caret_rect(BytePos(hit));
                    assert!(
                        (actual.origin.x - caret.origin.x).abs() < 0.5,
                        "rtl={rtl} {text:?}: byte {byte} hit {hit}"
                    );
                    assert!((actual.origin.y - caret.origin.y).abs() < 0.5,
                        "rtl={rtl} {text:?}: byte {byte} hit {hit}: caret {caret:?}, actual {actual:?}");
                }
            }
        }
    }

    // SEAM-TEST-TAXONOMY: cell=TEXT×TabHardBreak; kind=regression; mechanism=the native trailing empty row starts after its LF/CRLF and every source caret keeps that row's band
    #[test]
    fn native_tab_hard_break_and_trailing_empty_row_keep_distinct_source_ownership() {
        for rtl in [false, true] {
            for text in ["\t\n", "\t\r\n", "é\t😀\n", "\t\n\n"] {
                let p = shape(text, f32::INFINITY, -18.0, rtl);
                let rows = p.rows();
                let last = rows.last().expect("native trailing row");
                assert_eq!(last.range, text.len()..text.len());
                let end = p.caret_rect(BytePos(text.len()));
                assert_eq!((end.origin.y, end.size.height), (last.top, last.height));
                let newline = text.rfind('\n').unwrap();
                let source = p.source_caret_boundary(newline);
                let previous = p.row_of_byte(source).unwrap();
                assert!(previous < rows.len() - 1);
                let caret = p.caret_rect(BytePos(newline));
                assert_eq!(
                    (caret.origin.y, caret.size.height),
                    (rows[previous].top, rows[previous].height)
                );
                let hit = p
                    .hit_test(Point::new(
                        caret.origin.x + 0.3,
                        caret.origin.y + caret.size.height * 0.5,
                    ))
                    .expect("hard-break caret hit");
                let actual = p.caret_rect(BytePos(hit));
                assert!((actual.origin.x - caret.origin.x).abs() < 0.5);
                assert!((actual.origin.y - caret.origin.y).abs() < 0.5);
            }
        }
    }

    // SEAM-TEST-TAXONOMY: cell=TEXT×TabSelection; kind=regression; mechanism=one common native row band crosses tabs without mutating original object allocations
    #[test]
    fn native_tab_selection_joins_rows_and_retains_original_objects() {
        for rtl in [false, true] {
            let p = shape("ab\tcd\tef\ngh\tij", 240.0, 18.0, rtl);
            let bands = p.selection_rects(0..p.text_byte_len());
            assert_eq!(bands.len(), 2, "{bands:?}");
            for (band, row) in bands.iter().zip(p.rows()) {
                assert_eq!((band.origin.y, band.size.height), (row.top, row.height));
            }
            let items = [
                crate::StyledLayoutItem::Text {
                    text: "x\t".into(),
                    style: Default::default(),
                },
                crate::StyledLayoutItem::Placeholder {
                    size: Size {
                        width: 40.0,
                        height: 45.0,
                    },
                    align: crate::PlaceholderVerticalAlign::Baseline,
                    baseline_offset: None,
                },
                crate::StyledLayoutItem::Text {
                    text: " y\tz".into(),
                    style: Default::default(),
                },
            ];
            let p = TextLayoutEngine::new().layout_styled_items_with_options(
                &items,
                &base(rtl),
                90.0,
                ParagraphOptions {
                    tab_width: Some(40.0),
                    first_line: -18.0,
                    ..Default::default()
                },
                if rtl {
                    crate::LayoutDirection::Rtl
                } else {
                    crate::LayoutDirection::Ltr
                },
            );
            let original = p.authored_placeholder_rects();
            assert_eq!(original.len(), 1);
            assert!(original[0].is_some());
            let _ = p.selection_rects(0..p.text_byte_len());
            assert_eq!(p.authored_placeholder_rects(), original);
            for (ordinal, source, _, _) in p.source_projection.as_ref().unwrap().source.slots() {
                let placed = p.native().unwrap().placeholder_slots().unwrap()[ordinal.0]
                    .geometry
                    .expect("uncapped original allocation");
                assert_eq!(p.row_of_byte(source.0), Some(placed.row));
            }
        }
    }
}
