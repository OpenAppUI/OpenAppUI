//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ BEHAVIORAL WITNESS — Card FT1 / K9: a DEVELOPER-DECLARED definite size ║
//! ║ on a structural self-pinning container MUST survive the G59 flex-axis  ║
//! ║ freeing. A self-DERIVED (echoed) pin still yields. RED at HEAD (the     ║
//! ║ benchmark regression) -> GREEN with the fix. DO NOT `#[ignore]`.        ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # The defect this pins
//!
//! Commit 16bc0cb26 (G59/K9) taught the structural self-pin
//! (`own_size_pin_size`) to FREE a flex-driven axis so a `.fill()` container
//! participates in redistribution across solves: a `flex_grow` MAIN axis is
//! stamped `Auto`, and a `Stretch` CROSS axis is stamped `Percent(1.0)`
//! (tracking the parent, never freezing). That is correct for a genuinely
//! self-derived pin — the `.fill()` Stack echoing its own solved box.
//!
//! But the freeing was UNCONDITIONAL on the mechanism, blind to whether the
//! developer had EXPLICITLY declared a definite size on that axis. A
//! `stack().width(Px(300))` mounted as a stretch cross-child of a `column()`
//! (cross axis = width, `align_items: Stretch` by default) had its declared
//! 300px OVERWRITTEN by `Percent(1.0)` — it stretched to the full viewport
//! (1200px). An explicit declaration is authoritative and must NEVER be freed.
//!
//! # The arms
//!
//! 1. `declared_px_cross_axis_survives_self_pin` — the KEEP case: a
//!    `stack().width(Px(300))` cross-child of a column commits its declared
//!    300px and HOLDS it across a sibling-driven relayout. (RED at HEAD:
//!    committed 1200px.)
//! 2. `underived_stretch_cross_axis_still_tracks_parent` — the YIELD case
//!    (green at HEAD and after): a bare `stack()` (NO declared width) as a
//!    stretch cross-child TRACKS the parent's full width (1200px). Proves the
//!    fix did not disable freeing wholesale — only a declared axis is spared.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets \
//!   --test behav_k9_declared_size_survives_structural_self_pin
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, test_box};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Dimension, Sizable, WidgetApp};
use openapp_widgets::{column, stack, text, Stack};

/// Whole-px structural arithmetic; the defect signal is a WHOLE stretch
/// (300 -> 1200 px wide), never a rounding nudge.
const TOLERANCE_PX: f32 = 0.5;

const VIEWPORT_W: f32 = 1200.0;
const DECLARED_W: f32 = 300.0;

const LABEL_LONG: &str = "Alpha Beta Gamma Delta";
const LABEL_SHORT: &str = "Alpha";

/// The committed box of the fixture's stack, read off the live MAIN runtime.
fn stack_box(
    h: &HeadlessHarness<WidgetApp>,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root mounted");
    let sid = {
        (rt).find(openapp_platform::query::Query::of::<Stack>().in_subtree(root))
            .first()
            .copied()
    }
    .expect("Stack in the arena");
    rt.bounds_for_test_support()
        .get(sid)
        .expect("committed bounds for the stack")
}

/// The fixture: a self-pinning `Stack` (wrapping a reactive label so a
/// descendant edit drives the partial relayout that re-visits the stack node)
/// as a stretch cross-child of a `column()`, above a plain sibling.
/// `declared_width` pins the stack's own cross box when `Some`.
fn build_harness(label: Signal<String>, declared_width: Option<f32>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let mut st = stack()
            .child(test_box(80.0, 32.0))
            .child(text(label.clone()));
        if let Some(w) = declared_width {
            st = st.width(Dimension::Px(w));
        }
        WidgetApp::root(column().child(st).child(test_box(100.0, 40.0)))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: VIEWPORT_W,
            height: 600.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ════════════════════════════════════════════════════════════════════════
// ARM 1 — the KEEP case: a DECLARED px cross axis survives the self-pin.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn declared_px_cross_axis_survives_self_pin() {
    on_main(|| {
        let label = Signal::new(LABEL_LONG.to_string());
        let mut h = build_harness(label.clone(), Some(DECLARED_W));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let box0 = stack_box(&h);
        assert!(
            (box0.size.width - DECLARED_W).abs() <= TOLERANCE_PX,
            "[K9 keep premise] the declared {DECLARED_W}px width on a stretch cross-child stack \
             must be honored — the structural self-pin must NOT free a developer-declared axis \
             to Percent(1.0); got {box0:?}"
        );

        // The declared width must SURVIVE a partial relayout driven from inside
        // the stack (a reactive descendant edit re-visits the stack node and
        // re-runs the own_size pin).
        label.set(LABEL_SHORT.to_string());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let box1 = stack_box(&h);
        assert!(
            (box1.size.width - DECLARED_W).abs() <= TOLERANCE_PX,
            "[K9 keep] the declared {DECLARED_W}px width must PERSIST across the partial relayout; \
             got {box1:?} (was {box0:?})"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 2 — the YIELD case: an UNDERIVED stretch cross axis still tracks the
// parent (freed). Green at HEAD and after — proves the fix spares ONLY the
// declared axis, leaving the G59 freeing intact everywhere else.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn underived_stretch_cross_axis_still_tracks_parent() {
    on_main(|| {
        let label = Signal::new(LABEL_LONG.to_string());
        let mut h = build_harness(label.clone(), None);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let box0 = stack_box(&h);
        assert!(
            (box0.size.width - VIEWPORT_W).abs() <= TOLERANCE_PX,
            "[K9 yield premise] a bare stack (NO declared width) as a stretch cross-child must \
             TRACK the parent's full {VIEWPORT_W}px width — the self-pin frees the undeclared \
             stretch axis to Percent(1.0); got {box0:?}"
        );

        label.set(LABEL_SHORT.to_string());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let box1 = stack_box(&h);
        assert!(
            (box1.size.width - VIEWPORT_W).abs() <= TOLERANCE_PX,
            "[K9 yield] the undeclared stretch cross axis must keep tracking the parent across the \
             partial relayout (never froze to a stale box); got {box1:?} (was {box0:?})"
        );
    });
}
