//! ARCH §3.8 — Modifier-aware context menus (Shift+Right-Click alternate
//! menu), the Phase-4 extension the v0.1 `ContextMenuCtx` explicitly
//! reserved.
//!
//! # What ships here
//!
//! A `ContextMenuSource` impl can now vary its returned entries by the modifier
//! keys held at right-click time: `ContextMenuCtx` carries a
//! `modifiers: openapp_platform::Modifiers` field, and the host widgets'
//! right-click dispatch (`MouseDown::Right`, and the macOS `Ctrl+Left`
//! normalization) thread the event's `Modifiers` into the `ctx` passed to
//! `ContextMenuSource::entries`.
//!
//! # Two levels of coverage
//!
//!   1. TRAIT-LEVEL (band-aid-immune): a `ContextMenuSource` impl returns a
//!      1-row "primary" menu with no modifiers and a 3-row "alternate" menu
//!      when `ctx.modifiers.shift`. Pins that `entries()` observes the
//!      field. (`ContextMenuEntry` is `#[non_exhaustive]` so out-of-crate
//!      code cannot brace-construct one; both menus obtain real entries by
//!      delegating to `DefaultTextContextMenu` — the documented
//!      construction path, mirrored from `conf_s3_3_8_trait_and_ctx.rs`.)
//!   2. PRODUCTION DISPATCH (end-to-end): a recording `ContextMenuSource`
//!      installed on a real `TextField` captures the `ctx.modifiers` it
//!      received; driving a `MouseDown::Right { modifiers: SHIFT }` through
//!      the production `Widget::handle` must deliver `shift == true`
//!      into the recorded ctx (the modifiers actually flow through the
//!      dispatch site — not dropped by the arm's `..`).
//!
//! # RED-at-HEAD provenance
//!
//! Before this feature lands, `ContextMenuCtx` has no `modifiers` field, so
//! this file does not compile (`no field `modifiers``), and the production
//! dispatch site hard-codes `Modifiers::NONE` (the arm drops the event
//! modifiers via `..`), so the recorded ctx would carry `shift == false`
//! even for a shift-held right-click. Both arms are RED at HEAD.
//!
//! AP#18 revert-replay: reverting the dispatch-threading (or the field
//! addition) flips the production arm RED — the recorded ctx loses the
//! shift bit.

#![forbid(unsafe_code)]

use crate::common;
use common::on_main;
#[allow(unused_imports)]
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_text::EditHistory;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, WidgetArena};
use openapp_widgets::{text_field, Menu, TextField, WidgetContextMenu};

// Both policy-count controls dispatch the actual modifier-bearing press into a host.
fn alternate_count(modifiers: Modifiers) -> usize {
    openapp_text::install_default_text_model_registry_factory();
    let count = Rc::new(Cell::new(0));
    let capture = count.clone();
    let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("alpha")))
        .context_menu(move |request, defaults| {
            let count = if request.modifiers.shift { 3 } else { 1 };
            capture.set(count);
            Some(Menu::new(
                (0..count)
                    .map(|i| defaults.item(format!("row {i}"), format!("test.modifier.{i}")))
                    .collect(),
            ))
        })
        .build();
    let event = openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::space::Point::<openapp_geo::space::Committed>::new(5.0, 5.0),
        button: MouseButton::Right,
        modifiers,
        click_count: 1,
    }
    .build();
    assert_eq!(handle_through_arena(field, &event), EventResult::Handled);
    count.get()
}
#[test]
fn no_modifiers_returns_primary_menu() {
    on_main(|| assert_eq!(alternate_count(Modifiers::NONE), 1));
}
#[test]
fn shift_modifier_returns_alternate_menu() {
    on_main(|| assert_eq!(alternate_count(Modifiers::SHIFT), 3));
}

// ═══════════════════════════════════════════════════════════════════════
//  (2) PRODUCTION DISPATCH — MouseDown::Right modifiers reach the ctx
// ═══════════════════════════════════════════════════════════════════════

/// Insert `field` into a fresh arena (binds its `WidgetId`) and dispatch
/// `event` through the production `Widget::handle`. Mirrors what
/// `Runtime::dispatch_event` synthesizes internally.
fn handle_through_arena(
    field: TextField<EditHistory<openapp_text::GapBuffer>>,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert_dyn(Box::new(field));
    let widget = arena.get(id).expect("inserted widget present in arena");

    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

/// Driving a Shift-held `MouseDown::Right` through the production TextField
/// dispatch must deliver `shift == true` into the `ContextMenuCtx` the
/// installed menu's `entries()` receives. This pins that the event
/// modifiers are THREADED through the right-click dispatch site (not dropped
/// by the arm's `..`).
#[test]
fn right_click_threads_shift_modifier_into_ctx() {
    on_main(|| {
        // TextField's `__register_text_model` hook needs the production
        // text-model registry factory installed (else caret/IME plumbing
        // panics against the Noop registry).
        openapp_text::install_default_text_model_registry_factory();

        let seen: Rc<Cell<Option<Modifiers>>> = Rc::new(Cell::new(None));
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("hello")))
            .context_menu({
                let seen = Rc::clone(&seen);
                move |request, defaults| {
                    seen.set(Some(request.modifiers));
                    Some(defaults.into_menu())
                }
            })
            .build();

        let right_shift = openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(5.0, 5.0),
            button: MouseButton::Right,
            modifiers: Modifiers::SHIFT,
            click_count: 1,
        }
        .build();
        let res = handle_through_arena(field, &right_shift);
        assert_eq!(
            res,
            EventResult::Handled,
            "a right-click with a context menu present is Handled"
        );

        let observed = seen.get().expect(
            "the installed ContextMenuSource's entries() must have been evaluated \
             during the right-click dispatch",
        );
        assert!(
            observed.shift,
            "the Shift held at right-click time MUST reach ctx.modifiers.shift \
             (ARCH §3.8 modifier-aware menu). RED at HEAD: the MouseDown::Right \
             arm drops `modifiers` via `..` and the ctx hard-codes \
             Modifiers::NONE. AP#18: revert the dispatch-threading → the \
             recorded ctx loses the shift bit → RED."
        );
    });
}

/// Negative arm: a plain (un-modified) right-click delivers a cleared
/// modifier set — the field is threaded HONESTLY, not force-set. Guards a
/// band-aid that hard-codes `shift = true` to green the positive arm.
#[test]
fn plain_right_click_threads_no_modifiers_into_ctx() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let seen: Rc<Cell<Option<Modifiers>>> = Rc::new(Cell::new(None));
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("hello")))
            .context_menu({
                let seen = Rc::clone(&seen);
                move |request, defaults| {
                    seen.set(Some(request.modifiers));
                    Some(defaults.into_menu())
                }
            })
            .build();

        let right_plain = openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(5.0, 5.0),
            button: MouseButton::Right,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let _ = handle_through_arena(field, &right_plain);

        let observed = seen
            .get()
            .expect("the installed ContextMenuSource's entries() must have run");
        assert!(
            !observed.shift,
            "a plain right-click must deliver a CLEARED shift bit — the \
             dispatch threads the real event modifiers, it does not force \
             them on"
        );
        assert_eq!(
            observed,
            Modifiers::NONE,
            "a plain right-click threads Modifiers::NONE into the ctx"
        );
    });
}
