//! Opaque native list identities and source-owned start/continue instructions.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
/// Physical alignment of a list label at its independently authored anchor.
/// This does not change paragraph direction, text alignment or its tab ruler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ListMarkerAlignment {
    /// Put the label's left edge at the anchor.
    #[default]
    Left,
    /// Center its native advance at the anchor.
    Center,
    /// Put its right edge at the anchor.
    Right,
}

/// Independent list-label geometry in authored paragraph units. Text placement,
/// first-line indentation and separator tabs keep their existing paragraph
/// owners. No literal numbering prefix or second text layout is introduced.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ListMarkerGeometry {
    /// Signed anchor offset from the paragraph's prepared text origin.
    /// For text at 48 and a left-aligned label at 24, use -24.
    pub offset: f32,
    /// Physical alignment against that anchor, independent of text direction.
    pub alignment: ListMarkerAlignment,
}
impl ListMarkerGeometry {
    /// A left-aligned marker at this signed distance from its text origin.
    pub const fn new(offset: f32) -> Self {
        Self {
            offset,
            alignment: ListMarkerAlignment::Left,
        }
    }
    /// Align the marker's native advance at the same anchor.
    #[must_use]
    pub fn with_alignment(mut self, alignment: ListMarkerAlignment) -> Self {
        self.alignment = alignment;
        self
    }
    pub(crate) fn normalized(mut self) -> Self {
        if !self.offset.is_finite() {
            self.offset = -crate::LIST_INDENT;
        }
        self
    }
    // One geometry projection for body, cell, region and frozen page content.
    pub(crate) fn origin_x(self, text_x: f32, advance: f32) -> f32 {
        let fraction = match self.alignment {
            ListMarkerAlignment::Left => 0.0,
            ListMarkerAlignment::Center => 0.5,
            ListMarkerAlignment::Right => 1.0,
        };
        (f64::from(text_x) + f64::from(self.normalized().offset) - f64::from(advance) * fraction)
            .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32
    }
}

/// Opaque native sequence identity. Importers map stored file keys to freshly
/// created identities; equal file ordinals never retarget an existing sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListInstanceId(u64);
impl ListInstanceId {
    /// Diagnostic/export key; this is not a public identity reconstruction door.
    pub fn get(self) -> u64 {
        self.0
    }
}
openapp_geo::reflexive_eq!(ListInstanceId);
static NEXT_LIST_ID: AtomicU64 = AtomicU64::new(1);
fn mint() -> ListInstanceId {
    ListInstanceId(
        NEXT_LIST_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("native list identities exhausted"),
    )
}
/// Defaults for one native numbering level. The positive initial value belongs
/// to its sequence, so moving an original paragraph does not move a restart.
/// Explicit paragraph starts and number-format intent remain more specific.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocListLevel {
    /// The first value whenever the existing counter activates this level.
    pub start: std::num::NonZeroU32,
    /// Default format; Auto retains the native depth-cycled convention.
    pub format: NumberStyle,
}

impl DocListLevel {
    /// This value with [`Self::start`] set to `start`.
    #[must_use]
    pub fn with_start(mut self, start: std::num::NonZeroU32) -> Self {
        self.start = start;
        self
    }

    /// This value with [`Self::format`] set to `format`.
    #[must_use]
    pub fn with_format(mut self, format: NumberStyle) -> Self {
        self.format = format;
        self
    }
}
impl Default for DocListLevel {
    fn default() -> Self {
        Self {
            start: std::num::NonZeroU32::MIN,
            format: NumberStyle::Auto,
        }
    }
}
/// Counter transition policy retained with the native sequence definition.
/// Native keeps omitted ancestors inactive. WordDefault opts the existing counter
/// into activating those ancestors at their starts; imported custom restart rules
/// still require the application to decide whether the document is supported.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocListCounterPolicy {
    /// Legacy native counters: omitted ancestors remain inactive.
    #[default]
    Native,
    /// Standard Word-style default restart: visiting a deeper level activates
    /// omitted ancestors at their starts, without adding source paragraphs.
    /// Arbitrary imported lvlRestart declarations require app admission.
    WordDefault,
}
openapp_geo::reflexive_eq!(DocListCounterPolicy);
/// Immutable defaults for all supported native numbering levels. This value is
/// stored by the existing document list bank and captured with rich clipboard
/// fragments. File loaders allocate a fresh native instance from this value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocListDefinition {
    /// Level zero through MAX_LIST_LEVEL, with positive starts and native formats.
    pub levels: [DocListLevel; MAX_LIST_LEVEL as usize + 1],
    /// Opt-in transition policy; Native preserves existing documents.
    pub counter_policy: DocListCounterPolicy,
}

impl DocListDefinition {
    /// This value with [`Self::levels`] set to `levels`.
    #[must_use]
    pub fn with_levels(mut self, levels: [DocListLevel; MAX_LIST_LEVEL as usize + 1]) -> Self {
        self.levels = levels;
        self
    }

    /// This value with [`Self::counter_policy`] set to `counter_policy`.
    #[must_use]
    pub fn with_counter_policy(mut self, counter_policy: DocListCounterPolicy) -> Self {
        self.counter_policy = counter_policy;
        self
    }
}
openapp_geo::reflexive_eq!(DocListLevel);
openapp_geo::reflexive_eq!(DocListDefinition);
#[derive(Debug, Clone, Default)]
pub(super) struct ListStore {
    definitions: BTreeMap<ListInstanceId, Arc<DocListDefinition>>,
    adopted: Vec<(ListInstanceId, Arc<DocListDefinition>, ListInstanceId)>,
}
impl ListStore {
    pub(in crate::rich_doc) fn definition_snapshot(
        &self,
        id: ListInstanceId,
    ) -> Option<Arc<DocListDefinition>> {
        self.definitions.get(&id).cloned()
    }
    pub(super) fn snapshot(&self) -> Vec<(ListInstanceId, Arc<DocListDefinition>)> {
        self.definitions
            .iter()
            .map(|(&id, definition)| (id, definition.clone()))
            .collect()
    }
    pub(super) fn adopt_definition(
        &mut self,
        source: ListInstanceId,
        definition: &Arc<DocListDefinition>,
    ) -> ListInstanceId {
        if self
            .definitions
            .get(&source)
            .is_some_and(|current| current.as_ref() == definition.as_ref())
        {
            return source;
        }
        if let Some((_, _, target)) = self
            .adopted
            .iter()
            .find(|(id, old, _)| *id == source && old.as_ref() == definition.as_ref())
        {
            return *target;
        }
        let target = mint();
        self.definitions.insert(target, definition.clone());
        self.adopted.push((source, definition.clone(), target));
        target
    }
    pub(super) fn props(&mut self, props: &mut ParagraphProps) {
        if let Some(source) = props.list_instance {
            if !self.definitions.contains_key(&source) {
                props.list_instance =
                    Some(self.adopt_definition(source, &Arc::new(DocListDefinition::default())));
            }
        }
    }
}
impl RichDocModel {
    /// Allocate an explicit sequence in this model's existing revision/history.
    /// Distinct IDs restart independently; reuse continues through intervening
    /// body paragraphs and original table cells. Each shared region has its own
    /// counter scope even when it uses the same identity as the body.
    pub fn create_list_instance(&mut self) -> ListInstanceId {
        self.create_list_instance_with_definition(DocListDefinition::default())
    }
    /// Allocate a native sequence with definition-owned starting values and
    /// per-level formats. File ordinals never reconstruct an existing identity;
    /// use the returned ID when restoring paragraphs and named-style intent.
    pub fn create_list_instance_with_definition(
        &mut self,
        value: DocListDefinition,
    ) -> ListInstanceId {
        let id = mint();
        self.lists.definitions.insert(id, Arc::new(value));
        self.version += 1;
        id
    }
    /// Read the current immutable definition for a registered sequence. Historical
    /// rich clipboard fragments retain their own original definition snapshot.
    pub fn list_definition(&self, id: ListInstanceId) -> Option<&DocListDefinition> {
        self.lists.definitions.get(&id).map(Arc::as_ref)
    }
    /// Replace sequence defaults through the existing model revision. Same-value
    /// updates are silent; unknown IDs refuse. Native regions and referring
    /// original blocks are invalidated without replacing their text or identity.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a region recorded as referring to the list that no longer exists.
    pub fn set_list_definition(
        &mut self,
        id: ListInstanceId,
        value: DocListDefinition,
    ) -> Result<bool, DocStyleError> {
        let old = self
            .list_definition(id)
            .ok_or(DocStyleError::UnknownStyle)?;
        if old == &value {
            return Ok(false);
        }
        self.lists.definitions.insert(id, Arc::new(value));
        self.version += 1;
        self.refresh_default_list_capture(id);
        let blocks: Vec<_> = self
            .blocks()
            .enumerate()
            .filter_map(|(index, block)| {
                let used = block
                    .as_paragraph()
                    .is_some_and(|p| p.effective_props().list_instance == Some(id))
                    || block.as_table().is_some_and(|t| {
                        t.grid().occupied_cells().iter().any(|(_, c)| {
                            c.paras
                                .iter()
                                .any(|p| p.effective_props().list_instance == Some(id))
                        })
                    });
                used.then_some(index)
            })
            .collect();
        for index in blocks {
            self.touch(index);
        }
        let mut regions = Vec::new();
        for region in self.all_region_sources() {
            for (index, p) in self.region(region).unwrap().paragraphs().iter().enumerate() {
                if p.effective_props().list_instance == Some(id) {
                    regions.push((region, index));
                }
            }
        }
        for (region, index) in regions {
            self.touch_region_paragraph(region, index);
        }
        Ok(true)
    }
    /// Enumerate current registered native list identities for stored codecs.
    pub fn list_instances(&self) -> impl Iterator<Item = ListInstanceId> + '_ {
        self.lists.definitions.keys().copied()
    }
    /// Set/clear explicit sequence and positive level restart on touched native
    /// body/cell/region paragraphs. None keeps legacy contiguous-story numbering.
    pub fn set_list_numbering(
        &mut self,
        selection: DocSelection,
        instance: Option<ListInstanceId>,
        start: Option<std::num::NonZeroU32>,
    ) -> Result<bool, DocStyleError> {
        if instance.is_some_and(|id| !self.lists.definitions.contains_key(&id)) {
            return Err(DocStyleError::UnknownStyle);
        }
        story_edit::formatting::map_paragraph(self, selection, &|mut props, formatting| {
            props.list_instance = instance;
            props.list_start = start;
            let mut formatting = formatting.clone();
            formatting.direct.insert(ParagraphStyleField::ListInstance);
            formatting.direct.insert(ParagraphStyleField::ListStart);
            (props, formatting)
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DocEditState, DocHistory, SnapshotSource};
    fn numbered(instance: Option<ListInstanceId>, start: Option<u32>) -> ParagraphProps {
        ParagraphProps {
            list: ListStyle::Numbered,
            list_instance: instance,
            list_start: start.and_then(std::num::NonZeroU32::new),
            ..Default::default()
        }
    }
    fn point(m: &RichDocModel, i: usize, byte: usize) -> DocSelection {
        DocSelection {
            caret: DocAddress::Document {
                block: m.block(i).id(),
                pos: BytePos(byte),
                affinity: Affinity::Downstream,
            },
            anchor: None,
        }
    }
    #[test]
    fn list_identity_is_native_scoped_and_undo_restores_registered_sequences() {
        let mut a = RichDocModel::new();
        let mut b = RichDocModel::new();
        let foreign = b.create_list_instance();
        let before = a.version();
        let at = point(&a, 0, 0);
        assert_eq!(
            a.set_list_numbering(at, Some(foreign), None),
            Err(DocStyleError::UnknownStyle)
        );
        assert_eq!(a.version(), before);
        let state = DocEditState {
            selection: at,
            body_return: at.caret,
            selected_atomic: None,
            region_occurrence: None,
        };
        let mut history = DocHistory::new();
        history.snapshot_state(&a, state, SnapshotSource::Structural);
        let id = a.create_list_instance();
        assert_ne!(id, foreign);
        assert_eq!(a.list_instances().collect::<Vec<_>>(), [id]);
        assert!(history.undo_state(&mut a, state).is_some());
        assert_eq!(a.list_instances().count(), 0);
        assert!(history.redo_state(&mut a, state).is_some());
        assert_eq!(a.list_instances().collect::<Vec<_>>(), [id]);
    }
    #[test]
    fn complete_rich_paragraphs_adopt_shared_sequences_and_keep_starts() {
        let mut source = RichDocModel::new();
        let id = source.create_list_instance();
        for (text, start) in [("first", Some(5)), ("second", None)] {
            source
                .push_stored_paragraph(
                    StyledString::with_text(text, RichStyle::plain()),
                    numbered(Some(id), start),
                    Default::default(),
                )
                .unwrap();
        }
        let slice = source
            .slice_selection(DocSelection {
                caret: point(&source, 1, 6).caret,
                anchor: Some(point(&source, 0, 0).caret),
            })
            .unwrap();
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
        let a = target.paragraph(0).props();
        let b = target.paragraph(1).props();
        assert_eq!(a.list_start.unwrap().get(), 5);
        assert_eq!(b.list_start, None);
        assert_eq!(a.list_instance, b.list_instance);
        assert_ne!(a.list_instance, Some(id));
        assert_eq!(target.list_instances().count(), 1);
        // Another original carrier uses the SAME adopted instance, not equal
        // file ordinals or another independent per-cell counter definition.
        let mut cell = StyledParagraphCell::with_text("cell", RichStyle::plain());
        cell.paras[0].props = numbered(Some(id), None);
        target.push_table(1, 1);
        let index = target
            .blocks()
            .position(|b| b.as_table().is_some())
            .unwrap();
        assert!(target.set_table_cell(index, CellAddr::new(0, 0), cell));
        assert_eq!(
            target
                .block(index)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .list_instance,
            a.list_instance
        );
    }
    #[test]
    fn enter_continues_after_an_original_restart_without_copying_restart_intent() {
        let mut m = RichDocModel::new();
        let id = m.create_list_instance();
        m.push_stored_paragraph(
            StyledString::with_text("item", RichStyle::plain()),
            numbered(Some(id), Some(5)),
            Default::default(),
        )
        .unwrap();
        m.edit_text(point(&m, 0, 4), DocTextEdit::Insert("\nnext"))
            .unwrap();
        assert_eq!(m.paragraph(0).props().list_start.unwrap().get(), 5);
        assert_eq!(m.paragraph(1).props().list_start, None);
        assert_eq!(m.paragraph(1).props().list_instance, Some(id));
    }
    #[test]
    fn destination_paste_keeps_receiving_paragraph_and_sequence_intent() {
        let mut source = RichDocModel::new();
        let id = source.create_list_instance();
        source
            .push_stored_paragraph(
                StyledString::with_text("source", RichStyle::plain()),
                numbered(Some(id), Some(5)),
                Default::default(),
            )
            .unwrap();
        let slice = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(6),
            },
        );
        let mut target = RichDocModel::new();
        target.push_paragraph("receiving", RichStyle::plain());
        let before = target.paragraph(0).props();
        let selection = DocSelection {
            caret: point(&target, 0, 9).caret,
            anchor: Some(point(&target, 0, 0).caret),
        };
        target
            .paste_special(selection, DocPaste::Destination(&slice))
            .unwrap();
        assert_eq!(target.paragraph(0).props(), before);
        assert_eq!(target.list_instances().count(), 0);
    }
    #[cfg(feature = "skia")]
    #[test]
    fn explicit_sequences_continue_across_original_cells_and_incremental_body_reflow() {
        let mut m = RichDocModel::new();
        let id = m.create_list_instance();
        let independent = m.create_list_instance();
        m.push_stored_paragraph(
            StyledString::with_text("body", RichStyle::plain()),
            numbered(Some(id), Some(5)),
            Default::default(),
        )
        .unwrap();
        m.push_table(1, 2);
        for col in 0..2 {
            let mut cell = StyledParagraphCell::with_text("cell", RichStyle::plain());
            cell.paras[0].props = numbered(Some(id), None);
            assert!(m.set_table_cell(1, CellAddr::new(0, col), cell));
        }
        m.push_stored_paragraph(
            StyledString::with_text("independent", RichStyle::plain()),
            numbered(Some(independent), None),
            Default::default(),
        )
        .unwrap();
        m.push_stored_paragraph(
            StyledString::with_text("body tail", RichStyle::plain()),
            numbered(Some(id), None),
            Default::default(),
        )
        .unwrap();
        let base = crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0));
        let mut index = crate::DocLayoutIndex::new();
        index.relayout(&m, &base, 400.0);
        let labels = |index: &crate::DocLayoutIndex| {
            index
                .entries()
                .iter()
                .flat_map(|e| match &e.kind {
                    crate::BlockLayoutKind::Table(rows) => rows
                        .iter()
                        .flat_map(|r| &r.cells)
                        .flat_map(|c| &c.paras)
                        .filter_map(|p| p.marker.as_ref().map(|(s, _)| s.clone()))
                        .collect::<Vec<_>>(),
                    _ => e.marker.iter().map(|(s, _)| s.clone()).collect(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&index), ["5.", "6.", "7.", "1.", "8."]);
        m.set_list_numbering(point(&m, 0, 0), Some(id), std::num::NonZeroU32::new(9))
            .unwrap();
        index.relayout(&m, &base, 400.0);
        assert_eq!(labels(&index), ["9.", "10.", "11.", "1.", "12."]);
        let mut scratch = crate::DocLayoutIndex::new();
        scratch.relayout(&m, &base, 400.0);
        assert_eq!(labels(&index), labels(&scratch));
    }
}

#[cfg(all(test, feature = "skia"))]
mod cowriter_definition_checks {
    use super::*;
    fn address(model: &RichDocModel, index: usize, byte: usize) -> DocAddress {
        DocAddress::Document {
            block: model.block(index).id(),
            pos: BytePos(byte),
            affinity: Affinity::Downstream,
        }
    }
    fn definition(start: u32, format: NumberStyle) -> DocListDefinition {
        let mut d = DocListDefinition::default();
        d.levels[0] = DocListLevel {
            start: std::num::NonZeroU32::new(start).unwrap(),
            format,
        };
        d
    }
    fn append(
        model: &mut RichDocModel,
        id: ListInstanceId,
        text: &str,
        formatting: ParagraphFormatting,
    ) {
        model
            .push_stored_paragraph(
                StyledString::with_text(text, RichStyle::plain()),
                ParagraphProps {
                    list: ListStyle::Numbered,
                    list_instance: Some(id),
                    ..Default::default()
                },
                formatting,
            )
            .unwrap();
    }
    fn labels(model: &RichDocModel) -> Vec<String> {
        let mut index = crate::DocLayoutIndex::new();
        index.relayout(
            model,
            &crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
            400.0,
        );
        index
            .entries()
            .iter()
            .filter_map(|e| e.marker.as_ref().map(|(text, _)| text.clone()))
            .collect()
    }
    #[test]
    fn initial_values_belong_to_the_definition_after_native_reordering() {
        let mut model = RichDocModel::new();
        let id = model.create_list_instance_with_definition(definition(5, NumberStyle::Decimal));
        append(&mut model, id, "first", Default::default());
        append(&mut model, id, "second", Default::default());
        assert_eq!(labels(&model), ["5.", "6."]);
        assert!(model.move_block(0, 1));
        assert_eq!(labels(&model), ["5.", "6."]);
        let at = DocSelection {
            caret: address(&model, 0, 0),
            anchor: None,
        };
        model
            .set_list_numbering(at, Some(id), std::num::NonZeroU32::new(9))
            .unwrap();
        assert_eq!(labels(&model), ["9.", "10."]);
        model.set_list_numbering(at, Some(id), None).unwrap();
        assert_eq!(labels(&model), ["5.", "6."]);
        let version = model.version();
        assert_eq!(
            model.set_list_definition(id, definition(5, NumberStyle::Decimal)),
            Ok(false)
        );
        assert_eq!(model.version(), version);
        assert_eq!(
            model.set_list_definition(id, definition(7, NumberStyle::UpperRoman)),
            Ok(true)
        );
        assert_eq!(labels(&model), ["VII.", "VIII."]);
    }
    #[test]
    fn historical_rich_clipboard_adopts_exact_definition_without_retargeting_newer_content() {
        let mut source = RichDocModel::new();
        let id =
            source.create_list_instance_with_definition(definition(5, NumberStyle::UpperRoman));
        append(&mut source, id, "one", Default::default());
        append(&mut source, id, "two", Default::default());
        let clip = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 1,
                pos: BytePos(3),
            },
        );
        source
            .set_list_definition(id, definition(9, NumberStyle::Decimal))
            .unwrap();
        assert_eq!(labels(&source), ["9.", "10."]);
        let mut target = RichDocModel::new();
        let point = DocSelection {
            caret: address(&target, 0, 0),
            anchor: None,
        };
        target
            .paste_special(point, DocPaste::SourceParagraphs(&clip))
            .unwrap();
        assert_eq!(labels(&target), ["V.", "VI."]);
        let adopted = target.paragraph(0).props().list_instance.unwrap();
        assert_ne!(adopted, id);
        assert_eq!(
            target.list_definition(adopted),
            Some(&definition(5, NumberStyle::UpperRoman))
        );
        drop(source);
        let before = target.list_instances().count();
        let at = DocSelection {
            caret: address(&target, 1, 3),
            anchor: None,
        };
        target
            .paste_special(at, DocPaste::SourceParagraphs(&clip))
            .unwrap();
        assert_eq!(
            target.list_instances().count(),
            before,
            "the same exact captured definition reuses its native adoption"
        );
    }
    #[test]
    fn authored_neutral_auto_format_keeps_its_existing_depth_cycle() {
        let mut model = RichDocModel::new();
        let id = model.create_list_instance_with_definition(definition(5, NumberStyle::UpperRoman));
        append(&mut model, id, "named default", Default::default());
        let mut format = ParagraphFormatting::default();
        format.direct.insert(ParagraphStyleField::NumberStyle);
        append(&mut model, id, "explicit automatic", format);
        assert_eq!(labels(&model), ["V.", "6."]);
        let saved = model.list_definition(id).unwrap().clone();
        let mut restored = RichDocModel::new();
        let fresh = restored.create_list_instance_with_definition(saved);
        append(
            &mut restored,
            fresh,
            "fresh file identity",
            Default::default(),
        );
        assert_ne!(id, fresh);
        assert_eq!(labels(&restored), ["V."]);
    }
    #[test]
    fn one_definition_drives_body_original_cells_levels_and_independent_region_scopes() {
        let mut model = RichDocModel::new();
        let mut original = definition(5, NumberStyle::UpperRoman);
        original.levels[1] = DocListLevel {
            start: std::num::NonZeroU32::new(3).unwrap(),
            format: NumberStyle::LowerAlpha,
        };
        let id = model.create_list_instance_with_definition(original.clone());
        append(&mut model, id, "body", Default::default());
        model.push_table(1, 1);
        let mut cell = StyledParagraphCell::with_text("cell", RichStyle::plain());
        cell.paras[0].props = ParagraphProps {
            list: ListStyle::Numbered,
            list_instance: Some(id),
            ..Default::default()
        };
        assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
        append(&mut model, id, "tail", Default::default());
        model
            .push_stored_paragraph(
                StyledString::with_text("nested", RichStyle::plain()),
                ParagraphProps {
                    list: ListStyle::Numbered,
                    list_instance: Some(id),
                    list_level: 1,
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap();
        let region = model
            .create_region(vec![RegionParagraphContent {
                text: StyledString::with_text("header", RichStyle::plain()),
                props: ParagraphProps {
                    list: ListStyle::Numbered,
                    list_instance: Some(id),
                    ..Default::default()
                },
                ..Default::default()
            }])
            .unwrap();
        model
            .set_page_region(
                PageRegionRole::Header,
                Some(PageRegionBinding {
                    region,
                    settings: Default::default(),
                }),
            )
            .unwrap();
        let base = crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0));
        let mut index = crate::DocLayoutIndex::new();
        index.relayout(&model, &base, 400.0);
        assert_eq!(index.entries()[0].marker.as_ref().unwrap().0, "V.");
        let crate::BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
            panic!("table")
        };
        assert_eq!(rows[0].cells[0].paras[0].marker.as_ref().unwrap().0, "VI.");
        assert_eq!(index.entries()[2].marker.as_ref().unwrap().0, "VII.");
        assert_eq!(index.entries()[3].marker.as_ref().unwrap().0, "c.");
        assert_eq!(
            index.page_regions().sources[&region]
                .as_ref()
                .unwrap()
                .entries[0]
                .marker
                .as_ref()
                .unwrap()
                .0,
            "V."
        );
        let before = model.clone();
        model
            .set_list_definition(id, definition(8, NumberStyle::Decimal))
            .unwrap();
        index.relayout(&model, &base, 400.0);
        assert_eq!(index.entries()[0].marker.as_ref().unwrap().0, "8.");
        assert_eq!(
            index.page_regions().sources[&region]
                .as_ref()
                .unwrap()
                .entries[0]
                .marker
                .as_ref()
                .unwrap()
                .0,
            "8."
        );
        model.restore(&before);
        index.relayout(&model, &base, 400.0);
        assert_eq!(index.entries()[0].marker.as_ref().unwrap().0, "V.");
        assert_eq!(
            index.page_regions().sources[&region]
                .as_ref()
                .unwrap()
                .entries[0]
                .marker
                .as_ref()
                .unwrap()
                .0,
            "V."
        );
    }
}

#[cfg(all(test, feature = "skia"))]
mod marker_geometry_checks {
    use super::*;
    use crate::{DocEditState, DocHistory, SnapshotSource};
    use openapp_paint::Paragraph as _;
    fn point(model: &RichDocModel, block: usize) -> DocSelection {
        DocSelection::new(DocAddress::Document {
            block: model.block(block).id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
    }
    // SEAM-TEST-TAXONOMY: cell=D3 × L3; kind=ship-gate; mechanism=one native paragraph carrier drives body, cell and region markers with source-owned text origins
    #[test]
    fn g181_marker_geometry_is_shared_across_native_stories() {
        openapp_test_worker::on_main(|| {
            let mut model = RichDocModel::new();
            let geometry = ListMarkerGeometry::new(-24.);
            let props = ParagraphProps::default()
                .with_list(ListStyle::Numbered)
                .with_indents(ParagraphIndents::default().with_left(20.))
                .with_list_marker(Some(geometry));
            model.push_paragraph(
                "Native body text wraps independently of its marker",
                RichStyle::plain(),
            );
            model.set_paragraph_props(0, props);
            model.push_table(1, 1);
            let mut cell = StyledParagraphCell::with_text("Native cell", RichStyle::plain());
            cell.paras[0].props = props;
            assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell));
            let region = model
                .create_region(vec![RegionParagraphContent::default()
                    .with_text(StyledString::with_text("Native header", RichStyle::plain()))
                    .with_props(props)])
                .unwrap();
            model
                .set_page_region(PageRegionRole::Header, Some(PageRegionBinding::new(region)))
                .unwrap();
            let mut index = crate::DocLayoutIndex::new();
            let base = crate::TextStyle::plain(14., openapp_paint::Color::rgb(0, 0, 0));
            index.relayout(&model, &base, 240.);
            let body = &index.entries()[0];
            let crate::BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
                panic!("native table");
            };
            let cell = &rows[0].cells[0].paras[0];
            let region = &index.page_regions().sources[&region]
                .as_ref()
                .unwrap()
                .entries[0];
            for (text, marker) in [
                (body.indent, body.marker_origin_x()),
                (cell.indent, cell.marker_origin_x()),
                (region.indent, region.marker_origin_x()),
            ] {
                assert_eq!(text, 48.);
                assert_eq!(marker, 24.);
            }
            let advance = body.marker.as_ref().unwrap().1.intrinsic_size().width;
            for (alignment, fraction) in [
                (ListMarkerAlignment::Center, 0.5),
                (ListMarkerAlignment::Right, 1.),
            ] {
                model.edit_paragraphs(
                    point(&model, 0),
                    DocParagraphEdit::ListMarkerGeometry(Some(geometry.with_alignment(alignment))),
                );
                index.relayout(&model, &base, 240.);
                assert!(
                    (index.entries()[0].marker_origin_x() - (24. - advance * fraction)).abs()
                        < 0.001
                );
                assert_eq!(index.entries()[0].indent, 48.);
            }
        });
    }
    // SEAM-TEST-TAXONOMY: cell=D3 × L3; kind=ship-gate; mechanism=existing direct formatting, history, rich clipboard and stored paragraph carriers retain independent marker intent
    #[test]
    fn g181_marker_source_inheritance_clipboard_and_history_keep_one_owner() {
        let mut model = RichDocModel::new();
        model.push_paragraph("Editable list", RichStyle::plain());
        let geometry = ListMarkerGeometry::new(-24.).with_alignment(ListMarkerAlignment::Right);
        let mut style = DocParagraphStyle::new("Imported list".into());
        style.paragraph = ParagraphProps::default()
            .with_list(ListStyle::Numbered)
            .with_list_marker(Some(geometry));
        let style = model.create_paragraph_style(style).unwrap();
        let selection = point(&model, 0);
        model.bind_paragraph_style(selection, Some(&style)).unwrap();
        assert_eq!(
            model.paragraph(0).effective_props().list_marker,
            Some(geometry)
        );
        let state = DocEditState {
            selection,
            body_return: selection.caret,
            selected_atomic: None,
            region_occurrence: None,
        };
        let mut history = DocHistory::new();
        history.snapshot_state(&model, state, SnapshotSource::Structural);
        assert!(model.edit_paragraphs(selection, DocParagraphEdit::ListMarkerGeometry(None)));
        assert_eq!(model.paragraph(0).effective_props().list_marker, None);
        assert!(history.undo_state(&mut model, state).is_some());
        assert_eq!(
            model.paragraph(0).effective_props().list_marker,
            Some(geometry)
        );
        assert!(history.redo_state(&mut model, state).is_some());
        let mut fields = ParagraphStyleFields::EMPTY;
        fields.insert(ParagraphStyleField::ListMarkerGeometry);
        model.clear_paragraph_overrides(selection, fields).unwrap();
        assert_eq!(
            model.paragraph(0).effective_props().list_marker,
            Some(geometry)
        );
        let selection = DocSelection::new(DocAddress::Document {
            block: model.block(0).id(),
            pos: BytePos(13),
            affinity: Affinity::Downstream,
        })
        .with_anchor(Some(point(&model, 0).caret));
        let clip = model.slice_selection(selection).unwrap();
        let mut target = RichDocModel::new();
        let at = point(&target, 0);
        target
            .paste_special(at, DocPaste::SourceParagraphs(&clip))
            .unwrap();
        assert_eq!(
            target.paragraph(0).effective_props().list_marker,
            Some(geometry)
        );
    }
}
