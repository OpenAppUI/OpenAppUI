//! **G44a / card K2 — a HIDDEN `NotificationBanner` reserves ZERO layout
//! slot.**
//!
//! The shipped banner's paint gate already records zero drawing primitives
//! when `visible == false` (the self-managing show/hide idiom), but its SIZE
//! contribution did NOT follow: `Renderable::layout` (and the sibling
//! `Widget::measure_context` connected-tree source) returned the full
//! `band_h` UNCONDITIONALLY, so a hidden banner left a dead, band-tall HOLE
//! in the page chrome — the siblings below it sat a full band-height too low.
//!
//! This witness pins the target: a settled-hidden banner contributes height
//! `0.0` to the layout (both the single-leaf `Renderable::layout` driver and
//! the reconciled connected solve via `measure_context`, kept in lockstep by
//! the `band_metrics` SSOT), and a `visible` flip RELAYOUTS the slot — the
//! band-slot appears on show, and collapses again once the exit slide has
//! settled out (not merely on the logical flip, so the slide still paints its
//! exit right up to clearing the slot).
//!
//! Band-aid-immune: the assertions read GENUINE resolved rects — the
//! production connected solve's per-child `WidgetBounds` (`lay_out_column`)
//! and the real `Renderable::layout` return `Size` (`lay_out_leaf`) — never a
//! getter / flag the fix could invent. A visible banner is the regression
//! arm: it MUST still reserve `band_h` (the existing paint goldens + the
//! `band_metrics` SSOT stay byte-identical).
//!
//! # Cells
//!
//!  * `hidden_banner_collapses_slot_in_column` — a `Column [box, banner, box]`
//!    solved through the production connected path: a HIDDEN banner's own
//!    resolved rect is zero-height and the trailing sibling sits directly
//!    below the leading box (as if the banner were absent), while an
//!    otherwise-identical VISIBLE banner reserves its `band_h` band and
//!    displaces the sibling down by exactly that band (the regression arm).
//!
//!  * `hidden_banner_leaf_layout_zero_height` /
//!    `visible_banner_leaf_layout_reports_band` — the single-leaf
//!    `Renderable::layout` driver reports height `0.0` when hidden and the
//!    full band when visible (the `band_metrics` SSOT lockstep).
//!
//!  * `flip_visible_relayouts_and_settle_collapses` (macOS/Skia harness) — a
//!    LIVE `visible` flip through the real runtime: cold-hidden collapses the
//!    slot; showing RELAYOUTS the band-slot in; hiding KEEPS the slot while
//!    the exit slide is mid-flight; and once the slide SETTLES the slot
//!    collapses to zero — proving the settle edge triggers a relayout, not
//!    just a repaint.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{BoxConstraints, Size};
use openapp_signals::Signal;
use openapp_widgets::{column, notification_banner, Severity};

use common::{lay_out_column, on_main, solved_size, test_box};

// Leading / trailing sibling heights (distinct, so a mis-indexed rect is
// obvious) and the cross-axis width offered to the column.
const H_LEAD: f32 = 30.0;
const H_TRAIL: f32 = 40.0;
const BOX_W: f32 = 200.0;
const VIEWPORT: BoxConstraints = BoxConstraints {
    min: Size {
        width: 0.0,
        height: 0.0,
    },
    // Finite max-height so Taffy's `Definite` available space resolves; wide
    // enough that the full-bleed band takes a finite width.
    max: Size {
        width: 400.0,
        height: 5000.0,
    },
};

// Taffy whole-pixel rounding can shift a stacked boundary by ~1px per rounded
// coordinate; this absorbs the compounded drift on the y-position asserts.
const EPS_POS: f32 = 1.5;
// A collapsed slot must be *zero* height — a tight tolerance the band-tall
// (~42px) HEAD reservation cannot sneak under.
const EPS_ZERO: f32 = 0.5;

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 1 — CONNECTED SOLVE: a hidden banner reserves no slot; a visible one
//  reserves its band (regression).
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn hidden_banner_collapses_slot_in_column() {
    on_main(|| {
        // VISIBLE banner column — the regression reference. child_rects:
        // [0] lead box, [1] banner, [2] trail box.
        let vis = lay_out_column(
            || {
                column()
                    .child(test_box(BOX_W, H_LEAD))
                    .child(
                        notification_banner("You have unsaved changes.")
                            .level(Severity::Warning)
                            .visible(Signal::new(true)),
                    )
                    .child(test_box(BOX_W, H_TRAIL))
            },
            VIEWPORT,
        );
        let vis_rects = vis.child_rects();
        assert_eq!(vis_rects.len(), 3, "expected 3 children in the column");
        let band_h = vis_rects[1].size.height;
        assert!(
            band_h > 1.0,
            "a VISIBLE banner must reserve a real band slot; got height {band_h}"
        );
        // Regression arm: the trailing sibling sits a full band below the lead.
        assert!(
            (vis_rects[2].origin.y - (H_LEAD + band_h)).abs() <= EPS_POS,
            "VISIBLE regression: trailing sibling must sit below the reserved \
             band (expected y≈{}, got {})",
            H_LEAD + band_h,
            vis_rects[2].origin.y
        );

        // HIDDEN banner column — identical topology, banner bound false.
        let hid = lay_out_column(
            || {
                column()
                    .child(test_box(BOX_W, H_LEAD))
                    .child(
                        notification_banner("You have unsaved changes.")
                            .level(Severity::Warning)
                            .visible(Signal::new(false)),
                    )
                    .child(test_box(BOX_W, H_TRAIL))
            },
            VIEWPORT,
        );
        let hid_rects = hid.child_rects();
        assert_eq!(hid_rects.len(), 3, "expected 3 children in the column");

        // (a) the hidden banner's OWN resolved rect collapses to zero height.
        assert!(
            hid_rects[1].size.height <= EPS_ZERO,
            "a HIDDEN banner must reserve ZERO layout slot; its rect still \
             reserved height {} (the dead-hole regression)",
            hid_rects[1].size.height
        );
        // (b) the trailing sibling sits directly below the lead box — as if
        // the banner were absent.
        assert!(
            (hid_rects[2].origin.y - H_LEAD).abs() <= EPS_POS,
            "a HIDDEN banner must not displace its siblings: the trailing box \
             should sit at y≈{H_LEAD} (right below the lead box), got {}",
            hid_rects[2].origin.y
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 2 — SINGLE-LEAF driver: `Renderable::layout` height gate.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn hidden_banner_leaf_layout_zero_height() {
    on_main(|| {
        let banner = || {
            notification_banner("You have unsaved changes.")
                .level(Severity::Warning)
                .visible(Signal::new(false))
        };
        let size = solved_size(VIEWPORT, banner);
        assert!(
            size.height <= EPS_ZERO,
            "Renderable::layout of a HIDDEN banner must report height 0.0; got {}",
            size.height
        );
    });
}

#[test]
fn visible_banner_leaf_layout_reports_band() {
    on_main(|| {
        let banner = || {
            notification_banner("You have unsaved changes.")
                .level(Severity::Warning)
                .visible(Signal::new(true))
        };
        let size = solved_size(VIEWPORT, banner);
        // Regression arm: a visible banner still reports its full band — the
        // `band_metrics` SSOT the paint goldens depend on.
        assert!(
            size.height > 1.0,
            "Renderable::layout of a VISIBLE banner must report its band \
             height; got {}",
            size.height
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 3 — LIVE runtime: a `visible` flip relayouts the slot; the exit-slide
//  SETTLE (not the logical flip) collapses it.
// ═══════════════════════════════════════════════════════════════════════════

#[cfg(target_os = "macos")]
mod live {
    use super::*;
    use std::time::Duration;

    use openapp_geo::WidgetId;
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::WindowId;
    use openapp_signals::SignalRuntime;
    use openapp_style::Theme;
    use openapp_widget::WidgetApp;
    use openapp_widgets::spacer;

    const WIN: Size = Size {
        width: 360.0,
        height: 200.0,
    };

    fn harness_with_banner(visible: Signal<bool>) -> HeadlessHarness<WidgetApp> {
        let app = WidgetApp::new_once(move || {
            let banner = notification_banner("You have unsaved changes.")
                .level(Severity::Warning)
                .visible(visible)
                .dismissible(true);
            WidgetApp::root(column().child(banner).child(spacer()))
        })
        .theme(Signal::new(Theme::light()));
        {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        }
    }

    /// The banner's GENUINE resolved rect from the connected solve's per-child
    /// `WidgetBounds` (the `lay_out_column` production-bounds idiom, driven
    /// live). Locates the banner by the `banner_state` arena-walk.
    fn banner_rect(
        harness: &HeadlessHarness<WidgetApp>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let root = runtime.root().unwrap();
        let mut stack = vec![root];
        let mut banner_id: Option<WidgetId> = None;
        while let Some(id) = stack.pop() {
            if let Some(w) = arena.get(id) {
                if w.type_name() == "NotificationBanner" {
                    banner_id = Some(id);
                    break;
                }
                let mut ch = Vec::new();
                w.children(&mut ch);
                stack.extend(ch);
            }
        }
        drop(arena);
        runtime
            .bounds_for_test_support()
            .get(banner_id.expect("NotificationBanner in arena"))
            .expect("banner has resolved bounds")
    }

    #[test]
    fn flip_visible_relayouts_and_settle_collapses() {
        common::on_main(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            openapp_widget::animation::set_reduce_motion_for_test(false);

            // Cold-constructed HIDDEN: the slot must collapse from frame one.
            let visible = Signal::new(false);
            let mut harness = harness_with_banner(visible.clone());
            {
                let __w606_frame_count: u64 = 2;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let h_cold = banner_rect(&harness).size.height;
            assert!(
                h_cold <= EPS_ZERO,
                "a cold-constructed HIDDEN banner must reserve ZERO slot from \
                 the first frame; got height {h_cold}"
            );

            // SHOW: the flip must RELAYOUT the band slot in.
            visible.set(true);
            SignalRuntime::flush();
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            harness.settle(Duration::from_millis(16), 64);
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let h_shown = banner_rect(&harness).size.height;
            assert!(
                h_shown > 1.0,
                "flipping visible→true must relayout the band slot in; the \
                 banner rect is still collapsed at height {h_shown}"
            );

            // HIDE: the exit slide runs. The slot is RETAINED while the band
            // slides out (documented behavior — the band paints its exit right
            // up to clearing the slot).
            visible.set(false);
            SignalRuntime::flush();
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            harness.advance(Duration::from_millis(60));
            let h_mid = banner_rect(&harness).size.height;
            assert!(
                h_mid > 1.0,
                "while the exit slide is MID-flight the band must keep its slot \
                 (so it can paint its exit); got height {h_mid}"
            );

            // SETTLE: once the slide clears, the slot collapses — the settle
            // edge triggers a RELAYOUT, not merely a repaint.
            harness.settle(Duration::from_millis(16), 64);
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let h_settled = banner_rect(&harness).size.height;
            assert!(
                h_settled <= EPS_ZERO,
                "after the exit slide SETTLES the slot must collapse to zero; \
                 it is still reserving height {h_settled} (the settle edge did \
                 not relayout — a dead hole persists)"
            );

            openapp_widget::animation::set_reduce_motion_for_test(true);
        });
    }
}
