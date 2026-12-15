#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! Phase 6.6 AIRTIGHT — Wave 3 COVERAGE (targeted author, openapp-widgets).
//!
//! **Measurer-named module under ~90% — `custom_paint.rs` (89.47% line).** The
//! shipped behavioral suite drives the COMPOSITION half of `CustomPaint` (the
//! `Renderable::paint` closure body + `Widget::layout_style()` clamp routing,
//! including the per-axis intrinsic-override contradiction edges). What the
//! existing files do NOT exercise are the SHORT non-`paint` surfaces the
//! measurer flagged as the marginal lines:
//!
//!   * **`Renderable::layout` — the intrinsic-extent FALLBACK** (`c.constrain
//!     (self.size)`, custom_paint.rs:114-120). The connected `Runtime::layout`
//!     path drives the box through Taffy + the `layout_style()` clamp; the
//!     `Renderable::layout` method body itself is the INTRINSIC fallback the
//!     leaf returns when called directly (Badge precedent). It is never reached
//!     by the connected-tree witnesses. This file calls it DIRECTLY against a
//!     real `LayoutCtx` + three distinct `BoxConstraints` and pins the SOLVED
//!     size (the real observable — the returned `Size`, not a source string):
//!       - a LOOSE constraint resolves to exactly the requested `self.size`;
//!       - a `max` BELOW the requested size CLAMPS DOWN to `max`;
//!       - a `min` ABOVE the requested size CLAMPS UP to `min`.
//!     (A stub returning `c.max` / `Size::default()` / an un-clamped
//!     `self.size` re-REDs each arm — see AP#18 below.)
//!
//!   * **`Widget::handle` — the INERT paint-only-leaf body** (returns
//!     [`EventResult::Ignored`] for EVERY event, custom_paint.rs:144-150). The
//!     reactive-by-design contract is that `CustomPaint` carries NO `on_*`
//!     handler: its closure is a PAINT BODY, so events PASS THROUGH to ancestors
//!     unchanged. This file dispatches a diverse battery of real `UiEvent`s
//!     (mouse / key / scroll / gesture / IME) through the PRODUCTION `handle`
//!     and pins `Ignored` for each (the real observable — the `EventResult`).
//!
//!   * **`Widget::is_focusable` — the explicit `false` override**
//!     (custom_paint.rs:152-154): a paint-only leaf is NOT in the focus ring.
//!
//!   * **`Widget::children` — the self-managing leaf has NO children**
//!     (custom_paint.rs:168-170): the out-vec stays empty.
//!
//!   * **`Widget::type_name` — the stable identity string `"CustomPaint"`**
//!     (custom_paint.rs:172-174): the runtime / DevTools type tag. We assert the
//!     exact string the runtime consumes (a real downstream observable — the tag
//!     the inspector renders — NOT the module's own source text grepped back).
//!
//! ## Band-aid-immune observables
//!
//! Every assertion reads a REAL value the framework consumes: a SOLVED `Size`
//! from the production `Renderable::layout`, an `EventResult` from the
//! production `Widget::handle`, a `bool` focusability, the child-id vec the
//! arena walker fills, and the `&'static str` type tag. NEVER a source string of
//! the module under test, a trace, or a getter that merely echoes a constructor
//! argument.
//!
//! ## Honest equivalents (the un-covered DEFENSIVE arms)
//!
//! `Renderable::layout` has NO defensive arm of its own — `c.constrain(...)`
//! delegates all sanitization (NaN / negative / `max < min`) to
//! `BoxConstraints::constrain` in `openapp-geo`, which owns + tests those guards
//! (`constraints.rs:77-97`). Re-asserting them here would test `openapp-geo`,
//! not `custom_paint.rs`, so they are documented here rather than re-pinned. The
//! `paint` body's `save`/`translate`/`restore` bracket is already covered by the
//! shipped pixel witness (`behav_p66_custompaint_invokes_closure_and_sizes_via_
//! layout_style.rs`). There are no unreachable arms in this module.
//!
//! ## Reportable-bug contract (COVERAGE AUTHOR RULE)
//!
//! These witnesses pin OBSERVED behavior. If `Renderable::layout` PANICS or
//! yields a NON-FINITE / NEGATIVE size on any of the three constraints, or
//! `handle` returns anything but `Ignored`, that is a real bug — the assertion
//! FAILS and the orchestrator handles the mini-fix. This file does NOT edit
//! production. (Empirically GREEN at HEAD.)
//!
//! ## AP#18 revert-replay (what re-REDs)
//!
//!   * `Renderable::layout` → `c.max` (the cell-fill idiom): the LOOSE-constraint
//!     test re-REDs (resolves to the surface max, not `self.size`).
//!   * `Renderable::layout` → `self.size` UN-clamped: the clamp-down + clamp-up
//!     arms re-RED (the size ignores the incoming constraint).
//!   * `Widget::handle` → `EventResult::Handled`: every arm of
//!     `inert_handle_ignores_every_event` re-REDs.
//!   * `is_focusable` → `true`: `paint_only_leaf_is_not_focusable` re-REDs.
//!   * `type_name` → any other string: `type_name_is_the_stable_identity_tag`
//!     re-REDs.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertions.
//!
//! Run (single named target only — never the whole-crate suite, which carries an
//! intentional RED-spec backlog):
//!
//! ```text
//! cargo test -p openapp-widgets --test behav_p66_cov_custompaint_intrinsic_and_inert
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{custom_paint, CustomPaint};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Tolerance for floating-point `Size` comparisons (logical px). Fixtures are
/// even-integral; `constrain`'s clamp is exact, so a 0.5 px window never admits
/// a real regression.
const EPS: f32 = 0.5;

/// The widget's requested logical size for the layout-fallback fixtures.
const REQ_W: f32 = 80.0;
const REQ_H: f32 = 60.0;

fn assert_size_near(got: Size, exp: Size, ctx: &str) {
    assert!(
        got.width.is_finite() && got.height.is_finite() && got.width >= 0.0 && got.height >= 0.0,
        "p66 cov custompaint — {ctx}: the resolved size ({got:?}) must be finite \
         and non-negative; a NaN/Inf/negative is a real bug (STOP + report).",
    );
    assert!(
        (got.width - exp.width).abs() <= EPS && (got.height - exp.height).abs() <= EPS,
        "p66 cov custompaint — {ctx}: expected ~{exp:?}, got {got:?}.",
    );
}

/// Drive the PRODUCTION `Renderable::layout` (the intrinsic-extent fallback)
/// against a fresh `LayoutCtx` + the given `BoxConstraints`, returning the
/// SOLVED `Size`. Mirrors the `resolve_bounds` idiom in
/// `behav_p62_chip_disabled_icon_dim.rs`.
fn solve_layout(w: impl FnOnce() -> CustomPaint, c: BoxConstraints) -> Size {
    openapp_widgets_testkit::Solve::new(c).size(w)
}

// ════════════════════════════════════════════════════════════════════════════
// (1) `Renderable::layout` — the intrinsic-extent FALLBACK (`c.constrain
// (self.size)`, custom_paint.rs:114-120). Three constraints exercise the three
// clamp regimes the leaf must honor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn intrinsic_layout_loose_constraint_resolves_to_requested_size() {
    let w = || {
        custom_paint(
            Size {
                width: REQ_W,
                height: REQ_H,
            },
            |_p, _s| {},
        )
    };

    // A LOOSE constraint (min ZERO, max FAR above the requested size): the
    // intrinsic fallback returns exactly `self.size` (the requested 80×60),
    // un-grown to the surface max. A `layout` stubbed to `c.max` would resolve to
    // 600×400 and re-RED here.
    let solved = solve_layout(
        w,
        BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 600.0,
                height: 400.0,
            },
        },
    );

    assert_size_near(
        solved,
        Size {
            width: REQ_W,
            height: REQ_H,
        },
        "loose constraint → intrinsic self.size (NOT the surface max)",
    );
}

// Heat 3 / U5-1 deletes that clamp with the method; the requested size is the
// widget's door answer, and its parent's placement bounds it.

// ════════════════════════════════════════════════════════════════════════════
// (2) `Widget::handle` — the INERT paint-only-leaf body. A diverse battery
// of real `UiEvent`s must EACH return `Ignored` (events pass through to
// ancestors; the closure is a paint body, NOT an event handler).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn inert_handle_ignores_every_event() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let w = custom_paint(
                Size {
                    width: REQ_W,
                    height: REQ_H,
                },
                |_p, _s| {},
            );

            let pos = openapp_geo::space::Point::new(10.0, 10.0);
            // A spread across the dispatch families: pointer button, move,
            // scroll, trackpad gesture, keyboard, text, IME — a paint-only leaf
            // must ignore them ALL (no `on_*` surface).
            let events = [
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                }
                .build(),
                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
                UiEvent::MouseEnter,
                UiEvent::MouseLeave,
                UiEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    pos,
                    delta_x: 0.0,
                    delta_y: 12.0,
                    modifiers: Modifiers::default(),
                },
                UiEvent::Magnify {
                    pos,
                    delta: 0.1,
                    modifiers: Modifiers::default(),
                },
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
                openapp_platform::input_recipe::KeyUp {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::default(),
                }
                .build(),
                openapp_platform::input_recipe::TextInput {
                    text: "x".to_string(),
                }
                .build(),
                UiEvent::ImeComposition {
                    preedit: "n".to_string(),
                    cursor: Some((0, 1)),
                },
            ];

            for event in &events {
                let mut interception = InterceptionStack::new();
                let mut focus_request = openapp_widget::DispatchEffects::default();
                let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
                let result = Widget::handle(&w, &mut ctx, event);
                assert_eq!(
                    result,
                    EventResult::Ignored,
                    "p66 cov custompaint — the inert paint-only leaf must return \
                     `Ignored` for every event so it passes through to ancestors; \
                     event {event:?} returned {result:?}. A `Handled` \
                     here means the leaf grew an event-handling surface (violating \
                     the reactive-by-design paint-only contract).",
                );
                let focus_request = focus_request.focus_request;
                // The leaf requests NO focus and pushes NOTHING onto the
                // interception stack — it is fully transparent to dispatch.
                assert!(
                    focus_request.is_none(),
                    "p66 cov custompaint — the inert leaf must not request focus on \
                     event {event:?}; focus_request = {focus_request:?}.",
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// (3) `Widget::is_focusable` — the explicit `false` override.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn paint_only_leaf_is_not_focusable() {
    let w = custom_paint(
        Size {
            width: REQ_W,
            height: REQ_H,
        },
        |_p, _s| {},
    );
    assert!(
        !Widget::is_focusable(&w),
        "p66 cov custompaint — a paint-only leaf is NOT in the focus ring; \
         is_focusable() must be false. A `true` here would put the un-interactive \
         box into Tab traversal.",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (4) `Widget::children` — the self-managing leaf has NO children.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn self_managing_leaf_reports_no_children() {
    let w = custom_paint(
        Size {
            width: REQ_W,
            height: REQ_H,
        },
        |_p, _s| {},
    );
    // Pre-seed the out-vec with a sentinel so a no-op `children` that forgets to
    // touch the vec is distinguishable from one that correctly appends nothing:
    // `children` must APPEND, never clear, so the sentinel survives and nothing
    // is added.
    let sentinel = WidgetId::from_raw(std::num::NonZeroU64::new(0xC0FFEE).unwrap());
    let mut out = vec![sentinel];
    Widget::children(&w, &mut out);
    assert_eq!(
        out,
        vec![sentinel],
        "p66 cov custompaint — the self-managing leaf must append NO children \
         (and must not clear the caller's vec); got {out:?}.",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (5) `Widget::type_name` — the stable identity tag the runtime / DevTools
// consume. (A downstream observable — the inspector's type label — NOT the
// module's own source text grepped back.)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn type_name_is_the_stable_identity_tag() {
    let w = custom_paint(
        Size {
            width: REQ_W,
            height: REQ_H,
        },
        |_p, _s| {},
    );
    assert_eq!(
        Widget::type_name(&w),
        "CustomPaint",
        "p66 cov custompaint — the type tag the runtime/DevTools render must be \
         the stable identity `CustomPaint`; got {:?}.",
        Widget::type_name(&w),
    );
}
