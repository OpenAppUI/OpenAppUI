//! **TextArea typography — EXHAUSTIVE sweep of the §8 cascade → the shaper.**
//!
//! Sibling sweep to `behav_text_field_typography.rs` (the single-line slice) —
//! but this file exercises the parts that are UNIQUE to a multi-line editor,
//! where the single-line field is (by construction) silent:
//!
//! * **`soft_wrap` × the resolved size on BOTH `shape_width` branches.**
//!   `TextArea::paint` picks `shape_width = soft_wrap ? bounds.width : INFINITY`;
//!   the two are genuinely different shaping calls, so the resolved size must be
//!   proven to reach EACH.
//! * **`.text_align(..)` across MULTIPLE lines** — the field shapes its one line
//!   at `f32::INFINITY` (Skia alignment is a no-op there, so the field fakes it
//!   with a paint OFFSET; see `behav_text_field_typography`), but a `TextArea`
//!   shapes at a FINITE content width where Skia aligns EACH line INDEPENDENTLY
//!   inside the box. This sweep pins that independence directly: a two-line
//!   paragraph whose lines differ in width places its two line-start carets at
//!   DIFFERENT x under `Center`/`End` and the SAME x under `Start`.
//! * **A `Signal<f32>`-driven `.font_size(..)` re-wraps + re-measures a LIVE
//!   mounted area** — the reactive builder path (`MaybeSignal::signal`) plus the
//!   `TypographyKey` cache-bust, in the real user scenario (one mounted window,
//!   the size moves underneath it).
//! * **The line-box height tracks the resolved size** — a fixed line count grows
//!   ~proportionally with the font, and the caret bar spans the resolved line box.
//!
//! Plus the full builder matrix the field slice covers, replayed against the
//! area: `text_scale` (inherit + override arms), `.font_size`, a themed body
//! size (the cascade inherit arm), `.font_family("Menlo")`, `.font_weight(Bold)`
//! (the `has_typography_override` trap), and italic via **Georgia** (the default
//! face has NO distinct italic variant — an italic assertion on it is vacuous;
//! Georgia has a real slanted face, so it is the only honest observable).
//!
//! # The band-aid-immune observables
//!
//! Every arm drives the PRODUCTION layout + paint walk over a real `text_area(..)`
//! (either through `Runtime::layout`+`Runtime::paint`, or a focused stand-alone
//! `Renderable::paint` for the caret-positioned arms) and reads what the painter
//! actually recorded:
//!
//! * **the ink** — the `DrawParagraph` intrinsic size (the real shaped-glyph box);
//! * **the caret** — the single 1px-wide `FillRect` a FOCUSED area paints
//!   (`CARET_WIDTH = 1.0`), whose x/height ride the shaped paragraph's geometry.
//!
//! There is deliberately NO "box" arm (unlike the `TextField` sweep):
//! `TextArea::layout` returns `c.max` unconditionally and is `IntrinsicFill` by
//! design (its size comes from its parent, never its content — P4.15.14-a0c
//! ruling #7), so the cascade reaches the INK and the caret, and the box contract
//! is untouched.
//!
//! # AP#18 revert-replay (executed, not reasoned)
//!
//! * **The big hammer.** Replace, in `TextArea::paint`'s shape block, `let
//!   text_style = self.resolve_text_style(&computed, computed.color);` with `let
//!   text_style = openapp_text::TextStyle::plain(Self::DEFAULT_FONT_SIZE,
//!   computed.color);` → the ink freezes at 14px / system-default face / Regular
//!   / upright / Start, so EVERY size / family / weight / italic / align / caret /
//!   soft_wrap / signal-rewrap arm flips RED. Executed and observed (see the
//!   report accompanying the commit).
//! * **Align-only.** Drop `s.align = self.resolved_text_align(theme);` from the
//!   `else` arm of `TextArea::resolve_text_style` (and swap the styled arm's
//!   `align:` to `TextAlign::Start`) → the multi-line align arms flip RED while
//!   size/family/weight stay green.
//! * **The cache key.** Pass the constant `&TypographyKey::plain(
//!   Self::DEFAULT_FONT_SIZE)` at `TextArea::paint`'s `get_or_build` call (stop
//!   passing `self.typography_key(&computed)`) → the LIVE-mounted re-shape arms
//!   (`live_text_scale_...`, `signal_font_size_...`) flip RED (the second frame
//!   serves the paragraph shaped at the old size), while the fresh-area arms stay
//!   green (a cold cache has no stale entry to serve).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Styleable;
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, FontStyle, FontWeight, Style, TextAlign,
};
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory};
use openapp_widget::{Runtime, Widget, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{text_area, TextAreaBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

/// Wide enough that a `soft_wrap` area never wraps `CONTENT` even at 24pt, so
/// the un-wrapped arms measure a genuine single-line advance, AND wide enough
/// that a Center/End alignment has real slack to move the ink into.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 300.0,
};

/// Fixed single-line shaping content — its ink width scales linearly with
/// `font_size`, so a ratio compare is exact.
const CONTENT: &str = "Hello world";

/// Ratio tolerance. Skia shaping is sub-pixel exact at integer font sizes; this
/// only absorbs f32 division noise.
const EPS: f32 = 0.02;

// ─────────────────────────────────────────────────────────────────────────
// Runtime-driven INK harness (mirrors behav_text_area_typography's `ink_of`)
// ─────────────────────────────────────────────────────────────────────────

/// Mount `build()`'s area as the `Runtime` root, run a genuine layout + paint
/// pass, and return the recorded `DrawParagraph` intrinsic size (THE INK).
/// Panics loudly if the area never shaped a paragraph, so no arm passes
/// vacuously.
fn ink_of(
    seed: u64,
    build: impl FnOnce() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Size {
    ink_of_at(seed, VIEWPORT, build)
}

/// [`ink_of`] at an explicit viewport — the `soft_wrap` arms need a narrow well
/// so the wrap width (which IS the viewport width for a bare-root area) bites.
fn ink_of_at(
    seed: u64,
    viewport: Size,
    build: impl FnOnce() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Size {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // A bare `TextArea` root is handed the exact viewport constraints and fills
    // them (IntrinsicFill) — the contract, and exactly what the `soft_wrap` arms
    // want: the wrap width IS the viewport width.
    let root: Box<dyn Widget> = runtime.scope_run(|| Box::new(build().build()));
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    runtime.layout(viewport);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    let ink = painter
        .paragraph_calls()
        .map(|(_, size)| size)
        .next()
        .expect("no DrawParagraph recorded — the area never shaped its text");

    drop(runtime);
    ink
}

/// Set the live accessibility `text_scale`, render, then reset the prefs so a
/// sibling test on the shared worker cannot inherit the scale.
fn ink_at_scale(
    scale: f32,
    seed: u64,
    build: impl FnOnce() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Size {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let ink = ink_of(seed, build);
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    ink
}

fn plain_area() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>> {
    text_area(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
}

// ─── The accessibility text_scale — inherit AND override arms ────────────

/// **A live `text_scale` change resizes a real `TextArea`'s ink.** The headline
/// low-vision defect: at `text_scale = S` the shaped ink is exactly `S×` wide.
#[test]
fn text_scale_resizes_the_area_inherit_arm() {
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
            let scale = 1.5_f32;

            let base = ink_at_scale(1.0, 0xB001, plain_area);
            let scaled = ink_at_scale(scale, 0xB002, plain_area);

            eprintln!("[TA-sweep] text_scale inherit: {base:?} -> {scaled:?}");
            assert!(
                base.width > 1.0,
                "degenerate base ink {base:?} — the area never shaped; the ratio \
                 below would be vacuous"
            );
            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a TextArea at text_scale={scale} must shape its text {scale}× as \
                 wide as at 1.0×; got ratio {r} ({} vs {}). 1.0 means paint still \
                 shapes at the hardcoded DEFAULT_FONT_SIZE and the macOS 'larger \
                 text' preference does not reach any editable widget.",
                scaled.width,
                base.width
            );
        });
    });
}

/// **The `text_scale` OVERRIDE arm** — an explicitly `.font_size(..)`-sized area
/// still scales. The `None` arm scales via the cascade; an explicit override
/// never enters that cascade and must be multiplied by hand. Miss it and a
/// user-sized area freezes at 1.0× while body text scales — the regression on
/// the arm the inherit witness cannot see.
#[test]
fn text_scale_resizes_a_font_sized_area_override_arm() {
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
            let scale = 1.5_f32;

            let sized = || plain_area().font_size(20.0);
            let base = ink_at_scale(1.0, 0xB011, sized);
            let scaled = ink_at_scale(scale, 0xB012, sized);

            eprintln!("[TA-sweep] text_scale override(20pt): {base:?} -> {scaled:?}");
            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a `.font_size(20.0)` TextArea at text_scale={scale} must still \
                 shape {scale}× as wide (20*1.5=30pt); got ratio {r} ({} vs {}). \
                 1.0 means the override arm of resolved_font_size dropped the \
                 text_scale multiply.",
                scaled.width,
                base.width
            );
        });
    });
}

// ─── The builder / cascade size + family reach the ink ──────────────────

/// **`.font_size(24.0)` reaches the shaped paragraph — width AND line height.**
#[test]
fn font_size_builder_grows_ink_and_line_height() {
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
            let default = ink_of(0xB021, plain_area);
            let big = ink_of(0xB022, || plain_area().font_size(24.0));

            eprintln!("[TA-sweep] font_size 24: {default:?} -> {big:?}");
            let rw = big.width / default.width;
            assert!(
                (rw - 24.0 / 14.0).abs() < 0.05,
                "`.font_size(24.0)` must shape the text at 24pt over the 14pt \
                 default (width ratio ≈ {:.3}); got {rw} ({} vs {}). 1.0 means the \
                 builder is inert — paint still shapes at DEFAULT_FONT_SIZE.",
                24.0 / 14.0,
                big.width,
                default.width
            );
            // A one-line paragraph's intrinsic HEIGHT is that line's advance, which
            // is font-size-driven — an independent consumer of the resolved size.
            let rh = big.height / default.height;
            assert!(
                (rh - 24.0 / 14.0).abs() < 0.1,
                "a 24pt one-line paragraph's line advance must be ≈24/14× the 14pt \
                 default's; got height ratio {rh} ({} vs {}).",
                big.height,
                default.height
            );
        });
    });
}

/// **A themed body `font_size` (no builder override) reaches the ink** — the
/// `None` arm of `resolved_font_size`, the cascade INHERIT path.
#[test]
fn themed_body_font_size_reaches_the_area_inherit() {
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

            let ink_at_body = |body: f32, seed: u64| {
                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
                let root: Box<dyn Widget> = runtime.scope_run(|| Box::new(plain_area().build()));
                let mut theme = ComputedStyle::root_default();
                theme.font_size = body;
                runtime.set_theme(theme);
                let (root_id, _h) = runtime.insert_dyn_scoped(root);
                runtime.set_root(root_id);
                runtime.layout(VIEWPORT);
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);
                let ink = painter
                    .paragraph_calls()
                    .map(|(_, s)| s)
                    .next()
                    .expect("the area never shaped its text");
                drop(runtime);
                ink
            };

            let at_14 = ink_at_body(14.0, 0xB031);
            let at_28 = ink_at_body(28.0, 0xB032);

            eprintln!("[TA-sweep] themed body 14 {at_14:?} -> 28 {at_28:?}");
            let r = at_28.width / at_14.width;
            assert!(
                (r - 2.0).abs() < EPS,
                "a theme whose body font_size is 28 must shape an un-overridden \
                 TextArea's text 2× as wide as a 14pt body theme (the cascade \
                 INHERIT arm); got ratio {r} ({} vs {}). 1.0 means paint ignored \
                 the resolved `computed.font_size`.",
                at_28.width,
                at_14.width
            );
        });
    });
}

/// **`.font_family("Menlo")` reaches the shaped paragraph.** Menlo is fixed-pitch,
/// so its advance for `CONTENT` differs from the proportional system default by
/// far more than any f32 noise — the family observed as DIFFERENT ink at an
/// identical size.
#[test]
fn font_family_menlo_shapes_different_ink() {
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
            let default = ink_of(0xB041, plain_area);
            let menlo = ink_of(0xB042, || plain_area().font_family("Menlo"));

            eprintln!("[TA-sweep] family default {default:?} vs Menlo {menlo:?}");
            assert!(
                (menlo.width - default.width).abs() > 1.0,
                "`.font_family(\"Menlo\")` must shape DIFFERENT ink from the \
                 system-default face at the same size; got {} vs {}. Identical \
                 widths mean the family never reached Skia (paint shaped through \
                 `TextStyle::plain`, whose family is the empty string).",
                menlo.width,
                default.width
            );
        });
    });
}

// ─── Weight / italic — builder AND cascade, the has_typography_override trap ─

/// **`.font_weight(Bold)` builder on a DEFAULT theme reaches the ink — THE
/// `has_typography_override` trap.** `.font_weight(Bold)` sets the builder
/// override while `theme.font_weight` stays `Regular`. `has_typography_override`
/// MUST read the RESOLVED weight; reading `theme.font_weight` would return
/// `false`, take the `plain` else-arm, and DROP the bold.
///
/// **AP#18:** point `has_typography_override` back at `theme.font_weight` →
/// this arm flips RED (bold ink collapses onto regular).
#[test]
fn font_weight_builder_bold_reaches_ink() {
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
            let regular = ink_of(0xB051, plain_area);
            let bold = ink_of(0xB052, || plain_area().font_weight(FontWeight::Bold));

            eprintln!("[TA-sweep] weight builder: regular {regular:?} bold {bold:?}");
            assert!(
                (bold.width - regular.width).abs() > 0.5,
                "`.font_weight(FontWeight::Bold)` on a DEFAULT theme must shape a \
                 BOLD face (a different advance from Regular); got {} vs {}. Equal \
                 means `has_typography_override` tested `theme.font_weight` (still \
                 Regular) instead of the RESOLVED weight, took the `plain` else-arm, \
                 and DROPPED the builder's bold.",
                bold.width,
                regular.width
            );
        });
    });
}

/// **A cascaded `font_weight` (`.style(Style { font_weight, .. })`) reaches the
/// ink** — the §8 surface that resolved and was discarded, distinct from the
/// dedicated builder above.
#[test]
fn cascaded_weight_bold_reaches_ink() {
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
            let regular = ink_of(0xB053, plain_area);
            let bold = ink_of(0xB054, || {
                plain_area().style(Style::default().with_font_weight(FontWeight::Bold))
            });

            eprintln!("[TA-sweep] weight cascade: regular {regular:?} bold {bold:?}");
            assert!(
                (bold.width - regular.width).abs() > 0.5,
                "`.style(Style {{ font_weight: Some(Bold), .. }})` must shape a BOLD \
                 face; got {} vs {}. Equal means the cascaded weight was dropped on \
                 the way to the shaper.",
                bold.width,
                regular.width
            );
        });
    });
}

/// **`.font_style(Italic)` builder reaches the ink — held at Georgia.** The
/// default face has no distinct italic variant, so the family is held CONSTANT
/// at Georgia (a real slanted face) so the italic bit is the ONLY variable.
#[test]
fn font_style_italic_builder_reaches_ink_georgia() {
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
            let upright = ink_of(0xB061, || plain_area().font_family("Georgia"));
            let italic = ink_of(0xB062, || {
                plain_area()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!("[TA-sweep] style builder Georgia: upright {upright:?} italic {italic:?}");
            assert!(
                (italic.width - upright.width).abs() > 0.5,
                "`.font_style(FontStyle::Italic)` must shape an ITALIC face; got {} \
                 vs {} at the SAME family (Georgia) and size, so the italic bit is \
                 the only variable. Equal means the builder's font_style was dropped.",
                italic.width,
                upright.width
            );
        });
    });
}

/// **A cascaded `font_style` (`.style(Style { font_style, .. })`) reaches the
/// ink — held at Georgia.** The cascade twin of the builder arm above.
#[test]
fn cascaded_italic_reaches_ink_georgia() {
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
            let upright = ink_of(0xB063, || plain_area().font_family("Georgia"));
            let italic = ink_of(0xB064, || {
                plain_area()
                    .font_family("Georgia")
                    .style(Style::default().with_font_style(FontStyle::Italic))
            });

            eprintln!("[TA-sweep] style cascade Georgia: upright {upright:?} italic {italic:?}");
            assert!(
                (italic.width - upright.width).abs() > 0.5,
                "`.style(Style {{ font_style: Some(Italic), .. }})` must shape an \
                 ITALIC face; got {} vs {} at the SAME family (Georgia) and size. \
                 Equal means the cascaded font_style was dropped.",
                italic.width,
                upright.width
            );
        });
    });
}

// ─── soft_wrap × the resolved size — BOTH shape_width branches ───────────

/// Long enough to wrap several times in the narrow well below at BOTH sizes.
const LONG: &str = "The quick brown fox jumps over the lazy dog while the \
                    industrious badger quietly reticulates splines";
const NARROW: Size = Size {
    width: 200.0,
    height: 400.0,
};

fn long_area() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>> {
    text_area(EditHistory::new(openapp_text::GapBuffer::from(LONG)))
}

/// **The FINITE `shape_width` branch — `soft_wrap(true)` shapes at the resolved
/// size.** A bigger font fits fewer glyphs per line ⇒ MORE, TALLER lines, so the
/// wrapped ink HEIGHT must grow. (Width is the WRONG axis: `intrinsic_size().width`
/// is Skia's wrap-INDEPENDENT `max_intrinsic_width`, identical wrapped vs not.)
#[test]
fn soft_wrap_true_bigger_font_wraps_taller() {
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

            let wrapped_14 = ink_of_at(0xB071, NARROW, || long_area().soft_wrap(true));
            let wrapped_24 = ink_of_at(0xB072, NARROW, || {
                long_area().soft_wrap(true).font_size(24.0)
            });
            let nowrap_14 = ink_of_at(0xB073, NARROW, || long_area().soft_wrap(false));

            eprintln!(
                "[TA-sweep] soft_wrap=true: 14pt {wrapped_14:?} 24pt {wrapped_24:?}; \
                 nowrap_14 {nowrap_14:?}"
            );
            // Fixture sanity: the branches genuinely differ — LONG wraps to several
            // lines in the narrow well and does NOT wrap at INFINITY, so the wrapped
            // ink is multiples taller. Without this the height compare could be two
            // un-wrapped single lines and prove nothing about `shape_width`.
            assert!(
                wrapped_14.height > nowrap_14.height * 2.0,
                "fixture sanity: at 14pt in a {}px well, soft_wrap(true) must wrap \
                 LONG to several lines while soft_wrap(false) shapes ONE line — the \
                 wrapped ink must be multiples taller; got {} vs {}.",
                NARROW.width,
                wrapped_14.height,
                nowrap_14.height
            );
            assert!(
                wrapped_24.height > wrapped_14.height + 1.0,
                "a `.font_size(24.0)` soft_wrap TextArea must wrap the SAME text into \
                 more/taller lines than at the 14pt default — the ink height must \
                 grow; got {} vs {}. Equal heights mean the resolved size never \
                 reached the shaper on the soft_wrap (finite shape_width) branch.",
                wrapped_24.height,
                wrapped_14.height
            );
        });
    });
}

/// **The INFINITY `shape_width` branch — `soft_wrap(false)` shapes at the
/// resolved size.** `shape_width = INFINITY` ⇒ exactly ONE line, whose advance
/// scales with the resolved size. The one-line height ratio ≈ 24/14 also proves
/// the INFINITY branch was actually taken (the same text wraps to several lines
/// otherwise).
#[test]
fn soft_wrap_false_infinity_scales_single_line() {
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

            let nowrap_14 = ink_of_at(0xB075, NARROW, || long_area().soft_wrap(false));
            let nowrap_24 = ink_of_at(0xB076, NARROW, || {
                long_area().soft_wrap(false).font_size(24.0)
            });
            // A soft-wrapped twin at 14pt — must be much taller (many lines),
            // proving the no-wrap frames really are single-line (INFINITY taken).
            let wrapped_14 = ink_of_at(0xB077, NARROW, || long_area().soft_wrap(true));

            eprintln!(
                "[TA-sweep] soft_wrap=false: 14pt {nowrap_14:?} 24pt {nowrap_24:?}; \
                 wrapped_14 {wrapped_14:?}"
            );
            assert!(
                wrapped_14.height > nowrap_14.height * 2.0,
                "fixture sanity: soft_wrap(false) must shape ONE line (INFINITY \
                 branch) while soft_wrap(true) wraps to several — got no-wrap height \
                 {} vs wrapped {}. Near-equal means INFINITY was not taken.",
                nowrap_14.height,
                wrapped_14.height
            );
            let r = nowrap_24.height / nowrap_14.height;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.1,
                "a `.font_size(24.0)` no-wrap TextArea must shape its single line at \
                 a 24/14× taller advance (ratio ≈ {:.3}); got {r} ({} vs {}). 1.0 \
                 means the resolved size never reached the shaper on the INFINITY \
                 branch.",
                24.0 / 14.0,
                nowrap_24.height,
                nowrap_14.height
            );
        });
    });
}

/// **The line-box height tracks the resolved size across a FIXED line count.**
/// A two-hard-`\n`-line paragraph in a wide well (no soft-wrap) is exactly two
/// lines at every size, so its total ink height scales ~linearly with the font —
/// the multi-line measure counterpart of the single-line height arm.
#[test]
fn two_hard_lines_total_height_scales_with_size() {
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
            let two_line = || {
                text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "Line one\nLine two",
                )))
            };

            let h14 = ink_of(0xB081, two_line).height;
            let h28 = ink_of(0xB082, || two_line().font_size(28.0)).height;

            eprintln!("[TA-sweep] two-line total height: 14pt {h14} -> 28pt {h28}");
            assert!(
                h14 > 1.0,
                "fixture sanity: the two-line paragraph must have real height; got {h14}"
            );
            let r = h28 / h14;
            assert!(
                (r - 2.0).abs() < 0.1,
                "two hard `\\n` lines at 28pt must reserve ≈2× the total height of \
                 14pt (same line COUNT, each line's advance doubled); got ratio {r} \
                 ({h28} vs {h14}). 1.0 means the resolved size never reached the \
                 multi-line shaper."
            );
        });
    });
}

// ─── A Signal<f32>-driven .font_size re-wraps a LIVE mounted area ────────

/// **A `Signal<f32>`-bound `.font_size(..)` re-wraps + re-measures a LIVE mounted
/// area.** This exercises THREE things at once that the fresh-area arms cannot:
/// the reactive builder path (`MaybeSignal::signal`, read via a subscribing
/// `.get()` at paint), the `TypographyKey` cache-bust (same text, same wrap
/// width, only the size moved), and a genuine re-wrap (a larger font wraps the
/// same text into more/taller lines). ONE area is mounted; the signal is written
/// underneath it — the real user scenario.
///
/// **AP#18 (cache key):** pass the constant `&TypographyKey::plain(
/// DEFAULT_FONT_SIZE)` at `TextArea::paint`'s `get_or_build` → frame 2 serves the
/// stale cached paragraph and the height does not grow (RED). (The big-hammer
/// `plain(DEFAULT_FONT_SIZE)` shape revert also flips it RED, via a frozen size.)
#[test]
fn signal_font_size_rewraps_a_mounted_area() {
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

            let size_sig: Signal<f32> = Signal::new(14.0);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB091).unwrap()));
            let root: Box<dyn Widget> = runtime.scope_run(|| {
                Box::new(
                    long_area()
                        .soft_wrap(true)
                        .font_size(size_sig.clone())
                        .build(),
                )
            });
            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);

            // Frame 1 at 14pt in the narrow well — this POPULATES the cache.
            let mut p1 = MockPainter::new();
            runtime.layout(NARROW);
            runtime.paint(&mut p1 as &mut dyn Painter);
            let ink1 = p1
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 1: the area never shaped its text");

            // The user (or a reactive binding) drives the font size up. Same area,
            // same text, same wrap width.
            size_sig.set(28.0);

            // Frame 2 — the SAME mounted area must re-wrap + re-measure.
            let mut p2 = MockPainter::new();
            runtime.layout(NARROW);
            runtime.paint(&mut p2 as &mut dyn Painter);
            let ink2 = p2
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 2: the area never shaped its text");

            drop(runtime);

            eprintln!("[TA-sweep] signal re-wrap: 14pt {ink1:?} -> 28pt {ink2:?}");
            assert!(
                ink1.height > 1.0,
                "fixture sanity: frame 1 must have real height; got {ink1:?}"
            );
            // A 28pt font both doubles each line's advance AND wraps into more
            // lines, so the total height grows by well more than 1.5×. A frozen or
            // stale-cached second frame reports ≈1.0×.
            let r = ink2.height / ink1.height;
            assert!(
                r > 1.5,
                "a `.font_size(signal)` write 14 -> 28 under an ALREADY-MOUNTED \
                 soft_wrap area must re-wrap + re-measure — its total ink height \
                 must grow well past 1.5× (taller lines AND more of them); got ratio \
                 {r} ({} vs {}). ≈1.0 means either the reactive `.get()` did not \
                 re-shape OR the per-field paragraph cache reported a HIT and served \
                 the paragraph shaped at the OLD size (text, color, version and wrap \
                 width did not move, so only the TypographyKey can tell the frames \
                 apart).",
                ink2.height,
                ink1.height
            );
        });
    });
}

/// **The LIVE accessibility path — ONE mounted area, `text_scale` changed
/// underneath it, must RE-SHAPE.** The `a11y` twin of the signal arm: the SAME
/// area re-shapes because the resolved size moved while its text did not. Pins
/// the `TypographyKey` cache-bust on the accessibility source specifically.
#[test]
fn live_text_scale_change_reshapes_one_mounted_area() {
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
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB0A1).unwrap()));
            let root: Box<dyn Widget> = runtime.scope_run(|| Box::new(plain_area().build()));
            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);

            let mut p1 = MockPainter::new();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut p1 as &mut dyn Painter);
            let ink1 = p1
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 1: the area never shaped its text");

            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = 1.5;
            AccessibilityPreferences::set_system_for_test(prefs);

            let mut p2 = MockPainter::new();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut p2 as &mut dyn Painter);
            let ink2 = p2
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 2: the area never shaped its text");

            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
            drop(runtime);

            eprintln!("[TA-sweep] live text_scale: {ink1:?} -> {ink2:?}");
            let r = ink2.width / ink1.width;
            assert!(
                (r - 1.5).abs() < EPS,
                "a text_scale 1.0 -> 1.5 write under an ALREADY-MOUNTED area must \
                 re-shape its paragraph 1.5× as wide; got ratio {r} ({} vs {}). \
                 Exactly 1.0 means the per-field paragraph cache reported a HIT and \
                 served the paragraph shaped at the OLD scale — only the \
                 TypographyKey can distinguish these two frames.",
                ink2.width,
                ink1.width
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Stand-alone FOCUSED paint — the caret-positioned (multi-line align) arms
// ─────────────────────────────────────────────────────────────────────────

/// A two-hard-line paragraph whose lines differ sharply in width, so each line's
/// independent alignment is a large, robust displacement. Line 1 (`"i"`) is ~4px;
/// line 2 is a wide run that still fits a 600px well un-wrapped at 14pt.
const ML_TEXT: &str = "i\nHello world, a much wider second line goes here";
/// Char index of the START of line 2 (`'i'`=0, `'\n'`=1, `'H'`=2).
const ML_LINE2_START: usize = 2;
/// The default field width for the caret arms — the well the alignment slack is
/// measured against.
const ML_WIDTH: f32 = 600.0;

/// Arabic "مرحبا" — a strong-RTL run. UAX-9 first-strong (`LayoutDirection::Auto`,
/// which `TextStyle::plain` defaults to) resolves its base direction to Rtl, so
/// under the DEFAULT (`Start`) alignment a `TextArea` sits it at the RIGHT edge.
const RTL_TEXT: &str = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";

/// Build a FOCUSED stand-alone `TextArea` over `text`, install the production
/// caret at `caret_char`, run layout + paint into a `MockPainter` at field
/// `width`, and return the recorded calls. Mirrors the `TextField` sweep's
/// `paint_field`. `soft_wrap` defaults to the production `true` (finite
/// `shape_width`, where Skia aligns each line).
fn paint_area(
    text: &str,
    align: Option<TextAlign>,
    caret_char: usize,
    width: f32,
) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = text_area(EditHistory::new(openapp_text::GapBuffer::from(text)));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    let area = b.build();

    // Install the production caret via the same hook `insert_dyn` fires.
    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);
    let caret = area.probe().caret().expect("caret installed post-register");
    caret.set_position(CaretPos(caret_char));

    let bounds_size = Size {
        width,
        height: 400.0,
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
        let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        crate::editor_geometry_fixture::prepare_and_paint(
            &area,
            &mut geometry_owner,
            &mut paint_ctx,
            bounds,
            bounds_size,
        );
    }
    painter.calls
}

/// The x of the single 1px-wide caret `FillRect` a focused area paints. A
/// collapsed caret paints no selection and the background is a `FillRrect`, so
/// the only ~1px-wide `FillRect` is the caret.
fn caret_x(calls: &[PaintCall]) -> f32 {
    caret_rect(calls).origin.x
}

/// The full 1px-wide caret rect (x for alignment, height for the line box).
fn caret_rect(calls: &[PaintCall]) -> Rect {
    let carets: Vec<Rect> = calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, .. } if (rect.size.width - 1.0).abs() < 0.01 => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(
        carets.len(),
        1,
        "expected exactly one 1px-wide caret FillRect; got {carets:?}"
    );
    carets[0]
}

/// **The caret bar spans the RESOLVED line box** — a themed-body 28pt area's
/// caret must not stay a 14pt stub. The caret height comes from
/// `line_box_for_byte` on the SHAPED paragraph, a second independent consumer of
/// the resolved size. Driven through the runtime so the themed body size feeds
/// the cascade.
#[test]
fn caret_height_spans_resolved_line_box() {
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

            let caret_h = |size: Option<f32>, seed: u64| -> f32 {
                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
                let root: Box<dyn Widget> = runtime.scope_run(|| {
                    let b = plain_area();
                    let b = match size {
                        Some(s) => b.font_size(s),
                        None => b,
                    };
                    Box::new(b.build())
                });
                runtime.set_theme(ComputedStyle::root_default());
                let (root_id, _h) = runtime.insert_dyn_scoped(root);
                runtime.set_root(root_id);
                // The caret paints only when the widget holds the arena FOCUS bit
                // (P3.5.7 caret-paint gate).
                // Use the production focus transition.
                runtime.set_focus(Some(root_id));
                runtime.layout(VIEWPORT);
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);
                let caret: Vec<Rect> = painter
                    .rect_fill_calls()
                    .map(|(r, _)| r)
                    .filter(|r| (r.size.width - 1.0).abs() < 0.01)
                    .collect();
                drop(runtime);
                assert_eq!(
                    caret.len(),
                    1,
                    "expected exactly one 1px-wide caret FillRect; got {caret:?}"
                );
                caret[0].size.height
            };

            let default = caret_h(None, 0xB0B1);
            let big = caret_h(Some(24.0), 0xB0B2);

            eprintln!("[TA-sweep] caret height: default {default} -> 24pt {big}");
            assert!(
                default > 1.0,
                "fixture sanity: the default caret must have a real height; got {default}"
            );
            let r = big / default;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.1,
                "a `.font_size(24.0)` TextArea's caret must span the 24pt line box — \
                 ≈24/14× the default's height; got ratio {r} ({big} vs {default}). \
                 1.0 means the caret still measures the paragraph shaped at \
                 DEFAULT_FONT_SIZE (or fell back to the hardcoded 14pt bar)."
            );
        });
    });
}

/// **Multi-line `Start` — every line LEFT-pins.** Under the default alignment the
/// caret at the start of line 1 (narrow `"i"`) and the start of line 2 (wide run)
/// sit at the SAME x ≈ the left edge. This is the baseline the `Center`/`End`
/// arms displace against.
#[test]
fn multiline_start_left_pins_every_line() {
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
            let line1 = caret_x(&paint_area(ML_TEXT, None, 0, ML_WIDTH));
            let line2 = caret_x(&paint_area(ML_TEXT, None, ML_LINE2_START, ML_WIDTH));

            eprintln!("[TA-sweep] multiline Start: line1_start {line1} line2_start {line2}");
            assert!(
                (line1 - line2).abs() < 2.0,
                "under default (Start) alignment, the start-of-line caret for BOTH \
                 lines must LEFT-pin to the same left edge; got line1 {line1} vs \
                 line2 {line2}. A gap means one line was aligned differently from \
                 the other even under Start."
            );
            assert!(
                (line1 - 8.0).abs() < 3.0,
                "Start must left-pin at the content left edge (PADDING.left = 8); \
                 got {line1}"
            );
        });
    });
}

/// **Multi-line `Center` — each line is centred INDEPENDENTLY within the content
/// width.** The two lines differ in width, so their centred left edges differ: the
/// NARROW line 1 is pushed FURTHER RIGHT than the wide line 2. Both are pushed
/// right of their `Start` positions. This is the whole "each line aligned within
/// content width" contract — invisible on the single-line field (INFINITY shape).
#[test]
fn multiline_center_aligns_each_line_independently() {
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
            let l1_start = caret_x(&paint_area(ML_TEXT, None, 0, ML_WIDTH));
            let l2_start = caret_x(&paint_area(ML_TEXT, None, ML_LINE2_START, ML_WIDTH));
            let l1_center = caret_x(&paint_area(ML_TEXT, Some(TextAlign::Center), 0, ML_WIDTH));
            let l2_center = caret_x(&paint_area(
                ML_TEXT,
                Some(TextAlign::Center),
                ML_LINE2_START,
                ML_WIDTH,
            ));

            eprintln!(
                "[TA-sweep] multiline Center: l1 {l1_start}->{l1_center} \
                 l2 {l2_start}->{l2_center}"
            );
            // Both lines move right of Start (Center is not a no-op at finite width).
            assert!(
                l1_center > l1_start + 40.0 && l2_center > l2_start + 40.0,
                "Center must push BOTH lines right of Start; got l1 \
                 {l1_start}->{l1_center}, l2 {l2_start}->{l2_center}."
            );
            // The narrower line 1 is centred FURTHER RIGHT than the wide line 2 —
            // the per-line-independent alignment. A single shared offset would put
            // both starts at the same x.
            assert!(
                l1_center > l2_center + 40.0,
                "the narrow line 1's centred left edge must sit well RIGHT of the \
                 wide line 2's — each line is centred independently within the \
                 content width; got l1 {l1_center} vs l2 {l2_center}. Equal (or \
                 reversed) means the alignment was applied as one whole-paragraph \
                 offset, not per line."
            );
        });
    });
}

/// **Multi-line `End` — each line RIGHT-pins INDEPENDENTLY.** Under `End` each
/// line's END sits at the content right edge, so the start-of-line caret sits at
/// `width - line_width`: the narrow line 1 pushes furthest right, and both are
/// pushed further right than their `Center` positions.
#[test]
fn multiline_end_right_pins_every_line() {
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
            let l2_center = caret_x(&paint_area(
                ML_TEXT,
                Some(TextAlign::Center),
                ML_LINE2_START,
                ML_WIDTH,
            ));
            let l1_end = caret_x(&paint_area(ML_TEXT, Some(TextAlign::End), 0, ML_WIDTH));
            let l2_end = caret_x(&paint_area(
                ML_TEXT,
                Some(TextAlign::End),
                ML_LINE2_START,
                ML_WIDTH,
            ));

            eprintln!(
                "[TA-sweep] multiline End: l1_end {l1_end} l2_end {l2_end} (l2_center {l2_center})"
            );
            // The narrow line 1's start is pushed further right than the wide line
            // 2's start (both right-pinned; the narrower line starts further right).
            assert!(
                l1_end > l2_end + 40.0,
                "under End, the narrow line 1's start-caret must sit well RIGHT of \
                 the wide line 2's — each line right-pins independently; got l1 \
                 {l1_end} vs l2 {l2_end}."
            );
            // End pushes line 2 further right than Center did.
            assert!(
                l2_end > l2_center + 40.0,
                "End must push line 2 further right than Center; got end {l2_end} vs \
                 center {l2_center}."
            );
        });
    });
}

/// **The i18n headline on the area: an RTL run under the DEFAULT alignment sits
/// at the RIGHT edge.** A `TextArea` shapes at a FINITE width with
/// `LayoutDirection::Auto`, so an Arabic run resolves its base direction Rtl and
/// `Start` places its logical start (caret position 0) at the RIGHT edge — while
/// an LTR run's caret-0 left-pins. "There are other languages than English",
/// witnessed on the multi-line widget.
#[test]
fn rtl_line_default_align_sits_at_the_right_edge() {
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
            // Caret at logical position 0 of each single-line area.
            let ltr0 = caret_x(&paint_area("Hello", None, 0, ML_WIDTH));
            let rtl0 = caret_x(&paint_area(RTL_TEXT, None, 0, ML_WIDTH));

            eprintln!("[TA-sweep] rtl default: ltr caret0 {ltr0} rtl caret0 {rtl0}");
            assert!(
                (ltr0 - 8.0).abs() < 3.0,
                "an LTR run under default (Start) alignment must place its caret-0 \
                 at the LEFT content edge (PADDING.left = 8); got {ltr0}"
            );
            assert!(
                rtl0 > ltr0 + 100.0,
                "an Arabic run under DEFAULT alignment must place its logical-start \
                 caret at the RIGHT edge — Start resolves to the right under an RTL \
                 base direction (UAX-9 first-strong, LayoutDirection::Auto); got rtl \
                 caret0 {rtl0} vs ltr caret0 {ltr0}. A left-pinned RTL caret means \
                 the area ignored the run's base direction (the i18n defect)."
            );
        });
    });
}
