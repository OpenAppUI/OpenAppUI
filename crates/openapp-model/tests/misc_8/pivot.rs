use openapp_model::*;
const ROOT: PivotNodeId = PivotNodeId::GRAND_TOTAL;
#[allow(non_snake_case)]
fn F(id: u64) -> PivotFieldId {
    PivotFieldId::new(id)
}
#[allow(non_snake_case)]
fn M(id: u64) -> PivotMeasureId {
    PivotMeasureId::new(id)
}
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[derive(Clone)]
struct Row {
    key: u64,
    team: String,
    month: String,
    value: Option<i64>,
}
fn fields() -> Vec<PivotField> {
    vec![
        PivotField::new(F(1), "Team", CellKind::Text),
        PivotField::new(F(2), "Month", CellKind::Text),
        PivotField::new(F(3), "Value", CellKind::Int),
    ]
}
fn measures() -> Vec<PivotMeasure> {
    vec![
        PivotMeasure::new(M(10), "Rows", None, PivotAggregate::CountRows),
        PivotMeasure::new(M(11), "Total", Some(F(3)), PivotAggregate::Sum),
        PivotMeasure::new(M(12), "Mean", Some(F(3)), PivotAggregate::Mean),
    ]
}
fn extract(r: &Row, f: PivotFieldId) -> Option<CellValue> {
    match f.get() {
        1 => Some(r.team.clone().into()),
        2 => Some(r.month.clone().into()),
        3 => r.value.map(CellValue::Int),
        _ => None,
    }
}
fn model(source: Rc<VecModel<Row>>) -> PivotModel<u64> {
    PivotModel::from_list(
        source,
        fields(),
        |r| r.key,
        extract,
        PivotSpec::new(vec![F(1)], vec![F(2)], measures()),
    )
    .unwrap()
}
#[test]
fn independent_oracle_nested_totals_weighted_means_and_drillthrough() {
    for seed in 0..40u64 {
        let rows = (0..127)
            .map(|i| Row {
                key: i,
                team: format!("T{}", (i * 7 + seed) % 5),
                month: format!("M{}", (i * 13 + seed) % 3),
                value: (i % 7 != 0).then_some((i as i64 - 60) * 3),
            })
            .collect::<Vec<_>>();
        let m = model(Rc::new(VecModel::from(rows.clone())));
        for node in std::iter::once(ROOT).chain(m.children_untracked(ROOT)) {
            let row = m.item_untracked(node).unwrap();
            for col in m.columns() {
                let expected = rows
                    .iter()
                    .filter(|r| row.path.is_empty() || row.path[0].1 == Some(r.team.clone().into()))
                    .filter(|r| col.grand_total || col.path[0].1 == Some(r.month.clone().into()))
                    .collect::<Vec<_>>();
                let values = expected.iter().filter_map(|r| r.value).collect::<Vec<_>>();
                let value = match col.measure.aggregate {
                    PivotAggregate::CountRows => {
                        PivotCell::Value(CellValue::Int(expected.len() as i64))
                    }
                    PivotAggregate::Sum if values.is_empty() => PivotCell::Empty,
                    PivotAggregate::Sum => PivotCell::Value(CellValue::Int(values.iter().sum())),
                    PivotAggregate::Mean if values.is_empty() => PivotCell::Empty,
                    _ => PivotCell::Value(CellValue::Float(
                        values.iter().sum::<i64>() as f64 / values.len() as f64,
                    )),
                };
                assert_eq!(row.cell(col.id), Some(&value));
                assert_eq!(
                    m.drill_through(node, col.id),
                    expected.iter().map(|r| r.key).collect::<Vec<_>>()
                );
            }
        }
    }
}
#[test]
fn stable_surviving_ids_retire_without_alias_and_reads_never_rescan() {
    let source = Rc::new(VecModel::from(vec![Row {
        key: 1,
        team: "A|B".into(),
        month: "C".into(),
        value: Some(1),
    }]));
    let reads = Rc::new(Cell::new(0));
    let count = reads.clone();
    let m = PivotModel::from_list(
        source.clone(),
        fields(),
        |r| r.key,
        move |r, f| {
            count.set(count.get() + 1);
            extract(r, f)
        },
        PivotSpec::new(vec![F(1), F(2)], vec![], measures()),
    )
    .unwrap();
    let id = m.children_untracked(ROOT)[0];
    let read = reads.get();
    for _ in 0..100 {
        m.item_untracked(id);
        m.columns();
        m.status();
    }
    assert_eq!(reads.get(), read);
    source.push(Row {
        key: 2,
        team: "A".into(),
        month: "B|C".into(),
        value: Some(2),
    });
    assert!(m.children_untracked(ROOT).contains(&id));
    assert_eq!(m.children_untracked(ROOT).len(), 2);
    source.remove(0);
    assert!(m.item_untracked(id).is_none());
    source.push(Row {
        key: 3,
        team: "A|B".into(),
        month: "C".into(),
        value: Some(3),
    });
    assert!(!m.children_untracked(ROOT).contains(&id));
}
#[test]
fn missing_empty_overflow_kind_and_source_errors_are_explicit() {
    let source = Rc::new(VecModel::from(vec![Row {
        key: 1,
        team: "".into(),
        month: "".into(),
        value: None,
    }]));
    let m = model(source.clone());
    let cols = m.columns();
    let total = cols
        .iter()
        .find(|c| c.grand_total && c.measure.id == M(11))
        .unwrap()
        .id;
    assert_eq!(
        m.item_untracked(ROOT).unwrap().cell(total),
        Some(&PivotCell::Empty)
    );
    source.update(
        0,
        Row {
            key: 1,
            team: "".into(),
            month: "".into(),
            value: Some(i64::MAX),
        },
    );
    source.push(Row {
        key: 2,
        team: "".into(),
        month: "".into(),
        value: Some(1),
    });
    assert_eq!(
        m.item_untracked(ROOT).unwrap().cell(total),
        Some(&PivotCell::Error(PivotError::Overflow))
    );
    source.push(Row {
        key: 2,
        team: "other".into(),
        month: "".into(),
        value: Some(1),
    });
    assert_eq!(m.status(), PivotStatus::Failed(PivotError::DuplicateKey));
    assert!(m.columns().is_empty());
    source.remove(2);
    assert_eq!(m.status(), PivotStatus::Ready);
    let invalid = PivotSpec::new(vec![F(999)], vec![], measures());
    let before = m.spec();
    assert_eq!(m.set_spec(invalid), Err(PivotError::InvalidSpec));
    assert_eq!(m.spec(), before);
}
#[test]
fn signed_zero_groups_together_and_nonfinite_or_mixed_values_refuse() {
    let source = Rc::new(VecModel::from(vec![
        (1u64, CellValue::Float(-0.)),
        (2, CellValue::Float(0.)),
    ]));
    let m = PivotModel::from_list(
        source.clone(),
        vec![PivotField::new(F(1), "Number", CellKind::Float)],
        |r| r.0,
        |r, _| Some(r.1.clone()),
        PivotSpec::new(
            vec![F(1)],
            vec![],
            vec![PivotMeasure::new(
                M(1),
                "Rows",
                None,
                PivotAggregate::CountRows,
            )],
        ),
    )
    .unwrap();
    assert_eq!(m.child_count_untracked(ROOT), 1);
    source.push((3, CellValue::Float(f64::INFINITY)));
    assert_eq!(m.status(), PivotStatus::Failed(PivotError::NonFinite));
    source.remove(2);
    source.push((3, CellValue::Int(0)));
    assert_eq!(m.status(), PivotStatus::Failed(PivotError::TypeMismatch));
}
#[test]
fn reentrant_publication_is_current_and_subscription_retires() {
    let source = Rc::new(VecModel::from(vec![Row {
        key: 1,
        team: "A".into(),
        month: "M".into(),
        value: Some(1),
    }]));
    let m = Rc::new(model(source.clone()));
    let visits = Rc::new(Cell::new(0));
    let seen = visits.clone();
    let src = source.clone();
    let projection = Rc::downgrade(&m);
    let sub = m.subscribe(move |_| {
        seen.set(seen.get() + 1);
        assert_eq!(projection.upgrade().unwrap().status(), PivotStatus::Ready);
        if seen.get() == 1 {
            src.push(Row {
                key: 3,
                team: "C".into(),
                month: "M".into(),
                value: Some(3),
            });
        }
    });
    source.push(Row {
        key: 2,
        team: "B".into(),
        month: "M".into(),
        value: Some(2),
    });
    assert_eq!(visits.get(), 2);
    assert_eq!(m.child_count_untracked(ROOT), 3);
    drop(sub);
    drop(m);
    assert_eq!(source.notifier().listener_count(), 0);
}
#[test]
fn admission_and_10k_100k_work_are_bounded() {
    for count in [10_000, 100_000] {
        let start = std::time::Instant::now();
        let source = Rc::new(VecModel::from(
            (0..count)
                .map(|i| Row {
                    key: i as u64,
                    team: format!("T{}", i % 20),
                    month: format!("M{}", i % 12),
                    value: Some(i as i64),
                })
                .collect::<Vec<_>>(),
        ));
        let m = model(source.clone());
        assert_eq!(m.status(), PivotStatus::Ready);
        assert!(m.columns().len() <= 39);
        eprintln!(
            "pivot {count} records: {:?}; groups {}, columns {}",
            start.elapsed(),
            m.child_count_untracked(ROOT) + 1,
            m.columns().len()
        );
        let mut limits = PivotLimits::default();
        limits.source_rows = count - 1;
        assert!(matches!(
            PivotModel::from_list_with_limits(
                source,
                fields(),
                |r| r.key,
                extract,
                PivotSpec::new(vec![F(1)], vec![], measures()),
                limits
            ),
            Err(PivotError::Limit)
        ));
    }
}
struct Table {
    columns: Vec<ColumnSpec<u8>>,
    rows: RefCell<Vec<Vec<Option<Option<CellValue>>>>>,
    notifier: Notifier<TableChange>,
}
impl ModelPublisher for Table {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}
impl TableModel for Table {
    type Item = Option<CellValue>;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: u8) -> Option<Self::Item> {
        self.rows.borrow().get(row)?.get(col as usize)?.clone()
    }
}
#[test]
fn table_adapter_distinguishes_unavailable_cells_from_domain_missing() {
    let table = Rc::new(Table {
        columns: vec![
            ColumnSpec::new(0, "Team", ColumnWidth::Auto),
            ColumnSpec::new(1, "Value", ColumnWidth::Auto),
        ],
        rows: RefCell::new(vec![vec![Some(Some("A".into())), Some(None)]]),
        notifier: Notifier::new(),
    });
    let m = PivotModel::from_table(
        table.clone(),
        vec![
            (PivotField::new(F(1), "Team", CellKind::Text), 0),
            (PivotField::new(F(3), "Value", CellKind::Int), 1),
        ],
        |_, r| Some(r as u64),
        Clone::clone,
        PivotSpec::new(vec![F(1)], vec![], measures()),
    )
    .unwrap();
    assert_eq!(m.status(), PivotStatus::Ready);
    table.rows.borrow_mut()[0][1] = None;
    table
        .notifier
        .notify(&TableChange::RowsUpdated { start: 0, len: 1 });
    assert_eq!(m.status(), PivotStatus::Failed(PivotError::Unavailable));
}

#[test]
fn sorting_is_stable_and_does_not_rescan_and_removed_columns_are_pruned() {
    let source = Rc::new(VecModel::from(vec![
        Row {
            key: 1,
            team: "B".into(),
            month: "M".into(),
            value: Some(5),
        },
        Row {
            key: 2,
            team: "A".into(),
            month: "M".into(),
            value: Some(10),
        },
        Row {
            key: 3,
            team: "C".into(),
            month: "M".into(),
            value: Some(5),
        },
    ]));
    let reads = Rc::new(Cell::new(0));
    let count = reads.clone();
    let m = PivotModel::from_list(
        source,
        fields(),
        |r| r.key,
        move |r, f| {
            count.set(count.get() + 1);
            extract(r, f)
        },
        PivotSpec::new(vec![F(1)], vec![F(2)], measures()),
    )
    .unwrap();
    let before = reads.get();
    let sum = m
        .columns()
        .iter()
        .find(|c| c.grand_total && c.measure.id == M(11))
        .unwrap()
        .id;
    assert!(m.set_sort(Some(ColumnSort::new(sum, SortOrder::Ascending))));
    let teams = || {
        m.children_untracked(ROOT)
            .iter()
            .map(|id| m.item_untracked(*id).unwrap().path[0].1.clone().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(teams(), vec!["B".into(), "C".into(), "A".into()]);
    m.set_sort(Some(ColumnSort::new(sum, SortOrder::Descending)));
    assert_eq!(teams(), vec!["A".into(), "B".into(), "C".into()]);
    assert_eq!(reads.get(), before);
    m.set_spec(PivotSpec::new(
        vec![F(1)],
        vec![],
        vec![measures()[0].clone()],
    ))
    .unwrap();
    assert_eq!(m.sort(), None);
    assert!(!m.set_sort(Some(ColumnSort::new(sum, SortOrder::Ascending))));
}
#[test]
fn observed_tuples_and_each_storage_budget_refuse_before_partial_publication() {
    let source = Rc::new(VecModel::from(
        (0..100)
            .map(|i| Row {
                key: i,
                team: format!("T{i}"),
                month: format!("M{i}"),
                value: Some(1),
            })
            .collect::<Vec<_>>(),
    ));
    for dimension in 0..4 {
        let mut limits = PivotLimits::default();
        match dimension {
            0 => limits.groups = 50,
            1 => limits.columns = 50,
            2 => limits.cells = 500,
            3 => limits.work = 399,
            _ => unreachable!(),
        }
        assert!(matches!(
            PivotModel::from_list_with_limits(
                source.clone(),
                fields(),
                |r| r.key,
                extract,
                PivotSpec::new(vec![F(1)], vec![F(2)], vec![measures()[0].clone()]),
                limits
            ),
            Err(PivotError::Limit)
        ));
    }
    let m = PivotModel::from_list(
        source,
        fields(),
        |r| r.key,
        extract,
        PivotSpec::new(vec![F(1)], vec![F(2)], vec![measures()[0].clone()]),
    )
    .unwrap();
    assert_eq!(m.columns().len(), 101);
}

#[test]
fn counts_extrema_and_float_means_keep_typed_missing_semantics() {
    let source = VecModel::from(vec![
        (1u64, Some(1.25), Some("Z".to_owned())),
        (2, Some(2.75), Some("A".to_owned())),
        (3, None, None),
    ]);
    let m = PivotModel::from_list(
        source,
        vec![
            PivotField::new(F(1), "Value", CellKind::Float),
            PivotField::new(F(2), "Text", CellKind::Text),
        ],
        |r| r.0,
        |r, id| {
            if id == F(1) {
                r.1.map(CellValue::Float)
            } else {
                r.2.clone().map(CellValue::Text)
            }
        },
        PivotSpec::new(
            vec![],
            vec![],
            vec![
                PivotMeasure::new(M(1), "Present", Some(F(1)), PivotAggregate::CountValues),
                PivotMeasure::new(M(2), "First", Some(F(2)), PivotAggregate::Minimum),
                PivotMeasure::new(M(3), "Last", Some(F(2)), PivotAggregate::Maximum),
                PivotMeasure::new(M(4), "Sum", Some(F(1)), PivotAggregate::Sum),
                PivotMeasure::new(M(5), "Mean", Some(F(1)), PivotAggregate::Mean),
            ],
        ),
    )
    .unwrap();
    let values = m
        .columns()
        .iter()
        .map(|col| {
            m.item_untracked(ROOT)
                .unwrap()
                .cell(col.id)
                .unwrap()
                .clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        vec![
            PivotCell::Value(2.into()),
            PivotCell::Value("A".into()),
            PivotCell::Value("Z".into()),
            PivotCell::Value(CellValue::Float(4.)),
            PivotCell::Value(CellValue::Float(2.))
        ]
    );
}

#[test]
fn existing_filtered_list_publication_drives_preaggregation_and_original_keys() {
    let source = Rc::new(VecModel::from(vec![
        Row {
            key: 10,
            team: "A".into(),
            month: "M".into(),
            value: Some(10),
        },
        Row {
            key: 20,
            team: "B".into(),
            month: "M".into(),
            value: Some(20),
        },
    ]));
    let filtered =
        FilteredListModel::new(source.clone(), |r: &Row| r.value.is_some_and(|v| v >= 20));
    let m = PivotModel::from_list(
        filtered,
        fields(),
        |r| r.key,
        extract,
        PivotSpec::new(vec![], vec![], measures()),
    )
    .unwrap();
    let column = m.columns()[0].id;
    assert_eq!(m.drill_through(ROOT, column), vec![20]);
    source.update(
        0,
        Row {
            key: 10,
            team: "A".into(),
            month: "M".into(),
            value: Some(30),
        },
    );
    assert_eq!(m.drill_through(ROOT, column), vec![10, 20]);
    source.remove(1);
    assert_eq!(m.drill_through(ROOT, column), vec![10]);
}
