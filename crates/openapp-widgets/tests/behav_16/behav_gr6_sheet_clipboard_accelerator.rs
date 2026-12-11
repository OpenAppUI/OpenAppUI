//! Clipboard commands use the platform shortcut policy in a mounted sheet.
use crate::common::on_main;
use crate::sheet_policy;
use openapp_geo::Size;
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{clipboard, headless::HeadlessHarness, Clipboard, Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::SheetView;
use std::rc::Rc;

type Harness = HeadlessHarness<WidgetApp>;
type Model = Rc<SparseGridModel<CellContent>>;

fn fixture() -> (
    Harness,
    Model,
    Signal<Selection2D>,
    Signal<Vec<&'static str>>,
) {
    let model = Rc::new(SparseGridModel::new());
    model.set_cell(
        CellAddr::new(0, 0),
        CellContent::Value(CellValue::Text("source".into())),
    );
    let selection = Signal::new(Selection2D::default());
    let calls = Signal::new(Vec::new());
    let grid = model.clone();
    let selected = selection.clone();
    let actions = calls.clone();
    let app = WidgetApp::new(move || {
        let copy = actions.clone();
        let cut = actions.clone();
        let paste = actions.clone();
        WidgetApp::root(
            SheetView::from_shared_model(grid.clone())
                .selection(selected.clone())
                .auto_focus(true)
                .copy_content(move |_| {
                    copy.update(|calls| calls.push("copy"));
                    Some("copied".into())
                })
                .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::cut(move |_| {
                    cut.update(|calls| calls.push("cut"));
                    Some("cut".into())
                })))
                .paste_content(move |address, text| {
                    paste.update(|calls| calls.push("paste"));
                    Some(vec![(address, text.to_owned())])
                })
                .width(400.0)
                .height(220.0),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 500.0,
        height: 280.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        h.tick();
    }
    (h, model, selection, calls)
}

#[test]
fn virtual_and_concrete_cut_delegate_without_destroying_sheet_values() {
    on_main(|| {
        clipboard::with_mock_backend(|| {
            for primary in [
                Modifiers::ACCELERATOR,
                Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            ] {
                let (mut h, model, _, calls) = fixture();
                h.chord(primary, Key::Character("x".into()));
                h.tick();
                assert_eq!(
                    calls.peek(),
                    vec!["cut"],
                    "cut must reach the application owner: {primary:?}"
                );
                assert_eq!(Clipboard::get_text().as_deref(), Some("cut"));
                assert_eq!(
                    model.cell(CellAddr::new(0, 0)),
                    Some(CellContent::Value(CellValue::Text("source".into())))
                );
            }
        })
    });
}

#[test]
fn alt_command_chords_preserve_selection_clipboard_and_model() {
    on_main(|| {
        clipboard::with_mock_backend(|| {
            for primary in [
                Modifiers::ACCELERATOR,
                Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            ] {
                let (mut h, model, selection, calls) = fixture();
                let before = selection.peek();
                Clipboard::set_text("unchanged clipboard").unwrap();
                for key in ["a", "c", "v", "x"] {
                    h.chord(primary | Modifiers::ALT, Key::Character(key.into()));
                    h.tick();
                }
                assert!(
                    calls.peek().is_empty(),
                    "Alt changes the command chord: {primary:?}"
                );
                assert_eq!(selection.peek(), before);
                assert_eq!(
                    Clipboard::get_text().as_deref(),
                    Some("unchanged clipboard")
                );
                assert_eq!(
                    model.cell(CellAddr::new(0, 0)),
                    Some(CellContent::Value(CellValue::Text("source".into())))
                );
            }
        })
    });
}
