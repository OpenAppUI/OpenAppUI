//! A print preview's handle exists before the preview: made with
//! `PrintPreviewHandle::new()`, given with `.with_handle(&h)`, inert until the
//! preview mounts. Its signal accessors mint nothing per call: unattached they
//! return one cached signal per accessor, attached the preview's own.
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::SignalRuntime;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{PrintPreview, PrintPreviewError, PrintPreviewHandle};
use std::{cell::RefCell, rc::Rc};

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
fn print_preview_handle_signal_accessors_return_one_signal_attached_or_not() {
    openapp_test_worker::on_main(|| {
        let handle = PrintPreviewHandle::new();
        assert_eq!(handle.page_signal().id(), handle.page_signal().id());
        assert_eq!(
            handle.print_job_signal().id(),
            handle.print_job_signal().id()
        );
        assert_eq!(handle.error_signal().id(), handle.error_signal().id());
        assert_eq!(
            handle.page_setup_signal().id(),
            handle.clone().page_setup_signal().id(),
            "clones are the same handle, so the same signal"
        );
        let _h = mount(&handle);
        assert!(handle.is_live(), "the mounted preview attached");
        assert_eq!(handle.page_signal().id(), handle.page_signal().id());
        assert_eq!(
            handle.print_job_signal().id(),
            handle.print_job_signal().id()
        );
        assert_eq!(handle.error_signal().id(), handle.error_signal().id());
        assert_eq!(
            handle.page_setup_signal().id(),
            handle.page_setup_signal().id()
        );
    });
}

#[test]
fn a_print_preview_is_driven_through_a_handle_made_before_it() {
    openapp_test_worker::on_main(|| {
        let handle = PrintPreviewHandle::new();
        let page = handle.page_signal();
        let setup = handle.page_setup_signal();
        let camera = handle.view_handle();
        let exported = Rc::new(RefCell::new(0usize));
        let sink = exported.clone();
        handle
            .exported()
            .listen(move |bytes| *sink.borrow_mut() = bytes.len());
        assert!(!handle.is_live(), "no preview yet");
        assert_eq!(handle.page_count(), 0);
        assert!(!handle.next_page(), "commands refuse");
        assert!(matches!(
            handle.export_pdf(),
            Err(PrintPreviewError::Unavailable)
        ));
        assert!(!camera.is_live());

        let _h = mount(&handle);
        assert!(handle.page_count() > 1, "the document fills several pages");
        assert!(setup.get().is_some(), "an owned document carries its setup");
        assert!(handle.next_page());
        SignalRuntime::flush();
        assert_eq!(
            page.get(),
            1,
            "the signal taken before mount follows the preview"
        );
        assert!(camera.is_live(), "the preview's camera is the handle's");
        handle.export_pdf().expect("export");
        SignalRuntime::flush();
        assert!(
            *exported.borrow() > 0,
            "an event subscribed before mount fires"
        );
    });
}
