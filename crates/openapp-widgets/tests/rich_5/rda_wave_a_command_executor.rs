//! RDA-3: real cell keyboard commands share the handle executor.
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_platform::{App as _, Key, Modifiers, MouseButton, WindowId};
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_text::{
    DocCaret, FormatState, RichDocModel, RunFormat, SharedRichDocModel, StyledTextModel as _,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[test]
fn cell_keyboard_bold_addresses_the_same_live_selection_as_the_handle() {
    for dark in [false, true] {
        let _theme = force_system_theme_for_test(if dark { Theme::dark() } else { Theme::light() });
        let mut model = RichDocModel::new();
        model.insert_table_block(DocCaret::start(), 1, 1);
        model.insert_text(DocCaret::start(), "unrelated body");
        let model = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 640.0,
            height: 360.0,
        })
        .unpainted()
        .configure(|app: &mut WidgetApp| {
            app.window_created(
                WindowId::MAIN,
                &openapp_platform::WindowConfig::default(),
                &openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN),
            );
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .app_theme_for_test()
                .is_dark(),
            dark,
            "capture uses the actual requested window theme"
        );
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let point = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            let cell = area
                .table_cell_rect_for_test(1, 0, 0)
                .expect("actual laid-out cell");
            let owner = h.widget_bounds(root).unwrap();
            Point::new(
                owner.origin.x + cell.origin.x + cell.size.width / 2.0,
                owner.origin.y + cell.origin.y + cell.size.height / 2.0,
            )
        };
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0))),
            "real pointer enters the intended cell"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "cell text".into(),
            }
            .build(),
        );
        handle.select_all();
        h.tick();
        assert_eq!(handle.caret_format().bold, FormatState::Off);
        let observed = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            (
                area.undo_len_for_test(),
                area.cell_text_selection_for_test(),
            )
        };
        let before = observed(&h);
        let version = model.borrow_untracked().version();
        let plain = h.framebuffer_rgba();
        if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            let output = std::path::PathBuf::from(output);
            std::fs::create_dir_all(&output).unwrap();
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &output.join(format!(
                    "rda3-{}-cell-plain",
                    if dark { "dark" } else { "light" }
                )),
                None,
            )
            .expect("evidence dump");
        }
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("b".into()),
                modifiers: Modifiers::ACCELERATOR
                    | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                repeat: false,
            }
            .build(),
        );
        h.tick();
        assert_eq!(
            handle.caret_format().bold,
            FormatState::On,
            "keyboard bold must format the same live cell selection as handle.toggle_format"
        );
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(1), CellAddr::new(0, 0)))
        );
        assert_eq!(observed(&h),(before.0+1,before.1),"keyboard formatting preserves the addressed selection and adds exactly one native history step");
        let keyboard_version = model.borrow_untracked().version();
        assert!(
            keyboard_version > version,
            "keyboard formatting publishes the changed native model"
        );
        assert_ne!(
            plain,
            h.framebuffer_rgba(),
            "keyboard formatting invalidates and repaints the live cell"
        );
        if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            let output = std::path::PathBuf::from(output);
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &output.join(format!(
                    "rda3-{}-cell-bold",
                    if dark { "dark" } else { "light" }
                )),
                None,
            )
            .expect("evidence dump");
        }
        handle.toggle_format(RunFormat::Bold);
        h.tick();
        assert_eq!(
            handle.caret_format().bold,
            FormatState::Off,
            "the same addressed selection toggles back through the handle"
        );
        assert_eq!(
            observed(&h),
            (before.0 + 2, before.1),
            "the handle has the same one-step history and selection contract"
        );
        assert_eq!(
            model.borrow_untracked().version() - keyboard_version,
            keyboard_version - version,
            "keyboard and handle formatting advance the native revision equally"
        );
        handle.commit_cell_edit();
        assert!(handle.undo(), "one Undo reverses only the handle toggle");
        let cell = model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0);
        assert_eq!(
            cell.flat_text(),
            "cell text",
            "Undo restores the format without removing the typed text"
        );
        let styles = cell.paras[0]
            .text
            .runs_in(openapp_text::BytePos(0)..openapp_text::BytePos(9))
            .map(|(_, style)| style.bold)
            .collect::<Vec<_>>();
        assert!(
            !styles.is_empty() && styles.into_iter().all(|bold| bold),
            "the preceding keyboard Bold is restored by one native Undo"
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_paragraph()
                .unwrap()
                .text()
                .as_str(),
            "unrelated body"
        );
    }
}

use super::rda_source;

fn retired_widget_mutations(source: &str) -> Vec<String> {
    let parsed = syn::parse_file(source).unwrap();
    let retired = [
        "commit_edit",
        "format_span",
        "apply_run_format",
        "apply_alignment",
        "step_font_size",
        "record",
        "apply_history",
    ];
    let mut remaining = Vec::new();
    for item in parsed.items {
        let syn::Item::Impl(implementation) = item else {
            continue;
        };
        let syn::Type::Path(owner) = *implementation.self_ty else {
            continue;
        };
        if !owner.path.is_ident("RichDocArea") {
            continue;
        }
        for member in implementation.items {
            if let syn::ImplItem::Fn(function) = member {
                let name = function.sig.ident.to_string();
                if retired.contains(&name.as_str()) {
                    remaining.push(name);
                }
            }
        }
    }
    remaining
}

#[test]
fn widget_private_mutation_twins_are_retired() {
    let source =
        rda_source::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/rich_doc_area.rs"))
            .unwrap();
    let remaining = retired_widget_mutations(&source);
    assert!(
        remaining.is_empty(),
        "RDA widget still has a second mutation engine: {remaining:?}"
    );
}

#[test]
fn retirement_detector_distinguishes_widget_from_the_canonical_handle_owner() {
    assert_eq!(
        retired_widget_mutations("impl RichDocArea { fn record(&self) {} }"),
        vec!["record"]
    );
    assert!(retired_widget_mutations(
        "impl RichDocAreaHandle { fn record(&self) {} } impl Other { fn commit_edit(&self) {} }"
    )
    .is_empty());
}
