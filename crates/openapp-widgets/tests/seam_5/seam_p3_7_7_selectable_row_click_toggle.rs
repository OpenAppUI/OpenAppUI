//! **P3.7.7 — SelectableRow × Interactive Matrix-1 closure (T6).**
//!
//! Standalone click → signal-toggle witness. Matrix 1 row
//! `SelectableRow × Interactive` was `◐ 1 [62]` pre-Phase-3.7 (audit
//! footnote [62] credits ◐ only transitively via
//! `seam_p3_5_6_sidebar_selection_translucent.rs`). P3.7.7 promotes
//! the cell to `✓` via this STANDALONE witness.
//!
//! # The actual mechanism (vs spec §5 prose drift)
//!
//! The spec §5 T6 prose's AP#18 description says "revert SelectableRow's
//! `dispatch_pointer_event` arm that writes the signal → signal value
//! unchanged." Inspection of `crates/openapp-widgets/src/selectable_row.rs:293-307`
//! shows SelectableRow's `Widget::handle` returns `EventResult::Ignored`
//! UNCONDITIONALLY — clicks bubble through to the child widget. The
//! design intent: SelectableRow is a CHROME DECORATOR; the click handler
//! lives on the child (typically a Button) where users already wire it.
//!
//! T6 therefore pins the composition contract: a SelectableRow wrapping
//! a Button with an `on_click` that toggles the selected signal — when
//! a synthetic click is dispatched through the runtime, the click
//! reaches the child Button (NOT consumed by the SelectableRow chrome),
//! the Button's `on_click` closure fires, and the signal flips.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The composition path exists today; this test
//! pins the standalone witness.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `selectable_row.rs::Widget::handle` to consume the
//!   MouseUp (return `Handled`) → the runtime's three-phase walk
//!   stops at SelectableRow → the child Button's on_click never
//!   fires → the signal stays unchanged → this test panics.
//! - Revert `selectable_row.rs::is_focusable` to return `true` → the
//!   focus / hit-test routing changes shape; the standalone click
//!   may still land but the composition's contract that the row is
//!   structural (focus belongs to the child Button) is broken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{button, selectable_row};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// 200×40 surface — fits a typical sidebar-row geometry.
const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 40;

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=SelectableRow click event toggles selected-state signal — directly observable click→signal-write witness (not Sidebar-internal per audit footnote [62])
#[test]
fn selectable_row_click_toggles_selected_state_signal() {
    on_main(|| {
        let click_count = Arc::new(AtomicU32::new(0));
        let cc = click_count.clone();

        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<bool>::new(false);
            let s_handler = selected.clone();

            // Compose the canonical SelectableRow shape: an inner
            // Button owns the click handler that toggles the
            // `selected` signal. Per the spec §3.2 + audit footnote
            // [62] semantics — the selection-write wiring lives in
            // the child Button (where users already wire it). The
            // chrome decoration is on the SelectableRow level.
            let inner_button = button("Filter");
            let _sub_inner_button_clicked = inner_button.clicked().subscribe(move |_ev| {
                let prev = s_handler.peek();
                s_handler.set(!prev);
                cc.fetch_add(1, Ordering::SeqCst);
            });
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7710).unwrap()));
            let row = runtime.scope_run(|| selectable_row(inner_button).selected(selected.clone()));

            // Mount the SelectableRow as runtime root + lay out to
            // the surface.
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(row));
            runtime.set_root(id);
            runtime.layout(Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            });

            // Pre-click: selected = false; no clicks fired yet.
            assert!(
                !selected.peek(),
                "P3.7.7 T6 — pre-click: selected.peek() must be false"
            );
            assert_eq!(
                click_count.load(Ordering::SeqCst),
                0,
                "P3.7.7 T6 — pre-click: no on_click yet"
            );

            // Synthesize the canonical click sequence at the row's
            // centroid. SelectableRow's `Widget::handle` returns
            // Ignored, so the runtime's three-phase walk routes the
            // click to the child Button (this is the load-bearing
            // composition).
            let centroid = Point::new((SURFACE_W as f32) / 2.0, (SURFACE_H as f32) / 2.0);
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: centroid,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: centroid,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: centroid,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            // Witness 1: the child Button's on_click fired exactly once.
            // A regression that makes SelectableRow consume the click
            // (return Handled) leaves this at zero.
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            let fired = click_count.load(Ordering::SeqCst);
            assert_eq!(
                fired, 1,
                "P3.7.7 T6 — child Button's on_click must fire exactly \
                 once per synthetic click cycle. SelectableRow returns \
                 Ignored unconditionally (selectable_row.rs:293-307) so \
                 the click reaches the child via the runtime's \
                 three-phase walk. Got fired = {fired}. If 0, the \
                 SelectableRow consumed the click (regression). If >1, \
                 the click was double-dispatched (unrelated bug).",
            );

            // Witness 2: the selected signal flipped.
            assert!(
                selected.peek(),
                "P3.7.7 T6 — post-click: selected.peek() must be true \
                 (the Button's on_click closure called s.set(!s.peek()) \
                 with initial=false → true). The signal write is the \
                 mechanism that promotes the audit cell from ◐ to ✓."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=SelectableRow click→toggle is repeatable across multiple clicks (not a one-shot) — pins the dispatch path is symmetric
#[test]
fn selectable_row_click_toggle_is_repeatable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<bool>::new(false);
            let s_handler = selected.clone();

            let inner_button = button("Filter");
            let _sub_inner_button_clicked = inner_button.clicked().subscribe(move |_ev| {
                let prev = s_handler.peek();
                s_handler.set(!prev);
            });
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7711).unwrap()));
            let row = runtime.scope_run(|| selectable_row(inner_button).selected(selected.clone()));

            let (id, _h) = runtime.insert_dyn_scoped(Box::new(row));
            runtime.set_root(id);
            runtime.layout(Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            });

            let centroid = Point::new((SURFACE_W as f32) / 2.0, (SURFACE_H as f32) / 2.0);

            // Click sequence helper.
            let click = |rt: &mut Runtime, p: Point| {
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            click(&mut runtime, centroid);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                selected.peek(),
                "P3.7.7 T6 repeat — after first click: selected = true"
            );
            click(&mut runtime, centroid);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                !selected.peek(),
                "P3.7.7 T6 repeat — after second click: selected = false \
                 (toggle is symmetric — pins the dispatch path is \
                 repeatable, not a one-shot)"
            );
            click(&mut runtime, centroid);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                selected.peek(),
                "P3.7.7 T6 repeat — after third click: selected = true \
                 (third toggle)"
            );

            // Suppress dead-code warning on widget_id reference.
            let _ = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        });
    });
}
