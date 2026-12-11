//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29), public text    ║
//! ║  doors that PANIC on app data.                                           ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap: `RichDocModel::push_paragraph`, `StyledParagraphCell::with_text` and
//! `CellParagraph::with_text` grew an `assert!` that the text carries no engine
//! hard separator (`openapp_text::is_hard_break`: LF, CR, U+2028, U+2029).
//! Before the candidate they accepted any string. An app that pushes user or
//! file text with a stray CR now panics inside the model, deep under its own
//! call — a panic on DATA through a plain public door, not on a programmer
//! error. The `_with_breaks` doors do not help the plain callers.
//!
//! What this pins (the invariant, not a fix shape): the plain doors never
//! unwind on hard-break input, and afterwards no paragraph text contains a
//! hard separator (the text was either split at the separators or refused
//! through a `Result`; both shapes satisfy this file). The cell door keeps
//! the data it accepted — a silent strip is not a fix.
//!
//! Greens when the hard-break doors are hardened (fix plan: "public text
//! doors"). DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_text::{
    is_hard_break, CellParagraph, RichDocModel, RichStyle, StyledParagraphCell, StyledString,
};

/// One sample per engine separator, plus the CRLF pair.
const SEPARATED: [&str; 5] = ["a\nb", "a\rb", "a\r\nb", "a\u{2028}b", "a\u{2029}b"];

fn paragraph_texts(model: &RichDocModel) -> Vec<String> {
    model
        .blocks()
        .filter_map(|block| block.as_paragraph())
        .map(|paragraph| paragraph.text().as_str().to_owned())
        .collect()
}

#[test]
fn push_paragraph_never_panics_on_hard_break_text_and_leaves_no_separator_inside_a_paragraph() {
    for text in SEPARATED {
        let mut model = RichDocModel::new();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _ = model.push_paragraph(text, RichStyle::plain());
        }));
        assert!(
            outcome.is_ok(),
            "push_paragraph({text:?}) must not panic on app data (RED at HEAD: `assert!` on a hard separator)"
        );
        for paragraph in paragraph_texts(&model) {
            assert!(
                !paragraph.contains(is_hard_break),
                "no paragraph may hold an engine hard separator after push_paragraph({text:?}); got {paragraph:?}"
            );
        }
        assert!(
            model.block_count() >= 1,
            "the ≥1-paragraph invariant holds after push_paragraph({text:?})"
        );
    }
}

#[test]
fn styled_paragraph_cell_with_text_never_panics_on_hard_break_text_and_keeps_the_data() {
    for text in SEPARATED {
        let outcome = catch_unwind(|| StyledParagraphCell::with_text(text, RichStyle::plain()));
        let Ok(cell) = outcome else {
            panic!(
                "StyledParagraphCell::with_text({text:?}) must not panic on app data (RED at HEAD)"
            );
        };
        let flat = cell.flat_text();
        assert!(
            flat.contains('a') && flat.contains('b'),
            "the cell keeps the text it accepted; got {flat:?}"
        );
        // Every hard separator in the flat text must be a PARAGRAPH boundary
        // (`resolve_flat` lands the byte after it at the start of a later
        // paragraph), never a byte inside one paragraph's own text.
        let mut paragraphs_seen = 0;
        for (offset, ch) in flat.char_indices() {
            if is_hard_break(ch) {
                let (paragraph, pos) = cell.resolve_flat(offset + ch.len_utf8());
                assert!(
                    paragraph > paragraphs_seen && pos.0 == 0,
                    "the separator at {offset} in {flat:?} must be a paragraph boundary, resolved to paragraph {paragraph} byte {}",
                    pos.0
                );
                paragraphs_seen = paragraph;
            }
        }
    }
}

#[test]
fn cell_paragraph_with_text_never_panics_on_hard_break_text() {
    for text in SEPARATED {
        let outcome = catch_unwind(|| {
            let _ = CellParagraph::default()
                .with_text(StyledString::with_text(text, RichStyle::plain()));
        });
        assert!(
            outcome.is_ok(),
            "CellParagraph::with_text({text:?}) must not panic on app data (RED at HEAD: `assert!` on a hard separator)"
        );
    }
}
