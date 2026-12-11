//! One UI-thread launch queue; token delivery stays paired with argv per flush.
use crate::single_instance_codec::LaunchFrame;
use openapp_signals::{Event, Signal};
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
use std::rc::Rc;
use std::{
    cell::{Cell, RefCell},
    rc::Weak,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};
pub(crate) struct Pump {
    pub(crate) receiver: RefCell<Option<mpsc::Receiver<LaunchFrame>>>,
    pub(crate) active: RefCell<Option<Arc<AtomicBool>>>,
    pub(crate) argv: Event<Vec<String>>,
    pub(crate) token: Signal<Option<String>>,
    pub(crate) delivered_at: Cell<Option<u64>>,
    activate: Option<fn(&str)>,
}

thread_local! {
    static PUMPS: RefCell<Vec<Weak<Pump>>> = const { RefCell::new(Vec::new()) };
}

/// Deliver queued launches on the owning UI thread. The widget loop calls this
/// after the socket thread wakes it; bare signal runtimes can pump explicitly.
#[cfg_attr(debug_assertions, inline(never))]
pub fn pump_secondary_launches() -> usize {
    // The activation token is retained state paired with argv delivery. Keep one
    // frame per flush so subscriber re-entry cannot overwrite its paired token.
    let Some(epoch) = openapp_signals::SignalRuntime::completed_flush_epoch() else {
        return 0;
    };
    let pumps = PUMPS.with(|p| {
        let mut p = p.borrow_mut();
        p.retain(|entry| entry.strong_count() > 0);
        p.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()
    });
    let mut count = 0;
    for pump in pumps {
        if pump.delivered_at.get() == Some(epoch) {
            continue;
        }
        if pump
            .active
            .borrow()
            .as_ref()
            .is_none_or(|active| active.load(Ordering::Acquire))
        {
            continue;
        }
        let frame = pump
            .receiver
            .borrow()
            .as_ref()
            .and_then(|r| r.try_recv().ok());
        if let Some(frame) = frame {
            pump.delivered_at.set(Some(epoch));
            if let Some(token) = frame.activation_token.as_deref() {
                if let Some(activate) = pump.activate {
                    activate(token);
                }
            }
            pump.token.set(frame.activation_token);
            pump.argv.fire(frame.argv);
            count += 1;
            // A following flush boundary drains the next launch, even if many
            // main-thread posts or widget pumps run in this same loop turn.
            openapp_platform::wake_event_loop();
        }
    }
    count
}

/// Queue capacity shared by every socket and pipe transport.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
pub(crate) const QUEUE_CAPACITY: usize = 64;
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
impl Pump {
    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn new(activate: Option<fn(&str)>) -> Rc<Self> {
        let pump = Rc::new(Self {
            receiver: RefCell::new(None),
            active: RefCell::new(None),
            argv: Event::new(),
            token: Signal::new(None),
            delivered_at: Cell::new(None),
            activate,
        });
        PUMPS.with(|p| p.borrow_mut().push(Rc::downgrade(&pump)));
        pump
    }
}
