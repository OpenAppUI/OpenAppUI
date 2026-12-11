//! Regression (a11y-airtight, family text-selection-position, P0): the publish
//! engine's `attach_text_runs` `position()` closure clamps a selection
//! endpoint's `character` index to the run's `character_lengths.len()` (valid
//! caret slots are `0..=len`). A producer that emits an out-of-range character
//! index used to reach `accesskit_consumer` verbatim as an out-of-bounds
//! `TextPosition`, panicking its text engine (`Option::unwrap` on `None`,
//! text.rs:1475) the moment VoiceOver reads `AXSelectedTextRange` — an
//! AT-facing PROCESS CRASH while a screen-reader user has focus in an editor.
//!
//! Band-aid-immune: asserts the CLAMP is applied (the published
//! `TextPosition.character_index` equals the run's character count, not the
//! raw over-range value) AND that the selection is still PRESENT (a fix that
//! merely dropped the whole selection would leave VoiceOver with no caret —
//! this test rejects that) AND that the real consumer resolves it without
//! panicking.
//!
//! Promotes the hunt probe `_a11yhunt_ax_charidx_oob_probe.rs`.
#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_widget::AxTextRunDirection as _;
use openapp_widget::{build_full_ax_tree_with_lookup_and_text, AxRelations, WindowAxState};
use openapp_widget::{AccessibilityNode, AxRole, AxTextContent, AxTextPosition, AxTextRun};
use proptest::prelude::*;

fn wid(n: u64) -> WidgetId {
    WidgetId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Publish a one-editor tree whose editor emits `content`, returning the
/// `TreeUpdate`. Mirrors the activation snapshot `request_initial_tree` drives.
fn publish_single_editor(
    editor: WidgetId,
    value: &str,
    content: AxTextContent,
) -> accesskit::TreeUpdate {
    let value = value.to_string();
    let lookup = move |id: WidgetId| -> Option<AccessibilityNode> {
        (id == editor).then(|| {
            AccessibilityNode::new(AxRole::MultilineTextField)
                .with_name(Some("editor".into()))
                .with_value(Some(value.clone()))
        })
    };
    let children_of = |_: WidgetId| -> Vec<WidgetId> { Vec::new() };
    let bounds_of = |_: WidgetId| -> Option<accesskit::Rect> {
        Some(accesskit::Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 100.0,
            y1: 20.0,
        })
    };
    let labelled_of = |_: WidgetId| -> AxRelations { Default::default() };
    let text_of =
        move |id: WidgetId| -> Option<AxTextContent> { (id == editor).then(|| content.clone()) };
    // NOTE: `WindowAxState::new()`, NOT `default()` — the derived `Default`
    // zero-inits the run/overlay id counters, colliding synthesized TextRun ids
    // with the reserved window-root `NodeId(0)`; `new()` starts them at their
    // reserved bases. (The derive footgun is flagged for a separate fix.)
    let mut state = WindowAxState::new();
    let (__ax_runs, _, _) = state.allocators_for_test();
    build_full_ax_tree_with_lookup_and_text(
        &[editor],
        lookup,
        children_of,
        bounds_of,
        labelled_of,
        text_of,
        Some(__ax_runs),
        // container-item-nodes — this text-selection regression exercises no
        // collection items.
        |_| None,
        None,
        1.0,
        Some(editor),
    )
    .into_accesskit()
}

/// The published `MultilineTextInput` node's `text_selection`, read straight off
/// the `TreeUpdate` (the real observable, not a source string).
fn published_selection(update: &accesskit::TreeUpdate) -> Option<accesskit::TextSelection> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .and_then(|(_, n)| n.text_selection().cloned())
}

#[test]
fn out_of_range_character_index_is_clamped_not_forwarded() {
    let editor = wid(10);
    // Run "ab": character_lengths [1,1], len 2; valid caret slots 0..=2. A
    // collapsed selection at character 5 is FAR past end-of-run.
    let oob = AxTextPosition::new(0, 5);
    let content = AxTextContent::new(vec![AxTextRun::new("ab", vec![1, 1])
        .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
        .with_word_starts(vec![0])])
    .with_selection(Some((oob, oob)));
    let update = publish_single_editor(editor, "ab", content);

    // (1) The published field is CLAMPED to the run's character count, not 5.
    let sel = published_selection(&update).expect("selection is preserved (not dropped)");
    assert_eq!(
        sel.focus.character_index, 2,
        "focus character_index must be clamped to character_lengths.len() (2)"
    );
    assert_eq!(sel.anchor.character_index, 2, "anchor clamped identically");

    // (2) The real consumer resolves the (now in-range) selection without
    // panicking — the exact read a macOS AXSelectedTextRange query performs.
    let tree = accesskit_consumer::Tree::new(update, true);
    fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
        if n.role() == accesskit::Role::MultilineTextInput {
            return Some(n);
        }
        n.children().find_map(find_editor)
    }
    let node = find_editor(tree.state().root()).expect("editor node present");
    let global = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        node.text_selection_focus().map(|p| p.to_global_usv_index())
    }))
    .expect("consumer must not panic on the clamped selection");
    assert_eq!(
        global,
        Some(2),
        "clamped caret resolves to end-of-run (usv 2)"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `attach_text_runs` totality: for arbitrary runs + selection endpoints
    /// whose `run`/`character` indices may be over-range, publishing never
    /// panics and either emits a selection referencing existing run ids with
    /// in-range character indices, or omits it — never a dangling position and
    /// never an out-of-bounds `character_index`.
    #[test]
    fn attach_text_runs_selection_totality(
        run_texts in prop::collection::vec("[a-z]{0,5}", 1..4),
        anchor_run in 0usize..6,
        anchor_char in 0usize..20,
        focus_run in 0usize..6,
        focus_char in 0usize..20,
    ) {
        let editor = wid(7);
        let value: String = run_texts.join("");
        let runs: Vec<AxTextRun> = run_texts.iter().map(|t| {
            let character_lengths: Vec<u8> = t.chars().map(|c| c.len_utf8() as u8).collect();
            AxTextRun::new(t.clone(), character_lengths)
                .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
        }).collect();
        let content = AxTextContent::new(runs)
            .with_selection(Some((
                AxTextPosition::new(anchor_run, anchor_char),
                AxTextPosition::new(focus_run, focus_char),
            )));
        let update = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            publish_single_editor(editor, &value, content)
        })).expect("publish never panics");

        if let Some(sel) = published_selection(&update) {
            // Both endpoints reference an emitted TextRun node and carry an
            // in-range character index; hand to the consumer -> no panic.
            let run_lens = run_texts.iter().map(|t| t.chars().count()).collect::<Vec<_>>();
            let ok_char = |ci: usize| run_lens.iter().any(|&l| ci <= l);
            prop_assert!(ok_char(sel.anchor.character_index));
            prop_assert!(ok_char(sel.focus.character_index));
            let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let tree = accesskit_consumer::Tree::new(update, true);
                fn find<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
                    if n.role() == accesskit::Role::MultilineTextInput { return Some(n); }
                    n.children().find_map(find)
                }
                find(tree.state().root()).and_then(|n| n.text_selection_focus().map(|p| p.to_global_usv_index()))
            }));
            prop_assert!(resolved.is_ok(), "consumer must not panic on a published selection");
        }
    }
}
