//! **Phase 6.3 (phase6.3-PickersVisualControls) — `TimePicker` hour-increment
//! BEHAVIORAL witness (p63-04).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Greened by phase6.3-PickersVisualControls p63-04 (time-picker). This file
//! was authored as a SOURCE-PRESENCE `spec_red` in planning (the `TimePicker`
//! type did not exist on base ref `b6253acc`, so a constructing behavioral RED
//! could not compile). The execution maker UPGRADED it to the compilable
//! band-aid-immune behavioral gate the moment the symbols linked, per the card's
//! BEHAVIORAL deliverable + the INDEX greenfield-witness note.
//!
//! ## What this file pins now
//!
//! 1. **The band-aid-immune SOURCE-PRESENCE Guard** (`time_picker_type_and_
//!    hour_tick_write_site_present`): the production `time_picker.rs` source
//!    contains `pub struct TimePicker`, `pub struct Time`, an `hour` field,
//!    `apply_hour_tick`, a real `value.set(` write, AND a wraparound modulus
//!    token (`% 24` | `% cycle` | `rem_euclid(`). This is the write-site /
//!    modulus pin the card names as this file's UNIQUE gate (the three
//!    re-export surfaces are the canonical dual-pin of the sibling
//!    `seam_p63_time_picker_dual_reexport.rs`, NOT duplicated here per the
//!    de-dup note). A stub whose `handle()` returns `Handled` without
//!    `value.set(` fails the write pin; a plain NumberField-style SATURATING
//!    clamp (no `%`-modulus, no `rem_euclid`, stuck at 23) fails the modulus
//!    pin.
//!
//! 2. **The BEHAVIORAL increment + wraparound arms**: dispatch a PRODUCTION
//!    `UiEvent::Scroll` over the hour segment through `TimePicker::handle()` and
//!    assert the bound `Signal<Time>` moves: `hour 10 → 11`, and (the
//!    Time-specific delta from NumberField's saturating clamp) `hour 23 → 0`
//!    wraparound. The `on_change` spy captures the new value — a real
//!    `Rc<RefCell<Vec<Time>>>` payload buffer, NOT a return-value / trace /
//!    `NextWake` proxy.
//!
//! ## SELF-MANAGING (REACTIVE-SWAP P0)
//!
//! `TimePicker` reads its `value` signal in its OWN `paint`/`handle` (the
//! radio.rs idiom), NOT via a `dynamic()`/`show` reactive node — the prod
//! subtree-swap queue is dead on the real mount path. This witness drives the
//! self-managed path (NO `finalize()` call) so a green here is a green on the
//! PROD path. The hour segment's hit-rect is primed via `paint_into_mock`
//! (the established prime-via-paint idiom), then a `Scroll` is dispatched at the
//! segment center through the real `handle()`.
//!
//! ## AP#18 revert-replay (greens-on-mechanism)
//!   - Reverting `self.value.set(next)` in `apply_hour_tick` makes
//!     `value.peek().hour` stay `10` → re-REDs `hour_scroll_increments_signal`.
//!   - Reverting the `rem_euclid(24)` / `% 24` wraparound makes the `hour = 23`
//!     arm saturate at `23` instead of wrapping to `0` → re-REDs
//!     `hour_scroll_wraps_23_to_0`.
//!   - Both reverts also re-RED the source-presence Guard's write / modulus pin.
//!
//! ## DO NOT
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT weaken/invert its
//! assertions. Registry:
//! docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_platform::Modifiers;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, UiEvent, Widget};

// `Time` = the small framework wall-clock value (hour/minute/second) the widget
// binds — NOT the i18n `DateTime` (private fields, no h/m/s accessors).
// `time_picker` is the documented free-fn constructor; `TimePicker` the builder
// type.
use openapp_widgets::{time_picker, Time, TimePicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A surface comfortably fitting a two/three-segment field-selector row.
const SURFACE_W: f32 = 132.0;
const SURFACE_H: f32 = 28.0;

fn fixture_local_point(
    source: &openapp_signals::Signal<Option<Rect>>,
    local: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> Point {
    let owner = openapp_widget::GeometryBounds::default();
    let _binding = openapp_widget::GeometryMount::bounds(&owner).bind(source.read_only());
    owner.to_committed(local)
}

fn surface_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

/// A `Scroll` event at `pos` with vertical delta `dy` (`dy > 0` = "up" = `+1`).
fn scroll_at(pos: Point, dy: f32) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos,
        delta_x: 0.0,
        delta_y: dy,
        modifiers: Modifiers::default(),
    }
}

/// Dispatch `event` to `tp.handle(..)` through a real (legacy 3-param)
/// `EventCtx` inside a live `SignalScope` (the established dispatch idiom —
/// `behav_scrollbar_mode_gate.rs:271`). No popup queue (TimePicker opens none),
/// no `finalize()` (the self-managed prod path).
fn dispatch(
    scope: &SignalScope,
    tp: &TimePicker,
    event: UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        tp.handle(&mut ctx, &event)
    })
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL — a Scroll over the hour segment increments the bound
// Signal<Time>'s hour (10 → 11) AND fires on_change with the new value.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hour_scroll_increments_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));

            // Capture on_change payloads in a real buffer (NOT a return-value
            // proxy).
            let (seen, _watch) = common::watch_changes(&value);
            let mut tp = time_picker(value.clone());

            // Prime the hour-segment hit-rect via paint (self-managed: the
            // widget reads `value.get()` in its own paint — NO finalize).
            let _geometry_tp_0 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let hour_rect = tp.hour_segment_rect_for_test();
            assert!(
                hour_rect.size.width > 0.0,
                "p63-04 — the hour segment must have a non-empty cached rect after paint"
            );
            let center = fixture_local_point(
                &_geometry_tp_0,
                openapp_geo::space::Point::new(
                    hour_rect.origin.x + hour_rect.size.width * 0.5,
                    hour_rect.origin.y + hour_rect.size.height * 0.5,
                ),
            );

            // Dispatch a real +1 Scroll over the hour segment through handle().
            let result = dispatch(&scope, &tp, scroll_at(center, 1.0));
            assert_eq!(
                result,
                EventResult::Handled,
                "p63-04 — a Scroll over the hour segment must be Handled"
            );

            // (1) The bound signal moved 10 → 11 — the real `value.set(..)`
            // write in `apply_hour_tick` (AP#18: reverting it freezes at 10).
            assert_eq!(
                value.peek().hour,
                11,
                "p63-04 — Scroll(+1) over the hour segment increments the bound \
                 Signal<Time>'s hour 10 → 11. If still 10, the `value.set` was \
                 reverted (AP#18)."
            );
            // The other fields are preserved (`..cur` recompose).
            assert_eq!(
                value.peek().minute,
                30,
                "p63-04 — the hour tick preserves the minute field"
            );

            // (2) on_change fired exactly once with the new value.
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![Time::from_hms(11, 30, 0)],
                "p63-04 — on_change fires once with the new Time {{ hour: 11, .. }}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL — the Time-specific WRAPAROUND delta: hour 23 + 1 → 0 (a
// NumberField saturating clamp would stay at 23). The band-aid-immune core.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hour_scroll_wraps_23_to_0() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(23, 0, 0));
            let mut tp = time_picker(value.clone());

            let _geometry_tp_1 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let hour_rect = tp.hour_segment_rect_for_test();
            let center = fixture_local_point(
                &_geometry_tp_1,
                openapp_geo::space::Point::new(
                    hour_rect.origin.x + hour_rect.size.width * 0.5,
                    hour_rect.origin.y + hour_rect.size.height * 0.5,
                ),
            );

            let _ = dispatch(&scope, &tp, scroll_at(center, 1.0));

            assert_eq!(
                value.peek().hour,
                0,
                "p63-04 — Scroll(+1) at hour 23 WRAPS to 0 (the `% 24`/`rem_euclid(24)` \
                 modulus). A NumberField saturating clamp would stay at 23 — reverting \
                 the wraparound re-REDs this arm (AP#18)."
            );

            // The symmetric lower-wrap: hour 0 − 1 → 23 (rem_euclid keeps it
            // non-negative; a naive `% 24` on a negative would not).
            let value2 = Signal::new(Time::from_hms(0, 0, 0));
            let mut tp2 = time_picker(value2.clone());
            let _geometry_tp2_2 =
                crate::common::prepare_widget_geometry(&mut tp2, surface_bounds());
            let _ = paint_into_mock(&tp2, surface_bounds());
            let hr2 = tp2.hour_segment_rect_for_test();
            let c2 = fixture_local_point(
                &_geometry_tp2_2,
                openapp_geo::space::Point::new(
                    hr2.origin.x + hr2.size.width * 0.5,
                    hr2.origin.y + hr2.size.height * 0.5,
                ),
            );
            let _ = dispatch(&scope, &tp2, scroll_at(c2, -1.0));
            assert_eq!(
                value2.peek().hour,
                23,
                "p63-04 — Scroll(−1) at hour 0 wraps to 23 (rem_euclid keeps the result \
                 in 0..=23, never negative)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL — segment isolation: a Scroll over the MINUTE segment moves the
// minute, NOT the hour (the per-segment hit-test is real). Wraparound on the
// minute cycle (59 → 0) too.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn minute_scroll_moves_minute_not_hour_and_wraps() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 59, 0));
            let mut tp = time_picker(value.clone());

            let _geometry_tp_3 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let min_rect = tp.minute_segment_rect_for_test();
            assert!(
                min_rect.size.width > 0.0,
                "p63-04 — the minute segment must have a non-empty cached rect after paint"
            );
            let center = fixture_local_point(
                &_geometry_tp_3,
                openapp_geo::space::Point::new(
                    min_rect.origin.x + min_rect.size.width * 0.5,
                    min_rect.origin.y + min_rect.size.height * 0.5,
                ),
            );

            let _ = dispatch(&scope, &tp, scroll_at(center, 1.0));
            assert_eq!(
                value.peek().minute,
                0,
                "p63-04 — Scroll(+1) over the MINUTE segment wraps minute 59 → 0 (% 60)"
            );
            assert_eq!(
                value.peek().hour,
                10,
                "p63-04 — a minute-segment scroll leaves the hour UNCHANGED (the \
                 per-segment hit-test routes to apply_minute_tick, not apply_hour_tick)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE Guard (this file's UNIQUE gate per the de-dup note) — the
// `TimePicker` value type + the hour-segment scroll-tick PRODUCTION WRITE-SITE
// land in crates/openapp-widgets/src/, with the Time-specific wraparound
// modulus (NOT a plain NumberField saturating clamp). Comment-stripped so a
// rustdoc MENTION cannot false-green. The three re-export surfaces are pinned
// by the canonical dual-pin `seam_p63_time_picker_dual_reexport.rs` — NOT
// duplicated here (de-dup note).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn time_picker_type_and_hour_tick_write_site_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    assert!(
        norm.contains("pub struct TimePicker"),
        "p63-04 (time-picker): crates/openapp-widgets/src/ must declare \
         `pub struct TimePicker`."
    );
    assert!(
        norm.contains("pub struct Time"),
        "p63-04 (time-picker): crates/openapp-widgets/src/ must declare the bound value type \
         `pub struct Time` (with at least an `hour` field)."
    );
    assert!(
        norm.contains("hour"),
        "p63-04 (time-picker): the `Time` value type must carry an `hour` field."
    );
    assert!(
        norm.contains("apply_hour_tick"),
        "p63-04 (time-picker): TimePicker must expose `apply_hour_tick(dy)` — the production \
         caller invoked from `handle()`'s hour-segment arm."
    );
    assert!(
        norm.contains("value.set("),
        "p63-04 (time-picker): the hour-segment arm must perform a REAL `value.set(...)` write \
         through the bound `Signal<Time>`. (AP#18: reverting the `value.set` in the hour arm \
         re-REDs this AND the `hour 10 → 11` behavioral arm.)"
    );
    assert!(
        norm.contains("% 24")
            || norm.contains("% cycle")
            || norm.contains("%cycle")
            || norm.contains("rem_euclid("),
        "p63-04 (time-picker): the hour increment must WRAP (hour 23 → 0) via a modulus on the \
         hour cycle (`% 24` / `% cycle`, or the planned-wiring `rem_euclid(cycle)`). A bare \
         saturating clamp has NEITHER token and does NOT satisfy this. (AP#18: reverting the \
         wraparound re-REDs this AND the `hour 23 → 0` behavioral arm.)"
    );
}

// ── Source-reading helpers (the established spec_red idiom). ──

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive).
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}
