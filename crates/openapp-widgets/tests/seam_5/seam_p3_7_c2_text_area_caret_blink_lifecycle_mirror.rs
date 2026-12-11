//! **P3.7.6 — TextArea caret-blink lifecycle mirror (T6), focus-gated-blink
//! retirement form.**
//!
//! Explicit TextArea-side coverage of audit footnote `[45]` — the sibling
//! `seam_caret_blink_driver_wires_through_caret_install.rs` (in
//! `crates/openapp-widget/tests/`) pins the *generic* `Caret::new` non-growth of
//! the animation registry; this file pins the same RETIREMENT invariant on the
//! TextArea-specific `register_text_model` → `Caret::new` path so the audit cell
//! credit is direct.
//!
//! # What this pins (the retirement invariant)
//!
//! After the focus-gated-blink rewrite, the blink is NOT an `AnimationTickable`:
//! `Caret::new` installs no blink apparatus and never touches the animation
//! registry. So `TextArea::__register_text_model` → `Caret::new` must NOT grow
//! the runtime's animation registry. (Pre-rewrite the caret installed an
//! always-active tickable that forced a perpetual 60 Hz wake — the W1/W2 bug.)
//! The behavioral blink coverage now lives in the focus-gated witnesses in
//! `openapp-widget`.
//!
//! # Maker-honesty disclosure — directory choice
//!
//! The original card spec prescribed `crates/openapp-widget/tests/`. This file
//! lives in `crates/openapp-widgets/tests/` because `openapp-widget` (the
//! framework crate) cannot depend on `openapp-widgets` (the widgets crate); the
//! dependency arrow runs the other way. Placing it here lets the test body
//! actually invoke `TextArea::__register_text_model` end-to-end. The test invokes
//! `__register_text_model` directly via the Widget trait method *inside*
//! `runtime.scope_run` to isolate the TextArea-specific path from the arena-wide
//! `insert_dyn` surface.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `TextArea::__register_text_model` to skip the `Caret::new(model_id)`
//!   allocation step → no caret installed; the assertion still holds (a no-op
//!   caret never grows the registry), so this seam's load-bearing target is the
//!   RETIREMENT invariant: a future change that re-registers the blink as an
//!   `AnimationTickable` makes `len_after > len_before` → test panics.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;
use openapp_widgets::text_area;

use openapp_widgets_testkit::on_main;

// SEAM-TEST-TAXONOMY: cell=D8×L4; kind=mechanism-witness; mechanism=TextArea __register_text_model hook calls Caret::new(model_id), which (post focus-gated-blink retirement) installs NO blink apparatus and does NOT grow the animation_registry when invoked inside Runtime::scope_run — explicit TextArea-side coverage of audit footnote [45] (mirrors seam_caret_blink_driver_wires_through_caret_install.rs for TextArea specifically) — per crates/openapp-widgets/src/text_area.rs (TextArea::__register_text_model → Caret::new(model_id)) + crates/openapp-text/src/caret.rs (Caret::new no longer installs a blink driver)
#[test]
fn text_area_register_text_model_does_not_grow_animation_registry() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9301).unwrap()));

            // Pre-register: animation registry length (baseline).
            let len_before = runtime.animation_registry_len_for_test();

            // Drive the TextArea-specific lazy hook directly. Construct
            // the widget AND its `__register_text_model` invocation
            // inside `scope_run` so the animation-scope stack is active
            // when `Caret::new(model_id)` runs — the retirement invariant is that
            // even WITH an active animation scope, no blink tickable is
            // registered.
            //
            // This mirrors the production semantic: in production
            // `arena.insert_dyn` is what invokes
            // `__register_text_model`; here we call the trait method
            // directly to isolate the TextArea-specific path from the
            // arena-wide insert_dyn surface (which is independently
            // covered by T5).
            runtime.scope_run(|| {
                let widget = text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "multi\nline".to_string(),
                )))
                .build();
                let mut registry = TextModelRegistryImpl::default();
                // TextArea::__register_text_model →
                //   registry.register_any(...)
                //   Caret::new(model_id)  — installs NO blink apparatus
                //     (post focus-gated-blink retirement; no animation-registry
                //      registration).
                widget.probe().register_model(&mut registry);
                // Hold widget alive past this scope (would have mattered when the
                // caret owned a registry entry; harmless now).
                std::mem::forget(widget);
            });

            let len_after = runtime.animation_registry_len_for_test();
            // RETIREMENT INVARIANT (focus-gated-blink rewrite): the blink is no
            // longer an AnimationTickable, so TextArea's
            // `register_text_model` → `Caret::new` must NOT grow the animation
            // registry. (Pre-rewrite this asserted `len_after > len_before`; the
            // caret registered a blink tickable there and forced a perpetual 60Hz
            // wake — the W1/W2 bug.) The behavioral blink coverage now lives in
            // the focus-gated witnesses in openapp-widget.
            assert_eq!(
                len_after, len_before,
                "RETIREMENT INVARIANT — TextArea register_text_model → Caret::new \
                 must NOT grow the runtime's animation_registry (the blink is a \
                 focus-gated timer, not an AnimationTickable). \
                 Before: len={len_before}. After: len={len_after}. A non-zero \
                 delta means a per-caret blink tickable returned.",
            );
        });
    });
}
