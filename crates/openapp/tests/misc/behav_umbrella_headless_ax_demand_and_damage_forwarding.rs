//! **G80 / Card C2 — BEHAVIORAL witness: the UMBRELLA `openapp::WidgetApp`
//! forwards G75's three headless-harness `App` hooks (and the sibling
//! `advance_intervals` driver the class audit surfaced) to its inner
//! `openapp_widget::WidgetApp`.**
//!
//! ## What this pins
//!
//! GAPS G80 (`CoWriterOA/docs/GAPS.md`): G75 landed three `App`-trait seams —
//! `set_headless_ax_demand` / `headless_ax_publish_count` / `last_damage_rects`
//! — and they work on `openapp_widget`'s own `WidgetApp`. The UMBRELLA
//! `openapp::WidgetApp` is a distinct newtype that forwards a hand-written list
//! of `App` methods to its `inner`; the three new ones were dropped, so over an
//! umbrella app they fell through to the platform trait's DEFAULTS — a no-op
//! setter, `0`, and an empty `Vec`. A consumer measured `ax_publish_count() ==
//! 0` while the runtime underneath built 11, and `last_damage_rects()` returned
//! `[]` which vacuously satisfies every upper-bound assertion. Nothing errored.
//!
//! The class audit (C2) found a FOURTH dropped inner override:
//! `advance_intervals` — the SYNTHETIC-TIME interval driver
//! `HeadlessHarness::advance(delta)` calls beside the already-forwarded
//! `advance_animations`. Note the PRODUCTION interval drive is
//! `about_to_wait → Runtime::advance_intervals(Instant::now())` (a direct
//! Runtime call, unaffected by this trait forward); the `App::advance_intervals`
//! trait method is used ONLY by `HeadlessHarness::advance` to step timers on an
//! explicit synthetic clock. Dropped, an umbrella app's `advance(delta)` ticked
//! animations but the synthetic interval fold fell through to the platform
//! trait's no-op DEFAULT, so an `interval()`/`timeout()` a headless perf/timer
//! test steps with `advance` never fired unless real wall-clock happened to
//! cross its deadline.
//!
//! ## Band-aid-immune observables (all THROUGH the umbrella type)
//!
//! - `ax_publish_count()` under the default (`Inactive`) demand stays `0`
//!   across real keystrokes (nothing is built — the VoiceOver-off steady
//!   state), and under `with_ax_demand(Incremental)` climbs per frame AND
//!   equals the inner runtime's own `ax_publish_build_count_for_test()` — so
//!   the forward is a faithful pass-through, not a lookalike counter. Each arm
//!   cross-checks the keystroke really mutated the field, so "no publish" is
//!   "built nothing", not "nothing happened".
//! - `last_damage_rects()` is NON-EMPTY after a real damaging keystroke edit
//!   (the vacuous-`[]` case the consumer hit), and EQUALS the inner runtime's
//!   `last_damage_rects_for_test()` pass-through.
//! - An APP-REGISTERED `interval()` (armed inside the app body, held for the
//!   app's lifetime) with a period FAR larger than any test wall-clock is fired
//!   by `advance(delta)`'s synthetic-clock fold and by NOTHING else: its action
//!   counter is `0` after a warmup tick loop (wall-clock never crosses the
//!   huge deadline) and `> 0` after `advance`. Because the huge period rules out
//!   the `about_to_wait` real-clock drive, the ONLY path that moves the counter
//!   is the `App::advance_intervals` forward — so this arm isolates that forward
//!   with nothing borrowed from the animation/damage arms.
//!
//! ## AP#18 load-bearing (each forward reds EXACTLY its own arm)
//!
//! Reverting each of the four forwarding methods on `impl App for
//! openapp::WidgetApp` reds the matching arm and ONLY that arm:
//! - `set_headless_ax_demand` + `headless_ax_publish_count` → the two AX arms
//!   (the `Incremental` arm needs both: the demand install to make the runtime
//!   build, and the count forward to observe it).
//! - `last_damage_rects` → the damage arm.
//! - `advance_intervals` → the app-interval arm, and NO other arm — the huge
//!   period means neither the warmup ticks nor `advance`'s own trailing `tick`
//!   (both real-clock `about_to_wait` drives) can fire the interval, so the
//!   counter moves iff the synthetic fold ran. (The earlier caret-blink arm was
//!   RETIRED: its `area < 0.25·window` sliver threshold caught any small
//!   focus/tick damage, so it passed even with `advance_intervals` reverted —
//!   it did not isolate this forward.)
//!
//! ## DO NOT WEAKEN
//!
//! Keep the "field actually changed" cross-checks, keep the inner-runtime
//! pass-through equalities (they are what make a forwarded value faithful
//! rather than a coincidentally-equal reimplementation), do not relax the
//! count arms to `>= 0`, and keep the interval PERIOD hours-large + keep the
//! pre-`advance` counter-is-`0` baseline (it is what proves the fire came from
//! the synthetic fold, not the real-clock `about_to_wait` drive).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use openapp::{column, interval, text, text_field, EditHistory, TextFieldHandle, WidgetApp};
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{HeadlessAxDemand, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::animation::set_reduce_motion_for_test;

// ── on_main singleton-worker serializer (verbatim house idiom). ─────────────

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 1000.0,
    height: 700.0,
};

type FieldHandle = TextFieldHandle<EditHistory<openapp::GapBuffer>>;

/// Build a one-field UMBRELLA app + return `(openapp::WidgetApp, field handle)`.
fn build_umbrella_app() -> (WidgetApp, FieldHandle) {
    set_reduce_motion_for_test(false);
    let builder = text_field(EditHistory::new(openapp::GapBuffer::from(
        "seed".to_string(),
    )));
    let handle = builder.handle();
    let field = builder.build();
    let body = || WidgetApp::root(column().child(text("label")).child(field));
    (WidgetApp::new_once(body), handle)
}

fn field_value(handle: &FieldHandle) -> String {
    handle.text().with(str::to_owned)
}

// ════════════════════════════════════════════════════════════════════════

/// **Through the umbrella: the DEFAULT harness builds NO AX tree on a
/// keystroke.** `ax_publish_count()` stays `0` across real keystrokes — the
/// VoiceOver-off production steady state. Drops to the platform trait default
/// (also `0`) at HEAD, so this arm alone cannot catch the gap; it pins the
/// production default and pairs with the `Incremental` arm below.
#[test]
fn umbrella_default_harness_performs_no_ax_build_across_keystrokes() {
    on_main(|| {
        let (app, handle) = build_umbrella_app();
        let mut h = HeadlessHarness::new(app, WIN);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let snap = h
                .app()
                .inner()
                .runtime(WindowId::MAIN)
                .unwrap()
                .bounds_snapshot_for_test();
            let rect = snap
                .iter()
                .find(|(i, _)| *i == field_id)
                .map(|(_, r)| *r)
                .expect("field must be laid out");
            let c = Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
        };

        assert_eq!(
            h.ax_publish_count(),
            0,
            "G80: the default (Inactive) umbrella harness must build no \
             AccessKit tree through mount + focus"
        );

        let before = field_value(&handle);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "abc";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
                h.tick();
            }
        };
        let after = field_value(&handle);
        assert_ne!(
            before, after,
            "precondition: the keystrokes must have really mutated the field"
        );
        assert_eq!(
            h.ax_publish_count(),
            0,
            "G80: a default-umbrella-harness keystroke must build NO \
             document-scale TreeUpdate; ax_publish_count climbed to {}",
            h.ax_publish_count()
        );
    });
}

/// **Through the umbrella: `with_ax_demand(Incremental)` restores publishing,
/// and `ax_publish_count()` EQUALS the inner runtime's real build counter.**
/// This is the arm the gap fails at HEAD: the dropped `set_headless_ax_demand`
/// forward means the demand never reaches the inner runtime, so no adapter is
/// installed and the dropped `headless_ax_publish_count` forward reads the
/// trait default `0` — while the inner runtime's own counter climbs. The
/// equality kills any "count is a coincidental lookalike" reading.
#[test]
fn umbrella_with_ax_demand_incremental_matches_inner_runtime_count() {
    on_main(|| {
        let (app, handle) = build_umbrella_app();
        let mut h = HeadlessHarness::new(app, WIN).with_ax_demand(HeadlessAxDemand::Incremental);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let snap = h
                .app()
                .inner()
                .runtime(WindowId::MAIN)
                .unwrap()
                .bounds_snapshot_for_test();
            let rect = snap
                .iter()
                .find(|(i, _)| *i == field_id)
                .map(|(_, r)| *r)
                .expect("field must be laid out");
            let c = Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
        };

        let base = h.ax_publish_count();
        let base_runtime = h
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .unwrap()
            .ax_publish_build_count_for_test() as usize;
        assert!(
            base > 0,
            "G80: with an Incremental demand forwarded through the umbrella, \
             the inner runtime builds + forwards a TreeUpdate every frame; \
             warmup should have published at least once (got {base})"
        );
        assert_eq!(
            base, base_runtime,
            "G80: the umbrella's ax_publish_count MUST equal the inner \
             runtime's own build counter — a faithful pass-through, not a \
             re-derived tally"
        );

        let before = field_value(&handle);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "xyz";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
                h.tick();
            }
        };
        let after = field_value(&handle);
        assert_ne!(before, after, "precondition: keystrokes mutated the field");

        let count = h.ax_publish_count();
        let runtime_count = h
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .unwrap()
            .ax_publish_build_count_for_test() as usize;
        assert!(
            count > base,
            "G80: each keystroke frame under Incremental must build a fresh \
             TreeUpdate through the umbrella; count did not climb past {base}"
        );
        assert_eq!(
            count, runtime_count,
            "G80: ax_publish_count stays a faithful pass-through after the edits"
        );
    });
}

/// **Through the umbrella: `last_damage_rects()` is NON-EMPTY after a real
/// damaging keystroke edit** — the exact vacuous-`[]` case the consumer hit,
/// and it EQUALS the inner runtime's own damage set. At HEAD the dropped
/// forward returns the trait default `Vec::new()`, so every upper-bound
/// assertion a damage witness writes passes vacuously.
#[test]
fn umbrella_last_damage_rects_nonempty_after_damaging_edit() {
    on_main(|| {
        let (app, handle) = build_umbrella_app();
        let mut h = HeadlessHarness::new(app, WIN);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let snap = h
                .app()
                .inner()
                .runtime(WindowId::MAIN)
                .unwrap()
                .bounds_snapshot_for_test();
            let rect = snap
                .iter()
                .find(|(i, _)| *i == field_id)
                .map(|(_, r)| *r)
                .expect("field must be laid out");
            let c = Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
        };

        let before = field_value(&handle);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Z";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
                h.tick();
            }
        };
        let after = field_value(&handle);
        assert_ne!(
            before, after,
            "precondition: the keystroke must have really mutated the field, \
             so a non-empty damage set is a REAL edit's damage"
        );

        let rects = h.last_damage_rects();
        assert!(
            !rects.is_empty(),
            "G80 CORE: last_damage_rects() through the umbrella must be \
             NON-EMPTY after a real damaging edit — the vacuous-[] case that \
             silently satisfies every upper-bound damage assertion"
        );

        let runtime_rects = h
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .unwrap()
            .last_damage_rects_for_test();
        assert_eq!(
            rects, runtime_rects,
            "G80: the umbrella's last_damage_rects must be a faithful \
             pass-through of the inner Runtime::last_damage_rects_for_test"
        );
    });
}

/// A period FAR larger than any conceivable test wall-clock: an armed
/// `interval(HUGE_PERIOD, …)` can NEVER be crossed by the real-clock
/// `about_to_wait` drive during warmup ticks or `advance`'s trailing `tick`, so
/// the only thing that can fire it is `advance`'s explicit synthetic-clock fold
/// — the `App::advance_intervals` forward under test. Derived: one hour dwarfs
/// the whole suite's runtime by ~3 orders of magnitude.
const HUGE_PERIOD: Duration = Duration::from_secs(3600);

/// **Class-audit arm — through the umbrella, `advance(delta)` fires an
/// APP-REGISTERED `interval()`, and NOTHING else does.** The app body arms a
/// repeating `interval(HUGE_PERIOD, …)` whose action bumps a shared counter and
/// keeps it armed for the app's lifetime. Two observations isolate the
/// `App::advance_intervals` forward:
///
/// 1. after a warmup tick loop the counter is still `0` — the production
///    interval drive is `about_to_wait → Runtime::advance_intervals(now())`
///    with a REAL clock, and a fast tick loop never crosses an hour-long
///    deadline, so a bare `tick` cannot fire it; and
/// 2. after `advance(HUGE_PERIOD·2)` the counter is `> 0` — `advance` steps a
///    SYNTHETIC clock past the deadline and calls `App::advance_intervals`,
///    which the umbrella must forward to the inner runtime.
///
/// At HEAD-minus-the-forward `advance`'s `self.app.advance_intervals(now)`
/// resolves to the platform trait's no-op DEFAULT; `advance`'s trailing `tick`
/// then drives intervals on the REAL clock (still short of an hour), so the
/// counter stays `0`. This arm borrows nothing from the animation/damage/AX
/// arms — it moves iff the synthetic interval fold ran.
#[test]
fn umbrella_advance_fires_app_registered_interval() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        // Shared observable the interval action increments. Lives on the
        // worker thread alongside the app; the `'static` interval closure
        // captures a clone, the test holds the other end.
        let fires = Rc::new(Cell::new(0usize));
        let fires_for_action = Rc::clone(&fires);

        let body = move || {
            // App code arms a repeating interval inside the window's timer
            // scope (card C1 queues-then-arms it against the MAIN runtime). Its
            // action bumps the shared counter — an observable that can ONLY
            // change when the interval FIRES.
            let handle = interval(HUGE_PERIOD, move || {
                fires_for_action.set(fires_for_action.get() + 1);
            });
            // Keep the interval armed for the app's lifetime: dropping the
            // handle would evict the registry entry (the registry holds only a
            // Weak). A deliberate per-test leak — the process ends at test end.
            std::mem::forget(handle);
            WidgetApp::root(column().child(text("label")))
        };

        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The interval must have actually armed against MAIN — otherwise a
        // "counter never moved" failure would be ambiguous (unarmed vs
        // unforwarded). Reached through the umbrella's `Deref` to the inner
        // runtime.
        assert!(
            h.app()
                .inner()
                .runtime(WindowId::MAIN)
                .unwrap()
                .interval_registry_has_armed_for_test(),
            "precondition: the app-registered interval must be armed on the \
             MAIN runtime (card C1 queue-then-arm) before we can attribute a \
             non-fire to the missing forward"
        );

        // Baseline: warmup ticks drive intervals ONLY through the real-clock
        // `about_to_wait`, which cannot cross an hour-long deadline in a fast
        // loop. If the counter already moved, the arm would be measuring the
        // wall-clock drive, not the synthetic fold — so pin it at 0 first.
        assert_eq!(
            fires.get(),
            0,
            "precondition: a fast headless tick loop must NOT fire an \
             hour-period interval on the real `about_to_wait` clock — the fire \
             this arm attributes to `advance` must come from the synthetic \
             fold alone (counter already at {})",
            fires.get()
        );

        // Advance synthetic time well past the deadline several times. Each
        // `advance` calls `App::advance_intervals(synthetic_now)`, which the
        // umbrella must forward to the inner runtime; with the forward dropped
        // this resolves to the no-op default and the counter never moves.
        for _ in 0..4 {
            h.advance(HUGE_PERIOD * 2);
        }

        assert!(
            fires.get() > 0,
            "G80 (class audit): advancing synthetic time through the umbrella \
             harness must fire the app-registered `interval()` — its action ran \
             {} time(s). With the `advance_intervals` forward dropped, \
             `advance`'s synthetic fold hits the platform no-op default and the \
             trailing real-clock tick is still short of the hour deadline, so \
             the counter stays 0.",
            fires.get()
        );
    });
}
