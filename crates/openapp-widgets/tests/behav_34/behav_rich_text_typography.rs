//! **RichTextField / RichTextArea typography — the §8 cascade reaches the
//! styled paragraph's BASE, and per-run `RichStyle` still composes over it.**
//!
//! The third sibling of `behav_text_field_typography.rs` /
//! `behav_text_area_typography.rs`. Both rich widgets resolved their style
//! cascade (`resolve_style_slots` → `cascade_with_accessibility`, which scales
//! `font_size` by the accessibility `text_scale`) and then THREW IT AWAY: paint
//! built `TextStyle::plain(Self::DEFAULT_FONT_SIZE, computed.color)` — a
//! hardcoded `14.0` with every other typography property defaulted — as the BASE
//! handed to `layout_styled`, and read only `computed.color` off the style it had
//! just resolved. `Renderable::layout` took `_ctx` and `measure_context` took
//! `_theme`, both reserving a box off the same constant.
//!
//! Two user-visible consequences, both witnessed here:
//!
//! 1. **The accessibility defect (headline).** The macOS system `text_scale`
//!    preference resized every `Text` / `Checkbox` / `Switch` but NOT a single
//!    editable widget. A low-vision user asking for "larger text" got bigger
//!    labels above a frozen-14px editor. Both widgets even subscribed to the
//!    prefs signal and faithfully repainted at the same size.
//! 2. **`.font_size(..)` / `.font_family(..)` / a cascaded weight/italic were
//!    inert** — the resolved typography never reached the shaper.
//!
//! # The delicate part: per-run `RichStyle` × the cascaded base
//!
//! Unlike the plain siblings, these widgets shape N runs, each folding its own
//! [`openapp_text::RichStyle`] OVER the widget base via
//! `rich_style_over_base_to_skia` (`openapp-text/src/layout.rs`). Moving the base
//! from a hardcoded constant onto the cascade could plausibly have broken the
//! composition in either direction, so BOTH directions are pinned here:
//!
//! * **A per-run attribute must WIN over the cascade** —
//!   `per_run_bold_wins_over_a_cascaded_light_weight`,
//!   `per_run_italic_wins_over_an_upright_cascade`. This is THE regression that
//!   matters: it is the arm that would catch a "fix" that let the resolved base
//!   weight/slant stomp an explicit bold/italic run.
//! * **A run's `false`/`None` default must INHERIT the cascade, not stomp it** —
//!   `cascaded_weight_reaches_a_non_bold_run`. `RichStyle`'s own field docs say
//!   `bold: false` means "inherit the widget base weight"; while the base was
//!   hardcoded to `plain`'s Regular there was nothing to inherit, so this arm was
//!   dead by construction.
//! * **The cascaded SIZE reaches even a bold run** —
//!   `a_bold_run_is_bold_AND_cascade_sized` composes the two: D9 pins font size +
//!   family as base-only (never per-run), so a run cannot opt out of the size and
//!   `text_scale` must resize bold text exactly as it resizes plain text.
//!
//! The precedence itself lives in `rich_style_over_base_to_skia` and is NOT
//! changed by this card — these arms pin that the card did not disturb it.
//!
//! ## Out of scope, and deliberately not pinned: underline / strikethrough
//!
//! `Style` / `ComputedStyle` have no decoration field, so underline and
//! strikethrough are reachable ONLY per-run and cannot be cascaded. The fold
//! does read `base.decoration` as a fallback, but no cascade path can set it
//! (`resolve_text_style` always emits `TextDecoration::None`). That is by design
//! (D9) and is stated rather than papered over with a vacuous arm.
//!
//! # The band-aid-immune observable
//!
//! Every arm drives the PRODUCTION `Runtime::layout` + `Runtime::paint` walk over
//! a real `rich_text_field(..)` / `rich_text_area(..)` root and reads the
//! `DrawParagraph` **intrinsic size** the painter actually recorded — the real
//! shaped-glyph box, not a re-derivation. Never a return value or a trace.
//!
//! # AP#18 revert-replay
//!
//! Each was verified by EXECUTING the revert, not by reasoning about it.
//!
//! * Restore `let base = TextStyle::plain(Self::DEFAULT_FONT_SIZE, computed.color);`
//!   in `RichTextField::paint` → the 6 field arms flip RED.
//!   Same in `RichTextArea::paint` → the 4 area arms flip RED.
//! * Delete the `Some(override_size) => override_size * scale` arm of
//!   `resolved_font_size` → `text_scale_resizes_a_font_sized_rich_field` flips
//!   RED, and only it.
//! * Restore the constant key `&TypographyKey::plain(Self::DEFAULT_FONT_SIZE)` at
//!   the `get_or_build` call → `live_text_scale_change_reshapes_one_mounted_field`
//!   flips RED, and only it. The OTHER arms deliberately do NOT pin the cache
//!   key — they each build a FRESH widget, whose cache is cold, so there is no
//!   stale entry to serve. Only a widget that SURVIVES the pref change exercises
//!   the key, which is also the real user path.
//! * Re-hardcode `Self::intrinsic`'s line box to `DEFAULT_FONT_SIZE` →
//!   `font_size_grows_the_rich_field_box` flips RED, and only it.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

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
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetArena};
use openapp_widgets::{
    column, rich_text_area, rich_text_field, RichTextAreaBuilder, RichTextField,
    RichTextFieldBuilder,
};

use common::on_main;
use openapp_widget::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Wide enough that the area never wraps `CONTENT` even at 24pt, so every arm
/// measures a genuine single-line advance.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 300.0,
};

/// Fixed shaping content — its single-line ink width scales linearly with
/// `font_size`, so a ratio compare is exact.
const CONTENT: &str = "Hello world";

/// Ratio tolerance. Skia shaping is sub-pixel exact at integer font sizes; this
/// only absorbs f32 division noise.
const EPS: f32 = 0.02;

/// The `ComputedStyle::root_default` font size — equal to both widgets'
/// `DEFAULT_FONT_SIZE`, which is why the default ink is unchanged by this card.
const DEFAULT_SIZE: f32 = 14.0;

// ─── Harness ────────────────────────────────────────────────────────────

/// Mount `root` as the `Runtime` root under `theme`, run a genuine layout +
/// paint pass, and return the recorded `DrawParagraph` intrinsic size (THE INK).
/// Panics loudly if the widget never shaped a paragraph, so no arm can pass
/// vacuously.
fn ink_of_widget(seed: u64, theme: ComputedStyle, build: impl FnOnce() -> Box<dyn Widget>) -> Size {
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

/// [`ink_of_widget`] for a field under the default theme.
fn field_ink(seed: u64, build: impl FnOnce() -> RichTextFieldBuilder<StyledString>) -> Size {
    ink_of_widget(seed, ComputedStyle::root_default(), || {
        Box::new(build().build())
    })
}

/// [`ink_of_widget`] for a field under an explicit theme.
fn field_ink_themed(
    seed: u64,
    theme: ComputedStyle,
    build: impl FnOnce() -> RichTextFieldBuilder<StyledString>,
) -> Size {
    ink_of_widget(seed, theme, || Box::new(build().build()))
}

/// [`ink_of_widget`] for an area under the default theme.
fn area_ink(seed: u64, build: impl FnOnce() -> RichTextAreaBuilder<StyledString>) -> Size {
    ink_of_widget(seed, ComputedStyle::root_default(), || {
        Box::new(build().build())
    })
}

/// [`ink_of_widget`] for an area under an explicit theme.
fn area_ink_themed(
    seed: u64,
    theme: ComputedStyle,
    build: impl FnOnce() -> RichTextAreaBuilder<StyledString>,
) -> Size {
    ink_of_widget(seed, theme, || Box::new(build().build()))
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

fn bold_run() -> RichStyle {
    RichStyle::plain().with_bold(true)
}

fn italic_run() -> RichStyle {
    RichStyle::plain().with_italic(true)
}

// ═══ (a) THE CASCADED BASE REACHES THE RICH PARAGRAPH ═══════════════════

/// **A live `text_scale` change resizes a real `RichTextField`'s ink.** The
/// headline accessibility defect.
#[test]
fn text_scale_resizes_the_rich_field() {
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

            let base = at_scale(1.0, || field_ink(0xC001, plain_field));
            let scaled = at_scale(scale, || field_ink(0xC002, plain_field));

            eprintln!("[RT-typography] field text_scale={scale}: {base:?} -> {scaled:?}");
            assert!(
                base.width > 1.0,
                "degenerate base ink {base:?} — the field never shaped; the ratio \
                 assertion below would be vacuous"
            );

            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a RichTextField at text_scale={scale} must shape its text {scale}× \
                 as wide as at 1.0×; got ratio {r} ({} vs {}). 1.0 means paint \
                 still hands `layout_styled` a base hardcoded to DEFAULT_FONT_SIZE \
                 and the macOS 'larger text' preference does not reach any \
                 editable widget.",
                scaled.width,
                base.width
            );
        });
    });
}

/// **The area sibling of the headline arm.**
#[test]
fn text_scale_resizes_the_rich_area() {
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

            let base = at_scale(1.0, || area_ink(0xC011, plain_area));
            let scaled = at_scale(scale, || area_ink(0xC012, plain_area));

            eprintln!("[RT-typography] area text_scale={scale}: {base:?} -> {scaled:?}");
            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a RichTextArea at text_scale={scale} must shape its text {scale}× \
                 as wide as at 1.0×; got ratio {r} ({} vs {})",
                scaled.width,
                base.width
            );
        });
    });
}

/// **The `text_scale` OVERRIDE arm** — an explicitly `.font_size(..)`-sized field
/// still scales.
///
/// The `None` arm scales via the cascade (`cascade_with_accessibility` multiplies
/// `theme.font_size`); an explicit override never enters that cascade and must be
/// multiplied by hand. Miss that and a user-sized field renders frozen at 1.0×
/// while body text scales — the low-vision regression, on the arm the
/// inherit-path witness above cannot see.
#[test]
fn text_scale_resizes_a_font_sized_rich_field() {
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

            let base = at_scale(1.0, || field_ink(0xC021, sized));
            let scaled = at_scale(scale, || field_ink(0xC022, sized));

            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a `.font_size(20.0)` RichTextField at text_scale={scale} must \
                 still shape {scale}× as wide (20 * 1.5 = 30pt); got ratio {r} \
                 ({} vs {}). 1.0 means the override arm of resolved_font_size \
                 dropped the text_scale multiply.",
                scaled.width,
                base.width
            );
        });
    });
}

/// **`.font_size(24.0)` reaches the shaped rich paragraph** — on BOTH widgets.
#[test]
fn font_size_reaches_the_rich_paragraph() {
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

            let f_default = field_ink(0xC031, plain_field);
            let f_big = field_ink(0xC032, || plain_field().font_size(24.0));
            let a_default = area_ink(0xC033, plain_area);
            let a_big = area_ink(0xC034, || plain_area().font_size(24.0));

            eprintln!(
                "[RT-typography] font_size: field {f_default:?} -> {f_big:?}; \
                 area {a_default:?} -> {a_big:?}"
            );

            for (label, small, big) in [
                ("RichTextField", f_default, f_big),
                ("RichTextArea", a_default, a_big),
            ] {
                let r = big.width / small.width;
                assert!(
                    (r - want).abs() < 0.05,
                    "{label}: `.font_size(24.0)` must shape the text at 24pt over \
                     the 14pt default (ratio ≈ {want:.3}); got {r} ({} vs {}). 1.0 \
                     means the builder is inert.",
                    big.width,
                    small.width
                );
                assert!(
                    big.height > small.height + 1.0,
                    "{label}: a 24pt paragraph's line advance must exceed the 14pt \
                     default's; got {} vs {}",
                    big.height,
                    small.height
                );
            }
        });
    });
}

/// **A themed body `font_size` (no builder override) reaches the ink** — the
/// `None` arm of `resolved_font_size`, i.e. the cascade INHERIT path that the
/// `text_scale` witness rides and `.font_size(..)` cannot cover.
#[test]
fn themed_body_font_size_reaches_the_rich_widgets() {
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

            let f_small = field_ink_themed(0xC041, themed(DEFAULT_SIZE), plain_field);
            let f_big = field_ink_themed(0xC042, themed(24.0), plain_field);
            let a_small = area_ink_themed(0xC043, themed(DEFAULT_SIZE), plain_area);
            let a_big = area_ink_themed(0xC044, themed(24.0), plain_area);

            for (label, small, big) in [
                ("RichTextField", f_small, f_big),
                ("RichTextArea", a_small, a_big),
            ] {
                let r = big.width / small.width;
                assert!(
                    (r - want).abs() < 0.05,
                    "{label}: a themed body font_size of 24 must shape the rich \
                     text at 24pt over the 14pt default (ratio ≈ {want:.3}); got \
                     {r} ({} vs {}). This is the INHERIT arm — the cascade's \
                     already-scaled font_size must be read, not re-derived.",
                    big.width,
                    small.width
                );
            }
        });
    });
}

/// **`.font_family(..)` reaches the shaped rich paragraph.** The family is the
/// one input that cannot pack into the cache's `u64` discriminant, so it is the
/// one most likely to be silently dropped.
#[test]
fn font_family_reaches_the_rich_paragraph() {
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
            let default = field_ink(0xC051, plain_field);
            let georgia = field_ink(0xC052, || plain_field().font_family("Georgia"));

            eprintln!("[RT-typography] family: default {default:?} Georgia {georgia:?}");
            assert!(
                (georgia.width - default.width).abs() > 0.5,
                "`.font_family(\"Georgia\")` must shape in a DIFFERENT face from \
                 the system default (a different advance); got {} vs {}. Equal \
                 means the resolved family never reached the shaper.",
                georgia.width,
                default.width
            );
        });
    });
}

/// **The reserved BOX grows with the resolved size, not just the ink.**
///
/// Unlike `TextArea` (which is `IntrinsicFill` and takes its height from its
/// parent), BOTH rich widgets compute an intrinsic height from the font size —
/// `RichTextField::intrinsic` a one-line box, `RichTextArea::intrinsic` a
/// `MIN_LINES`-line box. Growing the ink without the box is clipped text, so
/// `Renderable::layout` reading `ctx.theme` is half the fix.
///
/// The observable is the widget's background `FillRrect` — production paint
/// output, and (because the widget fills exactly its `bounds`) the committed
/// box. The widget is wrapped in a `column()` so it sizes to its own INTRINSIC
/// height: a bare root is handed exact viewport constraints and `c.constrain`
/// stretches it to the full window height, which would make this vacuous.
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

            let default = box_height(0xC061, None);
            let big = box_height(0xC062, Some(28.0));

            eprintln!("[RT-typography] box: default h={default} 28pt h={big}");
            // 14*1.4 + 8 = 27.6 -> 28*1.4 + 8 = 47.2. Assert the ORDERING plus a
            // real margin, never a hardcoded pixel.
            assert!(
                big > default + 10.0,
                "a `.font_size(28.0)` RichTextField must RESERVE a taller box \
                 (28*1.4+8 = 47.2 vs the default 14*1.4+8 = 27.6); got {big} vs \
                 {default}. Equal means Renderable::layout still ignores ctx.theme \
                 and reserves off the DEFAULT_FONT_SIZE constant — the ink then \
                 grows inside a frozen box, i.e. clipped text.",
            );
        });
    });
}

// ═══ (b) PER-RUN `RichStyle` × THE CASCADED BASE ════════════════════════
//
// The regression that matters. See the module doc.

/// **A per-run `bold: true` WINS over a cascaded lighter weight.**
///
/// THE regression arm. The fold is `max(Bold, base.weight)`, so an explicit bold
/// run must stay bold no matter what the cascade resolved. If a "fix" let the
/// resolved base weight overwrite the run's, this is what catches it.
///
/// Both frames share the SAME cascaded `font_weight: Light`, so the run's `bold`
/// bit is the ONLY variable.
#[test]
fn per_run_bold_wins_over_a_cascaded_light_weight() {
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

            let plain_under_light = field_ink(0xC071, || plain_field().style(light()));
            let bold_under_light = field_ink(0xC072, || styled_field(bold_run()).style(light()));

            eprintln!(
                "[RT-typography] bold-vs-cascade: plain@Light {plain_under_light:?} \
                 bold@Light {bold_under_light:?}"
            );
            assert!(
                (bold_under_light.width - plain_under_light.width).abs() > 0.5,
                "a `RichStyle {{ bold: true }}` run must STILL shape a bold face \
                 under a cascaded `font_weight: Light` base; got {} vs {} at the \
                 same size and family, so the run's bold bit is the only \
                 variable. Equal means the cascaded base weight STOMPED the \
                 explicit per-run attribute — the fold is `max(Bold, \
                 base.weight)`, not `base.weight`.",
                bold_under_light.width,
                plain_under_light.width
            );
        });
    });
}

/// **A per-run `italic: true` WINS over an upright cascade.**
///
/// The slant twin of the arm above. Family is held CONSTANT at Georgia: the
/// sibling witnesses recorded that the system-default / Helvetica / Menlo faces
/// resolve NO distinct italic variant (upright and italic shape to byte-identical
/// advances), so an italic assertion on the default face would be vacuous.
/// Georgia has a real italic face.
#[test]
fn per_run_italic_wins_over_an_upright_cascade() {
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
            // An explicitly UPRIGHT cascade — the run must override it.
            let upright_cascade = || Style::default().with_font_style(FontStyle::Normal);

            let plain_run = field_ink(0xC081, || {
                plain_field()
                    .font_family("Georgia")
                    .style(upright_cascade())
            });
            let it_run = field_ink(0xC082, || {
                styled_field(italic_run())
                    .font_family("Georgia")
                    .style(upright_cascade())
            });

            eprintln!("[RT-typography] italic-vs-cascade: plain {plain_run:?} italic {it_run:?}");
            assert!(
                (it_run.width - plain_run.width).abs() > 0.5,
                "a `RichStyle {{ italic: true }}` run must STILL shape an italic \
                 face under an upright cascade; got {} vs {} at the same family \
                 (Georgia) and size. Equal means the cascaded font_style stomped \
                 the explicit per-run italic.",
                it_run.width,
                plain_run.width
            );
        });
    });
}

/// **A `bold: false` run INHERITS the cascaded weight** — the opposite direction.
///
/// `RichStyle`'s own field doc says `bold: false` = "inherit the widget base
/// weight". While the base was hardcoded to `TextStyle::plain`'s Regular there
/// was nothing to inherit, so this arm was dead by construction: a
/// `.style(Style { font_weight: Some(Bold) })` on a rich widget did nothing.
#[test]
fn cascaded_weight_reaches_a_non_bold_run() {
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
            let regular = field_ink(0xC091, plain_field);
            let bolded = field_ink(0xC092, || {
                plain_field().style(Style::default().with_font_weight(FontWeight::Bold))
            });

            eprintln!("[RT-typography] cascaded weight: regular {regular:?} bold {bolded:?}");
            assert!(
                (bolded.width - regular.width).abs() > 0.5,
                "`.style(Style {{ font_weight: Some(Bold), .. }})` must reach a \
                 `bold: false` run (RichStyle: \"default false = inherit the \
                 widget base weight\"); got {} vs {}. Equal means the resolved \
                 weight was dropped and every run still inherits plain's Regular.",
                bolded.width,
                regular.width
            );
        });
    });
}

/// **A bold run is bold AND cascade-sized** — the composition, not either half.
///
/// D9 pins font size as BASE-only (never per-run), so a bold run cannot opt out
/// of the size: `text_scale` must resize bold text exactly as it resizes plain
/// text, while the boldness survives. Both properties are asserted on the SAME
/// frames, so a change that fixed one by breaking the other cannot pass.
#[test]
fn a_bold_run_is_bold_and_cascade_sized() {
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

            let plain_1x = at_scale(1.0, || field_ink(0xC0A1, plain_field));
            let bold_1x = at_scale(1.0, || field_ink(0xC0A2, || styled_field(bold_run())));
            let bold_15x = at_scale(scale, || field_ink(0xC0A3, || styled_field(bold_run())));

            eprintln!(
                "[RT-typography] bold×scale: plain@1x {plain_1x:?} bold@1x \
                 {bold_1x:?} bold@1.5x {bold_15x:?}"
            );

            // 1. Still bold at the cascaded size.
            assert!(
                (bold_1x.width - plain_1x.width).abs() > 0.5,
                "a bold run must shape a bold face; got {} vs {}",
                bold_1x.width,
                plain_1x.width
            );
            // 2. And the cascade resized it.
            let r = bold_15x.width / bold_1x.width;
            assert!(
                (r - scale).abs() < EPS,
                "a BOLD run at text_scale={scale} must shape {scale}× as wide as \
                 at 1.0×; got ratio {r} ({} vs {}). D9 pins font size as \
                 base-only, so a run cannot opt out of the cascaded size — 1.0 \
                 means bold text stays frozen at 14pt while plain text scales.",
                bold_15x.width,
                bold_1x.width
            );
        });
    });
}

// ═══ The cache key — the only arm that pins it ══════════════════════════

/// **A live `text_scale` change re-shapes ONE ALREADY-MOUNTED field.**
///
/// The real user path (the pref changes under a mounted window) and the ONLY arm
/// that exercises the paragraph-cache key: every other arm builds a FRESH widget
/// whose cache is cold, so there is no stale entry to serve. The key is
/// `(content, discriminant, version, width_centipx, typography)`; the first four
/// are IDENTICAL across these two frames (same text, same resolved color, version
/// 0, same width), so ONLY the `TypographyKey` can distinguish them. Card 1 left
/// this call site passing the faithful CONSTANT
/// `TypographyKey::plain(DEFAULT_FONT_SIZE)`; this arm is what forces the real key.
#[test]
fn live_text_scale_change_reshapes_one_mounted_field() {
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

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xC0B1).unwrap()));
            let root: Box<dyn Widget> = runtime.scope_run(|| Box::new(plain_field().build()));
            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);

            // Frame 1 at 1.0x — this POPULATES the field's paragraph cache.
            let mut p1 = MockPainter::new();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut p1 as &mut dyn Painter);
            let ink1 = p1
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 1: the field never shaped its text");

            // The user drags the slider. Same field, same text, same width.
            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = 1.5;
            AccessibilityPreferences::set_system_for_test(prefs);

            // Frame 2 — the SAME mounted field must re-shape.
            let mut p2 = MockPainter::new();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut p2 as &mut dyn Painter);
            let ink2 = p2
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 2: the field never shaped its text");

            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
            drop(runtime);

            eprintln!("[RT-typography] live pref change: ink {ink1:?} -> {ink2:?}");
            let r = ink2.width / ink1.width;
            assert!(
                (r - 1.5).abs() < EPS,
                "a text_scale 1.0 -> 1.5 write under an ALREADY-MOUNTED \
                 RichTextField must re-shape its paragraph 1.5× as wide; got ratio \
                 {r} ({} vs {}). Exactly 1.0 means the per-field paragraph cache \
                 reported a HIT and served the paragraph shaped at the OLD scale — \
                 the text, the color, the version and the width did not move, so \
                 only the TypographyKey can distinguish these two frames.",
                ink2.width,
                ink1.width
            );
        });
    });
}

// ═══ (c) THE NEW BUILDERS — font_weight / font_style / text_align ════════
//
// The three builders added by the typography-cleanup card, on the rich widgets.
// The base weight/style feed `layout_styled`, so these also re-pin the per-run
// precedence through the NEW builder surface (not just the cascade).

/// **`.font_weight(Bold)` builder on a DEFAULT theme reaches BOTH rich widgets'
/// ink — THE `has_typography_override` trap AND the per-run inherit path.**
///
/// `plain_field()` / `plain_area()` carry ONE `RichStyle::plain()` run
/// (`bold: false`), so the run INHERITS the base weight. `.font_weight(Bold)`
/// sets the base to Bold while `theme.font_weight` stays Regular. TWO things
/// must hold at once: (1) `has_typography_override` reads the RESOLVED weight —
/// reading `theme.font_weight` (Regular) instead returns `false`, takes the
/// `plain` else-arm, and drops the bold (the trap); (2) the per-run `bold: false`
/// fold inherits that resolved base (`max(Regular_run_intent, base) = Bold`).
///
/// **AP#18 revert-replay:** point `has_typography_override` back at
/// `theme.font_weight` → BOTH labels flip RED (bold ink == regular ink).
#[test]
fn font_weight_builder_reaches_the_rich_paragraph_on_default_theme() {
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
            let f_reg = field_ink(0xC0C1, plain_field);
            let f_bold = field_ink(0xC0C2, || plain_field().font_weight(FontWeight::Bold));
            let a_reg = area_ink(0xC0C3, plain_area);
            let a_bold = area_ink(0xC0C4, || plain_area().font_weight(FontWeight::Bold));

            eprintln!(
                "[RT-typography] font_weight builder: field {f_reg:?}->{f_bold:?} \
                 area {a_reg:?}->{a_bold:?}"
            );
            for (label, reg, bold) in [
                ("RichTextField", f_reg, f_bold),
                ("RichTextArea", a_reg, a_bold),
            ] {
                assert!(
                    (bold.width - reg.width).abs() > 0.5,
                    "{label}: `.font_weight(Bold)` on a DEFAULT theme must shape a \
                     bold BASE that the `bold: false` run inherits; got {} vs {}. \
                     Equal means `has_typography_override` read `theme.font_weight` \
                     (Regular) not the resolved weight (took the `plain` else-arm \
                     and dropped the builder bold), OR the run failed to inherit \
                     the base.",
                    bold.width,
                    reg.width
                );
            }
        });
    });
}

/// **`.font_style(Italic)` builder reaches the rich field ink — held at Georgia.**
///
/// The `italic: false` run inherits the italic BASE the builder sets. Georgia
/// (see the per-run italic arm) because the default face has no distinct italic.
#[test]
fn font_style_builder_reaches_the_rich_paragraph_on_georgia() {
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
            let upright = field_ink(0xC0C5, || plain_field().font_family("Georgia"));
            let italic = field_ink(0xC0C6, || {
                plain_field()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!("[RT-typography] font_style builder: upright {upright:?} italic {italic:?}");
            assert!(
                (italic.width - upright.width).abs() > 0.5,
                "`.font_style(Italic)` must shape an italic BASE the `italic: false` \
                 run inherits; got {} vs {} at the same family (Georgia) and size. \
                 Equal means the builder font_style was dropped.",
                italic.width,
                upright.width
            );
        });
    });
}

/// **A per-run `bold: true` WINS over a `.font_weight(Light)` BASE builder.**
///
/// The builder twin of `per_run_bold_wins_over_a_cascaded_light_weight`. The
/// builder and the cascade resolve to the SAME base via `resolved_font_weight`,
/// so a `.font_weight(Light)` base must not stomp an explicit bold run — the
/// fold is `max(Bold, Light) = Bold`. Both frames share the same `.font_weight`
/// base, so the run's `bold` bit is the only variable.
#[test]
fn per_run_bold_wins_over_a_builder_light_weight() {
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
            let plain_under_light =
                field_ink(0xC0C7, || plain_field().font_weight(FontWeight::Light));
            let bold_under_light = field_ink(0xC0C8, || {
                styled_field(bold_run()).font_weight(FontWeight::Light)
            });

            eprintln!(
                "[RT-typography] bold-vs-builder-light: plain {plain_under_light:?} \
                 bold {bold_under_light:?}"
            );
            assert!(
                (bold_under_light.width - plain_under_light.width).abs() > 0.5,
                "a `RichStyle {{ bold: true }}` run must STILL shape bold under a \
                 `.font_weight(Light)` BASE builder; got {} vs {} at the same size \
                 and family. Equal means the builder base weight STOMPED the \
                 per-run bold — the fold is `max(Bold, base)`, not `base`.",
                bold_under_light.width,
                plain_under_light.width
            );
        });
    });
}

/// **`.text_align(Center)` displaces the rich AREA's ink — the caret's x in a
/// wide well.**
///
/// The rich sibling of `behav_text_area_typography`'s
/// `text_align_center_shifts_the_area_caret`. A `RichTextArea` shapes its body
/// at a FINITE content width, so Skia's paragraph alignment centres the
/// (single, non-wrapping) line and the caret — which rides the shaped
/// paragraph's geometry — shifts right. The single-line `RichTextField` shapes
/// at `f32::INFINITY`, where alignment is a no-op, so this observable lives on
/// the area. The caret is the only 1px-wide `FillRect` a focused area paints.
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

            let start = caret_x(None, 0xC0D1);
            let center = caret_x(Some(TextAlign::Center), 0xC0D2);

            eprintln!(
                "[RT-typography] rich area text_align caret x: start {start} center {center}"
            );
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

// ═══ (d) THE SINGLE-LINE ALIGNMENT OFFSET — the RichTextField i18n fix ════
//
// The single-line sibling of `text_align_center_shifts_the_rich_area_caret`.
// `RichTextField` shapes at `f32::INFINITY` (via `layout_styled`), where Skia's
// alignment is a no-op — so `.text_align(Center/End)` and an RTL run were INERT.
// The fix keeps INFINITY shaping (full-line caret geometry) and applies a
// horizontal ALIGNMENT OFFSET at paint, threaded through every x-site (paint
// origin, caret x, selection, hit-test, IME anchor). These arms drive a FOCUSED
// stand-alone paint and read the painter's recorded paragraph origin + caret rect.
//
// AP#18 revert-replay: force the computed ALIGNMENT offset to 0
// (`single_line_align_offset` returns 0.0) → the shift / RTL / hit-test arms flip
// RED; the overflow arm stays GREEN (its alignment offset is already 0 — Center
// and Start origins stay equal). The paint stamp is now `align_off - scroll`; the
// SCROLL half is revert-replayed in `behav_rich_text_field_hscroll.rs`.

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
/// against the SAME painted geometry).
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

/// [`paint_rich_field`] in a window of `window` direction (w5-105a: a field starts where
/// its WINDOW starts).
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

    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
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

fn paragraph_origin_x(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.x)
        .expect("no DrawParagraph recorded — the field never shaped its text")
}

fn ink_width(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.width)
        .expect("no DrawParagraph recorded")
}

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

/// **`.text_align(Center)` shifts the rich field's painted ink RIGHT of Start,
/// and the end-of-text caret tracks the shifted ink's right edge.**
#[test]
fn text_align_center_shifts_the_rich_field_ink_and_caret_tracks() {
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
            let (_fs, start) = paint_rich_field("Hello", None, 360.0);
            let (_fc, center) = paint_rich_field("Hello", Some(TextAlign::Center), 360.0);

            let start_origin = paragraph_origin_x(&start);
            let center_origin = paragraph_origin_x(&center);
            let center_ink = ink_width(&center);
            let center_caret = caret_x(&center);

            eprintln!(
                "[RT-align] center: start_origin {start_origin} center_origin \
                 {center_origin} ink {center_ink} caret {center_caret}"
            );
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

            eprintln!("[RT-align] end: origin {origin} ink {ink} right_edge {right_edge}");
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
/// sits at the RIGHT edge, not the left.**
///
/// A field starts where the WINDOW starts — the Arabic run is painted in an RTL
/// window, and the same run in an LTR window LEFT-pins.
#[test]
fn rtl_default_align_sits_at_the_right_edge_rich() {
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

            eprintln!(
                "[RT-align] rtl: ltr_origin {ltr_origin} rtl_origin {rtl_origin} \
                 rtl_ink {rtl_ink} rtl_right {rtl_right}"
            );
            assert!(
                (ltr_origin - PAD_L).abs() < 2.0,
                "an LTR string under default (Start) alignment must LEFT-pin at \
                 PADDING.left ({PAD_L}); got {ltr_origin}"
            );
            assert!(
                rtl_origin > ltr_origin + 20.0,
                "an RTL string (Arabic) under DEFAULT alignment must sit RIGHT of an \
                 LTR string's left-pinned origin (Start resolves to the RIGHT edge \
                 under an RTL base direction); got rtl {rtl_origin} vs ltr \
                 {ltr_origin}. Equal means the rich field LEFT-pinned the RTL run."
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
/// visible. Isolate the ALIGNMENT contribution the SCROLL-INDEPENDENT way:
/// Center and Start overflow the SAME text with the caret at the same (end)
/// position, so they scroll IDENTICALLY — a Center that still added `slack/2`
/// would sit RIGHT of Start, so the two origins must be EQUAL. The end caret is
/// then pinned to the right content edge by the scroll. The scroll half is
/// revert-replayed in `behav_rich_text_field_hscroll.rs`.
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
                "[RT-align] overflow: center_origin {center_origin} start_origin \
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
                 {start_origin}."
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
fn text_align_center_hit_test_lands_on_the_shifted_glyph_rich() {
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

            eprintln!("[RT-align] centre-click byte: start {start_byte} center {center_byte}");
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
