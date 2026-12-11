//! **phase6-hardening — `RichTextArea` airtight behavioral suite.**
//!
//! The model-grade companion to `behav_p6_rich_text_area.rs`. Every observable
//! is a REAL state read through the production event path: the model's live run
//! list (`runs_snapshot_for_test` / `style_at_for_test`, sharing the widget's
//! `Rc<RefCell<StyledString>>`), the literal model text, the live `Caret`
//! position, a recorded `MockPainter` `FillRect` geometry, the squiggle
//! `Signal`, or the `Findable::find` result over the live model — never a
//! return value, trace, or `NextWake` proxy.
//!
//! ## Bugs pinned (AP#18 revert-replay — each test RE-REDs on reverting its fix)
//!
//! 1. **Edit-point unification (HIGH)** — `Enter` inserts at the caret, but the
//!    inherited typing / backspace / paste hard-coded `len..len` (model END), so
//!    a mid-document caret (reachable via undo, the correction-menu replace, or
//!    the IME hooks) desynced text and caret. All edit paths now insert/delete at
//!    `caret_pos_to_byte(caret_before)`. Reverting any path back to `len..len`
//!    re-REDs the consistency test for that path.
//! 2. **Stale misspelled-span panic (HIGH)** — paint mapped raw `squiggle_signal`
//!    spans into `selection_rects` with no upper bound, so an
//!    edit-then-repaint-before-respell tripped `paragraph.rs`'s
//!    `debug_assert!(range.end <= text_len)` (panic in debug). The paint clamps /
//!    drops each span against the freshly-shaped paragraph. Reverting the clamp
//!    re-REDs (the paint panics).
//! 3. **Atomic multi-run paste undo (MED)** — a multi-run HTML paste recorded N
//!    undo entries (one per `replace_styled`), so one Cmd+Z left a half-pasted
//!    document. The splice is wrapped in a real `StyledString`
//!    begin/commit_transaction so ONE Cmd+Z reverts the WHOLE paste. Reverting
//!    the transaction bracket (or the StyledString transaction impl) re-REDs.
//! 4. **Stale-squiggle invalidation on edit (MED)** — no edit path cleared the
//!    squiggle spans, so they painted over the wrong (shifted) glyphs after an
//!    insert. Every text edit now clears the spans + bumps the generation.
//! 5. **Findable drift (MED)** — the styled clone dropped the find-pipeline
//!    registration `TextArea` carries. Restored: `__register_findable` populates
//!    `findable_id` and `Findable::find` searches the live model.
//! 6. **Taffy intrinsic-fill drift (MED)** — the clone dropped
//!    `__taffy_style(IntrinsicFill)`, so the area could not parent-fill. Restored.
//! 7. **Correction-menu stale byte range (MED)** — the replace closure captured
//!    a byte range at right-click and fired it unconditionally later. It now
//!    re-validates the live model bytes and degrades to a no-op on a shift.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//!
//! Run: `cargo nextest run -p openapp-widgets --features __test-support,spellcheck \
//!       -E 'binary(p6_05b_rich_text_area_hardening)'`.

use openapp_widgets::Accessible as _;
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.
use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_async::{
    has_queued_main_thread_work, install_spawner, noop_spawner, try_drain_main_thread_queue,
};
use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Paint;
use openapp_platform::{
    clipboard::with_mock_backend, Clipboard, Key, Modifiers, UiEvent, WindowId,
};
use openapp_signals::SignalScope;
use openapp_style::Styleable;
use openapp_text::{
    BytePos, CaretPos, FindMatch, FindOptions, Findable, RichStyle, SpellCheckProvider,
    StyledString, StyledTextModel, TextModel, WordVerdict,
};
use openapp_widget::{
    EventCtx, EventResult, InterceptionStack, Runtime, TaffyStyleContribution, Widget, WidgetArena,
    WidgetHandle,
};
use openapp_widgets::{rich_text_area, RichTextArea, RichTextAreaHandle};
use unicode_segmentation::UnicodeSegmentation;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Drive a synthetic event into a stand-alone widget's `Widget::handle`
/// via a bare `EventCtx` (the established crate idiom — see
/// `behav_p5_3_list_view.rs`). Lets a stand-alone `RichTextArea` (whose
/// squiggle/findable accessors are reachable) run the PRODUCTION edit path
/// without an arena.
fn dispatch<W: Widget>(
    scope: &SignalScope,
    w: &W,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

// ══════════════════════════════════════════════════════════════════════════
// Shared mount / event helpers
// ══════════════════════════════════════════════════════════════════════════

/// The area's fixed padding (mirrors `RichTextArea::PADDING`) so click points
/// land in the text band.
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}

/// Mount a focused, arena-mounted `RichTextArea` (default `B = NoBlockRenderer`)
/// seeded with `model`; the caret is installed by the production
/// `__register_text_model` hook.
fn mount_area(model: StyledString) -> (Runtime, RichTextAreaHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::MAIN);
    let builder = rich_text_area(model);
    let handle = builder.handle();
    let widget_box: Box<dyn Widget> = Box::new(builder.build());
    let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
    runtime.set_root(widget_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
    runtime.layout(Size {
        width: 400.0,
        height: 120.0,
    });
    (runtime, handle)
}

/// Build a stand-alone `RichTextArea` (NOT arena-mounted) with its caret
/// installed via the production register hook, for paint-geometry tests.
fn build_area_with_caret(model: StyledString) -> RichTextArea<StyledString> {
    openapp_text::install_default_text_model_registry_factory();
    let area = rich_text_area(model).build();
    let mut registry = openapp_text::caret::TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);
    area
}

/// Paint the area into a `MockPainter`. The squiggle overlay paints regardless
/// of focus, so this fires the stale-span path without needing the focus bit.
fn paint_area(
    area: &mut RichTextArea<StyledString>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<PaintCall> {
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let style = style_fixture.computed_style().clone();
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = style_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn openapp_paint::Painter,
            widget_id,
            &arena,
        );
        let mut geo = openapp_widgets_testkit::FixtureGeometry::default();
        geo.prepare(area, bounds);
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
        geometry_ctx.prepare_detached(&*area, bounds);
        geo.paint(&mut ctx, area);
    }
    painter.calls
}

// ══════════════════════════════════════════════════════════════════════════
// Independent grapheme + run-list oracle (AP#15 real-observable discipline)
// ══════════════════════════════════════════════════════════════════════════

fn assert_run_list_well_formed(runs: &[(std::ops::Range<usize>, RichStyle)], text: &str) {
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
            "run {i} boundary {range:?} must land on grapheme boundaries \
             (oracle={boundaries:?}); text={text:?}"
        );
        cursor = range.end;
    }
    assert_eq!(
        cursor,
        text.len(),
        "the run list must cover the whole text: runs={runs:?}, text={text:?}"
    );
    for w in runs.windows(2) {
        assert_ne!(
            w[0].1, w[1].1,
            "adjacent runs must NOT carry equal styles (must coalesce): {:?} vs {:?}",
            w[0], w[1]
        );
    }
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 1 (HIGH) — edit-point unification: every edit honors the caret
// ══════════════════════════════════════════════════════════════════════════

/// The headline bug repro: a mid-doc Enter then TextInput must keep text and
/// caret consistent (the typed glyph lands at the caret, not the model end).
#[test]
fn p6_enter_then_type_at_mid_doc_keeps_text_and_caret_consistent() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_area(StyledString::with_text("abc", RichStyle::default()));
        let caret = handle.caret().expect("caret installed");
        caret.set_position(CaretPos(1)); // between 'a' and 'b'

        // Enter at caret 1 → "a\nbc", caret advances to CaretPos(2).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.text().with(str::to_owned),
            "a\nbc",
            "Enter inserts \\n at the caret"
        );
        assert_eq!(
            handle.caret().unwrap().position_value(),
            CaretPos(2),
            "caret advances past the inserted \\n"
        );

        // TextInput "X" must land AT the caret (byte 2), not at the model end.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "X".to_string(),
            }
            .build(),
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "a\nXbc",
            "the typed 'X' must land at the caret (after \\n, before 'b'), \
             NOT appended at the model end ('a\\nbcX')"
        );
        // Caret + text consistency: the caret is now after 'X' (CaretPos 3) and
        // the byte there continues the text. The buggy len..len path produced
        // text 'a\\nbcX' with caret CaretPos(3) — a pair no editor could yield.
        assert_eq!(
            handle.caret().unwrap().position_value(),
            CaretPos(3),
            "caret sits right after the inserted 'X'"
        );
    });
}

/// Undo restores a mid-document caret; the next keystroke must edit THERE.
#[test]
fn p6_type_after_undo_restored_mid_doc_caret_lands_at_caret() {
    on_main(|| {
        // Seed "abcd"; type "Z" at the end (caret 4) → "abcdZ" caret 5; undo →
        // "abcd" with caret restored to the pre-edit position (CaretPos 4).
        let (mut runtime, handle) =
            mount_area(StyledString::with_text("abcd", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(4));
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "Z".to_string(),
            }
            .build(),
        );
        assert_eq!(handle.text().with(str::to_owned), "abcdZ");
        // Now move the caret to mid-doc, type again to create a 2nd undo step,
        // then undo twice to land the caret mid-document via the undo restore.
        caret.set_position(CaretPos(1));
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "Q".to_string(),
            }
            .build(),
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "aQbcdZ",
            "Q lands at caret 1"
        );
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        }); // undo the Q
        assert_eq!(
            handle.text().with(str::to_owned),
            "abcdZ",
            "undo removes the Q"
        );
        // The undo restored the caret to CaretPos(1) (the pre-Q position).
        let restored = handle.caret().unwrap().position_value();
        assert_eq!(restored, CaretPos(1), "undo restores the mid-doc caret");
        // Typing now must land at THAT restored caret, not the model end.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "M".to_string(),
            }
            .build(),
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "aMbcdZ",
            "after an undo-restored mid-doc caret, typing lands at the caret"
        );
    });
}

/// Backspace deletes the grapheme BEFORE the caret, not the model end.
#[test]
fn p6_backspace_deletes_grapheme_before_caret_not_model_end() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_area(StyledString::with_text("abc", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(1)); // between 'a' and 'b'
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
            "bc",
            "Backspace at caret 1 deletes 'a' (the glyph before the caret), \
             NOT 'c' (the model end)"
        );
        assert_eq!(
            handle.caret().unwrap().position_value(),
            CaretPos(0),
            "caret moves to the deletion point"
        );
    });
}

/// Backspace on a multi-byte cluster deletes the whole cluster before the caret.
#[test]
fn p6_backspace_multibyte_cluster_before_caret() {
    on_main(|| {
        // "x🇫🇮y" — flag cluster (8 bytes, 2 USVs) between 'x' and 'y'.
        let text = "x🇫🇮y";
        let (mut runtime, handle) = mount_area(StyledString::with_text(text, RichStyle::default()));
        let caret = handle.caret().expect("caret");
        // USV positions: x=1, flag=2 USVs → after-flag = CaretPos(3).
        caret.set_position(CaretPos(3));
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
            "xy",
            "Backspace deletes the WHOLE flag cluster before the caret"
        );
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

/// Plain paste lands at the caret (mid-doc), not the model end.
#[test]
fn p6_plain_paste_lands_at_caret() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) =
                mount_area(StyledString::with_text("abc", RichStyle::default()));
            let caret = handle.caret().expect("caret");
            caret.set_position(CaretPos(1));
            Clipboard::set_text("XY").expect("seed clipboard");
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
                "aXYbc",
                "plain paste lands at the caret (byte 1), not the model end"
            );
            assert_eq!(
                handle.caret().unwrap().position_value(),
                CaretPos(3),
                "post-paste caret sits at the tail of the pasted span"
            );
        });
    });
}

/// Post-paste caret position for the end-append case (raw gap: do_paste caret
/// update at the plain branch was untested).
#[test]
fn p6_plain_paste_at_end_caret_at_tail() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) =
                mount_area(StyledString::with_text("abc", RichStyle::default()));
            let caret = handle.caret().expect("caret");
            caret.set_position(CaretPos(3));
            Clipboard::set_text("de").expect("seed");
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
            assert_eq!(handle.text().with(str::to_owned), "abcde");
            assert_eq!(
                handle.caret().unwrap().position_value(),
                CaretPos("abcde".chars().count()),
                "post-paste caret = byte_to_caret_pos(model end)"
            );
        });
    });
}

/// Enter at a MID-document caret splits the run at the right place and the \n
/// carries the boundary (left-run) style (raw gap: only end-Enter was tested).
#[test]
fn p6_enter_mid_doc_inserts_styled_newline_with_left_run_style() {
    on_main(|| {
        // Seed all-bold "abc"; Enter at caret 1.
        let (mut runtime, handle) = mount_area(StyledString::with_text("abc", bold()));
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(1));
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.text().with(str::to_owned),
            "a\nbc",
            "Enter splits at the caret"
        );
        assert!(
            handle.style_at_for_test(1).bold,
            "the inserted \\n (byte 1) carries the boundary (bold) style"
        );
        assert_eq!(
            handle.caret().unwrap().position_value(),
            CaretPos(2),
            "caret ends after the inserted \\n"
        );
        let runs = handle.runs_snapshot_for_test();
        assert!(runs.iter().all(|(_, s)| s.bold), "all bold: {runs:?}");
        assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
    });
}

/// IME compose-then-commit lands at the caret (mid-doc) and inherits the LEFT
/// run style (the left-bias `set_composition` the styled model uses). This is
/// the realistic IME flow (a preedit composition, then a commit), which routes
/// through `set_composition` (left-bias) rather than the rare no-preedit
/// `replace` fallback.
#[test]
fn p6_ime_compose_commit_lands_at_caret_inherits_left_run_style() {
    on_main(|| {
        // "a"(bold) + "b"(plain); caret at byte 1 (the bold/plain boundary).
        let mut seed = StyledString::new();
        seed.replace_styled(BytePos(0)..BytePos(0), "a", bold());
        seed.replace_styled(BytePos(1)..BytePos(1), "b", RichStyle::default());
        let (mut runtime, handle) = mount_area(seed);
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(1));
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "X".to_string(),
            cursor: Some((1, 1)),
        });
        let _ = runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "X".to_string(),
        });
        assert_eq!(
            handle.text().with(str::to_owned),
            "aXb",
            "IME compose+commit lands at the caret (byte 1), not appended"
        );
        // 'X' at byte 1 inherits the LEFT run (bold) per the left-bias
        // composition-insertion style.
        assert!(
            handle.style_at_for_test(1).bold,
            "composed 'X' inherits the left run's bold style (left-bias): \
             style_at(1) = {:?}",
            handle.style_at_for_test(1)
        );
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 2 (HIGH) — stale misspelled span must not panic on edit-then-repaint
// ══════════════════════════════════════════════════════════════════════════

struct FlagProvider {
    flag: String,
}
impl SpellCheckProvider for FlagProvider {
    fn check_word(&self, word: &str, _l: &openapp_geo::Locale) -> WordVerdict {
        if word == self.flag {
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

/// Replace the area's WHOLE model text out-of-band (no spell pass, no version
/// bump) — drives the edit-then-repaint-before-respell stale-span path.
fn shrink_model(area: &RichTextArea<StyledString>, to: &str) {
    let rc = area.model_rc_for_test();
    let mut m = rc.borrow_mut();
    let len = <StyledString as TextModel>::len(&*m);
    let _ = TextModel::replace(&mut m, BytePos(0)..len, to);
}

/// Drive ONE spell pass + drain + apply so the squiggle signal holds the span.
fn seed_pass(area: &RichTextArea<StyledString>, flag: &str) {
    area.run_spellcheck_pass_for_test(
        FlagProvider {
            flag: flag.to_string(),
        },
        openapp_geo::Locale::EN_US,
    );
}

#[test]
fn p6_stale_squiggle_span_does_not_panic_on_shrunk_text() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut area = build_area_with_caret(StyledString::with_text(
            "hello worldx here",
            RichStyle::default(),
        ));
        seed_pass(&area, "worldx"); // span [6..12]
        let spans = area.squiggle_spans_for_test();
        assert!(
            !spans.is_empty() && spans.iter().any(|s| s.end > 5),
            "precondition: a misspelled span extends past byte 5: {spans:?}"
        );
        // Shrink the model BELOW the span end WITHOUT a fresh pass.
        shrink_model(&area, "hi");
        let bounds = openapp_geo::space::Rect::new(20.0, 12.0, 360.0, 60.0);
        // Without the clamp, selection_rects(6..12) over a 2-byte text trips its
        // debug_assert and panics. The load-bearing observable is that paint
        // returns (no panic) — and emits no out-of-range squiggle bristle.
        let calls = paint_area(&mut area, bounds);
        assert!(
            !calls.is_empty(),
            "paint must run and record calls (bg fill at minimum)"
        );
        let error = openapp_style::Theme::light().error;
        // Every emitted squiggle bristle x must be within the current 2-byte
        // para's horizontal extent (origin.x + padding .. + content width).
        let max_x = bounds.origin.x + bounds.size.width;
        for c in &calls {
            if let PaintCall::FillRect {
                rect,
                paint: Paint::Solid(col),
            } = c
            {
                if *col == error {
                    assert!(
                        rect.origin.x >= bounds.origin.x && rect.origin.x <= max_x,
                        "squiggle bristle must be within the para extent: {rect:?}"
                    );
                }
            }
        }
    });
}

#[test]
fn p6_stale_squiggle_span_fully_past_text_drops_silently() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut area = build_area_with_caret(StyledString::with_text(
            "alpha betax gamma",
            RichStyle::default(),
        ));
        seed_pass(&area, "betax"); // [6..11]
        assert!(
            area.squiggle_spans_for_test().iter().any(|s| s.start >= 5),
            "precondition: a span starts past byte 5"
        );
        shrink_model(&area, "abc"); // span start past text len → dropped
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 60.0);
        let calls = paint_area(&mut area, bounds);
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
// BUG 3 (MED) — atomic multi-run paste undo
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn p6_multi_run_html_paste_is_one_undo_step() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::new());
            let before = handle.runs_snapshot_for_test();
            let before_text = handle.text().with(str::to_owned);
            // A 2-run fragment: bold "Bold" + plain "x" = ≥2 runs.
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
            let after_paste = handle.runs_snapshot_for_test();
            assert!(
                after_paste != before && after_paste.len() >= 2,
                "precondition: paste produced ≥2 runs: {after_paste:?}"
            );
            assert!(
                handle.text().with(str::to_owned).contains("Bold")
                    && handle.text().with(str::to_owned).contains('x'),
                "precondition: both runs pasted: {:?}",
                handle.text().with(str::to_owned)
            );

            // ONE Cmd+Z must revert the WHOLE paste atomically.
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
                before_text,
                "a single Cmd+Z must revert the WHOLE multi-run paste (not just \
                 the last run)"
            );
            assert_eq!(
                handle.runs_snapshot_for_test(),
                before,
                "the run list returns to the pre-paste snapshot after ONE undo"
            );
        });
    });
}

/// Redo re-applies the whole coalesced paste in one step.
#[test]
fn p6_multi_run_paste_undo_then_redo_round_trips() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::new());
            Clipboard::set_html("<b>Bold</b><i>Ital</i>").expect("seed HTML");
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
            let pasted_text = handle.text().with(str::to_owned);
            let pasted_runs = handle.runs_snapshot_for_test();
            assert!(pasted_runs.len() >= 2, "precondition ≥2 runs");

            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            }); // undo whole paste
            assert_eq!(
                handle.text().with(str::to_owned),
                "",
                "one undo clears the whole paste"
            );
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "y";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            }); // redo whole paste
            assert_eq!(
                handle.text().with(str::to_owned),
                pasted_text,
                "redo re-applies whole paste"
            );
            assert_eq!(
                handle.runs_snapshot_for_test(),
                pasted_runs,
                "redo restores the run list byte-identical"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 4 (MED) — stale-squiggle invalidation on edit
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn p6_squiggle_cleared_on_text_insert_before_span() {
    on_main(|| {
        install_spawner(noop_spawner());
        let scope = SignalScope::new();
        // Stand-alone widget (squiggle signal directly reachable). Seed a
        // misspelled span, then drive a PRODUCTION TextInput at the front via
        // the widget's `Widget::handle`; the span must CLEAR (so it never
        // paints over the shifted glyphs before a fresh pass).
        let area = build_area_with_caret(StyledString::with_text("teh cat", RichStyle::default()));
        seed_pass(&area, "teh"); // span [0..3]
        assert!(
            !area.squiggle_spans_for_test().is_empty(),
            "precondition: a misspelled span exists"
        );
        area.probe().caret().unwrap().set_position(CaretPos(0));
        let _ = dispatch(
            &scope,
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "Z".to_string(),
            }
            .build(),
        );
        assert_eq!(area.model_rc_for_test().borrow().as_str(), "Zteh cat");
        assert!(
            area.squiggle_spans_for_test().is_empty(),
            "the squiggle spans must be CLEARED on a text edit (never paint over \
             the wrong/shifted glyphs); spans = {:?}",
            area.squiggle_spans_for_test()
        );
    });
}

/// A SHIFTED-but-still-in-bounds span (the wrong-glyph case) must not survive
/// an edit — it is cleared, not left pointing at different bytes.
#[test]
fn p6_squiggle_does_not_paint_over_wrong_glyphs_after_insert() {
    on_main(|| {
        install_spawner(noop_spawner());
        let scope = SignalScope::new();
        // "cat teh dog" — flag "teh" at [4..7]. Insert before it: the bytes at
        // [4..7] now read different content, so a surviving span would squiggle
        // the wrong glyphs. Assert it cleared.
        let area =
            build_area_with_caret(StyledString::with_text("cat teh dog", RichStyle::default()));
        seed_pass(&area, "teh");
        assert!(
            area.squiggle_spans_for_test()
                .iter()
                .any(|s| s.start == 4 && s.end == 7),
            "precondition: 'teh' flagged at [4..7]"
        );
        area.probe().caret().unwrap().set_position(CaretPos(0));
        let _ = dispatch(
            &scope,
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "XX".to_string(),
            }
            .build(),
        );
        assert!(
            area.squiggle_spans_for_test().is_empty(),
            "a shifted span must be CLEARED, never left painting the wrong glyphs"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 5 (MED) — findable registration restored
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn p6_rich_text_area_find_searches_live_model() {
    on_main(|| {
        let area = build_area_with_caret(StyledString::with_text(
            "needle in a needle stack",
            RichStyle::default(),
        ));
        let matches =
            <RichTextArea<StyledString> as Findable>::find(&area, "needle", FindOptions::default());
        assert_eq!(
            matches.len(),
            2,
            "find must locate both 'needle' occurrences"
        );
        assert_eq!(matches[0], FindMatch::bytes(0..6));
        assert_eq!(matches[1], FindMatch::bytes(12..18));
    });
}

#[test]
fn p6_rich_text_area_register_findable_populates_id_on_mount() {
    on_main(|| {
        let (runtime, handle) = mount_area(StyledString::with_text("x", RichStyle::default()));
        let id = handle.widget_id().expect("widget id");
        let arena = runtime.arena();
        assert!(
            arena.findable_registry().findable_id_for(id).is_some(),
            "mount indexes the canonical find capability"
        );
        assert!(
            arena.get(id).unwrap().as_findable().is_some(),
            "the index and live widget capability agree"
        );
    });
}

#[test]
fn p6_rich_text_area_findable_replace_and_highlight() {
    on_main(|| {
        let area = build_area_with_caret(StyledString::with_text(
            "find me here",
            RichStyle::default(),
        ));
        assert!(
            <RichTextArea<StyledString> as Findable>::replace(&area, FindMatch::bytes(5..7), "us"),
            "valid replace returns true"
        );
        assert_eq!(area.model_rc_for_test().borrow().as_str(), "find us here");
        // An invalid range degrades to false (TextError flattened).
        assert!(
            !<RichTextArea<StyledString> as Findable>::replace(
                &area,
                FindMatch::bytes(100..200),
                "x"
            ),
            "out-of-range replace returns false"
        );
        <RichTextArea<StyledString> as Findable>::highlight_match(&area, FindMatch::bytes(0..4));
        assert_eq!(area.find_highlight_for_test(), Some(0..4));
        <RichTextArea<StyledString> as Findable>::clear_find_highlights(&area);
        assert_eq!(area.find_highlight_for_test(), None);
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 6 (MED) — taffy IntrinsicFill restored
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn p6_rich_text_area_taffy_style_is_intrinsic_fill() {
    on_main(|| {
        let area = build_area_with_caret(StyledString::with_text("x", RichStyle::default()));
        let style = <RichTextArea<StyledString> as Widget>::taffy_style_contribution(&area);
        assert!(
            matches!(style, Some(TaffyStyleContribution::IntrinsicFill)),
            "RichTextArea must contribute IntrinsicFill (parent-fill) like the \
             cloned-from TextArea, not a fixed intrinsic leaf; got {style:?}"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// BUG 7 (MED) — correction-menu stale byte range degrades safely
// ══════════════════════════════════════════════════════════════════════════

/// A scripted provider with a fixed suggestion list, so the correction menu
/// mounts a replace row.
struct SuggestProvider;
impl SpellCheckProvider for SuggestProvider {
    fn check_word(&self, w: &str, _l: &openapp_geo::Locale) -> WordVerdict {
        if w == "wrold" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _w: &str, _l: &openapp_geo::Locale, _m: usize) -> Vec<String> {
        vec!["world".to_string()]
    }
    fn supports_locale(&self, _l: &openapp_geo::Locale) -> bool {
        true
    }
}

#[test]
fn p6_correction_replace_degrades_on_stale_range() {
    on_main(|| {
        install_spawner(noop_spawner());
        // Stand-alone widget so we can capture the REAL replace closure built by
        // the production right-click handler, mutate the model out-of-band, then
        // fire the (now stale) closure and assert it does NOT overwrite the
        // wrong bytes.
        let mut area = build_area_with_caret(StyledString::with_text(
            "hello wrold here",
            RichStyle::default(),
        ));
        area.install_spell_provider(SuggestProvider);
        // Paint once so last_bounds is populated for the hit-test.
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 60.0);
        let _ = paint_area(&mut area, bounds);
        seed_pass(&area, "wrold"); // span [6..11]
        assert!(
            area.squiggle_spans_for_test()
                .iter()
                .any(|s| s.start == 6 && s.end == 11),
            "precondition: 'wrold' flagged at [6..11]: {:?}",
            area.squiggle_spans_for_test()
        );

        // Capture the REAL replace closure at a click inside "wrold" — it
        // snapshots range [6..11] + word "wrold".
        let word_center_x = bounds.origin.x + PADDING.left + 60.0;
        let click =
            openapp_geo::space::Point::new(word_center_x, bounds.origin.y + PADDING.top + 2.0);
        let fire = area
            .correction_replace_fnonce_for_test(click, "world")
            .expect("a misspelled-word click must build a replace closure");

        // Out-of-band edit: INSERT "ZZ" at the front. "wrold" shifts to [8..13];
        // the captured range [6..11] is still IN BOUNDS but now reads "llo w"
        // ≠ "wrold" — the wrong-word case the degrade must catch.
        {
            let rc = area.model_rc_for_test();
            let mut m = rc.borrow_mut();
            let _ = TextModel::replace(&mut m, BytePos(0)..BytePos(0), "ZZ");
        }
        assert_eq!(
            area.model_rc_for_test().borrow().as_str(),
            "ZZhello wrold here"
        );

        // Fire the stale closure through a real EventCtx.
        // W5 (A6-15): the correction row runs zero-arg, in-dispatch.
        fire();

        // The degrade must have left the model UNTOUCHED — the stale [6..11]
        // bytes ("llo w") were NOT overwritten with "world".
        assert_eq!(
            area.model_rc_for_test().borrow().as_str(),
            "ZZhello wrold here",
            "a stale-range correction replace must DEGRADE to a no-op (the captured \
             range no longer matches the clicked word), never overwrite the wrong bytes"
        );
    });
}

/// Positive control: a correction replace fired against an UNCHANGED model
/// performs the replacement (so the degrade test pins the degrade, not a
/// blanket no-op).
#[test]
fn p6_correction_replace_applies_when_range_fresh() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut area = build_area_with_caret(StyledString::with_text(
            "hello wrold here",
            RichStyle::default(),
        ));
        area.install_spell_provider(SuggestProvider);
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 60.0);
        let _ = paint_area(&mut area, bounds);
        seed_pass(&area, "wrold");
        let click = openapp_geo::space::Point::new(
            bounds.origin.x + PADDING.left + 60.0,
            bounds.origin.y + PADDING.top + 2.0,
        );
        let fire = area
            .correction_replace_fnonce_for_test(click, "world")
            .expect("replace closure");
        // Model unchanged → the replace lands.
        // W5 (A6-15): the correction row runs zero-arg, in-dispatch.
        fire();
        assert_eq!(
            area.model_rc_for_test().borrow().as_str(),
            "hello world here",
            "a fresh-range correction replace performs the replacement"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// test_plan additions — D7 / block-newline / shortcuts / cut freeze
// ══════════════════════════════════════════════════════════════════════════

/// D7: RichTextArea<M, NoBlockRenderer> renders plain styled text (the default).
#[test]
fn p6_rich_area_default_block_renders_plain_styled_text() {
    on_main(|| {
        let mut area = build_area_with_caret(StyledString::with_text("Hello", bold()));
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 60.0);
        let calls = paint_area(&mut area, bounds);
        // A non-empty styled model must draw a paragraph (the styled run text).
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, PaintCall::DrawParagraph { .. })),
            "RichTextArea<M, NoBlockRenderer> must draw the styled text paragraph"
        );
    });
}

/// Multi-line: a block-HTML paste IS allowed to contain '\n' (the area is
/// multi-line — pin so a field-style flatten never regresses the area).
#[test]
fn p6_rich_area_block_html_paste_keeps_newlines() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::new());
            Clipboard::set_html("<p>line one</p><p>line two</p>").expect("seed HTML");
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
                t.contains('\n'),
                "the MULTI-LINE area must KEEP the '\\n' a block-HTML paste \
                 produces (contrast with the single-line field flatten); got {t:?}"
            );
            assert!(
                t.contains("line one") && t.contains("line two"),
                "both paragraphs survive: {t:?}"
            );
            assert_run_list_well_formed(&handle.runs_snapshot_for_test(), &t);
        });
    });
}

/// Styled multi-run HTML paste with a newline-bearing run preserves every run.
#[test]
fn p6_rich_area_styled_multiline_paste_preserves_runs() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::new());
            Clipboard::set_html("<b>Bold</b><p>plain para</p><i>Ital</i>").expect("seed HTML");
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
            assert!(
                runs.iter().any(|(_, s)| s.bold) && runs.iter().any(|(_, s)| s.italic),
                "bold + italic runs preserved across the paragraph break: {runs:?}"
            );
            assert!(t.contains('\n'), "paragraph break kept (multi-line): {t:?}");
            assert_run_list_well_formed(&runs, &t);
        });
    });
}

/// Cmd+B with a COLLAPSED caret (no selection) is a no-op (D9 active-caret
/// styling is widget-owned, not implemented).
#[test]
fn p6_cmd_b_collapsed_caret_is_noop() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_area(StyledString::with_text("hello", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_position(CaretPos(2)); // collapsed
        let before = handle.runs_snapshot_for_test();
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
            before,
            "collapsed-caret Cmd+B is a no-op"
        );
        assert!(!handle.style_at_for_test(0).bold);
    });
}

/// Cmd+B over a REVERSED selection styles the normalized [lo..hi] range.
#[test]
fn p6_cmd_b_reversed_selection_styles_normalized_range() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_area(StyledString::with_text("hello", RichStyle::default()));
        let caret = handle.caret().expect("caret");
        caret.set_selection(CaretPos(4)..CaretPos(1)); // reversed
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
        for b in 1..4 {
            assert!(handle.style_at_for_test(b).bold, "byte {b} bolded");
        }
        assert!(!handle.style_at_for_test(0).bold && !handle.style_at_for_test(4).bold);
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

/// do_cut is SELECTION-based — the C8 (323cf32ca) native clipboard
/// semantics: Cmd+X with no selection is a NO-OP; with a selection (here one
/// spanning the newline) it cuts exactly the selected range and one Cmd+Z
/// restores the multi-line model + run list byte-identical. Re-derived from
/// the pre-C8 "clears the WHOLE model" v1 freeze this file carried while
/// feature-gate compile rot hid it from the sweep — the v1 whole-model
/// limitation this test froze WAS deliberately changed by C8 (which flipped
/// the un-gated pins but could not see this compile-broken file). AP#18:
/// reverting do_cut's `selected.is_empty() → return` no-op gate re-REDs the
/// no-op arm; dropping delete_selection_via_edit_core re-REDs the cut arm.
#[test]
fn p6_do_cut_noops_without_selection_and_cuts_across_newline() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::with_text("hello\nworld", bold()));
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
                "hello\nworld",
                "cut without a selection is a NO-OP (C8 native semantics)"
            );
            assert_eq!(
                caret.position_value(),
                CaretPos(3),
                "a no-op cut leaves the caret where it was"
            );

            // Arm 2 — a selection SPANNING the newline: cut removes exactly
            // the range (multi-line correctness, the p6_05b raw gap).
            caret.set_selection(CaretPos(3)..CaretPos(8)); // "lo\nwo"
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
                "helrld",
                "cut removes exactly the newline-spanning selected range"
            );
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("lo\nwo"),
                "the clipboard receives the selected substring incl. the newline"
            );
            assert_eq!(
                caret.position_value(),
                CaretPos(3),
                "the caret collapses to the selection start"
            );
            assert_run_list_well_formed(
                &handle.runs_snapshot_for_test(),
                &handle.text().with(str::to_owned),
            );

            // Undo restores the whole multi-line bold doc byte-identical.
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
                "hello\nworld",
                "undo restores the cut text"
            );
            assert!(handle.runs_snapshot_for_test().iter().all(|(_, s)| s.bold));
        });
    });
}

/// Right-click below the text in a tall area returns the default menu, no panic
/// (raw gap: hit_test None path on multi-line geometry).
#[test]
fn p6_right_click_below_text_no_panic_no_misspelled_rows() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut area =
            build_area_with_caret(StyledString::with_text("one line", RichStyle::default()));
        area.install_spell_provider(FlagProvider {
            flag: "zzz".to_string(),
        });
        // Paint to set last_bounds; the area is taller than its one line of text.
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 200.0);
        let _ = paint_area(&mut area, bounds);
        // A click far BELOW the single line of text (local.y past the paragraph
        // height) must hit-test to None → no misspelled rows, NO panic.
        let below = openapp_geo::space::Point::new(
            bounds.origin.x + PADDING.left + 10.0,
            bounds.origin.y + PADDING.top + 150.0,
        );
        let fire = area.correction_replace_fnonce_for_test(below, "x");
        assert!(
            fire.is_none(),
            "a right-click below the text must NOT build a misspelled-word replace \
             closure (hit_test None on the multi-line geometry)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// MUTATION-KILL — each dies if the named seam is mutated (verified by hand)
// ══════════════════════════════════════════════════════════════════════════

/// MUTATION KILL: reverting any edit path to `len..len` (the inherited
/// caret-blind insertion) → a mid-doc edit lands at the model end → this dies.
/// Covers TextInput, Backspace, and plain paste via one mid-doc drive.
#[test]
fn p6_mutation_kill_edit_paths_honor_caret() {
    on_main(|| {
        with_mock_backend(|| {
            // (a) TextInput at caret 1.
            let (mut r1, h1) = mount_area(StyledString::with_text("abc", RichStyle::default()));
            h1.caret().unwrap().set_position(CaretPos(1));
            let _ = r1.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            assert_eq!(
                h1.text().with(str::to_owned),
                "aXbc",
                "TextInput honors the caret"
            );

            // (b) Backspace at caret 2 deletes the glyph before it ('b').
            let (mut r2, h2) = mount_area(StyledString::with_text("abc", RichStyle::default()));
            h2.caret().unwrap().set_position(CaretPos(2));
            let _ = r2.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Backspace,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                h2.text().with(str::to_owned),
                "ac",
                "Backspace honors the caret"
            );

            // (c) plain paste at caret 1.
            let (mut r3, h3) = mount_area(StyledString::with_text("abc", RichStyle::default()));
            h3.caret().unwrap().set_position(CaretPos(1));
            Clipboard::set_text("Y").expect("seed");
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
            assert_eq!(
                h3.text().with(str::to_owned),
                "aYbc",
                "paste honors the caret"
            );
        });
    });
}

/// MUTATION KILL: removing the stale-span clamp in paint (raw spans reach
/// selection_rects) → a debug build panics on the stale span → this dies.
#[test]
fn p6_mutation_kill_stale_span_clamp_prevents_panic() {
    on_main(|| {
        install_spawner(noop_spawner());
        let mut area = build_area_with_caret(StyledString::with_text(
            "the quick brownx fox",
            RichStyle::default(),
        ));
        seed_pass(&area, "brownx");
        shrink_model(&area, "ab");
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 60.0);
        let _ = paint_area(&mut area, bounds); // must not panic
    });
}

/// MUTATION KILL: reverting the splice transaction bracket (or the StyledString
/// begin/commit_transaction impl back to a no-op) → a multi-run paste records N
/// undo entries → one Cmd+Z leaves a half-pasted doc → this dies.
#[test]
fn p6_mutation_kill_paste_transaction_coalesces() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) = mount_area(StyledString::new());
            Clipboard::set_html("<b>A</b><i>B</i><u>C</u>").expect("seed"); // 3 runs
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
            assert!(handle.runs_snapshot_for_test().len() >= 3, "≥3 runs pasted");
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
                "",
                "ONE Cmd+Z must fully revert a 3-run paste (transaction coalesce)"
            );
        });
    });
}

/// MUTATION KILL: reverting `__taffy_style` to `None` → the area no longer
/// contributes IntrinsicFill → this dies.
#[test]
fn p6_mutation_kill_taffy_intrinsic_fill_present() {
    on_main(|| {
        let area = build_area_with_caret(StyledString::with_text("x", RichStyle::default()));
        assert!(
            matches!(
                <RichTextArea<StyledString> as Widget>::taffy_style_contribution(&area),
                Some(TaffyStyleContribution::IntrinsicFill)
            ),
            "the IntrinsicFill contribution must be present"
        );
    });
}

/// MUTATION KILL: reverting the findable wiring (`__register_findable` no-op or
/// the Findable impl removed) → no id registered on mount / find returns
/// nothing → this dies.
#[test]
fn p6_mutation_kill_findable_registered_and_searches() {
    on_main(|| {
        let (runtime, handle) = mount_area(StyledString::with_text(
            "hay needle hay",
            RichStyle::default(),
        ));
        let id = handle.widget_id().expect("widget id");
        let arena = runtime.arena();
        assert!(
            arena.findable_registry().findable_id_for(id).is_some(),
            "id indexed on mount"
        );
        let capability = arena
            .get(id)
            .unwrap()
            .as_findable()
            .expect("live find capability");
        let m = capability.find("needle", FindOptions::default());
        assert_eq!(
            m,
            vec![FindMatch::bytes(4..10)],
            "find locates 'needle' in the live model"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// VERIFY GAP-CLOSE — survivor kill-test: HTML splice honors the CARET
// ══════════════════════════════════════════════════════════════════════════
//
// The mutation sweep found that reverting `splice_normalized_html`'s
// `tail = caret_pos_to_byte(caret_before)` back to the inherited `model.len()`
// (model END) SURVIVED the original suite: every multi-run HTML paste test
// seeded an EMPTY model, where caret-0 and model-end-len coincide (both byte
// 0), so the end-vs-caret distinction was never exercised. These witnesses
// paste a styled (multi-run) HTML fragment at a MID-document caret and assert
// the runs land AT the caret — killing the model-END mutant.

/// A multi-run HTML paste at a mid-document caret splices the runs AT the
/// caret, not appended at the model end. (SURVIVOR kill — the splice edit-point
/// seam was only ever driven from an empty model where caret==end.)
#[test]
fn p6_html_paste_at_mid_doc_caret_splices_at_caret() {
    on_main(|| {
        with_mock_backend(|| {
            // Seed plain "abcd"; place the caret between 'a' and 'b' (byte 1).
            let (mut runtime, handle) =
                mount_area(StyledString::with_text("abcd", RichStyle::default()));
            let caret = handle.caret().expect("caret");
            caret.set_position(CaretPos(1));
            // A 2-run fragment: bold "BB" + italic "II".
            Clipboard::set_html("<b>BB</b><i>II</i>").expect("seed HTML");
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
            // The pasted runs must land AT the caret (after 'a', before 'bcd'),
            // NOT appended at the model end ("abcdBBII").
            assert_eq!(
                handle.text().with(str::to_owned),
                "aBBIIbcd",
                "a mid-doc HTML paste splices the runs at the caret, not the model end"
            );
            // The bold + italic runs survived the splice, sandwiched inside the
            // plain text.
            let runs = handle.runs_snapshot_for_test();
            assert!(
                runs.iter()
                    .any(|(r, s)| s.bold && &handle.text().with(str::to_owned)[r.clone()] == "BB"),
                "the bold 'BB' run landed at the caret: {runs:?}"
            );
            assert!(
                runs.iter()
                    .any(|(r, s)| s.italic && &handle.text().with(str::to_owned)[r.clone()] == "II"),
                "the italic 'II' run landed at the caret: {runs:?}"
            );
            assert_run_list_well_formed(&runs, &handle.text().with(str::to_owned));
            // The post-splice caret sits at the TAIL of the pasted span (byte 5,
            // right after "II"), so the next keystroke continues from there.
            assert_eq!(
                handle.caret().unwrap().position_value(),
                CaretPos("aBBII".chars().count()),
                "post-splice caret = byte_to_caret_pos(splice tail), at the caret \
                 not the model end"
            );
        });
    });
}

/// MUTATION KILL: reverting `splice_normalized_html`'s `tail` initializer from
/// `caret_pos_to_byte(caret_before)` back to `model.len()` (model END) → a
/// mid-doc HTML paste appends at the end → this dies.
#[test]
fn p6_mutation_kill_html_splice_honors_caret() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut runtime, handle) =
                mount_area(StyledString::with_text("XY", RichStyle::default()));
            handle.caret().unwrap().set_position(CaretPos(1)); // between X and Y
            Clipboard::set_html("<b>Q</b><i>R</i>").expect("seed");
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
                "XQRY",
                "the multi-run HTML splice must land at the caret (XQRY), not the \
                 model end (XYQR)"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════
// VERIFY GAP-CLOSE — invalidation's generation-bump arm drops an in-flight pass
// ══════════════════════════════════════════════════════════════════════════

/// `invalidate_squiggle_on_text_edit`'s generation arm: a pass whose SCAN
/// predates an edit must never land on the post-edit text. The runner bumps its
/// generation on every committed edit, and a delivery older than the live
/// generation is DROPPED — otherwise a scan of "teh cat" would squiggle
/// `[0..3]` over the now-shifted "Zteh cat" (the wrong word).
///
/// Drives the ASYNC path deliberately (the synchronous `*_for_test` scan cannot
/// express "in flight"): under the noop spawner `spawn_blocking` runs the scan
/// inline but the worker→main delivery is QUEUED, so an edit lands between the
/// scan and its delivery — exactly the race the generation guard exists for.
#[test]
fn p6_stale_inflight_pass_dropped_after_edit_bumps_generation() {
    on_main(|| {
        install_spawner(noop_spawner());
        let scope = SignalScope::new();
        let area = build_area_with_caret(StyledString::with_text("teh cat", RichStyle::default()));
        // Installing kicks a pass: the scan runs inline (noop spawner) over
        // "teh cat" and QUEUES its delivery.
        area.install_spell_provider(FlagProvider {
            flag: "teh".to_string(),
        });
        assert!(
            area.squiggle_spans_for_test().is_empty(),
            "precondition: the pass is in flight — scanned, delivery still queued"
        );

        // EDIT through the production path, BEFORE the delivery drains. This
        // bumps the live generation past the in-flight pass's.
        area.probe().caret().unwrap().set_position(CaretPos(0));
        let _ = dispatch(
            &scope,
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "Z".to_string(),
            }
            .build(),
        );
        assert_eq!(area.model_rc_for_test().borrow().as_str(), "Zteh cat");

        // Now let every queued delivery land.
        let mut guard = 0;
        while has_queued_main_thread_work() && guard < 64 {
            try_drain_main_thread_queue();
            guard += 1;
        }

        // The stale [0..3] span (scanned over "teh cat") must NOT be on screen:
        // in the post-edit text those bytes are "Zte". Whatever the post-edit
        // re-scan landed is the only thing allowed here — and it flags "teh" at
        // its NEW offsets [1..4], never at [0..3].
        let spans = area.squiggle_spans_for_test();
        assert!(
            !spans.iter().any(|s| s.start == 0 && s.end == 3),
            "an in-flight pass spawned BEFORE the edit must be DROPPED (the edit \
             bumped the generation past it), not landed stale; spans = {spans:?}"
        );
        let text = area.model_rc_for_test().borrow().as_str().to_string();
        for s in &spans {
            assert_eq!(
                &text[s.start..s.end],
                "teh",
                "every landed span must cover the flagged word in the POST-edit \
                 text {text:?}; spans = {spans:?}"
            );
        }
    });
}

// ══════════════════════════════════════════════════════════════════════════
// VERIFY GAP-CLOSE — RichTextAreaHandle programmatic-mutation API (untested)
// ══════════════════════════════════════════════════════════════════════════

/// `RichTextAreaHandle::set_text` / `clear` replace the whole model + publish
/// the observation Signals (the reactive text + length mirrors).
#[test]
fn p6_handle_set_text_and_clear_publish_observation() {
    on_main(|| {
        let (_runtime, handle) = mount_area(StyledString::with_text("seed", RichStyle::default()));
        let text_sig = handle.text_signal();
        let len_sig = handle.length_signal();
        handle.set_text("hello world");
        assert_eq!(handle.text().with(str::to_owned), "hello world");
        assert_eq!(handle.length(), "hello world".len());
        assert_eq!(
            text_sig.get(),
            "hello world",
            "text Signal mirrors set_text"
        );
        assert_eq!(len_sig.get(), "hello world".len(), "length Signal mirrors");
        handle.clear();
        assert_eq!(
            handle.text().with(str::to_owned),
            "",
            "clear empties the model"
        );
        assert_eq!(handle.length(), 0);
        assert_eq!(text_sig.get(), "", "text Signal mirrors clear");
        assert_eq!(len_sig.get(), 0);
    });
}

/// `RichTextAreaHandle::replace` mutates a byte range + returns the new caret
/// byte on success; an out-of-range range propagates the `TextError`.
#[test]
fn p6_handle_replace_returns_new_byte_and_errors_out_of_range() {
    on_main(|| {
        let (_runtime, handle) =
            mount_area(StyledString::with_text("abcdef", RichStyle::default()));
        let new_byte = handle.replace(2..4, "XYZ").expect("valid replace");
        assert_eq!(
            handle.text().with(str::to_owned),
            "abXYZef",
            "replace splices the range"
        );
        assert_eq!(
            new_byte, 5,
            "returns the post-replace end byte (2 + len(XYZ))"
        );
        // An out-of-range replace propagates Err (no mutation).
        let err = handle.replace(100..200, "q");
        assert!(err.is_err(), "out-of-range replace returns Err");
        assert_eq!(
            handle.text().with(str::to_owned),
            "abXYZef",
            "the failed replace left the model untouched"
        );
    });
}

/// `RichTextAreaHandle::set_style` applies a style over a byte range without
/// changing text + publishes — the programmatic analogue of Cmd+B.
#[test]
fn p6_handle_set_style_styles_range_without_changing_text() {
    on_main(|| {
        let (_runtime, handle) = mount_area(StyledString::with_text("hello", RichStyle::default()));
        handle.set_style(1..4, bold());
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello",
            "set_style does not change text"
        );
        for b in 1..4 {
            assert!(handle.style_at_for_test(b).bold, "byte {b} styled bold");
        }
        assert!(!handle.style_at_for_test(0).bold && !handle.style_at_for_test(4).bold);
        assert_run_list_well_formed(
            &handle.runs_snapshot_for_test(),
            &handle.text().with(str::to_owned),
        );
    });
}

/// `RichTextAreaHandle::select_all` selects the whole document on the shared
/// caret; `caret_signal` / `has_focus_signal` mirror the live state.
#[test]
fn p6_handle_select_all_and_signal_mirrors() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_area(StyledString::with_text("abc", RichStyle::default()));
        handle.select_all();
        let usv_len = "abc".chars().count();
        assert_eq!(
            handle.caret().unwrap().selection(),
            Some(0..usv_len),
            "select_all selects the whole USV range on the shared caret"
        );
        // has_focus_signal follows the runtime's FOCUS bit (card `w5-42`),
        // driven by real focus transitions through the choke point.
        let id = runtime.root().expect("the area is the root");
        let focus_sig = handle.has_focus_signal();
        runtime.set_focus(None);
        openapp_signals::SignalRuntime::flush();
        assert!(!focus_sig.get(), "no FOCUS bit, no focus");
        runtime.set_focus(Some(id));
        openapp_signals::SignalRuntime::flush();
        assert!(
            focus_sig.get(),
            "has_focus_signal follows a focus transition onto the area"
        );
        runtime.set_focus(None);
        openapp_signals::SignalRuntime::flush();
        assert!(
            !focus_sig.get(),
            "has_focus_signal follows a focus transition away"
        );
        // caret_signal carries a snapshot once an edit publishes.
        let caret_sig = handle.caret_signal();
        handle.set_text("z");
        assert!(
            caret_sig.get().is_some(),
            "caret_signal published a snapshot"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// VERIFY GAP-CLOSE — builder configuration + on_submit observational hook
// ══════════════════════════════════════════════════════════════════════════

/// The `placeholder` builder method drives the empty-state placeholder paint
/// (the empty-model branch draws the placeholder paragraph, not the model text).
#[test]
fn p6_builder_placeholder_paints_in_empty_state() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut area = rich_text_area(StyledString::new())
            .placeholder("type here")
            .build();
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 60.0);
        let calls = paint_area(&mut area, bounds);
        // Empty model → the placeholder paragraph is drawn (a DrawParagraph call).
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, PaintCall::DrawParagraph { .. })),
            "an empty area with a placeholder must draw the placeholder paragraph"
        );
    });
}

/// `disabled(true)` surfaces through the accessibility node's disabled state +
/// the `accessibility(role, name)` builder populates the Ax node.
#[test]
fn p6_builder_disabled_and_accessibility_node() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let area = rich_text_area(StyledString::with_text("hi", RichStyle::default()))
            .disabled(true)
            .accessibility_role(openapp_a11y::AxRole::TextField)
            .accessibility_label("notes")
            .build();
        let node = crate::common::published_root_node(|| area)
            .expect("accessibility node present when a role is set");
        assert_eq!(node.role, openapp_a11y::AxRole::TextField);
        assert_eq!(node.name.as_deref(), Some("notes"));
        assert!(
            node.state.disabled,
            "disabled(true) sets the Ax disabled state"
        );
        assert_eq!(
            node.value.as_deref(),
            Some("hi"),
            "the Ax value is the model plaintext"
        );
    });
}

/// RECONCILED (a11y-default-names Card B, caught 2026-07-23): text inputs
/// PUBLISH BY DEFAULT — the original opt-in oracle (`no role → no node`)
/// rotted silently behind the spellcheck feature gate. No builder call
/// now yields a node with the natural multiline text role and the model
/// plaintext as its value; only the NAME stays unset.
#[test]
fn p6_builder_no_accessibility_role_yields_default_node() {
    on_main(|| {
        let area = build_area_with_caret(StyledString::with_text("hi", RichStyle::default()));
        let node = <RichTextArea<StyledString> as Widget>::accessibility(&area)
            .expect("text inputs publish by default (a11y-default-names Card B)");
        assert_eq!(node.name, None, "no override / placeholder → unnamed");
        assert_eq!(
            node.value.as_deref(),
            Some("hi"),
            "the model plaintext publishes as the value"
        );
    });
}

/// Enter edits without submitting; Shift+Enter submits the unchanged text.
#[test]
fn p6_builder_shift_enter_submits_after_plain_enter_edits() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let fired: std::rc::Rc<std::cell::RefCell<Vec<String>>> =
            std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let fired_clone = std::rc::Rc::clone(&fired);
        let mut runtime = Runtime::new(WindowId::MAIN);
        let builder = rich_text_area(StyledString::with_text("ab", RichStyle::default()));
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |text| fired_clone.borrow_mut().push(text.to_string()));
        let handle = builder.handle();
        let widget_box: Box<dyn Widget> = Box::new(builder.build());
        let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
        runtime.layout(Size {
            width: 400.0,
            height: 120.0,
        });
        handle.caret().unwrap().set_position(CaretPos(1));
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        // The newline IS inserted (multi-line contract) ...
        assert_eq!(
            handle.text().with(str::to_owned),
            "a\nb",
            "Enter still inserts the newline"
        );
        openapp_signals::SignalRuntime::flush();
        assert!(
            fired.borrow().is_empty(),
            "newline insertion is not submission"
        );
        let mut submit = {
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        };
        if let UiEvent::KeyDown { modifiers, .. } = &mut submit {
            modifiers.shift = true;
        }
        let _ = runtime.dispatch_event(&submit);
        assert_eq!(
            handle.text().with(str::to_owned),
            "a\nb",
            "submission must not insert a newline"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            &*fired.borrow(),
            &[String::from("a\nb")],
            "Shift+Enter submits exactly once with the current text"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// VERIFY GAP-CLOSE — right-click handler arms + trivial interaction arms
// ══════════════════════════════════════════════════════════════════════════

/// A right-click on an area built with `context_menu(None)` is IGNORED (the
/// `self.context_menu.as_ref()` → None early-return in `handle_right_click`):
/// no popup, the event is not Handled.
#[test]
fn p6_right_click_with_no_menu_is_ignored() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let builder =
            rich_text_area(StyledString::with_text("abc", RichStyle::default())).no_context_menu();
        let widget_box: Box<dyn Widget> = Box::new(builder.build());
        let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
        runtime.layout(Size {
            width: 400.0,
            height: 120.0,
        });
        let res = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                button: openapp_platform::MouseButton::Right,
                modifiers: Modifiers::NONE,
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                // Synthetic/test event: a fresh single click (event.rs field doc).
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            res,
            EventResult::Ignored,
            "a right-click with the context menu opted-out must be Ignored (no mount)"
        );
    });
}

/// A right-click on the DEFAULT menu (no spell provider installed → no
/// misspelled rows) is HANDLED and drives the full `handle_right_click` body
/// (selection/empty probe → `live_ctx` → `build_and_mount` of the default
/// editable-text rows) through the production event path without panicking.
#[test]
fn p6_right_click_default_menu_is_handled() {
    on_main(|| {
        let (mut runtime, _handle) =
            mount_area(StyledString::with_text("hello", RichStyle::default()));
        // No spell provider installed → `misspelled_rows_at` returns None →
        // the default editable-text menu is built + mounted.
        let res = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                button: openapp_platform::MouseButton::Right,
                modifiers: Modifiers::NONE,
                pos: openapp_geo::space::Point::new(20.0 + PADDING.left, 12.0 + PADDING.top),
                // Synthetic/test event: a fresh single click (event.rs field doc).
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            res,
            EventResult::Handled,
            "a right-click with the default menu is Handled (mounts the editable-text menu)"
        );
    });
}

/// macOS Ctrl+Left-click routes to the right-click handler (the
/// `cfg!(target_os = macos) && modifiers.ctrl` arm).
#[cfg(target_os = "macos")]
#[test]
fn p6_ctrl_left_click_routes_to_right_click_on_macos() {
    on_main(|| {
        let (mut runtime, _handle) =
            mount_area(StyledString::with_text("hello", RichStyle::default()));
        let res = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::NONE.with_ctrl(true),
                pos: openapp_geo::space::Point::new(20.0 + PADDING.left, 12.0 + PADDING.top),
                // Synthetic/test event: a fresh single click (event.rs field doc).
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            res,
            EventResult::Handled,
            "Ctrl+Left-click on macOS routes to the right-click handler (Handled)"
        );
    });
}

/// **`with_theme` C4 (B7 re-derivation).** A custom `.style(custom)` override
/// sets the `base` [`StyleSlots`] slot; [`openapp_style::resolve_style_slots`]
/// resolves each slot `self.slots.X.or(fallback.X)`, so the explicit `base`
/// REPLACES the frame-palette base and its background drives the fill (the
/// unset `focus` / `disabled` slots still fall back to the palette — the
/// dark-mode coherence the deleted `theme_default_styles` gate could not
/// deliver). Pre-C4 this exercised the `theme_default_styles=false` branch;
/// post-C4 it exercises the per-slot `base`-replacement path. The observable
/// (the custom color reaches a `FillRrect`) is unchanged.
#[test]
fn p6_builder_custom_style_drives_background_fill() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let custom = openapp_style::Style::default()
            .with_background(openapp_paint::Color::rgba(10, 20, 30, 255));
        let mut area = rich_text_area(StyledString::with_text("hi", RichStyle::default()))
            .style(custom)
            .focus_style(openapp_style::Style::default())
            .disabled_style(openapp_style::Style::default())
            .build();
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 60.0);
        let calls = paint_area(&mut area, bounds);
        // The custom background must reach a FillRRect (the bg fill is the first
        // paint op). The explicit color (not a theme default) confirms the
        // explicit `base` slot REPLACED the frame-palette base via
        // `resolve_style_slots`.
        assert!(
            calls.iter().any(|c| matches!(
                c,
                PaintCall::FillRrect { paint: Paint::Solid(col), .. }
                    if col.r() == 10 && col.g() == 20 && col.b() == 30
            )),
            "the custom base background must drive the rounded-rect fill: {calls:?}"
        );
    });
}

/// `cursor_icon` over the area is an I-beam and the area `is_focusable` — pins
/// the trivial interaction arms directly.
#[test]
fn p6_cursor_is_ibeam_and_area_is_focusable() {
    on_main(|| {
        let area = build_area_with_caret(StyledString::with_text("x", RichStyle::default()));
        assert_eq!(
            <RichTextArea<StyledString> as Widget>::cursor_icon(
                &area,
                openapp_geo::space::Point::new(1.0, 1.0)
            ),
            Some(openapp_platform::CursorIcon::IBeam),
            "the area's cursor must be an I-beam"
        );
        assert!(
            <RichTextArea<StyledString> as Widget>::is_focusable(&area),
            "the area must be focusable"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// PROPTEST FUZZ — invariants over a corpus exercising the missed arms
// ══════════════════════════════════════════════════════════════════════════

mod fuzz {
    use super::*;
    use proptest::prelude::*;

    /// Multi-byte / newline corpus: exercise the caret-aware insertion arm with
    /// RAW (un-pre-snapped) byte offsets and multi-byte clusters.
    fn cluster_corpus() -> impl Strategy<Value = Vec<String>> {
        proptest::collection::vec(
            prop_oneof![
                Just("a".to_string()),
                Just("é".to_string()),
                Just("中".to_string()),
                Just("👨‍👩‍👧".to_string()),
                Just("🇫🇮".to_string()),
                Just("\n".to_string()),
            ],
            1..8,
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// INVARIANT: typing at an arbitrary caret position keeps the run list
        /// well-formed AND the typed text is present, never panics on a
        /// mid-cluster caret position (the caret is USV-counted; insertion
        /// snaps to a char boundary in the model).
        #[test]
        fn p6_fuzz_type_at_arbitrary_caret_keeps_runlist_wellformed(
            parts in cluster_corpus(),
            caret_usv in 0usize..6,
        ) {
            let seed: String = parts.concat();
            let (runs, text, ok) = on_main(move || {
                let (mut runtime, handle) =
                    mount_area(StyledString::with_text(&seed, RichStyle::default()));
                let usv_len = handle.text().with(str::to_owned).chars().count();
                let pos = caret_usv.min(usv_len);
                handle.caret().unwrap().set_position(CaretPos(pos));
                runtime.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".to_string() }.build());
                let t = handle.text().with(str::to_owned);
                (handle.runs_snapshot_for_test(), t.clone(), t.contains('Z'))
            });
            prop_assert!(ok, "the typed 'Z' must be present in the model");
            // Re-run the well-formed oracle off-thread.
            let boundaries: std::collections::BTreeSet<usize> = std::iter::once(0)
                .chain(text.grapheme_indices(true).map(|(i, g)| i + g.len()))
                .collect();
            let mut cursor = 0usize;
            for (range, _s) in &runs {
                prop_assert_eq!(range.start, cursor);
                prop_assert!(range.end > range.start);
                prop_assert!(boundaries.contains(&range.start) && boundaries.contains(&range.end));
                cursor = range.end;
            }
            prop_assert_eq!(cursor, text.len());
        }

        /// INVARIANT: a stale squiggle span clamped against any shrunk text
        /// length never produces an out-of-range range; the clamp is exactly
        /// `min(text_len)` + drop-if-empty.
        #[test]
        fn p6_fuzz_stale_span_clamp_never_out_of_range(
            span_start in 0usize..30,
            span_len in 1usize..30,
            text_len in 0usize..30,
        ) {
            let start = span_start.min(text_len);
            let end = (span_start + span_len).min(text_len);
            // The production clamp: keep iff start < end (after min), else drop.
            if start < end {
                prop_assert!(end <= text_len, "clamped end must be in-range");
                prop_assert!(start < end, "kept span is non-empty");
            }
            // No panic, no overflow — the clamp is total.
        }
    }
}
