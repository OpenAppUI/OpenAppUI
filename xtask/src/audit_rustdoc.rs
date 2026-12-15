//! `cargo xtask audit-rustdoc` — V-27 heuristic linter for widget
//! paint-body rustdoc claim audit (P3.3.13a-1 foundation; D13 dimension).
//!
//! ## What this audit catches
//!
//! The canonical historical example is **`caret.rs:477-478`** — a
//! rustdoc claim "Production callers: the per-window runtime invokes
//! this during construction" that was FALSE in code pre-Class-E-#24
//! fix. The runtime was NOT invoking the factory install; user binaries
//! discovered the gap via a panic at startup, not via any audit.
//!
//! Per `docs/test_failures.md` §3 V-27, a heuristic linter flags
//! widgets whose rustdoc claims user-visible content the paint body
//! does not produce. The current implementation focuses on the **widget
//! paint-body** subset (D13 × {L3, L5}) — claims about user-visible
//! content (text, icons, labels, fields) vs the paint method's actual
//! painter call sequence.
//!
//! ## Heuristic shape (intentionally fuzzy per V-27 BINDING)
//!
//! For every widget in [`crate::ap11_widgets::AP11_WIDGETS`]:
//!
//! 1. Locate the widget's `pub struct <Name>` definition in the widget
//!    crates (`crates/openapp-widgets/src/` + `crates/openapp-widget/src/`).
//! 2. Extract the rustdoc block immediately preceding the `pub struct`
//!    line (contiguous `///` lines).
//! 3. Scan the rustdoc for behavioral content claims — pairings of a
//!    rendering verb (`renders`, `displays`, `shows`, `paints`) with a
//!    user-visible noun (`text`, `title`, `label`, `icon`, `image`,
//!    `field`, `input`, `button`, `message`).
//! 4. Locate the file's `fn paint(` method body (the production paint
//!    method on the widget's `Renderable` / `Widget` impl). Enumerate
//!    the painter method calls (`painter.fill_rect`,
//!    `painter.draw_paragraph`, etc.) AND child-paint dispatches
//!    (`<expr>.paint(`).
//! 5. Flag the widget when:
//!    - the rustdoc claims **text/label/title/message** content AND
//!      the paint body has NO `draw_paragraph*` calls AND NO
//!      child-paint dispatch (delegated rendering is acceptable
//!      because the child widget paints the text);
//!    - OR the rustdoc claims **image/icon** content AND the paint
//!      body has NO `draw_image` (none exist in v0.1) AND NO
//!      child-paint dispatch.
//!
//! The heuristic produces both false positives + false negatives by
//! design. Tune via the escape mechanism (`// V27-OK: <reason>`) when
//! a hit is mis-classified.
//!
//! ## Escape mechanism
//!
//! A `// V27-OK: <reason>` comment ANYWHERE inside the widget rustdoc
//! block OR within the widget's primary `fn paint(...)` body exempts
//! the widget. Per P3.3.5 precedent the escape is narrow + cited.
//!
//! Example:
//! ```ignore
//! /// MyWidget renders a title (delegated to inner `Text` widget).
//! ///
//! /// // V27-OK: title rendered via child `Text` widget; paint body
//! /// // only paints chrome + dispatches via register_children.
//! pub struct MyWidget { /* ... */ }
//! ```
//!
//! ## Card history
//!
//! - **P3.3.13a-1** landed the foundation: the heuristic + scanner +
//!   subcommand wiring + the SHARED INFRA primitives. The `run()`
//!   contract returned `0` on findings (informational-only); the
//!   verdict against current main was 9 clean / 0 flagged / 2
//!   not-found (`Checkbox`, `ContextMenu`).
//! - **P3.3.13a-2** flipped the contract to ship-gate: `run()` now
//!   returns `1` on findings. Atomically: a self-test
//!   (`xtask/tests/misc/seam_audit_rustdoc_self_test.rs`) synthesizes a
//!   known false-claim widget + asserts the linter flags it; a CI
//!   step in `.github/workflows/ci.yml` runs `audit-rustdoc` PR-
//!   blocking; the `.githooks/pre-commit` hook extends from 2-audit
//!   to 3-audit (audit-sketches + audit-peek-in-reactive-scope +
//!   audit-rustdoc); TEST_MATRIX.md §4 + §5 D13×{L3,L5} flipped
//!   ✗ → ✓.
//!
//! ## Extensibility for P3.3.13b (cross-crate audit)
//!
//! The module is structured so non-widget API claims (D13 × {L1, L2,
//! L4, L6, L7, L8}) can extend without re-architecture:
//!
//! - `crate::audit_rustdoc::extract_behavioral_claims` +
//!   `crate::audit_rustdoc::scan_paint_body_calls` +
//!   `crate::audit_rustdoc::is_v27_ok_escape_present` are SHARED
//!   INFRA — re-usable by a future `cross_crate.rs` sub-module.
//! - `crate::audit_rustdoc::audit_widgets` is the widget-specific
//!   entry point. A future `audit_cross_crate` companion can re-use
//!   the shared infra without depending on AP11_WIDGETS.
//!
//! Per the card's binding contract #2 + INDEX Pitfall 5.
//!
//! ## AP#15 waiver framing (per card binding contract #4)
//!
//! The `caret.rs:477-478` claim + the Class E #24 closure precedent IS
//! the live in-pipeline witness. This linter is the documentation form
//! — the heuristic catches the same shape of false-claim that produced
//! Class E #24 (a rustdoc statement promising production wiring that
//! the code did not deliver). See
//! `docs/build/impl/classE24-widget-app-auto-install-default-factories.md`
//! for the original closure.
//!
//! ## Why pure stdlib
//!
//! Same rationale as [`crate::audit_sketches`]: no `syn` / `regex` /
//! `walkdir` dependency. The audit is a line-oriented scan over a
//! bounded set of widget files. Pure stdlib keeps the audit step
//! buildable on fresh checkouts and hermetic.

#![deny(missing_docs)]

use crate::ap11_widgets::AP11_WIDGETS;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Directories scanned by the widget rustdoc audit. Paths are
/// workspace-relative; joined to the workspace root at scan time.
///
/// Mirrors `crate::audit_sketches::SCAN_DIRS` — the v0.1 user-binary
/// widget set lives in these two crates.
pub const SCAN_DIRS: &[&str] = &["crates/openapp-widgets/src", "crates/openapp-widget/src"];

/// The verb tokens the heuristic recognizes as a "this widget renders
/// X" rustdoc claim.
///
/// Each verb is searched case-insensitively as a substring of a
/// rustdoc line. Tuned for recall over precision (per V-27 BINDING:
/// false-positives are preferable to false-negatives for an audit
/// tool).
pub const CLAIM_VERBS: &[&str] = &["renders", "displays", "shows", "paints"];

/// The user-visible noun tokens that pair with `CLAIM_VERBS` to
/// form a behavioral claim.
///
/// Categorized for downstream heuristic dispatch:
/// - **Text-shaped** (`text`, `title`, `label`, `message`,
///   `placeholder`) — requires a `draw_paragraph*` call OR a child
///   paint dispatch in the paint body.
/// - **Image-shaped** (`icon`, `image`) — requires a `draw_image` call
///   OR a child paint dispatch.
///
/// Other categories (`field`, `input`, `button`, `widget`) currently
/// fold into the text-shaped bucket because v0.1 renders all of them
/// as either text or via child paint dispatch.
pub const CLAIM_NOUNS_TEXT: &[&str] = &[
    "text",
    "title",
    "label",
    "message",
    "placeholder",
    "field",
    "input",
    "button",
];

/// User-visible noun tokens that imply image rendering.
pub const CLAIM_NOUNS_IMAGE: &[&str] = &["icon", "image"];

/// The painter method tokens that count as **text rendering** in the
/// paint body.
pub const PAINTER_TEXT_METHODS: &[&str] = &["draw_paragraph", "draw_paragraph_cached"];

/// The painter method tokens that count as **image rendering** in the
/// paint body. Currently none in v0.1 — the constant exists so
/// future image-rendering surfaces can extend without re-architecture.
pub const PAINTER_IMAGE_METHODS: &[&str] = &["draw_image"];

/// The escape comment marker. Per the module-level docs, any line
/// inside a widget's rustdoc block OR inside the widget's primary
/// `fn paint(...)` body that contains this substring exempts the
/// widget from the audit.
pub const ESCAPE_MARKER: &str = "V27-OK:";

/// The categories of behavioral claim the heuristic distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimCategory {
    /// Text-shaped content claim (`text`, `title`, `label`, etc.).
    /// Satisfied by a `draw_paragraph*` painter call OR a child paint
    /// dispatch.
    Text,
    /// Image-shaped content claim (`icon`, `image`). Satisfied by a
    /// `draw_image` painter call OR a child paint dispatch.
    Image,
}

/// One behavioral claim extracted from a widget rustdoc block.
#[derive(Debug, Clone)]
pub struct BehavioralClaim {
    /// The verb token that matched (lowercased).
    pub verb: String,
    /// The noun token that matched (lowercased).
    pub noun: String,
    /// The classified category for downstream heuristic dispatch.
    pub category: ClaimCategory,
    /// The full rustdoc line (trimmed of leading `///` + whitespace)
    /// where the claim was found, for diagnostic reporting.
    pub line_content: String,
    /// 1-based line number in the source file.
    pub line_number: usize,
}

/// The painter calls + child-paint dispatches discovered inside a
/// `fn paint(...)` body.
#[derive(Debug, Clone, Default)]
pub struct PaintBodyCalls {
    /// Distinct painter method names invoked (e.g., `"fill_rect"`,
    /// `"draw_paragraph"`).
    pub painter_methods: Vec<String>,
    /// True iff the body invokes `.paint(` on any child expression
    /// (heuristic match: any non-`self.painter` `.paint(` call).
    pub has_child_paint_dispatch: bool,
    /// Total line count of the paint body (between the opening `{`
    /// and the matched closing `}`).
    pub body_line_count: usize,
}

impl PaintBodyCalls {
    /// True iff any text-rendering painter method was invoked.
    pub fn renders_text(&self) -> bool {
        self.painter_methods
            .iter()
            .any(|m| PAINTER_TEXT_METHODS.iter().any(|t| m == t))
    }

    /// True iff any image-rendering painter method was invoked.
    pub fn renders_image(&self) -> bool {
        self.painter_methods
            .iter()
            .any(|m| PAINTER_IMAGE_METHODS.iter().any(|t| m == t))
    }
}

/// One audit finding — a widget whose rustdoc behavioral claims are
/// not satisfied by the paint body's call sequence.
#[derive(Debug, Clone)]
pub struct Finding {
    /// The widget type name (from `AP11_WIDGETS`).
    pub widget: &'static str,
    /// The file the widget is defined in, workspace-relative.
    pub file: PathBuf,
    /// 1-based line number of the `pub struct <Widget>` line.
    pub struct_line: usize,
    /// The behavioral claims extracted from the widget's rustdoc.
    pub claims: Vec<BehavioralClaim>,
    /// The paint body's call summary.
    pub paint_calls: PaintBodyCalls,
    /// Human-readable rationale describing WHY the heuristic flagged
    /// this widget.
    pub rationale: String,
}

/// The audit's outcome.
#[derive(Debug, Default)]
pub struct AuditReport {
    /// Widgets flagged by the heuristic — rustdoc claims not satisfied
    /// by the paint body.
    pub findings: Vec<Finding>,
    /// Widgets in `AP11_WIDGETS` for which a `pub struct <Widget>`
    /// definition could not be located in `SCAN_DIRS`. The audit
    /// continues but reports these so a refactor that renames a
    /// widget surfaces here loud.
    pub widgets_not_found: Vec<&'static str>,
    /// Widgets in `AP11_WIDGETS` that contain an active
    /// `ESCAPE_MARKER` in their rustdoc or paint body — exempt and
    /// reported for transparency.
    pub widgets_exempt: Vec<&'static str>,
    /// Widgets scanned (definition found + no exemption); cleared
    /// findings.
    pub widgets_clean: Vec<&'static str>,
}

impl AuditReport {
    /// True iff the audit found NO flagged widgets.
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }
}

// =============================================================================
// SHARED INFRA — re-usable by future P3.3.13b cross-crate audit
// =============================================================================

/// Extract behavioral claims from a rustdoc block.
///
/// Input: the joined rustdoc lines (with `///` stripped, but original
/// line numbers preserved via the parallel `line_numbers` slice).
///
/// Each line is scanned for ANY (`CLAIM_VERBS`) verb co-occurring
/// with ANY (`CLAIM_NOUNS_TEXT` | `CLAIM_NOUNS_IMAGE`) noun. The
/// scan is case-insensitive + substring-based; word-boundary checks
/// are intentionally omitted (the heuristic favors recall).
///
/// **Whole-word noun matching** — to avoid false matches like
/// `font` containing `on`, the noun matcher checks that the noun is
/// either at the line start or preceded by a non-alpha character AND
/// either at the line end or followed by a non-alpha character.
pub fn extract_behavioral_claims(
    rustdoc_lines: &[String],
    line_numbers: &[usize],
) -> Vec<BehavioralClaim> {
    let mut claims = Vec::new();
    for (line, &lineno) in rustdoc_lines.iter().zip(line_numbers.iter()) {
        let lower = line.to_ascii_lowercase();
        for verb in CLAIM_VERBS {
            if !lower.contains(verb) {
                continue;
            }
            // Find a noun on the SAME line (we don't try to span
            // multi-line claims — the heuristic stays simple).
            for noun in CLAIM_NOUNS_TEXT {
                if contains_whole_word(&lower, noun) {
                    claims.push(BehavioralClaim {
                        verb: (*verb).to_string(),
                        noun: (*noun).to_string(),
                        category: ClaimCategory::Text,
                        line_content: line.trim().to_string(),
                        line_number: lineno,
                    });
                    break;
                }
            }
            for noun in CLAIM_NOUNS_IMAGE {
                if contains_whole_word(&lower, noun) {
                    claims.push(BehavioralClaim {
                        verb: (*verb).to_string(),
                        noun: (*noun).to_string(),
                        category: ClaimCategory::Image,
                        line_content: line.trim().to_string(),
                        line_number: lineno,
                    });
                    break;
                }
            }
        }
    }
    claims
}

/// Whole-word containment check (case-insensitive caller).
///
/// `haystack` is assumed already-lowercased; `needle` should also be
/// lowercase. A match counts only when `needle` is bordered by
/// non-alphabetic characters (or string ends).
pub fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    let mut search_from = 0;
    while let Some(idx) = haystack[search_from..].find(needle) {
        let abs = search_from + idx;
        let end = abs + needle.len();
        let before_ok = abs == 0
            || !haystack
                .as_bytes()
                .get(abs - 1)
                .map(|b| b.is_ascii_alphabetic())
                .unwrap_or(false);
        let after_ok = end >= haystack.len()
            || !haystack
                .as_bytes()
                .get(end)
                .map(|b| b.is_ascii_alphabetic())
                .unwrap_or(false);
        if before_ok && after_ok {
            return true;
        }
        search_from = abs + needle.len().max(1);
        if search_from >= haystack.len() {
            break;
        }
    }
    false
}

/// Scan a `fn paint(...)` body for painter method calls + child-paint
/// dispatches.
///
/// Brace-tracking is line-oriented — same simplification as
/// `crate::audit_sketches`. Returns `None` if no `fn paint(` opens
/// in `source`.
///
/// `start_after_line` (0-based, inclusive) lets the caller restrict
/// the search to a specific impl block — useful when a file contains
/// multiple `fn paint(` definitions (e.g., `dialog.rs` has separate
/// paints for `Dialog` and `ModalDialog`). When `None`, scans from
/// the file start.
pub fn scan_paint_body_calls(
    source: &str,
    start_after_line: Option<usize>,
) -> Option<PaintBodyCalls> {
    let lexical = crate::walk::lex(source).expect("paint source must lex");
    let lines: Vec<&str> = lexical.code().lines().collect();
    let start_idx = start_after_line.unwrap_or(0);

    // Find the first `fn paint(` at depth >= 1 (inside an impl block).
    // Pragmatic: any line containing `fn paint(` (not preceded by `//`).
    let mut paint_open_idx: Option<usize> = None;
    for (i, line) in lines.iter().enumerate().skip(start_idx) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        if line.contains("fn paint(") {
            paint_open_idx = Some(i);
            break;
        }
    }
    let paint_open_idx = paint_open_idx?;

    // Now find the opening `{` on this line (or subsequent lines) +
    // walk braces until we close back to depth 0.
    let mut depth: i32 = 0;
    let mut body_opened = false;
    let mut body_start: Option<usize> = None;
    let mut body_end: Option<usize> = None;

    let mut painter_methods: Vec<String> = Vec::new();
    let mut has_child_paint = false;

    for (i, line) in lines.iter().enumerate().skip(paint_open_idx) {
        // Strip line-comment tail BEFORE brace counting (so a `// ...}`
        // tail doesn't pop the depth).
        let stripped = line;
        let opens = stripped.matches('{').count() as i32;
        let closes = stripped.matches('}').count() as i32;

        if !body_opened && opens > 0 {
            body_opened = true;
            body_start = Some(i);
        }

        // Scan THIS line for painter calls + child-paint dispatches
        // when we're inside the body (depth+opens-closes > 0 by end of
        // this line means body still open).
        if body_opened {
            scan_line_for_painter_calls(line, &mut painter_methods);
            if line_has_child_paint_dispatch(line) {
                has_child_paint = true;
            }
        }

        depth += opens - closes;

        if body_opened && depth <= 0 {
            body_end = Some(i);
            break;
        }
    }

    let body_line_count = match (body_start, body_end) {
        (Some(s), Some(e)) => e - s + 1,
        _ => 0,
    };

    painter_methods.sort();
    painter_methods.dedup();

    Some(PaintBodyCalls {
        painter_methods,
        has_child_paint_dispatch: has_child_paint,
        body_line_count,
    })
}

/// Strip a trailing line comment from `line`, returning the part
/// before any `//` that is NOT inside a string literal.
///
/// Pragmatic — uses the same string-state heuristic as
/// `crate::audit_sketches` (toggle on `"` unless escaped).
#[cfg(test)]
fn strip_line_comment_tail(line: &str) -> &str {
    let lexical = crate::walk::lex(line).expect("complete source line must lex");
    let at = line
        .match_indices("//")
        .find_map(|(at, _)| lexical.line_comment_at(at).then_some(at))
        .unwrap_or(line.len());
    &line[..at]
}

/// Scan a line for `<expr>.<method>(` calls that look like painter
/// methods. The matcher recognizes any of: `painter.<method>(`,
/// `ctx.painter.<method>(`, `p.<method>(` patterns followed by
/// known method names.
///
/// We don't try to track which receiver — we record EVERY method name
/// in `PAINTER_TEXT_METHODS` + `PAINTER_IMAGE_METHODS` + the
/// common `fill_rect` / `fill_rrect` / `draw_shadow` / `save` /
/// `restore` / `clip_rect`. Definition-line context (`fn paint(...) {`)
/// already restricts the scan window.
fn scan_line_for_painter_calls(line: &str, out: &mut Vec<String>) {
    const ALL_PAINTER_METHODS: &[&str] = &[
        "fill_rect",
        "fill_rrect",
        "draw_paragraph",
        "draw_paragraph_cached",
        "draw_image",
        "draw_shadow",
        "save",
        "restore",
        "clip_rect",
    ];
    for &m in ALL_PAINTER_METHODS {
        // Require `.<method>(` so identifiers like `fill_rect_count`
        // don't match `fill_rect`.
        let pat = format!(".{m}(");
        if line.contains(&pat) {
            out.push(m.to_string());
        }
    }
}

/// True iff the line invokes `.paint(` on something that is NOT the
/// painter (heuristic). Used to detect "delegated rendering" via a
/// child widget's paint method.
///
/// We match `.paint(` not preceded by `painter` — the painter trait's
/// own `.paint(...)` method does not exist (the receiver method names
/// are `fill_rect`, `draw_paragraph`, etc.), but child widgets DO have
/// a `.paint(ctx, ...)` method.
fn line_has_child_paint_dispatch(line: &str) -> bool {
    // Direct child paint: `child.paint(`, `self.content.paint(`,
    // `inner.paint(`, etc. We just look for `.paint(` and discount the
    // `fn paint(` signature line itself.
    let trimmed = line.trim_start();
    if trimmed.starts_with("fn paint(") || trimmed.starts_with("pub fn paint(") {
        return false;
    }
    // Also skip rustdoc / line comment lines.
    if trimmed.starts_with("//") {
        return false;
    }
    line.contains(".paint(")
}

/// True iff `text` contains the V-27 escape marker on any line.
pub fn is_v27_ok_escape_present(text: &str) -> bool {
    text.contains(ESCAPE_MARKER)
}

// =============================================================================
// WIDGET HEURISTIC — entry point for the audit-rustdoc subcommand
// =============================================================================

/// Locate a `pub struct <name>` definition in `source`. Returns the
/// 0-based line index of the struct line + the contiguous `///`
/// rustdoc lines IMMEDIATELY preceding it (stripped of `///` and
/// leading whitespace).
///
/// Returns `None` if the struct line cannot be found.
pub fn locate_widget_definition(source: &str, widget_name: &str) -> Option<WidgetDefinitionSite> {
    let needle = format!("pub struct {widget_name}");
    let lines: Vec<&str> = source.lines().collect();

    // Find the FIRST line containing `pub struct <name>` where the
    // identifier is bounded properly (so `pub struct Sidebar` matches
    // when `widget_name = "Sidebar"`, but `pub struct SidebarBuilder`
    // does not).
    let struct_line_idx = lines.iter().position(|l| {
        if let Some(rest) = l.find(&needle) {
            let after = l.as_bytes().get(rest + needle.len()).copied();
            // Acceptable next char: `<` (generics), `;` (unit), `{`,
            // ` `, or end of line.
            matches!(
                after,
                None | Some(b'<') | Some(b';') | Some(b'{') | Some(b' ') | Some(b'(')
            )
        } else {
            false
        }
    })?;

    // Walk backwards collecting `///` rustdoc lines + the leading
    // attribute lines (e.g., `#[derive(...)]` / `#[cfg(...)]`). We
    // collect rustdoc lines into a Vec in original order.
    let mut rustdoc_lines: Vec<String> = Vec::new();
    let mut rustdoc_line_numbers: Vec<usize> = Vec::new();
    let mut i = struct_line_idx;
    while i > 0 {
        i -= 1;
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("///") {
            // Strip the `///` prefix (and the single optional space
            // after it). Preserve the rest verbatim.
            let after = trimmed.trim_start_matches("///");
            let after = after.strip_prefix(' ').unwrap_or(after);
            rustdoc_lines.push(after.to_string());
            rustdoc_line_numbers.push(i + 1);
            continue;
        }
        if trimmed.starts_with("#[") {
            // An attribute on the struct (e.g., `#[derive(...)]`).
            // Keep walking — rustdoc may sit above the attributes.
            continue;
        }
        // Anything else terminates the rustdoc block.
        break;
    }

    // We collected lines in reverse order; flip back to source order.
    rustdoc_lines.reverse();
    rustdoc_line_numbers.reverse();

    Some(WidgetDefinitionSite {
        struct_line_idx,
        rustdoc_lines,
        rustdoc_line_numbers,
    })
}

/// The located widget definition + its rustdoc block.
#[derive(Debug, Clone)]
pub struct WidgetDefinitionSite {
    /// 0-based line index of the `pub struct <Widget>` line.
    pub struct_line_idx: usize,
    /// Rustdoc lines (in source order, `///` stripped, leading space
    /// stripped).
    pub rustdoc_lines: Vec<String>,
    /// 1-based source line numbers parallel to `Self::rustdoc_lines`.
    pub rustdoc_line_numbers: Vec<usize>,
}

/// Audit one widget against its source file. Returns `Ok(Some(finding))`
/// if the heuristic flagged this widget, `Ok(None)` if clean,
/// `Err(reason)` if the widget's definition site could not be located.
fn audit_one_widget(
    widget: &'static str,
    file: &Path,
    workspace_root: &Path,
) -> io::Result<WidgetAuditOutcome> {
    let source = fs::read_to_string(file)?;
    let workspace_relative = file
        .strip_prefix(workspace_root)
        .unwrap_or(file)
        .to_path_buf();

    let Some(site) = locate_widget_definition(&source, widget) else {
        return Ok(WidgetAuditOutcome::NotFoundInFile);
    };

    let rustdoc_block_joined: String = site.rustdoc_lines.join("\n");

    let claims = extract_behavioral_claims(&site.rustdoc_lines, &site.rustdoc_line_numbers);
    let paint_calls =
        scan_paint_body_calls(&source, Some(site.struct_line_idx)).unwrap_or_default();

    // Escape: check for V27-OK in the rustdoc OR within ~5 lines AFTER
    // the `fn paint(` line of this widget's paint body. For simplicity
    // we check the rustdoc block + the entire scanned paint body
    // region (the first `fn paint(` after the struct).
    let escape_in_rustdoc = is_v27_ok_escape_present(&rustdoc_block_joined);
    let escape_in_paint = paint_body_contains_escape(&source, site.struct_line_idx);
    if escape_in_rustdoc || escape_in_paint {
        return Ok(WidgetAuditOutcome::Exempt);
    }

    // Apply the heuristic. Three possible flags:
    // (a) text-claim + no draw_paragraph + no child paint dispatch.
    // (b) image-claim + no draw_image + no child paint dispatch.
    // (c) any-content-claim + paint body < 20 lines + only fill_rect/
    //     fill_rrect calls (the V-27 canonical short-paint-body
    //     shape per the parent umbrella card's pseudocode).
    let has_text_claim = claims.iter().any(|c| c.category == ClaimCategory::Text);
    let has_image_claim = claims.iter().any(|c| c.category == ClaimCategory::Image);

    let text_unsatisfied =
        has_text_claim && !paint_calls.renders_text() && !paint_calls.has_child_paint_dispatch;
    let image_unsatisfied =
        has_image_claim && !paint_calls.renders_image() && !paint_calls.has_child_paint_dispatch;

    let only_fill_calls = !paint_calls.painter_methods.is_empty()
        && paint_calls
            .painter_methods
            .iter()
            .all(|m| m == "fill_rect" || m == "fill_rrect" || m == "save" || m == "restore");
    let short_body_with_only_fills = (has_text_claim || has_image_claim)
        && paint_calls.body_line_count > 0
        && paint_calls.body_line_count < 20
        && only_fill_calls
        && !paint_calls.has_child_paint_dispatch;

    let flagged = text_unsatisfied || image_unsatisfied || short_body_with_only_fills;

    if !flagged {
        return Ok(WidgetAuditOutcome::Clean);
    }

    let mut rationale_parts: Vec<&'static str> = Vec::new();
    if text_unsatisfied {
        rationale_parts.push(
            "rustdoc claims TEXT content (e.g., 'renders text/title/label/...') but paint body \
             has no draw_paragraph* call and no child paint dispatch",
        );
    }
    if image_unsatisfied {
        rationale_parts.push(
            "rustdoc claims IMAGE content (e.g., 'renders icon/image') but paint body has no \
             draw_image call and no child paint dispatch",
        );
    }
    if short_body_with_only_fills {
        rationale_parts.push(
            "paint body is short (<20 lines) AND uses only fill_rect/fill_rrect/save/restore \
             while rustdoc claims user-visible content (V-27 canonical short-paint-body smell)",
        );
    }
    let rationale = rationale_parts.join("; ");

    let finding = Finding {
        widget,
        file: workspace_relative,
        struct_line: site.struct_line_idx + 1,
        claims,
        paint_calls,
        rationale,
    };
    Ok(WidgetAuditOutcome::Flagged(Box::new(finding)))
}

/// Whether the first `fn paint(` after `start_idx` contains the V-27
/// escape marker anywhere in its body.
fn paint_body_contains_escape(source: &str, start_idx: usize) -> bool {
    let lexical = crate::walk::lex(source).expect("paint escape source must lex");
    let lines: Vec<&str> = source.lines().collect();
    let code: Vec<_> = lexical.code().lines().collect();
    let mut paint_open: Option<usize> = None;
    for (i, line) in code.iter().enumerate().skip(start_idx) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        if line.contains("fn paint(") {
            paint_open = Some(i);
            break;
        }
    }
    let Some(paint_open) = paint_open else {
        return false;
    };
    let mut depth: i32 = 0;
    let mut body_opened = false;
    for (line, stripped) in lines.iter().zip(&code).skip(paint_open) {
        let opens = stripped.matches('{').count() as i32;
        let closes = stripped.matches('}').count() as i32;
        if !body_opened && opens > 0 {
            body_opened = true;
        }
        if body_opened && line.contains(ESCAPE_MARKER) {
            return true;
        }
        depth += opens - closes;
        if body_opened && depth <= 0 {
            return false;
        }
    }
    false
}

/// The per-widget audit outcome.
#[derive(Debug)]
pub enum WidgetAuditOutcome {
    /// The widget's `pub struct` could not be located in this file.
    NotFoundInFile,
    /// The widget has an active `// V27-OK:` escape comment.
    Exempt,
    /// The heuristic flagged this widget.
    Flagged(Box<Finding>),
    /// The heuristic cleared this widget.
    Clean,
}

/// Run the widget heuristic against `AP11_WIDGETS` under `workspace_root`.
///
/// For each widget, scans the files in `SCAN_DIRS` looking for the
/// `pub struct <Widget>` definition. The first file that contains it
/// is audited; widgets missing from all files are reported in
/// `AuditReport::widgets_not_found`.
///
/// # Errors
///
/// Returns an `io::Error` when any scan directory is unreadable or
/// any source file cannot be read.
pub fn audit_widgets(workspace_root: &Path) -> io::Result<AuditReport> {
    let mut report = AuditReport::default();

    // Pre-collect all `.rs` files under SCAN_DIRS.
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in SCAN_DIRS {
        let dir_path = workspace_root.join(dir);
        if !dir_path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "[audit-rustdoc] scan directory missing: {} (workspace_root: {})",
                    dir_path.display(),
                    workspace_root.display()
                ),
            ));
        }
        collect_rs_files(&dir_path, &mut files)?;
    }
    files.sort();

    for widget in AP11_WIDGETS {
        let mut found = false;
        for file in &files {
            // Cheap pre-filter: read once, look for `pub struct <Widget>`.
            let source = fs::read_to_string(file)?;
            if !source.contains(&format!("pub struct {widget}")) {
                continue;
            }
            // Found the file. Run the heuristic.
            match audit_one_widget(widget, file, workspace_root)? {
                WidgetAuditOutcome::NotFoundInFile => {
                    // The file contained the substring but the
                    // bounded check rejected (e.g., longer ident).
                    // Try the next file.
                    continue;
                }
                WidgetAuditOutcome::Exempt => {
                    report.widgets_exempt.push(widget);
                    found = true;
                    break;
                }
                WidgetAuditOutcome::Flagged(finding) => {
                    report.findings.push(*finding);
                    found = true;
                    break;
                }
                WidgetAuditOutcome::Clean => {
                    report.widgets_clean.push(widget);
                    found = true;
                    break;
                }
            }
        }
        if !found {
            report.widgets_not_found.push(widget);
        }
    }

    Ok(report)
}

/// Recursively collect `.rs` files under `dir` into `out`.
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    crate::roster::collect_rs_files(dir, out)
}

/// Print an `AuditReport` to stderr in a human-readable form.
pub fn print_report(report: &AuditReport) {
    eprintln!(
        "[audit-rustdoc] scanned {} widget(s) from AP11_WIDGETS",
        AP11_WIDGETS.len()
    );
    eprintln!(
        "[audit-rustdoc]   clean: {}, exempt: {}, flagged: {}, not-found: {}",
        report.widgets_clean.len(),
        report.widgets_exempt.len(),
        report.findings.len(),
        report.widgets_not_found.len()
    );

    if !report.widgets_exempt.is_empty() {
        eprintln!(
            "[audit-rustdoc] {} widget(s) exempt via `// V27-OK:` escape:",
            report.widgets_exempt.len()
        );
        for w in &report.widgets_exempt {
            eprintln!("  - {w}");
        }
    }

    if !report.widgets_not_found.is_empty() {
        eprintln!(
            "[audit-rustdoc] {} widget(s) from AP11_WIDGETS not found in scan dirs:",
            report.widgets_not_found.len()
        );
        for w in &report.widgets_not_found {
            eprintln!("  - {w}  (no `pub struct {w}` in crates/openapp-widget*/src/)");
        }
    }

    if report.findings.is_empty() {
        eprintln!("[audit-rustdoc] PASS — no flagged widgets");
    } else {
        eprintln!(
            "[audit-rustdoc] FLAGGED — {} widget(s):",
            report.findings.len()
        );
        for f in &report.findings {
            eprintln!();
            eprintln!(
                "  - {} (defined at {}:{})",
                f.widget,
                f.file.display(),
                f.struct_line
            );
            eprintln!("    rationale: {}", f.rationale);
            eprintln!(
                "    paint body: {} line(s); painter calls: {:?}; child paint dispatch: {}",
                f.paint_calls.body_line_count,
                f.paint_calls.painter_methods,
                f.paint_calls.has_child_paint_dispatch,
            );
            if !f.claims.is_empty() {
                eprintln!("    claims ({}):", f.claims.len());
                for c in &f.claims {
                    eprintln!(
                        "      {}:{}  [{:?}] {} {}  — {}",
                        f.file.display(),
                        c.line_number,
                        c.category,
                        c.verb,
                        c.noun,
                        c.line_content,
                    );
                }
            }
        }
        eprintln!();
        eprintln!(
            "[audit-rustdoc] To fix: either (a) update the widget's paint body to actually \
             produce the claimed content, OR (b) refine the rustdoc to drop the unsupported \
             claim, OR (c) add a `// V27-OK: <reason>` escape comment in the rustdoc or paint \
             body with a citation to the closure card."
        );
    }
}

/// Run the audit + print + return a process-exit-style code.
///
/// **Ship-gate semantics (P3.3.13a-2):** flagged widgets BLOCK the
/// build. P3.3.13a-1 shipped informational-only (exit 0 even with
/// findings); P3.3.13a-2 flipped the contract to ship-gate (exit 1 on
/// findings) atomically with the CI wiring + matrix cell flip
/// (D13×{L3,L5} ✗→✓). The `widgets_not_found` bucket remains
/// informational (it surfaces AP#16-conceptual widgets the v0.1
/// implementation realizes via bridge or family — Checkbox via
/// `FormFieldKind::Toggle` Button, ContextMenu via the
/// `ContextMenuCtx` family) and does NOT block.
///
/// - `0` — no flagged widgets (clean run); `widgets_not_found` may
///   be non-empty (per the foundation-card investigation; documented
///   in P3.3.13a-1 impl doc §"Self-test verdict").
/// - `1` — one or more widgets flagged by the heuristic.
/// - `2` — audit infrastructure failure (missing scan dir, unreadable
///   source file).
pub fn run(workspace_root: &Path) -> i32 {
    match audit_widgets(workspace_root) {
        Ok(report) => {
            print_report(&report);
            if report.is_clean() {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("[audit-rustdoc] ERROR: {e}");
            2
        }
    }
}

/// Resolve the workspace root from the current process environment.
///
/// Same strategy as [`crate::audit_sketches::resolve_workspace_root`]:
/// walk parents from `CARGO_MANIFEST_DIR` (set by cargo when invoked
/// via `cargo xtask`) until a directory containing both `Cargo.toml`
/// and `xtask/` is found. Falls back to current working directory.
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_word_match_basic() {
        assert!(contains_whole_word("renders text", "text"));
        assert!(contains_whole_word("the title bar", "title"));
        // Substring inside a longer word must not match.
        assert!(!contains_whole_word("rendering subtext", "text"));
        assert!(!contains_whole_word("font scale", "on"));
        // Match at line start / end.
        assert!(contains_whole_word("text", "text"));
        assert!(contains_whole_word("a text", "text"));
    }

    #[test]
    fn extract_claims_simple_text() {
        let lines = vec!["This widget renders the title bar.".to_string()];
        let nums = vec![1usize];
        let claims = extract_behavioral_claims(&lines, &nums);
        assert!(!claims.is_empty());
        assert_eq!(claims[0].verb, "renders");
        assert_eq!(claims[0].category, ClaimCategory::Text);
        // First text-noun match wins per the early-break.
    }

    #[test]
    fn extract_claims_image() {
        let lines = vec!["Displays an icon on the left.".to_string()];
        let nums = vec![1usize];
        let claims = extract_behavioral_claims(&lines, &nums);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].category, ClaimCategory::Image);
        assert_eq!(claims[0].noun, "icon");
    }

    #[test]
    fn extract_claims_no_match_when_only_verb() {
        let lines = vec!["Renders nothing special.".to_string()];
        let nums = vec![1usize];
        let claims = extract_behavioral_claims(&lines, &nums);
        assert!(claims.is_empty());
    }

    #[test]
    fn extract_claims_no_match_when_only_noun() {
        let lines = vec!["The title field is reactive.".to_string()];
        let nums = vec![1usize];
        let claims = extract_behavioral_claims(&lines, &nums);
        assert!(claims.is_empty());
    }

    #[test]
    fn locate_widget_definition_basic() {
        let source = "\
/// A widget that renders text.
pub struct MyWidget {
    label: String,
}
";
        let site = locate_widget_definition(source, "MyWidget").unwrap();
        assert_eq!(site.struct_line_idx, 1);
        assert_eq!(site.rustdoc_lines.len(), 1);
        assert_eq!(site.rustdoc_lines[0], "A widget that renders text.");
    }

    #[test]
    fn locate_widget_definition_with_attributes() {
        let source = "\
/// A reactive widget.
#[derive(Debug)]
pub struct MyWidget;
";
        let site = locate_widget_definition(source, "MyWidget").unwrap();
        assert_eq!(site.struct_line_idx, 2);
        assert_eq!(site.rustdoc_lines.len(), 1);
        assert_eq!(site.rustdoc_lines[0], "A reactive widget.");
    }

    #[test]
    fn locate_widget_definition_distinguishes_prefix() {
        let source = "\
/// Builder for MyWidget.
pub struct MyWidgetBuilder;

/// The widget itself.
pub struct MyWidget;
";
        let site = locate_widget_definition(source, "MyWidget").unwrap();
        // Should locate `MyWidget`, not `MyWidgetBuilder`.
        assert_eq!(site.rustdoc_lines[0], "The widget itself.");
    }

    #[test]
    fn scan_paint_body_finds_painter_calls() {
        let source = "\
impl Widget for MyWidget {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &paint);
        ctx.painter.draw_paragraph(&para, pt);
    }
}
";
        let calls = scan_paint_body_calls(source, None).unwrap();
        assert!(calls.painter_methods.iter().any(|m| m == "fill_rect"));
        assert!(calls.painter_methods.iter().any(|m| m == "draw_paragraph"));
        assert!(!calls.has_child_paint_dispatch);
        assert!(calls.renders_text());
    }

    #[test]
    fn scan_paint_body_detects_child_paint() {
        let source = "\
impl Widget for Container {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        for child in &self.children {
            child.paint(ctx, bounds);
        }
    }
}
";
        let calls = scan_paint_body_calls(source, None).unwrap();
        assert!(calls.has_child_paint_dispatch);
    }

    #[test]
    fn scan_paint_body_ignores_fn_paint_signature() {
        // The `fn paint(` line itself must not register as a child paint.
        let source = "\
impl Widget for MyWidget {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &p);
    }
}
";
        let calls = scan_paint_body_calls(source, None).unwrap();
        assert!(!calls.has_child_paint_dispatch);
    }

    #[test]
    fn escape_marker_detected() {
        assert!(is_v27_ok_escape_present(
            "/// title text rendered via child Text widget.\n/// // V27-OK: child paint dispatch."
        ));
        assert!(!is_v27_ok_escape_present("/// renders title"));
    }

    #[test]
    fn strip_line_comment_tail_basic() {
        assert_eq!(strip_line_comment_tail("foo // bar"), "foo ");
        assert_eq!(
            strip_line_comment_tail(r#"let s = "//"; // tail"#),
            r#"let s = "//"; "#
        );
        assert_eq!(strip_line_comment_tail("no comment"), "no comment");
    }

    #[test]
    fn audit_one_widget_clean_when_paint_renders_text() {
        // Simulate a widget that claims "renders text" AND has
        // draw_paragraph in its paint body — clean.
        let tmp = tempdir_with_widget_file(
            "GoodWidget",
            "\
/// GoodWidget renders the title text.
pub struct GoodWidget {
    label: String,
}

impl Widget for GoodWidget {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &bg);
        ctx.painter.draw_paragraph(&para, origin);
    }
}
",
        );
        let outcome = audit_one_widget("GoodWidget", &tmp.file_path, &tmp.workspace_root).unwrap();
        assert!(matches!(outcome, WidgetAuditOutcome::Clean));
    }

    #[test]
    fn audit_one_widget_flagged_when_paint_only_fills() {
        // Claims "renders text" but paint body only fills — flagged.
        let tmp = tempdir_with_widget_file(
            "BadWidget",
            "\
/// BadWidget renders the title text and a subtitle label.
pub struct BadWidget;

impl Widget for BadWidget {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &bg);
    }
}
",
        );
        let outcome = audit_one_widget("BadWidget", &tmp.file_path, &tmp.workspace_root).unwrap();
        assert!(matches!(outcome, WidgetAuditOutcome::Flagged(_)));
    }

    #[test]
    fn audit_one_widget_exempt_via_escape() {
        // Claims "renders text" + paint body fills only + has escape.
        let tmp = tempdir_with_widget_file(
            "ExemptWidget",
            "\
/// ExemptWidget renders the title text via the child Text widget.
///
/// // V27-OK: title rendered via child widget; chrome-only paint here.
pub struct ExemptWidget;

impl Widget for ExemptWidget {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &bg);
    }
}
",
        );
        let outcome =
            audit_one_widget("ExemptWidget", &tmp.file_path, &tmp.workspace_root).unwrap();
        assert!(matches!(outcome, WidgetAuditOutcome::Exempt));
    }

    #[test]
    fn audit_report_is_clean_iff_findings_empty() {
        // P3.3.13a-2 ship-gate contract: `is_clean()` is the predicate
        // `run()` consults to decide exit 0 vs 1. The
        // `widgets_not_found` bucket does NOT affect `is_clean()`.
        let mut report = AuditReport::default();
        assert!(report.is_clean(), "empty report is clean");

        report.widgets_not_found.push("Checkbox");
        report.widgets_not_found.push("ContextMenu");
        assert!(
            report.is_clean(),
            "widgets_not_found is informational and does not flip is_clean()"
        );

        report.widgets_clean.push("Sidebar");
        assert!(report.is_clean(), "widgets_clean does not flip is_clean()");

        report.widgets_exempt.push("FormDialog");
        assert!(report.is_clean(), "exempt widgets do not flip is_clean()");

        report.findings.push(Finding {
            widget: "BadWidget",
            file: PathBuf::from("crates/openapp-widgets/src/bad.rs"),
            struct_line: 1,
            claims: Vec::new(),
            paint_calls: PaintBodyCalls::default(),
            rationale: "synthetic".to_string(),
        });
        assert!(
            !report.is_clean(),
            "any finding flips is_clean() → false; run() returns 1"
        );
    }

    #[test]
    fn audit_one_widget_clean_when_child_paint_dispatch() {
        // Claims "renders title" but paint body has child paint
        // dispatch — heuristically clean (text reached via child).
        let tmp = tempdir_with_widget_file(
            "ContainerWidget",
            "\
/// ContainerWidget renders the title label via a child Text widget.
pub struct ContainerWidget;

impl Widget for ContainerWidget {
    fn paint(&self, ctx: &mut PaintCtx, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &bg);
        self.title.paint(ctx, bounds);
    }
}
",
        );
        let outcome =
            audit_one_widget("ContainerWidget", &tmp.file_path, &tmp.workspace_root).unwrap();
        assert!(matches!(outcome, WidgetAuditOutcome::Clean));
    }

    // --- Test scaffold ----------------------------------------------------

    struct TmpWidget {
        // The TempDir wrapper must outlive the test — held by-value so
        // Drop fires at end of test scope.
        _tempdir: TempDirGuard,
        workspace_root: PathBuf,
        file_path: PathBuf,
    }

    /// Hand-rolled tempdir guard (avoid the `tempfile` dep). Cleans up
    /// on drop best-effort. Uses `std::env::temp_dir` + a unique name.
    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tempdir_with_widget_file(widget_name: &str, content: &str) -> TmpWidget {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let root = std::env::temp_dir().join(format!(
            "openapp_audit_rustdoc_test_{}_{}_{}",
            pid, n, widget_name
        ));
        let dir = root.join("crates/openapp-widgets/src");
        std::fs::create_dir_all(&dir).expect("create tempdir");
        // Also create the other scan dir as an empty placeholder so
        // audit_widgets doesn't error out.
        std::fs::create_dir_all(root.join("crates/openapp-widget/src")).expect("create other dir");
        let file = dir.join(format!("{}.rs", widget_name.to_lowercase()));
        std::fs::write(&file, content).expect("write widget file");
        TmpWidget {
            _tempdir: TempDirGuard(root.clone()),
            workspace_root: root,
            file_path: file,
        }
    }
}
