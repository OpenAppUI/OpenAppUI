use crate::common;
use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::SparseGridModel;
use openapp_platform::{Key, Modifiers};
use openapp_widgets::{SheetDirection, SheetView};
use std::{cell::RefCell, rc::Rc};
#[test]
fn mounted_sheet_navigation_chords_leave_selection_and_plain_pages_unchanged() {
    common::on_main(|| {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let observed = calls.clone();
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let w = SheetView::new(SparseGridModel::new())
                    .auto_focus(true)
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.))
                    .sheet_navigation_enabled(true);
                w.sheet_navigation()
                    .listen(move |d| observed.borrow_mut().push(*d));
                *sink.borrow_mut() = Some(w.selection_signal().clone());
                w
            },
        );
        let selection = slot.borrow_mut().take().unwrap();
        let before = selection.get();
        let ctrl = Modifiers::default().with_ctrl(true);
        h.chord(ctrl, Key::PageDown);
        h.tick();
        h.chord(ctrl, Key::PageUp);
        h.tick();
        assert_eq!(
            *calls.borrow(),
            vec![SheetDirection::Next, SheetDirection::Previous]
        );
        assert_eq!(selection.get(), before);
        h.chord(
            Modifiers::default().with_ctrl(true).with_shift(true),
            Key::PageDown,
        );
        h.tick();
        assert_eq!(calls.borrow().len(), 2);
        assert_eq!(selection.get(), before);
        h.press_key(Key::PageDown);
        h.tick();
        assert!(selection.get().active().row > 0);
        if cfg!(target_os = "macos") {
            let before = selection.get();
            let alt = Modifiers::default().with_alt(true);
            h.chord(alt, Key::ArrowRight);
            h.tick();
            h.chord(alt, Key::ArrowLeft);
            h.tick();
            assert_eq!(
                &calls.borrow()[2..],
                &[SheetDirection::Next, SheetDirection::Previous]
            );
            assert_eq!(selection.get(), before);
        }
    });
}
#[test]
fn live_cell_editor_owns_navigation_keys_until_it_closes() {
    common::on_main(|| {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let observed = calls.clone();
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let w = SheetView::new(SparseGridModel::new())
                    .auto_focus(true)
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.))
                    .sheet_navigation_enabled(true);
                w.sheet_navigation()
                    .listen(move |d| observed.borrow_mut().push(*d));
                *sink.borrow_mut() = Some(w.edit_session());
                w
            },
        );
        let edit = slot.borrow_mut().take().unwrap();
        h.type_str("alpha beta");
        h.tick();
        assert!(edit.is_editing());
        let ctrl = Modifiers::default().with_ctrl(true);
        h.chord(ctrl, Key::PageDown);
        h.tick();
        h.chord(Modifiers::default().with_alt(true), Key::ArrowLeft);
        h.tick();
        assert!(calls.borrow().is_empty());
        assert!(edit.is_editing());
        assert_eq!(edit.text(), "alpha beta");
        h.press_key(Key::Escape);
        h.tick();
        assert!(!edit.is_editing());
        h.chord(ctrl, Key::PageDown);
        h.tick();
        assert_eq!(*calls.borrow(), vec![SheetDirection::Next]);
    });
}
