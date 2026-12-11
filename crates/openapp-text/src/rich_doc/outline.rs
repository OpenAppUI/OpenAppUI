//! Semantic paragraph headings and an owned native outline snapshot.
use super::*;

/// Semantic heading depth. Visual font size remains a separate property.
/// It labels outline and accessibility structure while ordinary paragraph and run properties
/// continue to determine the rendered appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HeadingLevel {
    /// Top-level heading.
    H1 = 1,
    /// Second-level heading.
    H2 = 2,
    /// Third-level heading.
    H3 = 3,
    /// Fourth-level heading.
    H4 = 4,
    /// Fifth-level heading.
    H5 = 5,
    /// Sixth-level heading.
    H6 = 6,
}
impl HeadingLevel {
    /// The semantic depth, always one through six.
    pub fn level(self) -> u8 {
        self as u8
    }
}

/// One heading paragraph at its exact native story address.
/// Its address and title describe one model revision; callers should re-query after edits instead
/// of treating the byte offset as a persistent anchor.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocOutlineEntry {
    /// Body BlockId or stable cell identity with its paragraph-start flat byte.
    pub address: DocAddress,
    /// Semantic depth; it does not infer typography.
    pub level: HeadingLevel,
    /// Native paragraph text, including existing inline-object placeholders.
    /// The model cannot invent descriptions for opaque application payloads.
    pub title: String,
}

/// An owned heading query at one model revision. Re-query after edits; cell
/// flat offsets describe this revision, not persistent anchors or new IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocOutline {
    /// Authoritative model revision at capture.
    pub revision: u64,
    /// Body block order, visiting each table's rows/columns/paragraphs in order.
    pub entries: Vec<DocOutlineEntry>,
}

pub(super) fn build(model: &RichDocModel) -> DocOutline {
    let mut entries = Vec::new();
    for block in model.blocks() {
        if let Some(paragraph) = block.as_paragraph() {
            if let Some(level) = paragraph.effective_props().heading {
                entries.push(DocOutlineEntry {
                    address: DocAddress::Document {
                        block: block.id(),
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    },
                    level,
                    title: paragraph.text().as_str().to_owned(),
                });
            }
        } else if let Some(table) = block.as_table() {
            for row in 0..table.rows() {
                for col in 0..table.cols() {
                    let cell = table.cell_or_default(row, col);
                    let mut byte = 0;
                    for paragraph in &cell.paras {
                        if let Some(level) = paragraph.effective_props().heading {
                            entries.push(DocOutlineEntry {
                                address: DocAddress::Cell {
                                    table: block.id(),
                                    row: table.row_id(row).expect("native row identity"),
                                    col: table.col_id(col).expect("native column identity"),
                                    pos: BytePos(byte),
                                    affinity: Affinity::Downstream,
                                },
                                level,
                                title: paragraph.text.as_str().to_owned(),
                            });
                        }
                        byte += paragraph.text.as_str().len() + 1;
                    }
                }
            }
        }
    }
    DocOutline {
        revision: model.version(),
        entries,
    }
}
