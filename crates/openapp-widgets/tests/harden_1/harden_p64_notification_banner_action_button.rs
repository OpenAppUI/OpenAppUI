//! phase6.4-airtight [NOTIFICATION-BANNER] (bug #8, P1) — the inline
//! `.action(label)` + `action_activated()` affordance must (a) render a VISIBLE labeled button and
//! (b) fire its closure ONLY for a press inside the drawn button — NOT for a
//! click anywhere in the non-dismiss band.
//!
//! # The confirmed bug (pre-fix tree)
//!
//! `NotificationBanner::action("Save", cb)` stores the action (field, src:117)
//! but the production paint body (src:291-391) draws ONLY the severity-accent
//! `FillRrect`, the message `DrawParagraph`, and (when dismissible) the dismiss
//! X — there is NO branch drawing the action label. Worse, `Widget::handle`
//! (src:438-446) gates the action closure on `rect_contains(bounds, *pos)` — the
//! ENTIRE non-dismiss band — so a MouseDown anywhere over the message (a click
//! to read / select the text) SILENTLY fires the action closure. For a
//! "Save" / "Discard" / "Delete" action that is a destructive misfire.
//!
//! # What these witnesses pin (band-aid-immune, BEHAVIORAL)
//!
//! All observables are read AFTER the GENUINE production `Renderable::paint` /
//! `Widget::handle` bodies ran — the recorded `MockPainter` op-stream
//! (`PaintCall`, mock.rs:31) and a click-counter the registered `on_action` /
//! `on_action` closure increments / the bound `visible` falling edge (the
//! dismiss notification, owner ruling #1: no `on_dismiss`). No getter / return-value / source-string
//! proxy.
//!
//! - **VISIBLE button**: a banner WITH an action paints TWO distinct
//!   `DrawParagraph`s (the message AND the action label) where a banner with NO
//!   action paints exactly ONE. The action paragraph sits at the TRAILING edge
//!   (a strictly larger `origin.x` than the message paragraph). The `MockPainter`
//!   `DrawParagraph` op carries only origin + intrinsic_size (no text), so the
//!   COUNT + the trailing position is the band-aid-immune signal that a SECOND,
//!   distinct, non-empty labeled paragraph was shaped + drawn.
//!
//! - **HIT-GATED action**: a `MouseDown` at the CENTER OF THE BAND (over the
//!   message) does NOT fire `on_action` (counter stays 0), while a `MouseDown`
//!   inside the drawn action button DOES (counter == 1). A pre-fix
//!   whole-band gate re-REDs the center-of-band arm.
//!
//! - **DISMISS still works + is hit-bounded** (edge / sibling path): a
//!   `MouseDown` on the dismiss X flips `visible` → false (exactly one
//!   falling edge); a `MouseDown` at the band center does NOT flip `visible`
//!   (the dismiss affordance stays bounded — the fix must not over-broaden it).
//!
//! - **SEVERITY accent totality**: each of the four `Severity` variants fills
//!   the background rrect with its EXACT theme role (Info→`info`,
//!   Success→`success`, Warning→`warning`, Error→`error`, light theme). Pins the SPECIFIC color by value
//!   (`Color(pub u32)`, `#[derive(PartialEq, Eq)]`).
//!
//! # Proptests
//!
//! - `prop_severity_accent_total`: over ALL `Severity` variants the painted
//!   background fill is EXACTLY the keyed palette constant (the
//!   `severity_accent` totality, observed via the op-stream).
//! - `prop_affordance_rects_inside_bounds_and_total`: over arbitrary
//!   bounds — including non-finite (NaN / ±Inf) and degenerate (zero / negative
//!   size) — painting + dispatching a band of `MouseDown`s NEVER panics, and any
//!   action / message paragraph the body draws lands with its origin inside the
//!   (finite) bounds (the action_rect / dismiss_rect derivation is bounded and
//!   total). Half-open `rect_contains` correctness is exercised by boundary
//!   dispatch in the deterministic arms.
//!
//! # AP#18 revert-replay
//!
//! Revert the `handle()` action hit-gate from `self.action_rect(bounds)` back
//! to `bounds` (the whole-band test) → a center-of-band `MouseDown` re-fires
//! `on_action` → the `action_fires_only_on_its_button` center arm re-REDs.
//! Revert the paint branch that draws the action label → only ONE
//! `DrawParagraph` is recorded → the `action_renders_visible_labeled_button`
//! arm re-REDs.
//!
//! DO NOT delete, #[ignore], or weaken this test. Run (single named target):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test harden_p64_notification_banner_action_button
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Paint;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::{notification_banner, NotificationBanner, Severity};

#[allow(unused_imports)]
use crate::common;
use common::{count_falling_edges, count_fires, on_main, paint_into_mock, MockPainter, PaintCall};

// ── The band the banner paints into (a wide, short page-level info bar). ──────
const BANNER_W: f32 = 360.0;
const BANNER_H: f32 = 56.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BANNER_W,
            height: BANNER_H,
        },
    }
}

const MESSAGE: &str = "You have unsaved changes.";
const ACTION_LABEL: &str = "Save";

// Interaction crosses the actual mounted Button children. Parent part-paint
// probes remain independent and retain all drawn-label and hit-bound checks.
fn mounted_banner(
    banner: NotificationBanner,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    use openapp_widget::Sizable;
    openapp_widgets_testkit::mount(
        Size {
            width: BANNER_W,
            height: BANNER_H,
        },
        move || banner.height(BANNER_H),
    )
}

/// All four `Severity` variants and their keyed accent palette constant — the
/// exhaustive totality table (a non-exhaustive match in production re-REDs the
/// missing arm).
fn severity_table() -> [(Severity, openapp_paint::Color); 4] {
    [
        (Severity::Info, Theme::light().info),
        (Severity::Success, Theme::light().success),
        (Severity::Warning, Theme::light().warning),
        (Severity::Error, Theme::light().error),
    ]
}

/// Origins of every NON-EMPTY paragraph drawn (intrinsic size > 0), in op order.
fn paragraph_origins(mock: &MockPainter) -> Vec<Point> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } if intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0 => Some(*origin),
            _ => None,
        })
        .collect()
}

/// `true` iff a `FillRrect` carries exactly `Paint::Solid(want)`.
fn filled_rrect_with_exact_accent(mock: &MockPainter, want: openapp_paint::Color) -> bool {
    mock.calls.iter().any(|c| match c {
        PaintCall::FillRrect {
            paint: Paint::Solid(col),
            ..
        } => *col == want,
        _ => false,
    })
}

// ════════════════════════════════════════════════════════════════════════════
// (1) VISIBLE labeled button: an action banner paints a SECOND, distinct,
//     trailing-edge paragraph (the label); a no-action banner paints exactly one.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn action_renders_visible_labeled_button() {
    let (no_action_origins, with_action_origins) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // No action → ONE paragraph (the message only).
            let mut plain = notification_banner(MESSAGE).level(Severity::Warning);
            let _geometry_plain_0 = crate::common::prepare_widget_geometry(&mut plain, bounds());
            let plain_mock = paint_into_mock(&plain, bounds());

            // With action → TWO paragraphs (message + the action label).
            let mut acting = notification_banner(MESSAGE)
                .level(Severity::Warning)
                .action(ACTION_LABEL);
            let _geometry_acting_1 = crate::common::prepare_widget_geometry(&mut acting, bounds());
            let acting_mock = paint_into_mock(&acting, bounds());

            (
                paragraph_origins(&plain_mock),
                paragraph_origins(&acting_mock),
            )
        })
    });

    assert_eq!(
        no_action_origins.len(),
        1,
        "BASELINE: a banner with NO action paints exactly ONE non-empty \
         paragraph (the message). Origins: {no_action_origins:?}"
    );
    assert_eq!(
        with_action_origins.len(),
        2,
        "P64 AIRTIGHT (#8, VISIBLE button — RED on the pre-fix tree, whose paint \
         body draws no action label): a banner WITH .action(\"{ACTION_LABEL}\") \
         must paint a SECOND non-empty DrawParagraph (the action label) in \
         addition to the message. Origins: {with_action_origins:?}"
    );

    // The action label sits at the TRAILING edge: strictly right of the message.
    let msg_x = with_action_origins[0].x;
    let action_x = with_action_origins[1].x;
    assert!(
        action_x > msg_x,
        "P64 AIRTIGHT (#8, VISIBLE button placement): the action label paragraph \
         must be drawn at the trailing edge (origin.x {action_x} strictly right \
         of the message origin.x {msg_x}), not overlapping the message — so the \
         drawn button coincides with the trailing-edge hit region."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (2) HIT-GATED action: a press over the MESSAGE does NOT fire; a press on the
//     drawn button DOES. This is the headline bug arm.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn action_fires_only_on_its_button() {
    let (fired_on_message, fired_on_button) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── center-of-band click (over the message) must NOT fire ──
            let banner_msg = notification_banner(MESSAGE)
                .level(Severity::Warning)
                .action(ACTION_LABEL);
            let fires_msg = count_fires(&banner_msg.action_activated());
            // Paint once to seed cached_bounds (handle reads it).

            // The leading-content / message area: well inside the band, far from
            // the trailing edge where the action button sits.
            {
                let mut mounted = mounted_banner(banner_msg);
                mounted.click_at(openapp_geo::Point::new(
                    (Point::new(BANNER_W * 0.25, BANNER_H * 0.5)).x,
                    (Point::new(BANNER_W * 0.25, BANNER_H * 0.5)).y,
                ));
                mounted.advance(std::time::Duration::from_secs(1));
                mounted.tick_until_idle();
            }
            let on_message = fires_msg.get();

            // ── click on the drawn action button (trailing edge) MUST fire ──
            let banner_btn = notification_banner(MESSAGE)
                .level(Severity::Warning)
                .action(ACTION_LABEL);
            let fires_btn = count_fires(&banner_btn.action_activated());
            // Paint into a MockPainter so we can find the action label's drawn
            // origin and click ON it (no private-rect access from the test).
            let mut probe = notification_banner(MESSAGE)
                .level(Severity::Warning)
                .action(ACTION_LABEL);
            let _probe_geometry = crate::common::prepare_widget_geometry(&mut probe, bounds());
            let mock = paint_into_mock(&probe, bounds());
            let origins = paragraph_origins(&mock);
            // The action label is the trailing (rightmost-origin) paragraph.
            let action_origin = origins
                .iter()
                .copied()
                .max_by(|a, b| a.x.partial_cmp(&b.x).unwrap())
                .expect("at least the message paragraph is drawn");
            // Click a couple of px to the right + at band mid-height — squarely
            // inside the drawn action button, away from the message.
            {
                let mut mounted = mounted_banner(banner_btn);
                mounted.click_at(openapp_geo::Point::new(
                    (Point::new(action_origin.x + 2.0, BANNER_H * 0.5)).x,
                    (Point::new(action_origin.x + 2.0, BANNER_H * 0.5)).y,
                ));
                mounted.advance(std::time::Duration::from_secs(1));
                mounted.tick_until_idle();
            }
            let on_button = fires_btn.get();

            (on_message, on_button)
        })
    });

    assert_eq!(
        fired_on_message, 0,
        "P64 AIRTIGHT (#8, HIT GATE — RED on the pre-fix tree, whose handle() \
         gates on rect_contains(bounds, pos) = the WHOLE non-dismiss band): a \
         MouseDown over the MESSAGE (a click to read/select the text) must NOT \
         fire on_action. Counter was {fired_on_message}."
    );
    assert_eq!(
        fired_on_button, 1,
        "P64 AIRTIGHT (#8, HIT GATE): a MouseDown on the DRAWN action button \
         must fire on_action exactly once. Counter was {fired_on_button}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (3) EDGE — DISMISS still works and stays hit-bounded (the sibling affordance
//     must not be over-broadened by the action fix).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn dismiss_fires_bounded_and_message_click_does_not_dismiss() {
    let (visible_after_x, dismiss_fired, visible_after_message) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── dismiss X click flips visible→false (ONE falling edge — the
            // dismiss notification, owner ruling #1: no `on_dismiss`) ──
            let vis_a = Signal::new(true);
            let counter = count_falling_edges(&vis_a);
            let banner_a = notification_banner(MESSAGE)
                .level(Severity::Error)
                .visible(vis_a.clone())
                .dismissible(true);

            // The dismiss X is a square at the trailing edge — click its center.
            {
                let mut mounted = mounted_banner(banner_a);
                mounted.click_at(openapp_geo::Point::new(
                    (Point::new(
                        BANNER_W - 12.0 - 12.0, // CONTENT_INSET + half affordance
                        BANNER_H * 0.5,
                    ))
                    .x,
                    (Point::new(
                        BANNER_W - 12.0 - 12.0, // CONTENT_INSET + half affordance
                        BANNER_H * 0.5,
                    ))
                    .y,
                ));
                mounted.advance(std::time::Duration::from_secs(1));
                mounted.tick_until_idle();
            }
            let after_x = vis_a.peek();
            let fired = counter.get();

            // ── a band-center click does NOT dismiss (dismiss stays bounded) ──
            let vis_b = Signal::new(true);
            let banner_b = notification_banner(MESSAGE)
                .level(Severity::Error)
                .visible(vis_b.clone())
                .dismissible(true);

            {
                let mut mounted = mounted_banner(banner_b);
                mounted.click_at(openapp_geo::Point::new(
                    (Point::new(BANNER_W * 0.25, BANNER_H * 0.5)).x,
                    (Point::new(BANNER_W * 0.25, BANNER_H * 0.5)).y,
                ));
                mounted.advance(std::time::Duration::from_secs(1));
                mounted.tick_until_idle();
            }
            let after_message = vis_b.peek();

            (after_x, fired, after_message)
        })
    });

    assert!(
        !visible_after_x,
        "EDGE (dismiss): a MouseDown on the dismiss X must flip visible → false."
    );
    assert_eq!(
        dismiss_fired, 1,
        "EDGE (dismiss): `visible` must fall exactly once on the X click."
    );
    assert!(
        visible_after_message,
        "EDGE (dismiss bounded): a band-center MouseDown must NOT dismiss the \
         banner — the dismiss affordance stays hit-bounded to its drawn X."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (4) EDGE — severity accent: each variant fills with its EXACT palette const.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn each_severity_fills_exact_accent() {
    let results = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            severity_table()
                .into_iter()
                .map(|(level, want)| {
                    let mut banner = notification_banner(MESSAGE).level(level);
                    let _geometry_banner_6 =
                        crate::common::prepare_widget_geometry(&mut banner, bounds());
                    let mock = paint_into_mock(&banner, bounds());
                    filled_rrect_with_exact_accent(&mock, want)
                })
                .collect::<Vec<_>>()
        })
    });
    for ((level, want), ok) in severity_table().into_iter().zip(results) {
        assert!(
            ok,
            "EDGE (severity accent): {level:?} must fill its background rrect \
             with Paint::Solid({want:?})."
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// PROPTESTS
// ════════════════════════════════════════════════════════════════════════════
use proptest::prelude::*;

/// Map a u8 onto a `Severity` variant + its keyed accent (the totality index).
fn severity_for(idx: u8) -> (Severity, openapp_paint::Color) {
    severity_table()[(idx % 4) as usize]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `severity_accent(level)` totality: over ALL `Severity` variants the
    /// painted background fill is EXACTLY the keyed palette constant.
    #[test]
    fn prop_severity_accent_total(idx in any::<u8>()) {
        let (level, want) = severity_for(idx);
        let ok = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut banner = notification_banner(MESSAGE).level(level);
                let _geometry_banner_7 = crate::common::prepare_widget_geometry(&mut banner, bounds());
                let mock = paint_into_mock(&banner, bounds());
                filled_rrect_with_exact_accent(&mock, want)
            })
        });
        prop_assert!(
            ok,
            "severity_accent must be total: {:?} → exact {:?}",
            level, want
        );
    }

    /// `action_rect` / `dismiss_rect` derivation totality: over arbitrary bounds
    /// — including non-finite (NaN / ±Inf) and degenerate (zero / negative size)
    /// — painting the banner (with both affordances) AND dispatching a band of
    /// `MouseDown`s NEVER panics, and any non-empty paragraph the body draws into
    /// FINITE bounds lands with its origin inside those bounds (left edge >=
    /// bounds left; right of origin < bounds right by construction). The hit
    /// rects are bounded + total.
    #[test]
    fn prop_affordance_rects_inside_bounds_and_total(
        ox in prop_oneof![(-1e6f32..1e6f32), Just(f32::NAN), Just(f32::INFINITY), Just(f32::NEG_INFINITY)],
        oy in prop_oneof![(-1e6f32..1e6f32), Just(f32::NAN), Just(f32::INFINITY), Just(f32::NEG_INFINITY)],
        w  in prop_oneof![(-50f32..2000f32), Just(f32::NAN), Just(f32::INFINITY), Just(0.0f32)],
        h  in prop_oneof![(-50f32..400f32),  Just(f32::NAN), Just(f32::INFINITY), Just(0.0f32)],
        cx in -1e6f32..1e6f32,
        cy in -1e6f32..1e6f32,
    ) {
        let b = Rect { origin: Point::new (  ox,  oy ), size: Size { width: w, height: h } };
        let finite = ox.is_finite() && oy.is_finite() && w.is_finite() && h.is_finite()
            && w > 0.0 && h > 0.0;
        let (survived, origins) = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut banner = notification_banner(MESSAGE)
                    .level(Severity::Warning)
                    .dismissible(true)
                    .action(ACTION_LABEL);
                let _fires = count_fires(&banner.action_activated());
                let _geometry_banner_8 = crate::common::prepare_widget_geometry(&mut banner, b);
                let mock = paint_into_mock(&banner, b);
                // Dispatch a band of clicks (corners + center + arbitrary) — none
                // may panic regardless of bounds finiteness.
                for p in [
                    Point::new (  cx,  cy ),
                    Point::new (  ox,  oy ),
                    Point::new (  ox + w,  oy + h ),
                    Point::new (  BANNER_W * 0.25,  BANNER_H * 0.5 ),
                ] {
                    { let __w606_input_0 = &banner; let __w606_input_1 = &scope; let __w606_input_2 = p; let banner: &NotificationBanner = __w606_input_0; let scope: &SignalScope = __w606_input_1; let pos: Point = __w606_input_2;

    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    let _ = banner.handle(
        &mut ctx,
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }.build(),
    );

};
                }
                (true, paragraph_origins(&mock))
            })
        });
        prop_assert!(survived, "paint + handle must be total over non-finite/degenerate bounds");
        if finite {
            for o in &origins {
                prop_assert!(
                    o.x >= b.origin.x - 0.01 && o.x <= b.origin.x + b.size.width + 0.01,
                    "drawn paragraph origin {:?} must lie within finite bounds {:?}",
                    o, b
                );
                prop_assert!(
                    o.y >= b.origin.y - 0.01 && o.y <= b.origin.y + b.size.height + 0.01,
                    "drawn paragraph origin {:?} must lie within finite bounds {:?}",
                    o, b
                );
            }
        }
    }
}

// ── Deterministic degenerate-bounds pins (the proptest's rare arms) ──
//
// `prop_affordance_rects_inside_bounds_and_total` samples these regions
// with low probability (~9%/run), which presented as a full-suite flake.
// Pin the three minimized escapes deterministically so a regression REDs
// every run, not one run in eleven:
//   1. width < CONTENT_INSET (12px)  → message drew at x=12, OUTSIDE.
//   2. narrow width, dismissible     → action_rect's trailing-edge math
//      pushed the label to x≈-34, outside the LEADING edge.
//   3. height < line-height          → the centered message origin sat
//      ABOVE bounds.

/// Shared assertion: paint the full-affordance banner into `b` and require
/// every drawn paragraph origin inside `b` (the proptest's finite-arm body).
fn assert_paragraphs_inside(b: Rect) {
    let origins = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut banner = notification_banner(MESSAGE)
                .level(Severity::Warning)
                .dismissible(true)
                .action(ACTION_LABEL);
            let _geometry_banner_9 = crate::common::prepare_widget_geometry(&mut banner, b);
            let mock = paint_into_mock(&banner, b);
            paragraph_origins(&mock)
        })
    });
    for o in &origins {
        assert!(
            o.x >= b.origin.x - 0.01 && o.x <= b.origin.x + b.size.width + 0.01,
            "drawn paragraph origin {o:?} must lie within finite bounds {b:?} (x)"
        );
        assert!(
            o.y >= b.origin.y - 0.01 && o.y <= b.origin.y + b.size.height + 0.01,
            "drawn paragraph origin {o:?} must lie within finite bounds {b:?} (y)"
        );
    }
}

#[test]
fn sub_inset_width_banner_keeps_paragraphs_inside_bounds() {
    // The proptest's minimized failing input (2026-07-22): 1.33px wide.
    assert_paragraphs_inside(openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 1.3276289,
            height: 238.89934,
        },
    });
}

#[test]
fn narrow_but_positive_width_banner_keeps_paragraphs_inside_bounds() {
    // Wider than the inset but narrower than inset + affordances: the
    // action_rect trailing-edge derivation is the escape here.
    assert_paragraphs_inside(openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 30.0,
            height: 60.0,
        },
    });
}

#[test]
fn sub_line_height_banner_keeps_paragraphs_inside_bounds() {
    // Shorter than one line box: centering must clamp, not float the
    // message above the banner.
    assert_paragraphs_inside(openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BANNER_W,
            height: 8.0,
        },
    });
}
