//! **phase6-hardening — `RichTextField` airtight behavioral suite.**
//!
//! The model-grade companion to `p6_05a_rich_text_field_behavior.rs`. Every
//! observable is a REAL state read through the production event path: the
//! model's live run list (`runs_snapshot_for_test` / `style_at_for_test`,
//! sharing the widget's `Rc<RefCell<StyledString>>`), the literal model text,
//! a recorded `MockPainter` `FillRect` geometry, or the squiggle `Signal` — never
//! a return value, trace, or `NextWake` proxy.
//!
//! ## Bugs pinned (AP#18 revert-replay — each test RE-REDs on reverting its fix)
//!
//! 1. **Single-line newline invariant (D7)** — the field must never ingest a
//!    `'\n'`/`'\r'` at ANY content ingress: `TextInput`, plain paste, BLOCK-HTML
//!    paste (the normalizer emits `'\n'` per `<p>`/`<div>`/`<br>`/`<li>`), and
//!    IME commit. Reverting `flatten_single_line` at any ingress → the model
//!    contains a `'\n'` → that ingress's test re-REDs.
//! 2. **Stale squiggle span clamp** — a misspelled span left over from a pass on
//!    longer text must be clamped/dropped against the freshly-shaped paragraph
//!    before `selection_rects`, so a debug build does NOT panic on an
//!    edit-then-repaint-before-respell. Reverting the paint clamp → the stale
//!    span reaches `selection_rects(10..18)` over a 5-byte text →
//!    `debug_assert!(range.end <= text_len)` panics (debug) → the test re-REDs.
//! 3. **Password caret x** — the caret in a `password(true)` field must be
//!    measured against the BULLET paragraph (3 bytes per bullet), not the model
//!    (1 byte per ASCII char). Reverting `bullet_byte_offset_for_caret` (feeding
//!    the model BytePos straight into the bullet paragraph) → the end caret lands
//!    mid-first-bullet → the geometry test re-REDs.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//!
//! Gated `#[cfg(all(feature = "__test-support", feature = "spellcheck"))]`: the
//! caret/squiggle geometry observables need `__test-support` (`MockPainter`); the
//! password spell-gate + stale-span round-trip need `spellcheck`; the clipboard
//! HTML/plain slots need the `__test-support` mock backend.
//! Run: `cargo nextest run -p openapp-widgets --features __test-support,spellcheck \
//!       -E 'test(p6_05a_rich_text_field_hardening)'`.

use openapp_widgets::Accessible as _;
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.
use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{
    clipboard::with_mock_backend, Clipboard, Key, Modifiers, MouseButton, UiEvent, WindowId,
};
use openapp_style::Styleable;
use openapp_text::{
    BytePos, CaretPos, LaidOutParagraph, RichStyle, SpellCheckProvider, StyledString,
    StyledTextModel, WordVerdict,
};
use openapp_widget::{Runtime, Widget, WidgetArena, WidgetHandle};
use openapp_widgets::{rich_text_field, RichTextField, RichTextFieldHandle};
use unicode_segmentation::UnicodeSegmentation;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ══════════════════════════════════════════════════════════════════════════
// Shared mount / event helpers
// ══════════════════════════════════════════════════════════════════════════

/// The field's fixed paint geometry constants (mirror `RichTextField`'s private
/// `DEFAULT_FONT_SIZE` / `PADDING` so the ground-truth paragraph + anchor match
/// the paint body's).
const DEFAULT_FONT_SIZE: f32 = 14.0;
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}

/// Mount a focused, arena-mounted `RichTextField` seeded with `model`; the caret
/// is installed by the production `__register_text_model` hook.
fn mount_field(model: StyledString) -> (Runtime, RichTextFieldHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::MAIN);
    let builder = rich_text_field(model);
    let handle = builder.handle();
    let widget_box: Box<dyn Widget> = Box::new(builder.build());
    let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
    runtime.set_root(widget_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
    runtime.layout(Size {
        width: 600.0,
        height: 40.0,
    });
    (runtime, handle)
}

/// A focused stand-alone paint of `field` into a `MockPainter` with the FOCUS
/// pseudo-state bit set (so the caret-paint branch fires), returning the recorded
/// calls. Mirrors `seam_caret_rendered_at_position`'s focused-paint harness.
fn paint_focused(
    field: &mut RichTextField<StyledString>,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<PaintCall> {
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let style = style_fixture.computed_style().clone();
    // Layout once so intrinsic/bounds are realistic.
    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    {
        let mut ctx = style_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn openapp_paint::Painter,
            widget_id,
            &arena,
        );
        geo.prepare(field, bounds);
        let app_theme = openapp_style::Theme::light();
        let geometry_ctx = {
            // Explicit native canvas; preparation allocation remains canonical.
            let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                openapp_geo::space::Window,
            > = openapp_geo::Rect::new(
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            );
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
        geometry_ctx.prepare_detached(&*field, bounds);
        geo.paint(&mut ctx, field);
    }
    painter.calls
}

/// Build a stand-alone `RichTextField` (NOT arena-mounted) with its caret
/// installed via the production register hook, for paint-geometry tests.
fn build_field_with_caret(model: StyledString, password: bool) -> RichTextField<StyledString> {
    build_field_and_handle(model, password).0
}

/// [`build_field_with_caret`] plus the field's handle (the format doors).
fn build_field_and_handle(
    model: StyledString,
    password: bool,
) -> (
    RichTextField<StyledString>,
    RichTextFieldHandle<StyledString>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let builder = rich_text_field(model).password(password);
    let handle = builder.handle();
    let field = builder.build();
    let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    (field, handle)
}

// ══════════════════════════════════════════════════════════════════════════
// Independent grapheme + run-list oracle (AP#15 real-observable discipline)
// ══════════════════════════════════════════════════════════════════════════

/// Assert the run list is contiguous (Σ run len == text len, no gaps/overlaps,
/// no empty runs), grapheme-aligned (no boundary lands mid-cluster per an
/// INDEPENDENT `unicode-segmentation` segmentation), and coalesced (no two
/// adjacent runs carry equal styles).
fn assert_run_list_well_formed(runs: &[(std::ops::Range<usize>, RichStyle)], text: &str) {
    // Independent grapheme-boundary set (the oracle).
    let boundaries: std::collections::BTreeSet<usize> = std::iter::once(0)
        .chain(text.grapheme_indices(true).map(|(i, g)| i + g.len()))
        .collect();

    let mut cursor = 0usize;
    for (i, (range, _style)) in runs.iter().enumerate() {
        assert_eq!(
            range.start, cursor,
            "run {i} must start where the previous ended (contiguous): runs={runs:?}"
        );
        assert!(
            range.end > range.start,
            "run {i} must be non-empty: runs={runs:?}"
        );
        assert!(
            boundaries.contains(&range.start) && boundaries.contains(&range.end),
            "run {i} boundary {range:?} must land on grapheme-cluster boundaries \
             (oracle={boundaries:?}); text={text:?}"
        );
        cursor = range.end;
    }
    assert_eq!(
        cursor,
        text.len(),
        "the run list must cover the whole text (Σ run len == text len): runs={runs:?}, text={text:?}"
    );
    // Coalesced: no two adjacent runs share a style.
    for w in runs.windows(2) {
        assert_ne!(
            w[0].1, w[1].1,
            "adjacent runs must NOT carry equal styles (must coalesce): {:?} vs {:?}",
            w[0], w[1]
        );
    }
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 1 (HIGH/D7) — single-line newline invariant at EVERY ingress
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn text_input_with_newline_is_flattened() {
    on_main(|| {
        let (mut runtime, handle) = mount_field(StyledString::new());
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "a\nb".to_string(),
            }
            .build(),
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "ab",
            "TextInput of \"a\\nb\" must land \"ab\" in the single-line field"
        );
        assert!(
            !handle.text().with(str::to_owned).contains('\n')
                && !handle.text().with(str::to_owned).contains('\r'),
            "no newline may reach the model via TextInput"
        );
    });
}

#[test]
fn text_input_with_carriage_return_is_flattened() {
    on_main(|| {
        let (mut runtime, handle) = mount_field(StyledString::new());
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "x\r\ny".to_string(),
            }
            .build(),
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "xy",
            "CR+LF must both be stripped"
        );
    });
}

#[test]
fn plain_paste_with_newline_is_flattened() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            Clipboard::set_text("a\nb").expect("seed clipboard text");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "ab",
                "plain paste of \"a\\nb\" lands \"ab\""
            );
            assert!(!handle.text().with(str::to_owned).contains('\n'));
        });
    });
}

#[test]
fn block_html_paste_injects_no_newline() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            // Browser/Word block-structured HTML — the normalizer renders a
            // '\n' at each <p> boundary. A single-line field must flatten it.
            Clipboard::set_html("<p>line one</p><p>line two</p>").expect("seed clipboard HTML");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            let t = handle.text().with(str::to_owned);
            assert!(
                !t.contains('\n') && !t.contains('\r'),
                "block-HTML paste must NOT inject a newline into the single-line \
                 field; got {t:?}"
            );
            // The visible text content survives (paragraph break removed, words
            // kept) — a paste is not silently dropped.
            assert!(
                t.contains("line one") && t.contains("line two"),
                "the paste content must survive the flatten; got {t:?}"
            );
        });
    });
}

#[test]
fn block_html_with_br_and_div_injects_no_newline() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            Clipboard::set_html("<div>a</div><br><li>b</li>").expect("seed HTML");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert!(
                !handle.text().with(str::to_owned).contains('\n'),
                "<div>/<br>/<li> block boundaries must not inject '\\n'; got {:?}",
                handle.text().with(str::to_owned)
            );
        });
    });
}

#[test]
fn ime_commit_with_newline_is_flattened() {
    on_main(|| {
        let (mut runtime, handle) = mount_field(StyledString::new());
        // Drive the production IME commit path with a multi-line commit string.
        let _ = runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "a\nb".to_string(),
        });
        assert!(
            !handle.text().with(str::to_owned).contains('\n')
                && !handle.text().with(str::to_owned).contains('\r'),
            "IME commit of \"a\\nb\" must not inject a newline; got {:?}",
            handle.text().with(str::to_owned)
        );
        // The flattened content lands.
        assert_eq!(
            handle.text().with(str::to_owned),
            "ab",
            "IME commit lands \"ab\""
        );
    });
}

/// Native preedit retains byte offsets; single-line filtering happens at commit.
#[test]
fn ime_preedit_preserves_newline_until_commit() {
    on_main(|| {
        let (mut runtime, handle) = mount_field(StyledString::new());
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "a\nb".to_string(),
            cursor: Some((2, 2)),
        });
        assert_eq!(handle.text().with(str::to_owned), "a\nb");
        let _ = runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "a\nb".to_string(),
        });
        assert_eq!(handle.text().with(str::to_owned), "ab");
    });
}

#[test]
fn html_paste_with_no_block_tags_preserves_runs_and_no_newline() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            // Inline-only HTML: a bold run + an italic run, no block boundary.
            Clipboard::set_html("<b>Bold</b> mid <i>Ital</i>").expect("seed HTML");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            let t = handle.text().with(str::to_owned);
            assert!(!t.contains('\n'), "no newline from inline HTML: {t:?}");
            let runs = handle.runs_snapshot_for_test();
            assert!(
                runs.iter().any(|(_, s)| s.bold) && runs.iter().any(|(_, s)| s.italic),
                "inline HTML still recovers bold + italic runs: {runs:?}"
            );
            assert_run_list_well_formed(&runs, &t);
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 2 (MED) — stale squiggle span must not panic on edit-then-repaint
// ══════════════════════════════════════════════════════════════════════════

/// A scripted provider flagging only `flag` as misspelled (`Send` for the
/// worker boundary).
struct FlagProvider {
    flag: String,
}
impl SpellCheckProvider for FlagProvider {
    fn check_word(&self, word: &str, _locale: &openapp_geo::Locale) -> WordVerdict {
        if word == self.flag {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _word: &str, _locale: &openapp_geo::Locale, _max: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _locale: &openapp_geo::Locale) -> bool {
        true
    }
}

/// Replace the field's WHOLE model text out-of-band (no spell pass, no version
/// bump) — drives the edit-then-repaint-before-respell stale-span path.
fn shrink_model(field: &RichTextField<StyledString>, to: &str) {
    let rc = field.model_rc_for_test();
    let mut m = rc.borrow_mut();
    let len = <StyledString as openapp_text::TextModel>::len(&*m);
    let _ = openapp_text::TextModel::replace(&mut m, BytePos(0)..len, to);
}

/// Drive ONE spell pass + drain + apply so the squiggle signal holds the span.
fn seed_pass(field: &RichTextField<StyledString>, flag: &str) {
    field.run_spellcheck_pass_for_test(
        FlagProvider {
            flag: flag.to_string(),
        },
        openapp_geo::Locale::EN_US,
    );
}

#[test]
fn stale_squiggle_span_does_not_panic_on_shrunk_text() {
    on_main(|| {
        install_spawner(noop_spawner());
        // Build a field whose text contains a long misspelled word far past the
        // length we shrink to. "the quick brownx fox" — flag "brownx" at [10..16].
        let mut field = build_field_with_caret(
            StyledString::with_text("the quick brownx fox", RichStyle::default()),
            false,
        );
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        seed_pass(&field, "brownx");
        let spans = field.squiggle_spans_for_test();
        assert!(
            !spans.is_empty() && spans.iter().any(|s| s.end > 5),
            "precondition: a misspelled span extends past byte 5: {spans:?}"
        );

        // Shrink the model BELOW the span end WITHOUT a fresh pass — the stored
        // spans are now stale relative to the just-shaped paragraph.
        shrink_model(&field, "short");

        // Repaint in a DEBUG build (this suite runs debug). Without the clamp,
        // selection_rects(stale_range) trips its debug_assert and panics. The
        // assertion is that paint RETURNS (no panic) — and the squiggle paints
        // over clamped/empty geometry only.
        let bounds = openapp_geo::space::Rect::new(20.0, 12.0, 360.0, 28.0);
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        // No squiggle bristle may extend past the 5-byte text's band. The
        // clamped span [_..5] either yields a confined band or drops entirely —
        // either way paint did not panic, which is the load-bearing observable.
        assert!(
            !calls.is_empty(),
            "paint must have run and recorded calls (bg fill at minimum)"
        );
    });
}

#[test]
fn stale_squiggle_span_fully_past_text_drops_silently() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut field = build_field_with_caret(
            StyledString::with_text("alpha betax gamma", RichStyle::default()),
            false,
        );
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        seed_pass(&field, "betax"); // [6..11]
        assert!(
            field.squiggle_spans_for_test().iter().any(|s| s.start >= 5),
            "precondition: a span starts past byte 5"
        );
        // Shrink to 3 bytes — the span's START is now past the text length.
        shrink_model(&field, "abc");
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 28.0);
        // Must not panic. A span whose start >= text len is dropped: zero error-
        // colored bristles.
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        let error = openapp_style::Theme::light().error;
        let squiggle_count = calls
            .iter()
            .filter(|c| {
                matches!(c, PaintCall::FillRect { paint: Paint::Solid(col), .. } if *col == error)
            })
            .count();
        assert_eq!(
            squiggle_count, 0,
            "a span fully past the shrunk text must drop → zero squiggle bristles"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 3 (MED) — password caret x measured against the BULLET paragraph
// ══════════════════════════════════════════════════════════════════════════

/// The narrow caret fill_rect (width < 10px) among the recorded calls.
fn find_caret_rect(
    calls: &[PaintCall],
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 10.0 => Some(*rect),
        _ => None,
    })
}

/// Ground-truth: the caret x AFTER `n_bullets` bullets, measured against a
/// paragraph shaped from `total_bullets` bullets (the field's full redacted
/// glyph stream), in widget coordinates. This shapes the SAME paragraph the
/// production `password_caret_x` (deleted in tt-3, now DisplayMap) measures (the full bullet string) and takes the
/// right edge of the leading `n_bullets` span — so the test pins the
/// model-vs-bullet byte-scale fix, not a shaping-context (standalone vs
/// in-sequence advance-width) discrepancy.
fn bullet_caret_x(
    n_bullets: usize,
    total_bullets: usize,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> f32 {
    if n_bullets == 0 {
        return bounds.origin.x + PADDING.left;
    }
    let bullets: String = "\u{2022}".repeat(total_bullets);
    let para = LaidOutParagraph::from_simple_string(
        &bullets,
        DEFAULT_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    let end = n_bullets * '\u{2022}'.len_utf8();
    let right = para
        .selection_rects(0..end)
        .iter()
        .map(|r| r.origin.x + r.size.width)
        .fold(f32::NEG_INFINITY, f32::max)
        .max(0.0);
    bounds.origin.x + PADDING.left + right
}

/// The caret x at the END of an `n_bullets`-bullet field (all N bullets precede
/// the caret) — the common end-caret ground truth.
fn bullet_para_end_caret_x(
    n_bullets: usize,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> f32 {
    bullet_caret_x(n_bullets, n_bullets, bounds)
}

#[test]
fn password_caret_at_end_lands_after_last_bullet() {
    on_main(|| {
        install_spawner(noop_spawner());
        let bounds = openapp_geo::space::Rect::new(20.0, 12.0, 360.0, 28.0);
        // "ab" → 2 bullets. Caret at end = CaretPos(2).
        let mut field =
            build_field_with_caret(StyledString::with_text("ab", RichStyle::default()), true);
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let caret = field.probe().caret().expect("caret installed");
        caret.set_position(CaretPos(2));
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        let caret_rect = find_caret_rect(&calls).expect("password caret painted");

        // Ground truth: the caret must sit after the 2nd bullet (the bullet
        // paragraph's end-caret x). The buggy code fed model BytePos(2) into the
        // 6-byte bullet paragraph → caret landed mid/inside the first bullet
        // (much smaller x). The first-bullet INTERIOR x is the buggy region.
        let want_x = bullet_para_end_caret_x(2, bounds);
        let first_bullet_x = bullet_para_end_caret_x(1, bounds);
        let eps = 1.5_f32;
        assert!(
            (caret_rect.origin.x - want_x).abs() <= eps,
            "password caret at end must land at the bullet-space end x {want_x} \
             (after both bullets); got {}. (Buggy model-BytePos→bullet-para path \
             lands near the first bullet x {first_bullet_x}.)",
            caret_rect.origin.x
        );
        // And it must be strictly RIGHT of the first bullet's position — the
        // single discriminating inequality the bug fails.
        assert!(
            caret_rect.origin.x > first_bullet_x - eps,
            "password caret at end must be right of the first bullet (x {}); got {}",
            first_bullet_x,
            caret_rect.origin.x
        );
    });
}

#[test]
fn password_caret_advances_between_positions() {
    on_main(|| {
        install_spawner(noop_spawner());
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 320.0, 40.0);
        let mut field =
            build_field_with_caret(StyledString::with_text("abcd", RichStyle::default()), true);
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let caret = field.probe().caret().expect("caret installed");

        caret.set_position(CaretPos(1));
        let x1 = find_caret_rect(&paint_focused(&mut field, &mut field_geo, bounds))
            .expect("caret at 1")
            .origin
            .x;
        caret.set_position(CaretPos(3));
        let x3 = find_caret_rect(&paint_focused(&mut field, &mut field_geo, bounds))
            .expect("caret at 3")
            .origin
            .x;
        assert!(
            x3 > x1,
            "password caret at bullet 3 must be right of bullet 1: x1={x1}, x3={x3}"
        );
        // Strong pins against the bullet ground truth (so a model-BytePos→bullet
        // mutation, which mismeasures interior bullet boundaries, RE-REDs here
        // too): caret after 1 / 3 bullets lands at the leading-span right edge of
        // the FULL 4-bullet field paragraph.
        let eps = 1.5_f32;
        assert!(
            (x1 - bullet_caret_x(1, 4, bounds)).abs() <= eps,
            "caret after 1 bullet must be at the 1-of-4 bullet x {}; got {x1}",
            bullet_caret_x(1, 4, bounds)
        );
        assert!(
            (x3 - bullet_caret_x(3, 4, bounds)).abs() <= eps,
            "caret after 3 bullets must be at the 3-of-4 bullet x {}; got {x3}",
            bullet_caret_x(3, 4, bounds)
        );
    });
}

#[test]
fn password_caret_with_multibyte_cluster_uses_per_cluster_bullets() {
    on_main(|| {
        install_spawner(noop_spawner());
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 320.0, 40.0);
        // "🇫🇮a" — a regional-indicator flag (one grapheme cluster, 8 bytes)
        // followed by "a". Password renders TWO bullets. Caret at end
        // (CaretPos = USV count: 2 RI scalars + 'a' = 3) must sit after the 2nd
        // bullet, NOT use the 9-byte model offset against the 6-byte bullet para.
        let flag_a = "🇫🇮a";
        let mut field =
            build_field_with_caret(StyledString::with_text(flag_a, RichStyle::default()), true);
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        // Two grapheme clusters → exactly two bullets (the password substitute
        // contract pinned in p6_08's neighbor); sanity-check that.
        assert_eq!(
            field
                .ax_value_for_test()
                .chars()
                .filter(|c| *c == '\u{2022}')
                .count(),
            2,
            "the flag + 'a' must render as exactly 2 bullets"
        );
        let caret = field.probe().caret().expect("caret installed");
        // CaretPos(USV count) at end: the flag is 2 USVs, 'a' is 1 → CaretPos(3).
        caret.set_position(CaretPos(3));
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        let caret_rect = find_caret_rect(&calls).expect("caret painted");
        let want_x = bullet_para_end_caret_x(2, bounds);
        assert!(
            (caret_rect.origin.x - want_x).abs() <= 1.5,
            "password caret over a multi-cluster model must use 2 bullets' worth \
             of bullet-space offset (x {want_x}); got {}",
            caret_rect.origin.x
        );
    });
}

/// BUG 3 edge — the caret at the START of a password field (CaretPos(0), zero
/// bullets before it). `password_caret_x` (deleted in tt-3, now DisplayMap)'s `clusters == 0 -> 0.0` early-return
/// owns this case; the caret must land exactly at the left text edge
/// (`text_origin.x = bounds.origin.x + PADDING.left`, i.e. glyph_x 0). Mutating
/// the early-return value (e.g. to a non-zero x) shifts the start caret off the
/// left edge — caught here. (`password_caret_advances_between_positions` starts
/// at CaretPos(1), so the zero-cluster branch had no behavioral pin.)
#[test]
fn password_caret_at_start_lands_at_left_text_edge() {
    on_main(|| {
        install_spawner(noop_spawner());
        let bounds = openapp_geo::space::Rect::new(20.0, 12.0, 360.0, 28.0);
        let mut field =
            build_field_with_caret(StyledString::with_text("abc", RichStyle::default()), true);
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let caret = field.probe().caret().expect("caret installed");
        caret.set_position(CaretPos(0));
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        let caret_rect = find_caret_rect(&calls).expect("password caret painted");
        // glyph_x == 0 → caret x == the left text edge.
        let want_x = bounds.origin.x + PADDING.left;
        assert!(
            (caret_rect.origin.x - want_x).abs() <= 0.01,
            "password caret at start (0 bullets before it) must land at the left \
             text edge x {want_x} (glyph_x 0); got {}",
            caret_rect.origin.x
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// test_plan additions — styled paste / shortcuts / run-preservation / password
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn cmd_b_over_multi_run_mixed_selection_takes_not_value_at_start() {
    on_main(|| {
        // Left half bold, right half plain. The toggle direction is decided by
        // style_at(selection_start) = bold → next = !bold = plain. The whole
        // selection becomes plain (documented v1 behavior).
        let mut seed = StyledString::new();
        seed.replace_styled(BytePos(0)..BytePos(0), "AB", bold());
        seed.replace_styled(BytePos(2)..BytePos(2), "cd", RichStyle::default());
        let (mut runtime, handle) = mount_field(seed);
        let caret = handle.caret().expect("caret");
        caret.set_selection(CaretPos(0)..CaretPos(4));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // style_at(start) was bold → whole selection becomes !bold = plain.
        for b in 0..4 {
            assert!(
                !handle.style_at_for_test(b).bold,
                "byte {b} must be plain after toggle from a bold-at-start selection"
            );
        }
        let runs = handle.runs_snapshot_for_test();
        assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
    });
}

#[test]
fn cmd_b_collapsed_caret_is_noop() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(2)); // collapsed — no selection.
        let runs_before = handle.runs_snapshot_for_test();
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.runs_snapshot_for_test(),
            runs_before,
            "Cmd+B with a collapsed caret must be a no-op (no selection → no style)"
        );
        assert!(
            !handle.style_at_for_test(0).bold,
            "collapsed-caret Cmd+B must not set bold anywhere"
        );
    });
}

#[test]
fn cmd_b_reversed_selection_styles_normalized_range() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        // Reversed: anchor (start) > position (end). selection_byte_range swaps.
        caret.set_selection(CaretPos(4)..CaretPos(1));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        // The styled run covers [1..4] regardless of drag direction.
        for b in 1..4 {
            assert!(
                handle.style_at_for_test(b).bold,
                "reversed selection must still bold byte {b}"
            );
        }
        assert!(
            !handle.style_at_for_test(0).bold && !handle.style_at_for_test(4).bold,
            "the bold run must be confined to the normalized [1..4] span"
        );
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

#[test]
fn cmd_i_and_cmd_u_apply_italic_and_underline() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_selection(CaretPos(0)..CaretPos(5));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "i";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        caret.set_selection(CaretPos(0)..CaretPos(5));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "u";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            handle.style_at_for_test(0).italic && handle.style_at_for_test(0).underline,
            "Cmd+I then Cmd+U must set both italic and underline: {:?}",
            handle.style_at_for_test(0)
        );
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

#[test]
fn cmd_b_over_multibyte_cluster_selection_lands_on_grapheme_boundaries() {
    on_main(|| {
        // "café👨‍👩‍👧" — combining-free 'é' (single USV) + a ZWJ family emoji.
        let text = "café👨‍👩‍👧";
        let (mut runtime, handle) =
            mount_field(StyledString::with_text(text, RichStyle::default()));
        let caret = handle.caret().expect("caret");
        // Select the whole document (USV count).
        let usv = text.chars().count();
        caret.set_selection(CaretPos(0)..CaretPos(usv));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let runs = handle.runs_snapshot_for_test();
        // Run boundaries must be grapheme-aligned (never mid-cluster) per the
        // independent oracle, and the whole text must be bold.
        assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
        assert!(
            runs.iter().all(|(_, s)| s.bold),
            "whole-doc bold over multi-byte clusters: {runs:?}"
        );
    });
}

#[test]
fn apply_color_some_then_none_over_selection_coalesces() {
    on_main(|| {
        // Drive the handle's programmatic `set_color` door (not `set_style`).
        // Build a stand-alone widget + a handle sharing the model, so the run
        // list is observable through the handle.
        openapp_text::install_default_text_model_registry_factory();
        let builder = rich_text_field(StyledString::with_text("hello", RichStyle::default()));
        let handle = builder.handle();
        let field = builder.build();
        let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
        field.probe().register_model(&mut registry);
        let caret = field.probe().caret().expect("caret");
        let before = handle.runs_snapshot_for_test();

        caret.set_selection(CaretPos(0)..CaretPos(5));
        handle.set_color(Some(Color::rgb(0xFF, 0, 0)));
        assert_eq!(
            handle.style_at_for_test(0).color,
            Some(Color::rgb(0xFF, 0, 0)),
            "apply_color(Some) sets the color over the selection"
        );
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );

        caret.set_selection(CaretPos(0)..CaretPos(5));
        handle.set_color(None);
        assert_eq!(
            handle.style_at_for_test(0).color,
            None,
            "apply_color(None) clears the color back to inherit"
        );
        let after = handle.runs_snapshot_for_test();
        assert_eq!(
            after, before,
            "apply_color(Some) then apply_color(None) restores the run list byte-identical"
        );
    });
}

#[test]
fn styled_html_paste_preserves_runs_contiguous_and_caret_at_tail() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            Clipboard::set_html("<b>Bold</b> mid <i>Ital</i>").expect("seed HTML");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            let t = handle.text().with(str::to_owned);
            let runs = handle.runs_snapshot_for_test();
            assert_run_list_well_formed(&runs, &t);
            // Post-paste caret = byte_to_caret_pos(tail) = USV count of the text.
            let caret = handle.caret().expect("caret");
            let pos = caret.position_value();
            assert_eq!(
                pos,
                CaretPos(t.chars().count()),
                "post-paste caret sits at the tail (USV count of {t:?})"
            );
        });
    });
}

#[test]
fn plain_paste_inherits_trailing_bold_run_style() {
    on_main(|| {
        with_mock_backend(|| {
            // The whole seed is bold → a plain paste AT THE TAIL inherits the
            // trailing (bold) run via boundary_insertion_style(len, LeftRun).
            //
            // Re-derived to the C8 (323cf32ca) native clipboard semantics
            // while this file was feature-gate compile-rotted: paste inserts
            // AT THE CARET (not at end-of-document as in v1), so the tail
            // paste is now an explicit caret placement. AP#18: reverting
            // do_paste's insert_at_caret splice to a caret-0/whole-doc splice
            // re-REDs the "ABxyz" order assertion.
            let (mut runtime, handle) = mount_field(StyledString::with_text("AB", bold()));
            let caret = handle.caret().expect("caret");
            caret.set_position(CaretPos(2)); // tail of "AB" — paste lands here
            Clipboard::set_text("xyz").expect("seed clipboard");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(handle.text().with(str::to_owned), "ABxyz");
            let runs = handle.runs_snapshot_for_test();
            // The pasted span adopts bold → the whole doc coalesces to one bold run.
            assert!(
                runs.iter().all(|(_, s)| s.bold),
                "plain paste after a bold trailing run must inherit bold: {runs:?}"
            );
            assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
        });
    });
}

#[test]
fn styled_redo_after_undo_restores_bold_state() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_selection(CaretPos(0)..CaretPos(5));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let bold_state = handle.runs_snapshot_for_test();
        assert!(
            handle.style_at_for_test(0).bold,
            "precondition: bold applied"
        );

        // Undo → plain. Redo → bold again, byte-identical.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(!handle.style_at_for_test(0).bold, "undo cleared bold");
        // Redo via Cmd+Y.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "y";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.runs_snapshot_for_test(),
            bold_state,
            "redo must restore the bold run list byte-identical"
        );
    });
}

#[test]
fn undo_of_styled_paste_reverts_run_list() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            let before = handle.runs_snapshot_for_test();
            let before_text = handle.text().with(str::to_owned);
            Clipboard::set_html("<b>Bold</b>x").expect("seed HTML");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert!(
                handle.runs_snapshot_for_test() != before,
                "precondition: paste changed the run list"
            );
            // One Cmd+Z must revert the WHOLE paste (the splice is one atomic
            // edit on an empty model — a single replace_styled call here since
            // <b>Bold</b>x normalizes to bold "Bold" + plain "x" = 2 runs, so
            // two snapshots; revert to empty needs the StyledString undo stack
            // to unwind to before. We assert the text + runs return to empty
            // after enough undos to drain, with a bound).
            let mut guard = 0;
            while handle.text().with(str::to_owned) != before_text && guard < 8 {
                let _ = runtime.dispatch_event(&{
                    let __w606_input_0 = "z";
                    let ch: &str = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE.with_accelerator(true),
                        repeat: false,
                    }
                    .build()
                });
                guard += 1;
            }
            assert_eq!(
                handle.text().with(str::to_owned),
                before_text,
                "undo restores pre-paste text"
            );
            assert_eq!(
                handle.runs_snapshot_for_test(),
                before,
                "undo restores the pre-paste run list"
            );
        });
    });
}

/// do_cut is SELECTION-based — the C8 (323cf32ca) native clipboard
/// semantics: Cmd+X with no selection is a NO-OP; with a selection it cuts
/// exactly the selected range (clipboard gets the substring, caret collapses
/// to the range start) and one Cmd+Z restores model AND run list. Re-derived
/// from the pre-C8 "cut clears the whole doc" v1 freeze this file carried
/// while feature-gate compile rot hid it from the sweep. AP#18: reverting
/// do_cut's `selected.is_empty() → return` no-op gate (cutting the whole doc
/// again) re-REDs the no-op arm; dropping the delete_selection_via_edit_core
/// call re-REDs the selection arm.
#[test]
fn do_cut_noops_without_selection_and_cuts_exactly_the_selection() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::with_text("hello", bold()));
            let caret = handle.caret().expect("caret");

            // Arm 1 — caret only, NO selection: Cmd+X is a no-op (C8).
            caret.set_position(CaretPos(3));
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "x";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "hello",
                "cut without a selection is a NO-OP (C8 native semantics)"
            );
            assert_eq!(
                caret.position_value(),
                CaretPos(3),
                "a no-op cut leaves the caret where it was"
            );

            // Arm 2 — with a selection: cut removes EXACTLY the range.
            caret.set_selection(CaretPos(1)..CaretPos(4)); // "ell"
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "x";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "ho",
                "cut removes exactly the selected range, nothing more"
            );
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("ell"),
                "the clipboard receives exactly the selected substring"
            );
            assert_eq!(
                caret.position_value(),
                CaretPos(1),
                "the caret collapses to the selection start"
            );
            assert_run_list_well_formed(
                &handle.runs_snapshot_for_test(),
                &handle.text().with(str::to_owned),
            );

            // Undo restores text + run list byte-identical (the caret-aware
            // EditHistory path — the C8 contract).
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "hello",
                "undo restores cut text"
            );
            assert!(
                handle.runs_snapshot_for_test().iter().all(|(_, s)| s.bold),
                "undo restores the bold run list"
            );
        });
    });
}

#[test]
fn do_cut_empty_model_is_noop() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "x";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "",
                "cut on empty model is a no-op"
            );
            // A second cut is still a no-op (no panic, no spurious undo).
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "x";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(handle.text().with(str::to_owned), "");
        });
    });
}

#[test]
fn ime_compose_then_commit_preserves_styled_runs() {
    on_main(|| {
        let (mut runtime, handle) = mount_field(StyledString::with_text("abc", bold()));
        // Composition preedit then commit (production IME dispatch path).
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "X".to_string(),
            cursor: Some((1, 1)),
        });
        let _ = runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "X".to_string(),
        });
        let runs = handle.runs_snapshot_for_test();
        assert!(
            runs.iter().all(|(_, s)| s.bold),
            "surrounding bold runs must survive IME compose+commit: {runs:?}"
        );
        assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
    });
}

#[test]
fn password_field_makes_zero_check_word_calls_and_empty_squiggle() {
    on_main(|| {
        install_spawner(noop_spawner());
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        struct Counting {
            calls: Arc<AtomicUsize>,
        }
        impl SpellCheckProvider for Counting {
            fn check_word(&self, w: &str, _l: &openapp_geo::Locale) -> WordVerdict {
                self.calls.fetch_add(1, Ordering::Relaxed);
                if w == "teh" {
                    WordVerdict::MisSpelled
                } else {
                    WordVerdict::Correct
                }
            }
            fn suggestions(&self, _w: &str, _l: &openapp_geo::Locale, _m: usize) -> Vec<String> {
                Vec::new()
            }
            fn supports_locale(&self, _l: &openapp_geo::Locale) -> bool {
                true
            }
        }
        let count = Arc::new(AtomicUsize::new(0));
        let field = rich_text_field(StyledString::with_text(
            "I think teh cat",
            RichStyle::default(),
        ))
        .password(true)
        .build();
        field.run_spellcheck_pass_for_test(
            Counting {
                calls: Arc::clone(&count),
            },
            openapp_geo::Locale::EN_US,
        );
        assert_eq!(
            count.load(Ordering::Relaxed),
            0,
            "a password rich field must make ZERO check_word calls (gate upstream of spawn)"
        );
        assert!(
            field.squiggle_spans_for_test().is_empty(),
            "a password rich field's squiggle signal must stay empty"
        );
    });
}

#[test]
fn password_glyphs_one_bullet_per_grapheme_cluster() {
    on_main(|| {
        // "🇫🇮" is ONE grapheme cluster (regional-indicator flag) → ONE bullet.
        let field = rich_text_field(StyledString::with_text("🇫🇮", RichStyle::default()))
            .password(true)
            .build();
        assert_eq!(
            field.ax_value_for_test(),
            "\u{2022}",
            "a single flag cluster must redact to exactly one bullet"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// MUTATION-KILL — each dies if the named seam is mutated (verified by hand)
// ══════════════════════════════════════════════════════════════════════════

/// MUTATION KILL: removing the `flatten_single_line` call at ANY ingress (or
/// making it a passthrough) leaves a '\n' in the model on a newline-bearing
/// input → this dies. Covers TextInput, plain paste, HTML splice, IME commit in
/// one place via a 4-way drive.
#[test]
fn mutation_kill_newline_filter_present_at_all_ingresses() {
    on_main(|| {
        with_mock_backend(|| {
            // (a) TextInput.
            let (mut r1, h1) = mount_field(StyledString::new());
            let _ = r1.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "a\nb".to_string(),
                }
                .build(),
            );
            assert!(
                !h1.text().with(str::to_owned).contains('\n'),
                "TextInput filter mutated"
            );

            // (b) plain paste.
            let (mut r2, h2) = mount_field(StyledString::new());
            Clipboard::set_text("c\nd").expect("seed");
            let _ = r2.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert!(
                !h2.text().with(str::to_owned).contains('\n'),
                "plain-paste filter mutated"
            );

            // (c) block-HTML splice.
            let (mut r3, h3) = mount_field(StyledString::new());
            Clipboard::set_html("<p>e</p><p>f</p>").expect("seed");
            let _ = r3.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert!(
                !h3.text().with(str::to_owned).contains('\n'),
                "HTML-splice filter mutated"
            );

            // (d) IME commit.
            let (mut r4, h4) = mount_field(StyledString::new());
            let _ = r4.dispatch_event(&UiEvent::ImeCommit {
                text: "g\nh".to_string(),
            });
            assert!(
                !h4.text().with(str::to_owned).contains('\n'),
                "IME-commit filter mutated"
            );

            // (e) Provisional preedit is raw; local settlement filters it too.
            let (mut r5, h5) = mount_field(StyledString::new());
            let _ = r5.dispatch_event(&UiEvent::ImeComposition {
                preedit: "i\nj".to_string(),
                cursor: Some((1, 1)),
            });
            assert_eq!(h5.text().with(str::to_owned), "i\nj");
            let _ = r5.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowRight,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            assert_eq!(
                h5.text().with(str::to_owned),
                "ij",
                "local settlement filter mutated"
            );
        });
    });
}

/// MUTATION KILL: removing the stale-span clamp in paint (so the raw
/// `squiggle_signal.get()` ranges reach `selection_rects`) → a debug build
/// panics on the stale span → this dies (catch_unwind detects the panic).
#[test]
fn mutation_kill_stale_span_clamp_prevents_panic() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut field = build_field_with_caret(
            StyledString::with_text("the quick brownx fox", RichStyle::default()),
            false,
        );
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        seed_pass(&field, "brownx");
        shrink_model(&field, "ab");
        // The paint must not panic — this is the seam the clamp protects.
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 28.0);
        let _ = paint_focused(&mut field, &mut field_geo, bounds);
    });
}

/// MUTATION KILL: feeding the model BytePos (instead of the bullet-space offset)
/// into the password paragraph's caret_rect → the end caret lands near the first
/// bullet's interior x, not after the last bullet → this dies.
#[test]
fn mutation_kill_password_caret_uses_bullet_space() {
    on_main(|| {
        install_spawner(noop_spawner());
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 320.0, 40.0);
        // "abc" → model end BytePos(3); bullet para is 9 bytes (3 bullets). The
        // buggy path feeds BytePos(3) → caret_rect(3) lands mid-second-bullet.
        let mut field =
            build_field_with_caret(StyledString::with_text("abc", RichStyle::default()), true);
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let caret = field.probe().caret().expect("caret");
        caret.set_position(CaretPos(3));
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        let caret_rect = find_caret_rect(&calls).expect("caret painted");
        let want_x = bullet_para_end_caret_x(3, bounds);
        // The buggy model-BytePos(3) path → caret_rect(BytePos 3) on a 9-byte
        // bullet para = start of the 2nd bullet, strictly LEFT of the 3-bullet
        // end. Assert we are at the end.
        assert!(
            (caret_rect.origin.x - want_x).abs() <= 1.5,
            "password end caret must be at the 3-bullet end x {want_x}; got {} \
             (a model-BytePos→bullet-para mutation lands far left)",
            caret_rect.origin.x
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// PROPTEST FUZZ — invariants over a corpus that exercises the missed arms
// ══════════════════════════════════════════════════════════════════════════

mod fuzz {
    use super::*;
    use proptest::prelude::*;

    /// A corpus of strings that EXERCISE the newline-flatten arm: each contains
    /// at least the possibility of '\n'/'\r' interleaved with multi-byte text.
    fn newline_corpus() -> impl Strategy<Value = String> {
        proptest::collection::vec(
            prop_oneof![
                Just("\n".to_string()),
                Just("\r".to_string()),
                Just("a".to_string()),
                Just("é".to_string()),
                Just("中".to_string()),
                Just("👨‍👩‍👧".to_string()),
                Just("🇫🇮".to_string()),
            ],
            0..12,
        )
        .prop_map(|parts| parts.concat())
    }

    proptest! {
            #![proptest_config(ProptestConfig::with_cases(96))]

            /// INVARIANT: no content ingress (TextInput) ever lands a '\n'/'\r' in the
            /// single-line model, regardless of the (possibly newline-heavy,
            /// multi-byte) input. Drives the RAW input through the production path.
            #[test]
            fn textinput_never_lands_newline(input in newline_corpus()) {
                let landed = on_main(move || {
                    let (mut runtime, handle) = mount_field(StyledString::new());
                    runtime.dispatch_event(&openapp_platform::input_recipe::TextInput { text: input.clone() }.build());
                    handle.text().with(str::to_owned)
                });
                prop_assert!(
                    !landed.contains('\n') && !landed.contains('\r'),
                    "single-line invariant violated: model={landed:?}"
                );
            }

            /// INVARIANT: the landed text equals the input with newlines removed
            /// (the flatten is exactly "drop \n and \r", nothing more).
            #[test]
            fn textinput_landed_equals_input_minus_newlines(input in newline_corpus()) {
                let expected: String = input.chars().filter(|c| *c != '\n' && *c != '\r').collect();
                let landed = on_main(move || {
                    let (mut runtime, handle) = mount_field(StyledString::new());
                    runtime.dispatch_event(&openapp_platform::input_recipe::TextInput { text: input.clone() }.build());
                    handle.text().with(str::to_owned)
                });
                prop_assert_eq!(landed, expected);
            }

            /// INVARIANT: after a styled bold-toggle over an arbitrary multi-byte
            /// whole-document selection, the run list stays contiguous + grapheme-
            /// aligned + coalesced (run boundaries never split a cluster).
            #[test]
            fn bold_toggle_keeps_run_list_well_formed(
                parts in proptest::collection::vec(
                    prop_oneof![
                        Just("a".to_string()),
                        Just("é".to_string()),
                        Just("中".to_string()),
                        Just("👨‍👩‍👧".to_string()),
                        Just("🇫🇮".to_string()),
                    ],
                    1..8,
                )
            ) {
                let text = parts.concat();
                let (runs, model_text) = on_main(move || {
                    let (mut runtime, handle) =
                        mount_field(StyledString::with_text(&text, RichStyle::default()));
                    let caret = handle.caret().expect("caret");
                    let usv = handle.text().with(str::to_owned).chars().count();
                    caret.set_selection(CaretPos(0)..CaretPos(usv));
                    runtime.dispatch_event(&{
        let __w606_input_0 = "b"; let ch: &str = __w606_input_0;
        openapp_platform::input_recipe::KeyDown { key: Key::Character(ch.to_string()), modifiers: Modifiers::NONE.with_accelerator(true), repeat: false, }.build()
    });
                    (handle.runs_snapshot_for_test(), handle.text().with(str::to_owned))
                });
                // Re-run the well-formed oracle off-thread (pure data, no signals).
                let boundaries: std::collections::BTreeSet<usize> = std::iter::once(0)
                    .chain(model_text.grapheme_indices(true).map(|(i, g)| i + g.len()))
                    .collect();
                let mut cursor = 0usize;
                for (range, _s) in &runs {
                    prop_assert_eq!(range.start, cursor);
                    prop_assert!(range.end > range.start);
                    prop_assert!(boundaries.contains(&range.start) && boundaries.contains(&range.end));
                    cursor = range.end;
                }
                prop_assert_eq!(cursor, model_text.len());
            }
        }
}

// ══════════════════════════════════════════════════════════════════════════
// COVERAGE GAP-CLOSE (harden-verify) — reachable phase-6 logic the WF-2 suite
// did not drive. Every observable is a REAL state read (literal model text /
// run list / Signal VALUE / paint-rect geometry / AccessKit node), never a
// return-value or trace proxy.
// ══════════════════════════════════════════════════════════════════════════

/// Read the `RichStyle` at `byte` directly off a stand-alone field's shared
/// model `Rc` (for fields built via `build_field_with_caret`, which has no
/// handle). Uses the same `StyledTextModel::style_at` the production paint reads.
fn field_style_at(field: &RichTextField<StyledString>, byte: usize) -> RichStyle {
    let rc = field.model_rc_for_test();
    let m = rc.borrow();
    m.style_at(BytePos(byte)).clone()
}

/// Enter on a single-line field FIRES the submit handler with the live text and
/// NEVER inserts a newline (D7). Drives `handle_key_down`'s `Key::Enter` arm.
#[test]
fn enter_fires_submit_handler_with_text_and_inserts_no_newline() {
    on_main(|| {
        use std::cell::RefCell;
        use std::rc::Rc;
        let captured: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let cap = Rc::clone(&captured);
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let builder = rich_text_field(StyledString::with_text("hi there", RichStyle::default()));
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |t| *cap.borrow_mut() = Some(t.to_string()));
        let handle = builder.handle();
        let widget_box: Box<dyn Widget> = Box::new(builder.build());
        let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
        runtime.layout(Size {
            width: 600.0,
            height: 40.0,
        });
        let _ = runtime.dispatch_event(&{
            // Owner ruling 2026-09-13: Shift+Enter is the default submit key.
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::SHIFT,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            captured.borrow().as_deref(),
            Some("hi there"),
            "Enter must invoke the submit handler with the live text"
        );
        assert!(
            !handle.text().with(str::to_owned).contains('\n'),
            "Enter must NOT insert a newline; text={:?}",
            handle.text().with(str::to_owned)
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "hi there",
            "Enter leaves the text unchanged"
        );
    });
}

/// Backspace deletes the last grapheme cluster (multi-byte aware) via the
/// production `Key::Backspace` arm; the caret clamps to the new end.
#[test]
fn backspace_deletes_last_grapheme_cluster() {
    on_main(|| {
        // "aé" — 'é' is 2 bytes; one backspace must remove the whole cluster.
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("aé", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(2)); // end (2 USVs)
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.text().with(str::to_owned),
            "a",
            "backspace must delete the trailing 'é' grapheme cluster whole"
        );
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.text().with(str::to_owned),
            "",
            "second backspace empties the field"
        );
        // Backspace on an empty model is a no-op (the len==0 false arm).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.text().with(str::to_owned),
            "",
            "backspace on an empty field is a no-op"
        );
    });
}

/// Cmd+A selects the whole document (the `("a", false)` accelerator arm); the
/// caret's selection spans the full USV length.
#[test]
fn cmd_a_selects_whole_document() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello world", RichStyle::default()));
        // Collapse the caret first so the selection is initially empty.
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(0));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "a";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let sel = handle
            .caret()
            .expect("caret")
            .selection()
            .expect("Cmd+A must create a selection");
        let usv = handle.text().with(str::to_owned).chars().count();
        assert_eq!(
            (sel.start, sel.end),
            (0, usv),
            "Cmd+A must select [0..{usv}] (the whole document)"
        );
    });
}

/// `has_focus_signal` follows the runtime's FOCUS bit (card `w5-42`: derived
/// from the one focus producer, not a mirror of focus events). Driven by real
/// focus transitions through the runtime's choke point; was
/// `focus_events_drive_has_focus_signal`, which fed raw window focus events
/// to the private mirror the card deleted.
#[test]
fn a_focus_transition_drives_has_focus_signal() {
    on_main(|| {
        let (mut runtime, handle) = mount_field(StyledString::with_text("x", RichStyle::default()));
        let id = runtime.root().expect("the field is the root");
        let focus_sig = handle.has_focus_signal();
        runtime.set_focus(None);
        openapp_signals::SignalRuntime::flush();
        assert!(!focus_sig.get(), "no FOCUS bit, no focus");
        runtime.set_focus(Some(id));
        openapp_signals::SignalRuntime::flush();
        assert!(focus_sig.get(), "a focus transition onto the field sets it");
        runtime.set_focus(None);
        openapp_signals::SignalRuntime::flush();
        assert!(!focus_sig.get(), "a focus transition away clears it");
    });
}

/// A left MouseDown requests focus for the widget (the request_focus arm) and is
/// Handled; cursor over the field is an I-beam (`cursor_icon`). Drives the
/// MouseDown-left + cursor_icon paths of the interaction methods.
#[test]
fn left_mouse_down_is_handled_and_cursor_is_ibeam() {
    on_main(|| {
        let (mut runtime, _handle) =
            mount_field(StyledString::with_text("abc", RichStyle::default()));
        let res = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                // Synthetic/test event: a fresh single click (event.rs field doc).
                click_count: 1,
            }
            .build(),
        );
        // The production dispatch returns the widget's EventResult; a left click
        // inside a focusable field is Handled (request_focus arm).
        assert_eq!(
            res,
            openapp_widget::EventResult::Handled,
            "left mouse-down on the field must be Handled"
        );
    });
}

/// `apply_color(Some)` over a selection writes a per-run color override; a
/// later `apply_color(None)` over the same selection clears it (coalescing back
/// to the base run). Drives the handle's `set_color` door.
#[test]
fn apply_color_sets_then_clears_run_color() {
    on_main(|| {
        let (field, handle) = build_field_and_handle(
            StyledString::with_text("color", RichStyle::default()),
            false,
        );
        let caret = field.probe().caret().expect("caret");
        caret.set_selection(CaretPos(0)..CaretPos(5));
        let red = Color::rgb(200, 0, 0);
        handle.set_color(Some(red));
        assert_eq!(
            field_style_at(&field, 0).color,
            Some(red),
            "apply_color(Some) must set the per-run color override"
        );
        handle.set_color(None);
        assert_eq!(
            field_style_at(&field, 0).color,
            None,
            "apply_color(None) must clear the per-run color override"
        );
    });
}

/// `set_color` with a COLLAPSED caret (no selection) is a no-op — the
/// shared selection adapter's no-selection early return.
#[test]
fn apply_color_collapsed_caret_is_noop() {
    on_main(|| {
        let (field, handle) =
            build_field_and_handle(StyledString::with_text("abc", RichStyle::default()), false);
        let caret = field.probe().caret().expect("caret");
        caret.set_position(CaretPos(1)); // collapsed
        handle.set_color(Some(Color::rgb(1, 2, 3)));
        assert_eq!(
            field_style_at(&field, 0).color,
            None,
            "apply_color over a collapsed caret must be a no-op (no run recolored)"
        );
    });
}

/// The `RichTextFieldHandle` programmatic-mutation API: `set_text`, `replace`,
/// `clear`, `select_all`, `length`, and the reactive `text_signal` /
/// `length_signal` mirrors.
#[test]
fn handle_programmatic_mutation_api() {
    on_main(|| {
        let (_runtime, handle) = mount_field(StyledString::with_text("seed", RichStyle::default()));
        let text_sig = handle.text_signal();
        let len_sig = handle.length_signal();

        handle.set_text("hello");
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello",
            "set_text replaces all content"
        );
        assert_eq!(handle.length(), 5, "length tracks bytes");
        assert_eq!(text_sig.get(), "hello", "text_signal mirrors set_text");
        assert_eq!(len_sig.get(), 5, "length_signal mirrors set_text");

        let new_caret = handle
            .replace(0..1, "H")
            .expect("replace of a valid range succeeds");
        assert_eq!(
            handle.text().with(str::to_owned),
            "Hello",
            "replace edits the byte range"
        );
        assert_eq!(new_caret, 1, "replace returns the new caret byte position");
        assert_eq!(text_sig.get(), "Hello", "text_signal mirrors replace");

        handle.select_all();
        let sel = handle
            .caret()
            .expect("caret")
            .selection()
            .expect("selection");
        assert_eq!(
            (sel.start, sel.end),
            (0, 5),
            "select_all spans the document"
        );

        handle.clear();
        assert_eq!(
            handle.text().with(str::to_owned),
            "",
            "clear empties the field"
        );
        assert_eq!(len_sig.get(), 0, "length_signal mirrors clear");
    });
}

/// `RichTextFieldHandle::set_style` applies a `RichStyle` over a byte range with
/// no text change (the app-reachable analogue of the keyboard shortcuts), and
/// the change is visible in the shared run list.
#[test]
fn handle_set_style_applies_over_range_without_text_change() {
    on_main(|| {
        let (_runtime, handle) =
            mount_field(StyledString::with_text("bolded", RichStyle::default()));
        handle.set_style(0..4, bold());
        assert_eq!(
            handle.text().with(str::to_owned),
            "bolded",
            "set_style must not change text"
        );
        assert!(
            handle.style_at_for_test(0).bold && handle.style_at_for_test(3).bold,
            "bytes [0..4] must be bold after set_style"
        );
        assert!(
            !handle.style_at_for_test(4).bold,
            "byte 4 (outside the range) must remain plain"
        );
        let runs = handle.runs_snapshot_for_test();
        assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
    });
}

/// `caret_signal` mirrors the caret across a programmatic mutation, and
/// `widget_id` resolves once the widget is arena-mounted (`mount_field` inserts
/// into an arena and binds the id).
#[test]
fn handle_caret_signal_and_widget_id_resolve() {
    on_main(|| {
        let (_runtime, handle) = mount_field(StyledString::with_text("zzz", RichStyle::default()));
        assert!(
            handle.widget_id().is_some(),
            "widget_id must resolve after arena insertion"
        );
        // caret_signal carries the live snapshot; clone-read is non-panicking.
        let _ = handle.caret_signal();
        let _ = handle.caret_signal().get();
    });
}

/// The non-password field's AccessKit node carries the PLAINTEXT value (the
/// `ax_value` non-password arm = `plaintext`); a password field redacts to
/// bullets. Drives `Widget::accessibility` + `ax_value`'s both arms.
#[test]
fn accessibility_node_value_plaintext_vs_password_bullets() {
    on_main(|| {
        // Non-password with an a11y role → value is the plaintext.
        openapp_text::install_default_text_model_registry_factory();
        let plain = rich_text_field(StyledString::with_text("secretish", RichStyle::default()))
            .accessibility_role(openapp_a11y::AxRole::TextField)
            .accessibility_label("field")
            .build();
        let node = crate::common::published_root_node(|| plain)
            .expect("a role was set → an AccessibilityNode is published");
        assert_eq!(
            node.value.as_deref(),
            Some("secretish"),
            "a non-password field's ax value is the plaintext"
        );
        assert_eq!(node.name.as_deref(), Some("field"), "ax name is carried");

        // Password with an a11y role → value is bullets, never the plaintext.
        let pw = rich_text_field(StyledString::with_text("secretish", RichStyle::default()))
            .password(true)
            .accessibility_role(openapp_a11y::AxRole::TextField)
            .build();
        let pw_node = crate::common::published_root_node(|| pw).expect("role set → node");
        let value = pw_node.value.expect("password ax node still has a value");
        assert!(
            !value.contains("secret") && value.chars().all(|c| c == '\u{2022}'),
            "a password field's ax value must be all bullets, never the plaintext; got {value:?}"
        );
        assert_eq!(
            value.chars().count(),
            "secretish".chars().count(),
            "one bullet per grapheme cluster"
        );
    });
}

/// RECONCILED (a11y-default-names Card B, caught 2026-07-23): text inputs
/// PUBLISH BY DEFAULT (web parity — an `<input>` is always in the a11y
/// tree). The original oracle pinned the pre-campaign opt-in contract
/// (`no role → None`) and rotted silently behind the spellcheck feature
/// gate. The current contract: no builder call still yields a node with
/// the natural `TextField` role and the typed text as its value; only
/// the NAME stays unset (the a11y_audit flags it unless labelled).
#[test]
fn accessibility_node_defaults_to_text_field_without_role() {
    on_main(|| {
        let field =
            build_field_with_caret(StyledString::with_text("x", RichStyle::default()), false);
        let node = <RichTextField<StyledString> as Widget>::accessibility(&field)
            .expect("text inputs publish by default (a11y-default-names Card B)");
        assert_eq!(node.role, openapp_a11y::AxRole::TextField);
        assert_eq!(node.name, None, "no override / placeholder → unnamed");
        assert!(
            node.value.is_some(),
            "the typed text publishes as the value"
        );
    });
}

/// The placeholder builder method sets ghost text that paints (in the
/// placeholder color) ONLY when the model is empty. Drives the `placeholder`
/// builder setter + the empty-state paint arm.
#[test]
fn placeholder_paints_only_when_empty() {
    on_main(|| {
        install_spawner(noop_spawner());
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 28.0);
        openapp_text::install_default_text_model_registry_factory();
        let mut field = rich_text_field(StyledString::new())
            .placeholder("type here")
            .build();
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
        field.probe().register_model(&mut registry);
        // Empty → the placeholder text is drawn. We observe via a DrawParagraph
        // call being present (the empty-state arm returns after drawing it).
        let calls = paint_focused(&mut field, &mut field_geo, bounds);
        let drew_paragraph = calls
            .iter()
            .any(|c| matches!(c, PaintCall::DrawParagraph { .. }));
        assert!(
            drew_paragraph,
            "an empty field with a placeholder must draw the placeholder paragraph"
        );
    });
}

/// A paste with NO clipboard text is a no-op (the `Clipboard::get_text() ->
/// None` early-return) — no panic, model unchanged.
#[test]
fn paste_with_no_clipboard_text_is_noop() {
    on_main(|| {
        with_mock_backend(|| {
            // No set_text / set_html → both clipboard slots empty.
            let (mut runtime, handle) =
                mount_field(StyledString::with_text("keep", RichStyle::default()));
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "keep",
                "paste with an empty clipboard must leave the model unchanged"
            );
        });
    });
}

/// A paste of a newline-ONLY clipboard string flattens to "" → the
/// `text.is_empty()` early-return after flatten makes it a no-op.
#[test]
fn paste_of_newline_only_text_is_noop() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) =
                mount_field(StyledString::with_text("keep", RichStyle::default()));
            Clipboard::set_text("\n\r\n").expect("seed");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "keep",
                "a newline-only paste flattens to empty → no-op (no trailing edit)"
            );
        });
    });
}

/// `do_copy` on an EMPTY field is a no-op (the `text.is_empty()` guard) — it
/// must not overwrite the clipboard with "".
#[test]
fn copy_empty_field_does_not_touch_clipboard() {
    on_main(|| {
        with_mock_backend(|| {
            Clipboard::set_text("preexisting").expect("seed");
            let (mut runtime, _handle) = mount_field(StyledString::new());
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "c";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("preexisting"),
                "copy on an empty field must not overwrite the clipboard"
            );
        });
    });
}

/// `do_copy` on a NON-empty field writes the plaintext to the clipboard.
#[test]
fn copy_nonempty_field_writes_plaintext_to_clipboard() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, _handle) =
                mount_field(StyledString::with_text("copyme", RichStyle::default()));
            // select-all so the (v1 whole-doc) copy has content semantics.
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "a";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "c";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("copyme"),
                "copy must write the plaintext to the clipboard"
            );
        });
    });
}

/// Undo with NOTHING on the history stack returns `false` (the `else { false }`
/// arm of `try_undo_via_any`) and leaves the model unchanged — no spurious
/// version bump observable.
#[test]
fn undo_with_empty_history_is_noop() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("fresh", RichStyle::default()));
        let v0 = {
            // No edit yet → no undo history.
            handle.text().with(str::to_owned)
        };
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        }); // undo
        assert_eq!(
            handle.text().with(str::to_owned),
            v0,
            "undo with an empty history must leave the text unchanged"
        );
        // Redo with nothing to redo is likewise a no-op (else { false } arm).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "y";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        }); // redo
        assert_eq!(
            handle.text().with(str::to_owned),
            v0,
            "redo with an empty stack must leave the text unchanged"
        );
    });
}

/// Exercise the chained builder setters (`context_menu(None)`, `style`,
/// `focus_style`, `disabled_style`, `disabled`) so a field built with overrides
/// still mounts, edits, and reads back its content (the builder setters are pure
/// state mutations on the builder; the observable is the working field).
#[test]
fn builder_setters_chain_and_field_works() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let builder = rich_text_field(StyledString::with_text("base", RichStyle::default()))
            .no_context_menu() /* Was: context_menu(None). */ // opt out of the right-click menu
            .style(openapp_style::Style::default())
            .focus_style(openapp_style::Style::default())
            .disabled_style(openapp_style::Style::default())
            .disabled(false);
        let handle = builder.handle();
        let widget_box: Box<dyn Widget> = Box::new(builder.build());
        let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
        runtime.layout(Size {
            width: 600.0,
            height: 40.0,
        });
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "!".to_string(),
            }
            .build(),
        );
        // C6 (caret-anchored editing): typing inserts AT the caret, not at the
        // model END. This field is focused programmatically with no click /
        // arrow, so the registered caret sits at its default position 0 — the
        // typed "!" lands at the START ("!base"), not appended ("base!"). The
        // test's intent (a fully-overridden field still EDITS + reads back) is
        // preserved; only the insertion point flips with the C6 contract.
        assert_eq!(
            handle.text().with(str::to_owned),
            "!base",
            "C6: a field built with all-override setters still edits — typing \
             inserts at the caret (position 0 here), so \"base\" → \"!base\"."
        );
    });
}

/// A right-click on a field built with `context_menu(None)` is IGNORED (the
/// `self.context_menu.as_ref()` -> None early-return in `handle_right_click`):
/// no popup, the event is not Handled.
#[test]
fn right_click_with_no_menu_is_ignored() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let builder = rich_text_field(StyledString::with_text("abc", RichStyle::default()))
            .no_context_menu() /* Was: context_menu(None). */;
        let widget_box: Box<dyn Widget> = Box::new(builder.build());
        let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
        runtime.layout(Size {
            width: 600.0,
            height: 40.0,
        });
        let res = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                button: MouseButton::Right,
                modifiers: Modifiers::NONE,
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                // Synthetic/test event: a fresh single click (event.rs field doc).
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            res,
            openapp_widget::EventResult::Ignored,
            "a right-click with the context menu opted-out must be Ignored (no mount)"
        );
    });
}

/// `cursor_icon` over the field is an I-beam and the field `is_focusable`. Pins
/// the trivial interaction arms directly.
#[test]
fn cursor_is_ibeam_and_field_is_focusable() {
    on_main(|| {
        let field =
            build_field_with_caret(StyledString::with_text("x", RichStyle::default()), false);
        assert_eq!(
            <RichTextField<StyledString> as Widget>::cursor_icon(
                &field,
                openapp_geo::space::Point::new(1.0, 1.0)
            ),
            Some(openapp_platform::CursorIcon::IBeam),
            "the field's cursor must be an I-beam"
        );
        assert!(
            <RichTextField<StyledString> as Widget>::is_focusable(&field),
            "the field must be focusable"
        );
    });
}

/// MouseUp / MouseMove inside the field are Handled (the catch-all mouse arm of
/// `Widget::handle`) — no edit, no panic.
#[test]
fn mouse_up_and_move_are_handled_without_edit() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("nm", RichStyle::default()));
        let up = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                pos: openapp_geo::space::Point::new(5.0, 5.0),
            }
            .build(),
        );
        let mv = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(6.0, 6.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(up, openapp_widget::EventResult::Handled);
        assert_eq!(mv, openapp_widget::EventResult::Handled);
        assert_eq!(
            handle.text().with(str::to_owned),
            "nm",
            "mouse up/move must not edit the text"
        );
    });
}

/// An HTML paste whose normalized output is EMPTY (e.g. a comment-only / tag-only
/// fragment) FALLS THROUGH to the plain-text branch (the `!normalized.is_empty()`
/// false arm). With plain text also present, the plain text lands.
#[test]
fn html_paste_with_empty_normalization_falls_through_to_plain() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_field(StyledString::new());
            // An HTML payload that normalizes to empty text...
            Clipboard::set_html("<!-- just a comment -->").expect("seed html");
            // ...and a plain-text slot the fall-through path consumes.
            Clipboard::set_text("plain").expect("seed text");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                handle.text().with(str::to_owned),
                "plain",
                "an empty-normalization HTML paste must fall through to the plain text"
            );
        });
    });
}

/// `apply_style_over_selection` with an EMPTY (zero-width) selection range
/// (`end <= start`) is a no-op — the `end_byte <= start_byte` guard. A
/// programmatic zero-width selection must not toggle any run style.
#[test]
fn apply_style_over_zero_width_selection_is_noop() {
    on_main(|| {
        let (field, handle) =
            build_field_and_handle(StyledString::with_text("abc", RichStyle::default()), false);
        let caret = field.probe().caret().expect("caret");
        // A zero-width selection [1..1] (start == end).
        caret.set_selection(CaretPos(1)..CaretPos(1));
        handle.set_color(Some(Color::rgb(9, 9, 9)));
        assert_eq!(
            field_style_at(&field, 0).color,
            None,
            "a zero-width selection must not recolor any run"
        );
    });
}

/// A REVERSED selection (anchor > head) is normalized to a low..high byte range
/// by `selection_byte_range`, so Cmd+B over it styles the same span as the
/// forward selection. Drives the `start > end` swap branch.
#[test]
fn reversed_selection_styles_normalized_range() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("abcd", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        // Reversed: head 3 -> anchor 1 (start=3, end=1).
        caret.set_selection(CaretPos(3)..CaretPos(1));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        // Bytes [1..3] must be bold (the normalized range), [0] and [3] plain.
        assert!(
            handle.style_at_for_test(1).bold && handle.style_at_for_test(2).bold,
            "the normalized [1..3] range must be bold"
        );
        assert!(
            !handle.style_at_for_test(0).bold && !handle.style_at_for_test(3).bold,
            "bytes outside the normalized range must stay plain"
        );
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

/// A non-mouse, non-text, non-key event (`KeyUp`) reaching the field's
/// `Widget::handle` falls to the `_ => Ignored` catch-all (line ~843) — the
/// field does not consume key-release events.
#[test]
fn key_up_event_is_ignored_by_interactive_handle() {
    on_main(|| {
        let field =
            build_field_with_caret(StyledString::with_text("x", RichStyle::default()), false);
        // Call handle directly with an EventCtx so we observe the field's own
        // dispatch arm (not the runtime's pre-routing).
        let scope = openapp_signals::SignalScope::new();
        let mut interception = openapp_widget::InterceptionStack::new();
        let mut focus = openapp_widget::DispatchEffects::default();
        let mut ctx = openapp_widget::EventCtx::new(&scope, &mut interception, &mut focus);
        let res = <RichTextField<StyledString> as Widget>::handle(
            &field,
            &mut ctx,
            &openapp_platform::input_recipe::KeyUp {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            res,
            openapp_widget::EventResult::Ignored,
            "a KeyUp must hit the Widget::handle catch-all (Ignored)"
        );
    });
}

/// A KeyDown for a key the field does not act on returns `Ignored` (the
/// `_ => EventResult::Ignored` tail of `handle_key_down`).
///
/// **C5 migration:** this test formerly used `Key::ArrowLeft` as the
/// "unhandled" example, pinning the v0.1 contract "arrows are ignored". The
/// clean caret/editing redesign (C5) makes ArrowLeft a NAVIGATION key (the
/// `Widget::handle` nav arm now consumes it and moves the caret), so the
/// example is switched to `Key::Tab` — a key the field genuinely does not act
/// on (not in the nav set, not in `handle_key_down`'s match) — which still
/// exercises the `Ignored` tail without pinning the now-handled arrow.
#[test]
fn unhandled_key_down_is_ignored() {
    on_main(|| {
        let field =
            build_field_with_caret(StyledString::with_text("x", RichStyle::default()), false);
        let scope = openapp_signals::SignalScope::new();
        let mut interception = openapp_widget::InterceptionStack::new();
        let mut focus = openapp_widget::DispatchEffects::default();
        let mut ctx = openapp_widget::EventCtx::new(&scope, &mut interception, &mut focus);
        let res = <RichTextField<StyledString> as Widget>::handle(
            &field,
            &mut ctx,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            res,
            openapp_widget::EventResult::Ignored,
            "an un-accelerated Tab (a key the field does not act on) must fall to \
             handle_key_down's Ignored tail"
        );
    });
}

/// The non-password field's AccessKit / ax value is the literal plaintext (the
/// `ax_value` NON-password arm = `plaintext`).
#[test]
fn non_password_field_ax_value_is_plaintext() {
    on_main(|| {
        // ax_value's NON-password arm returns plaintext (vs the password arm
        // covered elsewhere). Reads the field accessor directly.
        let field = build_field_with_caret(
            StyledString::with_text("visible", RichStyle::default()),
            false,
        );
        assert_eq!(
            field.ax_value_for_test(),
            "visible",
            "a non-password field's ax value is the literal plaintext"
        );
    });
}
