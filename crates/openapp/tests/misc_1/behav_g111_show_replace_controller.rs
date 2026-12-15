//! G111 — `FindBarController::show_replace` / `show_find`: the programmatic
//! doors into the find bar's replace / find modes, plus the two consumer
//! traps the card calls out.
//!
//! Before G111 the ONLY way into replace mode was the bar's own disclosure
//! chevron or the runtime's ⌥⌘F chord; a menu row (*Edit ▸ Find and
//! Replace…*) that called `show()` opened the bar in FIND mode, and the
//! consumer could not bind ⌥⌘F itself because that chord is RESERVED by the
//! runtime's key dispatcher. `show_replace()` closes that gap.
//!
//! These are BEHAVIORAL witnesses driven entirely through the public
//! `FindBarController` surface + the runtime's real key dispatcher (via
//! [`HeadlessHarness`]). They read the surfaced bar's mode through the
//! __test-support [`openapp_widget::runtime::FindBarView::is_replace_mode`]
//! (which reads the trait's semantic `is_replace_mode`, never derived
//! geometry), so an AP#18 revert of the drain wiring fails them on the
//! ASSERTION, not a compile error.
//!
//! Pinned invariants:
//!   * `show_replace()` surfaces the bar in REPLACE mode after ONE dispatched
//!     event (and is idempotent on an already-replace bar).
//!   * `show_find()` surfaces in FIND mode and FORCES find mode on an open
//!     replace bar.
//!   * TRAP 1 (drain-on-event): a queued command is drained on the next
//!     DISPATCHED EVENT, not on a `tick()` — two ticks leave the bar
//!     unsurfaced; one neutral `MouseMove` surfaces it.
//!   * The reserved SURFACE chords are exactly ⌘F (find) and ⌥⌘F (replace);
//!     other plausible chords do NOT surface the bar (so the consumer may
//!     bind them).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp::{column, text_field, EditHistory, FindBarController, WidgetApp, WindowId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, Point};

use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp::install_default_factories();
    });
}

/// Build a harness over a single findable `TextField` document, ticked to a
/// laid-out steady state with the document focused as the find target.
fn harness_with_focused_doc() -> HeadlessHarness<WidgetApp> {
    install_defaults();
    let doc = text_field(EditHistory::new(openapp::GapBuffer::from(
        "alpha beta gamma".to_string(),
    )))
    .build();
    let body = move || WidgetApp::root(column().child(doc));
    let app = WidgetApp::new_once(body);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    // Focus the document so the runtime records it as the ⌘F find target.
    let _ = harness.click_at(Point::new(20.0, 20.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

/// `None` → no bar surfaced; `Some(replace)` → bar surfaced, `replace` is its
/// mode. Reads the bar through the runtime's __test-support view.
fn bar_mode(harness: &mut HeadlessHarness<WidgetApp>) -> Option<bool> {
    harness
        .app_mut()
        .inner_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("runtime for MAIN")
        .find_bar_view()
        .map(|v| v.is_replace_mode())
}

#[test]
fn show_replace_surfaces_bar_in_replace_mode_after_one_event() {
    on_main(|| {
        let mut harness = harness_with_focused_doc();
        let controller = FindBarController::for_window(WindowId::MAIN);

        assert_eq!(bar_mode(&mut harness), None, "no bar before show_replace");

        controller.show_replace();
        // ONE dispatched event drains the queued ShowReplace command.
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };

        assert_eq!(
            bar_mode(&mut harness),
            Some(true),
            "show_replace() surfaces the bar in REPLACE mode after one dispatched event",
        );
    });
}

#[test]
fn show_find_surfaces_bar_in_find_mode() {
    on_main(|| {
        let mut harness = harness_with_focused_doc();
        let controller = FindBarController::for_window(WindowId::MAIN);

        controller.show_find();
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };

        assert_eq!(
            bar_mode(&mut harness),
            Some(false),
            "show_find() surfaces the bar in FIND mode (row 1 only)",
        );
    });
}

#[test]
fn show_find_forces_find_mode_on_an_open_replace_bar() {
    on_main(|| {
        let mut harness = harness_with_focused_doc();
        let controller = FindBarController::for_window(WindowId::MAIN);

        controller.show_replace();
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };
        assert_eq!(
            bar_mode(&mut harness),
            Some(true),
            "precondition: replace bar open"
        );

        // show_find on an open replace bar toggles it back to find mode.
        controller.show_find();
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };
        assert_eq!(
            bar_mode(&mut harness),
            Some(false),
            "show_find() forces find mode on an already-open replace bar",
        );
    });
}

#[test]
fn show_replace_is_idempotent_on_an_open_replace_bar() {
    on_main(|| {
        let mut harness = harness_with_focused_doc();
        let controller = FindBarController::for_window(WindowId::MAIN);

        controller.show_replace();
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };
        assert_eq!(
            bar_mode(&mut harness),
            Some(true),
            "first show_replace → replace"
        );

        // A second show_replace must NOT toggle replace back off.
        controller.show_replace();
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };
        assert_eq!(
            bar_mode(&mut harness),
            Some(true),
            "a repeated show_replace() leaves the bar in replace mode (idempotent)",
        );
    });
}

/// TRAP 1 — queued commands drain on the next DISPATCHED EVENT, not on a
/// `tick()`. A bare `tick()` (which advances zero time and dispatches no
/// event) does NOT drain the queue; one neutral `MouseMove` does.
#[test]
fn queued_show_replace_drains_on_event_not_tick() {
    on_main(|| {
        let mut harness = harness_with_focused_doc();
        let controller = FindBarController::for_window(WindowId::MAIN);

        controller.show_replace();

        // Two ticks: paint/idle frames, no event dispatch → NOT drained.
        harness.tick();
        harness.tick();
        assert_eq!(
            bar_mode(&mut harness),
            None,
            "TRAP: two ticks do NOT drain the queued ShowReplace (no event dispatched)",
        );

        // One neutral MouseMove IS a dispatched event → drains the queue.
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = harness.mouse_move(Point::new(5.0, 5.0));
        };
        assert_eq!(
            bar_mode(&mut harness),
            Some(true),
            "one dispatched MouseMove drains ShowReplace → replace-mode bar",
        );
    });
}

/// The reserved SURFACE chords are EXACTLY ⌘F (find) and ⌥⌘F (replace).
/// Every other plausible chord leaves the bar unsurfaced, so the consumer is
/// free to bind them (e.g. to its own *Find and Replace…* row).
#[test]
fn reserved_surface_chords_are_exactly_cmd_f_and_cmd_opt_f() {
    on_main(|| {
        let mut harness = harness_with_focused_doc();

        // ⌘F surfaces in find mode.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = "f";
            let __w606_input_1 = false;
            let __w606_input_2 = false;
            let c: &str = __w606_input_0;
            let alt: bool = __w606_input_1;
            let shift: bool = __w606_input_2;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(alt)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        });
        harness.tick();
        assert_eq!(
            bar_mode(&mut harness),
            Some(false),
            "⌘F is reserved: surfaces the bar in FIND mode",
        );
        // Close (⌘F toggles closed).
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = "f";
            let __w606_input_1 = false;
            let __w606_input_2 = false;
            let c: &str = __w606_input_0;
            let alt: bool = __w606_input_1;
            let shift: bool = __w606_input_2;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(alt)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        });
        harness.tick();
        assert_eq!(bar_mode(&mut harness), None, "⌘F toggles the bar closed");

        // ⌥⌘F surfaces in replace mode.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = "f";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let c: &str = __w606_input_0;
            let alt: bool = __w606_input_1;
            let shift: bool = __w606_input_2;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(alt)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        });
        harness.tick();
        assert_eq!(
            bar_mode(&mut harness),
            Some(true),
            "⌥⌘F is reserved: surfaces the bar in REPLACE mode",
        );
        // Close.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = "f";
            let __w606_input_1 = true;
            let __w606_input_2 = false;
            let c: &str = __w606_input_0;
            let alt: bool = __w606_input_1;
            let shift: bool = __w606_input_2;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(alt)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        });
        harness.tick();
        assert_eq!(bar_mode(&mut harness), None, "⌥⌘F toggles the bar closed");

        // Non-reserved chords must NOT surface the bar (free for the consumer).
        // ⇧⌘F, ⌥F (no cmd), plain "f", ⌘R.
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = "f";
            let __w606_input_1 = false;
            let __w606_input_2 = true;
            let c: &str = __w606_input_0;
            let alt: bool = __w606_input_1;
            let shift: bool = __w606_input_2;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(alt)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        }); // ⇧⌘F
        harness.tick();
        assert_eq!(bar_mode(&mut harness), None, "⇧⌘F does NOT surface the bar");

        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_alt(true),
                repeat: false,
            }
            .build(),
        ); // ⌥F, no cmd/accel
        harness.tick();
        assert_eq!(
            bar_mode(&mut harness),
            None,
            "⌥F (no cmd) does NOT surface the bar"
        );

        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        ); // plain "f"
        harness.tick();
        assert_eq!(
            bar_mode(&mut harness),
            None,
            "plain 'f' does NOT surface the bar"
        );

        let _ = harness.dispatch_event(&{
            let __w606_input_0 = "r";
            let __w606_input_1 = false;
            let __w606_input_2 = false;
            let c: &str = __w606_input_0;
            let alt: bool = __w606_input_1;
            let shift: bool = __w606_input_2;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(alt)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        }); // ⌘R
        harness.tick();
        assert_eq!(bar_mode(&mut harness), None, "⌘R does NOT surface the bar");
    });
}
