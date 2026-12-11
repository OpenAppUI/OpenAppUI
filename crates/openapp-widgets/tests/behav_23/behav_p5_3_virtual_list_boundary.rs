//! VirtualList subscribes through tracked model reads, receives synchronous invalidation and retires its dependencies on teardown.

#![forbid(unsafe_code)]

use std::cell::RefCell;

use openapp_model::{ListChange, ListModel, Notifier};
use openapp_signals::SignalRuntime;
use openapp_widgets::virtual_list;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A test-local `ListModel` whose change channel is the public
// `openapp_model::ListSubstrate` (the same `Notifier<ListChange>` registry a
// real `VecModel` owns) — so the witness can read `listener_count()` on the
// SAME registry the VirtualList subscribes to, and drive a real mutation that
// notifies synchronously. This is the exact wiring a real list model performs
// (`ListSubstrate` rustdoc: "the EXACT wiring a real list model performs").
#[derive(Clone)]
struct SpyVecModel {
    items: std::rc::Rc<RefCell<Vec<u32>>>,
    notifier: Notifier<ListChange>,
}
impl SpyVecModel {
    fn new(initial: Vec<u32>) -> Self {
        Self {
            items: std::rc::Rc::new(RefCell::new(initial)),
            notifier: Notifier::<ListChange>::new(),
        }
    }
    /// Append + notify synchronously (mirrors `VecModel::push`): emits
    /// `Inserted { start: old_len, len: 1 }` INSIDE the call.
    fn push(&self, value: u32) {
        let start = self.items.borrow().len();
        self.items.borrow_mut().push(value);
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }
    fn listener_count(&self) -> usize {
        self.notifier.listener_count()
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

// A trivial leaf row widget (paints nothing — the boundary witness is about
// the subscription edges, not the ink).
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

#[test]
fn virtual_list_uses_model_read_dependencies_and_retires_them_on_drop() {
    on_main(|| {
        let model = SpyVecModel::new(vec![10, 20, 30, 40, 50]);
        let owner = openapp_platform::WindowId::MAIN;
        let mut runtime = openapp_widget::Runtime::new(owner);
        let list = runtime.scope_run(|| virtual_list(model.clone(), |_: &u32, _| PlainRow));
        let (id, _) = runtime.insert_dyn_scoped(Box::new(list));
        runtime.set_root(id);
        runtime.layout(openapp_geo::Size {
            width: 200.0,
            height: 200.0,
        });
        runtime.prepare_geometry();
        assert_eq!(
            model.listener_count(),
            0,
            "no model listener is needed by the view"
        );
        assert!(SignalRuntime::widget_subscription_count_for(Some(owner.raw().get()), id) > 0);
        let before = SignalRuntime::widget_invalidation_revision(Some(owner.raw().get()), id);
        model.push(60);
        assert!(
            SignalRuntime::widget_invalidation_revision(Some(owner.raw().get()), id) > before,
            "model mutation invalidates the subscribed window synchronously"
        );
        runtime.prepare_geometry();
        drop(runtime);
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(owner.raw().get()), id),
            0
        );
        assert_eq!(model.listener_count(), 0);
    });
}
