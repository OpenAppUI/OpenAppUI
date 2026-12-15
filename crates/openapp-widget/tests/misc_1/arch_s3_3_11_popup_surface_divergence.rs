//! CONFORMED — ARCH §3.11 `Popup<W>` public-surface (all three pins RETIRED).
//!
//! **HISTORY.** This file once pinned three ARCH §3.11 Popup-surface
//! divergences as accepted architectural DEBT (the shipped surface diverged
//! from the canonical spec, docs/ARCHITECTURE.md §3.11). The
//! popup-unification campaign (plan b9313ab4d) CONFORMED all three, so the
//! pins are now RETIRED: each `#[test]` below is a POSITIVE GREEN conformance
//! assertion of the closed contract, not a RED divergence pin. The
//! contradiction between these pins and the four `conf_s3_3_11_*`
//! source-presence guards (which HARD-RED demanded the same three be
//! conformed) is resolved IN FAVOR OF THE GUARDS (owner ruling 2026-07-02);
//! card popup-unification-06c retired the pins + refreshed this prose.
//! The four guards — `conf_s3_3_11_push_popup_wrapper`,
//! `conf_s3_3_11_on_dismiss_reason`, `conf_s3_3_11_topmost_id_type`,
//! `conf_s3_3_11_dismiss_reason_variants` — are GREEN on the production route.
//!
//! Conformance provenance (each formerly-RED pin, now GREEN; citations on
//! HEAD 6887cbea6):
//!  (a) `on_dismiss` RECEIVES the `PopupDismissReason`. ARCH §3.11 L1672
//!      documents `on_dismiss<F: Fn(PopupDismissReason) + 'static>`.
//!      Conformed by PU-3 (popup-unification-05b): the builder is
//!      `on_dismiss<F: Fn(PopupDismissReason) + 'static>` (popup.rs:476,
//!      handler `PopupDismissHandler = Rc<dyn Fn(PopupDismissReason)>` at
//!      popup.rs:323) and the runtime fires it WITH the reason:
//!      `(entry.on_dismiss)(reason)` (runtime.rs:3276), the same `reason`
//!      that reaches the `popup::close` trace event (runtime.rs:3279). The
//!      user callback now learns why it was dismissed.
//!  (b) `PopupDismissReason` exposes the documented 4-variant set
//!      {Escape, OutsideClick, Programmatic, AnchorUnmounted} (popup.rs:715,
//!      `as_str` at popup.rs:735). ARCH §3.11 L1703 documents those four.
//!      Conformed by PU-3 (`Action`→`Programmatic`, `as_str` `"programmatic"`
//!      at popup.rs:723/:739) + PU-4 (`AnchorUnmounted` added, `as_str`
//!      `"anchor_unmounted"` at popup.rs:729/:740). ARCH §3.11 L1731
//!      describes anchor-widget unmount auto-dismiss as a real lifecycle,
//!      now driven by the tick Step-4a anchor-liveness reconcile.
//!  (c) `push_popup` IS the high-level wrapper. ARCH §3.11 L1710 documents
//!      the wrapper `push_popup<W: Widget>(popup: Popup<W>) -> PopupId`.
//!      Conformed by PU-1 (popup-unification-01): it added that wrapper (as
//!      `&mut self` — the doc `&self` is un-implementable, a focus scope
//!      push needs `focus_mut()`; runtime.rs:2826) and demoted the 4-param
//!      primitive to the crate-private `push_popup_entry` (runtime.rs:2750).
//!      The `(c)` test below is a GREEN conformance assertion
//!      (`arch_s3_3_11_high_level_push_popup_carries_popup_on_dismiss`).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, WindowId};
use openapp_widget::{PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker ──────────────────────────────────────

use openapp_test_worker::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(7001));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const POPUP_CONTENT_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

// ════════════════════════════════════════════════════════════════════════
// (a) CONFORMED (PU-3 / popup-unification-05b) — on_dismiss RECEIVES the
// PopupDismissReason.
//
// ARCH §3.11 L1672 documents the reason-carrying handler:
//
//     Popup::new(EmptyLeaf).on_dismiss(|reason: PopupDismissReason| {
//         let _ = reason;
//     });
//
// Conformed: the builder is now `on_dismiss<F: Fn(PopupDismissReason) +
// 'static>` (popup.rs:476), so the closure RECEIVES the reason. This test
// installs a reason-recording closure, dismisses with a KNOWN reason
// (OutsideClick via an outside-click), and asserts the callback observed
// EXACTLY that reason — a GREEN conformance assertion of the closed
// contract (the runtime fires `(entry.on_dismiss)(reason)` at
// runtime.rs:3276, the same reason it feeds the `popup::close` trace at
// runtime.rs:3279). Formerly RED (the shipped builder was zero-arg `Fn()`
// and the user callback could not learn why it was dismissed); retired by
// card popup-unification-06c.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=arch-conformance-GREEN(retired-pin-a); mechanism=on_dismiss reason-arity — PU-3 widened the handler to Fn(PopupDismissReason) (popup.rs:476) and the runtime fires (entry.on_dismiss)(reason) at runtime.rs:3276, so the user closure observes the PopupDismissReason (ARCH §3.11 L1672)
#[test]
fn arch_s3_3_11_red_on_dismiss_receives_dismiss_reason() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // The callback observes what the API hands it. PU-3 widened the
        // handler to `Fn(PopupDismissReason)`, so the closure now RECEIVES the
        // reason and records it.
        let observed: Rc<RefCell<Option<PopupDismissReason>>> = Rc::new(RefCell::new(None));
        let observed_for_closure = Rc::clone(&observed);

        let popup: Popup = Popup::new(EmptyLeaf)
            .dismiss_on_outside_click(true)
            // popup-unification-05b (PU-3, doc-foldback (a)): the handler is
            // `Fn(PopupDismissReason)` (popup.rs:476), so the closure RECEIVES
            // the reason and records it — the conformed form of the former
            // zero-arg pin, now retired by card popup-unification-06c.
;
        popup.dismissed().listen(move |reason| {
            *observed_for_closure.borrow_mut() = Some(*reason);
        });

        // PU-6: mount via the production wrapper (PU-1); seed hit-test bounds.
        let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

        // Dismiss with a KNOWN reason via an outside-click.
        let outside_event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(50.0, 50.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        let result = runtime.dispatch_event(&outside_event);
        assert_eq!(result, EventResult::Handled, "outside-click consumed");

        // CONFORMED CONTRACT (ARCH §3.11 L1672): the on_dismiss callback
        // is invoked WITH the reason it was dismissed for. An outside-click
        // dismissal must hand the callback `OutsideClick`.
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        let seen = *observed.borrow();
        assert_eq!(
            seen,
            Some(PopupDismissReason::OutsideClick),
            "ARCH §3.11 L1672: on_dismiss(Fn(PopupDismissReason)) must receive the \
             dismiss reason. Conformed by PU-3: the builder is \
             `on_dismiss<F: Fn(PopupDismissReason) + 'static>` (popup.rs:476) \
             and the runtime fires it as `(entry.on_dismiss)(reason)` (runtime.rs:3276) — \
             the same reason it feeds the `popup::close` trace event (runtime.rs:3279), \
             so the user callback observes OutsideClick. If this is false the reason \
             failed to reach the callback."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// (b) CONFORMED (PU-3 + PU-4) — PopupDismissReason exposes the documented
// 4-variant set, including `Programmatic` (renamed from `Action`, PU-3) and
// `AnchorUnmounted` (added, PU-4).
//
// ARCH §3.11 L1703 documents the four variants:
//
//     let _ = PopupDismissReason::Programmatic;     // present (PU-3)
//     let _ = PopupDismissReason::AnchorUnmounted;  // present (PU-4)
//
// The public, reachable `as_str()` projection (popup.rs:735) is the
// observable surface of the variant vocabulary. We assert the documented
// vocabulary is present: the dismiss-reason string set includes
// "programmatic" and "anchor_unmounted" — a GREEN conformance assertion.
// The available variants now project to {"escape", "outside_click",
// "programmatic", "anchor_unmounted"}, so both documented strings are
// reachable. Formerly RED (the third variant was `Action`/`"action"` and
// `AnchorUnmounted` was absent); retired by card popup-unification-06c.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=arch-conformance-GREEN(retired-pin-b); mechanism=PopupDismissReason variant vocabulary — as_str() projects {escape,outside_click,programmatic,anchor_unmounted} (popup.rs:735) matching the documented set (ARCH §3.11 L1703); Action→Programmatic by PU-3, AnchorUnmounted by PU-4
#[test]
fn arch_s3_3_11_red_dismiss_reason_has_programmatic_and_anchor_unmounted() {
    // Project every PUBLIC, reachable variant to its trace string. This is
    // the observable surface of the variant set without referencing the
    // (absent) documented variants by name.
    let available: Vec<&'static str> = vec![
        PopupDismissReason::Escape.as_str(),
        PopupDismissReason::OutsideClick.as_str(),
        // popup-unification-05b (doc-foldback (b)): the caller-driven variant
        // is now `Programmatic` (renamed from `Action`) — its `as_str()`
        // projects `"programmatic"`, greening the first assertion below.
        PopupDismissReason::Programmatic.as_str(),
        // popup-unification-04 (PU-4): the anchor-unmount variant now exists —
        // its `as_str()` projects `"anchor_unmounted"`, greening the second
        // assertion below. Both documented reason strings are now reachable.
        PopupDismissReason::AnchorUnmounted.as_str(),
    ];

    // ARCH §3.11 L1703: the documented variant set is
    // {OutsideClick, Escape, Programmatic, AnchorUnmounted}. Its observable
    // string projection must therefore include "programmatic" and
    // "anchor_unmounted".
    assert!(
        available.contains(&"programmatic"),
        "ARCH §3.11 L1703: PopupDismissReason must expose `Programmatic` \
         (string \"programmatic\"). Conformed by PU-3: the caller-driven variant is \
         `Programmatic` (string \"programmatic\", popup.rs:723/739), renamed from the \
         former `Action`. Available strings: {available:?}. If `programmatic` is \
         missing the variant was not conformed."
    );
    assert!(
        available.contains(&"anchor_unmounted"),
        "ARCH §3.11 L1703: PopupDismissReason must expose `AnchorUnmounted` \
         (string \"anchor_unmounted\") for the anchor-widget-unmount auto-dismiss \
         lifecycle described at ARCH §3.11 L1731. Conformed by PU-4: the variant is \
         present (string \"anchor_unmounted\", popup.rs:729/740). \
         Available strings: {available:?}. If `anchor_unmounted` is missing the \
         variant was not conformed."
    );
}

// ════════════════════════════════════════════════════════════════════════
// (c) CONFORMED (popup-unification PU-1) — Runtime::push_popup IS the
// high-level `push_popup<W: Widget>(&mut self, Popup<W>) -> PopupId` wrapper
// (ARCH §3.11 L1710).
//
// **This pin is RETIRED — the divergence it pinned is CLOSED.** The canonical
// wrapper now exists (runtime.rs `push_popup<W: Widget>`) and AUTO-WIRES the
// Popup's own configured `on_dismiss` into the runtime stack entry (the
// 4-param primitive was demoted to the crate-private `push_popup_entry`). The
// former RED demonstration — pushing via the low-level 4-param fn with a NO-OP
// boxed handler and asserting the Popup's callback did NOT fire — is now
// un-writable from a test crate (the low-level primitive is `pub(crate)`), and
// its premise (no wrapper) is false. So this test is FLIPPED to a GREEN
// conformance assertion of the closed contract: build a `Popup`
// with its own side-effecting `on_dismiss`, mount it via `push_popup(popup)`
// (the wrapper does the arena insert + carries the Popup's config), dismiss
// the topmost popup, and assert the Popup's OWN callback fired. Pins (a) and
// (b) above are likewise CONFORMED (their divergences — `on_dismiss`
// reason-arity by PU-3, the `Programmatic`/`AnchorUnmounted` variants by
// PU-3/PU-4) and retired by card popup-unification-06c.
//
// NOTE: `push_popup(popup)` carries the Popup's reason-receiving
// `on_dismiss` (PU-3 widened the handler to `Fn(PopupDismissReason)`); the
// assertion below only requires that the Popup's own callback fires at all,
// which the wrapper guarantees.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=arch-conformance-GREEN(retired-pin-c); mechanism=the high-level push_popup<W: Widget>(Popup<W>) wrapper (runtime.rs, PU-1) auto-carries Popup::on_dismiss into the stack entry, so dismissing the wrapper-mounted popup fires the Popup's own callback (ARCH §3.11 L1710)
#[test]
fn arch_s3_3_11_high_level_push_popup_carries_popup_on_dismiss() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        let popup_fired = Rc::new(RefCell::new(false));
        let popup_fired_for_closure = Rc::clone(&popup_fired);

        // A Popup configured with its OWN on_dismiss. The high-level
        // `push_popup(popup)` (ARCH §3.11 L1710, PU-1) carries THIS into the
        // stack entry automatically — no hand-built boxed handler needed.
        let popup: Popup = Popup::new(EmptyLeaf);
        popup.dismissed().listen(move |_reason| {
            *popup_fired_for_closure.borrow_mut() = true;
        });

        // Mount via the canonical wrapper: it inserts the popup into the arena
        // AND wires the Popup's configured on_dismiss into the stack entry.
        let _id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);

        // Dismiss programmatically; the wrapper-wired on_dismiss fires.
        let dismissed = runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic);
        assert!(dismissed, "topmost popup dismissed");

        // CONFORMED CONTRACT (ARCH §3.11 L1710): `push_popup(Popup<W>)` wires
        // the Popup's configured on_dismiss, so dismissing the pushed popup
        // fires THE POPUP'S OWN callback.
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            *popup_fired.borrow(),
            "ARCH §3.11 L1710: the high-level `push_popup<W: Widget>(&mut self, Popup<W>) -> \
             PopupId` wrapper (PU-1) carries the Popup's own configured `on_dismiss` into the \
             runtime stack entry, so dismissing the pushed popup fires the Popup's callback. \
             If this is false the wrapper failed to wire the Popup's on_dismiss."
        );
    });
}
