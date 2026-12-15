//! Shared plain-text and HTML clipboard codec for the text model tiers.
//!
//! Plain models carry text only; styled models additionally export the
//! normalizer's portable run-style vocabulary. A `<pre>` envelope preserves
//! text whitespace. Colors export RGB (without alpha); font-family tokens with
//! CSS delimiters are omitted. Inline document objects export descriptions;
//! payload identity and document-only breaks belong to the in-process carrier.
//! Platform transport remains in `openapp-platform` to keep this engine free
//! of platform dependencies.

use crate::normalize_html::normalize_html;
use crate::rich_doc::DocClipSlice;
use crate::rich_style::RichStyle;
use crate::styled_model::StyledTextModel;
use crate::styled_string::{StyledString, OBJECT_REPLACEMENT};
use crate::{BytePos, TextModel};
use std::any::Any;
use std::rc::Rc;

// One ordered label preparation for direct plain, direct HTML and combined
// transfer. Captured physical field labels override immutable table '?' defaults;
// ordinary object captions are observed once, in their original source order.
pub(crate) fn doc_slice_object_labels(
    slice: &DocClipSlice,
    fields: &[(usize, String)],
    mut describe: impl FnMut(&Rc<dyn Any>) -> String,
) -> Vec<(usize, String)> {
    let defaults = slice.unavailable_table_field_labels();
    let mut supplied = fields.iter().peekable();
    let mut field_labels = Vec::with_capacity(fields.len() + defaults.len());
    for default in defaults {
        while supplied.peek().is_some_and(|(byte, _)| *byte < default.0) {
            if let Some(field) = supplied.next() {
                field_labels.push(field.clone());
            }
        }
        if supplied.peek().is_some_and(|(byte, _)| *byte == default.0) {
            if let Some(field) = supplied.next() {
                field_labels.push(field.clone());
            }
        } else {
            field_labels.push(default);
        }
    }
    field_labels.extend(supplied.cloned());
    // Both sources are already byte-ascending. Merge once; an ordinary
    // object-only copy keeps its existing linear traversal/callback order.
    let mut labels = Vec::with_capacity(field_labels.len() + slice.object_count());
    let mut fields = field_labels.iter().peekable();
    for (byte, payload) in slice.objects_with_positions() {
        while fields.peek().is_some_and(|(field, _)| *field < byte) {
            if let Some(field) = fields.next() {
                labels.push(field.clone());
            }
        }
        if fields.peek().is_some_and(|(field, _)| *field == byte) {
            if let Some(field) = fields.next() {
                labels.push(field.clone());
            }
            continue;
        }
        let label = if payload.is::<crate::rich_doc::NativeFieldSource>() {
            crate::DocFieldValue::ContextUnavailable.label()
        } else {
            describe(payload)
        };
        labels.push((byte, label));
    }
    labels.extend(fields.cloned());
    labels
}

/// One clipboard-transfer payload for any text model: `plain` text ALWAYS,
/// plus an optional `text/html` serialization for styled / rich models.
///
/// The plain half is what an external plain-text consumer pastes; the html
/// half (when present) is what a style-aware consumer — including this
/// framework's own rich tiers on an in-app copy/paste — recovers styled runs
/// from via [`normalize_html`]. A plain model (`String` / `GapBuffer`) has no
/// styling to serialize, so its transfer carries `html: None`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextTransfer {
    /// The plain-text payload — always present (an empty selection yields an
    /// empty string, which callers treat as "nothing to copy").
    pub plain: String,
    /// The `text/html` payload, present iff the source model carried styling
    /// worth serializing (styled / rich tiers). `None` for a plain model.
    pub html: Option<String>,
}

/// Canonical clipboard line endings: CRLF and isolated CR become LF.
pub fn normalize_line_endings(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl TextTransfer {
    /// This value with [`Self::html`] set to `html`.
    #[must_use]
    pub fn with_html(mut self, html: Option<String>) -> Self {
        self.html = html;
        self
    }
}

impl TextTransfer {
    /// Plain-only transfer — the `String` / `GapBuffer` tier. No styling to
    /// serialize, so `html` is `None`.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            plain: normalize_line_endings(&text.into()),
            html: None,
        }
    }

    /// Styled transfer over a whole [`StyledString`] — `plain` is the model
    /// text, `html` is [`styled_string_to_html`]. The inverse of a
    /// [`normalize_html`] import.
    pub fn from_styled_string(s: &StyledString) -> Self {
        Self {
            plain: s.as_str().to_owned(),
            html: Some(styled_string_to_html(s)),
        }
    }

    /// Rich-document transfer over a captured [`DocClipSlice`] — `plain` is the
    /// slice's plain-text form (inline objects rendered via `describe`, the
    /// SAME accessible-description hook the system-clipboard plain text uses),
    /// `html` is [`doc_clip_slice_to_html`] over the same `describe`.
    ///
    /// This is the leg that closes the `RichDocArea` gap: the doc tier now
    /// EMITS `text/html` (styling recoverable on paste) instead of degrading
    /// every copy to plain text.
    pub fn from_doc_slice(
        slice: &DocClipSlice,
        describe: impl FnMut(&Rc<dyn Any>) -> String,
    ) -> Self {
        Self::from_doc_slice_labels(slice, &[], describe)
    }
    // The existing codec consumes one immutable label projection for BOTH
    // channels. Fields are resolved by exact original source before this call;
    // only ordinary opaque captions invoke the application callback, once.
    pub(crate) fn from_doc_slice_labels(
        slice: &DocClipSlice,
        fields: &[(usize, String)],
        describe: impl FnMut(&Rc<dyn Any>) -> String,
    ) -> Self {
        let labels = doc_slice_object_labels(slice, fields, describe);
        Self {
            plain: slice.to_plain_text_labels(&labels),
            html: Some(doc_clip_slice_to_html_labels(slice, &labels)),
        }
    }

    /// Styled transfer over a BYTE RANGE of any [`StyledTextModel`] whose style
    /// is [`RichStyle`] (custom style types fall back to plain text): `plain` is the range's text,
    /// `html` is the per-run `emit_styled_span` serialization over
    /// [`StyledTextModel::runs_in`]. The widget hands its model + the selection
    /// byte range; it never builds the html itself.
    pub fn from_styled_slice<M>(model: &M, range: core::ops::Range<BytePos>) -> Self
    where
        M: StyledTextModel + ?Sized,
    {
        let plain = model.text_slice(range.clone()).into_owned();
        let mut html = String::from("<pre>");
        let mut runs: Vec<_> = model.runs_in(range.clone()).collect();
        runs.sort_by_key(|(r, _)| r.start);
        for (run, style) in runs {
            let seg = model.text_slice(run.start.max(range.start)..run.end.min(range.end));
            let Some(style) = (style as &dyn Any).downcast_ref::<RichStyle>() else {
                return Self::plain(plain);
            };
            emit_styled_span(&mut html, &seg, style);
        }
        html.push_str("</pre>");
        Self {
            plain,
            html: Some(html),
        }
    }

    /// Capture a caret selection, converting character positions to model bytes.
    pub fn from_styled_selection<M: StyledTextModel>(
        model: &M,
        selection: core::ops::Range<usize>,
    ) -> Self {
        let start = model.caret_pos_to_byte(crate::CaretPos(selection.start));
        let end = model.caret_pos_to_byte(crate::CaretPos(selection.end));
        Self::from_styled_slice(model, start..end)
    }

    /// Import external content into a document slice, retaining paragraph and run styles.
    pub fn to_doc_slice(&self) -> DocClipSlice {
        use crate::rich_doc::{DocCaret, RichDocModel};
        let styled = self.to_styled_string();
        let mut doc = RichDocModel::new();
        doc.push_paragraph("", RichStyle::plain());
        let start = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mut at = start;
        for (range, style) in styled.runs_in(BytePos(0)..TextModel::len(&styled)) {
            let text = styled.text_slice(range);
            for (i, part) in text.split('\n').enumerate() {
                if i > 0 {
                    at = doc.split_paragraph(at);
                }
                at = doc.insert_styled_text(at, part, style);
            }
        }
        doc.slice_in_range(start, at)
    }

    /// Replace a selection with imported styled content as one undo transaction.
    /// `max_bytes` is a UTF-8 boundary in the normalized (optionally single-line)
    /// text, chosen by the consumer's grapheme budget.
    pub fn replace_styled<M: StyledTextModel>(
        &self,
        model: &mut M,
        range: core::ops::Range<BytePos>,
        caret_before: crate::CaretPos,
        single_line: bool,
        max_bytes: usize,
    ) -> Result<BytePos, crate::TextError> {
        let source = self.to_styled_string();
        let mut prepared = StyledString::new();
        for (range, style) in source.runs_in(BytePos(0)..TextModel::len(&source)) {
            let text = source.text_slice(range);
            let text = if single_line {
                text.replace(crate::is_hard_break, "")
            } else {
                text.into_owned()
            };
            let end = TextModel::len(&prepared);
            prepared.replace_styled(end..end, &text, style.clone());
        }
        let mut len = max_bytes.min(prepared.as_str().len());
        len = crate::grapheme::floor_char_boundary(prepared.as_str(), len);
        let opened = model.try_begin_transaction();
        let result =
            model.replace_recording_caret(range.clone(), &prepared.as_str()[..len], caret_before);
        if result.is_ok() {
            for (run, style) in prepared.runs_in(BytePos(0)..BytePos(len)) {
                if let Some(style) = (style as &dyn Any).downcast_ref::<M::Style>() {
                    model.set_style(
                        BytePos(range.start.0 + run.start.0)..BytePos(range.start.0 + run.end.0),
                        style.clone(),
                    );
                }
            }
        }
        if opened {
            model.try_commit_transaction();
        }
        result
    }

    /// Reconstruct a [`StyledString`] from this transfer: the `html` half
    /// through [`normalize_html`] when present (recovering styled runs),
    /// otherwise the `plain` half verbatim as a single default-styled run.
    ///
    /// This is the READ counterpart the rich paste branch calls on whatever
    /// the clipboard yielded (html preferred, plain fallback).
    pub fn to_styled_string(&self) -> StyledString {
        match &self.html {
            Some(html) => {
                let normalized = normalize_html(html);
                if normalized.as_str().is_empty() && !self.plain.is_empty() {
                    StyledString::with_text(normalize_line_endings(&self.plain), RichStyle::plain())
                } else {
                    normalized
                }
            }
            None => {
                StyledString::with_text(normalize_line_endings(&self.plain), RichStyle::plain())
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// HTML export for the portable subset of `normalize_html`'s vocabulary.
// ─────────────────────────────────────────────────────────────────────────

/// Serialize a whole [`StyledString`] to `text/html` — one styled span per
/// run, in the run partition `runs_in` yields. The inverse of a
/// [`normalize_html`] import over the recoverable style vocabulary (bold /
/// italic / underline / strikethrough / color / highlight / super-subscript /
/// link / font-family / font-size), so
/// `normalize_html(styled_string_to_html(&s))` reproduces `s`'s runs.
pub fn styled_string_to_html(s: &StyledString) -> String {
    let text = s.as_str();
    let len = <StyledString as TextModel>::len(s);
    let mut out = String::from("<pre>");
    for (range, style) in s.source_runs_in(BytePos(0)..len) {
        let seg = &text[range.start.0..range.end.0];
        emit_styled_span(&mut out, seg, style);
    }
    out.push_str("</pre>");
    out
}

/// Serialize a captured [`DocClipSlice`] to `text/html`. Blocks (the `\n`
/// joins in the slice text) are preserved inside `<pre>`, and each inline object's
/// `U+FFFC` is rendered via `describe` (the same alt text the plain half
/// carries), HTML-escaped. Within a block, contiguous same-style spans are
/// emitted through the SAME [`RichStyle`] vocabulary as
/// [`styled_string_to_html`].
pub fn doc_clip_slice_to_html(
    slice: &DocClipSlice,
    describe: impl FnMut(&Rc<dyn Any>) -> String,
) -> String {
    let labels = doc_slice_object_labels(slice, &[], describe);
    doc_clip_slice_to_html_labels(slice, &labels)
}
fn doc_clip_slice_to_html_labels(slice: &DocClipSlice, labels: &[(usize, String)]) -> String {
    let text = slice.text();
    // Build a covering-style lookup from the slice's public run table.
    let runs: Vec<(std::ops::Range<usize>, RichStyle)> =
        slice.runs().map(|(r, s)| (r, s.clone())).collect();
    let style_at = |off: usize| -> RichStyle {
        let next = runs.partition_point(|(r, _)| r.end <= off);
        // Paragraph joins have no authored run entry. Inherit the preceding
        // run (or the following one for leading empty paragraphs), matching
        // the surrounding styled text without inventing extra HTML spans.
        let covering = runs.get(next).filter(|(r, _)| r.start <= off);
        covering
            .or_else(|| next.checked_sub(1).and_then(|i| runs.get(i)))
            .or_else(|| runs.get(next))
            .map(|(_, s)| s.clone())
            .unwrap_or_else(RichStyle::plain)
    };
    // Objects ride the slice text in byte-ascending order, one payload per
    // `U+FFFC`; pull them in order as we encounter the replacement chars.
    let mut substitutions = labels.iter().peekable();

    let mut out = String::from("<pre>");

    // Buffered run: accumulate text under one style, flush on a style change,
    // an object, or the end. Paragraph joins retain the surrounding style.
    let mut buf = String::new();
    let mut buf_style = RichStyle::plain();
    let mut buf_active = false;

    let flush = |out: &mut String, buf: &mut String, style: &RichStyle, active: &mut bool| {
        if *active {
            emit_styled_span(out, buf, style);
            buf.clear();
            *active = false;
        }
    };

    let mut byte = 0usize;
    for ch in text.chars() {
        let off = byte;
        byte += ch.len_utf8();
        if ch == OBJECT_REPLACEMENT && substitutions.peek().is_some_and(|(pos, _)| *pos == off) {
            flush(&mut out, &mut buf, &buf_style, &mut buf_active);
            let alt = substitutions.next().map_or("", |(_, label)| label.as_str());
            // The SAME original object's run style wraps its accepted digits
            // or ordinary caption. Source byte/run maps are never rewritten.
            emit_styled_span(&mut out, alt, &style_at(off));
            continue;
        }
        let style = style_at(off);
        if buf_active && style != buf_style {
            flush(&mut out, &mut buf, &buf_style, &mut buf_active);
        }
        if !buf_active {
            buf_style = style;
            buf_active = true;
        }
        buf.push(ch);
    }
    flush(&mut out, &mut buf, &buf_style, &mut buf_active);

    out.push_str("</pre>");
    out
}

/// Emit one HTML span for `text` under `style`: an optional `<a href>` wrapper
/// for a link, then an optional `<span style="…">` carrying the CSS-expressible
/// attributes (bold / italic / underline / strikethrough / color / highlight /
/// super-subscript / font-family / font-size). Plain text under a plain style
/// emits just the escaped text. Empty `text` emits nothing.
fn emit_styled_span(out: &mut String, text: &str, style: &RichStyle) {
    if text.is_empty() {
        return;
    }
    let css = style_css(style);
    let has_link = style.link.is_some();
    if let Some(href) = &style.link {
        out.push_str("<a href=\"");
        escape_attr(href, out);
        out.push_str("\">");
    }
    if !css.is_empty() {
        out.push_str("<span style=\"");
        escape_attr(&css, out);
        out.push_str("\">");
    }
    escape_text(text, out);
    if !css.is_empty() {
        out.push_str("</span>");
    }
    if has_link {
        out.push_str("</a>");
    }
}

/// Build the `style="…"` CSS declaration string for the CSS-expressible half of
/// a [`RichStyle`], in a fixed declaration order. Empty when the style carries
/// no CSS-expressible attribute (link is handled by the `<a>` wrapper, not
/// here). Every declaration is one [`normalize_html`] `apply_inline_css`
/// recovers, so the round-trip is exact.
fn style_css(style: &RichStyle) -> String {
    let mut css = String::new();
    if style.bold {
        css.push_str("font-weight:bold;");
    }
    if style.italic {
        css.push_str("font-style:italic;");
    }
    if style.underline || style.strikethrough {
        css.push_str("text-decoration:");
        let mut first = true;
        if style.underline {
            css.push_str("underline");
            first = false;
        }
        if style.strikethrough {
            if !first {
                css.push(' ');
            }
            css.push_str("line-through");
        }
        css.push(';');
    }
    if let Some(c) = style.color {
        css.push_str("color:");
        push_hex_color(&mut css, c);
        css.push(';');
    }
    if let Some(c) = style.highlight {
        css.push_str("background-color:");
        push_hex_color(&mut css, c);
        css.push(';');
    }
    // super/subscript are mutually exclusive (normalize_html top-of-stack).
    if style.superscript {
        css.push_str("vertical-align:super;");
    } else if style.subscript {
        css.push_str("vertical-align:sub;");
    }
    if let Some(family) = &style.font_family {
        // The import vocabulary accepts a single family token; reject CSS
        // delimiters rather than letting a family inject declarations.
        if !family.contains([';', '"', '\'', '\\', ',']) {
            css.push_str("font-family:");
            css.push_str(family);
            css.push(';');
        }
    }
    if let Some(size) = style.font_size {
        css.push_str("font-size:");
        push_font_size_px(&mut css, size);
        css.push_str("px;");
    }
    css
}

/// Append `#rrggbb` for `c` (the 6-digit form `parse_css_color` recovers as
/// `Color::rgb(r,g,b)`; alpha is not part of the recoverable vocabulary).
fn push_hex_color(out: &mut String, c: openapp_paint::Color) {
    out.push_str(&c.to_hex(false));
}

/// Append a font size in px with no spurious trailing zeros: an integral value
/// emits `14`, a fractional one emits its shortest decimal (`14.5`). The `px`
/// suffix is added by the caller.
fn push_font_size_px(out: &mut String, px: f32) {
    use std::fmt::Write as _;
    if px.fract() == 0.0 {
        let _ = write!(out, "{}", px as i64);
    } else {
        let _ = write!(out, "{px}");
    }
}

/// HTML-escape text content: `&` `<` `>` (the entities `normalize_html`
/// decodes). Quotes need no escaping in element content.
fn escape_text(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

/// HTML-escape an attribute value (the `href` of an `<a>`): `&` `<` `>` and the
/// double-quote that would otherwise close the attribute.
fn escape_attr(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}
