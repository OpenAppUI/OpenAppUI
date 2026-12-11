//! **RichTextField / RichTextArea typography SWEEP — the §8 cascade reaches the
//! styled BASE, per-run [`RichStyle`] composes over it in BOTH directions, and
//! the single-line field honours `text_align` as a paint offset.**
//!
//! This is the exhaustive rich-variant sweep. It is a self-contained sibling of
//! `behav_rich_text_typography.rs` (which it deliberately does NOT edit): where
//! that file pins the fix's minimal witnesses, this file walks the whole cross
//! product — field AND area, cascade AND builder, WIN AND INHERIT — plus two
//! observables that file does not carry: a genuinely MIXED multi-run paragraph
//! (`Hello` bold + ` world` plain, each run composing independently over the
//! base) and the single-line field's "alignment must not RE-SHAPE the ink"
//! invariant on the rich widget.
//!
//! # What is pinned
//!
//! ## (A) The cascaded BASE reaches the shaped rich paragraph — both widgets
//!
//! `.font_size` / `.font_family` / `.font_weight` / `.font_style` builders, the
//! themed-body cascade INHERIT arm, and the live accessibility `text_scale` all
//! reach the ink on `RichTextField` AND `RichTextArea`. Each rich widget shapes
//! N runs through `TextLayoutEngine::layout_styled` over a BASE
//! [`openapp_text::TextStyle`]; before the cascade fix that base was a hardcoded
//! `TextStyle::plain(DEFAULT_FONT_SIZE, color)`, so every one of these was inert.
//!
//! ## (B) Per-run `RichStyle` × the cascaded base — the subtle slice
//!
//! The fold `rich_style_over_base_to_skia` resolves precedence in BOTH
//! directions, and moving the base onto the cascade must not disturb it:
//!
//! * **WIN** — an explicit `bold: true` / `italic: true` run must stay
//!   bold/italic OVER a cascaded-or-builder Light/upright base (`max(Bold,
//!   base)`), so the cascade cannot stomp an explicit run attribute.
//! * **INHERIT** — a `bold: false` / `italic: false` run must INHERIT the
//!   cascaded-or-builder Bold/italic base (RichStyle field doc: "default `false`
//!   = inherit the widget base weight"), an arm that was DEAD while the base was
//!   hardcoded to `plain`'s Regular.
//! * **SIZE + FAMILY are base-only (D9)** — [`RichStyle`] carries no size/family,
//!   so a bold run cannot opt out of the cascaded size (a bold run at
//!   `text_scale = 1.5` scales `1.5×` while staying bold) and inherits the base
//!   family (a bold run under a `Menlo` base shapes in Menlo).
//! * **MIXED runs compose INDEPENDENTLY** — a two-run paragraph differs from
//!   both all-plain AND all-bold, so each run folded its own attribute over the
//!   shared base.
//!
//! ## (C) The single-line `RichTextField` alignment offset (Card A, i18n)
//!
//! The field shapes at `f32::INFINITY` (forced `Start` + `Ltr` for valid caret
//! geometry) and applies `text_align` as a horizontal paint OFFSET against the
//! content's UAX-9 first-strong base direction. So `.text_align(Center/End)`
//! shifts the ink (and the caret/hit-test track it), an RTL run sits at the
//! RIGHT edge under the default alignment, overflow collapses the offset to 0,
//! and — crucially — the offset must NOT re-shape the ink (the intrinsic box is
//! byte-identical between Start and Center; a difference would mean the fix
//! abandoned INFINITY shaping and would drop overflow glyphs / break the caret).
//!
//! ## (D) The multi-line `RichTextArea` alignment (Skia-native)
//!
//! The area shapes at a FINITE content width, where Skia's own paragraph
//! alignment works, so `.text_align(Center)` centres the line and the caret
//! shifts right — no paint offset involved.
//!
//! # The band-aid-immune observable
//!
//! Every arm reads what the PRODUCTION paint walk actually recorded — the
//! `DrawParagraph` intrinsic size (the real shaped-glyph box), its painted
//! origin, the background `FillRrect` (the committed box), and the caret
//! `FillRect` — never a return value, never a re-shape, never a trace. Ratios /
//! orderings, never a hardcoded font-dependent pixel.
//!
//! # AP#18 revert-replay (each EXECUTED, not reasoned about — see `problems`)
//!
//! * Restore `let base = TextStyle::plain(Self::DEFAULT_FONT_SIZE, computed.color);`
//!   in `RichTextField::paint` → the (A)/(B) field arms flip RED; same in
//!   `RichTextArea::paint` → the area arms flip RED.
//! * Point `has_typography_override` back at `theme.font_weight`/`theme.font_style`
//!   → the `.font_weight(Bold)` / `.font_style(Italic)` builder arms flip RED.
//! * Force `single_line_align_offset` to return `0.0` → every (C) shift/RTL/
//!   hit-test arm flips RED; the overflow + no-reshape arms stay GREEN (their
//!   alignment offset is already 0 — the overflow arm's Center/Start origins
//!   stay equal — and the ink is align-invariant). The paint stamp is now
//!   `align_off - scroll`; the SCROLL half (keeping the end caret inside an
//!   overflowing box) is revert-replayed in `behav_rich_text_field_hscroll.rs`.
//! * Bake `resolved_text_align` into the area's INFINITY... no: the area shapes
//!   finite, so replacing `align: self.resolved_text_align(theme)` with
//!   `TextAlign::Start` in `RichTextArea`'s styled base → the area caret arm
//!   flips RED.
//!
//! # DO NOT weaken / delete / `#[ignore]` any arm.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Styleable;
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, FontStyle, FontWeight, Style, TextAlign,
};
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, RichStyle, StyledString, StyledTextModel,
};
use openapp_widget::{Runtime, Widget, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{
    column, rich_text_area, rich_text_field, RichTextAreaBuilder, RichTextField,
    RichTextFieldBuilder,
}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

// ─── Fixtures ────────────────────────────────────────────────────────────

/// Wide enough that neither widget wraps `CONTENT` even at 24pt, so every ink
/// arm measures a genuine single-line advance.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 320.0,
};

/// Fixed shaping content — its single-line ink width scales linearly with
/// `font_size`, so a ratio compare is exact. `Hello` = bytes 0..5, ` world` =
/// bytes 5..11 (both ASCII), which the mixed-run fixture splits on.
const CONTENT: &str = "Hello world";

/// Ratio tolerance. Skia shaping is sub-pixel exact at integer font sizes; this
/// only absorbs f32 division noise.
const EPS: f32 = 0.02;

/// The `ComputedStyle::root_default` font size — equal to both widgets'
/// `DEFAULT_FONT_SIZE`, which is why the default ink is unchanged by the fix.
const DEFAULT_SIZE: f32 = 14.0;

/// A bold run (every other attribute neutral).
fn bold_run() -> RichStyle {
    RichStyle::plain().with_bold(true)
}

/// An italic run (every other attribute neutral).
fn italic_run() -> RichStyle {
    RichStyle::plain().with_italic(true)
}

// ─── Harness ────────────────────────────────────────────────────────────

/// Mount `build()`'s widget as the `Runtime` root under `theme`, run a genuine
/// layout + paint pass, and return the recorded `DrawParagraph` intrinsic size
/// (THE INK). Panics loudly if the widget never shaped a paragraph, so no arm
/// can pass vacuously.
fn ink_of(seed: u64, theme: ComputedStyle, build: impl FnOnce() -> Box<dyn Widget>) -> Size {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root: Box<dyn Widget> = runtime.scope_run(build);
    runtime.set_theme(theme);
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    let ink = painter
        .paragraph_calls()
        .map(|(_, size)| size)
        .next()
        .expect("no DrawParagraph recorded — the widget never shaped its text");
    drop(runtime);
    ink
}

/// Ink of a field under the default theme.
fn field_ink(seed: u64, build: impl FnOnce() -> RichTextFieldBuilder<StyledString>) -> Size {
    ink_of(seed, ComputedStyle::root_default(), || {
        Box::new(build().build())
    })
}

/// Ink of a field under an explicit theme.
fn field_ink_themed(
    seed: u64,
    theme: ComputedStyle,
    build: impl FnOnce() -> RichTextFieldBuilder<StyledString>,
) -> Size {
    ink_of(seed, theme, || Box::new(build().build()))
}

/// Ink of an area under the default theme.
fn area_ink(seed: u64, build: impl FnOnce() -> RichTextAreaBuilder<StyledString>) -> Size {
    ink_of(seed, ComputedStyle::root_default(), || {
        Box::new(build().build())
    })
}

/// Ink of an area under an explicit theme.
fn area_ink_themed(
    seed: u64,
    theme: ComputedStyle,
    build: impl FnOnce() -> RichTextAreaBuilder<StyledString>,
) -> Size {
    ink_of(seed, theme, || Box::new(build().build()))
}

/// Set the live accessibility `text_scale`, render, then RESET the prefs so a
/// sibling test on the shared worker cannot inherit the scale.
fn at_scale(scale: f32, render: impl FnOnce() -> Size) -> Size {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let ink = render();
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    ink
}

/// A theme whose only departure from the default is the body `font_size`.
fn themed(font_size: f32) -> ComputedStyle {
    let mut theme = ComputedStyle::root_default();
    theme.font_size = font_size;
    theme
}

fn plain_field() -> RichTextFieldBuilder<StyledString> {
    rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain()))
}

fn plain_area() -> RichTextAreaBuilder<StyledString> {
    rich_text_area(StyledString::with_text(CONTENT, RichStyle::plain()))
}

/// A field whose WHOLE text is one run carrying `style`.
fn styled_field(style: RichStyle) -> RichTextFieldBuilder<StyledString> {
    rich_text_field(StyledString::with_text(CONTENT, style))
}

/// An area whose WHOLE text is one run carrying `style`.
fn styled_area(style: RichStyle) -> RichTextAreaBuilder<StyledString> {
    rich_text_area(StyledString::with_text(CONTENT, style))
}

/// A field with a genuinely MIXED run partition: `Hello` (bytes 0..5) carries
/// `head`, ` world` (bytes 5..11) carries `tail`. `set_style` re-partitions the
/// single seeded run.
fn mixed_field(head: RichStyle, tail: RichStyle) -> RichTextFieldBuilder<StyledString> {
    let mut s = StyledString::with_text(CONTENT, tail);
    s.set_style(BytePos(0)..BytePos(5), head);
    rich_text_field(s)
}

// ═══════════════════════════════════════════════════════════════════════════
// (A) THE CASCADED BASE REACHES THE SHAPED RICH PARAGRAPH — field AND area
// ═══════════════════════════════════════════════════════════════════════════

/// **`.font_size(24.0)` grows the ink at 24/14 on BOTH rich widgets, and grows
/// the line advance too.**
#[test]
fn font_size_builder_grows_field_and_area_ink() {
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
            let want = 24.0 / DEFAULT_SIZE;

            let f_small = field_ink(0xD001, plain_field);
            let f_big = field_ink(0xD002, || plain_field().font_size(24.0));
            let a_small = area_ink(0xD003, plain_area);
            let a_big = area_ink(0xD004, || plain_area().font_size(24.0));

            eprintln!(
                "[sweep] font_size: field {f_small:?}->{f_big:?} area {a_small:?}->{a_big:?}"
            );
            for (label, small, big) in [
                ("RichTextField", f_small, f_big),
                ("RichTextArea", a_small, a_big),
            ] {
                assert!(small.width > 1.0, "{label}: degenerate base ink {small:?}");
                let r = big.width / small.width;
                assert!(
                    (r - want).abs() < 0.05,
                    "{label}: `.font_size(24.0)` must shape at 24pt over the 14pt \
                     default (ratio ≈ {want:.3}); got {r} ({} vs {}). 1.0 means the \
                     builder is inert — paint still hands `layout_styled` a base \
                     hardcoded to DEFAULT_FONT_SIZE.",
                    big.width,
                    small.width
                );
                assert!(
                    big.height > small.height + 1.0,
                    "{label}: a 24pt line advance must exceed the 14pt default's; \
                     got {} vs {}",
                    big.height,
                    small.height
                );
            }
        });
    });
}

/// **`.font_family("Menlo")` reshapes the ink on BOTH rich widgets.** Menlo is
/// fixed-pitch, so its advance for `CONTENT` differs from the proportional
/// system default by far more than f32 noise.
#[test]
fn font_family_builder_reshapes_field_and_area() {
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
            let f_default = field_ink(0xD011, plain_field);
            let f_menlo = field_ink(0xD012, || plain_field().font_family("Menlo"));
            let a_default = area_ink(0xD013, plain_area);
            let a_menlo = area_ink(0xD014, || plain_area().font_family("Menlo"));

            eprintln!(
                "[sweep] family: field {f_default:?}/{f_menlo:?} area {a_default:?}/{a_menlo:?}"
            );
            for (label, def, menlo) in [
                ("RichTextField", f_default, f_menlo),
                ("RichTextArea", a_default, a_menlo),
            ] {
                assert!(
                    (menlo.width - def.width).abs() > 1.0,
                    "{label}: `.font_family(\"Menlo\")` must shape a DIFFERENT face \
                     from the system default at the same size; got {} vs {}. Equal \
                     means the resolved family never reached the shaper.",
                    menlo.width,
                    def.width
                );
            }
        });
    });
}

/// **`.font_weight(Bold)` on a DEFAULT theme reaches BOTH rich widgets' ink —
/// the `has_typography_override` trap AND the per-run inherit path.**
///
/// The seeded run is `bold: false`, so it must INHERIT the base weight. Two
/// things hold at once: (1) `has_typography_override` reads the RESOLVED weight
/// (reading `theme.font_weight`, still Regular, would take the `plain` else-arm
/// and drop the bold); (2) the `bold: false` fold inherits the resolved Bold
/// base.
#[test]
fn font_weight_builder_bolds_field_and_area_on_default_theme() {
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
            let f_reg = field_ink(0xD021, plain_field);
            let f_bold = field_ink(0xD022, || plain_field().font_weight(FontWeight::Bold));
            let a_reg = area_ink(0xD023, plain_area);
            let a_bold = area_ink(0xD024, || plain_area().font_weight(FontWeight::Bold));

            eprintln!(
                "[sweep] weight builder: field {f_reg:?}->{f_bold:?} area {a_reg:?}->{a_bold:?}"
            );
            for (label, reg, bold) in [
                ("RichTextField", f_reg, f_bold),
                ("RichTextArea", a_reg, a_bold),
            ] {
                assert!(
                    (bold.width - reg.width).abs() > 0.5,
                    "{label}: `.font_weight(Bold)` on a DEFAULT theme must shape a \
                     bold BASE the `bold: false` run inherits; got {} vs {}. Equal \
                     means `has_typography_override` read `theme.font_weight` \
                     (Regular) not the resolved weight, or the run failed to inherit.",
                    bold.width,
                    reg.width
                );
            }
        });
    });
}

/// **`.font_style(Italic)` on a DEFAULT theme italicises BOTH rich widgets —
/// held at Georgia.**
///
/// Georgia because the system-default / Helvetica / Menlo faces resolve NO
/// distinct italic variant (upright and italic shape to byte-identical
/// advances), so an italic assertion on them is vacuous. Family is held CONSTANT
/// at Georgia so the italic bit is the only variable, and the `italic: false`
/// seeded run must inherit the italic base.
#[test]
fn font_style_builder_italicises_field_and_area_on_georgia() {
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
            let f_up = field_ink(0xD031, || plain_field().font_family("Georgia"));
            let f_it = field_ink(0xD032, || {
                plain_field()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });
            let a_up = area_ink(0xD033, || plain_area().font_family("Georgia"));
            let a_it = area_ink(0xD034, || {
                plain_area()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!(
                "[sweep] style builder (Georgia): field {f_up:?}->{f_it:?} area {a_up:?}->{a_it:?}"
            );
            for (label, up, it) in [("RichTextField", f_up, f_it), ("RichTextArea", a_up, a_it)] {
                assert!(
                    (it.width - up.width).abs() > 0.5,
                    "{label}: `.font_style(Italic)` must shape an italic BASE the \
                     `italic: false` run inherits; got {} vs {} at the SAME family \
                     (Georgia) and size, so the italic bit is the only variable. \
                     Equal means the builder font_style was dropped.",
                    it.width,
                    up.width
                );
            }
        });
    });
}

/// **A themed body `font_size` (no builder override) reaches the ink on BOTH
/// widgets — the cascade INHERIT arm of `resolved_font_size`.**
#[test]
fn themed_body_size_inherits_into_field_and_area() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let want = 28.0 / DEFAULT_SIZE;

            let f_small = field_ink_themed(0xD041, themed(DEFAULT_SIZE), plain_field);
            let f_big = field_ink_themed(0xD042, themed(28.0), plain_field);
            let a_small = area_ink_themed(0xD043, themed(DEFAULT_SIZE), plain_area);
            let a_big = area_ink_themed(0xD044, themed(28.0), plain_area);

            eprintln!("[sweep] themed body size: field {f_small:?}->{f_big:?} area {a_small:?}->{a_big:?}");
            for (label, small, big) in [
                ("RichTextField", f_small, f_big),
                ("RichTextArea", a_small, a_big),
            ] {
                let r = big.width / small.width;
                assert!(
                    (r - want).abs() < 0.05,
                    "{label}: a themed body font_size of 28 must shape at 28pt over \
                     the 14pt default (ratio ≈ {want:.3}); got {r} ({} vs {}). This \
                     is the INHERIT arm — the cascade's already-scaled font_size \
                     must be read, not re-derived.",
                    big.width,
                    small.width
                );
            }
        });
    });
}

/// **A live `text_scale` change resizes the ink on BOTH rich widgets.** The
/// headline accessibility defect.
#[test]
fn text_scale_resizes_field_and_area() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let scale = 1.5_f32;

            let f_base = at_scale(1.0, || field_ink(0xD051, plain_field));
            let f_scaled = at_scale(scale, || field_ink(0xD052, plain_field));
            let a_base = at_scale(1.0, || area_ink(0xD053, plain_area));
            let a_scaled = at_scale(scale, || area_ink(0xD054, plain_area));

            eprintln!("[sweep] text_scale={scale}: field {f_base:?}->{f_scaled:?} area {a_base:?}->{a_scaled:?}");
            for (label, base, scaled) in [
                ("RichTextField", f_base, f_scaled),
                ("RichTextArea", a_base, a_scaled),
            ] {
                assert!(base.width > 1.0, "{label}: degenerate base ink {base:?}");
                let r = scaled.width / base.width;
                assert!(
                    (r - scale).abs() < EPS,
                    "{label}: at text_scale={scale} must shape {scale}× as wide as \
                     at 1.0×; got ratio {r} ({} vs {}). 1.0 means the macOS 'larger \
                     text' preference does not reach the editable widget.",
                    scaled.width,
                    base.width
                );
            }
        });
    });
}

/// **The `text_scale` OVERRIDE arm** — an explicitly `.font_size(20.0)`-sized
/// field still scales `1.5×` (20 * 1.5 = 30pt). The `None` arm rides the
/// cascade; an override never enters it and must be multiplied by hand.
#[test]
fn text_scale_resizes_a_font_sized_field() {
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
            let sized = || plain_field().font_size(20.0);

            let base = at_scale(1.0, || field_ink(0xD061, sized));
            let scaled = at_scale(scale, || field_ink(0xD062, sized));

            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a `.font_size(20.0)` RichTextField at text_scale={scale} must \
                 still shape {scale}× as wide (20 * 1.5 = 30pt); got ratio {r} \
                 ({} vs {}). 1.0 means the override arm dropped the text_scale \
                 multiply.",
                scaled.width,
                base.width
            );
        });
    });
}

/// **The reserved BOX grows with the resolved size, not just the ink.** Both
/// rich widgets compute an intrinsic height from the font size, so growing the
/// ink without the box is clipped text. The observable is the widget's
/// background `FillRrect` (the committed box); the field is wrapped in a
/// `column()` so it sizes to its own INTRINSIC height rather than the viewport.
#[test]
fn font_size_grows_the_rich_field_box() {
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

            let box_height = |seed: u64, size: Option<f32>| -> f32 {
                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
                let root: Box<dyn Widget> = runtime.scope_run(|| {
                    let b = plain_field();
                    let f = match size {
                        Some(s) => b.font_size(s).build(),
                        None => b.build(),
                    };
                    Box::new(column().child(f))
                });
                runtime.set_theme(ComputedStyle::root_default());
                let (root_id, _h) = runtime.insert_dyn_scoped(root);
                runtime.set_root(root_id);
                runtime.layout(VIEWPORT);
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);
                let rect = painter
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
                    .expect("no solid FillRrect — the field never painted its background");
                drop(runtime);
                rect.size.height
            };

            let default = box_height(0xD071, None);
            let big = box_height(0xD072, Some(28.0));

            eprintln!("[sweep] box: default h={default} 28pt h={big}");
            assert!(
                big > default + 10.0,
                "a `.font_size(28.0)` RichTextField must RESERVE a taller box \
                 (28*1.4+8 = 47.2 vs the default 14*1.4+8 = 27.6); got {big} vs \
                 {default}. Equal means Renderable::layout still reserves off the \
                 DEFAULT_FONT_SIZE constant — the ink grows inside a frozen box.",
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (B) PER-RUN `RichStyle` × THE CASCADED BASE — precedence in BOTH directions
// ═══════════════════════════════════════════════════════════════════════════

/// **WIN — a per-run `bold: true` stays bold OVER a cascaded `font_weight:
/// Light` base.** Both frames share the SAME cascaded Light base, so the run's
/// bold bit is the only variable. The fold is `max(Bold, base)`, not `base`.
#[test]
fn per_run_bold_wins_over_cascaded_light_base() {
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
            let light = || Style::default().with_font_weight(FontWeight::Light);

            let plain_at_light = field_ink(0xD081, || plain_field().style(light()));
            let bold_at_light = field_ink(0xD082, || styled_field(bold_run()).style(light()));

            eprintln!(
                "[sweep] bold-vs-cascade-light: plain {plain_at_light:?} bold {bold_at_light:?}"
            );
            assert!(
                (bold_at_light.width - plain_at_light.width).abs() > 0.5,
                "a `bold: true` run must STILL shape bold under a cascaded \
                 `font_weight: Light` base; got {} vs {} at the same size/family. \
                 Equal means the cascaded base weight STOMPED the explicit per-run \
                 attribute.",
                bold_at_light.width,
                plain_at_light.width
            );
        });
    });
}

/// **WIN — a per-run `bold: true` stays bold OVER a `.font_weight(Light)` BASE
/// builder.** The builder twin of the cascade arm above — both resolve to the
/// same base via `resolved_font_weight`.
#[test]
fn per_run_bold_wins_over_builder_light_base() {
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
            let plain_at_light = field_ink(0xD091, || plain_field().font_weight(FontWeight::Light));
            let bold_at_light = field_ink(0xD092, || {
                styled_field(bold_run()).font_weight(FontWeight::Light)
            });

            eprintln!(
                "[sweep] bold-vs-builder-light: plain {plain_at_light:?} bold {bold_at_light:?}"
            );
            assert!(
                (bold_at_light.width - plain_at_light.width).abs() > 0.5,
                "a `bold: true` run must STILL shape bold under a `.font_weight(Light)` \
                 BASE builder; got {} vs {}. Equal means the builder base weight \
                 STOMPED the per-run bold — the fold is `max(Bold, base)`, not `base`.",
                bold_at_light.width,
                plain_at_light.width
            );
        });
    });
}

/// **WIN — a per-run `italic: true` stays italic OVER an upright cascade,
/// Georgia.** Family held CONSTANT at Georgia (default face has no distinct
/// italic).
#[test]
fn per_run_italic_wins_over_upright_base_georgia() {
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
            let upright = || Style::default().with_font_style(FontStyle::Normal);

            let plain_run = field_ink(0xD0A1, || {
                plain_field().font_family("Georgia").style(upright())
            });
            let it_run = field_ink(0xD0A2, || {
                styled_field(italic_run())
                    .font_family("Georgia")
                    .style(upright())
            });

            eprintln!("[sweep] italic-vs-upright-cascade: plain {plain_run:?} italic {it_run:?}");
            assert!(
                (it_run.width - plain_run.width).abs() > 0.5,
                "an `italic: true` run must STILL shape italic under an upright \
                 cascade; got {} vs {} at the same family (Georgia) and size. Equal \
                 means the cascaded font_style stomped the explicit per-run italic.",
                it_run.width,
                plain_run.width
            );
        });
    });
}

/// **INHERIT — a `bold: false` run INHERITS a cascaded `font_weight: Bold`
/// base.** The opposite direction: `plain_field`'s one run is `bold: false`, so
/// `.style(Style { font_weight: Some(Bold) })` must reach it. Dead by
/// construction while the base was hardcoded to `plain`'s Regular.
#[test]
fn non_bold_run_inherits_cascaded_bold_base() {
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
            let regular = field_ink(0xD0B1, plain_field);
            let bolded = field_ink(0xD0B2, || {
                plain_field().style(Style::default().with_font_weight(FontWeight::Bold))
            });

            eprintln!("[sweep] cascade-bold-inherit: regular {regular:?} bold {bolded:?}");
            assert!(
                (bolded.width - regular.width).abs() > 0.5,
                "`.style(Style {{ font_weight: Some(Bold), .. }})` must reach a \
                 `bold: false` run (RichStyle: \"default false = inherit the widget \
                 base weight\"); got {} vs {}. Equal means the resolved weight was \
                 dropped and every run still inherits plain's Regular.",
                bolded.width,
                regular.width
            );
        });
    });
}

/// **INHERIT — an `italic: false` run INHERITS a `.font_style(Italic)` base,
/// Georgia.** The slant twin of the bold-inherit arm, via the builder surface.
#[test]
fn non_italic_run_inherits_italic_base_georgia() {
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
            let upright = field_ink(0xD0C1, || plain_field().font_family("Georgia"));
            let italiced = field_ink(0xD0C2, || {
                plain_field()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!(
                "[sweep] builder-italic-inherit (Georgia): upright {upright:?} italic {italiced:?}"
            );
            assert!(
                (italiced.width - upright.width).abs() > 0.5,
                "`.font_style(Italic)` must reach an `italic: false` run (inherit \
                 the base slant); got {} vs {} at the same family (Georgia). Equal \
                 means the resolved style was dropped.",
                italiced.width,
                upright.width
            );
        });
    });
}

/// **SIZE is base-only (D9) — a bold run is bold AND cascade-sized.** [`RichStyle`]
/// has no size field, so a bold run cannot opt out of the cascaded size:
/// `text_scale = 1.5` must resize bold text `1.5×` while the boldness survives.
/// Both properties are asserted on the SAME frames.
#[test]
fn bold_run_is_bold_and_cascade_sized() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let scale = 1.5_f32;

            let plain_1x = at_scale(1.0, || field_ink(0xD0D1, plain_field));
            let bold_1x = at_scale(1.0, || field_ink(0xD0D2, || styled_field(bold_run())));
            let bold_15x = at_scale(scale, || field_ink(0xD0D3, || styled_field(bold_run())));

            eprintln!("[sweep] bold×scale: plain@1x {plain_1x:?} bold@1x {bold_1x:?} bold@1.5x {bold_15x:?}");
            assert!(
                (bold_1x.width - plain_1x.width).abs() > 0.5,
                "a bold run must shape a bold face; got {} vs {}",
                bold_1x.width,
                plain_1x.width
            );
            let r = bold_15x.width / bold_1x.width;
            assert!(
                (r - scale).abs() < EPS,
                "a BOLD run at text_scale={scale} must shape {scale}× as wide as at \
                 1.0×; got ratio {r} ({} vs {}). D9 pins size as base-only, so a run \
                 cannot opt out of the cascaded size — 1.0 means bold text stays \
                 frozen while plain text scales.",
                bold_15x.width,
                bold_1x.width
            );
        });
    });
}

/// **FAMILY is base-only (D9) — a bold run shapes in the base family.**
/// [`RichStyle`] has no family field, so a bold run must inherit the base
/// family: a bold run under a `Menlo` base shapes DIFFERENTLY from a bold run
/// under the default base. Both frames hold the run's bold bit CONSTANT, so the
/// base family is the only variable — proving the base family reached the run.
#[test]
fn family_is_base_only_reaches_a_bold_run() {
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
            let bold_default = field_ink(0xD0E1, || styled_field(bold_run()));
            let bold_menlo = field_ink(0xD0E2, || styled_field(bold_run()).font_family("Menlo"));

            eprintln!(
                "[sweep] family-into-bold-run: default {bold_default:?} Menlo {bold_menlo:?}"
            );
            assert!(
                (bold_menlo.width - bold_default.width).abs() > 1.0,
                "a bold run under a `.font_family(\"Menlo\")` base must shape in \
                 Menlo (fixed-pitch) — DIFFERENT from a bold run under the default \
                 base; got {} vs {}. Equal means the base family did NOT reach the \
                 run (family is base-only, D9, so the run has no family of its own).",
                bold_menlo.width,
                bold_default.width
            );
        });
    });
}

/// **MIXED runs compose INDEPENDENTLY — `Hello`(bold) + ` world`(plain) differs
/// from BOTH all-plain AND all-bold.**
///
/// The novel multi-run observable. A mixed paragraph's ink differs from
/// all-plain (its `Hello` run folded bold) AND from all-bold (its ` world` run
/// stayed plain). Equal to either would mean a run leaked its attribute across
/// the boundary — the fold must apply each run's attribute over the shared base
/// independently.
#[test]
fn mixed_runs_compose_independently_in_the_field() {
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
            let all_plain = field_ink(0xD0F1, plain_field);
            let all_bold = field_ink(0xD0F2, || styled_field(bold_run()));
            let mixed = field_ink(0xD0F3, || mixed_field(bold_run(), RichStyle::plain()));

            eprintln!(
                "[sweep] mixed runs: all_plain {all_plain:?} all_bold {all_bold:?} mixed {mixed:?}"
            );
            // Sanity: bold and plain are genuinely distinguishable at this size.
            assert!(
                (all_bold.width - all_plain.width).abs() > 0.5,
                "fixture sanity: all-bold must differ from all-plain ({} vs {})",
                all_bold.width,
                all_plain.width
            );
            assert!(
                (mixed.width - all_plain.width).abs() > 0.5,
                "the mixed paragraph must differ from ALL-PLAIN (its `Hello` run \
                 folded bold over the base); got {} vs {}. Equal means the bold \
                 head run was dropped.",
                mixed.width,
                all_plain.width
            );
            assert!(
                (mixed.width - all_bold.width).abs() > 0.5,
                "the mixed paragraph must differ from ALL-BOLD (its ` world` run \
                 stayed plain); got {} vs {}. Equal means the bold head run leaked \
                 across the run boundary onto the plain tail.",
                mixed.width,
                all_bold.width
            );
        });
    });
}

/// **The AREA composes per-run precedence too — a `bold: true` run wins over a
/// cascaded `font_weight: Light` base in `RichTextArea`.**
///
/// The existing witnesses pin per-run precedence on the FIELD; this pins it on
/// the multi-line area, which shapes through the same `layout_styled` fold but a
/// finite content width (its own paint path).
#[test]
fn per_run_bold_wins_over_light_base_in_the_area() {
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
            let light = || Style::default().with_font_weight(FontWeight::Light);

            let plain_at_light = area_ink(0xD101, || plain_area().style(light()));
            let bold_at_light = area_ink(0xD102, || styled_area(bold_run()).style(light()));

            eprintln!(
                "[sweep] area bold-vs-light: plain {plain_at_light:?} bold {bold_at_light:?}"
            );
            assert!(
                (bold_at_light.width - plain_at_light.width).abs() > 0.5,
                "a `bold: true` run must STILL shape bold under a cascaded Light \
                 base in a RichTextArea; got {} vs {}. Equal means the area's \
                 per-run fold stomped the explicit bold.",
                bold_at_light.width,
                plain_at_light.width
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (C) THE SINGLE-LINE `RichTextField` ALIGNMENT OFFSET (Card A, i18n)
// ═══════════════════════════════════════════════════════════════════════════

/// `RichTextField::PADDING` mirrored for the content-rect math (6/6/4/4).
const PAD_L: f32 = 6.0;
const PAD_R: f32 = 6.0;
const PAD_TOP: f32 = 4.0;

/// Arabic "مرحبا" — a strong-RTL run (UAX-9 first-strong ⇒ Rtl base direction).
const RTL_TEXT: &str = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";

/// Build a FOCUSED single-line `RichTextField` over `text` (optional `align`),
/// install the production caret at end-of-text, run layout + paint into a
/// `MockPainter` at the field `width`, and return the OWNED field + recorded
/// calls (the field is returned so a caller can drive `place_caret_at_for_test`
/// against the SAME painted geometry). Mirrors `behav_rich_text_typography.rs`.
fn paint_rich_field(
    text: &str,
    align: Option<TextAlign>,
    width: f32,
) -> (
    crate::editor_geometry_fixture::EditorFixture<RichTextField<StyledString>>,
    Vec<PaintCall>,
) {
    paint_rich_field_in(text, align, width, openapp_geo::LayoutDirection::Ltr)
}

/// [`paint_rich_field`] in a window of `window` direction (w5-105a: a field
/// starts where its WINDOW starts).
fn paint_rich_field_in(
    text: &str,
    align: Option<TextAlign>,
    width: f32,
    window: openapp_geo::LayoutDirection,
) -> (
    crate::editor_geometry_fixture::EditorFixture<RichTextField<StyledString>>,
    Vec<PaintCall>,
) {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = rich_text_field(StyledString::with_text(text, RichStyle::plain()));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    let field = b.build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    let caret = field
        .probe()
        .caret()
        .expect("caret installed post-register");
    caret.set_position(CaretPos(text.chars().count()));

    let bounds_size = Size {
        width,
        height: 40.0,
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

/// The x of the narrow (1px-wide) caret `FillRect` a focused field paints.
fn caret_x(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .rev()
        .find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(rect.origin.x),
            _ => None,
        })
        .expect("no narrow caret FillRect recorded — the focused field drew no caret")
}

/// Drive the PRODUCTION click hit-test at the field's horizontal centre and read
/// back the resolved caret byte (ASCII ⇒ `CaretPos` == byte).
fn rich_caret_byte_after_center_click(text: &str, align: Option<TextAlign>, width: f32) -> usize {
    debug_assert!(text.is_ascii());
    let (field, _calls) = paint_rich_field(text, align, width);
    let clicked =
        field.place_caret_at_for_test(openapp_geo::space::Point::new(width / 2.0, PAD_TOP + 8.0));
    assert!(clicked, "the centre click must resolve to a byte");
    // Synchronous read of the just-set caret: the canonical getter, not the
    // settle-based `position()` projection (docs/selection-text-inventory.md,
    // "Settlement and command semantics").
    field.probe().caret().expect("caret").peek_position().0
}

/// **The INFINITY-shape invariant — `.text_align(Center)` must NOT re-shape the
/// single-line rich ink.**
///
/// The field shapes at `f32::INFINITY` with a FORCED `Start` + `Ltr` base and
/// honours alignment by displacing the painted ORIGIN, NOT by re-shaping at a
/// finite width. So the shaped-glyph box (the `DrawParagraph` intrinsic SIZE)
/// stays BYTE-IDENTICAL between Center and Start. A difference here would mean
/// the fix abandoned INFINITY shaping (dropping overflow glyphs / breaking the
/// caret) instead of applying a pure origin offset. This is the rich sibling of
/// `behav_text_field_typography`'s `text_align_does_not_reshape_the_single_line_ink`.
#[test]
fn text_align_does_not_reshape_the_single_line_rich_ink() {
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
            let (_fs, start) = paint_rich_field("Hello world", None, 360.0);
            let (_fc, center) = paint_rich_field("Hello world", Some(TextAlign::Center), 360.0);

            let start_ink = ink_width(&start);
            let center_ink = ink_width(&center);
            eprintln!("[sweep-align] no-reshape: start ink {start_ink} center ink {center_ink}");
            assert!(
                start_ink > 1.0,
                "fixture sanity: degenerate start ink {start_ink}"
            );
            assert!(
                (center_ink - start_ink).abs() < 0.01,
                "`.text_align(Center)` on a single-line RichTextField (shaped at \
                 f32::INFINITY) must leave the shaped-glyph box BYTE-IDENTICAL to \
                 Start; got {center_ink} vs {start_ink}. A difference means the \
                 alignment fix re-shaped at a finite width instead of applying a \
                 pure origin offset — which would drop overflow glyphs and break \
                 the caret."
            );
        });
    });
}

/// **`.text_align(Center)` shifts the rich field's painted ink RIGHT of Start,
/// and the end-of-text caret TRACKS the shifted ink's right edge.**
#[test]
fn text_align_center_shifts_the_rich_field_ink_and_caret_tracks() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let (_fs, start) = paint_rich_field("Hello", None, 360.0);
            let (_fc, center) = paint_rich_field("Hello", Some(TextAlign::Center), 360.0);

            let start_origin = paragraph_origin_x(&start);
            let center_origin = paragraph_origin_x(&center);
            let center_ink = ink_width(&center);
            let center_caret = caret_x(&center);

            eprintln!("[sweep-align] center: start_origin {start_origin} center_origin {center_origin} ink {center_ink} caret {center_caret}");
            assert!(
                center_origin > start_origin + 20.0,
                "`.text_align(Center)` on a wide single-line RichTextField must \
                 displace the painted ink RIGHT of the Start origin; got center \
                 {center_origin} vs start {start_origin}. Equal means the \
                 single-line alignment offset was never applied."
            );
            assert!(
                (center_caret - (center_origin + center_ink)).abs() < 2.0,
                "the end-of-text caret must track the SHIFTED ink's right edge \
                 (origin {center_origin} + ink {center_ink} = {}); got caret x \
                 {center_caret}. A gap means a caret x-site did not receive the \
                 alignment offset the paragraph did.",
                center_origin + center_ink
            );
        });
    });
}

/// **`.text_align(End)` pins the rich field's LTR ink right edge to the content
/// right edge.**
#[test]
fn text_align_end_pins_the_rich_field_ink_to_the_right_edge() {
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
            let (_f, end) = paint_rich_field("Hello", Some(TextAlign::End), width);
            let origin = paragraph_origin_x(&end);
            let ink = ink_width(&end);
            let right_edge = origin + ink;
            let content_right = width - PAD_R;

            eprintln!("[sweep-align] end: origin {origin} ink {ink} right_edge {right_edge}");
            assert!(
                (right_edge - content_right).abs() < 2.0,
                "`.text_align(End)` (LTR) must pin the ink's right edge to the \
                 content right edge ({content_right}); got {right_edge} (origin \
                 {origin} + ink {ink})."
            );
        });
    });
}

/// **The i18n headline for the rich field: an RTL run under DEFAULT alignment
/// sits at the RIGHT edge, not the left.** An LTR run left-pins in an LTR
/// window; the Arabic run in a right-to-left window resolves Start to the RIGHT
/// edge.
///
/// A field starts where the WINDOW starts — the Arabic run is painted in an RTL
/// window, and the same run in an LTR window LEFT-pins.
#[test]
fn rtl_default_align_sits_at_the_right_edge_rich_field() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let width = 360.0;
            let (_fl, ltr) = paint_rich_field("Hello", None, width);
            let (_fr, rtl) = paint_rich_field_in(RTL_TEXT, None, width, openapp_geo::LayoutDirection::Rtl);
            let (_fx, rtl_in_ltr) = paint_rich_field(RTL_TEXT, None, width);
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

            eprintln!("[sweep-align] rtl: ltr_origin {ltr_origin} rtl_origin {rtl_origin} rtl_ink {rtl_ink} rtl_right {rtl_right}");
            assert!(
                (ltr_origin - PAD_L).abs() < 2.0,
                "an LTR string under default (Start) alignment must LEFT-pin at \
                 PADDING.left ({PAD_L}); got {ltr_origin}"
            );
            assert!(
                rtl_origin > ltr_origin + 20.0,
                "an RTL string (Arabic) under DEFAULT alignment must sit RIGHT of \
                 an LTR string's left-pinned origin (Start resolves to the RIGHT \
                 edge under an RTL base direction); got rtl {rtl_origin} vs ltr \
                 {ltr_origin}. Equal means the rich field LEFT-pinned the RTL run \
                 (the i18n defect: 'there are other languages than English')."
            );
            assert!(
                (rtl_right - content_right).abs() < 2.0,
                "the RTL run's right edge must sit at the content right edge \
                 ({content_right}); got {rtl_right}"
            );
        });
    });
}

/// **On overflow the rich field's Center ALIGNMENT offset collapses to 0 (it
/// does not push the head off), and the single-line horizontal scroll-to-caret
/// (CARD 5) keeps the end caret INSIDE the content box.**
///
/// Pre-CARD-5 an overflowing line clipped at the start edge with the end caret
/// off-screen at `origin + ink`; CARD 5 scrolls the view so the caret stays
/// visible. This isolates the ALIGNMENT contribution the SCROLL-INDEPENDENT way:
/// Center and Start overflow the SAME text with the caret at the same (end)
/// position, so they scroll IDENTICALLY — a Center that still added `slack/2`
/// would sit RIGHT of Start, so the two origins must be EQUAL (the offset
/// collapsed). The end caret is then pinned to the right content edge by the
/// scroll. AP#18 (align→0) leaves this GREEN; the scroll half is revert-replayed
/// in `behav_rich_text_field_hscroll.rs`.
#[test]
fn overflow_center_collapses_the_rich_field_offset_to_zero() {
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
            let long = "This is a very long single line of text that overflows the field";
            let width = 120.0;
            let (_fc, center) = paint_rich_field(long, Some(TextAlign::Center), width);
            let (_fs, start) = paint_rich_field(long, Some(TextAlign::Start), width);
            let center_origin = paragraph_origin_x(&center);
            let start_origin = paragraph_origin_x(&start);
            let ink = ink_width(&center);
            let caret = caret_x(&center);
            let content_right = width - PAD_R;

            eprintln!(
                "[sweep-align] overflow: center_origin {center_origin} start_origin \
                 {start_origin} ink {ink} caret {caret} content_right {content_right}"
            );
            assert!(
                ink > width,
                "fixture sanity: the long text must overflow the field (ink {ink} > {width})"
            );
            assert!(
                (center_origin - start_origin).abs() < 0.5,
                "on overflow the Center ALIGNMENT offset must COLLAPSE to 0 — the \
                 Center origin must EQUAL the Start origin (both scroll identically \
                 for the end caret); got center {center_origin} vs start \
                 {start_origin}. A Center origin right of Start means the offset \
                 added `slack/2` on overflow, pushing the head off the left edge."
            );
            assert!(
                caret <= content_right + 1.0 && caret >= PAD_L - 1.0,
                "the end caret must stay INSIDE the content box [{PAD_L}, \
                 {content_right}] via scroll-to-caret; got caret {caret}. A caret at \
                 ~{} (origin + ink) means the scroll never applied.",
                center_origin + ink
            );
        });
    });
}

/// **Hit-test: a centre-of-field click lands on an INTERIOR byte of the CENTRED
/// rich text, not on the Start clamp-to-end (pins `place_at`'s offset).**
#[test]
fn text_align_center_hit_test_lands_on_the_shifted_glyph_rich_field() {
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
            let start_byte = rich_caret_byte_after_center_click(text, None, 360.0);
            let center_byte =
                rich_caret_byte_after_center_click(text, Some(TextAlign::Center), 360.0);

            eprintln!("[sweep-align] centre-click byte: start {start_byte} center {center_byte}");
            assert_eq!(
                start_byte,
                text.len(),
                "sanity: a centre click on a left-pinned short field clamps to the \
                 model end ({}); got {start_byte}",
                text.len()
            );
            assert!(
                center_byte < start_byte,
                "a centre-of-field click must land on an INTERIOR byte of the \
                 CENTRED rich text (byte {center_byte}), left of the Start \
                 clamp-to-end ({start_byte}). Equal means place_at did not receive \
                 the alignment offset (the wrong-glyph defect)."
            );
            assert!(
                center_byte > 0,
                "the centre click must land strictly inside the centred text; got \
                 {center_byte}"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (D) THE MULTI-LINE `RichTextArea` ALIGNMENT (Skia-native, finite width)
// ═══════════════════════════════════════════════════════════════════════════

/// **`.text_align(Center)` displaces the rich AREA's caret RIGHT in a wide
/// well.** The area shapes at a FINITE content width, so Skia's own paragraph
/// alignment centres the (single, non-wrapping) line and the caret — which rides
/// the shaped paragraph geometry — shifts right. No paint offset involved (that
/// is the single-line field's mechanism).
#[test]
fn text_align_center_shifts_the_rich_area_caret() {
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

            let caret_x = |align: Option<TextAlign>, seed: u64| -> f32 {
                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
                let root: Box<dyn Widget> = runtime.scope_run(|| {
                    let b = plain_area();
                    let b = match align {
                        Some(a) => b.text_align(a),
                        None => b,
                    };
                    Box::new(b.build())
                });
                runtime.set_theme(ComputedStyle::root_default());
                let (root_id, _h) = runtime.insert_dyn_scoped(root);
                runtime.set_root(root_id);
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
                caret[0].origin.x
            };

            let start = caret_x(None, 0xD201);
            let center = caret_x(Some(TextAlign::Center), 0xD202);

            eprintln!("[sweep-align] rich area caret x: start {start} center {center}");
            assert!(
                center > start + 50.0,
                "`.text_align(Center)` in a {}px-wide well must centre the rich \
                 area's line, pushing the caret at least 50px RIGHT of the Start \
                 caret; got center x {center} vs start x {start}. A coincident x \
                 means the alignment was dropped on the way to the shaper.",
                VIEWPORT.width
            );
        });
    });
}
