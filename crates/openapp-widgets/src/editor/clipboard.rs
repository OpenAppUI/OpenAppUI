//! One clipboard carrier, grid paste policy and quoted TSV grammar.
use openapp_model::{CellAddr, CellContent, CellValue};

/// Result of a paste. Accepted writes share one transaction; inspect
/// [`Self::Partial`] to report refused destinations without discarding accepted cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteOutcome {
    /// Every materialized cell was accepted.
    Applied {
        /// Number of cells written.
        cells: usize,
    },
    /// No cell was written.
    Rejected(CellPasteRefused),
    /// Accepted cells were written and refused cells retain their old values.
    Partial {
        /// Number of written cells.
        applied: usize,
        /// Refused cells, in source row order.
        rejected: Vec<RejectedCell>,
    },
}
/// Reason that a paste applied no cells. Malformed input and bounded clipboard
/// failures reject the complete operation; [`Self::Cells`] retains per-cell policy reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellPasteRefused {
    /// The clipboard contains no text payload.
    NoText,
    /// The platform rejected a payload exceeding its bounded read policy.
    ClipboardLimit(openapp_platform::ClipboardPasteRefused),
    /// Quoted TSV is incomplete or malformed; no partial parse is written.
    InvalidTsv(String),
    /// Every candidate cell was refused by policy or address bounds.
    Cells(Vec<RejectedCell>),
}
impl std::fmt::Display for CellPasteRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoText => f.write_str("the clipboard holds no text"),
            Self::ClipboardLimit(refused) => write!(f, "paste refused: {refused}"),
            Self::InvalidTsv(reason) => write!(f, "the pasted TSV is malformed: {reason}"),
            Self::Cells(cells) => write!(f, "every pasted cell was refused ({})", cells.len()),
        }
    }
}
impl std::error::Error for CellPasteRefused {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ClipboardLimit(refused) => Some(refused),
            _ => None,
        }
    }
}
/// A destination that retained its previous content during a paste. The address
/// identifies the cell and the reason is suitable for application feedback.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RejectedCell {
    /// Destination address.
    pub cell: CellAddr,
    /// Application policy or destination-bound reason.
    pub reason: String,
}
impl RejectedCell {
    /// The destination `cell` that kept its content, and why.
    pub fn new(cell: CellAddr, reason: impl Into<String>) -> Self {
        Self {
            cell,
            reason: reason.into(),
        }
    }
}
/// Decision for one destination before its paste write. Accept literal text, reject
/// while retaining existing content, or replace it with typed [`CellContent`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PasteDecision {
    /// Store the source text literally.
    Accept,
    /// Preserve the existing cell and report this reason.
    Reject(String),
    /// Store typed content supplied by the policy.
    Replace(CellContent),
}
mod sealed {
    pub trait Sealed {}
    impl<F: Fn(super::CellAddr, &str) -> super::PasteDecision> Sealed for F {}
}
/// The sealed cell-decision door. Supply a closure taking an address and source
/// text, returning Accept, Reject or Replace; the framework performs all writes.
pub trait PastePolicy: sealed::Sealed {
    /// Decide this cell inside the paste transaction, before its write.
    fn accept(&self, cell: CellAddr, value: &str) -> PasteDecision;
}
impl<F: Fn(CellAddr, &str) -> PasteDecision> PastePolicy for F {
    fn accept(&self, cell: CellAddr, value: &str) -> PasteDecision {
        self(cell, value)
    }
}
pub(crate) fn accept_paste(_: CellAddr, _: &str) -> PasteDecision {
    PasteDecision::Accept
}

/// RFC 4180's quoting rules, with TAB as the field delimiter. CR/LF and quotes
/// are payload inside a quoted field; a literal quote is doubled.
pub(crate) fn quote_tsv_field(value: &str) -> String {
    if value.contains(['\t', '\n', '\r', '"']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}
#[derive(Clone, Copy)]
enum FieldState {
    Plain,
    Quoted,
    Closed,
}
pub(crate) fn parse_tsv(text: &str) -> Result<Vec<Vec<String>>, &'static str> {
    let mut input = text.chars().peekable();
    // The raw text of the current quoted field, for a field that turns out to
    // break the quoting rules (`"Hi" she said`).
    let mut raw = String::new();
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut state = FieldState::Plain;
    while let Some(ch) = input.next() {
        match state {
            FieldState::Quoted => {
                raw.push(ch);
                if ch == '"' {
                    if input.peek() == Some(&'"') {
                        input.next();
                        raw.push('"');
                        field.push('"');
                    } else {
                        state = FieldState::Closed;
                    }
                } else {
                    field.push(ch);
                }
            }
            FieldState::Plain | FieldState::Closed => match ch {
                '\t' => {
                    row.push(std::mem::take(&mut field));
                    state = FieldState::Plain;
                }
                '\n' | '\r' => {
                    if ch == '\r' && input.peek() == Some(&'\n') {
                        input.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    state = FieldState::Plain;
                }
                '"' if matches!(state, FieldState::Plain) && field.is_empty() => {
                    state = FieldState::Quoted;
                    raw.clear();
                    raw.push(ch);
                }
                // Text after a closing quote: the field was never a quoted one,
                // so its own characters are the content.
                _ if matches!(state, FieldState::Closed) => {
                    field = std::mem::take(&mut raw);
                    field.push(ch);
                    state = FieldState::Plain;
                }
                _ => field.push(ch),
            },
        }
    }
    if matches!(state, FieldState::Quoted) {
        return Err("unterminated TSV field");
    }
    // One final line break terminates the last row (Excel, Sheets and Numbers
    // write it), so it adds no empty row. The sheet's own writer doubles the
    // break after a block whose last row is empty.
    if rows.is_empty() || !row.is_empty() || !field.is_empty() || !text.ends_with(['\n', '\r']) {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

pub(crate) fn paste_grid(
    writer: &dyn openapp_grid::__private::CellWriter,
    anchor: CellAddr,
    text: &str,
    policy: &dyn PastePolicy,
) -> PasteOutcome {
    let rows = match parse_tsv(text) {
        Ok(rows) => rows,
        Err(reason) => return PasteOutcome::Rejected(CellPasteRefused::InvalidTsv(reason.into())),
    };
    let mut applied = 0usize;
    let mut rejected = Vec::new();
    writer.transaction(&mut || {
        for (dr, row) in rows.iter().enumerate() {
            for (dc, value) in row.iter().enumerate() {
                let destination = u32::try_from(dr)
                    .ok()
                    .and_then(|dr| anchor.row.checked_add(dr))
                    .zip(
                        u32::try_from(dc)
                            .ok()
                            .and_then(|dc| anchor.col.checked_add(dc)),
                    );
                let Some((row, col)) = destination else {
                    rejected.push(RejectedCell {
                        cell: CellAddr::new(
                            anchor
                                .row
                                .saturating_add(u32::try_from(dr).unwrap_or(u32::MAX)),
                            anchor
                                .col
                                .saturating_add(u32::try_from(dc).unwrap_or(u32::MAX)),
                        ),
                        reason: "destination exceeds the sheet address space".into(),
                    });
                    continue;
                };
                let cell = CellAddr::new(row, col);
                let content = match policy.accept(cell, value) {
                    PasteDecision::Accept => CellContent::Value(CellValue::Text(value.clone())),
                    PasteDecision::Replace(content) => content,
                    PasteDecision::Reject(reason) => {
                        rejected.push(RejectedCell { cell, reason });
                        continue;
                    }
                };
                writer.set_cell(cell, content);
                applied += 1;
            }
        }
    });
    if rejected.is_empty() {
        PasteOutcome::Applied { cells: applied }
    } else if applied == 0 {
        PasteOutcome::Rejected(CellPasteRefused::Cells(rejected))
    } else {
        PasteOutcome::Partial { applied, rejected }
    }
}

use std::cell::RefCell;
#[cfg(test)]
use std::{any::Any, rc::Rc};

use openapp_platform::{Clipboard, PlatformError};
use openapp_text::{DocClipSlice, TextTransfer};

struct DocumentCarrier {
    transfer: TextTransfer,
    slice: DocClipSlice,
}

thread_local! {
    static DOCUMENT_CARRIER: RefCell<Option<DocumentCarrier>> = const { RefCell::new(None) };
}

/// A document import retains rich object identity when a matching carrier exists.
#[derive(Debug)]
pub(crate) enum PasteContent {
    Rich(Box<DocClipSlice>),
    Plain(String),
}

/// Plain editors deliberately ignore HTML; newline and field-limit policy stay
/// with the editor. Empty text remains distinguishable from unavailable text.
pub(crate) fn read_plain() -> Option<String> {
    read_plain_from(&SystemClipboard)
}

/// Cheap advertised-format availability; does not decode clipboard contents.
pub(crate) fn has_styled() -> bool {
    Clipboard::has_text_or_html()
}

/// Styled editors use TextTransfer's HTML import and plain fallback codecs.
/// Read both platform formats once so every command path negotiates identically.
pub(crate) fn read_styled() -> Option<TextTransfer> {
    read_transfer(&SystemClipboard)
}

/// Document editors prefer the exact in-process carrier, then HTML, then
/// normalized plain text. Both system formats must match before trusting objects.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn read_document() -> Option<PasteContent> {
    DOCUMENT_CARRIER.with(|carrier| read_document_from(&SystemClipboard, carrier))
}

// Publish a plain or styled transfer. A successful non-document write retires
// any prior document identity carrier. Transport errors remain visible to the
// caller; this helper never mutates editor contents or decides cut behavior.

// Export a document using the existing codec and preserve its slice only after
// the platform accepts the transfer. A failed write cannot publish new objects.

// An internal transport seam lets failure and format negotiation be exercised
// without replacing the process clipboard or adding public callback APIs.
trait Transport {
    fn text(&self) -> Option<String>;
    fn html(&self) -> Option<String>;
    fn write(&self, transfer: &TextTransfer) -> Result<(), PlatformError>;
}

struct SystemClipboard;
impl Transport for SystemClipboard {
    fn text(&self) -> Option<String> {
        Clipboard::get_text()
    }
    fn html(&self) -> Option<String> {
        Clipboard::get_html()
    }
    fn write(&self, transfer: &TextTransfer) -> Result<(), PlatformError> {
        Clipboard::write_transfer(&transfer.plain, transfer.html.as_deref())
    }
}

fn read_plain_from(transport: &impl Transport) -> Option<String> {
    transport.text()
}

fn read_transfer(transport: &impl Transport) -> Option<TextTransfer> {
    let html = transport.html();
    let plain = transport.text();
    if plain.is_none() && html.is_none() {
        return None;
    }
    Some(TextTransfer::plain(plain.unwrap_or_default()).with_html(html))
}

fn write_to(
    transport: &impl Transport,
    carrier: &RefCell<Option<DocumentCarrier>>,
    transfer: &TextTransfer,
    slice: Option<DocClipSlice>,
) -> Result<(), PlatformError> {
    transport.write(transfer)?;
    *carrier.borrow_mut() = slice.map(|slice| DocumentCarrier {
        transfer: transfer.clone(),
        slice,
    });
    Ok(())
}

fn read_document_from(
    transport: &impl Transport,
    carrier: &RefCell<Option<DocumentCarrier>>,
) -> Option<PasteContent> {
    let transfer = read_transfer(transport)?;
    if transfer.plain.is_empty() && transfer.html.is_none() {
        return None;
    }
    let rich = carrier.borrow().as_ref().and_then(|carrier| {
        (carrier.transfer == transfer
            && (carrier.slice.has_objects()
                || carrier.slice.has_styling()
                || carrier.slice.has_breaks()
                || carrier.slice.has_sections()
                || carrier.slice.has_atomic_blocks()))
        .then(|| carrier.slice.clone())
    });
    if let Some(slice) = rich {
        return Some(PasteContent::Rich(Box::new(slice)));
    }
    if transfer.html.is_some() {
        let slice = TextTransfer::plain(String::new())
            .with_html(transfer.html.clone())
            .to_doc_slice();
        if !slice.text().is_empty() {
            return Some(PasteContent::Rich(Box::new(slice)));
        }
    }
    (!transfer.plain.is_empty()).then(|| {
        PasteContent::Plain(openapp_text::transfer::normalize_line_endings(
            &transfer.plain,
        ))
    })
}

use super::{caret_edit, ModelEditor};
use caret_edit::grapheme_count;
use openapp_text::{BytePos, Caret, CaretPos, StyledTextModel, TextModel};

pub(crate) fn plain_selection<M: TextModel>(model: &M, caret: &Caret) -> Option<TextTransfer> {
    caret_edit::selected_text(model, caret).map(|text| TextTransfer::plain(&text))
}
pub(crate) fn styled_selection<M: StyledTextModel>(
    model: &M,
    caret: &Caret,
) -> Option<TextTransfer> {
    caret
        .selection()
        .filter(|r| r.start != r.end)
        .map(|r| TextTransfer::from_styled_selection(model, r))
}
pub(crate) fn replace_styled<M: StyledTextModel + 'static>(
    model: &mut openapp_text::SharedTextEdit<'_, M>,
    transfer: &TextTransfer,
    range: std::ops::Range<BytePos>,
    before: CaretPos,
    single_line: bool,
    bytes: usize,
) -> Option<BytePos> {
    let html = transfer.html.as_ref().map(|html| {
        TextTransfer::plain(String::new())
            .with_html(Some(html.clone()))
            .to_styled_string()
    });
    if html
        .as_ref()
        .is_some_and(|import| !import.as_str().is_empty())
    {
        return transfer
            .replace_styled(model, range, before, single_line, bytes)
            .ok();
    }
    // Plain text looks as if it was typed; HTML carries explicit runs.
    let normalized = if single_line {
        transfer
            .plain
            .as_str()
            .replace(openapp_text::is_hard_break, "")
    } else {
        openapp_text::transfer::normalize_line_endings(&transfer.plain)
    };
    let text = &normalized[..bytes.min(normalized.len())];
    let mode = if range.start == range.end && range.start.0 > 0 {
        openapp_text::BoundaryInsertionStyle::Active
    } else {
        openapp_text::BoundaryInsertionStyle::RightRun
    };
    let style = model.boundary_insertion_style(range.start, mode);
    let opened = model.try_begin_transaction();
    let start = range.start;
    let result = model.replace_recording_caret(range, text, before).ok();
    if let Some(end) = result {
        model.set_style(start..end, style);
    }
    if opened {
        model.try_commit_transaction();
    }
    result
}
fn selected_transfer<M: TextModel + 'static>(editor: &ModelEditor<M>) -> Option<TextTransfer> {
    if editor.password || !editor.gate.permits_input() {
        return None;
    }
    let caret = editor.caret.peek();
    let transfer = (editor.extraction)(&*editor.model.borrow_untracked(), caret.as_ref()?)?;
    (!transfer.plain.is_empty()).then_some(transfer)
}
pub(crate) enum ClipboardCommand {
    Copy,
    Cut,
    Paste,
}
pub(crate) fn command(
    view: Option<std::rc::Rc<dyn super::caret::EditDocument>>,
    fallback: &dyn ClipboardDocument,
    operation: ClipboardCommand,
) -> bool {
    if let Some(view) = view {
        match operation {
            ClipboardCommand::Copy => copy(view.as_ref()),
            ClipboardCommand::Cut => cut(view.as_ref()),
            ClipboardCommand::Paste => paste(view.as_ref()),
        }
    } else {
        // Explicit unmounted/no-caret fixtures retain the model-end fallback.
        match operation {
            ClipboardCommand::Copy => copy(fallback),
            ClipboardCommand::Cut => cut(fallback),
            ClipboardCommand::Paste => paste(fallback),
        }
    }
}
impl ClipboardDocument for dyn super::caret::EditDocument {
    fn clipboard_mode(&self) -> ClipboardMode {
        self.clipboard().clipboard_mode()
    }
    fn clipboard_can_copy(&self) -> bool {
        self.clipboard().clipboard_can_copy()
    }
    fn clipboard_can_edit(&self) -> bool {
        self.clipboard().clipboard_can_edit()
    }
    fn clipboard_selection(&self) -> Option<CopyContent> {
        self.clipboard().clipboard_selection()
    }
    fn clipboard_delete(&self) -> bool {
        self.clipboard().clipboard_delete()
    }
    fn clipboard_apply(&self, content: ClipboardInput) -> bool {
        self.paste_apply(content)
    }
}

/// The edit face of EditDocument. Backends only extract a native range or
/// apply it through their existing undo/publication owner; transport is shared.
pub(crate) trait ClipboardDocument {
    fn clipboard_mode(&self) -> ClipboardMode;
    fn clipboard_can_copy(&self) -> bool;
    fn clipboard_can_edit(&self) -> bool;
    fn clipboard_selection(&self) -> Option<CopyContent>;
    fn clipboard_delete(&self) -> bool;
    fn clipboard_apply(&self, content: ClipboardInput) -> bool;
}
pub(crate) enum ClipboardMode {
    Plain,
    Styled,
    Document,
}
pub(crate) struct CopyContent {
    pub(crate) transfer: TextTransfer,
    pub(crate) document: Option<DocClipSlice>,
}
pub(crate) enum ClipboardInput {
    Plain(String),
    Styled(TextTransfer),
    Document(PasteContent),
}
pub(crate) fn plain_input(content: ClipboardInput) -> Option<String> {
    let ClipboardInput::Plain(text) = content else {
        return None;
    };
    let text = openapp_text::transfer::normalize_line_endings(&text);
    (!text.is_empty()).then_some(text)
}
fn resolve_paste_content(mode: ClipboardMode) -> Option<ClipboardInput> {
    match mode {
        ClipboardMode::Plain => read_plain()
            .filter(|s| !s.is_empty())
            .map(ClipboardInput::Plain),
        ClipboardMode::Styled => read_styled().map(ClipboardInput::Styled),
        ClipboardMode::Document => read_document().map(ClipboardInput::Document),
    }
}
#[cfg_attr(debug_assertions, inline(never))]
fn write_content(content: CopyContent) -> Result<(), PlatformError> {
    DOCUMENT_CARRIER.with(|carrier| {
        write_to(
            &SystemClipboard,
            carrier,
            &content.transfer,
            content.document,
        )
    })
}
pub(crate) fn copy(document: &(impl ClipboardDocument + ?Sized)) -> bool {
    if !document.clipboard_can_copy() {
        return false;
    }
    document
        .clipboard_selection()
        .is_some_and(|content| write_content(content).is_ok())
}
pub(crate) fn cut(document: &(impl ClipboardDocument + ?Sized)) -> bool {
    if !document.clipboard_can_edit() || !copy(document) {
        return false;
    }
    document.clipboard_delete()
}
pub(crate) fn paste(document: &(impl ClipboardDocument + ?Sized)) -> bool {
    if !document.clipboard_can_edit() {
        return false;
    }
    resolve_paste_content(document.clipboard_mode())
        .is_some_and(|content| document.clipboard_apply(content))
}
impl<M: TextModel + 'static> ClipboardDocument for ModelEditor<M> {
    fn clipboard_mode(&self) -> ClipboardMode {
        if self.styled_paste.is_some() {
            ClipboardMode::Styled
        } else {
            ClipboardMode::Plain
        }
    }
    fn clipboard_can_copy(&self) -> bool {
        !self.password && self.gate.permits_input()
    }
    fn clipboard_can_edit(&self) -> bool {
        self.gate.permits_edit()
    }
    fn clipboard_selection(&self) -> Option<CopyContent> {
        selected_transfer(self).map(|transfer| CopyContent {
            transfer,
            document: None,
        })
    }
    fn clipboard_delete(&self) -> bool {
        let slot = self.caret.peek();
        let changed = slot
            .as_ref()
            .is_some_and(|caret| caret_edit::delete_selection(&self.target(caret)));
        if changed {
            self.publish();
        }
        changed
    }
    fn clipboard_apply(&self, content: ClipboardInput) -> bool {
        let transfer = match content {
            ClipboardInput::Plain(text) => TextTransfer::plain(&text),
            ClipboardInput::Styled(transfer) => transfer,
            ClipboardInput::Document(_) => return false,
        };
        model_paste(self, transfer)
    }
}
fn model_paste<M: TextModel + 'static>(editor: &ModelEditor<M>, transfer: TextTransfer) -> bool {
    // Import and normalize before deleting a selection. Empty/unavailable paste
    // leaves the selected document intact.
    let normalized = if editor.styled_paste.is_some() {
        transfer.to_styled_string().as_str().to_owned()
    } else {
        openapp_text::transfer::normalize_line_endings(&transfer.plain)
    };
    let normalized = if editor.single_line {
        normalized.as_str().replace(openapp_text::is_hard_break, "")
    } else {
        normalized
    };
    if normalized.is_empty() {
        return false;
    }
    if super::admission::selected(
        &editor.gate,
        &editor.model,
        &editor.caret,
        &normalized,
        editor.single_line,
    )
    .is_err()
    {
        return false;
    }
    let composition = editor.model.borrow_untracked().composition_range();
    if let Some(range) = composition {
        let pos = {
            let mut model = editor.model.borrow_mut();
            model.abort_composition();
            model.byte_to_caret_pos(BytePos(range.start))
        };
        if let Some(caret) = editor.caret.peek().as_ref() {
            caret.set_position(pos);
        }
    }
    let slot = editor.caret.peek();
    let mut model = editor.model.borrow_mut();
    let before = slot.as_ref().map_or_else(
        || model.byte_to_caret_pos(model.len()),
        |c| c.peek_position(),
    );
    let at = model.caret_pos_to_byte(before);
    let range = slot
        .as_ref()
        .and_then(|c| c.selection())
        .map(|r| {
            model.caret_pos_to_byte(CaretPos(r.start))..model.caret_pos_to_byte(CaretPos(r.end))
        })
        .unwrap_or(at..at);
    let capped = super::user_replacement(
        grapheme_count(&model.text_slice(BytePos(0)..model.len())),
        grapheme_count(&model.text_slice(range.clone())),
        &normalized,
        editor.single_line,
        editor.max_length,
    );
    if capped.is_empty() {
        return false;
    }
    let end = if let Some(replace) = editor.styled_paste {
        replace(
            &mut model,
            &transfer,
            range,
            before,
            editor.single_line,
            capped.len(),
        )
    } else {
        model.replace_recording_caret(range, &capped, before).ok()
    };
    let position = end.map(|end| model.byte_to_caret_pos(end));
    drop(model);
    if let (Some(caret), Some(position)) = (slot.as_ref(), position) {
        caret.set_position(position);
    }
    if end.is_some() {
        editor.publish();
    }
    end.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };
    #[derive(Default)]
    struct HistoryWriter {
        values: RefCell<HashMap<CellAddr, CellContent>>,
        history: RefCell<Vec<HashMap<CellAddr, CellContent>>>,
        inside: Cell<bool>,
    }
    impl openapp_grid::__private::CellWriter for HistoryWriter {
        fn transaction(&self, write: &mut dyn FnMut()) {
            assert!(!self.inside.replace(true));
            self.history.borrow_mut().push(self.values.borrow().clone());
            write();
            self.inside.set(false);
        }
        fn set_cell(&self, cell: CellAddr, content: CellContent) {
            if !self.inside.get() {
                self.history.borrow_mut().push(self.values.borrow().clone());
            }
            self.values.borrow_mut().insert(cell, content);
        }
    }
    #[test]
    fn grid_paste_is_one_real_undo_snapshot_for_a_history_writer() {
        let writer = HistoryWriter::default();
        assert_eq!(
            paste_grid(&writer, CellAddr::new(0, 0), "a\tb\nc\td", &accept_paste),
            PasteOutcome::Applied { cells: 4 }
        );
        assert_eq!(writer.values.borrow().len(), 4);
        assert_eq!(
            writer.history.borrow().len(),
            1,
            "one model history entry for four writes"
        );
        let before = writer.history.borrow_mut().pop().unwrap();
        *writer.values.borrow_mut() = before;
        assert!(
            writer.values.borrow().is_empty(),
            "one undo restores all four cells"
        );
    }
    #[test]
    fn tsv_preserves_quoted_crlf_unicode_and_doubled_quotes() {
        let seed = ["a\r\nb", "字😀", "\"quoted\"", ""];
        let wire = seed.map(quote_tsv_field).join("\t");
        assert_eq!(
            parse_tsv(&wire).unwrap(),
            vec![seed.map(str::to_owned).to_vec()]
        );
        assert_eq!(
            parse_tsv("a\tb\r\nc\td").unwrap(),
            vec![vec!["a", "b"], vec!["c", "d"]]
        );
    }
}
#[cfg(test)]
#[path = "../clipboard_transfer/tests.rs"]
mod transport_tests;
