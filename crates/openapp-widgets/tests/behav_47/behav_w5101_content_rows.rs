//! Model rows keep their spelling under chrome scopes; local text styling still applies.
use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, ColumnWidth, MapTreeModel, ModelPublisher, Notifier, TableChange, TableModel,
    VecModel,
};
use openapp_paint::{test_support::mock::MockPainter, TextKind};
use openapp_style::{TextDecoration, TextTransform};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    column_view, container, list_view, table_view, text, tree, virtual_list, Styled, TreeCell,
};
use openapp_widgets_testkit::on_main;
const VALUE: &str = "readme.md";
#[derive(Clone, Copy)]
enum Host {
    List,
    Virtual,
    Tree,
    Columns,
    Table,
}
struct Rows {
    columns: Vec<ColumnSpec<u8>>,
    notifier: Notifier<TableChange>,
}
impl TableModel for Rows {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        1
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, _row: usize, _col: u8) -> Option<String> {
        Some(VALUE.into())
    }
}
impl ModelPublisher for Rows {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}
fn leaf(value: &str, local: bool) -> openapp_widgets::Text {
    let leaf = text(value.to_string());
    if local {
        leaf.text_transform(TextTransform::Uppercase)
            .text_decoration(TextDecoration::Underline)
    } else {
        leaf
    }
}
fn build(host: Host, local: bool) -> Box<dyn Widget> {
    match host {
        Host::List => Box::new(
            list_view(
                VecModel::from(vec![VALUE.to_string()]),
                move |v: &String, _| leaf(v, local),
            )
            .height(120.0),
        ),
        Host::Virtual => Box::new(
            virtual_list(
                VecModel::from(vec![VALUE.to_string()]),
                move |v: &String, _| leaf(v, local),
            )
            .height(120.0),
        ),
        Host::Tree => {
            let w = tree(
                MapTreeModel::new(0u64, VALUE.to_string()),
                TreeCell::display,
            );
            Box::new(if local {
                w.text_transform(TextTransform::Uppercase)
                    .text_decoration(TextDecoration::Underline)
            } else {
                w
            })
        }
        Host::Columns => {
            let mut model = MapTreeModel::new(0u64, "root".to_string());
            model.insert_child(0, 1, VALUE.to_string()).unwrap();
            let w = column_view(model, TreeCell::display);
            Box::new(if local {
                w.text_transform(TextTransform::Uppercase)
                    .text_decoration(TextDecoration::Underline)
            } else {
                w
            })
        }
        Host::Table => Box::new(
            table_view(Rows {
                columns: vec![ColumnSpec::new(0, "Header", ColumnWidth::Fixed(180.0))],
                notifier: Notifier::new(),
            })
            .cell_template(move |_, _, value| leaf(value, local))
            .height(120.0),
        ),
    }
}
fn frame(host: Host, parent: bool, local: bool) -> MockPainter {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let app = WidgetApp::new_once(move || {
        let child = build(host, local);
        let root = container().body(child);
        WidgetApp::root(if parent {
            root.text_transform(TextTransform::Uppercase)
                .text_decoration(TextDecoration::Underline)
        } else {
            root
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 360.0,
            height: 200.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).unwrap();
    runtime.mark_root_paint_dirty_window_scoped();
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter);
    painter
}
fn row(paint: &MockPainter, expected: &str) -> (TextKind, Option<u8>, u32) {
    let rows: Vec<_> = paint
        .paragraph_records()
        .iter()
        .filter_map(|p| p.cache_key.as_ref())
        .filter(|key| {
            let (text, _, _, _) = key.paragraph_inputs_for_test();
            text == expected
        })
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "one visible model value {expected:?}; actual text {:?}",
        paint
            .paragraph_records()
            .iter()
            .filter_map(|p| p.cache_key.as_ref())
            .map(|k| k.paragraph_inputs_for_test().0)
            .collect::<Vec<_>>()
    );
    let key = rows[0];
    (
        key.paragraph_text_kind_for_test(),
        key.paragraph_decoration_for_test(),
        key.paragraph_inputs_for_test().2,
    )
}
fn check(host: Host) {
    on_main(move || {
        let base = frame(host, false, false);
        let scoped = frame(host, true, false);
        let ordinary = row(&base, VALUE);
        let under_scope = row(&scoped, VALUE);
        assert_eq!(
            under_scope.0,
            TextKind::Content,
            "w5-101: model value classified as chrome"
        );
        assert_eq!(
            under_scope.1, None,
            "w5-101: content inherited the chrome underline"
        );
        assert_eq!(under_scope.2, ordinary.2);
        let declared = row(&frame(host, true, true), "README.MD");
        assert_eq!(declared.0, TextKind::Content);
        assert_eq!(
            declared.1,
            Some(TextDecoration::Underline.cache_discriminant()),
            "a local declaration survives the content boundary"
        );
    });
}
#[test]
fn list_values_are_content() {
    check(Host::List);
}
#[test]
fn virtual_list_values_are_content() {
    check(Host::Virtual);
}
#[test]
fn tree_values_are_content() {
    check(Host::Tree);
}
#[test]
fn column_view_values_are_content() {
    check(Host::Columns);
}
#[test]
fn table_values_are_content() {
    check(Host::Table);
}
#[test]
fn reading_scale_still_reaches_each_model_row() {
    on_main(|| {
        let saved = openapp_style::AccessibilityPreferences::signal().peek();
        struct Restore(openapp_style::AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(saved);
        for host in [
            Host::List,
            Host::Virtual,
            Host::Tree,
            Host::Columns,
            Host::Table,
        ] {
            let mut prefs = saved;
            prefs.text_scale = 1.0;
            openapp_style::AccessibilityPreferences::set_system_for_test(prefs);
            let ordinary = row(&frame(host, false, false), VALUE).2;
            prefs.text_scale = 1.5;
            openapp_style::AccessibilityPreferences::set_system_for_test(prefs);
            let scaled = row(&frame(host, false, false), VALUE).2;
            assert!(
                (scaled as f32 - ordinary as f32 * 1.5).abs() <= 1.0,
                "content must keep the reading scale: {ordinary} -> {scaled}"
            );
        }
    });
}

#[test]
fn row_hosts_positively_pin_their_existing_font_roles() {
    on_main(|| {
        struct Restore(openapp_style::AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let reset = Restore(openapp_style::AccessibilityPreferences::signal().peek());
        let mut prefs = openapp_style::AccessibilityPreferences::default();
        prefs.text_scale = 1.0;
        openapp_style::AccessibilityPreferences::set_system_for_test(prefs);
        for (host, role) in [
            (Host::List, openapp_style::TypeStep::Body),
            (Host::Virtual, openapp_style::TypeStep::Body),
            (Host::Tree, openapp_style::TypeStep::Small),
            (Host::Columns, openapp_style::TypeStep::Small),
            (Host::Table, openapp_style::TypeStep::Body),
        ] {
            let expected = (role.of(&openapp_style::TypeScale::baseline()) * 100.0).round() as u32;
            assert_eq!(
                row(&frame(host, false, false), VALUE).2,
                expected,
                "row recipe {role:?}"
            );
        }
        drop(reset);
    });
}
