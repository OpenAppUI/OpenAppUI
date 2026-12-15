//! **Card nw14 — CodeArea `notify_external_edit` aborts a live IME composition.**
//!
//! The sanctioned witness
//! (`behav_adv_c2_editor_external_mutation_code_area::ca3_*`) pins the core
//! doctrine: an out-of-band buffer mutation followed by
//! [`CodeAreaHandle::notify_external_edit`] MUST abort an in-flight inline
//! preedit, consistent with `set_text` / `edit` / paste. These are the EDGE
//! arms the card enumerates that the ca3 witness leaves open:
//!
//! - **NE1** — `notify_external_edit` with NO live composition is a benign
//!   no-op: it does not spuriously mark a composition, and the buffer refresh
//!   still lands.
//! - **NE2** — after the abort, the composition state is clean enough that a
//!   BRAND-NEW composition can be started and rendered (the abort left no
//!   half-torn preedit cell that poisons the next compose).
//! - **NE3** — the ranged sibling
//!   [`CodeAreaHandle::notify_external_edit_range`] aborts a live composition
//!   the SAME way (the whole external-notify surface is coherent, not just the
//!   bare variant).
//!
//! Band-aid-immune: every assertion reads a PUBLIC observable — the handle's
//! `ime_composing_for_test` preedit cell, `handle.text()`, and the PRODUCER's
//! `Widget::accessibility_text` (the composed AX value, which a flag peek
//! cannot fabricate).
#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_text::{BytePos, TextModel};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{code_area_shared, CodeAreaHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 160.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Mount a focused, painted `code_area` over `model`. Mirrors the ca3 harness.
fn mount(
    win: u64,
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    caret: usize,
) -> (Runtime, WidgetId, CodeAreaHandle<openapp_text::GapBuffer>) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(wid(win));
    let area = code_area_shared(model).accessibility_label("editor");
    let handle = area.handle();
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(area));
    runtime.set_root(id);
    runtime.layout(WIN);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
    runtime.layout(WIN);
    handle.set_caret(caret);
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
    (runtime, id, handle)
}

fn refresh_paint(runtime: &mut Runtime) {
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
}

/// The composed AX value — the concatenation of the per-line run texts
/// (INCLUDING any inline IME preedit spliced in).
fn ax_text(runtime: &Runtime, id: WidgetId) -> String {
    let arena = runtime.arena();
    let node = arena.get(id).unwrap();
    match Widget::accessibility_text(node) {
        Some(c) => c.runs.iter().map(|r| r.text.as_str()).collect(),
        None => String::new(),
    }
}

// ───────────────────────────────────────────────────────────────────────
// NE1 — notify_external_edit with NO live composition is a benign no-op.
// The abort routed through must not FABRICATE a composition, and the buffer
// refresh (the method's real job) must still land.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ne1_notify_external_edit_no_composition_is_noop() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "abcdefgh".to_string(),
        ));
        let (mut runtime, id, handle) = mount(0x0E14_0001, model.clone(), 4);

        // No composition in flight.
        assert!(
            !handle.ime_composing_for_test(),
            "precondition: nothing composing"
        );

        // Out-of-band shrink, then notify — no composition to abort.
        model
            .borrow_mut()
            .replace(BytePos(0)..BytePos(8), "xy")
            .expect("external whole-buffer replace");

        refresh_paint(&mut runtime);

        assert!(
            !handle.ime_composing_for_test(),
            "notify_external_edit must NOT spuriously mark a composition when \
             none was in flight"
        );
        assert_eq!(handle.text(), "xy", "the external refresh still landed");
        assert_eq!(
            ax_text(&runtime, id),
            "xy",
            "AX value tracks the refreshed buffer, no phantom preedit run"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// NE2 — after notify_external_edit aborts a composition, a BRAND-NEW
// composition can be started and renders inline. Proves the abort left no
// half-torn preedit cell that poisons the next compose.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ne2_new_composition_starts_cleanly_after_notify_abort() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "abcdefgh".to_string(),
        ));
        let (mut runtime, id, handle) = mount(0x0E14_0002, model.clone(), 4);

        // First composition.
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ZZ".to_string(),
            cursor: Some((2, 2)),
        });
        refresh_paint(&mut runtime);
        assert!(
            handle.ime_composing_for_test(),
            "precondition: first preedit in flight"
        );

        // External replace + notify -> aborts the first composition.
        model
            .borrow_mut()
            .replace(BytePos(0)..BytePos(8), "xy")
            .expect("external replace");

        refresh_paint(&mut runtime);
        assert!(
            !handle.ime_composing_for_test(),
            "notify_external_edit aborted the first composition"
        );

        // Place the caret in-bounds of the new 2-byte buffer, then start a
        // fresh composition — it must take and render inline.
        handle.set_caret(2);
        refresh_paint(&mut runtime);
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "QQ".to_string(),
            cursor: Some((2, 2)),
        });
        refresh_paint(&mut runtime);

        assert!(
            handle.ime_composing_for_test(),
            "a fresh composition must start cleanly after the abort — no \
             lingering half-torn preedit state"
        );
        assert!(
            ax_text(&runtime, id).contains("QQ"),
            "the new preedit splices into the AX value; got {:?}",
            ax_text(&runtime, id)
        );
        assert!(
            !ax_text(&runtime, id).contains("ZZ"),
            "the aborted first preedit must be gone; got {:?}",
            ax_text(&runtime, id)
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// NE3 — the ranged sibling notify_external_edit_range aborts a live
// composition too (whole external-notify surface is coherent).
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ne3_notify_external_edit_range_aborts_live_composition() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "abcdefgh".to_string(),
        ));
        let (mut runtime, id, handle) = mount(0x0E14_0003, model.clone(), 4);

        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ZZ".to_string(),
            cursor: Some((2, 2)),
        });
        refresh_paint(&mut runtime);
        assert!(
            handle.ime_composing_for_test(),
            "precondition: preedit in flight"
        );

        // The app KNOWS its splice: it replaced bytes [2, 4) ("cd") with "CD"
        // (same length), then declares the exact range.
        model
            .borrow_mut()
            .replace(BytePos(2)..BytePos(4), "CD")
            .expect("in-bounds external splice");

        refresh_paint(&mut runtime);

        assert_eq!(handle.text(), "abCDefgh", "the ranged refresh landed");
        assert!(
            !handle.ime_composing_for_test(),
            "notify_external_edit_range must abort the in-flight composition the \
             SAME way notify_external_edit does"
        );
        assert!(
            !ax_text(&runtime, id).contains("ZZ"),
            "no stale 'ZZ' preedit may survive the ranged external edit; got {:?}",
            ax_text(&runtime, id)
        );
    });
}
