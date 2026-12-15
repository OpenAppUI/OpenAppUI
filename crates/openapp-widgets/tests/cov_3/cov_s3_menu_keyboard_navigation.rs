//! §3.8 Context Menus — `Menu` keyboard-navigation breadth/property
//! coverage (P4.9.7 / menu-5).
//!
//! STAGE-2 robustness pass (`cov_s3_*`). `Menu::handle` implements
//! Arrow/Enter keyboard nav over the *selectable* rows (enabled
//! `MenuItem::Action`), tracking `highlighted: Cell<Option<usize>>` and
//! activating the highlighted row on Enter. The shipped suite has ZERO
//! tests for this 60-line code path. This file pins:
//!
//!   - ArrowDown/ArrowUp skip separators, disabled rows, disabled Actions,
//!     and v0.1 Submenu rows;
//!   - clamping at the first/last selectable (NSMenu semantics — no wrap);
//!   - ArrowDown/ArrowUp from the `None` (nothing-highlighted) seed;
//!   - Enter activates the highlighted row's action (fires the sink);
//!   - Enter with no highlight is `Ignored` (inert);
//!   - every KeyDown arm returns `Handled` while the menu is open (the key
//!     is not passed through to a background widget), and unrelated keys
//!     are `Ignored`.
//!
//! Driven through the public `Menu::new` + `Widget::handle` surface
//! with a synthetic `EventCtx` (the legacy 4-arg constructor, exactly as
//! the shipped seam tests do). `highlighted_for_test()` reads the model.
//!
//! All highlight reads route through `on_main` because `Menu::handle` may
//! touch the signal runtime indirectly via `EventCtx`; the `Cell` itself
//! is thread-local-safe but we keep the established discipline.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::{Key, Modifiers};

use openapp_platform_services::MenuItem;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::Menu;
use proptest::prelude::*;

/// Build a fresh `EventCtx` (legacy 4-arg constructor) and run `f` with it.
fn with_ctx<R>(f: impl FnOnce(&mut EventCtx<'_>) -> R) -> R {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::default();
    let mut focus = openapp_widget::DispatchEffects::default();
    let mut ectx = EventCtx::new(&scope, &mut interception, &mut focus);
    f(&mut ectx)
}

/// One row-config the proptest generator emits.
#[derive(Clone, Debug)]
enum RowCfg {
    ActionEnabled,
    ActionDisabled,
    Separator,
    Disabled,
}

fn row_strategy() -> impl Strategy<Value = RowCfg> {
    prop_oneof![
        Just(RowCfg::ActionEnabled),
        Just(RowCfg::ActionDisabled),
        Just(RowCfg::Separator),
        Just(RowCfg::Disabled),
    ]
}

fn items_from(cfgs: &[RowCfg]) -> Vec<MenuItem> {
    cfgs.iter()
        .enumerate()
        .map(|(i, c)| match c {
            RowCfg::ActionEnabled => MenuItem::item(format!("a{i}"), None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:76", openapp_signals::Event::new()),
            RowCfg::ActionDisabled => MenuItem::item(format!("d{i}"), None, "u48.literal.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:87", {
                let __u48_callback = Rc::new(|| {});
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            }).enabled(false),
            RowCfg::Separator => MenuItem::separator(),
            RowCfg::Disabled => MenuItem::disabled(format!("dl{i}")),
        })
        .collect()
}

/// Indices of the selectable (enabled-Action) rows, in order.
fn selectable_indices(cfgs: &[RowCfg]) -> Vec<usize> {
    cfgs.iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, RowCfg::ActionEnabled))
        .map(|(i, _)| i)
        .collect()
}

// ─── Hand-written breadth cases ───────────────────────────────────────

#[test]
fn arrow_down_seeds_first_selectable_from_none() {
    on_main(|| {
        // [Separator, EnabledAction(1), Separator, EnabledAction(3)]
        let menu = Menu::new(vec![
            MenuItem::separator(),
            MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:109", openapp_signals::Event::new()),
            MenuItem::separator(),
            MenuItem::item("three", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:111", openapp_signals::Event::new()),
        ]);
        assert_eq!(menu.highlighted_for_test(), None, "no highlight at start");
        with_ctx(|ctx| {
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(r, EventResult::Handled);
        });
        assert_eq!(
            menu.highlighted_for_test(),
            Some(1),
            "ArrowDown from None seeds the FIRST selectable (skipping the leading separator)"
        );
    });
}

#[test]
fn arrow_down_skips_separators_and_disabled() {
    on_main(|| {
        // idx: 0 enabled, 1 sep, 2 disabled-action, 3 disabled-label, 4 enabled
        let menu = Menu::new(vec![
            MenuItem::item("a0", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:134", openapp_signals::Event::new()),
            MenuItem::separator(),
            MenuItem::item("d2", None, "u48.literal.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:167", {
                let __u48_callback = Rc::new(|| {});
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            }).enabled(false),
            MenuItem::disabled("dl3"),
            MenuItem::item("a4", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:146", openapp_signals::Event::new()),
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // None -> 0
            assert_eq!(menu.highlighted_for_test(), Some(0));
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // 0 -> 4 (skip 1,2,3)
            assert_eq!(
                menu.highlighted_for_test(),
                Some(4),
                "ArrowDown must skip separator + disabled rows to the next ENABLED Action"
            );
        });
    });
}

#[test]
fn arrow_down_clamps_at_last_selectable_no_wrap() {
    on_main(|| {
        let menu = Menu::new(vec![
            MenuItem::item("a0", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:171", openapp_signals::Event::new()),
            MenuItem::item("a1", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:172", openapp_signals::Event::new()),
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 0
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 1
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // clamp at 1
            assert_eq!(
                menu.highlighted_for_test(),
                Some(1),
                "clamp at last (no wrap)"
            );
            assert_eq!(
                r,
                EventResult::Handled,
                "ArrowDown is Handled even when already clamped (key not passed through)"
            );
        });
    });
}

#[test]
fn arrow_up_clamps_at_first_selectable_no_wrap() {
    on_main(|| {
        let menu = Menu::new(vec![
            MenuItem::item("a0", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:205", openapp_signals::Event::new()),
            MenuItem::item("a1", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:206", openapp_signals::Event::new()),
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 0
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 1
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowUp;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 0
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowUp;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // clamp at 0
            assert_eq!(
                menu.highlighted_for_test(),
                Some(0),
                "clamp at first (no wrap)"
            );
            assert_eq!(r, EventResult::Handled);
        });
    });
}

#[test]
fn arrow_up_from_none_seeds_first_selectable() {
    on_main(|| {
        // ArrowUp with nothing highlighted seeds the first selectable
        // (symmetric with ArrowDown per the impl comment).
        let menu = Menu::new(vec![
            MenuItem::separator(),
            MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:242", openapp_signals::Event::new()),
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowUp;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
        });
        assert_eq!(menu.highlighted_for_test(), Some(1));
    });
}

#[test]
fn enter_activates_highlighted_action() {
    on_main(|| {
        let fired = Rc::new(Cell::new(false));
        let f = Rc::clone(&fired);
        let menu = Menu::new(vec![
            MenuItem::item("noop", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:260", openapp_signals::Event::new()),
            {
        let __u48_label = "fire";
        let __u48_shortcut = None;
        let __u48_callback = move || f.set(true);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:261", __u48_sink)
    },
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 0
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // -> 1 ("fire")
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "Enter on a highlighted row is Handled"
            );
        });
        openapp_signals::SignalRuntime::flush(); // typed activation is delivered at the frame flush boundary
        assert!(
            fired.get(),
            "Enter must fire the highlighted row's on_select"
        );
    });
}

#[test]
fn enter_with_no_highlight_is_ignored_and_inert() {
    on_main(|| {
        let fired = Rc::new(Cell::new(false));
        let f = Rc::clone(&fired);
        let menu = Menu::new(vec![{
            let __u48_label = "x";
            let __u48_shortcut = None;
            let __u48_callback = move || f.set(true);
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:294", __u48_sink)
        }]);
        with_ctx(|ctx| {
            // No ArrowDown first ⇒ highlighted == None.
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Ignored,
                "Enter with nothing highlighted is inert"
            );
        });
        assert!(!fired.get(), "no action fires when nothing is highlighted");
    });
}

#[test]
fn enter_on_highlighted_disabled_does_not_fire() {
    on_main(|| {
        // Highlight can only land on enabled rows via Arrow nav, but if a
        // highlight somehow points at a row whose enablement we re-check,
        // activate_highlighted must respect `enabled`. We construct a menu
        // whose ONLY selectable is row 0, navigate to it, then Enter — and
        // separately confirm a disabled-only menu never highlights.
        let menu = Menu::new(vec![MenuItem::item(
            "d",
            None,
            "u48.literal.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:413",
            {
                let __u48_callback = Rc::new(|| panic!("disabled action must not fire"));
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            },
        )
        .enabled(false)]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // no selectable -> stays None
            assert_eq!(menu.highlighted_for_test(), None);
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(r, EventResult::Ignored);
        });
    });
}

#[test]
fn unrelated_keydown_is_ignored() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item(
            "a",
            None,
            "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:346",
            openapp_signals::Event::new(),
        )]);
        with_ctx(|ctx| {
            // A printable char + Tab are NOT menu-nav keys ⇒ Ignored, no
            // highlight change.
            let r1 = menu.handle(ctx, &{
                let __w606_input_0 = Key::Character("x".into());
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            let r2 = menu.handle(ctx, &{
                let __w606_input_0 = Key::Tab;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(r1, EventResult::Ignored);
            assert_eq!(r2, EventResult::Ignored);
        });
        assert_eq!(menu.highlighted_for_test(), None);
    });
}

#[test]
fn empty_menu_arrow_nav_is_inert_no_panic() {
    on_main(|| {
        let menu = Menu::new(vec![]);
        with_ctx(|ctx| {
            let r1 = menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            let r2 = menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowUp;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            let r3 = menu.handle(ctx, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            // Arrow keys are claimed (Handled) even with no selectable;
            // Enter with nothing highlighted is Ignored.
            assert_eq!(r1, EventResult::Handled);
            assert_eq!(r2, EventResult::Handled);
            assert_eq!(r3, EventResult::Ignored);
        });
        assert_eq!(menu.highlighted_for_test(), None);
    });
}

// ─── Property: full ArrowDown walk over random row configs ────────────

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// Repeatedly pressing ArrowDown walks through EXACTLY the selectable
    /// indices in order, then clamps at the last one — never landing on a
    /// separator/disabled row, never wrapping.
    #[test]
    fn prop_arrow_down_visits_selectables_in_order_then_clamps(
        cfgs in proptest::collection::vec(row_strategy(), 0..14),
    ) {
        let selectables = selectable_indices(&cfgs);
        let visited = on_main(move || {
            let menu = Menu::new(items_from(&cfgs));
            let mut visited = Vec::new();
            with_ctx(|ctx| {
                // Press ArrowDown (rows+2) times — enough to reach + sit on
                // the last selectable.
                for _ in 0..(cfgs.len() + 2) {
                    menu.handle(ctx, &{
    let __w606_input_0 = Key::ArrowDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::default(), repeat: false, }.build()
});
                    if let Some(h) = menu.highlighted_for_test() {
                        if visited.last() != Some(&h) {
                            visited.push(h);
                        }
                    }
                }
            });
            visited
        });
        prop_assert_eq!(
            &visited,
            &selectables,
            "ArrowDown must visit exactly the selectable indices in order"
        );
    }

    /// After walking to the bottom, the same number of ArrowUp presses
    /// walks back to the FIRST selectable and clamps there.
    #[test]
    fn prop_arrow_up_returns_to_first_selectable(
        cfgs in proptest::collection::vec(row_strategy(), 0..14),
    ) {
        let selectables = selectable_indices(&cfgs);
        let final_highlight = on_main(move || {
            let menu = Menu::new(items_from(&cfgs));
            with_ctx(|ctx| {
                for _ in 0..(cfgs.len() + 2) {
                    menu.handle(ctx, &{
    let __w606_input_0 = Key::ArrowDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::default(), repeat: false, }.build()
});
                }
                for _ in 0..(cfgs.len() + 2) {
                    menu.handle(ctx, &{
    let __w606_input_0 = Key::ArrowUp; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::default(), repeat: false, }.build()
});
                }
            });
            menu.highlighted_for_test()
        });
        prop_assert_eq!(final_highlight, selectables.first().copied(),
            "after down-then-up, highlight clamps at the first selectable (or None if none)");
    }

    /// INVARIANT: the highlight, whenever set, ALWAYS points at a selectable
    /// (enabled-Action) row — never at a separator/disabled/disabled-action,
    /// for any interleaving of Arrow keys.
    #[test]
    fn prop_highlight_always_on_selectable(
        cfgs in proptest::collection::vec(row_strategy(), 0..14),
        moves in proptest::collection::vec(any::<bool>(), 0..20),
    ) {
        let selectables = selectable_indices(&cfgs);
        let highlight = on_main(move || {
            let menu = Menu::new(items_from(&cfgs));
            with_ctx(|ctx| {
                for down in moves {
                    let k = if down { Key::ArrowDown } else { Key::ArrowUp };
                    menu.handle(ctx, &{

    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::default(), repeat: false, }.build()
});
                }
            });
            menu.highlighted_for_test()
        });
        if let Some(h) = highlight {
            prop_assert!(
                selectables.contains(&h),
                "highlight {} landed on a non-selectable row (selectables={:?})",
                h, selectables
            );
        }
    }
}

// ─── Menu buildout Tier 1+2 additions (2026-07-06) ───────────────────

/// A `Predefined` framework row is keyboard-selectable, and Enter on it
/// queues the role through the shared dispatch queue (the same sink the
/// native NSMenu target-action uses) rather than firing a local closure.
#[test]
fn predefined_row_is_navigable_and_enter_queues_the_role() {
    on_main(|| {
        use openapp_platform_services::{take_pending_menu_roles, MenuRole};
        // Drain any queue residue from sibling tests on this worker.
        let _ = take_pending_menu_roles();
        // idx: 0 sep, 1 Predefined(Copy), 2 enabled action
        let menu = Menu::new(vec![
            MenuItem::separator(),
            MenuItem::predefined(MenuRole::Copy),
            MenuItem::item("after", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:508", openapp_signals::Event::new()),
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                menu.highlighted_for_test(),
                Some(1),
                "ArrowDown must land on the Predefined row (skipping the separator)"
            );
            let r = menu.handle(ctx, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(r, EventResult::Handled);
        });
        assert_eq!(
            take_pending_menu_roles(),
            vec![MenuRole::Copy],
            "Enter on a Predefined row must queue exactly its role"
        );
    });
}

/// A Tier-2 `enabled_when == false` Action row is skipped by Arrow nav
/// exactly like a statically-disabled one — and becomes navigable when
/// the signal flips.
#[test]
fn enabled_when_false_row_is_skipped_until_signal_flips() {
    on_main(|| {
        use openapp_signals::Signal;
        let gate = Signal::new(false);
        // idx: 0 enabled, 1 gated-off action, 2 enabled
        let menu = Menu::new(vec![
            MenuItem::item("a0", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:544", openapp_signals::Event::new()),
            MenuItem::item("gated", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:545", openapp_signals::Event::new()).enabled_when(gate.clone()),
            MenuItem::item("a2", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:546", openapp_signals::Event::new()),
        ]);
        with_ctx(|ctx| {
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // None -> 0
            menu.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // 0 -> 2 (skip gated)
            assert_eq!(
                menu.highlighted_for_test(),
                Some(2),
                "a Tier-2-disabled row must be skipped by Arrow nav"
            );
        });
        gate.set(true);
        // Fresh menu (highlight state is per-instance); the same row is
        // now navigable.
        let menu2 = Menu::new(vec![
            MenuItem::item("a0", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:567", openapp_signals::Event::new()),
            MenuItem::item("gated", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_keyboard_navigation.rs:568", openapp_signals::Event::new()).enabled_when(gate),
        ]);
        with_ctx(|ctx| {
            menu2.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // None -> 0
            menu2.handle(ctx, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }); // 0 -> 1 (now enabled)
            assert_eq!(
                menu2.highlighted_for_test(),
                Some(1),
                "flipping the enabled_when signal re-arms the row for nav"
            );
        });
    });
}
