#[test]
fn table_current_columns_and_header_are_derived_not_preparation_copies() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/table_view.rs"),
    )
    .unwrap();
    let ast = syn::parse_file(&source).unwrap();
    let table = ast
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == "TableView" => Some(s),
            _ => None,
        })
        .unwrap();
    assert!(
        !table.fields.iter().any(|f| f
            .ident
            .as_ref()
            .is_some_and(|n| n == "prepared_columns" || n == "prepared_header_height")),
        "current column/header geometry must derive from owner/style/model"
    );
    assert!(
        !table
            .fields
            .iter()
            .any(|f| f.ident.as_ref().is_some_and(|n| n == "prepared_cells")),
        "a table's cells are mounted rows (ItemRows), not a materialized cell-widget cache"
    );
    assert!(
        table
            .fields
            .iter()
            .any(|f| f.ident.as_ref().is_some_and(|n| n == "rows")),
        "a table holds its mounted rows in `rows: ItemRows`"
    );
    assert!(source.contains("GeometryMount::derived("));
    assert!(
        source.contains("model: Rc<M>"),
        "derive shares ownership without requiring Clone on user model"
    );
}
