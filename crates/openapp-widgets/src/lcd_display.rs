//! [`LcdDisplay`] — a seven-segment numeric readout: each glyph of the live
//! string value is drawn as lit and dim segment bars.
//!
//! `LcdDisplay` is a self-managing leaf (state lives in a caller-owned value
//! handle): it reads its [`MaybeSignal<String>`] value in its
//! OWN [`Renderable::paint`] (via the SUBSCRIBING [`MaybeSignal::get`], the live
//! recompute edge) and in [`Widget::accessibility`] (via the NON-subscribing
//! [`MaybeSignal::peek`], so the a11y-tree walk does not re-subscribe). It
//! exposes empty [`Widget::children`] and is NOT a `dynamic()`/`show()` reactive
//! subtree-swap node (the prod-dead `finalize(queue)` path per the react-gap P0),
//! so a green is a green on the real prod mount path — mirroring [`crate::Text`]
//! / [`crate::Badge`] / [`crate::Switch`] self-managing value-driven widgets.
//!
//! # Render strategy — segments are `fill_rrect` bars, NOT `fill_path` polygons
//!
//! The [`Painter`](openapp_paint) exposes no public polygon builder and
//! [`openapp_paint::Path`] is opaque, so a 6-vertex segment polygon is not
//! constructible from this crate; moreover `MockPainter::fill_path` records a
//! geometry-less `Other`, which would make the lit-vs-dim op-stream the
//! behavioral gate keys on UNOBSERVABLE. `fill_rrect` carries full
//! geometry+paint (recorded as `PaintCall::FillRrect`) AND is the correct visual
//! idiom for a seven-segment readout. So each segment is an existing `fill_rrect`
//! bar: `paint()` reads `self.value.get()`, pads to `Self::digits`, and for
//! each glyph looks up [`SEGMENT_MAP`] (7 low bits = segments a–g) emitting a LIT
//! `fill_rrect` (full color) for each set bit and a DIM `fill_rrect` (low-alpha)
//! for each clear bit. `'1'` lights exactly b,c (2 lit bars); `'8'` lights all 7.
//!
//! # a11y — REUSE `AxRole::Paragraph` (NO new role, NO `openapp-a11y` edit)
//!
//! A read-only readout maps to the EXISTING
//! [`AxRole::Paragraph`](openapp_a11y::AxRole::Paragraph) ("Read-only text
//! paragraph"). [`Widget::accessibility`] returns an
//! [`AccessibilityNode`](openapp_widget::AccessibilityNode) carrying
//! `value: Some(self.value.peek())` — the NON-subscribing read (the paint-side
//! `value.get()` already registers the repaint edge; an a11y walk that
//! re-subscribed the value would be a latent reactivity bug). NO new `AxRole`
//! variant.

#[cfg(any(test, feature = "__test-support"))]
use openapp_geo::Rect;
use openapp_geo::Size;
use openapp_paint::with_opacity;
use openapp_paint::Paint;
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{MaybeSignal, PaintCtx, Renderable, Widget};

/// Glyph → 7-segment lighting table. A decimal mark is drawn as a dot and is
/// not in it. The `u8` carries the seven low bits, one
/// per segment in the canonical seven-segment ordering `a,b,c,d,e,f,g`
/// (bit 0 = `a` … bit 6 = `g`):
///
/// ```text
///      a
///    ┌───┐
///   f│   │b
///    ├─g─┤
///   e│   │c
///    └───┘
///      d
/// ```
///
/// A glyph absent from this table lights NO segments (renders all-dim — e.g. a
/// blank pad space, or an unsupported character). This is the band-aid-immune
/// observable the behavioral gate keys on: `'1'` lights exactly `b,c` (2 bits);
/// `'8'` lights all 7. A render that lit every segment unconditionally would
/// carry no `SEGMENT_MAP` and make `'1'` and `'8'` identical.
pub const SEGMENT_MAP: &[(char, u8)] = &[
    // digits 0–9 (a=1, b=2, c=4, d=8, e=16, f=32, g=64)
    ('0', 0b0111111), // a b c d e f
    ('1', 0b0000110), //   b c
    ('2', 0b1011011), // a b   d e   g
    ('3', 0b1001111), // a b c d     g
    ('4', 0b1100110), //   b c     f g
    ('5', 0b1101101), // a   c d   f g
    ('6', 0b1111101), // a   c d e f g
    ('7', 0b0000111), // a b c
    ('8', 0b1111111), // a b c d e f g
    ('9', 0b1101111), // a b c d   f g
    // hex letters A–F (upper + lower)
    ('A', 0b1110111),
    ('a', 0b1110111),
    ('B', 0b1111100), // lowercase-b form (a omitted)
    ('b', 0b1111100),
    ('C', 0b0111001),
    ('c', 0b1011000), // lowercase-c form
    ('D', 0b1011110), // lowercase-d form
    ('d', 0b1011110),
    ('E', 0b1111001),
    ('e', 0b1111001),
    ('F', 0b1110001),
    ('f', 0b1110001),
    // sign + blank
    ('-', 0b1000000), // g only
    (' ', 0b0000000), // blank pad
];

/// Total number of segments per glyph cell.
const SEGMENT_COUNT: usize = 7;

/// The intrinsic per-glyph cell width, in logical pixels.
const GLYPH_WIDTH: f32 = 24.0;
/// The intrinsic per-glyph cell height, in logical pixels.
const GLYPH_HEIGHT: f32 = 40.0;
/// Horizontal gap between adjacent glyph cells, in logical pixels.
const GLYPH_GAP: f32 = 6.0;
/// Segment bar thickness, in logical pixels.
const SEGMENT_THICKNESS: f32 = 4.0;
/// Inset of the glyph artwork from the cell edge, in logical pixels.
const CELL_INSET: f32 = 4.0;
/// The dim (unlit) segment alpha multiplier applied to the lit color.
const DIM_ALPHA: f32 = 0.15;

/// Look up the 7-bit segment mask for `glyph`. Absent glyphs light no segments.
/// The lookup (NOT a constant mask) is the mechanism that makes `'1'` light 2
/// and `'8'` light 7 — reverting to an unconditional all-on mask re-REDs the
/// behavioral gate.
fn segment_mask(glyph: char) -> u8 {
    SEGMENT_MAP
        .iter()
        .find(|(c, _)| *c == glyph)
        .map(|(_, bits)| *bits)
        .unwrap_or(0)
}

/// A self-managing seven-segment / bar numeric readout.
///
/// The displayed value is signal-backed (a caller-supplied
/// [`MaybeSignal<String>`] — a static `&str`/`String` OR a reactive
/// `Signal<String>`); the widget holds the value
/// handle, not a `String` field, and all trait methods take `&self`. `paint()`
/// reads it via the SUBSCRIBING `value.get()` (the live recompute edge) and
/// `accessibility()` reads it via the NON-subscribing `value.peek()`.
///
/// Construct via [`LcdDisplay::new`] or the [`lcd_display`] free fn:
///
/// ```ignore
/// use openapp_widgets::LcdDisplay;
/// use openapp_signals::Signal;
///
/// let v = Signal::new(String::from("42"));
/// let lcd = LcdDisplay::new(v).digits(4);
/// ```
pub struct LcdDisplay {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The live readout value. `impl Into<MaybeSignal<String>>` so a caller can
    /// pass a static `&str`/`String` OR a reactive `Signal<String>`. String
    /// (not numeric) so the readout can show `-`, blanks, padding, hex, etc.
    /// `paint()` reads it via the SUBSCRIBING `value.get()`; `accessibility()`
    /// via the NON-subscribing `value.peek()`.
    value: MaybeSignal<String>,

    /// Minimum glyph count — the value is right-justified / blank-padded to this
    /// width. `None` ⇒ exact value width. Set via [`Self::digits`].
    digits: Option<usize>,

    /// The ONE style storage. The resolved `color` is
    /// the lit-segment ink: a declared `.color(..)` (static or reactive, read
    /// subscribing at paint) else the cascaded foreground. The dim (unlit)
    /// segments derive a low alpha of whichever ink wins. Box properties and
    /// states are rejected (see `impl Styleable`).
    slots: StyleSlots<StyleProps>,

    /// **The disabled-state channel (family parity with `Slider` /
    /// `Dial` / `RangeSlider`).** `impl Into<MaybeSignal<bool>>` builder,
    /// default `MaybeSignal::value(false)`. An `LcdDisplay` is a read-only
    /// display (no `handle`), so `disabled` has two consumers: (paint) the
    /// runtime produces the arena DISABLED bit from it, and the
    /// runtime's disabled layer dims the segments; (a11y)
    /// `AxState.disabled` carries the flag so AT announces "unavailable".
    is_disabled: MaybeSignal<bool>,
}

impl LcdDisplay {
    /// Construct an `LcdDisplay` bound to the caller-supplied `value`.
    ///
    /// `value` is `impl Into<MaybeSignal<String>>` — a static `&str` / `String`
    /// (rendered once) OR a live `Signal<String>` (the readout tracks every
    /// write through the subscribing `value.get()` read in `paint`).
    pub fn new(value: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            value: value.into(),
            digits: None,
            slots: StyleSlots::default(),
            // GAPS G14 — no AT-name override by default (announces the readout).
            // A3-05 — enabled by default.
            is_disabled: MaybeSignal::value(false),
        }
    }

    /// **Set the disabled state** (`impl Into<MaybeSignal<bool>>`,
    /// static or reactive), for family parity with `Slider::disabled` /
    /// `Dial::disabled`. A disabled `LcdDisplay` paints dimmed (the theme's
    /// `disabled_opacity`, one layer) and publishes `AxState.disabled` so
    /// screen readers announce it "unavailable". The readout is not interactive,
    /// so there is no `handle` gate.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Set the minimum glyph count: the value is right-justified and
    /// blank-padded (with leading ` ` spaces — all-dim cells) to at least `n`
    /// glyphs. A value LONGER than `n` is rendered in full (never truncated).
    pub fn digits(mut self, n: usize) -> Self {
        self.digits = Some(n);
        self
    }

    /// Right-justify / blank-pad `value` to the configured [`Self::digits`]
    /// width (leading spaces, which render as all-dim cells). A value already at
    /// or beyond the width is returned unchanged.
    fn padded(&self, value: &str) -> String {
        match self.digits {
            Some(n) if value.chars().count() < n => {
                let pad = n - value.chars().count();
                let mut s = String::with_capacity(n);
                for _ in 0..pad {
                    s.push(' ');
                }
                s.push_str(value);
                s
            }
            _ => value.to_string(),
        }
    }

    /// The seven segment bar rects for a glyph cell at `cell` (its content rect,
    /// already inset), in canonical `a,b,c,d,e,f,g` order. Each bar is a
    /// rounded rect: the three horizontal bars (`a` top, `g` middle, `d` bottom)
    /// span the cell width; the four vertical bars (`f`/`b` upper, `e`/`c`
    /// lower) span half the cell height on the left/right edges.
    ///
    /// `t` is the bar thickness — a parameter (lcd-1) so the caller can shrink
    /// it alongside the cell when `paint` scales the glyph grid down to a
    /// smaller-than-intrinsic `bounds`. At the intrinsic size `t` is
    /// [`SEGMENT_THICKNESS`]; under shrink it is scaled and clamped so
    /// `half_h = (h - t) * 0.5` stays non-negative.
    fn segment_rects<S>(
        cell: openapp_geo::space::Rect<S>,
        t: f32,
    ) -> [openapp_geo::space::Rect<S>; SEGMENT_COUNT] {
        let x = cell.origin.x;
        let y = cell.origin.y;
        let w = cell.size.width;
        let h = cell.size.height;
        // Keep the bar thickness within the cell so `half_h` (below) and the
        // horizontal bars never go negative under heavy shrink.
        let t = t.clamp(0.0, w.min(h));
        let half_h = (h - t) * 0.5;

        let horiz = |yy: f32| openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(x, yy),
            size: Size {
                width: w,
                height: t,
            },
        };
        let vert = |xx: f32, yy: f32| openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(xx, yy),
            size: Size {
                width: t,
                height: half_h,
            },
        };

        [
            horiz(y),                    // a — top
            vert(x + w - t, y),          // b — upper-right
            vert(x + w - t, y + half_h), // c — lower-right
            horiz(y + h - t),            // d — bottom
            vert(x, y + half_h),         // e — lower-left
            vert(x, y),                  // f — upper-left
            horiz(y + (h - t) * 0.5),    // g — middle
        ]
    }

    /// Test-only: the right-justified / blank-padded value the next paint will
    /// render for `raw` at the configured `digits` width.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn padded_for_test(&self, raw: &str) -> String {
        self.padded(raw)
    }

    /// Test-only: the down-scale factor `paint()` derives to fit an `intrinsic`
    /// extent into the `available` (capping) extent (lcd-1). Exposes the private
    /// `scale_to_fit` for the finiteness / no-up-scale property test.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scale_to_fit_for_test(available: f32, intrinsic: f32) -> f32 {
        scale_to_fit(available, intrinsic)
    }

    /// Test-only: the 7-bit lit-segment mask for `glyph` (the `segment_mask`
    /// lookup over [`SEGMENT_MAP`]). Exposes the private fn for the
    /// total-function / table-fidelity property test.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn segment_mask_for_test(glyph: char) -> u8 {
        segment_mask(glyph)
    }

    /// Test-only: the 7 segment bar rects for a `cell` at bar-thickness `t`
    /// (the private `Self::segment_rects`). Exposes the geometry for the
    /// in-cell-containment / non-negative-size property test.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn segment_rects_for_test(cell: Rect, t: f32) -> [Rect; SEGMENT_COUNT] {
        Self::segment_rects(cell, t)
    }

    /// Test-only: the alpha-fold [`with_opacity`]. Exposes the private fn for
    /// the alpha-clamp / non-finite-opacity property test.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn with_opacity_for_test(c: openapp_paint::Color, opacity: f32) -> openapp_paint::Color {
        with_opacity(c, opacity)
    }
}

impl Renderable for LcdDisplay {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // A disabled display dims in the runtime's state layer (card w3-03);
        // the body paints undimmed.

        // §3.2 read-tracking — read the readout value via the SUBSCRIBING
        // `get()` so the widget auto-subscribes; a write to the bound
        // `Signal<String>` marks this widget paint-dirty. THIS is the
        // load-bearing controlled-binding read: the shown glyphs are a pure
        // function of `value.get()` (a `set("8")` re-paints the digit `8`).
        let raw = self.value.get();
        let shown = self.padded(&raw);

        // The lit ink is the INHERITED `Styled::color`, read exactly as `Text`
        // reads its ink: the local property as given (subscribing, so a bound
        // `Signal<Color>` repaints) else the cascade — a parent `.color(..)`,
        // a `with_theme` scope's `on_background`. Never an inlined literal
        // (ARCH §8.4.1). Accessibility colour adaptation is applied once to
        // the theme's role tokens at ingestion, not here.

        let lit_color = crate::pseudo_state_paint::resolve_declared(&ctx.theme, &self.slots)
            .ink(ctx.app_theme());
        // The dim (unlit) segment is a low-alpha derivation of the lit color, so
        // the inactive segments remain faintly visible (the LCD "ghost" look)
        // and the lit-vs-dim op-stream split is keyed on the resolved alpha.
        let dim_color = with_opacity(lit_color, DIM_ALPHA);

        // lcd-1: honor `bounds.size`. `layout()` returns `c.constrain(intrinsic)`
        // so a capping parent (a fixed-width Row child, `.max_width`, a window
        // narrower than the glyph grid) hands `paint()` a `bounds` SMALLER than
        // the intrinsic glyph layout. Stepping by the fixed `GLYPH_WIDTH+GLYPH_GAP`
        // and drawing fixed-size cells (the old body) painted the bars OUTSIDE
        // the allotted rect — overdrawing siblings (there is no runtime self-clip
        // for a leaf's own paint body). So derive the per-cell pitch + cell size
        // from `bounds`, scaling DOWN to fit and never UP past the intrinsic (the
        // peer convention: Dial caps `diameter` to `bounds`, Badge scales to
        // `bounds.size`). At `bounds == intrinsic` the scale is 1.0 → identical
        // geometry (the pixel goldens are unchanged).
        let n = shown.chars().count();
        if n == 0 {
            // Empty value paints nothing — consistent with the lcd-3 zero-width
            // layout. (Guard against a 0/0 scale below.)
            return;
        }
        let n_f = n as f32;
        let intrinsic_w = n_f * GLYPH_WIDTH + (n - 1) as f32 * GLYPH_GAP;
        // `is_finite ? .. : 1.0` finiteness-SSOT (a poisoned/NaN bounds must not
        // feed a NaN into `clamp`, which panics on a NaN bound) — mirror the
        // layout-crate guard. `clamp(.., 1.0)` never scales UP past intrinsic.
        let sx = scale_to_fit(bounds.size.width, intrinsic_w);
        let sy = scale_to_fit(bounds.size.height, GLYPH_HEIGHT);
        let pitch = (GLYPH_WIDTH + GLYPH_GAP) * sx;
        let glyph_w = GLYPH_WIDTH * sx;
        let glyph_h = GLYPH_HEIGHT * sy;
        let inset_x = CELL_INSET * sx;
        let inset_y = CELL_INSET * sy;
        let thickness = SEGMENT_THICKNESS * sx.min(sy);

        // Lay the glyph cells left-to-right across the bounds (top-aligned). Each
        // cell is inset so the bars stay inside its scaled box.
        for (i, glyph) in shown.chars().enumerate() {
            let cell_x = bounds.origin.x + i as f32 * pitch;
            let cell =
                openapp_geo::ContentInsets::new(openapp_geo::Insets::symmetric(inset_y, inset_x))
                    .content_rect(openapp_geo::space::Rect::new(
                        cell_x,
                        bounds.origin.y,
                        glyph_w,
                        glyph_h,
                    ));

            // The per-glyph lighting decision — the SEGMENT_MAP lookup. A glyph
            // absent from the table lights nothing (all-dim).
            // A decimal mark is no segment: it is a dot in the corner of its cell,
            // which shows no unlit segments, so it does not read as a blank.
            if matches!(glyph, '.' | ',' | '\u{66b}') {
                let side = thickness * 1.5;
                let dot = openapp_geo::space::Rect::new(
                    cell.origin.x,
                    cell.origin.y + cell.size.height - side,
                    side,
                    side,
                );
                let lit = Paint::Solid(lit_color);
                ctx.painter.fill_rrect(dot, side * 0.5, &lit);
                continue;
            }
            let mask = segment_mask(glyph);
            let rects = Self::segment_rects(cell, thickness);
            for (seg, rect) in rects.iter().enumerate() {
                let lit = (mask >> seg) & 1 == 1;
                let color = if lit { lit_color } else { dim_color };
                ctx.painter
                    .fill_rrect(*rect, thickness * 0.5, &Paint::Solid(color));
            }
        }
    }
}

impl openapp_widget::Sizable for LcdDisplay {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl LcdDisplay {}

/// The style storage. An LCD readout honors the inherited `color` (lit
/// segments; dim segments derive from it). It paints no box of its own and no
/// pseudo-state (its disabled look is its own `.disabled(..)`), so every box
/// property and every state is rejected loudly: wrap it in a `container()` for
/// a background, border, padding, radius or shadow.
impl Styleable for LcdDisplay {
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

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for LcdDisplay {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for LcdDisplay {
    // Heat 3 / U5-1 c — the padded glyph run.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let value = self.value.get();
        let glyphs = self.padded(&value).chars().count();
        let width = glyphs as f32 * GLYPH_WIDTH + (glyphs.saturating_sub(1)) as f32 * GLYPH_GAP;
        Some(openapp_widget::IntrinsicSize::new(Size {
            width,
            height: GLYPH_HEIGHT,
        }))
    }
    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Override the default fully-qualified `type_name` so the public-surface
    /// reads a clean `"LcdDisplay"` (the catalog convention; Dial/Slider
    /// precedent).
    fn type_name(&self) -> &'static str {
        "LcdDisplay"
    }

    /// AccessKit accessibility node. Publishes the EXISTING
    /// [`openapp_a11y::AxRole::Paragraph`] (a read-only readout → the
    /// "Read-only text paragraph" role; NO new role variant, NO `openapp-a11y`
    /// edit) carrying the readout text as the node's `value`.
    ///
    /// NON-subscribing read (`peek`) — the paint-side `value.get()` already
    /// registers the repaint edge; the framework's `accessibility_dirty`
    /// propagation republishes the node when the value changes, so the a11y
    /// walk must NOT re-subscribe the value here (a subscribing `get()` would be
    /// a latent reactivity bug).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // lcd-2: publish the UN-padded LOGICAL value, not the visually-padded
        // glyph string. `padded()` left-pads with literal ASCII spaces for the
        // paint glyph grid (rendered as all-dim blank cells); those leading
        // spaces are a visual-only affordance. Publishing them into the
        // AccessKit node `value` made a screen reader announce "  42" instead of
        // the logical "42". This matches the widget's own documented contract
        // (the module + method doc both state `value: Some(self.value.peek())`);
        // `padded()` remains paint-only (layout + the paint glyph layout).
        let value = self.value.peek();
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Paragraph)
                // Unnamed unless declared (`Accessible::accessibility_label`, folded
                // by the runtime) — it announces via `value`.
                .with_name(None)
                .with_value(Some(value))
                // A3-05 a11y carry — publish the disabled flag so AT clients
                // announce a `.disabled(true)` readout as "unavailable". AP#18:
                // reverting this field set back to `AxState::default()` re-REDs the
                // disabled a11y-carry witness.
                .with_state(
                    openapp_widget::AxState::default().with_disabled(self.is_disabled.get()),
                ),
        )
    }
}

/// House free-fn constructor, mirroring the GENERAL house convention — every
/// catalog widget ships a lowercase free fn next to `Type::new`
/// (`pub fn segmented_control(...)` / `pub fn chip(...)` / `pub fn switch()`).
/// Binds the caller-supplied value; returns `LcdDisplay`, not `Self`.
pub fn lcd_display(value: impl Into<MaybeSignal<String>>) -> LcdDisplay {
    LcdDisplay::new(value)
}

/// The down-scale factor to fit an `intrinsic` extent into the `available`
/// extent (lcd-1). `≤ 1.0` so the glyph grid never paints LARGER than its
/// intrinsic layout (only shrinks to fit a capping `bounds`); `1.0` when the
/// available space meets or exceeds the intrinsic.
///
/// Finiteness-SSOT (mirrors the layout crate): a non-finite `available` (a
/// poisoned/NaN bounds) is treated as "no constraint" → `1.0`, so a NaN never
/// reaches `f32::clamp` (which PANICS on a NaN bound). A non-positive intrinsic
/// also returns `1.0` (no scaling needed / avoids a 0-divide).
fn scale_to_fit(available: f32, intrinsic: f32) -> f32 {
    if !available.is_finite() || intrinsic <= 0.0 {
        return 1.0;
    }
    (available / intrinsic).clamp(0.0, 1.0)
}
