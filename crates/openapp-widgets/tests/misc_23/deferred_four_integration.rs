//! Four deferred consumers on the combined typography/surface/registration source.
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::{container, reorderable_column, text, Grid, GridTrack};
use openapp_widgets_testkit::{on_main, test_box};

fn children(rt: &Runtime, id: openapp_geo::WidgetId) -> Vec<openapp_geo::WidgetId> {
    let mut out = vec![];
    rt.arena().get(id).unwrap().children(&mut out);
    out
}
#[test]
fn grid_span_uses_connected_tracks_and_both_gaps() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let grid = rt.scope_run(|| {
            Grid::new()
                .columns(vec![
                    GridTrack::Px(40.0),
                    GridTrack::Fr(1.0),
                    GridTrack::Fr(2.0),
                ])
                .rows(vec![GridTrack::Px(20.0), GridTrack::Px(30.0)])
                .column_gap(7.0)
                .row_gap(11.0)
                .child_at_span(1, 0, 2, 2, test_box(0.0, 0.0))
        });
        let id = rt.insert_dyn_scoped(Box::new(grid)).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 200.0,
            height: 61.0,
        });
        let r = rt
            .bounds_for_test_support()
            .get(children(&rt, id)[0])
            .unwrap();
        assert_eq!(r, Rect::new(47.0, 0.0, 153.0, 61.0));
    });
}
#[test]
fn grid_auto_rows_follow_live_inherited_text_metrics() {
    on_main(|| {
        let size = Signal::new(12.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| {
            container().font_size(size.clone()).body(
                Grid::new()
                    .columns(vec![GridTrack::Px(100.0)])
                    .rows(vec![GridTrack::Auto, GridTrack::Auto])
                    .row_gap(9.0)
                    .child(text("Wrapping words use the inherited typeface size"))
                    .child(test_box(5.0, 5.0)),
            )
        });
        let id = rt.insert_dyn_scoped(Box::new(root)).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 180.0,
            height: 600.0,
        });
        let grid = children(&rt, id)[0];
        let rows = children(&rt, grid);
        let before = rt.bounds_for_test_support().get(rows[1]).unwrap();
        size.set(24.0);
        SignalRuntime::flush();
        rt.layout(Size {
            width: 180.0,
            height: 600.0,
        });
        let after = rt.bounds_for_test_support().get(rows[1]).unwrap();
        assert!(
            after.origin.y > before.origin.y + 1.0,
            "before {before:?}, after {after:?}"
        );
        let text = rt.bounds_for_test_support().get(rows[0]).unwrap();
        assert!((after.origin.y - (text.origin.y + text.size.height) - 9.0).abs() < 1.0);
    });
}
#[test]
fn trimmed_text_reflows_under_live_inherited_typography_before_paint() {
    on_main(|| {
        let size = Signal::new(12.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| {
            container()
                .align(openapp_geo::Alignment::TopLeft)
                .font_size(size.clone())
                .padding(openapp_geo::Insets::uniform(7.0))
                .body(
                    text("Accented Ág wrapping text over several lines")
                        .text_box_trim()
                        .width(90.0),
                )
        });
        let id = rt.insert_dyn_scoped(Box::new(root)).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 180.0,
            height: 600.0,
        });
        let child = children(&rt, id)[0];
        let before = rt.bounds_for_test_support().get(child).unwrap();
        size.set(24.0);
        SignalRuntime::flush();
        rt.layout(Size {
            width: 180.0,
            height: 600.0,
        });
        let after = rt.bounds_for_test_support().get(child).unwrap();
        assert_eq!(after.origin, before.origin);
        assert_eq!(after.size.width, before.size.width);
        assert!(after.size.height > before.size.height + 1.0);
    });
}
#[test]
fn different_child_heights_still_have_fixed_reorder_slots() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let list = rt.scope_run(|| {
            reorderable_column(
                Signal::new(vec![8u32, 40, 13]),
                |v| *v,
                |v| container().height(*v as f32),
            )
            .row_height(24.0)
            .animated(false)
        });
        let id = rt.insert_dyn_scoped(Box::new(list)).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 180.0,
            height: 240.0,
        });
        let body = children(&rt, id)[0];
        let rows = children(&rt, body);
        assert_eq!(rows.len(), 3);
        for (i, child) in rows.into_iter().enumerate() {
            let rect = rt.bounds_for_test_support().get(child).unwrap();
            assert_eq!(rect.origin.y, i as f32 * 24.0);
            assert_eq!(rect.size.height, 24.0);
        }
    });
}
