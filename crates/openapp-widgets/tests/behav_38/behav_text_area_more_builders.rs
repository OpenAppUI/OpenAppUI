//! **TextArea Card-2 builders — line_height / letter_spacing / word_spacing /
//! underline·text_decoration / auto_focus / select_all_on_focus, plus the
//! `TextAreaHandle::select` + `selection_signal` programmatic-selection seam.**
//!
//! The multi-line mirror of `behav_text_field_more_builders.rs`. Each arm drives
//! a genuine observable (the painter's recorded multi-line paragraph height /
//! single-line ink width, the resolved `TextStyle` handed to the shaper, the live
//! `Runtime` focus pointer, or the bound `Caret`'s selection) so no arm can pass
//! vacuously.
//!
//! # Why the line-height arm reads the INK, not a "box"
//!
//! Unlike the single-line `TextField` (whose `.line_height` grows a reserved
//! intrinsic box + a 1.4em caret bar), a `TextArea` has NO reserved box —
//! `Renderable::layout` returns `c.max` (`TaffyStyleContribution::IntrinsicFill`).
//! So the observable line-height effect is the INTER-LINE spacing across a
//! multi-line paragraph: `.line_height(2.0)` makes a hard-broken paragraph
//! materially taller (the Skia `set_height` multiplier, threaded through
//! `ParagraphOptions`). Single-line text would not respond, so the arm uses a
//! `\n`-broken model.
//!
//! # AP#18 revert-replay anchors (all confirmed RED then restored GREEN)
//!
//! * `line_height_makes_the_multiline_paragraph_taller` — restore
//!   `.layout(&text, &text_style, shape_width)` (drop the
//!   `layout_with_paragraph_options(.., self.paragraph_options())`) in
//!   `TextArea::paint`'s shape closure → the multi-line paragraph height freezes
//!   at the 1.4 factor and the assertion flips RED.
//! * `letter_spacing_widens_the_ink` — drop
//!   `self.resolved_letter_spacing(theme) != 0.0` from `has_typography_override`
//!   (the spacing takes the `plain` else-arm and is dropped) → the spaced ink
//!   collapses onto the default ink.
//! * `text_decoration_reaches_the_shaped_decoration` /
//!   `text_decoration_reaches_the_shaped_style` — restore `decoration:
//!   openapp_text::TextDecoration::None` in `resolve_text_style`'s styled arm →
//!   the resolved decoration is always `None`.
//! * `auto_focus_focuses_the_area_after_one_frame` — delete the
//!   `if self.auto_focus { arena.register_initial_focus(my_id); }` block in
//!   `register_drop_targets` → `focused()` stays `None`.
//! * `select_all_on_focus_selects_the_content` — delete the
//!   `if self.select_all_on_focus { self.select_all_content(); .. }` block in
//!   the `FocusGained` arm → the caret stays collapsed on focus.
//! * `handle_select_sets_and_selection_signal_observes` — drop the
//!   `caret.set_selection(..)` in `TextAreaHandle::select` → the caret stays
//!   collapsed; drop the `self.publish_selection()` → `selection_signal` stays
//!   `None`.

#![forbid(unsafe_code)]

use crate::common;
#[allow(unused_imports)]
use openapp_widgets_testkit::EditorProbeExt as _;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_style::{ComputedStyle, TextDecoration};
use openapp_text::{Caret, CaretPos, EditHistory, TextModelId};
use openapp_widget::{EventCtx, InterceptionStack, Runtime, TextModelToken, UiEvent, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{text_area, TextArea, TextAreaBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

/// Wide enough that a `soft_wrap` area never wraps the single-line arms even at
/// the added letter spacing, so those arms measure a genuine single-line advance.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// Single-line shaping content — its ink width scales with the added letter
/// spacing, so a difference compare is exact.
const SINGLE: &str = "Hello world";

/// Hard-broken multi-line content (4 lines via `\n`) — its paragraph HEIGHT
/// scales with the inter-line line-height multiplier, which a single line would
/// not exercise.
const MULTI: &str = "line one\nline two\nline three\nline four";

type Builder = TextAreaBuilder<EditHistory<openapp_text::GapBuffer>>;

// ─────────────────────────────────────────────────────────────────────────
// paragraph_size_of — mount an area as the Runtime root, run a genuine layout
// + paint pass, and return the recorded DrawParagraph intrinsic size (THE INK).
// (Modeled on `behav_text_area_typography.rs::ink_of`.)
// ─────────────────────────────────────────────────────────────────────────

fn paragraph_size_of(seed: u64, build: impl FnOnce() -> Builder) -> Size {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root: Box<dyn Widget> = runtime.scope_run(|| Box::new(build().build()));
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    let size = painter
        .paragraph_calls()
        .map(|(_, size)| size)
        .next()
        .expect("no DrawParagraph recorded — the area never shaped its text");

    drop(runtime);
    size
}

fn plain_multi() -> Builder {
    text_area(EditHistory::new(openapp_text::GapBuffer::from(MULTI)))
}

fn plain_single() -> Builder {
    text_area(EditHistory::new(openapp_text::GapBuffer::from(SINGLE)))
}

// ═════════════════════════════════════════════════════════════════════════
//  1. line_height — the multi-line paragraph grows with the overridden factor.
// ═════════════════════════════════════════════════════════════════════════

/// **`.line_height(2.0)` makes a hard-broken multi-line paragraph materially
/// taller vs the 1.4 default; a single-line paragraph would not respond (the
/// harness sanity clause pins that MULTI genuinely spans >= 2 lines).**
#[test]
fn line_height_makes_the_multiline_paragraph_taller() {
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

            let normal = paragraph_size_of(0xA101, plain_multi);
            let tall = paragraph_size_of(0xA102, || plain_multi().line_height(2.0));
            let single = paragraph_size_of(0xA103, plain_single);

            eprintln!(
                "[TA-more] line_height paragraph height: single {} normal {} tall {}",
                single.height, normal.height, tall.height
            );

            // Harness sanity: MULTI genuinely hard-breaks to >= 2 lines, so a
            // line-height change is observable at all (a single line would not
            // respond to an inter-line multiplier).
            assert!(
                normal.height > single.height * 1.5,
                "harness sanity: MULTI must span >= 2 lines so a line-height \
                 change is observable; got normal.height={}, single.height={}",
                normal.height,
                single.height
            );

            // THE WITNESS: a 2.0 multiplier makes the multi-line paragraph
            // materially taller. The default area DECLARES 1.4 (card `w5-172`,
            // ruling Q2(b)), so 2.0 is ~2.0/1.4 ≈ 1.43x of it on >=2 lines; a
            // 1.3x floor is below that, yet far above noise.
            assert!(
                tall.height > normal.height * 1.3,
                "`.line_height(2.0)` must make the multi-line paragraph materially \
                 taller (> {}); got tall.height={} vs normal.height={}. A frozen \
                 height means the line-height multiplier never reached \
                 ParagraphOptions (the paint shape closure still calls \
                 `.layout(..)` instead of `layout_with_paragraph_options(..)`).",
                normal.height * 1.4,
                tall.height,
                normal.height
            );
        });
    });
}

/// **A non-finite / non-positive `.line_height(..)` is rejected to the 1.4
/// default (never poisons the shaped extent / hangs Taffy) — the paragraph
/// height stays finite and equal to the default multi-line height.**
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
            let default_h = paragraph_size_of(0xA110, plain_multi).height;
            for (seed, bad) in [
                (0xA111u64, f32::NAN),
                (0xA112, f32::INFINITY),
                (0xA113, 0.0),
                (0xA114, -2.0),
            ] {
                let h = paragraph_size_of(seed, || plain_multi().line_height(bad)).height;
                assert!(
                    h.is_finite(),
                    "`.line_height({bad})` must not produce a non-finite paragraph \
                     height; got {h}"
                );
                assert!(
                    (h - default_h).abs() < 0.01,
                    "a poisoned `.line_height({bad})` must fall back to the 1.4 \
                     default paragraph height ({default_h}); got {h}"
                );
            }
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  2. letter_spacing / word_spacing — widen the ink + reach the shaped style.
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
            let default = paragraph_size_of(0xA201, plain_single);
            let spaced = paragraph_size_of(0xA202, || plain_single().letter_spacing(5.0));

            eprintln!(
                "[TA-more] letter_spacing ink: default {} spaced {}",
                default.width, spaced.width
            );
            // 11 glyphs at +5px inter-glyph ⇒ tens of px wider — far above noise.
            assert!(
                spaced.width > default.width + 30.0,
                "`.letter_spacing(5.0)` must WIDEN the shaped ink (11 glyphs at +5px \
                 each); got {} vs {}. Equal means the spacing took the `plain` \
                 else-arm and was dropped — `has_typography_override` must test the \
                 resolved letter_spacing.",
                spaced.width,
                default.width
            );
        });
    });
}

/// **`.letter_spacing` / `.word_spacing` reach the resolved `TextStyle` handed
/// to the shaper (the SSOT the paint path shapes with).**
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

            let default = plain_single().build().resolve_text_style_for_test(&theme);
            assert_eq!(
                default.letter_spacing, 0.0,
                "default identity letter_spacing"
            );
            assert_eq!(default.word_spacing, 0.0, "default identity word_spacing");

            let spaced = plain_single()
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
            let tight = plain_single()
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
//  3. text_decoration — reaches the shaped decoration.
// ═════════════════════════════════════════════════════════════════════════

/// **`.text_decoration(openapp_style::TextDecoration::Underline)` sets `TextStyle.decoration == Underline`;
/// `.text_decoration(openapp_style::TextDecoration::None)` and the default leave it `None`.**
#[test]
fn text_decoration_reaches_the_shaped_decoration() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let theme = ComputedStyle::root_default();

            let default = plain_single().build().resolve_text_style_for_test(&theme);
            assert_eq!(
                default.decoration,
                openapp_text::TextDecoration::None,
                "a default area has no decoration"
            );

            let underlined = plain_single()
                .text_decoration(openapp_style::TextDecoration::Underline)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                underlined.decoration,
                openapp_text::TextDecoration::Underline,
                "`.text_decoration(openapp_style::TextDecoration::Underline)` must reach TextStyle.decoration as Underline. \
                 `None` means the resolved decoration took the `plain` else-arm or \
                 the styled arm still hardcodes TextDecoration::None."
            );

            let off = plain_single()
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
            let strike = plain_single()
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
//  4. auto_focus — focus the area on first layout.
// ═════════════════════════════════════════════════════════════════════════

fn focused_id(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

/// **`.auto_focus(true)` focuses the area after ONE layout frame; a plain area
/// is NOT auto-focused.**
#[test]
fn auto_focus_focuses_the_area_after_one_frame() {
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

            // Auto-focus area as root: it self-registers an initial-focus request
            // in register_drop_targets; the runtime honors it at the tail of the
            // first layout pass.
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xA401).unwrap()));
            let area: Box<dyn Widget> =
                rt.scope_run(|| Box::new(plain_single().auto_focus(true).build()));
            rt.set_theme(ComputedStyle::root_default());
            let (area_id, _h) = rt.insert_dyn_scoped(area);
            rt.set_root(area_id);

            assert_eq!(
                focused_id(&rt),
                None,
                "pre-layout: nothing is focused yet (the request is un-drained)"
            );
            rt.layout(VIEWPORT);
            assert_eq!(
                focused_id(&rt),
                Some(area_id),
                "`.auto_focus(true)` must focus the area after one layout frame. \
                 None means the area never registered its initial-focus request \
                 (the register_drop_targets auto_focus arm)."
            );
            drop(rt);

            // Control: a plain area is not auto-focused.
            let mut rt2 = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xA402).unwrap()));
            let plain: Box<dyn Widget> = rt2.scope_run(|| Box::new(plain_single().build()));
            rt2.set_theme(ComputedStyle::root_default());
            let (plain_id, _h2) = rt2.insert_dyn_scoped(plain);
            rt2.set_root(plain_id);
            rt2.layout(VIEWPORT);
            assert_eq!(
                focused_id(&rt2),
                None,
                "an area WITHOUT .auto_focus must not grab focus on layout"
            );
            drop(rt2);
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  5. select_all_on_focus — select the whole content on FocusGained.
// ═════════════════════════════════════════════════════════════════════════

/// Install a synthetic caret on `area` (no full runtime), returning the
/// widget's caret snapshot.
fn install_caret(area: &TextArea<EditHistory<openapp_text::GapBuffer>>) -> Caret {
    let caret = Caret::new(TextModelId::from_token(TextModelToken::new(1)));
    area.probe().install_caret(caret);
    area.probe().caret().expect("caret installed")
}

/// Drive `UiEvent::FocusGained` through the widget's `handle` arm (legacy
/// EventCtx — damage calls are silent no-ops).
fn drive_focus_gained(area: &TextArea<EditHistory<openapp_text::GapBuffer>>, scope: &SignalScope) {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        let _ = area.handle(&mut ctx, &UiEvent::FocusGained);
    });
}

/// **`.select_all_on_focus(true)` selects the whole content (spanning newlines)
/// on FocusGained; without the flag, focus leaves the caret collapsed.**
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

            // "ab\ncd" — 5 USVs including the newline. select-all ⇒ 0..5, which
            // proves the selection spans the newline (multi-line document).
            let content = "ab\ncd";
            let area = text_area(EditHistory::new(openapp_text::GapBuffer::from(content)))
                .select_all_on_focus(true)
                .build();
            let caret = install_caret(&area);
            assert!(caret.selection().is_none(), "collapsed before focus");

            drive_focus_gained(&area, &scope);
            assert_eq!(
                caret.selection(),
                Some(0..content.chars().count()),
                "`.select_all_on_focus(true)` must select 0..content on FocusGained \
                 (spanning the newline); None means the FocusGained select-all arm \
                 never fired."
            );

            // Control: no flag ⇒ focus leaves the caret collapsed.
            let plain = text_area(EditHistory::new(openapp_text::GapBuffer::from(content))).build();
            let plain_caret = install_caret(&plain);
            drive_focus_gained(&plain, &scope);
            assert!(
                plain_caret.selection().is_none(),
                "an area WITHOUT select_all_on_focus must not select on focus"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
//  6. TextAreaHandle::select + selection_signal.
// ═════════════════════════════════════════════════════════════════════════

/// **`handle.select(1..4)` sets the bound caret's selection (spanning a newline)
/// AND the `selection_signal` observes it; a collapsed caret reports `None`.**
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

            // "ab\ncd" — select(1..4) covers "b\nc", crossing the newline.
            let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from("ab\ncd")));
            let handle = builder.handle();
            let selection_sig = handle.selection_signal();
            let area = builder.build();

            // Pre-caret: no selection.
            SignalRuntime::flush();
            assert!(
                selection_sig.peek().is_none(),
                "pre-insertion: selection_signal is None"
            );

            // Install the shared caret (widget + handle share the Rc).
            let _caret = install_caret(&area);

            handle.select(1..4);
            SignalRuntime::flush();

            // The bound caret carries the selection…
            assert_eq!(
                area.probe().caret().and_then(|c| c.selection()),
                Some(1..4),
                "handle.select(1..4) must set the bound caret's selection to 1..4 \
                 (spanning the newline)"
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
                area.probe().caret().and_then(|c| c.selection()),
                Some(2..5),
                "the selection RANGE is normalized to start <= end (2..5)"
            );
            assert_eq!(
                area.probe().caret().map(|c| c.position_value()),
                Some(CaretPos(2)),
                "a reversed select(5..2) places the caret at range.end (2) — the \
                 direction is honored via anchor/position, not the normalized range"
            );
        });
    });
}
