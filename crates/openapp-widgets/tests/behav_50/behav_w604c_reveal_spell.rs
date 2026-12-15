//! Six native spelling/menu paths and precise prepared-row damage.
#![forbid(unsafe_code)]
use openapp_geo::{Locale, Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{ContextMenuPolicy, WindowId};
use openapp_text::{
    BytePos, CaretPos, DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel,
    SpellCheckProvider, StyledString, WordVerdict,
};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, EditorProbe, MountSpec};
use std::any::Any;
#[derive(Clone, Copy, Debug)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Doc,
}
const KINDS: [Kind; 6] = [
    Kind::Field,
    Kind::Area,
    Kind::RichField,
    Kind::RichArea,
    Kind::Code,
    Kind::Doc,
];
struct Provider;
impl SpellCheckProvider for Provider {
    fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
        if word == "teh" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, word: &str, _: &Locale, _: usize) -> Vec<String> {
        assert_eq!(word, "teh");
        vec!["the".into(), "ten".into()]
    }
    fn supports_locale(&self, _: &Locale) -> bool {
        true
    }
}
struct Case {
    enable: Box<dyn Fn(bool)>,
    widget: Box<dyn Widget>,
    position: Box<dyn Fn(usize)>,
    text: Box<dyn Fn() -> String>,
}
fn case(kind: Kind, seed: &str, enabled: bool) -> Case {
    case_native(kind, seed, enabled, false)
}
fn case_native(kind: Kind, seed: &str, enabled: bool, native: bool) -> Case {
    macro_rules! pull {
        ($builder:expr) => {{
            let builder = $builder
                .spellcheck(enabled)
                .accessibility_label("Spelling editor");
            let handle = builder.handle();
            let position = handle.clone();
            let enabled_handle = handle.clone();
            Case {
                enable: Box::new(move |enabled| enabled_handle.set_spellcheck(enabled)),
                widget: Box::new(builder.build().spell_provider(Provider)),
                position: Box::new(move |byte| {
                    position.caret().unwrap().set_position(CaretPos(byte))
                }),
                text: Box::new(move || handle.text().with(str::to_owned)),
            }
        }};
    }
    match kind {
        Kind::Field => pull!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_owned()
        )))),
        Kind::Area => pull!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_owned()
        )))
        .max_rows(native.then_some(7))),
        Kind::RichField => pull!(rich_text_field(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::RichArea => pull!(rich_text_area(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                seed.to_owned(),
            )))
            .spellcheck(enabled)
            .spell_provider(Provider)
            .accessibility_label("Spelling editor");
            let handle = widget.handle();
            let position = handle.clone();
            let enabled_handle = handle.clone();
            Case {
                enable: Box::new(move |enabled| enabled_handle.set_spellcheck(enabled)),
                widget: Box::new(widget),
                position: Box::new(move |byte| position.set_caret(byte)),
                text: Box::new(move || handle.text().with(str::to_owned)),
            }
        }
        Kind::Doc => {
            let mut doc = RichDocModel::new();
            doc.insert_text(DocCaret::start(), seed);
            let model = SharedRichDocModel::new(doc);
            let observed = model.clone();
            let widget = rich_doc_area_shared(model)
                .paged(native)
                .page_zoom(if native { 0.65 } else { 1.0 })
                .spellcheck(enabled)
                .spell_provider(Provider)
                .accessibility_label("Spelling editor");
            let handle = widget.handle();
            let position = handle.clone();
            let enabled_handle = handle.clone();
            Case {
                enable: Box::new(move |enabled| enabled_handle.set_spellcheck(enabled)),
                widget: Box::new(widget),
                position: Box::new(move |byte| {
                    position.set_caret(DocCaret {
                        block: 0,
                        pos: BytePos(byte),
                    })
                }),
                text: Box::new(move || observed.borrow_untracked().full_text()),
            }
        }
    }
}
fn probe(kind: Kind, widget: &dyn Widget) -> EditorProbe<'_> {
    let any = widget as &dyn Any;
    match kind {
        Kind::Field => EditorProbe::of(
            any.downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap(),
        ),
        Kind::Area => EditorProbe::of(
            any.downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap(),
        ),
        Kind::RichField => {
            EditorProbe::of(any.downcast_ref::<RichTextField<StyledString>>().unwrap())
        }
        Kind::RichArea => {
            EditorProbe::of(any.downcast_ref::<RichTextArea<StyledString>>().unwrap())
        }
        Kind::Code => EditorProbe::of(
            any.downcast_ref::<CodeArea<EditHistory<openapp_text::GapBuffer>>>()
                .unwrap(),
        ),
        Kind::Doc => EditorProbe::of(any.downcast_ref::<RichDocArea>().unwrap()),
    }
}
struct Policy(openapp_test_worker::reset_registry::Registry);
impl Drop for Policy {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
    }
}
fn policy() -> Policy {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut registry,
        openapp_platform_services::__test_resets(),
    )
    .unwrap();
    registry
        .reset_selected(&["openapp_platform_services::context_menu::policy"])
        .unwrap();
    openapp_platform_services::set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
    Policy(registry)
}
type MountedCase = (
    HeadlessHarness<WidgetApp>,
    Box<dyn Fn(usize)>,
    Box<dyn Fn() -> String>,
    Box<dyn Fn(bool)>,
);
fn setup(case: Case, theme: openapp_style::Theme) -> MountedCase {
    let Case {
        widget,
        position,
        text,
        enable,
    } = case;
    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)))
        .theme(openapp_signals::Signal::new(theme));
    let mut h = MountSpec::new(Size {
        width: 420.0,
        height: 220.0,
    })
    .scale_factor(4.0)
    .unpainted()
    .install(app);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(h.ax_focus("Spelling editor"));
    h.tick();
    (h, position, text, enable)
}
fn scan(h: &mut HeadlessHarness<WidgetApp>, kind: Kind) -> Vec<openapp_text::MisspelledSpan> {
    let id = h
        .find(Query::label("Spelling editor"))
        .unique_ax()
        .unwrap()
        .widget_id()
        .unwrap();
    let arena = h.app().runtime(WindowId::MAIN).unwrap().arena();
    let widget = arena.get(id).unwrap();
    let probe = probe(kind, widget);
    probe.spell_pass(Provider, &Locale::EN_US);
    probe.spell_spans()
}
#[test]
fn all_six_spelling_menus_and_opt_out_use_the_same_rows() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        install_bundled_widget_catalog_if_absent();
        let _policy = policy();
        openapp_async::install_spawner(openapp_async::noop_spawner());
        for kind in KINDS {
            for enabled in [true, false] {
                let seed = if matches!(kind, Kind::Code) {
                    "// teh"
                } else {
                    "teh"
                };
                let (mut h, position, text, _) =
                    setup(case(kind, seed, enabled), openapp_style::Theme::light());
                let spans = scan(&mut h, kind);
                assert_eq!(
                    spans.len(),
                    usize::from(enabled),
                    "{kind:?}: opt out gates the session"
                );
                h.tick();
                position(if matches!(kind, Kind::Code) { 4 } else { 1 });
                h.tick();
                let caret = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .focused_caret_window_rect_for_test()
                    .expect("prepared native caret");
                h.right_click_at(Point::new(
                    caret.origin.x,
                    caret.origin.y + caret.size.height * 0.5,
                ));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let suggestion = h.find(Query::label("the")).unique_ax().is_some();
                assert_eq!(suggestion, enabled, "{kind:?}: same suggestion rows");
                if enabled {
                    assert_eq!(h.ax_press("the"), Ok(()));
                    h.tick();
                    assert_eq!(
                        text(),
                        if matches!(kind, Kind::Code) {
                            "// the"
                        } else {
                            "the"
                        }
                    );
                }
            }
        }
    });
}
#[test]
fn code_spelling_skips_identifiers_and_keeps_comment_and_string_offsets() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let _policy = policy();
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let seed = r#"let teh = "teh"; // teh
/* teh */ fn teh() {}"#;
        let (mut h, _, _, _) = setup(case(Kind::Code, seed, true), openapp_style::Theme::light());
        let spans = scan(&mut h, Kind::Code);
        let words: Vec<_> = spans.iter().map(|s| &seed[s.start..s.end]).collect();
        assert_eq!(words, ["teh", "teh", "teh"]);
        assert!(spans
            .iter()
            .all(|s| s.start != 4 && s.start != seed.rfind("teh").unwrap()));
        let seed = r#"let ref_teh: &'static str = "teh"; let teh = 1;"#;
        let (mut h, _, _, _) = setup(case(Kind::Code, seed, true), openapp_style::Theme::light());
        let spans = scan(&mut h, Kind::Code);
        assert_eq!(
            spans.len(),
            1,
            "lifetime must not turn the rest of the code into a quoted string"
        );
        assert_eq!(&seed[spans[0].start..spans[0].end], "teh");
        assert_eq!(spans[0].start, seed.find('"').unwrap() + 1);
    });
}
#[test]
fn prepared_area_and_document_spell_damage_is_one_rect_per_changed_row() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_async::install_spawner(openapp_async::noop_spawner());
        for kind in [Kind::Area, Kind::RichArea, Kind::Code, Kind::Doc] {
            let seed = if matches!(kind, Kind::Code) {
                "// teh\nlet ok=1;\n// teh"
            } else {
                "teh ok\nok ok\nteh ok"
            };
            let (mut h, _, _, _) = setup(case(kind, seed, true), openapp_style::Theme::light());
            let spans = scan(&mut h, kind);
            assert_eq!(spans.len(), 2);
            let id = h
                .find(Query::label("Spelling editor"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let arena = h.app().runtime(WindowId::MAIN).unwrap().arena();
            let widget = arena.get(id).unwrap();
            let rects = probe(kind, widget).spell_damage(&[], &spans);
            assert_eq!(
                rects.len(),
                2,
                "{kind:?}: only the two word rows, {rects:?}"
            );
            assert!(rects.iter().all(|r| r.size.height < 40.0));
            assert!(probe(kind, widget).spell_damage(&spans, &spans).is_empty());
        }
    });
}

#[test]
fn six_spelling_underlines_and_correction_menus_at_4x() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        install_bundled_widget_catalog_if_absent();
        let _policy = policy();
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch6/w6-04c/spell-frames");
        for (mode, theme) in [
            ("light", openapp_style::Theme::light()),
            ("dark", openapp_style::Theme::dark()),
        ] {
            for kind in KINDS {
                let seed = if matches!(kind, Kind::Code) {
                    "// teh"
                } else {
                    "teh"
                };
                let (mut h, position, _, enable) = setup(case(kind, seed, false), theme.clone());
                let previous = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .focused_caret_window_rect_for_test()
                    .unwrap();
                position(if matches!(kind, Kind::Code) { 4 } else { 1 });
                // Record the settled native frame: one tick would capture the prior
                // pixels while the geometry publication still owes its reactive paint.
                h.tick_until_idle();
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let caret = rt
                    .focused_caret_window_rect_for_test()
                    .expect("prepared native caret");
                assert_eq!(rt.focused_caret_visible_for_test(), Some(true));
                let frame = h.snapshot();
                let y = caret.origin.y + 0.5;
                let ink = frame.pixel_logical(caret.origin.x + caret.size.width * 0.5, y);
                let ground = frame.pixel_logical(caret.origin.x + caret.size.width + 2.0, y);
                assert!((0..3).map(|c|i32::from(ink[c]).abs_diff(i32::from(ground[c]))).sum::<u32>()>=96,
            "{mode}/{kind:?}: actual caret ink at its prepared position {caret:?}: {ink:?} vs {ground:?}");
                let old_ink = frame.pixel_logical(
                    previous.origin.x + previous.size.width * 0.5,
                    previous.origin.y + 0.5,
                );
                let old_ground =
                    frame.pixel_logical(previous.origin.x - 2.0, previous.origin.y + 0.5);
                assert!((0..3).map(|c|i32::from(old_ink[c]).abs_diff(i32::from(old_ground[c]))).sum::<u32>()<32,
            "{mode}/{kind:?}: old caret ink must be erased at {previous:?}: {old_ink:?} vs {old_ground:?}");
                let dir = root.join(format!("{mode}-{kind:?}"));
                let base = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &dir.join("bare"),
                    None,
                )
                .unwrap();
                enable(true);
                assert_eq!(scan(&mut h, kind).len(), 1);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let spelling = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &dir.join("spelling"),
                    None,
                )
                .unwrap();
                assert_ne!(
                    base.hashes["frame.png"], spelling.hashes["frame.png"],
                    "{mode}/{kind:?}: native underline changes pixels"
                );
                let caret = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .focused_caret_window_rect_for_test()
                    .unwrap();
                h.right_click_at(Point::new(
                    caret.origin.x,
                    caret.origin.y + caret.size.height * 0.5,
                ));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert!(h.find(Query::label("the")).unique_ax().is_some());
                let menu = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &dir.join("menu"),
                    None,
                )
                .unwrap();
                assert_ne!(spelling.hashes["frame.png"], menu.hashes["frame.png"]);
            }
        }
    });
}

#[derive(Clone, Copy, Debug)]
enum RevealDoor {
    Type,
    Arrow,
    Ime,
    Paste,
}
#[test]
fn all_six_edit_doors_reveal_through_ancestor_viewports_without_revealing_a_press() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            use openapp_platform::{Key, Modifiers, UiEvent};
            use openapp_widget::Sizable;
            openapp_text::install_default_text_model_registry_factory();
            openapp_async::install_spawner(openapp_async::noop_spawner());
            for kind in KINDS {
                for door in [
                    RevealDoor::Type,
                    RevealDoor::Arrow,
                    RevealDoor::Ime,
                    RevealDoor::Paste,
                ] {
                    let Case {
                        widget,
                        position,
                        text,
                        ..
                    } = case(kind, "seed", false);
                    let sink = std::rc::Rc::new(std::cell::RefCell::new(None));
                    let target = sink.clone();
                    let app = WidgetApp::new_once(move || {
                        let outer = scroll_area(
                            column()
                                .child(spacer_of(400.0))
                                .child(container().body(widget).height(180.0))
                                .child(spacer_of(400.0)),
                        );
                        *target.borrow_mut() = Some(outer.controller().clone());
                        WidgetApp::root(outer)
                    });
                    let controller = sink.borrow_mut().take().unwrap();
                    let mut h = MountSpec::new(Size {
                        width: 420.0,
                        height: 220.0,
                    })
                    .unpainted()
                    .install(app);
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert!(h.ax_focus("Spelling editor"));
                    position(0);
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    // A real pointer press places a visible caret without scrolling either owner.
                    let caret = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .focused_caret_window_rect_for_test()
                        .unwrap();
                    let before = controller.offset_signal().peek();
                    h.click_at(Point::new(
                        caret.origin.x + 2.0,
                        caret.origin.y + caret.size.height * 0.5,
                    ));
                    h.tick();
                    assert_eq!(
                        controller.offset_signal().peek(),
                        before,
                        "{kind:?}: press must not reveal"
                    );
                    position(0);
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    controller.scroll_to_top();
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert_eq!(controller.offset_signal().peek().y, 0.0);
                    let hidden = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .focused_caret_window_rect_for_test()
                        .unwrap();
                    assert!(
                        hidden.size.height == 0.0 || hidden.origin.y > 220.0,
                        "{kind:?}: genuinely clipped caret before edit, {hidden:?}"
                    );
                    let writes = controller.reveal_writes_for_test();
                    openapp_text::shape_work::reset();
                    openapp_text::shape_work::watch_text("seed");
                    match door {
                        RevealDoor::Type => h.type_str("x"),
                        RevealDoor::Arrow => {
                            h.press_key(Key::ArrowRight);
                        }
                        RevealDoor::Ime => {
                            h.dispatch_event(&UiEvent::ImeCommit { text: "漢".into() });
                            h.tick();
                        }
                        RevealDoor::Paste => {
                            openapp_platform::clipboard::Clipboard::set_text("paste").unwrap();
                            h.dispatch_event(
                                &openapp_platform::input_recipe::KeyDown {
                                    key: Key::Character("v".into()),
                                    modifiers: Modifiers::NONE.with_accelerator(true),
                                    repeat: false,
                                }
                                .build(),
                            );
                            h.tick();
                        }
                    }
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let shapes = openapp_text::shape_work::paragraphs_built();
                    if matches!(door, RevealDoor::Arrow) {
                        assert_eq!(
                            shapes, 0,
                            "{kind:?}: arrow reveal reshapes no unchanged paragraph"
                        );
                    }
                    // Pin the card's actual work: zero native builds of the unchanged
                    // seed paragraph during the edit (the changed paragraph may lay out
                    // at two widths).
                    if matches!(door, RevealDoor::Type) {
                        assert_eq!(openapp_text::shape_work::watched_paragraphs_built(),0,"{kind:?}: unchanged paragraphs are not reshaped during a keystroke ({shapes} changed-text shapes)");
                    }
                    let caret = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .focused_caret_window_rect_for_test()
                        .unwrap();
                    assert!(
                        controller.offset_signal().peek().y > 0.0,
                        "{kind:?}/{door:?}: enclosing engine moves"
                    );
                    assert!(
                        caret.origin.y >= 0.0 && caret.origin.y + caret.size.height <= 220.5,
                        "{kind:?}/{door:?}: native caret visible, {caret:?}"
                    );
                    assert_eq!(
                        controller.reveal_writes_for_test() - writes,
                        1,
                        "{kind:?}/{door:?}: exactly one real ancestor viewport offset write"
                    );
                    let value = text();
                    assert!(
                        match door {
                            RevealDoor::Type => value.contains('x'),
                            RevealDoor::Arrow => value == "seed",
                            RevealDoor::Ime => value.contains('漢'),
                            RevealDoor::Paste => value.contains("paste"),
                        },
                        "{kind:?}/{door:?}: real command reached the editor: {value}"
                    );
                    // A wheel's displacement is never fought by an unchanged target.
                    controller.scroll_to_top();
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert_eq!(
                        controller.offset_signal().peek().y,
                        0.0,
                        "{kind:?}/{door:?}: no repeated reveal on unchanged target"
                    );
                    openapp_text::shape_work::reset();
                    h.tick();
                    assert_eq!(
                        openapp_text::shape_work::paragraphs_built(),
                        0,
                        "{kind:?}/{door:?}: unchanged native paragraphs are not reshaped"
                    );
                }
            }
        })
    });
}

#[test]
fn bottom_edge_paste_and_rtl_field_reveal_frames_at_4x() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            use openapp_platform::{Key, Modifiers};
            openapp_text::install_default_text_model_registry_factory();
            openapp_async::install_spawner(openapp_async::noop_spawner());
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/style-axes-evidence/codex-batch6/w6-04c/reveal-frames");
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                for kind in [Kind::Area, Kind::Code, Kind::Doc, Kind::Field] {
                    let seed = if matches!(kind, Kind::Field) {
                        "أول ألف باء تاء ثاء جيم حاء خاء دال ذال راء زاي سين شين صاد ضاد طاء ظاء عين غين فاء قاف كاف لام ميم نون آخر".to_owned()
                    } else {
                        (0..40)
                            .map(|i| format!("row {i:02} native document text\n"))
                            .collect::<String>()
                    };
                    let (mut h, position, text, _) =
                        setup(case_native(kind, &seed, false, true), theme.clone());
                    if matches!(kind, Kind::Field) {
                        h.app_mut().set_layout_direction(
                            WindowId::MAIN,
                            openapp_geo::LayoutDirection::Rtl,
                        );
                        {
                            let __w606_frame_count: u64 = 3;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    }
                    position(seed.chars().count());
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let dir = root.join(format!("{mode}-{kind:?}"));
                    let before = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("before"),
                        None,
                    )
                    .unwrap();
                    let pasted = if matches!(kind, Kind::Field) {
                        " نهاية نهاية"
                    } else {
                        "pasted bottom one\npasted bottom two\npasted bottom three"
                    };
                    openapp_platform::clipboard::Clipboard::set_text(pasted).unwrap();
                    h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Character("v".into()),
                            modifiers: Modifiers::NONE.with_accelerator(true),
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert!(text().contains(pasted));
                    let id = h
                        .find(Query::label("Spelling editor"))
                        .unique_ax()
                        .unwrap()
                        .widget_id()
                        .unwrap();
                    let rt = h.app().runtime(WindowId::MAIN).unwrap();
                    println!("NATIVE_REVEAL {mode}/{kind:?} focus={:?} offset={:?} content={:?} viewport={:?} caret={:?}",h.focused_widget(),rt.scroll_viewport_offset_for_test(id),rt.scroll_viewport_content_for_test(id),rt.scroll_viewport_viewport_for_test(id),rt.focused_caret_window_rect_for_test());
                    let caret = rt.focused_caret_window_rect_for_test().unwrap_or_else(|| {
                        panic!("{mode}/{kind:?}: real prepared caret after paste")
                    });
                    assert!(
                        caret.origin.x >= 0.0
                            && caret.origin.x + caret.size.width <= 420.5
                            && caret.origin.y >= 0.0
                            && caret.origin.y + caret.size.height <= 220.5,
                        "{mode}/{kind:?}: pasted native caret in viewport {caret:?}"
                    );
                    let after = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("paste"),
                        None,
                    )
                    .unwrap();
                    assert_ne!(before.hashes["frame.png"], after.hashes["frame.png"]);
                    h.compose("漢", Some((3, 3)));
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let composition = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &dir.join("preedit"),
                        None,
                    )
                    .unwrap();
                    assert_ne!(
                        after.hashes["frame.png"], composition.hashes["frame.png"],
                        "native preedit/underline changes pixels"
                    );
                }
            }
        })
    });
}
