//! **Stage B (caret-blink cost-completion)** — a per-field cached
//! `LaidOutParagraph` so a clipped caret-rect repaint (the focus-gated
//! blink, which damages only the caret sliver) is a CACHE HIT rather than
//! a fresh `from_simple_string` / `layout_styled` shape on every paint.
//!
//! The four editable widgets (`TextField`, `TextArea`, `RichTextField`,
//! `RichTextArea`) each re-shaped their text RAW on every `paint()` — and
//! the blink fires twice a second, so a single-character caret blink paid a
//! full re-shape of the whole field's text. This cache collapses that to a
//! pointer clone on the steady-state (unchanged-content) frame.
//!
//! ## Why `Arc<LaidOutParagraph>` (not `Arc<dyn Paragraph>`)
//!
//! The painter consumes `Arc<dyn Paragraph>` via
//! [`Painter::draw_paragraph_cached`](openapp_paint::Painter::draw_paragraph_cached),
//! but the field's caret-x / squiggle measurements call the INHERENT
//! methods on the concrete [`LaidOutParagraph`] (`caret_rect`,
//! `selection_rects`) which are NOT on the `Paragraph` trait. Caching the
//! concrete `Arc<LaidOutParagraph>` lets the same cached value serve BOTH:
//! `&**arc` derefs to `&LaidOutParagraph` for measurement, and the `Arc`
//! coerces (unsized) to `Arc<dyn Paragraph>` for the painter. This
//! guarantees the drawn ink and the measured caret/squiggle geometry come
//! from ONE paragraph — no second shape that could drift.
//!
//! ## Correctness — it is a pure optimization
//!
//! The cache is keyed on the COMPLETE set of rendering inputs each builder
//! depends on (content string, a caller-supplied `u64` style/mode
//! discriminant bundle, and the layout width in centi-pixels). On any key
//! mismatch the paragraph is rebuilt by the caller's closure exactly as
//! the pre-cache code did, so the rendered output is byte-identical to the
//! raw `from_simple_string` / `layout_styled` path — this stage changes
//! NOTHING the user sees, only when the shape work runs.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::space::{Local, Rect};

// `Paragraph::intrinsic_size` (the shaped-glyph box) drives the single-line
// alignment slack; the trait is brought in for that method only.
use openapp_paint::Paragraph as _;

use openapp_style::TextTransform;
use openapp_text::{
    BytePos, DisplayFold, DisplayMap, LaidOutParagraph, SharedTextModel, TextModel,
    TextTransformExt,
};

/// **tt-3** — the fold an editor shows: a secure field masks, whatever its case
/// fold is (masking wins); otherwise the resolved `text_transform`.
pub(crate) fn editor_fold(masked: bool, transform: TextTransform) -> DisplayFold {
    if masked {
        DisplayFold::Mask
    } else if transform == TextTransform::None {
        DisplayFold::Identity
    } else {
        DisplayFold::Case(transform)
    }
}

/// **THE paragraph-cache fingerprint of an editor's typography**,
/// derived from the SAME style the shaper gets
/// ([`crate::typography::editor_text_style`]) — never a parallel read, so the
/// key and the shape cannot drift. The color is NOT here (it rides the
/// caller's `discriminant` u64). It MUST describe that style exactly: a key
/// that under-reports it serves the paragraph shaped for the previous style
/// (the stale serve this cache's witnesses pin).
pub(crate) fn typography_key(
    cascade: &openapp_style::ComputedStyle,
    shape: crate::typography::EditorShape,
    options: &openapp_text::ParagraphOptions,
    window: openapp_geo::LayoutDirection,
) -> TypographyKey {
    let style =
        crate::typography::editor_text_style(cascade, openapp_paint::Color::default(), shape);
    TypographyKey {
        text_kind: openapp_paint::TextKind::Label,
        shaping: openapp_text::ShapingKey::new(
            &style,
            options,
            if window.is_rtl() {
                openapp_geo::LayoutDirection::Rtl
            } else {
                openapp_geo::LayoutDirection::Ltr
            },
        ),
    }
}

/// **A single-line editor's shape** (RichTextField's base paragraph
/// and both rich editors' placeholder): line breaks flattened to spaces,
/// shaped at `f32::INFINITY` width with the editor's `ParagraphOptions` (the
/// `.line_height(..)` multiplier; `ParagraphOptions::default()` is
/// byte-identical to the historical `layout(..)` output).
///
/// **Perf.** `TextLayoutEngine::new()` clones a thread-local cached
/// `FontCollection` (a Skia refcount bump). It must NOT be replaced with a
/// `FontMgr::new()`-per-call path (~15ms of system font enumeration — the
/// 115× regression fixed in `5a583c41f`).
pub(crate) fn shape_single_line(
    text: &str,
    style: &openapp_text::TextStyle,
    opts: openapp_text::ParagraphOptions,
    fallback: openapp_geo::LayoutDirection,
) -> LaidOutParagraph {
    let single_line = if text.contains(openapp_text::is_hard_break) {
        Cow::Owned(text.replace(openapp_text::is_hard_break, " "))
    } else {
        Cow::Borrowed(text)
    };
    openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
        &single_line,
        style,
        f32::INFINITY,
        opts,
        fallback,
    )
}

/// Semantic text kind plus the text crate's canonical resolved shaping key.
/// Ink/mode remain the caller-owned opaque discriminant; this key receives
/// the same zero-ink style as the previous typography-only projection.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TypographyKey {
    pub text_kind: openapp_paint::TextKind,
    pub shaping: openapp_text::ShapingKey,
}
impl Default for TypographyKey {
    fn default() -> Self {
        Self::plain(0.0)
    }
}
impl TypographyKey {
    pub(crate) fn with_text_kind(mut self, kind: openapp_paint::TextKind) -> Self {
        self.text_kind = kind;
        self
    }
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn plain(font_size: f32) -> Self {
        Self {
            text_kind: openapp_paint::TextKind::Label,
            shaping: openapp_text::ShapingKey::new(
                &openapp_text::TextStyle::plain(font_size, openapp_paint::Color::default()),
                &openapp_text::ParagraphOptions::default(),
                openapp_geo::LayoutDirection::Ltr,
            ),
        }
    }
}

/// The text a cached paragraph was shaped from: a display map's display (held
/// by `Rc`, so keying a body paragraph copies nothing) or an owned string (the
/// empty state's placeholder).
enum ShapedText {
    Display(Rc<DisplayMap>),
    Owned(String),
}

impl ShapedText {
    fn as_str(&self) -> &str {
        match self {
            ShapedText::Display(map) => map.display(),
            ShapedText::Owned(text) => text,
        }
    }
}

/// The cached paragraph plus the fingerprint it was shaped from.
struct CachedFieldParagraph {
    /// Full source text the paragraph was shaped from. For password fields
    /// this is the bullet string; for the empty state it is the placeholder
    /// string. A full-string compare (not a hash) — collision-free.
    content: ShapedText,
    /// A caller-packed bundle of the NON-content, NON-version rendering
    /// inputs the builder depends on (resolved color packed as RGBA `u32`,
    /// password flag, placeholder-vs-body mode bit, …). Keeping it opaque to
    /// this module lets each of the four widgets fold its own distinct
    /// inputs without bespoke cache structs.
    discriminant: u64,
    /// The styled-model `version` counter (bumped on every model/run
    /// mutation). For the single-line `from_simple_string` paths the
    /// `content` string IS the full identity, so they pass `version = 0`
    /// (constant). For the STYLED paths (`layout_styled`) a per-run RESTYLE
    /// changes the laid-out paragraph WITHOUT changing the plaintext, so the
    /// version — which the widget bumps on every mutation including
    /// restyles — is the load-bearing invalidation key here. A dedicated
    /// `u64` slot (rather than folding into `discriminant`) avoids packing a
    /// full `u64` version + a 32-bit color into 64 bits.
    version: u64,
    /// Layout width in centi-pixels (`(width * 100.0).round() as u32`),
    /// with `f32::INFINITY` encoded as `u32::MAX`. The styled-area path
    /// soft-wraps to a finite content width, so a resize MUST rebuild;
    /// the single-line / `INFINITY` paths key this as `u32::MAX` (constant).
    width_centipx: u32,
    /// The RESOLVED typography the paragraph was shaped with. See
    /// [`TypographyKey`] for why this is a struct of named fields rather than
    /// more bits in [`Self::discriminant`].
    typography: TypographyKey,
    /// The shaped paragraph, shared so the painter (`draw_paragraph_cached`)
    /// and the caret/squiggle measurement read the SAME value.
    paragraph: Arc<LaidOutParagraph>,
}

/// Encode a layout width as centi-pixels for the cache key, mirroring the
/// painter-level `PaintCacheKey::max_width_centipx` encoding
/// (`f32::INFINITY` → `u32::MAX`).
pub(crate) fn width_centipx(width: f32) -> u32 {
    if width.is_infinite() {
        u32::MAX
    } else {
        (((width.max(0.0)) * 100.0).round() as u32).min(u32::MAX - 1)
    }
}

/// **Single-line horizontal alignment offset** — the logical-pixel amount to add
/// to a single-line field's `PADDING.left` so its ink honours `align` against the
/// content's BiDi base direction.
///
/// ## Why the single-line fields need this (and the areas do not)
///
/// `TextField` / `RichTextField` shape their one line at `f32::INFINITY` width so
/// the FULL text lays out on one line with correct per-byte caret geometry (a
/// finite-width `max_lines = 1` shape would drop overflow glyphs and break the
/// caret). But Skia cannot position glyphs for a NON-Start alignment inside an
/// infinite width: `caret_rect` / `selection_rects` / `hit_test` all degenerate
/// to `x = 0`. So the fields shape with `Start` and apply this pure horizontal
/// OFFSET at paint, threaded through every x-site (paint origin, caret x,
/// selection, hit-test, IME anchor) so the ink, caret and click all move
/// together. The base direction is the text's own — first strong, else the
/// window's: the engine relays a right-to-left line at its own
/// width. The multi-line areas shape at a FINITE content width,
/// where Skia's own paragraph alignment works, so they need no offset.
///
/// ## The mapping
///
/// `slack = max(0, content_width - ink_width)` (0 on overflow ⇒ offset 0, so an
/// overflowing line still clips at the start edge exactly as before). A line
/// placed against the RIGHT edge stops `caret_width` short of it (`right =
/// max(0, slack - caret_width)`): the caret at its right end is drawn from its
/// x rightward, so flush against the edge it would stand outside the field
/// (e.g. a Latin value in a right-to-left window). "Start"
/// is the WINDOW's start (a single-line
/// field is a control of the interface, so it starts where the window starts,
/// whatever its content — [`crate::mirror::start_offset`], the one resolution):
///
/// | align            | Ltr window      | Rtl window      |
/// |------------------|-----------------|-----------------|
/// | `Start`          | `0` (left)      | `right`         |
/// | `End`            | `right`         | `0` (left)      |
/// | `Center`         | `min(slack / 2, right)` | `min(slack / 2, right)` |
/// | `Justify`†       | as `Start`      | as `Start`      |
///
/// † A single line cannot justify, so `Justify` degrades to `Start`. Any future
/// `#[non_exhaustive]` variant likewise falls back to `Start`.
pub(crate) fn single_line_align_offset(
    para: &LaidOutParagraph,
    content_width: f32,
    align: openapp_style::TextAlign,
    direction: openapp_geo::LayoutDirection,
    caret_width: f32,
) -> f32 {
    align_offset_for_ink(
        para.intrinsic_size().width,
        content_width,
        align,
        direction,
        caret_width,
    )
}

/// [`single_line_align_offset`] for a line of `ink_width` — `0` is the EMPTY
/// line, where an empty field's caret stands.
pub(crate) fn align_offset_for_ink(
    ink_width: f32,
    content_width: f32,
    align: openapp_style::TextAlign,
    direction: openapp_geo::LayoutDirection,
    caret_width: f32,
) -> f32 {
    let slack = (content_width - ink_width).max(0.0);
    if slack <= 0.0 {
        return 0.0;
    }
    // Against the right edge the line leaves room for its caret.
    let right = (slack - caret_width).max(0.0);
    // w5-105a — the window's start.
    let start_off = crate::mirror::start_offset(direction, right);
    openapp_style::__private::TextAlignTable {
        start: start_off,
        // A centred line never comes closer to the right edge than a start
        // or end line does: the caret at its end keeps its room.
        center: (slack / 2.0).min(right),
        // `End` is the mirror of `Start`.
        end: right - start_off,
        // A single justified line is a start line.
        justify: start_off,
    }
    .pick(align)
}

/// The display map of the model at one revision under one fold.
struct CachedDisplay {
    revision: u64,
    fold: DisplayFold,
    map: Rc<DisplayMap>,
}

/// A field's shaped paragraph, and the [`DisplayMap`] between its model and
/// the display that paragraph is shaped from. Interior-mutable behind `&self`
/// (the widget `paint()` takes `&self`), mirroring `Text`'s
/// `cached_paragraph: RefCell<Option<…>>`.
///
/// **tt-3 — the one owner of the model↔display mapping.** The editor stamps
/// the fold it resolved ([`Self::stamp`]: at build against the root cascade,
/// then at every layout / geometry / paint pass against the live cascade), and
/// every consumer (the paint body, the hit-test, the `'static` caret / selection
/// / IME closures, which capture THIS handle) asks [`Self::display_map`] for the
/// map. The map is keyed on the model's revision and the fold, and built on
/// demand from the CURRENT model when either moved: between an edit and the
/// next paint, or before the first paint, a query maps the text the model holds
/// now, never a stale or assumed-identity display.
#[derive(Default)]
pub(crate) struct FieldParagraphCache {
    /// The fold, its display map and the paragraph shaped from it — ONE cell,
    /// so the three can only change together through the methods below.
    slot: RefCell<CacheState>,
    /// Where the last Up/Down move landed (model byte) and the x it aimed at,
    /// so a run of them keeps its column through shorter rows.
    pub(crate) vertical_goal: std::cell::Cell<Option<(usize, f32)>>,
}

/// The state behind [`FieldParagraphCache`].
#[derive(Default)]
struct CacheState {
    /// The fold the owner resolved last ([`editor_fold`]: masking wins).
    fold: DisplayFold,
    /// The case fold the owner resolved last, kept apart from the mask: the
    /// placeholder's fold ([`FieldParagraphCache::placeholder_display`]).
    transform: TextTransform,
    /// The display map of the model at one revision under [`Self::fold`].
    display: Option<CachedDisplay>,
    /// The last shaped paragraph and its fingerprint.
    paragraph: Option<CachedFieldParagraph>,
    /// Where the caret of an EMPTY field stands, relative to the
    /// painted paragraph's origin, while the paragraph is its placeholder: at
    /// the empty line's start (the window's), not at the placeholder's. `None`
    /// while the field shows its value. Stamped by the owner's paint
    /// ([`FieldParagraphCache::stamp_empty_line`]).
    empty_line_x: Option<f32>,
}

impl FieldParagraphCache {
    /// A cache whose owner shows its model under `masked` / `transform` (see
    /// [`Self::stamp`]) until it re-resolves.
    pub(crate) fn new(masked: bool, transform: TextTransform) -> Self {
        let cache = Self::default();
        cache.stamp(masked, transform);
        cache
    }

    /// Stamp what the owner resolved: whether it masks, and its case fold. The
    /// model shows under [`editor_fold`] (masking wins), the placeholder under
    /// the case fold alone ([`Self::placeholder_display`]) — ONE stamp, so the
    /// two can never disagree about the transform. A changed fold re-maps on
    /// the next [`Self::display_map`] query.
    pub(crate) fn stamp(&self, masked: bool, transform: TextTransform) {
        let mut slot = self.slot.borrow_mut();
        slot.fold = editor_fold(masked, transform);
        slot.transform = transform;
    }

    /// **placeholder-transform** — the display of the owner's placeholder: the
    /// stamped case fold (the same fold the model shows through, via the one
    /// `fold_case` behind [`DisplayFold::Case`]), NEVER the mask. A placeholder
    /// is a hint, not a secret, so a secure field shows it transformed like any
    /// label, never bulleted. It is not model text: nothing maps into it (no
    /// caret, selection or IME crosses it), so it needs the display only.
    pub(crate) fn placeholder_display<'a>(&self, placeholder: &'a str) -> Cow<'a, str> {
        self.slot.borrow().transform.apply(placeholder)
    }

    /// `true` for a secure (masked) field — the widgets' password policy key.
    pub(crate) fn masks(&self) -> bool {
        self.slot.borrow().fold == DisplayFold::Mask
    }

    /// The display map of `model`'s CURRENT text under the stamped fold: the
    /// memoized map when neither the model revision nor the fold moved, else a
    /// fresh one (built once per revision, then shared).
    pub(crate) fn display_map<M: TextModel>(&self, model: &SharedTextModel<M>) -> Rc<DisplayMap> {
        let revision = model.revision();
        let fold = {
            let slot = self.slot.borrow();
            if let Some(c) = slot.display.as_ref() {
                if c.revision == revision && c.fold == slot.fold {
                    return Rc::clone(&c.map);
                }
            }
            slot.fold
        };
        let map = {
            let m = model.borrow_untracked();
            Rc::new(DisplayMap::new(&m.text_slice(BytePos(0)..m.len()), fold))
        };
        self.slot.borrow_mut().display = Some(CachedDisplay {
            revision,
            fold,
            map: Rc::clone(&map),
        });
        map
    }

    /// Return the cached `Arc<LaidOutParagraph>` for `(content,
    /// discriminant, version, width_centipx, typography)`, rebuilding via
    /// `build` only on a key mismatch.
    ///
    /// `build` receives the same `content` and produces the exact
    /// `LaidOutParagraph` the pre-cache code shaped — the cache is a pure
    /// memo over it. The returned `Arc` is what the caller both draws
    /// (coerced to `Arc<dyn Paragraph>`) and measures off (`&**arc`).
    ///
    /// `typography` MUST describe exactly what `build` shapes with — it is the
    /// caller's declaration of the resolved style, and a key that under-reports
    /// it (e.g. omitting the font size) serves a stale paragraph at the old
    /// size. A caller still shaping through `TextStyle::plain` at a constant
    /// size passes [`TypographyKey::plain`].
    pub(crate) fn get_or_build(
        &self,
        content: &str,
        discriminant: u64,
        version: u64,
        width_centipx: u32,
        typography: &TypographyKey,
        build: impl FnOnce() -> LaidOutParagraph,
    ) -> Arc<LaidOutParagraph> {
        self.get_or_build_keyed(
            content,
            || ShapedText::Owned(content.to_owned()),
            discriminant,
            version,
            width_centipx,
            typography,
            build,
        )
    }

    /// [`Self::get_or_build`] for a paragraph shaped from `map`'s display: the
    /// entry keys on the map itself (an `Rc` clone), so the per-edit rebuild
    /// copies no text beyond the map the edit already built.
    pub(crate) fn get_or_build_display(
        &self,
        map: &Rc<DisplayMap>,
        discriminant: u64,
        version: u64,
        width_centipx: u32,
        typography: &TypographyKey,
        build: impl FnOnce() -> LaidOutParagraph,
    ) -> Arc<LaidOutParagraph> {
        self.get_or_build_keyed(
            map.display(),
            || ShapedText::Display(Rc::clone(map)),
            discriminant,
            version,
            width_centipx,
            typography,
            build,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn get_or_build_keyed(
        &self,
        content: &str,
        key: impl FnOnce() -> ShapedText,
        discriminant: u64,
        version: u64,
        width_centipx: u32,
        typography: &TypographyKey,
        build: impl FnOnce() -> LaidOutParagraph,
    ) -> Arc<LaidOutParagraph> {
        let needs_rebuild = match self.slot.borrow().paragraph.as_ref() {
            Some(c) => {
                c.discriminant != discriminant
                    || c.version != version
                    || c.width_centipx != width_centipx
                    // The typography is a rendering INPUT: a size / family /
                    // weight / style / align change alters the ink without
                    // moving `content` or `version`, so it must participate in
                    // the rebuild decision.
                    || c.typography != *typography
                    || c.content.as_str() != content
            }
            None => true,
        };
        // No borrow is held while `build` shapes: it may read the cache (the
        // display map, the fold) without a re-entrant borrow.
        if needs_rebuild {
            // The `Arc<LaidOutParagraph>` intentionally holds a
            // `!Send + !Sync` value (`LaidOutParagraph` wraps Skia
            // textlayout state, not thread-safe per ARCH §13.1). The
            // painter-side `PaintCache` and `Text`'s widget cache both store
            // `Arc<dyn Paragraph>` with the same suppression.
            #[allow(clippy::arc_with_non_send_sync)]
            let paragraph = Arc::new(build());
            self.slot.borrow_mut().paragraph = Some(CachedFieldParagraph {
                content: key(),
                discriminant,
                version,
                width_centipx,
                typography: typography.clone(),
                paragraph: Arc::clone(&paragraph),
            });
            return paragraph;
        }
        Arc::clone(
            &self
                .slot
                .borrow()
                .paragraph
                .as_ref()
                .expect("an unchanged key means a populated slot")
                .paragraph,
        )
    }

    /// Reuse a plain paragraph's geometry when content, width and shaping are
    /// unchanged. Ink and placeholder mode do not change its first baseline;
    /// styled runs require their version and do not use this plain projection.
    pub(crate) fn geometry_paragraph(
        &self,
        content: &str,
        width: u32,
        typography: &TypographyKey,
    ) -> Option<Arc<LaidOutParagraph>> {
        let state = self.slot.borrow();
        state
            .paragraph
            .as_ref()
            .filter(|cached| {
                cached.version == 0
                    && cached.width_centipx == width
                    && cached.typography == *typography
                    && cached.content.as_str() == content
            })
            .map(|cached| Arc::clone(&cached.paragraph))
    }

    /// The caret x (paragraph-local) at DISPLAY byte `display_byte` of `para`,
    /// clamped to its text: `caret_rect`, or for a masked field the right edge
    /// of the bullets before it. The ONE x the drawn caret, the blink sliver,
    /// the IME anchor and the single-line scroll-to-caret all read.
    ///
    /// At `affinity` — the caret's placement (an Upstream caret
    /// stands at the trailing edge of the character before the byte).
    pub(crate) fn caret_x(
        &self,
        para: &LaidOutParagraph,
        display_byte: BytePos,
        affinity: openapp_text::Affinity,
    ) -> f32 {
        // w5-105a: an empty field's caret stands at its empty line's start,
        // whatever its placeholder's place.
        if let Some(x) = self.slot.borrow().empty_line_x {
            return x;
        }
        // w5-134: one geometry for the value and the bullets — the bullet
        // paragraph takes the window's direction (its text has no strong
        // character), so its caret is the engine's caret too.
        let clamped = display_byte.0.min(para.text_byte_len());
        para.caret_rect_at(BytePos(clamped), affinity).origin.x
    }

    /// Stamp where an empty field's caret stands relative to the
    /// painted (placeholder) paragraph's origin, or `None` while the field
    /// shows its value — [`Self::caret_x`] answers it for every caret reader
    /// (the painted caret, the blink sliver, the IME anchor).
    pub(crate) fn stamp_empty_line(&self, x: Option<f32>) {
        self.slot.borrow_mut().empty_line_x = x;
    }

    /// Read-only peek at the LAST-shaped paragraph — the EXACT value the
    /// painter just drew (`get_or_build` populated it this frame). Returns
    /// `None` before the first paint (a cold-focus field that has not yet been
    /// laid out).
    ///
    /// The `CaretView::local_rect` resolver (read by the blink-damage path and
    /// the IME candidate-window publisher) uses this to measure the caret x off
    /// the same paragraph the painter used (zero re-shape, no drift between the
    /// drawn caret ink and the damaged caret rect — the caret-x correctness fix).
    pub(crate) fn peek(&self) -> Option<Arc<LaidOutParagraph>> {
        self.slot
            .borrow()
            .paragraph
            .as_ref()
            .map(|c| Arc::clone(&c.paragraph))
    }
}

/// The caret bar's widget-local rect at `caret_byte`; when `line_aware` is `true` the caret is
/// framed to its own visual LINE BOX (top + advance) via
/// [`openapp_text::LaidOutParagraph::line_box_for_byte`], so a multi-line
/// editor's caret / blink-damage sliver tracks the caret's line AND spans
/// exactly that line's height instead of pinning to line 1 with a fixed
/// `1.4em` bar that hangs into the next line.
///
/// The single-line fields (`TextField`, `RichTextField`) pass `line_aware =
/// false` and are byte-identical to the pre-line-break behavior: the y stays at
/// `padding_top` and the height stays the passed `caret_height` (`1.4em`). The
/// masked path (bullet-paragraph, always single-line) likewise keeps
/// `padding_top` + `caret_height`. `TextArea` passes `line_aware = true` so the
/// sliver folds the line box.
///
/// **Paint<->damage coherence.** The `TextArea` paint site computes the caret
/// rect from the SAME `line_box_for_byte` line box (see
/// `text_area.rs::TextArea::paint`), so the drawn caret and this blink-damage
/// sliver share one geometry — a diverging height would leave stale caret
/// pixels under partial repaint.
#[allow(clippy::too_many_arguments)]
pub(crate) fn caret_sliver_local_lined(
    cache: &FieldParagraphCache,
    caret_byte: BytePos,
    affinity: openapp_text::Affinity,
    padding_left: f32,
    padding_top: f32,
    caret_width: f32,
    caret_height: f32,
    line_aware: bool,
) -> Option<Rect<Local>> {
    let para = cache.peek()?;
    let clamped = BytePos(caret_byte.0.min(para.text_byte_len()));
    let (glyph_x, glyph_y, height) = if cache.masks() {
        // Masked: the bullet paragraph (secure fields are single-line — the
        // caret y stays at `padding_top`, the height the passed `caret_height`).
        (
            para.caret_rect_at(clamped, affinity).origin.x,
            0.0,
            caret_height,
        )
    } else {
        // w5-141b1: the caret's placement (its row too, at a soft wrap).
        let r = para.caret_rect_at(clamped, affinity);
        if line_aware {
            // Frame to the visual line box: top + advance. This spans the
            // caret's own line exactly, regardless of the neighbouring
            // glyph's tight-box height. Fall back to the caret-rect line
            // origin + passed height on an unshaped/fontless host.
            match para.line_box_for_byte_at(clamped, affinity) {
                Some((top, adv)) => (r.origin.x, top, adv),
                None => (r.origin.x, r.origin.y, caret_height),
            }
        } else {
            (r.origin.x, 0.0, caret_height)
        }
    };
    // w5-105a: an empty field's caret stands at its empty line's start — the
    // one answer [`FieldParagraphCache::caret_x`] gives every caret reader.
    let glyph_x = cache.slot.borrow().empty_line_x.unwrap_or(glyph_x);
    Some(Rect::new(
        padding_left + glyph_x,
        padding_top + glyph_y,
        caret_width,
        height,
    ))
}

#[cfg(test)]
mod caret_sliver_tests {
    use super::*;
    use openapp_paint::Color;
    use openapp_text::LaidOutParagraph;

    const FONT: f32 = 16.0;
    const PAD_L: f32 = 6.0;
    const PAD_T: f32 = 4.0;
    const CW: f32 = 2.0;
    const CH: f32 = 22.0;

    /// Build a `FieldParagraphCache` and prime it (one `get_or_build` =>
    /// `peek()` is `Some`) with a `from_simple_string` paragraph of `text`.
    fn primed_cache(text: &str) -> FieldParagraphCache {
        let cache = FieldParagraphCache::default();
        let built = cache.get_or_build(
            text,
            0,
            0,
            width_centipx(f32::INFINITY),
            &TypographyKey::plain(FONT),
            || {
                LaidOutParagraph::from_simple_string(
                    text,
                    FONT,
                    Color::from_rgba_u32(0x000000ff),
                    openapp_geo::LayoutDirection::Ltr,
                )
            },
        );
        // Sanity: the cache primed (peek is Some) and the byte length matches.
        assert_eq!(built.text_byte_len(), text.len());
        cache
    }

    /// **SSOT property — `caret_sliver_local_lined` (single-line, non-password) returns EXACTLY
    /// the cached paragraph's `caret_rect` x, offset by padding.**
    ///
    /// A known string "hello world" with the caret after "hello" (byte 5). The
    /// fn must report `origin.x == PAD_L + para.caret_rect(BytePos(5)).origin.x`
    /// — the same caret-x the paint path draws. We compare against the direct
    /// `caret_rect` call (not a hardcoded pixel, which depends on the font) so
    /// the test pins the DELEGATION, the single source of truth.
    ///
    /// **Mutation check:** breaking the x (e.g. hardcoding
    /// `glyph_x = 0`) flips the x-equality assert RED.
    #[test]
    fn caret_sliver_local_matches_caret_rect_x() {
        let text = "hello world";
        let cache = primed_cache(text);
        let byte = BytePos(5); // after "hello"

        let para = cache.peek().expect("primed");
        let expected_x = para.caret_rect(byte).origin.x;
        // A non-trivial string: the caret-x after 5 glyphs is well right of 0,
        // so a left-edge-pinned bug (glyph_x = 0) is genuinely distinguished.
        assert!(
            expected_x > 1.0,
            "fixture sanity: caret-x after 'hello' must be > 0 (got {expected_x})"
        );

        let sliver = caret_sliver_local_lined(
            &cache,
            byte,
            openapp_text::Affinity::Downstream,
            PAD_L,
            PAD_T,
            CW,
            CH,
            false,
        )
        .expect("primed cache => Some");
        assert_eq!(
            sliver.origin.x,
            PAD_L + expected_x,
            "caret x = padding_left + paragraph caret_rect x (one source of truth)"
        );
        assert_eq!(sliver.origin.y, PAD_T, "caret y = padding_top");
        assert_eq!(sliver.size.width, CW, "caret width = caret_width param");
        assert_eq!(sliver.size.height, CH, "caret height = caret_height param");
    }

    /// **The byte clamp — a caret byte PAST the cached paragraph's length is
    /// clamped to `text_byte_len`, NOT fed raw to `caret_rect` (which
    /// debug-asserts on overflow).**
    ///
    /// This is the IME / mid-edit skew guard: the fn may run with a caret byte
    /// indexing newer text than the last-painted paragraph holds. The result
    /// must equal the end-of-text caret rect (clamped), and must NOT panic.
    ///
    /// **Mutation check:** dropping the `.min(text_byte_len())`
    /// clamp makes this test PANIC (debug-assert in `caret_rect`).
    #[test]
    fn caret_sliver_local_clamps_overlong_byte() {
        let text = "abc"; // len 3
        let cache = primed_cache(text);
        let para = cache.peek().expect("primed");
        let len = para.text_byte_len();

        // A byte well past the end — would debug-assert in caret_rect if unclamped.
        let overlong = BytePos(len + 10);
        let clamped_expected = para.caret_rect(BytePos(len)).origin.x;

        let sliver = caret_sliver_local_lined(
            &cache,
            overlong,
            openapp_text::Affinity::Downstream,
            PAD_L,
            PAD_T,
            CW,
            CH,
            false,
        )
        .expect("primed cache => Some");
        assert_eq!(
            sliver.origin.x,
            PAD_L + clamped_expected,
            "overlong caret byte clamps to text_byte_len (end-of-text caret x), no panic"
        );
    }

    /// **Masked path — a masked cache measures the DISPLAY byte on the bullet
    /// paragraph's own geometry**: after two of three bullets the caret stands
    /// at the bullet paragraph's `caret_rect`, which in this left-to-right
    /// paragraph is the right edge of the two bullets before it (`0` before the
    /// first).
    #[test]
    fn caret_sliver_local_masked_measures_the_bullets_before_the_caret() {
        let bullets = "\u{2022}\u{2022}\u{2022}";
        let cache = primed_cache(bullets);
        cache.stamp(true, TextTransform::None);
        let para = cache.peek().expect("primed");
        let two = 2 * '\u{2022}'.len_utf8();
        let edge = para
            .selection_rects(0..two)
            .iter()
            .map(|r| r.origin.x + r.size.width)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(edge > 1.0, "fixture sanity: two bullets have width");
        let sliver = caret_sliver_local_lined(
            &cache,
            BytePos(two),
            openapp_text::Affinity::Downstream,
            PAD_L,
            PAD_T,
            CW,
            CH,
            false,
        )
        .expect("primed cache => Some");
        assert_eq!(
            sliver.origin.x,
            PAD_L + para.caret_rect(BytePos(two)).origin.x
        );
        assert!(
            (sliver.origin.x - (PAD_L + edge)).abs() < 0.5,
            "a left-to-right bullet paragraph: the caret at the right edge of the bullets before it"
        );
        let start = caret_sliver_local_lined(
            &cache,
            BytePos(0),
            openapp_text::Affinity::Downstream,
            PAD_L,
            PAD_T,
            CW,
            CH,
            false,
        )
        .expect("primed cache => Some");
        assert!(
            (start.origin.x - PAD_L).abs() < 0.5,
            "before the first bullet the caret sits at 0"
        );
    }

    /// **A font-size change at the SAME (content, version, width) MUST rebuild
    /// — and the rebuilt paragraph must genuinely be the bigger one.**
    ///
    /// The headline reason [`TypographyKey`] exists. Pre-key, the same
    /// `(content, discriminant, version, width)` was a cache HIT, so a field
    /// whose resolved size changed (a `.font_size(..)` override, a themed body
    /// size, or — the live user-facing path — an accessibility `text_scale`
    /// write) kept painting the paragraph shaped at the PREVIOUS size.
    ///
    /// Two independent assertions, because either alone is band-aidable:
    /// 1. the rebuild COUNT rises (the key discriminated), and
    /// 2. the 24pt paragraph MEASURES wider than the 14pt one (the rebuilt
    ///    value is the right one — a rebuild that re-shaped at 14pt would pass
    ///    (1) and fail (2)).
    ///
    /// The geometry compare is an ORDERING (`caret_rect` at end-of-text), never
    /// a hardcoded pixel: the advance is font-dependent, the ordering is not.
    ///
    /// **Mutation check:** delete `|| c.typography != *typography` from
    /// `get_or_build`'s `needs_rebuild` → both assertions flip RED
    /// (`rebuilds == 1` and `big == small`).
    #[test]
    fn font_size_change_busts_the_cache() {
        let cache = FieldParagraphCache::default();
        let text = "wide sample text";
        let w = width_centipx(f32::INFINITY);
        let end = BytePos(text.len());
        let mut rebuilds = 0_u32;

        let shape = |size: f32, rebuilds: &mut u32| {
            cache.get_or_build(text, 0, 0, w, &TypographyKey::plain(size), || {
                *rebuilds += 1;
                LaidOutParagraph::from_simple_string(
                    text,
                    size,
                    Color::from_rgba_u32(0x000000ff),
                    openapp_geo::LayoutDirection::Ltr,
                )
            })
        };

        let small = shape(14.0, &mut rebuilds);
        assert_eq!(rebuilds, 1, "cold cache must build once");

        // Identical key ⇒ a HIT (the cache is still a real memo).
        let small_again = shape(14.0, &mut rebuilds);
        assert_eq!(
            rebuilds, 1,
            "an unchanged size at the same (content, version, width) must stay a \
             cache HIT — the typography key must not defeat the memo"
        );
        assert!(
            Arc::ptr_eq(&small, &small_again),
            "a cache hit must return the SAME Arc (the painter and the caret \
             measurement share one paragraph)"
        );

        // ONLY the size differs ⇒ MISS.
        let big = shape(24.0, &mut rebuilds);
        assert_eq!(
            rebuilds, 2,
            "a font-size change at the SAME (content, version, width) MUST \
             rebuild — otherwise the field paints the paragraph shaped at the \
             previous size (the stale-serve defect)"
        );

        let small_x = small.caret_rect(end).origin.x;
        let big_x = big.caret_rect(end).origin.x;
        assert!(
            big_x > small_x,
            "the rebuilt 24pt paragraph must MEASURE wider than the 14pt one \
             (end-of-text caret x {big_x} vs {small_x}). Equal x means the \
             rebuild re-shaped at the stale size — the count alone would not \
             have caught it."
        );
    }

    /// **A font-family change busts the cache.**
    ///
    /// The family is the one input that CANNOT pack into the opaque `u64`
    /// `discriminant` (it is a `String` and the `u64` already carries a 32-bit
    /// color), so it is the input most likely to be silently dropped by a
    /// future edit that "simplifies" the key back into the bitfield. This pins
    /// it independently of the size.
    ///
    /// **Mutation check:** omit the family from
    /// `ShapingKey` (or stop comparing the canonical key) → `rebuilds` stays `1` and the
    /// assertion flips RED.
    #[test]
    fn font_family_change_busts_the_cache() {
        let cache = FieldParagraphCache::default();
        let text = "wide sample text";
        let w = width_centipx(f32::INFINITY);
        let mut rebuilds = 0_u32;

        // Everything EXCEPT the family is held identical — same size, weight,
        // style, align, and the same (content, discriminant, version, width).
        let key_default = TypographyKey::plain(FONT);
        let mut style = openapp_text::TextStyle::plain(FONT, Color::default());
        style.font_family = String::from("Georgia");
        let key_named = TypographyKey {
            shaping: openapp_text::ShapingKey::new(
                &style,
                &openapp_text::ParagraphOptions::default(),
                openapp_geo::LayoutDirection::Ltr,
            ),
            ..TypographyKey::plain(FONT)
        };

        let shape = |key: &TypographyKey, rebuilds: &mut u32| {
            cache.get_or_build(text, 0, 0, w, key, || {
                *rebuilds += 1;
                LaidOutParagraph::from_simple_string(
                    text,
                    FONT,
                    Color::from_rgba_u32(0x000000ff),
                    openapp_geo::LayoutDirection::Ltr,
                )
            })
        };

        let _ = shape(&key_default, &mut rebuilds);
        assert_eq!(rebuilds, 1, "cold cache must build once");
        let _ = shape(&key_named, &mut rebuilds);
        assert_eq!(
            rebuilds, 2,
            "a font-FAMILY change at an otherwise identical key MUST rebuild. \
             The family cannot pack into the u64 discriminant, so it lives as an \
             owned family compare in ShapingKey; dropping it serves a \
             paragraph shaped in the previous face."
        );
        // And back to the default family ⇒ a third rebuild (the key is not
        // sticky / one-way).
        let _ = shape(&key_default, &mut rebuilds);
        assert_eq!(
            rebuilds, 3,
            "reverting the family must rebuild too — the compare is symmetric"
        );
    }

    /// **A letter-spacing change busts the cache.**
    ///
    /// `letter_spacing` re-advances the laid-out glyphs WITHOUT moving `content`
    /// / `version` / `width`, so — like `font_size` and `font_family` — it must
    /// participate in the rebuild decision or the field serves a paragraph
    /// shaped at the previous spacing. It cannot pack into the opaque `u64`
    /// `discriminant` (that already carries a 32-bit color), so it lives as a
    /// exact spacing input in [`openapp_text::ShapingKey`].
    ///
    /// **Mutation check:** omit letter spacing from `ShapingKey` or stop
    /// comparing the canonical key → `rebuilds` stays `1` and the arm is RED.
    /// Word spacing follows the same key mechanism.
    #[test]
    fn letter_spacing_change_busts_the_cache() {
        let cache = FieldParagraphCache::default();
        let text = "wide sample text";
        let w = width_centipx(f32::INFINITY);
        let mut rebuilds = 0_u32;

        // Everything EXCEPT letter_spacing held identical — same size, weight,
        // style, align, family, and the same (content, discriminant, version,
        // width).
        let key_default = TypographyKey::plain(FONT);
        let mut style = openapp_text::TextStyle::plain(FONT, Color::default());
        style.letter_spacing = 2.5;
        let key_spaced = TypographyKey {
            shaping: openapp_text::ShapingKey::new(
                &style,
                &openapp_text::ParagraphOptions::default(),
                openapp_geo::LayoutDirection::Ltr,
            ),
            ..TypographyKey::plain(FONT)
        };

        let shape = |key: &TypographyKey, rebuilds: &mut u32| {
            cache.get_or_build(text, 0, 0, w, key, || {
                *rebuilds += 1;
                LaidOutParagraph::from_simple_string(
                    text,
                    FONT,
                    Color::from_rgba_u32(0x000000ff),
                    openapp_geo::LayoutDirection::Ltr,
                )
            })
        };

        let _ = shape(&key_default, &mut rebuilds);
        assert_eq!(rebuilds, 1, "cold cache must build once");
        let _ = shape(&key_spaced, &mut rebuilds);
        assert_eq!(
            rebuilds, 2,
            "a letter-spacing change at an otherwise identical key MUST rebuild. \
             It re-advances the ink without moving content/version/width, so it \
             lives in the canonical ShapingKey; dropping it serves a paragraph \
             shaped at the previous spacing."
        );
        // Back to identity spacing ⇒ a third rebuild (the compare is symmetric).
        let _ = shape(&key_default, &mut rebuilds);
        assert_eq!(
            rebuilds, 3,
            "reverting the spacing must rebuild too — the compare is symmetric"
        );
    }

    /// **A text-decoration change busts the cache.** Same discipline as
    /// `letter_spacing_change_busts_the_cache`: the decoration alters the shaped
    /// paragraph without moving `content`, so it rides
    /// the canonical [`openapp_text::ShapingKey`].
    #[test]
    fn decoration_change_busts_the_cache() {
        let cache = FieldParagraphCache::default();
        let text = "wide sample text";
        let w = width_centipx(f32::INFINITY);
        let mut rebuilds = 0_u32;

        let key_none = TypographyKey::plain(FONT);
        let mut style = openapp_text::TextStyle::plain(FONT, Color::default());
        style.decoration = openapp_text::TextDecoration::Underline;
        let key_underline = TypographyKey {
            shaping: openapp_text::ShapingKey::new(
                &style,
                &openapp_text::ParagraphOptions::default(),
                openapp_geo::LayoutDirection::Ltr,
            ),
            ..TypographyKey::plain(FONT)
        };

        let shape = |key: &TypographyKey, rebuilds: &mut u32| {
            cache.get_or_build(text, 0, 0, w, key, || {
                *rebuilds += 1;
                LaidOutParagraph::from_simple_string(
                    text,
                    FONT,
                    Color::from_rgba_u32(0x000000ff),
                    openapp_geo::LayoutDirection::Ltr,
                )
            })
        };

        let _ = shape(&key_none, &mut rebuilds);
        assert_eq!(rebuilds, 1, "cold cache must build once");
        let _ = shape(&key_underline, &mut rebuilds);
        assert_eq!(
            rebuilds, 2,
            "a decoration change at an otherwise identical key MUST rebuild"
        );
    }

    /// **Cold cache (un-painted field) => `None`.** `peek()` is `None` before
    /// the first `get_or_build`, so the fn honestly reports "no laid-out
    /// paragraph yet" rather than fabricating a rect.
    #[test]
    fn caret_sliver_local_cold_cache_is_none() {
        let cache = FieldParagraphCache::default();
        assert!(
            caret_sliver_local_lined(
                &cache,
                BytePos(0),
                openapp_text::Affinity::Downstream,
                PAD_L,
                PAD_T,
                CW,
                CH,
                false
            )
            .is_none(),
            "an un-painted (cold) cache yields None"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// api-harden3 (text-offsets) — degenerate-width totality of the cache-key width
// quantizer + styled-cache hit/bust behavior. `width_centipx` is pure compute
// (no skia) → its proptests are miri-viable; the `get_or_build` hit/bust test
// shapes a real `LaidOutParagraph` (skia FFI) so is nextest-only.
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod apih3_width_and_cache {
    use super::*;
    use proptest::prelude::*;

    fn any_width() -> impl Strategy<Value = f32> {
        prop_oneof![
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(0.0f32),
            Just(0.5f32),
            Just(-1.0f32),
            Just(1.0e30f32),
            (-1.0e6f32..1.0e6f32),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// `width_centipx` is total for ANY width — a `0`, `0.5`, huge, negative,
        /// NaN or `+Inf` field width (from a degenerate layout / an unbounded
        /// single-line shape) must never panic and must produce a well-formed key.
        #[test]
        fn width_centipx_is_total(w in any_width()) {
            let key = width_centipx(w);
            if w.is_infinite() && w > 0.0 {
                // `+Inf` is the sentinel single-line shape width → the max key.
                prop_assert_eq!(key, u32::MAX);
            } else if w.is_finite() {
                // Every FINITE width stays strictly below the infinity sentinel,
                // so a finite huge width can never collide with the `+Inf` key.
                prop_assert!(key < u32::MAX, "finite width {} keyed {}", w, key);
                // Non-positive / NaN clamp to 0 (`max(0.0)`; `NaN.max(0.0)==0`).
                if w.is_nan() || w <= 0.0 {
                    prop_assert_eq!(key, 0, "non-positive width {} keyed {}", w, key);
                }
            }
        }

        /// Monotone: a wider finite non-negative field never yields a SMALLER
        /// cache-key bucket (so distinct widths cannot silently share a key in
        /// the wrong direction).
        #[test]
        fn width_centipx_is_monotone(a in 0.0f32..1.0e5, b in 0.0f32..1.0e5) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            prop_assert!(width_centipx(lo) <= width_centipx(hi));
        }
    }

    /// Exact-value pins for the degenerate widths the mandate calls out.
    #[test]
    fn width_centipx_degenerate_values() {
        assert_eq!(width_centipx(0.0), 0);
        assert_eq!(width_centipx(0.5), 50);
        assert_eq!(width_centipx(-3.0), 0);
        assert_eq!(width_centipx(f32::NAN), 0);
        assert_eq!(width_centipx(f32::INFINITY), u32::MAX);
    }

    // ── Styled-cache behavior: HIT on an identical key, BUST on any of
    // content / width / version / discriminant / typography (the "theme")
    // changing. Observes the build-closure invocation count (a `Cell`) + `Arc`
    // identity — band-aid-immune (no source-string inspection). ────────────
    use openapp_paint::Color;

    use openapp_text::LaidOutParagraph;
    use std::cell::Cell;

    const F: f32 = 15.0;

    fn build_para(text: &str) -> LaidOutParagraph {
        LaidOutParagraph::from_simple_string(
            text,
            F,
            Color::from_rgba_u32(0x000000ff),
            openapp_geo::LayoutDirection::Ltr,
        )
    }

    #[test]
    fn get_or_build_hits_and_busts_on_every_key_field() {
        let cache = FieldParagraphCache::default();
        let builds = Cell::new(0u32);
        let w = width_centipx(200.0);
        let typ = TypographyKey::plain(F);

        // Prime.
        let a1 = cache.get_or_build("hello", 7, 0, w, &typ, || {
            builds.set(builds.get() + 1);
            build_para("hello")
        });
        assert_eq!(builds.get(), 1, "first build shapes");

        // HIT — identical key: closure NOT invoked, same Arc.
        let a2 = cache.get_or_build("hello", 7, 0, w, &typ, || {
            builds.set(builds.get() + 1);
            build_para("hello")
        });
        assert_eq!(builds.get(), 1, "identical key must be a cache HIT");
        assert!(Arc::ptr_eq(&a1, &a2), "cache HIT must return the same Arc");

        // BUST — content differs (cache now holds "world" at key (7,0,w,typ)).
        let _ = cache.get_or_build("world", 7, 0, w, &typ, || {
            builds.set(builds.get() + 1);
            build_para("world")
        });
        assert_eq!(builds.get(), 2, "changed content must BUST");

        // HIT — re-request the exact "world" key just built: NO rebuild.
        let _ = cache.get_or_build("world", 7, 0, w, &typ, || {
            builds.set(builds.get() + 1);
            build_para("world")
        });
        assert_eq!(builds.get(), 2, "identical re-request must be a cache HIT");

        // BUST — width differs (only the width_centipx key field changes).
        let _ = cache.get_or_build("world", 7, 0, width_centipx(999.0), &typ, || {
            builds.set(builds.get() + 1);
            build_para("world")
        });
        assert_eq!(builds.get(), 3, "changed width must BUST");

        // BUST — typography (the "theme" size) differs.
        let big = TypographyKey::plain(40.0);
        let _ = cache.get_or_build("world", 7, 0, width_centipx(999.0), &big, || {
            builds.set(builds.get() + 1);
            build_para("world")
        });
        assert_eq!(builds.get(), 4, "changed typography must BUST");

        // BUST — version bump (a styled restyle over identical plaintext).
        let _ = cache.get_or_build("world", 7, 1, width_centipx(999.0), &big, || {
            builds.set(builds.get() + 1);
            build_para("world")
        });
        assert_eq!(builds.get(), 5, "bumped version must BUST");

        // BUST — discriminant (packed color / mode bits) differs.
        let _ = cache.get_or_build("world", 8, 1, width_centipx(999.0), &big, || {
            builds.set(builds.get() + 1);
            build_para("world")
        });
        assert_eq!(builds.get(), 6, "changed discriminant must BUST");
    }
}

/// The reserved single-line box and its shaped cap-band origin.
pub(crate) fn single_line_origins(
    paragraph: &dyn openapp_paint::Paragraph,
    size: openapp_geo::Size,
    padding: openapp_geo::Insets,
    line_height: f32,
    row_room: f32,
    alignment: crate::vertical_align::VerticalAlign,
) -> (f32, f32) {
    let full = (size.height - padding.top - padding.bottom).max(0.0);
    let room = row_room.min((full - line_height).max(0.0));
    let caret_y = padding.top + room * 0.5 + alignment.offset(full - room, line_height);
    let line = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
        0.0,
        caret_y,
        paragraph.intrinsic_size().width,
        line_height,
    );
    let glyph_y = openapp_paint::ParagraphPlacement::origin_in(
        paragraph,
        line,
        openapp_paint::TextBox::CapBand,
        openapp_geo::Alignment::CenterLeft,
    )
    .y;
    (caret_y, glyph_y)
}
