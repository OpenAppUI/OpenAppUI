//! G188-G194 source, atomicity, native-shaping and provider seams.
use crate::*;
use openapp_geo::MemoEq as _;
use openapp_paint::Color;
fn paragraph_style(name: &str) -> DocParagraphStyle {
    DocParagraphStyle {
        name: name.into(),
        paragraph: Default::default(),
        tab_stops: Default::default(),
        character: RichStyle::plain(),
    }
}
fn character_style(name: &str) -> DocCharacterStyle {
    DocCharacterStyle {
        name: name.into(),
        character: RichStyle::plain(),
    }
}
fn address(m: &RichDocModel, block: usize, byte: usize) -> DocAddress {
    m.address_of(ResolvedDocAddress::Document {
        caret: DocCaret {
            block,
            pos: BytePos(byte),
        },
        affinity: Affinity::Downstream,
    })
    .unwrap()
}
fn selection(m: &RichDocModel, block: usize, len: usize) -> DocSelection {
    DocSelection {
        anchor: Some(address(m, block, 0)),
        caret: address(m, block, len),
    }
}
#[test]
fn g192_authored_neutral_then_binding_and_inherit_are_distinct() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "text");
    let selected = selection(&m, 0, 4);
    assert_eq!(
        m.edit_runs(
            selected,
            RunEdit::Flag {
                format: RunFormat::Underline,
                on: true
            }
        ),
        Some(true)
    );
    assert_eq!(
        m.edit_runs(
            selected,
            RunEdit::Flag {
                format: RunFormat::Underline,
                on: false
            }
        ),
        Some(true)
    );
    assert!(m
        .paragraph(0)
        .text()
        .style_at(BytePos(0))
        .direct
        .contains(RunStyleField::Underline));
    let mut value = character_style("linked");
    value.character.underline = true;
    let id = m.create_character_style(value).unwrap();
    m.bind_character_style(selected, Some(&id)).unwrap();
    assert!(!m.run_format(selected).unwrap().styles()[0].underline);
    let version = m.version();
    assert_eq!(
        m.edit_runs(
            selected,
            RunEdit::Flag {
                format: RunFormat::Underline,
                on: false
            }
        ),
        Some(false)
    );
    assert_eq!(m.version(), version);
    assert_eq!(
        m.edit_runs(selected, RunEdit::Inherit(RunStyleField::Underline)),
        Some(true)
    );
    assert!(m.run_format(selected).unwrap().styles()[0].underline);
    assert_eq!(RichStyle::plain().direct, RunStyleFields::EMPTY);
}
#[test]
fn g194_batch_rejects_overlap_and_bad_tail_before_any_write() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "p");
    let at = selection(&m, 0, 1);
    let version = m.version();
    for edits in [
        vec![
            DocParagraphEdit::IndentLeft(20.0),
            DocParagraphEdit::SpaceAfter(f32::NAN),
        ],
        vec![
            DocParagraphEdit::Indents(Default::default()),
            DocParagraphEdit::IndentLeft(10.0),
        ],
    ] {
        assert!(m
            .edit_paragraph_batch(
                at,
                &DocParagraphBatch {
                    edits,
                    tabs: DocParagraphTabChange::Set(ParagraphTabs::new([], Some(64.0)))
                }
            )
            .is_err());
        assert_eq!(m.version(), version);
        assert_eq!(m.paragraph(0).props().indents.left, 0.0);
        assert!(m.paragraph(0).formatting().tab_stops.is_none());
    }
    let plan = DocParagraphBatch {
        edits: vec![
            DocParagraphEdit::IndentLeft(20.0),
            DocParagraphEdit::SpaceBefore(6.0),
        ],
        tabs: DocParagraphTabChange::Set(ParagraphTabs::new([], Some(64.0))),
    };
    assert!(m.edit_paragraph_batch(at, &plan).unwrap());
    assert!(m.version() > version);
    assert!(m.paragraph(0).version() <= m.version());
    let version = m.version();
    assert!(!m.edit_paragraph_batch(at, &plan).unwrap());
    assert_eq!(m.version(), version);
    assert!(m
        .edit_paragraph_batch(
            at,
            &DocParagraphBatch {
                tabs: DocParagraphTabChange::Restore,
                ..Default::default()
            }
        )
        .unwrap());
}
#[test]
fn g191_family_links_final_cycles_and_failed_allocator_are_atomic() {
    let mut m = RichDocModel::new();
    let before = m.version();
    let mut plan = DocStyleFamilyPlan {
        paragraphs: vec![paragraph_style("P")],
        characters: vec![character_style("C")],
        paragraph_relations: vec![(
            DocParagraphStyleRef::Created(0),
            DocParagraphFamilyRelations {
                linked: Some(DocCharacterStyleRef::Created(0)),
                ..Default::default()
            },
        )],
        character_relations: vec![(
            DocCharacterStyleRef::Created(0),
            DocCharacterFamilyRelations {
                linked: Some(DocParagraphStyleRef::Created(0)),
                ..Default::default()
            },
        )],
        ..Default::default()
    };
    let result = m.author_style_family(&plan).unwrap();
    assert!(m.version() > before);
    assert_eq!(
        m.paragraph_style_relations(&result.paragraphs[0])
            .unwrap()
            .linked,
        Some(result.characters[0].clone())
    );
    let version = m.version();
    plan.paragraph_relations[0].1.parent = Some(DocParagraphStyleRef::Created(0));
    assert_eq!(m.author_style_family(&plan), Err(DocStyleError::Cycle));
    assert_eq!(m.version(), version);
    assert_eq!(m.paragraph_styles().count(), 1);
    assert_eq!(m.character_styles().count(), 1);
    let a = m.create_paragraph_style(paragraph_style("A")).unwrap();
    let b = m.create_paragraph_style(paragraph_style("B")).unwrap();
    m.set_paragraph_style_relations(
        &a,
        DocParagraphStyleRelations {
            parent: Some(b.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let plan = DocStyleFamilyPlan {
        paragraph_relations: vec![
            (
                DocParagraphStyleRef::Existing(b.clone()),
                DocParagraphFamilyRelations {
                    parent: Some(DocParagraphStyleRef::Existing(a.clone())),
                    ..Default::default()
                },
            ),
            (
                DocParagraphStyleRef::Existing(a.clone()),
                Default::default(),
            ),
        ],
        ..Default::default()
    };
    m.author_style_family(&plan).unwrap();
    assert_eq!(m.paragraph_style_relations(&a).unwrap().parent, None);
    assert_eq!(m.paragraph_style_relations(&b).unwrap().parent, Some(a));
}
#[test]
fn g190_defaults_keep_raw_roots_direct_neutral_and_snapshots() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "p");
    let p = m.create_paragraph_style(paragraph_style("Empty")).unwrap();
    let defaults = DocParagraphDefaults {
        paragraph: (crate::ParagraphProps::default())
            .with_align(TextAlign::End)
            .with_line_spacing(1.5),
        ..Default::default()
    };
    m.set_document_paragraph_defaults(Some(defaults.clone()))
        .unwrap();
    let old = m.clone();
    assert_eq!(m.paragraph(0).props().line_spacing, 1.0);
    assert_eq!(m.paragraph(0).effective_props().line_spacing, 1.5);
    let at = selection(&m, 0, 1);
    m.bind_paragraph_style(at, Some(&p)).unwrap();
    assert_eq!(m.paragraph_style(&p).unwrap().paragraph.line_spacing, 1.0);
    assert_eq!(m.paragraph(0).effective_props().line_spacing, 1.5);
    m.edit_paragraphs(at, DocParagraphEdit::LineSpacing(1.0));
    assert_eq!(m.paragraph(0).effective_props().line_spacing, 1.0);
    m.set_document_paragraph_defaults(Some(DocParagraphDefaults {
        paragraph: (crate::ParagraphProps::default()).with_line_spacing(2.0),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(m.paragraph(0).effective_props().line_spacing, 1.0);
    assert_eq!(old.paragraph(0).effective_props().line_spacing, 1.5);
    m.clear_paragraph_direct(at).unwrap();
    assert_eq!(m.paragraph(0).effective_props().line_spacing, 2.0);
    let clip = old.slice_selection(selection(&old, 0, 1)).unwrap();
    drop(old);
    drop(m);
    let mut destination = RichDocModel::new();
    destination
        .set_document_paragraph_defaults(Some(DocParagraphDefaults {
            paragraph: (crate::ParagraphProps::default()).with_line_spacing(3.0),
            ..Default::default()
        }))
        .unwrap();
    let start = DocSelection {
        caret: address(&destination, 0, 0),
        anchor: None,
    };
    destination
        .paste_special(start, DocPaste::SourceParagraphs(&clip))
        .unwrap();
    assert_eq!(
        destination.paragraph(0).effective_props().line_spacing,
        1.5,
        "source capture remains portable without changing destination defaults"
    );
    assert_eq!(
        destination
            .document_paragraph_defaults()
            .unwrap()
            .paragraph
            .line_spacing,
        3.0
    );
    let at = selection(&destination, 0, 1);
    destination.inherit_document_paragraph_defaults(at).unwrap();
    assert_eq!(destination.paragraph(0).effective_props().line_spacing, 3.0);
}
#[test]
fn g193_context_borders_do_not_author_cells_and_restore_native_fallback() {
    let mut m = RichDocModel::new();
    m.insert_table_after_block(0, 2, 2);
    let id = m.block(1).id();
    let red = DocCellBorder::Solid {
        color: Color::rgb(255, 0, 0),
        width: 2.0,
    };
    let mut cell = m.block(1).as_table().unwrap().cell_or_default(0, 0);
    cell.props.borders.top = red;
    assert!(m.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell));
    let raw = m.block(1).as_table().unwrap().cell_or_default(0, 0).props;
    let context = DocCellBorders {
        top: DocCellBorder::None,
        bottom: DocCellBorder::None,
        left: DocCellBorder::None,
        right: DocCellBorder::None,
    };
    m.set_table_border_defaults(id, Some(context)).unwrap();
    let table = m.block(1).as_table().unwrap();
    assert_eq!(table.cell_or_default(0, 0).props, raw);
    assert!(table.style_binding().is_none());
    assert!(table.border_segments().is_empty());
    assert_eq!(
        table
            .resolved_cell_props(openapp_model::CellAddr::new(0, 0))
            .unwrap()
            .borders
            .top,
        red
    );
    assert_eq!(
        table
            .resolved_cell_props(openapp_model::CellAddr::new(1, 1))
            .unwrap()
            .borders
            .top,
        DocCellBorder::None
    );
    m.set_table_border_defaults(id, None).unwrap();
    assert_eq!(
        m.block(1)
            .as_table()
            .unwrap()
            .resolved_cell_props(openapp_model::CellAddr::new(1, 1))
            .unwrap()
            .borders
            .top,
        DocCellBorder::Inherit
    );
}
#[test]
fn g188_source_roles_and_explicit_automatic_reset_use_one_projection() {
    let mut raw = RichStyle::plain();
    for (role, tag) in [
        (RunLanguageRole::Primary, "en-US"),
        (RunLanguageRole::EastAsian, "ja-JP"),
        (RunLanguageRole::Complex, "ar-SA"),
    ] {
        RunEdit::Language {
            role,
            language: Some(tag.parse().unwrap()),
        }
        .apply(&mut raw)
        .unwrap();
    }
    let tags: Vec<_> = raw
        .languages
        .spans("abc 日本 العربية देवनागरी")
        .into_iter()
        .filter_map(|(_, l)| l.map(ToString::to_string))
        .collect();
    assert!(
        tags.contains(&"en-US".into())
            && tags.contains(&"ja-JP".into())
            && tags.contains(&"ar-SA".into())
    );
    RunEdit::Language {
        role: RunLanguageRole::EastAsian,
        language: None,
    }
    .apply(&mut raw)
    .unwrap();
    let reset = raw.resolve();
    assert!(reset
        .explicit_off
        .contains(RunStyleField::EastAsianLanguage));
    assert!(reset
        .languages
        .spans_with_fields("日本", reset.explicit_off)[0]
        .1
        .is_none());
    assert!(raw.memo_eq(&raw));
    assert!(!raw.memo_eq(&RichStyle::plain()));
}
#[cfg(feature = "skia")]
#[test]
fn g189_native_pair_advances_obey_nominal_threshold_and_line_cache() {
    let mut fonts = FontCollection::new();
    fonts.register_font(
        &Font::from_bytes(include_bytes!("../test_fonts/NotoSerif-Regular.ttf")).unwrap(),
        "G189PairFace",
    );
    let engine = TextLayoutEngine::with_font_collection(fonts);
    let mut base = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    base.font_family = "G189PairFace".into();
    let width = |size, policy, script| {
        let items = [StyledLayoutItem::Text {
            text: "AV To AV To".into(),
            style: ResolvedRunStyle {
                size: Some(size),
                kerning: Some(policy),
                script,
                ..Default::default()
            },
        }];
        engine
            .layout_styled_items(&items, &base, 1000.0, crate::LayoutDirection::Ltr)
            .caret_rect(BytePos(11))
            .origin
            .x
    };
    for size in [19.0, 20.0, 21.0] {
        let disabled = width(size, KerningPolicy::Disabled, None);
        let enabled = width(size, KerningPolicy::MinimumSize(0.0), None);
        assert!(
            enabled < disabled - 0.1,
            "pinned font must demonstrate actual native pair adjustment"
        );
        let threshold = width(size, KerningPolicy::MinimumSize(20.0), None);
        assert!((threshold - if size < 20.0 { disabled } else { enabled }).abs() < 0.02);
    }
    assert!(
        width(
            20.0,
            KerningPolicy::MinimumSize(20.0),
            Some(ScriptPosition::Superscript)
        ) < width(
            20.0,
            KerningPolicy::Disabled,
            Some(ScriptPosition::Superscript)
        ) - 0.05
    );
}

#[derive(Default)]
struct LanguageProvider(std::sync::Mutex<Vec<(String, String)>>);
impl SpellCheckProvider for LanguageProvider {
    fn check_word(&self, word: &str, locale: &openapp_geo::Locale) -> WordVerdict {
        self.0
            .lock()
            .unwrap()
            .push((word.into(), locale.to_string()));
        if locale.to_string() == "fr-FR" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _: &str, locale: &openapp_geo::Locale, _: usize) -> Vec<String> {
        vec![locale.to_string()]
    }
    fn supports_locale(&self, locale: &openapp_geo::Locale) -> bool {
        locale.to_string() != "zz-ZZ"
    }
}
#[test]
fn g188_same_word_different_locales_and_language_only_edit_reject_stale_pass() {
    let provider = std::sync::Arc::new(LanguageProvider::default());
    let mut session = SpellSession::new("mot mot");
    session.install_provider(provider.clone());
    let spans = vec![
        SpellingLanguageSpan {
            range: 0..3,
            locale: "en-US".parse().unwrap(),
        },
        SpellingLanguageSpan {
            range: 4..7,
            locale: "fr-FR".parse().unwrap(),
        },
    ];
    let source = SpellingText::new("mot mot".into(), spans).unwrap();
    session.update_source(&source);
    let stale = session.begin_pass(openapp_geo::Locale::EN_US).unwrap();
    let replacement = SpellingText::new(
        "mot mot".into(),
        vec![SpellingLanguageSpan {
            range: 0..7,
            locale: "en-US".parse().unwrap(),
        }],
    )
    .unwrap();
    session.update_source(&replacement);
    assert!(!session.finish(stale.run()));
    let pass = session.begin_pass(openapp_geo::Locale::EN_US).unwrap();
    assert!(session.finish(pass.run()));
    assert!(session.spans().is_empty());
    session.update_source(&source);
    let pass = session.begin_pass(openapp_geo::Locale::EN_US).unwrap();
    assert!(session.finish(pass.run()));
    assert_eq!(session.spans(), vec![MisspelledSpan { start: 4, end: 7 }]);
    let calls = provider.0.lock().unwrap();
    assert!(
        calls.contains(&("mot".into(), "en-US".into()))
            && calls.contains(&("mot".into(), "fr-FR".into()))
    );
}
#[test]
fn g188_original_cell_and_region_projection_rejoins_exact_native_correction_selection() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "body");
    model.insert_table_after_block(0, 1, 1);
    let mut raw = RichStyle::plain();
    RunEdit::Language {
        role: RunLanguageRole::Primary,
        language: Some("fr-FR".parse().unwrap()),
    }
    .apply(&mut raw)
    .unwrap();
    let mut cell = StyledParagraphCell::default();
    cell.paras[0].text = StyledString::with_text("mot", raw.clone());
    assert!(model.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell));
    let region = model
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("mot", raw),
            ..Default::default()
        }])
        .unwrap();
    let source = model.proofing_text();
    let ranges: Vec<_> = source.languages().iter().map(|s| s.range.clone()).collect();
    assert_eq!(ranges.len(), 2);
    assert_eq!(&source.text()[ranges[0].clone()], "mot");
    assert_eq!(&source.text()[ranges[1].clone()], "mot");
    for range in ranges {
        let selected = model.proofing_selection(range.clone()).unwrap();
        assert_eq!(
            model.proofing_offset(selected.anchor.unwrap()),
            Some(range.start)
        );
        assert_eq!(model.proofing_offset(selected.caret), Some(range.end));
    }
    let selected = model
        .proofing_selection(source.languages()[1].range.clone())
        .unwrap();
    model
        .edit_text(selected, DocTextEdit::Insert("corrigé"))
        .unwrap();
    assert_eq!(
        model.region(region).unwrap().paragraphs()[0]
            .text()
            .as_str(),
        "corrigé"
    );
    assert_eq!(model.paragraph(0).text().as_str(), "body");
    assert_eq!(
        model
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "mot"
    );
}
#[test]
fn g190_empty_cells_and_new_regions_use_current_baseline_without_raw_rewrites() {
    let mut model = RichDocModel::new();
    model.insert_table_after_block(0, 1, 1);
    model
        .set_document_paragraph_defaults(Some(DocParagraphDefaults {
            paragraph: (crate::ParagraphProps::default())
                .with_line_spacing(1.5)
                .with_font_size(Some(30.0)),
            ..Default::default()
        }))
        .unwrap();
    let cell = model.block(1).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(cell.paras[0].props.line_spacing, 1.0);
    assert_eq!(
        cell.paras[0]
            .formatting
            .effective(cell.paras[0].props)
            .line_spacing,
        1.5
    );
    let source = model.create_region(vec![Default::default()]).unwrap();
    assert_eq!(
        model.region(source).unwrap().paragraphs()[0]
            .effective_props()
            .font_size,
        Some(30.0)
    );
    assert!(
        model
            .block(1)
            .as_table()
            .unwrap()
            .cell(openapp_model::CellAddr::new(0, 0))
            .is_none(),
        "context must not materialize a sparse original cell"
    );
}

#[test]
fn g190_portable_default_counter_snapshot_is_adopted_by_the_existing_list_bank() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "item");
    let mut definition = DocListDefinition::default();
    definition.levels[0].start = std::num::NonZeroU32::new(7).unwrap();
    definition.counter_policy = DocListCounterPolicy::WordDefault;
    let id = source.create_list_instance_with_definition(definition.clone());
    source
        .set_document_paragraph_defaults(Some(DocParagraphDefaults {
            paragraph: (crate::ParagraphProps::default())
                .with_list(ListStyle::Numbered)
                .with_list_instance(Some(id)),
            ..Default::default()
        }))
        .unwrap();
    let clip = source.slice_selection(selection(&source, 0, 4)).unwrap();
    drop(source);
    let mut destination = RichDocModel::new();
    let at = DocSelection {
        caret: address(&destination, 0, 0),
        anchor: None,
    };
    destination
        .paste_special(at, DocPaste::SourceParagraphs(&clip))
        .unwrap();
    let adopted = destination
        .paragraph(0)
        .effective_props()
        .list_instance
        .unwrap();
    assert_ne!(id, adopted);
    assert_eq!(destination.list_definition(adopted), Some(&definition));
    definition.levels[0].start = std::num::NonZeroU32::new(9).unwrap();
    destination
        .set_list_definition(adopted, definition.clone())
        .unwrap();
    let clip = destination
        .slice_selection(selection(&destination, 0, 4))
        .unwrap();
    drop(destination);
    let mut third = RichDocModel::new();
    let at = DocSelection {
        caret: address(&third, 0, 0),
        anchor: None,
    };
    third
        .paste_special(at, DocPaste::SourceParagraphs(&clip))
        .unwrap();
    assert_eq!(
        third.list_definition(third.paragraph(0).effective_props().list_instance.unwrap()),
        Some(&definition)
    );
    assert!(
        third.document_paragraph_defaults().is_none(),
        "source capture must not replace the receiving document's default layer"
    );
}
#[cfg(feature = "skia")]
#[test]
fn g188_authored_locale_reaches_native_locl_glyphs_and_the_shared_recording_bridge() {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter, with_test_canvas};
    use openapp_paint::Painter as _;
    let mut fonts = FontCollection::new();
    fonts.register_font(
        &Font::from_bytes(include_bytes!("../test_fonts/NotoSerif-Italic.ttf")).unwrap(),
        "G188LocaleFace",
    );
    let engine = TextLayoutEngine::with_font_collection(fonts);
    let mut base = TextStyle::plain(40.0, Color::rgb(0, 0, 0));
    base.font_family = "G188LocaleFace".into();
    base.style = FontStyle::Italic;
    let render = |locale: &str| {
        let mut languages = AuthoredLanguages::default();
        languages.set(RunLanguageRole::Primary, Some(locale.parse().unwrap()));
        let items = [StyledLayoutItem::Text {
            text: "бгдпт".into(),
            style: ResolvedRunStyle {
                languages,
                ..Default::default()
            },
        }];
        let shaped = engine.layout_styled_items(&items, &base, 400.0, crate::LayoutDirection::Ltr);
        let info = skia_safe::ImageInfo::new_n32_premul((400, 100), None);
        let mut painter =
            build_test_painter(skia_safe::surfaces::raster(&info, None, None).unwrap());
        with_test_canvas(&mut painter, |canvas| {
            canvas.clear(skia_safe::Color::WHITE);
        });
        painter.draw_recorded_paragraph(
            &shaped.recorded(),
            openapp_geo::space::Point::new(12.0, 12.0),
        );
        let mut surface = drain_test_painter(painter).unwrap();
        surface
            .image_snapshot()
            .peek_pixels()
            .unwrap()
            .bytes()
            .unwrap()
            .to_vec()
    };
    assert_ne!(
        render("sr-Cyrl-RS"),
        render("ru-RU"),
        "the pinned Noto Cyrillic SRB locl substitutions must reach native glyph recording"
    );
}

#[test]
fn g192_first_neutral_choice_owns_body_original_cell_and_region_without_prior_binding() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "body");
    model.insert_table_after_block(0, 1, 1);
    let mut cell = model.block(1).as_table().unwrap().cell_or_default(0, 0);
    cell.paras[0].text = StyledString::with_text("cell", RichStyle::plain());
    assert!(model.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell));
    let region = model
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("header", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let start = [
        address(&model, 0, 0),
        model
            .address_of(ResolvedDocAddress::Cell {
                caret: CellCaret {
                    block: 1,
                    row: 0,
                    col: 0,
                    pos: BytePos(0),
                },
                affinity: Affinity::Downstream,
            })
            .unwrap(),
        DocAddress::Region {
            region,
            block: model.region(region).unwrap().paragraphs()[0].id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        },
    ];
    let mut style = character_style("enabled");
    style.character.underline = true;
    let named = model.create_character_style(style).unwrap();
    for (first, len) in start.into_iter().zip([4, 4, 6]) {
        let mut last = first;
        match &mut last {
            DocAddress::Document { pos, .. }
            | DocAddress::Cell { pos, .. }
            | DocAddress::Region { pos, .. } => *pos = BytePos(len),
        }
        let selected = DocSelection {
            anchor: Some(first),
            caret: last,
        };
        assert_eq!(
            model.edit_runs(
                selected,
                RunEdit::Flag {
                    format: RunFormat::Underline,
                    on: false
                }
            ),
            Some(true)
        );
        let version = model.version();
        assert_eq!(
            model.edit_runs(
                selected,
                RunEdit::Flag {
                    format: RunFormat::Underline,
                    on: false
                }
            ),
            Some(false)
        );
        assert_eq!(model.version(), version);
        model.bind_character_style(selected, Some(&named)).unwrap();
        assert!(!model.run_format(selected).unwrap().styles()[0].underline);
        model
            .edit_runs(selected, RunEdit::Inherit(RunStyleField::Underline))
            .unwrap();
        assert!(model.run_format(selected).unwrap().styles()[0].underline);
    }
}

#[test]
fn g190_source_paste_retains_absent_baseline_while_destination_paste_uses_receiving_defaults() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "source");
    let before = source.version();
    let clip = source.slice_selection(selection(&source, 0, 6)).unwrap();
    assert_eq!(source.version(), before);
    assert!(source.document_paragraph_defaults().is_none());
    assert!(source.paragraph(0).formatting().document_defaults.is_none());
    drop(source);
    for preserve in [true, false] {
        let mut target = RichDocModel::new();
        target
            .set_document_paragraph_defaults(Some(DocParagraphDefaults {
                paragraph: (crate::ParagraphProps::default()).with_line_spacing(1.75),
                ..Default::default()
            }))
            .unwrap();
        let at = DocSelection {
            caret: address(&target, 0, 0),
            anchor: None,
        };
        target
            .paste_special(
                at,
                if preserve {
                    DocPaste::SourceParagraphs(&clip)
                } else {
                    DocPaste::Destination(&clip)
                },
            )
            .unwrap();
        assert_eq!(
            target.paragraph(0).effective_props().line_spacing,
            if preserve { 1.0 } else { 1.75 }
        );
        assert_eq!(
            target
                .document_paragraph_defaults()
                .unwrap()
                .paragraph
                .line_spacing,
            1.75
        );
    }
}

#[test]
fn g190_default_origin_readback_distinguishes_equal_foreign_payloads_without_writes() {
    let payload = DocParagraphDefaults {
        paragraph: (crate::ParagraphProps::default()).with_line_spacing(1.75),
        ..Default::default()
    };
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "source");
    source
        .set_document_paragraph_defaults(Some(payload.clone()))
        .unwrap();
    let capture = source
        .paragraph(0)
        .formatting()
        .document_defaults
        .clone()
        .unwrap();
    let snapshot = source.clone();
    let before = source.version();
    assert!(source.paragraph_defaults_context_is_local(&capture));
    assert!(snapshot.paragraph_defaults_context_is_local(&capture));
    assert_eq!(source.version(), before);
    let clip = source.slice_selection(selection(&source, 0, 6)).unwrap();
    drop(source);
    drop(snapshot);
    let mut target = RichDocModel::new();
    target
        .set_document_paragraph_defaults(Some(payload))
        .unwrap();
    let revision = target.version();
    assert!(!target.paragraph_defaults_context_is_local(&capture));
    assert_eq!(target.version(), revision);
    let at = DocSelection {
        caret: address(&target, 0, 0),
        anchor: None,
    };
    target
        .paste_special(at, DocPaste::SourceParagraphs(&clip))
        .unwrap();
    let foreign = target
        .paragraph(0)
        .formatting()
        .document_defaults
        .as_ref()
        .unwrap();
    assert_eq!(
        foreign.definition(),
        target.document_paragraph_defaults().unwrap()
    );
    assert!(!target.paragraph_defaults_context_is_local(foreign));
    target
        .inherit_document_paragraph_defaults(selection(&target, 0, 6))
        .unwrap();
    assert!(target.paragraph_defaults_context_is_local(
        target
            .paragraph(0)
            .formatting()
            .document_defaults
            .as_ref()
            .unwrap()
    ));
}
#[test]
fn g192_contextual_preview_resolves_inherit_before_toggle_without_changing_stored_source() {
    for parent in [false, true] {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "seed");
        let mut definition = paragraph_style("parent");
        definition.character.bold = parent;
        let id = model.create_paragraph_style(definition).unwrap();
        let selected = selection(&model, 0, 4);
        model.bind_paragraph_style(selected, Some(&id)).unwrap();
        model
            .edit_runs(
                selected,
                RunEdit::Flag {
                    format: RunFormat::Bold,
                    on: !parent,
                },
            )
            .unwrap();
        let version = model.version();
        let sample = model.insertion_format(address(&model, 0, 4)).unwrap();
        let raw = sample.style().clone();
        assert_eq!(
            sample
                .preview_run_edits(&[RunEdit::Inherit(RunStyleField::Bold)])
                .unwrap()
                .bold,
            parent
        );
        assert_eq!(
            sample
                .preview_run_edits(&[
                    RunEdit::Inherit(RunStyleField::Bold),
                    RunEdit::Toggle(RunFormat::Bold)
                ])
                .unwrap()
                .bold,
            !parent
        );
        assert!(sample
            .preview_run_edits(&[RunEdit::Color(None), RunEdit::FontSize(Some(f32::NAN))])
            .is_none());
        assert_eq!(sample.style(), &raw);
        assert_eq!(model.version(), version);
    }
}
#[test]
fn g192_normalized_generic_values_coalesce_while_canonical_neutral_intent_is_authored() {
    let before = RichStyle::plain();
    let mut raw = before.clone();
    RunEdit::Color(Some(Color::rgb(3, 4, 5)))
        .apply_normalized(&mut raw)
        .unwrap();
    RunEdit::Color(None).apply_normalized(&mut raw).unwrap();
    assert_eq!(raw, before);
    assert_eq!(RunEdit::Color(None).apply(&mut raw), Some(true));
    assert!(raw.direct.contains(RunStyleField::Color));
    assert_eq!(RunEdit::Color(None).apply(&mut raw), Some(false));
}

#[test]
fn g195_explicit_column_source_preserves_widths_gaps_and_atomic_refusal() {
    let mut model = RichDocModel::new();
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_page_width(816.0)
        .with_page_height(1056.0)
        .with_margin_top(96.0)
        .with_margin_right(96.0)
        .with_margin_bottom(96.0)
        .with_margin_left(96.0)
        .with_column_count(2)
        .with_column_gap(48.0)
        .with_columns(PageColumns::Explicit(
            vec![
                PageColumn {
                    width: 192.0,
                    gap_after: 48.0,
                },
                PageColumn {
                    width: 384.0,
                    gap_after: 91.0,
                },
            ]
            .into(),
        ));
    assert!(model.set_page_setup(setup.clone()));
    let snapshot = model.clone();
    let version = model.version();
    let geometry = model.page_setup();
    assert_eq!(geometry.effective_column_count(), 2);
    let a = geometry.column_rect(0).unwrap();
    let b = geometry.column_rect(1).unwrap();
    assert_eq!(
        [a.origin.x, a.size.width, b.origin.x, b.size.width],
        [96.0, 192.0, 336.0, 384.0]
    );
    assert!(geometry.column_rect(2).is_none());
    assert!(model.set_page_setup(setup.clone()));
    assert_eq!(model.version(), version);
    for columns in [
        vec![],
        vec![PageColumn {
            width: 625.0,
            gap_after: 0.0,
        }],
        vec![PageColumn {
            width: f32::NAN,
            gap_after: 0.0,
        }],
        vec![PageColumn {
            width: 0.0,
            gap_after: 0.0,
        }],
        vec![PageColumn {
            width: 1.0,
            gap_after: -1.0,
        }],
    ] {
        let mut invalid = setup.clone();
        invalid.columns = PageColumns::Explicit(columns.into());
        assert!(!model.set_page_setup(invalid));
        assert_eq!(model.version(), version);
        assert_eq!(model.page_setup(), setup);
    }
    let mut next = setup.clone();
    next.margin_top = 101.0;
    assert!(model.set_page_setup(next));
    model.restore(&snapshot);
    assert_eq!(model.page_setup(), setup);
}
#[test]
fn g198_sections_use_scoped_original_anchors_and_native_snapshots() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "first");
    model.push_paragraph("second", RichStyle::plain());
    let start = address(&model, 1, 0);
    let mut properties = DocSectionProperties {
        break_kind: DocSectionBreak::Continuous,
        ..Default::default()
    };
    let section = model.create_section(start, properties.clone()).unwrap();
    let captured = model.clone();
    let version = model.version();
    assert_eq!(model.sections()[0].start, start);
    assert!(!model
        .set_section_properties(&section, properties.clone())
        .unwrap());
    assert_eq!(model.version(), version);
    let mut foreign = RichDocModel::new();
    let foreign_start = address(&foreign, 0, 0);
    let id = foreign
        .create_section(foreign_start, properties.clone())
        .unwrap();
    assert!(model
        .set_section_properties(&id, properties.clone())
        .is_err());
    model.insert_text(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        "prefix",
    );
    assert_eq!(model.sections()[0].start, start);
    properties.page_setup.margin_top = 33.0;
    assert!(model.set_section_properties(&section, properties).unwrap());
    assert!(model.remove_section(&section).unwrap());
    assert!(model.sections().is_empty());
    model.restore(&captured);
    assert_eq!(model.sections()[0].id, section);
    assert_eq!(
        model.sections()[0].properties.break_kind,
        DocSectionBreak::Continuous
    );
}
#[test]
fn g200_insets_preserve_sparse_zero_ownership_and_shared_native_geometry() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let table = model.push_table(1, 2);
        let defaults = DocCellInsets {
            left: Some(18.0),
            right: Some(9.0),
            top: Some(7.0),
            bottom: Some(13.0),
        };
        model
            .set_table_inset_defaults(table, Some(defaults))
            .unwrap();
        assert!(model
            .block(0)
            .as_table()
            .unwrap()
            .cell(openapp_model::CellAddr::new(0, 0))
            .is_none());
        let mut a = StyledParagraphCell::with_text(
            "wide text repeated wide text repeated",
            RichStyle::plain(),
        );
        a.props.insets = DocCellInsets {
            left: Some(0.0),
            right: Some(30.0),
            top: Some(2.0),
            bottom: Some(3.0),
        };
        assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 0), a));
        assert!(model.set_table_cell(
            0,
            openapp_model::CellAddr::new(0, 1),
            StyledParagraphCell::with_text("short", RichStyle::plain())
        ));
        let mut index = DocLayoutIndex::new();
        let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        index.relayout(&model, &base, 240.0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table");
        };
        let a = &rows[0].cells[0];
        let b = &rows[0].cells[1];
        assert_eq!(a.content_insets().left, 0.0);
        assert_eq!(b.content_insets().left, 18.0);
        assert_eq!(
            rows[0].height,
            (a.content_height + 5.0)
                .max(b.content_height + 20.0)
                .max(TABLE_ROW_MIN_HEIGHT)
        );
        let projection = crate::doc_page_layout::CellParagraphProjection::whole(
            a,
            rows[0].top,
            rows[0].height,
            0,
        )
        .unwrap();
        assert_eq!(projection.origin.x, a.display_x() + a.paras[0].indent);
        assert_eq!(
            projection.origin.y,
            rows[0].top + 2.0 + a.content_origin + a.paras[0].y
        );
        let snapshot = model.clone();
        let version = model.version();
        let mut invalid = defaults;
        invalid.top = Some(f32::NAN);
        assert!(model
            .set_table_inset_defaults(table, Some(invalid))
            .is_err());
        assert_eq!(model.version(), version);
        model
            .set_table_inset_defaults(table, Some(DocCellInsets::all(21.0)))
            .unwrap();
        assert_eq!(
            model
                .block(0)
                .as_table()
                .unwrap()
                .resolved_cell_props(openapp_model::CellAddr::new(0, 0))
                .unwrap()
                .insets
                .left,
            Some(0.0)
        );
        model.restore(&snapshot);
        assert_eq!(
            model.block(0).as_table().unwrap().inset_defaults(),
            Some(defaults)
        );
    });
}
// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g195_native_unequal_columns_reflow_complete_original_bytes() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let text = format!("{}tail", "alpha βeta gamma δelta ".repeat(70));
        model.insert_text(DocCaret::start(), &text);
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(320.0)
            .with_page_height(200.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        let mut cursor = 0;
        let mut narrow = 0;
        let mut wide = 0;
        for page in pages.pages() {
            for slice in &page.slices {
                let entry = page
                    .prepared_layout(slice)
                    .expect("actual width-qualified source shape");
                let shape = entry.shaped().unwrap();
                let start = shape.line_range(slice.first_line).start;
                let end = shape
                    .line_range(slice.first_line + slice.line_count - 1)
                    .end;
                assert_eq!(
                    start, cursor,
                    "no duplicate or skipped source at a reflow boundary"
                );
                assert!(end > start);
                cursor = end;
                let caret = shape.caret_rect(BytePos(start));
                let hit = shape
                    .hit_test(openapp_geo::space::Point::new(
                        caret.origin.x + 0.01,
                        caret.origin.y + caret.size.height * 0.5,
                    ))
                    .unwrap();
                assert!(
                    hit >= start && hit <= end,
                    "native hit retains original byte identity"
                );
                if slice.column == 0 {
                    narrow += 1;
                } else {
                    wide += 1;
                }
            }
        }
        assert_eq!(cursor, text.len());
        assert!(narrow > 0 && wide > 0);
    });
}
#[test]
fn g198_complete_graph_restores_scoped_sections_atomically() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "body");
    let start = address(&model, 0, 0);
    let properties = DocSectionProperties::default();
    let old = model.create_section(start, properties.clone()).unwrap();
    let graph = model.target_graph();
    assert_eq!(graph.sections.len(), 1);
    assert_eq!(graph.sections[0].anchor, old.get());
    let mapping = model.restore_target_graph(&graph).unwrap();
    let current = &mapping.sections[&old.get()];
    assert_eq!(&model.sections()[0].id, current);
    assert!(model.set_section_properties(&old, properties).is_err());
    let version = model.version();
    let before = model.target_graph();
    let mut invalid = before.clone();
    invalid.sections.push(invalid.sections[0].clone());
    assert_eq!(
        model.restore_target_graph(&invalid),
        Err(DocTargetGraphError::InvalidSections)
    );
    assert_eq!(model.version(), version);
    assert_eq!(model.target_graph(), before);
}
#[test]
fn g198_native_next_page_section_uses_its_authored_column_geometry() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "first");
        let next = model.push_paragraph("second", RichStyle::plain());
        let setup = (PageSetup::default())
            .with_page_width(300.0)
            .with_page_height(200.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0);
        assert!(model.set_page_setup(setup.clone()));
        let mut second = setup.clone();
        second.page_width = 500.0;
        model
            .create_section(
                address(&model, 1, 0),
                DocSectionProperties {
                    break_kind: DocSectionBreak::NextPage,
                    page_setup: second,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        assert_eq!(
            pages.page_for_block(next),
            Some(1),
            "a retained next-page section must drive actual native flow"
        );
        assert_eq!(pages.pages()[1].column_rect(0).unwrap().size.width, 460.0);
    });
}
#[test]
fn g195_native_unequal_tables_use_actual_destination_width() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let table = model.push_table(18, 1);
        for row in 0..18 {
            assert!(model.set_table_cell(
                0,
                openapp_model::CellAddr::new(row, 0),
                StyledParagraphCell::with_text("alpha beta gamma", RichStyle::plain())
            ));
        }
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(320.0)
            .with_page_height(200.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        let base = index
            .entries()
            .iter()
            .find(|entry| entry.id == table)
            .unwrap();
        let mut wide = 0;
        for page in pages.pages() {
            for slice in &page.slices {
                if slice.block != table {
                    continue;
                }
                let entry = page.prepared_layout(slice).unwrap_or(base);
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    panic!("native original table");
                };
                let width = page.column_rect(slice.column).unwrap().size.width;
                for row in slice.table_rows.clone().unwrap() {
                    assert_eq!(
                        rows[row].cells[0].display_width(),
                        width,
                        "table source must be prepared for its actual destination"
                    );
                }
                wide += usize::from(slice.column == 1);
            }
        }
        assert!(wide > 0);
    });
}
// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g195_native_continuations_keep_paragraph_base_direction() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let text = format!("אבג {}", "one two three four ".repeat(80));
        model.insert_text(DocCaret::start(), &text);
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(320.0)
            .with_page_height(180.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        let mut base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        base.direction = LayoutDirection::Auto;
        assert!(index
            .prepare_pages(&model, &base, &mut pages, setup, None, None)
            .unwrap());
        let mut continuations = 0;
        for page in pages.pages() {
            for slice in &page.slices {
                let native = page.prepared_layout(slice).unwrap().shaped().unwrap();
                assert!(
                    native.is_rtl_base(),
                    "first-strong paragraph context must not reset to a Latin suffix"
                );
                continuations += usize::from(slice.source_start > 0);
            }
        }
        assert!(continuations > 0);
    });
}

#[test]
fn g198_native_shared_intervals_and_all_break_kinds_keep_originals() {
    openapp_test_worker::on_main(|| {
        for kind in [
            DocSectionBreak::Continuous,
            DocSectionBreak::NextColumn,
            DocSectionBreak::NextPage,
            DocSectionBreak::OddPage,
            DocSectionBreak::EvenPage,
        ] {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "first original");
            let first = model.block(0).id();
            let second = model.push_paragraph("second original", RichStyle::plain());
            let setup = (PageSetup::default())
                .with_page_width(400.0)
                .with_page_height(300.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(20.0);
            assert!(model.set_page_setup(setup.clone()));
            model
                .create_section(
                    address(&model, 1, 0),
                    DocSectionProperties {
                        break_kind: kind,
                        page_setup: setup.clone(),
                        ..Default::default()
                    },
                )
                .unwrap();
            let mut index = DocLayoutIndex::new();
            let mut pages = DocPageLayout::new();
            assert!(index
                .prepare_pages(
                    &model,
                    &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                    &mut pages,
                    setup,
                    None,
                    None
                )
                .unwrap());
            assert_eq!(pages.page_for_block(first), Some(0));
            let expected = match kind {
                DocSectionBreak::Continuous | DocSectionBreak::NextColumn => 0,
                DocSectionBreak::OddPage => 2,
                _ => 1,
            };
            assert_eq!(pages.page_for_block(second), Some(expected), "{kind:?}");
            let page = &pages.pages()[expected];
            let slice = page.slice_for_block(second).unwrap();
            let rect = page.slice_column_rect(slice).unwrap();
            if kind == DocSectionBreak::NextColumn {
                assert_eq!(slice.column, 1);
                assert_eq!(rect.origin.x, 210.0);
            }
            if kind == DocSectionBreak::Continuous {
                let first_slice = page.slice_for_block(first).unwrap();
                let first_rect = page.slice_column_rect(first_slice).unwrap();
                let (_, first_top) = page
                    .placed_slices()
                    .find(|(slice, _)| slice.block == first)
                    .unwrap();
                assert!(rect.origin.y >= first_rect.origin.y + first_top + first_slice.height);
                assert_eq!(slice.column, 0);
            }
            assert!(page.prepared_layout(slice).unwrap().shaped().is_some());
            let originals: Vec<_> = pages
                .pages()
                .iter()
                .flat_map(|page| page.slices.iter().map(|slice| slice.block))
                .collect();
            assert_eq!(originals, vec![first, second]);
        }
    });
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g195_g200_native_merged_unequal_insets_keep_disjoint_original_bytes() {
    openapp_test_worker::on_main(|| {
        use crate::doc_page_layout::CellRowProjections;
        use openapp_model::{CellAddr, CellRect};
        let mut model = RichDocModel::new();
        let table = model.push_table(4, 2);
        let text = "one two three four ".repeat(70);
        let mut cell = StyledParagraphCell::with_text(&text, RichStyle::plain());
        cell.props.insets = DocCellInsets {
            top: Some(19.0),
            right: Some(0.0),
            bottom: Some(7.0),
            left: Some(12.0),
        };
        assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
        assert!(model.merge_table_cells(0, CellRect::new(0, 0, 3, 0)));
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(500.0)
            .with_page_height(220.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 160.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 280.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        let base = index
            .entries()
            .iter()
            .find(|entry| entry.id == table)
            .unwrap();
        let mut ranges = Vec::new();
        let mut wide = false;
        for page in pages.pages() {
            for slice in &page.slices {
                if slice.block != table {
                    continue;
                }
                let entry = page.prepared_layout(slice).unwrap_or(base);
                let rows = CellRowProjections::fragment(entry, slice).unwrap();
                for cell in rows
                    .flat_map(|row| row.cells())
                    .filter(|cell| cell.addr == CellAddr::new(0, 0))
                {
                    for paragraph in cell.paragraphs() {
                        for line in paragraph.lines.clone() {
                            let range = paragraph.shaped.line_range(line);
                            if !range.is_empty() {
                                ranges.push(range);
                            }
                        }
                    }
                }
                wide |= slice.column == 1;
            }
        }
        assert!(wide);
        ranges.sort_by_key(|range| range.start);
        let mut end = 0;
        for range in ranges {
            assert_eq!(
                range.start, end,
                "native merged original must neither replay nor skip bytes"
            );
            end = range.end;
        }
        assert_eq!(end, text.len());
    });
}

#[test]
fn g200_sparse_conditional_inset_overflow_refuses_atomically() {
    let mut model = RichDocModel::new();
    let table = model.push_table(20, 2);
    let definition = DocTableStyle {
        name: "large right band".into(),
        rules: vec![DocTableStyleRule {
            region: DocTableStyleRegion::EvenRows,
            text: None,
            props: DocCellProps {
                insets: DocCellInsets {
                    right: Some(f32::MAX),
                    ..Default::default()
                },
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let style = model.create_table_style(definition.clone()).unwrap();
    model.bind_table_style(0, Some(&style)).unwrap();
    let version = model.version();
    let left = DocCellInsets {
        left: Some(f32::MAX),
        ..Default::default()
    };
    assert_eq!(
        model.set_table_inset_defaults(table, Some(left)),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(model.version(), version);
    assert!(model
        .block(0)
        .as_table()
        .unwrap()
        .inset_defaults()
        .is_none());
    model.bind_table_style(0, None).unwrap();
    model.set_table_inset_defaults(table, Some(left)).unwrap();
    let version = model.version();
    assert_eq!(
        model.bind_table_style(0, Some(&style)),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(model.version(), version);
    assert!(model.block(0).as_table().unwrap().style_binding().is_none());
    let safe = model
        .create_table_style(DocTableStyle {
            name: "safe".into(),
            ..Default::default()
        })
        .unwrap();
    model.bind_table_style(0, Some(&safe)).unwrap();
    let version = model.version();
    let before = model.table_style(&safe).unwrap().clone();
    assert_eq!(
        model.update_table_style(&safe, definition),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(model.version(), version);
    assert_eq!(model.table_style(&safe), Some(&before));
}

#[test]
fn g198_native_split_merge_and_graph_use_existing_source_transforms() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "abcd");
    let target = model
        .create_anchor(address(&model, 0, 3), AnchorGravity::After)
        .unwrap();
    let before = model.clone();
    let (id, boundary) = model
        .split_section(address(&model, 0, 2), DocSectionProperties::default())
        .unwrap();
    assert_eq!(model.paragraph(0).text().as_str(), "ab");
    assert_eq!(model.paragraph(1).text().as_str(), "cd");
    assert_eq!(model.sections()[0].id, id);
    assert_eq!(model.sections()[0].start, boundary);
    assert_eq!(
        model.anchor(target),
        Some(AnchorState::Attached(address(&model, 1, 1)))
    );
    let mut invalid = DocSectionProperties::default();
    invalid.page_setup.page_height = f32::NAN;
    let version = model.version();
    assert_eq!(
        model.split_section(address(&model, 1, 1), invalid),
        Err(DocSectionError::InvalidGeometry)
    );
    assert_eq!(model.version(), version);
    assert_eq!(model.paragraph(1).text().as_str(), "cd");
    let split = model.clone();
    model.merge_with_previous(1);
    assert!(model.sections().is_empty());
    assert_eq!(model.paragraph(0).text().as_str(), "abcd");
    let graph = model.target_graph();
    model.restore_target_graph(&graph).unwrap();
    model.restore(&split);
    assert_eq!(model.sections()[0].id, id);
    model.restore(&before);
    assert!(model.sections().is_empty());
    assert_eq!(model.paragraph(0).text().as_str(), "abcd");
}
#[test]
fn g198_native_clipboard_remaps_section_regions_and_preserves_destination_policy() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "prefix");
    let second = source.push_paragraph("section", RichStyle::plain());
    let region = source
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("source shared header", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let mut properties = DocSectionProperties::default();
    properties.page_setup.page_width = 900.0;
    properties.regions[0] = DocSectionRegionChoice::Bound(PageRegionBinding {
        region,
        settings: Default::default(),
    });
    source
        .create_section(
            DocAddress::Document {
                block: second,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            },
            properties,
        )
        .unwrap();
    let range = DocSelection {
        caret: address(&source, 1, 7),
        anchor: Some(address(&source, 1, 0)),
    };
    let clip = source.slice_selection(range).unwrap();
    assert!(clip.has_sections());
    let partial = source
        .slice_selection(DocSelection {
            caret: address(&source, 1, 7),
            anchor: Some(address(&source, 1, 1)),
        })
        .unwrap();
    assert!(!partial.has_sections());
    let mut destination = RichDocModel::new();
    destination.insert_text(DocCaret::start(), "xy");
    let foreign = destination
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("foreign same numeric source", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    assert_eq!(foreign, region);
    destination
        .paste_special(
            DocSelection {
                caret: address(&destination, 0, 1),
                anchor: None,
            },
            DocPaste::Source(&clip),
        )
        .unwrap();
    assert_eq!(destination.paragraph(0).text().as_str(), "x");
    assert_eq!(destination.paragraph(1).text().as_str(), "sectiony");
    let copied = destination.sections();
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0].properties.page_setup.page_width, 900.0);
    let DocSectionRegionChoice::Bound(binding) = copied[0].properties.regions[0] else {
        panic!("captured native region binding")
    };
    assert_ne!(binding.region, foreign);
    assert_eq!(
        destination.region(binding.region).unwrap().paragraphs()[0]
            .text()
            .as_str(),
        "source shared header"
    );
    assert_eq!(
        destination.region(foreign).unwrap().paragraphs()[0]
            .text()
            .as_str(),
        "foreign same numeric source"
    );
    let mut receiving = RichDocModel::new();
    receiving.insert_text(DocCaret::start(), "xy");
    receiving
        .paste_special(
            DocSelection {
                caret: address(&receiving, 0, 1),
                anchor: None,
            },
            DocPaste::Destination(&clip),
        )
        .unwrap();
    assert_eq!(receiving.paragraph(0).text().as_str(), "xsectiony");
    assert!(receiving.sections().is_empty());
    assert!(receiving.all_region_sources().is_empty());
    let table = receiving.push_table(1, 1);
    let at = receiving
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret {
                block: 1,
                row: 0,
                col: 0,
                pos: BytePos(0),
            },
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let version = receiving.version();
    assert!(receiving
        .paste_special(
            DocSelection {
                caret: at,
                anchor: None
            },
            DocPaste::Source(&clip)
        )
        .is_none());
    assert_eq!(receiving.version(), version);
    assert_eq!(receiving.block(1).id(), table);
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g198_native_parity_blank_and_shared_paper_keep_region_ownership() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "old section");
        let second = model.push_paragraph(&"new section text ".repeat(100), RichStyle::plain());
        let setup = (crate::PageSetup::default())
            .with_page_width(300.0)
            .with_page_height(200.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0);
        assert!(model.set_page_setup(setup.clone()));
        let mut make = |text| {
            model
                .create_region(vec![RegionParagraphContent {
                    text: StyledString::with_text(text, RichStyle::plain()),
                    ..Default::default()
                }])
                .unwrap()
        };
        let old = make("old");
        let first = make("first content");
        let even = make("even blank");
        let odd = make("odd");
        let bind = |region| PageRegionBinding {
            region,
            settings: PageRegionSettings {
                edge_distance: 3.0,
                body_gap: 2.0,
                ..Default::default()
            },
        };
        model
            .set_page_region(PageRegionRole::Header, Some(bind(old)))
            .unwrap();
        let mut props = DocSectionProperties {
            break_kind: DocSectionBreak::OddPage,
            page_setup: setup.clone(),
            ..Default::default()
        };
        props.region_variants[0][0] = DocSectionRegionChoice::Bound(bind(first));
        props.region_variants[1][0] = DocSectionRegionChoice::Bound(bind(odd));
        props.region_variants[2][0] = DocSectionRegionChoice::Bound(bind(even));
        let section = model
            .create_section(address(&model, 1, 0), props.clone())
            .unwrap();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup.clone(),
                None,
                None
            )
            .unwrap());
        assert_eq!(pages.page_for_block(second), Some(2));
        assert!(pages.pages()[1].slices.is_empty());
        assert_eq!(
            pages.pages()[1]
                .region_layout(PageRegionRole::Header)
                .unwrap()
                .0,
            even
        );
        assert_eq!(
            pages.pages()[2]
                .region_layout(PageRegionRole::Header)
                .unwrap()
                .0,
            first
        );
        assert_eq!(
            pages.pages()[3]
                .region_layout(PageRegionRole::Header)
                .unwrap()
                .0,
            even
        );
        props.break_kind = DocSectionBreak::Continuous;
        model.set_section_properties(&section, props).unwrap();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        assert_eq!(pages.page_for_block(second), Some(0));
        assert_eq!(
            pages.pages()[0]
                .region_layout(PageRegionRole::Header)
                .unwrap()
                .0,
            old,
            "one physical paper retains the region source selected at its start"
        );
        assert_eq!(
            pages.pages()[1]
                .region_layout(PageRegionRole::Header)
                .unwrap()
                .0,
            even
        );
    });
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g195_native_continuation_object_slots_keep_original_ordinals() {
    openapp_test_worker::on_main(|| {
        let mut text =
            StyledString::with_text("alpha beta gamma delta ".repeat(100), RichStyle::plain());
        let first = text.insert_object(BytePos(0), std::rc::Rc::new(1_u32));
        let second = text.insert_object(BytePos(450), std::rc::Rc::new(2_u32));
        let third = text.insert_object(BytePos(1200), std::rc::Rc::new(3_u32));
        let originals: Vec<_> = text.objects().map(|(id, byte, _)| (id, byte.0)).collect();
        assert_eq!(
            originals.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![first, second, third]
        );
        let mut model = RichDocModel::new();
        model
            .push_stored_paragraph(text, Default::default(), Default::default())
            .unwrap();
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(320.0)
            .with_page_height(220.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        let mut seen = std::collections::BTreeSet::new();
        let mut omitted = 0;
        for page in pages.pages() {
            for slice in &page.slices {
                let entry = page.prepared_layout(slice).unwrap();
                let shape = entry.shaped().unwrap();
                assert_eq!(entry.object_ids, vec![first, second, third]);
                let slots = shape.authored_placeholder_rects();
                assert_eq!(slots.len(), 3);
                let bytes = shape.line_range(slice.first_line).start
                    ..shape
                        .line_range(slice.first_line + slice.line_count - 1)
                        .end;
                for (ordinal, (id, byte)) in originals.iter().enumerate() {
                    if *byte < slice.source_start {
                        assert!(slots[ordinal].is_none());
                        omitted += 1;
                    }
                    if bytes.contains(byte) {
                        assert!(slots[ordinal].is_some());
                        assert!(seen.insert(*id), "one actual native authored object window");
                    }
                }
            }
        }
        assert_eq!(seen.len(), 3);
        assert!(omitted > 0);
    });
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g195_native_continuation_retains_explicit_bidi_override_context() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let text = format!(
            "prefix \u{202e}{}\u{202c} end",
            "abcd efgh ijkl mnop ".repeat(24)
        );
        model.insert_text(DocCaret::start(), &text);
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(320.0)
            .with_page_height(180.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup,
                None,
                None
            )
            .unwrap());
        let mut checked = 0;
        for page in pages.pages() {
            for slice in &page.slices {
                if slice.source_start == 0 {
                    continue;
                }
                let shape = page.prepared_layout(slice).unwrap().shaped().unwrap();
                let range = shape.line_range(slice.first_line);
                if let Some(local) = text[range.clone()]
                    .as_bytes()
                    .windows(2)
                    .position(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_lowercase())
                {
                    let at = range.start + local;
                    let a = shape.char_box(at..at + 1).unwrap();
                    let b = shape.char_box(at + 1..at + 2).unwrap();
                    if at < text.find('\u{202c}').unwrap() {
                        assert!(a.rect.origin.x>b.rect.origin.x,"native continuation must retain the original RLO across the physical width boundary: byte={at}");
                        checked += 1;
                    } else {
                        assert!(a.rect.origin.x<b.rect.origin.x,"native U+202C terminates the override; the authored trailing text remains LTR");
                    }
                }
            }
        }
        assert!(checked > 2);
    });
}

#[test]
fn g195_g198_native_reuse_and_scratch_agree_after_source_and_geometry_changes() {
    openapp_test_worker::on_main(|| {
        fn receipt(index: &DocLayoutIndex, pages: &DocPageLayout) -> Vec<String> {
            let mut out = Vec::new();
            for page in pages.pages() {
                out.push(format!("paper:{:?}", page.page_setup()));
                for (slice, top) in page.placed_slices() {
                    let entry = page
                        .prepared_layout(slice)
                        .or_else(|| index.entries().iter().find(|entry| entry.id == slice.block))
                        .unwrap();
                    out.push(format!(
                        "{slice:?}|{top:?}|{:?}",
                        page.slice_column_rect(slice)
                    ));
                    if let Some(shape) = entry.shaped() {
                        for line in slice.first_line..slice.first_line + slice.line_count {
                            let bytes = shape.line_range(line);
                            out.push(format!(
                                "{bytes:?}|{:?}|{:?}",
                                shape.line_box(line),
                                shape.caret_rect(BytePos(bytes.start))
                            ));
                        }
                    }
                }
            }
            out
        }
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), &"alpha βeta gamma ".repeat(35));
        model.push_table(2, 2);
        assert!(model.set_table_cell(
            1,
            openapp_model::CellAddr::new(0, 0),
            StyledParagraphCell::with_text("cell words ".repeat(24), RichStyle::plain())
        ));
        model.push_paragraph("section tail", RichStyle::plain());
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(320.0)
            .with_page_height(220.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(2)
            .with_column_gap(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(model.set_page_setup(setup.clone()));
        let mut section = setup.clone();
        section.page_width = 500.0;
        section.page_height = 260.0;
        section.columns = PageColumns::Equal;
        section.column_count = 1;
        model
            .create_section(
                address(&model, 2, 0),
                DocSectionProperties {
                    page_setup: section,
                    ..Default::default()
                },
            )
            .unwrap();
        let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        let mut reused = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        for step in 0..4 {
            if step == 1 {
                model.insert_text(
                    DocCaret {
                        block: 0,
                        pos: BytePos(3),
                    },
                    " local edit ",
                );
            }
            if step == 2 {
                let mut changed = setup.clone();
                changed.columns = PageColumns::Explicit(
                    vec![
                        PageColumn {
                            width: 110.0,
                            gap_after: 20.0,
                        },
                        PageColumn {
                            width: 150.0,
                            gap_after: 0.0,
                        },
                    ]
                    .into(),
                );
                assert!(model.set_page_setup(changed));
            }
            if step == 3 {
                assert!(model.set_page_setup(setup.clone()));
            }
            assert!(reused
                .prepare_pages(&model, &base, &mut pages, model.page_setup(), None, None)
                .unwrap());
            let generation = pages.prepared_generation();
            let expected = receipt(&reused, &pages);
            assert!(
                reused
                    .prepare_pages(&model, &base, &mut pages, model.page_setup(), None, None)
                    .unwrap(),
                "cached native preparation is still accepted"
            );
            assert_eq!(
                pages.prepared_generation(),
                generation,
                "unchanged accepted native request is reused"
            );
            let mut scratch = DocLayoutIndex::new();
            let mut fresh = DocPageLayout::new();
            assert!(scratch
                .prepare_pages(&model, &base, &mut fresh, model.page_setup(), None, None)
                .unwrap());
            assert_eq!(
                receipt(&scratch, &fresh),
                expected,
                "native source/geometry receipt equals scratch at step {step}"
            );
        }
    });
}

#[test]
fn g200_main_fit_content_and_rule_share_native_inset_geometry() {
    openapp_test_worker::on_main(|| {
        let mut model = RichDocModel::new();
        let table = model.push_table(1, 2);
        model
            .set_table_inset_defaults(
                table,
                Some(DocCellInsets {
                    left: Some(45.0),
                    right: Some(35.0),
                    top: Some(9.0),
                    bottom: Some(17.0),
                }),
            )
            .unwrap();
        let mut authored = StyledParagraphCell::with_text("wide", RichStyle::plain());
        authored.props.insets = DocCellInsets {
            left: Some(0.0),
            right: Some(7.0),
            top: Some(2.0),
            bottom: Some(3.0),
        };
        assert!(model.set_table_cell(0, openapp_model::CellAddr::new(0, 0), authored));
        assert!(model.set_table_sizing(0, TableSizing::FitContent, &[1.0, 1.0]));
        let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        let mut index = DocLayoutIndex::new();
        index.set_table_rule_width(3.0);
        index.relayout(&model, &base, 600.0);
        let entry = &index.entries()[0];
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            panic!("native table");
        };
        assert_eq!(entry.table_rule, 3.0);
        assert_eq!(rows[0].top, 3.0);
        assert_eq!(rows[0].cells[0].content_insets().left, 0.0);
        assert_eq!(rows[0].cells[1].content_insets().left, 45.0);
        assert!(
            rows[0].cells[1].width >= 80.0,
            "sparse inherited insets contribute to FitContent"
        );
        let cell = &rows[0].cells[0];
        let shaped = &cell.paras[0].shaped;
        let intrinsic = openapp_paint::Paragraph::intrinsic_size(shaped.as_ref()).width;
        assert!((cell.width - (intrinsic + 7.0).max(TABLE_COL_MIN_WIDTH)).abs() < 0.01);
        let whole = crate::doc_page_layout::TableSection::whole(rows, entry.table_rule);
        assert_eq!(whole.height, entry.height);
        assert_eq!(
            whole.height,
            crate::doc_page_layout::table_grid_bottom(rows, 3.0)
        );
        let projections: Vec<_> =
            crate::doc_page_layout::CellRowProjections::whole(rows, 3.0).collect();
        assert_eq!(projections.len(), 1);
        assert_eq!(projections[0].top, 3.0);
    });
}

#[test]
fn g195_main_table_rule_change_retires_prepared_receipt() {
    openapp_test_worker::on_main(|| {
        for columns in [
            PageColumns::Equal,
            PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 80.0,
                        gap_after: 20.0,
                    },
                    PageColumn {
                        width: 180.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ),
        ] {
            let mut model = RichDocModel::new();
            let table = model.push_table(2, 2);
            assert!(model.set_table_cell(
                0,
                openapp_model::CellAddr::new(0, 0),
                StyledParagraphCell::with_text("rule", RichStyle::plain())
            ));
            let setup = (PageSetup::default())
                .with_column_rule(None)
                .with_page_width(320.0)
                .with_page_height(240.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(20.0)
                .with_columns(columns);
            assert!(model.set_page_setup(setup.clone()));
            let source_version = model.version();
            let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
            let mut index = DocLayoutIndex::new();
            let mut pages = DocPageLayout::new();
            index.set_table_rule_width(1.0);
            assert!(index
                .prepare_pages(&model, &base, &mut pages, setup.clone(), None, None)
                .unwrap());
            let first = pages.prepared_generation();
            let old_height = index
                .entries()
                .iter()
                .find(|entry| entry.id == table)
                .unwrap()
                .height;
            assert!(index
                .prepare_pages(&model, &base, &mut pages, setup.clone(), None, None)
                .unwrap());
            assert_eq!(
                pages.prepared_generation(),
                first,
                "unchanged native receipt is reused"
            );
            index.set_table_rule_width(5.0);
            assert!(index
                .prepare_pages(&model, &base, &mut pages, setup.clone(), None, None)
                .unwrap());
            assert_ne!(
                pages.prepared_generation(),
                first,
                "actual rule width is a native preparation input"
            );
            let entry = index
                .entries()
                .iter()
                .find(|entry| entry.id == table)
                .unwrap();
            assert_eq!(entry.table_rule, 5.0);
            assert!(
                (entry.height - old_height - 12.0).abs() < 0.001,
                "three rule strides for two original rows"
            );
            let mut seen = 0;
            for page in pages.pages() {
                for slice in page.slices.iter().filter(|slice| slice.block == table) {
                    let actual = page.prepared_layout(slice).unwrap_or(entry);
                    assert_eq!(actual.table_rule, 5.0);
                    let BlockLayoutKind::Table(rows) = &actual.kind else {
                        panic!("native table");
                    };
                    assert_eq!(rows[0].top, 5.0);
                    assert_eq!(
                        crate::doc_page_layout::table_grid_bottom(rows, 5.0),
                        actual.height
                    );
                    seen += 1;
                }
            }
            assert!(seen > 0);
            let changed = pages.prepared_generation();
            assert!(index
                .prepare_pages(&model, &base, &mut pages, setup.clone(), None, None)
                .unwrap());
            assert_eq!(pages.prepared_generation(), changed);
            index.set_table_rule_width(1.0);
            assert!(index
                .prepare_pages(&model, &base, &mut pages, setup, None, None)
                .unwrap());
            assert_eq!(
                index
                    .entries()
                    .iter()
                    .find(|entry| entry.id == table)
                    .unwrap()
                    .height,
                old_height
            );
            assert_eq!(
                model.version(),
                source_version,
                "presentation inputs do not rewrite document source"
            );
        }
    });
}

#[test]
fn g205_character_root_is_independent_sparse_and_resolves_every_story() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    m.insert_table_after_block(0, 1, 1);
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("region", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let mut root = RichStyle::plain();
    root.font_size = Some(21.0);
    root.kerning = Some(KerningPolicy::Disabled);
    root.languages
        .set(RunLanguageRole::Primary, Some("fr-FR".parse().unwrap()));
    assert!(m
        .set_document_character_defaults(Some(root.clone()))
        .unwrap());
    let revision = m.version();
    assert!(!m
        .set_document_character_defaults(Some(root.clone()))
        .unwrap());
    assert_eq!(m.version(), revision);
    assert!(m.document_paragraph_defaults().is_none());
    assert!(m.document_ambient_defaults().is_none());
    let table = m.block(1).as_table().unwrap();
    assert!(table.cell(openapp_model::CellAddr::new(0, 0)).is_none());
    let cell = table.cell_or_default(0, 0);
    assert_eq!(cell.paras[0].text.style_at(BytePos(0)), &RichStyle::plain());
    let cell_style = cell.paras[0]
        .formatting
        .effective_run(cell.paras[0].props, cell.paras[0].text.style_at(BytePos(0)));
    assert_eq!(cell_style.font_size, Some(21.0));
    assert_eq!(cell_style.kerning, Some(KerningPolicy::Disabled));
    assert!(m
        .paragraph(0)
        .text()
        .style_at(BytePos(0))
        .font_size
        .is_none());
    assert_eq!(
        m.run_format(selection(&m, 0, 4)).unwrap().styles()[0].languages,
        root.languages
    );
    let p = &m.region(region).unwrap().paragraphs()[0];
    assert_eq!(
        p.formatting()
            .effective_run(p.props(), p.text().style_at(BytePos(0)))
            .font_size,
        Some(21.0)
    );
    let mut definition = paragraph_style("rooted");
    definition.character.font_size = Some(25.0);
    let named = m.create_paragraph_style(definition).unwrap();
    let at = selection(&m, 0, 4);
    m.bind_paragraph_style(at, Some(&named)).unwrap();
    assert_eq!(m.run_format(at).unwrap().styles()[0].font_size, Some(25.0));
    m.edit_runs(
        at,
        RunEdit::Language {
            role: RunLanguageRole::Primary,
            language: None,
        },
    )
    .unwrap();
    let actual = m.run_format(at).unwrap().styles()[0].clone();
    assert_eq!(actual.languages.get(RunLanguageRole::Primary), None);
    assert!(actual.direct.contains(RunStyleField::Language));
    let old = m.clone();
    m.set_document_character_defaults(None).unwrap();
    assert_eq!(old.document_character_defaults(), Some(&root));
    assert!(m.document_character_defaults().is_none());
}

#[test]
fn g207_ambient_pagination_survives_sparse_roots_and_explicit_neutral_ownership() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "p");
    let mut ambient = DocAmbientDefaults::default();
    ambient.paragraph.paragraph.pagination.orphan_lines = 2;
    ambient.paragraph.paragraph.pagination.widow_lines = 2;
    ambient.character.kerning = Some(KerningPolicy::Disabled);
    assert!(m
        .set_document_ambient_defaults(Some(ambient.clone()))
        .unwrap());
    assert!(m.document_paragraph_defaults().is_none());
    assert_eq!(m.paragraph(0).props().pagination.widow_lines, 1);
    assert_eq!(m.paragraph(0).effective_props().pagination.widow_lines, 2);
    let mut authored = DocParagraphDefaults::default();
    authored.paragraph.line_spacing = 1.5;
    m.set_document_paragraph_defaults(Some(authored.clone()))
        .unwrap();
    assert_eq!(m.paragraph(0).effective_props().line_spacing, 1.5);
    assert_eq!(m.paragraph(0).effective_props().pagination.widow_lines, 2);
    assert!(!m
        .document_paragraph_defaults()
        .unwrap()
        .fields
        .contains(ParagraphStyleField::WidowLines));
    authored.fields.insert(ParagraphStyleField::WidowLines);
    m.set_document_paragraph_defaults(Some(authored.clone()))
        .unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination.widow_lines, 1);
    assert_eq!(m.paragraph(0).effective_props().pagination.orphan_lines, 2);
    let named = m
        .create_paragraph_style(paragraph_style("ambient named"))
        .unwrap();
    let at = selection(&m, 0, 1);
    m.bind_paragraph_style(at, Some(&named)).unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination.widow_lines, 1);
    authored.fields.remove(ParagraphStyleField::WidowLines);
    m.set_document_paragraph_defaults(Some(authored)).unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination.widow_lines, 2);
    let before = m.version();
    assert!(!m.set_document_ambient_defaults(Some(ambient)).unwrap());
    assert_eq!(m.version(), before);
    assert_eq!(
        m.run_format(at).unwrap().styles()[0].kerning,
        Some(KerningPolicy::Disabled)
    );
    m.set_document_ambient_defaults(None).unwrap();
    assert_eq!(m.paragraph(0).effective_props().pagination.widow_lines, 1);
}

#[test]
fn g205_partial_source_paste_retains_foreign_character_context_after_source_drop() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "abc");
    let mut root = RichStyle::plain();
    root.font_size = Some(23.0);
    root.kerning = Some(KerningPolicy::Disabled);
    source.set_document_character_defaults(Some(root)).unwrap();
    let clip = source
        .slice_selection(DocSelection {
            anchor: Some(address(&source, 0, 1)),
            caret: address(&source, 0, 2),
        })
        .unwrap();
    drop(source);
    for preserve in [true, false] {
        let mut target = RichDocModel::new();
        target.insert_text(DocCaret::start(), "xy");
        let mut own = RichStyle::plain();
        own.font_size = Some(14.0);
        target.set_document_character_defaults(Some(own)).unwrap();
        let at = DocSelection {
            caret: address(&target, 0, 1),
            anchor: None,
        };
        target
            .paste_special(
                at,
                if preserve {
                    DocPaste::Source(&clip)
                } else {
                    DocPaste::Destination(&clip)
                },
            )
            .unwrap();
        assert_eq!(target.full_text(), "xby");
        let query = target
            .run_format(DocSelection {
                anchor: Some(address(&target, 0, 1)),
                caret: address(&target, 0, 2),
            })
            .unwrap();
        assert_eq!(
            query.styles()[0].font_size,
            Some(if preserve { 23.0 } else { 14.0 })
        );
        if preserve {
            assert!(query.source_styles()[0].default_context.is_some());
            assert!(query.source_styles()[0].font_size.is_none());
        }
        let mut changed = RichStyle::plain();
        changed.font_size = Some(17.0);
        target
            .set_document_character_defaults(Some(changed))
            .unwrap();
        let query = target
            .run_format(DocSelection {
                anchor: Some(address(&target, 0, 1)),
                caret: address(&target, 0, 2),
            })
            .unwrap();
        assert_eq!(
            query.styles()[0].font_size,
            Some(if preserve { 23.0 } else { 17.0 })
        );
    }
}

#[test]
fn g206_hidden_table_context_has_exact_raw_capture_and_future_structure() {
    let mut source = RichDocModel::new();
    source.push_table(1, 1);
    let lower = DocParagraphDefaults {
        paragraph: (crate::ParagraphProps::default()).with_line_spacing(2.0),
        ..Default::default()
    };
    source.set_document_paragraph_defaults(Some(lower)).unwrap();
    let captured = source
        .block(0)
        .as_table()
        .unwrap()
        .paragraph_defaults_context()
        .unwrap()
        .clone();
    let foreign_origin = captured.origin();
    drop(source);
    let mut restored = RichDocModel::new();
    restored.push_table(1, 1);
    let id = restored.block(0).id();
    let origin = DocDefaultsOrigin::new();
    assert!(!origin.same_origin(&foreign_origin));
    let imported = restored
        .import_defaults_context(
            &origin,
            captured.authored_definition().cloned(),
            captured.character_defaults().cloned(),
            captured.ambient_defaults().cloned(),
        )
        .unwrap();
    assert!(restored
        .set_table_paragraph_defaults_context(id, Some(imported.clone()))
        .unwrap());
    let mut original = StyledParagraphCell::with_text("local", RichStyle::plain());
    original.paras[0].formatting.document_defaults = Some(restored.capture_defaults_context());
    assert!(restored.set_table_cell(0, openapp_model::CellAddr::new(0, 0), original));
    let t = restored.block(0).as_table().unwrap();
    let current = t.cell_or_default(0, 0);
    assert_eq!(
        current.paras[0]
            .formatting
            .effective(current.paras[0].props)
            .line_spacing,
        1.0
    );
    assert_eq!(t.paragraph_defaults_context(), Some(&imported));
    assert!(!restored.paragraph_defaults_context_is_local(&imported));
    let version = restored.version();
    assert!(!restored
        .set_table_paragraph_defaults_context(id, Some(imported.clone()))
        .unwrap());
    assert_eq!(restored.version(), version);
    assert!(restored.insert_row(0, 1));
    let next = restored.block(0).as_table().unwrap().cell_or_default(1, 0);
    assert_eq!(
        next.paras[0]
            .formatting
            .effective(next.paras[0].props)
            .line_spacing,
        2.0
    );
    restored
        .set_document_paragraph_defaults(Some(DocParagraphDefaults {
            paragraph: (crate::ParagraphProps::default()).with_line_spacing(3.0),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(
        restored
            .block(0)
            .as_table()
            .unwrap()
            .paragraph_defaults_context(),
        Some(&imported)
    );
}

#[test]
fn g206_same_origin_historical_values_and_absence_are_not_collapsed() {
    let mut m = RichDocModel::new();
    let absent = m.capture_defaults_context();
    assert!(absent.authored_definition().is_none());
    m.set_document_paragraph_defaults(Some(Default::default()))
        .unwrap();
    let neutral = m.capture_defaults_context();
    assert!(neutral.authored_definition().is_some());
    assert_ne!(absent, neutral);
    assert!(absent.origin().same_origin(&neutral.origin()));
    let a = DocDefaultsOrigin::new();
    let b = DocDefaultsOrigin::new();
    let x = m
        .import_defaults_context(&a, Some(Default::default()), None, None)
        .unwrap();
    let y = m
        .import_defaults_context(&a, Some(Default::default()), None, None)
        .unwrap();
    let z = m
        .import_defaults_context(&b, Some(Default::default()), None, None)
        .unwrap();
    assert_eq!(x, y);
    assert_ne!(x, z);
    assert!(!m.paragraph_defaults_context_is_local(&x));
    let version = m.version();
    let invalid = RichStyle {
        font_size: Some(f32::NAN),
        ..RichStyle::plain()
    };
    assert!(m.set_document_character_defaults(Some(invalid)).is_err());
    assert_eq!(m.version(), version);
}

#[test]
fn g203_edge_channels_remain_below_originals_and_use_original_physical_topology() {
    let mut m = RichDocModel::new();
    let table = m.push_table(3, 3);
    let red = DocCellBorder::Solid {
        color: Color::rgb(200, 0, 0),
        width: 3.0,
    };
    let blue = DocCellBorder::Solid {
        color: Color::rgb(0, 0, 200),
        width: 2.0,
    };
    let edges = DocTableEdgeBorders {
        top: red,
        bottom: blue,
        left: red,
        right: blue,
        inside_horizontal: DocCellBorder::None,
        inside_vertical: DocCellBorder::None,
    };
    assert!(m
        .set_table_border_fallback(table, Some(DocTableBorderDefaults::Edges(edges)))
        .unwrap());
    let t = m.block(0).as_table().unwrap();
    assert_eq!(
        t.border_fallback(),
        Some(DocTableBorderDefaults::Edges(edges))
    );
    assert_eq!(t.border_defaults(), None);
    assert!(t.cell(openapp_model::CellAddr::new(1, 1)).is_none());
    assert!(t.border_segments().is_empty());
    for dir in [Direction::Ltr, Direction::Rtl] {
        let first = t
            .resolved_cell_props_in(openapp_model::CellAddr::new(0, 0), dir.into())
            .unwrap()
            .borders;
        assert_eq!(first.top, red);
        assert_eq!(first.bottom, DocCellBorder::None);
        assert_eq!(
            if dir == Direction::Ltr {
                first.left
            } else {
                first.right
            },
            if dir == Direction::Ltr { red } else { blue }
        );
        let middle = t
            .resolved_cell_props_in(openapp_model::CellAddr::new(1, 1), dir.into())
            .unwrap();
        assert_eq!(middle.borders.top, DocCellBorder::None);
        assert_eq!(middle.borders.left, DocCellBorder::None);
    }
    let version = m.version();
    assert!(!m
        .set_table_border_fallback(table, Some(DocTableBorderDefaults::Edges(edges)))
        .unwrap());
    assert_eq!(m.version(), version);
    let mut invalid = edges;
    invalid.inside_vertical = DocCellBorder::Solid {
        color: Color::rgb(0, 0, 0),
        width: f32::NAN,
    };
    assert!(m
        .set_table_border_fallback(table, Some(DocTableBorderDefaults::Edges(invalid)))
        .is_err());
    assert_eq!(m.version(), version);
    let legacy = DocCellBorders {
        top: red,
        ..Default::default()
    };
    m.set_table_border_defaults(table, Some(legacy)).unwrap();
    assert_eq!(
        m.block(0).as_table().unwrap().border_fallback(),
        Some(DocTableBorderDefaults::PerCell(legacy))
    );
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .resolved_cell_props(openapp_model::CellAddr::new(1, 1))
            .unwrap()
            .borders
            .top,
        red
    );
}

#[test]
fn g204_complete_query_retains_explicit_automatic_and_mixed_source() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "ab");
    let all = selection(&m, 0, 2);
    assert_eq!(
        m.run_format(all).unwrap().sample_source(|s| (
            s.languages.get(RunLanguageRole::Primary).cloned(),
            s.direct.contains(RunStyleField::Language)
        )),
        DocFormatValue::Uniform((None, false))
    );
    m.edit_runs(
        DocSelection {
            anchor: Some(address(&m, 0, 0)),
            caret: address(&m, 0, 1),
        },
        RunEdit::Language {
            role: RunLanguageRole::Primary,
            language: None,
        },
    );
    assert_eq!(
        m.run_format(all).unwrap().sample_source(|s| (
            s.languages.get(RunLanguageRole::Primary).cloned(),
            s.direct.contains(RunStyleField::Language)
        )),
        DocFormatValue::Mixed
    );
    let at = DocSelection {
        caret: address(&m, 0, 2),
        anchor: None,
    };
    let version = m.version();
    let query = m
        .run_format(at)
        .unwrap()
        .with_insertion_edits(&[RunEdit::Kerning(Some(KerningPolicy::Disabled))])
        .unwrap();
    assert_eq!(
        query.insertion_source().unwrap().style().kerning,
        Some(KerningPolicy::Disabled)
    );
    assert_eq!(
        query.insertion_style().unwrap().kerning,
        Some(KerningPolicy::Disabled)
    );
    assert_eq!(m.version(), version);
}

#[test]
fn g206_hidden_counter_captures_adopt_once_and_stored_factory_retains_both_sequences() {
    let mut source = RichDocModel::new();
    source.push_table(1, 1);
    let mut authored = DocListDefinition::default();
    authored.levels[0].start = std::num::NonZeroU32::new(7).unwrap();
    let mut ambient_definition = DocListDefinition::default();
    ambient_definition.levels[0].start = std::num::NonZeroU32::new(3).unwrap();
    let first = source.create_list_instance_with_definition(authored.clone());
    let lower = source.create_list_instance_with_definition(ambient_definition.clone());
    let mut ambient = DocAmbientDefaults::default();
    ambient.paragraph.paragraph.list = ListStyle::Numbered;
    ambient.paragraph.paragraph.list_instance = Some(lower);
    source.set_document_ambient_defaults(Some(ambient)).unwrap();
    source
        .set_document_paragraph_defaults(Some(DocParagraphDefaults {
            paragraph: (crate::ParagraphProps::default())
                .with_list(ListStyle::Numbered)
                .with_list_instance(Some(first)),
            ..Default::default()
        }))
        .unwrap();
    let captured = source
        .block(0)
        .as_table()
        .unwrap()
        .paragraph_defaults_context()
        .unwrap()
        .clone();
    drop(source);
    let mut destination = RichDocModel::new();
    let table = destination.push_table(1, 1);
    assert!(destination
        .set_table_paragraph_defaults_context(table, Some(captured.clone()))
        .unwrap());
    let adopted = destination
        .block(0)
        .as_table()
        .unwrap()
        .paragraph_defaults_context()
        .unwrap()
        .clone();
    let first_adopted = adopted
        .authored_definition()
        .unwrap()
        .paragraph
        .list_instance
        .unwrap();
    let lower_adopted = adopted
        .ambient_defaults()
        .unwrap()
        .paragraph
        .paragraph
        .list_instance
        .unwrap();
    assert_ne!(first_adopted, first);
    assert_ne!(lower_adopted, lower);
    assert_ne!(first_adopted, lower_adopted);
    assert_eq!(destination.list_definition(first_adopted), Some(&authored));
    assert_eq!(
        destination.list_definition(lower_adopted),
        Some(&ambient_definition)
    );
    let count = destination.list_instances().count();
    let revision = destination.version();
    assert!(
        !destination
            .set_table_paragraph_defaults_context(table, Some(captured))
            .unwrap(),
        "same foreign snapshot is a no-op after deterministic native adoption"
    );
    assert_eq!(destination.version(), revision);
    assert_eq!(destination.list_instances().count(), count);
    let decoded = destination
        .import_defaults_context(
            &adopted.origin(),
            adopted.authored_definition().cloned(),
            adopted.character_defaults().cloned(),
            adopted.ambient_defaults().cloned(),
        )
        .unwrap();
    assert_eq!(decoded, adopted);
    assert!(!destination
        .set_table_paragraph_defaults_context(table, Some(decoded))
        .unwrap());
    assert!(destination.insert_row(0, 1));
    let cell = destination
        .block(0)
        .as_table()
        .unwrap()
        .cell_or_default(1, 0);
    assert_eq!(
        cell.paras[0]
            .formatting
            .effective(cell.paras[0].props)
            .list_instance,
        Some(first_adopted)
    );
}

#[test]
fn g205_absent_source_character_context_stays_absent_inside_authored_destination() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "abc");
    let clip = source
        .slice_selection(DocSelection {
            anchor: Some(address(&source, 0, 1)),
            caret: address(&source, 0, 2),
        })
        .unwrap();
    assert!(!clip.has_styling());
    drop(source);
    let mut target = RichDocModel::new();
    target.insert_text(DocCaret::start(), "xy");
    target
        .set_document_character_defaults(Some(RichStyle {
            font_size: Some(26.0),
            ..RichStyle::plain()
        }))
        .unwrap();
    target
        .paste_special(
            DocSelection {
                caret: address(&target, 0, 1),
                anchor: None,
            },
            DocPaste::Source(&clip),
        )
        .unwrap();
    let query = target
        .run_format(DocSelection {
            anchor: Some(address(&target, 0, 1)),
            caret: address(&target, 0, 2),
        })
        .unwrap();
    assert_eq!(query.styles()[0].font_size, None);
    let captured = query.source_styles()[0].default_context.as_ref().unwrap();
    assert!(captured.authored_definition().is_none());
    assert!(captured.character_defaults().is_none());
    assert!(captured.ambient_defaults().is_none());
    target
        .set_document_character_defaults(Some(RichStyle {
            font_size: Some(30.0),
            ..RichStyle::plain()
        }))
        .unwrap();
    assert_eq!(
        target
            .run_format(DocSelection {
                anchor: Some(address(&target, 0, 1)),
                caret: address(&target, 0, 2)
            })
            .unwrap()
            .styles()[0]
            .font_size,
        None
    );
}

#[test]
fn g205_local_and_historical_captures_are_compared_to_the_actual_receiving_context() {
    let mut local = RichDocModel::new();
    local.insert_text(DocCaret::start(), "xyz");
    local
        .set_document_character_defaults(Some(RichStyle {
            font_size: Some(17.0),
            ..RichStyle::plain()
        }))
        .unwrap();
    let clip = local
        .slice_selection(DocSelection {
            anchor: Some(address(&local, 0, 0)),
            caret: address(&local, 0, 1),
        })
        .unwrap();
    let mut foreign = RichDocModel::new();
    foreign.insert_text(DocCaret::start(), "abc");
    foreign
        .set_document_character_defaults(Some(RichStyle {
            font_size: Some(23.0),
            ..RichStyle::plain()
        }))
        .unwrap();
    let foreign_clip = foreign.slice_selection(selection(&foreign, 0, 3)).unwrap();
    let all = selection(&local, 0, 3);
    local
        .paste_special(all, DocPaste::SourceParagraphs(&foreign_clip))
        .unwrap();
    let at = DocSelection {
        caret: address(&local, 0, 1),
        anchor: None,
    };
    local.paste_special(at, DocPaste::Source(&clip)).unwrap();
    let pasted = DocSelection {
        anchor: Some(address(&local, 0, 1)),
        caret: address(&local, 0, 2),
    };
    assert_eq!(
        local.run_format(pasted).unwrap().styles()[0].font_size,
        Some(17.0),
        "equal bank root is not equal recipient context"
    );
    assert!(local.run_format(pasted).unwrap().source_styles()[0]
        .default_context
        .is_some());
    let mut historical = RichDocModel::new();
    historical.insert_text(DocCaret::start(), "abc");
    historical
        .set_document_character_defaults(Some(RichStyle {
            font_size: Some(17.0),
            ..RichStyle::plain()
        }))
        .unwrap();
    let clip = historical
        .slice_selection(DocSelection {
            anchor: Some(address(&historical, 0, 0)),
            caret: address(&historical, 0, 1),
        })
        .unwrap();
    historical
        .set_document_character_defaults(Some(RichStyle {
            font_size: Some(29.0),
            ..RichStyle::plain()
        }))
        .unwrap();
    let at = DocSelection {
        caret: address(&historical, 0, 3),
        anchor: None,
    };
    historical
        .paste_special(at, DocPaste::Source(&clip))
        .unwrap();
    let pasted = DocSelection {
        anchor: Some(address(&historical, 0, 3)),
        caret: address(&historical, 0, 4),
    };
    assert_eq!(
        historical.run_format(pasted).unwrap().styles()[0].font_size,
        Some(17.0),
        "same origin does not erase a historical value"
    );
}

#[test]
fn g209_committed_link_target_crosses_styles_but_not_source_boundaries() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "alpha beta tail");
    let range = DocSelection {
        anchor: Some(address(&m, 0, 0)),
        caret: address(&m, 0, 10),
    };
    assert!(m
        .edit_runs(range, RunEdit::Link(Some("opaque:destination".into())))
        .unwrap());
    assert!(m
        .edit_runs(
            DocSelection {
                anchor: Some(address(&m, 0, 0)),
                caret: address(&m, 0, 5)
            },
            RunEdit::Flag {
                format: RunFormat::Bold,
                on: true
            }
        )
        .unwrap());
    let target = m.committed_link_at(address(&m, 0, 7)).unwrap();
    assert_eq!(target.destination(), "opaque:destination");
    assert_eq!(target.selection(), range);
    assert!(m.committed_link_at(address(&m, 0, 10)).is_none());
    let upstream = DocAddress::Document {
        block: m.block(0).id(),
        pos: BytePos(10),
        affinity: Affinity::Upstream,
    };
    assert_eq!(m.committed_link_at(upstream).unwrap(), target);
    assert!(m
        .edit_runs(target.selection(), RunEdit::Link(None))
        .unwrap());
    assert!(m.committed_link_at(address(&m, 0, 1)).is_none());
    assert_eq!(m.full_text(), "alpha beta tail");
    assert!(m.paragraph(0).text().style_at(BytePos(1)).bold);
}
#[test]
fn g211_direct_sparse_table_padding_wins_styles_but_keeps_cell_zero() {
    let mut m = RichDocModel::new();
    let table = m.push_table(2, 2);
    let index = m.blocks().position(|b| b.id() == table).unwrap();
    let style = |v| DocTableStyle {
        name: "padding".into(),
        rules: vec![DocTableStyleRule {
            region: DocTableStyleRegion::Whole,
            text: None,
            props: DocCellProps {
                insets: DocCellInsets::all(v),
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let id = m.create_table_style(style(12.0)).unwrap();
    m.bind_table_style(index, Some(&id)).unwrap();
    m.set_table_inset_defaults(table, Some(DocCellInsets::all(2.0)))
        .unwrap();
    m.set_table_direct_insets(
        table,
        Some(DocCellInsets {
            left: Some(24.0),
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(m.set_table_cell_props(
        index,
        openapp_model::CellAddr::new(0, 0),
        DocCellProps {
            insets: DocCellInsets {
                left: Some(0.0),
                ..Default::default()
            },
            ..Default::default()
        }
    ));
    m.update_table_style(&id, style(8.0)).unwrap();
    let t = m.block(index).as_table().unwrap();
    assert_eq!(
        t.resolved_cell_props(openapp_model::CellAddr::new(0, 0))
            .unwrap()
            .insets
            .left,
        Some(0.0)
    );
    let p = t
        .resolved_cell_props(openapp_model::CellAddr::new(1, 1))
        .unwrap();
    assert_eq!(p.insets.left, Some(24.0));
    assert_eq!(p.insets.top, Some(8.0));
    assert!(m.insert_row(index, 2));
    assert_eq!(
        m.block(index)
            .as_table()
            .unwrap()
            .resolved_cell_props(openapp_model::CellAddr::new(2, 1))
            .unwrap()
            .insets
            .left,
        Some(24.0)
    );
    let version = m.version();
    assert!(m
        .set_table_direct_insets(table, Some(DocCellInsets::all(f32::NAN)))
        .is_err());
    assert_eq!(m.version(), version);
}
#[test]
fn g213_column_rule_bands_follow_native_unequal_frames_and_retained_source() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "actual native column ink");
    let setup = (crate::PageSetup::default())
        .with_page_width(320.0)
        .with_page_height(220.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_columns(PageColumns::Explicit(
            vec![
                PageColumn {
                    width: 80.0,
                    gap_after: 20.0,
                },
                PageColumn {
                    width: 180.0,
                    gap_after: 0.0,
                },
            ]
            .into(),
        ))
        .with_column_rule(Some(PageColumnRule {
            width: 2.0,
            color: Color::rgb(19, 231, 91),
        }));
    assert!(m.set_page_setup(setup));
    let mut index = DocLayoutIndex::new();
    let mut pages = DocPageLayout::new();
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    assert!(index
        .prepare_pages(&m, &base, &mut pages, m.page_setup(), None, None)
        .unwrap());
    let bands = pages.pages()[0].column_rule_bands();
    assert_eq!(bands.len(), 1);
    assert_eq!(
        [
            bands[0].0.origin.x,
            bands[0].0.origin.y,
            bands[0].0.size.width,
            bands[0].0.size.height
        ],
        [109.0, 20.0, 2.0, 180.0]
    );
    let old = m.clone();
    let mut next = m.page_setup();
    next.column_rule = None;
    assert!(m.set_page_setup(next));
    m.restore(&old);
    assert!(m.page_setup().column_rule.is_some());
}
// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g214_overflow_wrap_is_native_opt_in_and_preserves_clusters_source_and_cache() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let text = "áabcdefghijklmnopqrstuvwxyz";
    let normal = engine.layout(text, &style, 48.0, openapp_geo::LayoutDirection::Ltr);
    let anywhere = engine.layout_with_paragraph_options(
        text,
        &style,
        48.0,
        (crate::ParagraphOptions::default()).with_overflow_wrap(OverflowWrap::Anywhere),
        LayoutDirection::Ltr,
    );
    assert_eq!(normal.line_count(), 1);
    assert!(anywhere.line_count() > 1);
    assert_eq!(anywhere.text_byte_len(), text.len());
    for line in 0..anywhere.line_count() {
        let range = anywhere.line_range(line);
        assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
        assert!(!(1..3).contains(&range.end));
    }
    assert_ne!(
        ShapingKey::new(&style, &ParagraphOptions::default(), LayoutDirection::Ltr),
        ShapingKey::new(
            &style,
            &(crate::ParagraphOptions::default()).with_overflow_wrap(OverflowWrap::Anywhere),
            LayoutDirection::Ltr
        )
    );
    let mut fields = ParagraphStyleFields::EMPTY;
    fields.use_components(ParagraphStyleField::Indents);
    fields.insert(ParagraphStyleField::OverflowWrap);
    assert!(fields.uses_components(ParagraphStyleField::Indents));
    fields.remove(ParagraphStyleField::OverflowWrap);
    assert!(fields.uses_components(ParagraphStyleField::Indents));
    let mut m = RichDocModel::new();
    let mut def = paragraph_style("wrap");
    def.paragraph.overflow_wrap = OverflowWrap::Anywhere;
    let id = m.create_paragraph_style(def).unwrap();
    m.bind_paragraph_style(selection(&m, 0, 0), Some(&id))
        .unwrap();
    assert_eq!(
        m.paragraph(0).effective_props().overflow_wrap,
        OverflowWrap::Anywhere
    );
    let at = selection(&m, 0, 0);
    assert!(m.edit_paragraphs(at, DocParagraphEdit::OverflowWrap(OverflowWrap::Normal)));
    assert_eq!(
        m.paragraph(0).effective_props().overflow_wrap,
        OverflowWrap::Normal
    );
}
// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g215_atomic_scale_down_uses_destination_width_after_column_advance() {
    use std::rc::Rc;
    for explicit_break in [false, true] {
        let mut m = RichDocModel::new();
        let prefix = if explicit_break {
            "head".to_owned()
        } else {
            "a b c d e f g h i j k l m n o p q r s t u v w x y z ".repeat(5)
        };
        m.insert_text(DocCaret::start(), &prefix);
        let setup = (crate::PageSetup::default())
            .with_page_width(700.0)
            .with_page_height(260.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 384.0,
                        gap_after: 24.0,
                    },
                    PageColumn {
                        width: 192.0,
                        gap_after: 0.0,
                    },
                ]
                .into(),
            ));
        assert!(m.set_page_setup(setup));
        if explicit_break {
            m.push_column_break();
        }
        let embed = m.push_embed(Rc::new("image"));
        let at = m.blocks().position(|b| b.id() == embed).unwrap();
        assert!(m.set_embed_sizing(
            at,
            DocEmbedSizing::ScaleDown(openapp_geo::Size {
                width: 600.0,
                height: 300.0
            })
        ));
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &m,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                &mut pages,
                m.page_setup(),
                None,
                None
            )
            .unwrap());
        if !explicit_break {
            assert!(
                index.entries()[0].height + 192.0 > m.page_setup().content_height(),
                "preceding native content must really overflow the first-column budget"
            );
        }
        let (page, slice) = pages
            .pages()
            .iter()
            .find_map(|page| {
                page.slices
                    .iter()
                    .find(|s| s.block == embed)
                    .map(|s| (page, s))
            })
            .unwrap();
        let width = page.slice_column_rect(slice).unwrap().size.width;
        let prepared = page.prepared_layout(slice).unwrap();
        let size = prepared.embed_size.unwrap();
        assert_eq!(size.width, width.min(600.0));
        assert_eq!(size.height, size.width / 2.0);
        assert_eq!(slice.height, size.height);
        assert_eq!(
            slice.column, 1,
            "both a forced break and actual overflow must select the narrow destination"
        );
        assert_eq!(
            size,
            openapp_geo::Size {
                width: 192.0,
                height: 96.0
            }
        );
        assert_eq!(
            m.block(at).as_embed().unwrap().sizing(),
            DocEmbedSizing::ScaleDown(openapp_geo::Size {
                width: 600.0,
                height: 300.0
            })
        );
    }
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn g214_styled_tabs_and_extended_clusters_use_the_same_native_overflow_policy() {
    use unicode_segmentation::UnicodeSegmentation as _;
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    for text in [
        "áabcdefghijklmnopqrstuvwxyz",
        "👩‍👩‍👧‍👦abcdefghijklmnopqrstuvwxyz",
        "prefix\tabcdefghijklmnopqrstuvwxyz",
    ] {
        let mut raw = StyledString::with_text(text, RichStyle::plain());
        raw.set_style(
            BytePos(0)..BytePos(text.len()),
            RichStyle {
                bold: true,
                ..RichStyle::plain()
            },
        );
        let opts = (crate::ParagraphOptions::default())
            .with_overflow_wrap(OverflowWrap::Anywhere)
            .with_tab_width(Some(40.0))
            .with_first_line(4.0);
        let shaped = engine.layout_styled_with_options(
            &raw,
            &style,
            60.0,
            opts,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(shaped.line_count() > 1);
        assert_eq!(shaped.text_byte_len(), text.len());
        let boundaries: std::collections::BTreeSet<_> = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        for line in 0..shaped.line_count() {
            let range = shaped.line_range(line);
            assert!(
                boundaries.contains(&range.start) && boundaries.contains(&range.end),
                "native fallback split an extended cluster: {range:?}"
            );
        }
    }
    assert!(
        engine.measure_intrinsic_min_width_with_paragraph_options(
            "abcdefghijklmnopqrstuvwxyz",
            &style,
            &crate::ParagraphOptions::default().with_overflow_wrap(OverflowWrap::Anywhere)
        ) < engine.measure_intrinsic_min_width("abcdefghijklmnopqrstuvwxyz", &style)
    );
}
#[test]
fn g209_committed_link_queries_keep_original_cells_regions_and_object_barriers() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    let table = m.push_table(1, 1);
    let index = m.blocks().position(|b| b.id() == table).unwrap();
    let mut style = RichStyle::plain();
    style.link = Some("same".into());
    let mut text = StyledString::with_text("leftright", style.clone());
    text.insert_object(BytePos(4), std::rc::Rc::new("barrier"));
    assert!(m.set_table_cell(
        index,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell {
            paras: vec![CellParagraph {
                text,
                ..Default::default()
            }],
            ..Default::default()
        }
    ));
    let t = m.block(index).as_table().unwrap();
    let point = |pos| DocAddress::Cell {
        table,
        row: t.row_id(0).unwrap(),
        col: t.col_id(0).unwrap(),
        pos: BytePos(pos),
        affinity: Affinity::Downstream,
    };
    let left = m.committed_link_at(point(1)).unwrap();
    let right = m.committed_link_at(point(8)).unwrap();
    assert_ne!(left.selection(), right.selection());
    assert!(m.committed_link_at(point(4)).is_none());
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("region", style),
            ..Default::default()
        }])
        .unwrap();
    let block = m.region(region).unwrap().paragraphs()[0].id();
    let target = m
        .committed_link_at(DocAddress::Region {
            region,
            block,
            pos: BytePos(2),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert!(matches!(target.selection().caret,DocAddress::Region{region:owner,..}if owner==region));
    assert_eq!(target.destination(), "same");
}

#[test]
fn g242_mapped_case_keeps_raw_run_boundaries_context_and_anchor_gravity() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "aßΟΣe\u{301}");
    m.set_run_format(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        DocCaret {
            block: 0,
            pos: BytePos(3),
        },
        RunFormat::Bold,
        true,
    );
    let sharp = m.paragraph(0).text().style_at(BytePos(1)).clone();
    let boundary = address(&m, 0, 3);
    let anchor = m.create_anchor(boundary, AnchorGravity::After).unwrap();
    let end = m.paragraph(0).text().len().0;
    let selected = selection(&m, 0, end);
    let after = m
        .transform_text(selected, openapp_style::TextTransform::Uppercase)
        .unwrap();
    assert_eq!(m.paragraph(0).text().as_str(), "ASSΟΣE\u{301}");
    assert_eq!(m.paragraph(0).text().style_at(BytePos(1)), &sharp);
    assert_eq!(m.paragraph(0).text().style_at(BytePos(2)), &sharp);
    assert_eq!(
        m.reference_selection(anchor).unwrap().caret,
        address(&m, 0, 3)
    );
    assert_eq!(after.caret, address(&m, 0, m.paragraph(0).text().len().0));
    let version = m.version();
    assert_eq!(
        m.transform_text(after, openapp_style::TextTransform::Uppercase),
        Some(after)
    );
    assert_eq!(m.version(), version);
    let mut sigma = RichDocModel::new();
    sigma.insert_text(DocCaret::start(), "ΟΣ");
    sigma.set_run_format(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        RunFormat::Italic,
        true,
    );
    let range = selection(&sigma, 0, 4);
    sigma
        .transform_text(range, openapp_style::TextTransform::Lowercase)
        .unwrap();
    assert_eq!(
        sigma.paragraph(0).text().as_str(),
        "ος",
        "context crosses raw style boundaries"
    );
    assert!(sigma.paragraph(0).text().style_at(BytePos(2)).italic);
}
#[test]
fn g242_same_source_operation_handles_original_cells_regions_and_field_barriers() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "body");
    let table = m.push_table(1, 1);
    let index = m.blocks().position(|b| b.id() == table).unwrap();
    assert!(m.set_table_cell(
        index,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::with_text("straße", RichStyle::plain())
    ));
    let t = m.block(index).as_table().unwrap();
    let start = DocAddress::Cell {
        table,
        row: t.row_id(0).unwrap(),
        col: t.col_id(0).unwrap(),
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    };
    let mut end = start;
    if let DocAddress::Cell { pos, .. } = &mut end {
        pos.0 = 7;
    }
    let after = m
        .transform_text(
            DocSelection::new(end).with_anchor(Some(start)),
            openapp_style::TextTransform::Uppercase,
        )
        .unwrap();
    assert_eq!(
        m.block(index)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "STRASSE"
    );
    assert_eq!(after.caret, end);
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("hello", RichStyle::plain()),
            ..Default::default()
        }])
        .unwrap();
    let block = m.region(region).unwrap().paragraphs()[0].id();
    let start = DocAddress::Region {
        region,
        block,
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    };
    let end = DocAddress::Region {
        region,
        block,
        pos: BytePos(5),
        affinity: Affinity::Downstream,
    };
    m.transform_text(
        DocSelection::new(start).with_anchor(Some(end)),
        openapp_style::TextTransform::Capitalize,
    )
    .unwrap();
    assert_eq!(
        m.region(region).unwrap().paragraphs()[0].text().as_str(),
        "Hello"
    );
    let source = m.search_segments();
    assert!(source.iter().any(|s| s.text() == "STRASSE"));
    assert!(source.iter().any(|s| s.text() == "Hello"));
    let body = address(&m, 0, 0);
    assert!(m
        .transform_text(
            DocSelection::new(body).with_anchor(Some(start)),
            openapp_style::TextTransform::Lowercase
        )
        .is_none());
}
#[test]
fn g249_atomic_permutation_preserves_original_policy_and_refuses_torn_spans() {
    let mut m = RichDocModel::new();
    let id = m.push_table(4, 2);
    let index = m.blocks().position(|b| b.id() == id).unwrap();
    for r in 0..4 {
        assert!(m.set_table_cell(
            index,
            openapp_model::CellAddr::new(r, 0),
            StyledParagraphCell::with_text(format!("row{r}"), RichStyle::plain())
        ));
    }
    assert!(m.resize_row(index, 0, 31.0));
    let original: Vec<_> = (0..4)
        .map(|r| m.block(index).as_table().unwrap().row_id(r).unwrap())
        .collect();
    let desired = vec![original[2], original[0], original[3], original[1]];
    assert!(m.reorder_table_rows(id, &desired));
    let t = m.block(index).as_table().unwrap();
    assert_eq!(t.row_id(0), Some(original[2]));
    assert_eq!(t.cell_or_default(1, 0).flat_text(), "row0");
    let version = m.version();
    assert!(m.reorder_table_rows(id, &desired));
    assert_eq!(m.version(), version);
    assert!(!m.reorder_table_rows(id, &[original[0]; 4]));
    assert_eq!(m.version(), version);
    assert!(m.merge_table_cells(index, openapp_model::CellRect::new(0, 0, 1, 0)));
    let version = m.version();
    assert!(!m.reorder_table_rows(id, &original));
    assert_eq!(m.version(), version);
    assert_eq!(m.block(index).as_table().unwrap().merged_spans().len(), 1);
}
#[test]
fn g250_retained_placement_is_orthogonal_to_sizing_and_uses_native_bidi_alignment() {
    let mut m = RichDocModel::new();
    let id = m.push_embed(std::rc::Rc::new("image"));
    let index = m.blocks().position(|b| b.id() == id).unwrap();
    assert!(m.set_embed_sizing(
        index,
        DocEmbedSizing::Explicit(openapp_geo::Size {
            width: 100.0,
            height: 30.0
        })
    ));
    let placement = DocEmbedPlacement::Relative(openapp_geo::Alignment::EndTop);
    assert!(m.set_embed_placement(id, placement));
    let e = m.block(index).as_embed().unwrap();
    assert_eq!(
        e.sizing(),
        DocEmbedSizing::Explicit(openapp_geo::Size {
            width: 100.0,
            height: 30.0
        })
    );
    assert_eq!(e.placement(), placement);
    assert_eq!(
        placement.resolved_offset(400.0, 100.0, openapp_geo::LayoutDirection::Ltr),
        300.0
    );
    assert_eq!(
        placement.resolved_offset(400.0, 100.0, openapp_geo::LayoutDirection::Rtl),
        0.0
    );
    let before = m.version();
    assert!(m.set_embed_placement(id, placement));
    assert_eq!(m.version(), before);
    assert!(!m.set_embed_placement(id, DocEmbedPlacement::Offset(f32::NAN)));
    assert_eq!(m.version(), before);
    assert!(m.set_embed_x_offset(index, -10.0));
    assert_eq!(
        m.block(index).as_embed().unwrap().placement(),
        DocEmbedPlacement::Offset(-10.0)
    );
}
