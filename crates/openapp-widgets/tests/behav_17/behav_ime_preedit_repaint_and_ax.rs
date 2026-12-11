//! BEHAVIORAL witness — Card **CR-composition-repaint-and-ax** (P1).
//!
//! An IME COMPOSITION (pre-edit / marked text) dispatched through the REAL
//! runtime pre-dispatch arm (`Runtime::dispatch_ime_composition`) must, for
//! the focused registered-model text widget:
//!
//!   1. **Raise a real widget-body repaint** — bump the widget's `version`
//!      (TextField / RichTextField / RichTextArea) or write
//!      `observation.caret_snapshot` (TextArea, whose paint anchor IS the
//!      caret snapshot). Under partial repaint a clean widget is idle-skipped,
//!      so WITHOUT this the marked preedit never paints (0 ink) — the primary
//!      VISUAL defect pinned pixel-side by
//!      `pixel_ime_preedit_partial_repaint.rs`.
//!   2. **Republish the AccessKit node** — the PaintOnly signal write lands
//!      the widget in the per-window `ax_dirty_set`, so the next `publish_ax`
//!      re-queries `Widget::accessibility()` and emits a node whose `value`
//!      reflects the MODEL INCLUDING the marked preedit (the composition text
//!      is inserted into the model by `ime_set_composition`). Without it a
//!      live VoiceOver reads the frozen pre-composition value for the whole
//!      composition.
//!
//! ## The provisional-preedit guard (band-aid detector, GREEN before + after)
//!
//! A preedit is PROVISIONAL: it must NOT fire `on_change` and must NOT publish
//! `text_signal` / the bound `Signal` (those observe COMMITTED text only). So
//! the repaint/AX republish rides a preedit-only publish that deliberately
//! skips the text/on_change edge. These clauses stay GREEN across the fix (they
//! gate against OVER-publishing) and mirror the sibling
//! `behav_ime_commit_reactive_publish.rs::preedit_only_does_not_fire_then_commit_does`.
//!
//! ## Why RED before the fix (band-aid-immune observables)
//!
//! Pre-fix `dispatch_ime_composition` mutates the model + moves the caret but
//! NEVER reaches the widget's own repaint/publish site — so after the
//! composition the widget is ABSENT from `ax_dirty_set` (assertion 2 REDs) even
//! though the model already carries the preedit (`handle.text().with(str::to_owned)` GREEN pre-fix,
//! asserted to isolate the defect to the notify path). These assertions read
//! real `WindowAxState` (`ax_state_for_test`), the emitted `accesskit::TreeUpdate`
//! node value, an `on_change` capture buffer, and `Signal::peek()` — never a
//! source string / return value / trace proxy.
//!
//! ## AP#18 revert-replay (verified at execution)
//!
//! Neuter the preedit-notify hook — either the `widget.ime_preedit_notify()`
//! call in `Runtime::dispatch_ime_composition` (`runtime.rs`) OR a per-widget
//! `fn ime_preedit_notify` override body — and every `*_republishes_ax*` test
//! re-REDs (the widget never enters `ax_dirty_set`; the republished node value
//! stays the stale pre-composition text). The provisional guards stay GREEN
//! across the revert (they assert the ABSENCE of a text_signal / on_change fire).
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{rich_text_area_bound, rich_text_field_bound, text_area, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Adversarial IME payloads (the historical bug triggers) ─────────────
const CJK: &str = "こんにちは"; // 5 Hiragana — the canonical composition
const ASTRAL: &str = "😀"; // U+1F600 — a surrogate pair in UTF-16
const ASCII: &str = "abc";

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// An IME pre-edit (in-progress composition) of `preedit`, caret at end.
fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

/// Mount `widget` (built `.auto_focus(true)`) as the focused root of a fresh
/// per-window [`Runtime`]; layout + paint so the widget's paint-side signal
/// subscription (version / caret_snapshot) is registered, then seed its
/// AccessKit publish so `has_published_ax` is true and a NodeId is minted.
/// Returns `(runtime, id)` with `ax_dirty_set` drained (clean baseline).
fn mount_focused_published(
    win: u64,
    widget: Box<dyn openapp_widget::Widget>,
) -> (Runtime, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(wid(win));
    let (id, _handle) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(id);
    runtime.layout(Size {
        width: 320.0,
        height: 160.0,
    });
    // Paint so the paint body's `version.get()` / `caret_snapshot.get()`
    // subscription is registered in the widget-side index (the edge the
    // preedit-notify write travels).
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    // Drain any first-frame pending dirty so the post-dispatch queue is
    // attributable solely to the composition.
    let _ = runtime.flush_signals();
    // Seed the widget into ax_dirty_set + publish so ax_published_nodes carries
    // its NodeId (mirrors seam_p4_4_fix1 / memo_p71). Establishes the FIRST
    // published value + makes has_published_ax true.
    runtime.ax_state_for_test().ax_dirty_set_mut().insert(id);
    openapp_signals::SignalRuntime::flush();
    let _ = runtime.publish_ax().into_accesskit();
    assert!(
        runtime
            .ax_state_for_test()
            .ax_published_nodes()
            .contains_key(&id),
        "pre-condition: widget must be in ax_published_nodes after the first \
         publish_ax (setup shape, not the contract)"
    );
    assert!(
        runtime.ax_state_for_test().ax_dirty_set().is_empty(),
        "pre-condition: ax_dirty_set must be empty post-publish (drained)"
    );
    (runtime, id)
}

/// Drive one ImeComposition through the production runtime arm, then flush the
/// dirty queue into `ax_state`, and return the AccessKit value the next
/// `publish_ax` re-queries for `id` (the CONTENT VoiceOver would read).
fn compose_and_read_ax_value(runtime: &mut Runtime, id: WidgetId, preedit: &str) -> Option<String> {
    let _ = runtime.dispatch_event(&ime_composition(preedit));
    openapp_signals::SignalRuntime::flush();
    let _ = runtime.flush_signals();

    // Assertion 1 — the composition landed the widget in ax_dirty_set (a real
    // repaint + AX republish was scheduled). AP#18: neutering the
    // preedit-notify hook leaves this set empty.
    assert!(
        runtime.ax_state_for_test().ax_dirty_set().contains(&id),
        "[card-CR] an ImeComposition on the focused registered widget must land \
         it in ax_dirty_set (repaint + AX republish); got ax_dirty_set = {:?}. \
         The preedit-notify hook is missing/neutered (AP#18).",
        runtime.ax_state_for_test().ax_dirty_set()
    );

    let published_node_id = runtime
        .ax_state_for_test()
        .ax_published_nodes()
        .get(&id)
        .copied()
        .expect("widget must be in ax_published_nodes");
    let update = runtime.publish_ax().into_accesskit();
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == published_node_id)
        .and_then(|(_, node)| node.value().map(str::to_string))
}

// ═══════════════════════════════════════════════════════════════════════
// TextField — repaint + AX republish; on_change / text_signal stay provisional.
// ═══════════════════════════════════════════════════════════════════════

#[allow(clippy::type_complexity)]
fn text_field_with_spy(
    win: u64,
) -> (
    Rc<RefCell<Vec<String>>>,
    openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    Runtime,
    WidgetId,
    openapp_signals::EffectHandle,
) {
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
    let handle = builder.handle();
    // Owner ruling #1: the committed-text notification IS the `text_signal()`
    // write — observe it with the house effect spy.
    let (spy, watch) = crate::common::watch_changes(&openapp_signals::derived({
        let text = handle.text_signal();
        move || text.get().with(str::to_owned)
    }));
    let field = builder.build();
    let (runtime, id) = mount_focused_published(win, Box::new(field));
    (spy, handle, runtime, id, watch)
}

fn assert_text_field_preedit(win: u64, payload: &str) {
    let (spy, handle, mut runtime, id, _watch) = text_field_with_spy(win);

    let ax_value = compose_and_read_ax_value(&mut runtime, id, payload);

    // #13 — the republished AX node value reflects the MODEL INCLUDING the
    // marked preedit (the value VoiceOver would speak during composition).
    assert_eq!(
        ax_value.as_deref(),
        Some(payload),
        "[card-CR] the republished AccessKit node value must reflect the model \
         incl. the marked preedit ({payload:?}); got {ax_value:?}"
    );
    // The model carries the preedit (GREEN pre-fix — isolates the defect to the
    // repaint/AX path, and is the source ax_value reads).
    assert_eq!(
        handle.text().with(str::to_owned),
        payload,
        "[card-CR] the model must carry the marked preedit text"
    );

    // Provisional guards — preedit is NOT a commit.
    openapp_signals::SignalRuntime::flush();
    openapp_signals::SignalRuntime::flush();
    assert!(
        spy.borrow().is_empty(),
        "[card-CR] a preedit must NOT fire on_change; spy captured {:?}",
        *spy.borrow()
    );
    assert_eq!(
        handle.text_signal().peek(),
        "",
        "[card-CR] a preedit must NOT publish text_signal (provisional)"
    );
}

#[test]
fn text_field_preedit_repaints_and_republishes_ax_cjk() {
    on_main(|| assert_text_field_preedit(0xD001, CJK));
}

#[test]
fn text_field_preedit_repaints_and_republishes_ax_astral() {
    on_main(|| assert_text_field_preedit(0xD002, ASTRAL));
}

#[test]
fn text_field_preedit_repaints_and_republishes_ax_ascii() {
    on_main(|| assert_text_field_preedit(0xD003, ASCII));
}

// ═══════════════════════════════════════════════════════════════════════
// TextArea — its paint anchor is observation.caret_snapshot (no version).
// ═══════════════════════════════════════════════════════════════════════

fn assert_text_area_preedit(win: u64, payload: &'static str) {
    let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
    let handle = builder.handle();
    // Owner ruling #1: the committed-text notification IS the `text_signal()`
    // write — observe it with the house effect spy.
    let (spy, _watch) = crate::common::watch_changes(&openapp_signals::derived({
        let text = handle.text_signal();
        move || text.get().with(str::to_owned)
    }));
    let area = builder.build();
    let (mut runtime, id) = mount_focused_published(win, Box::new(area));

    let ax_value = compose_and_read_ax_value(&mut runtime, id, payload);

    assert_eq!(
        ax_value.as_deref(),
        Some(payload),
        "[card-CR] TextArea republished AX value must reflect model+preedit \
         ({payload:?}); got {ax_value:?}"
    );
    assert_eq!(
        handle.text().with(str::to_owned),
        payload,
        "[card-CR] TextArea model carries preedit"
    );
    openapp_signals::SignalRuntime::flush();
    openapp_signals::SignalRuntime::flush();
    assert!(
        spy.borrow().is_empty(),
        "[card-CR] TextArea preedit must NOT fire on_change; spy captured {:?}",
        *spy.borrow()
    );
    assert_eq!(
        handle.text_signal().peek(),
        "",
        "[card-CR] TextArea preedit must NOT publish text_signal (provisional)"
    );
}

#[test]
fn text_area_preedit_repaints_and_republishes_ax_cjk() {
    on_main(|| assert_text_area_preedit(0xD011, CJK));
}

#[test]
fn text_area_preedit_repaints_and_republishes_ax_astral() {
    on_main(|| assert_text_area_preedit(0xD012, ASTRAL));
}

// ═══════════════════════════════════════════════════════════════════════
// RichTextField / RichTextArea — no on_change surface; the bound Signal
// (subscribed to observation.text) must ALSO stay provisional across preedit.
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn rich_text_field_preedit_repaints_and_republishes_ax() {
    on_main(|| {
        let sig = Signal::new(String::new());
        let builder = rich_text_field_bound(sig.clone()).auto_focus(true);
        let handle = builder.handle();
        let field = builder.build();
        let (mut runtime, id) = mount_focused_published(0xD021, Box::new(field));

        let ax_value = compose_and_read_ax_value(&mut runtime, id, CJK);
        assert_eq!(
            ax_value.as_deref(),
            Some(CJK),
            "[card-CR] RichTextField republished AX value must reflect \
             model+preedit; got {ax_value:?}"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            CJK,
            "[card-CR] RichTextField model carries preedit"
        );
        // Bound Signal + text_signal stay at the committed (empty) value.
        SignalRuntime::flush();
        assert_eq!(
            sig.peek(),
            "",
            "[card-CR] a preedit must NOT push the provisional text into the \
             bound Signal (observation.text stays committed)"
        );
        assert_eq!(handle.text_signal().peek(), "");
    });
}

#[test]
fn rich_text_area_preedit_repaints_and_republishes_ax() {
    on_main(|| {
        let sig = Signal::new(String::new());
        let builder = rich_text_area_bound(sig.clone()).auto_focus(true);
        let handle = builder.handle();
        let area = builder.build();
        let (mut runtime, id) = mount_focused_published(0xD031, Box::new(area));

        let ax_value = compose_and_read_ax_value(&mut runtime, id, CJK);
        assert_eq!(
            ax_value.as_deref(),
            Some(CJK),
            "[card-CR] RichTextArea republished AX value must reflect \
             model+preedit; got {ax_value:?}"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            CJK,
            "[card-CR] RichTextArea model carries preedit"
        );
        SignalRuntime::flush();
        assert_eq!(
            sig.peek(),
            "",
            "[card-CR] a preedit must NOT push the provisional text into the \
             bound Signal (observation.text stays committed)"
        );
        assert_eq!(handle.text_signal().peek(), "");
    });
}
