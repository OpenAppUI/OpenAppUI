//! The document history is the only undo a document has. A paragraph's text
//! records no private undo steps (an earlier revision of these checks ran a
//! twin document that dropped those steps after every operation and proved
//! the document's undo and redo never read them), and a history step shares
//! the text of every paragraph the edit did not touch.
use super::*;
use crate::caret::BytePos;
use crate::rich_doc::{DocBlock, RunFormat};
use crate::rich_style::RichStyle;

struct Session {
    model: RichDocModel,
    history: DocHistory,
    caret: DocCaret,
}

impl Session {
    fn new() -> Self {
        let mut model = RichDocModel::new();
        for text in ["alpha beta gamma", "delta epsilon", "zeta eta theta iota"] {
            model.push_paragraph(text, RichStyle::plain());
        }
        Session {
            model,
            history: DocHistory::new(),
            caret: DocCaret {
                block: 0,
                pos: BytePos(0),
            },
        }
    }

    fn len(&self, block: usize) -> usize {
        match self.model.block(block) {
            DocBlock::Paragraph(p) => p.len().0,
            _ => 0,
        }
    }

    fn at(&self, block: u64, pos: u64) -> DocCaret {
        let block = (block % self.model.block_count() as u64) as usize;
        DocCaret {
            block,
            pos: BytePos((pos % (self.len(block) as u64 + 1)) as usize),
        }
    }

    /// One scripted operation, chosen by `r`. Text is ASCII, so every byte
    /// offset is a valid caret.
    fn step(&mut self, r: [u64; 4]) {
        let a = self.at(r[1], r[2]);
        let b = self.at(r[1] + r[3] % 2, r[3]);
        let (lo, hi) = if (a.block, a.pos.0) <= (b.block, b.pos.0) {
            (a, b)
        } else {
            (b, a)
        };
        let structural = SnapshotSource::Structural;
        match r[0] % 12 {
            0..=2 => {
                self.history.snapshot(&self.model, a, SnapshotSource::Text);
                self.caret = self
                    .model
                    .insert_text(a, ["x", "y", "z"][(r[3] % 3) as usize]);
            }
            3 => {
                self.history.snapshot(&self.model, a, structural);
                self.caret = self.model.insert_text(a, "pasted words ");
            }
            4 => {
                self.history.snapshot(&self.model, a, structural);
                self.caret = self.model.split_paragraph(a);
            }
            5 => {
                self.history.snapshot(&self.model, a, structural);
                self.caret = self.model.delete_backward(a);
            }
            6 => {
                self.history.snapshot(&self.model, lo, structural);
                self.caret = self.model.delete_range(lo, hi);
            }
            7 => {
                self.history.snapshot(&self.model, lo, structural);
                self.model.toggle_run_format(lo, hi, RunFormat::Bold);
                self.caret = hi;
            }
            8..=9 => {
                if let Some(caret) = self.history.undo(&mut self.model, self.caret) {
                    self.caret = caret;
                }
            }
            _ => {
                if let Some(caret) = self.history.redo(&mut self.model, self.caret) {
                    self.caret = caret;
                }
            }
        }
    }

    /// What a user or a saved file could tell apart.
    fn content(&self) -> String {
        let mut out = String::new();
        for block in self.model.blocks() {
            match block {
                DocBlock::Paragraph(p) => {
                    out.push_str(&format!(
                        "{:?} {:?} {:?}\n",
                        p.id(),
                        p.props(),
                        p.text().capture_source()
                    ));
                }
                other => out.push_str(&format!("{:?}\n", other.kind())),
            }
        }
        out
    }

    fn private_steps(&self) -> usize {
        self.model
            .blocks()
            .filter_map(|block| block.as_paragraph())
            .map(|p| p.text().undo_depth() + p.text().redo_depth())
            .sum()
    }
}

fn script(seed: u64, steps: usize) -> Vec<[u64; 4]> {
    let mut state = seed;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        state >> 33
    };
    (0..steps)
        .map(|_| [next(), next(), next(), next()])
        .collect()
}

#[test]
fn a_document_paragraph_records_no_private_undo_steps() {
    for seed in 1..=40 {
        let mut session = Session::new();
        for r in script(seed, 300) {
            session.step(r);
            assert_eq!(session.private_steps(), 0, "seed {seed}");
        }
    }
}

#[test]
fn undo_walks_back_to_the_start_and_redo_returns_to_the_end() {
    for seed in 1..=40 {
        let mut session = Session::new();
        let start = session.content();
        // Edits only, so the whole session stays on the undo stack.
        for r in script(seed, 60) {
            if r[0] % 12 < 8 {
                session.step(r);
            }
        }
        let end = session.content();
        let mut steps = 0;
        while let Some(caret) = session.history.undo(&mut session.model, session.caret) {
            session.caret = caret;
            steps += 1;
        }
        assert_eq!(session.content(), start, "seed {seed}");
        for _ in 0..steps {
            session.caret = session
                .history
                .redo(&mut session.model, session.caret)
                .expect("every undone step redoes");
        }
        assert_eq!(session.content(), end, "seed {seed}");
    }
}

#[test]
fn a_history_step_shares_the_text_of_untouched_paragraphs() {
    let mut model = RichDocModel::new();
    for i in 0..50 {
        model.push_paragraph(&format!("paragraph number {i}"), RichStyle::plain());
    }
    let before = model.clone();
    let at = DocCaret {
        block: 7,
        pos: BytePos(3),
    };
    model.insert_text(at, "edited ");
    let shared = (0..model.block_count())
        .filter(|&i| model.shares_paragraph_text_with(&before, i))
        .count();
    assert_eq!(shared, model.block_count() - 1);
    assert!(!model.shares_paragraph_text_with(&before, 7));
    // The copy still holds the text as it was.
    assert!(!before.full_text().contains("edited"));
    assert!(model.full_text().contains("edited"));
}
