//! P2 pagination — the incremental-equals-scratch equivalence property.
//!
//! A long-lived [`DocPageLayout`] repaginates a lightly-edited document from a
//! checkpoint (K3). Correctness is not hoped for — it is PINNED here: after every
//! edit in a random sequence, the incremental result must be STRUCTURALLY
//! IDENTICAL to a fresh scratch pagination of the same layout index under the
//! same [`PageSetup`] / `block_gap`.
//!
//! The suite runs `cases: 200` (the workspace `[env]` defaults `PROPTEST_CASES`
//! to 32; the explicit config overrides it) plus deterministic directed cases for
//! the restart-rule hazard (the slide-back / slide-forward boundary) and BlockId
//! stability under insert/delete-before.

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BlockId, BytePos, DocCaret, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle,
    TextStyle,
};
use proptest::prelude::*;
use std::rc::Rc;

const RELAYOUT_WIDTH: f32 = 150.0;
const HEIGHT_EPS: f32 = 1e-3;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// A zero-margin page whose content box is exactly `content_h × content_w`.
fn page(content_h: f32, content_w: f32, cols: u32, gap: f32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(content_w)
        .with_page_height(content_h)
        .with_margin_top(0.0)
        .with_margin_right(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_column_count(cols)
        .with_column_gap(gap)
}

// ─── Structural equality of two page layouts ──────────────────────────────────

/// Whether two carved layouts are structurally identical: same page count, and
/// per page the same slice sequence — `(block, first_line, line_count, column)`
/// exactly, heights within [`HEIGHT_EPS`].
fn layout_eq(a: &DocPageLayout, b: &DocPageLayout) -> bool {
    if a.pages().len() != b.pages().len() {
        return false;
    }
    for (pa, pb) in a.pages().iter().zip(b.pages().iter()) {
        if pa.slices.len() != pb.slices.len() {
            return false;
        }
        for (sa, sb) in pa.slices.iter().zip(pb.slices.iter()) {
            if sa.block != sb.block
                || sa.first_line != sb.first_line
                || sa.line_count != sb.line_count
                || sa.column != sb.column
                || (sa.height - sb.height).abs() > HEIGHT_EPS
            {
                return false;
            }
        }
    }
    true
}

/// A human-readable dump for a failed equivalence (proptest shrink messages).
fn dump(pl: &DocPageLayout) -> String {
    let mut s = format!("{} pages", pl.pages().len());
    for (p, pg) in pl.pages().iter().enumerate() {
        s.push_str(&format!("\n  page {p}:"));
        for sl in &pg.slices {
            s.push_str(&format!(
                " [{:?} fl={} lc={} col={} h={:.2}]",
                sl.block, sl.first_line, sl.line_count, sl.column, sl.height
            ));
        }
    }
    s
}

/// Paginate a FRESH engine over `idx` — the scratch oracle. The inter-block
/// gap is the index's own (`DocLayoutIndex::block_gap`), exactly as the live
/// engine reads it: the oracle cannot be carved under a different gap than the
/// engine under test.
fn scratch(idx: &DocLayoutIndex, setup: PageSetup) -> DocPageLayout {
    let mut pl = DocPageLayout::new();
    pl.paginate(idx, setup.clone());
    pl
}

// ─── The seed document ────────────────────────────────────────────────────────

fn words(n: usize) -> String {
    "lorem ipsum dolor sit amet ".repeat(n)
}

/// A mixed seed document: multi-line paragraphs, a rule, an embed with a display
/// size, a page break, a column break, and a short paragraph. Relaid at
/// [`RELAYOUT_WIDTH`].
fn seed_model() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(&words(4), RichStyle::plain());
    m.push_paragraph("short middle", RichStyle::plain());
    m.push_rule();
    let embed_idx = m.block_count();
    m.push_embed(Rc::new(7u32));
    assert!(m.set_embed_display(
        embed_idx,
        Some(Size {
            width: 40.0,
            height: 30.0,
        }),
    ));
    m.push_paragraph(&words(6), RichStyle::plain());
    m.push_page_break();
    m.push_paragraph(&words(3), RichStyle::plain());
    m.push_column_break();
    m.push_paragraph("tail paragraph with a few words here", RichStyle::plain());
    m
}

fn relaid(m: &RichDocModel) -> DocLayoutIndex {
    let mut idx = DocLayoutIndex::new();
    idx.relayout(m, &base(), RELAYOUT_WIDTH);
    idx
}

// ─── The random edit repertoire ───────────────────────────────────────────────

#[derive(Debug, Clone)]
enum Edit {
    /// Split a paragraph and type into the new block (insert a paragraph).
    InsertParagraph { at: usize, len: usize },
    /// Delete a block: an atomic whole, a paragraph via a boundary merge.
    DeleteBlock { at: usize },
    /// Insert or delete characters in a paragraph (shifts line counts).
    MutateText {
        at: usize,
        insert: bool,
        amount: usize,
    },
    /// Insert a page or column break after a block.
    InsertBreak { at: usize, page: bool },
    /// Remove the first break in the document (if any).
    RemoveBreak,
    /// Change the page geometry (a full-scratch trigger).
    SetSetup { sel: usize },
    /// Change the inter-block gap (a full-scratch trigger).
    SetGap { sel: usize },
}

fn edit_strategy() -> impl Strategy<Value = Edit> {
    prop_oneof![
        (0usize..20, 0usize..6).prop_map(|(at, len)| Edit::InsertParagraph { at, len }),
        (0usize..20).prop_map(|at| Edit::DeleteBlock { at }),
        (0usize..20, any::<bool>(), 0usize..10).prop_map(|(at, insert, amount)| Edit::MutateText {
            at,
            insert,
            amount
        }),
        (0usize..20, any::<bool>()).prop_map(|(at, page)| Edit::InsertBreak { at, page }),
        Just(Edit::RemoveBreak),
        (0usize..8).prop_map(|sel| Edit::SetSetup { sel }),
        (0usize..4).prop_map(|sel| Edit::SetGap { sel }),
    ]
}

const SETUPS: &[(f32, u32, f32)] = &[
    (60.0, 1, 0.0),
    (40.0, 2, 10.0),
    (100.0, 1, 0.0),
    (50.0, 2, 8.0),
    (36.0, 1, 0.0),
    (80.0, 2, 12.0),
];
const GAPS: &[f32] = &[0.0, 4.0, 8.0];

fn setup_for(sel: usize) -> PageSetup {
    let (h, cols, gap) = SETUPS[sel % SETUPS.len()];
    page(h, 200.0, cols, gap)
}

fn para_indices(m: &RichDocModel) -> Vec<usize> {
    (0..m.block_count())
        .filter(|&i| m.block(i).as_paragraph().is_some())
        .collect()
}

fn break_indices(m: &RichDocModel) -> Vec<usize> {
    (0..m.block_count())
        .filter(|&i| m.block(i).is_page_break() || m.block(i).is_column_break())
        .collect()
}

/// Apply one edit to the model. Returns the (possibly changed) `setup` / `gap`.
/// Every edit is guarded so a bad selector is a no-op, never a panic.
fn apply(m: &mut RichDocModel, e: &Edit, setup: &mut PageSetup, gap: &mut f32) {
    match *e {
        Edit::InsertParagraph { at, len } => {
            let ps = para_indices(m);
            if ps.is_empty() {
                return;
            }
            let p = ps[at % ps.len()];
            let end = m.paragraph(p).len();
            let c = m.split_paragraph(DocCaret { block: p, pos: end });
            m.insert_text(c, &words(1 + len % 5));
        }
        Edit::DeleteBlock { at } => {
            let n = m.block_count();
            if n <= 1 {
                return;
            }
            let b = at % n;
            if m.block(b).is_atomic() {
                m.remove_atomic(b);
            } else if b > 0 {
                // Boundary-merge this paragraph into its predecessor (removes it,
                // or removes a preceding atomic).
                m.delete_backward(DocCaret {
                    block: b,
                    pos: BytePos(0),
                });
            } else {
                // Block 0 paragraph: forward-merge the next block away.
                let len = m.paragraph(0).len();
                m.delete_forward(DocCaret { block: 0, pos: len });
            }
        }
        Edit::MutateText { at, insert, amount } => {
            let ps = para_indices(m);
            if ps.is_empty() {
                return;
            }
            let p = ps[at % ps.len()];
            if insert {
                let len = m.paragraph(p).len().0;
                let pos = if len == 0 { 0 } else { amount % (len + 1) };
                m.insert_text(
                    DocCaret {
                        block: p,
                        pos: BytePos(pos),
                    },
                    &words(1 + amount % 4),
                );
            } else {
                // Delete forward within the paragraph only (never past its end,
                // so this stays a pure text edit — no structural merge).
                let n = 1 + amount % 8;
                let mut c = DocCaret {
                    block: p,
                    pos: BytePos(0),
                };
                for _ in 0..n {
                    if c.pos >= m.paragraph(p).len() {
                        break;
                    }
                    c = m.delete_forward(c);
                }
            }
        }
        Edit::InsertBreak { at, page } => {
            let n = m.block_count();
            if n == 0 {
                return;
            }
            let b = at % n;
            let c = DocCaret {
                block: b,
                pos: BytePos(0),
            };
            if page {
                m.insert_page_break_after(c);
            } else {
                m.insert_column_break_after(c);
            }
        }
        Edit::RemoveBreak => {
            if let Some(&b) = break_indices(m).first() {
                m.remove_atomic(b);
            }
        }
        Edit::SetSetup { sel } => {
            *setup = setup_for(sel);
        }
        Edit::SetGap { sel } => {
            *gap = GAPS[sel % GAPS.len()];
        }
    }
}

// ─── The property ─────────────────────────────────────────────────────────────

fn run_sequence(edits: &[Edit]) -> Result<(), TestCaseError> {
    let mut m = seed_model();
    let mut idx = relaid(&m);
    let mut setup = setup_for(0);
    let mut gap = 0.0f32;

    // A long-lived engine (incremental) vs a fresh one each step (scratch).
    let mut live = DocPageLayout::new();
    idx.set_block_gap(gap);
    live.paginate(&idx, setup.clone());
    prop_assert!(
        layout_eq(&live, &scratch(&idx, setup.clone())),
        "seed mismatch:\nlive={}\nscratch={}",
        dump(&live),
        dump(&scratch(&idx, setup.clone()))
    );

    for (step, e) in edits.iter().enumerate() {
        apply(&mut m, e, &mut setup, &mut gap);
        idx.relayout(&m, &base(), RELAYOUT_WIDTH);
        idx.set_block_gap(gap);
        live.paginate(&idx, setup.clone());
        let fresh = scratch(&idx, setup.clone());
        prop_assert!(
            layout_eq(&live, &fresh),
            "step {step} edit {e:?} mismatch:\nlive   ={}\nscratch={}",
            dump(&live),
            dump(&fresh)
        );

        // Fingerprint fast-path: repaginating with no edit is a structural no-op.
        let before = dump(&live);
        idx.set_block_gap(gap);
        live.paginate(&idx, setup.clone());
        prop_assert_eq!(before, dump(&live), "no-edit repaginate changed the layout");
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// The core equivalence: incremental repagination == scratch, after every
    /// edit in a 1..=12 long random sequence.
    #[test]
    fn incremental_equals_scratch(edits in prop::collection::vec(edit_strategy(), 1..=12)) {
        run_sequence(&edits)?;
    }
}

// ─── Directed restart-rule hazard cases ───────────────────────────────────────

/// The current block index of the embed carrying `id` (the pristine seed can
/// slide, so the index is resolved by identity, never assumed).
fn index_of(m: &RichDocModel, id: BlockId) -> usize {
    (0..m.block_count())
        .find(|&i| m.block(i).id() == id)
        .expect("block present")
}

/// A document `[Ra, Rb, R0, Embed D, R2, (seed)]` on a 40-tall / two-rule page:
/// the embed `D`'s height decides whether `R0` and `D` share a page. Returns the
/// model and `D`'s stable id (the trailing pristine seed is weightless and does
/// not move a page boundary).
fn slide_doc(embed_h: f32) -> (RichDocModel, BlockId) {
    let mut m = RichDocModel::new();
    m.push_rule(); // Ra
    m.push_rule(); // Rb
    m.push_rule(); // R0
    let d = m.push_embed(Rc::new(1u32)); // D
    let di = index_of(&m, d);
    assert!(m.set_embed_display(
        di,
        Some(Size {
            width: 20.0,
            height: embed_h,
        }),
    ));
    m.push_rule(); // R2
    (m, d)
}

#[test]
fn slide_back_matches_scratch() {
    // D starts tall (30): it does not share R0's page. Shrinking it to 18 lets it
    // slide BACK onto R0's page — the restart must re-run from R0's page (the one
    // whose close depended on D's old size), not from D's own page.
    let (mut m, d) = slide_doc(30.0);
    let mut idx = relaid(&m);
    let setup = page(40.0, 200.0, 1, 0.0);

    let mut live = DocPageLayout::new();
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    // Sanity: D on its own page initially (4 pages: [Ra,Rb],[R0],[D],[R2]).
    assert_eq!(live.pages().len(), 4, "{}", dump(&live));

    // Shrink D → 18.
    let di = index_of(&m, d);
    assert!(m.set_embed_display(
        di,
        Some(Size {
            width: 20.0,
            height: 18.0
        })
    ));
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());

    let fresh = scratch(&idx, setup.clone());
    assert!(
        layout_eq(&live, &fresh),
        "slide-back:\nlive   ={}\nscratch={}",
        dump(&live),
        dump(&fresh)
    );
    // The slide-back really happened: R0 and D now share a page.
    assert_eq!(live.pages().len(), 3, "{}", dump(&live));
    assert_eq!(live.page_for_block(d), live.page_for_block(m.block(2).id()));
}

#[test]
fn slide_forward_matches_scratch() {
    // The mirror: D starts short (18, sharing R0's page), then grows to 30 and
    // slides FORWARD onto its own page.
    let (mut m, d) = slide_doc(18.0);
    let mut idx = relaid(&m);
    let setup = page(40.0, 200.0, 1, 0.0);

    let mut live = DocPageLayout::new();
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    assert_eq!(live.pages().len(), 3, "{}", dump(&live));

    let di = index_of(&m, d);
    assert!(m.set_embed_display(
        di,
        Some(Size {
            width: 20.0,
            height: 30.0
        })
    ));
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());

    let fresh = scratch(&idx, setup.clone());
    assert!(
        layout_eq(&live, &fresh),
        "slide-forward:\nlive   ={}\nscratch={}",
        dump(&live),
        dump(&fresh)
    );
    assert_eq!(live.pages().len(), 4, "{}", dump(&live));
}

#[test]
fn no_edit_repaginate_is_identical() {
    let m = seed_model();
    let mut idx = relaid(&m);
    let setup = page(60.0, 200.0, 2, 10.0);

    let mut live = DocPageLayout::new();
    idx.set_block_gap(6.0);
    live.paginate(&idx, setup.clone());
    let first = dump(&live);
    // Re-paginate with no edit: the fingerprint fast-path keeps everything.
    idx.set_block_gap(6.0);
    live.paginate(&idx, setup.clone());
    assert_eq!(first, dump(&live), "no-edit repaginate must be identical");
    // And it still equals a scratch carve.
    assert!(layout_eq(&live, &scratch(&idx, setup.clone())));
}

#[test]
fn width_relayout_registers_via_height_bits() {
    // A pure WRAP-WIDTH relayout changes paragraph heights + line counts WITHOUT
    // bumping any block's para_version (no model edit) — so `height_bits` is the
    // only fingerprint field that registers it. Incremental must still equal
    // scratch: the height carries the change into the diff. (This is the directed
    // case that goes RED if the fingerprint drops `height_bits`.)
    let m = seed_model();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 200.0);
    let setup = page(70.0, 200.0, 1, 0.0);

    let mut live = DocPageLayout::new();
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    let wide = dump(&live);

    // Re-wrap much narrower: paragraphs gain lines, heights grow, versions hold.
    idx.relayout(&m, &base(), 90.0);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());

    let fresh = scratch(&idx, setup.clone());
    assert!(
        layout_eq(&live, &fresh),
        "width relayout:\nlive   ={}\nscratch={}",
        dump(&live),
        dump(&fresh)
    );
    // The relayout really changed the carve (guards against a vacuous pass).
    assert_ne!(wide, dump(&live), "narrow relayout must change the layout");
}

#[test]
fn block_id_stable_under_insert_and_delete_before() {
    // Paginate, target the tail paragraph's id; insert a block before it AND
    // delete a block before it; repaginate incrementally — the target's slices
    // still carry the SAME BlockId (its page/column may shift, its identity may
    // not).
    let mut m = seed_model();
    let target: BlockId = m.block(m.block_count() - 1).id();
    let mut idx = relaid(&m);
    let setup = page(50.0, 200.0, 1, 0.0);

    let mut live = DocPageLayout::new();
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    assert!(live.page_for_block(target).is_some(), "target placed");

    // Insert a rule near the front (before the target).
    m.insert_rule_after(DocCaret {
        block: 0,
        pos: BytePos(0),
    });
    // Delete the original rule block (an atomic before the target). Find a rule.
    if let Some(rule) = (0..m.block_count()).find(|&i| m.block(i).is_atomic()) {
        m.remove_atomic(rule);
    }
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());

    // Incremental result equals scratch.
    assert!(layout_eq(&live, &scratch(&idx, setup.clone())));

    // The target is still placed under its ORIGINAL id, and every slice that
    // references it carries exactly that id.
    let pageno = live
        .page_for_block(target)
        .expect("target still placed after edits");
    let refs: usize = live
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| s.block == target)
        .count();
    assert!(refs >= 1, "target id survives insert/delete-before");
    assert!(live.pages()[pageno].contains_block(target));
}

// ─── Tail-convergence splice (perf: mid-book keystroke) ───────────────────────

/// The convergence stop splices the OLD page tail back once the re-carve
/// reproduces an old page verbatim (see `DocPageLayout::paginate`). This is
/// the book-scale directed witness for the splice arithmetic (the `q + 1`
/// boundary, the discarded partially-carved successor, the re-derived
/// checkpoints): a mid-book text edit, then a structural insert, must both
/// leave the incremental layout STRUCTURALLY IDENTICAL to scratch — and a
/// follow-up edit near the END must still repaginate correctly through the
/// spliced checkpoints.
#[test]
fn mid_book_edit_splice_equals_scratch_at_scale() {
    let mut m = RichDocModel::new();
    for i in 0..400 {
        m.push_paragraph(&format!("paragraph {i} {}", words(6)), RichStyle::plain());
    }
    let setup = page(120.0, 150.0, 1, 0.0);
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(0.0);
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    let mut live = DocPageLayout::new();
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    assert!(
        live.pages().len() > 40,
        "sanity: book-scale carve ({} pages)",
        live.pages().len()
    );

    // (1) Mid-book TEXT edit (no structure change).
    m.insert_text(
        DocCaret {
            block: 200,
            pos: BytePos(0),
        },
        "edited ",
    );
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    assert!(
        layout_eq(&live, &scratch(&idx, setup.clone())),
        "mid-book text edit: incremental (spliced) != scratch"
    );

    // (2) Mid-book STRUCTURAL insert (shifts every follower's position).
    let caret = m.clamp(DocCaret {
        block: 150,
        pos: BytePos(0),
    });
    m.split_paragraph(caret);
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    assert!(
        layout_eq(&live, &scratch(&idx, setup.clone())),
        "mid-book structural insert: incremental (spliced) != scratch"
    );

    // (3) Editing near the END must still work through the spliced
    // checkpoints (a wrong re-derived PageStart would misplace this tail).
    let last = m.block_count() - 1;
    m.insert_text(
        DocCaret {
            block: last,
            pos: BytePos(0),
        },
        "tail ",
    );
    idx.relayout(&m, &base(), RELAYOUT_WIDTH);
    idx.set_block_gap(0.0);
    live.paginate(&idx, setup.clone());
    assert!(
        layout_eq(&live, &scratch(&idx, setup.clone())),
        "post-splice end edit: incremental != scratch"
    );
}
