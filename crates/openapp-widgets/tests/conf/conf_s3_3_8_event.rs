//! CONFORMANCE — ARCHITECTURE.md §3.8 (Context Menus): the right-click /
//! macOS-Ctrl+Click trigger semantics in the host widget (TextField).
//!
//! §3.8 is the NORMATIVE spec; assertions pin the DOC-CLAIMED contract: a
//! right-click (`UiEvent::MouseDown { button: Right, .. }`) and, on macOS, a
//! Ctrl+Left-Click open the host's context menu. The payload type the spec
//! once named was never produced or consumed and is gone; the trigger is the
//! observable.
//!
//! Code under test: `crates/openapp-widgets/src/text_field.rs` (trigger
//! routing).

#![forbid(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────────
// 5.6 / 5.7 — Trigger semantics: a host widget (TextField) must treat
//        right-click AND macOS Ctrl+Click as the context-menu trigger.
//
// The doc says both `MouseDown{button: Right}` and (macOS) `MouseDown{
// button: Left, modifiers{ctrl:true}}` fire the context-menu path. The
// observable consequence in TextField's `Widget::handle` is that a
// TextField WITH a default context menu returns `Handled` for both, while
// a TextField that opted OUT (`.no_context_menu()`) returns `Ignored`
// for the right-click (handle_right_click_v0_1 short-circuits when no menu
// is installed). We assert that observable difference.
//
// macOS-only: the Ctrl+Click arm is `cfg!(target_os = "macos")`-gated in
// production (text_field.rs:1257), matching the doc's "macOS Ctrl+Click
// convention". The right-click arm is every-platform.
// ─────────────────────────────────────────────────────────────────────────

#[cfg(target_os = "macos")]
#[allow(unused_imports)]
use crate::common;

#[cfg(target_os = "macos")]
mod trigger {
    use super::common::on_main;

    use openapp_platform::{Modifiers, MouseButton};
    type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
    use openapp_signals::SignalScope;
    use openapp_text::EditHistory;
    use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
    use openapp_widgets::{text_field, WidgetContextMenu};

    fn dispatch(field: &impl Widget, ev: &UiEvent) -> EventResult {
        let scope = SignalScope::new();
        let mut interception = InterceptionStack::default();
        let mut focus = openapp_widget::DispatchEffects::default();
        let mut ecx = EventCtx::new(&scope, &mut interception, &mut focus);
        field.handle(&mut ecx, ev)
    }

    #[test]
    fn right_click_triggers_context_menu_path() {
        on_main(|| {
            // Default TextField installs DefaultTextContextMenu, so the
            // right-click context-menu path is active ⇒ Handled.
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let right_click = openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(4.0, 4.0),
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build();
            assert_eq!(
                dispatch(&field, &right_click),
                EventResult::Handled,
                "§3.8 5.6: MouseDown{{button: Right}} fires the context-menu path \
                 (Handled when a menu is installed)"
            );

            // Opting out (.no_context_menu()) ⇒ the right-click path
            // short-circuits to Ignored — proving the SAME event is routed
            // to the context-menu handler, not the generic mouse arm.
            let no_menu = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .no_context_menu() /* Was: context_menu(None). */
                .build();
            assert_eq!(
                dispatch(&no_menu, &right_click),
                EventResult::Ignored,
                "§3.8: a TextField with .no_context_menu() Ignores the right-click \
                 (the trigger is wired to the context-menu handler, which has no menu)"
            );
        });
    }

    #[test]
    fn macos_ctrl_left_click_triggers_context_menu_path() {
        on_main(|| {
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let ctrl_click = openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(4.0, 4.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE.with_ctrl(true),
                click_count: 1,
            }
            .build();
            assert_eq!(
                dispatch(&field, &ctrl_click),
                EventResult::Handled,
                "§3.8 5.7: macOS Ctrl+Left-Click fires the context-menu path"
            );

            // Opted out ⇒ Ctrl+Click routes to the context-menu handler and
            // Ignores (no menu), DISTINCT from a plain left-click (which
            // requests focus + Handled). Confirms Ctrl+Click is the trigger.
            let no_menu = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .no_context_menu() /* Was: context_menu(None). */
                .build();
            assert_eq!(
                dispatch(&no_menu, &ctrl_click),
                EventResult::Ignored,
                "§3.8: Ctrl+Click on a menu-less TextField Ignores (the context-menu \
                 handler, not the plain-left-click focus arm, received it)"
            );

            // Sanity: a PLAIN left-click (no ctrl) does NOT take the
            // context-menu path — it is Handled (focus request) even with
            // no menu, proving the ctrl modifier is what routes to the menu.
            let plain_left = openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(4.0, 4.0),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build();
            assert_eq!(
                dispatch(&no_menu, &plain_left),
                EventResult::Handled,
                "§3.8: a plain left-click is NOT a context-menu trigger (handled as focus)"
            );
        });
    }
}
