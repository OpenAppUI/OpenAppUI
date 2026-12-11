//! **TextArea `max_length` + `read_only` cover the multi-cursor typing branch.**
//!
//! `TextArea::handle_text_input` has TWO insert paths: the single-cursor path
//! (which delegates to `insert_at_caret`, where the primary grapheme cap +
//! read_only gate live, exercised by `behav_text_area_field_caps.rs`) AND a
//! `multi_cursor(true)` branch that inserts the typed text at EVERY cursor
//! directly (reverse-sorted `replace`s, never routed through `insert_at_caret`).
//! Both the `max_length` cap and the `read_only` gate must hold on that branch
//! too, or a `multi_cursor(true)` area lets N simultaneous inserts blow past the
//! cap (or type at all on a read-only area). The `read_only` gate for this branch
//! therefore sits at the TOP of `handle_text_input`, ahead of the branch split —
//! the single-cursor `read_only_blocks_a_keystroke` is ALSO covered by the
//! `insert_at_caret` gate, so only THIS arm pins the top-of-`handle_text_input`
//! guard.
//!
//! # Semantics (documented on the builder)
//!
//! N cursors each insert the SAME text once. The cap is enforced UNIFORMLY: the
//! shared text is truncated to `floor(budget / N)` whole grapheme clusters
//! (`budget = max − current`), so `current + N·clusters(text)` never exceeds
//! `max`. A budget too small to give even one cluster to each cursor no-ops the
//! whole batch. (Conservative + uniform: it may leave up to `N−1` clusters of
//! budget unused rather than fill some cursors and not others.)
//!
//! # The rig
//!
//! Mirrors `seam_gate_9_multi_cursor_type.rs`: a `TextArea` over an
//! `EditHistory<openapp_text::GapBuffer>` with a caret bound via the `__test_bind_caret` hook, N
//! cursors placed via `__test_add_cursor`, and a real `UiEvent::TextInput`
//! dispatched through the production `Widget::handle` body (→ `handle_text_input`
//! → the multi-cursor branch). The observable is `plaintext_for_test()`.
//!
//! Scenario: model `"ab"` (2 clusters), `max_length(8)`, 3 cursors at 0/1/2, type
//! `"XYZ"` once. budget = 8 − 2 = 6; per-cursor = 6 / 3 = 2 → each cursor inserts
//! `"XY"`. Reverse-sorted inserts at 2, 1, 0:
//!   "ab" → "abXY" → "aXYbXY" → "XYaXYbXY"  (8 clusters, exactly the cap).
//! Uncapped, each cursor would insert `"XYZ"` → "XYZaXYZbXYZ" (11 clusters).
//!
//! # AP#18 revert-replay
//!
//! Delete the multi-cursor `max_length` cap block at the top of the
//! `if cursors.len() > 1` branch in `TextArea::handle_text_input` (so the raw
//! `text` reaches the per-cursor loop) → `max_length_caps_multi_cursor_typing`
//! flips RED (the model reads "XYZaXYZbXYZ", 11 clusters, past the cap). The
//! control arm `no_cap_multi_cursor_types_at_every_cursor` keeps passing on both
//! sides, proving the rig reaches the multi-cursor branch.
//!
//! Delete the `if self.read_only { return false; }` guard at the TOP of
//! `TextArea::handle_text_input` → `read_only_blocks_multi_cursor_typing` flips
//! RED (the multi-cursor branch bypasses the `insert_at_caret` read_only gate, so
//! this top guard is the ONLY thing blocking multi-cursor typing on a read_only
//! area — the model reads "XYZaXYZbXYZ").
//!
//! Run: `cargo test -p openapp-widgets --features __test-support \
//!   --test behav_text_area_field_caps_multicursor`
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_platform::UiEvent;
use openapp_signals::SignalScope;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, EditHistory, TextModel, TextModelId};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{text_area, TextArea, TextAreaBuilder};
use openapp_widgets_testkit::EditorProbeExt as _;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

type Model = EditHistory<openapp_text::GapBuffer>;

/// Route a `UiEvent` through the widget's real `Widget::handle` body — the same
/// surface `Runtime::dispatch_event` exercises for a keystroke. A
/// `UiEvent::TextInput` lands in `TextArea::handle_text_input`.
fn dispatch<W: Widget + ?Sized>(
    widget: &W,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

/// Build a `multi_cursor(true)` `TextArea` over an `EditHistory<openapp_text::GapBuffer>` seeded
/// with `initial`, configured by `configure`, with a caret bound to a
/// freshly-registered model id (via `__test_bind_caret`). Returns the area (its
/// own `EditHistory` model is what the typing mutates) + the owning registry.
fn make_area(
    initial: &str,
    configure: impl FnOnce(TextAreaBuilder<Model>) -> TextAreaBuilder<Model>,
) -> (TextArea<Model>, TextModelRegistryImpl) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(Model::new(openapp_text::GapBuffer::from(initial)));
    let model_id = registry.register(model);
    let token = model_id.to_token();

    let area =
        configure(text_area(Model::new(openapp_text::GapBuffer::from(initial))).multi_cursor(true))
            .build();
    let caret = Caret::new(model_id);
    area.probe().bind_caret(caret, token, model_id);
    let _ = TextModelId::from_token(token); // token round-trips
    (area, registry)
}

/// Place 3 cursors at byte offsets 0/1/2 (the fresh caret already sits at 0).
fn place_three_cursors(area: &TextArea<Model>) {
    area.probe().add_cursor(1, false);
    area.probe().add_cursor(2, false);
    let positions: Vec<usize> = area
        .probe()
        .caret()
        .expect("caret bound")
        .cursors_value()
        .iter()
        .map(|c| c.position)
        .collect();
    assert_eq!(
        positions,
        vec![0, 1, 2],
        "precondition: 3 cursors at offsets 0/1/2"
    );
}

#[test]
fn max_length_caps_multi_cursor_typing() {
    on_main(|| {
        let (area, _registry) = make_area("ab", |b| b.max_length(8));
        place_three_cursors(&area);

        let result = dispatch(
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "XYZ".to_string(),
            }
            .build(),
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "the TextInput must be consumed"
        );

        assert_eq!(
            area.plaintext_for_test(),
            "XYaXYbXY",
            "max_length(8) must cap the multi-cursor batch: budget 6 / 3 cursors = \
             2 clusters each ('XY'), reverse-sorted inserts → 'XYaXYbXY' (8 = the \
             cap). An uncapped branch inserts 'XYZ' at all 3 cursors → \
             'XYZaXYZbXYZ' (11 clusters) — got {:?}",
            area.plaintext_for_test()
        );
    });
}

#[test]
fn no_cap_multi_cursor_types_at_every_cursor() {
    on_main(|| {
        // Control: no max_length ⇒ the multi-cursor branch inserts the full text
        // at every cursor (byte-identical to pre-change behaviour). Proves the
        // rig genuinely reaches the multi-cursor branch, so the capped arm's
        // truncation is the cap and not a broken dispatch.
        let (area, _registry) = make_area("ab", |b| b);
        place_three_cursors(&area);

        let result = dispatch(
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "XYZ".to_string(),
            }
            .build(),
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "the TextInput must be consumed"
        );

        assert_eq!(
            area.plaintext_for_test(),
            "XYZaXYZbXYZ",
            "with no cap the multi-cursor branch inserts the full 'XYZ' at all 3 \
             cursors — got {:?}",
            area.plaintext_for_test()
        );
    });
}

#[test]
fn read_only_blocks_multi_cursor_typing() {
    on_main(|| {
        // read_only gates the multi-cursor typing branch too. That branch does
        // direct per-cursor `replace`s that BYPASS `insert_at_caret` (where the
        // single-cursor read_only gate lives), so the gate must sit at the TOP of
        // `handle_text_input`, ahead of the branch split — otherwise a
        // `read_only(true) + multi_cursor(true)` area lets N cursors type. This is
        // the arm the top-of-`handle_text_input` read_only guard is load-bearing
        // for: the single-cursor `read_only_blocks_a_keystroke` is ALSO covered by
        // the `insert_at_caret` gate, so it does not pin THIS site.
        let (area, _registry) = make_area("ab", |b| b.read_only(true));
        place_three_cursors(&area);

        let result = dispatch(
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "XYZ".to_string(),
            }
            .build(),
        );
        // The TextInput arm returns Handled unconditionally (the widget consumes
        // the key); the read_only gate blocks the MUTATION, not the consumption.
        assert_eq!(
            result,
            EventResult::Handled,
            "the TextInput must be consumed"
        );

        assert_eq!(
            area.plaintext_for_test(),
            "ab",
            "a read_only area must swallow multi-cursor typing — the per-cursor \
             insert branch bypasses insert_at_caret, so the top-of-\
             handle_text_input gate is what blocks it; got {:?}",
            area.plaintext_for_test()
        );
    });
}
