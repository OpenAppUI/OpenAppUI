//! **TextArea typography — the §8 cascade actually reaches the shaped paragraph.**
//!
//! The sibling of `behav_text_field_typography.rs`. `TextArea` resolved its style
//! cascade (`resolve_style_slots` → `cascade_with_accessibility`, which scales
//! `font_size` by the accessibility `text_scale`) and then THREW IT AWAY: paint
//! built `TextStyle::plain(Self::DEFAULT_FONT_SIZE, computed.color)` — a
//! hardcoded `14.0` with every other typography property defaulted — and read
//! only `computed.color` off the style it had just resolved.
//!
//! Two user-visible consequences, both witnessed here:
//!
//! 1. **The accessibility defect (headline).** The macOS system `text_scale`
//!    preference resized every `Text` / `Checkbox` / `Switch` but NOT a single
//!    editable widget. A low-vision user asking for "larger text" got bigger
//!    labels above a frozen-14px editor. The area even subscribed to the prefs
//!    signal (`AccessibilityPreferences::signal().get()`, `text_area.rs`
//!    paint) and faithfully repainted at the same size.
//! 2. **`.font_size(..)` / `.font_family(..)` / a cascaded weight/italic were
//!    inert** — the resolved typography never reached the shaper.
//!
//! # The band-aid-immune observable — and why there is no "box" arm
//!
//! Every arm drives the PRODUCTION `Runtime::layout` + `Runtime::paint` walk over
//! a real `text_area(..)` root and reads the `DrawParagraph` **intrinsic size**
//! the painter actually recorded — the real shaped-glyph box, not a re-derivation.
//!
//! The `TextField` sibling additionally asserts on the reserved BOX, because its
//! `Renderable::layout` computes an intrinsic height from the font size. That arm
//! deliberately has NO counterpart here: `TextArea::layout` returns `c.max`
//! unconditionally and is `TaffyStyleContribution::IntrinsicFill` by design
//! ("fill the parent-assigned box on both axes", P4.15.14-a0c ruling #7) — its
//! height comes from its parent, never from its content. Row-based sizing
//! (`min_rows` / `max_rows`) is a separate future piece. So for `TextArea` the
//! cascade must reach the INK and the caret, and the box contract is untouched.
//!
//! # AP#18 revert-replay
//!
//! Each of these was verified by EXECUTING the revert, not by reasoning about it.
//!
//! * Restore `let style = TextStyle::plain(Self::DEFAULT_FONT_SIZE, computed.color);`
//!   in `TextArea::paint`'s shape closure → ALL 9 arms flip RED (observed). The
//!   ink freezes at 14px / system-default face / Regular / upright, and the caret
//!   arm goes with them — which is itself the proof that the caret rides the
//!   shaped paragraph rather than a parallel size computation.
//! * Delete the `Some(override_size) => override_size * scale` arm of
//!   `TextArea::resolved_font_size` → `text_scale_resizes_a_font_sized_area`
//!   flips RED, and ONLY it (observed 8 pass / 1 fail): an explicitly-sized area
//!   stops scaling while body text scales — the low-vision regression, on the
//!   override arm.
//! * Restore the constant key `&TypographyKey::plain(Self::DEFAULT_FONT_SIZE)` at
//!   `TextArea::paint`'s `get_or_build` call (i.e. stop passing
//!   `self.typography_key(&computed)`) →
//!   `live_text_scale_change_reshapes_one_mounted_area` flips RED, and ONLY it
//!   (observed 8 pass / 1 fail): the second frame serves the paragraph cached at
//!   the previous scale. The OTHER arms deliberately do NOT pin the cache key —
//!   they each build a FRESH area, whose cache is cold, so there is no stale
//!   entry to serve. Only an area that SURVIVES the pref change exercises the
//!   key, which is also the real user path (the pref changes under an
//!   already-mounted window).
//!
//! ## Honestly NOT pinned: the caret FALLBACK height
//!
//! `TextArea::paint` and `text_area_caret_local_rect` both fall back to a
//! paint-stamped `resolved_font_size * LINE_HEIGHT_FACTOR` when
//! `LaidOutParagraph::line_box_for_byte` returns `None`. Re-hardcoding BOTH
//! fallbacks back to `DEFAULT_FONT_SIZE * 1.4` flips NOTHING red here — verified
//! by executing that revert (9/9 still pass). That is expected and is stated
//! rather than papered over: `line_box_for_byte` returns `Some` for any paragraph
//! shaped against a real font stack, so the fallback is unreachable from a test
//! on a font-bearing host. No behavioral witness can pin it, and inventing a
//! fontless-host harness to reach it would buy coverage of a degenerate path at
//! a large complexity cost.
//!
//! What DOES justify the stamp is a code-level invariant, verified by
//! inspection rather than by this file: the draw site and the damage site must
//! agree on that fallback, or a partial repaint leaves stale caret pixels (the
//! coherence contract on `caret_sliver_local_lined`). Both now read ONE shared
//! `Cell`, so they cannot diverge — which is also why the change had to touch
//! both sides or neither. `caret_spans_the_resolved_line_box` pins the caret on
//! the REACHABLE path (the line box, via the shape) and flips RED under the first
//! revert above.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Styleable;
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, FontStyle, FontWeight, Style, TextAlign,
};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{text_area, TextAreaBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

/// Wide enough that a `soft_wrap` area never wraps `CONTENT` even at 24pt, so
/// the un-wrapped arms measure a genuine single-line advance.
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

/// Mount `build()`'s area as the `Runtime` root, run a genuine layout + paint
/// pass, and return the recorded `DrawParagraph` intrinsic size (THE INK).
/// Panics loudly if the area never shaped a paragraph, so no arm can pass
/// vacuously.
fn ink_of(
    seed: u64,
    build: impl FnOnce() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Size {
    ink_of_at(seed, VIEWPORT, build)
}

/// [`ink_of`] at an explicit viewport — the `soft_wrap` arms need a narrow well.
fn ink_of_at(
    seed: u64,
    viewport: Size,
    build: impl FnOnce() -> TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>,
) -> Size {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // A bare `TextArea` root is handed the exact viewport constraints and fills
    // them (IntrinsicFill) — which is the contract, and is exactly what the
    // `soft_wrap` arms want: the wrap width IS the viewport width.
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

// ─── THE A11Y WITNESS — the headline defect ─────────────────────────────

/// **A live `text_scale` change resizes a real `TextArea`'s ink.**
///
/// The sibling of `behav_text_field_typography.rs`'s
/// `text_scale_resizes_the_field`. At `text_scale = S` the shaped ink must be
/// exactly `S×` its unscaled width.
#[test]
fn text_scale_resizes_the_area() {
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

            let base = ink_at_scale(1.0, 0xA001, plain_area);
            let scaled = ink_at_scale(scale, 0xA002, plain_area);

            eprintln!("[TA-typography] scale={scale} ink {base:?} -> {scaled:?}");

            assert!(
                base.width > 1.0,
                "degenerate base ink {base:?} — the area never shaped; the ratio \
                 assertion below would be vacuous"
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
/// still scales.
///
/// The `None` arm scales via the cascade (`cascade_with_accessibility` multiplies
/// `theme.font_size`); an explicit override never enters that cascade and must be
/// multiplied by hand. Miss that and a user-sized area renders frozen at 1.0×
/// while body text scales — the low-vision regression, reintroduced on the arm
/// the inherit-path witness above cannot see.
#[test]
fn text_scale_resizes_a_font_sized_area() {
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
            let base = ink_at_scale(1.0, 0xA011, sized);
            let scaled = ink_at_scale(scale, 0xA012, sized);

            let r = scaled.width / base.width;
            assert!(
                (r - scale).abs() < EPS,
                "a `.font_size(20.0)` TextArea at text_scale={scale} must still \
                 shape {scale}× as wide (20 * 1.5 = 30pt); got ratio {r} ({} vs \
                 {}). 1.0 means the override arm of resolved_font_size dropped the \
                 text_scale multiply.",
                scaled.width,
                base.width
            );
        });
    });
}

// ─── The builder overrides reach the ink ────────────────────────────────

/// **`.font_size(24.0)` reaches the shaped paragraph.** The card's headline
/// font-size arm.
#[test]
fn font_size_reaches_the_shaped_paragraph() {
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
            let default = ink_of(0xA021, plain_area);
            let big = ink_of(0xA022, || plain_area().font_size(24.0));

            eprintln!("[TA-typography] font_size: ink {default:?} -> {big:?}");

            let r = big.width / default.width;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.05,
                "`.font_size(24.0)` must shape the text at 24pt over the 14pt \
                 default (ratio ≈ {:.3}); got {r} ({} vs {}). 1.0 means the builder \
                 is inert — paint still shapes at DEFAULT_FONT_SIZE.",
                24.0 / 14.0,
                big.width,
                default.width
            );

            // The line box grows too: the intrinsic HEIGHT of a one-line
            // paragraph is that line's advance, which is font-size-driven.
            assert!(
                big.height > default.height + 1.0,
                "a 24pt paragraph's line advance must exceed the 14pt default's; \
                 got {} vs {}",
                big.height,
                default.height
            );
        });
    });
}

/// **A themed body `font_size` (no builder override) reaches the ink.** The
/// `None` arm of `resolved_font_size` — the cascade INHERIT path, which is the
/// arm the `text_scale` witness rides and the one `.font_size(..)` cannot cover.
#[test]
fn themed_body_font_size_reaches_the_area() {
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

            let at_14 = ink_at_body(14.0, 0xA031);
            let at_28 = ink_at_body(28.0, 0xA032);

            eprintln!("[TA-typography] themed body: 14 {at_14:?} -> 28 {at_28:?}");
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
            let default = ink_of(0xA041, plain_area);
            let menlo = ink_of(0xA042, || plain_area().font_family("Menlo"));

            eprintln!("[TA-typography] family: default {default:?} vs Menlo {menlo:?}");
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

/// **A cascaded `font_weight` / `font_style` reaches the shaped paragraph.**
///
/// `TextArea` has no `.font_weight(..)` / `.font_style(..)` builder — weight and
/// italic arrive ONLY through the §8 cascade (`.style(Style { font_weight, .. })`),
/// which is precisely the surface that resolved and was discarded.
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
            let regular = ink_of(0xA051, plain_area);
            let bold = ink_of(0xA052, || {
                plain_area().style(Style::default().with_font_weight(FontWeight::Bold))
            });
            // Italic is pinned with the family held CONSTANT at Georgia, so the
            // ONLY difference between the two frames is the cascaded style bit.
            // Why not the default face: the sibling TextField witness recorded a
            // direct probe showing the system-default / Helvetica / Menlo faces
            // resolve NO distinct italic variant — upright and italic shape to
            // byte-identical advances — so an italic assertion on the default
            // face cannot distinguish "italic reached the shaper" from "italic
            // was dropped", and would be vacuous. Georgia has a real italic face.
            let georgia = |italic: bool| {
                move || {
                    plain_area().font_family("Georgia").style({
                        let mut style = Style::default();
                        style.font_style = italic.then_some(FontStyle::Italic);
                        style
                    })
                }
            };
            let upright = ink_of(0xA053, georgia(false));
            let italic = ink_of(0xA054, georgia(true));

            eprintln!(
                "[TA-typography] weight/style: regular {regular:?} bold {bold:?}; \
                 Georgia upright {upright:?} italic {italic:?}"
            );
            assert!(
                (bold.width - regular.width).abs() > 0.5,
                "`.style(Style {{ font_weight: Some(Bold), .. }})` must shape a \
                 BOLD face (different advance from Regular); got {} vs {}. Equal \
                 means the resolved weight was dropped on the way to the shaper.",
                bold.width,
                regular.width
            );
            assert!(
                (italic.width - upright.width).abs() > 0.5,
                "`.style(Style {{ font_style: Some(Italic), .. }})` must shape an \
                 ITALIC face; got {} vs {} at the SAME family (Georgia) and size, \
                 so the italic bit is the only variable. Equal means the resolved \
                 font_style was dropped on the way to the shaper.",
                italic.width,
                upright.width
            );
        });
    });
}

// ─── soft_wrap × the resolved size ──────────────────────────────────────

/// **The resolved size reaches the shaper on BOTH `shape_width` branches.**
///
/// `TextArea::paint` picks `shape_width = soft_wrap ? bounds.width : INFINITY`.
/// The two branches are genuinely different shaping calls, so the size must be
/// proven to reach each.
///
/// # Read the observable carefully — width is the WRONG axis here
///
/// `LaidOutParagraph::intrinsic_size().width` is Skia's `max_intrinsic_width`
/// (`paragraph.rs`) — the width the text would occupy if it were NOT wrapped. It
/// is therefore **wrap-independent**: a soft-wrapped 200px-well paragraph and its
/// no-wrap twin report the SAME width (observed: 614.77 for both). A width-based
/// assertion here would prove nothing about wrapping and would silently pass on
/// either branch.
///
/// The **HEIGHT** is the discriminator, and it is a genuine one:
///
/// * **`soft_wrap(true)`** at a narrow well: the text breaks into N lines, so the
///   height is `N × advance`. A 24pt font fits fewer glyphs per line ⇒ MORE lines,
///   each TALLER. Both factors need the resolved size to have reached the shaper
///   on the finite-`shape_width` call, so a frozen-14pt shape is caught here.
/// * **`soft_wrap(false)`**: `shape_width = INFINITY` ⇒ exactly ONE line, whose
///   height is that line's advance — which scales with the resolved size. The
///   one-line height ALSO proves the INFINITY branch was actually taken (the same
///   text in the same well wraps to 4 lines when it is not).
#[test]
fn soft_wrap_shapes_at_the_resolved_size_on_both_branches() {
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

            // Long enough to wrap several times in the narrow well below at BOTH
            // sizes, so the compare is many-lines vs many-more-lines.
            const LONG: &str = "The quick brown fox jumps over the lazy dog while \
                                the industrious badger quietly reticulates splines";
            const NARROW: Size = Size {
                width: 200.0,
                height: 400.0,
            };
            let long_area = || text_area(EditHistory::new(openapp_text::GapBuffer::from(LONG)));

            // ── soft_wrap = true: the wrap width caps the ink width; a bigger
            //    font must wrap into more/taller lines.
            let wrapped_14 = ink_of_at(0xA061, NARROW, || long_area().soft_wrap(true));
            let wrapped_24 = ink_of_at(0xA062, NARROW, || {
                long_area().soft_wrap(true).font_size(24.0)
            });

            eprintln!("[TA-typography] soft_wrap=true: 14pt {wrapped_14:?} 24pt {wrapped_24:?}");

            // ── soft_wrap = false: the INFINITY branch, same text, same well.
            let nowrap_14 = ink_of_at(0xA063, NARROW, || long_area().soft_wrap(false));
            let nowrap_24 = ink_of_at(0xA064, NARROW, || {
                long_area().soft_wrap(false).font_size(24.0)
            });

            eprintln!("[TA-typography] soft_wrap=false: 14pt {nowrap_14:?} 24pt {nowrap_24:?}");

            // Fixture sanity: the two branches genuinely differ — LONG wraps to
            // several lines in the narrow well, and does NOT wrap at INFINITY.
            // Without this the height assertions below could both be measuring an
            // un-wrapped single line and prove nothing about `shape_width`.
            assert!(
                wrapped_14.height > nowrap_14.height * 2.0,
                "fixture sanity: at 14pt in a {}px well, `soft_wrap(true)` must \
                 wrap LONG to several lines while `soft_wrap(false)` shapes ONE \
                 line — the wrapped ink must be multiples taller; got {} vs {}. \
                 Equal heights mean `shape_width` did not differ between the \
                 branches and this arm measures nothing.",
                NARROW.width,
                wrapped_14.height,
                nowrap_14.height
            );

            // THE WRAP BRANCH (finite shape_width) — a bigger font wraps the SAME
            // text into more, taller lines.
            assert!(
                wrapped_24.height > wrapped_14.height + 1.0,
                "a `.font_size(24.0)` soft_wrap TextArea must wrap the SAME text \
                 into more/taller lines than at the 14pt default — the ink height \
                 must grow; got {} vs {}. Equal heights mean the resolved size \
                 never reached the shaper on the soft_wrap (finite shape_width) \
                 branch.",
                wrapped_24.height,
                wrapped_14.height
            );

            // THE NO-WRAP BRANCH (INFINITY shape_width) — one line, whose advance
            // scales with the resolved size. Width is deliberately NOT asserted:
            // `max_intrinsic_width` is wrap-independent, so it cannot tell the
            // branches apart (see this test's rustdoc).
            let r = nowrap_24.height / nowrap_14.height;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.1,
                "a `.font_size(24.0)` no-wrap TextArea must shape its single line \
                 at a 24/14× taller advance (ratio ≈ {:.3}); got {r} ({} vs {}). \
                 1.0 means the resolved size never reached the shaper on the \
                 INFINITY branch.",
                24.0 / 14.0,
                nowrap_24.height,
                nowrap_14.height
            );
        });
    });
}

// ─── The live (mounted) accessibility path — the cache key ──────────────

/// **The LIVE accessibility path — ONE mounted area, pref changed underneath it,
/// must RE-SHAPE.**
///
/// The other `text_scale` arms build a fresh area per scale, so they prove the
/// resolution but never touch the paragraph cache (a cold cache cannot serve a
/// stale entry). This arm is the real user scenario: a window is already open and
/// mounted when the user drags the macOS "larger text" slider. The SAME
/// `TextArea` — and therefore the same `FieldParagraphCache` — must re-shape,
/// because the resolved font size moved while the area's TEXT did not. The key
/// is `(content, color, version, width_centipx, typography)`; the first four are
/// IDENTICAL across these two frames (same text, same resolved color, version 0,
/// and the same viewport ⇒ the same wrap width), so ONLY the `TypographyKey` can
/// distinguish them. Card 1 left this call site passing the faithful CONSTANT
/// `TypographyKey::plain(DEFAULT_FONT_SIZE)`; this arm is what forces the real
/// key.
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

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xA071).unwrap()));
            let root: Box<dyn Widget> = runtime.scope_run(|| Box::new(plain_area().build()));
            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);

            // Frame 1 at 1.0× — this POPULATES the area's paragraph cache.
            let mut p1 = MockPainter::new();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut p1 as &mut dyn Painter);
            let ink1 = p1
                .paragraph_calls()
                .map(|(_, s)| s)
                .next()
                .expect("frame 1: the area never shaped its text");

            // The user drags the slider. Same area, same text, same width.
            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = 1.5;
            AccessibilityPreferences::set_system_for_test(prefs);

            // Frame 2 — the SAME mounted area must re-shape.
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

            eprintln!("[TA-typography] live pref change: ink {ink1:?} -> {ink2:?}");
            let r = ink2.width / ink1.width;
            assert!(
                (r - 1.5).abs() < EPS,
                "a text_scale 1.0 -> 1.5 write under an ALREADY-MOUNTED area must \
                 re-shape its paragraph 1.5× as wide; got ratio {r} ({} vs {}). \
                 Exactly 1.0 means the per-field paragraph cache reported a HIT \
                 and served the paragraph shaped at the OLD scale — the text, the \
                 color, the version and the wrap width did not move, so only the \
                 TypographyKey can distinguish these two frames.",
                ink2.width,
                ink1.width
            );
        });
    });
}

// ─── The caret rides the resolved line box ──────────────────────────────

/// **The caret bar spans the RESOLVED line box** — a 24pt area's caret must not
/// stay a 14pt stub.
///
/// `TextArea`'s caret height comes from `LaidOutParagraph::line_box_for_byte` on
/// the SHAPED paragraph, so this is a second, independent consumer of the
/// resolved size: it follows automatically once the paragraph shapes at the right
/// size, and this arm pins that it actually does. The observable is the caret's
/// `FillRect` — the only 1px-wide rect the area paints (`CARET_WIDTH = 1.0`).
///
/// **What this arm does and does not pin.** It pins the REACHABLE path — the line
/// box — and flips RED when the shape is re-hardcoded to `DEFAULT_FONT_SIZE`
/// (verified by replay). It does NOT pin the `line_box_for_byte == None` fallback
/// on either the draw or the damage side: that fallback is unreachable against a
/// real font stack, so re-hardcoding it changes nothing observable here. See this
/// file's module doc for why the fallback is nonetheless kept coherent across
/// both sides.
#[test]
fn caret_spans_the_resolved_line_box() {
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
                // (`pseudo::FOCUS`) — the P3.5.7 caret-paint gate. This is the
                // sanctioned test-only seeder for a stand-alone paint (its own
                // rustdoc names exactly this TextField/TextArea use).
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

            let default = caret_h(None, 0xA081);
            let big = caret_h(Some(24.0), 0xA082);

            eprintln!("[TA-typography] caret height: default {default} -> 24pt {big}");
            assert!(
                default > 1.0,
                "fixture sanity: the default caret must have a real height; got \
                 {default}"
            );
            let r = big / default;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.1,
                "a `.font_size(24.0)` TextArea's caret must span the 24pt line box \
                 — ≈24/14× the default's height; got ratio {r} ({big} vs \
                 {default}). 1.0 means the caret still measures the paragraph \
                 shaped at DEFAULT_FONT_SIZE (or fell back to the hardcoded \
                 `DEFAULT_FONT_SIZE * 1.4` bar).",
            );
        });
    });
}

// ─── The NEW typography builders (weight / style / align) ────────────────
//
// The three builders added by the typography-cleanup card. weight/style
// exercise THE `has_typography_override` trap; align is genuinely observable on
// the area (finite content width), unlike the single-line field.

/// **`.font_weight(Bold)` builder on a DEFAULT theme reaches the ink — THE
/// `has_typography_override` trap (area sibling).**
///
/// `.font_weight(Bold)` sets the builder override while `theme.font_weight`
/// stays `Regular`. `has_typography_override` must read the RESOLVED weight; if
/// it read `theme.font_weight`, it would return `false`, take the `plain`
/// else-arm, and DROP the bold. **AP#18 revert-replay:** point
/// `has_typography_override` back at `theme.font_weight` → this arm flips RED.
#[test]
fn font_weight_builder_reaches_the_area_ink() {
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
            let regular = ink_of(0xA091, plain_area);
            let bold = ink_of(0xA092, || plain_area().font_weight(FontWeight::Bold));

            eprintln!("[TA-typography] font_weight builder: regular {regular:?} bold {bold:?}");
            assert!(
                (bold.width - regular.width).abs() > 0.5,
                "`.font_weight(FontWeight::Bold)` on a DEFAULT theme must shape a \
                 BOLD face; got {} vs {}. Equal means `has_typography_override` \
                 tested `theme.font_weight` (Regular) instead of the RESOLVED \
                 weight and DROPPED the builder's bold.",
                bold.width,
                regular.width
            );
        });
    });
}

/// **`.font_style(Italic)` builder reaches the area ink — held at Georgia.**
#[test]
fn font_style_builder_reaches_the_area_ink_on_georgia() {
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
            let upright = ink_of(0xA093, || plain_area().font_family("Georgia"));
            let italic = ink_of(0xA094, || {
                plain_area()
                    .font_family("Georgia")
                    .font_style(FontStyle::Italic)
            });

            eprintln!("[TA-typography] font_style builder: upright {upright:?} italic {italic:?}");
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

/// **`.text_align(Center)` displaces the area's ink — the caret's x in a wide
/// well.**
///
/// A `TextArea` soft-wraps at its finite content width, so Skia's paragraph
/// alignment genuinely centres the (single, non-wrapping) line inside the box:
/// every glyph — and therefore the caret that rides the shaped paragraph's
/// geometry — shifts right by ≈ (content_width − line_width) / 2. `Start` leaves
/// the line flush-left (caret x ≈ PADDING.left). The caret is the only 1px-wide
/// `FillRect` a focused area paints (`CARET_WIDTH = 1.0`); it paints only when
/// the widget holds the arena `FOCUS` bit (the P3.5.7 caret-paint gate).
///
/// This is THE observable text-align witness for the editable widgets — the
/// single-line fields shape at `f32::INFINITY`, where Skia alignment is a no-op.
#[test]
fn text_align_center_shifts_the_area_caret() {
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

            let start = caret_x(None, 0xA095);
            let center = caret_x(Some(TextAlign::Center), 0xA096);

            eprintln!("[TA-typography] text_align caret x: start {start} center {center}");
            assert!(
                center > start + 50.0,
                "`.text_align(Center)` in a {}px-wide well must centre the line, \
                 pushing the caret (which rides the shaped paragraph's geometry) at \
                 least 50px RIGHT of the Start caret; got center x {center} vs start \
                 x {start}. A coincident x means the alignment was dropped on the \
                 way to the shaper (the area shapes at a FINITE content width, so \
                 Center is NOT a no-op here).",
                VIEWPORT.width
            );
        });
    });
}
