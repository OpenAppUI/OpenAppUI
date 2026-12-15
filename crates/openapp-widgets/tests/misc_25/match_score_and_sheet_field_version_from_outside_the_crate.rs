//! **Two public doors an app reaches from OUTSIDE `openapp-widgets`, driven
//! through the widgets that read them.**
//!
//! - `MatchScore` is `#[non_exhaustive]`: a custom `Combobox::matcher` builds
//!   it with `MatchScore::new(score).with_matched_indices(..)`. The witness
//!   builds it that way in an app matcher and observes, in the app's
//!   `option_renderer`, that each kept row receives exactly the indices and
//!   score the matcher built (arbitrary indices no built-in matcher would
//!   compute), and that a filtered-out option renders no row.
//! - `SheetEditSession::field_version_signal` observes replacement of the
//!   sheet's native editor field. The witness mounts a sheet, reads the
//!   version through the session, and observes it move each time a cell
//!   editor mounts (F2 on one cell, commit, F2 on another).

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Key, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{combobox, MatchScore, SheetEditSession, SheetView};

use crate::common::on_main;

#[test]
fn match_score_built_with_matched_indices_reaches_the_option_renderer() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            // (option label, its score, its matched character indices) per render.
            type Renders = Rc<RefCell<Vec<(String, f32, Vec<usize>)>>>;
            let renders: Renders = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&renders);
            let text = Signal::new(String::new());
            let body = combobox(text.clone())
                .options(Signal::new(vec![
                    "alpha".to_string(),
                    "beta".to_string(),
                    "gamma".to_string(),
                ]))
                .option_label(|s: &String| s.clone())
                .matcher(|s: &String, _query: &str| match s.as_str() {
                    "alpha" => Some(MatchScore::new(1.5).with_matched_indices(vec![4, 0])),
                    "gamma" => Some(MatchScore::new(5.25).with_matched_indices(vec![1, 4])),
                    _ => None,
                })
                .option_renderer(move |s: &String, score: &MatchScore| {
                    sink.borrow_mut()
                        .push((s.clone(), score.score, score.matched_indices.clone()));
                    Box::new(openapp_widgets::text(s.clone()))
                })
                .fresh_body_for_test();
            body.set_open_for_test(true);
            let mut rt = openapp_widget::Runtime::new(WindowId::from_raw(
                std::num::NonZeroU64::new(611_001).unwrap(),
            ));
            let (id, _) = rt.insert_dyn_scoped(Box::new(body));
            rt.set_root(id);
            rt.layout(Size {
                width: 200.0,
                height: 120.0,
            });
            // The empty query bypasses the matcher (every option, default score):
            // nothing the matcher built has reached a row yet.
            assert!(
                renders.borrow().iter().all(|(_, _, m)| m.is_empty()),
                "setup: under the empty query no row carries matched indices: {:?}",
                renders.borrow()
            );
            renders.borrow_mut().clear();
            text.set("a".to_string());
            openapp_signals::SignalRuntime::flush();
            rt.layout(Size {
                width: 200.0,
                height: 120.0,
            });
            let latest = |label: &str| {
                renders
                    .borrow()
                    .iter()
                    .rev()
                    .find(|(s, _, _)| s == label)
                    .cloned()
            };
            assert_eq!(
                latest("alpha"),
                Some(("alpha".to_string(), 1.5, vec![4, 0])),
                "the `alpha` row must render with the MatchScore the matcher built"
            );
            assert_eq!(
                latest("gamma"),
                Some(("gamma".to_string(), 5.25, vec![1, 4])),
                "the `gamma` row must render with the MatchScore the matcher built"
            );
            assert_eq!(
                latest("beta"),
                None,
                "the matcher filtered `beta` out; it must render no row"
            );
        });
    })
}

#[test]
fn sheet_edit_session_field_version_moves_when_a_cell_editor_mounts() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("First".into())),
        );
        model.set_cell(
            CellAddr::new(1, 0),
            CellContent::Value(CellValue::Text("Second".into())),
        );
        let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
        let bind = session.clone();
        let data = model.clone();
        let app = WidgetApp::new(move || {
            let sheet = SheetView::from_shared_model(data.clone())
                .row_axis(AxisMetrics::new(20, 30.0))
                .col_axis(AxisMetrics::new(8, 90.0));
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(450.0).height(260.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let session = session
            .borrow()
            .clone()
            .expect("the sheet hands out its edit session");
        let version = session.field_version_signal();
        let cell = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>, row: usize| {
            h.find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(row) && c.node.state.col_index == Some(0))
            .unwrap_or_else(|| panic!("row {row} column 0 is a published cell"))
        };
        let before = version.peek();
        assert!(
            session.text_editor().is_none(),
            "setup: no editor is mounted before F2"
        );

        let first = cell(&mut h, 0);
        h.click_hit(&first);
        h.press_key(Key::F2);
        h.tick_until_idle();
        let first_field = session
            .text_editor()
            .expect("F2 mounts the cell editor")
            .widget_id();
        let after_first = version.peek();
        assert!(
            after_first > before,
            "mounting the first cell editor must bump field_version ({before} -> {after_first})"
        );

        assert!(session.commit(), "the pending edit commits");
        h.tick_until_idle();
        let second = cell(&mut h, 1);
        h.click_hit(&second);
        h.press_key(Key::F2);
        h.tick_until_idle();
        let second_field = session
            .text_editor()
            .expect("F2 mounts the second cell editor")
            .widget_id();
        let after_second = version.peek();
        assert!(
            after_second > after_first,
            "a fresh cell editor must bump field_version again ({after_first} -> {after_second})"
        );
        assert_ne!(
            first_field, second_field,
            "the version moved because the editor field was replaced"
        );
    });
}
