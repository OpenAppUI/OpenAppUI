//! G183–G187 witnesses over the canonical native source and layout owners.
use super::*;
fn point(model: &RichDocModel, index: usize) -> DocSelection {
    DocSelection {
        caret: DocAddress::Document {
            block: model.block(index).id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        },
        anchor: None,
    }
}
fn named(name: &str, paragraph: ParagraphProps) -> DocParagraphStyle {
    DocParagraphStyle {
        name: name.into(),
        paragraph,
        character: RichStyle::plain(),
        tab_stops: crate::ParagraphTabs::default(),
    }
}
fn fields(values: &[ParagraphStyleField]) -> ParagraphStyleFields {
    let mut mask = ParagraphStyleFields::EMPTY;
    for &f in values {
        mask.insert(f);
    }
    mask
}
#[test]
fn g183_selective_clear_restores_inheritance_without_losing_list_or_indents() {
    let mut model = RichDocModel::new();
    let list = model.create_list_instance();
    let id = model
        .create_paragraph_style(named(
            "Roman",
            (crate::ParagraphProps::default()).with_number_style(NumberStyle::UpperRoman),
        ))
        .unwrap();
    let direct = fields(&[ParagraphStyleField::NumberStyle]);
    let block = model
        .push_stored_paragraph(
            StyledString::with_text("item", RichStyle::plain()),
            (crate::ParagraphProps::default())
                .with_list(ListStyle::Numbered)
                .with_list_instance(Some(list))
                .with_list_start(std::num::NonZeroU32::new(5))
                .with_indents(ParagraphIndents {
                    left: 30.0,
                    right: 8.0,
                    first_line: -12.0,
                }),
            ParagraphFormatting {
                named_style: Some(model.paragraph_style_binding(&id).unwrap()),
                direct,
                ..Default::default()
            },
        )
        .unwrap();
    let at = DocSelection {
        caret: DocAddress::Document {
            block,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        },
        anchor: None,
    };
    let index = model.blocks().position(|p| p.id() == block).unwrap();
    let before = model.paragraph(index).props();
    assert_eq!(
        model.paragraph(index).effective_props().number_style,
        NumberStyle::Auto
    );
    assert_eq!(model.clear_paragraph_overrides(at, direct), Ok(true));
    assert_eq!(
        model.paragraph(index).effective_props().number_style,
        NumberStyle::UpperRoman
    );
    assert_eq!(model.paragraph(index).props(), before);
    let version = model.version();
    assert_eq!(model.clear_paragraph_overrides(at, direct), Ok(false));
    assert_eq!(
        model.clear_paragraph_overrides(at, ParagraphStyleFields::EMPTY),
        Ok(false)
    );
    assert_eq!(model.version(), version);
}
#[test]
fn g186_components_inherit_live_parent_and_selective_zero_clear_preserves_siblings() {
    let mut m = RichDocModel::new();
    let mut parent = named(
        "parent",
        (crate::ParagraphProps::default())
            .with_indents(ParagraphIndents {
                left: 20.0,
                right: 30.0,
                first_line: 10.0,
            })
            .with_spacing(ParagraphSpacing {
                before: 8.0,
                after: 12.0,
            }),
    );
    let p = m.create_paragraph_style(parent.clone()).unwrap();
    let c = m
        .create_paragraph_style(named(
            "child",
            (crate::ParagraphProps::default())
                .with_indents(ParagraphIndents {
                    left: 40.0,
                    ..Default::default()
                })
                .with_spacing(ParagraphSpacing {
                    before: 4.0,
                    ..Default::default()
                }),
        ))
        .unwrap();
    m.set_paragraph_style_relations(
        &c,
        DocParagraphStyleRelations {
            parent: Some(p.clone()),
            paragraph_fields: fields(&[
                ParagraphStyleField::IndentLeft,
                ParagraphStyleField::SpaceBefore,
            ]),
            ..Default::default()
        },
    )
    .unwrap();
    let at = point(&m, 0);
    m.bind_paragraph_style(at, Some(&c)).unwrap();
    let old = m.paragraph_style_binding(&c).unwrap();
    assert_eq!(
        m.paragraph(0).effective_props().indents,
        ParagraphIndents {
            left: 40.0,
            right: 30.0,
            first_line: 10.0
        }
    );
    parent.paragraph.indents.right = 36.0;
    parent.paragraph.spacing.after = 20.0;
    m.update_paragraph_style(&p, parent).unwrap();
    assert_eq!(
        m.paragraph(0).effective_props().spacing,
        ParagraphSpacing {
            before: 4.0,
            after: 20.0
        }
    );
    assert_eq!(m.paragraph(0).effective_props().indents.right, 36.0);
    assert_eq!(old.definition().paragraph.indents.right, 30.0);
    assert!(m.edit_paragraphs(at, DocParagraphEdit::IndentRight(0.0)));
    assert_eq!(m.paragraph(0).effective_props().indents.right, 0.0);
    m.clear_paragraph_overrides(at, fields(&[ParagraphStyleField::IndentRight]))
        .unwrap();
    assert_eq!(
        m.paragraph(0).effective_props().indents,
        ParagraphIndents {
            left: 40.0,
            right: 36.0,
            first_line: 10.0
        }
    );
    m.edit_paragraphs(
        at,
        DocParagraphEdit::Indents(ParagraphIndents {
            left: 15.0,
            right: 25.0,
            first_line: -5.0,
        }),
    );
    m.clear_paragraph_overrides(at, fields(&[ParagraphStyleField::IndentLeft]))
        .unwrap();
    assert_eq!(
        m.paragraph(0).effective_props().indents,
        ParagraphIndents {
            left: 40.0,
            right: 25.0,
            first_line: -5.0
        }
    );
}
#[test]
fn g186_tab_overlay_retains_tombstones_and_parent_interval() {
    use crate::{ParagraphTabEdit as E, ParagraphTabs as T, TabAlignment, TabLeader, TabStop};
    let stop = |position| TabStop {
        position,
        alignment: TabAlignment::Leading,
        leader: TabLeader::None,
    };
    let mut m = RichDocModel::new();
    let mut parent = named("p", Default::default());
    parent.tab_stops = T::new([stop(96.0)], Some(60.0));
    let p = m.create_paragraph_style(parent.clone()).unwrap();
    let mut child = named("c", Default::default());
    child.tab_stops = T::overlay([E::Set(stop(192.0)), E::Clear(144.0)], None);
    let c = m.create_paragraph_style(child).unwrap();
    m.set_paragraph_style_relations(
        &c,
        DocParagraphStyleRelations {
            parent: Some(p.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let positions = |m: &RichDocModel| {
        m.paragraph_style_binding(&c)
            .unwrap()
            .definition()
            .tab_stops
            .stops()
            .iter()
            .map(|s| s.position)
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&m), [96.0, 192.0]);
    parent.tab_stops = T::new([stop(96.0), stop(144.0), stop(240.0)], Some(72.0));
    m.update_paragraph_style(&p, parent).unwrap();
    assert_eq!(positions(&m), [96.0, 192.0, 240.0]);
    let binding = m.paragraph_style_binding(&c).unwrap();
    assert_eq!(binding.definition().tab_stops.interval(), Some(72.0));
    assert!(matches!(
        binding
            .authored_definition()
            .tab_stops
            .overlay_edits()
            .unwrap()[0],
        E::Clear(144.0)
    ));
    assert_eq!(
        T::overlay([], None).resolved_over(&binding.definition().tab_stops),
        binding.definition().tab_stops
    );
    assert!(T::new([], None)
        .resolved_over(&binding.definition().tab_stops)
        .stops()
        .is_empty());
}
#[cfg(feature = "skia")]
#[test]
fn g184_virtual_parent_policy_is_opt_in_and_uses_definition_starts() {
    fn markers(policy: DocListCounterPolicy, levels: &[u8], starts: [u32; 3]) -> Vec<String> {
        let mut m = RichDocModel::new();
        let mut definition = DocListDefinition {
            counter_policy: policy,
            ..Default::default()
        };
        for (index, (start, format)) in starts
            .into_iter()
            .zip([
                NumberStyle::Decimal,
                NumberStyle::UpperAlpha,
                NumberStyle::LowerRoman,
            ])
            .enumerate()
        {
            definition.levels[index] = DocListLevel {
                start: std::num::NonZeroU32::new(start).unwrap(),
                format,
            };
        }
        let id = m.create_list_instance_with_definition(definition);
        for &level in levels {
            m.push_stored_paragraph(
                StyledString::with_text("item", RichStyle::plain()),
                (crate::ParagraphProps::default())
                    .with_list(ListStyle::Numbered)
                    .with_list_level(level)
                    .with_list_instance(Some(id)),
                Default::default(),
            )
            .unwrap();
        }
        let mut index = crate::DocLayoutIndex::new();
        index.relayout(
            &m,
            &crate::TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
            400.0,
        );
        index
            .entries()
            .iter()
            .filter_map(|e| e.marker.as_ref().map(|(s, _)| s.clone()))
            .collect()
    }
    assert_eq!(
        markers(DocListCounterPolicy::Native, &[0, 2, 1], [1, 1, 1]),
        ["1.", "i.", "A."]
    );
    assert_eq!(
        markers(DocListCounterPolicy::WordDefault, &[0, 2, 1], [1, 1, 1]),
        ["1.", "i.", "B."]
    );
    assert_eq!(
        markers(
            DocListCounterPolicy::WordDefault,
            &[0, 1, 2, 0, 2, 1],
            [5, 3, 9]
        ),
        ["5.", "C.", "ix.", "6.", "ix.", "D."]
    );
}
#[test]
fn g185_reference_options_survive_graph_restore_and_native_clipboard() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "target");
    let anchor = m.create_bookmark("target", point(&m, 0).caret).unwrap();
    let source = m.push_paragraph("", RichStyle::plain());
    let at = DocSelection {
        caret: DocAddress::Document {
            block: source,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        },
        anchor: None,
    };
    let options = DocPageReferenceOptions {
        display: DocPageReferenceDisplay::Relative,
        number_format: Some(NumberStyle::UpperRoman),
        interaction: DocFieldInteraction::Hyperlink,
    };
    let (after, object) = m
        .insert_page_reference_with_options(at, anchor, options)
        .unwrap();
    let graph = m.target_graph();
    m.restore_target_graph(&graph).unwrap();
    assert_eq!(m.page_reference_options(at.caret), Some(options));
    assert_eq!(m.object_at_address(at.caret).unwrap().0, object);
    assert_eq!(
        m.field_reference_target(at.caret),
        Some(Ok(point(&m, 0).caret))
    );
    let clip = m
        .slice_selection(DocSelection {
            anchor: Some(at.caret),
            caret: after.caret,
        })
        .unwrap();
    let mut foreign = RichDocModel::new();
    let dest = point(&foreign, 0);
    foreign.paste_selection(dest, &clip).unwrap();
    assert_eq!(foreign.page_reference_options(dest.caret), Some(options));
    assert!(
        foreign.field_reference_target(dest.caret).unwrap().is_err(),
        "a foreign pasted source cannot borrow an equal numeric anchor"
    );
}

#[test]
fn g186_last_component_clear_never_promotes_unowned_raw_values() {
    let mut m = RichDocModel::new();
    let style = m
        .create_paragraph_style(named(
            "parent",
            (crate::ParagraphProps::default()).with_indents(ParagraphIndents {
                left: 20.0,
                right: 30.0,
                first_line: 10.0,
            }),
        ))
        .unwrap();
    let mask = fields(&[ParagraphStyleField::IndentLeft]);
    let raw = (crate::ParagraphProps::default()).with_indents(ParagraphIndents {
        left: 40.0,
        right: 999.0,
        first_line: 888.0,
    });
    let block = m
        .push_stored_paragraph(
            StyledString::with_text("text", RichStyle::plain()),
            raw,
            ParagraphFormatting {
                named_style: Some(m.paragraph_style_binding(&style).unwrap()),
                direct: mask,
                ..Default::default()
            },
        )
        .unwrap();
    let i = m.blocks().position(|p| p.id() == block).unwrap();
    let at = point(&m, i);
    assert_eq!(
        m.paragraph(i).effective_props().indents,
        ParagraphIndents {
            left: 40.0,
            right: 30.0,
            first_line: 10.0
        }
    );
    m.clear_paragraph_overrides(at, mask).unwrap();
    assert_eq!(
        m.paragraph(i).props().indents.right,
        999.0,
        "unrelated raw source survives"
    );
    assert_eq!(
        m.paragraph(i).effective_props().indents,
        ParagraphIndents {
            left: 20.0,
            right: 30.0,
            first_line: 10.0
        }
    );
    assert!(m
        .paragraph(i)
        .formatting()
        .direct
        .uses_components(ParagraphStyleField::Indents));
    let version = m.version();
    assert_eq!(m.clear_paragraph_overrides(at, mask), Ok(false));
    assert_eq!(m.version(), version);
    m.clear_paragraph_overrides(at, ParagraphStyleFields::ALL)
        .unwrap();
    let version = m.version();
    assert_eq!(
        m.clear_paragraph_overrides(at, ParagraphStyleFields::ALL),
        Ok(false)
    );
    assert_eq!(m.version(), version);
}

#[test]
fn g186_root_overlay_captured_binding_keeps_raw_instructions_after_adoption() {
    use crate::{ParagraphTabEdit, ParagraphTabs};
    let mut source = RichDocModel::new();
    let mut definition = named("root overlay", Default::default());
    definition.tab_stops = ParagraphTabs::overlay([ParagraphTabEdit::Clear(96.0)], None);
    let id = source.create_paragraph_style(definition).unwrap();
    let binding = source.paragraph_style_binding(&id).unwrap();
    assert_eq!(
        binding.authored_definition().tab_stops.overlay_edits(),
        Some(&[ParagraphTabEdit::Clear(96.0)][..])
    );
    assert!(binding.definition().tab_stops.overlay_edits().is_none());
    drop(source);
    let mut target = RichDocModel::new();
    target
        .push_stored_paragraph(
            StyledString::with_text("text", RichStyle::plain()),
            Default::default(),
            ParagraphFormatting {
                named_style: Some(binding),
                ..Default::default()
            },
        )
        .unwrap();
    let binding = target
        .paragraph(0)
        .formatting()
        .named_style
        .as_ref()
        .unwrap();
    assert_eq!(
        binding.authored_definition().tab_stops.overlay_edits(),
        Some(&[ParagraphTabEdit::Clear(96.0)][..])
    );
}

#[test]
fn g230_closed_story_clone_retains_internal_external_native_targets_and_refuses_foreign_receipts() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body target");
    let section = m
        .create_section(point(&m, 0).caret, Default::default())
        .unwrap();
    let external = m.create_bookmark("body", point(&m, 0).caret).unwrap();
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("story target", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let at = m
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let internal = m.create_bookmark("story", at).unwrap();
    let mut insertion = m
        .address_of(ResolvedDocAddress::Region {
            region,
            paragraph: 0,
            pos: BytePos(12),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    for target in [internal, external] {
        insertion = m
            .insert_field_selection(
                DocSelection {
                    caret: insertion,
                    anchor: None,
                },
                crate::DocFieldKind::PageReference(target),
            )
            .unwrap()
            .0
            .caret;
    }
    let source = m.region_source(region).unwrap();
    let binding = |source| DocSectionStoryBinding {
        section: section.clone(),
        role: PageRegionRole::Footer,
        variant: None,
        source,
        settings: Default::default(),
    };
    let copied = m
        .author_section_stories(DocSectionStoryPlan {
            sources: vec![DocSectionStorySource::Clone(source.clone())],
            bindings: vec![binding(0)],
        })
        .unwrap()[0]
        .clone();
    let clone = m.region(copied.id()).unwrap();
    assert_ne!(
        clone.paragraphs()[0].id(),
        m.region(region).unwrap().paragraphs()[0].id()
    );
    let original_objects: Vec<_> = m.region(region).unwrap().paragraphs()[0]
        .text()
        .objects()
        .map(|(id, _, _)| id)
        .collect();
    let objects: Vec<_> = clone.paragraphs()[0].text().objects().collect();
    assert!(objects
        .iter()
        .all(|(id, _, _)| !original_objects.contains(id)));
    let refs: Vec<_> = objects
        .iter()
        .map(|(_, pos, _)| {
            m.address_of(ResolvedDocAddress::Region {
                region: copied.id(),
                paragraph: 0,
                pos: *pos,
                affinity: Affinity::Downstream,
            })
            .unwrap()
        })
        .collect();
    let internal_clone = m.field_reference_target(refs[0]).unwrap().unwrap();
    assert!(matches!(internal_clone,DocAddress::Region{region:r,..}if r==copied.id()));
    assert_eq!(
        m.field_reference_target(refs[1]).unwrap().unwrap(),
        point(&m, 0).caret
    );
    assert!(m.bookmark("story (copy 1)").is_some());
    let mut foreign = RichDocModel::new();
    let foreign = foreign
        .create_region(Vec::new())
        .map(|id| foreign.region_source(id).unwrap())
        .unwrap();
    let revision = m.version();
    let graph = m.target_graph();
    assert_eq!(
        m.author_section_stories(DocSectionStoryPlan {
            sources: vec![DocSectionStorySource::Clone(foreign)],
            bindings: vec![binding(0)]
        }),
        Err(DocSectionError::InvalidRegion)
    );
    assert_eq!(m.version(), revision);
    assert_eq!(m.target_graph(), graph);
    let same = m
        .author_section_stories(DocSectionStoryPlan {
            sources: vec![DocSectionStorySource::Existing(copied.clone())],
            bindings: vec![binding(0)],
        })
        .unwrap();
    assert_eq!(same, [copied]);
    assert_eq!(m.version(), revision);
    assert!(m
        .author_section_stories(DocSectionStoryPlan {
            sources: vec![DocSectionStorySource::Blank],
            bindings: vec![binding(1)]
        })
        .is_err());
    assert_eq!(m.version(), revision);
}

#[test]
fn g225_g227_g229_section_and_total_intent_survive_graph_clipboard_and_history() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "native source");
    let properties = DocSectionProperties {
        page_numbering: Some(DocSectionNumbering {
            start: DocSectionCounterStart::Continue,
            style: NumberStyle::LowerRoman,
        }),
        blank_regions: DocSectionBlankRegions::SuppressAutomaticPadding,
        ..Default::default()
    };
    let section = m
        .create_section(point(&m, 0).caret, properties.clone())
        .unwrap();
    let at = point(&m, 0).caret;
    let (after, _) = m
        .insert_total_pages_field(
            DocSelection {
                caret: at,
                anchor: None,
            },
            crate::DocFieldNumberFormat::OccurrencePrintedStyle,
        )
        .unwrap();
    assert_eq!(
        m.total_pages_format(at),
        Some(crate::DocFieldNumberFormat::OccurrencePrintedStyle)
    );
    let graph = m.target_graph();
    m.restore_target_graph(&graph).unwrap();
    assert_eq!(m.sections()[0].properties, properties);
    assert_eq!(
        m.total_pages_format(at),
        Some(crate::DocFieldNumberFormat::OccurrencePrintedStyle)
    );
    let end = DocAddress::Document {
        block: m.block(0).id(),
        pos: m.paragraph(0).len(),
        affinity: Affinity::Downstream,
    };
    let slice = m
        .slice_selection(DocSelection {
            caret: end,
            anchor: Some(at),
        })
        .unwrap();
    let mut recipient = RichDocModel::new();
    recipient.insert_slice(DocCaret::start(), &slice);
    assert_eq!(
        recipient.sections()[0].properties.page_numbering,
        properties.page_numbering
    );
    assert_eq!(
        recipient.sections()[0].properties.blank_regions,
        properties.blank_regions
    );
    assert_eq!(
        recipient.total_pages_format(point(&recipient, 0).caret),
        Some(crate::DocFieldNumberFormat::OccurrencePrintedStyle)
    );
    let state = crate::DocEditState {
        selection: after,
        body_return: after.caret,
        selected_atomic: None,
        region_occurrence: None,
    };
    let mut history = crate::DocHistory::new();
    history.snapshot_state(&m, state, crate::SnapshotSource::Structural);
    let current = m.sections()[0].id.clone();
    assert_ne!(section, current);
    m.remove_section(&current).unwrap();
    assert!(m.sections().is_empty());
    assert!(history.undo_state(&mut m, state).is_some());
    assert_eq!(m.sections()[0].properties, properties);
    assert!(history.redo_state(&mut m, state).is_some());
    assert!(m.sections().is_empty());
}
