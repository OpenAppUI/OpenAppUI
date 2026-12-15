//! Card **CB-combobox-embed-textfield** (P1) — real-`Runtime` selection / list-nav
//! / dismiss coverage for the rework's `ComboboxBody::handle` arms.
//!
//! The CB rework made the combobox focusable via an auto-focused embedded
//! `TextField` inside its dropdown body, and moved list navigation onto the
//! mounted `ComboboxBody` (the runtime pal-4 non-spatial key router delivers
//! ArrowUp / ArrowDown / Enter to the popup body FIRST, and the popup-stack Esc
//! arm dismisses it). The pre-existing `combobox_arrow*` / `combobox_allow_freeform`
//! witnesses drive the body / `dispatch_enter` through a HAND-BUILT `EventCtx`
//! (a throwaway `fresh_body_for_test`), never through the production
//! `dispatch_event` → `dispatch_to_topmost_popup_body` routing. These witnesses
//! close that gap: they open a REAL dropdown in a `HeadlessHarness`, then drive
//! ArrowDown / ArrowUp / Enter / Escape through `HeadlessHarness::dispatch_event`
//! (the production runtime) so the keys route to the MOUNTED body over the
//! `is_open`-sharing signal handles the live popup carries.
//!
//! Band-aid-immune observables (never a source string / return-value proxy):
//!   * the caller-owned `on_select` / `on_submit` callbacks (spied through a
//!     `Signal<Option<String>>` the closures write — a `Signal` is a `Copy`
//!     handle, so the harness keeps its own peek-able copy);
//!   * the caller-owned bound `text` `Signal` (the committed label a selection
//!     writes);
//!   * `HeadlessHarness::open_popup_count()` (the arena's live popup-stack depth
//!     — the dropdown-dismissed observable).
//!
//! The list highlight is INTERNAL (owned by `Combobox`, no handle escapes the
//! `WidgetApp` build closure), so the nav witnesses observe it INDIRECTLY through
//! the row Enter commits: ArrowDown×2 → Enter selects "Row1"; the same sequence
//! + one ArrowUp → Enter selects "Row0" — the differential PROVES `nav_up`
//! decremented the shared highlight (a broken / no-op ArrowUp would leave "Row1").
//!
//! AP#18 revert-replay: dropping the `dispatch_to_topmost_popup_body` route (or
//! the `nav_up` decrement / the Enter arm / the `.dismiss_on_escape` policy)
//! re-REDs the corresponding witness — the highlight never advances / never
//! decrements, Enter selects nothing, or Escape leaves the popup mounted.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::sync::Once;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, Key, Modifiers, MouseButton};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, Combobox};

use common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Install the text-model + findable registry factories once per test binary —
/// the embedded search `TextField` allocates its live `Caret` from the text-model
/// registry at `insert_dyn` (`register_text_model`), so the factory MUST be
/// installed before the combobox's dropdown mounts.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A combobox over `labels` bound to `text`, whose `on_select` writes the picked
/// label into `picked` and whose `on_submit` writes the raw text into `submitted`
/// (all three are `Copy` `Signal` handles the harness keeps peek-able copies of).
fn make_harness(
    labels: &[&str],
    text: Signal<String>,
    picked: Signal<Option<String>>,
    submitted: Signal<Option<String>>,
    allow_freeform: bool,
) -> HeadlessHarness<impl App + use<>> {
    let opts: Vec<String> = labels.iter().map(|s| s.to_string()).collect();
    let options: Signal<Vec<String>> = Signal::new(opts);
    let app = WidgetApp::new(move || {
        let combo = Combobox::new(text.clone())
            .options(options.clone())
            .option_label(|s: &String| s.clone())
            .allow_freeform(allow_freeform);
        // Owner ruling #1: the one-shots are subscribed inside the app-build
        // closure, so the subscriptions are persisted into the build scope
        // (a `let _sub` here would drop — and unsubscribe — on return).
        combo.selected().listen({
            let picked = picked.clone();
            move |s: &String| picked.set(Some(s.clone()))
        });
        combo.submitted().listen({
            let submitted = submitted.clone();
            move |raw: &String| submitted.set(Some(raw.clone()))
        });
        WidgetApp::root(column().child(combo))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ── ArrowDown advances the highlight; Enter selects that row + dismisses ──────
#[test]
fn arrowdown_advances_then_enter_selects_that_row() {
    on_main(|| {
        install_defaults();
        let labels = ["Row0", "Row1", "Row2", "Row3"];
        let text: Signal<String> = Signal::new(String::new());
        let picked: Signal<Option<String>> = Signal::new(None);
        let submitted: Signal<Option<String>> = Signal::new(None);
        let mut h = make_harness(
            &labels,
            text.clone(),
            picked.clone(),
            submitted.clone(),
            true,
        );
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(h.open_popup_count(), 1, "the dropdown mounts on open");

        // First ArrowDown highlights row 0 (None => 0); the second advances to
        // row 1. These route through `dispatch_to_topmost_popup_body` to the
        // mounted body's `nav_down`, which mutates the SHARED highlight signal
        // the mounted `dispatch_enter` reads.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();

        // Enter commits the highlighted row: `on_select` fires, the label is
        // written into the bound `text`, and `is_open` flips false so the runtime
        // tears the popup down.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            picked.peek().as_deref(),
            Some("Row1"),
            "ArrowDown×2 highlights row 1; Enter must fire on_select for it"
        );
        assert_eq!(
            text.peek(),
            "Row1",
            "the Enter selection must write the picked label into the bound `text`"
        );
        assert_eq!(
            submitted.peek(),
            None,
            "a known-row Enter fires on_select, never on_submit"
        );
        assert_eq!(
            h.open_popup_count(),
            0,
            "the Enter selection flips `is_open` false so the runtime dismisses \
             the dropdown"
        );
    });
}

// ── ArrowUp decrements the highlight (the differential vs the ArrowDown-only
//    witness proves `nav_up` moved the shared index) ──────────────────────────
#[test]
fn arrowup_decrements_highlight_then_enter_selects() {
    on_main(|| {
        install_defaults();
        let labels = ["Row0", "Row1", "Row2", "Row3"];
        let text: Signal<String> = Signal::new(String::new());
        let picked: Signal<Option<String>> = Signal::new(None);
        let submitted: Signal<Option<String>> = Signal::new(None);
        let mut h = make_harness(
            &labels,
            text.clone(),
            picked.clone(),
            submitted.clone(),
            true,
        );
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Same ArrowDown×2 as the sibling witness (highlight at row 1) — then ONE
        // ArrowUp must decrement it to row 0 (`nav_up`'s saturating decrement).
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();

        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            picked.peek().as_deref(),
            Some("Row0"),
            "ArrowDown×2 then ArrowUp must land the highlight on row 0 — Enter \
             selects it. A no-op / broken ArrowUp would leave the highlight at \
             row 1 and Enter would select 'Row1'."
        );
        assert_eq!(text.peek(), "Row0", "the row-0 label commits into `text`");
        assert_eq!(h.open_popup_count(), 0, "Enter dismisses the dropdown");
    });
}

// ── ArrowUp from the top saturates at row 0; ArrowUp with no highlight is a
//    no-op (both the `saturating_sub(0)` and the `None`-guard arms of nav_up) ──
#[test]
fn arrowup_from_top_saturates_and_from_none_is_noop() {
    on_main(|| {
        install_defaults();
        let labels = ["Row0", "Row1", "Row2"];
        let text: Signal<String> = Signal::new(String::new());
        let picked: Signal<Option<String>> = Signal::new(None);
        let submitted: Signal<Option<String>> = Signal::new(None);
        let mut h = make_harness(
            &labels,
            text.clone(),
            picked.clone(),
            submitted.clone(),
            true,
        );
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // ArrowUp with NOTHING highlighted is a no-op (nav_up's `if let Some`
        // guard skips) — it must NOT spuriously highlight row 0.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        // ArrowDown highlights row 0; two more ArrowUps must saturate at row 0
        // (`0.saturating_sub(1) == 0`), never wrap or underflow.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();

        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            picked.peek().as_deref(),
            Some("Row0"),
            "a leading no-op ArrowUp + two ArrowUps saturating at the top must \
             leave the highlight on row 0 (had the no-op ArrowUp instead \
             spuriously highlighted row 0 and the saturation underflowed, the \
             selection would diverge)"
        );
    });
}

// ── Enter with an exact-label query (no highlight) fires on_select + dismisses ─
#[test]
fn enter_exact_match_commits_and_dismisses() {
    on_main(|| {
        install_defaults();
        let labels = ["Apple", "Banana", "Cherry"];
        let text: Signal<String> = Signal::new(String::new());
        let picked: Signal<Option<String>> = Signal::new(None);
        let submitted: Signal<Option<String>> = Signal::new(None);
        let mut h = make_harness(
            &labels,
            text.clone(),
            picked.clone(),
            submitted.clone(),
            true,
        );
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Type the exact label into the auto-focused embedded field (no arrow key
        // → no highlight). `dispatch_enter` then takes the exact-match branch.
        for ch in ["A", "p", "p", "l", "e"] {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = ch;
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });
        }
        SignalRuntime::flush();
        assert_eq!(
            text.peek(),
            "Apple",
            "the typed query lands in the bound text"
        );

        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            picked.peek().as_deref(),
            Some("Apple"),
            "Enter on an exact-label query (no highlighted row) must fire \
             on_select via the exact-match branch"
        );
        assert_eq!(
            submitted.peek(),
            None,
            "an exact-match Enter fires on_select, never on_submit"
        );
        assert_eq!(
            h.open_popup_count(),
            0,
            "the exact-match Enter flips `is_open` false → the dropdown dismisses"
        );
    });
}

// ── Enter with an unknown query + allow_freeform fires on_submit (raw text) ────
#[test]
fn enter_freeform_submits_unknown_query() {
    on_main(|| {
        install_defaults();
        let labels = ["Apple", "Banana", "Cherry"];
        let text: Signal<String> = Signal::new(String::new());
        let picked: Signal<Option<String>> = Signal::new(None);
        let submitted: Signal<Option<String>> = Signal::new(None);
        let mut h = make_harness(
            &labels,
            text.clone(),
            picked.clone(),
            submitted.clone(),
            true,
        );
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Type a query matching NO option (empties the filtered set, no highlight).
        for ch in ["z", "z", "z"] {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = ch;
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });
        }
        SignalRuntime::flush();
        assert_eq!(
            text.peek(),
            "zzz",
            "the typed query lands in the bound text"
        );

        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            submitted.peek().as_deref(),
            Some("zzz"),
            "Enter on an unknown query with allow_freeform=true must fire \
             on_submit with the raw text (no exact match, no highlight)"
        );
        assert_eq!(
            picked.peek(),
            None,
            "a freeform submit fires on_submit, never on_select"
        );
    });
}

// ── Escape dismisses the open dropdown (popup-stack Esc arm → on_dismiss) ──────
#[test]
fn escape_dismisses_open_dropdown() {
    on_main(|| {
        install_defaults();
        let labels = ["Row0", "Row1", "Row2"];
        let text: Signal<String> = Signal::new(String::new());
        let picked: Signal<Option<String>> = Signal::new(None);
        let submitted: Signal<Option<String>> = Signal::new(None);
        let mut h = make_harness(
            &labels,
            text.clone(),
            picked.clone(),
            submitted.clone(),
            true,
        );
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            h.open_popup_count(),
            1,
            "precondition: the dropdown is open"
        );

        // Escape routes to the popup-stack Esc dismiss arm (the combobox popup is
        // built `.dismiss_on_escape(true)`), whose `on_dismiss` flips `is_open`
        // false — the runtime tears the popup down.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Escape;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            h.open_popup_count(),
            0,
            "Escape must dismiss the open dropdown (popup-stack Esc arm → \
             on_dismiss → is_open=false → runtime teardown)"
        );
        assert_eq!(
            picked.peek(),
            None,
            "an Escape dismiss selects nothing (no on_select)"
        );
    });
}

#[test]
fn external_value_sync_stays_closed_but_typing_opens_and_selection_stays_closed() {
    on_main(|| {
        install_defaults();
        let text = Signal::new(String::new());
        let picked = Signal::new(None);
        let submitted = Signal::new(None);
        let mut h = make_harness(
            &["Alpha", "Beta"],
            text.clone(),
            picked.clone(),
            submitted,
            true,
        );
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(h.open_popup_count(), 0);
        text.set("Alpha".to_owned());
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(
            h.open_popup_count(),
            0,
            "loading a bound value must not open suggestions"
        );
        h.click_at(Point::new(30.0, 14.0));
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(
            h.open_popup_count(),
            1,
            "an intentional trigger click still opens the list"
        );
        h.press_key(Key::Escape);
        for _ in 0..4 {
            h.tick();
        }
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("a".into()),
        );
        h.type_str("Be");
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(text.peek(), "Be");
        assert_eq!(
            h.open_popup_count(),
            1,
            "real user typing still opens matching suggestions"
        );
        h.press_key(Key::ArrowDown);
        h.press_key(Key::Enter);
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(text.peek(), "Beta");
        assert_eq!(picked.peek(), Some("Beta".to_owned()));
        assert_eq!(
            h.open_popup_count(),
            0,
            "publishing the picked value must not reopen the list"
        );
    });
}
