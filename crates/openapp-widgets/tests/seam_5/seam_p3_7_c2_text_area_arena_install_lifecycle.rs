//! **P3.7.6 — TextArea × Lifecycle Matrix-1 closure (T5).**
//!
//! TextArea-specific widget arena install + teardown lifecycle — distinct
//! from selection-state lifecycle (audit footnote `[46]` credits
//! selection-lifecycle via `text_area_multi_cursor_edit.rs` only).
//! Matrix 1 row `TextArea × Lifecycle` was `◐ 1 [46]` pre-Phase-3.7;
//! P3.7.6 lifts it to `✓` by pinning the install + teardown axis
//! explicitly for TextArea.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! Production state on main HEAD: `WidgetArena::insert_dyn`
//! (`crates/openapp-widget/src/arena.rs`) drives the lazy
//! `Widget::__register_text_model` + `Widget::register_findable` hooks
//! on TextArea per `text_area.rs:1575-1631`. `WidgetArena::remove(id)`
//! drops the slotmap slot + sidecar entries cleanly per the P3.3.9a
//! `seam_d9_l3_widget_arena_on_remove_audit.rs` pattern. P3.7.6 lifts
//! the TextArea-specific shape out of the generic audit table into a
//! standalone witness scoped to the TextArea × Lifecycle cell.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `TextArea::__register_text_model` (per `text_area.rs:1575`)
//!   to no-op (drop the `register_any` call) → the `text_registry`
//!   count does not grow on insert → `text_area_arena_install_grows_text_registry`
//!   test panics on the post-insert assertion.
//! - Revert `WidgetArena::remove` to leave the slot in place → the
//!   `arena.get(id)` post-remove returns `Some(_)` → the
//!   `text_area_arena_install_then_remove_drops_slot` test panics.
//! - Both halves of the lifecycle (install + teardown) are individually
//!   load-bearing for the D9×L3 cell.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::text_area;

// ─── Singleton main-thread worker (mirrors seam_d9_l3_widget_arena_*) ─

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // Install the concrete text-model registry so TextArea
            // `__register_text_model` / `register_findable` hooks
            // wire cleanly through `arena.insert_dyn`.
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

// SEAM-TEST-TAXONOMY: cell=D9×L3; kind=mechanism-witness; mechanism=TextArea widget arena insertion via Runtime::arena_mut().insert_dyn drives __register_text_model lazy hook which calls registry.register_any() growing the text-model registry count — install lifecycle distinct from selection-lifecycle (audit footnote [46]) — per crates/openapp-widgets/src/text_area.rs:1575-1593
#[test]
fn text_area_arena_install_grows_text_registry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9201).unwrap()));

            let count_before = runtime.arena().text_registry().count();

            // Construct a TextArea with non-trivial seeded content so
            // the registered adapter has something to read.
            let model = EditHistory::new(openapp_text::GapBuffer::from(
                "multi\nline\ncontent".to_string(),
            ));
            let widget = text_area(model).build();
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(widget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 320.0,
                height: 200.0,
            });

            let count_after_insert = runtime.arena().text_registry().count();
            assert!(
                count_after_insert > count_before,
                "P3.7.6 — TextArea arena insertion must grow the text-model \
                 registry via register_text_model (text_area.rs:1575). \
                 Before insert: count={count_before}. After insert: \
                 count={count_after_insert}. If this regresses, the \
                 lazy hook is not firing (or `register_any` was reverted \
                 to no-op).",
            );

            // Verify the arena slot is populated post-insert.
            assert!(
                runtime.arena().get(id).is_some(),
                "P3.7.6 — TextArea arena.get(id) must return Some post-insert"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id),
                0,
                "P3.7.6 — TextArea pseudo-state sidecar entry exists post-insert \
                 (default bits = 0)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9×L3; kind=mechanism-witness; mechanism=TextArea widget arena removal via Runtime::arena_mut().remove drops the slotmap slot and pseudo-state sidecar entry — teardown lifecycle distinct from selection-lifecycle — mirrors seam_d9_l3_widget_arena_on_remove_audit.rs::audit_widget shape for TextArea specifically — per crates/openapp-widget/src/arena.rs (WidgetArena::remove cleanup)
#[test]
fn text_area_arena_install_then_remove_drops_slot() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9202).unwrap()));

            let model = EditHistory::new(openapp_text::GapBuffer::from("xx".to_string()));
            let widget = text_area(model).build();
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(widget));

            // Pre-remove: arena slot is populated.
            assert!(
                runtime.arena().get(id).is_some(),
                "P3.7.6 — pre-remove sanity: arena slot exists"
            );

            // Drive the teardown half.
            let removed = runtime.arena_mut().remove(id);
            assert!(
                removed.is_some(),
                "P3.7.6 — TextArea arena.remove(id) must return Some \
                 — the widget was just inserted"
            );

            // Post-remove: slotmap entry is gone.
            assert!(
                runtime.arena().get(id).is_none(),
                "P3.7.6 — post-remove: arena.get(id) must return None \
                 (slotmap slot dropped by WidgetArena::remove)"
            );

            // Idempotent re-remove returns None.
            let removed_again = runtime.arena_mut().remove(id);
            assert!(
                removed_again.is_none(),
                "P3.7.6 — idempotent re-remove must return None"
            );

            // Drop the boxed widget so any Drop impls run inside the
            // audit (not at end-of-test).
            drop(removed);
        });
    });
}
