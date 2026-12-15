// New child of content_tests::tests; helpers remain the existing native fixture.
use super::*;
fn region_model() -> (RichDocModel, openapp_text::RegionId) {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(setup()));
    model.insert_text(DocCaret::start(), "body remains ordinary native text");
    let mut text = StyledString::with_text("shared native region ", RichStyle::plain());
    text.insert_object(BytePos(text.as_str().len()), Rc::new(17_u64));
    let region = model
        .create_region(vec![
            openapp_text::RegionParagraphContent::default().with_text(text)
        ])
        .unwrap();
    for role in [
        openapp_text::PageRegionRole::Header,
        openapp_text::PageRegionRole::Footer,
    ] {
        model
            .set_page_region(
                role,
                Some(
                    openapp_text::PageRegionBinding::new(region).with_settings(
                        openapp_text::PageRegionSettings::default()
                            .with_edge_distance(3.0)
                            .with_body_gap(3.0),
                    ),
                ),
            )
            .unwrap();
    }
    (model, region)
}
#[test]
fn region_snapshot_keeps_native_pixels_and_callbacks_after_every_source_owner_drops() {
    openapp_widgets_testkit::on_main(|| {
        let (model, _) = region_model();
        let registry = EmbedRendererRegistry::new();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let objects: Rc<dyn DocObjectRenderer> = Rc::new(Object(calls.clone()));
        let (index, pages) = prepare(&model, &registry, Some(objects.as_ref()));
        assert_eq!(pages.pages().len(), 1);
        let snapshot = {
            let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
            Rc::new(
                DocContentSnapshot::from_prepared(
                    &model,
                    &index,
                    &pages,
                    0..1,
                    None,
                    &theme,
                    &registry,
                    Some(objects.clone()),
                )
                .expect("current valid region snapshot"),
            )
        };
        let (before, valid) = render(
            Program::Snapshot(snapshot.clone(), 0, destination()),
            "f1a2-region-detached-before",
        );
        assert!(valid);
        assert!(
            count(&before, [170, 31, 223, 255]) > 100,
            "real region inline object ink reaches native pixels"
        );
        assert!(
            calls.borrow().len() >= 2,
            "one source paints in both page roles through the common callback"
        );
        assert!(calls.borrow().iter().all(|&id| id == 17));
        drop(index);
        drop(pages);
        drop(model);
        drop(registry);
        drop(objects);
        calls.borrow_mut().clear();
        let (after, valid) = render(
            Program::Snapshot(snapshot.clone(), 0, destination()),
            "f1a2-region-detached-after",
        );
        assert!(valid);
        assert_eq!(
            before, after,
            "snapshot owns identical native page and region assets"
        );
        assert!(calls.borrow().len() >= 2);
        assert!(calls.borrow().iter().all(|&id| id == 17));
    });
}
#[test]
fn detached_region_snapshot_returns_the_current_native_error_instead_of_old_valid_pages() {
    let (mut model, region) = region_model();
    let registry = EmbedRendererRegistry::new();
    let objects: Rc<dyn DocObjectRenderer> = Rc::new(Object(Rc::new(RefCell::new(Vec::new()))));
    let (mut index, mut pages) = prepare(&model, &registry, Some(objects.as_ref()));
    let theme = openapp_style::defaults::rich_doc_area(&Theme::light());
    assert!(DocContentSnapshot::from_prepared(
        &model,
        &index,
        &pages,
        0..1,
        None,
        &theme,
        &registry,
        Some(objects.clone())
    )
    .is_ok());
    model
        .set_page_region(
            openapp_text::PageRegionRole::Header,
            Some(
                openapp_text::PageRegionBinding::new(region).with_settings(
                    openapp_text::PageRegionSettings::default()
                        .with_edge_distance(185.0)
                        .with_body_gap(3.0),
                ),
            ),
        )
        .unwrap();
    index.relayout_with_renderers(
        &model,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        model.page_setup().column_width(),
        None,
        Some(objects.as_ref()),
    );
    let error = index
        .prepare_pages(
            &model,
            &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            &mut pages,
            model.page_setup(),
            None,
            Some(objects.as_ref()),
        )
        .unwrap_err();
    assert_eq!(
        error,
        openapp_text::DocPreparationError::Layout(
            openapp_text::PageRegionLayoutError::NoUsableBody { page: 0 }
        )
    );
    let result = DocContentSnapshot::from_prepared(
        &model,
        &index,
        &pages,
        0..1,
        None,
        &theme,
        &registry,
        Some(objects),
    );
    assert!(
        matches!(result,Err(actual) if actual==error),
        "no infallible old snapshot can be relabeled current"
    );
}
