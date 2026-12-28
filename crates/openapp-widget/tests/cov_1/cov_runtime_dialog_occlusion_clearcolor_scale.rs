//! Phase 6.6 AIRTIGHT — Wave 3 (Coverage) targeted behavioral suite for
//! `crates/openapp-widget/src/runtime.rs`.
//!
//! # Why this file exists
//! The whole-file coverage measurer reported `runtime.rs` at ~26% — the 14k-line
//! god-module's A8 trace span + the C4 `subscribe_theme` no-op dedup are covered,
//! but a band of small, deterministic, *reachable* public behaviors is not driven
//! by any existing test. This file closes the cheap reachable gaps with REAL
//! observables — returned `bool`s, stack depth, the topmost-id accessor, a
//! captured-`Cell` callback side-effect, a parsed clear-color `Color`, the pulled
//! scale `f32`, the recorded occlusion `Duration`, and the `&'static str` reason
//! mapping — NEVER a source string, NextWake proxy, or trace-record count.
//!
//! Each target was confirmed UNCOVERED-OR-PARTIAL against the existing suite on
//! this tree (branch `phase6.6`, HEAD 0315a8ade):
//!   * **Dialog stack lifecycle** — `conf_s3_3_11_*` covers the POPUP stack and
//!     `conf_s3_3_11_dispatch_ordering.rs` only uses `push_dialog`/`set_dialog_bounds`/
//!     `dialog_stack_depth` as dispatch SETUP. The direct dialog lifecycle
//!     methods — `pop_dialog` (incl. the out-of-order `false` arm),
//!     `dismiss_topmost_dialog` (which fires the callback but does NOT pop —
//!     the visibility-signal-is-SSOT semantic that *differs* from the popup's
//!     atomic pop), `dialog_stack_topmost_id`, and `set_dialog_bounds` updating
//!     an already-resident entry — are not asserted as behaviors anywhere.
//!   * **`clear_color` branch table** — driven via the public `set_theme`: an
//!     opaque `Paint::Solid` returns that exact `Color`; transparent / zero-alpha
//!     / non-`Solid` paints all fall back to `palette::NEUTRAL_BACKDROP_LIGHT`.
//!     No existing test drives all four arms.
//!   * **`scale_factor` / `set_scale_factor_provider`** — `spec_red_runtime_scale_factor.rs`
//!     is a SOURCE-STRUCTURE grep witness (it asserts the build sites read a pull,
//!     not a stored field); it never drives the runtime through `set_scale_factor_provider`
//!     and reads back the live `scale_factor()` value. The behavioral pull is uncovered.
//!   * **Occlusion baseline-shift accounting** — `seam_p3_5_14_*` covers the D2
//!     resume-requires-BOTH-cleared case (asserting the shift is `None` while
//!     power-paused). The COMPLEMENT — a clean occlude→unocclude with no power
//!     axis records a *non-None* `Duration`, and the occluded short-circuit makes
//!     `advance_animations` / `advance_intervals` return `(false, …)` — is not
//!     asserted on this accessor anywhere.
//!   * **`DialogDismissReason::as_str`** — `conf_s3_3_11_dismiss_reason_variants.rs`
//!     covers the *popup* `PopupDismissReason::as_str`; the sibling *dialog* enum
//!     (`runtime.rs:1245`) is a distinct type with no `as_str` coverage.
//!   * **`direction()` default** — no test reads `Runtime::direction()` (the
//!     setter is `pub(crate)`, but the default-`Ltr` getter is public + uncovered).
//!
//! # Band-aid immunity
//! Every assertion reads a genuine runtime observable. None inspects source text,
//! a trace-ring count, or a `NextWake` enum. The dialog-dismiss test observes the
//! callback firing through a `Rc<Cell<u32>>` it owns; the depth/topmost-id tests
//! read the real stack; `clear_color` parses the returned `Color`; `scale_factor`
//! reads the pulled `f32`; the occlusion test reads the recorded `Duration`.
//!
//! # Pure coverage — NOT a RED witness
//! These are GREEN-on-HEAD characterization tests for already-shipped behavior.
//! They add coverage; they pin no pending fix. If any one ever fails, it has
//! caught a regression (or a real latent bug) in an otherwise-untested arm.
//!
//! # Thread affinity
//! `openapp-signals` pins its runtime to one thread (`assert_main_thread`). Any
//! `Runtime::new` / `Signal` / `SignalRuntime::flush` touch MUST run on the SAME
//! thread, so every body is funnelled through the singleton main-thread worker —
//! the exact harness used by `behav_p66_subscribe_theme_dedups_noop_set.rs` and
//! `seam_p3_5_14_d2_axis_independence_four_transition.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{LayoutDirection, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_style::{palette, ComputedStyle};
use openapp_widget::{DialogDismissReason, OverlayDismissPolicy, Runtime};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────

use openapp_test_worker::on_main;

/// Mint a fresh per-window runtime. The id value is irrelevant for these
/// non-dispatching observables; each test uses a distinct id for clarity.
fn fresh_runtime(id: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(id).expect("nonzero id")))
}

/// A distinct widget id for a synthetic dialog root. These dialogs are never
/// inserted into the arena — the dialog-STACK methods under test operate purely
/// on the per-window `dialog_stack` Vec keyed by `WidgetId`, independent of arena
/// residency (the runtime stores bounds + policy + the dismiss callback on the
/// stack entry; only the dispatch arm hit-tests, which these tests do not drive).
fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("nonzero widget id"))
}

// ───────────────────────────────────────────────────────────────────────────
// Dialog stack lifecycle (runtime.rs:2369-2497) — push / topmost-id / set_bounds
// / out-of-order pop / in-order pop / dismiss-fires-but-does-not-pop.
// ───────────────────────────────────────────────────────────────────────────

/// `push_dialog` grows the stack + returns an id whose `widget_id()` round-trips
/// the pushed widget id; `dialog_stack_topmost_id` reports the TOP entry; an
/// in-order `pop_dialog` returns `true` + shrinks the stack to empty.
#[test]
fn dialog_push_topmost_and_inorder_pop() {
    on_main(|| {
        let runtime = fresh_runtime(1001);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "fresh runtime starts with an empty dialog stack"
        );
        assert_eq!(
            runtime.dialog_stack_topmost_id(),
            None,
            "no topmost id on an empty stack"
        );

        let widget = wid(7001);
        let dialog_id = runtime.push_dialog(
            widget,
            OverlayDismissPolicy::default(),
            None,
            Box::new(|| {}),
        );
        assert_eq!(
            dialog_id.widget_id(),
            widget,
            "the minted DialogId round-trips the pushed WidgetId via widget_id()"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "push_dialog grew the stack to depth 1"
        );
        assert_eq!(
            runtime.dialog_stack_topmost_id(),
            Some(widget),
            "dialog_stack_topmost_id reports the just-pushed dialog's widget id"
        );

        assert!(
            runtime.pop_dialog(dialog_id),
            "an in-order pop_dialog (id IS topmost) returns true"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "the in-order pop emptied the stack"
        );
        assert_eq!(
            runtime.dialog_stack_topmost_id(),
            None,
            "no topmost id after the stack is emptied"
        );
        assert!(
            !runtime.pop_dialog(dialog_id),
            "pop_dialog on an already-empty stack returns false (no entry to pop)"
        );
    });
}

/// `pop_dialog` with an id that is NOT topmost is a tolerated out-of-order pop:
/// it returns `false` and leaves the stack UNTOUCHED (both entries survive).
#[test]
fn dialog_out_of_order_pop_is_rejected_and_leaves_stack_intact() {
    on_main(|| {
        let runtime = fresh_runtime(1002);
        let lower = runtime.push_dialog(
            wid(7010),
            OverlayDismissPolicy::default(),
            None,
            Box::new(|| {}),
        );
        let _upper = runtime.push_dialog(
            wid(7011),
            OverlayDismissPolicy::default(),
            None,
            Box::new(|| {}),
        );
        assert_eq!(runtime.dialog_stack_depth(), 2, "two dialogs are stacked");

        // `lower` is NOT topmost (`_upper` is). An out-of-order pop must be
        // rejected without mutating the stack.
        assert!(
            !runtime.pop_dialog(lower),
            "out-of-order pop_dialog (id is not topmost) returns false"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            2,
            "the rejected out-of-order pop left BOTH entries on the stack"
        );
        assert_eq!(
            runtime.dialog_stack_topmost_id(),
            Some(wid(7011)),
            "the topmost entry is unchanged after the rejected pop"
        );
    });
}

/// `dismiss_topmost_dialog` fires the topmost entry's `on_dismiss` callback AND
/// returns `true`, but — unlike the popup path — does NOT pop the stack itself
/// (the dialog widget's own layout pass pops on the visibility-signal flip; the
/// signal stays the single source of truth). On an empty stack it returns `false`
/// and fires nothing.
#[test]
fn dismiss_topmost_dialog_fires_callback_without_popping() {
    on_main(|| {
        let runtime = fresh_runtime(1003);

        // Empty-stack arm: no callback, returns false.
        assert!(
            !runtime.dismiss_topmost_dialog(DialogDismissReason::Action),
            "dismiss_topmost_dialog on an empty stack returns false"
        );

        // A callback that records its fire count in an owned Cell — the genuine
        // band-aid-immune observable for "the dismiss path invoked on_dismiss".
        let fires = Rc::new(std::cell::Cell::new(0u32));
        let fires_in_cb = Rc::clone(&fires);
        let dialog_id = runtime.push_dialog(
            wid(7020),
            OverlayDismissPolicy::default(),
            None,
            Box::new(move || fires_in_cb.set(fires_in_cb.get() + 1)),
        );
        assert_eq!(runtime.dialog_stack_depth(), 1, "one dialog is pushed");
        assert_eq!(fires.get(), 0, "the callback has not fired at push time");

        assert!(
            runtime.dismiss_topmost_dialog(DialogDismissReason::Escape),
            "dismiss_topmost_dialog returns true when a dialog was on the stack"
        );
        assert_eq!(
            fires.get(),
            1,
            "dismiss_topmost_dialog fired the topmost entry's on_dismiss exactly once"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "dismiss_topmost_dialog does NOT pop the stack — the dialog widget's \
             own layout pass pops on the visibility-signal flip (signal is SSOT). \
             This is the load-bearing difference from dismiss_topmost_popup, which \
             pops atomically."
        );

        // A second dismiss fires the (still-resident) callback again, proving the
        // entry was not removed.
        assert!(runtime.dismiss_topmost_dialog(DialogDismissReason::OutsideClick));
        assert_eq!(
            fires.get(),
            2,
            "the entry is still on the stack, so a second dismiss fires its callback again"
        );

        // The caller (dialog widget) is responsible for the actual pop.
        assert!(
            runtime.pop_dialog(dialog_id),
            "the caller-driven pop_dialog removes the dismissed-but-resident entry"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "stack is empty after the caller pops"
        );
    });
}

/// `set_dialog_bounds` updates the cached content rect of an already-resident
/// entry (the iter-and-match arm) and is a clean no-op for an id that is NOT on
/// the stack (the loop-falls-through arm). The bounds are consumed by the
/// outside-click dispatch arm (exercised by `conf_s3_3_11_dispatch_ordering.rs`);
/// here we drive the MUTATION paths. The band-aid-immune observable is that both
/// arms run without panicking and neither perturbs the stack depth.
#[test]
fn set_dialog_bounds_targets_resident_entry_and_ignores_unknown() {
    on_main(|| {
        let runtime = fresh_runtime(1004);
        let resident = runtime.push_dialog(
            wid(7030),
            OverlayDismissPolicy::new(true, false),
            Some(openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0)),
            Box::new(|| {}),
        );
        // Push then pop a second dialog so its DialogId is a genuine, well-formed
        // id that is no longer resident on the stack — the "unknown id" input for
        // the loop-falls-through arm. (`DialogId::from_widget_id` is pub(crate),
        // so the only way a test can hold a non-resident id is to have minted +
        // removed it.)
        let evicted = runtime.push_dialog(
            wid(7031),
            OverlayDismissPolicy::default(),
            None,
            Box::new(|| {}),
        );
        assert!(
            runtime.pop_dialog(evicted),
            "the second dialog pops in order"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "only the resident dialog remains"
        );

        // Resident id → iter-and-match arm mutates in place.
        runtime.set_dialog_bounds(
            resident,
            openapp_geo::space::Rect::new(5.0, 5.0, 100.0, 80.0),
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "set_dialog_bounds on a resident entry mutates in place — stack depth unchanged"
        );

        // Non-resident (evicted) id → loop falls through, clean no-op.
        runtime.set_dialog_bounds(evicted, openapp_geo::space::Rect::new(1.0, 2.0, 3.0, 4.0));
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "set_dialog_bounds with a non-resident id is a no-op — no panic, no stack change"
        );
        assert_eq!(
            runtime.dialog_stack_topmost_id(),
            Some(wid(7030)),
            "the resident entry is undisturbed by the no-op set on the evicted id"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// DialogDismissReason::as_str (runtime.rs:1245) — the dialog reason mapping
// (distinct from the popup PopupDismissReason already covered).
// ───────────────────────────────────────────────────────────────────────────

/// Each `DialogDismissReason` variant maps to its documented trace string.
#[test]
fn dialog_dismiss_reason_as_str_maps_each_variant() {
    // Pure value mapping — no runtime / signal touch, so it need not run on the
    // worker thread.
    assert_eq!(DialogDismissReason::Escape.as_str(), "escape");
    assert_eq!(DialogDismissReason::OutsideClick.as_str(), "outside_click");
    assert_eq!(DialogDismissReason::Action.as_str(), "action");
}

/// `OverlayDismissPolicy::default()` sets BOTH bits true (platform convention);
/// `::new` records the explicit bits.
#[test]
fn dialog_dismiss_policy_default_and_explicit_bits() {
    let def = OverlayDismissPolicy::default();
    assert!(def.esc, "default policy allows Esc dismissal");
    assert!(
        def.outside_click,
        "default policy allows outside-click dismissal"
    );

    let custom = OverlayDismissPolicy::new(true, false);
    assert!(custom.esc, "explicit esc bit is preserved");
    assert!(
        !custom.outside_click,
        "explicit outside_click=false is preserved (a must-click-a-button dialog)"
    );
}

// ───────────────────────────────────────────────────────────────────────────
// clear_color (runtime.rs:4236) — the theme-background → window-clear branch
// table, driven through the public set_theme.
// ───────────────────────────────────────────────────────────────────────────

fn computed_with_background(background: Paint) -> ComputedStyle {
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(background),
    )
}

/// An opaque `Paint::Solid` theme background flows through `clear_color` verbatim.
#[test]
fn clear_color_returns_opaque_solid_theme_background() {
    on_main(|| {
        let mut runtime = fresh_runtime(2001);
        let opaque = Color::rgb(0x12, 0x34, 0x56);
        runtime.set_theme(computed_with_background(Paint::Solid(opaque)));
        assert_eq!(
            runtime.clear_color(),
            opaque,
            "an opaque Paint::Solid theme background IS the window clear color"
        );
    });
}

/// The `root_default` transparent background falls back to NEUTRAL_BACKDROP_LIGHT.
#[test]
fn clear_color_falls_back_for_transparent_background() {
    on_main(|| {
        let runtime = fresh_runtime(2002);
        // Fresh runtime: theme is root_default() → background == Paint::TRANSPARENT
        // (a zero-alpha Solid). The `c.a() != 0` guard fails → fallback.
        assert_eq!(
            runtime.clear_color(),
            palette::NEUTRAL_BACKDROP_LIGHT,
            "the transparent root_default background falls back to NEUTRAL_BACKDROP_LIGHT"
        );
    });
}

/// A zero-alpha (but non-TRANSPARENT-constant) `Paint::Solid` also fails the
/// `a() != 0` guard and falls back.
#[test]
fn clear_color_falls_back_for_zero_alpha_solid() {
    on_main(|| {
        let mut runtime = fresh_runtime(2003);
        let zero_alpha = Color::rgba(0xAB, 0xCD, 0xEF, 0x00);
        runtime.set_theme(computed_with_background(Paint::Solid(zero_alpha)));
        assert_eq!(
            runtime.clear_color(),
            palette::NEUTRAL_BACKDROP_LIGHT,
            "a zero-alpha Solid fails the `a() != 0` guard → fallback to NEUTRAL_BACKDROP_LIGHT"
        );
    });
}

/// A non-`Solid` paint (a gradient) falls through the wildcard arm to the
/// fallback — `clear_color` only honors opaque solid fills.
#[test]
fn clear_color_falls_back_for_non_solid_paint() {
    on_main(|| {
        let mut runtime = fresh_runtime(2004);
        let gradient = Paint::LinearGradient(openapp_paint::LinearGradient::new(
            openapp_geo::space::Point::new(0.0, 0.0),
            openapp_geo::space::Point::new(1.0, 1.0),
            vec![
                (0.0, Color::rgb(0x00, 0x00, 0x00)),
                (1.0, Color::rgb(0xFF, 0xFF, 0xFF)),
            ],
        ));
        runtime.set_theme(computed_with_background(gradient));
        assert_eq!(
            runtime.clear_color(),
            palette::NEUTRAL_BACKDROP_LIGHT,
            "a non-Solid (gradient) background falls through the wildcard arm to the fallback"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// scale_factor / set_scale_factor_provider (runtime.rs:4344-4358) — the pull
// model. Behavioral (not the source-grep witness in spec_red_runtime_scale_factor).
// ───────────────────────────────────────────────────────────────────────────

/// A fresh runtime pulls scale 1.0 (the default `|| 1.0` provider); installing a
/// provider returning 2.0 makes `scale_factor()` pull 2.0 ON DEMAND (never
/// cached) — re-installing swaps the provider (last-write-wins).
#[test]
fn scale_factor_pulls_through_installed_provider() {
    on_main(|| {
        let mut runtime = fresh_runtime(3001);
        assert_eq!(
            runtime.scale_factor(),
            1.0,
            "fresh runtime pulls the default |\u{200b}| 1.0 provider"
        );

        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_scale_provider(Rc::new(|| 2.0)),
        ));
        assert_eq!(
            runtime.scale_factor(),
            2.0,
            "after installing a 2.0 provider, scale_factor() pulls 2.0"
        );

        // The pull is ON DEMAND, not cached: swap the provider and the next pull
        // reflects the new value immediately.
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_scale_provider(Rc::new(|| 3.5)),
        ));
        assert_eq!(
            runtime.scale_factor(),
            3.5,
            "last-write-wins: re-installing the provider swaps the pulled scale (no caching)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Occlusion baseline-shift + advance short-circuit (runtime.rs:1637-1799,
// 1821-1847, 1972-1974, 2037-2039). The COMPLEMENT of seam_p3_5_14 (which pins
// the D2 power-paused `None` case): a clean occlude→unocclude with NO power axis
// records a non-None Duration, and the occluded axis short-circuits the advances.
// ───────────────────────────────────────────────────────────────────────────

/// `set_occluded(true)` flips `is_occluded` + `animations_paused`, and makes
/// `advance_animations` / `advance_intervals` short-circuit to `(false, None)`;
/// the matching `set_occluded(false)` (no power axis engaged) records a non-None
/// baseline-shift `Duration` that `take_occlusion_baseline_shift` consumes once.
#[test]
fn occlusion_pauses_advances_and_records_baseline_shift() {
    on_main(|| {
        let mut runtime = fresh_runtime(4001);

        // Baseline: not occluded, not paused, no recorded shift.
        assert!(!runtime.is_occluded(), "fresh runtime is not occluded");
        assert!(
            !runtime.animations_paused(),
            "fresh runtime is not paused on either axis"
        );
        assert!(
            runtime.take_occlusion_baseline_shift().is_none(),
            "no baseline shift before any occlusion ended"
        );

        // Enter occlusion.
        runtime.set_occluded(true);
        assert!(
            runtime.is_occluded(),
            "set_occluded(true) flips is_occluded"
        );
        assert!(
            runtime.animations_paused(),
            "the occluded axis alone makes animations_paused() true"
        );
        assert!(
            !runtime.advance_animations(Duration::from_millis(16)),
            "advance_animations short-circuits to false while occluded"
        );
        let (fired, next) = runtime.advance_intervals_at(std::time::Instant::now());
        assert!(!fired, "advance_intervals fires nothing while occluded");
        assert!(
            next.is_none(),
            "advance_intervals reports no next deadline while occluded"
        );

        // Exit occlusion with the power axis CLEAR — the baseline shift IS recorded.
        runtime.set_occluded(false);
        assert!(
            !runtime.is_occluded(),
            "set_occluded(false) clears is_occluded"
        );
        assert!(
            !runtime.animations_paused(),
            "with both axes clear, animations_paused() is false again"
        );
        let shift = runtime.take_occlusion_baseline_shift();
        assert!(
            shift.is_some(),
            "a clean occlude→unocclude with NO power axis records a Some(Duration) \
             baseline shift — the complement of the seam_p3_5_14 power-paused None case"
        );

        // The take consumed it — a second take is None (the Cell was emptied).
        assert!(
            runtime.take_occlusion_baseline_shift().is_none(),
            "take_occlusion_baseline_shift consumes the recorded shift exactly once"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// direction() default (runtime.rs:1599) — the public getter; the setter is
// pub(crate), so only the conservative Ltr default is observable from a test.
// ───────────────────────────────────────────────────────────────────────────

/// A fresh runtime threads the conservative `LayoutDirection::Ltr` default into
/// its per-frame contexts (the owning WidgetApp pushes a resolved direction
/// before each frame via the pub(crate) setter; the default is what a freshly
/// constructed runtime reports).
#[test]
fn direction_defaults_to_ltr() {
    on_main(|| {
        let runtime = fresh_runtime(5001);
        assert_eq!(
            runtime.direction(),
            LayoutDirection::Ltr,
            "a fresh runtime's resolved base direction defaults to the conservative Ltr"
        );
        assert!(
            !runtime.direction().is_rtl(),
            "the default direction is not RTL"
        );
    });
}
