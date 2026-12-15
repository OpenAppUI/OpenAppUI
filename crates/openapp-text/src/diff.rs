//! One bounded line-comparison engine for code/text views and application tools.
//! Uses the shared LineIndex and LineProjection; no rendering or source mutation.
use crate::{LineIndex, LineProjection};
use std::{borrow::Cow, ops::Range};
/// Which content whitespace participates in line equality.
///
/// `Exact` compares lines as written, `IgnoreTrailing` drops trailing whitespace and `IgnoreAll` every whitespace character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffWhitespace {
    /// Preserve all content whitespace.
    #[default]
    Exact,
    /// Ignore trailing spaces and tabs.
    IgnoreTrailing,
    /// Ignore Unicode whitespace inside each line.
    IgnoreAll,
}
/// Explicit comparison policy and resource bounds.
///
/// Passed to [`compare_lines`]; [`DiffWhitespace`] selects how whitespace takes part.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffOptions {
    /// Content whitespace comparison.
    pub whitespace: DiffWhitespace,
    /// Normalize CRLF/LF equality while preserving final-newline distinctions.
    pub ignore_line_endings: bool,
    /// Maximum combined source size admitted before indexing.
    pub max_bytes: usize,
    /// Maximum comparison steps and stored Myers trace entries.
    pub max_work: usize,
}
impl DiffOptions {
    /// Compare content whitespace under `whitespace`.
    pub fn whitespace(mut self, whitespace: DiffWhitespace) -> Self {
        self.whitespace = whitespace;
        self
    }
    /// Treat CRLF and LF line endings as equal.
    pub fn ignore_line_endings(mut self, ignore: bool) -> Self {
        self.ignore_line_endings = ignore;
        self
    }
    /// Admit at most `max_bytes` of combined source.
    pub fn max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self
    }
    /// Spend at most `max_work` comparison steps and trace entries.
    pub fn max_work(mut self, max_work: usize) -> Self {
        self.max_work = max_work;
        self
    }
}
impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            whitespace: DiffWhitespace::Exact,
            ignore_line_endings: false,
            max_bytes: 32 * 1024 * 1024,
            max_work: 2_000_000,
        }
    }
}
impl openapp_signals::ReflexiveEq for DiffOptions {}
/// A comparison stopped without publishing an inaccurate approximate result.
///
/// `Cancelled` by the caller's check, `InputTooLarge` or `WorkLimit` when a bound of [`DiffOptions`] is exceeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffError {
    /// Cooperative cancellation was requested.
    Cancelled,
    /// Combined input exceeded the byte admission bound.
    InputTooLarge,
    /// Comparison work or trace storage exceeded its bound.
    WorkLimit,
}
impl std::fmt::Display for DiffError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "Comparison cancelled",
            Self::InputTooLarge => "Inputs exceed the comparison size limit",
            Self::WorkLimit => "Comparison exceeds the work limit",
        })
    }
}
impl std::error::Error for DiffError {}
/// One aligned display row; gaps are absent line indices, never inserted text.
///
/// A [`DiffComparison`] holds the rows of both presentations in display order.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffRow {
    /// Original source line, if present.
    pub original: Option<usize>,
    /// Modified source line, if present.
    pub modified: Option<usize>,
    /// Whether this is unchanged under the chosen policy.
    pub equal: bool,
}
/// One contiguous change, addressed in both source coordinates and display rows.
///
/// A [`DiffComparison`] lists its hunks in document order.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffHunk {
    /// Original half-open line range; empty for pure insertion.
    pub original: Range<usize>,
    /// Modified half-open line range; empty for pure deletion.
    pub modified: Range<usize>,
    /// Original byte range, including source terminators.
    pub original_bytes: Range<usize>,
    /// Modified byte range, including source terminators.
    pub modified_bytes: Range<usize>,
    /// Shared aligned row range.
    pub rows: Range<usize>,
    /// Byte range of this change in the unified presentation.
    pub unified_bytes: Range<usize>,
}
/// Immutable products of the same edit script, shared by both presentations.
///
/// Produced by [`compare_lines`]: `rows` are the aligned [`DiffRow`]s and `hunks` the [`DiffHunk`]s a view steps through.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DiffComparison {
    /// Complete aligned rows including unchanged context.
    pub rows: Vec<DiffRow>,
    /// Ordered changes.
    pub hunks: Vec<DiffHunk>,
    /// Original editor row placement.
    pub original_projection: LineProjection,
    /// Modified editor row placement.
    pub modified_projection: LineProjection,
    /// Full-context display text: a `--- original` / `+++ modified` header,
    /// every line prefixed with a space (unchanged), an ASCII `-` (original
    /// only) or `+` (modified only), an `@@ -a,b +c,d @@` heading before each
    /// change, and `\ No newline at end of file` after a last line without one.
    /// This is a view projection, not a patch interchange format.
    pub unified: String,
}
#[derive(Clone, Copy)]
enum Edit {
    Equal,
    Delete,
    Insert,
}
struct Budget<'a> {
    steps: usize,
    limit: usize,
    cancel: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    fn tick(&mut self) -> Result<(), DiffError> {
        self.steps = self.steps.saturating_add(1);
        if (self.cancel)() {
            Err(DiffError::Cancelled)
        } else if self.steps > self.limit {
            Err(DiffError::WorkLimit)
        } else {
            Ok(())
        }
    }
}
fn keys<'a>(
    text: &'a str,
    index: &LineIndex,
    options: &DiffOptions,
    budget: &mut Budget<'_>,
) -> Result<Vec<Cow<'a, str>>, DiffError> {
    (0..index.line_count())
        .map(|i| {
            budget.tick()?;
            let range = index.line_range(i);
            let end = if i + 1 < index.line_count() {
                index.line_start(i + 1)
            } else {
                text.len()
            };
            if options.whitespace == DiffWhitespace::Exact && !options.ignore_line_endings {
                return Ok(Cow::Borrowed(&text[range.start..end]));
            }
            let content = &text[range.clone()];
            let mut key = match options.whitespace {
                DiffWhitespace::Exact => content.to_owned(),
                DiffWhitespace::IgnoreTrailing => content.trim_end_matches([' ', '\t']).to_owned(),
                DiffWhitespace::IgnoreAll => {
                    content.chars().filter(|c| !c.is_whitespace()).collect()
                }
            };
            let ending = &text[range.end..end];
            if options.ignore_line_endings && !ending.is_empty() {
                key.push('\n')
            } else {
                key.push_str(ending)
            }
            Ok(Cow::Owned(key))
        })
        .collect()
}
fn script(
    a: &[Cow<'_, str>],
    b: &[Cow<'_, str>],
    budget: &mut Budget<'_>,
) -> Result<Vec<Edit>, DiffError> {
    let mut prefix = 0;
    while prefix < a.len().min(b.len()) {
        budget.tick()?;
        if a[prefix] != b[prefix] {
            break;
        }
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len().min(b.len()) - prefix {
        budget.tick()?;
        if a[a.len() - 1 - suffix] != b[b.len() - 1 - suffix] {
            break;
        }
        suffix += 1;
    }
    let aa = &a[prefix..a.len() - suffix];
    let bb = &b[prefix..b.len() - suffix];
    let mut middle = Vec::new();
    if aa.is_empty() {
        middle.resize(bb.len(), Edit::Insert)
    } else if bb.is_empty() {
        middle.resize(aa.len(), Edit::Delete)
    } else {
        let n = aa.len() as isize;
        let m = bb.len() as isize;
        let mut trace: Vec<Vec<isize>> = Vec::new();
        let mut stored = 0usize;
        'search: for d in 0..=aa.len() + bb.len() {
            let width = 2 * d + 1;
            stored = stored.saturating_add(width);
            if stored > budget.limit {
                return Err(DiffError::WorkLimit);
            }
            let mut layer = vec![-1; width];
            for k in (-(d as isize)..=d as isize).step_by(2) {
                budget.tick()?;
                let mut x = if d == 0 {
                    0
                } else {
                    let previous = &trace[d - 1];
                    let get = |kk: isize| previous[(kk + (d - 1) as isize) as usize];
                    if k == -(d as isize) || (k != d as isize && get(k - 1) < get(k + 1)) {
                        get(k + 1)
                    } else {
                        get(k - 1) + 1
                    }
                };
                let mut y = x - k;
                while x < n && y < m {
                    budget.tick()?;
                    if aa[x as usize] != bb[y as usize] {
                        break;
                    }
                    x += 1;
                    y += 1;
                }
                layer[(k + d as isize) as usize] = x;
                if x >= n && y >= m {
                    trace.push(layer);
                    let (mut x, mut y) = (n, m);
                    for depth in (1..=d).rev() {
                        let k = x - y;
                        let previous = &trace[depth - 1];
                        let get = |kk: isize| previous[(kk + (depth - 1) as isize) as usize];
                        let previous_k = if k == -(depth as isize)
                            || (k != depth as isize && get(k - 1) < get(k + 1))
                        {
                            k + 1
                        } else {
                            k - 1
                        };
                        let px = get(previous_k);
                        let py = px - previous_k;
                        while x > px && y > py {
                            middle.push(Edit::Equal);
                            x -= 1;
                            y -= 1;
                        }
                        if x == px {
                            middle.push(Edit::Insert);
                            y -= 1;
                        } else {
                            middle.push(Edit::Delete);
                            x -= 1;
                        }
                    }
                    while x > 0 && y > 0 {
                        middle.push(Edit::Equal);
                        x -= 1;
                        y -= 1;
                    }
                    middle.reverse();
                    break 'search;
                }
            }
            trace.push(layer);
        }
    }
    let mut result = vec![Edit::Equal; prefix];
    result.extend(middle);
    result.resize(result.len() + suffix, Edit::Equal);
    Ok(result)
}
fn bytes(index: &LineIndex, range: Range<usize>, len: usize) -> Range<usize> {
    let at = |i| {
        if i < index.line_count() {
            index.line_start(i)
        } else {
            len
        }
    };
    at(range.start)..at(range.end)
}
fn append_line(out: &mut String, prefix: char, text: &str, index: &LineIndex, line: usize) {
    let range = bytes(index, line..line + 1, text.len());
    let content = &text[range];
    if content.is_empty() {
        return;
    }
    out.push(prefix);
    out.push_str(content);
    if !content.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
}
/// Compare two immutable snapshots with cooperative cancellation and bounded work.
/// CRLF and final-newline changes remain visible under the default exact policy.
pub fn compare_lines(
    original: &str,
    modified: &str,
    options: &DiffOptions,
    cancel: &dyn Fn() -> bool,
) -> Result<DiffComparison, DiffError> {
    if original.len().saturating_add(modified.len()) > options.max_bytes {
        return Err(DiffError::InputTooLarge);
    }
    if cancel() {
        return Err(DiffError::Cancelled);
    }
    let left = LineIndex::from_text(original);
    let right = LineIndex::from_text(modified);
    if left.line_count().saturating_add(right.line_count()) > options.max_work {
        return Err(DiffError::WorkLimit);
    }
    let mut budget = Budget {
        steps: 0,
        limit: options.max_work,
        cancel,
    };
    let edits = script(
        &keys(original, &left, options, &mut budget)?,
        &keys(modified, &right, options, &mut budget)?,
        &mut budget,
    )?;
    let (mut rows, mut hunks) = (Vec::new(), Vec::new());
    let (mut a, mut b, mut i) = (0, 0, 0);
    while i < edits.len() {
        budget.tick()?;
        if matches!(edits[i], Edit::Equal) {
            rows.push(DiffRow {
                original: Some(a),
                modified: Some(b),
                equal: true,
            });
            a += 1;
            b += 1;
            i += 1;
        } else {
            let (start_a, start_b, start_row) = (a, b, rows.len());
            while i < edits.len() && !matches!(edits[i], Edit::Equal) {
                match edits[i] {
                    Edit::Delete => a += 1,
                    Edit::Insert => b += 1,
                    _ => {}
                }
                i += 1;
            }
            for offset in 0..(a - start_a).max(b - start_b) {
                rows.push(DiffRow {
                    original: (start_a + offset < a).then_some(start_a + offset),
                    modified: (start_b + offset < b).then_some(start_b + offset),
                    equal: false,
                });
            }
            hunks.push(DiffHunk {
                original: start_a..a,
                modified: start_b..b,
                original_bytes: bytes(&left, start_a..a, original.len()),
                modified_bytes: bytes(&right, start_b..b, modified.len()),
                rows: start_row..rows.len(),
                unified_bytes: 0..0,
            });
        }
    }
    // The edit script names every source line once and in order, so both
    // projections are valid; an identity projection stands in otherwise.
    let original_projection =
        LineProjection::new(rows.iter().map(|r| r.original).collect()).unwrap_or_default();
    let modified_projection =
        LineProjection::new(rows.iter().map(|r| r.modified).collect()).unwrap_or_default();
    let mut unified = String::from("--- original\n+++ modified\n");
    let (mut row, mut hunk) = (0, 0);
    while row < rows.len() {
        budget.tick()?;
        if rows[row].equal {
            // An equal row carries its modified line.
            if let Some(line) = rows[row].modified {
                append_line(&mut unified, ' ', modified, &right, line);
            }
            row += 1;
        } else {
            let change = &mut hunks[hunk];
            let start = unified.len();
            unified.push_str(&format!(
                "@@ -{},{} +{},{} @@\n",
                change.original.start + 1,
                change.original.len(),
                change.modified.start + 1,
                change.modified.len()
            ));
            for line in change.original.clone() {
                append_line(&mut unified, '-', original, &left, line);
            }
            for line in change.modified.clone() {
                append_line(&mut unified, '+', modified, &right, line);
            }
            change.unified_bytes = start..unified.len();
            row = change.rows.end;
            hunk += 1;
        }
    }
    Ok(DiffComparison {
        rows,
        hunks,
        original_projection,
        modified_projection,
        unified,
    })
}
