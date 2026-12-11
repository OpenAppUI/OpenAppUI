//! Source-owned printed counter instructions; physical pages remain native receipts.
use super::*;

/// Zero-capable start and display format for one native printed page-number sequence.
/// Use it as the initial DocPageNumbering counter or at a source paragraph restart.
/// Printed labels do not change physical page identities, region parity or NUMPAGES.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocPageCounter {
    /// Zero-capable printed number on the first affected physical page.
    pub start: u32,
    /// Auto is decimal for printed pages, independent of list depth.
    pub style: NumberStyle,
}

impl DocPageCounter {
    /// This value with [`Self::start`] set to `start`.
    #[must_use]
    pub fn with_start(mut self, start: u32) -> Self {
        self.start = start;
        self
    }

    /// This value with [`Self::style`] set to `style`.
    #[must_use]
    pub fn with_style(mut self, style: NumberStyle) -> Self {
        self.style = style;
        self
    }
}
impl Default for DocPageCounter {
    fn default() -> Self {
        Self {
            start: 1,
            style: NumberStyle::Decimal,
        }
    }
}
/// Restart at the first physical placement of one original body paragraph.
/// The instruction moves with that paragraph through edits and native Undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocPageNumberRestart {
    /// Stable source paragraph returned by the native factory.
    pub block: BlockId,
    /// Printed start and format for this and following physical pages.
    pub counter: DocPageCounter,
}

impl DocPageNumberRestart {
    /// A restart to `counter` at source paragraph `block`.
    pub fn new(block: BlockId, counter: DocPageCounter) -> Self {
        Self { block, counter }
    }
}
/// Complete stored printed numbering policy, independent of physical page IDs.
/// Restarts are evaluated in original body order. If two starts fall on the same
/// physical page the later source wins for that entire page. Removed source
/// boundaries discard their instruction; native Undo restores source and policy.
/// An unplaced current source has no effect on the accepted physical pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocPageNumbering {
    /// Initial document counter.
    pub initial: DocPageCounter,
    /// Explicit source-boundary counter restarts. Order in this vector is inert.
    pub restarts: Vec<DocPageNumberRestart>,
}

impl DocPageNumbering {
    /// This value with [`Self::initial`] set to `initial`.
    #[must_use]
    pub fn with_initial(mut self, initial: DocPageCounter) -> Self {
        self.initial = initial;
        self
    }

    /// This value with [`Self::restarts`] set to `restarts`.
    #[must_use]
    pub fn with_restarts(mut self, restarts: Vec<DocPageNumberRestart>) -> Self {
        self.restarts = restarts;
        self
    }
}
impl RichDocModel {
    /// Read complete stored native printed numbering instructions.
    pub fn page_numbering(&self) -> &DocPageNumbering {
        &self.page_numbering
    }
    /// Replace native printed numbering atomically. Duplicate/deleted/foreign or
    /// nonparagraph source boundaries refuse; same-value changes are silent.
    /// File factories remap saved block IDs using their returned native IDs.
    pub fn set_page_numbering(
        &mut self,
        mut value: DocPageNumbering,
    ) -> Result<bool, DocStyleError> {
        let mut seen = std::collections::HashSet::new();
        for restart in &value.restarts {
            if !seen.insert(restart.block)
                || !self
                    .blocks
                    .iter()
                    .any(|b| b.id() == restart.block && b.as_paragraph().is_some())
            {
                return Err(DocStyleError::InvalidSelection);
            }
        }
        value
            .restarts
            .sort_by_key(|r| self.blocks.iter().position(|b| b.id() == r.block));
        if self.page_numbering == value {
            return Ok(false);
        }
        self.page_numbering = value;
        self.version += 1;
        Ok(true)
    }
    pub(crate) fn printed_page_value(
        &self,
        page: usize,
        format: Option<NumberStyle>,
        mut first: impl FnMut(DocAddress) -> Option<usize>,
    ) -> crate::DocFieldValue {
        if format.is_none() && self.page_numbering == DocPageNumbering::default() {
            return page
                .checked_add(1)
                .and_then(std::num::NonZeroUsize::new)
                .map_or(
                    crate::DocFieldValue::ContextUnavailable,
                    crate::DocFieldValue::Page,
                );
        }
        let (number, style) = self.legacy_counter_state(page, &mut first);
        number.map_or(crate::DocFieldValue::ContextUnavailable, |number| {
            crate::DocFieldValue::PrintedPage {
                number,
                style: format.unwrap_or(style),
            }
        })
    }
    fn legacy_counter_state(
        &self,
        page: usize,
        first: &mut impl FnMut(DocAddress) -> Option<usize>,
    ) -> (Option<u32>, NumberStyle) {
        let mut counter = self.page_numbering.initial;
        let mut origin = 0;
        for block in &self.blocks {
            let Some(restart) = self
                .page_numbering
                .restarts
                .iter()
                .find(|r| r.block == block.id())
            else {
                continue;
            };
            if block.as_paragraph().is_none() {
                continue;
            }
            let address = DocAddress::Document {
                block: block.id(),
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            if let Some(at) = first(address).filter(|at| *at <= page) {
                counter = restart.counter;
                origin = at;
            }
        }
        (
            page.checked_sub(origin)
                .and_then(|n| u32::try_from(n).ok())
                .and_then(|n| counter.start.checked_add(n)),
            counter.style,
        )
    }
    fn section_counter_state(
        &self,
        page: usize,
        section: Option<BlockId>,
        first: &mut impl FnMut(DocAddress) -> Option<usize>,
    ) -> (Option<u32>, NumberStyle, bool) {
        let sources = self.sections();
        let last = section.and_then(|id| {
            sources
                .iter()
                .position(|s| matches!(s.start,DocAddress::Document{block,..}if block==id))
        });
        let Some(last) = last else {
            return (None, self.page_numbering.initial.style, false);
        };
        let mut current: Option<(Option<u32>, NumberStyle, usize)> = None;
        for source in &sources[..=last] {
            let Some(instruction) = source.properties.page_numbering else {
                continue;
            };
            let Some(at) = first(source.start).filter(|at| *at <= page) else {
                continue;
            };
            let number = match instruction.start {
                DocSectionCounterStart::Restart(number) => Some(number),
                DocSectionCounterStart::Continue => match current {
                    Some((number, _, origin)) => at
                        .checked_sub(origin)
                        .and_then(|n| u32::try_from(n).ok())
                        .and_then(|n| number.and_then(|v| v.checked_add(n))),
                    None => self.legacy_counter_state(at, first).0,
                },
            };
            current = Some((number, instruction.style, at));
        }
        match current {
            Some((number, style, origin)) => (
                page.checked_sub(origin)
                    .and_then(|n| u32::try_from(n).ok())
                    .and_then(|n| number.and_then(|v| v.checked_add(n))),
                style,
                true,
            ),
            None => (None, self.page_numbering.initial.style, false),
        }
    }
    /// Accepted section provenance feeds the existing single counter resolver.
    pub(crate) fn section_printed_page_value(
        &self,
        page: usize,
        format: Option<NumberStyle>,
        section: Option<BlockId>,
        mut first: impl FnMut(DocAddress) -> Option<usize>,
    ) -> crate::DocFieldValue {
        if section.is_none() {
            return self.printed_page_value(page, format, first);
        }
        let (number, style, opted) = self.section_counter_state(page, section, &mut first);
        if !opted {
            return self.printed_page_value(page, format, first);
        }
        number.map_or(crate::DocFieldValue::ContextUnavailable, |number| {
            crate::DocFieldValue::PrintedPage {
                number,
                style: format.unwrap_or(style),
            }
        })
    }
    pub(crate) fn occurrence_number_style(
        &self,
        page: usize,
        section: Option<BlockId>,
        mut first: impl FnMut(DocAddress) -> Option<usize>,
    ) -> NumberStyle {
        let (_, style, opted) = self.section_counter_state(page, section, &mut first);
        if opted {
            style
        } else {
            self.legacy_counter_state(page, &mut first).1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DocEditState, DocHistory, SnapshotSource};
    fn counter(start: u32, style: NumberStyle) -> DocPageCounter {
        DocPageCounter { start, style }
    }
    fn value(
        m: &RichDocModel,
        page: usize,
        format: Option<NumberStyle>,
        places: &[(BlockId, usize)],
    ) -> crate::DocFieldValue {
        m.printed_page_value(page, format, |a| match a {
            DocAddress::Document { block, .. } => {
                places.iter().find(|(id, _)| *id == block).map(|(_, p)| *p)
            }
            _ => None,
        })
    }
    #[test]
    fn printed_values_follow_original_boundaries_with_explicit_number_pictures() {
        let mut m = RichDocModel::new();
        let a = m.push_paragraph("front", RichStyle::plain());
        let b = m.push_paragraph("chapter", RichStyle::plain());
        m.set_page_numbering(DocPageNumbering {
            initial: counter(4, NumberStyle::LowerRoman),
            restarts: vec![DocPageNumberRestart {
                block: b,
                counter: counter(10, NumberStyle::Decimal),
            }],
        })
        .unwrap();
        let places = [(a, 0), (b, 2)];
        assert_eq!(
            (0..4)
                .map(|p| value(&m, p, None, &places).label())
                .collect::<Vec<_>>(),
            ["iv", "v", "10", "11"]
        );
        assert_eq!(
            value(&m, 3, Some(NumberStyle::UpperRoman), &places).label(),
            "XI"
        );
        assert_eq!(
            value(&m, 3, Some(NumberStyle::UpperAlpha), &places).label(),
            "K"
        );
        assert_eq!(value(&m, 3, Some(NumberStyle::Auto), &places).label(), "11");
        assert_eq!(
            value(&m, 1, None, &[(a, 0)]).label(),
            "v",
            "unplaced restart does not invent a page"
        );
    }
    #[test]
    fn numbering_noops_invalid_duplicates_overflow_and_native_undo() {
        let mut m = RichDocModel::new();
        let b = m.push_paragraph("body", RichStyle::plain());
        let version = m.version();
        assert_eq!(m.set_page_numbering(Default::default()), Ok(false));
        assert_eq!(m.version(), version);
        let restart = DocPageNumberRestart {
            block: b,
            counter: counter(1, NumberStyle::UpperAlpha),
        };
        assert_eq!(
            m.set_page_numbering(DocPageNumbering {
                initial: Default::default(),
                restarts: vec![restart, restart]
            }),
            Err(DocStyleError::InvalidSelection)
        );
        assert_eq!(m.version(), version);
        let at = DocAddress::Document {
            block: b,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let selection = DocSelection {
            caret: at,
            anchor: None,
        };
        let state = DocEditState {
            selection,
            body_return: at,
            selected_atomic: None,
            region_occurrence: None,
        };
        let mut h = DocHistory::new();
        h.snapshot_state(&m, state, SnapshotSource::Structural);
        m.set_page_numbering(DocPageNumbering {
            initial: counter(u32::MAX, NumberStyle::Decimal),
            restarts: vec![],
        })
        .unwrap();
        assert_eq!(
            value(&m, 1, None, &[]),
            crate::DocFieldValue::ContextUnavailable
        );
        assert!(h.undo_state(&mut m, state).is_some());
        assert_eq!(m.page_numbering(), &DocPageNumbering::default());
        assert!(h.redo_state(&mut m, state).is_some());
        assert_eq!(m.page_numbering().initial.start, u32::MAX);
    }
    #[test]
    fn removed_counter_boundaries_leave_a_valid_current_policy_and_native_undo_restores_them() {
        let mut m = RichDocModel::new();
        let first = m.push_paragraph("front", RichStyle::plain());
        let second = m.push_paragraph("chapter", RichStyle::plain());
        let policy = DocPageNumbering {
            initial: Default::default(),
            restarts: vec![DocPageNumberRestart {
                block: second,
                counter: counter(4, NumberStyle::LowerRoman),
            }],
        };
        m.set_page_numbering(policy.clone()).unwrap();
        let at = DocAddress::Document {
            block: first,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let selection = DocSelection {
            caret: at,
            anchor: None,
        };
        let state = DocEditState {
            selection,
            body_return: at,
            selected_atomic: None,
            region_occurrence: None,
        };
        let mut history = DocHistory::new();
        history.snapshot_state(&m, state, SnapshotSource::Structural);
        m.merge_with_previous(1);
        assert!(m.page_numbering().restarts.is_empty());
        let current = m.page_numbering().clone();
        let version = m.version();
        assert_eq!(m.set_page_numbering(current), Ok(false));
        assert_eq!(m.version(), version);
        assert!(history.undo_state(&mut m, state).is_some());
        assert_eq!(m.page_numbering(), &policy);
        assert_eq!(m.block(1).id(), second);
    }
    #[test]
    fn field_picture_survives_rich_clipboard_and_target_graph_restore() {
        let mut m = RichDocModel::new();
        m.push_paragraph("body", RichStyle::plain());
        let b = m.block(0).id();
        let at = DocAddress::Document {
            block: b,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        let target = m.create_anchor(at, AnchorGravity::Before).unwrap();
        let (after, _) = m
            .insert_formatted_field_selection(
                DocSelection {
                    caret: at,
                    anchor: None,
                },
                DocFieldKind::PageReference(target),
                Some(NumberStyle::UpperRoman),
            )
            .unwrap();
        let slice = m
            .slice_selection(DocSelection {
                caret: after.caret,
                anchor: Some(at),
            })
            .unwrap();
        let mut other = RichDocModel::new();
        other.insert_slice(DocCaret::start(), &slice);
        let copied = DocAddress::Document {
            block: other.block(0).id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        assert_eq!(
            other.field_number_format(copied),
            Some(NumberStyle::UpperRoman)
        );
        assert_eq!(
            other.field_reference_target(copied),
            Some(Err(ReferenceError::UnknownTarget))
        );
        let graph = m.target_graph();
        m.restore_target_graph(&graph).unwrap();
        assert_eq!(m.field_number_format(at), Some(NumberStyle::UpperRoman));
    }
    #[test]
    fn rich_clipboard_retains_body_counter_boundaries_after_structural_payloads() {
        let mut source = RichDocModel::new();
        source.push_paragraph("front", RichStyle::plain());
        source.push_table(1, 1);
        let chapter = source.push_paragraph("chapter", RichStyle::plain());
        source
            .set_page_numbering(DocPageNumbering {
                initial: counter(4, NumberStyle::LowerRoman),
                restarts: vec![DocPageNumberRestart {
                    block: chapter,
                    counter: counter(10, NumberStyle::Decimal),
                }],
            })
            .unwrap();
        let slice = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 2,
                pos: BytePos(7),
            },
        );
        let mut target = RichDocModel::new();
        target
            .paste_special(
                DocSelection {
                    caret: target
                        .address_of(ResolvedDocAddress::Document {
                            caret: DocCaret::start(),
                            affinity: Affinity::Downstream,
                        })
                        .unwrap(),
                    anchor: None,
                },
                DocPaste::SourceParagraphs(&slice),
            )
            .unwrap();
        let front = target.block(0).id();
        let chapter = target
            .blocks()
            .find_map(|b| {
                b.as_paragraph()
                    .filter(|p| p.text().as_str() == "chapter")
                    .map(|p| p.id())
            })
            .unwrap();
        assert_eq!(
            target
                .page_numbering()
                .restarts
                .iter()
                .find(|r| r.block == front)
                .unwrap()
                .counter,
            counter(4, NumberStyle::LowerRoman)
        );
        assert_eq!(
            target
                .page_numbering()
                .restarts
                .iter()
                .find(|r| r.block == chapter)
                .unwrap()
                .counter,
            counter(10, NumberStyle::Decimal)
        );
    }
    #[cfg(feature = "skia")]
    #[test]
    fn native_preparation_resolves_printed_page_reference_and_physical_total_together() {
        let mut m = RichDocModel::new();
        let first = m.push_paragraph("front", RichStyle::plain());
        let second = m.push_paragraph("chapter", RichStyle::plain());
        let mut props = m.paragraph(1).props();
        props.pagination.page_break_before = true;
        m.set_paragraph_props(1, props);
        let addresses = [first, second].map(|block| DocAddress::Document {
            block,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        });
        for address in addresses {
            m.insert_field_selection(
                DocSelection {
                    caret: address,
                    anchor: None,
                },
                DocFieldKind::PageNumber,
            )
            .unwrap();
        }
        let target = m
            .create_anchor(addresses[1], AnchorGravity::Before)
            .unwrap();
        let ref_at = DocAddress::Document {
            block: first,
            pos: m.paragraph(0).len(),
            affinity: Affinity::Downstream,
        };
        let (after, _) = m
            .insert_field_selection(
                DocSelection {
                    caret: ref_at,
                    anchor: None,
                },
                DocFieldKind::PageReference(target),
            )
            .unwrap();
        let total_at = after.caret;
        m.insert_field_selection(after, DocFieldKind::TotalPages)
            .unwrap();
        m.set_page_numbering(DocPageNumbering {
            initial: counter(4, NumberStyle::LowerRoman),
            restarts: vec![DocPageNumberRestart {
                block: second,
                counter: counter(10, NumberStyle::Decimal),
            }],
        })
        .unwrap();
        let version = m.version();
        let mut index = crate::DocLayoutIndex::new();
        let mut pages = crate::DocPageLayout::new();
        let base = crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0));
        assert!(index
            .prepare_pages(&m, &base, &mut pages, m.page_setup(), None, None)
            .unwrap());
        assert_eq!(pages.pages().len(), 2);
        let fields = pages.prepared_fields(0..2).unwrap();
        for (address, label) in [
            (addresses[0], "iv"),
            (addresses[1], "10"),
            (ref_at, "10"),
            (total_at, "2"),
        ] {
            let (id, payload) = m.object_at_address(address).unwrap();
            let field = fields.first_original_field(address, id, &payload).unwrap();
            assert_eq!(field.label(), label);
            assert!(field.paragraph().is_some());
        }
        assert_eq!(fields.total_pages().unwrap().get(), 2);
        assert_eq!(m.version(), version);
    }
}

openapp_geo::reflexive_eq!(DocPageCounter);
openapp_geo::reflexive_eq!(DocPageNumberRestart);
openapp_geo::reflexive_eq!(DocPageNumbering);
