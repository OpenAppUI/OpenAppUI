//! `Paragraph` rendering contract.
//!
//! `openapp-paint`
//! owns the rendering CONTRACT (`Paragraph` trait — what callers can do
//! with a paragraph: read its size, paint it). The concrete shaper impl
//! lives in `openapp-text` (`LaidOutParagraph: Paragraph`). The
//! `openapp-text` shapers (multi-line, bidi, font fallback) all
//! implement `Paragraph`; Painter consumers never see the concrete type.
//!
//! ## Object safety
//!
//! `Paragraph` is object-safe so [`Painter::draw_paragraph`] can take a
//! `&dyn Paragraph` argument. Methods do not take generic parameters;
//! the trait surface mentions no foreign types.
//!
//! ## Foreign-type discipline
//!
//! Following the public API discipline,
//! the trait surface here MUST NOT mention any foreign types. Concrete
//! impls reach Skia (or any other backend) via the existing sanctioned
//! construction-only [`crate::ParagraphRecorder::native_text`] input. Its
//! OpenApp-owned sealed input admits only the backend's known shaped paragraph;
//! even the sealing contract exposes no foreign paragraph or canvas type.
//! No renderer callback reaches a receiving canvas.

use openapp_geo::space::{Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Size};
type Point = SpacePoint<Local>;
type Rect = SpaceRect<Local>;

/// Underline placement for uniformly decorated native paragraph content.
/// Ordinary strokes follow shaped advances; accounting modes use the supplied
/// content width. The application selects the mode, using the same font metrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParagraphUnderline {
    /// No underline.
    #[default]
    None,
    /// One stroke across the shaped line.
    Single,
    /// Two strokes across the shaped line.
    Double,
    /// One stroke across the cell's content width.
    SingleAccounting,
    /// Two strokes across the cell's content width.
    DoubleAccounting,
}
/// Uniform decorations painted from a paragraph's actual font metrics.
/// Unlike a single shaping decoration, underline mode and strikethrough are
/// independent. Accounting underlines span the supplied content box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParagraphDecorations {
    /// Underline mode; defaults to no underline.
    pub underline: ParagraphUnderline,
    /// Whether to paint one independent strikethrough stroke.
    pub strikethrough: bool,
}
/// Font-derived decoration geometry for a shaped visual line, before placement.
/// Baseline-relative offsets and thicknesses come from that line's actual font
/// metrics and feed the shared stroke placement alongside its advance bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ParagraphDecorationLine {
    /// Left edge relative to the paragraph origin.
    pub left: f32,
    /// Shaped line advance width.
    pub width: f32,
    /// Baseline relative to the paragraph origin.
    pub baseline: f32,
    /// Underline offset below the baseline.
    pub underline_position: f32,
    /// Underline stroke thickness.
    pub underline_thickness: f32,
    /// Strike offset relative to the baseline, usually negative.
    pub strike_position: f32,
    /// Strike stroke thickness.
    pub strike_thickness: f32,
}
/// Resolve finite decoration strokes in committed coordinates.
/// Accounting modes use the content width; ordinary modes follow the shaped line.
/// A double underline leaves strikethrough as a separate single stroke.
pub fn paragraph_decoration_rects(
    lines: &[ParagraphDecorationLine],
    underline: ParagraphUnderline,
    strike: bool,
    origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    content: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let mut out = Vec::new();
    let content_right = content.origin.x + content.size.width;
    if !content_right.is_finite() || content.size.width <= 0. {
        return out;
    }
    for line in lines.iter().take(128) {
        if ![
            line.left,
            line.width,
            line.baseline,
            origin.x,
            origin.y,
            content.origin.x,
            content.size.width,
        ]
        .iter()
        .all(|n| n.is_finite())
            || line.width < 0.
        {
            continue;
        }
        let text_left = origin.x + line.left;
        let text_right = text_left + line.width;
        if !text_left.is_finite() || !text_right.is_finite() {
            continue;
        }
        let accounting = matches!(
            underline,
            ParagraphUnderline::SingleAccounting | ParagraphUnderline::DoubleAccounting
        );
        let mut add = |left: f32, right: f32, offset: f32, thickness: f32| {
            if !offset.is_finite() || !thickness.is_finite() || thickness <= 0. {
                return;
            }
            let left = left.max(content.origin.x);
            let right = right.min(content.origin.x + content.size.width);
            let y = origin.y + line.baseline + offset;
            if right > left && (y - thickness / 2.).is_finite() && (right - left).is_finite() {
                out.push(openapp_geo::space::Rect::new(
                    left,
                    y - thickness / 2.,
                    right - left,
                    thickness,
                ));
            }
        };
        if underline != ParagraphUnderline::None {
            let (left, right) = if accounting {
                (content.origin.x, content.origin.x + content.size.width)
            } else {
                (text_left, text_right)
            };
            add(
                left,
                right,
                line.underline_position,
                line.underline_thickness,
            );
            if matches!(
                underline,
                ParagraphUnderline::Double | ParagraphUnderline::DoubleAccounting
            ) {
                add(
                    left,
                    right,
                    line.underline_position + 2. * line.underline_thickness,
                    line.underline_thickness,
                );
            }
        }
        if strike {
            add(
                text_left,
                text_right,
                line.strike_position,
                line.strike_thickness,
            );
        }
    }
    out
}

/// The rendering contract for a laid-out paragraph.
///
/// Concrete shapers (`openapp_text::LaidOutParagraph`) implement
/// this trait; [`crate::Painter::draw_paragraph`] consumes it
/// polymorphically via `&dyn Paragraph`.
///
/// The `openapp-text` shapers (multi-line, bidi, font
/// fallback) all implement `Paragraph`; Painter consumers never see the
/// concrete type.
///
/// # Object safety
///
/// `Paragraph` is object-safe so `&dyn Paragraph` works. Methods do not
/// take generic parameters; foreign types stay off the trait surface.
///
/// # Construction-only rendering
///
/// Implementations declare local commands once through [`crate::ParagraphRecorder`]. The
/// immutable resource is replayed by the receiving painter; no user callback runs on a
/// live frame, and native shaped text enters only through its qualified
/// construction-time recording method.
///
/// Sealed (policy P2): its supertrait is `__private::ParagraphSeal`,
/// which only openapp-paint and openapp-text implement.
pub trait Paragraph: crate::__private::ParagraphSeal {
    /// Immutable font-derived geometry for decoration-capable visual lines.
    /// Shapers without this geometry return an empty slice.
    fn decoration_lines(&self) -> &[ParagraphDecorationLine] {
        &[]
    }

    /// Font-derived geometry for a paragraph-local vertical viewport.
    /// Shapers may include adjacent rows to retain decoration overhang at clips.
    /// The default uses the existing geometry; scrolling shapers should query
    /// the requested window rather than truncate to an initial line prefix.
    fn decoration_lines_for_viewport(
        &self,
        _top: f32,
        _bottom: f32,
    ) -> Vec<ParagraphDecorationLine> {
        self.decoration_lines().to_vec()
    }

    /// Freeze drawing on an isolated backend. Restricted contexts accept this
    /// data-only resource, never this trait's native backend callback. Shapers
    /// with immutable drawing state should cache the returned resource.
    fn recorded(&self) -> crate::RecordedParagraph {
        crate::RecordedParagraph::record(self)
    }

    /// Reports the laid-out paragraph's intrinsic size in logical pixels.
    ///
    /// `width` is the natural width the shaper produced (no wrapping was
    /// applied unless the impl chose to wrap); `height` is the total
    /// line-stack height. A single-line, single-style shaper
    /// returns the shaper's `(max_intrinsic_width, height)`.
    fn intrinsic_size(&self) -> Size;

    /// First shaped line's native alphabetic baseline from the paragraph top;
    /// absent without shaped text. This is the construction-time baseline,
    /// before line-stack rounding compensation in line metrics.
    fn first_baseline(&self) -> Option<f32> {
        None
    }

    /// Declare owned local drawing commands during resource construction.
    /// There is no receiving window, committed origin or native canvas here.
    fn record(&self, recorder: &mut crate::ParagraphRecorder);

    /// Returns a stable cache key for this paragraph's rendering
    /// inputs, or `None` if the implementation does not support
    /// caching.
    ///
    /// **Default impl returns `None`** (cache-bypass). Concrete impls
    /// that own their rendering inputs override this to return
    /// `Some(PaintCacheKey::new(text, font_family, font_size, color,
    /// max_width))`. `openapp_text::LaidOutParagraph` is the
    /// production override. Any impl that keeps the default (such as the
    /// test-only `NoopPainter`/`MockParagraph` impls) stays cache-bypass,
    /// so its paint goes through the cache-bypass branch in
    /// [`Painter::draw_paragraph_cached`](crate::Painter::draw_paragraph_cached)
    /// (which delegates to `paragraph.recorded()`).
    ///
    /// `Painter::draw_paragraph_cached` calls
    /// this once per cache-aware paint, hashes the result, and
    /// consults the cache.
    ///
    /// # Object safety
    ///
    /// The default impl + concrete return type
    /// ([`crate::PaintCacheKey`]) keep `Paragraph` object-safe — no
    /// generics, no `where Self: Sized`, no associated types. The
    /// trait stays `&dyn Paragraph`-callable from
    /// `Painter::draw_paragraph(&mut self, &dyn Paragraph, Point)`.
    fn cache_key(&self) -> Option<crate::PaintCacheKey> {
        None
    }

    /// **Outcome-trace surface.** Reports an approximate glyph
    /// count for this laid-out paragraph. Used by `Painter` impls (and
    /// by the `widget::paint` outcome-trace event in the widget
    /// runtime) to detect "silent text-render failure" — an empty
    /// paragraph painted in a slot expected to render content.
    ///
    /// **Default impl returns `0`** so non-Skia / no-op / test-stub
    /// impls don't have to provide a meaningful count.
    /// `openapp_text::LaidOutParagraph` overrides this with a count
    /// derived from its source text (`text.chars().count()`),
    /// approximating glyph count to within ligature tolerance — the
    /// threshold the outcome-trace ship-gate asserts is `> 0` so the
    /// approximation is sufficient.
    ///
    /// # Object safety
    ///
    /// Default impl + scalar return type keep `Paragraph` object-safe;
    /// the trait remains `&dyn Paragraph`-callable from
    /// `Painter::draw_paragraph`. Cost contract: `O(1)` for the
    /// default impl; `O(text.len())` worst case for impls that
    /// recompute on every call (the `openapp-text` impl caches via
    /// the source-text length stored on the struct, so it's `O(1)`).
    fn glyph_count(&self) -> u32 {
        0
    }

    /// **Optical text-box trim insets** — the leading (empty) space to trim
    /// off the TOP of the first line and the BOTTOM of the last line so the
    /// reported box hugs the text's cap-height→alphabetic-baseline band (the
    /// CSS `text-box-trim` / `text-box-edge: cap alphabetic` box).
    ///
    /// Returns `(top_trim, bottom_trim)` in logical px, both `>= 0`. A caller
    /// that trims the box by these insets AND paints the paragraph shifted up
    /// by `top_trim` makes the paragraph's cap band sit flush with the trimmed
    /// box — so vertically CENTERING a small leading glyph/bullet against the
    /// trimmed text aligns it to the text's optical (cap-band) center instead
    /// of the leading-inflated line-box center. See
    /// `openapp_widgets::Text::text_box_trim` for the consumer.
    ///
    /// **Default impl returns `(0.0, 0.0)`** (no trim) so non-text / no-op /
    /// stub impls stay untrimmed. Only the Skia
    /// `openapp_text::LaidOutParagraph` computes real insets from its first
    /// line's font + line metrics; the `not(skia)` stub inherits this default,
    /// so `text_box_trim` is a no-op there (compile-parity, no panic).
    ///
    /// # Object safety
    ///
    /// Default impl + scalar tuple return keep `Paragraph` object-safe — no
    /// generics, no associated types — so the trait stays `&dyn Paragraph`-
    /// callable, and the insets are reachable off the `Arc<dyn Paragraph>` the
    /// paint cache holds.
    fn text_box_trim_insets(&self) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// **The ink box** — the tight bounds of the glyph OUTLINES this paragraph
    /// paints, in its own coordinates (the origin is the point
    /// [`crate::Painter::draw_paragraph`] draws at; anti-aliasing fringe excluded).
    ///
    /// Not the ADVANCE box ([`Self::intrinsic_size`]: glyph advances by line
    /// height — side bearings and the ascent / descent space included), and
    /// not the CAP band ([`Self::text_box_trim_insets`]: a font metric, the
    /// same for "1" and "8"). Centre THIS to put what the eye sees on a point:
    /// a glyph in a disc (a badge count), an icon-like label.
    ///
    /// Always finite. A paragraph with no ink — empty, or only spaces — is the
    /// zero rect at the origin.
    ///
    /// **Default impl: the advance box** (`(0, 0)` + [`Self::intrinsic_size`],
    /// non-finite or negative extents clamped to 0), so a stub / mock paragraph
    /// centres by advance exactly as before. The Skia
    /// `openapp_text::LaidOutParagraph` measures the real outlines.
    ///
    /// # Object safety
    ///
    /// The fixed `Rect<Local>` return keeps `Paragraph` object-safe. Metrics
    /// are relative to the paragraph origin; painting still takes a separate
    /// Committed origin. Reading metrics cannot perform that placement.
    ///
    /// ```
    /// use openapp_geo::space::{Local, Rect};
    /// fn metric(paragraph: &dyn openapp_paint::Paragraph) -> Rect<Local> {
    ///     paragraph.ink_bounds()
    /// }
    /// ```
    /// ```compile_fail
    /// use openapp_geo::space::{Committed, Rect};
    /// fn misplaced(paragraph: &dyn openapp_paint::Paragraph) -> Rect<Committed> {
    ///     paragraph.ink_bounds()
    /// }
    /// ```
    fn ink_bounds(&self) -> Rect {
        advance_box(self.intrinsic_size())
    }
}

/// The advance box of a paragraph of `size` at the origin, extents clamped to
/// finite non-negative values — the [`Paragraph::ink_bounds`] default.
fn advance_box(size: Size) -> Rect {
    let extent = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    Rect {
        origin: Point::ZERO,
        size: Size {
            width: extent(size.width),
            height: extent(size.height),
        },
    }
}

/// **Which of a paragraph's three boxes is the one being placed** — the whole
/// centring decision a caller has to make.
///
/// The three differ by the slack they carry, which is why a label placed by the
/// wrong one rides visibly off centre:
///
/// ```text
///   ┌───────────────┐  ← line top          Advance: everything, including the
///   │      ·        │                      leading above the caps and the
///   ├──── HX8 ──────┤  ← cap top           descent below the baseline — so a
///   │               │  ← baseline          capital-only label centred by it
///   └───────────────┘  ← line bottom       sits HIGH by half the descent.
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextBox {
    /// The **advance box**: [`Paragraph::intrinsic_size`] — glyph advances by
    /// the line-height stack, side bearings and the ascent / descent space
    /// included. The box a layout reserves; rarely the box to centre.
    Advance,
    /// The **cap band** vertically ([`Paragraph::text_box_trim_insets`]: the
    /// first line's cap height down to the last line's alphabetic baseline),
    /// the **advance box** horizontally (side bearings are part of the type).
    /// The running-text default — what a reader perceives as the text's middle.
    CapBand,
    /// The **ink box** on both axes ([`Paragraph::ink_bounds`]): the outlines
    /// this particular string paints. A glyph used as a graphic — a count in a
    /// badge disc, initials in an avatar — where what the eye sees must sit on
    /// the centre, missing descender and uneven side bearings included.
    Ink,
}

/// **The ONE placement of a laid-out paragraph inside a layout area.**
///
/// Blanket-implemented for every [`Paragraph`], and deliberately NOT a method
/// on the trait: an impl cannot override it, so every caller in the workspace
/// gets the same answer from the same three boxes.
///
/// Replaces the hand-rolled `(area.height - something) * 0.5` a paint site used
/// to write, where `something` was the line box, the font size, or a constant
/// that no longer matched what the paragraph was shaped at.
pub trait ParagraphPlacement {
    /// The origin to draw this paragraph at so that its `text_box` lands at
    /// `alignment` inside `area`.
    ///
    /// # Direction
    ///
    /// `alignment` must be one of the nine PHYSICAL cardinals. A logical
    /// `Start*` / `End*` variant panics rather than silently meaning LTR — a
    /// paragraph has no base direction to resolve it against; resolve it at the
    /// call site with [`openapp_geo::Alignment::resolve_directed`] first.
    ///
    /// # Degenerate inputs
    ///
    /// Total: a non-finite or negative extent anywhere (an unmeasurable box, a
    /// stub impl, an infinite area) degrades to the advance box and to zero
    /// slack, never to a non-finite origin.
    fn origin_in<S>(
        &self,
        area: openapp_geo::space::Rect<S>,
        text_box: TextBox,
        alignment: Alignment,
    ) -> openapp_geo::space::Point<S>;
}

impl<P: Paragraph + ?Sized> ParagraphPlacement for P {
    fn origin_in<S>(
        &self,
        area: openapp_geo::space::Rect<S>,
        text_box: TextBox,
        alignment: Alignment,
    ) -> openapp_geo::space::Point<S> {
        assert!(
            !alignment.is_logical(),
            "Paragraph::origin_in takes a PHYSICAL alignment: {alignment:?} is logical and a \
             paragraph carries no base direction to resolve it against — resolve it at the call \
             site (Alignment::resolve_directed) and pass the cardinal it yields"
        );
        let advance = advance_box(self.intrinsic_size()).size;
        // `offset` is where the chosen box sits inside the paragraph's own
        // coordinates; the draw origin has to pull it back by that much.
        let (offset, size) = match text_box {
            TextBox::Advance => (Point::ZERO, advance),
            TextBox::CapBand => {
                let (top, bottom) = self.text_box_trim_insets();
                let (top, bottom) = if top.is_finite() && bottom.is_finite() {
                    (top.max(0.0), bottom.max(0.0))
                } else {
                    (0.0, 0.0)
                };
                (
                    Point::new(0.0, top),
                    Size {
                        width: advance.width,
                        height: (advance.height - top - bottom).max(0.0),
                    },
                )
            }
            TextBox::Ink => {
                let ink = self.ink_bounds();
                let finite = ink.origin.x.is_finite()
                    && ink.origin.y.is_finite()
                    && ink.size.width.is_finite()
                    && ink.size.height.is_finite();
                if finite {
                    (ink.origin, ink.size)
                } else {
                    (Point::ZERO, advance)
                }
            }
        };
        let slack = alignment.resolve(area.size, size);
        let axis = |origin: f32, slack: f32, offset: f32| {
            let origin = if origin.is_finite() { origin } else { 0.0 };
            let slack = if slack.is_finite() { slack } else { 0.0 };
            snap_to_text_grid(origin + slack - offset)
        };
        openapp_geo::space::Point::new(
            axis(area.origin.x, slack.x, offset.x),
            axis(area.origin.y, slack.y, offset.y),
        )
    }
}

/// The grid [`ParagraphPlacement::origin_in`] lands a paragraph origin on:
/// 1/64 px, the grid glyph advances are already on. A placed box sits within
/// half a step of the exact anchor.
pub const TEXT_GRID_STEP: f32 = 1.0 / 64.0;

/// Snap to [`TEXT_GRID_STEP`].
///
/// The rasteriser bins a glyph's position to a quarter pixel, so a centred
/// origin that lands exactly on a bin edge (an advance of 29.25 centred in a
/// whole-pixel cell does) paints in either bin depending on f32 noise from the
/// arithmetic that placed it. Moving the same widget by a whole pixel changes
/// that noise (`128.57 + 6.80` rounds to `135.375`, `278.57 + 6.80` to
/// `285.37497`), so its text would shift by a quarter pixel. On the grid,
/// every whole-pixel placement of a paragraph paints the same glyphs.
fn snap_to_text_grid(v: f32) -> f32 {
    let scaled = v / TEXT_GRID_STEP;
    if scaled.is_finite() {
        scaled.round() * TEXT_GRID_STEP
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sized(Size);
    impl crate::__private::ParagraphSeal for Sized {}
    impl Paragraph for Sized {
        fn intrinsic_size(&self) -> Size {
            self.0
        }
        fn record(&self, _: &mut crate::ParagraphRecorder) {}
    }

    /// A paragraph that reports all three boxes, the way the Skia shaper does:
    /// an advance box with leading above the caps and descent below the
    /// baseline, a cap band inside it, and the ink of a string that HAS a
    /// descender — so its ink reaches below the baseline and its three boxes
    /// are three genuinely different places to stand.
    struct Measured;
    impl Measured {
        const ADVANCE: Size = Size {
            width: 40.0,
            height: 20.0,
        };
        /// Leading above the caps, descent below the baseline: the cap band is
        /// `y ∈ [6, 16]`.
        const TRIM: (f32, f32) = (6.0, 4.0);
        /// Side bearings left and right, cap top down PAST the baseline.
        const INK: Rect = Rect {
            origin: Point::new(1.5, 6.0),
            size: Size {
                width: 35.0,
                height: 13.0,
            },
        };
    }
    impl crate::__private::ParagraphSeal for Measured {}
    impl Paragraph for Measured {
        fn intrinsic_size(&self) -> Size {
            Self::ADVANCE
        }
        fn record(&self, _: &mut crate::ParagraphRecorder) {}
        fn text_box_trim_insets(&self) -> (f32, f32) {
            Self::TRIM
        }
        fn ink_bounds(&self) -> Rect {
            Self::INK
        }
    }

    const AREA: Rect = Rect {
        origin: Point::new(100.0, 50.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };

    /// Where the chosen box ends up, given the origin the helper returns.
    fn placed(p: &dyn Paragraph, text_box: TextBox, alignment: Alignment) -> Rect {
        let origin = p.origin_in(AREA, text_box, alignment);
        let (offset, size) = match text_box {
            TextBox::Advance => (Point::ZERO, p.intrinsic_size()),
            TextBox::CapBand => {
                let (top, bottom) = p.text_box_trim_insets();
                (
                    Point::new(0.0, top),
                    Size {
                        width: p.intrinsic_size().width,
                        height: p.intrinsic_size().height - top - bottom,
                    },
                )
            }
            TextBox::Ink => (p.ink_bounds().origin, p.ink_bounds().size),
        };
        Rect {
            origin: Point::new(origin.x + offset.x, origin.y + offset.y),
            size,
        }
    }

    /// **The placement contract: the box you name lands where you asked.**
    ///
    /// Stated as the invariant, not as coordinates — for every box and every
    /// physical anchor, and for a stub impl (trait defaults: all three boxes
    /// collapse onto the advance box) exactly as for a fully measured one.
    #[test]
    fn origin_in_lands_the_named_box_on_the_named_anchor() {
        let stub = Sized(Size {
            width: 40.0,
            height: 20.0,
        });
        let paragraphs: [(&str, &dyn Paragraph); 2] = [("stub", &stub), ("measured", &Measured)];
        for (who, p) in paragraphs {
            for text_box in [TextBox::Advance, TextBox::CapBand, TextBox::Ink] {
                let centre = placed(p, text_box, Alignment::Center);
                let want = (
                    AREA.origin.x + (AREA.size.width - centre.size.width) * 0.5,
                    AREA.origin.y + (AREA.size.height - centre.size.height) * 0.5,
                );
                assert!(
                    (centre.origin.x - want.0).abs() < 1e-4
                        && (centre.origin.y - want.1).abs() < 1e-4,
                    "{who} {text_box:?}: centred box at {:?}, want {want:?}",
                    centre.origin
                );
                // The edges are the edges, on both axes.
                let tl = placed(p, text_box, Alignment::TopLeft);
                assert!(
                    (tl.origin.x - AREA.origin.x).abs() < 1e-4
                        && (tl.origin.y - AREA.origin.y).abs() < 1e-4,
                    "{who} {text_box:?}: TopLeft box at {:?}",
                    tl.origin
                );
                let br = placed(p, text_box, Alignment::BottomRight);
                assert!(
                    (br.origin.x + br.size.width - (AREA.origin.x + AREA.size.width)).abs() < 1e-4
                        && (br.origin.y + br.size.height - (AREA.origin.y + AREA.size.height))
                            .abs()
                            < 1e-4,
                    "{who} {text_box:?}: BottomRight box at {:?} size {:?}",
                    br.origin,
                    br.size
                );
            }
        }
    }

    /// The three boxes are genuinely different places to stand: centring by the
    /// advance box leaves a capital-only label HIGH, which is the whole reason
    /// this API exists.
    #[test]
    fn centring_by_the_advance_box_sits_above_the_cap_band() {
        let advance = Measured.origin_in(AREA, TextBox::Advance, Alignment::Center);
        let cap = Measured.origin_in(AREA, TextBox::CapBand, Alignment::Center);
        let ink = Measured.origin_in(AREA, TextBox::Ink, Alignment::Center);
        // The cap band has more space above it than below (leading), so
        // centring it pushes the paragraph UP relative to the advance box; the
        // label's caps then sit on the middle.
        assert!(
            cap.y < advance.y,
            "cap-band origin {} vs advance origin {}",
            cap.y,
            advance.y
        );
        assert!(
            (advance.y - cap.y - (Measured::TRIM.0 - Measured::TRIM.1) * 0.5).abs() < 1e-4,
            "the gap is half the difference of the two trims"
        );
        assert_ne!(ink.y, cap.y, "the ink box is its own answer");
    }

    /// Moving the area by whole pixels moves the origin by EXACTLY that much,
    /// even when the area's own edge is f32 noise: the CalendarView's "Wed"
    /// (advance 29.25, column 3 of 300 / 7) otherwise centred at `135.375` at
    /// the window origin and at `285.37497` 150 px across, a quarter-pixel
    /// glyph bin apart.
    #[test]
    fn a_whole_pixel_move_of_the_area_moves_the_origin_exactly() {
        let wed = Sized(Size {
            width: 29.25,
            height: 18.0,
        });
        let cell_w = 300.0_f32 / 7.0;
        for col in 0..7 {
            let at = |x0: f32| {
                let area = Rect {
                    origin: Point::new(x0 + col as f32 * cell_w, 0.0),
                    size: Size {
                        width: cell_w,
                        height: 30.0,
                    },
                };
                wed.origin_in(area, TextBox::Advance, Alignment::Center).x
            };
            for dx in [1.0_f32, 5.0, 150.0, 1000.0] {
                assert_eq!(at(dx) - at(0.0), dx, "column {col}, moved {dx} px");
            }
        }
    }

    /// A logical alignment carries no direction here: refuse it, and say where
    /// to resolve it.
    #[test]
    #[should_panic(expected = "resolve_directed")]
    fn origin_in_refuses_a_logical_alignment() {
        let _ = Measured.origin_in(AREA, TextBox::CapBand, Alignment::StartCenter);
    }

    /// Total on hostile input: an unmeasurable paragraph or an infinite area
    /// still yields a finite origin.
    #[test]
    fn origin_in_is_finite_whatever_it_is_given() {
        let hostile = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -8.0];
        for v in hostile {
            let p = Sized(Size {
                width: v,
                height: v,
            });
            for text_box in [TextBox::Advance, TextBox::CapBand, TextBox::Ink] {
                let o = p.origin_in(AREA, text_box, Alignment::Center);
                assert!(o.x.is_finite() && o.y.is_finite(), "{v} paragraph → {o:?}");
                let wild = Rect {
                    origin: Point::new(v, v),
                    size: Size {
                        width: v,
                        height: v,
                    },
                };
                let o = Measured.origin_in(wild, text_box, Alignment::Center);
                assert!(o.x.is_finite() && o.y.is_finite(), "{v} area → {o:?}");
            }
        }
    }

    /// The default ink box is the advance box — finite whatever the input.
    #[test]
    fn default_ink_bounds_is_the_finite_advance_box() {
        let s = |width, height| Sized(Size { width, height }).ink_bounds();
        assert_eq!(
            s(12.0, 16.0),
            Rect {
                origin: Point::ZERO,
                size: Size {
                    width: 12.0,
                    height: 16.0
                }
            }
        );
        assert_eq!(s(0.0, 0.0), Rect::default());
        for hostile in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0] {
            let r = s(hostile, hostile);
            assert_eq!(r.size, Size::default(), "{hostile} clamps to 0");
            assert_eq!(r.origin, Point::ZERO);
        }
    }
}
