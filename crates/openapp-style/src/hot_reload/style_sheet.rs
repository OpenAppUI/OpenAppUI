//! Hot-reloaded [`Styleable`] slots: a style FILE whose tables feed a widget's
//! style slots, live.
//!
//! [`watched_style`] watches a style file (the pipeline of the other
//! producers, shared per file); [`WatchedStyle::apply`] writes each slot the
//! file declares into a widget through [`write_style_slot`] — the one write
//! path every builder uses, support checks included. Each declared field is a
//! projection of the watched file ([`MaybeSignal::map`]), so a save repaints or
//! re-measures the widget like any bound signal's `set()`.
//!
//! # The file
//!
//! ```toml
//! [base]                    # also [hover] [focus] [active] [selected] [disabled]
//! background = "surface"    # a theme colour key (the theme file's [colors] keys), or "#rrggbb[aa]"
//! color = "on_background"
//! font_size = "body"        # a type step (caption / small / body / title / heading), or px
//! font_weight = "semi_bold" # thin … black, or 100 … 900
//! padding = "md"            # a spacing step (xs / sm / md / lg / xl), or px — every side
//! corner_radius = "lg"      # a radius step (sm / md / lg / xl), or px
//! cursor = "pointer"        # [base] only, like `.cursor(..)`
//!
//! [base.border]             # also .shadow / .outline / .padding (per side)
//! width = 1
//! color = "#d0d0d0"
//! ```
//!
//! Unknown tables and keys are hard errors (the theme file's rule). A
//! `background` is a colour; paints (gradients) stay in code.
//!
//! # The declared field set is fixed when the sheet is applied
//!
//! A slot's fields are `Option`s, and an `Option` is not reactive, so
//! [`WatchedStyle::apply`] declares the fields the file declares AT THAT
//! MOMENT. A save changes their values live; a field added later applies at the
//! next `apply` (a rebuild of the widget), and a field removed later keeps the
//! value it last showed. A save that changes the declared fields therefore
//! requests a UI rebuild (`openapp_async::hot_reload::request_rebuild`): a
//! window body that applied the sheet runs again, so its widgets take the new
//! field set with no restart.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use openapp_geo::Point;
use openapp_signals::{MaybeSignal, ReadSignal};

use super::toml_parser::{
    col_of_nonblank, parse_key_value, parse_table_header, strip_comment, validate_finite,
    validate_nonneg, validate_positive, TomlValue,
};
use super::{watch_asset, AssetKind, Dedup};
use crate::error::{AssetError, ThemeError};
use crate::style_slots::write_style_slot;
use crate::{
    Border, BorderStyle, CursorIcon, FontSize, FontStyle, FontWeight, Outline, ShadowStyle,
    Spacing, SpacingInsets, SpacingStep, Style, StyleProps, StyleTarget, Styleable, TextAlign,
    TextDecoration, TextTransform, Theme, ThemeColor, TypeStep,
};

/// Returns a [`WatchedStyle`] over the style file at `path`: apply it to a
/// widget with [`WatchedStyle::apply`], and every save restyles that widget.
///
/// Same watch pipeline and lifetime as the other producers: the watch is
/// shared per file and stops when the last widget (or handle) using it is
/// gone. A save that fails to parse keeps the prior sheet, with a
/// `hot_reload::asset_decode_error` trace + `log::error!`.
///
/// # Errors
///
/// - [`AssetError::NotFound`] / [`AssetError::Io`] if the file cannot be read.
/// - [`AssetError::Parse`] (`line:col: message`) if it does not parse; no
///   watch is started.
/// - [`AssetError::WatcherInit`] if the notify watcher fails to initialize.
pub fn watched_style<P: AsRef<Path>>(path: P) -> Result<WatchedStyle, AssetError> {
    // The declared fields of the last good parse: a save that changes them
    // cannot reach already-applied widgets (module note), so it requests a
    // rebuild of the window bodies that applied the sheet.
    let shape = RefCell::new(None);
    let sheet = watch_asset(
        path.as_ref().to_path_buf(),
        AssetKind::Style,
        Dedup::PerFile,
        move |bytes| {
            let text = std::str::from_utf8(bytes)
                .map_err(|e| AssetError::Parse(format!("a style file is UTF-8 text: {e}")))?;
            let sheet = parse_style_sheet(text).map_err(|e| AssetError::Parse(e.to_string()))?;
            let next = sheet.shape();
            let mut last = shape.borrow_mut();
            if last.as_ref().is_some_and(|previous| *previous != next) {
                openapp_async::hot_reload::request_rebuild();
            }
            *last = Some(next);
            Ok(Rc::new(sheet))
        },
    )?;
    Ok(WatchedStyle {
        sheet: sheet.read_only(),
    })
}

/// A watched style file (see [`watched_style`]). Cheap to clone: clones share
/// the one watch.
#[derive(Clone)]
pub struct WatchedStyle {
    sheet: ReadSignal<Rc<StyleSheet>>,
}

impl WatchedStyle {
    /// Write every slot the file declares into `widget`, each declared field a
    /// live projection of the file. The fields declared are the file's NOW
    /// (module note); later saves change their values.
    ///
    /// # Panics
    ///
    /// Like the builders: when `widget` does not support a declared state slot
    /// or box property (`[hover]` on a widget without hover, a `border` on a
    /// widget that paints none), or when a state slot declares `cursor`.
    pub fn apply<W: Styleable>(&self, mut widget: W) -> W {
        let bound = self.sheet.peek();
        for (slot, style) in &bound.slots {
            let mut props = follow(&self.sheet, *slot, style);
            if slot.is_none()
                && let Some(cursor) = bound.cursor
            {
                props.cursor = Some(
                    MaybeSignal::from(self.sheet.clone())
                        .map(move |sheet: Rc<StyleSheet>| sheet.cursor.unwrap_or(cursor)),
                );
            }
            write_style_slot(&mut widget, *slot, props);
        }
        widget
    }
}

impl core::fmt::Debug for WatchedStyle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WatchedStyle")
            .field("sheet", &self.sheet.peek())
            .finish()
    }
}

/// A parsed style file: one [`Style`] per declared slot (`None` = the base),
/// in file order, plus the base's `cursor`.
#[derive(Clone, Debug, Default)]
pub(crate) struct StyleSheet {
    slots: Vec<(Option<StyleTarget>, Style)>,
    cursor: Option<CursorIcon>,
}

/// The fields a sheet declares, per slot, and whether it declares `cursor`.
type Shape = (Vec<(Option<StyleTarget>, Vec<&'static str>)>, bool);

impl StyleSheet {
    fn style(&self, slot: Option<StyleTarget>) -> Option<&Style> {
        self.slots
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, style)| style)
    }

    /// Which fields this sheet declares (see [`Shape`]).
    fn shape(&self) -> Shape {
        let slots = self
            .slots
            .iter()
            .map(|(slot, style)| (*slot, declared_fields(style)))
            .collect();
        (slots, self.cursor.is_some())
    }
}

macro_rules! style_declared_fields {
    (context { $style:expr }
     fields { $(($field:ident: $($rest:tt)*))* }
     computed_companions $companions:tt
     props_only $only:tt) => {{
        let mut fields = Vec::new();
        $( if $style.$field.is_some() { fields.push(stringify!($field)); } )*
        fields
    }};
}

/// The names of the fields `style` declares, from the one field table.
fn declared_fields(style: &Style) -> Vec<&'static str> {
    crate::style_fields::with_style_fields!(style_declared_fields; style)
}

macro_rules! style_props_follow {
    (context { $sheet:expr, $slot:expr, $bound:expr }
     fields { $(($field:ident: $decl:ty => $computed:ty; $($rest:tt)*))* }
     computed_companions $companions:tt
     props_only $only:tt) => {{
        let mut props = StyleProps::default();
        $(
            if let Some(initial) = $bound.$field.clone() {
                let slot = $slot;
                let last = std::cell::RefCell::new(initial);
                props.$field = Some(MaybeSignal::from($sheet.clone()).map(
                    move |sheet: Rc<StyleSheet>| -> $decl {
                        if let Some(value) = sheet.style(slot).and_then(|style| style.$field.clone()) {
                            *last.borrow_mut() = value;
                        }
                        last.borrow().clone()
                    },
                ));
            }
        )*
        props
    }};
}

/// The reactive declaration of one slot: every field `bound` declares, as a
/// projection of the sheet. Once a save drops the field, it keeps the value it
/// last read (module note). Generated from the one field table, so no field is
/// missed.
fn follow(
    sheet: &ReadSignal<Rc<StyleSheet>>,
    slot: Option<StyleTarget>,
    bound: &Style,
) -> StyleProps {
    crate::style_fields::with_style_fields!(style_props_follow; sheet, slot, bound)
}

// ─────────────────────────────────────────────────────────────────────────
// The parser
// ─────────────────────────────────────────────────────────────────────────

/// The slot a `[name]` table declares: `base`, or a state slot by its builder
/// name without `_style` (`hover`, `focus`, `active`, `selected`, `disabled`).
fn slot_by_name(name: &str) -> Option<Option<StyleTarget>> {
    if name == "base" {
        return Some(None);
    }
    StyleTarget::all()
        .iter()
        .find(|target| target.name().strip_suffix("_style") == Some(name))
        .map(|target| Some(*target))
}

/// The compound fields a `[slot.part]` sub-table declares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Border,
    Shadow,
    Outline,
    Padding,
}

const PARTS: &[(&str, Part)] = &[
    ("border", Part::Border),
    ("shadow", Part::Shadow),
    ("outline", Part::Outline),
    ("padding", Part::Padding),
];

/// One slot while it is being read: the scalar fields land on `style`
/// directly, the sub-tables collect their keys until the end of the file.
#[derive(Default)]
struct Draft {
    style: Style,
    /// `(key, value, line, col)` per sub-table, in file order.
    parts: Vec<(Part, String, TomlValue, usize, usize)>,
    /// Where `[slot.padding]` was opened, to refuse it beside `padding = …`.
    padding_table: Option<usize>,
}

/// Parse a style file. Errors carry `(line, col, message)` like the theme
/// file's.
pub(crate) fn parse_style_sheet(text: &str) -> Result<StyleSheet, ThemeError> {
    let mut drafts: Vec<(Option<StyleTarget>, Draft)> = Vec::new();
    let mut cursor = None;
    // (slot index into `drafts`, the sub-table being read)
    let mut current: Option<(usize, Option<Part>)> = None;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = strip_comment(raw_line).trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(header) = parse_table_header(trimmed, line_no)? {
            let (slot_name, part_name) = match header.split_once('.') {
                Some((slot, part)) => (slot, Some(part)),
                None => (header.as_str(), None),
            };
            let slot = slot_by_name(slot_name).ok_or_else(|| {
                    ThemeError::Parse(line_no, 1, format!(
                        "unknown table `[{header}]` (a slot: base, hover, focus, active, selected, disabled)"
                    ))
                })?;
            let part = match part_name {
                None => None,
                Some(name) => Some(
                    PARTS
                        .iter()
                        .find(|(n, _)| *n == name)
                        .map(|(_, p)| *p)
                        .ok_or_else(|| {
                            ThemeError::Parse(
                                line_no,
                                1,
                                format!(
                            "unknown table `[{header}]` (a part: border, shadow, outline, padding)"
                        ),
                            )
                        })?,
                ),
            };
            let index = match drafts.iter().position(|(s, _)| *s == slot) {
                Some(index) => index,
                None => {
                    drafts.push((slot, Draft::default()));
                    drafts.len() - 1
                }
            };
            if part == Some(Part::Padding) {
                let draft = &mut drafts[index].1;
                if draft.style.padding.is_some() {
                    return Err(padding_twice(line_no, slot_name));
                }
                draft.padding_table = Some(line_no);
            }
            current = Some((index, part));
            continue;
        }

        let (index, part) = current.ok_or_else(|| {
            ThemeError::Parse(
                line_no,
                col_of_nonblank(raw_line),
                "top-level key-value pairs are not supported; use a [slot] table".to_string(),
            )
        })?;
        let (key, value) = parse_key_value(raw_line, line_no)?;
        let col = raw_line.find('=').map_or(1, |eq| eq + 2);
        let (slot, draft) = &mut drafts[index];
        let slot_name = slot_name(*slot);
        match part {
            Some(part) => draft.parts.push((part, key, value, line_no, col)),
            None if key == "cursor" => {
                if slot.is_some() {
                    return Err(ThemeError::Parse(line_no, 1, format!(
                        "`cursor` is a [base] property (a state slot's cursor is never read), found in `[{slot_name}]`"
                    )));
                }
                cursor = Some(named(CURSORS, &value, "cursor", line_no, col)?);
            }
            None => {
                if key == "padding" && draft.padding_table.is_some() {
                    return Err(padding_twice(line_no, slot_name));
                }
                scalar(&mut draft.style, slot_name, &key, &value, line_no, col)?;
            }
        }
    }

    let mut slots = Vec::with_capacity(drafts.len());
    for (slot, draft) in drafts {
        let Draft {
            mut style, parts, ..
        } = draft;
        for part in [Part::Border, Part::Shadow, Part::Outline, Part::Padding] {
            let keys: Vec<_> = parts
                .iter()
                .filter(|(p, ..)| *p == part)
                .map(|(_, key, value, line, col)| (key.as_str(), value, *line, *col))
                .collect();
            if !keys.is_empty() {
                compound(&mut style, slot_name(slot), part, &keys)?;
            }
        }
        slots.push((slot, style));
    }
    Ok(StyleSheet { slots, cursor })
}

fn slot_name(slot: Option<StyleTarget>) -> &'static str {
    slot.map_or("base", |target| target.name().trim_end_matches("_style"))
}

fn padding_twice(line: usize, slot: &str) -> ThemeError {
    ThemeError::Parse(
        line,
        1,
        format!("`[{slot}]` declares padding twice (`padding = …` and `[{slot}.padding]`)"),
    )
}

/// One `key = value` of a `[slot]` table onto its [`Style`] field.
fn scalar(
    style: &mut Style,
    slot: &str,
    key: &str,
    v: &TomlValue,
    line: usize,
    col: usize,
) -> Result<(), ThemeError> {
    match key {
        "color" => style.color = Some(color(v, line, col)?),
        "background" => style.background = Some(crate::Background::Color(color(v, line, col)?)),
        "wash" => style.wash = Some(color(v, line, col)?),
        "font_family" => style.font_family = Some(v.as_string(line, col)?),
        "font_size" => {
            style.font_size = Some(match v {
                TomlValue::Str(_) => FontSize::Step(named(TYPE_STEPS, v, key, line, col)?),
                _ => FontSize::Px(validate_positive(key, v.as_f32(line, col)?, line, col)?),
            })
        }
        "font_weight" => {
            style.font_weight = Some(match v {
                TomlValue::Int(n) if n % 100 == 0 && (100..=900).contains(n) => {
                    WEIGHTS[usize::try_from(n / 100 - 1).unwrap_or(0)].1
                }
                TomlValue::Int(n) => {
                    return Err(ThemeError::Parse(
                        line,
                        col,
                        format!("`font_weight` as a number is 100, 200, … 900, got `{n}`"),
                    ));
                }
                _ => named(WEIGHTS, v, key, line, col)?,
            })
        }
        "font_style" => style.font_style = Some(named(FONT_STYLES, v, key, line, col)?),
        "text_align" => style.text_align = Some(named(ALIGNS, v, key, line, col)?),
        "line_height" => {
            style.line_height = Some(validate_positive(key, v.as_f32(line, col)?, line, col)?)
        }
        "letter_spacing" => {
            style.letter_spacing = Some(validate_finite(key, v.as_f32(line, col)?, line, col)?)
        }
        "word_spacing" => {
            style.word_spacing = Some(validate_finite(key, v.as_f32(line, col)?, line, col)?)
        }
        "text_decoration" => style.text_decoration = Some(named(DECORATIONS, v, key, line, col)?),
        "text_transform" => style.text_transform = Some(named(TRANSFORMS, v, key, line, col)?),
        "text_kind" => style.text_kind = Some(named(TEXT_KINDS, v, key, line, col)?),
        "padding" => {
            let side = spacing(v, key, line, col)?;
            style.padding = Some(SpacingInsets {
                top: side,
                right: side,
                bottom: side,
                left: side,
            });
        }
        "corner_radius" => {
            style.corner_radius = Some(match v {
                TomlValue::Str(_) => crate::Radius::Step(named(RADIUS_STEPS, v, key, line, col)?),
                _ => crate::Radius::Px(validate_nonneg(key, v.as_f32(line, col)?, line, col)?),
            })
        }
        "opacity" => {
            let opacity = v.as_f32(line, col)?;
            if !(opacity.is_finite() && (0.0..=1.0).contains(&opacity)) {
                return Err(ThemeError::Parse(
                    line,
                    col,
                    format!("`opacity` is a number in 0 … 1, got `{opacity}`"),
                ));
            }
            style.opacity = Some(opacity);
        }
        "border" | "shadow" | "outline" => {
            return Err(ThemeError::Parse(
                line,
                1,
                format!("`{key}` is a table: write it as `[{slot}.{key}]`"),
            ));
        }
        other => {
            return Err(ThemeError::Parse(
                line,
                1,
                format!("unknown field `[{slot}].{other}`"),
            ));
        }
    }
    Ok(())
}

/// The keys of one `[slot.part]` sub-table onto its [`Style`] field.
fn compound(
    style: &mut Style,
    slot: &str,
    part: Part,
    keys: &[(&str, &TomlValue, usize, usize)],
) -> Result<(), ThemeError> {
    let name = PARTS
        .iter()
        .find(|(_, p)| *p == part)
        .map_or("", |(n, _)| n);
    let allowed: &[&str] = match part {
        Part::Border => &["width", "color", "style"],
        Part::Shadow => &["color", "offset_x", "offset_y", "blur", "spread"],
        Part::Outline => &["color", "width", "offset"],
        Part::Padding => &["top", "right", "bottom", "left"],
    };
    if let Some((key, _, line, _)) = keys.iter().find(|(k, ..)| !allowed.contains(k)) {
        return Err(ThemeError::Parse(
            *line,
            1,
            format!("unknown field `[{slot}.{name}].{key}`"),
        ));
    }
    let get = |key: &str| keys.iter().rev().find(|(k, ..)| *k == key);
    let required = |key: &str| {
        get(key).ok_or_else(|| {
            let line = keys.first().map_or(1, |(_, _, line, _)| *line);
            ThemeError::Parse(line, 1, format!("`[{slot}.{name}]` needs `{key}`"))
        })
    };
    let number = |key: &str,
                  check: fn(&str, f32, usize, usize) -> Result<f32, ThemeError>|
     -> Result<f32, ThemeError> {
        match get(key) {
            Some((_, v, line, col)) => check(key, v.as_f32(*line, *col)?, *line, *col),
            None => Ok(0.0),
        }
    };
    match part {
        Part::Border => {
            let (_, width, line, col) = required("width")?;
            let (_, ink, cline, ccol) = required("color")?;
            style.border = Some(Border {
                width: validate_nonneg("width", width.as_f32(*line, *col)?, *line, *col)?,
                color: color(ink, *cline, *ccol)?,
                style: match get("style") {
                    Some((_, v, line, col)) => named(BORDER_STYLES, v, "style", *line, *col)?,
                    None => BorderStyle::Solid,
                },
            });
        }
        Part::Shadow => {
            let (_, ink, line, col) = required("color")?;
            style.shadow = Some(ShadowStyle {
                color: color(ink, *line, *col)?,
                offset: Point::new(
                    number("offset_x", validate_finite)?,
                    number("offset_y", validate_finite)?,
                ),
                blur: number("blur", validate_nonneg)?,
                spread: number("spread", validate_finite)?,
            });
        }
        Part::Outline => {
            let (_, width, line, col) = required("width")?;
            let (_, ink, cline, ccol) = required("color")?;
            style.outline = Some(Outline {
                width: validate_nonneg("width", width.as_f32(*line, *col)?, *line, *col)?,
                color: color(ink, *cline, *ccol)?,
                offset: number("offset", validate_finite)?,
            });
        }
        Part::Padding => {
            let side = |key: &str| match get(key) {
                Some((_, v, line, col)) => spacing(v, key, *line, *col),
                None => Ok(Spacing::ZERO),
            };
            style.padding = Some(SpacingInsets {
                top: side("top")?,
                right: side("right")?,
                bottom: side("bottom")?,
                left: side("left")?,
            });
        }
    }
    Ok(())
}

/// A colour: `#rrggbb[aa]`, or a theme colour key (the theme file's `[colors]`
/// keys) — the role, so it follows the theme.
fn color(v: &TomlValue, line: usize, col: usize) -> Result<ThemeColor, ThemeError> {
    if let TomlValue::Str(s) = v
        && !s.starts_with('#')
    {
        return Theme::TOKENS
            .iter()
            .find(|desc| desc.toml == Some(("colors", s.as_str())))
            .and_then(|desc| desc.role)
            .map(ThemeColor::Role)
            .ok_or_else(|| {
                ThemeError::Parse(
                    line,
                    col,
                    format!(
                        "unknown colour `{s}` (a theme colour key such as `primary`, or `#rrggbb`)"
                    ),
                )
            });
    }
    Ok(ThemeColor::Literal(v.as_color(line, col)?))
}

/// A length on the spacing ramp: a step name, or logical pixels.
fn spacing(v: &TomlValue, key: &str, line: usize, col: usize) -> Result<Spacing, ThemeError> {
    match v {
        TomlValue::Str(_) => Ok(Spacing::Step(named(SPACING_STEPS, v, key, line, col)?)),
        _ => Ok(Spacing::Px(validate_nonneg(
            key,
            v.as_f32(line, col)?,
            line,
            col,
        )?)),
    }
}

/// A name from `table`, or an error listing the valid names.
fn named<T: Copy>(
    table: &[(&str, T)],
    v: &TomlValue,
    key: &str,
    line: usize,
    col: usize,
) -> Result<T, ThemeError> {
    let name = v.as_string(line, col)?;
    table
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, value)| *value)
        .ok_or_else(|| {
            let names: Vec<&str> = table.iter().map(|(n, _)| *n).collect();
            ThemeError::Parse(
                line,
                col,
                format!("`{key}` is one of {}, got `{name}`", names.join(", ")),
            )
        })
}

const TYPE_STEPS: &[(&str, TypeStep)] = &[
    ("caption", TypeStep::Caption),
    ("small", TypeStep::Small),
    ("body", TypeStep::Body),
    ("title", TypeStep::Title),
    ("heading", TypeStep::Heading),
];
const RADIUS_STEPS: &[(&str, crate::RadiusStep)] = &[
    ("sm", crate::RadiusStep::Sm),
    ("md", crate::RadiusStep::Md),
    ("lg", crate::RadiusStep::Lg),
    ("xl", crate::RadiusStep::Xl),
];
const SPACING_STEPS: &[(&str, SpacingStep)] = &[
    ("xs", SpacingStep::Xs),
    ("sm", SpacingStep::Sm),
    ("md", SpacingStep::Md),
    ("lg", SpacingStep::Lg),
    ("xl", SpacingStep::Xl),
];
/// In weight order: a number `n` is entry `n / 100 - 1`.
const WEIGHTS: &[(&str, FontWeight)] = &[
    ("thin", FontWeight::Thin),
    ("extra_light", FontWeight::ExtraLight),
    ("light", FontWeight::Light),
    ("regular", FontWeight::Regular),
    ("medium", FontWeight::Medium),
    ("semi_bold", FontWeight::SemiBold),
    ("bold", FontWeight::Bold),
    ("extra_bold", FontWeight::ExtraBold),
    ("black", FontWeight::Black),
];
const FONT_STYLES: &[(&str, FontStyle)] =
    &[("normal", FontStyle::Normal), ("italic", FontStyle::Italic)];
const ALIGNS: &[(&str, TextAlign)] = &[
    ("start", TextAlign::Start),
    ("center", TextAlign::Center),
    ("end", TextAlign::End),
    ("justify", TextAlign::Justify),
];
const DECORATIONS: &[(&str, TextDecoration)] = &[
    ("none", TextDecoration::None),
    ("underline", TextDecoration::Underline),
    ("strikethrough", TextDecoration::Strikethrough),
];
const TRANSFORMS: &[(&str, TextTransform)] = &[
    ("none", TextTransform::None),
    ("uppercase", TextTransform::Uppercase),
    ("lowercase", TextTransform::Lowercase),
    ("capitalize", TextTransform::Capitalize),
];
const TEXT_KINDS: &[(&str, openapp_paint::TextKind)] = &[
    ("label", openapp_paint::TextKind::Label),
    ("content", openapp_paint::TextKind::Content),
];
const BORDER_STYLES: &[(&str, BorderStyle)] = &[
    ("solid", BorderStyle::Solid),
    ("dashed", BorderStyle::Dashed),
    ("dotted", BorderStyle::Dotted),
];
const CURSORS: &[(&str, CursorIcon)] = &[
    ("default", CursorIcon::Default),
    ("pointer", CursorIcon::Pointer),
    ("i_beam", CursorIcon::IBeam),
    ("crosshair", CursorIcon::Crosshair),
    ("e_resize", CursorIcon::EResize),
    ("n_resize", CursorIcon::NResize),
    ("ne_resize", CursorIcon::NeResize),
    ("nw_resize", CursorIcon::NwResize),
    ("s_resize", CursorIcon::SResize),
    ("se_resize", CursorIcon::SeResize),
    ("sw_resize", CursorIcon::SwResize),
    ("w_resize", CursorIcon::WResize),
    ("ew_resize", CursorIcon::EwResize),
    ("ns_resize", CursorIcon::NsResize),
    ("nesw_resize", CursorIcon::NeswResize),
    ("nwse_resize", CursorIcon::NwseResize),
    ("move", CursorIcon::Move),
    ("grabbing", CursorIcon::Grabbing),
    ("not_allowed", CursorIcon::NotAllowed),
    ("help", CursorIcon::Help),
    ("wait", CursorIcon::Wait),
    ("progress", CursorIcon::Progress),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorRole;
    use openapp_paint::Color;

    fn parse(text: &str) -> StyleSheet {
        parse_style_sheet(text).unwrap_or_else(|e| panic!("parse failed: {e}"))
    }

    fn error(text: &str) -> (usize, String) {
        match parse_style_sheet(text) {
            Err(ThemeError::Parse(line, _, message)) => (line, message),
            Err(other) => panic!("expected a parse error, got {other:?}"),
            Ok(sheet) => panic!("expected a parse error, got {sheet:?}"),
        }
    }

    #[test]
    fn every_scalar_field_reads_into_its_slot() {
        let sheet = parse(
            r##"
            # a comment
            [base]
            color = "on_primary"
            background = "#102030"
            wash = "primary"
            font_family = "Inter"
            font_size = "body"
            font_weight = 600
            font_style = "italic"
            text_align = "center"
            line_height = 1.4
            letter_spacing = -0.5
            word_spacing = 2
            text_decoration = "underline"
            text_transform = "uppercase"
            text_kind = "content"
            padding = "md"
            corner_radius = 8
            opacity = 0.5
            cursor = "pointer"

            [hover]
            font_size = 15
            font_weight = "bold"
            "##,
        );
        let base = sheet.style(None).expect("base");
        assert_eq!(base.color, Some(ThemeColor::Role(ColorRole::OnPrimary)));
        assert!(matches!(
            base.background,
            Some(crate::Background::Color(ThemeColor::Literal(c))) if c == Color::rgb(0x10, 0x20, 0x30)
        ));
        assert_eq!(base.wash, Some(ThemeColor::Role(ColorRole::Primary)));
        assert_eq!(base.font_family.as_deref(), Some("Inter"));
        assert_eq!(base.font_size, Some(FontSize::Step(TypeStep::Body)));
        assert_eq!(base.font_weight, Some(FontWeight::SemiBold));
        assert_eq!(base.font_style, Some(FontStyle::Italic));
        assert_eq!(base.text_align, Some(TextAlign::Center));
        assert_eq!(base.line_height, Some(1.4));
        assert_eq!(base.letter_spacing, Some(-0.5));
        assert_eq!(base.word_spacing, Some(2.0));
        assert_eq!(base.text_decoration, Some(TextDecoration::Underline));
        assert_eq!(base.text_transform, Some(TextTransform::Uppercase));
        assert_eq!(base.text_kind, Some(openapp_paint::TextKind::Content));
        let md = Spacing::Step(SpacingStep::Md);
        assert_eq!(
            base.padding,
            Some(SpacingInsets {
                top: md,
                right: md,
                bottom: md,
                left: md
            })
        );
        assert_eq!(base.corner_radius, Some(crate::Radius::Px(8.0)));
        assert_eq!(base.opacity, Some(0.5));
        assert_eq!(sheet.cursor, Some(CursorIcon::Pointer));

        let hover = sheet.style(Some(StyleTarget::Hover)).expect("hover");
        assert_eq!(hover.font_size, Some(FontSize::Px(15.0)));
        assert_eq!(hover.font_weight, Some(FontWeight::Bold));
        assert_eq!(hover.color, None, "an undeclared field stays unset");
        assert!(
            sheet.style(Some(StyleTarget::Focus)).is_none(),
            "an undeclared slot is absent"
        );
    }

    #[test]
    fn sub_tables_build_the_compound_fields() {
        let sheet = parse(
            r##"
            [base.border]
            width = 1
            color = "primary"
            style = "dashed"
            [base.shadow]
            color = "#00000040"
            offset_y = 2
            blur = 6
            [base.outline]
            width = 2
            color = "#ff0000"
            offset = 1
            [focus.padding]
            top = 4
            left = "sm"
            "##,
        );
        let base = sheet.style(None).expect("base");
        assert_eq!(
            base.border,
            Some(Border {
                width: 1.0,
                color: ThemeColor::Role(ColorRole::Primary),
                style: BorderStyle::Dashed,
            })
        );
        assert_eq!(
            base.shadow,
            Some(ShadowStyle {
                color: ThemeColor::Literal(Color::rgba(0, 0, 0, 0x40)),
                offset: Point::new(0.0, 2.0),
                blur: 6.0,
                spread: 0.0,
            })
        );
        assert_eq!(
            base.outline,
            Some(Outline {
                width: 2.0,
                color: ThemeColor::Literal(Color::rgb(0xff, 0, 0)),
                offset: 1.0
            })
        );
        let focus = sheet.style(Some(StyleTarget::Focus)).expect("focus");
        assert_eq!(
            focus.padding,
            Some(SpacingInsets {
                top: Spacing::Px(4.0),
                right: Spacing::ZERO,
                bottom: Spacing::ZERO,
                left: Spacing::Step(SpacingStep::Sm),
            })
        );
    }

    #[test]
    fn mistakes_are_hard_errors_with_their_line() {
        for (text, line, needle) in [
            (
                "[button]\ncolor = \"primary\"\n",
                1,
                "unknown table `[button]`",
            ),
            (
                "[base.glow]\ncolor = \"primary\"\n",
                1,
                "unknown table `[base.glow]`",
            ),
            (
                "[base]\ncolour = \"primary\"\n",
                2,
                "unknown field `[base].colour`",
            ),
            ("[base]\ncolor = \"brand\"\n", 2, "unknown colour `brand`"),
            (
                "[hover]\ncursor = \"pointer\"\n",
                2,
                "`cursor` is a [base] property",
            ),
            ("[base]\nborder = 1\n", 2, "write it as `[base.border]`"),
            ("[base]\nfont_weight = 650\n", 2, "100, 200, … 900"),
            (
                "[base]\nfont_weight = \"heavy\"\n",
                2,
                "`font_weight` is one of",
            ),
            ("[base]\nopacity = 1.5\n", 2, "0 … 1"),
            ("[base]\ncorner_radius = -1\n", 2, "non-negative"),
            (
                "[base.border]\ncolor = \"primary\"\n",
                2,
                "`[base.border]` needs `width`",
            ),
            (
                "[base.border]\nwidth = 1\ncolor = \"primary\"\nradius = 2\n",
                4,
                "unknown field `[base.border].radius`",
            ),
            (
                "[base]\npadding = 4\n[base.padding]\ntop = 1\n",
                3,
                "declares padding twice",
            ),
            (
                "[base.padding]\ntop = 1\n[base]\npadding = 4\n",
                4,
                "declares padding twice",
            ),
            ("color = \"primary\"\n", 1, "use a [slot] table"),
        ] {
            let (got_line, message) = error(text);
            assert!(
                message.contains(needle),
                "{text:?}: expected `{needle}` in `{message}`"
            );
            assert_eq!(
                got_line, line,
                "{text:?}: the error names its line ({message})"
            );
        }
    }
}
