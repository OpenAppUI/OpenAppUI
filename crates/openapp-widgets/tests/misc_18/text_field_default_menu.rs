//! P2.7 — §8.3 #12 default context-menu auto-disable integration test.
//!
//! Tests the four state combos called out by PLAN §8.3 #12 against the
//! [`TextField`]-built [`DefaultTextContextMenu`] (the default-installed
//! menu when the builder's `.context_menu(...)` method is not called):
//!
//! 1. **Empty TextField + empty clipboard** ⇒ 0 entries.
//! 2. **Empty TextField + clipboard with text** ⇒ 1 entry ("Paste").
//! 3. **Non-empty TextField + selection + clipboard text** ⇒ 4 entries.
//! 4. **Menu refreshes on each open** — same widget instance produces
//!    freshly-correct entry vec across opens with different state.
//!
//! Per the maker contract, the menu evaluation surface is exercised via
//! `TextField::synthesize_menu_entries_for_test` — the __test-support
//! shim that mirrors what `Widget::handle`'s right-click branch
//! builds at production runtime. The clipboard probe is faked via
//! `openapp_platform::clipboard::with_mock_backend` (__test-mock-os
//! feature).
//!
//! Note: The `nonempty_textfield_with_selection_shows_cut_copy_paste_select_all`
//! variant uses the `synthesize_menu_entries_for_test` shim with explicit
//! `(has_selection, clipboard_has_text, content_empty)` args; the live
//! `Caret`-driven selection-detection path lands in P2.11 ship-gate when
//! the in-canvas popup widget (Phase 4) wires the right-click menu's
//! evaluation through the runtime's focused-widget Caret accessor.

use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::Clipboard;
#[cfg(target_os = "macos")]
use openapp_text::EditHistory;
#[cfg(target_os = "macos")]
use openapp_widgets::text_field;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// p5i18n-15: the `DefaultTextContextMenu` labels now resolve through `tr!`.
/// Install an en-US `FluentTranslator` over this crate's `i18n/` catalog so the
/// label assertions resolve to their English source strings (behavior-preserving
/// at the en-US default). Each `#[test]` runs on the singleton `on_main` worker
/// thread; the translator slot is `thread_local!` to it.
fn install_en_us_widgets_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

#[cfg(target_os = "macos")]
use openapp_geo::WidgetId;
#[cfg(target_os = "macos")]
use openapp_platform::{Modifiers, MouseButton};
#[cfg(target_os = "macos")]
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Window>;
#[cfg(target_os = "macos")]
use openapp_signals::SignalScope;
#[cfg(target_os = "macos")]
use openapp_widget::{EventCtx, EventResult, InterceptionStack, WidgetArena};

use crate::live_context_menu;
// These default-menu hosts are mounted.
#[test]
fn default_menu_hides_cut_copy_select_all_when_empty() {
    on_main(|| {
        with_mock_backend(|| {
            install_en_us_widgets_translator();
            let (request, menu) = live_context_menu::snapshot("", false, false);
            assert!(request.content_empty);
            assert!(menu.items().is_empty());
        })
    });
}
#[test]
fn default_menu_shows_paste_only_when_clipboard_has_text() {
    on_main(|| {
        with_mock_backend(|| {
            install_en_us_widgets_translator();
            Clipboard::set_text("hello").unwrap();
            let menu = live_context_menu::snapshot("", false, false).1;
            assert_eq!(live_context_menu::labels(&menu), ["Paste"]);
            assert!(matches!(
                menu.items()[0],
                openapp_platform_services::MenuItem::Action { enabled: true, .. }
            ));
        })
    });
}
#[test]
fn default_menu_shows_cut_copy_when_selection_active() {
    on_main(|| {
        install_en_us_widgets_translator();
        let menu = live_context_menu::full_menu();
        assert_eq!(
            live_context_menu::labels(&menu),
            ["Cut", "Copy", "Paste", "Select All"]
        );
        for row in menu.items() {
            assert!(matches!(
                row,
                openapp_platform_services::MenuItem::Action {
                    enabled: true,
                    shortcut: Some(_),
                    ..
                }
            ));
        }
    });
}
#[test]
fn default_menu_refreshes_on_each_open() {
    on_main(|| {
        with_mock_backend(|| {
            install_en_us_widgets_translator();
            let mut host = live_context_menu::LiveDefaults::new("", false);
            assert!(host.open().1.items().is_empty());
            Clipboard::set_text("world").unwrap();
            assert_eq!(live_context_menu::labels(&host.open().1), ["Paste"]);
            host.handle.set_text("alpha");
            host.handle.select_all();
            assert_eq!(
                live_context_menu::labels(&host.open().1),
                ["Cut", "Copy", "Paste", "Select All"]
            );
        })
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=linux-ctrl-primary-focuses-and-types-without-opening-a-context-menu
#[cfg(target_os = "linux")]
#[test]
fn linux_ctrl_left_focuses_and_types_while_only_right_click_opens_menu() {
    use openapp_geo::Size;
    use openapp_platform::query::Query;
    use openapp_platform::{ContextMenuPolicy, Modifiers, MouseButton, WindowId};
    use openapp_widget::{Accessible, WidgetApp};
    use openapp_widgets::WidgetContextMenu;
    use openapp_widgets_testkit::MountSpec;
    use std::cell::Cell;
    use std::rc::Rc;

    struct PolicyRestore(openapp_test_worker::reset_registry::Registry);
    impl Drop for PolicyRestore {
        fn drop(&mut self) {
            self.0
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .unwrap();
        }
    }

    on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        let _restore = PolicyRestore(registry);
        openapp_platform_services::set_context_menu_policy(ContextMenuPolicy::InCanvas).unwrap();
        with_mock_backend(|| {
            install_en_us_widgets_translator();
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_text("paste payload").unwrap();
            for (button, modifiers, opens_menu) in [
                (MouseButton::Left, Modifiers::NONE, false),
                (MouseButton::Left, Modifiers::CTRL, false),
                (MouseButton::Right, Modifiers::NONE, true),
            ] {
                let opens = Rc::new(Cell::new(0));
                let observed = opens.clone();
                let builder = openapp_widgets::text_field(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("hello"),
                ))
                .accessibility_label("Linux menu trigger host");
                let handle = builder.handle();
                let field = builder
                    .context_menu(move |_, defaults| {
                        observed.set(observed.get() + 1);
                        Some(defaults.into_menu())
                    })
                    .build();
                let app = WidgetApp::new_once(move || WidgetApp::root(field));
                let mut harness = MountSpec::new(Size {
                    width: 400.0,
                    height: 140.0,
                })
                .unpainted()
                .install(app);
                harness.tick_until_idle();
                let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
                assert!(runtime.focus().focused().is_none());
                assert_eq!(runtime.popup_stack_depth(), 0);
                let bounds = harness
                    .find(Query::label("Linux menu trigger host"))
                    .unique_ax()
                    .unwrap()
                    .bounds
                    .unwrap();
                let pos =
                    openapp_geo::space::Point::new(bounds.origin.x + 8.0, bounds.origin.y + 8.0);
                harness.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button,
                        modifiers,
                        click_count: 1,
                    }
                    .build(),
                );
                harness.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button,
                        modifiers,
                    }
                    .build(),
                );
                harness.tick_until_idle();
                let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
                assert_eq!(
                    opens.get(),
                    usize::from(opens_menu),
                    "{button:?} {modifiers:?}"
                );
                assert_eq!(runtime.popup_stack_depth(), usize::from(opens_menu));
                assert_eq!(runtime.focus().focused().is_some(), !opens_menu);
                if !opens_menu {
                    harness.type_str("x");
                    let edited = handle.text().with(str::to_owned);
                    assert!(edited.contains('x'), "{button:?} {modifiers:?}: {edited:?}");
                    assert_eq!(edited.len(), "hello".len() + 1);
                }
            }
        });
    });
}

// ───────────────────────────────────────────────────────────────────────
// Trigger-normalization guard — ARCHITECTURE.md §5.1 (the context-menu
// trigger normalizes a right-click MouseDown AND a macOS Ctrl+Left-click
// onto the SAME context-menu path; a plain left-click is NOT a trigger and
// must instead reach the focus arm).
//
// The entry-synthesis tests above bypass `Widget::handle` entirely
// (they call `synthesize_menu_entries_for_test` directly), so they pin the
// orthogonal entry-count invariant but say NOTHING about which input
// normalizes to the menu path. This guard drives the production
// `Widget::handle` and observes the FOCUS side-channel
// (`EventCtx::request_focus` → `focus_request`) to discriminate the two
// arms — because both `handle_right_click_v0_1` (menu present) and the
// focus arm return `EventResult::Handled`, the EventResult alone cannot
// tell them apart; the focus_request cell is the load-bearing observable.
// ───────────────────────────────────────────────────────────────────────

/// Insert `field` into a fresh arena (binds its `WidgetId` so
/// `widget_handle()` is `Some`, which the left-click focus arm needs),
/// dispatch `event` through the production `Widget::handle`, and
/// return `(EventResult, focus_request)`. Mirrors what
/// `Runtime::dispatch_event` synthesizes internally.
#[cfg(target_os = "macos")]
fn handle_and_observe_focus(
    field: openapp_widgets::TextField<EditHistory<openapp_text::GapBuffer>>,
    event: &UiEvent,
) -> (EventResult, Option<WidgetId>) {
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert_dyn(Box::new(field));

    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let result = openapp_widget::test_support::dispatch(&arena, &[id], event, &mut ctx);
    (result, focus_request.focus_request)
}

/// ARCHITECTURE.md §5.1 — macOS Ctrl+Left-click normalizes to the
/// context-menu trigger (same path as a right-click MouseDown), while a
/// plain (ctrl-less) Left-click is NOT a trigger and must reach the
/// click-to-focus arm.
///
/// Discriminator: the focus arm calls `ctx.request_focus(self_handle)`;
/// the context-menu arm (`handle_right_click_v0_1`) does NOT. So:
///   - plain Left  ⇒ `focus_request == Some(field_id)` (reached focus arm)
///   - Ctrl+Left   ⇒ `focus_request == None`           (reached menu arm)
///   - Right       ⇒ `focus_request == None`           (reached menu arm)
///
/// Mutation-resistance: removing the `&& modifiers.ctrl` clause from the
/// macOS Ctrl+Left arm in `text_field.rs` widens it to ANY left-click on
/// macOS, so a plain Left-click would route to `handle_right_click_v0_1`
/// instead of the focus arm — `focus_request` would be `None` and the
/// `expected Some(id)` assertion flips RED.
#[cfg(target_os = "macos")]
#[test]
fn context_menu_trigger_normalizes_right_click_and_macos_ctrl_left_not_plain_left() {
    on_main(|| {
        // TextField's `__register_text_model` hook (fired by
        // `WidgetArena::insert_dyn`) needs the production text-model
        // registry factory installed — otherwise caret/IME plumbing
        // panics against the Noop registry. Same precedent as the
        // `openapp-widget` seam tests.
        openapp_text::install_default_text_model_registry_factory();

        let center = openapp_geo::space::Point::new(5.0, 5.0);

        // (1) Plain Left-click — NOT a context-menu trigger; must reach
        //     the focus arm (request_focus).
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("hi"))).build();
        let plain_left = openapp_platform::input_recipe::MouseDown {
            pos: center,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        let (res, focus) = handle_and_observe_focus(field, &plain_left);
        assert_eq!(
            res,
            EventResult::Handled,
            "plain left-click is Handled (click-to-focus)"
        );
        assert!(
            focus.is_some(),
            "plain left-click MUST reach the focus arm (request_focus); \
             got focus_request = None. If this is RED, the macOS Ctrl+Left \
             arm lost its `&& modifiers.ctrl` guard and now swallows ALL \
             left-clicks into handle_right_click_v0_1 (ARCHITECTURE.md §5.1 \
             trigger normalization violated)."
        );

        // (2) Ctrl+Left-click — normalizes to the context-menu trigger;
        //     must NOT reach the focus arm.
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("hi"))).build();
        let ctrl_left = openapp_platform::input_recipe::MouseDown {
            pos: center,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE.with_ctrl(true),
            click_count: 1,
        }
        .build();
        let (res, focus) = handle_and_observe_focus(field, &ctrl_left);
        assert_eq!(
            res,
            EventResult::Handled,
            "macOS Ctrl+Left-click is Handled via handle_right_click_v0_1 \
             (default context_menu present)"
        );
        assert!(
            focus.is_none(),
            "macOS Ctrl+Left-click MUST normalize to the context-menu path \
             (handle_right_click_v0_1), NOT the focus arm; focus_request \
             must stay None"
        );

        // (3) Right-click — the canonical trigger; same menu path.
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("hi"))).build();
        let right = openapp_platform::input_recipe::MouseDown {
            pos: center,
            button: MouseButton::Right,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        let (res, focus) = handle_and_observe_focus(field, &right);
        assert_eq!(
            res,
            EventResult::Handled,
            "right-click is Handled via handle_right_click_v0_1"
        );
        assert!(
            focus.is_none(),
            "right-click MUST reach the context-menu path, not the focus arm"
        );
    });
}
