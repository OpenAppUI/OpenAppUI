//! Local typed fixture observer. The fixture retains guards and receives data, never a row callback constructor.
use openapp_platform_services::ActionId;
use openapp_signals::{Event, EventSubscription};
use std::{cell::RefCell, rc::Rc};
#[derive(Default)]
pub struct MenuRecorder {
    ids: RefCell<Vec<ActionId>>,
    subscriptions: RefCell<Vec<EventSubscription>>,
}
impl MenuRecorder {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }
    pub fn get(&self) -> u32 {
        self.ids.borrow().len() as u32
    }
    pub fn ids(&self) -> Vec<ActionId> {
        self.ids.borrow().clone()
    }
    pub fn event(self: &Rc<Self>) -> Event<ActionId> {
        let event = Event::new();
        let owner = Rc::downgrade(self);
        let subscription = event.subscribe(move |id: &ActionId| {
            if let Some(owner) = owner.upgrade() {
                owner.ids.borrow_mut().push(id.clone());
            }
        });
        self.subscriptions.borrow_mut().push(subscription);
        event
    }
}
