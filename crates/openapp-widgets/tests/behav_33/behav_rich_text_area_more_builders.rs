//! **RichTextArea Card-2 (mirror) builders — line_height / letter_spacing /
//! word_spacing / text_decoration / auto_focus / select_all_on_focus,
//! plus the `RichTextAreaHandle::select` + `selection_signal`
//! programmatic-selection seam.**
//!
//! Mirrors `behav_text_field_more_builders.rs` (the TextField reference)
//! adapted to the multi-line STYLED area: the spacing / decoration overrides
//! ride the BASE `TextStyle` the styled runs compose over (so they reach the
//! multi-line body ink), while `line_height` drives the reserved MIN_LINES box
//! + the caret-bar FALLBACK height + the placeholder shape (the multi-line
//! styled body's inter-line metric is a documented v0.1 limitation — the styled
//! shaper does not yet consume the ParagraphOptions multiplier).
//!
//! Each arm drives a genuine observable (the painter's recorded body ink / box,
//! the widget's stamped caret-fallback height, the resolved BASE `TextStyle`
//! handed to `layout_styled`, the live `Runtime` focus pointer, or the bound
//! `Caret`'s selection) so no arm can pass vacuously.
//!
//! # AP#18 revert-replay anchors (all confirmed RED then restored GREEN)
//!
//! * `line_height_grows_the_box_and_caret` — restore `Self::LINE_HEIGHT_FACTOR`
//!   in `intrinsic` (drop the `line_height_factor` param use) AND restore
//!   `Self::LINE_HEIGHT_FACTOR` at the paint caret-height stamp → the box +
//!   caret fallback freeze at the 1.4 factor.
//! * `letter_spacing_widens_the_ink` — drop
//!   `self.resolved_letter_spacing(theme) != 0.0` from `has_typography_override`
//!   (the base spacing takes the `plain` else-arm and is dropped) → the spaced
//!   body ink collapses onto the default ink.
//! * `text_decoration_reaches_the_shaped_decoration` /
//!   `text_decoration_reaches_the_shaped_style` — restore `decoration:
//!   openapp_text::TextDecoration::None` in `resolve_text_style`'s styled arm →
//!   the resolved base decoration is always `None`.
//! * `auto_focus_focuses_the_area_after_one_frame` — delete the
//!   `if self.auto_focus { arena.register_initial_focus(my_id); }` block in
//!   `register_drop_targets` → `focused()` stays `None`.
//! * `select_all_on_focus_selects_the_content` — delete the
//!   `if self.select_all_on_focus { self.select_all_content(); .. }` block in
//!   the `FocusGained` arm → the caret stays collapsed on focus.
//! * `handle_select_sets_and_selection_signal_observes` — drop the
//!   `caret.set_selection(..)` in `RichTextAreaHandle::select` → the caret stays
//!   collapsed; drop the `self.publish_selection()` → `selection_signal` stays
//!   `None`.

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
    EventCtx, InterceptionStack, Runtime, TextModelToken, UiEvent, Widget, WidgetArena,
};
use openapp_widgets::Styled;
use openapp_widgets::{column, rich_text_area, RichTextArea, RichTextAreaBuilder}; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Fixed shaping content — its single-line body-ink width scales with the added
/// letter spacing, so a difference compare is exact.
const CONTENT: &str = "Hello world";

/// The `RichTextArea` box constants mirrored for ground-truth box math.
const PAD_V: f32 = 8.0; // PADDING.top + PADDING.bottom
const MIN_LINES: f32 = 3.0; // Self::MIN_LINES

type Builder = RichTextAreaBuilder<StyledString>;

fn styled(content: &str) -> StyledString {
    StyledString::with_text(content, RichStyle::plain())
}

fn plain_area() -> Builder {
    rich_text_area(styled(CONTENT))
}

// ─────────────────────────────────────────────────────────────────────────
// frame_of — mount an area as the Runtime root (wrapped in a column so it
// sizes to its own intrinsic height), paint once, read the body ink + box.
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
struct Frame {
    ink: Size,
    box_rect: Rect,
}

fn frame_of(seed: u64, build: impl FnOnce() -> Builder) -> Frame {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // NESTED bare column (hug mount): the box these arms pin is the area's
    // INTRINSIC (`RichTextArea::intrinsic` — MIN_LINES × line box + padding),
    // which post hug-preferred-compose surfaces exactly on the hug path. The
    // pre-compose mount (`column().child(area)` at the ROOT) now correctly
    // FILLS the viewport-pinned root column (the IntrinsicFill parent-fill
    // contract the widget's own rustdoc promises, matching TextArea), which
    // would leave `.line_height(..)` invisible to the box — the nested hug
    // keeps the pins' full discriminating power at the ORIGINAL values.
    let root: Box<dyn openapp_widget::Widget> =
        runtime.scope_run(|| Box::new(column().child(column().child(build().build()))));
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
        .expect("no DrawParagraph recorded — the area never shaped its body text");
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
        .expect("no solid FillRrect recorded — the area never painted its background");

    drop(runtime);
    Frame { ink, box_rect }
}

// ─────────────────────────────────────────────────────────────────────────
// painted_caret_height — build + register the production caret + FOCUS-paint
// the area into a MockPainter, then read the stamped caret FALLBACK height
// (the height the CaretView::local_rect resolver uses when the shaped line box
// is unavailable). The area's live caret rect tracks the shaped line box, not
// this fallback, so the fallback cell is the honest line_height observable.
// ─────────────────────────────────────────────────────────────────────────

fn painted_caret_height(build: impl FnOnce() -> Builder) -> f32 {
    openapp_text::install_default_text_model_registry_factory();

    let area = build().build();
    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 360.0, 120.0);
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    let geometry_owner;
    {
        let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        geometry_owner = prepared_body_fixture::paint(&area, &mut paint_ctx, bounds, bounds.size);
    }
    let _geometry_owner = geometry_owner;
    area.probe().caret_height()
}

// ═════════════════════════════════════════════════════════════════════════
//  1. line_height — the box + caret fallback grow with the overridden factor.
// ═════════════════════════════════════════════════════════════════════════

/// **`.line_height(2.0)` grows the reserved MIN_LINES box AND the caret-bar
/// FALLBACK height vs the 1.4 default; a default area stays byte-identical at
/// 1.4.**
///
/// The box is `resolved_font_size * factor * MIN_LINES + padding`; the caret
/// fallback spans `resolved_font_size * factor`. At the default 14pt body:
/// default box `14 * 1.4 * 3 + 8 = 66.8`, caret `14 * 1.4 = 19.6`; at
/// `.line_height(2.0)` box `14 * 2.0 * 3 + 8 = 92.0`, caret `28.0`.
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
            let default = frame_of(0xC101, plain_area);
            let tall = frame_of(0xC102, || plain_area().line_height(2.0));

            eprintln!(
                "[RTA-more] line_height box: default {} tall {}",
                default.box_rect.size.height, tall.box_rect.size.height
            );
            // w5-172: the default area DECLARES 1.4 through the one cascade
            // door (ruling Q2(b)) and a row is that line box as the engine
            // shapes it.
            let default_row = default_row();
            assert!(
                (default.box_rect.size.height - (default_row * MIN_LINES + PAD_V)).abs() < 0.01,
                "sanity: the default area's box must stay 3 declared-1.4 rows + 8 \
                 = {}; got {}",
                default_row * MIN_LINES + PAD_V,
                default.box_rect.size.height
            );
            assert!(
                (tall.box_rect.size.height - (14.0 * 2.0 * MIN_LINES + PAD_V)).abs() < 0.01,
                "`.line_height(2.0)` must reserve a 14 * 2.0 * 3 + 8 = 92.0 tall \
                 box; got {}. A frozen 66.8 means the line-height override never \
                 reached RichTextArea::intrinsic (the box measure path).",
                tall.box_rect.size.height
            );

            // THE CARET FALLBACK (paint path) — via a focused stand-alone paint.
            let default_caret = painted_caret_height(plain_area);
            let tall_caret = painted_caret_height(|| plain_area().line_height(2.0));

            eprintln!(
                "[RTA-more] line_height caret-fallback: default {} tall {}",
                default_caret, tall_caret
            );
            assert!(
                (default_caret - default_row).abs() < 0.01,
                "sanity: the default caret fallback must stay the declared 1.4 \
                 line box {default_row}; got {}",
                default_caret
            );
            assert!(
                (tall_caret - 14.0 * 2.0).abs() < 0.01,
                "`.line_height(2.0)` must stamp a 14 * 2.0 = 28.0 caret fallback; \
                 got {}. A frozen 19.6 means the caret stamp still multiplies by \
                 the 1.4 constant instead of the resolved line-height factor.",
                tall_caret
            );
        });
    });
}

/// The default area's row (card `w5-172`): the prose editor's declared line
/// height (the one cascade door) at the 14pt body, shaped as the engine
/// shapes it — 1.4 em, pixel-snapped.
fn default_row() -> f32 {
    openapp_widgets_testkit::line_box_at(
        14.0,
        openapp_widgets_testkit::editor_line_height(
            openapp_style::defaults::LineBoxRole::ProseEditor,
        ),
    )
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
            let default_h = default_row() * MIN_LINES + PAD_V;
            for (seed, bad) in [
                (0xC110u64, f32::NAN),
                (0xC111, f32::INFINITY),
                (0xC112, 0.0),
                (0xC113, -2.0),
            ] {
                let f = frame_of(seed, || plain_area().line_height(bad));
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
//  2. letter_spacing / word_spacing — widen the body ink + reach the base.
// ═════════════════════════════════════════════════════════════════════════

/// **`.letter_spacing(5.0)` widens the shaped multi-line body ink;
/// `has_typography_override` routes the base spacing to the styled shaping arm
/// (not the identity `plain` arm), and `resolved_over_base_to_skia` folds the
/// base spacing onto every run.**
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
            let default = frame_of(0xC201, plain_area);
            let spaced = frame_of(0xC202, || plain_area().letter_spacing(5.0));

            eprintln!(
                "[RTA-more] letter_spacing body ink: default {} spaced {}",
                default.ink.width, spaced.ink.width
            );
            // 11 glyphs at +5px inter-glyph ⇒ tens of px wider — far above noise.
            assert!(
                spaced.ink.width > default.ink.width + 30.0,
                "`.letter_spacing(5.0)` must WIDEN the shaped body ink (11 glyphs \
                 at +5px each); got {} vs {}. Equal means the base spacing took \
                 the `plain` else-arm and was dropped — `has_typography_override` \
                 must test the resolved letter_spacing.",
                spaced.ink.width,
                default.ink.width
            );
        });
    });
}

/// **`.letter_spacing` / `.word_spacing` reach the resolved BASE `TextStyle`
/// handed to `layout_styled` (the SSOT the body shapes with).**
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

            let default = plain_area().build().resolve_text_style_for_test(&theme);
            assert_eq!(
                default.letter_spacing, 0.0,
                "default identity letter_spacing"
            );
            assert_eq!(default.word_spacing, 0.0, "default identity word_spacing");

            let spaced = plain_area()
                .letter_spacing(2.5)
                .word_spacing(4.0)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                spaced.letter_spacing, 2.5,
                "the `.letter_spacing(2.5)` override must reach the base TextStyle.letter_spacing"
            );
            assert_eq!(
                spaced.word_spacing, 4.0,
                "the `.word_spacing(4.0)` override must reach the base TextStyle.word_spacing"
            );

            // A negative letter_spacing (tighter tracking) is legitimate — kept.
            let tight = plain_area()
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

/// **`.text_decoration(openapp_style::TextDecoration::Underline)` sets the base `TextStyle.decoration == Underline`;
/// `.text_decoration(openapp_style::TextDecoration::None)` and the default leave it `None`.**
#[test]
fn text_decoration_reaches_the_shaped_decoration() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let theme = ComputedStyle::root_default();

            let default = plain_area().build().resolve_text_style_for_test(&theme);
            assert_eq!(
                default.decoration,
                openapp_text::TextDecoration::None,
                "a default area has no base decoration"
            );

            let underlined = plain_area()
                .text_decoration(openapp_style::TextDecoration::Underline)
                .build()
                .resolve_text_style_for_test(&theme);
            assert_eq!(
                underlined.decoration,
                openapp_text::TextDecoration::Underline,
                "`.text_decoration(openapp_style::TextDecoration::Underline)` must reach the base TextStyle.decoration as \
                 Underline. `None` means the resolved decoration took the `plain` \
                 else-arm or the styled arm still hardcodes TextDecoration::None."
            );

            let off = plain_area()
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
            let strike = plain_area()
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
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xC401).unwrap()));
            let area: Box<dyn openapp_widget::Widget> =
                rt.scope_run(|| Box::new(plain_area().auto_focus(true).build()));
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
            let mut rt2 = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xC402).unwrap()));
            let plain: Box<dyn openapp_widget::Widget> =
                rt2.scope_run(|| Box::new(plain_area().build()));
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

/// Install a synthetic caret on `area` (no full runtime).
fn install_caret(area: &RichTextArea<StyledString>) -> Caret {
    let caret = Caret::new(TextModelId::from_token(TextModelToken::new(1)));
    area.probe().install_caret(caret);
    area.probe().caret().expect("caret installed")
}

/// Drive `UiEvent::FocusGained` through the widget's `handle` arm (legacy
/// 4-param EventCtx — damage calls are silent no-ops).
fn drive_focus_gained(area: &RichTextArea<StyledString>, scope: &SignalScope) {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        let _ = area.handle(&mut ctx, &UiEvent::FocusGained);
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
            let area = rich_text_area(styled(CONTENT))
                .select_all_on_focus(true)
                .build();
            let caret = install_caret(&area);
            assert!(caret.selection().is_none(), "collapsed before focus");

            drive_focus_gained(&area, &scope);
            assert_eq!(
                caret.selection(),
                Some(0..CONTENT.chars().count()),
                "`.select_all_on_focus(true)` must select 0..content on \
                 FocusGained; None means the FocusGained select-all arm never fired."
            );

            // Control: no flag ⇒ focus leaves the caret collapsed.
            let plain = rich_text_area(styled(CONTENT)).build();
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
//  6. RichTextAreaHandle::select + selection_signal.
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

            let builder = rich_text_area(styled(CONTENT));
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
            // The reversed literal range is the POINT of this assertion, so the
            // deny-by-default reversed-range lint is expected here.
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

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
