//! Shared native page-region preparation through the common paragraph policy.
//! Bound region sources share the existing body/cell resource context and GC.
//! Ordinary region paragraphs carry no table-header rows.
use super::*;
use crate::{PageRegionBinding, PageRegionOverride, PageRegionRole, RegionId};
use std::collections::BTreeMap;

#[derive(Clone)]
pub(crate) struct PreparedRegion {
    pub(crate) entries: Rc<[BlockLayout]>,
    pub(crate) height: f32,
    pub(crate) width: f32,
}
#[derive(Clone)]
pub(crate) struct PreparedNoteSource {
    pub(crate) reference: crate::rich_doc::NativeNoteReference,
    pub(crate) region: Result<PreparedRegion, ()>,
    pub(crate) mark: fields::FieldMetrics,
}
#[derive(Default, Clone)]
pub(crate) struct RegionPreparation {
    // Derived layout cache only. Native source identity/version remains model-owned.
    key: Option<RegionShapeKey>,
    pub(crate) sources: BTreeMap<RegionId, Result<PreparedRegion, ()>>,
    pub(crate) bindings: [Option<PageRegionBinding>; 2],
    pub(crate) overrides: [[PageRegionOverride; 2]; 3],
    pub(crate) activation: crate::PageRegionActivation,
    pub(crate) notes: Vec<PreparedNoteSource>,
    pub(crate) note_policy: crate::DocNotePolicy,
}
#[derive(PartialEq, Clone)]
struct RegionShapeKey {
    note_model_version: Option<u64>,
    note_metrics: Vec<(crate::DocNoteId, fields::FieldMetrics)>,
    sources: Vec<(RegionId, u64)>,
    bindings: [Option<PageRegionBinding>; 2],
    overrides: [[PageRegionOverride; 2]; 3],
    activation: crate::PageRegionActivation,
    width: f32,
    gap: f32,
    base: TextStyle,
    direction: Direction,
    font_generation: u64,
}
impl DocLayoutIndex {
    pub(crate) fn page_regions(&self) -> &RegionPreparation {
        &self.regions
    }
    // Existing common sync_resources calls this ONLY when actual native font/
    // object/embed context changes. No independent resource generation owner.
    pub(super) fn invalidate_region_resources(&mut self) {
        self.regions.key = None;
    }

    pub(super) fn sync_regions(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        width: f32,
        objects: Option<&dyn DocObjectRenderer>,
        mut fields: Option<&mut fields::FieldMeasurePass<'_>>,
    ) {
        let (bindings, overrides) = model.page_region_bindings();
        let mut sources = Vec::new();
        let note_references = model.native_note_references().unwrap_or_default();
        let note_metrics: Vec<_> = note_references
            .iter()
            .map(|r| {
                (
                    r.source.id(),
                    fields.as_deref().map_or(
                        fields::FieldMetrics {
                            width: 0.0,
                            ascent: 0.0,
                            descent: 0.0,
                        },
                        |fields| fields.note_mark_metrics(r.source.id()),
                    ),
                )
            })
            .collect();
        for id in model.prepared_story_sources() {
            let source = model.region(id).expect("native potential binding source");
            sources.push((source.id(), source.version()));
        }
        sources.sort_unstable();
        let key = RegionShapeKey {
            note_model_version: (!note_references.is_empty()).then_some(model.version()),
            note_metrics: note_metrics.clone(),
            sources,
            bindings,
            overrides,
            activation: model.page_region_activation(),
            width,
            gap: self.block_gap,
            base: base.clone(),
            direction: self.window_direction,
            font_generation: crate::font_install_generation(),
        };
        if self.regions.key.as_ref() == Some(&key) {
            return;
        }
        let mut prepared = BTreeMap::new();
        for &(id, _) in &key.sources {
            let source = model.region(id).expect("native binding source");
            let prefix = note_references
                .iter()
                .find(|r| r.source.region_id() == id)
                .map_or(0.0, |reference| {
                    note_metrics
                        .iter()
                        .find(|(note, _)| *note == reference.source.id())
                        .map_or(0.0, |(_, mark)| mark.width)
                        + model.note_policy().layout.mark_gap
                });
            let width = width - prefix;
            if !width.is_finite() || width <= 0.0 {
                prepared.insert(id, Err(()));
                continue;
            }
            let mut entries = Vec::with_capacity(source.paragraphs().len());
            let mut counters = ListCounters::default();
            let mut stack = ParagraphStack::new(self.block_gap, StackOrder::Linear);
            let mut finite = width.is_finite() && width > 0.0;
            for paragraph in source.paragraphs() {
                let props = list_definition_props(model, paragraph.props(), paragraph.formatting());
                let shape = self.prepare_story_paragraph(
                    paragraph.text(),
                    paragraph.props(),
                    paragraph.formatting(),
                    base,
                    width,
                    NativeStoryInputs {
                        objects,
                        origin: Some(crate::DocAddress::Region {
                            region: id,
                            block: paragraph.id(),
                            pos: crate::BytePos(0),
                            affinity: crate::Affinity::Downstream,
                        }),
                        fields: fields.as_deref_mut(),
                        prepared: None,
                    },
                );
                let marker = list_marker_text(
                    &mut counters,
                    Some(props),
                    props.list_instance.and_then(|id| model.list_definition(id)),
                )
                .map(|text| {
                    let marker = Self::shape_list_marker(
                        &self.engine,
                        &text,
                        &shape.marker_style,
                        props,
                        shape.natural_ratio,
                        self.window_direction,
                    );
                    (text, marker)
                });
                let height = shape.shaped.height();
                let (y, transition) = stack.push(shape.spacing, height);
                let transition = transition.with_pagination(shape.pagination);
                finite &= y.is_finite()
                    && height.is_finite()
                    && height >= 0.0
                    && !self.object_cache.has_non_finite_measure(&shape.object_ids);
                entries.push(BlockLayout {
                    embed_size: None,
                    id: paragraph.id(),
                    para_version: paragraph.version(),
                    y,
                    height,
                    transition,
                    indent: shape.indent,
                    marker,
                    list_marker: props.list_marker,
                    kind: BlockLayoutKind::Paragraph(Rc::new(shape.shaped)),
                    object_ids: shape.object_ids,
                    table_header_rows: 0,
                    table_rule: 0.0,
                });
            }
            let y = stack.finish();
            finite &= y.is_finite();
            prepared.insert(
                id,
                if finite {
                    Ok(PreparedRegion {
                        entries: entries.into(),
                        height: y,
                        width,
                    })
                } else {
                    Err(())
                },
            );
        }
        self.regions.notes = note_references
            .into_iter()
            .map(|reference| {
                let region = prepared
                    .get(&reference.source.region_id())
                    .cloned()
                    .unwrap_or(Err(()));
                let mark = note_metrics
                    .iter()
                    .find(|(id, _)| *id == reference.source.id())
                    .map_or(
                        fields::FieldMetrics {
                            width: 0.0,
                            ascent: 0.0,
                            descent: 0.0,
                        },
                        |(_, mark)| *mark,
                    );
                PreparedNoteSource {
                    reference,
                    region,
                    mark,
                }
            })
            .collect();
        self.regions.note_policy = model.note_policy();
        self.regions.sources = prepared;
        self.regions.bindings = bindings;
        self.regions.overrides = overrides;
        self.regions.activation = model.page_region_activation();
        self.regions.key = Some(key);
    }
}

/// Width-qualified immutable region inputs for an original section boundary.
#[derive(Clone)]
pub(crate) struct PreparedSection {
    pub(crate) block: crate::BlockId,
    pub(crate) break_kind: crate::DocSectionBreak,
    pub(crate) blank_regions: crate::DocSectionBlankRegions,
    pub(crate) first_region_page: crate::DocSectionFirstRegionPage,
    pub(crate) setup: crate::PageSetup,
    pub(crate) regions: RegionPreparation,
}
impl RegionPreparation {
    pub(crate) fn binding_at_section(
        &self,
        page: usize,
        first: usize,
        role: PageRegionRole,
    ) -> Option<PageRegionBinding> {
        RichDocModel::resolve_region_binding_in(
            &self.bindings,
            &self.overrides,
            self.activation,
            role,
            page,
            page == first,
        )
    }
}
impl DocLayoutIndex {
    pub(super) fn prepare_flow_sections(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        objects: Option<&dyn DocObjectRenderer>,
        mut fields: Option<&mut fields::FieldMeasurePass<'_>>,
    ) -> Vec<PreparedSection> {
        let global = self.regions.clone();
        let mut result = Vec::new();
        for resolved in model.resolved_section_sources() {
            let source = resolved.source;
            let crate::DocAddress::Document { block, .. } = source.start else {
                continue;
            };
            let setup = source.properties.page_setup;
            self.sync_regions(
                model,
                base,
                setup.content_width(),
                objects,
                fields.as_deref_mut(),
            );
            let mut regions = self.regions.clone();
            regions.bindings = resolved.bindings;
            regions.overrides = resolved.overrides;
            regions.activation = source.properties.region_activation;
            result.push(PreparedSection {
                block,
                break_kind: source.properties.break_kind,
                blank_regions: source.properties.blank_regions,
                first_region_page: source.properties.first_region_page,
                setup,
                regions,
            });
        }
        self.regions = global;
        result
    }
}
