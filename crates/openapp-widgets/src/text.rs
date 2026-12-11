//! [`Text`] — read-only text display driven by `MaybeSignal<String>`.
//!
//! `content` is the only required input. Typography — font size, family,
//! weight and style, line height, letter and word spacing, alignment,
//! decoration and color — comes from the style cascade and the
//! [`Styled`](openapp_widget::Styled) builders, so an unstyled `Text` inherits
//! the theme's body type and ink. Builders on `Text` itself cover line
//! limits ([`Text::max_lines`], [`Text::truncation`], [`Text::overflow_wrap`]),
//! styled runs and links ([`Text::spans`], [`Text::link_activated`]), and
//! selection for copy ([`Text::selectable`]).
//!
//! # How rendering works
//!
//! `paint` reads the content with [`MaybeSignal::get`]; when `content` is a
//! signal this subscribes the paint scope, so a write repaints the widget on
//! the next frame. Layout and paint share one cached
//! [`openapp_text::LaidOutParagraph`], rebuilt only when an input changes,
//! and the painter's paragraph cache keys on the same fingerprint
//! ([`openapp_paint::Paragraph::cache_key`]), so the widget-side and
//! painter-side caches stay coherent across frames.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::space::{Committed, Rect};
use openapp_geo::{ContentInsets, Insets, Size};

// C44 / ARCH §6.2 — `TextMeasure` is the engine-agnostic measure callback
// type.
use openapp_layout::TextMeasure;

use openapp_paint::{Color, Paragraph};

// p64-15: the selectable Cmd+C copy mirrors the `TextField` copy path
// (`text_field.rs:2023`) — same `Clipboard::set_text` + accelerator-gated
// `Key::Character("c")` discriminator.
use openapp_platform::{Clipboard, Key, MouseButton};

// phase6.4-airtight bug #14: the selectable drag selection is widget-OWNED
// `Signal`-backed (the Slider drag-writes-`self.value.set()` precedent) so a
// same-widget MouseMove dirties the widget + schedules a live repaint.
use openapp_signals::Signal;

use openapp_style::{
    resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences, ComputedStyle,
    IntoThemeColor, PseudoStates, StyleProps, StyleSlots, StyleTarget, Styleable, TextDecoration,
    TextTransform, Theme, ThemeColor,
};
use openapp_text::{
    DisplayFold, DisplayMap, LaidOutParagraph, ResolvedRunStyle, StyledLayoutItem,
    TextLayoutEngine, TextStyle as TextEngineStyle, TextTransformExt,
};
use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

// Foreign-type discipline: re-export the canonical `TextAlign` from
// `openapp-style` (Q33 binds typography enums to that crate). Users see
// `openapp_widgets::TextAlign` either way; the import path is a Phase-2
// migration concern.
pub use openapp_style::TextAlign;

// phase7.1 (lifts the SA27 deferral): `font_weight` / `font_style` builders
// now take `impl Into<MaybeSignal<T>>` (a bound `Signal<FontWeight>` /
// `Signal<FontStyle>` write repaints the widget), matching the reactive
// `font_size` / `color` precedent; plain-value call sites keep compiling via
// `impl<T> From<T> for MaybeSignal<T>`. Re-exported from the umbrella's
// canonical home (`openapp-style` per Q33) for ergonomic single-import.
pub use openapp_style::{FontStyle, FontWeight};

/// **Horizontal glyph-ink spill** (logical px) a laid-out line can ink past
/// its box's left/right edge: a negative-LSB or overhanging glyph starts/ends
/// outside its ADVANCE box, and the anti-aliased edge fragment lands up to one
/// device pixel further out — including at an INTEGER edge, where the damage
/// device-snap is the identity and cannot cover it. Declared on the horizontal
/// edges of [`<Text as Widget>::paint_overflow`] ONLY; the vertical edges take
/// the optical-trim insets instead (see that method for why a blanket vertical
/// outset defeats partial repaint for gapless label stacks).
const GLYPH_INK_SPILL_OUTSET: f32 = 1.0;

/// How far `paragraph`'s ink reaches above and below its own box
/// `(top, bottom)`, counting the anti-aliased edge (up to
/// [`GLYPH_INK_SPILL_OUTSET`] past the outline); `0.0` where it stays inside.
fn ink_overhang(paragraph: &dyn Paragraph) -> (f32, f32) {
    let ink = paragraph.ink_bounds();
    if ink == Rect::default() {
        return (0.0, 0.0);
    }
    let height = paragraph.intrinsic_size().height;
    let top = (GLYPH_INK_SPILL_OUTSET - ink.origin.y).max(0.0);
    let bottom = (ink.origin.y + ink.size.height + GLYPH_INK_SPILL_OUTSET - height).max(0.0);
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    (finite(top), finite(bottom))
}

/// How a [`Text`] truncated by [`Text::max_lines`] terminates
/// its last visible line.
///
/// `Clip` (the default) lets Skia clip the overflowing run at the line box
/// edge; `Ellipsis` appends "…" to the truncated last line. A
/// `truncation(..)` with no `max_lines` cap is a no-op (there is no
/// truncated line to terminate).
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{text, TruncationMode};
/// let _w = text("a very long caption…")
///     .max_lines(2)
///     .truncation(TruncationMode::Ellipsis);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TruncationMode {
    /// Clip the overflowing run at the last visible line box (no ellipsis).
    #[default]
    Clip,
    /// Append "…" to the truncated last line.
    Ellipsis,
}

/// **Where a link goes** — the target of a [`Text`] link run
/// ([`TextRun::link`]) or of a link [`crate::Button`]
/// ([`crate::Button::link_target`]).
///
/// Activating a [`Self::Url`] opens it through the runtime URL door (the
/// operating system's default handler, which the platform layer installs) AND
/// fires the widget's activation event; activating an [`Self::App`] target
/// only fires the event — the app routes its own destination. A `&str` or a
/// `String` converts to a `Url`.
///
/// ```no_run
/// use openapp_widgets::{text_run, text_spans, LinkTarget};
/// let _p = text_spans([
///     text_run("Read the "),
///     text_run("docs").link("https://example.com/docs"),
///     text_run(" or open "),
///     text_run("Settings").link(LinkTarget::App("settings".into())),
/// ]);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LinkTarget {
    /// A web or custom-scheme URL, opened through the runtime URL door.
    Url(String),
    /// An in-app destination named by the app; activating it only fires.
    App(Arc<str>),
}

impl From<&str> for LinkTarget {
    fn from(url: &str) -> Self {
        Self::Url(url.to_owned())
    }
}

impl From<String> for LinkTarget {
    fn from(url: String) -> Self {
        Self::Url(url)
    }
}

impl LinkTarget {
    /// The shaping engine's link marker for a run (the engine underlines a
    /// run that carries one): the URL, or the app destination's name.
    fn marker(&self) -> String {
        match self {
            Self::Url(url) => url.clone(),
            Self::App(name) => name.to_string(),
        }
    }
}

/// Follow `target` once its activation fired: a `Url` opens through the
/// runtime URL door ([`openapp_widget::open_link_url`]); an `App` target is
/// the app's to route. A refused open (no door installed, a malformed URL) is
/// logged, never swallowed.
pub(crate) fn follow_link(target: &LinkTarget) {
    if let LinkTarget::Url(url) = target {
        if let Err(error) = openapp_widget::open_link_url(url) {
            log::warn!("link {url:?} did not open: {error}");
        }
    }
}

/// One styled run inside an attributed [`Text`] paragraph.
///
/// Built with [`text_run`] and refined with the chainable style setters
/// ([`Self::bold`], [`Self::italic`], [`Self::color`], [`Self::font_family`],
/// [`Self::background`], …). A sequence of runs — handed to [`text_spans`] /
/// [`Text::spans`] — lays out as ONE wrapping paragraph, each run's style
/// folded over the widget's base typography per field: an unset
/// field (the `None` / `false` default) inherits the base; a set field
/// overrides it for that run only.
///
/// `TextRun` is a **display** surface — styled prose (a markdown paragraph, a
/// syntax-colored label, a search-result snippet). It is not an editor: no
/// caret or IME. A run marked [`Self::link`] is a real link: focusable,
/// activatable, its own accessibility node. Text selection still works when the
/// parent [`Text`] is [`Text::selectable`] — the runs shape into the same
/// [`LaidOutParagraph`] the plain path uses, so hit-testing / highlighting are
/// unchanged.
///
/// The per-run style vocabulary is [`openapp_text::ResolvedRunStyle`], the
/// engine's shaping input — so bold/italic/underline/strikethrough/color AND
/// per-run `font_family` (monospace inline code), `font_size`, and `background`
/// (a code pill / highlight) are all expressible with no further wiring.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{text_run, text_spans, Styled};
/// use openapp_style::ColorRole;
///
/// let _p = text_spans([
///     text_run("Regular text with "),
///     text_run("bold").bold(),
///     text_run(", "),
///     text_run("italic").italic(),
///     text_run(" and "),
///     text_run("code").font_family("SF Mono").background(ColorRole::Surface),
/// ]);
/// ```
#[derive(Clone, Debug)]
pub struct TextRun {
    text: String,
    style: ResolvedRunStyle,
    /// The run's link target; `style.link` carries its engine marker so the
    /// run shapes underlined.
    link: Option<LinkTarget>,
    /// The declared ink ([`Self::color`]), resolved against the painting
    /// theme at paint, so a role follows a theme switch.
    color: Option<MaybeSignal<ThemeColor>>,
    /// The declared glyph background ([`Self::background`]), resolved like
    /// [`Self::color`].
    background: Option<MaybeSignal<ThemeColor>>,
}

/// Two runs are equal when their text, style, link and their colour
/// declarations' current values are.
impl PartialEq for TextRun {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
            && self.style == other.style
            && self.link == other.link
            && self.color.as_ref().map(MaybeSignal::peek)
                == other.color.as_ref().map(MaybeSignal::peek)
            && self.background.as_ref().map(MaybeSignal::peek)
                == other.background.as_ref().map(MaybeSignal::peek)
    }
}

impl TextRun {
    /// This run's declared ink and background, resolved against `theme`.
    fn resolved_inks(&self, theme: &Theme) -> RunInks {
        RunInks {
            color: self.color.as_ref().map(|c| c.get().resolve(theme)),
            background: self.background.as_ref().map(|c| c.get().resolve(theme)),
        }
    }
}

/// One run's resolved ink and background (`None` = not declared).
#[derive(Clone, Copy, Debug, PartialEq)]
struct RunInks {
    color: Option<Color>,
    background: Option<Color>,
}

// Field-wise `MemoEq` (the total equality `openapp_signals::derived` memoizes
// on): `ResolvedRunStyle` carries `Option<f32>` metrics, so `==` is irreflexive
// the moment one is `NaN`. Written here rather than in `memo_eq_impls.rs`
// because the fields are private to this module. The exhaustive destructuring
// makes a new `TextRun` field a compile error instead of a silently dropped
// comparison.
impl openapp_geo::MemoEq for TextRun {
    fn memo_eq(&self, other: &Self) -> bool {
        let TextRun {
            text: _,
            style: _,
            link: _,
            color: _,
            background: _,
        } = self;
        // `LinkTarget` and `ThemeColor` are `Eq`: their `==` is already total.
        self.text.memo_eq(&other.text)
            && self.style.memo_eq(&other.style)
            && self.link == other.link
            && self.color.as_ref().map(MaybeSignal::peek)
                == other.color.as_ref().map(MaybeSignal::peek)
            && self.background.as_ref().map(MaybeSignal::peek)
                == other.background.as_ref().map(MaybeSignal::peek)
    }
}

/// Start a styled [`TextRun`] carrying `text`, with no style overrides (every
/// attribute inherits the base typography until refined). Chain the setters,
/// e.g. `text_run("code").font_family("SF Mono").background(pill)`.
pub fn text_run(text: impl Into<String>) -> TextRun {
    TextRun {
        text: text.into(),
        style: ResolvedRunStyle::default(),
        link: None,
        color: None,
        background: None,
    }
}

impl TextRun {
    /// Bold this run — folds to *at least* Bold over the base weight (never
    /// lighter than the surrounding text).
    pub fn bold(mut self) -> Self {
        self.style.bold = true;
        self
    }

    /// Italicize this run.
    pub fn italic(mut self) -> Self {
        self.style.italic = true;
        self
    }

    /// Underline this run.
    pub fn underline(mut self) -> Self {
        self.style.underline = true;
        self
    }

    /// Strike this run through.
    pub fn strikethrough(mut self) -> Self {
        self.style.strikethrough = true;
        self
    }

    /// Override this run's foreground colour (unset ⇒ inherit the base
    /// colour). A role (`ColorRole::Primary`) is resolved against the theme
    /// the text paints under, so the run follows a theme switch; a literal
    /// `Color` stays that colour in every theme; a signal repaints the run
    /// when it is written.
    pub fn color(mut self, color: impl IntoThemeColor) -> Self {
        self.color = Some(color.into_theme_color());
        self
    }

    /// Fill this run's glyph background — a highlight or an inline-code pill
    /// (unset ⇒ no fill). Resolved like [`Self::color`].
    pub fn background(mut self, color: impl IntoThemeColor) -> Self {
        self.background = Some(color.into_theme_color());
        self
    }

    /// Override this run's font family — e.g. a monospace family for inline
    /// code (unset ⇒ inherit the base family).
    pub fn font_family(mut self, family: impl Into<String>) -> Self {
        self.style.family = Some(family.into());
        self
    }

    /// Override this run's font size in logical px (unset ⇒ inherit the base
    /// size).
    ///
    /// A non-finite (`NaN`/`±Inf`) or non-positive size is rejected — the run
    /// keeps inheriting the base size — mirroring `CodeArea::font_size`
    /// (`code_area.rs`). Beyond keeping garbage out of the shaper, this is
    /// load-bearing for the styled paragraph cache: [`ResolvedRunStyle`]
    /// derives `PartialEq` over `size: Option<f32>`, and the
    /// `ParagraphInputs::with_cached_paragraph` rebuild fingerprint compares the run
    /// list by value. A stored `Some(NaN)` compares `!=` itself every frame
    /// (`NaN != NaN`), which would force a rebuild on every paint and defeat
    /// the double-shape cache — the single-style path already
    /// finitizes its size into a stable fingerprint key.
    ///
    /// `CodeArea::font_size`: `crate::CodeArea::font_size`
    pub fn font_size(mut self, size: f32) -> Self {
        if size.is_finite() && size > 0.0 {
            self.style.size = Some(size);
        }
        self
    }

    /// Make this run a link to `target`. The run paints in
    /// the theme's link ink, underlined, and is a real link: Tab focuses it
    /// (in reading order with the paragraph's other links), a click, Return
    /// or the assistive technology's press activates it, and it publishes its
    /// own `Link` accessibility node framed on the run. Each activation fires
    /// [`Text::link_activated`] with `target`; a [`LinkTarget::Url`] also
    /// opens through the runtime URL door.
    pub fn link(mut self, target: impl Into<LinkTarget>) -> Self {
        let target = target.into();
        self.style.link = Some(target.marker());
        self.link = Some(target);
        self
    }

    /// This run's text.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// Read-only text display, driven by [`MaybeSignal<String>`].
///
/// Typography comes from the style cascade and the
/// [`Styled`](openapp_widget::Styled) builders (`font_size`, `color`,
/// `font_family`, `font_weight`, `line_height`, `text_align`, …); with none
/// declared, the text uses the theme's body type and ink. [`Text::max_lines`],
/// [`Text::truncation`], [`Text::spans`] and [`Text::selectable`] cover line
/// limits, styled runs and copyable text.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::text;
/// let _w = text("Hello, world!");
/// ```
///
/// ```no_run
/// use openapp_signals::Signal;
/// use openapp_widgets::{text, Styled, Text};
/// use openapp_paint::Color;
///
/// let count = Signal::new(0i32);
/// let label = openapp_signals::derived(move || count.get().to_string());
/// let _w: Text = text(label).font_size(20.0).color(Color::rgb(0, 0, 0));
/// ```
pub struct Text {
    live_region: Option<openapp_a11y::AxLiveRegion>,
    sizing: openapp_widget::LayoutStyle,
    content: MaybeSignal<String>,
    /// Attributed-span overlay. `None` (the default) = a single-style Text —
    /// EVERY path below runs byte-identically to the historical widget.
    /// `Some(runs)` = the content is styled per-run: shaping routes through
    /// [`TextLayoutEngine::layout_styled_items_with_options`] instead of the
    /// single-style [`ParagraphInputs::build_paragraph`], each run's
    /// [`ResolvedRunStyle`] folded over the resolved base typography.
    ///
    /// `content` STILL holds the concatenated plaintext — it is the SSOT for
    /// a11y name-from-content, selection byte offsets, hit-testing and
    /// `Findable`; the runs are a paint/measure overlay only. Kept a plain
    /// `Vec` (not a `MaybeSignal`): a styled Text is rebuilt from the reactive
    /// tree when its content changes (the enclosing `dynamic()` / per-frame
    /// re-render), the same way an app rebuilds a plain `Text`. The three
    /// caches key on the run list, so a same-widget relayout with changed runs
    /// still reshapes (no stale-paint false-hit).
    spans: Option<Vec<TextRun>>,
    /// **The link runs** of a styled Text (`None` when no run
    /// is a link): each one's model byte range and target, in reading order,
    /// and the keyboard / pointer cursor over them.
    links: Option<LinkRuns>,
    /// Fires once per link activation, with the activated run's target
    /// ([`Self::link_activated`]).
    link_activated: crate::lazy_event::LazyEvent<LinkTarget>,
    /// **The ONE style storage** (there are no discrete `font_size` / `color` /
    /// `align` / `font_weight` /
    /// `font_style` / `font_family` / `line_height` override fields). The
    /// property builders (`openapp_widget::Styled`) write its base slot; the
    /// shaping helpers read the style the one resolver produces from it over
    /// the cascade ([`Self::resolved`] / [`Self::resolved_for_layout`]) — a
    /// declared field wins, an undeclared one inherits, and the font size is
    /// scaled by the reading scale exactly once. `Text` renders text and draws
    /// no chrome, so every box property and every state is rejected.
    slots: StyleSlots<StyleProps>,
    /// Internal semantic role for eagerly constructed form help. The optional
    /// override is read during the same tracked resolution as ordinary text.
    semantic_face: Option<SemanticFace>,
    // None: a plain text leaf is content inside a user template, label elsewhere.
    text_kind: Option<openapp_paint::TextKind>,
    /// Optional visible-line cap (Skia
    /// `ParagraphStyle::set_max_lines`). `None` = unbounded wrap.
    max_lines: Option<usize>,
    overflow_wrap: openapp_text::OverflowWrap,
    /// How the last visible line terminates when
    /// [`Self::max_lines`] clamps the paragraph. `None` defaults to
    /// [`TruncationMode::Clip`].
    truncation: Option<TruncationMode>,
    /// **Optical text-box trim** (`text-box-edge: cap alphabetic`). When
    /// `true`, [`Renderable::layout`] reports a box trimmed to the cap-height→
    /// alphabetic-baseline band and [`Renderable::paint`] shifts the glyphs up
    /// by the trimmed top so the caps sit flush with the (shorter) box. The
    /// insets come from
    /// [`openapp_paint::Paragraph::text_box_trim_insets`]. Default `false`
    /// (byte-identical to the historical top-anchored box). Opt in via
    /// [`Self::text_box_trim`] to align a leading glyph/bullet to a label's
    /// optical center — see that builder for the pattern.
    text_box_trim: bool,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// **Paragraph cache** — cached `LaidOutParagraph` + the rendering-input
    /// fingerprint it was built from. The `with_cached_paragraph`
    /// helper rebuilds only when any input changes; otherwise the
    /// cached `Arc<dyn Paragraph>` is reused both for `intrinsic_size`
    /// in `Renderable::layout` and the painter-cache lookup in
    /// `Renderable::paint`.
    ///
    /// Without this cache, `Text::layout` + `Text::paint` each
    /// rebuild a fresh `LaidOutParagraph` per frame — the forensic
    /// perf report attributes 30–50% of `widget-showcase` paint cost
    /// to the redundant rebuild. The cache collapses both calls to
    /// a single rebuild on input change.
    ///
    /// Mirrors `Button::cached_label` at
    /// `crates/openapp-widgets/src/button.rs:354-372`.
    cached_paragraph: Rc<RefCell<Option<CachedParagraph>>>,
    /// The vertical ink overhang `(top, bottom)` of the paragraph the LAST
    /// paint drew (see [`ink_overhang`]). `paint_overflow` declares the larger
    /// of this and the current paragraph's, because the damage of a content
    /// change is computed AFTER the change: without it "Ay" -> "Ax" declared
    /// no overflow and left the old descender behind.
    painted_ink_overhang: Cell<(f32, f32)>,
    /// The armed reach of THE focus ring the last paint could
    /// draw around a link run (zero without link runs). A run at the box's
    /// edge rings outside it, so [`Widget::paint_overflow`] declares it.
    link_ring_reach: Cell<Insets>,
    /// The measure-side `(content, style, width-bucket) →
    /// Size` shaping memo (`crate::measure_memo::MeasureMemo`). Shared as
    /// an [`Rc`] so the SAME memo backs BOTH this widget's `Renderable::
    /// layout` single-leaf measure closure (`text.rs` `layout`) AND the
    /// connected-tree shadow measure closure (`measure_context`): a miss
    /// in one is a hit in the other. Distinct from `cached_paragraph` (the
    /// PAINT-side single-line cache): the memo is on the MEASURE path,
    /// keyed by width, and amortizes the per-invocation
    /// `TextLayoutEngine::new()` font-collection rebuild the connected
    /// tree's multiplied measure-callback count would otherwise pay on
    /// every leaf, every pass. Interior-mutable behind `&self` (the
    /// `cached_paragraph` precedent); the `Rc` is cloned into the boxed
    /// measure closures.
    measure_memo: Rc<crate::measure_memo::MeasureMemo>,
    /// The `selectable(true)` flag. Default `false`: a
    /// non-selectable `Text` handles no pointer events and paints no
    /// selection highlight (fully additive / inert — the change is
    /// observable ONLY when this is `true`).
    selectable: bool,
    /// **The selection** as
    /// `(anchor_byte, focus_byte)` char-boundary byte offsets into the
    /// content; `None` (the inner `Option`) = no active selection. Backed by
    /// a widget-OWNED [`Signal`] (the Slider drag-writes-`self.value.set()` +
    /// Dropdown self-managed `scroll_y: Signal` precedent), NOT a plain
    /// `RefCell`. `paint` READS it via `.get()` (subscribing the per-window
    /// paint scope) and the `MouseMove` drag arm WRITES it via `.set()` — so a
    /// same-widget `MouseMove` marks the widget paint-dirty and the runtime
    /// SCHEDULES a live repaint of the growing highlight (a plain `RefCell`
    /// wrote no signal, so the runtime scheduled no frame on a MouseMove and
    /// the highlight froze until MouseUp). Self-managing (REACTIVE-SWAP P0
    /// doctrine): the selection lives in the widget's OWN state, read in its
    /// OWN `paint`, written in its OWN `handle` — NOT a `dynamic()`/`show`
    /// reactive node.
    ///
    /// The OUTER `Option` is `Some` ONLY for a `.selectable(true)` Text: the
    /// signal is minted lazily in the `selectable(true)` builder, NOT in
    /// `Text::new`, so a plain read-only `Text` never touches the
    /// signals runtime (preserving the off-thread-construction contract the
    /// non-reactive unit tests + the additive-when-`false` inertness rely on).
    ///
    /// The value is the editors' shape — a NORMALIZED range in
    /// MODEL Unicode scalar values (`None` = nothing selected). The gesture's
    /// display-byte ends stay private ([`Self::gesture_ends`]).
    selection: Option<openapp_signals::SignalBinding<Option<core::ops::Range<usize>>>>,
    /// The `(anchor, focus)` DISPLAY bytes the last gesture (or AT
    /// selection) published, beside the model-USV `(lo, hi)` it wrote into
    /// [`Self::selection`]. The anchor rides here (a shift-extend and a drag
    /// keep it); an app write to the binding makes it stale, and
    /// [`Self::display_ends`] then reads the binding (anchor at its start).
    gesture_ends: Cell<Option<GestureEnds>>,
    /// The run carving the last published `accessibility_text` was minted on,
    /// so an AT position maps back through it.
    ax_published_spans: RefCell<Vec<crate::text_ax::AxRunSpan>>,
    /// `true` between a left-button `MouseDown` and the
    /// matching `MouseUp`, so a `MouseMove` extends the selection focus
    /// only while the button is held.
    gesture: crate::editor::selection::SelectionModel<usize>,
    /// **C8 — multi-click gesture state** (mirrors the editable widgets):
    /// the granularity the in-flight drag extends by + the gesture's ORIGIN
    /// unit in content bytes (the double/triple-clicked word/line a granular
    /// drag never deselects).
    /// Framework-owned bounds; the prepared ink origin includes optical trim.
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_ink: Rc<openapp_widget::PreparedGeometry<PreparedTextInk>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
    #[cfg(any(test, feature = "__test-support"))]
    paragraph_builds: Rc<Cell<u64>>,
}
/// Selectable Text contributes its actual prepared paragraph to the existing
/// editor probe. It has no editing caret; unsupported caret drives fail loudly.
#[cfg(any(test, feature = "__test-support"))]
impl crate::editor::probe::EditorProbeTarget for Text {
    fn probe_editor_name(&self) -> &'static str {
        "Text"
    }
    fn probe_caret(&self) -> Option<openapp_text::Caret> {
        crate::editor::probe::not_this_editors_op("Text", "caret")
    }
    fn probe_doc_caret(&self) -> openapp_text::DocCaret {
        crate::editor::probe::not_this_editors_op("Text", "doc_caret")
    }
    fn probe_install_caret(&self, _: openapp_text::Caret) {
        crate::editor::probe::not_this_editors_op("Text", "install_caret")
    }
    fn probe_paragraph(&self) -> Option<Arc<LaidOutParagraph>> {
        self.prepared_ink.peek().map(|prepared| prepared.paragraph)
    }
    fn probe_caret_local_rect(
        &self,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        crate::editor::probe::not_this_editors_op("Text", "caret_local_rect")
    }
    fn probe_caret_height(&self) -> f32 {
        crate::editor::probe::not_this_editors_op("Text", "caret_height")
    }
    fn probe_move_caret_down_with_layout(&self, _: &LaidOutParagraph, _: &str, _: usize) -> usize {
        crate::editor::probe::not_this_editors_op("Text", "move_caret_down_with_layout")
    }
}

/// A label part's semantic face: the type step, and the part's
/// size and ink DECLARATIONS — resolved here, at this `Text`'s own node.
type SemanticFace = (
    openapp_style::TypeStep,
    MaybeSignal<Option<openapp_style::FontSize>>,
    MaybeSignal<Option<openapp_style::ThemeColor>>,
);

fn text_role_parent<'a>(
    semantic_face: &Option<SemanticFace>,
    theme: &'a ComputedStyle,
    kind: openapp_paint::TextKind,
) -> std::borrow::Cow<'a, ComputedStyle> {
    let parent = if kind == openapp_paint::TextKind::Content {
        let mut content = theme.clone();
        content.text_transform = TextTransform::None;
        content.text_decoration = TextDecoration::None;
        std::borrow::Cow::Owned(content)
    } else {
        std::borrow::Cow::Borrowed(theme)
    };
    let Some((step, size, ink)) = semantic_face.as_ref() else {
        return parent;
    };
    let theme = parent.as_ref();
    let mut parent = theme.clone();
    parent.font_size = crate::typography::role_size(theme, step.of(&theme.type_scale), size.get());
    // The part's ink is a declaration the text inherits (unset: the
    // cascade's), never a snapshot of a resolved colour.
    if let Some(ink) = ink.get() {
        parent = openapp_style::cascade(&parent, &openapp_style::Style::default().with_color(ink));
    }
    std::borrow::Cow::Owned(parent)
}

/// A Text's link runs.
struct LinkRuns {
    runs: Vec<LinkRun>,
    /// Which run Tab has, which one the pointer is over, which one is held
    /// down. A widget-owned `Signal` (the `selection` precedent): `handle`
    /// writes it and `paint` reads it, so a move repaints the run's look and
    /// republishes the AX focus.
    cursor: Signal<LinkCursor>,
}

/// One link run: its MODEL byte range in the Text's content and its target.
struct LinkRun {
    model: core::ops::Range<usize>,
    target: LinkTarget,
}

/// The keyboard / pointer position over a Text's link runs (indices into
/// [`LinkRuns::runs`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LinkCursor {
    focused: Option<usize>,
    hovered: Option<usize>,
    pressed: Option<usize>,
}

impl openapp_signals::ReflexiveEq for LinkCursor {}

/// The inks a paragraph shapes in: the text's resolved ink and, for a Text
/// with link runs, THE link ink (`None` without link runs).
#[derive(Clone)]
struct ParagraphInks {
    text: Color,
    link: Option<Color>,
    /// Each run's resolved declared inks, in run order (empty for a
    /// single-style Text).
    runs: Vec<RunInks>,
}

struct ParagraphInputs<'a> {
    text_kind: openapp_paint::TextKind,
    max_lines: Option<usize>,
    overflow_wrap: openapp_text::OverflowWrap,
    truncation: Option<TruncationMode>,
    spans: &'a Option<Vec<TextRun>>,
    typography_override: bool,
    cached_paragraph: &'a RefCell<Option<CachedParagraph>>,
    #[cfg(any(test, feature = "__test-support"))]
    paragraph_builds: &'a Cell<u64>,
}
impl ParagraphInputs<'_> {
    fn has_typography_override(&self) -> bool {
        self.typography_override
    }
    fn resolved_font_size(&self, theme: &ComputedStyle) -> f32 {
        theme.font_size
    }
    fn resolved_line_height(&self, theme: &ComputedStyle) -> Option<f32> {
        // `theme` is the resolved style; the one line-height rule (card
        // w5-172): a carried line height wins, else R15's normalised box.
        openapp_style::defaults::line_height(theme, openapp_style::defaults::LineBoxRole::Text)
    }
    fn build_text_style(
        &self,
        content_color: Color,
        decoration: TextDecoration,
        theme: &ComputedStyle,
    ) -> TextEngineStyle {
        // RTP-3: route through `resolved_font_size` so an explicit override
        // is text_scale-scaled like the `None` fallback already is.
        TextEngineStyle::plain(self.resolved_font_size(theme), content_color)
            .with_glyph_paint(Default::default())
            .with_content_scale(1.0) // plain text has no model-owned size overrides
            .with_font_family(theme.font_family.clone())
            .with_weight(theme.font_weight)
            .with_style(theme.font_style)
            .with_align(theme.text_align)
            // `Auto` (the default): the text engine infers the BiDi base
            // direction from the run content via UAX-9 first-strong
            // (p5i18n-18). Latin content resolves `Ltr` → byte-identical
            // paragraphs (no golden shift); an RTL run resolves `Rtl`.
            .with_direction(openapp_geo::LayoutDirection::Auto)
            // Resolved by the caller: subscribing on the paint path, peeked on
            // the measure path (see `paint_decoration` / `measure_decoration`).
            .with_decoration(decoration)
            // Identity spacing (`0.0`): the engine makes no
            // `set_letter_spacing`/`set_word_spacing` call at `0.0`, so the
            // shaped paragraph is byte-identical to the pre-field shape and the
            // pixel goldens do not move.
            .with_letter_spacing(theme.letter_spacing)
            .with_word_spacing(theme.word_spacing)
    }
    fn plain_fallback_style(
        &self,
        color: Color,
        decoration: TextDecoration,
        theme: &ComputedStyle,
    ) -> TextEngineStyle {
        // RTP-3: route through `resolved_font_size` so an explicit override is
        // text_scale-scaled like the `None` fallback already is.
        let mut style = crate::typography::text_style(theme, self.resolved_font_size(theme), color);
        style.decoration = decoration;
        style
    }
    fn paint_decoration(&self, theme: &ComputedStyle) -> TextDecoration {
        theme.text_decoration
    }
    fn build_paragraph(
        &self,
        content: &str,
        theme: &ComputedStyle,
        ink: Color,
        paint_width: f32,
        placement: LabelPlacement,
    ) -> LaidOutParagraph {
        // The ink the caller resolved ([`ComputedStyle::ink`] under the theme
        // it paints in): with the ONE storage a declared `.color(..)` — the
        // property or `.style(..)` — is already folded into it, so the helper
        // never re-reads the declaration.
        let color = ink;
        // Both paths build a full `TextEngineStyle` carrying the resolved
        // alignment. The no-override path uses a `plain`-shaped style
        // (system-default family / weight / style) — bit-equivalent to
        // the former `from_simple_string` fast path — but additionally
        // stamps `.align` so the painter honours Center/End. The
        // typography-override path uses the same cascade-resolved style
        // the measure pass uses (`layout_text_style` / `build_text_style`,
        // which already embed `.align`).
        let decoration = self.paint_decoration(theme);
        let style = if self.has_typography_override() {
            self.build_text_style(color, decoration, theme)
        } else {
            // P4.13 defect #1 fix: route the no-override font size through
            // the SAME `plain_fallback_style` helper the MEASURE pass uses
            // (`layout_text_style`), so paint shapes at `self.font_size
            // .unwrap_or(theme.font_size)` — NOT the old hardcoded 14.0
            // literal that diverged from measure under a non-14 theme body
            // size. The shared helper makes the two fallbacks impossible to
            // drift again.
            let mut s = self.plain_fallback_style(color, decoration, theme);
            // Honour the explicit/inherited alignment on the fast path —
            // this is what upgrades the dropped-align Center/End paint to
            // a real Skia-aligned box. Default (`Start`) leaves the key
            // and geometry bit-equivalent with the prior fast path.
            s.align = theme.text_align;
            s
        };
        // p64-14: fold the paragraph-layout builders into the engine's
        // `ParagraphOptions` (NOT the per-run `TextStyle`, which `TextArea`
        // / `squiggle` depend on staying bit-equivalent) and route through
        // the params-carrying engine entry. With none of the three set the
        // value is `ParagraphOptions::default()`, so `layout_with_paragraph_options`
        // shapes byte-identically to the historical `layout` path.
        let style = placement.apply(style);
        let opts = self.paragraph_options(theme);
        TextLayoutEngine::new().layout_with_paragraph_options(
            content,
            &style,
            paint_width,
            opts,
            placement.fallback,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn build_styled_paragraph(
        &self,
        runs: &[TextRun],
        run_inks: &[RunInks],
        theme: &ComputedStyle,
        base: &TextEngineStyle,
        paint_width: f32,
        fallback: openapp_geo::LayoutDirection,
        link_ink: Option<Color>,
    ) -> LaidOutParagraph {
        let items: Vec<StyledLayoutItem> = runs
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut style = r.style.clone();
                let inks = run_inks.get(i).copied().unwrap_or(RunInks {
                    color: None,
                    background: None,
                });
                style.color = inks.color;
                style.background = inks.background;
                // A link run wears the link ink unless the run declares its own.
                if r.link.is_some() && style.color.is_none() {
                    style.color = link_ink;
                }
                StyledLayoutItem::text(r.text.clone(), style)
            })
            .collect();
        let opts = self.paragraph_options(theme);
        TextLayoutEngine::new().layout_styled_items_with_options(
            &items,
            base,
            paint_width,
            opts,
            fallback,
        )
    }
    fn paragraph_options(&self, theme: &ComputedStyle) -> openapp_text::ParagraphOptions {
        openapp_text::ParagraphOptions::default()
            .with_overflow_wrap(self.overflow_wrap)
            .with_max_lines(self.max_lines)
            .with_ellipsis(matches!(self.truncation, Some(TruncationMode::Ellipsis)))
            .with_line_height(self.resolved_line_height(theme))
            // Text has no tab-stop builder; retain the ordinary native default.
            .with_tab_width(None)
            .with_first_line(0.0)
    }
    fn with_cached_paragraph(
        &self,
        content: &str,
        fold: DisplayFold,
        theme: &ComputedStyle,
        inks: ParagraphInks,
        paint_width: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> Arc<LaidOutParagraph> {
        let ParagraphInks {
            text: ink,
            link: link_ink,
            runs: run_inks,
        } = inks;
        // The caller's resolved ink (see `build_paragraph`): the declaration
        // is already in it, and it is part of the rebuild fingerprint below.
        let color = ink;
        let engine_style = self.build_text_style(color, self.paint_decoration(theme), theme);
        let placement =
            LabelPlacement::new(content, theme.text_align, engine_style.direction, direction);
        let resolved_style = placement.apply(engine_style);
        let shaping = openapp_text::ShapingKey::new(
            &resolved_style,
            &self.paragraph_options(theme),
            placement.fallback,
        );
        let paint_width_bits = paint_width.to_bits();
        let mut slot = self.cached_paragraph.borrow_mut();
        let needs_rebuild = match slot.as_ref() {
            Some(c) => {
                c.text_kind != self.text_kind || c.shaping != shaping || c.paint_width_bits != paint_width_bits
                    // The content under the fold: the map is recorded with the
                    // paragraph for the copy map, so a flip that leaves the
                    // display unchanged still re-records it.
                    || !c.shows(content, fold)
                    // Attributed-span cache trap: the run partition is part of
                    // the key. Two run lists over the SAME concatenated
                    // plaintext (which `c.text` compares equal) must still
                    // rebuild — else the second serves the first's stale paint.
                    || c.spans.as_deref() != self.spans.as_deref()
                    // The link ink is the painting theme's: a theme swap
                    // re-inks the link runs.
                    || c.link_ink != link_ink
                    // Each run's declared inks, resolved against the painting
                    // theme: a theme swap re-inks a role-coloured run.
                    || c.run_inks != run_inks
            }
            None => true,
        };
        if needs_rebuild {
            #[cfg(any(test, feature = "__test-support"))]
            self.paragraph_builds.set(self.paragraph_builds.get() + 1);
            let map = DisplayMap::new(content, fold);
            let paragraph = match self.spans.as_deref() {
                // Attributed: fold each run over the resolved base typography.
                // `color` was resolved via a subscribing `.get()` above, so the
                // base carries the same reactive color the plain path does.
                Some(runs) => {
                    let base = resolved_style.clone();
                    let runs = display_runs(runs, fold);
                    self.build_styled_paragraph(
                        &runs,
                        &run_inks,
                        theme,
                        &base,
                        paint_width,
                        placement.fallback,
                        link_ink,
                    )
                }
                None => self.build_paragraph(map.display(), theme, ink, paint_width, placement),
            };
            // The `Arc<dyn Paragraph>` here intentionally holds a
            // `!Send + !Sync` value: `dyn Paragraph` does not bound
            // `Send + Sync` per ARCH §13.1 (single-threaded render
            // model — Skia textlayout state is not thread-safe). The
            // painter-side `PaintCache` already stores
            // `Arc<dyn Paragraph>` with the same lint-suppression;
            // this mirrors that pattern so the widget-side and
            // painter-side caches stay structurally identical.
            #[allow(clippy::arc_with_non_send_sync)]
            let arc = Arc::new(paragraph.with_text_kind(self.text_kind));
            *slot = Some(CachedParagraph {
                text_kind: self.text_kind,
                shaping,
                paint_width_bits,
                model: (!map.is_identity()).then(|| content.to_owned()),
                map,
                spans: (*self.spans).clone(),
                link_ink,
                run_inks,
                paragraph: arc,
            });
        }
        // SAFETY: the slot is always Some after the rebuild branch
        // above; the borrow_mut lifetime is bounded by this function.
        Arc::clone(
            &slot
                .as_ref()
                .expect("cached_paragraph populated above")
                .paragraph,
        )
    }
}

#[derive(Clone)]
struct PreparedTextInk {
    origin: openapp_geo::space::Point<openapp_geo::space::Local>,
    paragraph: Arc<LaidOutParagraph>,
}
impl PartialEq for PreparedTextInk {
    fn eq(&self, other: &Self) -> bool {
        self.origin == other.origin && Arc::ptr_eq(&self.paragraph, &other.paragraph)
    }
}
fn prepare_text_ink(
    inputs: &ParagraphInputs<'_>,
    content: &str,
    theme: &ComputedStyle,
    app_theme: &Theme,
    width: f32,
    trim: bool,
    direction: openapp_geo::LayoutDirection,
) -> PreparedTextInk {
    let fold = crate::field_paragraph_cache::editor_fold(false, theme.text_transform);
    // Launch lane C: link runs ink in THE link ink of the painting theme.
    let link_ink = inputs
        .spans
        .as_deref()
        .is_some_and(|runs| runs.iter().any(|r| r.link.is_some()))
        .then(|| openapp_style::defaults::link_ink(app_theme));
    let inks = ParagraphInks {
        text: theme.ink(app_theme),
        link: link_ink,
        runs: inputs.spans.as_deref().map_or_else(Vec::new, |runs| {
            runs.iter().map(|r| r.resolved_inks(app_theme)).collect()
        }),
    };
    let paragraph = inputs.with_cached_paragraph(content, fold, theme, inks, width, direction);
    let top = if trim {
        paragraph.text_box_trim_insets().0
    } else {
        0.0
    };
    let origin = ContentInsets::new(Insets {
        top,
        ..Insets::ZERO
    })
    .outer_to_content(openapp_geo::space::Point::ZERO);
    PreparedTextInk { origin, paragraph }
}

/// **Paragraph cache** — cached `LaidOutParagraph` + the rendering-input
/// fingerprint it was built from. Mirrors `Button::CachedLabel`.
/// Where a `Text` label's paragraph stands in a window: its base
/// direction (the text's first strong character, else the window's) and the
/// `TextAlign` handed to Skia so the declared alignment's "start" is the
/// window's start ([`crate::mirror::text_align`]).
#[derive(Clone, Copy)]
struct LabelPlacement {
    align: openapp_style::TextAlign,
    /// The window's direction, the engine's fallback for a text with no
    /// strong character.
    fallback: openapp_geo::LayoutDirection,
}

impl LabelPlacement {
    fn new(
        content: &str,
        declared: openapp_style::TextAlign,
        text_direction: openapp_geo::LayoutDirection,
        direction: openapp_geo::LayoutDirection,
    ) -> Self {
        let paragraph_rtl =
            openapp_text::bidi::resolve_direction(text_direction, content, direction)
                == openapp_geo::LayoutDirection::Rtl;
        Self {
            align: crate::mirror::text_align(direction, declared, paragraph_rtl, false),
            fallback: direction,
        }
    }

    /// Window-relative alignment; the shared text resolver owns base direction.
    fn apply(self, mut style: TextEngineStyle) -> TextEngineStyle {
        style.align = self.align;
        style
    }
}

struct CachedParagraph {
    text_kind: openapp_paint::TextKind,
    shaping: openapp_text::ShapingKey,
    paint_width_bits: u32,
    /// **tt-3** — the map of the observed content under the resolved
    /// `text_transform`: its display is what the paragraph was shaped from and
    /// what selection bytes index, and it maps a copied display range back to
    /// MODEL text through exactly the fold that was painted.
    map: DisplayMap,
    /// The MODEL text, kept only when the display differs from it (the map
    /// never hands the model back); `None` means the display IS the model.
    model: Option<String>,
    /// **Attributed-span cache trap.** The run list the styled paragraph was
    /// shaped from (`None` for a single-style Text). A styled Text has no
    /// mutation counter — it is rebuilt fresh from the reactive tree — so the
    /// concatenated-plaintext `text` field alone is NOT a sufficient key: two
    /// different run partitions over the SAME plaintext (e.g. `"abcd"` plain vs
    /// `"ab"`-bold + `"cd"`) must NOT share a cache entry, or the second would
    /// serve the first's stale paint. Comparing the run list (a structural
    /// `PartialEq`, not a lossy hash) makes the fingerprint exact. `None` on
    /// both sides (the single-style path) contributes nothing to the rebuild
    /// decision, so the plain path stays byte-identical.
    spans: Option<Vec<TextRun>>,
    /// The link ink the link runs were shaped in (`None` without link runs).
    link_ink: Option<Color>,
    /// The runs' resolved declared inks the paragraph was shaped in.
    run_inks: Vec<RunInks>,
    /// The cached `LaidOutParagraph` wrapped in `Arc<dyn Paragraph>`
    /// so the painter's `draw_paragraph_cached` trait method can
    /// consume it without re-allocating per paint.
    paragraph: Arc<LaidOutParagraph>,
}

impl CachedParagraph {
    /// `true` when this entry shows `content` under `fold` — allocation-free.
    fn shows(&self, content: &str, fold: DisplayFold) -> bool {
        self.map.fold() == fold
            && match &self.model {
                Some(model) => model == content,
                None => self.map.display() == content,
            }
    }
}

impl Text {
    /// Construct a text widget displaying the given content.
    ///
    /// `content` may be a plain `String`, a `&str`, or a `Signal<String>`
    /// (or any value that converts via `Into<MaybeSignal<String>>`). The
    /// signal variant subscribes the active paint scope on every paint;
    /// the widget runtime uses that subscription to schedule
    /// per-frame repaints.
    pub fn new(content: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            live_region: None,
            sizing: openapp_widget::LayoutStyle::default(),
            content: content.into(),
            // Additive: a plain `Text::new` is single-style (the historical
            // fast path); spans are opted into only via `Text::spans` /
            // `text_spans`.
            spans: None,
            links: None,
            link_activated: crate::lazy_event::LazyEvent::new(),
            // Nothing declared — the shaping helpers resolve to the cascade
            // values, subscribing no signal.
            slots: StyleSlots::default(),
            semantic_face: None,
            text_kind: None,
            max_lines: None,
            overflow_wrap: openapp_text::OverflowWrap::Normal,
            truncation: None,
            text_box_trim: false,
            ax: openapp_widget::AxDecl::default(),
            cached_paragraph: Rc::new(RefCell::new(None)),
            painted_ink_overhang: Cell::new((0.0, 0.0)),
            link_ring_reach: Cell::new(Insets::ZERO),
            measure_memo: crate::measure_memo::MeasureMemo::shared(),
            // p64-15: selection is opt-in and inert by default.
            selectable: false,
            // bug #14: the selection Signal is minted lazily in
            // `selectable(true)` — a plain read-only Text never touches the
            // signals runtime.
            selection: None,
            gesture_ends: Cell::new(None),
            ax_published_spans: RefCell::new(Vec::new()),
            gesture: crate::editor::selection::SelectionModel::default(),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            prepared_ink: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            #[cfg(any(test, feature = "__test-support"))]
            paragraph_builds: Rc::new(Cell::new(0)),
        }
    }

    /// Announce changes through the existing native accessibility publisher.
    /// Empty live text keeps its node so a later outcome can be announced.
    pub fn live_region(mut self, politeness: openapp_a11y::AxLiveRegion) -> Self {
        self.live_region = Some(politeness);
        self
    }

    /// Classify this leaf explicitly. User-template leaves default to Content;
    /// Label opts a template's interface text into inherited chrome typography.
    /// A Content boundary retains properties declared on this text itself.
    pub fn text_kind(mut self, kind: openapp_paint::TextKind) -> Self {
        self.text_kind = Some(kind);
        self
    }

    /// The kind declared for this leaf. A mounted row declares its host's
    /// kind through its cascade.
    fn declared_text_kind(&self) -> Option<openapp_paint::TextKind> {
        self.text_kind
    }

    /// This leaf's text kind: its declaration, else the CASCADE's (a
    /// collection's mounted row declares `Content` through
    /// its style; `Label` by default).
    fn resolved_text_kind(&self, theme: &ComputedStyle) -> openapp_paint::TextKind {
        self.declared_text_kind().unwrap_or(theme.text_kind)
    }

    /// Construct an **attributed** Text from a sequence of styled
    /// [`TextRun`]s, laid out as ONE wrapping paragraph.
    ///
    /// The runs shape through [`TextLayoutEngine::layout_styled_items_with_options`]
    /// with each run's [`ResolvedRunStyle`] folded over the resolved base
    /// typography (per field): a run leaves `bold`/`italic`/family/size/
    /// color/background unset ⇒ it inherits the base, or sets them ⇒ it
    /// overrides for that run only. This is the display counterpart to the
    /// editor widgets — non-interactive styled prose that WRAPS correctly, the
    /// intersection `Text` (single-style), `Row`-of-`Text` (no wrap), and
    /// `RichTextArea` (an editor) could not cover.
    ///
    /// The base-style builders ([`Self::font_size`](openapp_widget::Styled::font_size), [`Self::color`](openapp_widget::Styled::color),
    /// [`Self::line_height`](openapp_widget::Styled::line_height), [`Self::font_family`](openapp_widget::Styled::font_family), [`Self::max_lines`], …)
    /// set the base the runs fold over; [`Self::selectable`] still enables
    /// drag-select + copy (the runs shape into the same [`LaidOutParagraph`]).
    ///
    /// The concatenated run text becomes the widget's `content` — the SSOT for
    /// a11y name-from-content, selection, and hit-testing.
    ///
    /// ```no_run
    /// use openapp_widgets::{text_run, Text};
    /// use openapp_widgets::Styled;
    /// let _p = Text::spans([text_run("Hello "), text_run("world").bold()])
    ///     .font_size(14.0)
    ///     .line_height(1.55);
    /// ```
    pub fn spans(runs: impl IntoIterator<Item = TextRun>) -> Self {
        let runs: Vec<TextRun> = runs.into_iter().collect();
        // The concatenated plaintext is the character-level SSOT (a11y,
        // selection byte offsets, hit-testing, Findable); the per-run styles
        // are a paint/measure overlay layered on it.
        let content: String = runs.iter().map(|r| r.text.as_str()).collect();
        let mut text = Text::new(content);
        // Launch lane C: the link runs, by model byte range in reading order
        // (an empty link run has nothing to focus or press and is dropped).
        let mut at = 0;
        let mut links = Vec::new();
        for run in &runs {
            let end = at + run.text.len();
            if let Some(target) = run.link.as_ref().filter(|_| end > at) {
                links.push(LinkRun {
                    model: at..end,
                    target: target.clone(),
                });
            }
            at = end;
        }
        if !links.is_empty() {
            text.links = Some(LinkRuns {
                runs: links,
                cursor: Signal::new(LinkCursor::default()),
            });
        }
        text.spans = Some(runs);
        text
    }

    /// **Every activation of this Text's link runs**: fires
    /// once per click, Return or assistive-technology press on a link run
    /// ([`TextRun::link`]), with that run's [`LinkTarget`]. A `Url` target has
    /// also gone to the runtime URL door; an `App` target is the app's to
    /// route — subscribe here. A Text without link runs never fires.
    ///
    /// ```no_run
    /// use openapp_widgets::{text_run, text_spans, LinkTarget};
    /// let help = text_spans([text_run("Forgot password?").link(LinkTarget::App("reset".into()))]);
    /// help.link_activated().listen(|target| println!("go to {target:?}"));
    /// ```
    pub fn link_activated(&self) -> openapp_signals::Event<LinkTarget> {
        self.link_activated.get()
    }

    /// Content accessor consumed by the `Findable::find` impl
    /// in `findable_impls.rs`. Reads the [`MaybeSignal<String>`] —
    /// for Signal-bound content this also subscribes the active
    /// paint/effect scope, so a `signal::set` correctly schedules a
    /// repaint when the document changes mid-find.
    pub(crate) fn content_for_findable(&self) -> String {
        self.content.get()
    }

    /// **__test-support** — cumulative MEASURE-memo hits on this
    /// widget's shared memo. The memo backs both `Renderable::layout` and
    /// `measure_context`, so this counts hits across both paths. Precedent
    /// shape: `PaintCache::hits` (`openapp-paint/src/cache.rs:355-363`).
    /// Consumed by `seam_p415_measure_memo.rs`'s appended counter legs.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn measure_memo_hits_for_test(&self) -> u64 {
        self.measure_memo.hits()
    }

    /// **__test-support** — cumulative MEASURE-memo misses on this
    /// widget's shared memo. See [`Self::measure_memo_hits_for_test`].
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn measure_memo_misses_for_test(&self) -> u64 {
        self.measure_memo.misses()
    }

    // `line_height` is `Styled::line_height` (openapp-widget/src/styled.rs) — the
    // inherent copy that shadowed the trait method was removed (no informal style
    // builders; the MULTIPLIER callout + dev advisory live on the trait).

    /// Select the existing native overflow-wrap policy for this caption.
    /// Normal remains the default. Anywhere permits native grapheme-safe
    /// fallback inside unbreakable runs; shaping, intrinsic measurement, paint,
    /// selection and accessibility retain the same original source text.
    /// Line caps and truncation remain independent paragraph options.
    pub fn overflow_wrap(mut self, value: openapp_text::OverflowWrap) -> Self {
        self.overflow_wrap = value;
        self
    }

    /// Clamp the laid-out paragraph to at most `n` visible
    /// lines. Default: unbounded wrap.
    ///
    /// A long string laid out into a narrow box with `max_lines(2)` paints
    /// at most 2 lines; the overflow is clipped (or, with
    /// [`Self::truncation`]`(TruncationMode::Ellipsis)`, terminated with
    /// "…"). Threaded through [`openapp_text::ParagraphOptions`] to Skia's
    /// `ParagraphStyle::set_max_lines`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_widgets::text;
    /// let _w = text("a long caption that would otherwise wrap").max_lines(2);
    /// ```
    pub fn max_lines(mut self, n: usize) -> Self {
        self.max_lines = Some(n);
        self
    }

    /// Choose how the last visible line terminates when
    /// [`Self::max_lines`] clamps the paragraph. Default:
    /// [`TruncationMode::Clip`].
    ///
    /// [`TruncationMode::Ellipsis`] appends "…" to the truncated last line;
    /// [`TruncationMode::Clip`] lets Skia clip at the line box. A
    /// `truncation(..)` with no `max_lines` cap is a no-op (there is no
    /// truncated line). Threaded through [`openapp_text::ParagraphOptions`]
    /// to Skia's `ParagraphStyle::set_ellipsis`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_widgets::{text, TruncationMode};
    /// let _w = text("a long caption…")
    ///     .max_lines(2)
    ///     .truncation(TruncationMode::Ellipsis);
    /// ```
    pub fn truncation(mut self, mode: TruncationMode) -> Self {
        self.truncation = Some(mode);
        self
    }

    /// **Optical text-box trim** — trim this label's box to its
    /// cap-height→alphabetic-baseline band (the CSS `text-box-trim` /
    /// `text-box-edge: cap alphabetic` box), so vertically CENTERING a small
    /// leading glyph/bullet against it aligns the glyph to the label's optical
    /// (cap-band) center instead of the leading-inflated line-box center.
    ///
    /// # Why
    ///
    /// A Text's line box is taller than its ink and the glyphs are
    /// baseline-anchored, so [`row`](crate::row)`.`[`align`](crate::Row::align)`(`[`AlignItems::Center`](openapp_layout::AlignItems::Center)`)`
    /// centers a leading dot against the BOX center — several px above the
    /// text's optical center. `text_box_trim` makes the reported box hug the
    /// cap band, whose center IS the optical center, so the same centered row
    /// aligns the dot to the caps. It also works when a taller trailing sibling
    /// inflates the row: once the label box equals its cap band, centering the
    /// box in the tall row centers the caps, and the dot lands there too.
    ///
    /// # Cost / caveats
    ///
    /// * Opt-in and additive: default Text is unaffected (byte-identical).
    /// * The box shrinks to the cap band, so DESCENDERS (g/y/p) overflow BELOW
    ///   it by design — fine in a row, but a surrounding `overflow: hidden`
    ///   clip could crop them.
    /// * `not(skia)` builds report no trim (the metric is a no-op there).
    ///
    /// # The canonical leading-glyph + label pattern
    ///
    /// ```no_run
    /// use openapp_widgets::{row, text};
    /// use openapp_layout::AlignItems;
    /// // A 9px swatch dot aligned to the title's optical center:
    /// let _r = row()
    ///     .align(AlignItems::Center)
    ///     .child(/* swatch_dot(9.0) */ text("•"))
    ///     .child(text("Feed name").text_box_trim());
    /// ```
    pub fn text_box_trim(mut self) -> Self {
        self.text_box_trim = true;
        self
    }

    /// Make the Text user-selectable. Default: `false` (read-only display).
    ///
    /// A `.selectable(true)` Text responds to a press-drag-release pointer
    /// gesture by building an interior-mutable byte selection over the
    /// dragged-across glyph range, painting a translucent selection-highlight
    /// overlay behind that range, and copying the selected substring to the
    /// system clipboard on the platform copy shortcut (Cmd+C on macOS, Ctrl+C
    /// on Windows and Linux). Caret rendering is OFF — this is
    /// selection-for-copy, not an editable field (the editable companion is
    /// `TextField`).
    ///
    /// The selection lives in the widget's own state, read in its own
    /// [`Widget::handle`] / [`Renderable::paint`]. When `false`, `handle`
    /// returns `Ignored` and `paint` paints no highlight.
    ///
    /// A selectable Text is a Tab stop while it shows text. While its content
    /// is empty or only whitespace there is nothing to select: it takes no
    /// focus and publishes no accessibility node.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use openapp_widgets::text;
    /// let _w = text("copy me").selectable(true);
    /// ```
    pub fn selectable(mut self, enabled: bool) -> Self {
        self.selectable = enabled;
        // bug #14: mint the widget-OWNED selection Signal lazily here (the
        // selectable builder runs in the app/test construction scope, on the
        // signals-runtime thread), so `Text::new` itself never touches the
        // runtime. Idempotent: a re-`selectable(true)` keeps the existing
        // signal; `selectable(false)` drops it (the selection is inert).
        self.selection = if enabled {
            Some(self.selection.unwrap_or_else(|| Signal::new(None).into()))
        } else {
            None
        };
        self
    }

    /// Bind the authoritative selection and enable selection interaction.
    ///
    /// The value is the editors' shape: a normalized
    /// `start..end` in MODEL Unicode scalar values of the content (`None` =
    /// nothing selected), whatever `text_transform` displays — the same unit
    /// [`TextFieldHandle::selection_signal`](crate::TextFieldHandle::selection_signal)
    /// reports. A backward drag still reads `lo..hi`.
    pub fn selection(
        mut self,
        selection: impl Into<openapp_signals::SignalBinding<Option<core::ops::Range<usize>>>>,
    ) -> Self {
        let selection = selection.into();

        self.selectable = true;
        self.selection = Some(selection);
        self
    }

    /// Observe the authoritative selection (normalized model USV, see
    /// [`Self::selection`]) when selection is enabled.
    pub fn selection_signal(
        &self,
    ) -> Option<openapp_signals::ReadSignal<Option<core::ops::Range<usize>>>> {
        self.selection
            .as_ref()
            .map(openapp_signals::SignalBinding::read_only)
    }
}

impl Text {
    /// True if any of the three typography overrides
    /// (`font_weight`, `font_style`, `font_family`) is set. When `false`
    /// the fast path
    /// ([`LaidOutParagraph::from_simple_string`]) renders the widget;
    /// when `true` we route through
    /// [`TextLayoutEngine::layout`] so the user-set weight / style /
    /// family actually reaches Skia. The branch keeps the existing
    /// plain-text goldens bit-equivalent for callers that don't touch these
    /// builders.
    fn has_typography_override(&self) -> bool {
        // A presence question about the declaration (not a value): the
        // declared base, as the runtime reads it.
        self.style_properties().is_some_and(|declared| {
            declared.font_weight.is_some()
                || declared.font_style.is_some()
                || declared.font_family.is_some()
                || declared.letter_spacing.is_some()
                || declared.word_spacing.is_some()
        })
    }

    /// Bind a semantic face — a label part's step, size and ink — without
    /// allocating another signal. A form keeps one part shared by its
    /// already-constructed help leaves (the part is a
    /// [`LabelStyle`](openapp_widget::LabelStyle), read here as declarations).
    /// `default_ink` is the part's stock ink when it sets none (`None`: the
    /// inherited one).
    pub(crate) fn semantic_label(
        mut self,
        step: openapp_style::TypeStep,
        part: Rc<RefCell<openapp_widget::LabelStyle>>,
        default_ink: Option<openapp_style::ThemeColor>,
    ) -> Self {
        self.text_kind = Some(openapp_paint::TextKind::Label);
        let (size_part, ink_part) = (part.clone(), part);
        self.semantic_face = Some((
            step,
            MaybeSignal::computed(move || {
                size_part.borrow().font_size.as_ref().map(MaybeSignal::get)
            }),
            MaybeSignal::computed(move || {
                ink_part
                    .borrow()
                    .color
                    .as_ref()
                    .map(MaybeSignal::get)
                    .or(default_ink)
            }),
        ));
        self
    }

    /// **CASCADE-TEXTSCALE (bug #3) — `Text`'s accessibility self-scale.**
    ///
    /// Apply the accessibility `text_scale` to the inherited cascade
    /// [`ComputedStyle`] EXACTLY ONCE, exactly as every other text-rendering
    /// widget does in its own paint/measure body
    /// (`button.rs:952`, `checkbox.rs:383`, `text_field.rs:1191` all call
    /// `cascade_with_accessibility(&ctx.theme, &base, prefs)`). `Text` was the
    /// SOLE shipped widget that read `theme.font_size` WITHOUT self-applying
    /// this scale (`build_text_style` / `plain_fallback_style` /
    /// `with_cached_paragraph` all did a bare `self.font_size.unwrap_or(
    /// theme.font_size)`), so a user's `text_scale = 1.5` left every `Text`
    /// rendered at 1.0× — a silent accessibility regression once the runtime's
    /// per-node structural cascade was made scale-neutral.
    ///
    /// The overlay is an empty [`Style`] (NO local `font_size`), so the
    /// returned style is byte-identical to `theme` for every field EXCEPT
    /// `font_size`, which is multiplied by `prefs.text_scale`
    /// (`cascade.rs:152`). Routing BOTH the paint path (`Renderable::paint`)
    /// AND the measure/layout paths (`Renderable::layout`,
    /// `Widget::measure_context`) through this single helper keeps the reserved
    /// box and the painted ink at the SAME scaled size — the cascade-time
    /// multiply (NOT a paint-time-only one) is what avoids the
    /// overflow/clipping divergence the `cascade.rs` doc warns about.
    ///
    /// The live prefs are read via the SAME process-global signal idiom the
    /// sibling widgets use (`AccessibilityPreferences::signal().get()`);
    /// `.get()` (not `.peek()`) registers the paint/measure read-edge so a
    /// prefs write re-renders this widget on the next frame.
    /// The cascade input of the resolve: the node's cascade, with the form
    /// part role (title / caption) as its font size when one applies — so a
    /// declared `font_size` still wins over it (the resolver applies the
    /// declaration last).
    fn role_parent<'a>(&self, theme: &'a ComputedStyle) -> std::borrow::Cow<'a, ComputedStyle> {
        text_role_parent(&self.semantic_face, theme, self.resolved_text_kind(theme))
    }

    /// **The PAINT read** — this widget's style through the one resolver: the
    /// declaration over the cascade (and the form role size,
    /// [`Self::role_parent`]), the font size scaled by the reading scale
    /// exactly once. Subscribing, so a bound property repaints. The ink stays
    /// a declaration here; the caller resolves it at the painting theme
    /// (`ComputedStyle::ink`).
    ///
    /// (CASCADE-TEXTSCALE, bug #3: the runtime's per-node structural cascade is
    /// scale-neutral, so `Text` must resolve through the scaled cascade or it
    /// renders at 1.0× regardless of the user's `text_scale`.)
    fn resolved(&self, theme: &ComputedStyle) -> ComputedStyle {
        resolve_style_slots(
            &self.role_parent(theme),
            &self.slots,
            &StyleSlots::default(),
            AccessibilityPreferences::signal().get(),
            PseudoStates::default(),
        )
    }

    /// **The MEASURE read** — [`Self::resolved`] for the layout paths: a
    /// declared paint-only field (colour, decoration) is read without
    /// subscribing, so its write never relayouts; the layout-affecting
    /// ones subscribe the measure.
    fn resolved_for_layout(&self, theme: &ComputedStyle) -> ComputedStyle {
        resolve_style_slots_for_layout(
            &self.role_parent(theme),
            &self.slots,
            &StyleSlots::default(),
            AccessibilityPreferences::signal().get(),
            PseudoStates::default(),
        )
    }

    /// Shared shaping inputs and the single cached paragraph owner. Mounted
    /// geometry captures these same inputs; explicit detached preparation uses
    /// the identical cache implementation.
    fn paragraph_inputs(&self, theme: &ComputedStyle) -> ParagraphInputs<'_> {
        ParagraphInputs {
            text_kind: self.resolved_text_kind(theme),
            max_lines: self.max_lines,
            overflow_wrap: self.overflow_wrap,
            truncation: self.truncation,
            spans: &self.spans,
            typography_override: self.has_typography_override(),
            cached_paragraph: &self.cached_paragraph,
            #[cfg(any(test, feature = "__test-support"))]
            paragraph_builds: &self.paragraph_builds,
        }
    }

    #[cfg(test)]
    fn with_cached_paragraph(
        &self,
        content: &str,
        fold: DisplayFold,
        theme: &ComputedStyle,
        ink: Color,
        paint_width: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> Arc<LaidOutParagraph> {
        self.paragraph_inputs(theme).with_cached_paragraph(
            content,
            fold,
            theme,
            ParagraphInks {
                text: ink,
                link: None,
                runs: Vec::new(),
            },
            paint_width,
            direction,
        )
    }

    fn prepare_paint_geometry(
        &self,
        theme: &ComputedStyle,
        app_theme: &Theme,
        bounds: Rect<Committed>,
        direction: openapp_geo::LayoutDirection,
    ) -> PreparedTextInk {
        prepare_text_ink(
            &self.paragraph_inputs(theme),
            &self.content.get(),
            &self.resolved(theme),
            app_theme,
            bounds.size.width,
            self.text_box_trim,
            direction,
        )
    }

    fn prepared_ink(&self) -> PreparedTextInk {
        self.prepared_ink
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn paragraph_builds_for_test(&self) -> u64 {
        self.paragraph_builds.get()
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn prepared_ink_origin_for_test(
        &self,
    ) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
        self.geometry_bounds
            .to_committed(self.prepared_ink().origin)
    }

    /// Build the [`TextEngineStyle`] (the
    /// [`openapp_text::TextStyle`] 7-field struct) the engine
    /// consumes, from the RESOLVED style (the declaration over the cascade).
    fn build_text_style(
        &self,
        content_color: Color,
        decoration: TextDecoration,
        theme: &ComputedStyle,
    ) -> TextEngineStyle {
        self.paragraph_inputs(theme)
            .build_text_style(content_color, decoration, theme)
    }

    /// Build the [`TextEngineStyle`] used by the
    /// layout-time width-reflow measure callback.
    ///
    /// Mirrors the *paint* path's shaping so the reflowed height the
    /// MeasureFunc reports matches what `paint` ultimately draws:
    /// - no typography override → a `plain`-shaped style (empty
    ///   `font_family`, default weight/style), bit-equivalent to the
    ///   fast path's [`LaidOutParagraph::from_simple_string`] (which also
    ///   uses the system-default font + empty family);
    /// - any override set → the same cascade-resolved style
    ///   [`Self::build_text_style`] feeds [`TextLayoutEngine::layout`] on
    ///   the paint path.
    ///
    /// Keeping the two shaping inputs identical is what lets the
    /// seam-gate assert `measured.height == TextLayoutEngine::layout(text,
    /// style, width).intrinsic_size().height` to within sub-pixel.
    ///
    /// **The MEASURE-path color read.** Color does
    /// not affect glyph metrics, so the measured `Size` is identical regardless
    /// of color. The declaration is read with a NON-subscribing `.peek()`, so
    /// the reflow stays geometry-identical while NOT registering a
    /// `(id, LayoutAffecting)` colour edge under the reconciler's measure
    /// tracking scope — the spurious relayout a subscribing `.get()` here
    /// would cause. The live repaint subscription is the PAINT path's
    /// (`build_paragraph` / `with_cached_paragraph`, which are handed the
    /// resolved ink). With nothing declared the measure shapes at
    /// [`crate::typography::MEASURE_INK`]: an INHERITED ink resolves against
    /// the theme a node PAINTS under ([`ComputedStyle::ink`]), so a measure
    /// may never carry it.
    fn measure_color(&self) -> Color {
        // Read through the DECLARED-BASE accessor, never off the slots: at
        // measure the only ink a node may carry is its own declaration — a
        // literal, theme-free — so this is the handover `style_properties` is
        // for, not a second resolution beside the resolver's.
        // A ROLE has no value without a theme and a measure has none — but
        // glyph metrics do not depend on ink at all, so the measurement ink
        // stands in for it. Only a LITERAL declaration is carried through.
        self.style_properties()
            .and_then(|declared| declared.color.as_ref())
            .and_then(|declared| declared.peek().literal())
            .unwrap_or(crate::typography::MEASURE_INK)
    }

    fn layout_text_style(&self, theme: &ComputedStyle) -> TextEngineStyle {
        // RTP-1 (phase6.6 airtight): resolve color WITHOUT subscribing on the
        // MEASURE path. `layout_text_style` runs from `Renderable::layout`
        // (text.rs) AND `Widget::measure_context` (text.rs), both inside the
        // reconciler's `push_widget_tracking(id, FieldTag::LayoutAffecting)`
        // guard (shadow.rs). A subscribing `.get()` here would register a
        // `(id, LayoutAffecting)` color edge, so a bound-color write fires a
        // wasteful relayout (the strongest-tag reduce makes LayoutAffecting
        // swallow the PaintOnly tag) even though color never changes the
        // measured glyph box. The PAINT path (`build_paragraph` /
        // `with_cached_paragraph`) keeps the subscribing `.get()` so a color
        // write still schedules a live repaint via the PaintOnly edge.
        let color = self.measure_color();
        let decoration = self.measure_decoration(theme);
        if self.has_typography_override() {
            self.build_text_style(color, decoration, theme)
        } else {
            // Match `from_simple_string`'s shape: empty family (system
            // default), default weight/style/align, the widget's resolved font
            // size + color + decoration.
            self.plain_fallback_style(color, decoration, theme)
        }
    }

    /// The ONE memo-routed width→`Size` measure closure,
    /// consumed by BOTH `Renderable::layout` (the single-leaf measure
    /// path) AND [`Self::measure_context`] (the connected-tree shadow
    /// leaf). Closes over the resolved `content` + engine `style` + a clone
    /// of the shared [`crate::measure_memo::MeasureMemo`] `Rc`, so both
    /// callers shape through the SAME memo (a miss in one is a hit in the
    /// other). The closure is the engine-agnostic
    /// [`openapp_layout::TextMeasure`] (`Fn(Option<f32>) -> Size`): no
    /// `taffy::*` / `skia_safe::*` crosses it (Q38), and the input stays a
    /// plain width — no baseline channel. On a miss the memo
    /// shapes ONCE at the genuine width (`None` → `f32::INFINITY`
    /// single-line, the exact pre-memo behaviour); on a hit it returns the
    /// stored `Size` bit-exactly.
    fn memo_routed_measure(
        &self,
        theme: &ComputedStyle,
        content: String,
        style: TextEngineStyle,
    ) -> TextMeasure {
        let memo = Rc::clone(&self.measure_memo);
        // phase6.4-airtight bug #6: thread the SAME paragraph options the paint
        // pass applies (`build_paragraph` → `layout_with_paragraph_options`)
        // into the MEASURE shape, so Taffy reserves the clamped / re-spaced box
        // — not the uncapped / 1×-spaced one. `ParagraphOptions` is `Copy`, so
        // the closure captures it by value (no `&self` borrow escapes).
        let opts = self.paragraph_options(theme);
        Box::new(move |input: openapp_widget::MeasureInput| {
            let shaped = memo.shape_with(&content, &style, input.width, opts);
            openapp_widget::Measured::new(Size {
                width: input
                    .width
                    .map_or(shaped.size.width, |w| shaped.size.width.min(w)),
                height: shaped.size.height,
            })
            .with_first_baseline(shaped.first_baseline)
        })
    }

    /// **The ONE shared no-typography-override**
    /// (`plain`) style constructor, used by BOTH the measure path
    /// ([`Self::layout_text_style`], text.rs) AND the paint path
    /// ([`ParagraphInputs::build_paragraph`]).
    ///
    /// The headline defect was that these two fallbacks resolved the font
    /// size INCONSISTENTLY: measure cascaded `self.font_size.unwrap_or(
    /// theme.font_size)` while paint HARDCODED `self.font_size.unwrap_or(
    /// 14.0)`. For a plain `Text` under a non-14 theme body size the two
    /// passes diverged (measure reserved a `theme.font_size`-metric box,
    /// paint drew 14px ink). Routing BOTH passes through this single helper
    /// makes the fallback impossible to drift again: there is now exactly
    /// one `unwrap_or(theme.font_size)` site for the no-override fast path.
    ///
    /// The returned style carries the cascaded font size + resolved color
    /// and is otherwise `plain`-shaped (empty family, default weight/style,
    /// `align = Start`). Callers that additionally need the resolved
    /// alignment in the painted box (paint) stamp `.align` on top — the
    /// measure pass leaves it at the `plain` default because alignment does
    /// not affect the reflowed height it reports.
    fn plain_fallback_style(
        &self,
        color: Color,
        decoration: TextDecoration,
        theme: &ComputedStyle,
    ) -> TextEngineStyle {
        self.paragraph_inputs(theme)
            .plain_fallback_style(color, decoration, theme)
    }

    /// The inherited `text_transform`: the widget property (subscribing — a
    /// flip re-shapes AND re-measures; `field_tag.rs` tags it
    /// `LayoutAffecting`) else the cascade.
    fn resolved_transform(&self, theme: &ComputedStyle) -> TextTransform {
        theme.text_transform
    }

    /// The inherited `text_decoration` on the MEASURE path: NON-subscribing.
    /// A decoration moves no glyph (`field_tag.rs`: `PaintOnly`), so a
    /// subscribing read under the measure's `LayoutAffecting` tracking scope
    /// would relayout for nothing — the same discipline as the colour read.
    fn measure_decoration(&self, theme: &ComputedStyle) -> TextDecoration {
        // `theme` is [`Self::resolved_for_layout`], which peeked it.
        theme.text_decoration
    }

    /// **Attributed-span measure closure** — the styled counterpart to
    /// [`Self::memo_routed_measure`], consumed by BOTH [`Renderable::layout`]
    /// (single-leaf) and [`Widget::measure_context`] (connected shadow leaf).
    ///
    /// Bypasses the single-style `MeasureMemo` (whose `(content, style, width)`
    /// key cannot represent per-run styles) and shapes the runs directly,
    /// reporting the laid-out `intrinsic_size` with the SAME width clamp
    /// the memo path applies (a definite proposed width is the wrap budget, so
    /// the reported width is bound to it; the height is the reflow height
    /// as-is). Owns a clone of the runs + the resolved `base` so the boxed
    /// closure is `'static`.
    fn styled_measure(
        &self,
        theme: &ComputedStyle,
        runs: &[TextRun],
        base: TextEngineStyle,
    ) -> TextMeasure {
        let runs: Vec<TextRun> = runs.to_vec();
        let opts = self.paragraph_options(theme);
        Box::new(move |input: openapp_widget::MeasureInput| {
            let items: Vec<StyledLayoutItem> = runs
                .iter()
                .map(|r| StyledLayoutItem::text(r.text.clone(), r.style.clone()))
                .collect();
            let shape_width = input.width.unwrap_or(f32::INFINITY);
            let para = TextLayoutEngine::new().layout_styled_items_with_options(
                &items,
                &base,
                shape_width,
                opts,
                crate::typography::MEASURE_FALLBACK,
            );
            let size = para.intrinsic_size();
            openapp_widget::Measured::new(Size {
                width: input.width.map_or(size.width, |w| size.width.min(w)),
                height: size.height,
            })
            .with_first_baseline(para.first_baseline())
        })
    }

    /// Fold the `line_height` / `max_lines` / `truncation`
    /// builders into an [`openapp_text::ParagraphOptions`]. All-unset
    /// yields `ParagraphOptions::default()` (the plain
    /// path). `truncation` is meaningless without a `max_lines` cap, so
    /// `ellipsis` only resolves to `true` when the user picked
    /// [`TruncationMode::Ellipsis`].
    fn paragraph_options(&self, theme: &ComputedStyle) -> openapp_text::ParagraphOptions {
        self.paragraph_inputs(theme).paragraph_options(theme)
    }

    /// **Optical text-box trim insets** `(top, bottom)` for the current
    /// content — or `(0.0, 0.0)` when [`Self::text_box_trim`] is off (the
    /// default, so this is a cheap early-out on the hot measure path).
    ///
    /// The insets derive from the first/last line's font + line metrics
    /// (cap-height, ascent, descent), which are width- and line-count-
    /// independent for a single-font label, so shaping ONCE at
    /// `f32::INFINITY` yields the same insets the width-aware measure/paint
    /// passes would. This is the ONE inset source shared by both measure
    /// paths ([`Renderable::layout`] + [`Widget::measure_context`]); the paint
    /// path reads the same insets off the already-cached `Arc<dyn Paragraph>`
    /// (no reshape). The throwaway shape here is paid only when the opt-in is
    /// on AND the box is being (re)measured.
    ///
    /// Uses the NON-subscribing measure `style` (the caller passes
    /// `layout_text_style`), so no color edge is registered on the measure
    /// path — color never affects the metric anyway.
    fn compute_trim_insets(
        &self,
        theme: &ComputedStyle,
        content: &str,
        style: &TextEngineStyle,
    ) -> (f32, f32) {
        if !self.text_box_trim {
            return (0.0, 0.0);
        }
        let opts = self.paragraph_options(theme);
        let paragraph = TextLayoutEngine::new().layout_with_paragraph_options(
            content,
            style,
            f32::INFINITY,
            opts,
            crate::typography::MEASURE_FALLBACK,
        );
        paragraph.text_box_trim_insets()
    }

    /// The bound selection, a normalized model-USV
    /// range, or `None` when there is no non-empty selection.
    fn selection_range(&self) -> Option<core::ops::Range<usize>> {
        // bug #14: read via `.get()` (NOT `peek`) so the per-window paint scope
        // SUBSCRIBES to the selection signal — a later drag `.set()` then
        // marks this widget paint-dirty and the runtime schedules a live
        // repaint. Called from `paint` (selection-highlight), so the read
        // happens inside the paint subscription scope. U6-7: the binding is
        // already normalized model USV; an empty range selects nothing.
        let range = self.selection.as_ref()?.get()?;
        (range.start < range.end).then_some(range)
    }

    /// The `(anchor, focus)` DISPLAY bytes of the current selection:
    /// the gesture's own pair while the binding still holds what it published,
    /// else the binding's range mapped onto the display (anchor at its start).
    fn display_ends(&self) -> Option<(usize, usize)> {
        let current = self.selection.as_ref()?.peek();
        if let Some((ends, (lo, hi))) = self.gesture_ends.get() {
            if current == (lo < hi).then_some(lo..hi) {
                return Some(ends);
            }
        }
        let range = current?;
        let content = self.content.peek();
        let map = self.display_map();
        Some((
            map.to_display(usv_to_byte(&content, range.start)),
            map.to_display(usv_to_byte(&content, range.end)),
        ))
    }

    /// The one writer of the binding: record the gesture's DISPLAY
    /// ends and publish them as a normalized MODEL-USV range (converted at the
    /// boundary through the display map; a collapsed pair selects nothing).
    fn publish_ends(
        &self,
        selection: impl Into<openapp_signals::SignalBinding<Option<core::ops::Range<usize>>>>,
        ends: (usize, usize),
    ) {
        let selection = selection.into();

        let content = self.content.peek();
        let map = self.display_map();
        let usv = |display: usize| byte_to_usv(&content, map.to_model(display));
        let (a, f) = (usv(ends.0), usv(ends.1));
        let (lo, hi) = (a.min(f), a.max(f));
        self.gesture_ends.set(Some((ends, (lo, hi))));
        selection.set_if_changed((lo < hi).then_some(lo..hi));
    }

    /// The inbound AT selection (`text_selection` action): positions
    /// map back through the carving the runs were PUBLISHED under.
    fn apply_ax_selection(
        &self,
        anchor: openapp_widget::AxTextPosition,
        focus: openapp_widget::AxTextPosition,
    ) {
        let Some(selection) = self.selection.as_ref() else {
            return;
        };
        let content = self.content.peek();
        let (anchor, focus) = {
            let published = self.ax_published_spans.borrow();
            let spans = if published.is_empty() {
                crate::text_ax::ax_run_spans(&content, crate::text_ax::ax_base_rtl(&content, None))
            } else {
                published.clone()
            };
            (
                crate::text_ax::byte_of_position_in(&content, &spans, anchor),
                crate::text_ax::byte_of_position_in(&content, &spans, focus),
            )
        };
        let map = self.display_map();
        self.publish_ends(selection, (map.to_display(anchor), map.to_display(focus)));
    }

    /// Map a window-local pointer into paragraph-local coords
    /// (committed → widget-local → paragraph-local) and resolve it to a byte offset via
    /// the retained concrete [`LaidOutParagraph::hit_test`]. Returns `None`
    /// before geometry preparation or when the point lies
    /// outside the paragraph bounds — in which case the caller clamps to
    /// the nearest end so a drag from just-outside the left edge still
    /// anchors at byte 0.
    /// **tt-3** — the display map selection bytes index: the prepared
    /// paragraph's when it shows the current content, else one built on demand
    /// from the CURRENT content under the fold as far as it resolves without a
    /// cascade in hand (the prepared fold, else the local property against the
    /// root cascade). One fn, so a copy or a snap before the next prepare never
    /// maps through a stale or assumed-identity display.
    fn display_map(&self) -> DisplayMap {
        let content = self.content.peek();
        let slot = self.cached_paragraph.borrow();
        let fold = match slot.as_ref() {
            Some(cached) if cached.shows(&content, cached.map.fold()) => return cached.map.clone(),
            Some(cached) => cached.map.fold(),
            None => crate::field_paragraph_cache::editor_fold(
                false,
                // No shape yet: the declared transform, peeked (the runtime's
                // read of the declared base).
                self.style_properties()
                    .and_then(|declared| declared.text_transform.as_ref())
                    .map_or(TextTransform::None, MaybeSignal::peek),
            ),
        };
        DisplayMap::new(&content, fold)
    }

    /// The DISPLAY text selection bytes index (see [`Self::display_map`]).
    fn painted_text(&self) -> String {
        self.display_map().display().to_owned()
    }

    fn extend_pointer_selection(&self, point: openapp_geo::space::Point<Committed>) {
        let Some(selection) = self.selection.as_ref() else {
            return;
        };
        let current = self.display_ends().unwrap_or((0, 0));
        let extended = self.gesture.extend(
            point,
            current,
            || self.byte_at_pointer(point),
            |byte, granularity| {
                let display = self.painted_text();
                let range = match granularity {
                    crate::editor::selection::SelectGranularity::Word => {
                        crate::editor::selection::word_range_at(&display, byte)
                    }
                    _ => crate::editor::selection::line_range_at(&display, byte, false),
                };
                (range.start, range.end)
            },
        );
        if let Some(pair) = extended {
            self.publish_ends(selection, pair);
        }
    }

    fn byte_at_pointer(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<usize> {
        let prepared = self.prepared_ink();
        let pos = self.geometry_bounds.to_local(pos);
        let local = openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            pos.x - prepared.origin.x,
            pos.y - prepared.origin.y,
        );
        let para = &prepared.paragraph;
        match para.hit_test(local) {
            Some(byte) => Some(byte),
            // Outside the glyph bounds (e.g. the witness presses at x=2,
            // which can be left of the first glyph, or drags 2px past the
            // right edge): clamp to whichever end the pointer is nearer so
            // a full-width drag still spans the whole string. A point left
            // of content → byte 0; right of / below content → text.len().
            None => {
                // The paragraph's own (DISPLAY) text length: selection bytes
                // index the painted paragraph, not the model.
                if local.x <= 0.0 {
                    Some(0)
                } else {
                    Some(para.text_byte_len())
                }
            }
        }
    }
}

/// A gesture's `(anchor, focus)` DISPLAY bytes beside the model-USV
/// `(lo, hi)` it published (see `Text::gesture_ends`).
type GestureEnds = ((usize, usize), (usize, usize));

/// The model byte of Unicode scalar value `usv` in `content` (the
/// end for an index past the last character).
fn usv_to_byte(content: &str, usv: usize) -> usize {
    content
        .char_indices()
        .nth(usv)
        .map_or(content.len(), |(byte, _)| byte)
}

/// The Unicode scalar value count of `content` before model byte
/// `byte` (floored to a character boundary, clamped to the end).
fn byte_to_usv(content: &str, byte: usize) -> usize {
    let mut byte = byte.min(content.len());
    byte = openapp_text::grapheme::floor_char_boundary(content, byte);
    content[..byte].chars().count()
}

/// Apply optical text-box trim insets to a measured [`Size`]: shrink the
/// reported HEIGHT by `top + bottom` (clamped `>= 0`), leaving width untouched.
/// `(0.0, 0.0)` (the trim-off default) returns the size verbatim. Shared by
/// the two measure paths so the single-leaf `Renderable::layout` box and the
/// connected-tree `measure_context` box stay identical.
/// **tt-2** — the styled runs' DISPLAY text under `fold`.
///
/// The fold is applied to the runs' concatenated text as ONE string, so a
/// `Capitalize` word that crosses a run boundary is capitalized once, then the
/// result is cut back at the run boundaries mapped into display space through
/// the same [`DisplayMap`] (tt-3: built in the fold's own pass). The map's
/// offsets are monotone and end at the display's end, so the pieces
/// concatenate to exactly the display. The identity borrows the runs unchanged.
fn display_runs(runs: &[TextRun], fold: DisplayFold) -> std::borrow::Cow<'_, [TextRun]> {
    if fold == DisplayFold::Identity {
        return std::borrow::Cow::Borrowed(runs);
    }
    let plain: String = runs.iter().map(|r| r.text.as_str()).collect();
    let map = DisplayMap::new(&plain, fold);
    if map.is_identity() {
        return std::borrow::Cow::Borrowed(runs);
    }
    let display = map.display();
    let mut out: Vec<TextRun> = Vec::with_capacity(runs.len());
    let (mut model_end, mut start) = (0, 0);
    for run in runs {
        model_end += run.text.len();
        let end = map.to_display(model_end);
        out.push(TextRun {
            text: display[start..end].to_owned(),
            style: run.style.clone(),
            link: run.link.clone(),
            color: run.color.clone(),
            background: run.background.clone(),
        });
        start = end;
    }
    std::borrow::Cow::Owned(out)
}

fn apply_trim(size: Size, (top, bottom): (f32, f32)) -> Size {
    // Preserve top-then-bottom floating-point order at pixel rounding boundaries.
    // These are optical bands, not a new public padding/chrome contract.
    let top = ContentInsets::new(Insets {
        top,
        ..Insets::ZERO
    });
    let bottom = ContentInsets::new(Insets {
        bottom,
        ..Insets::ZERO
    });
    bottom.deflate(top.deflate(size))
}

/// Shorthand free fn — equivalent to [`Text::new`].
///
/// Mirrors the `text(content)` constructor signature.
///
/// **Adoption.** This constructor returns the `Text` VALUE; the
/// cx-live self-insert happens at the ADOPTION boundary — the parent builder
/// (`.child(text(..))` / `dialog(text(..))`) routes the value through
/// `inline_buf::adopt_at_construction`, which inserts it through the
/// `insert_dyn` funnel the instant it is adopted when an ambient build cx is
/// live, and value-boxes it otherwise (drained by the retained
/// `register_children` compat hook).
pub fn text(content: impl Into<MaybeSignal<String>>) -> Text {
    Text::new(content)
}

/// Shorthand free fn — equivalent to [`Text::spans`]. Build an attributed,
/// wrapping paragraph from styled [`TextRun`]s:
///
/// ```no_run
/// use openapp_widgets::{text_run, text_spans, Styled};
/// let _p = text_spans([text_run("plain "), text_run("emphasis").italic()]).font_size(14.0);
/// ```
pub fn text_spans(runs: impl IntoIterator<Item = TextRun>) -> Text {
    Text::spans(runs)
}

/// Reactive **computed** text from a closure — the named-constructor
/// shorthand for `text(MaybeSignal::computed(f))`.
///
/// The closure re-runs on every paint-time read and subscribes the paint
/// scope through whatever signals it touches inside, so a
/// `count.set(..)` re-paints the label with the new string (the
/// [`MaybeSignal::computed`] contract — no memoization; keep the closure
/// cheap). A blanket `From<Fn>` for `MaybeSignal` is impossible (it
/// would overlap the `impl<T> From<T>` coherence-wise), which is why
/// this is a named constructor rather than `text(|| ..)` accepting
/// closures directly.
///
/// ```ignore
/// let count = Signal::new(0u32);
/// text_fn(move || format!("Count: {}", count.get()));
/// ```
///
/// For the format-string case prefer the [`text!`](crate::text!) macro, which collapses
/// the closure + `format!` pair: `text!("Count: {}", count.get())`.
pub fn text_fn(f: impl Fn() -> String + 'static) -> Text {
    Text::new(MaybeSignal::computed(f))
}

/// Reactive formatted text — `format!` arguments, re-rendered whenever a
/// signal read inside them changes.
///
/// `text!("Count: {}", count.get())` expands to
/// [`text_fn`]`(move || format!("Count: {}", count.get()))` — the single
/// most-repeated widget line in real apps, without the
/// `text(derived(move || format!(..)))` nesting. Reads exactly like
/// `format!`/`println!`; any signal `.get()` inside the arguments
/// subscribes the label so it re-paints on change.
#[macro_export]
macro_rules! text {
    ($($arg:tt)*) => {
        $crate::text_fn(move || ::std::format!($($arg)*))
    };
}

/// CARD A7 / `style-one-storage` — `Text`'s one style storage; the
/// standardized property builders (`openapp_widget::Styled`) come with it,
/// replacing the former per-widget ad-hoc copies. `Text` renders text and
/// draws no chrome and no pseudo-state, so it consumes only INHERITED
/// properties (resolved in `Text::resolved`); every box property and every
/// state is rejected. Use Container for a label's outer surface; optical trim
/// remains the text owner's separate ink/measurement contract.
impl Styleable for Text {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, _target: StyleTarget) -> bool {
        false
    }
}

impl Renderable for Text {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Subscribing read: a content write repaints even when no preparation
        // walk ran; the derived reader below owns shaping and its shared cache.
        let _content = self.content.get();
        let prepared = self.prepared_ink();
        let arc = Arc::clone(&prepared.paragraph);
        let paint_origin = if self.prepared_ink.is_reactive() {
            self.geometry_bounds.to_committed(prepared.origin)
        } else {
            ctx.detached_frame()
                .expect("transient Text paint requires its explicit detached frame")
                .to_committed(prepared.origin)
        };
        // Selection and drawing consume the same prepared concrete paragraph.
        // Highlight ink shares its optical-trim-adjusted origin.
        if self.selectable {
            if let Some(range) = self.selection_range() {
                // U6-7: the binding is MODEL USV; map both ends through the
                // painted paragraph's display map, then clamp against the
                // paragraph's own (DISPLAY) text — the bound content may have
                // shrunk since the selection was made — and drop an emptied
                // span. The highlight is THE shared one (`selection_paint`).
                let slot = self.cached_paragraph.borrow();
                if let Some(cached) = slot.as_ref() {
                    let model = cached
                        .model
                        .as_deref()
                        .unwrap_or_else(|| cached.map.display());
                    let to_display = |usv: usize| cached.map.to_display(usv_to_byte(model, usv));
                    let cap = cached.paragraph.text_byte_len();
                    let (start, end) = (
                        to_display(range.start).min(cap),
                        to_display(range.end).min(cap),
                    );
                    if start < end {
                        crate::selection_paint::paint_selection_highlight(
                            ctx,
                            &cached.paragraph,
                            start..end,
                            paint_origin,
                            openapp_style::defaults::text_selection(ctx.app_theme()),
                        );
                    }
                }
            }
        }

        // Route the cached `Arc<dyn Paragraph>` through the painter's
        // `draw_paragraph_cached` trait method. On `SkiaPainter` this consults
        // the per-window LRU; on non-Skia / test painters the default
        // delegation falls through to `draw_paragraph`. Drawn AFTER (over) the
        // highlight, at the trim-adjusted origin.
        // Launch lane C: a link run's pointer wash lies under its glyphs,
        // the focus ring over them.
        self.paint_link_washes(ctx, &prepared, paint_origin);
        self.painted_ink_overhang.set(ink_overhang(arc.as_ref()));
        ctx.painter.draw_paragraph_cached(arc, paint_origin);
        self.paint_link_ring(ctx, &prepared, paint_origin);
    }
}

impl openapp_widget::Sizable for Text {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Text {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// The link runs' geometry, cursor and activation.
impl Text {
    /// Link run `index`'s rects, PARAGRAPH-local (the space of `prepared`'s
    /// paragraph), one per line fragment; empty before preparation.
    fn link_fragments(
        &self,
        index: usize,
        prepared: &PreparedTextInk,
    ) -> Vec<Rect<openapp_geo::space::Local>> {
        let Some(run) = self.links.as_ref().and_then(|links| links.runs.get(index)) else {
            return Vec::new();
        };
        // The runs index the MODEL; the paragraph shows the display.
        let map = self.display_map();
        let cap = prepared.paragraph.text_byte_len();
        let range =
            map.to_display(run.model.start).min(cap)..map.to_display(run.model.end).min(cap);
        prepared.paragraph.selection_rects(range)
    }

    /// Link run `index`'s rects, WIDGET-local.
    fn link_rects(&self, index: usize) -> Vec<Rect<openapp_geo::space::Local>> {
        let Some(prepared) = self.prepared_ink.get() else {
            return Vec::new();
        };
        self.link_fragments(index, &prepared)
            .into_iter()
            .map(|r| {
                Rect::new(
                    prepared.origin.x + r.origin.x,
                    prepared.origin.y + r.origin.y,
                    r.size.width,
                    r.size.height,
                )
            })
            .collect()
    }

    /// The link run under widget-local `pos` — a point inside one of its
    /// rects, the same rects its accessibility frame is cut from.
    fn link_at(&self, pos: openapp_geo::space::Point<openapp_geo::space::Local>) -> Option<usize> {
        let count = self.links.as_ref()?.runs.len();
        (0..count).find(|&index| {
            self.link_rects(index).iter().any(|r| {
                pos.x >= r.origin.x
                    && pos.x < r.origin.x + r.size.width
                    && pos.y >= r.origin.y
                    && pos.y < r.origin.y + r.size.height
            })
        })
    }

    /// Update the link cursor; a no-op write is skipped (no repaint).
    fn move_link_cursor(&self, change: impl FnOnce(&mut LinkCursor)) {
        let Some(links) = self.links.as_ref() else {
            return;
        };
        let mut cursor = links.cursor.peek();
        change(&mut cursor);
        if cursor != links.cursor.peek() {
            links.cursor.set(cursor);
        }
    }

    /// Activate link run `index`: fire [`Self::link_activated`] once with its
    /// target, then follow it (a `Url` opens through the runtime URL door).
    fn activate_link(&self, index: usize) {
        if let Some(run) = self.links.as_ref().and_then(|links| links.runs.get(index)) {
            self.link_activated.fire(run.target.clone());
            follow_link(&run.target);
        }
    }

    /// The link runs' share of [`Widget::handle`]: `Some(result)` when the
    /// event is the links' alone, `None` to let the selection arms see it.
    fn handle_links(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> Option<EventResult> {
        let links = self.links.as_ref()?;
        let last = links.runs.len() - 1;
        let consumed = if self.selectable {
            None
        } else {
            Some(EventResult::Handled)
        };
        match event {
            // Tab enters at the first run, Shift+Tab at the last; a press
            // already put the pressed run under focus, and a program's focus
            // request (the AT's Focus on a run) keeps the run it named.
            UiEvent::FocusGained => {
                let arrival = ctx.focus_arrival();
                self.move_link_cursor(|c| {
                    c.focused = match arrival {
                        Some(openapp_widget::FocusArrival::Forward) => Some(0),
                        Some(openapp_widget::FocusArrival::Backward) => Some(last),
                        Some(openapp_widget::FocusArrival::Pointer) => c.focused,
                        _ => c.focused.or(Some(0)),
                    };
                });
                None
            }
            UiEvent::FocusLost => {
                self.move_link_cursor(|c| c.focused = None);
                None
            }
            // Tab walks the runs in reading order; past the last run (or
            // before the first) the Tab is the focus ring's again.
            UiEvent::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } => {
                let focused = links.cursor.peek().focused;
                let next = if modifiers.shift {
                    focused.and_then(|i| i.checked_sub(1))
                } else {
                    Some(focused.map_or(0, |i| i + 1)).filter(|&i| i <= last)
                };
                Some(match next {
                    Some(index) => {
                        self.move_link_cursor(|c| c.focused = Some(index));
                        EventResult::Handled
                    }
                    None => EventResult::Ignored,
                })
            }
            UiEvent::KeyDown {
                key: Key::Enter, ..
            } => {
                let index = links.cursor.peek().focused?;
                self.activate_link(index);
                Some(EventResult::Handled)
            }
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let hit = self.link_at(self.geometry_bounds.to_local(*pos));
                self.move_link_cursor(|c| {
                    c.pressed = hit;
                    if hit.is_some() {
                        c.focused = hit;
                    }
                });
                hit.and(consumed)
            }
            // A click activates on release over the run it pressed — and,
            // in a selectable Text, only when the press did not drag out a
            // selection.
            UiEvent::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let pressed = links.cursor.peek().pressed?;
                self.move_link_cursor(|c| c.pressed = None);
                let collapsed = self
                    .display_ends()
                    .is_none_or(|(anchor, focus)| anchor == focus);
                if collapsed && self.link_at(self.geometry_bounds.to_local(*pos)) == Some(pressed) {
                    self.activate_link(pressed);
                }
                consumed
            }
            UiEvent::MouseMove { pos, .. } => {
                let hit = self.link_at(self.geometry_bounds.to_local(*pos));
                self.move_link_cursor(|c| c.hovered = hit);
                None
            }
            _ => None,
        }
    }

    /// Paint the link runs' pointer washes (under the glyphs): THE link look
    /// — the Link pack's own pointer rungs, the washes a link button answers
    /// with — through the one shared surface painter.
    fn paint_link_washes(
        &self,
        ctx: &mut PaintCtx<'_>,
        prepared: &PreparedTextInk,
        origin: openapp_geo::space::Point<Committed>,
    ) {
        let Some(links) = self.links.as_ref() else {
            return;
        };
        let cursor = links.cursor.get();
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        // The held run wins; a hovered run washes only while the pointer is
        // over this node.
        let (index, pressed) = match (cursor.pressed, cursor.hovered.filter(|_| psr.hovered())) {
            (Some(index), _) => (index, true),
            (None, Some(index)) => (index, false),
            (None, None) => return,
        };
        let pack = openapp_style::defaults::button_slots(
            ctx.app_theme(),
            openapp_style::ButtonVariantKind::Link,
        );
        let surfaces = openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &StyleSlots::default(),
            &pack,
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(true)
                .with_active(pressed)
                .with_pressed(pressed),
        );
        let Some(look) = surfaces.pointer else { return };
        let surface = openapp_widget::ResolvedSurface::of(&look, ctx.app_theme());
        for r in self.link_fragments(index, prepared) {
            let rect = Rect::new(
                origin.x + r.origin.x,
                origin.y + r.origin.y,
                r.size.width,
                r.size.height,
            );
            openapp_widget::paint_resolved_surface(ctx, rect, look.corner_radius, &surface);
        }
    }

    /// Paint THE keyboard focus ring around the focused link run (keyboard
    /// focus only — [`crate::pseudo_state_paint::default_focus_ring`]),
    /// drawn so it covers no glyph ink ([`Self::link_ring_targets`]).
    fn paint_link_ring(
        &self,
        ctx: &mut PaintCtx<'_>,
        prepared: &PreparedTextInk,
        origin: openapp_geo::space::Point<Committed>,
    ) {
        if self.links.is_none() {
            return;
        }
        // Armed every frame (the w5-145 rule): the frame that gains focus
        // already declares the band its ring lands in — the stock ring's
        // reach, plus the glyph spill a run's ink can have past its advance.
        let armed = crate::pseudo_state_paint::stock_ring_armed_reach(ctx.app_theme());
        let spill = Insets {
            top: 0.0,
            right: GLYPH_INK_SPILL_OUTSET,
            bottom: 0.0,
            left: GLYPH_INK_SPILL_OUTSET,
        };
        self.link_ring_reach.set(Insets {
            top: armed.top + spill.top,
            right: armed.right + spill.right,
            bottom: armed.bottom + spill.bottom,
            left: armed.left + spill.left,
        });
        let Some(index) = self
            .links
            .as_ref()
            .and_then(|links| links.cursor.get().focused)
        else {
            return;
        };
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        let radius = ctx.app_theme().radius.sm;
        for (r, rounded) in self.link_ring_targets(index, prepared, ring) {
            let rect = Rect::new(
                origin.x + r.origin.x,
                origin.y + r.origin.y,
                r.size.width,
                r.size.height,
            );
            openapp_widget::paint_outline_ring(ctx, rect, if rounded { radius } else { 0.0 }, ring);
        }
    }

    /// The boxes THE ring is drawn AROUND (outside, at its token offset) for
    /// link run `index`, PARAGRAPH-local, one per line fragment — placed so the
    /// ring covers NO glyph ink (ruling (A), launch-widgets PLAN). Paint only:
    /// the run's AX frame and hit test stay the run itself.
    ///
    /// - Punctuation that ABUTS the run (no whitespace between — the comma
    ///   in "documentation,") joins the box: the gap to it (1.2–1.7 px) is
    ///   narrower than the ring's stroke, so the ring goes around it.
    /// - A side facing whitespace keeps the token offset, unclamped (a space
    ///   leaves room for the stock ring, and the ring follows its token).
    /// - A side facing an abutting non-punctuation glyph, and the top and
    ///   bottom facing the ink of a neighbouring line (a wrap), move in
    ///   toward the run so the offset, the stroke and a pixel of
    ///   anti-aliasing clear that ink — down to the run's own ink edge.
    ///
    /// A fragment's box is its glyphs' ink across and its line box down (the
    /// line box holds the glyphs and the underline), grown over any own ink
    /// that leaves the line box (a descender). With no knowable ink
    /// (`LaidOutParagraph::cluster_ink` empty) the ring surrounds the run's
    /// advance boxes. Each box says whether its ring may round its corners:
    /// not where a side had to move in (a rounded corner would cut across
    /// the box's own ink at that corner — a descender at a wrap).
    fn link_ring_targets(
        &self,
        index: usize,
        prepared: &PreparedTextInk,
        ring: openapp_style::ResolvedOutline,
    ) -> Vec<(Rect<openapp_geo::space::Local>, bool)> {
        type LocalRect = Rect<openapp_geo::space::Local>;
        // Clearance from other ink for the ring's anti-aliased edge.
        const CLEARANCE: f32 = 1.0;
        let Some(run) = self.links.as_ref().and_then(|links| links.runs.get(index)) else {
            return Vec::new();
        };
        let map = self.display_map();
        let display = map.display();
        let para = &prepared.paragraph;
        let cap = para.text_byte_len().min(display.len());
        let (start, end) = (
            map.to_display(run.model.start).min(cap),
            map.to_display(run.model.end).min(cap),
        );
        let punctuation = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
        // Grow the box's range over the punctuation abutting the run.
        let mut from = start;
        while let Some(c) = display[..from]
            .chars()
            .next_back()
            .filter(|&c| punctuation(c))
        {
            from -= c.len_utf8();
        }
        let mut to = end;
        while let Some(c) = display[to..cap].chars().next().filter(|&c| punctuation(c)) {
            to += c.len_utf8();
        }
        let fragments = para.selection_rects(from..to);
        let inks = para.cluster_ink(0..cap);
        if inks.is_empty() {
            return para
                .selection_rects(start..end)
                .into_iter()
                .map(|r| (r, true))
                .collect();
        }
        let (width, offset) = (ring.width.max(0.0), ring.offset.max(0.0));
        // How far the ring's inner edge may stand off the box's ink on a side
        // whose nearest other ink is `gap` away.
        let stand_off = |gap: f32| (gap - width - CLEARANCE).clamp(0.0, offset);
        let mid_y = |r: &LocalRect| r.origin.y + r.size.height / 2.0;
        let (own, other): (Vec<_>, Vec<_>) = inks
            .into_iter()
            .partition(|(cluster, _, _)| cluster.start >= from && cluster.end <= to);
        fragments
            .into_iter()
            .filter_map(|frag| {
                let (top, bottom) = (frag.origin.y, frag.origin.y + frag.size.height);
                let on_line = |r: &LocalRect| (top..bottom).contains(&mid_y(r));
                let ink: Vec<&LocalRect> = own
                    .iter()
                    .map(|(_, _, r)| r)
                    .filter(|r| on_line(r))
                    .collect();
                let left = ink.iter().map(|r| r.origin.x).fold(f32::INFINITY, f32::min);
                let right = ink
                    .iter()
                    .map(|r| r.origin.x + r.size.width)
                    .fold(f32::NEG_INFINITY, f32::max);
                if !(left.is_finite() && right.is_finite()) {
                    return None;
                }
                // Down, the line box — grown over any of the box's own ink
                // that leaves it (a descender below a tight line box).
                let top = ink.iter().map(|r| r.origin.y).fold(top, f32::min);
                let bottom = ink
                    .iter()
                    .map(|r| r.origin.y + r.size.height)
                    .fold(bottom, f32::max);
                let reach = offset + width + CLEARANCE;
                let (mut gap_l, mut gap_r, mut gap_t, mut gap_b) =
                    (f32::INFINITY, f32::INFINITY, f32::INFINITY, f32::INFINITY);
                for (_, _, r) in &other {
                    let (l, rr, t, b) = (
                        r.origin.x,
                        r.origin.x + r.size.width,
                        r.origin.y,
                        r.origin.y + r.size.height,
                    );
                    if on_line(r) {
                        if rr <= (left + right) / 2.0 {
                            gap_l = gap_l.min(left - rr);
                        } else {
                            gap_r = gap_r.min(l - right);
                        }
                    } else if rr > left - reach && l < right + reach {
                        if mid_y(r) < top {
                            gap_t = gap_t.min(top - b);
                        } else {
                            gap_b = gap_b.min(t - bottom);
                        }
                    }
                }
                // Whitespace does not guarantee enough visual clearance:
                // Arabic overhangs can reach into a nominal space. Bound both
                // sides by the nearest actual glyph ink, in visual coordinates.
                let dl = stand_off(gap_l);
                let dr = stand_off(gap_r);
                let (dt, db) = (stand_off(gap_t), stand_off(gap_b));
                // An OUTSIDE ring's inner edge lies `offset` past its box, so
                // the box edge is the wanted inner edge pulled back by `offset`.
                let (x0, x1) = (left - dl + offset, right + dr - offset);
                let (y0, y1) = (top - dt + offset, bottom + db - offset);
                let (x0, x1) = if x1 < x0 {
                    ((x0 + x1) / 2.0, (x0 + x1) / 2.0)
                } else {
                    (x0, x1)
                };
                let (y0, y1) = if y1 < y0 {
                    ((y0 + y1) / 2.0, (y0 + y1) / 2.0)
                } else {
                    (y0, y1)
                };
                let rounded = [dl, dr, dt, db].iter().all(|&d| d >= offset);
                Some((Rect::new(x0, y0, x1 - x0, y1 - y0), rounded))
            })
            .collect()
    }
}

impl Widget for Text {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let bounds_input = self.geometry_bounds.clone();
        let (content, slots, semantic_face) = (
            self.content.clone(),
            self.slots.clone(),
            self.semantic_face.clone(),
        );
        let declared_kind = self.declared_text_kind();
        let (max_lines, overflow_wrap, truncation, spans, typography_override, trim) = (
            self.max_lines,
            self.overflow_wrap,
            self.truncation,
            self.spans.clone(),
            self.has_typography_override(),
            self.text_box_trim,
        );
        let cache = Rc::clone(&self.cached_paragraph);
        #[cfg(any(test, feature = "__test-support"))]
        let paragraph_builds = self.paragraph_builds.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_ink, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let theme = bounds_input.style()?;
                            let app = bounds_input.app_theme()?;
                            let text_kind = declared_kind.unwrap_or(theme.text_kind);
                            let scaled = resolve_style_slots(
                                &text_role_parent(&semantic_face, &theme, text_kind),
                                &slots,
                                &StyleSlots::default(),
                                AccessibilityPreferences::signal().get(),
                                PseudoStates::default(),
                            );
                            let inputs = ParagraphInputs {
                                text_kind,
                                max_lines,
                                overflow_wrap,
                                truncation,
                                spans: &spans,
                                typography_override,
                                cached_paragraph: &cache,
                                #[cfg(any(test, feature = "__test-support"))]
                                paragraph_builds: &paragraph_builds,
                            };
                            Some(prepare_text_ink(
                                &inputs,
                                &content.get(),
                                &scaled,
                                &app,
                                bounds.size.width,
                                trim,
                                bounds_input.direction()?,
                            ))
                        },
                    )
                }),
            ),
        )
    }

    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        if ctx.detached_frame().is_some() {
            if self.prepared_ink.is_reactive() {
                let _ = self.prepared_ink.get();
            } else {
                self.prepared_ink.set_detached(self.prepare_paint_geometry(
                    ctx.theme,
                    ctx.app_theme,
                    bounds,
                    ctx.direction,
                ));
            }
        } else {
            let _ = self.prepared_ink.get();
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// **Declared out-of-bounds ink outset, PER EDGE** (the
    /// damage-quantization wave's FINDING 3). `Text` paints outside its
    /// committed bounds in two ways, and per the [`Widget::paint_overflow`]
    /// contract both must be declared or a content change under engaged
    /// partial repaint FOSSILIZES the old ink (the change damage is
    /// `bounds + overflow`; ink beyond it can neither be erased nor
    /// repainted — `redx_text_ink_overhang_fossil_partial_vs_full.rs`):
    ///
    /// 1. **Sub-pixel glyph spill — HORIZONTAL.** A glyph's ink box is not
    ///    its ADVANCE box: a negative-LSB glyph starts left of its pen
    ///    position and an italic/overhanging glyph ends right of it, and the
    ///    anti-aliased edge fragment lands up to a device pixel past the
    ///    line box (the wild finding: a leading `/`'s AA one column left of
    ///    an INTEGER left edge, where the device snap cannot help). The
    ///    constant `1.0` on `left`/`right` covers this class. Vertically the
    ///    paragraph's height is the R15 line box (1.2 em), which can be
    ///    shorter than the face's ascent +
    ///    descent, so a tall accent or deep descender may ink a fraction of a
    ///    px outside it; that exact overhang (from the paragraph's outline
    ///    ink) is declared, and ink inside the box declares nothing.
    /// 2. **Optical text-box trim — VERTICAL.** A `.text_box_trim()` label's
    ///    box is the cap→baseline band, so descender ink hangs BELOW the box
    ///    (and an accented cap's diacritic can poke ABOVE it) by the trim
    ///    insets — declared on `bottom`/`top` RESPECTIVELY, not as one max.
    ///    The insets are read off the CACHED paragraph Arc (free — no
    ///    reshape; `Paragraph::text_box_trim_insets` is `&self`). Before the
    ///    first paint the cache is empty and the trim term is `0.0` —
    ///    correct, because the first frame is a full repaint.
    ///
    /// # Why the vertical edges are NOT `1.0`
    ///
    /// The outset is what partial repaint re-clears, and
    /// `paint_subtree`'s `skip_self` repaints every CLEAN widget the band
    /// touches. Labels stack GAPLESSLY — a `column()` with no spacing, a list
    /// row, a form field under its caption — so a blanket `1.0` on
    /// `top`/`bottom` put the neighbour's first device row inside the damage
    /// of every text change and repainted it on every frame, defeating
    /// partial repaint for the most common layout there is (a click that
    /// changes ONLY a count label repainted the untouched Button below it). Declaring the edges
    /// independently keeps BOTH the fossil fix and the skip.
    fn paint_overflow(&self) -> Insets {
        // Vertical: the optical trim the label hangs ink into (a trimmed
        // label's box is the cap band), PLUS any ink beyond the paragraph's
        // own box. R15's 1.2 em line box can be shorter than the face's
        // ascent + descent (Noto Sans: 1.36 em), so a tall accent or a deep
        // descender can ink outside it, trimmed or not; ink that stays inside
        // declares nothing, so a neighbour stays skippable.
        // Both terms are read off the cached paragraph; before the first paint
        // the cache is empty and both are `0.0` (the first frame is full).
        let (trim_top, trim_bottom) = self
            .cached_paragraph
            .borrow()
            .as_ref()
            .map(|c| {
                let (trim_top, trim_bottom) = if self.text_box_trim {
                    let (top, bottom) = c.paragraph.text_box_trim_insets();
                    (top.max(0.0), bottom.max(0.0))
                } else {
                    (0.0, 0.0)
                };
                // The larger of the current paragraph's ink overhang and the
                // one last PAINTED: a content change's damage is computed after
                // the change, so the old text's descender must still be covered.
                let (now_top, now_bottom) = ink_overhang(c.paragraph.as_ref());
                let (was_top, was_bottom) = self.painted_ink_overhang.get();
                (
                    trim_top + now_top.max(was_top),
                    trim_bottom + now_bottom.max(was_bottom),
                )
            })
            .unwrap_or((0.0, 0.0));
        let ink = Insets {
            top: trim_top,
            right: GLYPH_INK_SPILL_OUTSET,
            bottom: trim_bottom,
            left: GLYPH_INK_SPILL_OUTSET,
        };
        // Launch lane C: a link run's focus ring (zero without link runs).
        openapp_widget::union_overflow(ink, self.link_ring_reach.get())
    }

    // Selectable text participates in the same focus/keyboard selection rung;
    // ordinary labels retain their non-focusable behavior.
    fn is_focusable(&self) -> bool {
        // An EMPTY selectable text has nothing to select and publishes no
        // accessibility node (`accessibility` below), so it is no Tab stop:
        // a stop assistive technology cannot name would be a silent one.
        (self.selectable && !self.content.peek().trim().is_empty()) || self.links.is_some()
    }

    /// Tab walks a Text's link runs before it leaves them.
    fn wants_tab(&self) -> bool {
        self.links.is_some()
    }

    /// The pointing hand over a link run.
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_platform::CursorIcon> {
        self.link_at(local_pos)
            .map(|_| openapp_platform::CursorIcon::Pointer)
    }

    /// One `Link` node per link run, named by the run, framed
    /// on the run's first line fragment (where a press lands), in reading
    /// order; the focused run is the item focus while the Text has focus.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let links = self.links.as_ref()?;
        self.accessibility()?;
        let content = self.content.peek();
        let items = links
            .runs
            .iter()
            .enumerate()
            .map(|(index, run)| {
                openapp_a11y::AxItem::new(
                    index as u64,
                    index,
                    openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Link)
                        .with_name(content.get(run.model.clone()).map(str::to_owned)),
                )
                .with_rect(
                    self.link_rects(index)
                        .first()
                        .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]),
                )
            })
            .collect();
        Some(
            openapp_a11y::AxItemCollection::new(links.runs.len(), items)
                .with_focus(links.cursor.peek().focused.map(|i| i as u64)),
        )
    }

    /// The runtime hold retires an in-flight selection drag (cancel,
    /// focus loss, a positionless release, …) without extending it.
    fn cancel_pointer_gesture(&self) {
        self.gesture.stop_drag();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // p64-15: a non-selectable Text is read-only — no event handling
        // (the historical behavior; Button/TextField are the interactive
        // widgets). When `selectable`, the Text self-manages a
        // drag-selection + Cmd+C copy entirely in this `handle` body
        // reading interior-mutable `RefCell`/`Cell` state — NO reactive
        // node (REACTIVE-SWAP P0 doctrine).
        if let Some(result) = self.handle_links(ctx, event) {
            return result;
        }
        if !self.selectable {
            return EventResult::Ignored;
        }
        match event {
            // Press: anchor the selection at the byte under the pointer and
            // begin a drag against the prepared paragraph and ink origin.
            // Unprepared nodes return `None` and leave selection untouched.
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
                ..
            } => {
                if let (Some(sig), Some(byte)) =
                    (self.selection.as_ref(), self.byte_at_pointer(*pos))
                {
                    // C8 — multi-click granularity (mirrors the editable
                    // widgets): a double-click selects the word segment, a
                    // triple the logical line; the drag that follows extends
                    // by that unit. `Text` is always multi-line content
                    // (`single_line: false`).
                    let gran = crate::editor::selection::granularity_for_click_count(*click_count);
                    let range = match gran {
                        crate::editor::selection::SelectGranularity::Char => byte..byte,
                        crate::editor::selection::SelectGranularity::Word => {
                            crate::editor::selection::word_range_at(&self.painted_text(), byte)
                        }
                        crate::editor::selection::SelectGranularity::Line => {
                            crate::editor::selection::line_range_at(
                                &self.painted_text(),
                                byte,
                                false,
                            )
                        }
                    };
                    // bug #14: `.set()` (not a RefCell write) so the press also
                    // dirties the widget for repaint.
                    let pair = if modifiers.shift
                        && gran == crate::editor::selection::SelectGranularity::Char
                    {
                        (self.display_ends().map_or(byte, |(anchor, _)| anchor), byte)
                    } else {
                        (range.start, range.end)
                    };
                    self.publish_ends(sig, pair);
                    self.gesture.arm(*pos);
                    self.gesture.set_granularity(gran);
                    self.gesture.remember_origin((range.start, range.end));
                    self.gesture.start_drag(ctx);
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            // Drag: while the button is held, extend the focus end of the
            // selection to the byte under the moving pointer. The anchor is
            // preserved.
            UiEvent::MouseMove { pos, .. } if self.gesture.is_dragging() => {
                self.extend_pointer_selection(*pos);
                EventResult::Handled
            }
            // Release: finalize the drag, leaving the `(anchor, focus)`
            // selection in place for the highlight paint + a later copy.
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } if self.gesture.is_dragging() => {
                self.extend_pointer_selection(*pos);
                self.gesture.stop_drag();
                EventResult::Handled
            }
            UiEvent::KeyDown {
                key: Key::Home | Key::End,
                modifiers,
                ..
            } => {
                let Some(selection) = self.selection.as_ref() else {
                    return EventResult::Ignored;
                };
                let (anchor, active) = self.display_ends().unwrap_or((0, 0));
                let display = self.painted_text();
                let line = crate::editor::selection::line_range_at(&display, active, false);
                let at = if matches!(event, UiEvent::KeyDown { key: Key::Home, .. }) {
                    line.start
                } else {
                    line.end
                        - usize::from(
                            line.end > line.start
                                && display.as_bytes().get(line.end - 1) == Some(&b'\n'),
                        )
                };
                self.publish_ends(selection, (if modifiers.shift { anchor } else { at }, at));
                EventResult::Handled
            }
            // Cmd+C (accelerator-Copy): copy the SELECTED substring to the
            // system clipboard. Mirrors the `TextField` copy path
            // (`text_field.rs:2023` `do_copy`, `:1795` accel gate). When the
            // selection is empty / `None`, copy is a no-op (`Ignored`) —
            // "nothing selected".
            UiEvent::KeyDown { key, modifiers, .. }
                if openapp_platform::EditCommand::from_key(
                    key,
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) == Some(openapp_platform::EditCommand::Copy) =>
            {
                if let Some((anchor, focus)) = self.display_ends() {
                    // Read the selected substring into an OWNED String and
                    // drop the `content`/`selection` borrows before the leaf
                    // platform call (no widget re-entry).
                    //
                    // tt-2: the gesture's ends are DISPLAY bytes (they index
                    // the painted paragraph), but a copy yields MODEL text —
                    // CSS text-transform does not change copied content, and
                    // the editors copy the model too. Both ends map back
                    // through the display map (snap-toward-zero inside a
                    // folded cluster, so never a mid-char model slice).
                    let content = self.content.peek();
                    let map = self.display_map();
                    let to_model = |display_byte| map.to_model(display_byte);
                    let (lo, hi) = (anchor.min(focus), anchor.max(focus));
                    let selected = content.get(to_model(lo)..to_model(hi)).map(str::to_owned);
                    if let Some(selected) = selected {
                        if !selected.is_empty() {
                            let _ = Clipboard::set_text(&selected);
                            return EventResult::Handled;
                        }
                    }
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "Text"
    }

    /// AccessKit accessibility-node override.
    ///
    /// Publishes BY DEFAULT (name-from-content): a `Paragraph` node (a
    /// `Label` for a selectable Text) whose name and value are the current
    /// content. Returns `None` only for whitespace-only content with no
    /// declared role or label. Reading
    /// `self.content.peek()` does NOT register a signal subscription
    /// (peek is non-subscribing); the per-frame accessibility-dirty
    /// propagation runs through the framework's existing layout/paint
    /// signal-write paths which already subscribe
    /// the content signal when the paint pass renders the text.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // `MaybeSignal::get` reads the current value; in the
        // `Runtime::publish_ax` step-10 call site no
        // `SignalRuntime::push_widget_tracking` guard is active (paint
        // pass already popped its guard), so this read is non-
        // subscribing. The signal-write→accessibility_dirty
        // propagation runs through the framework's existing
        // layout/paint dirty path (Phase 1 + Phase 3.7) which
        // subscribes the content signal when the paint pass renders
        // the text.
        let content = self.content.get();
        // GAPS G14 — NAME-FROM-CONTENT default (mirrors the Button/Chip flip):
        // static text names + publishes itself with ZERO a11y calls, exactly
        // like the web exposes every text node to a screen reader. Publish when
        // a role OR an explicit name was set, OR the text has visible content;
        // truly-empty text with no builder has nothing to name → `None` (and
        // `Paragraph` is STRUCTURAL, so an unnamed one is never `a11y_audit`
        // flagged). The default role is `AxRole::Paragraph` (Text's natural
        // read-only-text role) when no explicit role was supplied.
        // WHITESPACE-ONLY counts as empty (P64-COV separator hygiene): a
        // "   " row announcing literal spaces is AT noise — same convention
        // as the web, which does not expose whitespace-only text nodes.
        if self.live_region.is_none() && !self.ax.opted_in() && content.trim().is_empty() {
            return None;
        }
        // U6-7: a selectable Text is a `Label` — the static-text role whose
        // runs (`accessibility_text`) assistive tech reads as text ranges, so
        // it can see and set the selection. `Paragraph` carries no ranges.
        let role = if self.selectable {
            openapp_a11y::AxRole::Label
        } else {
            openapp_a11y::AxRole::Paragraph
        };
        // The explicit `.accessibility_label(..)` override wins; else the name
        // is the current text content (ARIA name-from-content). `value` always
        // carries the content (unchanged from pre-G14).
        let name = Some(content.clone());
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(name)
                .with_value(Some(content))
                .with_state(openapp_widget::AxState::default().with_live_region(self.live_region)),
        )
    }

    /// **A selectable Text's AX text surface**, through the editors'
    /// shared assembler (`crate::text_ax::line_text_content_geom`): its
    /// MODEL text carved into direction runs (by painted row when the display
    /// is the model), the per-character geometry off the prepared paragraph,
    /// and the live selection as `(anchor, focus)` run positions — so assistive
    /// tech reads, and can set, what the user selected. A non-selectable Text
    /// stays a plain `Paragraph` name/value (no runs).
    fn accessibility_text(&self) -> Option<openapp_widget::AxTextContent> {
        if !self.selectable {
            return None;
        }
        let content = self.content.peek();
        let text: &str = &content;
        let map = self.display_map();
        let (anchor, focus) = self
            .display_ends()
            .map_or((0, 0), |(a, f)| (map.to_model(a), map.to_model(f)));
        // Geometry only where the painted paragraph shows exactly the model
        // (a text transform changes the bytes: runs degrade to geometry-less).
        let prepared = self
            .prepared_ink
            .get()
            .filter(|p| map.is_identity() && p.paragraph.text_byte_len() == text.len());
        let para = prepared.as_ref().map(|p| p.paragraph.as_ref());
        let rtl_base = crate::text_ax::ax_base_rtl(text, para);
        let spans = match para {
            Some(p) => crate::text_ax::ax_run_spans_rows(
                text,
                |_| rtl_base,
                &crate::text_ax::row_starts(p, text),
            ),
            None => crate::text_ax::ax_run_spans(text, rtl_base),
        };
        let content = crate::text_ax::line_text_content_geom(
            text,
            anchor,
            (focus, openapp_text::Affinity::Downstream),
            &spans,
            |span, _run_text, boundaries| match &prepared {
                Some(p) => crate::text_ax::run_geometry(
                    &p.paragraph,
                    span.range,
                    boundaries,
                    span.rtl,
                    p.origin.x,
                    p.origin.y,
                    None,
                ),
                None => crate::text_ax::RunGeometry::NONE,
            },
        );
        *self.ax_published_spans.borrow_mut() = spans;
        Some(content)
    }

    /// The AT can set a selectable Text's selection. The gate is a
    /// cheap predicate: building this table never runs the
    /// producer above.
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        // Launch lane C: a link run's node presses (activates) and focuses it.
        if let openapp_widget::AxActionTarget::Item(key) = target {
            let index = usize::try_from(key).unwrap_or(usize::MAX);
            if self
                .links
                .as_ref()
                .is_none_or(|links| index >= links.runs.len())
            {
                return openapp_widget::AxActionTable::default();
            }
            return openapp_widget::AxActionTable::default()
                .click(move |_| self.activate_link(index))
                .focus(move |ctx| {
                    self.move_link_cursor(|c| c.focused = Some(index));
                    if let Some(id) = ctx.widget_id() {
                        ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
                    }
                });
        }
        if target != openapp_widget::AxActionTarget::Node || self.selection.is_none() {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default()
            .text_selection(|anchor, focus, _ctx| self.apply_ax_selection(anchor, focus))
    }

    /// Expose the live find capability; the arena owns its index and lifetime.
    fn as_findable(&self) -> Option<&dyn openapp_widget::Findable> {
        Some(self)
    }

    /// **The connected-tree text-reflow hook.**
    ///
    /// A `Text` is a content-sized leaf: its reserved HEIGHT depends on the
    /// width Taffy proposes during the connected one-solve-per-root pass
    /// (narrow → more wrapped lines → taller). So it returns
    /// `Some(closure)` — the SAME memo-routed width→`Size` shaping the
    /// single-leaf `Renderable::layout` path uses
    /// (`Self::memo_routed_measure`) — which the reconciler
    /// attaches to this widget's `Auto × Auto` shadow leaf and the ONE
    /// `compute_layout_with_measure` invokes at the resolved width. The
    /// style is resolved from the threaded `theme` exactly as
    /// `Renderable::layout` resolves it from `ctx.theme`
    /// (`Self::layout_text_style`), so the shadow leaf measures at the
    /// SAME shaping style the live driver shaped at. No `taffy::*` /
    /// `skia_safe::*` crosses the closure signature (Q38); the input is a
    /// plain width with no baseline channel.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        // CASCADE-TEXTSCALE (bug #3): the connected-tree shadow leaf must
        // reserve space at the SAME accessibility-scaled font size as both the
        // single-leaf `Renderable::layout` path and the paint path, or a
        // `text_scale = 1.5` user would get a 1.0×-metric box around 1.5× ink.
        let scaled = self.resolved_for_layout(theme);
        // Attributed path: the shadow leaf reserves the wrapped styled box via
        // the SAME direct-shaping closure `Renderable::layout` uses (no memo;
        // no trim). A miss/hit distinction is irrelevant — styled shaping is
        // not memoized in v1.
        // tt-2: the DISPLAY text, exactly as `Renderable::layout` measures it.
        let transform = self.resolved_transform(&scaled);
        if let Some(runs) = self.spans.as_deref() {
            let base = self.build_text_style(
                self.measure_color(),
                self.measure_decoration(&scaled),
                &scaled,
            );
            let fold = crate::field_paragraph_cache::editor_fold(false, transform);
            return Some(self.styled_measure(&scaled, &display_runs(runs, fold), base));
        }
        let content = transform.apply(&self.content.get()).into_owned();
        let style = self.layout_text_style(&scaled);
        // Mirror `Renderable::layout`: the connected-tree shadow leaf must
        // reserve the SAME optically-trimmed box, or the committed bounds
        // would be taller than the single-leaf path's.
        let trim = self.compute_trim_insets(&scaled, &content, &style);
        let inner = self.memo_routed_measure(&scaled, content, style);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let shaped = inner(openapp_widget::MeasureInput::new(input.width, None));
            let size = apply_trim(shaped.size, trim);
            openapp_widget::Measured::new(Size {
                width: size.width,
                height: size.height,
            })
            .with_first_baseline(shaped.first_baseline.map(|baseline| baseline - trim.0))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_widget::Styled as _;

    #[test]
    fn text_constructs_from_static_str() {
        let _w = Text::new("hello");
    }

    #[test]
    fn text_function_constructs() {
        let _w = text("hi");
    }

    #[test]
    fn text_align_default_is_start() {
        // Smoke test that the re-export resolves and the variant exists.
        let _ = TextAlign::Start;
        let _ = TextAlign::Center;
        let _ = TextAlign::End;
    }

    /// Builder chain
    /// `text("X").font_weight(...).font_style(...).font_family(...)`
    /// constructs without panic and stores `Some(...)` in each
    /// override field.
    #[test]
    fn p1_8_1_builder_chain_does_not_panic_and_stores_overrides() {
        let w = text("X")
            .font_weight(FontWeight::Bold)
            .font_style(FontStyle::Italic)
            .font_family("Helvetica");
        // phase6.6 D1: `font_weight` is now `Option<MaybeSignal<FontWeight>>`
        // (not `PartialEq`), so assert on the RESOLVED value via `.get()`.
        assert_eq!(
            w.slots
                .base
                .as_ref()
                .and_then(|b| b.font_weight.as_ref())
                .map(|s| s.get()),
            Some(FontWeight::Bold)
        );
        // phase7.1: `font_style` / `font_family` are now
        // `Option<MaybeSignal<T>>` (not `PartialEq`), so assert on the
        // RESOLVED value via `.get()`, parity with `font_weight` above.
        assert_eq!(
            w.slots
                .base
                .as_ref()
                .and_then(|b| b.font_style.as_ref())
                .map(|s| s.get()),
            Some(FontStyle::Italic)
        );
        assert_eq!(
            w.slots
                .base
                .as_ref()
                .and_then(|b| b.font_family.as_ref())
                .map(|s| s.get())
                .as_deref(),
            Some("Helvetica")
        );
        // None-by-default invariant for the unset fast path:
        let plain = text("Y");
        assert!(plain.slots.base.is_none(), "nothing declared");
        assert!(!plain.has_typography_override());
        assert!(w.has_typography_override());
    }

    /// **Paragraph cache hit** — POSITIVE-PATH
    /// coverage of the widget-side paragraph cache HIT path
    /// (`Text::with_cached_paragraph`, text.rs:432). This is the
    /// `RefCell<Option<CachedParagraph>>` cache that backs *both*
    /// `Renderable::layout` (intrinsic_size) and `Renderable::paint`
    /// (`with_cached_paragraph` at text.rs:568) — distinct from the
    /// painter-side LRU (`PaintCache`, exercised by
    /// `paint_cache_hit_ratio`). No existing test asserts that two
    /// successive `with_cached_paragraph` calls with an *unchanged*
    /// rendering-input tuple `(content, font_size, color, font_weight,
    /// font_style, font_family)` reuse the same `Arc<dyn Paragraph>`
    /// allocation rather than rebuilding.
    ///
    /// CORRECTNESS OBSERVABLE (band-aid-immune): the two returned
    /// `Arc`s are `Arc::ptr_eq` — pointer-identical, the *same*
    /// allocation. A rebuild on the second call would mint a fresh
    /// `Arc::new(...)` (text.rs:466) and `ptr_eq` would be `false`.
    /// This is not vacuous: it fails iff the `needs_rebuild=false`
    /// branch (text.rs:444-454) ever fails to short-circuit for
    /// identical inputs.
    ///
    /// GREEN if the cache hit works (expected — correct behavior).
    /// RED would be a NEW defect in the cache short-circuit.
    #[test]
    fn p4_13_cov_with_cached_paragraph_hit_returns_same_arc() {
        let theme = ComputedStyle::root_default();
        // Construct a Text with an explicit, fully-pinned rendering
        // input so the second call's fingerprint is byte-identical to
        // the first (content + font_size + color all set; no signal
        // content so `with_cached_paragraph(content, ...)` is fed the
        // same `&str` both times).
        let widget = Text::new("cache hit witness")
            .font_size(18.0)
            .color(Color::rgba(10, 20, 30, 255));
        let content = "cache hit witness";

        // First call: MISS — slot starts `None`, so `needs_rebuild` is
        // true and a fresh `Arc<dyn Paragraph>` is minted + stored.
        // P4.13: a fixed finite paint width pins the new width fingerprint
        // field so the second call's fingerprint is byte-identical.
        let first = widget.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        // Second call with the SAME inputs: must be a HIT — the
        // fingerprint matches the stored `CachedParagraph`, so the
        // `needs_rebuild=false` branch reuses the stored Arc.
        let second = widget.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );

        assert!(
            Arc::ptr_eq(&first, &second),
            "widget-side paragraph cache HIT must return the SAME Arc \
             allocation on a second call with unchanged \
             (content, font_size, color, weight, style, family); \
             got distinct allocations — the needs_rebuild short-circuit \
             at text.rs:444-454 did not fire (cache rebuilt on a hit)"
        );

        // Strengthen the witness against a vacuous/aliasing read: a
        // changed input MUST rebuild (ptr changes), proving the
        // `ptr_eq` above is a genuine consequence of the unchanged-input
        // hit and not an artifact of the method always returning a
        // single shared allocation.
        let third = widget.with_cached_paragraph(
            "DIFFERENT content",
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            !Arc::ptr_eq(&second, &third),
            "a CHANGED content input must rebuild a fresh Arc \
             (needs_rebuild=true via the `c.text != content` arm); \
             a still-equal ptr would mean the cache is not keyed on \
             content and the hit assertion above is vacuous"
        );
    }

    // ===================================================================
    // [P4.13 cov text-cache-fingerprint-rebuild] text/unit — POSITIVE-PATH
    // CORRECTNESS probe for the widget-side paragraph-cache fingerprint
    // MISS path, ONE assertion per *non-content* key field.
    //
    // DEDUP: the HIT path and the `content` rebuild arm are already
    // covered by `p4_13_cov_with_cached_paragraph_hit_returns_same_arc`
    // (above). This probe fills the remaining gap: it proves each of the
    // FIVE non-content fingerprint fields — font_size, color, font_weight,
    // font_style, font_family — *individually* participates in the
    // `needs_rebuild` decision (text.rs:446-450). If any one of those
    // comparisons were dropped, a mutated Text would silently serve a
    // STALE Arc and no other test would catch it.
    //
    // CORRECTNESS we prove (band-aid-immune, not vacuous):
    //   * CONTROL — re-calling with the *identical* fingerprint returns
    //     the SAME Arc (`ptr_eq == true`): a genuine cache HIT. This is
    //     what makes each per-field MISS assertion non-trivial — the
    //     helper does NOT rebuild unconditionally.
    //   * For EACH of the five fields, priming the cache then changing
    //     exactly that one field on the SAME `Text` and re-calling returns
    //     a DIFFERENT Arc (`ptr_eq == false`): the rebuild fired, i.e.
    //     that field is part of the key.
    //
    // Mutations are on the SAME `Text` value (private fields, in-crate),
    // so `Arc::ptr_eq` is a real same-allocation identity check, not a
    // cross-instance compare that would be vacuously non-eq.
    //
    // EXPECTED (correct behavior): control HIT is `ptr_eq`; every
    // single-field change is NOT `ptr_eq`. GREEN if the cache key is
    // correct; a RED is a NEW defect (a fingerprint field that does not
    // actually participate in the rebuild decision).
    // ===================================================================

    /// Prime the cache, mutate exactly one field via `f`, re-call, and
    /// report whether the helper minted a FRESH Arc (rebuild fired).
    /// Returns `true` == rebuild (different allocation).
    fn rebuilt_after(f: impl FnOnce(&mut Text)) -> bool {
        let theme = ComputedStyle::root_default();
        // Start fully-overridden so single-field tweaks to
        // weight/style/family stay on the typography-override builder
        // path and remain observable in the fingerprint.
        let mut w = Text::new("fingerprint witness")
            .font_size(16.0)
            .color(Color::rgb(10, 20, 30))
            .font_weight(FontWeight::Regular)
            .font_style(FontStyle::Normal)
            .font_family("system-ui");
        let content = "fingerprint witness";
        // Shape through the SAME resolved style the paint path hands the
        // helper (`prepare_paint_geometry`): the declaration over the cascade,
        // and the ink that style resolves to under the painting theme.
        let app = Theme::light();
        let before = w.resolved(&theme);
        let first = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &before,
            before.ink(&app),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        f(&mut w);
        let after = w.resolved(&theme);
        let second = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &after,
            after.ink(&app),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        !Arc::ptr_eq(&first, &second)
    }

    #[test]
    fn p4_13_cov_cache_control_no_change_is_hit() {
        // CONTROL guarding the five MISS tests below from being
        // trivially-always-false: with NO field change the helper must
        // return the SAME Arc (a real cache HIT, not an unconditional
        // rebuild).
        assert!(
            !rebuilt_after(|_w| { /* no change */ }),
            "identical fingerprint must be a cache HIT (same Arc); a fresh \
             Arc means the cache rebuilds unconditionally and the per-field \
             MISS assertions would be vacuous"
        );
    }

    #[test]
    fn p4_13_cov_cache_rebuilds_on_font_size_change() {
        assert!(
            // phase6.6 D1: `font_size` is now `Option<MaybeSignal<f32>>`.
            rebuilt_after(
                |w| w.slots.base.get_or_insert_with(Default::default).font_size =
                    Some(MaybeSignal::value(openapp_style::FontSize::Px(24.0)))
            ),
            "changing font_size must rebuild the cached paragraph \
             (font_size dropped from the needs_rebuild key)"
        );
    }

    #[test]
    fn p4_13_cov_cache_rebuilds_on_color_change() {
        assert!(
            // phase6.6 D1 / card `role-valued-colors`: `color` is now
            // `Option<MaybeSignal<ThemeColor>>`.
            rebuilt_after(
                |w| w.slots.base.get_or_insert_with(Default::default).color =
                    Some(MaybeSignal::value(Color::rgb(200, 100, 50).into()))
            ),
            "changing color must rebuild the cached paragraph \
             (color dropped from the needs_rebuild key)"
        );
    }

    #[test]
    fn p4_13_cov_cache_rebuilds_on_font_weight_change() {
        assert!(
            // phase6.6 D1: `font_weight` is now `Option<MaybeSignal<FontWeight>>`.
            rebuilt_after(|w| w
                .slots
                .base
                .get_or_insert_with(Default::default)
                .font_weight = Some(MaybeSignal::value(FontWeight::Bold))),
            "changing font_weight must rebuild the cached paragraph \
             (font_weight dropped from the needs_rebuild key)"
        );
    }

    #[test]
    fn p4_13_cov_cache_rebuilds_on_font_style_change() {
        assert!(
            // phase7.1: `font_style` is now `Option<MaybeSignal<FontStyle>>`.
            rebuilt_after(
                |w| w.slots.base.get_or_insert_with(Default::default).font_style =
                    Some(MaybeSignal::value(FontStyle::Italic))
            ),
            "changing font_style must rebuild the cached paragraph \
             (font_style dropped from the needs_rebuild key)"
        );
    }

    #[test]
    fn p4_13_cov_cache_rebuilds_on_font_family_change() {
        assert!(
            // phase7.1: `font_family` is now `Option<MaybeSignal<String>>`.
            rebuilt_after(|w| w
                .slots
                .base
                .get_or_insert_with(Default::default)
                .font_family =
                Some(MaybeSignal::value(String::from("Helvetica")))),
            "changing font_family must rebuild the cached paragraph \
             (font_family dropped from the needs_rebuild key)"
        );
    }

    // ===================================================================
    // Attributed spans (`TextRun` / `text_spans` / `Text::spans`) — the
    // display styled-paragraph surface. Behavioral witnesses that the runs
    // reach Skia, wrap as one paragraph, and — the load-bearing correctness
    // property — do NOT false-hit the paint cache when a different run
    // partition covers the SAME concatenated plaintext.
    // ===================================================================

    /// The `TextRun` builder maps each setter onto the corresponding
    /// `ResolvedRunStyle` shaping field (a pure, no-Skia unit). If a setter
    /// were mis-wired, the styled shape would silently ignore that attribute.
    #[test]
    fn text_run_builder_sets_resolved_style_fields() {
        let r = text_run("code")
            .bold()
            .italic()
            .underline()
            .strikethrough()
            .color(Color::rgb(1, 2, 3))
            .background(Color::rgb(4, 5, 6))
            .font_family("SF Mono")
            .font_size(11.5)
            .link("https://example.test");
        assert_eq!(r.as_str(), "code");
        assert!(r.style.bold && r.style.italic && r.style.underline && r.style.strikethrough);
        let theme = Theme::light();
        let inks = r.resolved_inks(&theme);
        assert_eq!(inks.color, Some(Color::rgb(1, 2, 3)));
        assert_eq!(inks.background, Some(Color::rgb(4, 5, 6)));
        assert_eq!(r.style.family.as_deref(), Some("SF Mono"));
        assert_eq!(r.style.size, Some(11.5));
        assert_eq!(r.style.link.as_deref(), Some("https://example.test"));
        // A bare `run` inherits everything (all-`None`/`false`).
        let plain = text_run("x");
        assert_eq!(plain.style, ResolvedRunStyle::default());
    }

    /// `text_spans` concatenates the run texts into `content` — the SSOT for
    /// a11y name-from-content, selection byte offsets and hit-testing. A styled
    /// Text must still expose its plaintext to the accessibility tree.
    #[test]
    fn text_spans_concatenates_plaintext_into_content() {
        let w = text_spans([
            text_run("Regular text with "),
            text_run("bold").bold(),
            text_run(" and "),
            text_run("code").font_family("SF Mono"),
        ]);
        assert_eq!(w.content.peek(), "Regular text with bold and code");
        // The a11y node names itself from that concatenated content.
        let node = Widget::accessibility(&w).expect("styled Text with content publishes a node");
        assert_eq!(
            node.name.as_deref(),
            Some("Regular text with bold and code")
        );
    }

    /// A per-run `font_size` override reaches Skia: the SAME text shaped at a
    /// larger run size lays out TALLER. This is the proof the attributed path
    /// actually folds run style into the shape (not just strips it like the
    /// single-style path would). Non-vacuous — identical text, only the run
    /// size differs.
    #[test]
    fn styled_run_font_size_reaches_skia() {
        let theme = ComputedStyle::root_default();
        let content = "LayoutStyle";
        let small = Text::spans([text_run(content).font_size(10.0)]);
        let large = Text::spans([text_run(content).font_size(40.0)]);
        let ps = small.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            1000.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        let pl = large.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            1000.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            pl.intrinsic_size().height > ps.intrinsic_size().height,
            "a run at font_size(40) must shape TALLER than the same text at \
             font_size(10) — the per-run style is not reaching the styled \
             shaper (got small={:?}, large={:?})",
            ps.intrinsic_size(),
            pl.intrinsic_size()
        );
    }

    /// A styled paragraph WRAPS at a narrow width — the capability the gap was
    /// about (`Row`-of-`Text` cannot wrap; `Text` cannot style spans). Shaping
    /// the same runs into a narrow box lays out TALLER (more lines) than into a
    /// wide one.
    #[test]
    fn styled_paragraph_wraps_at_narrow_width() {
        let theme = ComputedStyle::root_default();
        let content = "The quick brown fox jumps over the lazy dog repeatedly";
        let w = Text::spans([
            text_run("The quick brown fox jumps over the lazy dog "),
            text_run("repeatedly").bold(),
        ]);
        // Same widget: the second call keys on a different `paint_width`, so it
        // rebuilds — the first Arc still holds the wide (single-line) shape.
        let wide = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            2000.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        let narrow = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            60.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            narrow.intrinsic_size().height > wide.intrinsic_size().height,
            "a styled paragraph must wrap taller in a narrow box (wide={:?}, \
             narrow={:?}); a non-wrapping row of runs would not",
            wide.intrinsic_size(),
            narrow.intrinsic_size()
        );
    }

    /// **The attributed-span cache trap.** Two different run partitions over
    /// the SAME concatenated plaintext must NOT share a paint-cache entry — the
    /// second must rebuild, or it serves the first's stale paint. This is the
    /// exact false-hit the run-list fingerprint term guards. Non-vacuous: only
    /// `spans` changes; `content`, width, and every single-style key field are
    /// identical.
    #[test]
    fn styled_cache_busts_on_run_change_same_plaintext() {
        let theme = ComputedStyle::root_default();
        let content = "abcd";
        let mut w = Text::spans([text_run("abcd")]);
        let first = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        // Repartition the SAME plaintext into a bold-prefix + plain-suffix.
        w.spans = Some(vec![text_run("ab").bold(), text_run("cd")]);
        let second = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            !Arc::ptr_eq(&first, &second),
            "a changed run partition over identical plaintext must rebuild the \
             cached paragraph (the `c.spans != self.spans` fingerprint arm); a \
             still-equal Arc is the stale-paint false-hit the styled cache trap \
             warns about"
        );
    }

    /// CONTROL for the trap witness above: an UNCHANGED run list is a genuine
    /// cache HIT (same Arc). Without this, the bust assertion could be passing
    /// only because the styled path rebuilds unconditionally (which would kill
    /// the cache for every transcript paragraph on every blink/scroll repaint).
    #[test]
    fn styled_cache_hits_on_identical_runs() {
        let theme = ComputedStyle::root_default();
        let content = "abcd";
        let w = Text::spans([text_run("ab").bold(), text_run("cd")]);
        let first = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        let second = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            Arc::ptr_eq(&first, &second),
            "an identical styled fingerprint must be a cache HIT (same Arc); a \
             fresh Arc means the styled path rebuilds unconditionally and the \
             trap witness is vacuous"
        );
    }

    /// api-harden CARD-3: a non-finite (`NaN`) run `font_size` must not defeat
    /// the styled paragraph cache. The rebuild fingerprint compares the run
    /// list by value (`c.spans != self.spans`), and `ResolvedRunStyle` derives
    /// `PartialEq` over `size: Option<f32>` — a stored `Some(NaN)` compares
    /// `!=` itself every frame (`NaN != NaN`), so an identical spans list would
    /// force `needs_rebuild = true` on every paint, reshaping the paragraph
    /// per-frame and defeating the double-shape cache. The
    /// `text_run().font_size()` builder rejects the non-finite override (it
    /// inherits the base size instead), so two consecutive renders of the SAME
    /// spans list are a genuine cache HIT (same Arc).
    #[test]
    fn apih_styled_cache_hits_on_identical_nan_run_font_size() {
        let theme = ComputedStyle::root_default();
        let content = "x";
        let w = Text::spans([text_run("x").font_size(f32::NAN)]);
        let first = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        let second = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            Arc::ptr_eq(&first, &second),
            "an identical spans list carrying a NaN run font_size must be a \
             cache HIT (same Arc); a fresh Arc means the NaN defeats the \
             ResolvedRunStyle PartialEq rebuild fingerprint and the styled \
             paragraph reshapes on every paint"
        );
    }

    /// api-harden CARD-3 CONTROL / band-aid guard: the fix rejects a garbage
    /// run `font_size` at the builder — it must NOT drop `size` from the styled
    /// rebuild fingerprint. Two runs over identical plaintext differing ONLY in
    /// a valid `font_size` must still BUST the cache (distinct Arc); a still-
    /// equal Arc would be the stale-paint false-hit a "drop size from the key"
    /// band-aid would introduce.
    #[test]
    fn apih_styled_cache_busts_on_distinct_valid_run_font_size() {
        let theme = ComputedStyle::root_default();
        let content = "x";
        let mut w = Text::spans([text_run("x").font_size(20.0)]);
        let first = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        w.spans = Some(vec![text_run("x").font_size(30.0)]);
        let second = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            !Arc::ptr_eq(&first, &second),
            "a changed valid run font_size must bust the cache (distinct Arc); \
             a still-equal Arc means the finitize fix dropped `size` from the \
             styled fingerprint and would serve a stale reshape"
        );
    }

    /// api-harden CARD-3: `±Inf` and non-positive run `font_size` are equally
    /// garbage shaping inputs; the builder rejects them to inherit the base
    /// (mirroring `CodeArea::font_size`), so an identical spans list carrying
    /// them is likewise a cache HIT and never reaches the shaper as a
    /// non-finite / zero size.
    #[test]
    fn apih_styled_cache_hits_on_identical_inf_run_font_size() {
        // Discriminating leg (RED pre-fix): the builder must REJECT a
        // non-finite / non-positive size override and store `None` (inherit
        // the base). Unlike the NaN cache witness this cannot be pinned via
        // the rebuild fingerprint — `Some(Inf) == Some(Inf)` is true, so the
        // cache HITs on both trees — the stored override itself is the
        // observable that changes: pre-fix `Some(+Inf)` reached the shaper.
        for bad in [f32::INFINITY, f32::NEG_INFINITY, 0.0, -12.0] {
            let run = text_run("x").font_size(bad);
            assert!(
                run.style.size.is_none(),
                "font_size({bad}) must be rejected (inherit the base), \
                 got {:?}",
                run.style.size
            );
        }
        // Control (green on both trees): an identical +Inf spans list is a
        // cache HIT — same Arc across paints.
        let theme = ComputedStyle::root_default();
        let content = "x";
        let w = Text::spans([text_run("x").font_size(f32::INFINITY)]);
        let first = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        let second = w.with_cached_paragraph(
            content,
            DisplayFold::Identity,
            &theme,
            theme.ink(&Theme::light()),
            200.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            Arc::ptr_eq(&first, &second),
            "an identical spans list carrying a +Inf run font_size must be a \
             cache HIT (same Arc) — the rejected override inherits the finite \
             base size"
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // api-harden3 (text-offsets) — attributed (`Text::spans`) byte-offset
    // agreement. The concatenated `content` string is the SSOT the selection
    // path indexes: `byte_at_pointer` resolves a byte in the styled paragraph
    // (whose text IS the run-text concatenation), and that byte drives
    // `word_range_at` / `line_range_at` (text.rs MouseDown/MouseMove) and
    // `content.get(range)` (the copy path). If `content` and the paragraph's
    // byte scale ever disagreed, a multibyte hit byte would slice mid-scalar.
    // These proptests pin agreement + boundary-safety over multibyte / emoji /
    // RTL run partitions. Pure compute (no skia) → miri-viable.
    // ─────────────────────────────────────────────────────────────────────
    mod apih3_spans_offsets {
        use crate::editor::selection::{line_range_at, word_range_at};
        use crate::{text_run, Text, TextRun};
        use proptest::prelude::*;

        fn run_text() -> impl Strategy<Value = String> {
            let alphabet: Vec<&'static str> = vec![
                "a",
                "Z",
                " ",
                "é",
                "ß",
                "😀",
                "👩\u{200d}👧",
                "e\u{0301}",
                "م",
                "ש",
                "\n",
            ];
            prop::collection::vec(prop::sample::select(alphabet), 0..6)
                .prop_map(|parts| parts.concat())
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(384))]

            /// `Text::spans(..).content` is EXACTLY the byte-for-byte
            /// concatenation of the run texts, and every hit byte over that
            /// content (incl mid-scalar / out-of-range) drives the selection
            /// helpers to a valid char-boundary range that `content.get` accepts.
            #[test]
            fn spans_content_agrees_and_selection_offsets_stay_on_boundaries(
                texts in prop::collection::vec(run_text(), 0..5),
                seed in any::<u32>(),
            ) {
                let expected: String = texts.concat();
                let runs: Vec<TextRun> = texts.iter().map(|t| text_run(t.clone())).collect();
                let w = Text::spans(runs);
                let content = w.content.peek();
                // (1) Byte-offset agreement: the SSOT content is the exact
                //     concatenation the styled paragraph is shaped from.
                prop_assert_eq!(&content, &expected);

                // (2) An arbitrary hit byte (mid-scalar / past-end) drives the
                //     word/line selection helpers to a char-boundary range that
                //     indexes `content` without panicking.
                let byte = (seed as usize) % (content.len() + 4);
                let word = word_range_at(&content, byte);
                prop_assert!(content.is_char_boundary(word.start));
                prop_assert!(content.is_char_boundary(word.end));
                prop_assert!(content.get(word).is_some());

                let line = line_range_at(&content, byte, false);
                prop_assert!(content.is_char_boundary(line.start));
                prop_assert!(content.is_char_boundary(line.end));
                prop_assert!(content.get(line).is_some());
            }
        }
    }
}

#[cfg(test)]
mod deferred_geometry_tests {
    use super::*;
    #[test]
    fn optical_trim_preserves_unbounded_measurement_width() {
        let size = apply_trim(
            Size {
                width: f32::INFINITY,
                height: 40.0,
            },
            (7.0, 3.0),
        );
        assert_eq!(size.width, f32::INFINITY);
        assert_eq!(size.height, 30.0);
    }
    #[test]
    fn optical_trim_can_empty_height_without_shrinking_width() {
        assert_eq!(
            apply_trim(
                Size {
                    width: 12.0,
                    height: 2.0
                },
                (7.0, 3.0)
            ),
            Size {
                width: 12.0,
                height: 0.0
            }
        );
    }
}

#[cfg(test)]
mod transient_frame_controls {
    use super::*;
    use openapp_geo::space::Point;
    use openapp_signals::{Signal, SignalScope};
    use openapp_widget::{DetachedPaintFixture, GeometryBinding, GeometryCtx, WidgetArena};
    #[test]
    fn prepared_inline_text_uses_current_frame_without_rebuilding_paragraph() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let text = Text::new("transient row ink").text_box_trim();
                let arena = WidgetArena::new();
                // Fixture id: explicitly owned transient text fixture.
                let id =
                    openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(0x7113).unwrap());
                let app_theme = Theme::light();
                let theme = ComputedStyle::from_theme(&app_theme);
                let initial = Rect::<Committed>::new(31.0, 47.0, 200.0, 35.0);
                let source = Signal::new(Some(initial));
                let fixture = DetachedPaintFixture::new(GeometryBinding::detached(
                    source.read_only(),
                    Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
                ));
                let preparation = {
                    let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                        openapp_geo::space::Window,
                    > = openapp_geo::Rect::new(0.0, 0.0, 400.0, 300.0);
                    let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &theme;
                    let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app_theme;
                    let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
                    let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = id;
                    let __geometry_ctx_migration_0_scale_factor: f32 = 1.0;
                    let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection =
                        openapp_geo::LayoutDirection::Ltr;
                    GeometryCtx::new_detached(
                        __geometry_ctx_migration_0_theme,
                        __geometry_ctx_migration_0_app_theme,
                        __geometry_ctx_migration_0_arena,
                        __geometry_ctx_migration_0_widget_id,
                        __geometry_ctx_migration_0_viewport,
                        __geometry_ctx_migration_0_scale_factor,
                        __geometry_ctx_migration_0_direction,
                    )
                };
                preparation.prepare_detached(&text, initial);
                assert!(!text.prepared_ink.is_reactive());
                assert!(
                    text.geometry_bounds.peek().is_none(),
                    "transient rows allocate no bound source"
                );
                let prepared = text.prepared_ink();
                let builds = text.paragraph_builds.get();
                for rect in [initial, Rect::new(83.0, 109.0, 200.0, 35.0)] {
                    source.set(Some(rect));
                    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
                    let mut ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &arena);
                    fixture.paint(&mut ctx, &text);
                    assert!(ctx.detached_frame().is_none());
                    drop(ctx);
                    let origin = painter
                        .calls
                        .iter()
                        .find_map(|call| call.paragraph_origin())
                        .expect("actual text draw");
                    assert_eq!(
                        origin,
                        Point::<Committed>::new(
                            prepared.origin.x + rect.origin.x,
                            prepared.origin.y + rect.origin.y
                        )
                    );
                    assert!(Arc::ptr_eq(
                        &prepared.paragraph,
                        &text.prepared_ink().paragraph
                    ));
                    assert_eq!(
                        text.paragraph_builds.get(),
                        builds,
                        "moving a prepared row never reshapes"
                    );
                }
                let mut painter = openapp_paint::test_support::mock::MockPainter::new();
                let mut raw = PaintCtx::new(&mut painter, theme, 1.0, id, &arena);
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                        || text.paint(&mut raw, initial)
                    ))
                    .is_err(),
                    "prepared transient ink cannot borrow an unrelated raw paint context"
                );
                let unprepared = Text::new("never prepared");
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                        || fixture.paint(&mut raw, &unprepared)
                    ))
                    .is_err(),
                    "explicit authority does not synthesize missing prepared ink"
                );
            });
        });
    }
}

#[cfg(all(test, feature = "skia"))]
mod cowriter_wrap_checks {
    use super::*;
    use openapp_widget::Styled as _;
    #[test]
    fn g232_caption_anywhere_plain_styled_cache_and_full_native_source() {
        for styled in [false, true] {
            let content = "Conclusions";
            let theme = ComputedStyle::root_default();
            let ink = theme.ink(&Theme::light());
            let mut w = if styled {
                Text::spans([text_run(content).bold()])
            } else {
                text(content)
            }
            .font_size(14.0)
            .max_lines(2)
            .truncation(TruncationMode::Ellipsis);
            let resolved = w.resolved(&theme);
            let shape = |w: &Text| {
                w.with_cached_paragraph(
                    content,
                    DisplayFold::Identity,
                    &resolved,
                    ink,
                    40.0,
                    openapp_geo::LayoutDirection::Ltr,
                )
            };
            let normal = shape(&w);
            assert_eq!(w.overflow_wrap, openapp_text::OverflowWrap::Normal);
            w.overflow_wrap = openapp_text::OverflowWrap::Anywhere;
            let anywhere = shape(&w);
            assert!(!Arc::ptr_eq(&normal, &anywhere));
            assert!(Arc::ptr_eq(&anywhere, &shape(&w)));
            assert!(anywhere.line_count() >= 2);
            assert!(anywhere.line_count() <= 2);
            assert_eq!(anywhere.text_byte_len(), content.len());
            w.overflow_wrap = openapp_text::OverflowWrap::Normal;
            assert!(!Arc::ptr_eq(&anywhere, &shape(&w)));
            let ax = Widget::accessibility(&w).unwrap();
            assert_eq!(ax.name.as_deref(), Some(content));
            w.max_lines = None;
            w.truncation = None;
            let uncapped_normal = shape(&w);
            assert_eq!(uncapped_normal.line_count(), 1);
            w.overflow_wrap = openapp_text::OverflowWrap::Anywhere;
            assert!(shape(&w).line_count() > 1);
        }
    }
    #[test]
    fn g232_mounted_caption_paints_through_the_same_native_wrap_inputs() {
        openapp_widgets_testkit::on_main(|| {
            use openapp_widget::{Sizable as _, WidgetApp};
            for anywhere in [false, true] {
                let caption = text("Conclusions")
                    .font_size(14.0)
                    .width(40.0)
                    .max_lines(2)
                    .truncation(TruncationMode::Ellipsis)
                    .overflow_wrap(if anywhere {
                        openapp_text::OverflowWrap::Anywhere
                    } else {
                        openapp_text::OverflowWrap::Normal
                    });
                assert_eq!(
                    Widget::accessibility(&caption).unwrap().name.as_deref(),
                    Some("Conclusions")
                );
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 100.0,
                    height: 80.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(caption)));
                h.tick_until_idle();
                openapp_widgets_testkit::dump(
                    &mut h,
                    if anywhere {
                        "g232-caption-anywhere"
                    } else {
                        "g232-caption-normal"
                    },
                )
                .unwrap();
            }
        });
    }
    #[test]
    fn g232_anywhere_preserves_combining_zwj_and_bidi_source_boundaries() {
        let theme = ComputedStyle::root_default();
        for content in ["e\u{301}e\u{301}e\u{301}", "👨‍👩‍👧‍👦👨‍👩‍👧‍👦", "مرحباالعالمשלום"]
        {
            let w = text(content).overflow_wrap(openapp_text::OverflowWrap::Anywhere);
            let shape = w.with_cached_paragraph(
                content,
                DisplayFold::Identity,
                &theme,
                theme.ink(&Theme::light()),
                12.0,
                openapp_geo::LayoutDirection::Ltr,
            );
            use unicode_segmentation::UnicodeSegmentation;
            let boundaries: Vec<_> = content
                .grapheme_indices(true)
                .map(|(byte, _)| byte)
                .chain(std::iter::once(content.len()))
                .collect();
            assert_eq!(shape.text_byte_len(), content.len());
            for line in 0..shape.line_count() {
                let range = shape.line_range(line);
                assert!(boundaries.contains(&range.start) && boundaries.contains(&range.end));
            }
        }
    }
}
