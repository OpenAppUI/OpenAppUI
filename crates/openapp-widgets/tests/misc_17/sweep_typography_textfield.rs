//! **TextField typography — the EXHAUSTIVE sweep.**
//!
//! Sibling of `behav_text_field_typography.rs`. Where that file pins the
//! headline accessibility defect (a live `text_scale` resizing a mounted
//! field), this file sweeps the whole typography surface the §8 cascade now
//! drives on `TextField`, one observable property at a time:
//!
//! * **the five builders reach the shaper** — `.font_size` / `.font_family` /
//!   `.font_weight` / `.font_style` / `.text_align` each move the shaped ink (or,
//!   for align, the painted origin), on a DEFAULT theme;
//! * **the measure path** — `Renderable::layout` reserves a line box that scales
//!   with the resolved size (a paint-only fix leaves this RED);
//! * **the caret bar** — its painted height tracks the resolved size, so a 28pt
//!   field's caret is not a 14pt stub;
//! * **live reactivity** — a bound `Signal<f32>` font size, mutated under an
//!   already-mounted field, RE-SHAPES the ink AND RE-MEASURES the box in the
//!   next frame; and the family / weight / style signals likewise bust the
//!   per-field paragraph cache (a stale-serve would leave the ink frozen);
//! * **builder-vs-cascade precedence** — a `.font_size(30)` builder BEATS a
//!   `.style(Style { font_size: Some(10), .. })` cascade (single, clean
//!   resolution — the winning value is applied once, the loser contributes
//!   nothing), on both the ink and the box; likewise for weight;
//! * **the single-line alignment offset (Card A)** — Center is exactly midway
//!   between Start and End, End pins the right edge, the caret tracks the shifted
//!   ink, a click lands on the shifted glyph, an RTL run sits at the right edge,
//!   and alignment NEVER re-shapes the INFINITY-shaped single line.
//!
//! # Observables (band-aid-immune — real geometry, never a tautology)
//!
//! Two harnesses, both reading what the painter actually recorded through
//! `MockPainter`:
//!
//! * [`frame_of`] mounts a `column().child(field)` as a real `Runtime` root and
//!   runs a genuine layout + paint, returning THE INK (`DrawParagraph`
//!   intrinsic size) and THE BOX (the field's background `FillRrect` rect, which
//!   IS the committed bounds). The column wrap lets the field size to its own
//!   intrinsic height (a bare root would be stretched to the viewport, making
//!   the box vacuous). Unfocused, so no caret.
//! * [`paint_focused`] drives a single FOCUSED field's paint stand-alone
//!   (mirroring `text_field_password_caret_x.rs`), exposing the paragraph
//!   origin, the ink width, the caret x, and the caret HEIGHT (the one narrow
//!   `FillRect` a focused collapsed caret paints), plus the production click
//!   hit-test (`place_caret_at_for_test`) against that SAME painted geometry.
//!
//! # AP#18 revert-replay (each verified by execution, see the per-test docs)
//!
//! * Restore `LaidOutParagraph::from_simple_string(&display_text,
//!   Self::DEFAULT_FONT_SIZE, display_color)` in `TextField::paint` → every INK
//!   assertion in this file flips RED (the ink freezes at 14pt / system-default
//!   face / no reactive size).
//! * Restore the hardcoded `DEFAULT_FONT_SIZE` line height in
//!   `TextField::textfield_intrinsic` → every BOX / `Renderable::layout` / caret-
//!   height assertion flips RED (the box + caret freeze).
//! * Drop `|| c.typography != *typography` from `FieldParagraphCache::get_or_build`
//!   → the LIVE (mounted, mutated) size/family/weight/style arms flip RED: the
//!   second frame serves the paragraph cached at the previous style.
//! * In `has_typography_override`, test `theme.font_weight` instead of the
//!   RESOLVED weight → the weight builder / precedence arms flip RED (the bold
//!   collapses onto regular).
//! * Force `single_line_align_offset` to return `0.0` → the Center/End/RTL/caret
//!   /hit-test alignment arms flip RED (the ink left-pins regardless).
//!
//! # Georgia for italic (the vacuous-italic trap)
//!
//! A shaper probe proved the system-default / Helvetica / Menlo faces resolve NO
//! distinct italic variant (upright advance == italic advance), so an italic
//! assertion on the default face is VACUOUS. Every italic arm here holds the
//! family CONSTANT at Georgia (a real italic face) so the slant is the only
//! variable.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Styleable;
use openapp_style::{ComputedStyle, FontStyle, FontWeight, Style, TextAlign};
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, text_field, TextField, TextFieldBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

/// Wide enough that the 120px intrinsic floor never binds; tall enough that the
/// `c.constrain` clamp never truncates an enlarged line box.
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Fixed shaping content — its single-line ink width scales linearly with
/// `font_size`, so a ratio compare across sizes is exact.
const CONTENT: &str = "Hello world";

/// `TextField::PADDING.left` / `.right` / `.top` mirrored for the alignment
/// content-rect math (the field insets its text by 6/6/4/4).
const PAD_L: f32 = 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_R: f32 = 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_TOP: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// Ratio tolerance. Skia shaping is sub-pixel exact at integer font sizes; this
/// only absorbs f32 division noise.
const EPS: f32 = 0.02;

/// Arabic "مرحبا" — a strong-RTL run. UAX-9 first-strong resolves its base
/// direction to Rtl, so `Start` alignment pins it to the RIGHT edge.
const RTL_TEXT: &str = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";

// ─────────────────────────────────────────────────────────────────────────
// Harness 1 — mounted `Runtime` root, ink + box (unfocused).
// ─────────────────────────────────────────────────────────────────────────

/// What one paint frame of a real `TextField` root observably produced.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// `DrawParagraph::intrinsic_size` — the real shaped-glyph box (THE INK).
    ink: Size,
    /// The field's background `FillRrect` rect — the committed bounds (THE BOX).
    box_rect: Rect,
}

/// Layout + paint the current tree of `runtime` into a fresh `MockPainter` and
/// return the recorded ink + box. Panics loudly if the field never shaped a
/// paragraph or never filled its background, so no arm can pass vacuously.
fn render(runtime: &mut Runtime) -> Frame {
    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    let ink = painter
        .paragraph_calls()
        .map(|(_, size)| size)
        .next()
        .expect("no DrawParagraph recorded — the field never shaped its text");
    let box_rect = painter
        .calls
        .iter()
        .find_map(|c| match c {
            PaintCall::FillRrect {
                rect,
                paint: Paint::Solid(_),
                ..
            } => Some(*rect),
            _ => None,
        })
        .expect("no solid FillRrect recorded — the field never painted its background");
    Frame { ink, box_rect }
}

/// Mount `build()`'s widget as the `Runtime` root and render ONE frame.
fn frame_of(
    seed: u64,
    build: impl FnOnce() -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Frame {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root: Box<dyn openapp_widget::Widget> =
        runtime.scope_run(|| Box::new(column().child(build().build())));
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);
    let f = render(&mut runtime);
    drop(runtime);
    f
}

/// Mount a widget, render frame 1, run `mutate()` (typically a `Signal::set`),
/// render frame 2. The SAME mounted field survives the mutation, so a stale
/// paragraph cache would serve the frame-1 ink into frame 2. `build` runs inside
/// the runtime's build scope; `mutate` runs between the two renders.
fn two_frames(
    seed: u64,
    build: impl FnOnce() -> Box<dyn openapp_widget::Widget>,
    mutate: impl FnOnce(),
) -> (Frame, Frame) {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = runtime.scope_run(build);
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    let f1 = render(&mut runtime);
    mutate();
    let f2 = render(&mut runtime);
    drop(runtime);
    (f1, f2)
}

fn plain_field() -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>> {
    text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
}

// ─────────────────────────────────────────────────────────────────────────
// Harness 2 — stand-alone FOCUSED paint, origin + caret x + caret height.
// ─────────────────────────────────────────────────────────────────────────

/// Build a FOCUSED single-line field over `text` (configured via `configure`),
/// install the production caret at end-of-text, run layout + paint into a
/// `MockPainter` at the given field `width`, and return the OWNED field + the
/// recorded calls. The field is returned so a caller can drive the production
/// hit-test against the SAME painted geometry.
fn paint_focused(
    text: &str,
    width: f32,
    configure: impl FnOnce(
        TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
    ) -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> (
    crate::editor_geometry_fixture::EditorFixture<TextField<EditHistory<openapp_text::GapBuffer>>>,
    Vec<PaintCall>,
) {
    paint_focused_in(text, width, openapp_geo::LayoutDirection::Ltr, configure)
}

/// [`paint_focused`] in a window of `window` direction (w5-105a: a field
/// starts where its WINDOW starts).
fn paint_focused_in(
    text: &str,
    width: f32,
    window: openapp_geo::LayoutDirection,
    configure: impl FnOnce(
        TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
    ) -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> (
    crate::editor_geometry_fixture::EditorFixture<TextField<EditHistory<openapp_text::GapBuffer>>>,
    Vec<PaintCall>,
) {
    openapp_text::install_default_text_model_registry_factory();

    let field = configure(text_field(EditHistory::new(openapp_text::GapBuffer::from(
        text,
    ))))
    .build();

    // Install the production caret via the same hook `insert_dyn` fires.
    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    let caret = field
        .probe()
        .caret()
        .expect("caret installed post-register");
    caret.set_position(CaretPos(text.chars().count())); // caret at end-of-text

    let bounds_size = Size {
        width,
        height: 60.0, // tall enough for a 32pt caret bar
    };
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    {
        let mut paint_ctx = style_fixture
            .clone()
            .scale_factor(1.0)
            .direction(window)
            .context(&mut painter as &mut dyn Painter, widget_id, &arena);
        crate::editor_geometry_fixture::prepare_and_paint(
            &field,
            &mut geometry_owner,
            &mut paint_ctx,
            bounds,
            bounds_size,
        );
    }
    (
        crate::editor_geometry_fixture::EditorFixture::new(field, geometry_owner),
        painter.calls,
    )
}

/// The x-origin of the first `DrawParagraph` — where the painter drew the ink.
fn paragraph_origin_x(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.x)
        .expect("no DrawParagraph recorded — the field never shaped its text")
}

/// The intrinsic width of the first `DrawParagraph` — the shaped-glyph box.
fn ink_width(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.width)
        .expect("no DrawParagraph recorded")
}

/// The narrow (1px-wide) caret `FillRect` a focused field paints. The background
/// is a `FillRrect` and a collapsed caret paints no selection, so the only thin
/// `FillRect` is the caret.
fn caret_rect(calls: &[PaintCall]) -> Rect {
    calls
        .iter()
        .rev()
        .find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(*rect),
            _ => None,
        })
        .expect("no narrow caret FillRect recorded — the focused field drew no caret")
}

fn caret_x(calls: &[PaintCall]) -> f32 {
    caret_rect(calls).origin.x
}

/// Drive the PRODUCTION click hit-test at the field's horizontal centre and read
/// back the resolved caret byte (ASCII ⇒ `CaretPos` == byte).
fn caret_byte_after_center_click(text: &str, align: Option<TextAlign>, width: f32) -> usize {
    debug_assert!(text.is_ascii());
    let (field, _calls) = paint_focused(text, width, |b| match align {
        Some(a) => b.text_align(a),
        None => b,
    });
    let clicked =
        field.place_caret_at_for_test(openapp_geo::space::Point::new(width / 2.0, PAD_TOP + 8.0));
    assert!(clicked, "the centre click must resolve to a byte");
    // Synchronous read of the just-set caret: the canonical getter, not the
    // settle-based `position()` projection (docs/selection-text-inventory.md,
    // "Settlement and command semantics").
    field.probe().caret().expect("caret").peek_position().0
}

/// The line box (and caret bar) of a stock `TextField` at `font_size` — R15's
/// (card `w5-172`).
fn line_for(font_size: f32) -> f32 {
    openapp_widgets_testkit::line_box(font_size)
}

/// The exact intrinsic box height a `TextField` reserves at `font_size`: the
/// one closed-field row around its line box (card `w5-172`, ruling Q1(i)).
fn box_height_for(font_size: f32) -> f32 {
    openapp_widgets_testkit::closed_field_row(line_for(font_size))
}

// ═════════════════════════════════════════════════════════════════════════
// SECTION A — every builder reaches the shaped paragraph (fresh, default theme)
// ═════════════════════════════════════════════════════════════════════════

/// **`.font_size(..)` sweep — the ink grows monotonically AND the box is exactly
/// `size * 1.4 + 8` at each step.**
///
/// The box half is the MEASURE-path assertion (a paint-only fix leaves it RED at
/// the frozen 27.6). Three sizes make the growth a monotone sweep, not a single
/// point.
///
/// AP#18: restore the hardcoded `DEFAULT_FONT_SIZE` in `textfield_intrinsic` →
/// the box assertions flip RED (all three freeze at 27.6); restore
/// `from_simple_string(.., DEFAULT_FONT_SIZE, ..)` in `paint` → the ink stops
/// growing.
#[test]
fn font_size_builder_sweeps_ink_and_box() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let f14 = frame_of(0x5A01, plain_field);
            let f20 = frame_of(0x5A02, || plain_field().font_size(20.0));
            let f32 = frame_of(0x5A03, || plain_field().font_size(32.0));

            eprintln!(
                "[sweep-tf] size ink widths 14={} 20={} 32={}; box h 14={} 20={} 32={}",
                f14.ink.width,
                f20.ink.width,
                f32.ink.width,
                f14.box_rect.size.height,
                f20.box_rect.size.height,
                f32.box_rect.size.height
            );

            assert!(
                f14.ink.width > 1.0,
                "degenerate base ink {:?} — the field never shaped; the sweep \
                 below would be vacuous",
                f14.ink
            );

            // INK — strictly increasing with size.
            assert!(
                f20.ink.width > f14.ink.width + 0.5 && f32.ink.width > f20.ink.width + 0.5,
                "the shaped ink width must grow with `.font_size` (14={} < 20={} \
                 < 32={}). A non-monotone sequence means paint still shapes at a \
                 constant size for at least one step.",
                f14.ink.width,
                f20.ink.width,
                f32.ink.width
            );

            // BOX — exactly the closed-field row at every step (the
            // byte-identical default invariant included).
            for (size, f) in [(14.0, &f14), (20.0, &f20), (32.0, &f32)] {
                let want = box_height_for(size);
                assert!(
                    (f.box_rect.size.height - want).abs() < 0.01,
                    "a `.font_size({size})` field must reserve a {want}px-tall box \
                     (the closed-field row); got {}. A frozen 14pt row means \
                     textfield_intrinsic still hardcodes DEFAULT_FONT_SIZE and the \
                     ink grows inside a box that clips it (the field paints under \
                     clip_rect(bounds)).",
                    f.box_rect.size.height
                );
            }
        });
    });
}

/// **`.font_family(..)` reaches the shaper — two real families shape DIFFERENT
/// ink from the default face and from each other, at an identical size.**
///
/// Menlo (fixed-pitch) and Georgia (proportional serif) both differ from the
/// proportional system default by far more than f32 noise, and differ from each
/// other. Identical widths would mean the family never reached Skia (paint
/// shaped through `from_simple_string`, which has no family parameter).
#[test]
fn font_family_builder_shapes_distinct_ink() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let default = frame_of(0x5A11, plain_field);
            let menlo = frame_of(0x5A12, || plain_field().font_family("Menlo"));
            let georgia = frame_of(0x5A13, || plain_field().font_family("Georgia"));

            eprintln!(
                "[sweep-tf] family default={} Menlo={} Georgia={}",
                default.ink.width, menlo.ink.width, georgia.ink.width
            );
            assert!(
                (menlo.ink.width - default.ink.width).abs() > 1.0,
                "`.font_family(\"Menlo\")` must shape DIFFERENT ink from the \
                 system-default face at the same size; got {} vs {}.",
                menlo.ink.width,
                default.ink.width
            );
            assert!(
                (georgia.ink.width - default.ink.width).abs() > 1.0,
                "`.font_family(\"Georgia\")` must shape DIFFERENT ink from the \
                 system-default face; got {} vs {}.",
                georgia.ink.width,
                default.ink.width
            );
            assert!(
                (menlo.ink.width - georgia.ink.width).abs() > 1.0,
                "Menlo (monospace) and Georgia (serif) must shape different ink \
                 from EACH OTHER; got {} vs {}. Equal means the family collapsed \
                 to one face — the override did not reach the shaper.",
                menlo.ink.width,
                georgia.ink.width
            );
        });
    });
}

/// **`.font_weight(Bold)` on a DEFAULT theme reaches the ink — the
/// `has_typography_override` trap.**
///
/// `.font_weight(Bold)` sets the builder override while `theme.font_weight`
/// stays Regular. `has_typography_override` MUST test the RESOLVED weight; if it
/// tested `theme.font_weight` it would return `false`, take the `plain` else-arm,
/// and DROP the bold silently (bold ink == regular ink).
///
/// AP#18: in `has_typography_override` replace the resolved-weight clause with
/// `theme.font_weight != default` → the bold ink collapses onto regular, RED.
#[test]
fn font_weight_builder_widens_ink_on_default_theme() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let regular = frame_of(0x5A21, plain_field);
            let bold = frame_of(0x5A22, || plain_field().font_weight(FontWeight::Bold));

            eprintln!(
                "[sweep-tf] weight regular={} bold={}",
                regular.ink.width, bold.ink.width
            );
            assert!(
                (bold.ink.width - regular.ink.width).abs() > 0.5,
                "`.font_weight(Bold)` on a DEFAULT theme must shape a BOLD face (a \
                 different advance from Regular); got {} vs {}. Equal means \
                 has_typography_override tested theme.font_weight (still Regular), \
                 took the plain else-arm, and DROPPED the builder's bold.",
                bold.ink.width,
                regular.ink.width
            );
        });
    });
}

/// **`.font_style(Italic)` reaches the ink — held at Georgia (real italic
/// face).** The default face has no distinct italic (vacuous-italic trap), so
/// the family is held constant at Georgia and the slant is the only variable.
#[test]
fn font_style_builder_slants_ink_on_georgia() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let upright = frame_of(0x5A31, || plain_field().font_family("Georgia"));
            let italic = frame_of(0x5A32, || {
                plain_field()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!(
                "[sweep-tf] Georgia upright={} italic={}",
                upright.ink.width, italic.ink.width
            );
            assert!(
                (italic.ink.width - upright.ink.width).abs() > 0.5,
                "`.font_style(Italic)` must shape an ITALIC face; got {} vs {} at \
                 the SAME family (Georgia) and size, so the italic bit is the only \
                 variable. Equal means the builder's font_style was dropped.",
                italic.ink.width,
                upright.ink.width
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// SECTION B — the measure path (Renderable::layout reserves the line box)
// ═════════════════════════════════════════════════════════════════════════

/// **`Renderable::layout` reserves `size * 1.4 + 8` for both the override arm
/// AND the cascade-inherit arm — pinned directly, no arena, no shadow tree.**
///
/// `measure_context` and `Renderable::layout` are two independent paths onto
/// `textfield_intrinsic`; the `frame_of` arms drive whichever the runtime picks,
/// this arm pins `Renderable::layout` on its own. A `measure_context`-only fix
/// leaves it RED.
#[test]
fn renderable_layout_reserves_line_box_per_resolved_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            openapp_text::install_default_text_model_registry_factory();

            let c = BoxConstraints {
                min: Size {
                    width: 0.0,
                    height: 0.0,
                },
                max: Size {
                    width: 300.0,
                    height: 200.0,
                },
            };
            // `body` themes the cascade-inherited size; the field carries an
            // OPTIONAL builder override.
            // Heat 3 / U5-1 b2: the connected solve under that theme.
            let measure = |f: &dyn Fn() -> openapp_widgets::TextField<
                EditHistory<openapp_text::GapBuffer>,
            >,
                           body: f32| {
                let mut theme = ComputedStyle::root_default();
                theme.font_size = body;
                openapp_widgets_testkit::Solve::new(c).theme(&theme).size(f)
            };

            // Override arm — a 14pt body theme, but the builder forces the size.
            let default = measure(&|| plain_field().build(), 14.0);
            let big = measure(&|| plain_field().font_size(32.0).build(), 14.0);
            // Inherit arm — no builder, the cascaded body size drives the box.
            let themed = measure(&|| plain_field().build(), 28.0);

            assert!(
                (default.height - box_height_for(14.0)).abs() < 0.01,
                "the default field's solved height must stay exactly \
                 the 14pt closed-field row (byte-identical default); got {}",
                default.height
            );
            assert!(
                (big.height - box_height_for(32.0)).abs() < 0.01,
                "Renderable::layout must reserve the 32pt closed-field row for a \
                 `.font_size(32.0)` field (the OVERRIDE arm); got {}. It took `_ctx` \
                 and ignored the theme — a measure_context-only fix leaves this RED.",
                big.height
            );
            assert!(
                (themed.height - box_height_for(28.0)).abs() < 0.01,
                "a theme whose body font_size is 28 must reserve the 28pt \
                 closed-field row for an un-overridden field (the cascade INHERIT arm); got {}. \
                 The field ignored ctx.theme.font_size.",
                themed.height
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// SECTION C — the caret bar height tracks the resolved size
// ═════════════════════════════════════════════════════════════════════════

/// **The painted caret bar spans `resolved_font_size * 1.4` — a 28pt field's
/// caret is not a 14pt stub.**
///
/// The focused field paints exactly one narrow `FillRect` (the collapsed caret);
/// its height is stamped from the SAME `resolved_font_size * LINE_HEIGHT_FACTOR`
/// the paint body uses for the ink line box, so the caret and the text share one
/// geometry.
///
/// AP#18: restore the hardcoded caret `line_height` (drop the `font_size`
/// parameter from the caret-height stamp) → the 28pt caret collapses to 19.6, RED.
#[test]
fn caret_bar_height_tracks_resolved_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let (_d, default_calls) = paint_focused(CONTENT, 360.0, |b| b);
            let (_b, big_calls) = paint_focused(CONTENT, 360.0, |b| b.font_size(28.0));

            let default_h = caret_rect(&default_calls).size.height;
            let big_h = caret_rect(&big_calls).size.height;

            eprintln!("[sweep-tf] caret height default={default_h} big(28)={big_h}");
            // w5-172: the caret spans the line box.
            assert!(
                (default_h - line_for(14.0)).abs() < 0.05,
                "the default field's caret bar must span the 14pt line box {}; got \
                 {default_h}",
                line_for(14.0)
            );
            assert!(
                (big_h - line_for(28.0)).abs() < 0.05,
                "a `.font_size(28.0)` field's caret bar must span the 28pt line box \
                 {}; got {big_h}. A frozen 14pt line means the caret height stamp still \
                 hardcodes DEFAULT_FONT_SIZE — the caret is a stub beside the \
                 enlarged text.",
                line_for(28.0),
            );
            // Redundant belt-and-braces: the ratio is exactly the size ratio.
            assert!(
                (big_h / default_h - line_for(28.0) / line_for(14.0)).abs() < EPS,
                "caret-height ratio must equal the 28pt / 14pt line-box ratio; got {}",
                big_h / default_h
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// SECTION D — live reactivity + per-property cache invalidation
// ═════════════════════════════════════════════════════════════════════════

/// **A bound `Signal<f32>` font size, mutated under an ALREADY-MOUNTED field,
/// RE-SHAPES the ink AND RE-MEASURES the box in the next frame.**
///
/// The real reactive user path: a single field is mounted, then app state
/// (`size`) changes. The `.get()` reads in `resolved_font_size` (on both the
/// measure and paint paths) register the read-edge, so `size.set(32)` schedules
/// the re-layout/repaint; the next frame shapes AND reserves at 32. Both the ink
/// and the box must move to 2× (16 → 32).
///
/// AP#18: read the override with `.peek()` instead of `.get()` (or resolve it
/// once outside the layout/paint body) → frame 2's ink + box stay at 16×, RED;
/// drop the TypographyKey compare from the cache → the ink stays at 16 (stale
/// serve) even though the box grows, RED.
#[test]
fn signal_font_size_reshapes_ink_and_remeasures_box_live() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let size: Signal<f32> = Signal::new(16.0);

            let (f1, f2) = two_frames(
                0x5D01,
                || {
                    Box::new(
                        column().child(
                            text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
                                .font_size(size.clone())
                                .build(),
                        ),
                    )
                },
                || size.set(32.0),
            );

            eprintln!(
                "[sweep-tf] live size: ink {} -> {}; box h {} -> {}",
                f1.ink.width, f2.ink.width, f1.box_rect.size.height, f2.box_rect.size.height
            );

            assert!(
                f1.ink.width > 1.0,
                "degenerate frame-1 ink {:?} — the ratios below would be vacuous",
                f1.ink
            );

            // THE INK re-shapes 2× (32 / 16).
            let ink_r = f2.ink.width / f1.ink.width;
            assert!(
                (ink_r - 2.0).abs() < EPS,
                "a live `size.set(16 -> 32)` under a mounted field must re-shape \
                 its ink 2× as wide; got ratio {ink_r} ({} vs {}). Exactly 1.0 \
                 means the paragraph cache served the paragraph shaped at 16 (a \
                 stale serve — the TypographyKey did not bust) OR the override was \
                 read with `.peek()` (no re-shape scheduled).",
                f2.ink.width,
                f1.ink.width
            );

            // THE BOX re-measures live. Under the closed-field row (w5-172) the
            // box is not a multiple of the font, so the exact absolute heights below carry the witness: a
            // frozen box reads the 16pt row twice.
            // Exact absolute heights nail down the two sizes.
            assert!(
                (f1.box_rect.size.height - box_height_for(16.0)).abs() < 0.01
                    && (f2.box_rect.size.height - box_height_for(32.0)).abs() < 0.01,
                "box heights must be exactly the 16pt row {} then the 32pt row {}; got {} \
                 then {}",
                box_height_for(16.0),
                box_height_for(32.0),
                f1.box_rect.size.height,
                f2.box_rect.size.height
            );
        });
    });
}

/// **A bound `Signal<String>` font family, mutated live, re-shapes the ink — the
/// family slot of the TypographyKey busts the cache.**
///
/// Menlo → Georgia under a mounted field: monospace → serif shapes measurably
/// different ink. A stale-serve (family missing from the cache key) would leave
/// the frame-2 ink identical to frame 1.
///
/// AP#18: drop `|| c.typography != *typography` (or remove `font_family` from
/// `TypographyKey`) → frame 2 serves the Menlo paragraph, ink unchanged, RED.
#[test]
fn signal_font_family_reshapes_live() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let family: Signal<String> = Signal::new(String::from("Menlo"));

            let (f1, f2) = two_frames(
                0x5D11,
                || {
                    Box::new(
                        column().child(
                            text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
                                .font_family(family.clone())
                                .build(),
                        ),
                    )
                },
                || family.set(String::from("Georgia")),
            );

            eprintln!(
                "[sweep-tf] live family Menlo={} -> Georgia={}",
                f1.ink.width, f2.ink.width
            );
            assert!(
                (f2.ink.width - f1.ink.width).abs() > 1.0,
                "a live `.font_family` change (Menlo -> Georgia) under a mounted \
                 field must re-shape the ink (different face, different advance); \
                 got {} vs {}. Equal means the per-field paragraph cache served the \
                 Menlo paragraph — the family slot of the TypographyKey did not bust.",
                f1.ink.width,
                f2.ink.width
            );
        });
    });
}

/// **A bound `Signal<FontWeight>`, mutated Regular → Bold live, widens the ink —
/// the weight slot busts the cache AND flips `has_typography_override`.**
#[test]
fn signal_font_weight_reshapes_live() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let weight: Signal<FontWeight> = Signal::new(FontWeight::Regular);

            let (f1, f2) = two_frames(
                0x5D21,
                || {
                    Box::new(
                        column().child(
                            text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
                                .font_weight(weight.clone())
                                .build(),
                        ),
                    )
                },
                || weight.set(FontWeight::Bold),
            );

            eprintln!(
                "[sweep-tf] live weight Regular={} -> Bold={}",
                f1.ink.width, f2.ink.width
            );
            assert!(
                f2.ink.width > f1.ink.width + 0.5,
                "a live `.font_weight` change (Regular -> Bold) under a mounted \
                 field must widen the ink; got {} -> {}. Equal means the weight \
                 slot did not bust the cache (or has_typography_override stayed \
                 false on the Bold frame).",
                f1.ink.width,
                f2.ink.width
            );
        });
    });
}

/// **A bound `Signal<FontStyle>`, mutated Normal → Italic live on Georgia,
/// re-shapes the ink — the style slot busts the cache.** Georgia holds the
/// family constant so the slant is the only variable (vacuous-italic trap).
#[test]
fn signal_font_style_reshapes_live_on_georgia() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let style: Signal<FontStyle> = Signal::new(FontStyle::Normal);

            let (f1, f2) = two_frames(
                0x5D31,
                || {
                    Box::new(
                        column().child(
                            text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
                                .font_family("Georgia")
                                .font_style(style.clone())
                                .build(),
                        ),
                    )
                },
                || style.set(FontStyle::Italic),
            );

            eprintln!(
                "[sweep-tf] live style Georgia upright={} -> italic={}",
                f1.ink.width, f2.ink.width
            );
            assert!(
                (f2.ink.width - f1.ink.width).abs() > 0.5,
                "a live `.font_style` change (Normal -> Italic) under a mounted \
                 Georgia field must re-shape the ink (real italic face); got {} vs \
                 {}. Equal means the style slot did not bust the cache.",
                f1.ink.width,
                f2.ink.width
            );
        });
    });
}

/// **The "changing NOTHING does not re-shape" half — a no-op second frame does
/// ZERO re-shape work.**
///
/// The sibling of the four live re-shape arms above. A signal write DAMAGES the
/// field, so frame 2 repaints and re-shapes (proven above). With NO change, the
/// runtime's damage tracking has nothing dirty, so it never asks the field to
/// paint at all — frame 2 records ZERO `DrawParagraph` calls. That is the
/// strongest possible form of "changing nothing does not re-shape": not merely a
/// paragraph-cache HIT, but the whole paint (and therefore every `get_or_build`)
/// is skipped.
///
/// Observed, not assumed: the mounted-runtime harness's `render` panics on a
/// paragraph-less frame precisely BECAUSE a clean second frame paints nothing —
/// so this arm counts paragraphs per frame directly rather than going through
/// `render`. Frame 1 shapes ≥ 1 paragraph (the field's text); frame 2 shapes 0.
///
/// This complements — it does not duplicate — the src unit test
/// `field_paragraph_cache::font_size_change_busts_the_cache`, which pins the
/// finer-grained cache-HIT (an unchanged size at the same key returns the SAME
/// `Arc`). Here the coarser runtime observable is that an unchanged field is not
/// even repainted.
#[test]
fn steady_state_frame_does_no_reshape_work() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            openapp_text::install_default_text_model_registry_factory();

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5D41).unwrap()));
            let root: Box<dyn openapp_widget::Widget> = runtime
                .scope_run(|| Box::new(column().child(plain_field().font_size(20.0).build())));
            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);

            // Count DrawParagraph calls per frame WITHOUT the paragraph-required
            // `render` (which panics on a paragraph-less frame).
            let paint_count = |runtime: &mut Runtime| -> usize {
                runtime.layout(VIEWPORT);
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);
                painter.paragraph_calls().count()
            };

            let f1 = paint_count(&mut runtime);
            // Mutate NOTHING between the frames.
            let f2 = paint_count(&mut runtime);
            drop(runtime);

            eprintln!("[sweep-tf] steady frame paragraph counts: f1={f1} f2={f2}");
            assert!(
                f1 >= 1,
                "frame 1 (first paint after mount) must shape the field's text at \
                 least once; got {f1}. A zero here means the field never painted — \
                 the arm below would be vacuous."
            );
            assert_eq!(
                f2, 0,
                "with NOTHING changed between frames, the runtime's damage tracking \
                 must find the field clean and skip its paint entirely — frame 2 \
                 must record ZERO DrawParagraph calls (no re-shape work); got {f2}. \
                 A non-zero count means an unchanged field is being needlessly \
                 re-shaped every frame (the blink-blast-radius class of defect)."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// SECTION E — a property and `.style(..)` are ONE declaration: last call wins
// ═════════════════════════════════════════════════════════════════════════

/// **`.font_size(30)` and `.style(Style { font_size: Some(10), .. })` write the
/// SAME field of the widget's declared base, so the LATER call wins — single,
/// clean resolution on BOTH ink and box; the earlier value contributes
/// nothing.**
///
/// Card `style-one-storage` (the two stores became one; before it, the
/// property won whatever the call order). The "single scale" guarantee holds
/// either way: the winner is applied exactly once — `.font_size(30)` LAST is
/// byte-identical to the builder-only 30pt field and 3× the 10pt one, and
/// `.style(font_size: 10)` LAST is byte-identical to the style-only 10pt
/// field.
///
/// AP#18: make the base slot beat the property again → the
/// `.style(..)`-last arm still passes but the `.font_size(..)`-last arm
/// collapses onto 10pt, RED.
#[test]
fn declared_font_size_last_call_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };

            // `.font_size(30)` LAST: it wins.
            let both = frame_of(0x5E01, || {
                plain_field()
                    .style(Style::default().with_font_size(openapp_style::FontSize::Px(10.0)))
                    .font_size(30.0)
            });
            // The other order: `.style(font_size: 10)` LAST wins instead.
            let style_last = frame_of(0x5E04, || {
                plain_field().font_size(30.0).style(Style::default().with_font_size(openapp_style::FontSize::Px(10.0)))
            });
            let style_only = frame_of(0x5E02, || {
                plain_field().style(Style::default().with_font_size(openapp_style::FontSize::Px(10.0)))
            });
            let builder_only = frame_of(0x5E03, || plain_field().font_size(30.0));

            eprintln!(
                "[sweep-tf] precedence size: both ink={} box={}; style_only ink={} \
                 box={}; builder_only ink={} box={}",
                both.ink.width,
                both.box_rect.size.height,
                style_only.ink.width,
                style_only.box_rect.size.height,
                builder_only.ink.width,
                builder_only.box_rect.size.height
            );

            // The LATER call wins on the INK: `.font_size(30)` last is
            // byte-identical to the builder-only 30pt field.
            assert!(
                (both.ink.width - builder_only.ink.width).abs() < 0.01,
                "with `.style(font_size: 10)` then `.font_size(30)`, the shaped ink \
                 must be byte-identical to the builder-only 30pt field ({} vs {}). \
                 A difference means the 10 leaked into the resolution (not a clean \
                 single-source win).",
                both.ink.width,
                builder_only.ink.width
            );
            // …and the OTHER order is byte-identical to the style-only 10pt one.
            assert!(
                (style_last.ink.width - style_only.ink.width).abs() < 0.01,
                "with `.font_size(30)` then `.style(font_size: 10)`, the shaped ink \
                 must be byte-identical to the style-only 10pt field ({} vs {}) — \
                 the later call wins, whichever builder made it",
                style_last.ink.width,
                style_only.ink.width
            );
            // ... and is 3× the style-only field (30 / 10).
            let r = both.ink.width / style_only.ink.width;
            assert!(
                (r - 3.0).abs() < 0.06,
                "the both-set ink must be 3× the style-only (10pt) ink (30 / 10); \
                 got ratio {r} ({} vs {}). A ratio of 1.0 means the builder was \
                 IGNORED and the style's 10 won.",
                both.ink.width,
                style_only.ink.width
            );
            // Builder wins on the BOX too (the measure path honours precedence).
            assert!(
                (both.box_rect.size.height - box_height_for(30.0)).abs() < 0.01,
                "the both-set box must reserve the 30pt closed-field row {} (the stock border survives the base slot) (builder wins on the \
                 measure path); got {}",
                box_height_for(30.0),
                both.box_rect.size.height
            );
            assert!(
                (style_only.box_rect.size.height - box_height_for(10.0)).abs() < 0.01,
                "the style-only box must reserve the 10pt closed-field row {} (the cascade drives \
                 the box when no builder override is present); got {}",
                box_height_for(10.0),
                style_only.box_rect.size.height
            );
        });
    });
}

/// **`.style(Style { font_weight: Some(Bold), .. })` then
/// `.font_weight(Regular)` shapes REGULAR — the later call wins.**
///
/// The strongest precedence proof: the loser (the earlier Bold) is a
/// NON-default, visible value, and the later Regular defeats it. The both-set
/// field's ink is regular (narrower), NOT the bold a style-only field shapes.
#[test]
fn declared_font_weight_last_call_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let both = frame_of(0x5E11, || {
                plain_field()
                    .style(Style::default().with_font_weight(FontWeight::Bold))
                    .font_weight(FontWeight::Regular)
            });
            let bold_style_only = frame_of(0x5E12, || {
                plain_field().style(Style::default().with_font_weight(FontWeight::Bold))
            });

            eprintln!(
                "[sweep-tf] precedence weight: both(builder Regular)={} \
                 style_only(Bold)={}",
                both.ink.width, bold_style_only.ink.width
            );
            assert!(
                bold_style_only.ink.width > both.ink.width + 0.5,
                "`.style(font_weight: Bold)` then `.font_weight(Regular)` must shape \
                 REGULAR (narrower) ink than the style-only Bold field; got both={} \
                 vs bold={}. Equal means the later call did not win (the earlier \
                 Bold leaked through).",
                both.ink.width,
                bold_style_only.ink.width
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// SECTION F — the single-line alignment offset (Card A: 662209734)
// ═════════════════════════════════════════════════════════════════════════

/// **`.text_align(Center)` is EXACTLY midway between Start and End, and the
/// end-of-text caret tracks the shifted ink.**
///
/// A `TextField` shapes at `f32::INFINITY` (Skia alignment is a no-op there), so
/// the field applies a pure horizontal OFFSET at paint: Start=0, Center=slack/2,
/// End=slack. Reading three origins off one width makes the relationship exact
/// and font-independent: `center - start == (end - start) / 2`.
///
/// AP#18: force `single_line_align_offset` to `0.0` → all three origins collapse
/// onto PADDING.left, RED.
#[test]
fn align_center_is_exactly_midway_between_start_and_end() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let width = 360.0;
            let (_s, start) = paint_focused("Hello", width, |b| b);
            let (_c, center) = paint_focused("Hello", width, |b| b.text_align(TextAlign::Center));
            let (_e, end) = paint_focused("Hello", width, |b| b.text_align(TextAlign::End));

            let so = paragraph_origin_x(&start);
            let co = paragraph_origin_x(&center);
            let eo = paragraph_origin_x(&end);
            let center_ink = ink_width(&center);
            let center_caret = caret_x(&center);

            eprintln!("[sweep-tf] align origins start={so} center={co} end={eo}");

            // Ordered, all distinct.
            assert!(
                co > so + 20.0 && eo > co + 20.0,
                "Start < Center < End painted origins must be strictly ordered on \
                 a wide field; got start={so} center={co} end={eo}. Equal origins \
                 mean the alignment offset was never applied (Skia alignment is a \
                 no-op at f32::INFINITY)."
            );
            // Center is exactly the midpoint of the Start..End slack.
            assert!(
                ((co - so) - (eo - so) / 2.0).abs() < 1.0,
                "Center must sit EXACTLY midway between Start and End: \
                 (center - start) = {} must equal (end - start)/2 = {}. A skew \
                 means the Center offset is not slack/2.",
                co - so,
                (eo - so) / 2.0
            );
            // The caret tracks the shifted ink's right edge.
            assert!(
                (center_caret - (co + center_ink)).abs() < 2.0,
                "the end-of-text caret must track the SHIFTED ink's right edge \
                 (origin {co} + ink {center_ink} = {}); got caret {center_caret}. \
                 A gap means a caret x-site missed the alignment offset the \
                 paragraph received.",
                co + center_ink
            );
        });
    });
}

/// **`.text_align(End)` (LTR) pins the ink's right edge to the content right
/// edge (`width - PADDING.right`).**
#[test]
fn align_end_pins_ink_to_content_right_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let width = 360.0;
            let (_f, end) = paint_focused("Hello", width, |b| b.text_align(TextAlign::End));
            let origin = paragraph_origin_x(&end);
            let ink = ink_width(&end);
            let right_edge = origin + ink;
            let content_right = width - PAD_R;

            eprintln!("[sweep-tf] end right_edge={right_edge} content_right={content_right}");
            assert!(
                (right_edge - content_right).abs() < 2.0,
                "`.text_align(End)` (LTR) must pin the ink's right edge to \
                 width - PADDING.right = {content_right}; got {right_edge} (origin \
                 {origin} + ink {ink}). A right edge near the LEFT padding means \
                 End did not shift the ink."
            );
        });
    });
}

/// **Alignment NEVER re-shapes the single-line ink (the INFINITY invariant).**
///
/// The offset is a pure paint displacement; the shaped-glyph box stays byte-
/// identical between Center and Start. A difference would mean the fix abandoned
/// INFINITY shaping (dropping overflow glyphs / breaking the caret) instead of a
/// pure origin offset.
#[test]
fn align_does_not_reshape_the_single_line_ink() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let start = frame_of(0x5F01, plain_field);
            let center = frame_of(0x5F02, || plain_field().text_align(TextAlign::Center));
            let end = frame_of(0x5F03, || plain_field().text_align(TextAlign::End));

            eprintln!(
                "[sweep-tf] align ink start={} center={} end={}",
                start.ink.width, center.ink.width, end.ink.width
            );
            assert!(
                (center.ink.width - start.ink.width).abs() < 0.01
                    && (end.ink.width - start.ink.width).abs() < 0.01,
                "`.text_align(Center/End)` must leave the shaped-glyph box BYTE-\
                 IDENTICAL to Start (start={} center={} end={}); the alignment is a \
                 pure paint OFFSET, not a re-shape.",
                start.ink.width,
                center.ink.width,
                end.ink.width
            );
        });
    });
}

/// **The i18n headline: an RTL run under DEFAULT (Start) alignment sits at the
/// RIGHT edge, not the left.**
///
/// `Start` under an RTL base direction (UAX-9 first-strong resolves the Arabic
/// run Rtl) resolves to the RIGHT edge; an LTR run under the same default left-
/// pins. This is the whole "there are other languages than English" defect.
///
/// AP#18: force `single_line_align_offset` to `0.0` → the RTL run left-pins at
/// PADDING.left like the LTR run, RED.
///
/// A field starts where the WINDOW starts — the Arabic run is painted in an RTL
/// window, and the same run in an LTR window LEFT-pins.
#[test]
fn rtl_run_sits_at_right_edge_under_default_align() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let width = 360.0;
            let (_l, ltr) = paint_focused("Hello", width, |b| b);
            let (_r, rtl) = paint_focused_in(RTL_TEXT, width, openapp_geo::LayoutDirection::Rtl, |b| b);
            let (_x, rtl_in_ltr) = paint_focused(RTL_TEXT, width, |b| b);
            let rtl_in_ltr_origin = paragraph_origin_x(&rtl_in_ltr);
            assert!(
                (rtl_in_ltr_origin - PAD_L).abs() < 2.0,
                "the Arabic run in a LEFT-to-right window must LEFT-pin at PADDING.left \
                 ({PAD_L}) — a field starts where its window starts (w5-105a Q2); got {rtl_in_ltr_origin}"
            );

            let ltr_origin = paragraph_origin_x(&ltr);
            let rtl_origin = paragraph_origin_x(&rtl);
            let rtl_ink = ink_width(&rtl);
            let rtl_right = rtl_origin + rtl_ink;
            let content_right = width - PAD_R;

            eprintln!(
                "[sweep-tf] rtl ltr_origin={ltr_origin} rtl_origin={rtl_origin} \
                 rtl_right={rtl_right} content_right={content_right}"
            );
            assert!(
                (ltr_origin - PAD_L).abs() < 2.0,
                "an LTR string under default (Start) alignment must LEFT-pin at \
                 PADDING.left ({PAD_L}); got {ltr_origin}"
            );
            assert!(
                rtl_origin > ltr_origin + 20.0,
                "an RTL string (Arabic) under DEFAULT alignment must sit RIGHT of \
                 an LTR string's left-pinned origin — Start resolves to the RIGHT \
                 edge under an RTL base direction; got rtl {rtl_origin} vs ltr \
                 {ltr_origin}. Equal means the field LEFT-pinned the RTL run (the \
                 i18n defect)."
            );
            assert!(
                (rtl_right - content_right).abs() < 2.0,
                "the RTL run's right edge must sit at the content right edge \
                 ({content_right}); got {rtl_right}"
            );
        });
    });
}

/// **A centre-of-field click lands on an INTERIOR byte of the CENTRED text, not
/// on the Start clamp-to-end (the click path receives the alignment offset).**
///
/// The paint arms observe the paragraph + caret (which share `text_origin`);
/// this arm independently pins the CLICK path (`place_caret_at`'s
/// `EditTarget.pad_left`). A centre click on a short LEFT-pinned Start field
/// clamps to the model end; the same click on CENTRED text lands inside it.
///
/// AP#18: force `single_line_align_offset` to `0.0` → the centre click on the
/// centred text resolves to the same end-clamp as the Start field, RED.
#[test]
fn align_center_hit_test_lands_on_interior_glyph() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let text = "Hello world";
            let start_byte = caret_byte_after_center_click(text, None, 360.0);
            let center_byte = caret_byte_after_center_click(text, Some(TextAlign::Center), 360.0);

            eprintln!("[sweep-tf] centre-click byte start={start_byte} center={center_byte}");
            assert_eq!(
                start_byte,
                text.len(),
                "sanity: a centre click on a left-pinned short field clamps to the \
                 model end ({}); got {start_byte}",
                text.len()
            );
            assert!(
                center_byte < start_byte && center_byte > 0,
                "a centre-of-field click must land on an INTERIOR byte of the \
                 CENTRED text (0 < {center_byte} < {start_byte}). Equal to the \
                 Start clamp means the hit-test (place_at) did not receive the \
                 alignment offset — the caret lands on a different glyph than the \
                 user clicked."
            );
        });
    });
}
