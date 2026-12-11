//! §15.3 behavioral witness (audit 15B-1 `phase` + 15B-2 `result`/`handled_by`
//! fold) — the DevTools Hit-Test Replay `handled_by` field POPULATES from a
//! real production dispatch walk.
//!
//! **The bug this pins.** Before this fix the consumer
//! ([`HitTestPane::dispatches`]) read `handled_by` off the `event::dispatch`
//! record's OWN fields. In production `event::dispatch` is a `SpanEnter`
//! whose fields are fixed at span-OPEN (kind / target / pos) — BEFORE the
//! three-phase walk knows which handle won — so the field was never present
//! and `handled_by` resolved to `None` for every real click. The producer
//! now emits, in the `event::dispatch` parent scope, an
//! `event::dispatch.handled_by` companion carrying the winning
//! `widget::handle` span's `SpanId::as_u64()`; it also stamps a `phase`
//! field on every `widget::handle` span and emits a `widget::handle.result`
//! companion per handle. The consumer prefers that companion.
//!
//! **Shape.** This drives the REAL production dispatch walk (SpanEnter
//! topology) through the same entry the runtime uses
//! ([`openapp_widget::test_support::dispatch`]) over a 3-widget path
//! `outer → inner → button` whose TARGET (`button`) returns `Handled`, then
//! reads the shared DevTools ring through the production
//! [`HitTestPane::dispatches`] query and asserts:
//!
//!   1. `PointerDispatch.handled_by == Some(<button's widget::handle span>)`
//!      — `None` before this fix (the RED-first / AP#18 assertion).
//!   2. that winning `widget::handle` SpanEnter carries `phase == "target"`
//!      (audit 15B-1), and it is on the propagation path.
//!   3. a `widget::handle.result` companion with `result == "Handled"`
//!      exists for the winner (audit 15B-2), plus an `"Ignored"` companion
//!      for each of the two capture-phase passers.
//!
//! **AP#18 (revert-replay).** Neutralizing the producer (reverting the
//! `event::dispatch.handled_by` companion emit in `dispatch.rs`) flips
//! assertion 1 back to `None` (RED); replaying restores GREEN. The witness
//! is band-aid-immune: it keys on the real winning span id resolved through
//! the ring, not on a hard-coded value.
//!
//! Gated on `devtools` ONLY (self-contained — inlines its own singleton
//! worker, uses no `common` helper) so it can be run in isolation without
//! the crate's `widget-body` build coupling:
//! `cargo test -p openapp-devtools --features devtools --test
//! behav_dispatch_handled_by_trace`.

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_devtools::panes::HitTestPane;
use openapp_devtools::{install_devtools_with, with_current_subscriber, DevToolsConfig};
use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind};
use openapp_widget::{
    test_support::dispatch, EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena,
};

// ─── singleton worker (mirror of tests/dispatch_three_phase.rs) ─────────
//
// `openapp-signals` pins its runtime to the first thread that touches it.
// Route every signal-touching body (this file only has one) through a
// dedicated worker so the pin is stable and the debug-assert never fires.

use openapp_test_worker::on_main;

// ─── minimal fixture: returns a configurable EventResult, distinct name ──

struct Handler {
    result: Cell<EventResult>,
    name: &'static str,
}
impl Renderable for Handler {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Handler {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn capture(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.result.get()
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.result.get()
    }

    fn type_name(&self) -> &'static str {
        self.name
    }
}

/// Read a `Str`/`Debug` field by key off an owned record's fields.
fn field_str(fields: &[(String, OwnedFieldValue)], key: &str) -> Option<String> {
    fields.iter().find_map(|(k, v)| {
        if k != key {
            return None;
        }
        match v {
            OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => Some(s.clone()),
            _ => None,
        }
    })
}

#[test]
fn hit_test_handled_by_populates_from_production_dispatch() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // outer(Ignored) → inner(Ignored) → button(Handled@TARGET).
        // Path = [outer, inner, button]: capture runs outer+inner (both
        // pass), target runs button (Handled → short-circuit, the winner).
        let mut arena = WidgetArena::new();
        let (outer_id, _) = arena.insert(Box::new(Handler {
            result: Cell::new(EventResult::Ignored),
            name: "WitOuter",
        }));
        let (inner_id, _) = arena.insert(Box::new(Handler {
            result: Cell::new(EventResult::Ignored),
            name: "WitInner",
        }));
        let (button_id, _) = arena.insert(Box::new(Handler {
            result: Cell::new(EventResult::Handled),
            name: "WitButton",
        }));
        let path = vec![outer_id, inner_id, button_id];

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();

        // Cross-test residue discipline: the shared ring accumulates across
        // the binary, so scope to the dispatch THIS test drives (the delta +
        // `.last()`), never an absolute ring count.
        let before = with_current_subscriber(|sub| HitTestPane::default().dispatches(sub).len())
            .unwrap_or(0);

        let result = dispatch(&arena, &path, &event, &mut ctx);
        assert_eq!(
            result,
            EventResult::Handled,
            "TARGET (button) returned Handled → dispatch returns Handled"
        );

        let dispatches = with_current_subscriber(|sub| HitTestPane::default().dispatches(sub))
            .unwrap_or_default();
        assert!(
            dispatches.len() > before,
            "the driven MouseDown must add a dispatch to the ring ({before} -> {})",
            dispatches.len()
        );
        let d = dispatches.last().expect("≥1 dispatch (asserted above)");
        assert!(
            d.kind.as_deref().unwrap_or("").contains("mouse"),
            "scoped to the MouseDown this test drove; got kind {:?}",
            d.kind
        );

        // ── Assertion 1 — handled_by POPULATES ──
        let handled = d.handled_by.expect(
            "[15B-2] PointerDispatch.handled_by must be Some once the producer emits the \
             `event::dispatch.handled_by` companion — it was perpetually None before this fix \
             (the consumer read `handled_by` off the `event::dispatch` SpanEnter's OWN fields, \
             which are fixed at span-open, before the walk knows the winner). This is the \
             RED-first / AP#18 assertion.",
        );

        // ── Assertion 2 — winner is the TARGET-phase widget::handle span ──
        let winner = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.id == Some(handled))
                .map(|r| {
                    (
                        r.name.clone(),
                        field_str(&r.fields, "phase"),
                        field_str(&r.fields, "type_name"),
                    )
                })
                .next()
        })
        .flatten()
        .expect("handled_by must resolve to a SpanEnter present in the ring");
        assert_eq!(
            winner.0, "widget::handle",
            "handled_by must resolve to a `widget::handle` span; got {:?}",
            winner.0
        );
        assert_eq!(
            winner.1.as_deref(),
            Some("target"),
            "[15B-1] the winning `widget::handle` span must carry phase == \"target\"; got {:?}",
            winner.1
        );
        assert_eq!(
            winner.2.as_deref(),
            Some("WitButton"),
            "the winner is the TARGET button, not a capture-phase ancestor; got {:?}",
            winner.2
        );
        assert!(
            d.propagation_path.contains(&handled),
            "the winning span must appear on the dispatch's propagation_path"
        );

        // ── Assertion 3 — widget::handle.result companions ──
        // Winner: a "Handled" companion whose parent is the winning span.
        let winner_result = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| {
                    r.kind == TraceKind::Event
                        && r.name == "widget::handle.result"
                        && r.parent == Some(handled)
                })
                .find_map(|r| field_str(&r.fields, "result"))
        })
        .flatten();
        assert_eq!(
            winner_result.as_deref(),
            Some("Handled"),
            "[15B-2] the winner must emit a `widget::handle.result` companion with \
             result == \"Handled\"; got {winner_result:?}"
        );

        // Passers: each capture-phase widget::handle emits a result companion
        // matching its returned variant. Keyed by this test's unique
        // type_names so cross-test residue cannot satisfy it.
        let passer_results: Vec<(String, String)> = with_current_subscriber(|sub| {
            let capture_handles: Vec<(SpanId, String)> = sub
                .records()
                .filter(|r| {
                    r.kind == TraceKind::SpanEnter
                        && r.name == "widget::handle"
                        && field_str(&r.fields, "phase").as_deref() == Some("capture")
                })
                .filter_map(|r| {
                    r.id.map(|id| (id, field_str(&r.fields, "type_name").unwrap_or_default()))
                })
                .collect();
            capture_handles
                .into_iter()
                .filter_map(|(id, ty)| {
                    sub.records()
                        .filter(|r| {
                            r.kind == TraceKind::Event
                                && r.name == "widget::handle.result"
                                && r.parent == Some(id)
                        })
                        .find_map(|r| field_str(&r.fields, "result"))
                        .map(|res| (ty, res))
                })
                .collect()
        })
        .unwrap_or_default();
        assert!(
            passer_results
                .iter()
                .any(|(ty, res)| ty == "WitOuter" && res == "Ignored"),
            "[15B-2] capture-phase passer WitOuter must emit an \"Ignored\" result companion; \
             got {passer_results:?}"
        );
        assert!(
            passer_results
                .iter()
                .any(|(ty, res)| ty == "WitInner" && res == "Ignored"),
            "[15B-2] capture-phase passer WitInner must emit an \"Ignored\" result companion; \
             got {passer_results:?}"
        );
    });
}
