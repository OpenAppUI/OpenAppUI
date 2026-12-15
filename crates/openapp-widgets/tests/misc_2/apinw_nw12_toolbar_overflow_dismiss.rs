//! **API next-wave card nw12 — Toolbar overflow popup auto-dismiss on
//! chip DISSOLVE (anchor-liveness / popup-dismiss family).**
//!
//! # The gap this witness pins
//!
//! When a width change re-fits every toolbar item so the overflow
//! indicator ("More" chip) DISSOLVES *while the overflow popup is open*,
//! the popup must AUTO-DISMISS — the chip it hangs off no longer exists,
//! so a lingering drawer floating over nothing is incoherent. The fix
//! enrolls the toolbar overflow popup in the SAME per-frame popup-dismiss
//! reconcile menus / pickers use (`Popup::dismiss_when_open` bound to a
//! toolbar-owned `Signal<bool>` that tracks the live overflow indicator),
//! rather than inventing a new mechanism.
//!
//! # Relationship to the existing spec witness
//!
//! `behav_adv_c2_c4_toolbar_overflow.rs` (Cell 1, Oracle 2) asserts that
//! a plain re-layout which dissolves overflow leaves the popup stack at
//! depth 1 — but it reads that depth IMMEDIATELY after `runtime.layout`,
//! WITHOUT ticking. The auto-dismiss lives in the per-frame `tick`
//! reconcile (Step-4a), exactly like the anchor-liveness / self-managed
//! popup families. So that witness stays GREEN (it never ticks), and this
//! witness drives the reconcile via `runtime.tick(...)` to observe the
//! dismiss. The two are complementary, not contradictory.
//!
//! # Band-aid-immune observables
//!
//! - `Runtime::popup_stack_depth()` — the open drawer's presence, read
//!   back off the live runtime through the public API. A fix that merely
//!   flipped an internal toolbar flag would NOT move this.
//! - Arena `Button` census (`type_name() == "Button"`, id > toolbar id) —
//!   proves the popup's REAL replica content is actually reclaimed from
//!   the arena (no orphan overlay node lingers), not just popped off a
//!   depth counter.
//!
//! The witness asserts observable teardown through the runtime, never a
//! private field the fix introduces.

#![forbid(unsafe_code)]
#![allow(clippy::clone_on_copy)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::Runtime;
use openapp_widgets::{button, toolbar, ButtonVariant, CollapsePriority, Toolbar};

use std::num::NonZeroU64;
use std::sync::{Mutex, OnceLock};

// ─────────────────────────────────────────────────────────────────────
// Fixtures / helpers — mirror the `behav_adv_c2_c4_*` sibling shape.
// ─────────────────────────────────────────────────────────────────────

/// Per-test fresh WindowId counter (independent per-window Runtime under
/// nextest's parallel run). Distinct base from the sibling witness.
fn fresh_window_id() -> WindowId {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let m = COUNTER.get_or_init(|| Mutex::new(9300));
    let mut g = m.lock().expect("counter mutex poisoned");
    let v = *g;
    *g = v.wrapping_add(1);
    WindowId::from_raw(NonZeroU64::new(v.max(1)).expect("non-zero id"))
}

/// Read the toolbar's live overflow snapshot `(visible, overflowed,
/// show_indicator)` back off the arena.
fn overflow_snapshot(runtime: &Runtime, toolbar_id: WidgetId) -> (Vec<usize>, Vec<usize>, bool) {
    let arena = runtime.arena();
    let w = arena
        .get(toolbar_id)
        .expect("toolbar must be present in arena");
    let any = w as &dyn std::any::Any;
    let tb = any
        .downcast_ref::<Toolbar>()
        .expect("arena widget at toolbar_id must downcast to Toolbar");
    tb.overflow_snapshot()
}

/// Count arena `Button`s whose raw id is strictly greater than the
/// toolbar root's id — exactly the mounted popup-content replica buttons
/// (the toolbar's inline buttons were inserted BEFORE the toolbar root
/// and so carry strictly-lower ids). Zero after the popup is reclaimed.
fn popup_content_button_count(runtime: &Runtime, toolbar_id: WidgetId) -> usize {
    let arena = runtime.arena();
    let toolbar_raw = toolbar_id.raw().get();
    let mut count = 0usize;
    for raw in (toolbar_raw + 1)..(toolbar_raw + 256) {
        let id = WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero raw"));
        if let Some(w) = arena.get(id) {
            if w.type_name() == "Button" {
                count += 1;
            }
        }
    }
    count
}

/// Build + insert a 7-single-char-button toolbar with popup replicas; set
/// it as root. Mirrors the sibling `build_toolbar_with_popup_replicas`.
fn build_toolbar_with_popup_replicas(runtime: &mut Runtime) -> WidgetId {
    let tb = openapp_widget::build_arena::paint_build(|| {
        let mut t = toolbar().collapse_priority(CollapsePriority::RightToLeft);
        for label in ["A", "B", "C", "D", "E", "F", "G"] {
            let owned = label.to_string();
            t = t.child_with_popup_builder(
                button(label).variant(ButtonVariant::Toolbar),
                move || -> Box<dyn openapp_widget::Widget> {
                    Box::new(button(owned.clone()).variant(ButtonVariant::Toolbar))
                },
            );
        }
        t
    });
    let toolbar_box: Box<dyn openapp_widget::Widget> = Box::new(tb);
    let (toolbar_id, _) = runtime.insert_dyn_scoped(toolbar_box);
    runtime.set_root(toolbar_id);
    toolbar_id
}

use openapp_paint::test_support::mock::MockPainter;
/// Drive ONE production frame at `width` (runs tick Step-4a reconcile +
/// Step-1 deferred-drop drain), so an overflow-dissolve committed by the
/// preceding `runtime.layout(width)` is observed and torn down.
fn pump(runtime: &mut Runtime, width: f32) {
    let mut painter = MockPainter::default();
    runtime.tick(
        &[],
        Size {
            width,
            height: Toolbar::stock_bar_height_for_test(),
        },
        &mut painter,
    );
}

fn layout_at(runtime: &mut Runtime, width: f32) {
    runtime.layout(Size {
        width,
        height: Toolbar::stock_bar_height_for_test(),
    });
}

// ═════════════════════════════════════════════════════════════════════
// ARM 1 — DISSOLVE dismisses. Open the overflow popup, then WIDEN the
// toolbar until every child fits inline so the overflow chip dissolves.
// The popup must auto-dismiss on the next frame, and its replica content
// must be reclaimed from the arena (no orphan overlay node), no panic.
// ═════════════════════════════════════════════════════════════════════
#[test]
fn dissolve_while_popup_open_auto_dismisses() {
    on_main(|| {
        let mut runtime = Runtime::new(fresh_window_id());
        let toolbar_id = build_toolbar_with_popup_replicas(&mut runtime);

        // ── Narrow → overflow, indicator shown. ──
        let narrow = 120.0_f32;
        layout_at(&mut runtime, narrow);
        let (_v0, over0, ind0) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            ind0 && !over0.is_empty(),
            "[nw12.A precondition] narrow (120px) must overflow: indicator={ind0}, over={over0:?}"
        );

        // ── Open the overflow popup. ──
        assert_eq!(
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = narrow;
                let runtime: &mut Runtime = __w606_input_0;
                let bar_width: f32 = __w606_input_1;

                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(
                            bar_width - 16.0,
                            Toolbar::stock_bar_height_for_test() * 0.5,
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                )
            },
            openapp_widget::EventResult::Handled,
            "[nw12.A] chevron MouseDown must be Handled while overflow is shown"
        );
        pump(&mut runtime, narrow); // Settle the signal-owned open frame.
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[nw12.A] overflow popup must be mounted (depth 1) before the widen"
        );
        // Realize the popup's replica content in the arena.
        layout_at(&mut runtime, narrow);
        let content_open = popup_content_button_count(&runtime, toolbar_id);
        assert!(
            content_open > 0,
            "[nw12.A] the open popup must carry real replica Button content ({content_open})"
        );

        // ── THE ADVERSITY: widen wide enough that everything fits inline,
        // dissolving the overflow chip while the popup is open. ──
        let wide = 480.0_f32;
        layout_at(&mut runtime, wide);
        let (vis1, over1, ind1) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            !ind1 && over1.is_empty() && vis1.len() == 7,
            "[nw12.A precondition] widening to 480px must dissolve overflow: \
             indicator={ind1}, over={over1:?}, visible={vis1:?}"
        );

        // ── One frame drives the per-frame popup-dismiss reconcile. The
        // dissolved chip's popup MUST auto-dismiss. ──
        pump(&mut runtime, wide);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[nw12.A ORACLE] dissolving the overflow chip while the popup is open MUST \
             auto-dismiss the popup (anchor-liveness/popup-dismiss family): a drawer hanging \
             off a chip that no longer exists is incoherent. depth stayed non-zero"
        );

        // ── A second frame drains the deferred-drop queue: the popup's
        // replica content must be reclaimed — no orphan overlay node. ──
        pump(&mut runtime, wide);
        let content_after = popup_content_button_count(&runtime, toolbar_id);
        assert_eq!(
            content_after, 0,
            "[nw12.A ORACLE] the auto-dismissed popup's replica content must be reclaimed from \
             the arena (no orphan overlay node); {content_after} orphan Button(s) remain"
        );

        // ── Idempotent / no-panic: further frames keep it dismissed. ──
        pump(&mut runtime, wide);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[nw12.A ORACLE] the dismiss is stable across subsequent frames"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════
// ARM 2 — INVERSE NON-ARM. A widen that KEEPS the overflow chip present
// (some children still overflow) must NOT dismiss the popup. Only a
// genuine chip DISSOLVE dismisses — a mere resize does not.
// ═════════════════════════════════════════════════════════════════════
#[test]
fn widen_that_keeps_overflow_does_not_dismiss() {
    on_main(|| {
        let mut runtime = Runtime::new(fresh_window_id());
        let toolbar_id = build_toolbar_with_popup_replicas(&mut runtime);

        // ── Very narrow → heavy overflow, indicator shown. ──
        let tight = 96.0_f32;
        layout_at(&mut runtime, tight);
        let (_v0, over0, ind0) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            ind0 && !over0.is_empty(),
            "[nw12.B precondition] tight (96px) must overflow: indicator={ind0}, over={over0:?}"
        );

        // ── Open the popup. ──
        assert_eq!(
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = tight;
                let runtime: &mut Runtime = __w606_input_0;
                let bar_width: f32 = __w606_input_1;

                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(
                            bar_width - 16.0,
                            Toolbar::stock_bar_height_for_test() * 0.5,
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                )
            },
            openapp_widget::EventResult::Handled,
            "[nw12.B] chevron MouseDown must be Handled"
        );
        pump(&mut runtime, tight); // Settle the signal-owned open frame.
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[nw12.B] popup must be mounted before the widen"
        );
        layout_at(&mut runtime, tight);

        // ── Widen SOME, but not enough to fit everything: the chip stays. ──
        let moderate = 200.0_f32;
        layout_at(&mut runtime, moderate);
        let (_v1, over1, ind1) = overflow_snapshot(&runtime, toolbar_id);
        assert!(
            ind1 && !over1.is_empty(),
            "[nw12.B precondition] widening to 200px must KEEP overflow (chip still present): \
             indicator={ind1}, over={over1:?}"
        );

        // ── Drive several frames: because the chip did NOT dissolve, the
        // popup must persist — a resize alone never dismisses. ──
        pump(&mut runtime, moderate);
        pump(&mut runtime, moderate);
        pump(&mut runtime, moderate);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[nw12.B ORACLE / non-arm] a widen that KEEPS the overflow chip must NOT dismiss the \
             popup — only a genuine chip dissolve dismisses. The popup was dropped spuriously"
        );
    });
}
