//! [`normalize_html`] — the portable HTML-paste normalizer (clipboard HTML →
//! styled runs).
//!
//! # Why this lives in `openapp-text`
//!
//! A `StyledTextModel`-producing normalizer cannot live in
//! `openapp-platform`: [`StyledString`] /
//! [`StyledTextModel`](crate::StyledTextModel) live in
//! `openapp-text`, which already depends on `openapp-widget`
//! (`openapp-text/Cargo.toml`), which depends transitively on
//! `openapp-platform`. A `StyledString`-producing fn in `openapp-platform`
//! would force the compile-blocking cycle
//! `platform → text → widget → platform`. Homing the normalizer here —
//! string-in / [`StyledString`]-out — keeps the graph acyclic:
//! `openapp-platform` stays PURE TRANSPORT (`Clipboard::get_html() ->
//! Option<String>`), and the rich-text paste branch in the widgets calls this
//! function on the raw bytes the clipboard yielded.
//!
//! # Strategy — a hand-rolled, allocation-bounded, single-pass scanner
//!
//! There is intentionally **no new HTML-parser dependency** (`html5ever` /
//! `scraper` / `lol_html` are rejected). The input is a clipboard *fragment*,
//! not a document, and it is attacker-influenced (paste from a malicious
//! page), so we strip-then-extract with a small total-by-construction scanner
//! rather than building a DOM. The scanner, in one pass:
//!
//! 1. **Peels the content-marker envelope** — if `<!--StartFragment-->` …
//!    `<!--EndFragment-->` markers are present (Word / some browsers), only
//!    the span between them is processed.
//! 2. **Drops cruft wholesale** — HTML comments (`<!-- … -->`, which subsumes
//!    Office *conditional comments* `<!--[if … ]> … <![endif]-->`),
//!    `<o:p>` / `<o:*>` / `<w:*>` / `<m:*>` Office-namespaced tags,
//!    `<style>…</style>` / `<script>…</script>` blocks, and `<meta>` /
//!    `<xml>` / `<!DOCTYPE …>` preamble.
//! 3. **Strips `mso-*` + presentational CSS** from surviving `style="…"`
//!    attributes. The word-processor-parity attribute set is now read:
//!    `font-weight` / `font-style` / `text-decoration` / `color`, plus
//!    `background[-color]` →
//!    highlight, `vertical-align:sub|super` → subscript/superscript,
//!    `font-family` (first resolvable token), and `font-size` (px / pt).
//!    `mso-*` / `margin` / `line-height` / … remain ignored.
//! 4. **Maps surviving inline tags + CSS → [`RichStyle`]** with a
//!    depth-capped style stack: `<b>`/`<strong>`/`font-weight:bold|≥600` →
//!    bold; `<i>`/`<em>`/`font-style:italic` → italic; `<u>`/`<ins>`/underline →
//!    underline; `<s>`/`<strike>`/`<del>`/line-through → strikethrough;
//!    `<code>`/`<kbd>`/`<samp>`/`<tt>` → inline code;
//!    `<a href="…">` → link; `color:#rgb|rgb(…)` → text-color;
//!    `<mark>` / `background[-color]:<color>` → highlight;
//!    `<sub>`/`<sup>` / `vertical-align:sub|super` → subscript/superscript
//!    (mutually exclusive — the style-stack TOP decides, so the innermost of a
//!    nested `<sub><sup>` wins); `font-family` / `font-size` → the run's
//!    family / pixel size. The text of a block tag (`<p>` / `<li>` / `<pre>` /
//!    `<section>` / …) stands on lines of its own and `<br>` ends a line; the
//!    cells of a table row stand on one line with tabs between them. Headings
//!    are bold, and a block keeps the emphasis its CSS gives it. Unknown
//!    tags are skipped, their text content kept. Which tags those are, and what
//!    the inline ones do, is one list with the HTML in Markdown (`html_tags`).
//! 5. **Reads the text as a browser shows it**: a run of spaces and line ends
//!    is one space, and none at the ends of a line, except in a `<pre>` and
//!    where `white-space` keeps them. What is not displayed is dropped. HTML
//!    entities are decoded; an unrecognized one passes through verbatim.
//! 6. **Collects each text token with the current top-of-stack [`RichStyle`]**
//!    and builds the [`StyledString`] once at the end, which coalesces adjacent
//!    same-style runs and aligns them to graphemes (the run-merge contract).
//!    The whole pass takes time proportional to the input: it runs on the main
//!    thread, on up to 8 MiB of clipboard HTML.
//!
//! # TOTAL / panic-free (required, not optional)
//!
//! Clipboard HTML is attacker-influenced, so this function NEVER panics. It
//! takes a `&str` (the paste branch applies `String::from_utf8_lossy` at the
//! clipboard boundary so malformed UTF-8 never reaches a `str` index panic),
//! and every internal index is computed on `char_indices` / byte boundaries
//! the scanner itself produced — never `&s[i..j]` on caller-supplied offsets.
//! Unbalanced markup, deeply-nested tags (depth-capped style stack), and the
//! empty fragment all degrade to a best-effort [`StyledString`].
//!
//! # Windows `CF_HTML`
//!
//! On Windows the deferred transport will peel the `CF_HTML` envelope
//! (`Version:` / `StartFragment:` byte offsets) to a `&str` body and hand it
//! to **this same** [`normalize_html`] with zero normalizer changes — the
//! `(&str fragment)` entry point is the clean seam. No Win32 syscalls live
//! here; only the platform-side stub seam
//! (`openapp-platform/src/clipboard.rs`) names the deferred work.

use std::collections::HashMap;

use crate::html_tags::{is_block, TextMark};
use crate::rich_style::RichStyle;
use crate::styled_string::StyledString;
use openapp_paint::Color;

/// Maximum inline-style nesting the scanner tracks. A pathological
/// `<b><b><b>…` (or hostile deeply-nested markup) cannot grow the style stack
/// without bound — pushes past the cap are clamped (the deepest tracked style
/// still applies; correctness of the visible attributes is unaffected because
/// nesting `<b>` inside `<b>` is idempotent for the boolean attrs). Bounded so
/// the scanner stays allocation-bounded + total.
const MAX_STYLE_DEPTH: usize = 256;

/// The default highlight wash a bare `<mark>` contributes — standard browser
/// yellow (`#ffff00`), consumed from the canonical palette. An
/// explicit `background[-color]` on the same element overrides it.
pub(crate) const MARK_HIGHLIGHT: Color = openapp_style::palette::MARK_HIGHLIGHT_YELLOW;

/// Longest `font-family` token (bytes) the normalizer will store. Attacker
/// clipboard HTML can carry kilobyte "family" strings; a name past this cap is
/// unresolvable garbage, so it is IGNORED (never truncated into a bogus name),
/// keeping the recovered attribute bounded. A real family name is well under
/// this.
const MAX_FONT_FAMILY_LEN: usize = 128;

/// `pt`→`px` factor at the CSS reference 96 dpi (`96/72` = 4/3). Word/office
/// paste carries point sizes; the framework's size vocabulary is pixels.
const PT_TO_PX: f32 = 96.0 / 72.0;

/// The finite pixel range an accepted `font-size` is CLAMPED into. A value
/// outside this (`0.5px`, `9999px`) is a paste artifact / attacker input, not a
/// real editorial choice; clamping keeps a finite, sane size on the run rather
/// than storing a degenerate one. Non-finite sizes are rejected outright (no
/// storage) upstream of the clamp.
const MIN_FONT_SIZE_PX: f32 = 1.0;
const MAX_FONT_SIZE_PX: f32 = 512.0;

/// Normalize a raw clipboard HTML *fragment* into the framework-default
/// [`StyledString`] (D2b) — string-in / styled-runs-out.
///
/// The caller hands the bytes that came off the clipboard's HTML type
/// (`NSPasteboardTypeHTML` on macOS via `Clipboard::get_html`; the `CF_HTML`
/// *body* — envelope already peeled — on Windows later), and gets back a
/// [`StyledString`] whose runs carry the default [`RichStyle`] attributes
/// (bold / italic / underline / strikethrough / text-color / link, plus the T5
/// word-processor-parity set: highlight / subscript / superscript /
/// font-family / font-size) recovered from the HTML, with all editor-hostile
/// Office / browser cruft stripped.
///
/// TOTAL: never panics. Malformed UTF-8 is the caller's responsibility to
/// lossily decode at the `&str` boundary (this fn already takes a `&str`);
/// malformed / unbalanced markup degrades to best-effort plain-styled text.
///
/// See the [module docs](self) for the scanner strategy + the D2a acyclic-home
/// rationale.
pub fn normalize_html(fragment: &str) -> StyledString {
    let canonical = crate::transfer::normalize_line_endings(fragment);
    let fragment = canonical.as_str();
    // (1) Peel the <!--StartFragment-->..<!--EndFragment--> envelope if present.
    let body = peel_fragment_envelope(fragment);

    let mut out = StyledPieces::default();
    let mut tags = TagScanner::new(body);
    // The scope stack: each OPEN styled tag (`<b>`, `<span>`, `<a>`, …) pushes a
    // NAMED scope carrying the style it contributes, so a close tag can pop the
    // scope it actually MATCHES rather than blindly popping the top — stray /
    // mismatched / interleaved closes (the norm in Word/Pages/Blink HTML) no
    // longer demote the wrong text. Depth is capped (hostile deep nesting),
    // with clamped opens still name-tracked so their close balances correctly.
    let mut scopes = ScopeStack::new();
    let mut pre_depth = 0usize;
    // The element that is not displayed, and how many of its name are open.
    let mut hidden: Option<(String, usize)> = None;

    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'<' && starts_markup(bytes, i) {
            // Comment / declaration / Office-conditional: <!-- ... -->,
            // <![endif]...>, <!DOCTYPE ...>, <?xml ...>.
            if starts_with_at(bytes, i, b"<!--") {
                i = skip_comment(bytes, i);
                continue;
            }
            if matches!(bytes.get(i + 1), Some(b'!' | b'?')) {
                // <!DOCTYPE ...>, <![if ...]>, <![endif]> — drop to the next '>'.
                i = skip_to_gt(bytes, i);
                continue;
            }

            // A real tag: parse <name ...> or </name>.
            let Some(tag) = tags.parse(i) else {
                // A lone '<' with no closing '>' (unbalanced) — keep it as
                // literal text and advance one byte (total / no panic).
                if hidden.is_none() {
                    out.push('<', scopes.top_style(), Spaces::Collapse);
                }
                i += 1;
                continue;
            };
            let next = tag.end;

            // <style>…</style> / <script>…</script> and their like: drop the
            // whole block (not just the tag), so that their text never becomes
            // document content.
            if !tag.is_close
                && matches!(tag.name.as_str(), "style" | "script" | "title" | "template")
            {
                i = skip_raw_block(body, next, &tag.name);
                continue;
            }

            if let Some((name, open)) = &mut hidden {
                if *name == tag.name {
                    *open = if tag.is_close { *open - 1 } else { *open + 1 };
                }
                if *open == 0 {
                    hidden = None;
                }
                i = next;
                continue;
            }

            let css = (!tag.is_close)
                .then(|| extract_attr(tag.inner, "style"))
                .flatten()
                .map(|css| decode_attr_value(&css));
            if css.as_deref().is_some_and(is_not_displayed) && !is_void(&tag.name) {
                hidden = Some((tag.name, 1));
                i = next;
                continue;
            }

            // The style of what follows can be another one.
            out.end_piece();
            if tag.name == "pre" {
                if tag.is_close {
                    pre_depth = pre_depth.saturating_sub(1);
                } else {
                    pre_depth = pre_depth.saturating_add(1);
                }
                out.edge_of_block();
                i = next;
                continue;
            }

            // `<pre><code>` is a code block, not inline code in a sentence:
            // the text and its line breaks are kept, the mark is not. Our own
            // clipboard text is one `<pre>`, so it says which code is inline.
            if pre_depth > 0
                && !tag.is_close
                && TextMark::of(&tag.name) == Some(TextMark::Code)
                && extract_attr(tag.inner, "data-inline").is_none()
            {
                i = next;
                continue;
            }

            if is_block(&tag.name) || matches!(tag.name.as_str(), "html" | "head" | "body") {
                out.edge_of_block();
            }
            match (tag.name.as_str(), tag.is_close) {
                ("br", false) => out.break_line(scopes.top_style()),
                // An empty paragraph is a blank line.
                ("p" | "li", false) => out.empty_paragraph = true,
                ("p" | "li", true) if std::mem::take(&mut out.empty_paragraph) => {
                    out.break_line(scopes.top_style());
                    out.edge_of_block();
                }
                ("table", false) => out.rows.push(Row::default()),
                ("table", true) => out.end_table(),
                ("tr", false) => out.start_row(),
                ("td" | "th", false) => out.start_cell(),
                _ => {}
            }
            handle_tag(&tag, css.as_deref(), &mut scopes);
            i = next;
            continue;
        }

        let spaces = if pre_depth > 0 {
            Spaces::Keep
        } else {
            scopes.top_spaces()
        };
        if b == b'&' {
            // Entity reference: decode, then push each decoded char through the
            // SAME whitespace-collapse the literal text path uses — so a
            // whitespace ENTITY (`&#10;` / `&#13;` / `&#9;`) collapses to a
            // space exactly like a literal CR/LF/TAB, instead of injecting a
            // raw control char (esp. a `\n` into a single-line field).
            let (decoded, consumed) = decode_entity(body, i);
            if hidden.is_none() {
                for ch in decoded.chars() {
                    out.push(ch, scopes.top_style(), spaces);
                }
            }
            i += consumed.max(1);
            continue;
        }

        // Ordinary text. Copy the whole UTF-8 char so we never split a
        // multi-byte sequence (totality on valid &str input).
        let ch = body.get(i..).and_then(|rest| rest.chars().next());
        // Defensive: should be unreachable on a valid &str, but never index
        // past a boundary — emit U+FFFD instead of panicking.
        let ch = ch.unwrap_or('\u{FFFD}');
        if hidden.is_none() {
            out.push(ch, scopes.top_style(), spaces);
        }
        i += ch.len_utf8();
    }
    out.finish(scopes.top_style())
}

/// Whether the `<` at `i` begins a tag, a comment or a declaration. Any other
/// is a character of the text, as in `5 < 6`.
fn starts_markup(bytes: &[u8], i: usize) -> bool {
    match bytes.get(i + 1) {
        Some(b'!' | b'?' | b'/') => true,
        Some(next) => next.is_ascii_alphabetic(),
        None => false,
    }
}

/// The tags that have no content and no close tag.
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

// ─────────────────────────────────────────────────────────────────────────
// Scope stack — NAMED open inline scopes (Bug-5 / Bug-6 fix)
// ─────────────────────────────────────────────────────────────────────────

/// A `'static` plain fallback so `top_style` can return a reference even if the
/// stack were ever empty (it is by construction always non-empty for emitted
/// runs — defensive totality).
/// One open inline scope: the [`Scope`] of the tag that opened it plus the
/// active style WHILE it is open. Storing it lets a close tag pop the
/// scope it actually matches instead of blindly popping the top — so a stray /
/// mismatched / interleaved close (`<b>A<foo>B</span>C</b>` — the `</span>`
/// has no matching open) does NOT demote the styling of still-in-scope text.
struct OpenScope {
    scope: Scope,
    style: RichStyle,
    spaces: Spaces,
}

/// The stack of open inline scopes. The active style for emitted text is the
/// top scope's style (or `plain` when empty). Depth is capped so hostile deep
/// nesting (`<b><b><b>…`) cannot grow the stack without bound; opens past the
/// cap are still NAME-tracked (with no style change) so their close balances
/// correctly and never pops a real scope it should not.
struct ScopeStack {
    scopes: Vec<OpenScope>,
    /// How many of `scopes` each kind has open, so a stray close is known
    /// without a walk of the stack.
    open_by_scope: HashMap<Scope, usize>,
    plain: RichStyle,
}

impl ScopeStack {
    fn new() -> Self {
        Self {
            scopes: Vec::new(),
            open_by_scope: HashMap::new(),
            plain: RichStyle::plain(),
        }
    }

    /// Borrow the active (top-of-stack) style; the plain base applies when no
    /// scope is open. Never panics.
    fn top_style(&self) -> &RichStyle {
        self.scopes.last().map(|s| &s.style).unwrap_or(&self.plain)
    }

    /// What the active scope does with spaces and line ends.
    fn top_spaces(&self) -> Spaces {
        self.scopes.last().map_or(Spaces::Collapse, |s| s.spaces)
    }

    /// Open a NAMED scope carrying `style`. Beyond the depth cap the scope is
    /// still recorded by name (so its close balances) but contributes the
    /// CURRENT top style (no further nesting depth) — the deepest tracked style
    /// still applies, and boolean attrs are idempotent under re-nesting.
    fn open(&mut self, scope: Scope, style: RichStyle, spaces: Spaces) {
        let style = if self.scopes.len() < MAX_STYLE_DEPTH {
            style
        } else {
            // Clamped: keep the current active style so the visible attributes
            // are unchanged, but still push a name so the close pops THIS scope.
            self.top_style().clone()
        };
        *self.open_by_scope.entry(scope).or_default() += 1;
        self.scopes.push(OpenScope {
            scope,
            style,
            spaces,
        });
    }

    fn has_open(&self, scope: Scope) -> bool {
        self.open_by_scope.get(&scope).is_some_and(|open| *open > 0)
    }

    /// Close the nearest open `scope`. If the top scope
    /// matches, pop it. If a matching scope exists DEEPER in the stack (crossed
    /// / interleaved tags), unwind down to and including it (HTML adoption-
    /// agency-lite). If NONE matches, the close is STRAY → ignore it
    /// entirely (do not pop, so in-scope text keeps its style).
    ///
    /// Matching is by what the tag does, so that, e.g., a `</strong>` closes a
    /// `<b>`-opened scope — editors emit either ([`TextMark`]).
    fn close(&mut self, scope: Scope) {
        if !self.has_open(scope) {
            return; // stray close — ignore.
        }
        // Unwind to the top-most scope of the kind, inclusive.
        while let Some(popped) = self.scopes.pop() {
            if let Some(open) = self.open_by_scope.get_mut(&popped.scope) {
                *open -= 1;
            }
            if popped.scope == scope {
                break;
            }
        }
    }
}

/// What an open inline tag is to the close tags after it: tags that do the
/// same to their text end each other (editors emit either form).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Scope {
    Mark(TextMark),
    Link,
    Span,
    Font,
    /// A block or a table cell that has a style of its own.
    Block(&'static str),
}

impl Scope {
    /// The scope of the inline tag `name`, or `None` for a tag that styles
    /// nothing.
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "a" => Self::Link,
            "span" => Self::Span,
            "font" => Self::Font,
            _ => Self::Mark(TextMark::of(name)?),
        })
    }
}

/// What the text does with its spaces and line ends (CSS `white-space`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Spaces {
    /// A run of them is one space, and none at the ends of a line.
    #[default]
    Collapse,
    /// The same, but a line end ends the line (`pre-line`).
    KeepLines,
    /// They stay as they are.
    Keep,
}

impl Spaces {
    /// The value the last `white-space` in `css` gives.
    fn of(css: &str) -> Option<Self> {
        let mut found = None;
        for declaration in css.split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            if property.trim().eq_ignore_ascii_case("white-space") {
                found = match strip_css_priority(value)
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "normal" | "nowrap" | "initial" => Some(Self::Collapse),
                    "pre-line" => Some(Self::KeepLines),
                    "pre" | "pre-wrap" | "break-spaces" => Some(Self::Keep),
                    _ => found,
                };
            }
        }
        found
    }
}

/// Where the next words go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Line {
    /// At the start of the text, before any block.
    #[default]
    Start,
    /// On this line, which has no words yet.
    Blank,
    /// After the words of this line.
    Open,
    /// On a line of their own, not begun yet.
    Due,
    /// In the next cell of the row, `tabs` cells further on.
    Cell { new_line: bool, tabs: usize },
}

/// A table row, as far as it was read.
#[derive(Clone, Copy, Default)]
struct Row {
    cells: usize,
    has_words: bool,
}

/// The space that several spaces make, until the next word shows that it is not
/// the last of its line.
#[derive(Default)]
enum Space {
    #[default]
    None,
    /// In the style of the open piece, or of the one that comes next.
    Here,
    /// In a piece of its own.
    Styled(Box<RichStyle>),
}

/// The text read so far and the style of each piece of it. The [`StyledString`]
/// is built once at the end: appending to one costs time that grows with its
/// length, on every tag.
#[derive(Default)]
struct StyledPieces {
    text: String,
    /// Byte length and style of consecutive pieces of `text`.
    pieces: Vec<(usize, RichStyle)>,
    /// The style did not change since the last piece began.
    piece_open: bool,
    line: Line,
    space: Space,
    /// The line that is due was asked for by a `<br>`, not by a block.
    broken: bool,
    /// A `<p>` or `<li>` began and nothing followed yet.
    empty_paragraph: bool,
    /// The last character was a carriage return, kept as a line end.
    returned: bool,
    /// The rows being read, one for each table around this place.
    rows: Vec<Row>,
}

impl StyledPieces {
    /// Read one character of the text.
    fn push(&mut self, ch: char, style: &RichStyle, spaces: Spaces) {
        let collapses = spaces != Spaces::Keep;
        match ch {
            '\n' if spaces == Spaces::KeepLines => self.break_line(style),
            ' ' | '\t' | '\n' | '\r' | '\u{c}' if collapses => {
                if matches!(self.line, Line::Start | Line::Open)
                    && matches!(self.space, Space::None)
                {
                    self.space = Space::Here;
                    if !self.piece_open {
                        self.space = Space::Styled(style.clone().into());
                    }
                }
            }
            // `&#13;&#10;` in text that keeps its line ends is one of them.
            '\n' if self.returned => self.returned = false,
            _ => {
                self.words(style);
                self.returned = ch == '\r';
                self.write(if self.returned { '\n' } else { ch }, style);
            }
        }
    }

    /// Words follow: write what stands between them and the ones before.
    fn words(&mut self, style: &RichStyle) {
        let space = std::mem::take(&mut self.space);
        match std::mem::replace(&mut self.line, Line::Open) {
            Line::Start | Line::Open => match space {
                Space::None => {}
                Space::Here => self.write(' ', style),
                Space::Styled(style) => {
                    self.end_piece();
                    self.write(' ', &style);
                    self.end_piece();
                }
            },
            Line::Blank => {}
            Line::Due => self.write('\n', style),
            Line::Cell { new_line, tabs } => {
                if new_line {
                    self.write('\n', style);
                }
                for _ in 0..tabs {
                    self.write('\t', style);
                }
            }
        }
        self.broken = false;
        self.empty_paragraph = false;
        if let Some(row) = self.rows.last_mut() {
            row.has_words = true;
        }
    }

    fn write(&mut self, ch: char, style: &RichStyle) {
        if !self.piece_open {
            self.pieces.push((0, style.clone()));
            self.piece_open = true;
        }
        self.text.push(ch);
        if let Some((len, _)) = self.pieces.last_mut() {
            *len += ch.len_utf8();
        }
    }

    /// A tag: what follows can have another style.
    fn end_piece(&mut self) {
        if let (Space::Here, Some((_, style))) = (&self.space, self.pieces.last()) {
            self.space = Space::Styled(style.clone().into());
        }
        self.piece_open = false;
    }

    /// A block begins or ends here: the next words stand on a line of their
    /// own. No blank line comes of several blocks that begin or end at one
    /// place, and none of a `<br>` at the end of a block.
    fn edge_of_block(&mut self) {
        self.space = Space::None;
        self.broken = false;
        self.line = match self.line {
            Line::Start | Line::Blank => Line::Blank,
            // Text that keeps its line ends has begun the line itself.
            Line::Open if self.text.ends_with('\n') => Line::Blank,
            Line::Open | Line::Due => Line::Due,
            // The first block of a cell stands in the cell's line.
            cell @ Line::Cell { .. } => cell,
        };
    }

    /// End the line. Before the first words this does nothing.
    fn break_line(&mut self, style: &RichStyle) {
        self.space = Space::None;
        self.empty_paragraph = false;
        if self.text.is_empty() {
            self.line = Line::Blank;
            return;
        }
        if self.line == Line::Due {
            self.write('\n', style);
        }
        if !matches!(self.line, Line::Cell { .. }) {
            self.line = Line::Due;
            self.broken = true;
        }
    }

    fn end_table(&mut self) {
        let inner = self.rows.pop().is_some_and(|row| row.has_words);
        if let Some(row) = self.rows.last_mut() {
            row.has_words |= inner;
        }
    }

    fn start_row(&mut self) {
        self.edge_of_block();
        // The empty cells at the end of the row before.
        if let Line::Cell { .. } = self.line {
            self.line = if self.text.is_empty() {
                Line::Blank
            } else {
                Line::Due
            };
        }
        match self.rows.last_mut() {
            Some(row) => *row = Row::default(),
            None => self.rows.push(Row::default()),
        }
    }

    /// The cells of a row stand on one line, with a tab between them.
    fn start_cell(&mut self) {
        if self.rows.is_empty() {
            self.rows.push(Row::default());
        }
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        row.cells += 1;
        if row.cells == 1 {
            return;
        }
        self.space = Space::None;
        self.line = match self.line {
            Line::Cell { new_line, tabs } => Line::Cell {
                new_line,
                tabs: tabs + 1,
            },
            line => Line::Cell {
                new_line: line == Line::Due && !row.has_words,
                tabs: 1,
            },
        };
    }

    fn finish(mut self, style: &RichStyle) -> StyledString {
        match self.line {
            // A part of a line can end in a space or in a line end.
            Line::Start | Line::Open if !matches!(self.space, Space::None) => self.words(style),
            Line::Due if self.broken => self.write('\n', style),
            _ => {}
        }
        StyledString::from_pieces(self.text, self.pieces)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tag handling
// ─────────────────────────────────────────────────────────────────────────

/// A parsed `<...>` tag span.
pub(crate) struct ParsedTag<'a> {
    /// Lowercased tag name (e.g. `"b"`, `"a"`, `"o:p"`).
    pub(crate) name: String,
    /// `true` for a close tag (`</name>`).
    pub(crate) is_close: bool,
    /// The raw inner text between `<` (exclusive of `</`) and `>` — used to
    /// extract attributes (`style="..."`, `href="..."`). Borrowed from `body`.
    pub(crate) inner: &'a str,
    /// Byte index just past the closing `>`.
    pub(crate) end: usize,
}

/// Finds the tags of `body`, front to back.
pub(crate) struct TagScanner<'a> {
    body: &'a str,
    /// One bit per byte of `body`: a search for a closing `>` passed this byte
    /// outside a quoted value. Such a search ran to the end of the input when it
    /// failed, so a later one that arrives here fails too and can stop. Without
    /// this, every unclosed `<` scans the rest of the input again.
    passed: Vec<u64>,
}

impl<'a> TagScanner<'a> {
    pub(crate) fn new(body: &'a str) -> Self {
        Self {
            body,
            passed: vec![0; body.len().div_ceil(64)],
        }
    }

    /// Record a visit to byte `at` outside a quoted value. Returns `false` if an
    /// earlier search was already here.
    fn first_pass(&mut self, at: usize) -> bool {
        let word = &mut self.passed[at / 64];
        let bit = 1 << (at % 64);
        let first = *word & bit == 0;
        *word |= bit;
        first
    }

    /// Parse a tag beginning at `start` (which must point at `<`). Returns `None`
    /// if there is no closing `>` (unbalanced) so the caller can degrade
    /// gracefully. Never panics: all slicing is on byte indices the scanner
    /// located on the `&str`'s own bytes (char boundaries are guaranteed because
    /// `<`, `>`, `/`, and ASCII tag names are single-byte; the `inner` slice is
    /// taken on byte offsets the search produced inside the ASCII tag header).
    pub(crate) fn parse(&mut self, start: usize) -> Option<ParsedTag<'a>> {
        let body = self.body;
        let bytes = body.as_bytes();
        debug_assert_eq!(bytes[start], b'<');
        // Find the matching '>' that is NOT inside a quoted attribute value. A
        // value like `title="a > b"` or `href="a>b"` legitimately contains '>';
        // tracking quote state stops that '>' from truncating the tag (which would
        // leak the attribute soup as document text + mis-map/lose the style).
        let mut j = start + 1;
        let mut quote: Option<u8> = None;
        while j < bytes.len() {
            let c = bytes[j];
            match quote {
                Some(q) => {
                    if c == q {
                        quote = None;
                    }
                }
                None => {
                    if !self.first_pass(j) {
                        return None;
                    }
                    if c == b'"' || c == b'\'' {
                        quote = Some(c);
                    } else if c == b'>' {
                        break;
                    }
                }
            }
            j += 1;
        }
        if j >= bytes.len() {
            return None; // unbalanced: no (unquoted) closing '>'
        }
        let end = j + 1; // past '>'
                         // Inner text between '<' and '>'.
        let inner_start = start + 1;
        let inner = body.get(inner_start..j)?;
        let trimmed = inner.trim_start();
        let is_close = trimmed.starts_with('/');
        let after_slash = trimmed.strip_prefix('/').unwrap_or(trimmed);
        // Tag name = leading run of name chars (letters, digits, ':' for
        // namespaced Office tags, '-').
        let name: String = after_slash
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-')
            .collect::<String>()
            .to_ascii_lowercase();
        Some(ParsedTag {
            name,
            is_close,
            inner,
            end,
        })
    }
}

/// Apply a parsed tag, whose decoded `style` attribute is `css`, to the scope
/// stack.
fn handle_tag(tag: &ParsedTag<'_>, css: Option<&str>, scopes: &mut ScopeStack) {
    let name = tag.name.as_str();

    // Office-namespaced tags (<o:p>, <w:*>, <m:*>) and the bare <xml> wrapper:
    // drop entirely (open AND close), keep no text boundary.
    if is_office_namespaced(name) || name == "xml" || name == "meta" {
        return;
    }

    let Some(scope) = Scope::of(name) else {
        // An unknown or a grouping tag: skip it, keep its text and, of a
        // block, the emphasis.
        if let Some(block) = block_scope(name) {
            if tag.is_close {
                scopes.close(block);
            } else {
                open_block(block, css, scopes);
            }
        }
        return;
    };

    if tag.is_close {
        // Close: pop the nearest MATCHING open scope (stray/mismatched closes
        // are ignored so in-scope text keeps its style).
        scopes.close(scope);
        return;
    }

    // Opening tag: compute the style this tag contributes, layered over the
    // current top-of-stack style.
    let mut style = scopes.top_style().clone();
    match scope {
        Scope::Mark(TextMark::Bold) => style.bold = true,
        Scope::Mark(TextMark::Italic) => style.italic = true,
        Scope::Mark(TextMark::Underline) => style.underline = true,
        Scope::Mark(TextMark::Strikethrough) => style.strikethrough = true,
        // Styled text has no mark for code. The scope only pairs with its close.
        Scope::Mark(TextMark::Code) => {}
        // Sub/superscript are MUTUALLY EXCLUSIVE — opening one clears the
        // sibling so the style-stack top always carries at most one script;
        // the innermost of a nested `<sub><sup>` therefore wins (matching the
        // model's apply-time exclusivity, decision 3).
        Scope::Mark(TextMark::Subscript) => (style.subscript, style.superscript) = (true, false),
        Scope::Mark(TextMark::Superscript) => (style.subscript, style.superscript) = (false, true),
        // The browser default wash is yellow. An explicit `background[-color]`
        // in the tag's own `style` overrides this (applied below, after the
        // default is seeded).
        Scope::Mark(TextMark::Highlight) => style.highlight = Some(MARK_HIGHLIGHT),
        // D9: `link` is a first-class recoverable attribute. The href is an
        // attribute VALUE, so it must be entity-decoded (e.g. a query-string
        // `&amp;` → `&`) — the same decoder text content uses. An anchor
        // without href still opens a scope so its </a> pops correctly.
        Scope::Link => {
            if let Some(href) = extract_attr(tag.inner, "href") {
                style.link = Some(decode_attr_value(&href));
            }
        }
        // Pure style carriers: the CSS / legacy color below.
        Scope::Span | Scope::Font | Scope::Block(_) => {}
    }

    // Layer in any D9-relevant CSS from a style="..." attribute, regardless of
    // the tag (so <span style="font-weight:bold"> and <b style="…"> both work).
    if let Some(css) = css {
        apply_inline_css(css, &mut style);
    }
    // Also honor a legacy <font color="..."> attribute.
    if scope == Scope::Font {
        if let Some(c) =
            extract_attr(tag.inner, "color").and_then(|v| parse_css_color(&decode_attr_value(&v)))
        {
            style.color = Some(c);
        }
    }
    let spaces = css.and_then(Spaces::of).unwrap_or(scopes.top_spaces());
    scopes.open(scope, style, spaces);
}

/// The scope of the block or table cell `name`.
fn block_scope(name: &str) -> Option<Scope> {
    const NAMES: [&str; 22] = [
        "p",
        "div",
        "li",
        "td",
        "th",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "blockquote",
        "center",
        "section",
        "article",
        "main",
        "table",
        "tr",
        "ul",
        "ol",
        "dt",
        "dd",
    ];
    let name = NAMES.iter().find(|known| **known == name)?;
    Some(Scope::Block(name))
}

/// A block gives its text the emphasis it has: headings and the heads of a
/// table are bold. Its fonts, sizes and colors are those of the page it comes
/// from, which browsers write on every block they copy, and stay there.
fn open_block(block: Scope, css: Option<&str>, scopes: &mut ScopeStack) {
    // A paragraph ends where the next one begins, with or without a `</p>`.
    if block == Scope::Block("p") {
        scopes.close(block);
    }
    let heading = matches!(
        block,
        Scope::Block("th" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
    );
    // One that adds nothing matters only to the close tag of another around it.
    if css.is_none() && !heading && !scopes.has_open(block) {
        return;
    }
    let mut style = scopes.top_style().clone();
    style.bold |= heading;
    let mut spaces = scopes.top_spaces();
    if let Some(css) = css {
        let mut own = style.clone();
        apply_inline_css(css, &mut own);
        style.bold = own.bold;
        style.italic = own.italic;
        style.underline = own.underline;
        style.strikethrough = own.strikethrough;
        spaces = Spaces::of(css).unwrap_or(spaces);
    }
    scopes.open(block, style, spaces);
}

/// Whether `css` says that the element is not displayed.
fn is_not_displayed(css: &str) -> bool {
    css.split(';').any(|declaration| {
        declaration
            .split_once(':')
            .is_some_and(|(property, value)| {
                property.trim().eq_ignore_ascii_case("display")
                    && strip_css_priority(value)
                        .trim()
                        .eq_ignore_ascii_case("none")
            })
    })
}

/// Office-namespaced tag? (`o:p`, `w:WordDocument`, `m:something`, …)
fn is_office_namespaced(name: &str) -> bool {
    name.starts_with("o:") || name.starts_with("w:") || name.starts_with("m:")
}

// ─────────────────────────────────────────────────────────────────────────
// Envelope + comment + raw-block scanning
// ─────────────────────────────────────────────────────────────────────────

/// Peel the `<!--StartFragment-->` … `<!--EndFragment-->` content-marker
/// envelope, returning the inner body if both markers are present (and ordered
/// correctly); otherwise return the whole fragment. Case-insensitive on the
/// marker text. Never panics — all indices are from `find`/`rfind` on the
/// fragment's own bytes.
fn peel_fragment_envelope(fragment: &str) -> &str {
    // The markers are GENUINE HTML comments: `<!--StartFragment-->` /
    // `<!--EndFragment-->`, whitespace-tolerant (`<!-- StartFragment -->`) and
    // case-insensitive. They MUST be matched as comment markers, NOT as bare
    // substrings — pasting prose that merely mentions the words "StartFragment"
    // / "EndFragment" must not strip everything outside them (silent data loss).
    let lower = fragment.to_ascii_lowercase();

    // Find the FIRST genuine StartFragment comment marker.
    let Some(start_marker) = find_fragment_comment(&lower, 0, "startfragment") else {
        return fragment;
    };
    // Find the LAST genuine EndFragment comment marker that begins at or after
    // the end of the StartFragment marker (ordered, both present).
    let Some(end_marker) = find_last_fragment_comment(&lower, start_marker.end, "endfragment")
    else {
        return fragment;
    };

    // The body is everything between the two markers.
    let body_start = start_marker.end;
    let body_end = end_marker.start;
    if body_end >= body_start {
        if let Some(inner) = fragment.get(body_start..body_end) {
            return inner;
        }
    }
    fragment
}

/// The byte span `[start, end)` of a matched `<!--TOKEN-->` comment marker.
struct CommentMarker {
    start: usize,
    end: usize,
}

/// Find the FIRST genuine `<!--TOKEN-->` comment marker at or after `from` in
/// the already-lowercased `lower`. `token` is the lowercase inner word (e.g.
/// `"startfragment"`). Whitespace inside the comment (around the token) is
/// tolerated; case is already folded by the caller. Returns `None` if the token
/// only appears as bare prose (not inside a `<!-- … -->` comment).
fn find_fragment_comment(lower: &str, from: usize, token: &str) -> Option<CommentMarker> {
    let bytes = lower.as_bytes();
    let mut search = from;
    while let Some(rel) = lower[search..].find("<!--") {
        let open = search + rel;
        let inner_start = open + 4;
        // The comment closes at the next "-->".
        if let Some(close_rel) = lower[inner_start..].find("-->") {
            let inner_end = inner_start + close_rel;
            let close_end = inner_end + 3;
            // The comment's inner text, trimmed, must equal exactly the token.
            if let Some(inner) = lower.get(inner_start..inner_end) {
                if inner.trim() == token {
                    return Some(CommentMarker {
                        start: open,
                        end: close_end,
                    });
                }
            }
            search = close_end;
        } else {
            // Unterminated comment — no genuine marker possible past here.
            break;
        }
        if search >= bytes.len() {
            break;
        }
    }
    None
}

/// Find the LAST genuine `<!--TOKEN-->` comment marker at or after `from`.
fn find_last_fragment_comment(lower: &str, from: usize, token: &str) -> Option<CommentMarker> {
    let mut last = None;
    let mut cursor = from;
    while let Some(m) = find_fragment_comment(lower, cursor, token) {
        cursor = m.end;
        last = Some(m);
    }
    last
}

/// Skip an HTML comment beginning at `i` (`bytes[i..]` starts with `<!--`),
/// returning the index just past the comment's close. Subsumes Office
/// conditional comments `<!--[if …]>…<![endif]-->` because everything up to
/// the FIRST close is dropped, and the trailing `<![endif]>` is itself a `<!`
/// declaration the main loop also drops.
///
/// HTML5 comment closing (WHATWG HTML, sections 13.2.5.43-51), implemented faithfully so the
/// EMPTY (`<!-->`) and ABRUPTLY-CLOSED (`<!--->`) forms — and the legacy
/// `--!>` close — terminate the comment THERE rather than swallowing the rest
/// of the document (silent data loss). The opening `<!--` already supplies the
/// second `--`, so:
///   * `<!-->`  — "comment start" sees `>` immediately → abrupt empty close.
///   * `<!--->` — "comment start dash" sees `>` → abrupt close.
///   * `<!-- … -->` / `<!-- … --!>` — the normal / legacy closes.
/// If there is no close at all (unbalanced), consume to end (totality).
pub(crate) fn skip_comment(bytes: &[u8], i: usize) -> usize {
    let n = bytes.len();
    let start = i + 4; // first byte after "<!--"

    // "comment start" state: an immediate '>' is the abrupt EMPTY comment
    // `<!-->` (close right here). An immediate "->" is the abrupt comment
    // `<!--->` (close after the dash).
    if start < n && bytes[start] == b'>' {
        return start + 1;
    }
    if start + 1 < n && bytes[start] == b'-' && bytes[start + 1] == b'>' {
        return start + 2;
    }

    // General scan: close on the first "-->" or the legacy "--!>".
    let mut j = start;
    while j < n {
        if bytes[j] == b'-' && j + 1 < n && bytes[j + 1] == b'-' {
            // "--" seen; look at what follows.
            if j + 2 < n && bytes[j + 2] == b'>' {
                return j + 3; // "-->"
            }
            if j + 3 < n && bytes[j + 2] == b'!' && bytes[j + 3] == b'>' {
                return j + 4; // legacy "--!>"
            }
        }
        j += 1;
    }
    n
}

/// Skip from `i` (pointing at `<`) to just past the next `>`; if none, to end.
fn skip_to_gt(bytes: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < bytes.len() {
        if bytes[j] == b'>' {
            return j + 1;
        }
        j += 1;
    }
    bytes.len()
}

/// After the opening `<style>`/`<script>` tag (at byte `from`), skip to just
/// past the matching `</style>`/`</script>` close (case-insensitive). If no
/// close is found, consume to end (totality). `from` is a byte index past the
/// opening tag's `>`.
pub(crate) fn skip_raw_block(body: &str, from: usize, name: &str) -> usize {
    let bytes = body.as_bytes();
    let close = format!("</{name}");
    let mut at = from;
    while at + close.len() <= bytes.len() {
        if bytes[at..at + close.len()].eq_ignore_ascii_case(close.as_bytes()) {
            // Advance past the close tag's '>'.
            return skip_to_gt(bytes, at);
        }
        at += 1;
    }
    bytes.len()
}

// ─────────────────────────────────────────────────────────────────────────
// Attribute + CSS + entity decoding
// ─────────────────────────────────────────────────────────────────────────

/// Extract the value of attribute `attr` from a tag's `inner` text
/// (case-insensitive name match). Handles `attr="value"`, `attr='value'`, and
/// (best-effort) unquoted `attr=value`. Returns `None` if absent. Never
/// panics: all slicing uses byte offsets located within the ASCII attribute
/// header / the matched value span on the `&str`'s own bytes.
pub(crate) fn extract_attr(inner: &str, attr: &str) -> Option<String> {
    let lower = inner.to_ascii_lowercase();
    let attr_lower = attr.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&attr_lower) {
        let pos = search_from + rel;
        // Ensure this is a whole-attribute match (preceded by whitespace, '<',
        // or start; not a substring of a longer attribute name).
        let preceding_ok = pos == 0
            || lower.as_bytes()[pos - 1].is_ascii_whitespace()
            || lower.as_bytes()[pos - 1] == b';'
            || lower.as_bytes()[pos - 1] == b'"'
            || lower.as_bytes()[pos - 1] == b'\'';
        let after = pos + attr_lower.len();
        // Skip optional whitespace then require '='.
        let mut k = after;
        let bytes = lower.as_bytes();
        while k < bytes.len() && bytes[k].is_ascii_whitespace() {
            k += 1;
        }
        if preceding_ok && k < bytes.len() && bytes[k] == b'=' {
            k += 1;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k >= bytes.len() {
                return None;
            }
            let quote = bytes[k];
            if quote == b'"' || quote == b'\'' {
                let val_start = k + 1;
                // Find the matching closing quote.
                let mut e = val_start;
                while e < bytes.len() && bytes[e] != quote {
                    e += 1;
                }
                return inner
                    .get(val_start..e.min(inner.len()))
                    .map(|s| s.to_string());
            } else {
                // Unquoted value: read until whitespace or end.
                let val_start = k;
                let mut e = val_start;
                while e < bytes.len() && !bytes[e].is_ascii_whitespace() {
                    e += 1;
                }
                return inner
                    .get(val_start..e.min(inner.len()))
                    .map(|s| s.to_string());
            }
        }
        search_from = pos + attr_lower.len();
        if search_from >= lower.len() {
            break;
        }
    }
    None
}

/// Read the recoverable declarations from an inline `style="..."` value and
/// layer them onto `style`: `font-weight` / `font-style` / `text-decoration` /
/// `color`, plus the T5 word-processor-parity set — `background[-color]` (whole
/// value a bare color) → highlight, `vertical-align:sub|super` → script,
/// `font-family` (first resolvable token) and `font-size` (px / pt). Everything
/// else (`mso-*`, `margin`, `line-height`, `letter-spacing`, …) is IGNORED, and
/// every value is parsed CONSERVATIVELY — an unrecognized value leaves the
/// attribute untouched. Never panics.
fn apply_inline_css(css: &str, style: &mut RichStyle) {
    for decl in css.split(';') {
        let Some((prop_raw, val_raw)) = decl.split_once(':') else {
            continue;
        };
        let prop = prop_raw.trim().to_ascii_lowercase();
        // Strip a trailing CSS priority token (`!important`, `! important`, …)
        // so it does not defeat the recovery — `font-weight:bold !important`
        // must still be bold and `color:#ff0000 !important` must still be red.
        // `mso-*` is private CSS and is dropped wholesale below.
        let val_raw_clean = strip_css_priority(val_raw);
        let val = val_raw_clean.trim().to_ascii_lowercase();
        // Skip ALL Office-private declarations wholesale.
        if prop.starts_with("mso-") {
            continue;
        }
        match prop.as_str() {
            "font-weight" => {
                // Take the FIRST token so trailing junk does not break the
                // bold/numeric match (`!important` already stripped above).
                let tok = val.split_whitespace().next().unwrap_or("");
                if tok == "bold" || tok == "bolder" {
                    style.bold = true;
                } else if let Ok(n) = tok.parse::<u32>() {
                    if n >= 600 {
                        style.bold = true;
                    } else {
                        // An explicit light/normal weight clears bold.
                        style.bold = false;
                        style.direct.insert(crate::RunStyleField::Bold);
                    }
                } else if tok == "normal" || tok == "lighter" {
                    style.bold = false;
                    style.direct.insert(crate::RunStyleField::Bold);
                }
            }
            "font-style" => {
                let tok = val.split_whitespace().next().unwrap_or("");
                if tok == "italic" || tok == "oblique" {
                    style.italic = true;
                } else if tok == "normal" {
                    style.italic = false;
                    style.direct.insert(crate::RunStyleField::Italic);
                }
            }
            "text-decoration" | "text-decoration-line" => {
                // Multiple values possible: "underline line-through".
                if val.contains("underline") {
                    style.underline = true;
                }
                if val.contains("line-through") {
                    style.strikethrough = true;
                }
                if val == "none" {
                    style.underline = false;
                    style.strikethrough = false;
                    style.direct.insert(crate::RunStyleField::Underline);
                    style.direct.insert(crate::RunStyleField::Strikethrough);
                }
            }
            "color" => {
                if let Some(c) = parse_css_color(val_raw_clean.trim()) {
                    style.color = Some(c);
                }
            }
            "background-color" => {
                // The dedicated highlight property — any recognized color form.
                if let Some(c) = parse_css_color(val_raw_clean.trim()) {
                    style.highlight = Some(c);
                }
            }
            "background" => {
                // The `background` shorthand only maps to a highlight when its
                // WHOLE value is a bare color (`background:#ffff00` /
                // `background:rgb(...)`); a value carrying an image / position /
                // repeat soup (`url(...) no-repeat left`) is NOT a bare color, so
                // `parse_css_color` returns None and it is IGNORED.
                if let Some(c) = parse_css_color(val_raw_clean.trim()) {
                    style.highlight = Some(c);
                }
            }
            "vertical-align" => {
                // Word / browsers emit super/subscript BOTH as `<sub>`/`<sup>`
                // tags AND as `vertical-align` spans. Only the `sub` / `super`
                // keywords map (mutually exclusive, top-of-stack wins); numeric /
                // `baseline` / `middle` / `%` values are IGNORED.
                let tok = val.split_whitespace().next().unwrap_or("");
                if tok == "super" {
                    style.superscript = true;
                    style.subscript = false;
                } else if tok == "sub" {
                    style.subscript = true;
                    style.superscript = false;
                }
            }
            "font-family" => {
                // First resolvable comma-separated token; PURE generic families
                // are unresolvable portably and are dropped (see parse_font_family).
                if let Some(fam) = parse_font_family(val_raw_clean) {
                    style.font_family = Some(fam);
                }
            }
            "font-size" => {
                // px verbatim / pt→px; relative + keyword units rejected; the
                // accepted value clamped to a finite sane range (parse_font_size).
                if let Some(px) = parse_font_size(&val) {
                    style.font_size = Some(px);
                }
            }
            // mso-* / margin / line-height / letter-spacing / everything else:
            // IGNORED.
            _ => {}
        }
    }
}

/// Parse a CSS `font-family` value into the run's family name, or `None` when it
/// is not portably resolvable. Takes the FIRST comma-separated token, strips one
/// layer of surrounding quotes, and rejects: an empty token, a token longer than
/// [`MAX_FONT_FAMILY_LEN`] (attacker kilobyte strings — ignored, never
/// truncated), and the PURE CSS generic families (`serif`, `sans-serif`,
/// `monospace`, `cursive`, `fantasy`, `system-ui`) which name no concrete face
/// the framework can load. Never panics (pure string ops; quote-strip slices on
/// ASCII quote bytes).
fn parse_font_family(val: &str) -> Option<String> {
    let first = val.split(',').next().unwrap_or("").trim();
    let unquoted = strip_matching_quotes(first).trim();
    if unquoted.is_empty() || unquoted.len() > MAX_FONT_FAMILY_LEN {
        return None;
    }
    let lower = unquoted.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | "system-ui"
    ) {
        return None;
    }
    Some(unquoted.to_string())
}

/// Strip ONE layer of matching surrounding `"…"` / `'…'` quotes. The quotes are
/// single-byte ASCII, so slicing off the ends is char-boundary-safe.
fn strip_matching_quotes(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 {
        let (first, last) = (b[0], b[b.len() - 1]);
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &s[1..s.len() - 1];
        }
    }
    s
}

/// Parse a CSS `font-size` value into a pixel size, or `None` when it is not a
/// resolvable absolute length. ACCEPTS `px` verbatim and `pt` (×`96/72`);
/// REJECTS base-RELATIVE units (`em` / `rem` / `%`) and keywords (`large`,
/// `x-small`, `smaller`, …) which need a base this normalizer does not have, a
/// bare unitless number (not a valid CSS length), and any non-finite result
/// (`1e40px` → ∞, `nanpx` → NaN — nothing stored). An accepted finite value is
/// CLAMPED into `[MIN_FONT_SIZE_PX, MAX_FONT_SIZE_PX]` so a paste artifact never
/// yields a degenerate size. `val` is already lowercased + trimmed by the caller
/// (so `PX`/`PT` fold in). Never panics.
fn parse_font_size(val: &str) -> Option<f32> {
    let tok = val.split_whitespace().next().unwrap_or("");
    let (num_str, factor) = if let Some(n) = tok.strip_suffix("px") {
        (n, 1.0f32)
    } else if let Some(n) = tok.strip_suffix("pt") {
        (n, PT_TO_PX)
    } else {
        // em / rem / % / keyword / bare-number: not a resolvable absolute size.
        return None;
    };
    let num: f32 = num_str.trim().parse().ok()?;
    let px = num * factor;
    if !px.is_finite() {
        return None;
    }
    Some(px.clamp(MIN_FONT_SIZE_PX, MAX_FONT_SIZE_PX))
}

/// Strip a trailing CSS priority token (`!important` — and the tolerated
/// `! important` whitespace variant, case-insensitively) from a declaration
/// value. Returns the value with the priority removed (leading/trailing
/// whitespace preserved for the caller to trim). If there is no priority token,
/// returns the input slice unchanged.
fn strip_css_priority(val: &str) -> &str {
    // Find the LAST '!' and check whether the remainder (whitespace-skipped) is
    // the word "important" (case-insensitive). CSS only allows `!important`
    // (and the rejected `!default` of preprocessors); we strip any `!<word>`
    // priority-style trailing token so it cannot poison the value.
    if let Some(bang) = val.rfind('!') {
        let after = val[bang + 1..].trim();
        if after.eq_ignore_ascii_case("important") || after.is_empty() {
            return &val[..bang];
        }
    }
    val
}

/// Parse a CSS color value — `#rgb`, `#rrggbb`, `rgb(r,g,b)`, `rgb(r g b)`, or
/// a small set of named colors. Returns `None` for a fully transparent color and
/// for anything unrecognized
/// (never panics; never partially-parses garbage).
fn parse_css_color(val: &str) -> Option<Color> {
    let v = val.trim();
    if let Some(hex) = v.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let lower = v.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("rgb(")
        .or_else(|| lower.strip_prefix("rgba("))
    {
        let inner = rest.trim_end_matches(')');
        let parts: Vec<&str> = inner
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 3 {
            let r = parts[0].trim().parse::<u32>().ok()?;
            let g = parts[1].trim().parse::<u32>().ok()?;
            let b = parts[2].trim().parse::<u32>().ok()?;
            // A fully transparent color paints nothing. Browsers write one as the
            // computed background of text that has none. A partly transparent one
            // keeps its RGB: a run's color has no alpha.
            if parts.get(3).is_some_and(|alpha| is_zero_alpha(alpha)) {
                return None;
            }
            if r <= 255 && g <= 255 && b <= 255 {
                return Some(Color::rgb(r as u8, g as u8, b as u8));
            }
        }
        return None;
    }
    // A tiny named-color table (the common cases pasted markup carries).
    match lower.as_str() {
        // PALETTE-EXEMPT: HTML named-color spec table (parser data, not paint)
        "black" => Some(Color::rgb(0, 0, 0)),
        "white" => Some(Color::rgb(255, 255, 255)),
        "red" => Some(Color::rgb(255, 0, 0)),
        "green" => Some(Color::rgb(0, 128, 0)),
        "blue" => Some(Color::rgb(0, 0, 255)),
        "gray" | "grey" => Some(Color::rgb(128, 128, 128)),
        _ => None,
    }
}

/// Is a CSS alpha value (`0`, `0.0`, `0%`) zero, or below it?
fn is_zero_alpha(alpha: &str) -> bool {
    alpha
        .strip_suffix('%')
        .unwrap_or(alpha)
        .parse::<f32>()
        .is_ok_and(|alpha| alpha <= 0.0)
}

/// Parse a `#rgb` / `#rrggbb` hex color body (no leading `#`). Never panics.
fn parse_hex_color(hex: &str) -> Option<Color> {
    let h = hex.trim();
    // HTML's subset is RGB only; the shared grammar also supports RGBA.
    if !matches!(h.len(), 3 | 6) {
        return None;
    }
    Color::from_hex(h).ok()
}

/// Decode an HTML entity beginning at byte `i` (`body[i] == '&'`). Returns the
/// decoded string and the number of BYTES consumed from `body` (including the
/// `&` and trailing `;` if matched). An unrecognized entity is passed through
/// verbatim (consuming only the `&`, so the rest is re-scanned as text) so
/// nothing is silently dropped. Never panics.
pub(crate) fn decode_entity(body: &str, i: usize) -> (String, usize) {
    let bytes = body.as_bytes();
    debug_assert_eq!(bytes[i], b'&');
    // Find the terminating ';' within a small window (entities are short;
    // cap the search so a lone '&' in prose doesn't scan the whole document).
    let max = (i + 32).min(bytes.len());
    let mut semi = None;
    let mut j = i + 1;
    while j < max {
        if bytes[j] == b';' {
            semi = Some(j);
            break;
        }
        // Entities contain only [A-Za-z0-9#] — bail early on anything else.
        if !(bytes[j].is_ascii_alphanumeric() || bytes[j] == b'#') {
            break;
        }
        j += 1;
    }
    let Some(semi) = semi else {
        // No terminator → literal '&'.
        return ("&".to_string(), 1);
    };
    let name = body.get(i + 1..semi).unwrap_or("");
    let consumed = semi - i + 1;
    let number = match name.strip_prefix('#') {
        Some(number) => match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => number.parse::<u32>().ok(),
        },
        None => None,
    };
    let decoded = match number {
        Some(number) => crate::html_tags::numbered_character(number),
        None => crate::html_tags::named_character(name),
    }
    .map(String::from);
    match decoded {
        Some(s) => (s, consumed),
        // Unknown named entity: pass the WHOLE `&name;` through verbatim so it
        // is not lost (e.g. `&unknownentity;`).
        None => (
            body.get(i..i + consumed).unwrap_or("&").to_string(),
            consumed,
        ),
    }
}

/// Entity-decode a whole ATTRIBUTE VALUE string (`link`/`href` is a
/// first-class recoverable attribute, and real query-string hrefs almost always
/// encode `&` as `&amp;`). Routes every `&…;` through the SAME [`decode_entity`]
/// the text path uses, so `http://x?a=1&amp;b=2` → `http://x?a=1&b=2` and
/// `x&lt;y` → `x<y`. An unrecognized entity round-trips verbatim (no data loss).
/// Never panics. Unlike text content, attribute values are NOT whitespace-
/// collapsed (the value is taken literally; an href with a stray control char is
/// the producer's problem, not ours to fuse).
pub(crate) fn decode_attr_value(raw: &str) -> String {
    if !raw.contains('&') {
        // Fast path: no entities → return as-is (avoids reallocation for the
        // overwhelmingly common no-entity attribute value).
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let (decoded, consumed) = decode_entity(raw, i);
            out.push_str(&decoded);
            i += consumed.max(1);
        } else {
            let ch_len = utf8_char_len(bytes, i);
            let end = (i + ch_len).min(bytes.len());
            if let Some(s) = raw.get(i..end) {
                out.push_str(s);
            } else {
                out.push('\u{FFFD}');
            }
            i += ch_len.max(1);
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────
// Byte helpers
// ─────────────────────────────────────────────────────────────────────────

/// Do `bytes[at..]` start with `pat`? Bounds-safe.
fn starts_with_at(bytes: &[u8], at: usize, pat: &[u8]) -> bool {
    at + pat.len() <= bytes.len() && &bytes[at..at + pat.len()] == pat
}

/// UTF-8 byte length of the char starting at `bytes[i]` (1..=4). Returns 1 for
/// a continuation/invalid lead byte so the scanner always advances (totality);
/// on a valid `&str` this returns the true char length.
fn utf8_char_len(bytes: &[u8], i: usize) -> usize {
    let b = bytes[i];
    if b < 0x80 {
        1
    } else if b >= 0xF0 {
        4
    } else if b >= 0xE0 {
        3
    } else if b >= 0xC0 {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TextModel;
    use crate::styled_model::StyledTextModel;
    use crate::CaretPos;
    use core::ops::Range;

    fn runs(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
        let len = <StyledString as TextModel>::len(m);
        m.runs_in(crate::BytePos(0)..len)
            .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
            .collect()
    }

    #[test]
    fn plain_text_passes_through() {
        let out = normalize_html("hello world");
        assert_eq!(out.as_str(), "hello world");
        let r = runs(&out);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].1, RichStyle::plain());
    }

    #[test]
    fn bold_tag_maps_to_bold_run() {
        let out = normalize_html("a<b>B</b>c");
        assert_eq!(out.as_str(), "aBc");
        let r = runs(&out);
        assert_eq!(r.len(), 3);
        assert!(!r[0].1.bold);
        assert!(r[1].1.bold);
        assert!(!r[2].1.bold);
    }

    #[test]
    fn entities_decode() {
        let out = normalize_html("a &amp; b &lt;tag&gt; &#65; &#x42;");
        assert_eq!(out.as_str(), "a & b <tag> A B");
    }

    #[test]
    fn comment_and_office_cruft_dropped() {
        let out = normalize_html("<!--StartFragment--><o:p></o:p>x<!--mso-->y<!--EndFragment-->");
        assert_eq!(out.as_str(), "xy");
        assert!(!out.as_str().contains("o:p"));
    }

    #[test]
    fn empty_fragment_is_empty() {
        let out = normalize_html("");
        assert_eq!(out.as_str(), "");
        assert!(runs(&out).is_empty());
    }

    #[test]
    fn unbalanced_tags_do_not_panic() {
        // Catch_unwind in the corpus does the real gate; here just sanity it
        // returns.
        let out = normalize_html("<b><i>no close");
        assert_eq!(out.as_str(), "no close");
        let _ = out;
    }

    #[test]
    fn caretpos_import_is_live() {
        // Touch CaretPos so the import is not flagged unused in this module's
        // test build (it documents the model's caret type the splice advances).
        let _ = CaretPos(0);
    }

    /// The text of `html` and the style of each letter, for the checks below.
    fn letters(html: &str) -> Vec<(char, RichStyle)> {
        let text = normalize_html(html);
        let mut found = Vec::new();
        for (range, style) in runs(&text) {
            found.extend(
                text.as_str()[range]
                    .chars()
                    .map(|letter| (letter, style.clone())),
            );
        }
        found
    }

    fn style_of(html: &str, letter: char) -> RichStyle {
        let found = letters(html)
            .into_iter()
            .find(|(found, _)| *found == letter);
        found
            .unwrap_or_else(|| panic!("no {letter:?} in {html:?}"))
            .1
    }

    #[test]
    fn line_breaks_written_as_entities_are_kept_only_in_preformatted_text() {
        let text = |html: &str| normalize_html(html).as_str().to_owned();
        assert_eq!(text("<pre>a&#10;b&#9;c</pre>"), "a\nb\tc");
        assert_eq!(text("a&#10;b&#9;c"), "a b c");
        // A carriage return takes the line feed right after it, not a later one.
        assert_eq!(text("a&#13;&#10;b"), "a b");
        assert_eq!(text("a&#13;b&#10;c"), "a b c");
    }

    #[test]
    fn named_entities_read_as_their_characters() {
        let text = normalize_html("&quot;a&quot; &apos;b&apos; c&nbsp;d");
        assert_eq!(text.as_str(), "\"a\" 'b' c\u{a0}d");
    }

    #[test]
    fn a_font_tag_colors_only_the_text_inside_it() {
        let html = "a<font color=\"#ff0000\">b</font>c";
        assert_eq!(style_of(html, 'b').color, Some(Color::rgb(255, 0, 0)));
        assert_eq!(style_of(html, 'a').color, None);
        assert_eq!(style_of(html, 'c').color, None);
    }

    #[test]
    fn a_comment_ends_only_where_html_ends_it() {
        let text = |html: &str| normalize_html(html).as_str().to_owned();
        for (html, left) in [
            ("a<!-->b", "ab"),
            ("a<!--->b", "ab"),
            ("a<!--x-->b", "ab"),
            ("a<!--x--!>b", "ab"),
            // None of these end it.
            ("a<!--x>y-->b", "ab"),
            ("a<!--x->y-->b", "ab"),
            ("a<!--x-y>z-->b", "ab"),
            ("a<!--x--yz-->b", "ab"),
            ("a<!--x--y>z-->b", "ab"),
            ("a<!--x--!y-->b", "ab"),
            // It has no end, at each place it can stop.
            ("a<!--", "a"),
            ("a<!---", "a"),
            ("a<!--x", "a"),
            ("a<!--x-", "a"),
            ("a<!--x--", "a"),
            ("a<!--x--!", "a"),
            ("a<!--x--y", "a"),
        ] {
            assert_eq!(text(html), left, "{html}");
        }
    }

    #[test]
    fn an_attribute_is_found_by_its_whole_name() {
        let bold = |html: &str| style_of(html, 'x').bold;
        assert!(bold("<span style=\"font-weight:bold\">x</span>"));
        assert!(bold("<span class=\"c\"style=\"font-weight:bold\">x</span>"));
        assert!(bold("<span class='c'style='font-weight:bold'>x</span>"));
        assert!(bold("<span lang=en;style=\"font-weight:bold\">x</span>"));
        assert!(bold("<span style = \"font-weight:bold\">x</span>"));
        assert!(!bold("<span data-style=\"font-weight:bold\">x</span>"));
        // Named without a value, at the very end of the tag.
        for html in ["<a href>x</a>", "<a href >x</a>", "<a href=>x</a>"] {
            assert_eq!(style_of(html, 'x').link, None, "{html}");
        }
        // Found inside another attribute, where its own quote does not close.
        assert!(!bold("<span title='style=\"q'>x</span>"));
    }

    #[test]
    fn a_lighter_weight_ends_bold_and_an_unknown_one_does_not() {
        let html = |weight| format!("<b>a<span style=\"font-weight:{weight}\">x</span></b>");
        assert!(!style_of(&html("lighter"), 'x').bold);
        assert!(!style_of(&html("normal"), 'x').bold);
        assert!(style_of(&html("inherit"), 'x').bold);
    }

    #[test]
    fn a_font_name_loses_only_quotes_that_pair_up() {
        let family = |name: &str| {
            let html = format!("<span style=\"font-family:{name}\">x</span>");
            style_of(&html, 'x').font_family
        };
        let is = |name: &str| Some(name.to_owned());
        assert_eq!(family("Open Sans"), is("Open Sans"));
        assert_eq!(family("&quot;Open Sans&quot;"), is("Open Sans"));
        assert_eq!(family("'Open Sans'"), is("Open Sans"));
        for unpaired in ["\"Open", "Open\"", "'Open", "Open'", "\"Open'", "'Open\""] {
            assert_eq!(family(&unpaired.replace('"', "&quot;")), is(unpaired));
        }
        let longest = "n".repeat(MAX_FONT_FAMILY_LEN);
        assert_eq!(family(&longest), is(&longest));
        assert_eq!(family(&format!("{longest}n")), None);
    }
}
