//! **hu-12 — seeded random-walk smoke over the real widgets, with invariants.**
//!
//! A smoke hunt used to be run by hand and thrown away. `common::random_walk`
//! makes it a kept, seeded, replayable test: it drives a mounted
//! `HeadlessHarness` through pseudo-random input (click / drag / scroll / type /
//! keys / Cmd-chords / IME compose+commit / resize / theme + reduce-motion
//! flips) generated from a `seed`, checking after every step that the frame
//! converged, that every laid-out widget bound is finite and within the window,
//! and that the published AX tree applies to a live AccessKit consumer — the
//! whole run inside `catch_unwind` so a violation is REPORTED (seed + step
//! script + failing index) instead of aborting.
//!
//! Two arms pin the mechanism to genuine downstream state, never a counter of
//! the driver itself:
//!
//! * **(a) a real showcase root survives 200 steps.** `column[button,
//!   text_field, slider, scroll_area(text rows), menu_button]` is walked for
//!   200 steps (seed `0xC0FFEE`); the report `passed()`, its `failed_step` is
//!   `None`, and it carries all 200 generated steps. This proves the walk does
//!   not false-positive on healthy widgets: 200 mixed gestures leave every
//!   invariant intact.
//!
//! * **(b) a planted out-of-bounds widget is caught at its 7th click, and the
//!   script replays to the same failure.** A root that, after its 7th genuine
//!   click, lays itself out 50 000 px tall (a bound far outside the window) is
//!   walked; the report's `failed_step` is exactly the index of that 7th click
//!   step, and the failure names the out-of-window bound. Feeding the report's
//!   own `steps` back through `replay_steps` on a FRESH mount reproduces the
//!   identical `failed_step` — the seed+script is a faithful reproduction
//!   recipe.
//!
//! AP#18: reverting the production body of `random_walk` / `replay_steps`
//! (restoring the no-op skeleton, keeping this witness) makes every walk return
//! an empty report — so (a)'s `steps.len() == 200` and (b)'s
//! `failed_step == Some(..)` both go RED at their genuine assertions.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E "test(behav_headless_random_walk::)"
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_geo::{Size, WidgetId};
use openapp_platform::event::{EventResult, UiEvent};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};
use openapp_widgets::{button, column, menu_button, scroll_area, text, text_field, Slider};

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use common::random_walk::{random_walk, replay_steps, Invariants, WalkReport};

const WINDOW: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// Prime the process-global accessibility-prefs signal inside a leaked scope so
/// the `MenuButton` paint body has a live handle (the reused
/// `behav_headless_hit_and_focus` idiom).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

// ── (a) A real showcase root ─────────────────────────────────────────────────

/// `column[button, text_field, slider, scroll_area(text rows), menu_button]` —
/// a cross-section of interactive widgets (focusable field, draggable slider, a
/// scroller with overflowing content, a popup trigger). Coordinate-/key-based
/// input drives it without any captured per-instance id.
fn showcase() -> impl Widget {
    let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();

    let mut rows = column();
    for i in 0..12 {
        rows = rows.child(text(format!("row {i}")));
    }
    let scroller = scroll_area(rows);

    let menu = menu_button(MenuDef::new(
        "File",
        vec![
            MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_17.behav_headless_random_walk.rs:95", openapp_signals::Event::new()),
            MenuItem::separator(),
            MenuItem::disabled("Nope"),
        ],
    ));

    column()
        .child(button("Add"))
        .child(field)
        .child(Slider::new(Signal::new(3.0_f32)).range(0.0, 10.0))
        .child(scroller)
        .child(menu)
}

#[test]
fn showcase_root_survives_a_200_step_walk() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            let report: WalkReport = scope.run(|| {
                let mut h = common::mount(WINDOW, showcase);
                // Repaint confinement is opt-out here: resize / theme flips /
                // popups legitimately repaint widely. The finite+in-window
                // bounds, AX-applies and convergence invariants stay on. The
                // tolerance admits the scroll_area's off-viewport rows.
                random_walk(
                    &mut h,
                    0x00C0_FFEE,
                    200,
                    Invariants::all()
                        .repaint_confinement(false)
                        .bounds_tolerance(2_000.0),
                )
            });

            assert!(
                report.passed(),
                "the 200-step showcase walk must leave every invariant intact; \
                 it failed at step {:?}: {:?}\nseed {:#x}",
                report.failed_step,
                report.failure,
                report.seed
            );
            assert_eq!(
                report.failed_step, None,
                "a passing walk has no failed step"
            );
            assert_eq!(
                report.steps.len(),
                200,
                "the report must carry all 200 generated steps"
            );
        });
    });
}

// ── (b) A planted out-of-bounds widget ───────────────────────────────────────

/// The click ordinal after which the planted widget reports an out-of-window
/// bound.
const TRIGGER_CLICK: u32 = 7;
/// The height (logical px) the planted widget lays itself out at once triggered
/// — far beyond any window + tolerance, so the in-window bounds invariant bites.
const OUT_OF_BOUNDS_H: f32 = 50_000.0;

/// A full-window root that counts genuine CLICKS (a `MouseDown` immediately
/// followed by a `MouseUp` with no intervening `MouseMove` — so a drag does NOT
/// count) and, from its `TRIGGER_CLICK`-th click on, lays itself out
/// `OUT_OF_BOUNDS_H` tall. `bounds_snapshot` then reports a rect whose bottom
/// edge is far below the window — the exact violation the walk's in-window
/// bounds invariant exists to catch.
struct PlantedOutOfBounds {
    /// Genuine-click count (reactive: `layout` subscribes, so incrementing it
    /// re-lays-out the widget).
    clicks: Signal<u32>,
    /// Armed by a `MouseDown`, disarmed by a `MouseMove`; a `MouseUp` while
    /// armed is a genuine click.
    armed: Cell<bool>,
}

impl PlantedOutOfBounds {
    fn new() -> Self {
        Self {
            clicks: Signal::new(0),
            armed: Cell::new(false),
        }
    }
}

impl Renderable for PlantedOutOfBounds {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlantedOutOfBounds {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown { .. } => {
                self.armed.set(true);
                EventResult::Handled
            }
            UiEvent::MouseMove { .. } => {
                self.armed.set(false);
                EventResult::Ignored
            }
            UiEvent::MouseUp { .. } => {
                if self.armed.replace(false) {
                    self.clicks.set(self.clicks.peek() + 1);
                }
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn type_name(&self) -> &'static str {
        "PlantedOutOfBounds"
    }

    // The window until the trigger click, then `OUT_OF_BOUNDS_H` tall.
    // Subscribing read — a click that bumps `clicks` re-runs the size door.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let height = if self.clicks.get() >= TRIGGER_CLICK {
            OUT_OF_BOUNDS_H
        } else {
            WINDOW.height
        };
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: WINDOW.width,
            height,
        }))
    }
}

/// The (b) root: the planted widget wrapped in a `column` so the runtime lays
/// it out as a measured LEAF child (a raw widget used directly as the window
/// root is filled to the window by the layout tree and its own `layout` measure
/// is never consulted — as a child it is). The single child fills the window,
/// so every in-window click lands on it.
fn planted_root() -> impl Widget {
    column().child(PlantedOutOfBounds::new())
}

/// The index of the `n`-th (1-based) plain-click step in `steps`, or `None` if
/// there are fewer than `n`.
fn nth_click_index(steps: &[common::random_walk::Step], n: u32) -> Option<usize> {
    let mut seen = 0u32;
    for (i, s) in steps.iter().enumerate() {
        if s.is_click() {
            seen += 1;
            if seen == n {
                return Some(i);
            }
        }
    }
    None
}

#[test]
fn planted_out_of_bounds_is_caught_at_its_seventh_click_and_replays() {
    on_main(|| {
        let inv = Invariants::all()
            .repaint_confinement(false)
            .bounds_tolerance(2_000.0);
        let seed = 0x00B0_0B1E_u64;

        let scope = SignalScope::new();
        let report: WalkReport = scope.run(|| {
            let mut h = common::mount(WINDOW, planted_root);
            random_walk(&mut h, seed, 200, inv)
        });

        // The walk caught a violation.
        let failed = report
            .failed_step
            .expect("the planted out-of-bounds widget must trip the in-window bounds invariant");

        // It is the 7th plain-click step, and the failure names the bad bound.
        let expected = nth_click_index(&report.steps, TRIGGER_CLICK).expect(
            "the 200-step script must contain at least 7 plain clicks before the \
             planted widget can trigger",
        );
        assert_eq!(
            failed, expected,
            "the walk must fail at the 7th click (step {expected}); it failed at \
             {failed}. failure: {:?}",
            report.failure
        );
        assert!(
            report.steps[failed].is_click(),
            "the failing step must itself be a click"
        );
        let failure = report.failure.clone().unwrap_or_default();
        assert!(
            failure.contains("outside") && failure.contains("window"),
            "the failure must name the out-of-window bound; was: {failure:?}"
        );

        // Replay the report's own script on a FRESH mount → same failing step.
        let replay: WalkReport = scope.run(|| {
            let mut h = common::mount(WINDOW, planted_root);
            replay_steps(&mut h, &report.steps, inv)
        });
        assert_eq!(
            replay.failed_step,
            Some(failed),
            "replaying the recorded script must reproduce the SAME failing step \
             (the seed+script is the reproduction recipe); replay failure: {:?}",
            replay.failure
        );
    });
}
