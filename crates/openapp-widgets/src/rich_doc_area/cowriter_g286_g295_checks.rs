//! Native shared-editor refusal, atomic reveal and closed history witnesses.
use super::*;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_text::{Affinity, RunEdit};
use openapp_text::{
    DocAddress, DocRootStoryBinding, DocRootStoryChoice, DocRootStoryPlan, DocSectionStorySource,
    PageRegionRole, RegionParagraphContent,
};
use openapp_widget::{Sizable as _, Styled as _, WidgetApp};
fn command(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    key: &str,
    modifiers: Modifiers,
) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(key.into()),
            modifiers,
            repeat: false,
        }
        .build(),
    );
}
macro_rules! budget_witness {
    ($name:ident,$builder:expr) => {
        #[test]
        fn $name() {
            openapp_widgets_testkit::on_main(|| {
                with_mock_backend(|| {
                    openapp_text::install_default_text_model_registry_factory();
                    let builder = $builder.max_utf8_bytes(4);
                    let handle = builder.handle();
                    let field = builder.build();
                    let well = openapp_widget::build_arena::paint_build(|| {
                        crate::container().width(400.).height(80.).body(field)
                    });
                    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                        width: 500.,
                        height: 140.,
                    })
                    .install(WidgetApp::new_once(move || WidgetApp::root(well)));
                    h.tick_until_idle();
                    openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
                    h.tick_until_idle();
                    handle.select_all();
                    Clipboard::set_text("ab").unwrap();
                    assert!(handle.paste());
                    h.tick_until_idle();
                    assert_eq!(handle.text(), "ab");
                    command(&mut h, "z", Modifiers::ACCELERATOR);
                    h.tick_until_idle();
                    assert_eq!(handle.text(), "x");
                    handle.select_all();
                    let caret = handle.caret_signal().get().unwrap();
                    let before = (caret.peek_position(), caret.peek_selection());
                    for text in ["x^{22}".to_owned(), "a".to_owned() + &"\u{301}".repeat(8)] {
                        Clipboard::set_text(&text).unwrap();
                        assert!(!handle.paste());
                        h.tick_until_idle();
                        assert_eq!(handle.text(), "x");
                        assert_eq!((caret.peek_position(), caret.peek_selection()), before);
                        assert!(matches!(
                            handle.input_refusal_signal().get(),
                            Some(crate::TextInputRefusal::Utf8ByteLimit { limit: 4, .. })
                        ));
                    }
                    command(&mut h, "z", Modifiers::ACCELERATOR.with_shift(true));
                    h.tick_until_idle();
                    assert_eq!(
                        handle.text(),
                        "ab",
                        "refused input preserves the original Redo"
                    );
                    command(&mut h, "z", Modifiers::ACCELERATOR);
                    h.tick_until_idle();
                    assert_eq!(handle.text(), "x");
                    handle.select_all();
                    h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                        preedit: "a".to_owned() + &"\u{301}".repeat(8),
                        cursor: Some((1, 1)),
                    });
                    h.tick_until_idle();
                    assert_eq!(handle.text(), "x");
                    assert_eq!(
                        handle.replace_checked(0..1, "x^{22}"),
                        Err(openapp_text::TextError::InputLimitExceeded)
                    );
                    assert_eq!(handle.text(), "x");
                    assert!(handle.set_text_checked("é").is_ok());
                    h.tick_until_idle();
                    assert_eq!(handle.text(), "é");
                    // Existing trusted programmatic behavior is explicitly unchanged.
                    handle.set_text("original over budget");
                    assert_eq!(handle.text(), "original over budget");
                    assert!(handle.set_text_checked("reduced").is_ok());
                    assert_eq!(handle.text(), "reduced");
                })
            });
        }
    };
}
budget_witness!(
    g293_plain_field_whole_byte_refusal_preserves_selection_redo_and_ime,
    crate::text_field(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from("x")
    ))
);
budget_witness!(
    g293_plain_area_whole_byte_refusal_preserves_selection_redo_and_ime,
    crate::text_area(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from("x")
    ))
);
budget_witness!(
    g293_rich_field_whole_byte_refusal_preserves_selection_redo_and_ime,
    crate::rich_text_field(StyledString::with_text("x", RichStyle::plain()))
);
budget_witness!(
    g293_rich_area_whole_byte_refusal_preserves_selection_redo_and_ime,
    crate::rich_text_area(StyledString::with_text("x", RichStyle::plain()))
);

#[test]
fn g287_authored_root_is_one_history_with_exact_pending_and_session() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let shared = openapp_text::SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(shared.clone());
        let handle = area.handle();
        handle
            .edit_characters(
                shared.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let state = handle.edit_state();
        let pending = handle.pending_format.borrow().clone();
        let content = RegionParagraphContent::default().with_text(StyledString::with_text(
            "authored footer",
            RichStyle::plain().with_bold(true),
        ));
        let plan = DocRootStoryPlan::new(
            vec![DocSectionStorySource::Authored(vec![content])],
            vec![DocRootStoryBinding::new(
                PageRegionRole::Footer,
                None,
                DocRootStoryChoice::Source(0, Default::default()),
            )],
        );
        let out = handle.author_root_stories(shared.revision(), plan).unwrap();
        assert!(out.changed);
        let id = out.value[0].id();
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(
            shared.borrow_untracked().region(id).unwrap().paragraphs()[0]
                .text()
                .as_str(),
            "authored footer"
        );
        assert!(handle.undo());
        assert!(shared.borrow_untracked().region(id).is_none());
        assert_eq!(handle.edit_state(), state);
        assert!(*handle.pending_format.borrow() == pending);
        assert!(!handle.undo());
        assert!(handle.redo());
        assert!(shared.borrow_untracked().region(id).is_some());
    });
}
#[test]
fn g288_original_atomic_reveal_is_quiet_in_paged_and_continuous_views() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            let mut m = RichDocModel::new();
            m.insert_text(DocCaret::start(), "original caret");
            for _ in 0..35 {
                m.push_paragraph("before object", RichStyle::plain());
            }
            let id = m.push_embed(Rc::new(7_u32));
            let index = m.blocks().position(|b| b.id() == id).unwrap();
            assert!(m.set_embed_display(
                index,
                Some(Size {
                    width: 110.,
                    height: 95.
                })
            ));
            let address = DocAddress::Document {
                block: id,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            let shared = openapp_text::SharedRichDocModel::new(m);
            let area = rich_doc_area_shared(shared.clone())
                .paged(paged)
                .font_size(16.);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 600.,
                height: 320.,
            })
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.tick_until_idle();
            handle
                .edit_characters(
                    shared.revision(),
                    RunEdit::absolute_flag(RunFormat::Underline, true),
                )
                .unwrap();
            let before = handle.edit_state();
            let pending = handle.pending_format.borrow().clone();
            let history = handle.history_checkpoint();
            let revision = shared.revision();
            let target = handle.view_target(address).unwrap();
            let frame = handle
                .addressed_view_band(address)
                .expect("actual original atomic frame");
            assert!(frame.size.width > 0. && frame.size.height > 0.);
            handle.reveal_view_target(&target).unwrap();
            h.tick_until_idle();
            assert_eq!(shared.revision(), revision);
            assert_eq!(handle.edit_state(), before);
            assert!(*handle.pending_format.borrow() == pending);
            assert_eq!(handle.history_checkpoint(), history);
            let visible = handle.controller.offset_signal().peek();
            assert!(visible.y > 0.0);
            assert!(!handle.undo());
            if let Some(dir) = std::env::var_os("OPENAPP_G286_G295_OUTPUT") {
                let dir = std::path::Path::new(&dir);
                std::fs::create_dir_all(dir).unwrap();
                h.snapshot().write_png(&dir.join(if paged {
                    "g288-paged.png"
                } else {
                    "g288-continuous.png"
                }));
            }
            handle.insert_text(shared.revision(), "changed").unwrap();
            assert!(handle.reveal_view_target(&target).is_err());
        }
    });
}
#[cfg(feature = "pdf")]
#[test]
fn g289_g290_g291_frozen_pdf_captures_inherited_text_and_named_edges() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::{
            DocTableBorderDefaults, DocTableEdgeBorders, DocTableStyle, DocTableStyleLook,
            DocTableStyleRegion, DocTableStyleRule, DocTableStyleText,
        };
        let mut m = RichDocModel::new();
        let id = m.push_table(2, 1);
        let index = m.blocks().position(|b| b.id() == id).unwrap();
        for row in 0..2 {
            assert!(m.set_table_cell(
                index,
                CellAddr::new(row, 0),
                openapp_text::StyledParagraphCell::with_text(
                    if row == 0 {
                        "Conditional header"
                    } else {
                        "Ordinary body"
                    },
                    RichStyle::plain()
                )
            ));
        }
        let parent = m
            .create_table_style(
                DocTableStyle::default()
                    .with_name("root".into())
                    .with_rules(vec![DocTableStyleRule::new(
                        DocTableStyleRegion::FirstRow,
                        Default::default(),
                    )
                    .with_text(DocTableStyleText::new(
                        Default::default(),
                        RichStyle::plain().with_font_size(Some(30.)).with_bold(true),
                    ))]),
            )
            .unwrap();
        let child = m
            .create_table_style(
                DocTableStyle::default()
                    .with_name("child".into())
                    .with_parent(Some(parent.clone()))
                    .with_border_defaults(Some(DocTableBorderDefaults::Edges(
                        DocTableEdgeBorders::default().with_top(
                            openapp_text::DocCellBorder::Solid {
                                color: Color::rgb(240, 20, 30),
                                width: 2.,
                            },
                        ),
                    ))),
            )
            .unwrap();
        m.bind_table_style(index, Some(&child)).unwrap();
        m.set_table_style_look(index, DocTableStyleLook::default().with_first_row(true))
            .unwrap();
        let style = || RichDocPdfStyle {
            page_numbers: None,
            text: TextStyle::plain(16., Color::rgb(0, 0, 0)),
            computed: openapp_style::ComputedStyle::root_default(),
            theme: openapp_style::Theme::light(),
            direction: openapp_geo::LayoutDirection::Ltr,
            field_labels: Default::default(),
            block_gap: 8.,
            table_rule: openapp_widget::HairlineStyle::new(),
        };
        let frozen =
            RichDocPdfSnapshot::prepare(&m, style(), &EmbedRendererRegistry::new(), None).unwrap();
        m.update_table_style(
            &parent,
            DocTableStyle::default().with_name("changed".into()),
        )
        .unwrap();
        let bytes = frozen
            .to_bytes(
                &openapp_paint::pdf::PdfMetadata::default(),
                Default::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        if let Some(dir) = std::env::var_os("OPENAPP_G286_G295_OUTPUT") {
            let dir = std::path::Path::new(&dir);
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("g289-g291-frozen-table.pdf"), bytes).unwrap();
        }
    });
}

#[test]
fn g293_native_ime_gate_composes_inner_model_admission_through_history_and_shared_edit() {
    use openapp_text::{BytePos, EditHistory, GapBuffer, SharedTextModel, TextError, TextModel};
    use std::{borrow::Cow, ops::Range};
    // Application policy is deliberately in this caller-supplied model. The
    // SDK's wrappers must delegate it rather than replacing it with byte policy.
    #[derive(Clone)]
    struct Admission(GapBuffer);
    impl TextModel for Admission {
        fn len(&self) -> BytePos {
            self.0.len()
        }
        fn text_slice(&self, r: Range<BytePos>) -> Cow<'_, str> {
            self.0.text_slice(r)
        }
        fn replace(&mut self, r: Range<BytePos>, s: &str) -> Result<BytePos, TextError> {
            self.0.replace(r, s)
        }
        fn can_set_composition(&self, _: &Range<usize>, text: &str) -> bool {
            text != "blocked"
        }
        fn set_composition(&mut self, r: Range<usize>, s: &str) {
            self.0.set_composition(r, s);
        }
        fn commit_composition(&mut self) {
            self.0.commit_composition();
        }
        fn composition_range(&self) -> Option<Range<usize>> {
            self.0.composition_range()
        }
        fn prev_boundary(&self, p: BytePos) -> BytePos {
            self.0.prev_boundary(p)
        }
        fn next_boundary(&self, p: BytePos) -> BytePos {
            self.0.next_boundary(p)
        }
        fn version(&self) -> u64 {
            self.0.version()
        }
    }
    openapp_widgets_testkit::on_main(|| {
        for limit in [None, Some(32)] {
            let model =
                SharedTextModel::new(EditHistory::new(Admission(GapBuffer::from("source"))));
            assert!(!model
                .borrow_untracked()
                .can_set_composition(&(0..0), "blocked"));
            {
                let edit = model.borrow_mut();
                assert!(!edit.can_set_composition(&(0..0), "blocked"));
            }
            let gate = crate::editor::EditGate::new();
            gate.max_utf8_bytes.set(limit);
            let mut adapter = crate::editor::ime::SharedModelAdapter {
                inner: model.clone(),
                gate,
                max_length: None,
                single_line: false,
            };
            let before = model.borrow_untracked().version();
            assert!(!adapter.can_set_composition(&(0..0), "blocked"));
            adapter.set_composition(0..0, "blocked");
            assert_eq!(model.borrow_untracked().version(), before);
            assert_eq!(model.borrow_untracked().full_text(), "source");
            assert_eq!(model.borrow_untracked().composition_range(), None);
            assert!(adapter.can_set_composition(&(0..0), "ok"));
            adapter.set_composition(0..0, "ok");
            assert_eq!(model.borrow_untracked().full_text(), "oksource");
            assert_eq!(model.borrow_untracked().composition_range(), Some(0..2));
        }
    });
}

macro_rules! g296_merged_singleline_admission {
    ($name:ident,$builder:expr)=>{
        #[test]fn $name(){openapp_widgets_testkit::on_main(||{
            openapp_text::install_default_text_model_registry_factory();
            let field=$builder.max_utf8_bytes(3);let handle=field.handle();let field=field.build();
            let mut h=openapp_widgets_testkit::MountSpec::new(Size{width:500.,height:160.}).install(WidgetApp::new_once(move||WidgetApp::root(field)));
            h.tick_until_idle();openapp_widgets_testkit::drive::focus(&mut h,handle.widget_id().unwrap());h.tick_until_idle();handle.select_all();
            let source="a\u{2028}\u{2029}é";
            h.dispatch_event(&openapp_platform::UiEvent::ImeCommit{text:source.into()});h.tick_until_idle();
            assert_eq!(handle.text(),"aé","byte admission and single-line materialization share the incoming hard-break owner");
            command(&mut h,"z",Modifiers::ACCELERATOR);h.tick_until_idle();assert_eq!(handle.text(),"x");
            assert_eq!(handle.replace_checked(0..1,source),Err(openapp_text::TextError::InputLimitExceeded),"checked programmatic source remains verbatim");
            assert_eq!(handle.text(),"x");command(&mut h,"z",Modifiers::ACCELERATOR.with_shift(true));h.tick_until_idle();assert_eq!(handle.text(),"aé");
        });}
    }
}
g296_merged_singleline_admission!(
    g296_merged_plain_field_byte_admission_uses_native_hard_break_owner,
    crate::text_field(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from("x")
    ))
);
g296_merged_singleline_admission!(
    g296_merged_rich_field_byte_admission_uses_native_hard_break_owner,
    crate::rich_text_field(StyledString::with_text("x", RichStyle::plain()))
);
