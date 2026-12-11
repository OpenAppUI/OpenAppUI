use syn::spanned::Spanned;

#[test]
fn editor_paint_cannot_publish_or_prepare_geometry() {
    for source in [
        include_str!("../../src/text_field.rs"),
        include_str!("../../src/text_area.rs"),
        include_str!("../../src/rich_text_field.rs"),
        include_str!("../../src/rich_text_area.rs"),
    ] {
        let file = syn::parse_file(source).expect("valid editor source");
        let paint = file
            .items
            .iter()
            .find_map(|item| {
                let syn::Item::Impl(item) = item else {
                    return None;
                };
                let (_, path, _) = item.trait_.as_ref()?;
                if path.segments.last()?.ident != "Renderable" {
                    return None;
                }
                item.items.iter().find_map(|member| match member {
                    syn::ImplItem::Fn(method) if method.sig.ident == "paint" => Some(&method.block),
                    _ => None,
                })
            })
            .expect("actual Renderable body");
        let offset = |line: usize, column: usize| {
            source
                .split_inclusive('\n')
                .take(line - 1)
                .map(str::len)
                .sum::<usize>()
                + column
        };
        let span = paint.span();
        let body: String = source[offset(span.start().line, span.start().column)
            ..offset(span.end().line, span.end().column)]
            .split_whitespace()
            .collect();
        assert!(!body.contains("self.prepare_text_geometry(&gctx,bounds)"));
        assert!(!body.contains("viewport:bounds"));
        assert!(body.contains(".expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)"));
    }
}
