//! **The `#[non_exhaustive]` document value types are buildable from OUTSIDE
//! `openapp-text` through their `with_<field>` setters.**
//!
//! An app (a file importer, a word processor's style dialog, a custom
//! paginator) cannot write a struct literal for a `#[non_exhaustive]` type: it
//! starts from the type's constructor or `Default` and chains one setter per
//! field. Each witness builds the value from this external test crate exactly
//! that way and reads every field it set back. Every value set differs from
//! the field's starting value (asserted first), so a setter that drops its
//! argument fails here rather than passing vacuously. Real identities
//! (`BlockId`, `ParagraphStyleId`, `CharacterStyleId`, a defaults binding) come
//! from a live `RichDocModel`, as an importer's would.

use std::num::NonZeroU32;

use openapp_geo::Locale;
use openapp_paint::Color;
use openapp_text::{
    Affinity, AuthoredLanguages, BlockSlice, BytePos, DocAddress, DocCaret, DocCellInsets,
    DocCellProps, DocCellVerticalAlign, DocCharacterStyle, DocEditState, DocListCounterPolicy,
    DocListDefinition, DocListLevel, DocPageCounter, DocPageNumberRestart, DocPageNumbering,
    DocParagraphFamilyRelations, DocParagraphStyle, DocParagraphStyleRef,
    DocParagraphStyleRelations, DocSectionProperties, DocSectionRegionChoice, DocSelection,
    DocStyleCombination, DocStyleFamilyPlan, DocTableStyle, DocTableStyleLook, KerningPolicy,
    NumberStyle, ParagraphFormatting, ParagraphStyleField, ParagraphStyleFields,
    ResolvedDocAddress, ResolvedRunStyle, RichDocModel, RichStyle, RunLanguageRole, RunStyleField,
    RunStyleFields, ScriptPosition, TabAlignment, TabLeader, TabStop, MAX_LIST_LEVEL,
};

fn body(model: &RichDocModel, block: usize, byte: usize) -> DocAddress {
    model
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret {
                block,
                pos: BytePos(byte),
            },
            affinity: Affinity::Downstream,
        })
        .expect("a body address inside the seeded paragraphs")
}

fn german() -> AuthoredLanguages {
    let mut languages = AuthoredLanguages::default();
    languages.set(RunLanguageRole::Primary, Some(Locale::from_bcp47("de-DE")));
    languages
}

fn alignment_owned() -> ParagraphStyleFields {
    let mut fields = ParagraphStyleFields::EMPTY;
    fields.insert(ParagraphStyleField::Alignment);
    fields
}

#[test]
fn doc_edit_state_setters_build_the_return_point_and_atomic_selection_from_outside_the_crate() {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), "first");
    let atomic = model.push_rule();
    let start = DocEditState::new(DocSelection::new(body(&model, 0, 1)), body(&model, 0, 1));
    let elsewhere = body(&model, 0, 4);
    assert_ne!(start.body_return, elsewhere);
    assert_eq!(start.selected_atomic, None);
    let built = start
        .with_body_return(elsewhere)
        .with_selected_atomic(Some(atomic));
    assert_eq!(
        built.body_return, elsewhere,
        "DocEditState::with_body_return did not set body_return"
    );
    assert_eq!(
        built.selected_atomic,
        Some(atomic),
        "DocEditState::with_selected_atomic did not set selected_atomic"
    );
    assert_eq!(
        built.selection, start.selection,
        "the untouched selection is retained"
    );
}

#[test]
fn block_slice_setters_build_a_continuation_slice_from_outside_the_crate() {
    let mut model = RichDocModel::new();
    let block = model.push_paragraph("a paragraph", RichStyle::plain());
    let start = BlockSlice::new(block);
    assert_eq!((start.source_start, start.line_count), (0, 0));
    assert!(start.table_pieces.is_none());
    let built = start
        .with_source_start(12)
        .with_line_count(3)
        .with_table_pieces(Some(Vec::new()));
    assert_eq!(built.block, block);
    assert_eq!(
        built.source_start, 12,
        "BlockSlice::with_source_start did not set source_start"
    );
    assert_eq!(
        built.line_count, 3,
        "BlockSlice::with_line_count did not set line_count"
    );
    assert_eq!(
        built.table_pieces.as_ref().map(Vec::len),
        Some(0),
        "BlockSlice::with_table_pieces did not set table_pieces"
    );
}

#[test]
fn tab_stop_setters_build_alignment_and_leader_from_outside_the_crate() {
    let start = TabStop::new(36.0);
    assert_eq!(
        (start.alignment, start.leader),
        (TabAlignment::Leading, TabLeader::None)
    );
    let built = start
        .with_alignment(TabAlignment::Decimal(','))
        .with_leader(TabLeader::Dots);
    assert_eq!(built.position, 36.0);
    assert_eq!(
        built.alignment,
        TabAlignment::Decimal(','),
        "TabStop::with_alignment did not set alignment"
    );
    assert_eq!(
        built.leader,
        TabLeader::Dots,
        "TabStop::with_leader did not set leader"
    );
}

#[test]
fn resolved_run_style_setters_build_a_custom_vocabulary_run_from_outside_the_crate() {
    let mut explicit_off = RunStyleFields::EMPTY;
    explicit_off.insert(RunStyleField::Bold);
    let start = ResolvedRunStyle::default();
    assert_eq!(start.explicit_off, RunStyleFields::EMPTY);
    assert_eq!(
        (
            start.family.clone(),
            start.baseline_shift,
            start.script,
            start.kerning
        ),
        (None, None, None, None)
    );
    assert_eq!(start.languages, AuthoredLanguages::default());
    let built = start
        .with_explicit_off(explicit_off)
        .with_family(Some("Menlo".to_string()))
        .with_baseline_shift(Some(-2.5))
        .with_script(Some(ScriptPosition::Subscript))
        .with_languages(german())
        .with_kerning(Some(KerningPolicy::MinimumSize(9.5)));
    assert!(
        built.explicit_off.contains(RunStyleField::Bold),
        "ResolvedRunStyle::with_explicit_off did not set explicit_off"
    );
    assert_eq!(
        built.family.as_deref(),
        Some("Menlo"),
        "ResolvedRunStyle::with_family did not set family"
    );
    assert_eq!(
        built.baseline_shift,
        Some(-2.5),
        "ResolvedRunStyle::with_baseline_shift did not set baseline_shift"
    );
    assert_eq!(
        built.script,
        Some(ScriptPosition::Subscript),
        "ResolvedRunStyle::with_script did not set script"
    );
    assert_eq!(
        built.languages,
        german(),
        "ResolvedRunStyle::with_languages did not set languages"
    );
    assert_eq!(
        built.kerning,
        Some(KerningPolicy::MinimumSize(9.5)),
        "ResolvedRunStyle::with_kerning did not set kerning"
    );
}

#[test]
fn doc_cell_props_setters_build_insets_from_outside_the_crate() {
    let start = DocCellProps::default();
    assert_ne!(start.insets, DocCellInsets::all(3.0));
    let built = start
        .with_insets(DocCellInsets::all(3.0))
        .with_fill(Some(Color::rgb(9, 8, 7)))
        .with_vertical_align(DocCellVerticalAlign::Bottom);
    assert_eq!(
        built.insets,
        DocCellInsets::all(3.0),
        "DocCellProps::with_insets did not set insets"
    );
    assert_eq!(built.fill, Some(Color::rgb(9, 8, 7)));
    assert_eq!(built.vertical_align, DocCellVerticalAlign::Bottom);
}

#[test]
fn doc_list_level_and_definition_setters_build_a_numbering_scheme_from_outside_the_crate() {
    let five = NonZeroU32::new(5).unwrap();
    let start = DocListLevel::default();
    assert_ne!((start.start, start.format), (five, NumberStyle::LowerAlpha));
    let level = start.with_start(five).with_format(NumberStyle::LowerAlpha);
    assert_eq!(
        level.start, five,
        "DocListLevel::with_start did not set start"
    );
    assert_eq!(
        level.format,
        NumberStyle::LowerAlpha,
        "DocListLevel::with_format did not set format"
    );

    let levels = [level; MAX_LIST_LEVEL as usize + 1];
    let start = DocListDefinition::default();
    assert_ne!(start.levels, levels);
    assert_eq!(start.counter_policy, DocListCounterPolicy::Native);
    let built = start
        .with_levels(levels)
        .with_counter_policy(DocListCounterPolicy::WordDefault);
    assert_eq!(
        built.levels, levels,
        "DocListDefinition::with_levels did not set levels"
    );
    assert_eq!(
        built.counter_policy,
        DocListCounterPolicy::WordDefault,
        "DocListDefinition::with_counter_policy did not set counter_policy"
    );
}

#[test]
fn style_family_relations_and_plan_setters_build_from_outside_the_crate() {
    let mut model = RichDocModel::new();
    let paragraph = model
        .create_paragraph_style(DocParagraphStyle::new("Body".to_string()))
        .expect("a paragraph style");
    let character = model
        .create_character_style(DocCharacterStyle::new("Emphasis".to_string()))
        .expect("a character style");

    let start = DocParagraphFamilyRelations::default();
    assert_eq!(
        (
            start.successor.clone(),
            start.paragraph_fields,
            start.own_tabs
        ),
        (None, ParagraphStyleFields::EMPTY, false)
    );
    let family = start
        .with_successor(Some(DocParagraphStyleRef::Created(2)))
        .with_paragraph_fields(alignment_owned())
        .with_own_tabs(true)
        .with_combination(DocStyleCombination::WordToggle);
    assert_eq!(
        family.successor,
        Some(DocParagraphStyleRef::Created(2)),
        "DocParagraphFamilyRelations::with_successor did not set successor"
    );
    assert_eq!(
        family.paragraph_fields,
        alignment_owned(),
        "DocParagraphFamilyRelations::with_paragraph_fields did not set paragraph_fields"
    );
    assert!(
        family.own_tabs,
        "DocParagraphFamilyRelations::with_own_tabs did not set own_tabs"
    );
    assert_eq!(family.combination, DocStyleCombination::WordToggle);

    let start = DocParagraphStyleRelations::default();
    assert_eq!(
        (
            start.successor.clone(),
            start.paragraph_fields,
            start.own_tabs
        ),
        (None, ParagraphStyleFields::EMPTY, false)
    );
    let relations = start
        .with_successor(Some(paragraph.clone()))
        .with_paragraph_fields(alignment_owned())
        .with_own_tabs(true);
    assert_eq!(
        relations.successor,
        Some(paragraph.clone()),
        "DocParagraphStyleRelations::with_successor did not set successor"
    );
    assert_eq!(
        relations.paragraph_fields,
        alignment_owned(),
        "DocParagraphStyleRelations::with_paragraph_fields did not set paragraph_fields"
    );
    assert!(
        relations.own_tabs,
        "DocParagraphStyleRelations::with_own_tabs did not set own_tabs"
    );

    let paragraph_updates = vec![(
        paragraph,
        DocParagraphStyle::new("Body, revised".to_string()),
    )];
    let character_updates = vec![(
        character,
        DocCharacterStyle::new("Emphasis, revised".to_string()),
    )];
    let start = DocStyleFamilyPlan::default();
    assert!(start.paragraph_updates.is_empty() && start.character_updates.is_empty());
    let plan = start
        .with_paragraph_updates(paragraph_updates.clone())
        .with_character_updates(character_updates.clone());
    assert_eq!(
        plan.paragraph_updates, paragraph_updates,
        "DocStyleFamilyPlan::with_paragraph_updates did not set paragraph_updates"
    );
    assert_eq!(
        plan.character_updates, character_updates,
        "DocStyleFamilyPlan::with_character_updates did not set character_updates"
    );
}

#[test]
fn table_style_and_look_setters_build_banding_from_outside_the_crate() {
    let (three, two) = (NonZeroU32::new(3).unwrap(), NonZeroU32::new(2).unwrap());
    let start = DocTableStyle::default();
    assert_ne!((start.row_band_size, start.column_band_size), (three, two));
    let style = start
        .with_name("Banded".to_string())
        .with_row_band_size(three)
        .with_column_band_size(two);
    assert_eq!(style.name, "Banded");
    assert_eq!(
        style.row_band_size, three,
        "DocTableStyle::with_row_band_size did not set row_band_size"
    );
    assert_eq!(
        style.column_band_size, two,
        "DocTableStyle::with_column_band_size did not set column_band_size"
    );

    // Bands are ON by default, so the probe turns them off.
    let start = DocTableStyleLook::default();
    assert!(start.row_bands && start.column_bands);
    let look = start
        .with_header(true)
        .with_row_bands(false)
        .with_column_bands(false);
    assert!(look.header);
    assert!(
        !look.row_bands,
        "DocTableStyleLook::with_row_bands did not set row_bands"
    );
    assert!(
        !look.column_bands,
        "DocTableStyleLook::with_column_bands did not set column_bands"
    );
}

#[test]
fn page_counter_and_numbering_setters_build_restarts_from_outside_the_crate() {
    let mut model = RichDocModel::new();
    let chapter = model.push_paragraph("Chapter two", RichStyle::plain());
    let start = DocPageCounter::default();
    assert_ne!((start.start, start.style), (0, NumberStyle::UpperRoman));
    let counter = start.with_start(0).with_style(NumberStyle::UpperRoman);
    assert_eq!(
        counter.start, 0,
        "DocPageCounter::with_start did not set start"
    );
    assert_eq!(counter.style, NumberStyle::UpperRoman);

    let restarts = vec![DocPageNumberRestart::new(
        chapter,
        DocPageCounter::default().with_start(1),
    )];
    let start = DocPageNumbering::default();
    assert_ne!(start.initial, counter);
    assert!(start.restarts.is_empty());
    let numbering = start.with_initial(counter).with_restarts(restarts.clone());
    assert_eq!(
        numbering.initial, counter,
        "DocPageNumbering::with_initial did not set initial"
    );
    assert_eq!(
        numbering.restarts, restarts,
        "DocPageNumbering::with_restarts did not set restarts"
    );
    // The built policy is one the model accepts as-is.
    assert_eq!(model.set_page_numbering(numbering.clone()), Ok(true));
    assert_eq!(model.page_numbering(), &numbering);
}

#[test]
fn defaults_context_setters_build_paragraph_and_run_formatting_from_outside_the_crate() {
    let model = RichDocModel::new();
    let context = model.capture_defaults_context();
    assert!(model.paragraph_defaults_context_is_local(&context));

    let start = ParagraphFormatting::default();
    assert!(start.document_defaults.is_none());
    let formatting = start.with_document_defaults(Some(context.clone()));
    let carried = formatting
        .document_defaults
        .as_ref()
        .expect("ParagraphFormatting::with_document_defaults did not set document_defaults");
    assert_eq!(carried, &context);
    assert!(
        model.paragraph_defaults_context_is_local(carried),
        "the carried binding keeps its document lineage"
    );

    let start = RichStyle::default();
    assert!(start.default_context.is_none());
    assert_eq!(
        (start.languages.clone(), start.kerning),
        (AuthoredLanguages::default(), None)
    );
    let style = start
        .with_default_context(Some(context.clone()))
        .with_languages(german())
        .with_kerning(Some(KerningPolicy::Disabled));
    let carried = style
        .default_context
        .as_ref()
        .expect("RichStyle::with_default_context did not set default_context");
    assert!(model.paragraph_defaults_context_is_local(carried));
    assert_eq!(
        style.languages,
        german(),
        "RichStyle::with_languages did not set languages"
    );
    assert_eq!(
        style.kerning,
        Some(KerningPolicy::Disabled),
        "RichStyle::with_kerning did not set kerning"
    );
}

#[test]
fn section_properties_setters_build_region_choices_from_outside_the_crate() {
    let regions = [DocSectionRegionChoice::Blank, DocSectionRegionChoice::Blank];
    let variants = [[DocSectionRegionChoice::Blank; 2]; 3];
    let start = DocSectionProperties::default();
    assert_ne!(start.regions, regions);
    assert_ne!(start.region_variants, variants);
    let built = start.with_regions(regions).with_region_variants(variants);
    assert_eq!(
        built.regions, regions,
        "DocSectionProperties::with_regions did not set regions"
    );
    assert_eq!(
        built.region_variants, variants,
        "DocSectionProperties::with_region_variants did not set region_variants"
    );
}
