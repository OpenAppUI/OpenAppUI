//! Hand-written TOML→[`Theme`] parser.
//!
//! A small hand-written recursive-descent parser limited to the TOML
//! productions the theme tokens use. It is hand-written on purpose: the
//! `toml` crate (and `toml_edit` in its default features) pulls `serde`, about
//! twenty crates for a payload the framework controls end to end.
//!
//! # The vocabulary is the token vocabulary
//!
//! [`Theme`] is the token set — color roles + the type / spacing / radius /
//! elevation ramps + the light/dark selector. The parser's TOML vocabulary is
//! exactly those tokens; there are no per-widget-kind tables, so a
//! `[button.hover]` header is an `unknown table` hard error.
//!
//! # Supported TOML subset
//!
//! - **`[theme]`** — the light/dark base selector: `dark = true` seeds the DARK
//!   token set, `dark = false` (the default) the LIGHT set. The base is applied
//!   BEFORE every role/ramp override regardless of source order (no clobber),
//!   so an override on a dark base survives.
//! - **Every other table is the `theme_tokens!` table's** (`theme_tokens.rs`),
//!   which is canonical: the parser reads it, so a token
//!   added there is parsed the day it lands. The shapes, with today's keys:
//!   - **`[colors]`** — one key per colour-role line (its `toml` column), a
//!     hex `#RRGGBB` / `#RRGGBBAA`.
//!   - **A scalar line's `section.key`** — `[typography] font_family`
//!     (string), `[disabled] opacity` and `[muted] opacity` (within `0..=1`).
//!   - **A scale line's `[section]`** — one key per sub-key of the scale's
//!     `theme_scale!` invocation (`theme.rs`), validated by that line's kind:
//!     `positive` (finite, > 0: `[type_scale]`, `[density] row`), `nonneg`
//!     (finite, ≥ 0: `[spacing]`, `[radius]`, `[focus_ring] width`), `finite`
//!     (`[focus_ring] offset`), `millis` (`[motion]` steps, in milliseconds),
//!     `easing` (`[motion] easing`: `linear` / `ease-in` / `ease-out` /
//!     `ease-in-out`), `alpha` (an integer `0..=255`: `[wash] hover` /
//!     `pressed`).
//!   - **A shadow sub-key is a sub-table** — `[elevation.page]` /
//!     `[elevation.drag]` / `[elevation.floating]` / `[elevation.menu]` /
//!     `[elevation.dialog]`, each with `color` (hex), `offset_x` / `offset_y`
//!     (finite), `blur` (finite, non-negative), `spread` (finite). (One level
//!     of dotted-header nesting.)
//! - **Key-value pairs** inside a table: bare-string keys, single-line
//!   string / float / integer / bool values.
//! - **String values** in double quotes; **floats** (`14.0`); **integers**
//!   (`4`, coerced to `f32` where a ramp step expects one); **bools**
//!   (`true` / `false`); **comments** (`# …`); **blank lines**.
//!
//! # Unsupported TOML subset (HARD ERRORS per SD-6 BINDING)
//!
//! Arrays of tables (`[[...]]`), multiline strings, dotted keys at non-header
//! positions, inline tables, hex/octal/binary integer literals, date/time
//! literals, array values, and sub-table headers beyond one level deep.
//!
//! # Unknown fields + removed keys are HARD ERRORS (SD-6 BINDING)
//!
//! A typo (`[colors]\nbackround = "#000"`) or a RETIRED sub-theme key
//! (`[button.hover]`) produces `ThemeError::Parse(line, col, …)` — never
//! silently ignored. Silent misapplication would be a soul-crushing trap
//! (the error-prone-design rule).

use openapp_paint::Color;

use crate::error::ThemeError;
use crate::theme::Theme;
use crate::theme_spec::ThemeSpec;

/// Parse a TOML string into a [`Theme`].
///
/// Returns the parsed Theme on success. Returns [`ThemeError::Parse`] with
/// `(line, col, msg)` on any parse error. `line` and `col` are 1-indexed.
///
/// # Two-phase shape
///
/// The parser tokenizes the file into `(table, key, value)` records — extracting
/// the `[theme].dark` base selector inline — then SEEDS the token set from the
/// selected light/dark base and APPLIES every override onto it. Seeding after
/// tokenization is what lets a `[theme] dark` selector appear anywhere without
/// clobbering earlier overrides. Finally the token set is RE-RESOLVED through
/// [`ThemeSpec::resolve`], so the derived selection fill and its ink always
/// match the (possibly overridden) roles — a plain `primary` override can
/// never leave a stale selection behind.
///
/// Structural errors (malformed headers, unknown tables, missing `=`) surface
/// during tokenization; field errors (unknown keys, type mismatches, malformed
/// colors) surface during the apply phase.
pub fn parse_theme_toml(text: &str) -> Result<Theme, ThemeError> {
    // ── Phase 1 — tokenize into records + extract the light/dark base. ──
    let mut records: Vec<Record> = Vec::new();
    let mut is_dark = false;
    let mut current_table: Option<String> = None;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(header) = parse_table_header(trimmed, line_no)? {
            validate_table_header(&header, line_no)?;
            current_table = Some(header);
            continue;
        }

        // A non-header line must be a key-value pair inside a table.
        let table = current_table.as_deref().ok_or_else(|| {
            ThemeError::Parse(
                line_no,
                col_of_nonblank(raw_line),
                "top-level key-value pairs are not supported; use a [table]".to_string(),
            )
        })?;

        let (key, value) = parse_key_value(raw_line, line_no)?;

        // The `[theme].dark` base selector is consumed HERE (not stored as a
        // record) so seeding can happen before any override is applied. Any
        // OTHER `[theme]` key is a hard error.
        if table == "theme" {
            match key.as_str() {
                "dark" => is_dark = value.as_bool(line_no, 1)?,
                other => {
                    return Err(ThemeError::Parse(
                        line_no,
                        1,
                        format!("unknown field `[theme].{other}` (only `dark` is a valid base selector)"),
                    ));
                }
            }
            continue;
        }

        records.push(Record {
            table: table.to_string(),
            key,
            value,
            line: line_no,
        });
    }

    // ── Phase 2 — seed from the selected base, apply every override. ──
    let mut theme = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    for record in &records {
        apply_field(
            &record.table,
            &record.key,
            &record.value,
            record.line,
            &mut theme,
        )?;
    }

    // ── Phase 3 — resolve the token set (D3): re-derive the button palette
    //    from the final roles so it can never desync from a role override, and
    //    stamp the authoritative light/dark mode bit. ──
    Ok(ThemeSpec::from_roles(theme, is_dark).resolve())
}

/// A tokenized `(table, key, value)` override, deferred to the apply phase so
/// the base can be seeded first.
struct Record {
    table: String,
    key: String,
    value: TomlValue,
    line: usize,
}

/// Strip a trailing `# comment` from a line, honoring `#` only outside a
/// double-quoted string (the parser's quoted-string set is one line, so this
/// loop is straight-line).
pub(super) fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

/// 1-indexed column of the first non-blank character on the line.
pub(super) fn col_of_nonblank(line: &str) -> usize {
    line.char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| i + 1)
        .unwrap_or(1)
}

/// Recognize `[header]` syntax. `Ok(Some(name))` for a well-formed header,
/// `Ok(None)` for a non-header line, `Err` for a malformed `[...]` line.
pub(super) fn parse_table_header(
    trimmed: &str,
    line_no: usize,
) -> Result<Option<String>, ThemeError> {
    if !trimmed.starts_with('[') {
        return Ok(None);
    }
    if trimmed.starts_with("[[") {
        return Err(ThemeError::Parse(
            line_no,
            1,
            "arrays of tables (`[[...]]`) are not supported in v0.1".to_string(),
        ));
    }
    if !trimmed.ends_with(']') {
        return Err(ThemeError::Parse(
            line_no,
            trimmed.len(),
            "unterminated table header; expected closing `]`".to_string(),
        ));
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    if inner.is_empty() {
        return Err(ThemeError::Parse(
            line_no,
            2,
            "empty table header `[]`".to_string(),
        ));
    }
    // Only ASCII alphanumeric + `_` + (at most one) `.` for the sub-table
    // syntax `[elevation.menu]`. Reject deep nesting (more than one dot).
    let dot_count = inner.matches('.').count();
    if dot_count > 1 {
        return Err(ThemeError::Parse(
            line_no,
            1,
            format!("sub-tables beyond one level deep are not supported: `[{inner}]`"),
        ));
    }
    for ch in inner.chars() {
        if !ch.is_ascii_alphanumeric() && ch != '_' && ch != '.' {
            return Err(ThemeError::Parse(
                line_no,
                1,
                format!("invalid character `{ch}` in table header `[{inner}]`"),
            ));
        }
    }
    Ok(Some(inner.to_string()))
}

/// A `[motion]` step: milliseconds, finite and non-negative.
fn motion_ms(
    key: &str,
    ms: f32,
    line: usize,
    col: usize,
) -> Result<std::time::Duration, ThemeError> {
    let ms = validate_nonneg(key, ms, line, col)?;
    Ok(std::time::Duration::from_nanos(
        (f64::from(ms) * 1_000_000.0).round() as u64,
    ))
}

/// Validate the header is a known TOKEN table. Unknown table headers — which
/// now includes every RETIRED sub-theme table (`[button.*]`, `[text_field.*]`,
/// `[dialog]`) — are HARD ERRORS per SD-6 BINDING.
fn validate_table_header(header: &str, line_no: usize) -> Result<(), ThemeError> {
    match header {
        // The mode selector and the colour roles; every other table is one a
        // VALUE line of the `theme_tokens!` table addresses (card w3-26).
        "theme" | "colors" => Ok(()),
        known if crate::theme_tokens::is_value_table(known) => Ok(()),
        other => Err(ThemeError::Parse(
            line_no,
            1,
            format!("unknown table `[{other}]`"),
        )),
    }
}

/// Parse a `key = value` pair from a line.
pub(super) fn parse_key_value(
    raw_line: &str,
    line_no: usize,
) -> Result<(String, TomlValue), ThemeError> {
    let line = strip_comment(raw_line);
    let eq_pos = line.find('=').ok_or_else(|| {
        ThemeError::Parse(
            line_no,
            line.len().max(1),
            "expected `=` in key-value pair".to_string(),
        )
    })?;
    let key = line[..eq_pos].trim().to_string();
    if key.is_empty() {
        return Err(ThemeError::Parse(
            line_no,
            1,
            "empty key on left of `=`".to_string(),
        ));
    }
    // Reject dotted keys (a.b = "c"); sub-table sugar is only allowed in headers.
    if key.contains('.') {
        return Err(ThemeError::Parse(
            line_no,
            1,
            format!("dotted keys are not supported at non-header positions: `{key}`"),
        ));
    }
    let value_str = line[eq_pos + 1..].trim();
    if value_str.is_empty() {
        return Err(ThemeError::Parse(
            line_no,
            eq_pos + 2,
            "missing value after `=`".to_string(),
        ));
    }
    let value = parse_value(value_str, line_no, eq_pos + 2)?;
    Ok((key, value))
}

/// Discriminated union for parsed TOML values.
#[derive(Debug, Clone)]
pub(super) enum TomlValue {
    Str(String),
    Float(f32),
    Int(i64),
    Bool(bool),
}

impl TomlValue {
    /// Interpret as a hex color string (`#RRGGBB` or `#RRGGBBAA`).
    pub(super) fn as_color(&self, line: usize, col: usize) -> Result<Color, ThemeError> {
        let s = match self {
            Self::Str(s) => s,
            _ => {
                return Err(ThemeError::Parse(
                    line,
                    col,
                    format!("expected a hex color string, got {self:?}"),
                ));
            }
        };
        if !s.starts_with('#') {
            return Err(ThemeError::Parse(
                line,
                col,
                format!("color must start with `#`: `{s}`"),
            ));
        }
        let hex = &s[1..];
        if !matches!(hex.len(), 6 | 8) {
            return Err(ThemeError::Parse(
                line,
                col,
                format!("color must be #RRGGBB or #RRGGBBAA: `{s}`"),
            ));
        }
        Color::from_hex(s).map_err(|_| color_parse_err(line, col, s))
    }

    pub(super) fn as_string(&self, line: usize, col: usize) -> Result<String, ThemeError> {
        match self {
            Self::Str(s) => Ok(s.clone()),
            _ => Err(ThemeError::Parse(
                line,
                col,
                format!("expected a string, got {self:?}"),
            )),
        }
    }

    pub(super) fn as_f32(&self, line: usize, col: usize) -> Result<f32, ThemeError> {
        match self {
            Self::Float(v) => Ok(*v),
            Self::Int(v) => Ok(*v as f32),
            _ => Err(ThemeError::Parse(
                line,
                col,
                format!("expected a number, got {self:?}"),
            )),
        }
    }

    fn as_bool(&self, line: usize, col: usize) -> Result<bool, ThemeError> {
        match self {
            Self::Bool(v) => Ok(*v),
            _ => Err(ThemeError::Parse(
                line,
                col,
                format!("expected a bool (`true` / `false`), got {self:?}"),
            )),
        }
    }
}

fn color_parse_err(line: usize, col: usize, raw: &str) -> ThemeError {
    ThemeError::Parse(line, col, format!("malformed color hex digits: `{raw}`"))
}

/// A type-ramp step: must be finite AND strictly positive (a font size is
/// meaningless otherwise). The parser is the trust boundary for adversarial
/// theme bytes.
pub(super) fn validate_positive(
    field: &str,
    v: f32,
    line: usize,
    col: usize,
) -> Result<f32, ThemeError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(ThemeError::Parse(
            line,
            col,
            format!("`{field}` must be a finite, positive number, got `{v}`"),
        ))
    }
}

/// A spacing / radius / blur step: must be finite AND non-negative (a negative
/// inset / radius / blur is nonsensical layout/paint input).
pub(super) fn validate_nonneg(
    field: &str,
    v: f32,
    line: usize,
    col: usize,
) -> Result<f32, ThemeError> {
    if v.is_finite() && v >= 0.0 {
        Ok(v)
    } else {
        Err(ThemeError::Parse(
            line,
            col,
            format!("`{field}` must be a finite, non-negative number, got `{v}`"),
        ))
    }
}

/// A shadow offset / spread: must be FINITE (a negative spread contracts the
/// shadow — allowed — but NaN / ±Inf is adversarial input).
pub(super) fn validate_finite(
    field: &str,
    v: f32,
    line: usize,
    col: usize,
) -> Result<f32, ThemeError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(ThemeError::Parse(
            line,
            col,
            format!("`{field}` must be a finite number, got `{v}`"),
        ))
    }
}

/// Parse a single value literal (string / float / int / bool).
fn parse_value(s: &str, line: usize, col: usize) -> Result<TomlValue, ThemeError> {
    if s.starts_with('{') {
        return Err(ThemeError::Parse(
            line,
            col,
            "inline tables are not supported in v0.1".to_string(),
        ));
    }
    if s.starts_with('[') {
        return Err(ThemeError::Parse(
            line,
            col,
            "array values are not supported in v0.1".to_string(),
        ));
    }
    // String literal.
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let inner = &rest[..end];
            let after = rest[end + 1..].trim();
            if !after.is_empty() {
                return Err(ThemeError::Parse(
                    line,
                    col,
                    format!("trailing junk after string value: `{after}`"),
                ));
            }
            if rest.starts_with("\"\"") {
                return Err(ThemeError::Parse(
                    line,
                    col,
                    "multiline strings (`\"\"\"...\"\"\"`) are not supported in v0.1".to_string(),
                ));
            }
            return Ok(TomlValue::Str(inner.to_string()));
        }
        return Err(ThemeError::Parse(
            line,
            col,
            "unterminated string literal (no closing `\"`)".to_string(),
        ));
    }
    // Bool literal.
    if s == "true" {
        return Ok(TomlValue::Bool(true));
    }
    if s == "false" {
        return Ok(TomlValue::Bool(false));
    }
    // Number — try float first (anything with a `.`) then int.
    if s.contains('.') {
        let v = s
            .parse::<f32>()
            .map_err(|_| ThemeError::Parse(line, col, format!("malformed float: `{s}`")))?;
        // `f32::parse` SATURATES out-of-range magnitudes to `±Inf` (and a
        // dotted `NaN`-ish literal could parse to NaN). A non-finite value must
        // never enter the Theme — reject it here with a clear diagnostic.
        if !v.is_finite() {
            return Err(ThemeError::Parse(
                line,
                col,
                format!("non-finite number is not allowed: `{s}`"),
            ));
        }
        return Ok(TomlValue::Float(v));
    }
    if s.starts_with("0x") || s.starts_with("0o") || s.starts_with("0b") {
        return Err(ThemeError::Parse(
            line,
            col,
            format!("hex/octal/binary integer literals are not supported: `{s}`"),
        ));
    }
    s.parse::<i64>()
        .map(TomlValue::Int)
        .map_err(|_| ThemeError::Parse(line, col, format!("malformed integer: `{s}`")))
}

/// Apply a parsed `(table, key, value)` override onto the seeded [`Theme`].
/// Unknown `(table, key)` combinations are HARD ERRORS per SD-6 BINDING.
///
/// The dispatch names no token: a colour key goes through the
/// role lines' setters, every other address through the value lines' slots.
fn apply_field(
    table: &str,
    key: &str,
    value: &TomlValue,
    line: usize,
    theme: &mut Theme,
) -> Result<(), ThemeError> {
    // The value column reports as col=1 of the line (we don't carry the precise
    // post-`=` column through this layer; line + table + key already give strong
    // diagnostics).
    let col = 1;
    // [colors] — every colour role, by its field name: the `toml` column of its
    // line in the `theme_tokens!` table (card w3-26; was one hand arm per role
    // here). A key no role answers to falls through to the unknown-key error.
    if table == "colors" {
        if let Some(set) = crate::theme_tokens::color_setter(key) {
            set(theme, value.as_color(line, col)?);
            return Ok(());
        }
    }
    // Every VALUE token — the font family, each scale's sub-keys (a shadow as
    // its own `[elevation.<preset>]` sub-table), the two opacities — by the
    // `toml` column of its line (card w3-26; was one hand arm per sub-key
    // here). The slot carries the KIND of value the file may write there.
    if let Some(slot) = crate::theme_tokens::value_slot(theme, table, key) {
        return apply_slot(slot, &format!("{table}.{key}"), value, line, col);
    }
    // Unknown field. HARD ERROR per SD-6 BINDING unknown-field policy.
    Err(ThemeError::Parse(
        line,
        col,
        format!("unknown field `[{table}].{key}`"),
    ))
}

/// Validate `value` as the slot's KIND and write it: the one
/// place the file's value rules live, naming no token.
fn apply_slot(
    slot: crate::theme_tokens::TokenSlot<'_>,
    field: &str,
    value: &TomlValue,
    line: usize,
    col: usize,
) -> Result<(), ThemeError> {
    use crate::theme_tokens::TokenSlot;
    match slot {
        TokenSlot::Positive(v) => {
            *v = validate_positive(field, value.as_f32(line, col)?, line, col)?
        }
        TokenSlot::NonNeg(v) => *v = validate_nonneg(field, value.as_f32(line, col)?, line, col)?,
        TokenSlot::Finite(v) => *v = validate_finite(field, value.as_f32(line, col)?, line, col)?,
        TokenSlot::Unit(v) => {
            let x = value.as_f32(line, col)?;
            if !(x.is_finite() && (0.0..=1.0).contains(&x)) {
                return Err(ThemeError::Parse(
                    line,
                    col,
                    format!("`{field}` must be a number within 0..=1, got `{x}`"),
                ));
            }
            *v = x;
        }
        TokenSlot::Millis(d) => *d = motion_ms(field, value.as_f32(line, col)?, line, col)?,
        TokenSlot::Easing(e) => {
            let name = value.as_string(line, col)?;
            *e = crate::MotionEasing::from_toml_name(&name).ok_or_else(|| {
                ThemeError::Parse(
                    line,
                    col,
                    format!(
                        "{field}: unknown easing {name:?} (linear, ease-in, ease-out, ease-in-out)"
                    ),
                )
            })?;
        }
        TokenSlot::Alpha(a) => {
            *a = match value {
                TomlValue::Int(v) => u8::try_from(*v).ok(),
                _ => None,
            }
            .ok_or_else(|| {
                ThemeError::Parse(
                    line,
                    col,
                    format!("`{field}` must be an integer alpha within 0..=255, got {value:?}"),
                )
            })?;
        }
        TokenSlot::Colour(c) => *c = value.as_color(line, col)?,
        TokenSlot::Text(s) => *s = value.as_string(line, col)?,
        // A shadow is a sub-table (`[elevation.<preset>]`), never a value —
        // `value_slot` answers its KEYS, so this is an unknown field.
        TokenSlot::Shadow(_) => {
            return Err(ThemeError::Parse(
                line,
                col,
                format!("unknown field `[{field}]`"),
            ));
        }
    }
    Ok(())
}
