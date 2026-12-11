//! **Adversarial conformance — Card A / CodeArea × C2**: an out-of-band model
//! edit (`model.borrow_mut().replace(..)` + [`CodeAreaHandle::notify_external_edit`])
//! or a programmatic [`CodeAreaHandle::edit`] applied *while an IME composition
//! is in flight or a selection is live* — the caret / selection / decoration
//! ranges must reconcile to the DOCUMENTED post-condition, not merely
//! "not panic".
//!
//! Census cell (P0): *"CodeArea × C2 — out-of-band model edit /
//! notify_external_edit while composition_range active or a selection is live:
//! caret + decoration-range desync (no TextField-tier IME witness covers
//! CodeArea's reconcile path)."*
//!
//! Idiom mirrors `reg_ca_ime_splice_caret.rs`: a real `Runtime` over a shared
//! `openapp_text::SharedTextModel<openapp_text::GapBuffer>` model, a focused + painted `code_area`, a real
//! `UiEvent::ImeComposition` compose, and band-aid-immune observables — the
//! handle's caret / selection signals (re-clamped by the widget's refresh, so
//! `peek`-immune), the widget's preedit cell via
//! `CodeAreaHandle::ime_composing_for_test`, the bound decorations `Signal`
//! peeked after the edit, and the PRODUCER's `Widget::accessibility_text`
//! (the composed AX value — a flag peek cannot satisfy it).
#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::{BytePos, Decoration, DecorationKind, TextModel};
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

/// Mount a focused, painted `code_area` over `model`, optionally binding a
/// decorations `Signal`. Returns the runtime, the widget id, and the handle.
fn mount(
    win: u64,
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    caret: usize,
    decos: Option<Signal<Vec<Decoration>>>,
) -> (Runtime, WidgetId, CodeAreaHandle<openapp_text::GapBuffer>) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(wid(win));
    let mut area = code_area_shared(model).accessibility_label("editor");
    if let Some(sig) = decos {
        area = area.decorations(sig);
    }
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

/// Tick the widget's refresh + paint (the reconcile point) and drain signals.
fn refresh_paint(runtime: &mut Runtime) {
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
}

/// The AccessKit composed value — the concatenation of the per-line run texts
/// (the buffer an AT reads, INCLUDING any inline IME preedit spliced in).
fn ax_text(runtime: &Runtime, id: WidgetId) -> String {
    let arena = runtime.arena();
    let node = arena.get(id).unwrap();
    match Widget::accessibility_text(node) {
        Some(c) => c.runs.iter().map(|r| r.text.as_str()).collect(),
        None => String::new(),
    }
}

// ───────────────────────────────────────────────────────────────────────
// CA1 — selection live + out-of-band shrink + notify_external_edit.
// DOC (`CodeAreaHandle::notify_external_edit`): "refreshes the widget's
// coherent snapshot on the next frame, RE-CLAMPING caret/anchor." So a
// selection whose endpoints fall past the shrunk buffer must clamp in-bounds
// (the shared `caret`/`anchor` signals the handle reads are re-clamped by the
// widget's `clamp_positions_to_doc`), never leaving a stale > len position.
// EXPECT: GREEN.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ca1_selection_reclamps_after_out_of_band_shrink() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "0123456789ABCDEF".to_string(),
        )); // 16 bytes
        let (mut runtime, id, handle) = mount(0xCA01, model.clone(), 0, None);

        // A live selection [4, 12) driven from outside.
        handle.select(4..12);
        refresh_paint(&mut runtime);
        assert_eq!(
            handle.selection(),
            Some(4..12),
            "precondition: selection live"
        );

        // Out-of-band model mutation (the shared-model seam): delete bytes
        // [2, 16) -> "01" (len 2), then DECLARE it happened.
        model
            .borrow_mut()
            .replace(BytePos(2)..BytePos(16), "")
            .expect("in-bounds external splice");

        refresh_paint(&mut runtime);

        // Post-condition: both endpoints clamp into the 2-byte buffer. Anchor
        // 4 -> 2, caret 12 -> 2; equal endpoints collapse the selection.
        assert_eq!(handle.text(), "01", "external shrink is reflected");
        assert_eq!(
            handle.caret(),
            2,
            "caret must re-clamp to the new length (was 12, len is now 2)"
        );
        assert_eq!(
            handle.selection(),
            None,
            "a selection whose endpoints both clamp to the buffer end collapses; \
             it must NOT retain the stale [4, 12) span past the buffer"
        );

        // The producer's AX text must be the new buffer, no OOB.
        assert_eq!(
            ax_text(&runtime, id),
            "01",
            "AX value tracks the shrunk model"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// CA2 — IME composition live + programmatic CodeAreaHandle::edit.
// DOC (`CodeAreaHandle::edit` + `abort_composition`): edit "aborts an
// in-flight composition FIRST so the stale preedit can't linger over the
// spliced range", caret "lands at the model-reported position, selection
// cleared". So after a handle edit the preedit is gone and the AX value is
// the edited buffer with NO stray composed run.
// EXPECT: GREEN.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ca2_handle_edit_aborts_live_composition() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        ));
        let (mut runtime, id, handle) = mount(0xCA02, model.clone(), 5, None);

        // Start an inline IME composition at the caret (byte 5).
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "XY".to_string(),
            cursor: Some((2, 2)),
        });
        refresh_paint(&mut runtime);
        assert!(
            handle.ime_composing_for_test(),
            "precondition: an inline preedit is in flight"
        );
        assert!(
            ax_text(&runtime, id).contains("XY"),
            "precondition: the preedit is spliced into the composed AX value"
        );

        // A programmatic edit replaces "hello" with "HELLO".
        assert!(
            handle.replace(0..5, "HELLO").is_ok(),
            "in-bounds handle edit applies"
        );
        refresh_paint(&mut runtime);

        assert_eq!(handle.text(), "HELLO world", "the edit landed");
        assert_eq!(handle.caret(), 5, "caret at the model-reported position");
        assert!(
            !handle.ime_composing_for_test(),
            "the handle edit must ABORT the in-flight composition (doc: abort FIRST)"
        );
        assert_eq!(
            ax_text(&runtime, id),
            "HELLO world",
            "no stale 'XY' preedit may linger in the AX value over the edited buffer"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// CA3 — IME composition live + out-of-band model edit + notify_external_edit.
// NO explicit spec: `abort_composition`'s doc enumerates ONLY set_text / edit
// / paste as the mutators that settle a composition — notify_external_edit is
// NOT listed, and it does NOT abort. The most defensible COHERENT doctrine:
// an out-of-band buffer replacement invalidates the in-flight preedit's byte
// anchoring exactly as edit/set_text do, so notify_external_edit MUST likewise
// abort the composition (else a stale provisional run stays spliced over a
// buffer the IME no longer relates to). This witness asserts that proposal.
// Verdict recorded from the observed run.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ca3_notify_external_edit_aborts_live_composition() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "abcdefgh".to_string(),
        ));
        let (mut runtime, id, handle) = mount(0xCA03, model.clone(), 4, None);

        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ZZ".to_string(),
            cursor: Some((2, 2)),
        });
        refresh_paint(&mut runtime);
        assert!(
            handle.ime_composing_for_test(),
            "precondition: inline preedit in flight"
        );

        // Out-of-band replace the whole buffer with a shorter one, then notify.
        model
            .borrow_mut()
            .replace(BytePos(0)..BytePos(8), "xy")
            .expect("external whole-buffer replace");

        refresh_paint(&mut runtime);

        // Whatever the composition disposition, the state must stay coherent:
        // the AX value must not be OOB and must reflect the new buffer.
        let ax = ax_text(&runtime, id);
        assert!(
            ax.starts_with("xy"),
            "the AX value must reflect the externally-replaced buffer; got {ax:?}"
        );

        // PROPOSAL (asserted): an out-of-band edit + notify invalidates the
        // preedit's anchoring the same way edit/set_text do, so the
        // composition must be aborted for consistency.
        assert!(
            !handle.ime_composing_for_test(),
            "PROPOSED doctrine: notify_external_edit must abort an in-flight \
             composition (consistency with edit/set_text, whose abort_composition \
             the doc DOES enumerate) — a stale preedit must not survive an \
             out-of-band buffer replacement"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// CA4 — bound decorations vs a programmatic CodeAreaHandle::edit.
// `openapp_text::decoration`'s doc: "decorations live OUTSIDE the model, so
// the consuming SURFACE must remap on every edit IT makes." The widget's
// keyboard-edit path DOES remap the bound decorations across the splice
// (`code_area.rs` internal `edit` + `Decoration::remapped`) — the CONTROL leg
// proves it. A programmatic `CodeAreaHandle::edit` is likewise an edit the
// surface makes (the widget calls `replace_recording_caret` itself and even
// queues the exact `(range, inserted)` splice), so parity demands it remap the
// SAME way. This witness asserts parity: an insertion BEFORE a decorated span
// must shift the decoration so it stays over its text.
// EXPECT: RED_CODE — the handle edit does not remap; the highlight slides onto
// the wrong text (the exact "words bound to their styling" live-smoke bug,
// reachable through the programmatic seam).
// ───────────────────────────────────────────────────────────────────────
#[test]
fn ca4_decoration_follows_text_across_handle_edit() {
    on_main(|| {
        // ── CONTROL: keyboard typing DOES remap the decoration. ──
        {
            let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
                "0123 KEYWORD xyz".to_string(),
            ));
            let decos: Signal<Vec<Decoration>> = Signal::new(vec![Decoration::new(
                5..12, // "KEYWORD"
                DecorationKind::Background(openapp_paint::Color::rgb(255, 0, 0).into()),
            )]);
            let (mut runtime, _id, handle) = mount(0xCA41, model.clone(), 0, Some(decos.clone()));
            assert_eq!(handle.caret(), 0);

            // Type two chars at the buffer start (before the decoration).
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "AB".to_string(),
                }
                .build(),
            );
            refresh_paint(&mut runtime);

            assert_eq!(handle.text(), "AB0123 KEYWORD xyz", "control edit landed");
            assert_eq!(
                decos.peek()[0].range,
                7..14,
                "CONTROL: a keyboard insertion of 2 bytes before the decorated \
                 span shifts it +2 (the widget remaps its own edits) — this is \
                 the parity baseline CA4 holds the handle edit to"
            );
        }

        // ── ADVERSARIAL: the programmatic handle edit must remap identically. ──
        {
            let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
                "0123 KEYWORD xyz".to_string(),
            ));
            let decos: Signal<Vec<Decoration>> = Signal::new(vec![Decoration::new(
                5..12, // "KEYWORD"
                DecorationKind::Background(openapp_paint::Color::rgb(255, 0, 0).into()),
            )]);
            let (mut runtime, _id, handle) = mount(0xCA42, model.clone(), 0, Some(decos.clone()));

            // Insert two chars at the buffer start via the programmatic seam.
            assert!(handle.replace(0..0, "AB").is_ok(), "handle insert applies");
            refresh_paint(&mut runtime);
            assert_eq!(handle.text(), "AB0123 KEYWORD xyz", "handle edit landed");

            assert_eq!(
                decos.peek()[0].range,
                7..14,
                "a CodeAreaHandle::edit that inserts 2 bytes before the decorated \
                 span must shift the decoration to 7..14 (parity with keyboard \
                 typing) — otherwise the highlight stays at 5..12 and slides off \
                 'KEYWORD' onto '23 KEYW', the decoration-range desync this cell \
                 targets"
            );
        }
    });
}
