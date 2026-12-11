use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_widgets::SheetView;
use std::{cell::Cell, rc::Rc};
#[test]
fn html_only_paste_reaches_application_adapter_but_plain_baseline_stays_inert() {
    crate::common::on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::new());
            let calls = Rc::new(Cell::new(0));
            let seen = calls.clone();
            let anchor = CellAddr::new(2, 3);
            let view =
                SheetView::from_shared_model(model.clone()).paste_content(move |addr, text| {
                    assert_eq!(addr, anchor);
                    assert!(text.is_empty());
                    assert_eq!(
                        openapp_platform::Clipboard::get_html().as_deref(),
                        Some("<table><tr><td>7</td></tr></table>")
                    );
                    seen.set(seen.get() + 1);
                    Some(vec![(addr, "7".into())])
                });
            openapp_platform::Clipboard::set_html("<table><tr><td>7</td></tr></table>").unwrap();
            view.paste_at(anchor);
            assert_eq!(calls.get(), 1);
            assert_eq!(
                model.cell(anchor),
                Some(CellContent::Value(CellValue::Text("7".into())))
            );
            let plain = SheetView::from_shared_model(model.clone());
            plain.paste_at(CellAddr::new(0, 0));
            assert_eq!(model.cell(CellAddr::new(0, 0)), None);
            openapp_platform::Clipboard::set_text("plain").unwrap();
            plain.paste_at(CellAddr::new(0, 0));
            assert_eq!(
                model.cell(CellAddr::new(0, 0)),
                Some(CellContent::Value(CellValue::Text("plain".into())))
            );
        })
    });
}
