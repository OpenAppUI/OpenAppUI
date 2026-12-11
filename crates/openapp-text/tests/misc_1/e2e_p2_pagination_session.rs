//! **P2 pagination e2e — long editing session against a long-lived engine.**
//!
//! Simulates a writing session on a book-scale document: hundreds of REAL
//! model ops (caret text insertion at char boundaries, range deletes,
//! paragraph splits/merges, rule/embed/break insertion, atomic removal, page
//! geometry changes, and **undo/redo through [`DocHistory`]** — the restore
//! path re-stamps every block version, forcing the full-reshape regime). After
//! EVERY op the long-lived incremental [`DocPageLayout`] must carve exactly
//! what a fresh scratch engine carves, and the whole result must pass the
//! contract invariant audit (`e2e_p2_common::audit`).
//!
//! Op count scales with the house `OPENAPP_STRESS_DIVISOR` convention: the
//! workspace default (10) runs the fast loop; a cleared divisor (=1) is the
//! deep soak.

#[allow(unused_imports)]
use crate::e2e_p2_common;

use e2e_p2_common::{assert_pages_eq, audit, base, build_book, stress_divisor, Rng};
use openapp_geo::Size;
use openapp_text::{
    BytePos, DocCaret, DocHistory, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel,
    SnapshotSource,
};
use std::rc::Rc;

const BLOCK_GAP: f32 = 8.0;

/// A caret at a char boundary inside a pseudo-random paragraph.
fn random_caret(m: &RichDocModel, rng: &mut Rng) -> DocCaret {
    let start = rng.below(m.block_count());
    let block = m
        .next_paragraph(start)
        .or_else(|| m.prev_paragraph(start))
        .unwrap_or(0);
    let text = m.block_flat_text(block);
    let boundaries: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    m.clamp(DocCaret {
        block,
        pos: BytePos(boundaries[rng.below(boundaries.len())]),
    })
}

fn setups() -> [PageSetup; 3] {
    let letter = PageSetup::default();
    [
        letter.clone(),
        (letter.clone()).with_column_count(2).with_column_gap(24.0),
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(420.0)
            .with_margin_top(18.0)
            .with_margin_right(18.0)
            .with_margin_bottom(18.0)
            .with_margin_left(18.0)
            .with_column_count(1)
            .with_column_gap(0.0),
    ]
}

#[test]
fn editing_session_keeps_incremental_equal_to_scratch_and_legal() {
    let mut m = RichDocModel::new();
    let mut rng = Rng(0x5E_5510);
    build_book(&mut m, 10, &mut rng);
    assert!(m.set_page_setup(setups()[0].clone()));

    let mut history = DocHistory::new();
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(BLOCK_GAP);
    let mut live = DocPageLayout::new();
    let mut caret = DocCaret::start();

    let total_ops = (240 / stress_divisor()).max(8);
    let mut op_tally = [0usize; 12];

    for step in 0..total_ops {
        caret = m.clamp(caret);
        let op = rng.below(12);
        op_tally[op] += 1;
        match op {
            0..=2 => {
                // Type a sentence at a random caret (the most common op).
                history.snapshot(&m, caret, SnapshotSource::Text);
                let at = random_caret(&m, &mut rng);
                caret = m.insert_text(at, "Typed mid-session prose, wrapping as it grows. ");
            }
            3 => {
                // Delete a small forward range.
                history.snapshot(&m, caret, SnapshotSource::Structural);
                let a = random_caret(&m, &mut rng);
                let text = m.block_flat_text(a.block);
                let end = text[a.pos.0..]
                    .char_indices()
                    .map(|(i, _)| a.pos.0 + i)
                    .take(24)
                    .last()
                    .unwrap_or(a.pos.0);
                let b = DocCaret {
                    block: a.block,
                    pos: BytePos(end),
                };
                caret = m.delete_range(a, b);
            }
            4 => {
                history.snapshot(&m, caret, SnapshotSource::Structural);
                let at = random_caret(&m, &mut rng);
                caret = m.split_paragraph(at);
            }
            5 => {
                // Merge a paragraph into its preceding paragraph, if any pair
                // is adjacent.
                let pair = (1..m.block_count()).find(|&i| {
                    m.block(i).as_paragraph().is_some() && m.block(i - 1).as_paragraph().is_some()
                });
                if let Some(i) = pair {
                    history.snapshot(&m, caret, SnapshotSource::Structural);
                    caret = m.merge_with_previous(i);
                }
            }
            6 => {
                history.snapshot(&m, caret, SnapshotSource::Structural);
                let at = random_caret(&m, &mut rng);
                caret = if rng.chance(50) {
                    m.insert_page_break_after(at)
                } else {
                    m.insert_column_break_after(at)
                };
            }
            7 => {
                history.snapshot(&m, caret, SnapshotSource::Structural);
                let at = random_caret(&m, &mut rng);
                caret = if rng.chance(50) {
                    m.insert_rule_after(at)
                } else {
                    let c = m.insert_embed_after(at, Rc::new(step as u32));
                    // Give any freshly-inserted displayless embed a real size.
                    for i in 0..m.block_count() {
                        if let Some(e) = m.block(i).as_embed() {
                            if e.display().is_none() {
                                assert!(m.set_embed_display(
                                    i,
                                    Some(Size {
                                        width: 100.0,
                                        height: 30.0 + rng.below(400) as f32,
                                    }),
                                ));
                            }
                        }
                    }
                    c
                };
            }
            8 => {
                // Remove a random atomic block (rule / embed / table / break).
                let atomics: Vec<usize> = (0..m.block_count())
                    .filter(|&i| m.block(i).is_atomic())
                    .collect();
                if !atomics.is_empty() {
                    history.snapshot(&m, caret, SnapshotSource::Structural);
                    caret = m.remove_atomic(atomics[rng.below(atomics.len())]);
                }
            }
            9 => {
                // Page geometry change (column count / page size churn).
                history.snapshot(&m, caret, SnapshotSource::Structural);
                let s = setups()[rng.below(3)].clone();
                assert!(m.set_page_setup(s.clone()));
            }
            10 => {
                if let Some(c) = history.undo(&mut m, caret) {
                    caret = c;
                }
            }
            _ => {
                if let Some(c) = history.redo(&mut m, caret) {
                    caret = c;
                }
            }
        }

        // The live stack after every op: relayout at the CURRENT geometry's
        // column width, repaginate incrementally, and demand scratch equality
        // + full legality.
        let setup = m.page_setup();
        idx.relayout(&m, &base(), setup.column_width());
        idx.set_block_gap(BLOCK_GAP);
        live.paginate(&idx, setup.clone());

        let mut scratch = DocPageLayout::new();
        idx.set_block_gap(BLOCK_GAP);
        scratch.paginate(&idx, setup.clone());
        assert_pages_eq(&live, &scratch, &format!("step {step} (op {op})"));
        audit(
            &idx,
            &live,
            setup,
            BLOCK_GAP,
            &format!("step {step} (op {op})"),
        );
    }

    assert!(
        live.pages().len() > 1,
        "the session document still spans pages ({} ops: {op_tally:?})",
        total_ops
    );
}
