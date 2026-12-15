//! [`LazyEvent<T>`] — the lazily-minted [`Event<T>`] slot every widget's
//! one-shot accessor (`clicked()`, `submitted()`, `removed()`, `dismissed()`,
//! …) is built on. Public so a widget authored OUTSIDE the house catalog
//! (an app-local widget, a third-party crate) follows the same spelling with
//! the same cost model.
//!
//! A widget exposes a transient
//! occurrence as an `openapp_signals::Event<T>` the consumer `subscribe`s to —
//! never as an `on_*(closure)` builder. The house spelling is an **accessor
//! named for the occurrence, in the past tense, returning a cloned `Event`
//! handle**: `button.clicked()`, `field.submitted()`, `chip.removed()`. The
//! widget FIRES the event where it used to invoke the closure.
//!
//! # Why lazy
//!
//! An `Event<T>` owns a backing `Signal<()>` plus a dispatcher effect. Minting
//! one eagerly for every widget instance — most of which nobody listens to —
//! would shift every signal-count / effect-count leak-soak baseline in the
//! test corpus and pay for graph nodes that never fire. The slot mints the
//! event on the FIRST accessor call; a widget nobody asked an event of never
//! creates one, and its fire site is a no-op ([`LazyEvent::fire`] does
//! nothing while the slot is empty). A consumer therefore obtains the event
//! BEFORE handing the widget to the tree (`let ev = btn.clicked();`), which is
//! also the only moment the widget is still in the consumer's hands — the
//! accessor takes `&self`, so it composes with any builder chain.
//!
//! `T: Send` is required only where the event is actually minted (the
//! accessor), never on the field — so a generic widget whose payload is not
//! `Send` still compiles and simply cannot expose that event.
//!
//! # Lifecycle one-shots and the subscriber's scope (W3)
//!
//! A `Subscription` is anchored in an effect owned by the scope current at
//! `subscribe()`; a scope drop disposes its effects. An event that reports a
//! widget's OWN teardown-class occurrence (`FormDialog::cancelled` on a
//! programmatic close, `TabPanel::closed`, …) is fired right before the
//! widget's build scope may be torn down — a `dynamic(visible)`-mounted
//! dialog's rebuild scope dies with the close it reports. Such listeners must
//! be registered under a scope that outlives the widget (`outer.run(|| ..)`),
//! not inside the widget's own build closure. Documented on
//! `FormDialog::cancelled`; the delivery itself is flush-driven as for every
//! event.

use std::cell::OnceCell;

use openapp_signals::Event;

/// A lazily-minted [`Event<T>`] slot (see the module docs).
pub struct LazyEvent<T: 'static> {
    slot: OnceCell<Event<T>>,
}

impl<T: 'static> Default for LazyEvent<T> {
    fn default() -> Self {
        Self {
            slot: OnceCell::new(),
        }
    }
}

impl<T: 'static> LazyEvent<T> {
    /// An empty slot (no event minted yet).
    pub const fn new() -> Self {
        Self {
            slot: OnceCell::new(),
        }
    }

    /// Mint the event on first use and hand back a cloned handle — the body of
    /// every public `xxx() -> Event<T>` accessor.
    pub fn get(&self) -> Event<T>
    where
        T: Send,
    {
        self.slot.get_or_init(Event::new).clone()
    }

    /// Fire `value` to every live subscriber — a no-op while nobody has asked
    /// for the event (the slot is empty), so the widget pays nothing for an
    /// unobserved occurrence.
    pub fn fire(&self, value: T) {
        if let Some(ev) = self.slot.get() {
            ev.fire(value);
        }
    }

    /// Whether the event has been minted (someone called the accessor). Lets a
    /// widget make a dispatch decision — claim a click / right-click / key only
    /// when a listener exists, join the focus ring only when clickable —
    /// without minting the event itself.
    pub fn is_armed(&self) -> bool {
        self.slot.get().is_some()
    }
}
