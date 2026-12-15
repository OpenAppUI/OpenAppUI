//! [`FanOutSubscriber`] — broadcast one trace stream to several sinks.
//!
//! The trace system installs exactly ONE subscriber in the global slot
//! ([`crate::set_subscriber`]). To observe the same event stream from more than
//! one sink — e.g. the DevTools ring buffer AND a stderr
//! [`crate::PerfTraceSubscriber`], or a ring plus a file logger — compose them
//! with a `FanOutSubscriber` and install that. This is the canonical "tee" for
//! the single-slot design; it keeps the slot a single owner while letting any
//! number of independent observers see the stream.

use crate::{Subscriber, Trace};

/// A [`Subscriber`] that forwards every event to each of its child subscribers,
/// in registration order.
///
/// Each child sees every event exactly once. The forward is a plain `Copy` of
/// the (borrowed) [`Trace`] per child — no allocation, no retention; a child
/// that wants to keep a value still copies it at capture, exactly as on the
/// single-subscriber path.
///
/// Children must be `Send` (the [`crate::set_subscriber`] slot contract); the
/// fan-out is `Send` because its children are. Like every subscriber, its
/// [`Subscriber::on_trace`] runs on the install thread — the children inherit
/// the same thread-affinity guarantee, called synchronously and sequentially.
///
/// ```standalone_crate
/// use openapp_trace::{FanOutSubscriber, set_subscriber};
/// # use openapp_trace::{Subscriber, Trace};
/// # struct Ring; impl Subscriber for Ring { fn on_trace(&mut self, _t: Trace<'_>) {} }
/// # struct Stderr; impl Subscriber for Stderr { fn on_trace(&mut self, _t: Trace<'_>) {} }
/// // Tee the same stream into a ring buffer and a stderr logger.
/// let tee = FanOutSubscriber::new(vec![Box::new(Ring), Box::new(Stderr)]);
/// let _prev = set_subscriber(Box::new(tee));
/// ```
pub struct FanOutSubscriber {
    sinks: Vec<Box<dyn Subscriber + Send>>,
}

impl FanOutSubscriber {
    /// Compose the given sinks into one subscriber. Order is preserved: each
    /// event reaches `sinks[0]`, then `sinks[1]`, and so on.
    #[must_use]
    pub fn new(sinks: Vec<Box<dyn Subscriber + Send>>) -> Self {
        Self { sinks }
    }

    /// Append a sink to the END of the fan-out (it will see events after the
    /// already-registered sinks).
    pub fn push(&mut self, sink: Box<dyn Subscriber + Send>) {
        self.sinks.push(sink);
    }

    /// Number of child sinks.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sinks.len()
    }

    /// `true` when the fan-out has no children (every event is dropped).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sinks.is_empty()
    }
}

impl Subscriber for FanOutSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        // `Trace` is `Copy`, so each child receives an independent copy of the
        // (borrowed) event — no clone of the underlying field data.
        for sink in &mut self.sinks {
            sink.on_trace(trace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::SpanId;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    /// A `Send` counting sink for the fan-out tests.
    struct Counter(Arc<AtomicU64>);
    impl Subscriber for Counter {
        fn on_trace(&mut self, _trace: Trace<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn event() -> Trace<'static> {
        Trace::Event {
            name: "test::event",
            parent: None,
            fields: &[],
            wall_time_ns: 0,
        }
    }

    #[test]
    fn fans_each_event_to_every_child_in_order() {
        let a = Arc::new(AtomicU64::new(0));
        let b = Arc::new(AtomicU64::new(0));
        let mut fan = FanOutSubscriber::new(vec![
            Box::new(Counter(a.clone())),
            Box::new(Counter(b.clone())),
        ]);
        assert_eq!(fan.len(), 2);
        assert!(!fan.is_empty());

        fan.on_trace(event());
        fan.on_trace(Trace::SpanExit {
            id: SpanId::synthetic(1),
            duration_ns: 5,
        });

        // Both children saw BOTH events.
        assert_eq!(a.load(Ordering::Relaxed), 2);
        assert_eq!(b.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn push_appends_a_sink() {
        let c = Arc::new(AtomicU64::new(0));
        let mut fan = FanOutSubscriber::new(Vec::new());
        assert!(fan.is_empty());
        fan.push(Box::new(Counter(c.clone())));
        fan.on_trace(event());
        assert_eq!(c.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn empty_fanout_drops_events_without_panicking() {
        let mut fan = FanOutSubscriber::new(Vec::new());
        fan.on_trace(event()); // no children — a no-op, must not panic
        assert_eq!(fan.len(), 0);
    }
}
