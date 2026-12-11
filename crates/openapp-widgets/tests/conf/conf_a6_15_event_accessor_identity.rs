//! ===========================================================================
//! **A6-15 (owner ruling #1) — the one-shot accessor contract.**
//! ===========================================================================
//!
//! Every widget one-shot is exposed as a past-tense accessor returning an
//! [`Event<T>`] handle — `button.clicked()`, `field.submitted()`,
//! `chip.removed()`, … — backed by the crate-private lazily-minted slot
//! (`lazy_event.rs`). This pins the two properties a consumer silently relies
//! on and that a naive implementation (`fn clicked(&self) -> Event<T> {
//! Event::new() }`) would break without any compile error:
//!
//! 1. **Identity** — every call returns a handle to the SAME event
//!    (`Event::id` equal; `Event::clone` shares the backing cell), so a
//!    subscription made through one handle is visible through another.
//! 2. **Subscription survival** — a `Subscription` made through handle #1
//!    keeps delivering after handle #2 (and #1 itself) is dropped: the widget
//!    owns the event, the handles are views.
//!
//! Plus the dispatch-gate half of the contract on the widget side: a widget
//! nobody asked an event of is a no-op at the fire site (no listener, no
//! delivery), while an armed one delivers exactly once per occurrence.

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::Key;
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::ClickEvent;
use openapp_widgets::{button, text_field, KeyClaim};

#[test]
fn accessor_returns_the_same_event_on_every_call() {
    on_main(|| {
        let b = button("Go");
        let e1 = b.clicked();
        let e2 = b.clicked();
        assert_eq!(
            e1.id(),
            e2.id(),
            "two `clicked()` calls must hand back the SAME event (shared backing cell)"
        );
        let _sub = e1.subscribe(|_| {});
        assert_eq!(
            e2.subscriber_count(),
            1,
            "a subscription made through handle #1 is visible through handle #2"
        );
    });
}

#[test]
fn subscription_survives_dropping_every_accessor_handle() {
    on_main(|| {
        let b = button("Go");
        let hits = Rc::new(Cell::new(0u32));
        let h = Rc::clone(&hits);
        let sub = {
            let e1 = b.clicked();
            let e2 = b.clicked();
            let sub = e1.subscribe(move |_| h.set(h.get() + 1));
            drop(e2);
            drop(e1);
            sub
        };
        // Fire through a FRESH handle after every earlier handle is gone.
        b.clicked().fire(ClickEvent::default());
        SignalRuntime::flush();
        assert_eq!(
            hits.get(),
            1,
            "the subscription lives on the widget-owned event, not on the handle it \
             was made through"
        );
        drop(sub);
        b.clicked().fire(ClickEvent::default());
        SignalRuntime::flush();
        assert_eq!(hits.get(), 1, "dropping the Subscription unsubscribes");
    });
}

#[test]
fn every_one_shot_accessor_family_shares_the_identity_property() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        assert_eq!(tf.submitted().id(), tf.submitted().id());
        assert_eq!(tf.blurred().id(), tf.blurred().id());
        assert_ne!(
            tf.submitted().id(),
            tf.blurred().id(),
            "distinct occurrences are distinct events"
        );
        let handle = tf.handle();
        assert_eq!(
            tf.submitted().id(),
            handle.submitted().id(),
            "builder and handle expose the SAME submitted event"
        );
        let c = openapp_widgets::container().keys(KeyClaim::Only(vec![Key::Escape]));
        assert_eq!(c.key_pressed().id(), c.key_pressed().id());
    });
}
