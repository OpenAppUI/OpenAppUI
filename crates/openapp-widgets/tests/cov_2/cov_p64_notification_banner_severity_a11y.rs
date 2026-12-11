//! phase6.4-airtight Wave 3 COVERAGE — `notification_banner.rs` a11y publish +
//! severity-keyed live-region + the dismiss-X hit / `visible` falling edge / repeated
//! dismiss arms. These exercise REAL production branches the Wave-1/2 witnesses
//! (`behav_p64_notification_banner`, `harden_p64_notification_banner_action_button`)
//! left uncovered:
//!
//!   * `<NotificationBanner as Widget>::accessibility()` (src:583-601) — the
//!     published `AccessibilityNode`: `role == AxRole::Alert`, `name == message`,
//!     `value == None`, and `state.live_region` keyed by `Severity`
//!     (Info/Success → `Polite`, Warning/Error → `Assertive`). The hidden arm
//!     (`visible == false`, src:584-585) suppresses the node (`None`). NO existing
//!     test touches `accessibility()` for this widget.
//!   * `Widget::handle` dismiss path (src:530-542) located via the PAINTED
//!     dismiss-X bars (band-aid-immune: we click where the X was actually drawn,
//!     not a private rect) → flips `visible` → false exactly once (the dismiss
//!     notification, owner ruling #1: no `on_dismiss`).
//!   * `Widget::handle` hidden early-return (src:521-523) — a SECOND
//!     dismiss-click after the banner is already hidden returns `Ignored` and does
//!     NOT produce a second falling edge (the repeated-dismiss arm).
//!   * The Info / Success / Error severity accent fills (src:155-162) — the three
//!     non-Warning arms — each via the MockPainter `FillRrect` exact palette
//!     constant (the Wave-1 witness pinned ONLY Warning; the harden witness pins
//!     all four but this re-derives the three here so the live-region pairing per
//!     variant is anchored to its OBSERVED band color too).
//!
//! # Band-aid immunity
//!
//! Every assertion reads a REAL observable after the genuine production body ran:
//! the published `AccessibilityNode` (`Widget::accessibility(&self)` — the exact
//! entry `Runtime::publish_ax` invokes), the `MockPainter` op-stream (`FillRrect`
//! exact color + the painted dismiss mark's geometry), a `Signal<bool>` value via
//! `peek()`, and a falling-edge spy over the bound `visible` Signal (the dismiss notification).
//! No getter / return-value / source-string proxy. Each test would FAIL if its
//! branch misbehaved:
//!   - swap the live-region severity split → the `Polite`/`Assertive` arm re-REDs;
//!   - drop the `name` / role / hidden-suppression → that arm re-REDs;
//!   - revert the dismiss `visible.set(false)` → the dismiss
//!     arm re-REDs; broaden the hidden early-return → the repeated-dismiss arm
//!     re-fires the counter and re-REDs;
//!   - hard-code / default a wrong accent → the Info/Success/Error fill arm re-REDs.
//!
//! DO NOT delete, #[ignore], or weaken this test. Run (single named target only —
//! never the whole-crate suite, which carries a future-phase RED backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test cov_p64_notification_banner_severity_a11y
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Paint;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{notification_banner, Severity};

#[allow(unused_imports)]
use crate::common;
use common::{count_falling_edges, on_main, paint_into_mock, MockPainter, PaintCall};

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

/// The centre of the painted dismiss mark. The banner draws its dismiss X as
/// the icon set's close glyph — its only icon image (w5-146) — so the dismiss
/// hit-region is wherever that image landed: clicking its centre hits the
/// drawn affordance WITHOUT reaching into the private `dismiss_rect`. Returns
/// `None` when no icon image was recorded (e.g. a non-dismissible banner).
fn painted_x_center(mock: &MockPainter) -> Option<Point> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for rect in &mock.image_rects {
        min_x = min_x.min(rect.origin.x);
        min_y = min_y.min(rect.origin.y);
        max_x = max_x.max(rect.origin.x + rect.size.width);
        max_y = max_y.max(rect.origin.y + rect.size.height);
    }
    (!mock.image_rects.is_empty()).then(|| Point::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0))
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
// (1) A11Y PUBLISH — role(Alert) + name == message + value None, on a VISIBLE
//     banner. The `accessibility()` entry `Runtime::publish_ax` invokes.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn visible_banner_publishes_alert_role_and_message_name() {
    let node = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let banner = notification_banner(MESSAGE)
                .level(Severity::Info)
                .visible(visible);
            Widget::accessibility(&banner)
        })
    });

    let node = node.expect(
        "COV (a11y publish): a VISIBLE NotificationBanner must publish an \
         AccessibilityNode (the AxRole::Alert live-region node), not None.",
    );
    assert_eq!(
        node.role,
        openapp_a11y::AxRole::Alert,
        "COV (a11y publish): the banner publishes AxRole::Alert (the same role \
         Toast uses — there is no AxRole::Status). Got {:?}.",
        node.role
    );
    assert_eq!(
        node.name.as_deref(),
        Some(MESSAGE),
        "COV (a11y publish): the AT name must be the banner message verbatim so \
         the alert is announced. Got {:?}.",
        node.name
    );
    assert!(
        node.value.is_none(),
        "COV (a11y publish): an alert banner carries no AX value (name-only). \
         Got {:?}.",
        node.value
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (2) A11Y LIVE-REGION SPLIT — the severity → AxLiveRegion mapping (the branch
//     no Wave-1/2 witness touches): Info/Success → Polite, Warning/Error →
//     Assertive. A swapped split re-REDs the misrouted arm.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn live_region_is_keyed_by_severity() {
    use openapp_a11y::AxLiveRegion;
    let live = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            [
                Severity::Info,
                Severity::Success,
                Severity::Warning,
                Severity::Error,
            ]
            .into_iter()
            .map(|level| {
                let banner = notification_banner(MESSAGE).level(level);
                Widget::accessibility(&banner)
                    .expect("a visible banner publishes a node")
                    .state
                    .live_region
            })
            .collect::<Vec<_>>()
        })
    });

    // Info, Success → Polite (announce when idle); Warning, Error → Assertive
    // (announce immediately).
    assert_eq!(
        live[0],
        Some(AxLiveRegion::Polite),
        "COV (live-region): Severity::Info must publish AxLiveRegion::Polite. \
         Got {:?}.",
        live[0]
    );
    assert_eq!(
        live[1],
        Some(AxLiveRegion::Polite),
        "COV (live-region): Severity::Success must publish AxLiveRegion::Polite. \
         Got {:?}.",
        live[1]
    );
    assert_eq!(
        live[2],
        Some(AxLiveRegion::Assertive),
        "COV (live-region): Severity::Warning must publish \
         AxLiveRegion::Assertive. Got {:?}.",
        live[2]
    );
    assert_eq!(
        live[3],
        Some(AxLiveRegion::Assertive),
        "COV (live-region): Severity::Error must publish \
         AxLiveRegion::Assertive. Got {:?}.",
        live[3]
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (3) A11Y HIDDEN SUPPRESSION — a banner with visible == false is AT-inert
//     (accessibility() returns None), consistent with the paint gate. Flipping
//     the SAME signal true re-publishes the node.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn hidden_banner_suppresses_ax_node_and_reappears_when_shown() {
    let (hidden_is_none, shown_is_some) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(false);
            let banner = notification_banner(MESSAGE)
                .level(Severity::Error)
                .visible(visible.clone());
            let hidden = Widget::accessibility(&banner).is_none();
            // Flip the SAME caller-owned signal → the node reappears.
            visible.set(true);
            let shown = Widget::accessibility(&banner).is_some();
            (hidden, shown)
        })
    });

    assert!(
        hidden_is_none,
        "COV (a11y hidden): a banner with visible == false must suppress its AX \
         node (return None) so it is AT-inert, consistent with the paint gate."
    );
    assert!(
        shown_is_some,
        "COV (a11y hidden): flipping the SAME visible signal to true must \
         re-publish the AX node (the gate reads the live signal value)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (4) DISMISS-X HIT + FALLING EDGE + REPEATED DISMISS — click the PAINTED X
//     (located via the recorded fill_rect bars, not a private rect): flips
//     visible → false (one falling edge). A SECOND click (banner now
//     hidden) hits the handle() hidden early-return → Ignored, no second edge
//     NOT re-fire (the repeated-dismiss arm).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn dismiss_x_click_fires_once_and_repeated_click_is_inert() {
    let (visible_after_first, fired_after_first, visible_after_second, fired_after_second) =
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let visible = Signal::new(true);
                // Owner ruling #1: the dismiss notification is the bound
                // `visible` Signal's falling edge (no `on_dismiss`).
                let counter = count_falling_edges(&visible);
                let banner = notification_banner(MESSAGE)
                    .level(Severity::Warning)
                    .visible(visible.clone())
                    .dismissible(true);

                // Paint once to (a) seed cached_bounds for the hit-test and
                // (b) record where the dismiss X actually drew.
                let mut probe = notification_banner(MESSAGE)
                    .level(Severity::Warning)
                    .dismissible(true);
                let _probe_geometry = crate::common::prepare_widget_geometry(&mut probe, bounds());
                let mock = paint_into_mock(&probe, bounds());
                let x_center = painted_x_center(&mock).expect(
                    "a dismissible banner must paint its dismiss X (the icon set's close glyph)",
                );

                use openapp_widget::Sizable;
                let mut mounted = openapp_widgets_testkit::mount(
                    Size {
                        width: BANNER_W,
                        height: BANNER_H,
                    },
                    move || banner.height(BANNER_H),
                );
                // FIRST click on the drawn X → dismiss = ONE falling edge.
                {
                    mounted.click_at(openapp_geo::Point::new(x_center.x, x_center.y));
                    mounted.advance(std::time::Duration::from_secs(1));
                    mounted.tick_until_idle();
                }
                let v1 = visible.peek();
                let f1 = counter.get();

                // SECOND click at the same spot — the banner is now hidden, so
                // handle() early-returns Ignored (src:521-523). No second
                // falling edge and visible stays false.
                {
                    mounted.click_at(openapp_geo::Point::new(x_center.x, x_center.y));
                    mounted.advance(std::time::Duration::from_secs(1));
                    mounted.tick_until_idle();
                }
                let v2 = visible.peek();
                let f2 = counter.get();

                (v1, f1, v2, f2)
            })
        });

    assert!(
        !visible_after_first,
        "COV (dismiss): a MouseDown on the painted dismiss X must flip \
         visible → false."
    );
    assert_eq!(
        fired_after_first, 1,
        "COV (dismiss): `visible` must fall exactly once on the X click. \
         Counter was {fired_after_first}."
    );
    assert!(
        !visible_after_second,
        "COV (repeated dismiss): a second click on an already-hidden banner must \
         leave visible == false (no flip back)."
    );
    assert_eq!(
        fired_after_second, 1,
        "COV (repeated dismiss): a second click while hidden must hit handle()'s \
         hidden early-return (Ignored) and NOT produce a second edge — the counter \
         stays 1, not {fired_after_second}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (5) NON-WARNING SEVERITY ACCENTS — the Info / Success / Error arms each fill
//     the background rrect with their EXACT palette constant (the Wave-1 witness
//     pinned only Warning). Pins the SPECIFIC color by value (Color(pub u32),
//     #[derive(PartialEq, Eq)]) so a wrong / default / hard-coded color re-REDs.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn info_success_error_fill_their_exact_accents() {
    let table: [(Severity, openapp_paint::Color); 3] = [
        (Severity::Info, openapp_style::Theme::light().info),
        (Severity::Success, openapp_style::Theme::light().success),
        (Severity::Error, openapp_style::Theme::light().error),
    ];
    let results = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            table
                .into_iter()
                .map(|(level, want)| {
                    let mut banner = notification_banner(MESSAGE).level(level);
                    let _geometry_banner_1 =
                        crate::common::prepare_widget_geometry(&mut banner, bounds());
                    let mock = paint_into_mock(&banner, bounds());
                    filled_rrect_with_exact_accent(&mock, want)
                })
                .collect::<Vec<_>>()
        })
    });
    for ((level, want), ok) in table.into_iter().zip(results) {
        assert!(
            ok,
            "COV (severity accent): {level:?} must fill its background rrect with \
             Paint::Solid({want:?}) — the exact palette constant."
        );
    }
}
