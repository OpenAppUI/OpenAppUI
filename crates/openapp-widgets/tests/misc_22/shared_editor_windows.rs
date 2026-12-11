//! Model publication must survive independent window lifetimes and flush ordering.
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_text::{BytePos, DocCaret, RichDocModel, SharedRichDocModel, SharedTextModel};
use openapp_widget::Runtime;
use openapp_widgets_testkit::on_main;
use std::num::NonZeroU64;
const SIZE: Size = Size {
    width: 360.0,
    height: 180.0,
};
fn window(n: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(n).unwrap()))
}
fn tick(rt: &mut Runtime) -> usize {
    let mut paint = MockPainter::new();
    rt.tick(&[], SIZE, &mut paint);
    paint.rect_fill_calls().count()
}
macro_rules! windows {
    ($name:ident, $owner:expr, $builder:path, $edit:expr) => {
        mod $name {
            use super::*;
            #[test]
            fn both_windows_repaint_without_input() {
                on_main(|| {
                    let model = $owner;
                    let mut a = window(0x77a1);
                    let mut b = window(0x77a2);
                    let wa = a.scope_run(|| $builder(model.clone()));
                    let wb = b.scope_run(|| $builder(model.clone()));
                    let (ar, _) = a.arena_mut().insert_dyn(Box::new(wa));
                    a.set_root(ar);
                    let (br, _) = b.arena_mut().insert_dyn(Box::new(wb));
                    b.set_root(br);
                    assert!(tick(&mut a) > 0);
                    assert!(tick(&mut b) > 0);
                    assert_eq!(tick(&mut a), 0);
                    assert_eq!(tick(&mut b), 0);
                    ($edit)(&model);
                    // WidgetApp::draw applies pending dirty marks to other windows
                    // before the drawing runtime's single-window drain-and-clear.
                    a.apply_pending_signal_dirty();
                    assert!(tick(&mut b) > 0, "second window renders first");
                    assert!(
                        tick(&mut a) > 0,
                        "first flush must not consume the other view's update"
                    );
                });
            }
            #[test]
            fn original_window_teardown_leaves_surviving_view_live() {
                on_main(|| {
                    let model = $owner;
                    let mut a = window(0x77b1);
                    let mut b = window(0x77b2);
                    let wa = a.scope_run(|| $builder(model.clone()));
                    let wb = b.scope_run(|| $builder(model.clone()));
                    let (ar, _) = a.arena_mut().insert_dyn(Box::new(wa));
                    a.set_root(ar);
                    let (br, _) = b.arena_mut().insert_dyn(Box::new(wb));
                    b.set_root(br);
                    tick(&mut a);
                    tick(&mut b);
                    assert_eq!(tick(&mut b), 0);
                    drop(a);
                    ($edit)(&model);
                    assert!(tick(&mut b) > 0);
                });
            }
        }
    };
}
windows!(
    code,
    SharedTextModel::new(openapp_text::GapBuffer::from("seed")),
    openapp_widgets::code_area_shared,
    |m: &SharedTextModel<openapp_text::GapBuffer>| {
        m.replace(BytePos(0)..BytePos(4), "changed").unwrap();
    }
);
windows!(
    document,
    SharedRichDocModel::new(RichDocModel::new()),
    openapp_widgets::rich_doc_area_shared,
    |m: &SharedRichDocModel| {
        m.borrow_mut().insert_text(DocCaret::start(), "changed");
    }
);
