//! Final-coverage AUDIT witnesses for the RichDocArea doc-tier a11y
//! surface — the honest contracts the shipgate + compliance legs
//! (`rich_doc_area_a11y_shipgate.rs`) do NOT pin:
//!
//! 1. An ATOMIC block's synthetic run publishes a THIN band, not a
//!    square. Its only grapheme is the zero-width join `\n`, so the
//!    published `bounds` width must agree with the per-grapheme
//!    geometry (all-zero widths) — a non-degenerate sliver, NEVER the
//!    row height. (RED before the `1.0f32.max(entry.height)` fix — the
//!    atomic run shipped an 18×18 / 24×24 square whose width tracked
//!    `RULE_BLOCK_HEIGHT` / the embed height while its character widths
//!    were all 0.)
//! 2. LIST MARKERS stay visual-only: the bullet / number glyph is a
//!    layout gutter artifact and MUST NOT leak into the published run
//!    text or the editor node's `value` (which stays == `full_text`).
//! 3. An EMBED block publishes an honest run — the join `\n`, a thin
//!    on-screen band — never inventing text it does not have.
//!
//! All assertions read the REAL published accesskit tree
//! (`publish_full_ax_tree` → synthetic `TextRun` children) or the real
//! consumer, never widget source strings.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_text::{BytePos, DocCaret, ListStyle, RichDocModel, RichStyle};
use openapp_widget::Styled as _;
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

use std::rc::Rc;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// Reserved synthetic-`TextRun` NodeId window `[2^62, 2^63)`.
const RUN_ID_LO: u64 = 1u64 << 62;
const RUN_ID_HI: u64 = 1u64 << 63;

fn editor_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    &update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("RichDocArea publishes a MultilineTextInput node")
        .1
}

fn run_ids(update: &accesskit::TreeUpdate) -> Vec<accesskit::NodeId> {
    editor_node(update)
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= RUN_ID_LO && id.0 < RUN_ID_HI)
        .collect()
}

fn node_of(update: &accesskit::TreeUpdate, id: accesskit::NodeId) -> Option<&accesskit::Node> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .map(|(_, n)| n)
}

fn publish(model: openapp_text::SharedRichDocModel) -> accesskit::TreeUpdate {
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
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

/// An atomic (rule / embed) block's run occupies its row's VERTICAL
/// band, but its only grapheme is the zero-width join `\n`. The
/// published bounds width must therefore be a thin non-degenerate
/// sliver consistent with the all-zero per-grapheme widths — NOT a
/// square whose width tracks the row height. A magnifier issuing
/// AXBoundsForRange over the rule row must not be handed an 18-px-wide
/// box for a zero-width character.
#[test]
fn atomic_block_run_is_a_thin_band_not_a_square() {
    let mut m = RichDocModel::new();
    m.push_paragraph("alpha one", RichStyle::plain());
    m.push_paragraph("beta two", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("gamma three", RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);

    let update = publish(model);
    let ids = run_ids(&update);
    assert_eq!(ids.len(), 4, "one synthetic TextRun per block");

    // Block 2 is the rule — its run is exactly the join newline.
    let rule = node_of(&update, ids[2]).expect("rule run node");
    assert_eq!(
        rule.value().unwrap_or_default(),
        "\n",
        "atomic block publishes its join"
    );

    // The per-grapheme widths are all zero — the newline has no extent.
    let widths = rule
        .character_widths()
        .expect("atomic run carries per-grapheme widths in the viewport");
    assert!(
        widths.iter().all(|w| *w == 0.0),
        "the join newline is zero-width per grapheme: {widths:?}"
    );

    // The published bounds must AGREE with that: a thin, non-degenerate
    // band — width > 0 (so consumer range queries never hit a hole) but
    // strictly LESS than the row height (never the square the row-height
    // width produced).
    let b = rule
        .bounds()
        .expect("visible atomic run carries bounds (no geometry hole)");
    let width = b.x1 - b.x0;
    let height = b.y1 - b.y0;
    assert!(
        width > 0.0,
        "band is non-degenerate (consumer range queries resolve)"
    );
    assert!(
        width < height,
        "the zero-width newline's box is a thin band, not a {width}×{height} square"
    );
}

/// LIST MARKERS are a layout gutter artifact (`•` / `1.` painted in the
/// indent) and must never leak into the a11y surface: neither the
/// published per-block run text nor the editor node's `value` (which
/// stays byte-verbatim `full_text`) may contain the marker glyph. The
/// screen reader hears the item text; the marker is conveyed by role /
/// position, not by a spurious character in the value stream.
#[test]
fn list_markers_stay_visual_only_out_of_run_text_and_value() {
    let mut m = RichDocModel::new();
    m.push_paragraph("first item", RichStyle::plain());
    m.push_paragraph("second item", RichStyle::plain());
    // Bullet the whole list.
    m.toggle_list(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        ListStyle::Bullet,
    );
    assert_eq!(
        m.paragraph(0).props().list,
        ListStyle::Bullet,
        "list applied"
    );
    assert_eq!(
        m.paragraph(1).props().list,
        ListStyle::Bullet,
        "list applied"
    );
    let full = m.full_text();
    let model = openapp_text::SharedRichDocModel::new(m);

    let update = publish(model);

    // The editor value is the marker-free flat text.
    let value = editor_node(&update).value().unwrap_or_default().to_string();
    assert_eq!(value, full, "editor value is marker-free full_text");
    assert!(
        !value.contains('\u{2022}'),
        "no bullet glyph in the value: {value:?}"
    );

    // No per-block run text carries a marker either.
    let joined: String = run_ids(&update)
        .iter()
        .map(|id| {
            node_of(&update, *id)
                .unwrap()
                .value()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        joined, full,
        "runs concatenate to the marker-free full_text"
    );
    assert!(
        joined.contains("first item") && joined.contains("second item"),
        "item text present"
    );
    assert!(
        !joined.contains('\u{2022}'),
        "no bullet glyph in any run: {joined:?}"
    );
}

/// An EMBED block publishes an honest run: the join `\n` (no invented
/// text), and on-screen it carries a thin band — same zero-width-band
/// contract as a rule (this is the geometry-hole guard for the embed
/// kind, whose row is TALLER, so a height-as-width square would be an
/// even more egregious 24-px box).
#[test]
fn embed_block_publishes_an_honest_thin_run() {
    let mut m = RichDocModel::new();
    m.push_paragraph("before embed", RichStyle::plain());
    // Insert an embed after block 0 (payload is opaque; no renderer
    // installed → the fallback measured row).
    let payload: Rc<dyn std::any::Any> = Rc::new(());
    m.insert_embed_after(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        payload,
    );
    let model = openapp_text::SharedRichDocModel::new(m);

    let update = publish(model);
    let ids = run_ids(&update);
    // Find the embed run: the one whose value is exactly "\n" and is not
    // the trailing paragraph.
    let embed_run = ids
        .iter()
        .map(|id| node_of(&update, *id).unwrap())
        .find(|n| n.value().unwrap_or_default() == "\n")
        .expect("embed publishes its join newline run");
    if let Some(b) = embed_run.bounds() {
        let width = b.x1 - b.x0;
        let height = b.y1 - b.y0;
        assert!(width > 0.0, "embed band non-degenerate");
        assert!(
            width < height,
            "embed run is a thin band, not a {width}×{height} square"
        );
    }
}
