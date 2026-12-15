//! Real mounted owner and recipient route for filesystem picker fixtures.
#![allow(dead_code)]
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_platform_services::FsEvent;
use openapp_signals::Signal;
use openapp_widget::{EventResult, Runtime, Sizable as _};
use openapp_widgets::{InlineFilePicker, SelectionStatus};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub struct MountedFilePicker {
    runtime: RefCell<Runtime>,
    id: WidgetId,
    viewport: Size,
}
impl MountedFilePicker {
    pub fn new(picker: InlineFilePicker, viewport: Size) -> Self {
        static NEXT_WINDOW: AtomicU64 = AtomicU64::new(0x640100);
        let window = WindowId::from_raw(
            std::num::NonZeroU64::new(NEXT_WINDOW.fetch_add(1, Ordering::Relaxed)).unwrap(),
        );
        // Expansion is construction-time configuration; after mounting the
        // actual Tree owns its expanded state and receives native input.
        picker.expand_root();
        let picker = picker.width(viewport.width).height(viewport.height);
        let mut runtime = Runtime::new(window);
        let (id, _) = runtime.arena_mut().insert(Box::new(picker));
        runtime.set_root(id);
        runtime.layout(viewport);
        Self {
            runtime: RefCell::new(runtime),
            id,
            viewport,
        }
    }
    fn with<R>(&self, read: impl FnOnce(&InlineFilePicker) -> R) -> R {
        let runtime = self.runtime.borrow();
        let arena = runtime.arena();
        let picker = (arena.get(self.id).expect("live mounted picker") as &dyn std::any::Any)
            .downcast_ref::<InlineFilePicker>()
            .expect("actual picker owner");
        read(picker)
    }
    pub fn paint(&self) -> MockPainter {
        let mut runtime = self.runtime.borrow_mut();
        runtime.layout(self.viewport);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter);
        painter
    }
    pub fn dispatch(&self, event: &UiEvent) -> EventResult {
        let mut runtime = self.runtime.borrow_mut();
        let result = runtime.dispatch_event(event);
        // One ordinary frame settles signal notifications; never inject an
        // extra input to run an ancestor selection bridge accidentally.
        runtime.tick(&[], self.viewport, &mut MockPainter::new());
        result
    }
    /// End this runtime's ownership before exercising a consuming builder on
    /// the SAME instance. Child removal invokes the real forget_child hook.
    pub fn into_picker(self) -> InlineFilePicker {
        let mut runtime = self.runtime.into_inner();
        let mut children = Vec::new();
        {
            let arena = runtime.arena();
            arena
                .get(self.id)
                .expect("mounted picker")
                .children(&mut children);
        }
        let widget = {
            let mut arena = runtime.arena_mut();
            for child in &children {
                drop(arena.remove(*child).expect("actual child must be removed"));
                assert!(
                    arena.get(*child).is_none(),
                    "child must no longer be mounted"
                );
            }
            let mut remaining = Vec::new();
            arena
                .get(self.id)
                .expect("picker remains until extraction")
                .children(&mut remaining);
            assert!(
                remaining.is_empty(),
                "canonical removal must clear the child slot"
            );
            let widget = arena
                .remove(self.id)
                .expect("actual picker must be removed");
            assert!(
                arena.get(self.id).is_none(),
                "wrapper must no longer be mounted"
            );
            widget
        };
        drop(runtime);
        let any: Box<dyn std::any::Any> = widget;
        *any.downcast::<InlineFilePicker>()
            .unwrap_or_else(|_| panic!("actual picker owner"))
    }
    pub fn file_system_calls_for_test(&self) -> Vec<PathBuf> {
        self.with(InlineFilePicker::file_system_calls_for_test)
    }
    pub fn selected_signal(&self) -> Signal<PathBuf> {
        self.with(InlineFilePicker::selected_signal)
    }
    pub fn selection_status_signal(&self) -> Signal<SelectionStatus> {
        self.with(InlineFilePicker::selection_status_signal)
    }
    pub fn trigger_watch_event_for_test(&self, event: FsEvent) -> bool {
        self.with(|picker| picker.trigger_watch_event_for_test(event))
    }
    pub fn node_ptr_for_test(&self, path: &Path) -> Option<usize> {
        self.with(|picker| picker.node_ptr_for_test(path))
    }
    pub fn leaked_node_count_for_test(&self) -> usize {
        self.with(InlineFilePicker::leaked_node_count_for_test)
    }
    pub fn nodes_len_for_test(&self) -> usize {
        self.with(InlineFilePicker::nodes_len_for_test)
    }
    pub fn children_cache_contains_for_test(&self, path: &Path) -> bool {
        self.with(|picker| picker.children_cache_contains_for_test(path))
    }
}
