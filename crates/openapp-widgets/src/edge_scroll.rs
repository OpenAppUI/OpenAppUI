//! The shared scroll rate policy lives beside the runtime viewport engine.
pub(crate) use openapp_widget::edge_scroll::*;

/// One runtime interval lifecycle, shared by scene panning and collection scroll.
pub(crate) struct EdgeScrollTicker {
    step: std::rc::Rc<dyn Fn() -> bool>,
    timer: std::cell::RefCell<Option<openapp_widget::IntervalHandle>>,
}
impl EdgeScrollTicker {
    pub(crate) fn new(step: impl Fn() -> bool + 'static) -> std::rc::Rc<Self> {
        std::rc::Rc::new(Self {
            step: std::rc::Rc::new(step),
            timer: Default::default(),
        })
    }
    pub fn start(self: &std::rc::Rc<Self>) {
        if let Some(timer) = self.timer.borrow().as_ref() {
            timer.set_period(Some(AUTOSCROLL_PERIOD));
            return;
        }
        let weak = std::rc::Rc::downgrade(self);
        *self.timer.borrow_mut() = Some(openapp_widget::interval(AUTOSCROLL_PERIOD, move || {
            if let Some(driver) = weak.upgrade() {
                if !(driver.step)() {
                    driver.stop();
                }
            }
        }));
    }
    pub fn stop(&self) {
        if let Some(timer) = self.timer.borrow().as_ref() {
            timer.set_period(None);
        }
    }
}
