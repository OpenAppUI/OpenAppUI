//! Witnesses for the RichDocArea AX perf caches (paged-keystroke
//! decomposition, fix 4): the per-block text-run derivation cache
//! (`ax_text_cache`) and the version-keyed flat-text cache
//! (`ax_full_text`) must be INVISIBLE to AT clients —
//!
//! 1. A warm republish (no edit between two publishes on the SAME live
//!    mount) emits a byte-identical node set: the caches hold exactly
//!    what the fresh derivation produced.
//! 2. An edit republishes the NEW content through the warm caches — the
//!    edited paragraph's run text and the editor node's `value`
//!    (`full_text`) both follow the edit (a stale-cache bug here would
//!    read the pre-edit document to VoiceOver forever).
//! 3. Removing a trailing atomic block through warm caches re-derives
//!    the new LAST paragraph's run WITHOUT its inter-block join `\n`
//!    (the run/`joined` state is part of the cache validation key).
//!
//! All assertions read the REAL published accesskit tree
//! (`publish_full_ax_tree` → synthetic `TextRun` children), never
//! widget internals.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{BytePos, DocCaret, ListStyle, ParagraphProps, RichDocModel, RichStyle};
use openapp_widget::Styled as _;
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// Reserved synthetic-`TextRun` NodeId window `[2^62, 2^63)`.
const RUN_ID_LO: u64 = 1u64 << 62;
const RUN_ID_HI: u64 = 1u64 << 63;

fn mount(model: openapp_text::SharedRichDocModel) -> HeadlessHarness<WidgetApp> {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn publish(h: &mut HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The update's nodes, canonicalized (sorted by NodeId) so the witness
/// compares CONTENT, not emission order.
fn canonical(update: &accesskit::TreeUpdate) -> String {
    let mut nodes: Vec<_> = update.nodes.iter().collect();
    nodes.sort_by_key(|(id, _)| id.0);
    format!("{nodes:?}")
}

fn editor_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    &update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("RichDocArea publishes a MultilineTextInput node")
        .1
}

/// The synthetic text-run node values in document (child) order.
fn run_values(update: &accesskit::TreeUpdate) -> Vec<String> {
    editor_node(update)
        .children()
        .iter()
        .filter(|id| id.0 >= RUN_ID_LO && id.0 < RUN_ID_HI)
        .map(|id| {
            update
                .nodes
                .iter()
                .find(|(nid, _)| nid == id)
                .and_then(|(_, n)| n.value())
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

fn seeded_model() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("alpha body text", RichStyle::plain());
    m.push_paragraph("first item", RichStyle::plain());
    m.push_paragraph("second item", RichStyle::plain());
    m.push_rule();
    m.push_table(2, 2);
    m.push_paragraph("closing words", RichStyle::plain());
    let numbered = ParagraphProps::default().with_list(ListStyle::Numbered);
    m.set_paragraph_props(1, numbered);
    m.set_paragraph_props(2, numbered);
    openapp_text::SharedRichDocModel::new(m)
}

/// Witness 1 — a warm republish is byte-identical: the second publish on
/// the same live mount (caches now warm) must emit exactly the node set
/// the first (cache-filling) publish emitted.
#[test]
fn warm_republish_emits_byte_identical_nodes() {
    let model = seeded_model();
    let mut h = mount(model);
    let first = publish(&mut h);
    let second = publish(&mut h);
    assert_eq!(
        canonical(&first),
        canonical(&second),
        "the AX caches must be invisible: warm republish == fresh publish"
    );
}

/// Witness 2 — an edit flows THROUGH the warm caches: both the edited
/// paragraph's synthetic run and the editor node's flat `value` follow
/// the new content on the very next publish.
#[test]
fn edit_republishes_new_content_through_warm_caches() {
    let model = seeded_model();
    let mut h = mount(model.clone());
    let before = publish(&mut h);
    assert!(
        run_values(&before).iter().any(|v| v.contains("alpha body")),
        "sanity: pre-edit run text published"
    );
    model.borrow_mut().insert_text(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        "ZQX-EDIT ",
    );
    let after = publish(&mut h);
    assert!(
        run_values(&after)
            .iter()
            .any(|v| v.contains("ZQX-EDIT alpha body")),
        "edited paragraph's run must republish the NEW text, not the cached one"
    );
    assert!(
        editor_node(&after)
            .value()
            .is_some_and(|v| v.contains("ZQX-EDIT alpha body")),
        "editor node value (full_text) must follow the edit through the version cache"
    );
    let unrelated_before = run_values(&before)
        .iter()
        .find(|v| v.contains("closing words"))
        .cloned();
    let unrelated_after = run_values(&after)
        .iter()
        .find(|v| v.contains("closing words"))
        .cloned();
    assert_eq!(
        unrelated_before, unrelated_after,
        "unedited runs stay byte-identical across the edit"
    );
}

/// Witness 3 — the join `\n` is part of the cache key's honesty: after a
/// trailing structural removal makes a different paragraph the document's
/// LAST block, its republished run must drop the inter-block join.
#[test]
fn trailing_block_removal_drops_the_predecessor_join_newline() {
    let model = openapp_text::SharedRichDocModel::new({
        let mut m = RichDocModel::new();
        m.push_paragraph("alpha", RichStyle::plain());
        m.push_paragraph("omega", RichStyle::plain());
        m.push_rule();
        m
    });
    let mut h = mount(model.clone());
    let before = publish(&mut h);
    let omega_before = run_values(&before)
        .into_iter()
        .find(|v| v.starts_with("omega"))
        .expect("omega run published");
    assert!(
        omega_before.ends_with('\n'),
        "sanity: a non-last block's run carries the join newline"
    );
    // Remove the trailing rule (block 2) — "omega" becomes the last block.
    model.borrow_mut().remove_atomic(2);
    let after = publish(&mut h);
    let omega_after = run_values(&after)
        .into_iter()
        .find(|v| v.starts_with("omega"))
        .expect("omega run still published");
    assert_eq!(
        omega_after, "omega",
        "the now-last block's run must republish WITHOUT the join newline"
    );
}
