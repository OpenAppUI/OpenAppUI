//! Physical export stays independent of actual live reading/view/device scale.
use super::*;
#[test]
fn f2c_pdf_physical_style_ignores_live_reading_zoom_and_device_scale() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::WindowId;
        use openapp_style::AccessibilityPreferences;
        use openapp_widget::{Styled as _, WidgetApp};
        struct Restore(AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(AccessibilityPreferences::signal().get());
        let mut defaults = AccessibilityPreferences::default();
        defaults.text_scale = 1.0;
        AccessibilityPreferences::set_system_for_test(defaults);
        let mut source = RichDocModel::new();
        assert!(source.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(300.0)
                .with_page_height(190.0)
                .with_margin_top(25.0)
                .with_margin_bottom(25.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        source.push_paragraph("Physical twelve point text", RichStyle::plain());
        let physical = style(LayoutDirection::Ltr);
        let registry = EmbedRendererRegistry::new();
        let baseline =
            RichDocPdfSnapshot::prepare(&source, physical.clone(), &registry, None).unwrap();
        defaults.text_scale = 2.0;
        AccessibilityPreferences::set_system_for_test(defaults);
        openapp_text::install_default_text_model_registry_factory();
        let model = openapp_text::SharedRichDocModel::new(source);
        let area = crate::rich_doc_area_shared(model.clone())
            .font_size(12.0)
            .paged(true)
            .page_zoom(1.75);
        let handle = area.handle();
        handle.set_spellcheck(false);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 450.0,
        })
        .scale_factor(2.0)
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(Theme::light())),
        );
        h.tick_until_idle();
        assert_eq!(h.snapshot().scale_factor(), 2.0);
        assert_eq!(
            handle.page_rect(0).unwrap().size.width,
            525.0,
            "the actual editor applies its 1.75 view zoom"
        );
        {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(handle.widget_id().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<crate::RichDocArea>()
                .unwrap();
            assert_eq!(
                area.query_core().text_style().font_size,
                24.0,
                "the actual live reader applies 2x accessible text"
            );
        }
        let exported =
            RichDocPdfSnapshot::prepare(&model.borrow_untracked(), physical, &registry, None)
                .unwrap();
        assert_eq!(baseline.page_size(), exported.page_size());
        assert_eq!(format!("{:?}",baseline.pages()[0].slices),format!("{:?}",exported.pages()[0].slices),
            "physical native page fragments remain independent of actual live view/reading/device scale");
        drop(h);
        drop(handle);
        drop(model);
        let metadata = PdfMetadata::default()
            .with_title("Physical scale independence")
            .with_language("en");
        for (label, snapshot) in [("baseline", baseline), ("scaled-live", exported)] {
            output(
                &format!("f2c-physical-{label}.pdf"),
                &snapshot
                    .to_bytes(
                        &metadata,
                        PdfOptions::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap(),
            );
        }
    });
}
