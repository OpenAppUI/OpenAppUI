//! **TextField typography — the §8 cascade actually reaches the ink AND the box.**
//!
//! `TextField` resolved its style cascade (`resolve_style_slots` →
//! `cascade_with_accessibility`, which scales `font_size` by the accessibility
//! `text_scale`) and then THREW IT AWAY: paint shaped through
//! `LaidOutParagraph::from_simple_string(&display_text, DEFAULT_FONT_SIZE, color)`
//! — a hardcoded `14.0` — and read only `computed.color` off the resolved style.
//! `Renderable::layout` took `_ctx` (ignoring `ctx.theme`) and `measure_context`
//! took `_theme`, both reserving a box off the same hardcoded constant.
//!
//! Two user-visible consequences, both witnessed here:
//!
//! 1. **The accessibility defect (headline).** The macOS system `text_scale`
//!    preference resized every `Text` / `Checkbox` / `Switch` but NOT a single
//!    editable field. A low-vision user asking for "larger text" got bigger
//!    labels beside a frozen-14px field. The field even subscribed to the prefs
//!    signal (`AccessibilityPreferences::signal().get()`) and faithfully
//!    repainted at the same size.
//! 2. **`.font_size(...)` / `.font_family(...)` were inert** — the resolved
//!    typography never reached the shaped paragraph.
//!
//! # The band-aid-immune observables
//!
//! Every arm drives the PRODUCTION `Runtime::layout` + `Runtime::paint` walk over
//! a real `text_field(..)` root and reads what the painter actually recorded:
//!
//! * **the ink** — the `DrawParagraph` intrinsic size (the real shaped-glyph box);
//! * **the box** — the field's own background `FillRrect` rect (`text_field.rs`
//!   paints `fill_rrect(bounds, ..)`, so the recorded rect IS the committed
//!   bounds).
//!
//! Asserting BOTH is load-bearing: a paint-only fix grows the ink inside a
//! frozen box, which is clipped text (the field paints under
//! `clip_rect(bounds)`), not a fix. `layout_grows_with_font_size_directly` pins
//! `Renderable::layout` on its own, so a `measure_context`-only fix cannot green
//! the suite.
//!
//! # AP#18 revert-replay
//!
//! * Restore `let line_height = Self::DEFAULT_FONT_SIZE * LINE_HEIGHT_FACTOR;` in
//!   `TextField::textfield_intrinsic` (i.e. drop the `font_size` parameter) →
//!   every `_box` / `layout_grows_*` assertion flips RED (the box freezes).
//! * Restore `LaidOutParagraph::from_simple_string(&display_text,
//!   Self::DEFAULT_FONT_SIZE, display_color)` in `TextField::paint` → every
//!   `_ink` assertion flips RED (the ink freezes at 14px / system-default face).
//! * Delete the `Some(override_size) => override_size * scale` arm of
//!   `TextField::resolved_font_size` → `text_scale_resizes_a_font_sized_field`
//!   flips RED (an explicitly-sized field stops scaling while body text scales —
//!   the exact low-vision regression, on the override arm).
//! * Drop `c.typography != *typography` from
//!   `FieldParagraphCache::get_or_build`'s `needs_rebuild` →
//!   `live_text_scale_change_reshapes_one_mounted_field` flips RED (the second
//!   frame serves the paragraph cached at the previous scale). Verified by
//!   replay. Note the OTHER arms do NOT pin the cache key: they each build a
//!   FRESH field, whose cache is cold, so there is no stale entry to serve —
//!   only a field that survives the pref change exercises the key. That is also
//!   the real user path: the pref changes under an already-mounted window.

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
use openapp_signals::SignalScope;
use openapp_style::Styleable;
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, FontStyle, FontWeight, Style, TextAlign,
};
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, text_field, TextField, TextFieldBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

/// Wide enough that the 120px intrinsic floor never binds, tall enough that the
/// `c.constrain` clamp never truncates a scaled/enlarged line box.
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Fixed shaping content — its single-line ink width scales linearly with
/// `font_size`, so a ratio compare is exact.
const CONTENT: &str = "Hello world";

/// Ratio tolerance. Skia shaping is sub-pixel exact at integer font sizes; this
/// only absorbs f32 division noise.
const EPS: f32 = 0.02;

/// What one paint frame of a real `TextField` root observably produced.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// `DrawParagraph::intrinsic_size` — the real shaped-glyph box (THE INK).
    ink: Size,
    /// The field's background `FillRrect` rect — the committed bounds (THE BOX).
    box_rect: Rect,
}

/// Mount `build()`'s field as the `Runtime` root, run a genuine layout + paint
/// pass, and return the recorded ink + box. Panics loudly if the field never
/// shaped a paragraph or never filled its background, so no arm can pass
/// vacuously.
fn frame_of(
    seed: u64,
    build: impl FnOnce() -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Frame {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // The field is wrapped in a `column` so it sizes to its own INTRINSIC
    // height. A bare `TextField` root is handed exact viewport constraints and
    // `c.constrain` stretches it to the full window height (observed: 300), which
    // would make the box observable vacuous.
    let root: Box<dyn openapp_widget::Widget> =
        runtime.scope_run(|| Box::new(column().child(build().build())));
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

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

    drop(runtime);
    Frame { ink, box_rect }
}

/// Set the live accessibility `text_scale`, render, then reset the prefs so a
/// sibling test on the shared worker cannot inherit the scale.
fn frame_at_scale(
    scale: f32,
    seed: u64,
    build: impl FnOnce() -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Frame {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let f = frame_of(seed, build);
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    f
}

/// Card `w5-172` (ruling Q1(i)): a stock field at `px` is the one
/// closed-field row around its `px` line box (R15).
fn field_row(px: f32) -> f32 {
    openapp_widgets_testkit::closed_field_row(openapp_widgets_testkit::line_box(px))
}

fn plain_field() -> TextFieldBuilder<EditHistory<openapp_text::GapBuffer>> {
    text_field(EditHistory::new(openapp_text::GapBuffer::from(CONTENT)))
}

// ─── THE A11Y WITNESS — the headline defect ─────────────────────────────

/// **A live `text_scale` change resizes a real `TextField` — ink AND box.**
///
/// The sibling of `behav_text_widget_self_scales_text_scale.rs` (the `Text`
/// arm). At `text_scale = S` the shaped ink AND the reserved box's line-box
/// contribution must both be exactly `S×` their unscaled values.
#[test]
fn text_scale_resizes_the_field() {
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

            let base = frame_at_scale(1.0, 0xF001, plain_field);
            let scaled = frame_at_scale(scale, 0xF002, plain_field);

            eprintln!(
                "[TF-typography] scale={scale} ink {:?} -> {:?}; box_h {} -> {}",
                base.ink, scaled.ink, base.box_rect.size.height, scaled.box_rect.size.height
            );

            assert!(
                base.ink.width > 1.0,
                "degenerate base ink {:?} — the field never shaped; the ratio \
                 assertions below would be vacuous",
                base.ink
            );

            // THE INK — the paragraph the painter actually drew.
            let r = scaled.ink.width / base.ink.width;
            assert!(
                (r - scale).abs() < EPS,
                "a TextField at text_scale={scale} must shape its text {scale}× \
                 as wide as at 1.0×; got ratio {r} ({} vs {}). 1.0 means paint \
                 still shapes at the hardcoded DEFAULT_FONT_SIZE and the macOS \
                 'larger text' preference does not reach any editable field.",
                scaled.ink.width,
                base.ink.width
            );

            // THE BOX — a bigger font must reserve a TALLER field: the closed-
            // field row around the SCALED line box (card `w5-172`).
            let scaled_row = field_row(14.0 * scale);
            assert!(
                (scaled.box_rect.size.height - scaled_row).abs() < EPS
                    && (base.box_rect.size.height - field_row(14.0)).abs() < EPS,
                "a TextField at text_scale={scale} must reserve the row around a \
                 line box {scale}× the font ({scaled_row}); got heights {} vs \
                 base {}. A frozen box with scaled ink is CLIPPED text (the field \
                 paints under clip_rect(bounds)), not a fix — this is the measure \
                 path (textfield_intrinsic / layout / measure_context).",
                scaled.box_rect.size.height,
                base.box_rect.size.height
            );
        });
    });
}

/// **The `text_scale` OVERRIDE arm** — an explicitly `.font_size(..)`-sized
/// field still scales.
///
/// The `None` arm scales via the cascade (`cascade_with_accessibility`
/// multiplies `theme.font_size`); an explicit override never enters that
/// cascade and must be multiplied by hand. Miss that and a user-sized field
/// renders frozen at 1.0× while body text scales — the low-vision regression,
/// reintroduced on the arm the inherit-path witness above cannot see.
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
            let base = frame_at_scale(1.0, 0xF011, sized);
            let scaled = frame_at_scale(scale, 0xF012, sized);

            let r = scaled.ink.width / base.ink.width;
            assert!(
                (r - scale).abs() < EPS,
                "a `.font_size(20.0)` TextField at text_scale={scale} must still \
                 shape {scale}× as wide (20 * 1.5 = 30pt); got ratio {r} ({} vs \
                 {}). 1.0 means the override arm of resolved_font_size dropped \
                 the text_scale multiply.",
                scaled.ink.width,
                base.ink.width
            );
        });
    });
}

// ─── The builder overrides reach the ink AND the box ────────────────────

/// **`.font_size(24.0)` grows the field's INK and its BOX.**
///
/// The box half is THE MEASURE-PATH assertion: it fails if `textfield_intrinsic`
/// still hardcodes `DEFAULT_FONT_SIZE`.
#[test]
fn font_size_grows_ink_and_box() {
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
            let default = frame_of(0xF021, plain_field);
            let big = frame_of(0xF022, || plain_field().font_size(24.0));

            eprintln!(
                "[TF-typography] font_size: ink {:?} -> {:?}; box_h {} -> {}",
                default.ink, big.ink, default.box_rect.size.height, big.box_rect.size.height
            );

            // INK — 24pt over the default 14pt.
            let r = big.ink.width / default.ink.width;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.05,
                "`.font_size(24.0)` must shape the text at 24pt over the \
                 14pt default (ratio ≈ {:.3}); got {r} ({} vs {}). 1.0 means \
                 the builder is inert — paint still shapes at DEFAULT_FONT_SIZE.",
                24.0 / 14.0,
                big.ink.width,
                default.ink.width
            );

            // BOX — the reserved line box must grow with it. This is the arm
            // that a paint-only fix cannot green: ink inside a frozen box is
            // clipped text, since the field paints under clip_rect(bounds).
            // w5-172: the closed-field row around the line box.
            assert!(
                (default.box_rect.size.height - field_row(14.0)).abs() < 0.01,
                "harness sanity: the DEFAULT field must still measure exactly \
                 the closed-field row at 14pt (the byte-identical-default \
                 invariant); got {}",
                default.box_rect.size.height
            );
            assert!(
                (big.box_rect.size.height - field_row(24.0)).abs() < 0.01,
                "`.font_size(24.0)` must reserve the closed-field row at 24pt; \
                 got {}. A frozen 14pt row means textfield_intrinsic still \
                 hardcodes DEFAULT_FONT_SIZE — the ink grew inside a box that \
                 clips it.",
                big.box_rect.size.height
            );
        });
    });
}

/// **A nonsensical `.font_size()` override is sanitized, not fed to layout.**
///
/// The public `.font_size(impl Into<MaybeSignal<f32>>)` builder makes `NaN`,
/// `±INFINITY`, `0.0` and negatives reachable. Unsanitized they flow into the
/// intrinsic height (`size * LINE_HEIGHT_FACTOR + padding`) and thence into the
/// layout engine — a non-finite extent can HANG Taffy (the P0 non-finite-gap
/// class). `resolved_font_size` guards `is_finite() && > 0.0` and inherits the
/// cascade otherwise, so a poisoned override renders as the default field, not a
/// non-finite box.
///
/// **AP#18 revert-replay:** drop the `if override_size.is_finite() &&
/// override_size > 0.0` guard from `TextField::resolved_font_size` → the `NaN`
/// arm's `box_rect.size.height` becomes `NaN`, and `assert!(h.is_finite())`
/// flips RED (a bare `NaN != NaN` height sails past a naive equality check, so
/// this asserts finiteness explicitly).
#[test]
fn nonfinite_font_size_override_is_sanitized_to_the_default() {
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
            let default_h = field_row(14.0);
            // Every poisoned value the builder now admits.
            for (seed, bad) in [
                (0xF0A0u64, f32::NAN),
                (0xF0A1, f32::INFINITY),
                (0xF0A2, f32::NEG_INFINITY),
                (0xF0A3, 0.0),
                (0xF0A4, -5.0),
            ] {
                let f = frame_of(seed, || plain_field().font_size(bad));
                let h = f.box_rect.size.height;
                assert!(
                    h.is_finite(),
                    "`.font_size({bad})` must not produce a non-finite box \
                     height (it would poison layout / hang Taffy); got {h}"
                );
                assert!(
                    (h - default_h).abs() < 0.01,
                    "a nonsensical `.font_size({bad})` must inherit the default \
                     cascade size (box {default_h}); got {h}"
                );
            }
        });
    });
}

/// **`Renderable::layout` itself honours the font size** — pinned directly,
/// with no arena and no shadow tree.
///
/// `measure_context` (the connected-tree first-class size source) and
/// `Renderable::layout` (the single-leaf measure) are two independent paths onto
/// `textfield_intrinsic`. The `frame_of` arms drive whichever one the runtime
/// picks; this arm pins `Renderable::layout` on its own, so a fix that threads
/// the theme through only one of them cannot green the file.
#[test]
fn layout_grows_with_font_size_directly() {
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
            // Heat 3 / U5-1 b2: the connected solve's answer.
            let default = openapp_widgets_testkit::solved_size(c, || plain_field().build());
            let big =
                openapp_widgets_testkit::solved_size(c, || plain_field().font_size(24.0).build());

            assert!(
                (default.height - field_row(14.0)).abs() < 0.01,
                "the default field's solved height must stay exactly \
                 the closed-field row at 14pt (byte-identical default); got {}",
                default.height
            );
            assert!(
                (big.height - field_row(24.0)).abs() < 0.01,
                "the connected solve must reserve the 24pt closed-field row for a \
                 `.font_size(24.0)` field; got {}.",
                big.height
            );
        });
    });
}

/// **A themed body `font_size` (no builder override) reaches the ink and the
/// box.** The `None` arm of `resolved_font_size` — the cascade inherit path.
#[test]
fn themed_body_font_size_reaches_the_field() {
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
            let measure = |body: f32| {
                let mut theme = ComputedStyle::root_default();
                theme.font_size = body;
                // Heat 3 / U5-1 b2: the connected solve under that theme.
                openapp_widgets_testkit::Solve::new(c)
                    .theme(&theme)
                    .size(|| plain_field().build())
            };

            let at_14 = measure(14.0);
            let at_28 = measure(28.0);

            assert!(
                (at_14.height - field_row(14.0)).abs() < 0.01,
                "sanity: a 14pt body theme must still give the 14pt closed-field row; \
                 got {}",
                at_14.height
            );
            assert!(
                (at_28.height - field_row(28.0)).abs() < 0.01,
                "a theme whose body font_size is 28 must reserve the 28pt \
                 closed-field row for an un-overridden field (the cascade INHERIT arm); got \
                 {}. The field ignored ctx.theme.font_size.",
                at_28.height
            );
        });
    });
}

// ─── The cascade's family / weight / style reach the shaper ─────────────

/// **`.font_family(..)` reaches the shaped paragraph.**
///
/// The family cannot be observed as "bigger" — it is observed as DIFFERENT ink
/// at an identical size. Menlo is a fixed-pitch face, so its advance for
/// `CONTENT` differs from the proportional system default by far more than any
/// f32 noise.
#[test]
fn font_family_reaches_the_shaped_paragraph() {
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
            let default = frame_of(0xF031, plain_field);
            let menlo = frame_of(0xF032, || plain_field().font_family("Menlo"));

            eprintln!(
                "[TF-typography] family: default {:?} vs Menlo {:?}",
                default.ink, menlo.ink
            );
            assert!(
                (menlo.ink.width - default.ink.width).abs() > 1.0,
                "`.font_family(\"Menlo\")` must shape DIFFERENT ink from the \
                 system-default face at the same size; got {} vs {}. Identical \
                 widths mean the family never reached Skia (paint shaped through \
                 `from_simple_string`, which has no family parameter at all).",
                menlo.ink.width,
                default.ink.width
            );
        });
    });
}

/// **A cascaded `font_weight` / `font_style` reaches the shaped paragraph.**
///
/// `TextField` has no `.font_weight(..)` / `.font_style(..)` builder — weight and
/// italic arrive ONLY through the §8 cascade (`.style(Style { font_weight, .. })`),
/// which
/// is precisely the surface that resolved and was discarded. Bold and italic
/// faces have different advances from Regular upright at the same size.
#[test]
fn cascaded_weight_and_italic_reach_the_shaped_paragraph() {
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
            let regular = frame_of(0xF041, plain_field);
            let bold = frame_of(0xF042, || {
                plain_field().style(Style::default().with_font_weight(FontWeight::Bold))
            });
            // Italic is pinned with the family held CONSTANT at Georgia, so the
            // ONLY difference between the two frames is the cascaded style bit.
            // Why not the default face: a direct probe of the shaper showed the
            // system-default / Helvetica / Menlo faces resolve NO distinct italic
            // variant — upright and italic shape to byte-identical advances
            // (69.250 vs 69.250) — so an italic assertion on the default face
            // cannot distinguish "italic reached the shaper" from "italic was
            // dropped", and would be a vacuous test. Georgia has a real italic
            // face (72.760 vs 74.430 at 14pt) and so is a genuine observable.
            let georgia = |italic: bool| {
                move || {
                    plain_field().font_family("Georgia").style({
                        let mut style = Style::default();
                        style.font_style = italic.then_some(FontStyle::Italic);
                        style
                    })
                }
            };
            let upright = frame_of(0xF043, georgia(false));
            let italic = frame_of(0xF044, georgia(true));

            eprintln!(
                "[TF-typography] weight/style: regular {:?} bold {:?} italic {:?}",
                regular.ink, bold.ink, italic.ink
            );
            assert!(
                (bold.ink.width - regular.ink.width).abs() > 0.5,
                "`.style(Style::new().font_weight(Bold))` must shape a BOLD face \
                 (different advance from Regular); got {} vs {}. Equal means the \
                 resolved weight was dropped on the way to the shaper.",
                bold.ink.width,
                regular.ink.width
            );
            eprintln!(
                "[TF-typography] Georgia: upright {:?} italic {:?}",
                upright.ink, italic.ink
            );
            assert!(
                (italic.ink.width - upright.ink.width).abs() > 0.5,
                "`.style(Style {{ font_style: Some(Italic), .. }})` must shape an \
                 ITALIC face; got {} vs {} at the SAME family (Georgia) and size, \
                 so the italic bit is the only variable. Equal means the resolved \
                 font_style was dropped on the way to the shaper.",
                italic.ink.width,
                upright.ink.width
            );
        });
    });
}

/// **The LIVE accessibility path — ONE mounted field, pref changed underneath
/// it, must RE-SHAPE.**
///
/// The other `text_scale` arm builds a fresh field per scale, so it proves the
/// resolution but never touches the paragraph cache (a cold cache cannot serve
/// a stale entry). This arm is the real user scenario: a window is already open
/// and mounted when the user drags the macOS "larger text" slider. The SAME
/// `TextField` — and therefore the same `FieldParagraphCache` — must re-shape,
/// because the resolved font size moved while the field's TEXT did not. The
/// pre-`TypographyKey` cache key was `(content, color, version, width)`, none of
/// which changes here, so it reported a HIT and the field kept painting the
/// paragraph shaped at the old scale.
///
/// **AP#18 revert-replay:** drop `|| c.typography != *typography` from
/// `FieldParagraphCache::get_or_build`'s `needs_rebuild` → the second frame's
/// ink equals the first's and the assertion flips RED.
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

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF051).unwrap()));
            let root: Box<dyn openapp_widget::Widget> =
                runtime.scope_run(|| Box::new(column().child(plain_field().build())));
            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);

            // Frame 1 at 1.0× — this POPULATES the field's paragraph cache.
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

            eprintln!("[TF-typography] live pref change: ink {ink1:?} -> {ink2:?}");
            let r = ink2.width / ink1.width;
            assert!(
                (r - 1.5).abs() < EPS,
                "a text_scale 1.0 -> 1.5 write under an ALREADY-MOUNTED field must \
                 re-shape its paragraph 1.5× as wide; got ratio {r} ({} vs {}). \
                 Exactly 1.0 means the per-field paragraph cache reported a HIT \
                 and served the paragraph shaped at the OLD scale — the text, the \
                 color, the version and the width did not move, so only the \
                 TypographyKey can distinguish these two frames.",
                ink2.width,
                ink1.width
            );
        });
    });
}

// ─── The NEW typography builders (weight / style / align) ────────────────
//
// The three builders added by the typography-cleanup card. Unlike the cascaded
// `.style(Style { .. })` arms above, these exercise the DEDICATED builder
// surface — and, for weight/style, THE `has_typography_override` trap.

/// **`.font_weight(Bold)` builder on a DEFAULT theme reaches the ink — THE
/// `has_typography_override` trap.**
///
/// The arm the whole builder cleanup exists to protect. `.font_weight(Bold)`
/// sets the builder override while `theme.font_weight` stays `Regular` (the root
/// default). `has_typography_override` MUST test the RESOLVED weight: if it
/// tested `theme.font_weight` instead, it would return `false`,
/// `resolve_text_style` would take the `plain` else-arm, and the bold would be
/// SILENTLY DROPPED (bold ink == regular ink). Reading the resolved weight takes
/// the styled path and the bold reaches Skia.
///
/// **AP#18 revert-replay:** in `TextField::has_typography_override`, replace
/// `self.resolved_font_weight(theme) != FontWeight::default()` with
/// `theme.font_weight != FontWeight::default()` (and the style clause likewise) →
/// this arm flips RED: the bold ink collapses onto the regular ink.
#[test]
fn font_weight_builder_reaches_the_ink_on_default_theme() {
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
            let regular = frame_of(0xF061, plain_field);
            let bold = frame_of(0xF062, || plain_field().font_weight(FontWeight::Bold));

            eprintln!(
                "[TF-typography] font_weight builder: regular {:?} bold {:?}",
                regular.ink, bold.ink
            );
            assert!(
                (bold.ink.width - regular.ink.width).abs() > 0.5,
                "`.font_weight(FontWeight::Bold)` on a DEFAULT theme must shape a \
                 BOLD face (a different advance from Regular); got {} vs {}. Equal \
                 means `has_typography_override` tested `theme.font_weight` (still \
                 Regular) instead of the RESOLVED weight, took the `plain` else-arm, \
                 and DROPPED the builder's bold — the silent no-op this fix kills.",
                bold.ink.width,
                regular.ink.width
            );
        });
    });
}

/// **`.font_style(Italic)` builder reaches the ink — held at Georgia.**
///
/// Georgia because the system-default / Helvetica / Menlo faces resolve no
/// distinct italic variant (see `cascaded_weight_and_italic_...`), so an italic
/// assertion on them is vacuous. Family is held CONSTANT at Georgia so the
/// italic bit is the only variable.
#[test]
fn font_style_builder_reaches_the_ink_on_georgia() {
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
            let upright = frame_of(0xF063, || plain_field().font_family("Georgia"));
            let italic = frame_of(0xF064, || {
                plain_field()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!(
                "[TF-typography] font_style builder: Georgia upright {:?} italic {:?}",
                upright.ink, italic.ink
            );
            assert!(
                (italic.ink.width - upright.ink.width).abs() > 0.5,
                "`.font_style(FontStyle::Italic)` must shape an ITALIC face; got {} \
                 vs {} at the SAME family (Georgia) and size, so the italic bit is \
                 the only variable. Equal means the builder's font_style was dropped.",
                italic.ink.width,
                upright.ink.width
            );
        });
    });
}

/// **`.text_align(Center)` does NOT RESHAPE the single-line ink — the
/// INFINITY-shaping invariant.**
///
/// A `TextField` shapes its single line at `f32::INFINITY` width (laying out the
/// FULL line with correct per-byte caret geometry), where Skia's own paragraph
/// alignment is a no-op. The field honours `.text_align(..)` by displacing the
/// painted ORIGIN (witnessed in `text_align_center_shifts_the_field_ink_and_caret_tracks`
/// et al.), NOT by re-shaping at a finite width — so the shaped-glyph box (the
/// `DrawParagraph` intrinsic SIZE) stays BYTE-IDENTICAL between Center and Start.
/// This arm pins that invariant: a difference here would mean the fix abandoned
/// INFINITY shaping (which would drop overflow glyphs / break the caret) instead
/// of applying a pure origin offset.
#[test]
fn text_align_does_not_reshape_the_single_line_ink() {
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
            let start = frame_of(0xF065, plain_field);
            let center = frame_of(0xF066, || plain_field().text_align(TextAlign::Center));

            eprintln!(
                "[TF-typography] text_align (INFINITY shape preserved): start {:?} center {:?}",
                start.ink, center.ink
            );
            assert!(
                (center.ink.width - start.ink.width).abs() < 0.01,
                "`.text_align(Center)` on a single-line TextField (shaped at \
                 f32::INFINITY) must leave the shaped-glyph box BYTE-IDENTICAL to \
                 the default; got {} vs {}. A difference would mean the alignment \
                 fix re-shaped at a finite width instead of applying a pure origin \
                 offset — which would drop overflow glyphs and break the caret. The \
                 origin shift itself is witnessed separately (the caret / hit-test \
                 arms below).",
                center.ink.width,
                start.ink.width
            );
        });
    });
}

// ─── The single-line alignment OFFSET (the i18n correctness fix) ─────────
//
// `TextField` shapes at `f32::INFINITY`, where Skia's paragraph alignment is a
// no-op, so `.text_align(Center/End)` and an RTL run were INERT — the ink
// left-pinned regardless. The fix keeps INFINITY shaping (full-line caret
// geometry) and applies a horizontal ALIGNMENT OFFSET at paint, threaded through
// every x-site (paint origin, caret x, selection, hit-test, IME anchor) so the
// ink, caret and click all move together. These arms drive a FOCUSED stand-alone
// paint (mirroring `text_field_password_caret_x.rs`) and read the painted
// paragraph origin + caret rect the painter actually recorded.
//
// AP#18 revert-replay: force the computed ALIGNMENT offset to 0 (return `0.0`
// from `field_paragraph_cache::single_line_align_offset`) → arms 1-3 + the
// hit-test arm flip RED; the overflow arm stays GREEN (its alignment offset is
// already 0 on overflow — its Center/Start origins stay equal). The paint stamp
// is now `align_off - scroll`; the SCROLL half (which keeps the end caret inside
// an overflowing box) is revert-replayed in `behav_text_field_hscroll.rs`.

/// `TextField::PADDING.left` / `.right` / `.top` mirrored for the ground-truth
/// content-rect math (the field insets its text by 6/6/4/4).
const PAD_L: f32 = 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_R: f32 = 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_TOP: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// Arabic "مرحبا" — a strong-RTL run. UAX-9 first-strong resolves its base
/// direction to Rtl, so `Start` alignment pins it to the RIGHT edge.
const RTL_TEXT: &str = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";

/// Build a FOCUSED single-line field over `text` (optional `align`), install the
/// production caret at end-of-text, run layout + paint into a `MockPainter` at
/// the given field `width`, and return the OWNED field + the recorded calls. The
/// field is returned so a caller can further drive the production hit-test
/// (`place_caret_at_for_test`) against the SAME painted geometry.
fn paint_field(
    text: &str,
    align: Option<TextAlign>,
    width: f32,
) -> (
    crate::editor_geometry_fixture::EditorFixture<TextField<EditHistory<openapp_text::GapBuffer>>>,
    Vec<PaintCall>,
) {
    paint_field_in(text, align, width, openapp_geo::LayoutDirection::Ltr)
}

/// [`paint_field`] in a window of `window` direction (w5-105a: a field starts where
/// its WINDOW starts).
fn paint_field_in(
    text: &str,
    align: Option<TextAlign>,
    width: f32,
    window: openapp_geo::LayoutDirection,
) -> (
    crate::editor_geometry_fixture::EditorFixture<TextField<EditHistory<openapp_text::GapBuffer>>>,
    Vec<PaintCall>,
) {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = text_field(EditHistory::new(openapp_text::GapBuffer::from(text)));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    let field = b.build();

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

/// The x of the narrow (1px-wide) caret `FillRect` a focused field paints. The
/// background is a `FillRrect` and a collapsed caret paints no selection, so the
/// only thin `FillRect` is the caret.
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
/// back the resolved caret byte (ASCII ⇒ `CaretPos` == byte). `place_caret_at`
/// builds the same `EditTarget` (with the alignment offset) the runtime does.
fn caret_byte_after_center_click(text: &str, align: Option<TextAlign>, width: f32) -> usize {
    debug_assert!(text.is_ascii());
    let (field, _calls) = paint_field(text, align, width);
    let clicked =
        field.place_caret_at_for_test(openapp_geo::space::Point::new(width / 2.0, PAD_TOP + 8.0));
    assert!(clicked, "the centre click must resolve to a byte");
    // Synchronous read of the just-set caret: the canonical getter, not the
    // settle-based `position()` projection (docs/selection-text-inventory.md,
    // "Settlement and command semantics").
    field.probe().caret().expect("caret").peek_position().0
}

/// **Arm 1 — `.text_align(Center)` shifts the painted ink RIGHT of Start, and the
/// end-of-text caret TRACKS the shifted ink's right edge.**
///
/// The caret-tracks-ink half is the load-bearing one: the painted caret rides the
/// SAME `text_origin` as the paragraph, so a caret x-site that missed the offset
/// would leave the caret at the unshifted edge while the ink moved.
#[test]
fn text_align_center_shifts_the_field_ink_and_caret_tracks() {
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
            let (_fs, start) = paint_field("Hello", None, 360.0);
            let (_fc, center) = paint_field("Hello", Some(TextAlign::Center), 360.0);

            let start_origin = paragraph_origin_x(&start);
            let center_origin = paragraph_origin_x(&center);
            let center_ink = ink_width(&center);
            let center_caret = caret_x(&center);

            eprintln!(
                "[TF-align] center: start_origin {start_origin} center_origin \
                 {center_origin} ink {center_ink} caret {center_caret}"
            );
            assert!(
                center_origin > start_origin + 20.0,
                "`.text_align(Center)` on a wide single-line field must displace the \
                 painted ink RIGHT of the Start origin; got center {center_origin} \
                 vs start {start_origin}. Equal means the single-line alignment \
                 offset was never applied (Skia alignment is a no-op at \
                 f32::INFINITY, so the field must shift the ink itself)."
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

/// **Arm 2 — `.text_align(End)` pins the LTR ink's right edge to the content
/// right edge.**
#[test]
fn text_align_end_pins_the_field_ink_to_the_right_edge() {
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
            let (_f, end) = paint_field("Hello", Some(TextAlign::End), width);
            let origin = paragraph_origin_x(&end);
            let ink = ink_width(&end);
            let right_edge = origin + ink;
            let content_right = width - PAD_R;

            eprintln!("[TF-align] end: origin {origin} ink {ink} right_edge {right_edge}");
            assert!(
                (right_edge - content_right).abs() < 2.0,
                "`.text_align(End)` (LTR) must pin the ink's right edge to the \
                 content right edge (width - PADDING.right = {content_right}); got \
                 {right_edge} (origin {origin} + ink {ink}). A right edge near the \
                 LEFT padding means End did not shift the ink."
            );
        });
    });
}

/// **Arm 3 — the i18n headline: an RTL run under the DEFAULT alignment sits at
/// the RIGHT edge, not the left.**
///
/// `Start` under an RTL base direction (UAX-9 first-strong resolves the Arabic
/// run Rtl) resolves to the RIGHT edge. An LTR run under the same default
/// left-pins. Comparing the two ink origins on the same field is the whole
/// "there are other languages than English" defect.
///
/// A field starts where the WINDOW starts — the Arabic run is painted in an RTL
/// window, and the same run in an LTR window LEFT-pins.
#[test]
fn rtl_default_align_sits_at_the_right_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let width = 360.0;
            let (_fl, ltr) = paint_field("Hello", None, width);
            let (_fr, rtl) = paint_field_in(RTL_TEXT, None, width, openapp_geo::LayoutDirection::Rtl);
            let (_fx, rtl_in_ltr) = paint_field(RTL_TEXT, None, width);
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
                "[TF-align] rtl: ltr_origin {ltr_origin} rtl_origin {rtl_origin} \
                 rtl_ink {rtl_ink} rtl_right {rtl_right} content_right {content_right}"
            );
            assert!(
                (ltr_origin - PAD_L).abs() < 2.0,
                "an LTR string under default (Start) alignment must LEFT-pin at \
                 PADDING.left ({PAD_L}); got {ltr_origin}"
            );
            assert!(
                rtl_origin > ltr_origin + 20.0,
                "an RTL string (Arabic) under DEFAULT alignment must sit RIGHT of an \
                 LTR string's left-pinned origin — Start resolves to the RIGHT edge \
                 under an RTL base direction; got rtl {rtl_origin} vs ltr \
                 {ltr_origin}. Equal means the field LEFT-pinned the RTL run (the \
                 i18n defect: 'there are other languages than English')."
            );
            assert!(
                (rtl_right - content_right).abs() < 2.0,
                "the RTL run's right edge must sit at the content right edge \
                 ({content_right}); got {rtl_right} (origin {rtl_origin} + ink \
                 {rtl_ink})"
            );
        });
    });
}

/// **Arm 4 — on overflow the Center ALIGNMENT offset COLLAPSES to 0 (it does not
/// push the head off), and the single-line horizontal scroll-to-caret (CARD 5)
/// keeps the end caret INSIDE the content box.**
///
/// Pre-CARD-5 an overflowing line clipped at the start edge with the end caret
/// off-screen at `origin + ink`; CARD 5 scrolls the view so the caret stays
/// visible. This arm therefore isolates the ALIGNMENT contribution the
/// SCROLL-INDEPENDENT way: Center and Start overflow the SAME text with the caret
/// at the same (end) position, so they scroll IDENTICALLY — a Center that still
/// added `slack/2` on overflow would sit RIGHT of Start, so the two origins must
/// be EQUAL (the alignment offset collapsed to 0). The end caret is then pinned
/// to the right content edge by the scroll, not off-screen.
///
/// AP#18: forcing `single_line_align_offset` to 0 leaves this GREEN (align is
/// already 0 on overflow — the origins stay equal). The scroll half is
/// revert-replayed in `behav_text_field_hscroll.rs` (stubbing the scroll fold
/// leaps the end caret back to `origin + ink`, far right of the box).
#[test]
fn overflow_center_collapses_the_field_offset_to_zero() {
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
            let (_fc, center) = paint_field(long, Some(TextAlign::Center), width);
            let (_fs, start) = paint_field(long, Some(TextAlign::Start), width);
            let center_origin = paragraph_origin_x(&center);
            let start_origin = paragraph_origin_x(&start);
            let ink = ink_width(&center);
            let caret = caret_x(&center);
            let content_right = width - PAD_R;

            eprintln!(
                "[TF-align] overflow: center_origin {center_origin} start_origin \
                 {start_origin} ink {ink} caret {caret} content_right {content_right}"
            );
            assert!(
                ink > width,
                "fixture sanity: the long text must be wider than the field (ink \
                 {ink} > {width})"
            );
            assert!(
                (center_origin - start_origin).abs() < 0.5,
                "on overflow the Center ALIGNMENT offset must COLLAPSE to 0 — the \
                 Center origin must EQUAL the Start origin (both scroll identically \
                 for the end caret); got center {center_origin} vs start \
                 {start_origin}. A Center origin right of Start means the alignment \
                 offset added `slack/2` on overflow, pushing the visible head off \
                 the left edge."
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

/// **Arm 5 (hit-test) — a centre-of-field click lands on an INTERIOR byte of the
/// CENTRED text, not on the Start clamp-to-end.**
///
/// The paint arms observe the paragraph + caret (which share `text_origin`); this
/// arm independently pins the CLICK path (`place_at`'s `EditTarget.pad_left`). A
/// centre click on a short LEFT-pinned Start field clamps to the model end; the
/// same click on the CENTRED text lands inside it. A `place_at` that missed the
/// offset would resolve both identically — the wrong-glyph defect.
#[test]
fn text_align_center_hit_test_lands_on_the_shifted_glyph() {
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

            eprintln!("[TF-align] centre-click byte: start {start_byte} center {center_byte}");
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
                 CENTRED text (byte {center_byte}), left of the Start clamp-to-end \
                 ({start_byte}). Equal means the click hit-test (place_at) did not \
                 receive the alignment offset — the caret lands on a different glyph \
                 than the user clicked (the wrong-glyph defect)."
            );
            assert!(
                center_byte > 0,
                "the centre click must land strictly inside the centred text; got \
                 {center_byte}"
            );
        });
    });
}
