//! **RichTextField Card-2 builders — line_height / letter_spacing /
//! word_spacing / text_decoration / auto_focus / select_all_on_focus,
//! plus the `RichTextFieldHandle::select` + `selection_signal`
//! programmatic-selection seam.**
//!
//! The styled mirror of `behav_text_field_more_builders.rs`. Each arm drives a
//! genuine observable (the painter's recorded ink / box / caret rect, the
//! resolved BASE `TextStyle` handed to `layout_styled`, the live `Runtime`
//! focus pointer, or the bound `Caret`'s selection) so no arm can pass
//! vacuously.
//!
//! # The styled adaptation
//!
//! `RichTextField` shapes N runs, each folding its `RichStyle` OVER the widget
//! BASE (`rich_style_over_base_to_skia`). The spacing / decoration builders wire
//! into that BASE — `letter_spacing` / `word_spacing` fold from the base for
//! every run (D9), and the BASE `decoration` is the fallback a run inherits when
//! it sets neither underline nor strikethrough (an explicit per-run underline
//! still WINS). So these arms pin the BASE style the shaper is handed.
//!
//! # AP#18 revert-replay anchors (all confirmed RED then restored GREEN)
//!
//! * `line_height_grows_the_box_and_caret` — make
//!   `resolved_line_height_factor()` return `Self::LINE_HEIGHT_FACTOR` (ignore
//!   the `.line_height(..)` override) → the box + caret freeze at the 1.4 factor.
//! * `letter_spacing_widens_the_ink` — drop
//!   `self.resolved_letter_spacing(theme) != 0.0` from `has_typography_override`
//!   (the spacing takes the `plain` else-arm and is dropped) → the spaced ink
//!   collapses onto the default ink.
//! * `text_decoration_reaches_the_shaped_decoration` /
//!   `text_decoration_reaches_the_shaped_style` — restore `decoration:
//!   openapp_text::TextDecoration::None` in `resolve_text_style`'s styled arm →
//!   the resolved decoration is always `None`.
//! * `auto_focus_focuses_the_field_after_one_frame` — delete the
//!   `if self.auto_focus { arena.register_initial_focus(my_id); }` block in
//!   `register_drop_targets` → `focused()` stays `None`.
//! * `select_all_on_focus_selects_the_content` — delete the
//!   `if self.select_all_on_focus { self.select_all_content(); .. }` block in
//!   the `FocusGained` arm → the caret stays collapsed on focus.
//! * `handle_select_sets_and_selection_signal_observes` — drop the
//!   `caret.set_selection(..)` in `RichTextFieldHandle::select` → the caret
//!   stays collapsed; drop the `self.publish_selection()` → `selection_signal`
//!   stays `None`.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use crate::common;
#[allow(unused_imports)]
use openapp_widgets_testkit::EditorProbeExt as _;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_style::{ComputedStyle, TextDecoration};
use openapp_text::{
    caret::TextModelRegistryImpl, Caret, CaretPos, RichStyle, StyledString, TextModelId,
};
use openapp_widget::{
    EventCtx, InterceptionStack, Renderable, Runtime, TextModelToken, UiEvent, Widget, WidgetArena,
};
use openapp_widgets::Styled;
use openapp_widgets::{column, rich_text_field, RichTextField, RichTextFieldBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Fixed shaping content — its single-line ink width scales with the added
/// letter spacing, so a difference compare is exact.
const CONTENT: &str = "Hello world";

type Builder = RichTextFieldBuilder<StyledString>;

// ─────────────────────────────────────────────────────────────────────────
// frame_of — mount a field as the Runtime root (wrapped in a column so it
// sizes to its own intrinsic height), paint once, read the ink + box.
// (Modeled on `behav_text_field_more_builders.rs::frame_of`.)
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
struct Frame {
    ink: Size,
    box_rect: Rect,
}

fn frame_of(seed: u64, build: impl FnOnce() -> Builder) -> Frame {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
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

fn plain_field() -> Builder {
    rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain()))
}

// ─────────────────────────────────────────────────────────────────────────
// paint_field — build + install the production caret + FOCUS the field, then
// paint into a MockPainter so the caret rect is recorded.
// ─────────────────────────────────────────────────────────────────────────

fn paint_field(build: impl FnOnce() -> Builder) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();

    let mut field = build().build();
    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    let caret = field
        .probe()
        .caret()
        .expect("caret installed post-register");
    caret.set_position(CaretPos(CONTENT.chars().count())); // caret at end-of-text

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 360.0, 60.0);
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let style = style_fixture.computed_style().clone();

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
        openapp_widgets_testkit::prepare_widget_geometry(&mut field, bounds);
        let app_theme = openapp_style::Theme::light();
        let geometry_ctx = {
            let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                openapp_geo::space::Window,
            > = detached_canvas_viewport(bounds);
            let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &style;
            let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app_theme;
            let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
            let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = widget_id;
            let __geometry_ctx_migration_0_scale_factor: f32 = 1.0;
            let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection =
                openapp_geo::LayoutDirection::Ltr;
            openapp_widget::GeometryCtx::new_detached(
                __geometry_ctx_migration_0_theme,
                __geometry_ctx_migration_0_app_theme,
                __geometry_ctx_migration_0_arena,
                __geometry_ctx_migration_0_widget_id,
                __geometry_ctx_migration_0_viewport,
                __geometry_ctx_migration_0_scale_factor,
                __geometry_ctx_migration_0_direction,
            )
        };
        geometry_ctx.prepare_detached(&field, bounds);
        field.paint(&mut paint_ctx, bounds);
    }
    painter.calls
}

/// The narrow (1px-wide) caret `FillRect` rect a focused field paints (the
/// background is a `FillRrect`; a collapsed caret paints no selection, so the
/// only thin `FillRect` is the caret bar).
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

/// Install a synthetic caret on `field` (no full runtime), returning the
/// widget's caret snapshot.
fn install_caret(field: &RichTextField<StyledString>) -> Caret {
    let caret = Caret::new(TextModelId::from_token(TextModelToken::new(1)));
    field.probe().install_caret(caret);
    field.probe().caret().expect("caret installed")
}

// ═════════════════════════════════════════════════════════════════════════
//  1. line_height — the box + caret grow with the overridden factor.
// ═════════════════════════════════════════════════════════════════════════

/// **`.line_height(2.0)` grows the reserved box AND the caret bar vs the 1.4
/// default; a default field stays byte-identical at 1.4.**
///
/// The box is `resolved_font_size * factor + padding`; the caret bar spans
/// `resolved_font_size * factor`. At the default 14pt body: default box `14 *
/// 1.4 + 8 = 27.6`, caret `14 * 1.4 = 19.6`; at `.line_height(2.0)` box `14 *
/// 2.0 + 8 = 36.0`, caret `28.0`.
#[test]
fn line_height_grows_the_box_and_caret() {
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

            // THE BOX (measure path) — via a mounted-root frame.
            let default = frame_of(0xB101, plain_field);
            let tall = frame_of(0xB102, || plain_field().line_height(2.0));

            eprintln!(
                "[RTF-more] line_height box: default {} tall {}",
                default.box_rect.size.height, tall.box_rect.size.height
            );
            // w5-172 (ruling Q1(i)): a closed field is the closed-field ROW
            // around its line box.
            assert!(
                (default.box_rect.size.height - closed_row(body_line())).abs() < 0.01,
                "sanity: the default field's box must stay the closed-field row \
                 at Body ({}); got {}",
                closed_row(body_line()),
                default.box_rect.size.height
            );
            let tall_row = closed_row(tall_line());
            assert!(
                (tall.box_rect.size.height - tall_row).abs() < 0.01,
                "`.line_height(2.0)` must reserve the closed-field row around the \
                 2.0 line ({tall_row}); got {}. A frozen Body row means the line-height \
                 override never reached intrinsic (the box measure path).",
                tall.box_rect.size.height
            );

            // THE CARET (paint path) — via a focused stand-alone paint.
            let default_caret = caret_rect(&paint_field(plain_field));
            let tall_caret = caret_rect(&paint_field(|| plain_field().line_height(2.0)));

            eprintln!(
                "[RTF-more] line_height caret: default {} tall {}",
                default_caret.size.height, tall_caret.size.height
            );
            assert!(
                (default_caret.size.height - body_line()).abs() < 0.01,
                "sanity: the default caret bar must stay the Body line box {}; got {}",
                body_line(),
                default_caret.size.height
            );
            assert!(
                (tall_caret.size.height - tall_line()).abs() < 0.01,
                "`.line_height(2.0)` must draw a 14 * 2.0 = 28.0 tall caret bar; got \
                 {}. A frozen 19.6 means the caret stamp still multiplies by the 1.4 \
                 constant instead of the resolved line-height factor.",
                tall_caret.size.height
            );
        });
    });
}

/// The 14pt Body line box (R15) — a closed field's line by default.
fn body_line() -> f32 {
    openapp_widgets_testkit::line_box(14.0)
}

/// The 14pt line box at the declared `.line_height(2.0)`.
fn tall_line() -> f32 {
    openapp_widgets_testkit::line_box_at(14.0, 2.0)
}

/// Card `w5-172`, ruling Q1(i) — the one closed-field row around `line`.
fn closed_row(line: f32) -> f32 {
    openapp_widgets_testkit::closed_field_row(line)
}

/// **A non-finite / non-positive `.line_height(..)` is rejected to the 1.4
/// default (never poisons the intrinsic height / hangs Taffy).**
#[test]
fn nonfinite_line_height_falls_back_to_default() {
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
            let default_h = closed_row(body_line());
            for (seed, bad) in [
                (0xB110u64, f32::NAN),
                (0xB111, f32::INFINITY),
                (0xB112, 0.0),
                (0xB113, -2.0),
            ] {
                let f = frame_of(seed, || plain_field().line_height(bad));
                let h = f.box_rect.size.height;
                assert!(
                    h.is_finite(),
                    "`.line_height({bad})` must not produce a non-finite box height; got {h}"
                );
                assert!(
                    (h - default_h).abs() < 0.01,
                    "a poisoned `.line_height({bad})` must fall back to the 1.4 \
                     default box ({default_h}); got {h}"
                );
            }
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  2. letter_spacing / word_spacing — widen the ink + reach the shaped BASE.
// ═════════════════════════════════════════════════════════════════════════

/// **`.letter_spacing(5.0)` widens the shaped ink; `has_typography_override`
/// routes the spacing to the styled shaping arm (not the identity `plain`
/// arm).**
#[test]
fn letter_spacing_widens_the_ink() {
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
            let default = frame_of(0xB201, plain_field);
            let spaced = frame_of(0xB202, || plain_field().letter_spacing(5.0));

            eprintln!(
                "[RTF-more] letter_spacing ink: default {} spaced {}",
                default.ink.width, spaced.ink.width
            );
            // 11 glyphs at +5px inter-glyph ⇒ tens of px wider — far above noise.
            assert!(
                spaced.ink.width > default.ink.width + 30.0,
                "`.letter_spacing(5.0)` must WIDEN the shaped ink (11 glyphs at +5px \
                 each); got {} vs {}. Equal means the spacing took the `plain` \
                 else-arm and was dropped — `has_typography_override` must test the \
                 resolved letter_spacing.",
                spaced.ink.width,
                default.ink.width
            );
        });
    });
}

/// **`.letter_spacing` / `.word_spacing` reach the resolved BASE `TextStyle`
/// handed to `layout_styled` (the SSOT the paint path shapes with).**
#[test]
fn spacing_reaches_the_shaped_style() {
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
            let theme = ComputedStyle::root_default();

            let default = plain_field().build().resolve_text_style_for_test(&theme);
            assert_eq!(
                default.letter_spacing, 0.0,
                "default identity letter_spacing"
            );
            assert_eq!(default.word_spacing, 0.0, "default identity word_spacing");

            let spaced = plain_field()
                .letter_spacing(2.5)
                .word_spacing(4.0)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                spaced.letter_spacing, 2.5,
                "the `.letter_spacing(2.5)` override must reach TextStyle.letter_spacing"
            );
            assert_eq!(
                spaced.word_spacing, 4.0,
                "the `.word_spacing(4.0)` override must reach TextStyle.word_spacing"
            );

            // A negative letter_spacing (tighter tracking) is legitimate — kept.
            let tight = plain_field()
                .letter_spacing(-1.0)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                tight.letter_spacing, -1.0,
                "a negative letter_spacing is kept"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  3. text_decoration — reaches the shaped BASE decoration.
// ═════════════════════════════════════════════════════════════════════════

/// **`.text_decoration(openapp_style::TextDecoration::Underline)` sets the BASE `TextStyle.decoration == Underline`;
/// `.text_decoration(openapp_style::TextDecoration::None)` and the default leave it `None`.**
#[test]
fn text_decoration_reaches_the_shaped_decoration() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let theme = ComputedStyle::root_default();

            let default = plain_field().build().resolve_text_style_for_test(&theme);
            assert_eq!(
                default.decoration,
                openapp_text::TextDecoration::None,
                "a default field has no decoration"
            );

            let underlined = plain_field()
                .text_decoration(openapp_style::TextDecoration::Underline)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                underlined.decoration,
                openapp_text::TextDecoration::Underline,
                "`.text_decoration(openapp_style::TextDecoration::Underline)` must reach the BASE TextStyle.decoration as \
                 Underline. `None` means the resolved decoration took the `plain` \
                 else-arm or the styled arm still hardcodes TextDecoration::None."
            );

            let off = plain_field()
                .text_decoration(openapp_style::TextDecoration::None)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                off.decoration,
                openapp_text::TextDecoration::None,
                "`.text_decoration(openapp_style::TextDecoration::None)` explicitly resolves to None"
            );
        });
    });
}

/// **`.text_decoration(Strikethrough)` maps onto the engine's Strikethrough.**
#[test]
fn text_decoration_reaches_the_shaped_style() {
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
            let theme = ComputedStyle::root_default();
            let strike = plain_field()
                .text_decoration(TextDecoration::Strikethrough)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                strike.decoration,
                openapp_text::TextDecoration::Strikethrough,
                "`.text_decoration(Strikethrough)` must map onto the engine's \
                 Strikethrough (the style→text decoration bridge)"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  4. auto_focus — focus the field on first layout.
// ═════════════════════════════════════════════════════════════════════════

fn focused_id(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

/// **`.auto_focus(true)` focuses the field after ONE layout frame; a plain
/// field is NOT auto-focused.**
#[test]
fn auto_focus_focuses_the_field_after_one_frame() {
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

            // Auto-focus field as root: it self-registers an initial-focus
            // request in register_drop_targets; the runtime honors it at the
            // tail of the first layout pass.
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB401).unwrap()));
            let field: Box<dyn openapp_widget::Widget> =
                rt.scope_run(|| Box::new(plain_field().auto_focus(true).build()));
            rt.set_theme(ComputedStyle::root_default());
            let (field_id, _h) = rt.insert_dyn_scoped(field);
            rt.set_root(field_id);

            assert_eq!(
                focused_id(&rt),
                None,
                "pre-layout: nothing is focused yet (the request is un-drained)"
            );
            rt.layout(VIEWPORT);
            assert_eq!(
                focused_id(&rt),
                Some(field_id),
                "`.auto_focus(true)` must focus the field after one layout frame. \
                 None means the field never registered its initial-focus request \
                 (the register_drop_targets auto_focus arm)."
            );
            drop(rt);

            // Control: a plain field is not auto-focused.
            let mut rt2 = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB402).unwrap()));
            let plain: Box<dyn openapp_widget::Widget> =
                rt2.scope_run(|| Box::new(plain_field().build()));
            rt2.set_theme(ComputedStyle::root_default());
            let (plain_id, _h2) = rt2.insert_dyn_scoped(plain);
            rt2.set_root(plain_id);
            rt2.layout(VIEWPORT);
            assert_eq!(
                focused_id(&rt2),
                None,
                "a field WITHOUT .auto_focus must not grab focus on layout"
            );
            drop(rt2);
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  5. select_all_on_focus — select the whole content on FocusGained.
// ═════════════════════════════════════════════════════════════════════════

/// Drive `UiEvent::FocusGained` through the widget's `handle` arm (legacy
/// 4-param EventCtx — damage calls are silent no-ops).
fn drive_focus_gained(field: &RichTextField<StyledString>, scope: &SignalScope) {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        let _ = field.handle(&mut ctx, &UiEvent::FocusGained);
    });
}

/// **`.select_all_on_focus(true)` selects the whole content on FocusGained;
/// without the flag, focus leaves the caret collapsed.**
#[test]
fn select_all_on_focus_selects_the_content() {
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

            // "Hello world" — 11 USVs. select-all ⇒ 0..11.
            let field = rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain()))
                .select_all_on_focus(true)
                .build();
            let caret = install_caret(&field);
            assert!(caret.selection().is_none(), "collapsed before focus");

            drive_focus_gained(&field, &scope);
            assert_eq!(
                caret.selection(),
                Some(0..CONTENT.chars().count()),
                "`.select_all_on_focus(true)` must select 0..content on FocusGained; \
                 None means the FocusGained select-all arm never fired."
            );

            // Control: no flag ⇒ focus leaves the caret collapsed.
            let plain =
                rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain())).build();
            let plain_caret = install_caret(&plain);
            drive_focus_gained(&plain, &scope);
            assert!(
                plain_caret.selection().is_none(),
                "a field WITHOUT select_all_on_focus must not select on focus"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  6. RichTextFieldHandle::select + selection_signal.
// ═════════════════════════════════════════════════════════════════════════

/// **`handle.select(1..4)` sets the bound caret's selection AND the
/// `selection_signal` observes it; a collapsed caret reports `None`.**
#[test]
fn handle_select_sets_and_selection_signal_observes() {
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

            let builder = rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain()));
            let handle = builder.handle();
            let selection_sig = handle.selection_signal();
            let field = builder.build();

            // Pre-caret: no selection.
            SignalRuntime::flush();
            assert!(
                selection_sig.peek().is_none(),
                "pre-insertion: selection_signal is None"
            );

            // Install the shared caret (widget + handle share the Rc).
            let _caret = install_caret(&field);

            handle.select(1..4);
            SignalRuntime::flush();

            // The bound caret carries the selection…
            assert_eq!(
                field.probe().caret().and_then(|c| c.selection()),
                Some(1..4),
                "handle.select(1..4) must set the bound caret's selection to 1..4"
            );
            // …and the selection_signal observes it.
            assert_eq!(
                selection_sig.peek(),
                Some(1..4),
                "selection_signal must observe handle.select(1..4); None means \
                 select() did not publish the selection."
            );

            // A reversed range selects BACKWARD: `set_selection(5..2)` stores
            // anchor 5 + caret position 2. `Caret::selection()` reports the
            // NORMALIZED range (2..5), while the caret sits at range.end (2).
            #[allow(clippy::reversed_empty_ranges)]
            handle.select(5..2);
            SignalRuntime::flush();
            assert_eq!(
                field.probe().caret().and_then(|c| c.selection()),
                Some(2..5),
                "the selection RANGE is normalized to start <= end (2..5)"
            );
            assert_eq!(
                field.probe().caret().map(|c| c.position_value()),
                Some(CaretPos(2)),
                "a reversed select(5..2) places the caret at range.end (2) — the \
                 direction is honored via anchor/position, not the normalized range"
            );
        });
    });
}

// Explicit detached test canvas: its supplied allocation also declares the
// canvas origin and dimensions. This is not a mounted/native-window fallback.
fn detached_canvas_viewport(
    canvas: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_geo::Rect {
    openapp_geo::Rect::new(
        canvas.origin.x,
        canvas.origin.y,
        canvas.size.width,
        canvas.size.height,
    )
}
