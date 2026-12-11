//! U4-4: reactive permission transitions over the same six mounted editors.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{Clipboard, ContextMenuPolicy, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_text::{
    DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};
use std::cell::RefCell;
use std::rc::Rc;
const SEED: &str = "alpha beta";
const LABEL: &str = "Reactive editor";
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
struct Case {
    widget: Box<dyn Widget>,
    text: Box<dyn Fn() -> String>,
    select: Box<dyn Fn()>,
    caret: Box<dyn Fn() -> String>,
    selection: Box<dyn Fn() -> String>,
}
fn fixture(kind: Kind, read_only: Signal<bool>, disabled: Signal<bool>) -> Case {
    fixture_seed(kind, read_only, disabled, SEED, false)
}
fn fixture_seed(
    kind: Kind,
    read_only: Signal<bool>,
    disabled: Signal<bool>,
    seed: &str,
    capped: bool,
) -> Case {
    macro_rules! field {
        ($builder:expr) => {{
            let builder = $builder;
            // Deliberately take a handle BEFORE configuring the two sources.
            let handle = builder.handle();
            let select = handle.clone();
            let caret = handle.clone();
            let selection = handle.clone();
            let widget = builder
                .read_only(read_only)
                .disabled(disabled)
                .accessibility_label(LABEL)
                .build();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || handle.text().with(str::to_owned)),
                select: Box::new(move || select.select_all()),
                caret: Box::new(move || {
                    format!(
                        "{:?}",
                        caret.caret().expect("mounted caret").position_value()
                    )
                }),
                selection: Box::new(move || {
                    format!(
                        "{:?}",
                        selection.caret().expect("mounted caret").selection()
                    )
                }),
            }
        }};
    }
    match kind {
        Kind::Field => field!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            seed
        )))),
        Kind::Area => {
            field!(
                text_area(EditHistory::new(openapp_text::GapBuffer::from(seed)))
                    .max_rows(if capped { Some(3) } else { None })
            )
        }
        Kind::RichField => field!(rich_text_field(StyledString::with_text(
            seed,
            RichStyle::plain()
        ))),
        Kind::RichArea => {
            field!(
                rich_text_area(StyledString::with_text(seed, RichStyle::plain()))
                    .max_rows(if capped { Some(3) } else { None })
            )
        }
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(seed)));
            let handle = widget.handle();
            let select = handle.clone();
            let caret = handle.clone();
            let selection = handle.clone();
            let widget = widget
                .read_only(read_only)
                .disabled(disabled)
                .accessibility_label(LABEL);
            Case {
                widget: Box::new(widget),
                text: Box::new(move || handle.text().with(str::to_owned)),
                select: Box::new(move || select.select_all()),
                caret: Box::new(move || format!("{:?}", caret.caret())),
                selection: Box::new(move || format!("{:?}", selection.selection())),
            }
        }
        Kind::Doc => {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), seed);
            let model = SharedRichDocModel::new(model);
            let widget = rich_doc_area_shared(model.clone());
            let handle = widget.handle();
            let select = handle.clone();
            let caret = handle.clone();
            let widget = widget
                .read_only(read_only)
                .disabled(disabled)
                .accessibility_label(LABEL);
            Case {
                widget: Box::new(widget),
                text: Box::new(move || model.borrow_untracked().full_text()),
                select: Box::new(move || select.select_all()),
                caret: Box::new(move || format!("{:?}", caret.caret())),
                selection: Box::new(move || format!("{:?}", handle.selection())),
            }
        }
    }
}
fn id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    h.find(Query::label(LABEL))
        .unique_ax()
        .expect("published editor")
        .widget_id()
        .expect("mounted id")
}
fn shortcut(h: &mut HeadlessHarness<WidgetApp>, key: &str) {
    h.raw_key(
        Key::Character(key.into()),
        true,
        Modifiers::ACCELERATOR,
        None,
    );
    h.tick_until_idle();
}
fn open(h: &mut HeadlessHarness<WidgetApp>) {
    let bounds = h
        .find(Query::label(LABEL))
        .unique_ax()
        .unwrap()
        .bounds
        .unwrap();
    h.right_click_at(Point::new(bounds.origin.x + 4.0, bounds.origin.y + 4.0));
    h.tick_until_idle();
}
struct PolicyRestore(openapp_test_worker::reset_registry::Registry);
impl Drop for PolicyRestore {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
    }
}
fn canvas_menu() -> PolicyRestore {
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
    PolicyRestore(registry)
}
#[test]
fn six_mounted_read_only_signals_preserve_identity_selection_and_refuse_all_user_edits() {
    on_main(|| {
        let _policy = canvas_menu();
        openapp_platform::clipboard::with_mock_backend(|| {
            install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for kind in KINDS {
                let ro = Signal::new(false);
                let disabled = Signal::new(false);
                let Case {
                    widget,
                    text,
                    select,
                    caret,
                    selection,
                } = fixture(kind, ro.clone(), disabled);
                let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
                let mut h = MountSpec::new(Size {
                    width: 600.0,
                    height: 300.0,
                })
                .unpainted()
                .install(app);
                h.tick_until_idle();
                let allowed = Rc::new(RefCell::new(Vec::new()));
                let output = allowed.clone();
                h.app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .unwrap()
                    .bind_window_sink(std::rc::Rc::new(
                        openapp_widgets_testkit::RecordingWindowSink::with_observer({
                            let callback: std::rc::Rc<dyn Fn(bool)> =
                                Rc::new(move |value| output.borrow_mut().push(value));
                            std::rc::Rc::new(move |event| match event {
                                openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                                    callback(value);
                                    true
                                }
                                _ => true,
                            })
                        }),
                    ));
                let mounted = id(&h);
                assert!(h.ax_focus(LABEL));
                h.tick_until_idle();
                select();
                h.tick_until_idle();
                assert_eq!(text(), SEED);
                assert_eq!(h.focused_widget(), Some(mounted));
                assert_eq!(
                    allowed.borrow().last(),
                    Some(&true),
                    "{kind:?}: editable native IME control"
                );
                let before_caret = caret();
                let before_selection = selection();
                ro.set(true);
                h.tick_until_idle();
                assert_eq!(id(&h), mounted, "{kind:?}: the signal never remounts");
                assert_eq!(h.focused_widget(), Some(mounted));
                assert_eq!(caret(), before_caret);
                assert_eq!(selection(), before_selection);
                assert_eq!(
                    allowed.borrow().last(),
                    Some(&false),
                    "{kind:?}: native IME flips without an input/focus edge"
                );
                assert!(
                    h.find(Query::label(LABEL))
                        .unique_ax()
                        .unwrap()
                        .node
                        .state
                        .read_only,
                    "{kind:?}: published AX read-only state"
                );
                Clipboard::set_text("paste payload").unwrap();
                h.type_str("typed");
                assert_eq!(text(), SEED, "{kind:?}: typed input refused");
                h.compose("漢", Some((3, 3)));
                h.commit("漢");
                assert_eq!(text(), SEED, "{kind:?}: IME edit refused");
                shortcut(&mut h, "v");
                assert_eq!(text(), SEED, "{kind:?}: keyboard paste refused");
                shortcut(&mut h, "x");
                assert_eq!(text(), SEED, "{kind:?}: keyboard cut refused");
                assert_eq!(caret(), before_caret);
                assert_eq!(selection(), before_selection);
                open(&mut h);
                assert!(
                    h.find(Query::label("Cut")).unique_ax().is_none(),
                    "{kind:?}: live gate filters Cut"
                );
                assert!(
                    h.find(Query::label("Paste")).unique_ax().is_none(),
                    "{kind:?}: live gate filters Paste"
                );
                assert_eq!(h.ax_press("Copy"), Ok(()));
                h.tick_until_idle();
                assert_eq!(
                    Clipboard::get_text().unwrap(),
                    SEED,
                    "{kind:?}: Copy stays live"
                );
                assert_eq!(text(), SEED);
                assert!(h.ax_focus(LABEL));
                h.tick_until_idle();
                ro.set(false);
                h.tick_until_idle();
                assert_eq!(id(&h), mounted);
                assert_eq!(allowed.borrow().last(), Some(&true));
                assert!(
                    !h.find(Query::label(LABEL))
                        .unique_ax()
                        .unwrap()
                        .node
                        .state
                        .read_only
                );
                h.type_str("Z");
                assert_eq!(text(), "Z", "{kind:?}: the same editor resumes editing");
            }
        });
    });
}
#[test]
fn six_local_disabled_signals_refuse_input_and_resume_without_remounting() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for kind in KINDS {
                let disabled = Signal::new(false);
                let Case {
                    widget,
                    text,
                    select,
                    ..
                } = fixture(kind, Signal::new(false), disabled.clone());
                let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)));
                let mut h = MountSpec::new(Size {
                    width: 600.0,
                    height: 300.0,
                })
                .unpainted()
                .install(app)
                .with_ax_demand(openapp_platform::app::HeadlessAxDemand::Incremental);
                h.tick_until_idle();
                let mounted = id(&h);
                assert!(h.ax_focus(LABEL));
                h.tick_until_idle();
                select();
                h.tick_until_idle();
                disabled.set(true);
                h.tick_until_idle();
                assert_eq!(id(&h), mounted);
                assert!(
                    h.find(Query::label(LABEL))
                        .unique_ax()
                        .unwrap()
                        .node
                        .state
                        .disabled
                );
                let bits = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .arena()
                    .pseudo_state_source(mounted)
                    .unwrap()
                    .peek();
                assert_ne!(
                    bits & openapp_widget::pseudo::DISABLED,
                    0,
                    "{kind:?}: the runtime produces local disabled before input"
                );
                assert!(
                    !h.tab_order().contains(&mounted),
                    "{kind:?}: local disabled removes focus eligibility"
                );
                h.type_str("typed");
                h.compose("漢", Some((3, 3)));
                h.commit("漢");
                Clipboard::set_text("paste payload").unwrap();
                shortcut(&mut h, "v");
                shortcut(&mut h, "x");
                assert_eq!(text(), SEED, "{kind:?}: local disabled is inert");
                disabled.set(false);
                h.tick_until_idle();
                assert_eq!(id(&h), mounted);
                assert!(
                    !h.find(Query::label(LABEL))
                        .unique_ax()
                        .unwrap()
                        .node
                        .state
                        .disabled
                );
                assert!(h.ax_focus(LABEL));
                h.tick_until_idle();
                select();
                h.type_str("Z");
                assert_eq!(
                    text(),
                    "Z",
                    "{kind:?}: same editor resumes after local re-enable"
                );
            }
        });
    });
}

fn mount_case(widget: Box<dyn Widget>, inherited: Signal<bool>) -> HeadlessHarness<WidgetApp> {
    let app =
        WidgetApp::new_once(move || WidgetApp::root(column().disabled(inherited).child(widget)));
    let mut h = MountSpec::new(Size {
        width: 300.0,
        height: 120.0,
    })
    .unpainted()
    .install(app)
    .with_ax_demand(openapp_platform::app::HeadlessAxDemand::Incremental);
    h.tick_until_idle();
    assert!(h.ax_focus(LABEL));
    h.tick_until_idle();
    h
}
#[test]
fn read_only_rechecks_an_already_open_native_cut_action() {
    on_main(|| {
        let _policy = canvas_menu();
        openapp_platform::clipboard::with_mock_backend(|| {
            install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for kind in KINDS {
                let ro = Signal::new(false);
                let Case {
                    widget,
                    text,
                    select,
                    caret,
                    selection,
                } = fixture(kind, ro.clone(), Signal::new(false));
                let mut h = mount_case(widget, Signal::new(false));
                let mounted = id(&h);
                select();
                h.tick_until_idle();
                let before = (caret(), selection());
                open(&mut h);
                assert!(
                    h.find(Query::label("Cut")).unique_ax().is_some(),
                    "{kind:?}: open editable action control"
                );
                ro.set(true);
                h.tick_until_idle();
                assert_eq!(
                    h.ax_press("Cut"),
                    Ok(()),
                    "{kind:?}: invoke the retained row, not a reopened menu"
                );
                h.tick_until_idle();
                assert_eq!(
                    text(),
                    SEED,
                    "{kind:?}: the action checks current permission"
                );
                assert_eq!(id(&h), mounted);
                assert_eq!((caret(), selection()), before);
            }
        });
    });
}
#[test]
fn a_read_only_flip_refuses_the_commit_of_an_existing_composition() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for kind in KINDS {
            let ro = Signal::new(false);
            let Case {
                widget,
                text,
                select,
                caret,
                selection,
            } = fixture(kind, ro.clone(), Signal::new(false));
            let mut h = mount_case(widget, Signal::new(false));
            select();
            h.tick_until_idle();
            h.compose("漢", Some((3, 3)));
            assert!(
                matches!(
                    h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                    openapp_platform::ImeState::Composing { .. }
                ),
                "{kind:?}: real composition control"
            );
            let before = (id(&h), text(), caret(), selection());
            ro.set(true);
            h.tick_until_idle();
            h.commit("確定");
            assert_eq!(
                (id(&h), text(), caret(), selection()),
                before,
                "{kind:?}: a permission flip neither remounts nor admits the commit"
            );
        }
    });
}
#[test]
fn collapsed_caret_and_nonzero_scroll_survive_a_read_only_flip() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let seed = "alpha beta ".repeat(80);
        for kind in KINDS {
            let ro = Signal::new(false);
            let Case {
                widget,
                text,
                select,
                caret,
                selection,
            } = fixture_seed(kind, ro.clone(), Signal::new(false), &seed, true);
            let mut h = mount_case(widget, Signal::new(false));
            select();
            h.press_key(Key::ArrowLeft);
            h.tick_until_idle();
            assert_eq!(
                selection(),
                "None",
                "{kind:?}: the real key collapses the selection"
            );
            let mounted = id(&h);
            // Establish real, clamped viewport state independently of the
            // editors' differing collapse-to-edge navigation conventions.
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .scroll_viewport_scroll_to_for_test(
                    mounted,
                    openapp_geo::space::Point::new(100.0, 100.0),
                );
            h.tick_until_idle();
            let offset = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .scroll_viewport_offset_for_test(mounted)
                .expect("declared viewport");
            assert!(
                offset.x > 0.0 || offset.y > 0.0,
                "{kind:?}: a genuinely scrolled fixture: {offset:?}"
            );
            let before = (caret(), selection(), text());
            ro.set(true);
            h.tick_until_idle();
            assert_eq!(id(&h), mounted);
            assert_eq!(h.focused_widget(), Some(mounted));
            assert_eq!((caret(), selection(), text()), before);
            assert_eq!(
                h.app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .scroll_viewport_offset_for_test(mounted),
                Some(offset)
            );
            h.type_str("blocked");
            assert_eq!(text(), seed);
            h.press_key(Key::ArrowRight);
            h.tick_until_idle();
            assert_ne!(caret(), before.0, "{kind:?}: navigation remains live");
        }
    });
}
#[test]
fn inherited_disabled_is_seen_by_all_six_editor_gates() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            for kind in KINDS {
                let inherited = Signal::new(false);
                let Case {
                    widget,
                    text,
                    select,
                    ..
                } = fixture(kind, Signal::new(false), Signal::new(false));
                let mut h = mount_case(widget, inherited.clone());
                let mounted = id(&h);
                select();
                h.tick_until_idle();
                inherited.set(true);
                h.tick_until_idle();
                let bits = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .arena()
                    .pseudo_state_source(mounted)
                    .unwrap()
                    .peek();
                assert_ne!(bits & openapp_widget::pseudo::DISABLED, 0);
                h.type_str("blocked");
                h.compose("漢", Some((3, 3)));
                h.commit("漢");
                Clipboard::set_text("payload").unwrap();
                shortcut(&mut h, "v");
                shortcut(&mut h, "x");
                assert_eq!(text(), SEED);
                assert_eq!(id(&h), mounted);
                inherited.set(false);
                h.tick_until_idle();
                assert!(h.ax_focus(LABEL));
                h.tick_until_idle();
                select();
                h.type_str("Z");
                assert_eq!(
                    text(),
                    "Z",
                    "{kind:?}: inherited re-enable uses the same editor"
                );
            }
        });
    });
}
#[test]
fn rich_document_live_cell_edit_uses_the_same_reactive_gate() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let mut model = RichDocModel::new();
            model.insert_table_block(DocCaret::start(), 1, 1);
            model.insert_text(DocCaret::start(), "parked body");
            let model = SharedRichDocModel::new(model);
            let ro = Signal::new(false);
            let disabled = Signal::new(false);
            let widget = rich_doc_area_shared(model.clone())
                .read_only(ro.clone())
                .disabled(disabled.clone())
                .accessibility_label(LABEL);
            let handle = widget.handle();
            let mut h = mount_case(Box::new(widget), Signal::new(false));
            let mounted = id(&h);
            let rect = {
                let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                let node = arena.get(mounted).unwrap();
                (node as &dyn std::any::Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap()
                    .table_cell_rect_for_test(1, 0, 0)
                    .unwrap()
            };
            h.click_at(Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            ));
            h.tick_until_idle();
            assert!(handle.active_cell().is_some());
            h.type_str(SEED);
            handle.select_all();
            h.tick_until_idle();
            let parked = handle.caret();
            let before_selection = cell_selection(&h, mounted);
            assert_eq!(
                before_selection,
                Some((0, SEED.len())),
                "real live-cell selection control"
            );
            let cell = || {
                model
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text()
            };
            assert_eq!(cell(), SEED);
            ro.set(true);
            h.tick_until_idle();
            h.type_str("blocked");
            h.compose("漢", Some((3, 3)));
            h.commit("漢");
            Clipboard::set_text("payload").unwrap();
            shortcut(&mut h, "v");
            shortcut(&mut h, "x");
            h.press_key(Key::Backspace);
            assert_eq!(cell(), SEED);
            assert_eq!(handle.caret(), parked);
            assert_eq!(id(&h), mounted);
            assert_eq!(cell_selection(&h, mounted), before_selection);
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_paragraph()
                    .unwrap()
                    .text()
                    .as_str(),
                "parked body"
            );
            // Re-enabling retains the canonical cell selection; the shared edit
            // contract replaces that selected range and preserves the body.
            ro.set(false);
            h.tick_until_idle();
            h.type_str("Z");
            assert_eq!(cell(), "Z");
            disabled.set(true);
            h.tick_until_idle();
            h.type_str("blocked");
            h.commit("漢");
            assert_eq!(cell(), "Z");
        });
    });
}

#[test]
fn find_replace_and_its_transaction_ask_the_same_live_gate() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut findings = Vec::new();
        for kind in KINDS {
            let ro = Signal::new(false);
            let Case { widget, text, .. } = fixture(kind, ro.clone(), Signal::new(false));
            let mut h = mount_case(widget, Signal::new(false));
            let mounted = id(&h);
            ro.set(true);
            h.tick_until_idle();
            let replaced = {
                let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                let owner = arena
                    .get(mounted)
                    .unwrap()
                    .as_findable()
                    .expect("real registered find owner");
                let found = owner
                    .find("alpha", openapp_text::FindOptions::default())
                    .remove(0);
                let transaction = owner.begin_replace_all_transaction();
                assert!(
                    transaction.edit_history_token().is_none(),
                    "{kind:?}: read-only opens no history bracket"
                );
                let changed = owner.replace(found, "Z");
                owner.commit_replace_all_transaction(transaction);
                changed
            };
            h.tick_until_idle();
            if replaced || text() != SEED {
                findings.push(format!(
                    "{kind:?}: read-only FindBar replace returned {replaced}, text={:?}",
                    text()
                ));
            }
            // Each positive control has its own model, so a broken negative
            // cannot destroy the later control's search match.
            let Case { widget, text, .. } = fixture(kind, Signal::new(false), Signal::new(false));
            let mut control = mount_case(widget, Signal::new(false));
            let editor = id(&control);
            let allowed = {
                let runtime = control.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                let owner = arena.get(editor).unwrap().as_findable().unwrap();
                let found = owner
                    .find("alpha", openapp_text::FindOptions::default())
                    .remove(0);
                owner.replace(found, "Z")
            };
            control.tick_until_idle();
            assert!(allowed, "{kind:?}: editable replacement control");
            assert_eq!(text(), "Z beta");
        }
        assert!(
            findings.is_empty(),
            "U4-4 Findable bypasses:\n{}",
            findings.join("\n")
        );
    });
}

fn cell_selection(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Option<(usize, usize)> {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let node = arena.get(id).unwrap();
    (node as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .unwrap()
        .cell_text_selection_for_test()
}

#[test]
fn ax_read_only_republishes_without_a_focus_or_input_event() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        for kind in KINDS {
            let ro = Signal::new(false);
            let Case { widget, select, .. } = fixture(kind, ro.clone(), Signal::new(false));
            let mut h = mount_case(widget, Signal::new(false));
            let mounted = id(&h);
            select();
            h.tick_until_idle();
            let before = h.ax_publish_count();
            ro.set(true);
            h.tick_until_idle();
            assert!(
                h.ax_publish_count() > before,
                "{kind:?}: real incremental AccessKit publication"
            );
            assert_eq!(id(&h), mounted);
            assert_eq!(h.focused_widget(), Some(mounted));
            assert!(
                h.find(Query::label(LABEL))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .read_only
            );
            let unchanged = h.ax_publish_count();
            ro.set(true);
            h.tick_until_idle();
            // Signal::set itself notifies tracked AX readers, even for equal
            // values. The contract here is truthful state, not global dedup.
            assert!(
                h.find(Query::label(LABEL))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .read_only
            );
            ro.set(false);
            h.tick_until_idle();
            assert!(h.ax_publish_count() > unchanged);
            assert!(
                !h.find(Query::label(LABEL))
                    .unique_ax()
                    .unwrap()
                    .node
                    .state
                    .read_only
            );
        }
    });
}

#[test]
fn read_only_refuses_steps_of_an_already_active_table_resize() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut model = RichDocModel::new();
        model.insert_table_block(DocCaret::start(), 1, 2);
        let model = SharedRichDocModel::new(model);
        let ro = Signal::new(false);
        let reporter = DocHoverReporter::new();
        let widget = rich_doc_area_shared(model.clone())
            .read_only(ro.clone())
            .font_size(16.0)
            .with_hover_reporter(reporter.clone())
            .accessibility_label(LABEL);
        let app = WidgetApp::new_once(move || WidgetApp::root(widget));
        let mut h = MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let mounted = id(&h);
        assert!(h.ax_focus(LABEL));
        h.tick_until_idle();
        let band = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let node = arena.get(mounted).unwrap();
            let area = (node as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let block = model.borrow_untracked().block(1).id();
            area.handle().block_rects(block)[0].rect
        };
        let edge = Point::new(
            band.origin.x + band.size.width * 0.5,
            band.origin.y + band.size.height * 0.5,
        );
        h.mouse_move(edge);
        h.tick_until_idle();
        assert_eq!(
            reporter.target().and_then(|t| t.table_edge),
            Some(DocTableEdge::Col { index: 0 }),
            "real resize edge control"
        );
        h.mouse_down(edge);
        h.tick_until_idle();
        let weights = || {
            let m = model.borrow_untracked();
            let table = m.block(1).as_table().unwrap();
            (table.col_width(0), table.col_width(1))
        };
        let before = weights();
        ro.set(true);
        h.tick_until_idle();
        h.mouse_move(Point::new(edge.x + 40.0, edge.y));
        h.tick_until_idle();
        assert_eq!(
            weights(),
            before,
            "U4-4: an old drag must check the current gate before every mutation"
        );
        ro.set(false);
        h.tick_until_idle();
        h.mouse_move(Point::new(edge.x + 80.0, edge.y));
        h.tick_until_idle();
        assert_ne!(
            weights(),
            before,
            "the same armed drag edits when permission resumes"
        );
        h.mouse_up(Point::new(edge.x + 80.0, edge.y));
        h.tick_until_idle();
    });
}

#[test]
fn capture_permission_first_and_settled_frames() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let checkout = openapp_widgets_testkit::dump::hash(env!("CARGO_MANIFEST_DIR").as_bytes());
        let root = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
                    .parent()
                    .unwrap()
                    .join("style-axes-evidence/u4-4")
                    .join(format!("checkout-{}", &checkout[..12]))
            });
        let mut manifest = Vec::new();
        for repeat in ["G1", "G2"] {
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                let mut rows = Vec::new();
                let mut disabled_rows = Vec::new();
                for kind in KINDS {
                    let ro = Signal::new(false);
                    let disabled = Signal::new(false);
                    let Case { widget, select, .. } = fixture(kind, ro.clone(), disabled.clone());
                    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(widget)))
                        .theme(Signal::new(theme.clone()));
                    let mut h = MountSpec::new(Size {
                        width: 300.0,
                        height: 120.0,
                    })
                    .unpainted()
                    .install(app);
                    h.tick();
                    let first_id = id(&h);
                    let folder = root.join(repeat).join(mode).join(format!("{kind:?}"));
                    let first = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("first"),
                        None,
                    )
                    .unwrap();
                    assert!(h.ax_focus(LABEL));
                    h.tick_until_idle();
                    select();
                    h.tick_until_idle();
                    let before = h.snapshot();
                    let before_dump = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("before"),
                        None,
                    )
                    .unwrap();
                    ro.set(true);
                    h.tick_until_idle();
                    assert_eq!(id(&h), first_id);
                    assert_eq!(h.focused_widget(), Some(first_id));
                    assert!(
                        h.find(Query::label(LABEL))
                            .unique_ax()
                            .unwrap()
                            .node
                            .state
                            .read_only
                    );
                    let after = h.snapshot();
                    let after_dump = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("read-only"),
                        None,
                    )
                    .unwrap();
                    let metrics = openapp_widgets_testkit::sheet::compare(
                        frame_image("editable", &before),
                        frame_image("read-only", &after),
                        &folder.join("read-only-comparison.png"),
                        4,
                    )
                    .unwrap();
                    ro.set(false);
                    disabled.set(true);
                    h.tick_until_idle();
                    assert!(
                        h.find(Query::label(LABEL))
                            .unique_ax()
                            .unwrap()
                            .node
                            .state
                            .disabled
                    );
                    let frozen = h.snapshot();
                    let disabled_dump = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("disabled"),
                        None,
                    )
                    .unwrap();
                    let disabled_metrics = openapp_widgets_testkit::sheet::compare(
                        frame_image("editable", &before),
                        frame_image("disabled", &frozen),
                        &folder.join("disabled-comparison.png"),
                        4,
                    )
                    .unwrap();
                    manifest.push(serde_json::json!({"repeat":repeat,"mode":mode,"editor":format!("{kind:?}"),
                        "first":first.hashes["frame.png"],"editable":before_dump.hashes["frame.png"],"read_only":after_dump.hashes["frame.png"],"disabled":disabled_dump.hashes["frame.png"],
                        "read_only_changed_pixels":metrics.changed_pixels,"disabled_changed_pixels":disabled_metrics.changed_pixels}));
                    rows.push(pair_pixels(&before, &after));
                    disabled_rows.push(pair_pixels(&before, &frozen));
                }
                // Roster order is KINDS; columns are editable | changed state |
                // absolute difference x4. The shared comparator's exact metrics
                // and all complete per-case dumps accompany these LOOK sheets.
                for (label, data) in [("read-only", rows), ("disabled", disabled_rows)] {
                    openapp_paint::test_support::golden::write_png(
                        &root.join(repeat).join(format!("{mode}-{label}.png")),
                        900,
                        120 * KINDS.len() as u32,
                        &data.concat(),
                    )
                    .unwrap();
                }
            }
        }
        for mode in ["light", "dark"] {
            for kind in KINDS {
                let a = manifest
                    .iter()
                    .find(|row| {
                        row["repeat"] == "G1"
                            && row["mode"] == mode
                            && row["editor"] == format!("{kind:?}")
                    })
                    .unwrap();
                let b = manifest
                    .iter()
                    .find(|row| {
                        row["repeat"] == "G2"
                            && row["mode"] == mode
                            && row["editor"] == format!("{kind:?}")
                    })
                    .unwrap();
                for state in ["first", "editable", "read_only", "disabled"] {
                    assert_eq!(
                        a[state], b[state],
                        "{mode}/{kind:?}/{state}: exact repeat bytes"
                    );
                }
            }
        }
        std::fs::write(
            root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        println!("U4_4_FRAME_ROOT {}", root.display());
    });
}
fn pair_pixels(
    a: &openapp_platform::headless::Frame,
    b: &openapp_platform::headless::Frame,
) -> Vec<u8> {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let mut out = Vec::with_capacity(a.rgba().len() * 3);
    for y in 0..a.height() as usize {
        let start = y * a.width() as usize * 4;
        let end = start + a.width() as usize * 4;
        out.extend_from_slice(&a.rgba()[start..end]);
        out.extend_from_slice(&b.rgba()[start..end]);
        for (old, new) in a.rgba()[start..end]
            .chunks_exact(4)
            .zip(b.rgba()[start..end].chunks_exact(4))
        {
            out.extend_from_slice(&[
                old[0].abs_diff(new[0]).saturating_mul(4),
                old[1].abs_diff(new[1]).saturating_mul(4),
                old[2].abs_diff(new[2]).saturating_mul(4),
                255,
            ]);
        }
    }
    out
}

fn frame_image<'a>(
    name: &'a str,
    frame: &'a openapp_platform::headless::Frame,
) -> openapp_widgets_testkit::sheet::Image<'a> {
    openapp_widgets_testkit::sheet::Image {
        name,
        kind: openapp_widgets_testkit::sheet::ImageKind::Runtime,
        width: frame.width(),
        height: frame.height(),
        rgba: frame.rgba(),
    }
}
