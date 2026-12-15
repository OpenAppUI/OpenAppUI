//! Frozen document pages rendered through the shared content renderer.
use super::content::{DocContentSnapshot, FrozenPageLabel};
use openapp_geo::space::{Committed, Rect};
use openapp_geo::{LayoutDirection, Size};
use openapp_paint::pdf::{self, PdfError, PdfMetadata, PdfOptions, PdfReport};
use openapp_style::{ComputedStyle, Theme};
use openapp_text::{
    DocLayoutIndex, DocObjectRenderer, DocPageLayout, DocPreparationError, EmbedRendererRegistry,
    PageAssignment, RichDocModel, TextStyle,
};
use openapp_widget::{HairlineStyle, PaintCtx, Renderable, Widget};
use std::{cell::Cell, fmt, io, rc::Rc};

/// Resolved inputs captured with a physical-page export. No display scale or
/// editor zoom is accepted. One document unit defaults to one typographic point;
/// an explicit snapshot unit conversion is applied only after native preparation.
#[derive(Clone)]
#[non_exhaustive]
pub struct RichDocPdfStyle {
    /// Base shaping style, including the screen's resolved font fallback request.
    pub text: TextStyle,
    /// Computed style supplied to embedded drawing callbacks.
    pub computed: ComputedStyle,
    /// Application theme supplied to embedded drawing callbacks.
    pub theme: Theme,
    /// Fallback direction for paragraphs without an explicit base direction.
    pub direction: LayoutDirection,
    /// Frozen phrase recipe from the application's existing translator.
    /// Capture it with the other style inputs before borrowing live sources;
    /// the accepted PDF snapshot retains its original localized glyph labels.
    pub field_labels: openapp_text::DocFieldLabels,
    /// Native spacing between adjacent block contents, in document points.
    pub block_gap: f32,
    /// The table grid-line part — pass the same [`HairlineStyle`] the editor's
    /// [`crate::RichDocArea::table_rule_style`] takes, so the export paints the
    /// grid exactly as the screen does: its `thickness` is the export's one
    /// table-rule width (pagination, paint), its `color` the grid ink
    /// (default the theme's rule colour, `openapp::defaults::rule(theme)`).
    /// `HairlineStyle::new()` is the stock 1 px rule.
    pub table_rule: HairlineStyle,
    pub(super) page_numbers: Option<(TextStyle, openapp_geo::Point)>,
}
impl RichDocPdfStyle {
    /// The style a [`crate::RichDocArea`] starts from under `theme`: 16 pt
    /// content text in the theme's document foreground, the root computed
    /// style, left-to-right fallback direction, the default field phrases,
    /// 8 pt between blocks and the stock 1 px table rule. Override what the
    /// app's editor changed with the named builders, so no input silently
    /// differs from the screen.
    pub fn from_theme(theme: Theme) -> Self {
        let foreground = openapp_style::defaults::rich_doc_area(&theme).foreground;
        Self {
            text: crate::typography::content_text_style(16.0, foreground),
            computed: ComputedStyle::root_default(),
            theme,
            direction: LayoutDirection::Ltr,
            field_labels: openapp_text::DocFieldLabels::default(),
            block_gap: 8.0,
            table_rule: HairlineStyle::new(),
            page_numbers: None,
        }
    }
    /// Base shaping style (the editor's text style).
    #[must_use]
    pub fn text(mut self, text: TextStyle) -> Self {
        self.text = text;
        self
    }
    /// Application theme: what embedded drawing callbacks read and what the
    /// document's own colour roles resolve from, the default table-rule ink
    /// among them. It does not recolour the text:
    /// [`Self::from_theme`] already took the content text colour from its
    /// theme into [`Self::text`], so a style moved to another theme sets
    /// `text` as well, or is built with `from_theme` of that theme.
    #[must_use]
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }
    /// Computed style handed to embedded drawing callbacks.
    #[must_use]
    pub fn computed(mut self, computed: ComputedStyle) -> Self {
        self.computed = computed;
        self
    }
    /// Fallback direction for paragraphs without an explicit base direction.
    #[must_use]
    pub fn direction(mut self, direction: LayoutDirection) -> Self {
        self.direction = direction;
        self
    }
    /// Frozen field phrase recipe from the application's translator.
    #[must_use]
    pub fn field_labels(mut self, field_labels: openapp_text::DocFieldLabels) -> Self {
        self.field_labels = field_labels;
        self
    }
    /// Spacing between adjacent block contents, in document points (the
    /// editor's [`crate::RichDocArea::block_gap`]).
    #[must_use]
    pub fn block_gap(mut self, block_gap: f32) -> Self {
        self.block_gap = block_gap;
        self
    }
    /// The table grid-line part (the editor's
    /// [`crate::RichDocArea::table_rule_style`]).
    #[must_use]
    pub fn table_rule(mut self, table_rule: HairlineStyle) -> Self {
        self.table_rule = table_rule;
        self
    }
    /// Add optional top-right page numbers to every prepared snapshot.
    /// Insets are authored units from the right and top paper edges. Native
    /// printed counters, glyphs and placement are frozen during preparation;
    /// changing preview zoom or exporting a range never renumbers the source.
    /// Invalid text metrics or a placement that cannot fit refuses preparation.
    #[must_use]
    pub fn with_page_numbers(mut self, text: TextStyle, inset: openapp_geo::Point) -> Self {
        self.page_numbers = Some((text, inset));
        self
    }
}
impl Default for RichDocPdfStyle {
    /// [`RichDocPdfStyle::from_theme`] with the light theme a
    /// [`crate::RichDocArea`] starts from.
    fn default() -> Self {
        Self::from_theme(Theme::light())
    }
}
/// Policy for characters that the prepared native layout could not resolve.
/// Callers choose whether unresolved glyphs reject export or preserve the exact fallback appearance
/// already selected by the native paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PdfFontPolicy {
    /// Refuse output before writing if native glyph resolution failed or a
    /// last-resort placeholder font was selected.
    #[default]
    RejectUnresolved,
    /// Preserve exactly the screen's chosen fallback/missing-glyph appearance.
    /// Inspect `RichDocPdfSnapshot::unresolved_codepoints` before publication.
    PreserveScreenLayout,
}
/// Document-specific export failures, including native backend/transport errors.
/// The variants preserve preparation, glyph and output failures so callers can avoid publishing a
/// partial or invalid physical document.
#[derive(Debug)]
pub enum RichDocPdfError {
    /// Common pagination could not produce a valid physical page.
    Preparation(DocPreparationError),
    /// The native preparer could not attribute the current source/resources.
    PreparationUnavailable,
    /// Block spacing must be finite and nonnegative.
    InvalidBlockGap,
    /// Physical conversion must be finite, positive and produce finite nonzero paper.
    InvalidPhysicalScale,
    /// Page-number style or inset is invalid, or its native label cannot fit the paper.
    InvalidPageNumbers,
    /// Native shaping retained these source characters without a font glyph.
    UnresolvedGlyphs(Vec<char>),
    /// These selected native fonts draw generic missing-character placeholders.
    PlaceholderFonts(Vec<String>),
    /// Physical PDF drawing or writing failed; output may be partial.
    Output(PdfError),
}
impl fmt::Display for RichDocPdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preparation(error) => error.fmt(f),
            Self::PreparationUnavailable => f.write_str("native PDF preparation is unavailable"),
            Self::InvalidBlockGap => {
                f.write_str("PDF block spacing must be finite and nonnegative")
            }
            Self::InvalidPhysicalScale => f.write_str(
                "PDF points per document unit must produce finite positive physical paper",
            ),
            Self::InvalidPageNumbers => f.write_str("PDF page numbers require finite positive text metrics and insets that fit the paper"),
            Self::UnresolvedGlyphs(chars) => write!(f, "no native font glyph for {chars:?}"),
            Self::PlaceholderFonts(fonts) => {
                write!(f, "native placeholder fonts selected: {fonts:?}")
            }
            Self::Output(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for RichDocPdfError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Preparation(e) => Some(e),
            Self::Output(e) => Some(e),
            _ => None,
        }
    }
}
/// Immutable prepared pages and owned drawing resources. The model, layout
/// index, renderer registration owners and editor can be dropped before writing.
/// Native text keeps its actual shaped fonts; Skia embeds/subsets those fonts.
/// This follows the UI-thread ownership of the native prepared paragraphs.
#[derive(Clone)]
pub struct RichDocPdfSnapshot {
    content: Rc<DocContentSnapshot>,
    style: RichDocPdfStyle,
    unresolved: Vec<char>,
    font_families: Vec<String>,
    points_per_unit: f32,
    text: Rc<str>,
}
impl fmt::Debug for RichDocPdfSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RichDocPdfSnapshot")
            .field("pages", &self.pages().len())
            .field("points_per_unit", &self.points_per_unit)
            .finish_non_exhaustive()
    }
}
impl RichDocPdfSnapshot {
    /// Prepare with the same body, cell, region and pagination engines as the editor.
    pub fn prepare(
        model: &RichDocModel,
        style: RichDocPdfStyle,
        embeds: &EmbedRendererRegistry,
        objects: Option<Rc<dyn DocObjectRenderer>>,
    ) -> Result<Self, RichDocPdfError> {
        Self::prepare_range(model, style, embeds, objects, 0..usize::MAX)
    }

    /// Freeze an original physical page range after one complete common native
    /// preparation. Bounds are clamped to that plan; field page numbers and
    /// totals retain their original document values, including after owner drop.
    pub fn prepare_range(
        model: &RichDocModel,
        style: RichDocPdfStyle,
        embeds: &EmbedRendererRegistry,
        objects: Option<Rc<dyn DocObjectRenderer>>,
        range: core::ops::Range<usize>,
    ) -> Result<Self, RichDocPdfError> {
        if !style.block_gap.is_finite() || style.block_gap < 0.0 {
            return Err(RichDocPdfError::InvalidBlockGap);
        }
        // Chart heat: the built-in renderers (a `Chart` payload) under the app's.
        let mut seeded = embeds.clone();
        crate::chart::seed_builtin(&mut seeded);
        let embeds = &seeded;
        let mut index = DocLayoutIndex::new();
        index.set_field_labels(style.field_labels.clone());
        index.set_block_gap(style.block_gap);
        // U5-19 — the same one resolved width the editor lays its tables out with.
        index.set_table_rule_width(style.table_rule.resolve_thickness(super::TABLE_RULE_W));
        index.set_window_direction(style.direction);
        let mut pages = DocPageLayout::new();
        let accepted = index
            .prepare_pages(
                model,
                &style.text,
                &mut pages,
                model.page_setup(),
                embeds.seam(),
                objects.as_deref(),
            )
            .map_err(RichDocPdfError::Preparation)?;
        if !accepted {
            return Err(RichDocPdfError::PreparationUnavailable);
        }
        let mut theme = openapp_style::defaults::rich_doc_area(&style.theme);
        theme.table_rule = style
            .table_rule
            .resolve_color(theme.table_rule, &style.theme);
        let start = range.start.min(pages.pages().len());
        let mut content = DocContentSnapshot::from_prepared(
            model, &index, &pages, range, None, &theme, embeds, objects,
        )
        .map_err(RichDocPdfError::Preparation)?;
        if let Some((text, inset)) = &style.page_numbers {
            let printed = if pages.pages().is_empty() {
                Vec::new()
            } else {
                pages
                    .printed_pages(model, &index)
                    .ok_or(RichDocPdfError::PreparationUnavailable)?
            };
            let count = content.page_assignments().len();
            let values = printed
                .get(start..start + count)
                .ok_or(RichDocPdfError::PreparationUnavailable)?;
            content.page_labels = prepare_page_labels(
                content.page_assignments(),
                values,
                &style,
                text.clone(),
                *inset,
            )?;
        }
        let unresolved = content.unresolved_codepoints();
        let font_families = content.font_families();
        let text = content.source_text(model);
        Ok(Self {
            text: Rc::from(text),
            content: Rc::new(content),
            style,
            unresolved,
            font_families,
            points_per_unit: 1.0,
        })
    }
    /// Convert document authoring units to physical PDF points without preparing
    /// again or changing any accepted native page fragment, font or field value.
    /// Use 72/96 for a document authored in 96 logical units per physical inch.
    /// This conversion is independent of editor zoom and display/raster DPI.
    /// Cloned snapshots share immutable prepared resources and can use different
    /// export units. Invalid/overflowing/underflowing scales refuse before output.
    pub fn with_points_per_unit(mut self, points_per_unit: f32) -> Result<Self, RichDocPdfError> {
        if !points_per_unit.is_finite()
            || points_per_unit <= 0.0
            || self.pages().iter().any(|page| {
                let setup = page.page_setup();
                let width = setup.page_width * points_per_unit;
                let height = setup.page_height * points_per_unit;
                !width.is_finite() || width <= 0.0 || !height.is_finite() || height <= 0.0
            })
        {
            return Err(RichDocPdfError::InvalidPhysicalScale);
        }
        self.points_per_unit = points_per_unit;
        Ok(self)
    }
    /// Physical PDF points per authored native document unit; default1.
    pub fn points_per_unit(&self) -> f32 {
        self.points_per_unit
    }
    /// Actual shared native page fragments, retained without recomputing layout.
    pub fn pages(&self) -> &[PageAssignment] {
        self.content.page_assignments()
    }
    /// First generated paper's physical dimensions in typographic points.
    /// Use `page_size_at` for a document containing different paper sizes.
    pub fn page_size(&self) -> Size {
        let native = self.content.physical_page_size();
        Size {
            width: native.width * self.points_per_unit,
            height: native.height * self.points_per_unit,
        }
    }
    /// Actual physical paper dimensions for one generated page.
    pub fn page_size_at(&self, page: usize) -> Option<Size> {
        let size = self.content.physical_page_size_at(page)?;
        Some(Size {
            width: size.width * self.points_per_unit,
            height: size.height * self.points_per_unit,
        })
    }
    /// Sorted distinct source characters left unresolved by the captured fonts.
    pub fn unresolved_codepoints(&self) -> &[char] {
        &self.unresolved
    }
    /// Actual selected native families, including fallback, captured with the
    /// immutable pages. Generic last-resort fonts are explicit diagnostics.
    pub fn font_families(&self) -> &[String] {
        &self.font_families
    }
    /// Frozen source text for a selectable, accessible alternative to the page
    /// canvas. Captured blocks occur once; this is not a second page layout.
    /// Inline objects use the existing copy/accessibility description hook.
    pub fn source_text(&self) -> &str {
        &self.text
    }

    /// Mount frozen physical-page content through the same page presenter used
    /// by live RichDocArea thumbnails. Allocation is in physical PDF points.
    pub fn page_content(
        &self,
        page: impl Into<openapp_signals::MaybeSignal<usize>>,
    ) -> super::RichDocPageContent {
        super::RichDocPageContent::frozen(Some(self.clone()).into(), page.into())
    }

    pub(crate) fn paint_page(
        &self,
        ctx: &mut PaintCtx<'_>,
        page: usize,
        bounds: Rect<Committed>,
    ) -> bool {
        let theme = std::mem::replace(&mut ctx.theme, self.style.computed.clone());
        let app_theme = openapp_widget::__private::replace_paint_app_theme(
            ctx,
            Rc::new(self.style.theme.clone()),
        );
        let direction = std::mem::replace(&mut ctx.direction, direction(self.style.direction));
        let painted = self.content.paint_page(ctx, page, bounds);
        ctx.theme = theme;
        openapp_widget::__private::replace_paint_app_theme(ctx, app_theme);
        ctx.direction = direction;
        painted
    }

    /// Encode the frozen physical pages into owned PDF bytes.
    pub fn to_bytes(
        &self,
        metadata: &PdfMetadata,
        options: PdfOptions,
        fonts: PdfFontPolicy,
    ) -> Result<Vec<u8>, RichDocPdfError> {
        let mut bytes = Vec::new();
        self.write(&mut bytes, metadata, options, fonts)?;
        Ok(bytes)
    }
    /// Write through the shared document renderer and Skia painter. Application
    /// callbacks receive Print, scale1 and no window. The shared renderer maps
    /// native geometry uniformly into physical paper using the chosen units.
    /// Text, vector paths, clipping and link annotations use this same transform.
    /// Editor chrome is excluded.
    pub fn write<W: io::Write>(
        &self,
        writer: &mut W,
        metadata: &PdfMetadata,
        options: PdfOptions,
        fonts: PdfFontPolicy,
    ) -> Result<PdfReport, RichDocPdfError> {
        if fonts == PdfFontPolicy::RejectUnresolved && !self.unresolved.is_empty() {
            return Err(RichDocPdfError::UnresolvedGlyphs(self.unresolved.clone()));
        }
        if fonts == PdfFontPolicy::RejectUnresolved {
            let placeholders: Vec<_> = self
                .font_families
                .iter()
                .filter(|family| is_placeholder_font(family))
                .cloned()
                .collect();
            if !placeholders.is_empty() {
                return Err(RichDocPdfError::PlaceholderFonts(placeholders));
            }
        }
        let page = Rc::new(Cell::new(0));
        let painted = Rc::new(Cell::new(false));
        let root = PdfPage {
            sizing: openapp_widget::LayoutStyle::default(),
            content: self.content.clone(),
            page: page.clone(),
            painted: painted.clone(),
        };
        let size = self.page_size();
        let pages: Vec<_> = (0..self.pages().len())
            .map(|page| self.page_size_at(page).expect("captured paper"))
            .collect();
        let style = &self.style;
        openapp_widget::WidgetArena::with_isolated_widget(Box::new(root), |arena, id, widget| {
            let bounds = Rect::<Committed>::new(0.0, 0.0, size.width, size.height);
            let page_bounds = openapp_signals::Signal::new(Some(bounds));
            let fixture = openapp_widget::DetachedPaintFixture::new(
                openapp_widget::GeometryBinding::detached(
                    page_bounds.read_only(),
                    openapp_signals::Signal::new(direction(style.direction)).read_only(),
                ),
            );
            pdf::encode_pdf(writer, &pages, metadata, options, |ordinal, painter| {
                page.set(ordinal);
                page_bounds.set(Some(Rect::new(
                    0.0,
                    0.0,
                    pages[ordinal].width,
                    pages[ordinal].height,
                )));
                painted.set(false);
                let mut ctx = PaintCtx::new(painter, style.computed.clone(), 1.0, id, arena);
                ctx.target = openapp_widget::PaintTarget::Print;
                ctx.direction = direction(style.direction);
                ctx = ctx.with_app_theme(Rc::new(style.theme.clone()));
                fixture.paint_leaf(&mut ctx, widget);
                if painted.get() {
                    Ok(())
                } else {
                    Err(PdfError::RenderFailed(ordinal))
                }
            })
        })
        .map_err(RichDocPdfError::Output)
    }
}
/// Freeze generated label glyphs before owner drop, using accepted native
/// counter values and the common paragraph shaper. All replay and font
/// diagnostics then go through the same frozen content owner as source text.
fn prepare_page_labels(
    pages: &[PageAssignment],
    values: &[openapp_text::DocPrintedPage],
    style: &RichDocPdfStyle,
    mut text: TextStyle,
    inset: openapp_geo::Point,
) -> Result<Vec<FrozenPageLabel>, RichDocPdfError> {
    use openapp_paint::Paragraph as _;
    if !text.font_size.is_finite()
        || text.font_size <= 0.0
        || !inset.x.is_finite()
        || inset.x < 0.0
        || !inset.y.is_finite()
        || inset.y < 0.0
    {
        return Err(RichDocPdfError::InvalidPageNumbers);
    }
    text.align = openapp_style::TextAlign::Start;
    let engine = openapp_text::TextLayoutEngine::new();
    pages
        .iter()
        .zip(values)
        .map(|(page, counter)| {
            let label = counter.value.label_with(&style.field_labels);
            let paragraph = engine.layout(&label, &text, f32::INFINITY, style.direction);
            let size = paragraph.intrinsic_size();
            let setup = page.page_setup();
            let x = setup.page_width - inset.x - size.width;
            if !x.is_finite()
                || x < 0.0
                || !size.height.is_finite()
                || inset.y + size.height > setup.page_height
            {
                return Err(RichDocPdfError::InvalidPageNumbers);
            }
            Ok(FrozenPageLabel {
                origin: openapp_geo::space::Point::new(x, inset.y),
                paragraph,
            })
        })
        .collect()
}
fn direction(direction: LayoutDirection) -> LayoutDirection {
    if direction == LayoutDirection::Rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    }
}
struct PdfPage {
    sizing: openapp_widget::LayoutStyle,
    content: Rc<DocContentSnapshot>,
    page: Rc<Cell<usize>>,
    painted: Rc<Cell<bool>>,
}
impl Renderable for PdfPage {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.painted
            .set(self.content.paint_page(ctx, self.page.get(), bounds));
    }
}
impl openapp_widget::Sizable for PdfPage {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for PdfPage {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&openapp_style::StyleProps> {
        None
    }
}

#[cfg(all(test, feature = "pdf"))]
#[path = "pdf_native_checks.rs"]
mod native_checks;

#[cfg(all(test, feature = "pdf"))]
#[path = "pdf_table_rule_checks.rs"]
mod table_rule_checks;

fn is_placeholder_font(family: &str) -> bool {
    family
        .trim_start_matches('.')
        .eq_ignore_ascii_case("LastResort")
}
