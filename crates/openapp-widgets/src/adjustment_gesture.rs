//! Absolute adjustment while a runtime-owned primary pointer gesture is held.
use openapp_geo::space::{Committed, Local, Point};
use openapp_platform::MouseButton;
use openapp_signals::{SignalBinding, SignalEdit};
use openapp_widget::{EventCtx, EventResult, UiEvent};
use std::cell::{Cell, RefCell};

pub(crate) struct AdjustmentGesture<T: Copy, V: Clone + PartialEq + 'static = ()> {
    drag_target: Cell<Option<T>>,
    edit: RefCell<Option<SignalEdit<V>>>,
}
impl<T: Copy, V: Clone + PartialEq + 'static> Default for AdjustmentGesture<T, V> {
    fn default() -> Self {
        Self {
            drag_target: Cell::new(None),
            edit: RefCell::new(None),
        }
    }
}
impl<T: Copy, V: Clone + PartialEq + 'static> AdjustmentGesture<T, V> {
    pub(crate) fn target(&self) -> Option<T> {
        self.drag_target.get()
    }
    pub(crate) fn cancel(&self) {
        self.drag_target.set(None);
        let edit = self.edit.borrow_mut().take();
        drop(edit);
    }
    pub(crate) fn write(&self, source: &SignalBinding<V>, value: V) -> bool {
        let binding = self
            .edit
            .borrow()
            .as_ref()
            .map(|edit| edit.binding().clone());
        binding.as_ref().unwrap_or(source).set_if_changed(value)
    }
    pub(crate) fn pointer(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        source: &SignalBinding<V>,
        localize: impl Fn(Point<Committed>) -> Point<Local>,
        mut begin: impl FnMut(Point<Local>) -> Option<T>,
        mut update: impl FnMut(T, Point<Local>),
    ) -> Option<EventResult> {
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let pos = localize(*pos);
                Some(if let Some(target) = begin(pos) {
                    self.cancel();
                    let Some(edit) = source.begin_edit() else {
                        return Some(EventResult::Ignored);
                    };
                    *self.edit.borrow_mut() = Some(edit);
                    ctx.hold_pointer_gesture();
                    self.drag_target.set(Some(target));
                    update(target, pos);
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                })
            }
            UiEvent::MouseMove { pos, .. } => Some(if let Some(target) = self.drag_target.get() {
                update(target, localize(*pos));
                EventResult::Handled
            } else {
                EventResult::Ignored
            }),
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => Some(if self.drag_target.take().is_some() {
                let edit = self.edit.borrow_mut().take();
                if let Some(edit) = edit {
                    edit.commit();
                }
                EventResult::Handled
            } else {
                EventResult::Ignored
            }),
            UiEvent::KeyDown {
                key: openapp_platform::Key::Escape,
                ..
            } if self.target().is_some() => {
                self.cancel();
                Some(EventResult::Handled)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_platform::{input_recipe, Modifiers};
    #[test]
    fn press_writes_once_held_motion_keeps_target_and_release_or_cancel_never_writes() {
        crate::test_worker::on_main(|| {
            let scope = openapp_signals::SignalScope::new();
            let mut stack = openapp_widget::InterceptionStack::new();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
            let drag = AdjustmentGesture::<u8>::default();
            let localizations = Cell::new(0);
            let writes = std::cell::RefCell::new(Vec::new());
            let down = |x| {
                input_recipe::MouseDown {
                    pos: Point::new(x, 10.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            };
            let moved = |x| {
                input_recipe::MouseMove {
                    pos: Point::new(x, 10.0),
                    modifiers: Modifiers::NONE,
                }
                .build()
            };
            let up = input_recipe::MouseUp {
                pos: Point::new(900.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build();
            let binding = SignalBinding::from(openapp_signals::Signal::new(()));
            let mut send = |event: &UiEvent<Committed>| {
                drag.pointer(
                    &mut ctx,
                    event,
                    &binding,
                    |p| {
                        localizations.set(localizations.get() + 1);
                        Point::new(p.x - 100.0, p.y)
                    },
                    |p| {
                        if (0.0..=100.0).contains(&p.x) {
                            Some(if p.x < 50.0 { 1 } else { 2 })
                        } else {
                            None
                        }
                    },
                    |target, p| writes.borrow_mut().push((target, p.x)),
                )
            };
            assert_eq!(send(&down(5.0)), Some(EventResult::Ignored));
            assert_eq!(drag.target(), None);
            assert_eq!(send(&down(120.0)), Some(EventResult::Handled));
            assert_eq!(*writes.borrow(), vec![(1, 20.0)]);
            assert_eq!(send(&moved(180.0)), Some(EventResult::Handled));
            assert_eq!(send(&moved(500.0)), Some(EventResult::Handled));
            assert_eq!(*writes.borrow(), vec![(1, 20.0), (1, 80.0), (1, 400.0)]);
            let before = localizations.get();
            assert_eq!(send(&up), Some(EventResult::Handled));
            assert_eq!(
                localizations.get(),
                before,
                "release does not map coordinates or write"
            );
            assert_eq!(send(&moved(120.0)), Some(EventResult::Ignored));
            assert_eq!(writes.borrow().len(), 3);
            send(&down(180.0));
            assert_eq!(drag.target(), Some(2));
            drag.cancel();
            assert_eq!(send(&up), Some(EventResult::Ignored));
            assert_eq!(send(&moved(120.0)), Some(EventResult::Ignored));
            assert_eq!(writes.borrow().len(), 4);
        });
    }
}
