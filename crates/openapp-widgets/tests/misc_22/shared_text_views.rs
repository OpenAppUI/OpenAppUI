//! Shared ownership behavior across all four ordinary editor surfaces.
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_text::{BytePos, SharedTextModel, TextModel};
use openapp_widgets_testkit::on_main;

macro_rules! shared_views {
    ($module:ident, $constructor:path, $storage:expr) => {
        mod $module {
            use super::*;
            #[test]
            fn external_edits_reach_both_view_observations() {
                on_main(|| {
                    let model = SharedTextModel::new($storage);
                    let a = $constructor(model.clone());
                    let b = $constructor(model.clone());
                    let ah = a.handle();
                    let bh = b.handle();
                    let (_a, _b) = (a.build(), b.build());
                    model.replace(BytePos(0)..BytePos(4), "é🙂").unwrap();
                    assert_eq!(ah.text_signal().peek(), "é🙂");
                    assert_eq!(bh.text_signal().peek(), "é🙂");
                    assert_eq!(ah.length_signal().peek(), 6);
                    assert_eq!(bh.length_signal().peek(), 6);
                });
            }
            #[test]
            fn view_edit_reaches_peer() {
                on_main(|| {
                    let model = SharedTextModel::new($storage);
                    let a = $constructor(model.clone());
                    let b = $constructor(model.clone());
                    let ah = a.handle();
                    let bh = b.handle();
                    let (_a, _b) = (a.build(), b.build());
                    ah.set_text("from one view");
                    assert_eq!(bh.text_signal().peek(), "from one view");
                    bh.replace(0..4, "other").unwrap();
                    assert_eq!(ah.text_signal().peek(), "other one view");
                });
            }
            #[test]
            fn first_view_scope_can_end_before_later_edits() {
                on_main(|| {
                    let model = SharedTextModel::new($storage);
                    let first = SignalScope::new();
                    let a = first.run(|| $constructor(model.clone()).build());
                    let b = $constructor(model.clone());
                    let bh = b.handle();
                    let _b = b.build();
                    drop(a);
                    drop(first);
                    model.replace(BytePos(0)..BytePos(4), "alive").unwrap();
                    SignalRuntime::flush();
                    assert_eq!(bh.text_signal().peek(), "alive");
                });
            }
            #[test]
            fn external_utf8_edit_clamps_each_views_independent_caret() {
                on_main(|| {
                    openapp_text::caret::install_default_text_model_registry_factory();
                    let model = SharedTextModel::new($storage);
                    let a = $constructor(model.clone());
                    let ah = a.handle();
                    let b = $constructor(model.clone());
                    let bh = b.handle();
                    let mut arena = openapp_widget::WidgetArena::new();
                    arena.insert_dyn(Box::new(a.build()));
                    arena.insert_dyn(Box::new(b.build()));
                    let ac = ah.caret().expect("mounted first caret");
                    let bc = bh.caret().expect("mounted second caret");
                    ac.set_position(openapp_text::CaretPos(4));
                    bc.set_position(openapp_text::CaretPos(1));
                    model.replace(BytePos(0)..BytePos(4), "é🙂").unwrap();
                    SignalRuntime::flush();
                    assert_eq!(ac.position_value(), openapp_text::CaretPos(2));
                    assert_eq!(bc.position_value(), openapp_text::CaretPos(1));
                });
            }
            #[test]
            fn shared_composition_publishes_only_committed_text() {
                on_main(|| {
                    let model = SharedTextModel::new($storage);
                    let a = $constructor(model.clone());
                    let ah = a.handle();
                    let b = $constructor(model.clone());
                    let bh = b.handle();
                    let (_a, _b) = (a.build(), b.build());
                    model.borrow_mut().set_composition(0..4, "仮");
                    assert_eq!(ah.text_signal().peek(), "seed");
                    assert_eq!(bh.text_signal().peek(), "seed");
                    model.borrow_mut().commit_composition();
                    assert_eq!(ah.text_signal().peek(), "仮");
                    assert_eq!(bh.text_signal().peek(), "仮");
                });
            }
        }
    };
}

shared_views!(
    field,
    openapp_widgets::text_field_shared,
    openapp_text::GapBuffer::from("seed")
);
shared_views!(
    area,
    openapp_widgets::text_area_shared,
    openapp_text::GapBuffer::from("seed")
);
shared_views!(
    rich_field,
    openapp_widgets::rich_text_field_shared,
    openapp_text::StyledString::with_text("seed", openapp_text::RichStyle::plain())
);
shared_views!(
    rich_area,
    openapp_widgets::rich_text_area_shared,
    openapp_text::StyledString::with_text("seed", openapp_text::RichStyle::plain())
);
