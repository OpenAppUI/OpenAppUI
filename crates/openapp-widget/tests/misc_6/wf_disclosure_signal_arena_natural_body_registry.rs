//! Unit 1/4 of the DisclosureGroup natural-body-height de-dunder campaign —
//! the arena-level registry contract.
//!
//! ════════════════════════════════════════════════════════════════════
//! What this witness pins
//! ════════════════════════════════════════════════════════════════════
//!
//! The additive `WidgetArena` natural-body-height `Signal<f32>` registry
//! (`register_natural_body_height` / `natural_body_height_signal` +
//! auto-unregister-on-`remove`), mirroring the RS-6 `size_reporter_registry`.
//! This is deliberately INDEPENDENT of any DisclosureGroup wiring (units 2–4)
//! so it pins the registry seam alone and cannot false-green off a coincident
//! DisclosureGroup change:
//!
//! - **Round-trip + clone-shares-state.** After
//!   `register_natural_body_height(id, sig)`, `natural_body_height_signal(id)`
//!   returns `Some`, and the returned handle is the SAME underlying signal —
//!   a `.set()` on the registry-returned clone is visible via a second,
//!   independently-fetched `get()`. This is the load-bearing property the
//!   runtime's commit walk relies on: it fetches a clone from the registry and
//!   `.set()`s it, and the group's `root_effect` (which holds another clone
//!   from register-time) must observe that write. If the registry stored/returned
//!   a value COPY or a fresh signal, the runtime's publish would never reach the
//!   effect → an initially-expanded group would freeze at 0 height (the P4.15.15
//!   scar documented at disclosure_group.rs ~882-899).
//!
//! - **Unregistered id ⇒ `None`.** A `WidgetId` that was never registered (and
//!   is not even a live arena slot) returns `None` — the runtime uses exactly
//!   this to decide whether a committed node is a body-reporting group.
//!
//! - **Auto-unregister sweep on `remove` (THE load-bearing half).** After a
//!   real widget is inserted, its natural-body-height signal registered, and the
//!   widget `remove`d, `natural_body_height_signal(id)` returns `None` — the sweep
//!   in `WidgetArena::remove` dropped the entry atomically with the slot. A
//!   leaked entry would be an unbounded per-insert/remove-churn leak (and would
//!   keep a stale `Signal<f32>` — and transitively the group's `root_effect`
//!   holder — alive past teardown).
//!
//! ════════════════════════════════════════════════════════════════════
//! Band-aid-immunity / AP#18 revert-replay
//! ════════════════════════════════════════════════════════════════════
//!
//! - Delete the `.insert(node, signal)` body of `register_natural_body_height`
//!   (or store a `.get_untracked()` snapshot instead of the handle) → the
//!   round-trip arm goes RED (either `None`, or the clone-shared `.set()` is
//!   invisible).
//! - Delete the `self.natural_body_height_registry.borrow_mut().remove(&id)`
//!   line in `WidgetArena::remove` → the sweep arm goes RED (getter still
//!   returns `Some` after remove).
//! - Both arms are behavioral, not source-presence: they call the real API and
//!   observe real state, so a rename that keeps behavior stays green and a
//!   behavior break (the only thing that matters here) flips red.
//!
//! ════════════════════════════════════════════════════════════════════
//! Thread-affinity
//! ════════════════════════════════════════════════════════════════════
//!
//! `Signal<f32>::new`/`get`/`set` are thread-affine (`assert_main_thread`,
//! `task_7cb0d392`); every test body funnels through the `on_main`
//! singleton-worker serializer inside a `SignalScope` (precedent:
//! `seam_container_size_signal.rs`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

// ── on_main singleton-worker serializer (thread-affine signals) ───────

use openapp_test_worker::on_main;

// ── Minimal widget stub (real slot for the remove-sweep arm) ──────────

struct Stub;
impl Renderable for Stub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Stub {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // Interactive folded into Widget (CARD F1); `style` was removed from the
    // trait. handle/cursor_icon/is_focusable now use the Widget defaults.
    fn type_name(&self) -> &'static str {
        "Stub"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// **Round-trip + clone-shares-state + unregistered-id ⇒ `None`.**
///
/// Registers a `Signal<f32>` for a live-slot `WidgetId`, then proves the
/// registry hands back the SAME underlying signal (a `.set()` on the
/// registry-returned clone is visible via a second, independently-fetched
/// `get()`), and that an unregistered id returns `None`.
#[test]
fn register_then_get_returns_clone_shared_signal_and_none_for_unregistered() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut arena = WidgetArena::new();

            // A live slot to key on (register/getter take a WidgetId; using a
            // real minted id keeps this faithful to production, where the id is
            // the group's canonical id).
            let (id, _handle) = arena.insert(Box::new(Stub));

            // Before registration: no entry for this id.
            assert!(
                arena.natural_body_height_signal(id).is_none(),
                "an id with no registered natural-body-height signal must return None"
            );

            // Register the group's natural-body-height signal. This is the
            // SAME handle the group's root_effect would subscribe to.
            let signal: Signal<f32> = Signal::new(0.0);
            arena.register_natural_body_height(id, signal.clone());

            // Getter returns Some.
            let fetched = arena
                .natural_body_height_signal(id)
                .expect("registered id must return Some");

            // Sentinel: the registered signal starts at its initial value.
            assert_eq!(
                fetched.get(),
                0.0,
                "HARNESS PREMISE: the freshly-registered signal reads its initial value"
            );

            // ── The load-bearing clone-shares-state assertion. The runtime's
            //    commit walk writes the registered cell (crate-internal since
            //    w7-18a; the public getter is read-only); the group's
            //    root_effect must observe the write. Model that here: publish
            //    through the registered handle …
            signal.set(217.5);

            // … and observe it through a SECOND, independently-fetched clone —
            //    i.e. exactly the round-trip the effect performs. If the
            //    registry stored a value copy or minted a fresh signal, this
            //    second fetch would still read the sentinel.
            let second = arena
                .natural_body_height_signal(id)
                .expect("registered id must still return Some");
            assert_eq!(
                second.get(),
                217.5,
                "registry must hand back the SAME underlying Signal<f32> \
                 (clone-shares-state): a `.set()` on one registry-returned clone \
                 MUST be visible via a second, independently-fetched clone. If \
                 RED, the registry stored/returned a value copy or a fresh \
                 signal — the runtime's publish would never reach the group's \
                 root_effect and an initially-expanded group would freeze at 0."
            );

            // Unregistered id (a fresh, never-inserted id) ⇒ None. Use a raw id
            // far outside the arena's minted range so it is unambiguously absent.
            let unregistered = WidgetId::from_raw(NonZeroU64::new(0x0DDD_BEEF).unwrap());
            assert!(
                arena.natural_body_height_signal(unregistered).is_none(),
                "a WidgetId that was never registered must return None"
            );
        });
    });
}

/// **Auto-unregister sweep on `remove` (teardown).**
///
/// After a real widget is inserted, its natural-body-height signal registered,
/// and the widget `remove`d, `natural_body_height_signal(id)` returns `None` — the
/// sweep in `WidgetArena::remove` dropped the entry atomically with the slot.
///
/// AP#18: delete the `natural_body_height_registry.borrow_mut().remove(&id)`
/// line in `WidgetArena::remove` → this arm goes RED (getter still returns Some
/// after remove).
#[test]
fn remove_sweeps_natural_body_height_entry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut arena = WidgetArena::new();
            let (id, _handle) = arena.insert(Box::new(Stub));

            let signal: Signal<f32> = Signal::new(42.0);
            arena.register_natural_body_height(id, signal);

            // Precondition: the entry exists before removal (so the arm is not
            // vacuously green off a never-registered id).
            assert!(
                arena.natural_body_height_signal(id).is_some(),
                "HARNESS PREMISE: the entry must exist before removal"
            );

            // Remove the widget — the sweep must drop the registry entry
            // atomically with the slot.
            let removed = arena.remove(id);
            assert!(
                removed.is_some(),
                "HARNESS PREMISE: first remove returns the widget"
            );

            // ── The band-aid-immune assertion: the natural-body-height entry is
            //    gone. If RED, the sweep line is missing and every insert/remove
            //    cycle leaks a permanent (WidgetId, Signal<f32>) entry (and keeps
            //    a stale signal — transitively the group's root_effect holder —
            //    alive past teardown).
            assert!(
                arena.natural_body_height_signal(id).is_none(),
                "after remove(id) the natural-body-height getter MUST return None \
                 — the auto-unregister sweep in WidgetArena::remove dropped the \
                 entry. If RED, the sweep line is missing → an unbounded \
                 per-churn registry leak."
            );
        });
    });
}
