//! A failed `pdf_bytes` is shown in the preview like a failed export, and a
//! cleared preview keeps the application's reason over "unavailable".
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::SignalRuntime;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    EmbedRendererRegistry, PrintPreview, PrintPreviewError, PrintPreviewHandle, RichDocPdfSnapshot,
    RichDocPdfStyle,
};
use std::rc::Rc;

fn document() -> openapp_text::RichDocModel {
    let mut doc = openapp_text::RichDocModel::new();
    for line in 0..120 {
        doc.push_paragraph(&format!("Line {line}"), openapp_text::RichStyle::default());
    }
    doc
}
fn mount(handle: &PrintPreviewHandle) -> HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    let handle = handle.clone();
    let app = WidgetApp::new_once(move || {
        let preview = PrintPreview::for_document(
            &document(),
            Rc::new(openapp_platform_services::NoopPrintService),
        )
        .expect("sample pages")
        .with_handle(&handle);
        WidgetApp::root(preview.fill())
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 1000.0,
        height: 800.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    SignalRuntime::flush();
    h
}
#[test]
fn a_failed_pdf_bytes_is_shown_like_a_failed_export() {
    openapp_test_worker::on_main(|| {
        let handle = PrintPreviewHandle::new();
        let _h = mount(&handle);
        // Encoding itself needs the `pdf` feature: either way the outcome is
        // what the preview shows.
        match handle.pdf_bytes() {
            Ok(bytes) => {
                assert!(!bytes.is_empty());
                assert!(handle.error_signal().peek().is_none());
            }
            Err(error) => {
                assert!(matches!(error, PrintPreviewError::Document(_)));
                assert!(
                    matches!(
                        handle.error_signal().peek(),
                        Some(PrintPreviewError::Document(_))
                    ),
                    "an encoding failure is published"
                );
            }
        }

        // No pages: the refusal is published, as export_pdf's is.
        let empty = RichDocPdfSnapshot::prepare_range(
            &document(),
            RichDocPdfStyle::from_theme(openapp_style::Theme::light()),
            &EmbedRendererRegistry::default(),
            None,
            0..0,
        )
        .expect("an empty page range");
        handle.set_snapshot(empty).expect("replace");
        SignalRuntime::flush();
        assert!(handle.error_signal().peek().is_none());
        assert!(matches!(
            handle.pdf_bytes(),
            Err(PrintPreviewError::Unavailable)
        ));
        SignalRuntime::flush();
        assert!(
            matches!(
                handle.error_signal().peek(),
                Some(PrintPreviewError::Unavailable)
            ),
            "the refusal is published: {:?}",
            handle.error_signal().peek()
        );

        // A cleared preview keeps the application's reason over "unavailable".
        handle.clear("The source document closed").expect("clear");
        SignalRuntime::flush();
        for refused in [handle.pdf_bytes().map(drop), handle.export_pdf()] {
            assert!(matches!(refused, Err(PrintPreviewError::Unavailable)));
            SignalRuntime::flush();
            assert!(
                matches!(
                    handle.error_signal().peek(),
                    Some(PrintPreviewError::Cleared(reason)) if reason == "The source document closed"
                ),
                "the reason stays: {:?}",
                handle.error_signal().peek()
            );
        }
    });
}
