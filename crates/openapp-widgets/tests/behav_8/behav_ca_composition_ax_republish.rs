//! BEHAVIORAL witness — Card **CA-codearea-scroll-rtl-a11y**, defect #14 (P3,
//! a11y). `code_area`'s IME preedit is off-model (a plain `RefCell`, not a
//! Signal). The `ImeComposition` handler DOES cause the AX node to be
//! republished — its caret-line content-damage band (`damage_edit_band`) flows
//! through the runtime's content-damage→AX seam (`drain_content_damage`, Seam
//! #5). But before this card `accessibility()` / `accessibility_text()` were NOT
//! preedit-aware, so the republished node carried the FROZEN pre-composition
//! VALUE with the caret parked at the preedit's insertion point: a live VoiceOver
//! read the model as if nothing were being composed — the composition invisible
//! to accessibility.
//!
//! ## What this pins (band-aid-immune — real `WindowAxState` / real consumer)
//!
//! Through the production runtime dispatch of a raw `ImeComposition` to a focused
//! `code_area` (no framework `TextModel` → its own `Widget::handle`), the
//! REPUBLISHED node reflects the composition:
//!   1. **Value reflects the composition.** The incrementally-republished
//!      AccessKit node `value` is the model WITH the preedit spliced at the caret
//!      (what VoiceOver speaks while composing) — the model itself stays clean.
//!      `publish_ax` is INCREMENTAL (dirty nodes only), so a node that never
//!      re-entered `ax_dirty_set` would be ABSENT from the update entirely and
//!      `editor_value` would resolve to `None` (≠ the composed value): this
//!      assertion therefore ALSO witnesses the republish carrier — the
//!      `ImeComposition` arm's caret-line `ctx.damage_rect` (`damage_edit_band`)
//!      flows through the runtime's content-damage→AX seam
//!      (`Runtime::drain_content_damage`, Seam #5), which dirties a focused
//!      AX-published widget on ANY content damage.
//!   2. **Caret is NOT stale.** Through the REAL `accesskit_consumer`, the
//!      published text-selection focus sits at the COMPOSITION cursor
//!      (`model-prefix graphemes + preedit-cursor graphemes`), not the bare
//!      model caret at the preedit insertion point.
//!
//! Pre-fix: the node value / caret stay at the pre-composition model (both RED).
//! AP#18: neutering the preedit-aware `accessibility()` / `accessibility_text()`
//! splice — #14's ACTUAL fix — re-REDs both; deleting the `ImeComposition` arm's
//! `damage_edit_band` (no content damage → Seam #5 never fires → the node is
//! absent from the incremental update) re-REDs assertion 1 from the carrier side.
//!
//! NOTE (why there is no bare `ax_dirty_set` membership assertion): the republish
//! carrier is the PRE-EXISTING caret-line content-damage band + Seam #5, not the
//! card's fix. An earlier draft asserted `ax_dirty_set.contains(id)` as a
//! stand-alone "republish" pin and claimed neutering a whole-widget `full_damage`
//! bump would RED it — but Seam #5 already dirties the node on the pre-existing
//! `damage_edit_band` `ctx.damage_rect`, so that assertion could not distinguish
//! fix from pre-fix. The republish is witnessed HONESTLY here (assertion 1's
//! incremental-absence semantics); the carrier's NARROW-band shape (no
//! whole-widget re-inflation) is pinned by `behav_ca_composition_damage_narrow_band`.
//!
//! ## DO NOT
//! Do NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::code_area_shared;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// The editor node in a published tree.
fn editor_value(update: &accesskit::TreeUpdate, node_id: accesskit::NodeId) -> Option<String> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == node_id)
        .and_then(|(_, node)| node.value().map(str::to_string))
}

/// Role-descent to the editor node in a built consumer tree.
fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::MultilineTextInput {
        return Some(n);
    }
    n.children().find_map(find_editor)
}

/// Mount a focused, AX-published `code_area` over `model` in a fresh runtime.
/// (`code_area` has no `auto_focus` builder, so focus is set explicitly — IME
/// events route to the focused widget's `Widget::handle`.) Returns
/// `(runtime, id)` with `ax_dirty_set` drained.
fn mount_focused_published(
    win: u64,
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    caret: usize,
) -> (Runtime, WidgetId) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(wid(win));
    let area = code_area_shared(model).accessibility_label("editor");
    let handle = area.handle();
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(area));
    runtime.set_root(id);
    runtime.layout(WIN);
    // Focus so the raw ImeComposition routes to this widget.
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
    runtime.layout(WIN);
    // Park the caret, then paint so `last_bounds` is set: the composition's
    // `damage_edit_band` needs it to raise a real caret-line `ctx.damage_rect`
    // (the band whose Seam #5 drain re-dirties this AX node) rather than the
    // last_bounds-None `full_damage` fallback.
    handle.set_caret(caret);
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
    // Seed the first publish so `ax_published_nodes` carries the NodeId, then
    // drain the dirty set to a clean baseline.
    runtime.ax_state_for_test().ax_dirty_set_mut().insert(id);
    let _ = runtime.publish_ax().into_accesskit();
    assert!(
        runtime
            .ax_state_for_test()
            .ax_published_nodes()
            .contains_key(&id),
        "pre-condition: code_area must be in ax_published_nodes after the first publish"
    );
    assert!(
        runtime.ax_state_for_test().ax_dirty_set().is_empty(),
        "pre-condition: ax_dirty_set drained after the seed publish"
    );
    (runtime, id)
}

/// CJK preedit — 2 ideographs, cursor at end (the canonical composition).
const PREEDIT: &str = "にほ";

#[test]
fn composition_republishes_ax_with_composed_value_and_live_caret() {
    on_main(|| {
        // Model "hello world"; caret after "hello" (byte 5). The composition
        // inserts THERE, so the composed buffer is "hello<preedit> world".
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        ));
        let (mut runtime, id) = mount_focused_published(0xCA01, model, 5);

        // Raw ImeComposition → code_area's Widget::handle.
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: PREEDIT.to_string(),
            cursor: Some((PREEDIT.len(), PREEDIT.len())),
        });
        let _ = runtime.flush_signals();

        // (1) REPUBLISH + VALUE — the incrementally-republished node value
        //     reflects the composition (preedit spliced at the caret). Because
        //     `publish_ax` emits DIRTY nodes only, `editor_value` resolving to
        //     the composed string ALSO proves the composition re-dirtied the node
        //     (via the caret-line content damage → Seam #5); a never-republished
        //     node would be absent from the update and resolve to `None`.
        let node_id = runtime
            .ax_state_for_test()
            .ax_published_nodes()
            .get(&id)
            .copied()
            .expect("code_area is published");
        let update = runtime.publish_ax().into_accesskit();
        assert_eq!(
            editor_value(&update, node_id).as_deref(),
            Some("helloにほ world"),
            "the republished node value must reflect the model WITH the preedit spliced \
             at the caret (the composition VoiceOver would speak); `None` here means the \
             composition never re-dirtied the node (no content damage → Seam #5 idle)"
        );

        // (2) CARET is not stale — through the REAL consumer, the selection
        // focus sits at the composition cursor (5 latin + 2 CJK graphemes = 7),
        // NOT the bare model caret (5).
        let full = runtime.publish_full_ax_tree().into_accesskit();
        let tree = accesskit_consumer::Tree::new(full, true);
        let editor = find_editor(tree.state().root()).expect("editor node accepted by consumer");
        let focus = editor
            .text_selection_focus()
            .expect("composition caret visible to the consumer");
        assert_eq!(
            focus.to_global_usv_index(),
            7,
            "the AX caret must sit at the COMPOSITION cursor (5 + 2), not the stale model caret (5)"
        );
        assert_eq!(focus.to_line_index(), 0, "composition caret is on line 0");
    });
}

/// The model must NEVER carry the provisional preedit — the splice is
/// AX-read-only. Republish + value reflect the composition, but the buffer stays
/// clean (mirrors the opus_codearea_ime model-cleanliness gate).
#[test]
fn composition_ax_splice_does_not_touch_the_model() {
    on_main(|| {
        let model =
            openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("abc".to_string()));
        let probe = model.clone();
        let (mut runtime, _id) = mount_focused_published(0xCA02, model, 3);

        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "🚀漢".to_string(), // astral + CJK — historical bug triggers
            cursor: Some(("🚀漢".len(), "🚀漢".len())),
        });
        let _ = runtime.flush_signals();

        assert_eq!(
            *probe.borrow(),
            "abc",
            "the AX preedit splice must be read-only — the model never carries the preedit"
        );
        // The (unpublished-here) value read still reflects the composition.
        assert_eq!(
            Widget::accessibility(runtime.arena().get(_id).unwrap())
                .and_then(|n| n.value)
                .as_deref(),
            Some("abc🚀漢"),
            "accessibility() value splices the astral+CJK preedit at the caret (end of \"abc\")"
        );
    });
}
