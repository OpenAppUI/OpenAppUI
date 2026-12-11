//! **API next-wave card nw12b — Toolbar overflow-popup LIVENESS on the
//! CONNECTED-TREE (real-window structural-placement) layout path.**
//!
//! # The gap this witness pins (capstone blocker 3)
//!
//! The sibling `apinw_nw12` witness drives layout through
//! `Runtime::layout` directly — the `Renderable::layout` ESTIMATE path,
//! whose per-child widths are fixed 80px estimates that never get
//! stripped. A REAL window instead solves the toolbar through the
//! connected taffy tree and places children via
//! `Toolbar::structural_placement` off their SOLVED widths.
//!
//! When the overflow popup mounts, the overflowed children are stripped to
//! `Absolute` (they now live in the drawer), so on the mount-induced
//! re-solve they read back a solved width of ~0. The connected-tree
//! overflow re-decision then sums only the surviving inline widths, decides
//! "everything fits", DISSOLVES the overflow chip in `overflow_state`, and
//! flips the popup's `dismiss_when_open` liveness `false` — so the runtime's
//! per-frame self-managed-popup reconcile tears the drawer down on the SAME
//! tick the chevron click mounted it. The bar never actually widened; the
//! dissolve is a SPURIOUS artifact of the stripped-child re-read.
//!
//! `apinw_nw12` cannot catch this (it never runs the connected-tree path);
//! the consumer framedump sweep does (`behav_popup_consumer_framedump_sweep::
//! sweep_toolbar_overflow_popup_buttons_rasterize`), but only as a rasterize
//! assertion. This witness pins the liveness invariant DIRECTLY through the
//! runtime's public `popup_stack_depth()`.
//!
//! # Band-aid-immune observable
//!
//! `Runtime::popup_stack_depth()` read back off the live per-window runtime.
//! A fix that only flipped an internal toolbar flag would not move it.
//!
//! # The two arms
//!
//! - **ARM 1 (RED at HEAD):** a genuine overflow at a NARROW window must
//!   keep the drawer mounted across subsequent frames — a stripped-child
//!   re-read must NOT be mistaken for a widen that dissolves the chip.
//! - **ARM 2 (guard / inverse):** a REAL widen that fits every child inline
//!   MUST still dismiss the drawer. Proves the fix stabilises the decision
//!   without deadening the genuine dissolve dismiss (the nw12.A contract on
//!   the connected-tree path).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::{button, toolbar, ButtonVariant, CollapsePriority};

// ─────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Build the same 7-single-char-button popup-overflow toolbar the consumer
/// sweep uses (every child opts into the overflow popup via
/// `child_with_popup_builder`), as the BARE ROOT so it fills the window and
/// genuinely overflows at a narrow width.
fn overflow_toolbar_app() -> WidgetApp {
    WidgetApp::new(|| {
        let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
        for label in ["A", "B", "C", "D", "E", "F", "G"] {
            tb = tb.child_with_popup_builder(
                button(label).variant(ButtonVariant::Toolbar),
                move || Box::new(button(label).variant(ButtonVariant::Toolbar)),
            );
        }
        WidgetApp::root(tb)
    })
}

/// The chevron sits at the toolbar root's trailing edge, vertically centered
/// in its committed rect.
fn chevron_click(harness: &HeadlessHarness<WidgetApp>) -> Point {
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    let bar = harness
        .widget_bounds(root)
        .expect("toolbar bounds committed after warmup");
    Point::new(
        bar.origin.x + bar.size.width - 16.0,
        bar.origin.y + bar.size.height * 0.5,
    )
}

// ═════════════════════════════════════════════════════════════════════
// ARM 1 — the connected-tree liveness bug. A narrow bare-root toolbar
// genuinely overflows; opening the drawer must NOT dismiss it on the next
// frame just because the stripped overflowed children re-read as 0-width.
// ═════════════════════════════════════════════════════════════════════
#[test]
fn overflow_popup_survives_mount_on_connected_tree() {
    on_main(|| {
        const WINDOW: Size = Size {
            width: 200.0,
            height: 260.0,
        };
        let mut harness = HeadlessHarness::new(overflow_toolbar_app(), WINDOW);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Precondition: the toolbar genuinely overflows — the chevron click
        // is Handled and mounts the drawer.
        let click = chevron_click(&harness);
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            popup_depth(&harness) >= 1,
            "[nw12b.1 precondition] chevron click at {click:?} must mount the overflow \
             drawer on the connected-tree path (depth={})",
            popup_depth(&harness)
        );

        // THE ORACLE: pump further production frames. The bar has NOT
        // widened, so the overflow chip is still real — the drawer MUST
        // stay mounted. Pre-fix, the mount-induced re-solve strips the
        // overflowed children to 0-width, the overflow re-decision decides
        // "everything fits", the liveness flag flips false, and the
        // self-managed reconcile dismisses the drawer → depth collapses to 0.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "[nw12b.1 ORACLE] the overflow drawer must SURVIVE subsequent frames while the \
             bar is still overflowing — a stripped-child re-read must not be mistaken for a \
             chip dissolve. The drawer was spuriously torn down (depth={})",
            popup_depth(&harness)
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
// ARM 2 — inverse guard. A REAL widen that fits every child inline MUST
// still dismiss the drawer (the nw12.A dissolve contract, on the
// connected-tree path). Proves the ARM-1 stabilisation does not deaden the
// genuine dissolve dismiss.
// ═════════════════════════════════════════════════════════════════════
#[test]
fn genuine_widen_still_dismisses_on_connected_tree() {
    on_main(|| {
        const NARROW: Size = Size {
            width: 200.0,
            height: 260.0,
        };
        let mut harness = HeadlessHarness::new(overflow_toolbar_app(), NARROW);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Open the drawer while narrow.
        let click = chevron_click(&harness);
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = click;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            popup_depth(&harness) >= 1,
            "[nw12b.2 precondition] drawer must mount while narrow (depth={})",
            popup_depth(&harness)
        );

        // THE ADVERSITY: widen the window so all 7 single-char buttons fit
        // inline (each solves to ~34px; 7·34 + gaps ≪ 900) and the overflow
        // chip GENUINELY dissolves.
        harness.resize(Size {
            width: 900.0,
            height: 260.0,
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            0,
            "[nw12b.2 ORACLE / inverse] widening so every child fits inline dissolves the \
             overflow chip — the drawer hanging off the vanished chip MUST auto-dismiss. \
             The stabilised liveness must still fire the genuine dissolve dismiss (depth={})",
            popup_depth(&harness)
        );
    });
}
