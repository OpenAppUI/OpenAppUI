//! Model publication refreshes prepared VirtualList rows after insertion and reset without forcing paint.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_model::{ListChange, ListModel, Notifier};
use openapp_widgets::virtual_list;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// Test-local `ListModel` over the public `ListSubstrate` change channel (the
// same wiring `VecModel` performs). Exposes `push`/`clear` that notify
// synchronously, so the witness can drive a real `ListChange` through the
// VirtualList's subscription.
#[derive(Clone)]
struct SpyVecModel {
    items: Rc<RefCell<Vec<u32>>>,
    notifier: Notifier<ListChange>,
}
impl SpyVecModel {
    fn new(initial: Vec<u32>) -> Self {
        Self {
            items: Rc::new(RefCell::new(initial)),
            notifier: Notifier::<ListChange>::new(),
        }
    }
    fn push(&self, value: u32) {
        let start = self.items.borrow().len();
        self.items.borrow_mut().push(value);
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }
    fn clear(&self) {
        let old = self.items.borrow().len();
        self.items.borrow_mut().clear();
        if old > 0 {
            self.notifier
                .notify(&openapp_model::ListChange::Removed { start: 0, len: old });
        }
    }
}
impl ListModel for SpyVecModel {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.items.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.items.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for SpyVecModel {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

// Leaf row widget.
struct PlainRow;
impl openapp_widget::Renderable for PlainRow {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

const ROW_H: f32 = 20.0;

// A tall-enough viewport that ALL of the small model's rows are inside the
// visible window — so the painted-row count == model.len().
fn bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: 100.0 * ROW_H,
        },
    }
}

#[test]
fn virtual_list_refreshes_prepared_content_from_model_publication() {
    on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let model = SpyVecModel::new(vec![1, 2, 3, 4, 5]);
        let built = Rc::new(RefCell::new(Vec::new()));
        let sink = built.clone();
        let list = runtime.scope_run(|| {
            virtual_list(model.clone(), move |value: &u32, _| {
                sink.borrow_mut().push(*value);
                PlainRow
            })
        });
        let (id, _) = runtime.insert_dyn_scoped(Box::new(list));
        runtime.set_root(id);
        runtime.layout(bounds().size);
        runtime.prepare_geometry();
        assert!(built.borrow().ends_with(&[1, 2, 3, 4, 5]));
        built.borrow_mut().clear();
        model.push(6);
        // Card `w6-05b2-i` re-point. A row is a MOUNTED node now,
        // minted by the layout's row commit, so the frame's dirt is applied and
        // its layout runs first.
        openapp_signals::SignalRuntime::flush();
        runtime.drain_pending_signal_dirty();
        runtime.layout(bounds().size);
        runtime.prepare_geometry();
        assert!(
            built.borrow().ends_with(&[1, 2, 3, 4, 5, 6]),
            "the prepared row window incorporates insertion without forced paint"
        );
        built.borrow_mut().clear();
        model.clear();
        model.push(100);
        model.push(101);
        model.push(102);
        openapp_signals::SignalRuntime::flush();
        runtime.drain_pending_signal_dirty();
        runtime.layout(bounds().size);
        runtime.prepare_geometry();
        assert!(
            built.borrow().ends_with(&[100, 101, 102]),
            "reset retires old rows and prepares the new model contents"
        );
        assert!(
            built.borrow().iter().all(|value| *value >= 100),
            "no stale rows rebuilt"
        );
    });
}
