//! Pivot fields are declared once with their reader and named by typed ids;
//! the spec, drill-through and cell reads use those ids, never hand numbers.
//! Ids follow declaration order, so a persisted spec stays valid.
use openapp_model::*;
use std::rc::Rc;
#[derive(Clone)]
struct Sale {
    id: u64,
    region: String,
    month: String,
    amount: Option<i64>,
}
fn sales() -> Rc<VecModel<Sale>> {
    Rc::new(VecModel::from(
        (0..12u64)
            .map(|i| Sale {
                id: i,
                region: if i % 2 == 0 { "North" } else { "South" }.into(),
                month: if i < 6 { "Nov" } else { "Dec" }.into(),
                amount: (i != 3).then_some(10 * i as i64),
            })
            .collect::<Vec<_>>(),
    ))
}

#[test]
fn fields_declared_once_with_their_reader_drive_a_typed_spec() {
    let mut fields = PivotFields::new();
    let region = fields.field("Region", |s: &Sale| s.region.clone());
    let month = fields.field("Month", |s: &Sale| s.month.clone());
    let revenue = fields.field("Revenue", |s: &Sale| s.amount);
    let spec = PivotSpec::grouped(vec![region], vec![month])
        .count("Records")
        .measure("Revenue", PivotAggregate::Sum, revenue);
    let records = spec.measures[0].id;
    let total = spec.measures[1].id;
    let model = PivotModel::from_fields(sales(), fields, |s| s.id, spec).unwrap();

    // The kinds come from the readers' types.
    let kinds: Vec<_> = model.fields().iter().map(|f| (f.id, f.kind)).collect();
    assert_eq!(
        kinds,
        vec![
            (region, CellKind::Text),
            (month, CellKind::Text),
            (revenue, CellKind::Int)
        ]
    );
    let root = model.root_untracked();
    assert_eq!(root, PivotNodeId::GRAND_TOTAL);
    let grand_records = model
        .columns()
        .into_iter()
        .find(|c| c.grand_total && c.measure.id == records)
        .unwrap();
    let grand_total = model
        .columns()
        .into_iter()
        .find(|c| c.grand_total && c.measure.id == total)
        .unwrap();
    let row = model.item_untracked(root).unwrap();
    assert_eq!(
        row.cell(grand_records.id),
        Some(&PivotCell::Value(CellValue::Int(12)))
    );
    assert_eq!(
        row.cell(grand_total.id),
        Some(&PivotCell::Value(CellValue::Int(
            (0..12).filter(|i| *i != 3).map(|i| 10 * i).sum()
        )))
    );
    let north = model
        .children_untracked(root)
        .into_iter()
        .find(|n| model.item_untracked(*n).unwrap().path == vec![(region, Some("North".into()))])
        .unwrap();
    assert_eq!(
        model.drill_through(north, grand_records.id),
        vec![0, 2, 4, 6, 8, 10]
    );
}

#[test]
fn builder_ids_are_the_persisted_spec_numbers_in_declaration_order() {
    let mut fields = PivotFields::<Sale>::new();
    let region = fields.field("Region", |s: &Sale| s.region.clone());
    let month = fields.field("Month", |s: &Sale| s.month.clone());
    let revenue = fields.field("Revenue", |s: &Sale| s.amount);
    assert_eq!(
        [region.get(), month.get(), revenue.get()],
        [1, 2, 3],
        "field ids are 1.. in declaration order"
    );
    let built = PivotSpec::grouped(vec![region], vec![month])
        .count("Records")
        .measure("Revenue", PivotAggregate::Sum, revenue);
    // The same spec spelled with stored numbers, as an app restores it.
    let restored = PivotSpec::new(
        vec![PivotFieldId::new(1)],
        vec![PivotFieldId::new(2)],
        vec![
            PivotMeasure::new(
                PivotMeasureId::new(1),
                "Records",
                None,
                PivotAggregate::CountRows,
            ),
            PivotMeasure::new(
                PivotMeasureId::new(2),
                "Revenue",
                Some(PivotFieldId::new(3)),
                PivotAggregate::Sum,
            ),
        ],
    );
    assert_eq!(built, restored);
}
