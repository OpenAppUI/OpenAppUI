use openapp_geo::{Point, Size};
use openapp_model::*;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::SignalRuntime;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
type Harness = HeadlessHarness<WidgetApp>;
#[derive(Clone)]
struct Record {
    id: u64,
    team: String,
    month: String,
    value: i64,
}
fn record(id: u64, team: &str, month: &str, value: i64) -> Record {
    Record {
        id,
        team: team.into(),
        month: month.into(),
        value,
    }
}
#[allow(clippy::type_complexity)]
fn mount() -> (
    Harness,
    PivotViewHandle<u64>,
    Rc<VecModel<Record>>,
    Rc<Cell<usize>>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let source = Rc::new(VecModel::from(vec![
        record(1, "Support", "Jan", 10),
        record(2, "Support", "Jan", 20),
        record(3, "Sales", "Feb", 30),
    ]));
    let reads = Rc::new(Cell::new(0));
    let count = reads.clone();
    let model = PivotModel::from_list(
        source.clone(),
        vec![
            PivotField::new(PivotFieldId::new(1), "Team", CellKind::Text),
            PivotField::new(PivotFieldId::new(2), "Month", CellKind::Text),
            PivotField::new(PivotFieldId::new(3), "Amount", CellKind::Int),
        ],
        |r| r.id,
        move |r, id| {
            count.set(count.get() + 1);
            Some(match id.get() {
                1 => r.team.clone().into(),
                2 => r.month.clone().into(),
                _ => r.value.into(),
            })
        },
        PivotSpec::new(
            vec![PivotFieldId::new(1)],
            vec![PivotFieldId::new(2)],
            vec![
                PivotMeasure::new(
                    PivotMeasureId::new(1),
                    "Count",
                    None,
                    PivotAggregate::CountRows,
                ),
                PivotMeasure::new(
                    PivotMeasureId::new(2),
                    "Amount",
                    Some(PivotFieldId::new(3)),
                    PivotAggregate::Sum,
                ),
            ],
        ),
    )
    .unwrap();
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let view = PivotView::new(model).fill();
        *output.borrow_mut() = Some(view.handle());
        WidgetApp::root(view)
    });
    let mut h = Harness::new(
        app,
        Size {
            width: 1100.,
            height: 740.,
        },
    );
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle, source, reads)
}
#[test]
fn native_schema_replaces_only_when_columns_change_and_preserves_semantics() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, source, reads) = mount();
        let table = view.table_widget_id_for_test().unwrap();
        let model = view.model().unwrap();
        let team = model.children_untracked(PivotNodeId::GRAND_TOTAL)[0];
        assert!(view.select(team));
        let before = reads.get();
        for _ in 0..10 {
            h.tick();
        }
        assert_eq!(reads.get(), before, "paint rescanned source");
        source.update(0, record(1, "Support", "Jan", 25));
        h.tick_until_presented();
        assert_eq!(view.table_widget_id_for_test(), Some(table));
        assert!(h
            .ax_hits()
            .iter()
            .any(|hit| hit.announced_label.as_deref() == Some("45")));
        source.push(record(4, "Support", "Mar", 40));
        h.tick_until_presented();
        assert_ne!(view.table_widget_id_for_test(), Some(table));
        assert_eq!(view.selection_signal().peek().first(), Some(&team));
        assert!(view
            .expanded_signal()
            .peek()
            .contains(&PivotNodeId::GRAND_TOTAL));
        assert!(h.ax_hits().iter().any(|hit| hit
            .announced_label
            .as_deref()
            .is_some_and(|s| s.contains("Mar") && s.contains("Amount"))));
    })
}
#[test]
fn native_configuration_uses_property_apply_cancel_and_validates_atomically() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, _, _) = mount();
        h.click_label("Configure pivot");
        h.tick_until_presented();
        let rt = h.app().runtime(h.window_id()).unwrap();
        let arena = rt.arena();
        fn groups(
            arena: &openapp_widget::WidgetArena,
            id: openapp_geo::WidgetId,
            out: &mut Vec<openapp_geo::WidgetId>,
        ) {
            if arena.get(id).is_some_and(|w| w.type_name() == "ChipGroup") {
                out.push(id)
            }
            let mut children = Vec::new();
            arena.structural_children(id, &mut children);
            for child in children {
                groups(arena, child, out)
            }
        }
        let mut chips = Vec::new();
        groups(&arena, rt.root().unwrap(), &mut chips);
        assert_eq!(chips.len(), 3);
        assert!(
            chips.iter().all(|id| rt
                .native_allocation_for_test(*id)
                .is_some_and(|r| r.size.height > 0.)),
            "populated configuration chips need flow height"
        );
        drop(arena);
        let original = view.model().unwrap().spec();
        let config = view.configuration().unwrap();
        config.update_draft(|s| s.columns.clear());
        assert_eq!(view.model().unwrap().spec(), original);
        view.cancel_configuration();
        assert_eq!(config.draft_signal().peek(), original);
        config.update_draft(|s| s.rows.push(PivotFieldId::new(999)));
        assert!(view.apply_configuration().is_err());
        assert_eq!(view.model().unwrap().spec(), original);
        view.cancel_configuration();
        config.update_draft(|s| s.columns.clear());
        assert!(view.apply_configuration().unwrap());
        h.tick_until_presented();
        assert_eq!(view.model().unwrap().columns().len(), 2);
        assert!(!view.apply_configuration().unwrap());
    })
}
#[test]
fn focused_table_schema_handoff_and_drill_action_use_existing_owners() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, source, _) = mount();
        let old = view.table_widget_id_for_test().unwrap();
        let rect = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .native_allocation_for_test(old)
            .unwrap();
        h.click_at(Point::new(rect.origin.x + 140., rect.origin.y + 65.));
        h.tick_until_presented();
        assert_eq!(h.focused_widget(), Some(old));
        source.push(record(4, "Sales", "Mar", 40));
        h.tick_until_presented();
        // The rebuilt table takes the focus on the frame after it mounts.
        h.tick();
        h.tick_until_presented();
        let new = view.table_widget_id_for_test().unwrap();
        assert_ne!(new, old);
        assert_eq!(h.focused_widget(), Some(new));
        let keys = Rc::new(RefCell::new(Vec::new()));
        let out = keys.clone();
        let _sub = view
            .drilled()
            .subscribe(move |v| *out.borrow_mut() = v.clone());
        view.select(PivotNodeId::GRAND_TOTAL);
        h.click_label("Show source records");
        h.tick_until_presented();
        assert_eq!(*keys.borrow(), vec![1, 2, 3, 4]);
    })
}
#[test]
fn source_removal_prunes_selection_and_repeated_teardown_releases_ownership() {
    openapp_widgets_testkit::on_main(|| {
        {
            let (mut h, v, s, _) = mount();
            let id = v
                .model()
                .unwrap()
                .children_untracked(PivotNodeId::GRAND_TOTAL)[0];
            v.select(id);
            s.clear();
            h.tick_until_presented();
            drop(h);
            drop(v);
            drop(s);
        }
        SignalRuntime::flush();
        let before = (SignalRuntime::signal_count(), SignalRuntime::effect_count());
        for _ in 0..2 {
            let (mut h, view, source, _) = mount();
            let node = view
                .model()
                .unwrap()
                .children_untracked(PivotNodeId::GRAND_TOTAL)[0];
            view.select(node);
            source.clear();
            h.tick_until_presented();
            assert!(view.selection_signal().peek().is_empty());
            drop(h);
            drop(view);
            drop(source);
            SignalRuntime::flush();
            assert_eq!(
                (SignalRuntime::signal_count(), SignalRuntime::effect_count()),
                before,
                "{:?}",
                openapp_signals::leak_sentinel::site_table()
                    .into_iter()
                    .filter(|row| row.live_count > 0)
                    .collect::<Vec<_>>()
            );
        }
    })
}
