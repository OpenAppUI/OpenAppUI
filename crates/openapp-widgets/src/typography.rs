//! Shared UI type-size resolution. Call `font_size` with the unscaled cascade;
//! menu consumers that already own accessibility handling use `type_step` alone.
use openapp_style::{AccessibilityPreferences, ComputedStyle};
use openapp_text::TextTransformExt;
use openapp_widget::MaybeSignal;

pub(crate) const TYPE_SIZE_FLOOR: f32 = openapp_style::DEFAULT_FONT_SIZE_BODY;

/// The ink a MEASURE-only paragraph is shaped with. Glyph metrics do not depend
/// on colour, so a measured size is the same for every ink. A node's own ink is
/// resolved against its theme when it paints ([`ComputedStyle::ink`]); the
/// measure and layout passes have no theme in hand.
pub(crate) const MEASURE_INK: openapp_paint::Color = openapp_style::palette::NEUTRAL_TEXT_BLACK;

pub(crate) fn positive_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

/// A named theme role scales proportionally with ancestor font overrides.
/// Keep multiply-before-divide for stock menu pixel parity (14 * 13 / 14).
/// Body is the reference; changing Body alone does not change Small/Caption.
pub(crate) fn type_step(cascade: &ComputedStyle, step: f32) -> f32 {
    let reference = positive_or(cascade.type_scale.body, TYPE_SIZE_FLOOR);
    let step = positive_or(step, reference);
    let body = positive_or(cascade.font_size, TYPE_SIZE_FLOOR);
    positive_or((body * step) / reference, TYPE_SIZE_FLOOR)
}

/// Resolve an optional absolute part size over a named role, subscribing to
/// both explicit size and accessibility changes. Invalid overrides fall back
/// to the inherited role. Scaling is applied once, after role selection.
pub(crate) fn font_size(
    cascade: &ComputedStyle,
    role: f32,
    explicit: Option<openapp_style::FontSize>,
) -> f32 {
    let inherited = type_step(cascade, role);
    let size = explicit
        .and_then(|value| value.resolve(&cascade.type_scale))
        .unwrap_or(inherited);
    let scale = content_scale();
    let inherited_scaled = positive_or(inherited * scale, inherited);
    positive_or(size * scale, inherited_scaled)
}

/// A PART's font size over a named role: `resolve` answers the part's
/// declared size, or the inherited role size it is handed (a part resolver's
/// `resolve_font_size(default, ramp)`). Scaling is applied once, exactly as
/// [`font_size`] applies it to an explicit size.
pub(crate) fn part_font_size(
    cascade: &ComputedStyle,
    role: f32,
    resolve: impl FnOnce(f32) -> f32,
) -> f32 {
    let inherited = type_step(cascade, role);
    let size = resolve(inherited);
    let scale = content_scale();
    let inherited_scaled = positive_or(inherited * scale, inherited);
    positive_or(size * scale, inherited_scaled)
}

/// A LABEL part's type over its widget: the part's size when it
/// sets one, else the widget's declared size (`Styled::font_size`, which also
/// sizes the body), else the `role` step — under the reading scale once. The
/// ONE resolver a label's measure and paint both call, so a part sizes the
/// label without the body.
pub(crate) fn label_part_font_size(
    cascade: &ComputedStyle,
    role: f32,
    declared: Option<openapp_style::FontSize>,
    part: &openapp_widget::LabelStyle,
) -> f32 {
    part_font_size(cascade, role, |step| {
        let widget = declared
            .and_then(|value| value.resolve(&cascade.type_scale))
            .unwrap_or(step);
        part.resolve_font_size(widget, &cascade.type_scale)
    })
}

/// WHERE a row host's row type comes from: the row's PART
/// (Menu's `row_style`, SheetView's `cell_style` — the part
/// that paints the row also sizes it), or the widget's DECLARED type size
/// (`Styled::font_size`, the Tree precedent). Either way over the host's named
/// role step and the accessibility text scale.
pub(crate) enum RowType<'a> {
    /// A row part resolver.
    Part(&'a openapp_widget::InkSurfaceStyle),
    /// A row LABEL part (a row that paints no box of its own).
    Label(&'a openapp_widget::LabelStyle),
    /// The widget's declared size (or none — the role step).
    Declared(Option<openapp_style::FontSize>),
}

/// One row's resolved type and height: the face the row
/// shapes at and its pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowMetrics {
    /// The resolved row type size.
    pub(crate) font: f32,
    /// The row's height: `defaults::row_pitch(font, cascade.density)`.
    pub(crate) pitch: f32,
}

/// **THE row host call**: a row's resolved type (the cascade's
/// `role` step, the host's part or declared size, the text scale) and its
/// height under the cascade's density
/// ([`openapp_style::defaults::row_pitch`]). Every stock row host reads its
/// row band through here — no host keeps a row-height constant.
pub(crate) fn row(cascade: &ComputedStyle, role: f32, source: RowType<'_>) -> RowMetrics {
    let font = match source {
        RowType::Part(part) => part_font_size(cascade, role, |step| {
            part.resolve_font_size(step, &cascade.type_scale)
        }),
        RowType::Label(part) => part_font_size(cascade, role, |step| {
            part.resolve_font_size(step, &cascade.type_scale)
        }),
        RowType::Declared(size) => font_size(cascade, role, size),
    };
    RowMetrics {
        font,
        pitch: openapp_style::defaults::row_pitch(font, &cascade.density),
    }
}

/// Content-owned size shared with editor handles. Reading resolves the original
/// reactive source; no scalar mirror can lag behind a query or cache rebuild.
#[derive(Clone)]
pub(crate) struct ContentFontSize {
    source: std::rc::Rc<
        std::cell::RefCell<(
            MaybeSignal<openapp_style::FontSize>,
            openapp_style::TypeScale,
        )>,
    >,
    fallback: f32,
}
impl ContentFontSize {
    pub(crate) fn new(fallback: f32) -> Self {
        Self {
            source: std::rc::Rc::new(std::cell::RefCell::new((
                MaybeSignal::value(fallback.into()),
                openapp_style::TypeScale::baseline(),
            ))),
            fallback,
        }
    }
    pub(crate) fn get(&self) -> f32 {
        {
            let source = self.source.borrow();
            source.0.get().resolve(&source.1).unwrap_or(self.fallback)
        }
    }
    pub(crate) fn set_type_scale(&self, scale: &openapp_style::TypeScale) {
        self.source.borrow_mut().1 = scale.clone();
    }
    pub(crate) fn set_source(&self, source: MaybeSignal<openapp_style::FontSize>) {
        self.source.borrow_mut().0 = source;
    }
}

/// **THE reader of the system reading scale**
/// (`AccessibilityPreferences::text_scale`, positive, else `1.0`). Every scaled
/// size in this crate goes through it: labels' [`font_size`] /
/// [`part_font_size`], content's [`scaled_content_size`], and the
/// `content_scale` a text style hands its shaper for its OWN sizes (a rich
/// run's or a paragraph's — `openapp_text::TextStyle::own_size`). Tracking.
pub(crate) fn content_scale() -> f32 {
    positive_or(AccessibilityPreferences::signal().get().text_scale, 1.0)
}

/// Apply the system reading scale to content-owned logical sizes once.
pub(crate) fn scaled_content_size(size: f32) -> f32 {
    positive_or(size * content_scale(), size)
}

/// **The base style of content-owned text** (CodeArea, RichDocArea):
/// the content size scaled once ([`scaled_content_size`]), and the reading
/// scale for the text's own sizes ([`content_scale`]).
pub(crate) fn content_text_style(
    size: f32,
    color: openapp_paint::Color,
) -> openapp_text::TextStyle {
    let mut style = openapp_text::TextStyle::plain(scaled_content_size(size), color);
    style.content_scale = content_scale();
    style
}

/// Shaping inputs shared by UI measure and paint. A role/part resolves size
/// before this function; all other typography comes from the same cascade,
/// including the inherited `text_decoration` (a paint-only property: it moves
/// no glyph, so a measure that reads it here reserves the same box).
pub(crate) fn text_style(
    cascade: &ComputedStyle,
    size: f32,
    color: openapp_paint::Color,
) -> openapp_text::TextStyle {
    let mut style = openapp_text::TextStyle::plain(size, color);
    // The stock UI family means the installed collection's platform default.
    if cascade.font_family != openapp_style::SYSTEM_UI_FAMILY {
        style.font_family = cascade.font_family.clone();
    }
    style.weight = cascade.font_weight;
    style.style = cascade.font_style;
    style.letter_spacing = if cascade.letter_spacing.is_finite() {
        cascade.letter_spacing
    } else {
        0.0
    };
    style.word_spacing = if cascade.word_spacing.is_finite() {
        cascade.word_spacing
    } else {
        0.0
    };
    style.decoration = cascade.text_decoration;
    style
}

/// **The one policy an editor adds to [`text_style`]: how its text
/// is shaped.** The four text editors (TextField, RichTextField, TextArea,
/// RichTextArea) shape through [`editor_text_style`]; this is the only thing
/// that differs between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorShape {
    /// One line shaped at `f32::INFINITY` width (TextField, RichTextField):
    /// Skia positions no glyph for a non-`Start` alignment at infinite width,
    /// so the line shapes `Start` and the cascade's alignment rides a paint
    /// OFFSET instead (`field_paragraph_cache::single_line_align_offset`).
    SingleLine,
    /// Wrapped lines (TextArea, RichTextArea): the cascade's alignment is
    /// shaped.
    Block,
}

/// **An editor's resting cascade: THE one resolve every text
/// editor shapes and measures over.** The editor's declaration (`slots`) over
/// the inherited `theme`, with the stock text pack (which sets no typography
/// field — `stock_text_pack_sets_no_typography`), the live reading scale and no
/// pseudo-state, read for LAYOUT (a declared paint-only field never subscribes
/// the measure).
pub(crate) fn editor_cascade(
    theme: &ComputedStyle,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    kind: openapp_paint::TextKind,
) -> ComputedStyle {
    openapp_style::resolve_style_slots_for_layout(
        &editor_parent(theme, kind),
        slots,
        &openapp_style::StyleSlots::default(),
        AccessibilityPreferences::signal().get(),
        openapp_style::PseudoStates::default(),
    )
}

/// **THE text style an editor hands its shaper.** The SSOT
/// [`text_style`] at the cascade's own size, plus the [`EditorShape`]'s
/// alignment; the base direction is `Auto` (the text's first strong character,
/// else the window's). On a default cascade it is
/// `TextStyle::plain` field for field.
pub(crate) fn editor_text_style(
    cascade: &ComputedStyle,
    color: openapp_paint::Color,
    shape: EditorShape,
) -> openapp_text::TextStyle {
    let mut style = text_style(cascade, cascade.font_size, color);
    // w5-188 — model-owned editor run sizes take the same scale as the base.
    // Plain labels have no run override: reading preferences there would mint
    // a lazy global signal during detached Avatar painting (w6-01 witness).
    style.content_scale = content_scale();
    style.align = match shape {
        EditorShape::SingleLine => openapp_style::TextAlign::Start,
        EditorShape::Block => cascade.text_align,
    };
    style
}

/// The label's DISPLAY string: the inherited `text_transform` applied to the
/// model text. Every label shaped through this module passes through here, in
/// measure and in paint alike, so the measured string is the painted string.
/// Callers keep the MODEL text for accessibility names, find and copy.
pub(crate) fn display_text<'a>(
    cascade: &ComputedStyle,
    text: &'a str,
) -> std::borrow::Cow<'a, str> {
    cascade.text_transform.apply(text)
}

/// A single-style label paragraph with explicit [`openapp_text::ParagraphOptions`]
/// at `width` — the truncating twin of [`paragraph`] for callers that wrap or
/// ellipsize. Shapes the [`display_text`] with the cascade's [`text_style`].
/// **The fallback direction of a MEASUREMENT.** Every text engine
/// entry takes the direction a text with no strong character falls back to
/// (the window it is laid out in). A widget that only MEASURES a text — its
/// size, its trim insets — at a place that knows no window (a
/// `measure_context`, a measure closure) passes this: a laid-out paragraph's
/// size and its (top, bottom) trim insets do not depend on its base direction
/// (the same lines and advances, mirrored). Pinned by openapp-text's guard leg
/// `behav_w5147_each_entry_reads_a_neutral_text_in_its_fallback::a_measured_size_does_not_depend_on_the_fallback`;
/// never used to paint.
pub(crate) const MEASURE_FALLBACK: openapp_geo::LayoutDirection = openapp_geo::LayoutDirection::Ltr;

pub(crate) fn paragraph_with_options(
    cascade: &ComputedStyle,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
    width: f32,
    options: openapp_text::ParagraphOptions,
    fallback: openapp_geo::LayoutDirection,
) -> openapp_text::LaidOutParagraph {
    openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
        &display_text(cascade, text),
        &text_style(cascade, size, color),
        width,
        options,
        fallback,
    )
}

/// Test-support: a stock label paragraph built by THE text door
/// ([`paragraph`]) in a window of `direction`, at the light theme's body cascade
/// and muted ink — `spaced` adds a letter spacing, which takes the door's
/// engine branch instead of the fast path. Lets a witness read where each
/// character of a label stands.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn label_paragraph_for_test(
    direction: openapp_geo::LayoutDirection,
    text: &str,
    spaced: bool,
) -> openapp_text::LaidOutParagraph {
    let theme = openapp_style::Theme::light();
    let mut cascade = ComputedStyle::from_theme(&theme);
    if spaced {
        cascade.letter_spacing = 1.5;
    }
    let ink = openapp_style::defaults::muted_ink(&theme, openapp_style::GroundRole::Surface)
        .resolve(&theme);
    paragraph(&cascade, direction, text, cascade.font_size, ink)
}

/// **THE text door for a stock label**: the label's paragraph
/// in a window of `direction`.
///
/// `direction` is REQUIRED — the window's layout direction, from the caller's
/// context — so the compiler finds every label that does not pass it. The
/// paragraph's base direction comes from the text (UAX-9 first strong); a text
/// with NO strong character ("1 – 2", "12:30") takes the window's direction
/// instead of openapp-text's left-to-right fallback, so two numbers read in the
/// window's order. A strong character wins over the window: a Latin label stays
/// left-to-right in a right-to-left window.
///
/// A plain style shapes on openapp-text's fast path; a text with no strong
/// character in a right-to-left window, or a non-plain style, on the engine
/// (at infinite width, where a right-to-left paragraph settles at its own
/// width — see openapp-text's `settle_right_to_left`).
pub(crate) fn paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
) -> openapp_text::LaidOutParagraph {
    label(cascade, Some(direction), text, size, color)
}

/// **THE measuring door for a stock label**: the label's
/// SIZE, for a caller that measures and does not paint.
///
/// It takes no direction because a size does not depend on it: the glyphs and
/// their advances are the same under either base direction (measured over 840
/// Arabic labels: the right-to-left settle keeps the intrinsic width within
/// 0.005 px and the height identical). It returns a `Size`, never a paragraph —
/// nothing measured here can be painted in the wrong direction.
pub(crate) fn label_size(cascade: &ComputedStyle, text: &str, size: f32) -> openapp_geo::Size {
    openapp_paint::Paragraph::intrinsic_size(&*shared_label(cascade, None, text, size, MEASURE_INK))
}

/// [`paragraph`], shared: the same label asked again (every measure pass of
/// a resize, every repaint of a chart's ticks) is shaped once and handed out
/// by reference.
///
/// A label's paragraph is fully determined by its displayed text, its
/// resolved text style, the line-height rule and the fallback direction —
/// exactly what the key holds. A paragraph never changes after it is built,
/// so sharing one is not observable.
pub(crate) fn shared_paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
) -> std::rc::Rc<openapp_text::LaidOutParagraph> {
    shared_label(cascade, Some(direction), text, size, color)
}

/// [`shared_paragraph`] in `width`: a label too long for it is cut there, with
/// an ellipsis, on its one line.
pub(crate) fn fitted_paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
    width: f32,
) -> std::rc::Rc<openapp_text::LaidOutParagraph> {
    let whole = shared_paragraph(cascade, direction, text, size, color);
    // Half a pixel of slack: a box measured from this very label may round
    // below it.
    if openapp_paint::Paragraph::intrinsic_size(&*whole).width <= width + 0.5 {
        return whole;
    }
    let style = text_style(cascade, size, color);
    let key = (
        display_text(cascade, text).into_owned(),
        openapp_text::ShapingKey::new(
            &style,
            &openapp_text::ParagraphOptions::default(),
            direction,
        ),
        width.to_bits(),
    );
    let kept = SHARED.with(|shared| shared.borrow_mut().elided.get(&key).cloned());
    let elided = kept.unwrap_or_else(|| {
        let elided =
            openapp_text::TextLayoutEngine::new().elide_to_width(&key.0, &style, width, direction);
        SHARED.with(|shared| shared.borrow_mut().elided.insert(key, elided.clone()));
        elided
    });
    shared_paragraph(cascade, direction, &elided, size, color)
}

/// `stock`, a length for one line of text at the stock text size, with the
/// system reading scale: larger text needs more room, and smaller text keeps
/// the stock room.
pub(crate) fn for_text_size(stock: f32) -> f32 {
    stock * content_scale().max(1.0)
}

/// `text` on one line in `width`, cut with an ellipsis if it is too long, and
/// where it goes in a band of that width: at the side it is read from. A cut
/// line already fills the band, so there it is placed from the left.
pub(crate) fn line_in_band(
    cascade: &ComputedStyle,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
    width: f32,
    direction: openapp_geo::LayoutDirection,
) -> (openapp_text::LaidOutParagraph, openapp_geo::Alignment) {
    let laid_out = |width| {
        let one_line = openapp_text::ParagraphOptions::default()
            .with_max_lines(Some(1))
            .with_ellipsis(true);
        paragraph_with_options(cascade, text, size, color, width, one_line, direction)
    };
    let whole = laid_out(f32::INFINITY);
    // Half a pixel too wide is rounding, not a long text.
    if openapp_paint::Paragraph::intrinsic_size(&whole).width > width + 0.5 {
        (laid_out(width), openapp_geo::Alignment::CenterLeft)
    } else if direction.is_rtl() {
        (whole, openapp_geo::Alignment::CenterRight)
    } else {
        (whole, openapp_geo::Alignment::CenterLeft)
    }
}

/// Labels kept by [`shared_label`].
const SHARED_LABELS: usize = 512;

struct SharedLabels {
    table: openapp_paint::cache::SoftCache<
        (String, openapp_text::ShapingKey),
        std::rc::Rc<openapp_text::LaidOutParagraph>,
    >,
    /// What [`fitted_paragraph`] cut each long label to, at each width.
    elided: openapp_paint::cache::SoftCache<(String, openapp_text::ShapingKey, u32), String>,
    /// The font install the kept paragraphs were shaped under: which face a
    /// family resolves to is not part of the key.
    install_generation: u64,
    #[cfg(test)]
    shaped: u64,
}

std::thread_local! {
    static SHARED: std::cell::RefCell<SharedLabels> = std::cell::RefCell::new(SharedLabels {
        table: openapp_paint::cache::SoftCache::new(SHARED_LABELS),
        elided: openapp_paint::cache::SoftCache::new(SHARED_LABELS),
        install_generation: openapp_text::font_install_generation(),
        #[cfg(test)]
        shaped: 0,
    });
}

/// How many labels [`shared_label`] has shaped on this thread.
#[cfg(test)]
fn shared_labels_shaped_for_test() -> u64 {
    SHARED.with(|shared| shared.borrow().shaped)
}

fn shared_label(
    cascade: &ComputedStyle,
    window: Option<openapp_geo::LayoutDirection>,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
) -> std::rc::Rc<openapp_text::LaidOutParagraph> {
    let fallback = window.map_or(MEASURE_FALLBACK, openapp_geo::LayoutDirection::from);
    let line_height =
        openapp_style::defaults::line_height(cascade, openapp_style::defaults::LineBoxRole::Text);
    let key = (
        display_text(cascade, text).into_owned(),
        openapp_text::ShapingKey::new(
            &text_style(cascade, size, color),
            &openapp_text::ParagraphOptions::default().with_line_height(line_height),
            fallback,
        ),
    );
    let generation = openapp_text::font_install_generation();
    let kept = SHARED.with(|shared| {
        let mut shared = shared.borrow_mut();
        if shared.install_generation != generation {
            shared.table = openapp_paint::cache::SoftCache::new(SHARED_LABELS);
            shared.elided = openapp_paint::cache::SoftCache::new(SHARED_LABELS);
            shared.install_generation = generation;
        }
        shared.table.get(&key).cloned()
    });
    if let Some(paragraph) = kept {
        return paragraph;
    }
    // Shaped outside the borrow: shaping may itself measure a label.
    let paragraph = std::rc::Rc::new(label(cascade, window, text, size, color));
    SHARED.with(|shared| {
        let mut shared = shared.borrow_mut();
        #[cfg(test)]
        {
            shared.shaped += 1;
        }
        shared.table.insert(key, std::rc::Rc::clone(&paragraph));
    });
    paragraph
}

/// The one builder behind [`paragraph`] and [`label_size`]; `window` is the
/// window's direction, `None` for a size.
fn label(
    cascade: &ComputedStyle,
    window: Option<openapp_geo::LayoutDirection>,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
) -> openapp_text::LaidOutParagraph {
    let text = display_text(cascade, text);
    let text = text.as_ref();
    let style = text_style(cascade, size, color);
    // No strong character: the window's direction is the base (w5-105a). The
    // fast path takes it as its required `fallback` (w5-105c); the engine
    // branch through the shared resolver. A size (no window) is the same either way.
    let fallback = window.map_or(MEASURE_FALLBACK, openapp_geo::LayoutDirection::from);
    // The one line-height rule (card w5-172): a carried line height wins, else
    // R15's normalised box — the fast path's own, consistently in measure and
    // paint.
    let line_height =
        openapp_style::defaults::line_height(cascade, openapp_style::defaults::LineBoxRole::Text);
    let mut unweighted = style.clone();
    unweighted.weight = openapp_style::FontWeight::Regular;
    if unweighted == openapp_text::TextStyle::plain(size, color) && line_height.is_none() {
        if style.weight != openapp_style::FontWeight::Regular {
            return openapp_text::LaidOutParagraph::from_simple_string_weighted(
                text,
                size,
                color,
                style.weight,
                fallback,
            );
        }
        return openapp_text::LaidOutParagraph::from_simple_string(text, size, color, fallback);
    }
    openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
        text,
        &style,
        f32::INFINITY,
        openapp_text::ParagraphOptions::default().with_line_height(line_height),
        fallback,
    )
}

/// **One line's box height** at `size` under `line_height`
/// (`None` = R15's normalised box), as the text engine shapes it: the same on
/// every host and in every font (the box is the multiplier × the size, snapped
/// as the engine snaps). The height a field reserves for its line and the
/// height its paragraph paints are this one number, so the box and the ink
/// agree.
pub(crate) fn line_box_at(size: f32, line_height: Option<f32>) -> f32 {
    // PALETTE-EXEMPT: measurement-only shaping ink — a line box's height is
    // colour-blind.
    let ink = openapp_paint::Color::rgb(0, 0, 0);
    std::thread_local! { static LINE_BOX: crate::measure_memo::MeasureMemo = crate::measure_memo::MeasureMemo::new(); }
    let style = openapp_text::TextStyle::plain(size, ink);
    let opts = openapp_text::ParagraphOptions::default().with_line_height(line_height);
    LINE_BOX.with(|memo| {
        memo.shape_with_builder("Ag", &style, None, opts, || {
            let paragraph = match line_height {
                None => openapp_text::LaidOutParagraph::from_simple_string(
                    "Ag",
                    size,
                    ink,
                    openapp_geo::LayoutDirection::Ltr,
                ),
                Some(multiplier) => openapp_text::TextLayoutEngine::new()
                    .layout_with_paragraph_options(
                        "Ag",
                        &style,
                        f32::INFINITY,
                        openapp_text::ParagraphOptions::default()
                            .with_line_height(Some(multiplier)),
                        openapp_geo::LayoutDirection::Ltr,
                    ),
            };
            openapp_widget::Measured::new(openapp_paint::Paragraph::intrinsic_size(&paragraph))
                .with_first_baseline(openapp_paint::Paragraph::first_baseline(&paragraph))
        })
        .size
        .height
    })
}

/// [`line_box_at`] under the one rule: the line box of text in `role` at
/// `size` under `cascade` (`openapp_style::defaults::line_height`).
pub(crate) fn line_box(
    cascade: &ComputedStyle,
    role: openapp_style::defaults::LineBoxRole,
    size: f32,
) -> f32 {
    line_box_at(size, openapp_style::defaults::line_height(cascade, role))
}

/// **THE content door** (the content-vs-label rule). A value a
/// host paints from its MODEL (a sheet cell) is CONTENT, not chrome: it takes
/// no inherited text transformation or decoration, and its size is the
/// content channel — the host's content size under the reading scale
/// ([`scaled_content_size`]), never a type-ramp step. The paragraph is stamped
/// [`openapp_paint::TextKind::Content`], the one classification the style
/// rules read (a typography part kind feeds it, it adds no second one).
///
/// What it covers: model values a host paints itself. What it does not (yet):
/// rows / items a collection builds from widgets, and an editor's value — the
/// latter is explicitly outside the rule until ruled.
pub(crate) fn content_paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    content_size: f32,
    color: openapp_paint::Color,
) -> openapp_text::LaidOutParagraph {
    let mut content = cascade.clone();
    content.text_transform = openapp_style::TextTransform::None;
    content.text_decoration = openapp_style::TextDecoration::None;
    paragraph(
        &content,
        direction,
        text,
        scaled_content_size(content_size),
        color,
    )
    .with_text_kind(openapp_paint::TextKind::Content)
}

/// Content paragraphs kept by [`shared_content_paragraph`]: a grid shows a few
/// hundred cells at once, and scrolling brings back the ones just left.
const SHARED_CONTENT: usize = 4096;

std::thread_local! {
    static SHARED_CONTENT_TABLE: std::cell::RefCell<SharedLabels> =
        std::cell::RefCell::new(SharedLabels {
            table: openapp_paint::cache::SoftCache::new(SHARED_CONTENT),
            elided: openapp_paint::cache::SoftCache::new(SHARED_LABELS),
            install_generation: openapp_text::font_install_generation(),
            #[cfg(test)]
            shaped: 0,
        });
}

/// [`content_paragraph`], shared: the same content asked again (a cell that
/// is painted every frame while its neighbours scroll) is shaped once and
/// handed out by reference, like a label by [`shared_paragraph`].
///
/// The key is what determines the paragraph: its text, its resolved text
/// style, the line-height rule and the direction, under one font install.
pub(crate) fn shared_content_paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    content_size: f32,
    color: openapp_paint::Color,
) -> std::rc::Rc<openapp_text::LaidOutParagraph> {
    let mut content = cascade.clone();
    content.text_transform = openapp_style::TextTransform::None;
    content.text_decoration = openapp_style::TextDecoration::None;
    let size = scaled_content_size(content_size);
    let line_height =
        openapp_style::defaults::line_height(&content, openapp_style::defaults::LineBoxRole::Text);
    let key = (
        display_text(&content, text).into_owned(),
        openapp_text::ShapingKey::new(
            &text_style(&content, size, color),
            &openapp_text::ParagraphOptions::default().with_line_height(line_height),
            direction,
        ),
    );
    let generation = openapp_text::font_install_generation();
    let kept = SHARED_CONTENT_TABLE.with(|shared| {
        let mut shared = shared.borrow_mut();
        if shared.install_generation != generation {
            shared.table = openapp_paint::cache::SoftCache::new(SHARED_CONTENT);
            shared.install_generation = generation;
        }
        shared.table.get(&key).cloned()
    });
    if let Some(paragraph) = kept {
        return paragraph;
    }
    // Shaped outside the borrow: shaping may itself measure a label.
    let paragraph = std::rc::Rc::new(
        paragraph(&content, direction, text, size, color)
            .with_text_kind(openapp_paint::TextKind::Content),
    );
    SHARED_CONTENT_TABLE.with(|shared| {
        let mut shared = shared.borrow_mut();
        #[cfg(test)]
        {
            shared.shaped += 1;
        }
        shared.table.insert(key, std::rc::Rc::clone(&paragraph));
    });
    paragraph
}

/// A model label owned by a styled host: strip inherited chrome properties,
/// then re-apply the host's own declared slots through the existing resolver.
/// Keep the caller's measured font size: it already includes the reading scale.
/// Only the boundary's two text properties are taken from this re-resolution.
pub(crate) fn declared_content_paragraph(
    ctx: &openapp_widget::PaintCtx<'_>,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
) -> openapp_text::LaidOutParagraph {
    let mut content = ctx.theme.clone();
    content.text_transform = openapp_style::TextTransform::None;
    content.text_decoration = openapp_style::TextDecoration::None;
    let states = crate::pseudo_state_paint::trigger_states(
        crate::pseudo_state_paint::read_pseudo_state(ctx),
        crate::pseudo_state_paint::FocusRingOn::Keyboard,
    );
    let local = openapp_style::resolve_style_slots(
        &content,
        slots,
        &openapp_style::StyleSlots::default(),
        openapp_style::AccessibilityPreferences::default(),
        states,
    );
    content.text_transform = local.text_transform;
    content.text_decoration = local.text_decoration;
    paragraph(&content, ctx.direction, text, size, color)
        .with_text_kind(openapp_paint::TextKind::Content)
}

pub(crate) fn weighted_paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
    weight: openapp_style::FontWeight,
) -> openapp_text::LaidOutParagraph {
    let mut cascade = cascade.clone();
    cascade.font_weight = weight;
    paragraph(&cascade, direction, text, size, color)
}

/// A part role's size BEFORE the reading scale: a valid explicit size, else
/// the role's step over the cascade. For a widget that feeds the role into the
/// one style resolver as its cascade input (the resolver scales it once, and a
/// declared `font_size` still wins).
pub(crate) fn role_size(
    cascade: &ComputedStyle,
    role: f32,
    explicit: Option<openapp_style::FontSize>,
) -> f32 {
    let inherited = type_step(cascade, role);
    // Card `w3-21`: a part's declaration (pixels or a step of THIS node's
    // ramp), resolved here, at the consuming node.
    explicit
        .and_then(|value| value.resolve(&cascade.type_scale))
        .map_or(inherited, |value| positive_or(value, inherited))
}

/// Reset-box consumers without a context argument retain the node's spacing
/// and radius ramps in a reusable cascade wrapper. Other inherited fields stay on the runtime
/// path. This is prepared geometry input, not a second property source or Signal.
#[derive(Clone)]
pub(crate) struct LengthContext(std::rc::Rc<std::cell::RefCell<ComputedStyle>>);
impl Default for LengthContext {
    fn default() -> Self {
        Self(std::rc::Rc::new(std::cell::RefCell::new(
            ComputedStyle::root_default(),
        )))
    }
}
impl LengthContext {
    pub(crate) fn capture(&self, cascade: &ComputedStyle) {
        // These consumers resolve reset box fields, which need only spacing.
        // Copying the complete cascade would allocate its font-family String
        // on every layout call; inherited typography stays on the runtime path.
        let mut retained = self.0.borrow_mut();
        retained.spacing = cascade.spacing.clone();
        // A corner radius may name a step of the radius ramp.
        retained.radius = cascade.radius.clone();
    }
    pub(crate) fn cascade(&self) -> std::cell::Ref<'_, ComputedStyle> {
        self.0.borrow()
    }
}

/// **A cascade for BOX resolution only** — the spacing ramp a node's reset
/// box fields (padding, border) resolve against, and nothing else. Its type
/// hands out [`openapp_geo::BoxInsets`], never a [`ComputedStyle`], so there
/// is no text path through it at all: its internal root carries an EMPTY
/// font family (not the system UI face), which is what lets the resolver copy
/// it without allocating — the family is the cascade's one heap field
/// (`behav_a4_seam_zero_alloc`: a menu's layout box resolves on every layout
/// call).
#[derive(Clone)]
pub(crate) struct BoxCascade(std::rc::Rc<std::cell::RefCell<ComputedStyle>>);
impl Default for BoxCascade {
    fn default() -> Self {
        let mut root = ComputedStyle::root_default();
        root.font_family = String::new();
        Self(std::rc::Rc::new(std::cell::RefCell::new(root)))
    }
}
impl BoxCascade {
    /// Take the covering cascade's spacing ramp (all a box resolves against).
    pub(crate) fn capture(&self, cascade: &ComputedStyle) {
        self.0.borrow_mut().spacing = cascade.spacing.clone();
    }

    /// `slots` over `fallback` through the one resolver's layout read, as
    /// the box they declare: the border band and the padding.
    pub(crate) fn box_insets(
        &self,
        slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
        fallback: &openapp_style::StyleSlots,
    ) -> openapp_geo::BoxInsets {
        let look = openapp_style::resolve_style_slots_for_layout(
            &self.0.borrow(),
            slots,
            fallback,
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::default(),
        );
        openapp_geo::BoxInsets::new(look.declared_border().insets(), look.padding)
    }
}

/// Initialize the editor's existing prepared-padding cache with the ramp
/// that resolved it. Both values are stamped together at the geometry boundary.
pub(crate) fn padding_metrics(
    stock: openapp_geo::Insets,
) -> std::cell::RefCell<(openapp_geo::Insets, openapp_style::SpacingScale)> {
    std::cell::RefCell::new((stock, openapp_style::SpacingScale::baseline()))
}

/// A reset-box resolver needs the node's spacing ramp, not a window baseline.
pub(crate) fn padding_cascade(spacing: &openapp_style::SpacingScale) -> ComputedStyle {
    let mut cascade = ComputedStyle::root_default();
    cascade.spacing = spacing.clone();
    cascade
}

pub(crate) fn wrapped_content_paragraph(
    cascade: &ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    text: &str,
    content_size: f32,
    color: openapp_paint::Color,
    width: f32,
) -> openapp_text::LaidOutParagraph {
    let mut content = cascade.clone();
    content.text_transform = openapp_style::TextTransform::None;
    content.text_decoration = openapp_style::TextDecoration::None;
    paragraph_with_options(
        &content,
        text,
        scaled_content_size(content_size),
        color,
        width.max(1.0),
        (openapp_text::ParagraphOptions::default())
            .with_max_lines(Some(128))
            .with_overflow_wrap(openapp_text::OverflowWrap::Anywhere),
        if direction.is_rtl() {
            openapp_geo::LayoutDirection::Rtl
        } else {
            openapp_geo::LayoutDirection::Ltr
        },
    )
    .with_text_kind(openapp_paint::TextKind::Content)
}
/// Clear only inherited chrome typography. The existing resolver re-applies
/// local declarations after this boundary; Label borrows the original cascade.
pub(crate) fn editor_parent(
    theme: &ComputedStyle,
    kind: openapp_paint::TextKind,
) -> std::borrow::Cow<'_, ComputedStyle> {
    if kind == openapp_paint::TextKind::Label {
        return std::borrow::Cow::Borrowed(theme);
    }
    let mut content = theme.clone();
    content.text_transform = openapp_style::TextTransform::None;
    content.text_decoration = openapp_style::TextDecoration::None;
    std::borrow::Cow::Owned(content)
}

/// The only declarations a picker forwards across its value-text boundary.
pub(crate) fn local_text_slots(
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
) -> openapp_style::StyleSlots<openapp_style::StyleProps> {
    slots.text_declarations()
}

/// Keep the caller's resolved face/size and apply local ink, spelling and decoration.
pub(crate) fn picker_text_cascade(
    theme: &ComputedStyle,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    kind: openapp_paint::TextKind,
    states: openapp_style::PseudoStates,
) -> ComputedStyle {
    let content = editor_parent(theme, kind).into_owned();
    openapp_style::resolve_style_slots(
        &content,
        &local_text_slots(slots),
        &openapp_style::StyleSlots::default(),
        openapp_style::AccessibilityPreferences::default(),
        states,
    )
}

/// One retained label paragraph, keyed with the controls' existing centipixel
/// font quantization and exact text, typography, color, and direction.
#[derive(Default)]
pub(crate) struct LabelCache {
    label_paragraph: std::cell::RefCell<Option<CachedLabel>>,
}
struct CachedLabel {
    typography: ComputedStyle,
    text: String,
    font_size_centipx: u32,
    color: openapp_paint::Color,
    direction: openapp_geo::LayoutDirection,
    paragraph: std::sync::Arc<dyn openapp_paint::Paragraph>,
}
impl LabelCache {
    /// Paint a cap-band label after releasing the cache borrow. Clipping is a
    /// host policy: menu triggers retain their existing unclipped text band.
    pub(crate) fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        text: &str,
        font_size: f32,
        color: openapp_paint::Color,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        clip: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let paragraph = self.paragraph(&ctx.theme, ctx.direction, text, font_size, color);
        let origin = openapp_paint::ParagraphPlacement::origin_in(
            paragraph.as_ref(),
            bounds,
            openapp_paint::TextBox::CapBand,
            crate::mirror::align(ctx.direction, openapp_geo::Alignment::CenterLeft),
        );
        if clip {
            ctx.painter.save();
            ctx.painter.clip_rect(bounds);
        }
        ctx.painter.draw_paragraph_cached(paragraph, origin);
        if clip {
            ctx.painter.restore();
        }
    }

    pub(crate) fn paragraph(
        &self,
        theme: &ComputedStyle,
        direction: openapp_geo::LayoutDirection,
        text: &str,
        font_size: f32,
        color: openapp_paint::Color,
    ) -> std::sync::Arc<dyn openapp_paint::Paragraph> {
        let font_size_centipx = (font_size.max(0.0) * 100.0).round() as u32;
        let mut slot = self.label_paragraph.borrow_mut();
        if !slot.as_ref().is_some_and(|cached| {
            cached.typography == *theme
                && cached.text == text
                && cached.font_size_centipx == font_size_centipx
                && cached.color == color
                && cached.direction == direction
        }) {
            #[allow(clippy::arc_with_non_send_sync)]
            let paragraph =
                std::sync::Arc::new(paragraph(theme, direction, text, font_size, color));
            *slot = Some(CachedLabel {
                typography: theme.clone(),
                text: text.to_owned(),
                font_size_centipx,
                color,
                direction,
                paragraph,
            });
        }
        std::sync::Arc::clone(&slot.as_ref().expect("cache populated").paragraph)
    }
}

#[cfg(test)]
mod label_cache_tests {
    use super::*;
    use openapp_geo::LayoutDirection::{Ltr, Rtl};
    use openapp_paint::Color;
    use std::sync::Arc;

    #[test]
    fn label_cache_reuses_geometry_and_invalidates_each_shaping_input() {
        openapp_test_worker::on_main(|| {
            let cache = LabelCache::default();
            let theme = ComputedStyle::root_default();
            let original = cache.paragraph(&theme, Ltr, "hello", 14.0, Color::rgb(0, 0, 0));
            assert!(original.intrinsic_size().width > 0.0);
            assert!(Arc::ptr_eq(
                &original,
                &cache.paragraph(&theme, Ltr, "hello", 14.001, Color::rgb(0, 0, 0))
            ));
            let mut modified = theme.clone();
            modified.text_transform = openapp_style::TextTransform::Uppercase;
            for (style, direction, text, size, color) in [
                (&theme, Ltr, "world", 14.0, Color::rgb(0, 0, 0)),
                (&theme, Ltr, "hello", 15.0, Color::rgb(0, 0, 0)),
                (&theme, Ltr, "hello", 14.0, Color::rgb(255, 255, 255)),
                (&theme, Rtl, "hello", 14.0, Color::rgb(0, 0, 0)),
                (&modified, Ltr, "hello", 14.0, Color::rgb(0, 0, 0)),
            ] {
                let original = cache.paragraph(&theme, Ltr, "hello", 14.0, Color::rgb(0, 0, 0));
                let changed = cache.paragraph(style, direction, text, size, color);
                assert!(!Arc::ptr_eq(&original, &changed));
                assert!(Arc::ptr_eq(
                    &changed,
                    &cache.paragraph(style, direction, text, size, color)
                ));
            }
        });
    }

    #[test]
    fn shared_content_is_shaped_once_and_equals_a_fresh_one() {
        openapp_test_worker::on_main(|| {
            use openapp_paint::Paragraph as _;
            use std::rc::Rc;
            let mut theme = ComputedStyle::root_default();
            // Content ignores inherited chrome typography.
            theme.text_transform = openapp_style::TextTransform::Uppercase;
            let ink = Color::rgb(10, 20, 30);
            // A text no other test on this thread asks for.
            let text = "Shared Content witness 4e9";
            let shaped = || SHARED_CONTENT_TABLE.with(|shared| shared.borrow().shaped);
            let before = shaped();
            let first = shared_content_paragraph(&theme, Ltr, text, 14.0, ink);
            assert_eq!(shaped(), before + 1);
            let again = shared_content_paragraph(&theme, Ltr, text, 14.0, ink);
            assert!(Rc::ptr_eq(&first, &again));
            assert_eq!(shaped(), before + 1);
            // Another size, ink or text is another paragraph.
            let larger = shared_content_paragraph(&theme, Ltr, text, 15.0, ink);
            let other_ink = shared_content_paragraph(&theme, Ltr, text, 14.0, Color::rgb(1, 2, 3));
            let other_text = shared_content_paragraph(&theme, Ltr, "another 4e9", 14.0, ink);
            assert_eq!(shaped(), before + 4);
            assert!(!Rc::ptr_eq(&first, &larger));
            assert!(!Rc::ptr_eq(&first, &other_ink));
            assert!(!Rc::ptr_eq(&first, &other_text));
            let fresh = content_paragraph(&theme, Ltr, text, 14.0, ink);
            assert_eq!(first.intrinsic_size(), fresh.intrinsic_size());
            assert_eq!(first.first_baseline(), fresh.first_baseline());
            assert_eq!(first.cache_key(), fresh.cache_key());
            assert!(larger.intrinsic_size().width > first.intrinsic_size().width);
        });
    }

    #[test]
    fn a_shared_label_is_shaped_once_and_equals_a_fresh_one() {
        openapp_test_worker::on_main(|| {
            use openapp_paint::Paragraph as _;
            use std::rc::Rc;
            let theme = ComputedStyle::root_default();
            let ink = Color::rgb(10, 20, 30);
            // A text no other test on this thread asks for.
            let text = "shared label witness 7c1";
            let before = shared_labels_shaped_for_test();
            let first = shared_paragraph(&theme, Ltr, text, 14.0, ink);
            assert_eq!(shared_labels_shaped_for_test(), before + 1);
            let again = shared_paragraph(&theme, Ltr, text, 14.0, ink);
            assert!(Rc::ptr_eq(&first, &again));
            assert_eq!(shared_labels_shaped_for_test(), before + 1);
            // The measuring door asks for its own ink, once.
            let size = label_size(&theme, text, 14.0);
            assert_eq!(label_size(&theme, text, 14.0), size);
            assert_eq!(shared_labels_shaped_for_test(), before + 2);
            let fresh = paragraph(&theme, Ltr, text, 14.0, ink);
            assert_eq!(first.intrinsic_size(), fresh.intrinsic_size());
            assert_eq!(size, fresh.intrinsic_size());
            assert_eq!(first.first_baseline(), fresh.first_baseline());
            assert_eq!(first.ink_bounds(), fresh.ink_bounds());

            let mut upper = theme.clone();
            upper.text_transform = openapp_style::TextTransform::Uppercase;
            let mut spaced = theme.clone();
            spaced.letter_spacing = 1.5;
            for (style, direction, text, size, color) in [
                (&theme, Ltr, "shared label witness 7c2", 14.0, ink),
                (&theme, Ltr, text, 15.0, ink),
                (&theme, Ltr, text, 14.0, Color::rgb(255, 255, 255)),
                (&theme, Rtl, text, 14.0, ink),
                (&upper, Ltr, text, 14.0, ink),
                (&spaced, Ltr, text, 14.0, ink),
            ] {
                let changed = shared_paragraph(style, direction, text, size, color);
                assert!(!Rc::ptr_eq(&first, &changed));
                let fresh = paragraph(style, direction, text, size, color);
                assert_eq!(changed.intrinsic_size(), fresh.intrinsic_size());
                assert_eq!(changed.first_baseline(), fresh.first_baseline());
            }
        });
    }
}
