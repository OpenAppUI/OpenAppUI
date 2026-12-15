//! tt-3 — the four editors honor `Styled::text_transform` (local, else the
//! INHERITED cascade) through ONE display map, and the model↔display offset
//! map folds each cluster IN CONTEXT.
//!
//! Every editor (`TextField`, `TextArea`, `RichTextField`, `RichTextArea`) runs
//! the same arms through `editor_arms!`:
//!
//! * `capitalize_maps_each_cluster_in_context` — `Capitalize` over `aŉx` shows
//!   `Aŉx`: the `ŉ` is mid-word, so it is lowercased, not split into `ʼN`. The
//!   selection highlight and the click hit-test must use THAT display. The old
//!   per-grapheme map folded each cluster in isolation (`ŉ` → `ʼN`, 3 bytes),
//!   so every offset after the `ŉ` landed one byte too far.
//! * `inherited_transform_reaches_the_editor` — a parent cascade
//!   `text_transform` folds the display; selection and click map through it.
//! * `local_transform_beats_the_cascade` — the local `Styled` property wins
//!   over the inherited value, including a local `None`.
//! * `transform_signal_flip_relayouts_and_remaps` — the property is
//!   `LayoutAffecting`: the layout pass subscribes, a flip reshapes the
//!   paragraph, the caret keeps its MODEL position and the painted caret moves
//!   onto the new display boundary.
//!
//! Plus the non-editor call site that moves onto the same map
//! (`Text` copy) and two runtime-driven arms: an IME composition survives a
//! transform flip, and `password` masking wins over any case fold.
//!
//! RED before tt-3: the editors read neither the `Styled` property nor the
//! cascade (an inherent `text_transform(TextTransform)` builder shadowed it),
//! and every map folded clusters one at a time.

use openapp_geo::{Size, WidgetId};
use openapp_widgets_testkit::EditorProbeExt as _;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_style::TextTransform;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, EditHistory, LaidOutParagraph, RichStyle,
    StyledString,
};
use openapp_widget::{EventCtx, InterceptionStack, Runtime, Widget, WidgetArena};
use openapp_widgets::{
    container, rich_text_area, rich_text_field, text, text_area, text_field, Styled,
};

use crate::common::on_main;

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 360.0,
        height: 80.0,
    },
};
const EPS: f32 = 1.0;

fn fixture_id() -> WidgetId {
    // Fixture id: a detached fixture's paint / tracking key — never
    // registered with, nor resolved against, a live arena.
    WidgetId::from_raw(std::num::NonZeroU64::new(0x7703).unwrap())
}

/// A cascade whose INHERITED `text_transform` is `transform`.
fn cascade(transform: TextTransform) -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
        .inherited(|theme| theme.text_transform = transform)
}

/// Lay out, prepare and paint a detached editor under `theme` — the runtime's
/// order — with the focus bit set so the caret paints. Returns the recording.
fn frame(
    w: &mut dyn Widget,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    fixture: &openapp_widgets_testkit::PaintFixture,
) -> MockPainter {
    let theme = fixture.computed_style();
    {}
    geo.prepare(w, BOUNDS);
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(fixture_id(), openapp_widget::pseudo::FOCUS);
    let app_theme = openapp_style::Theme::light();
    let geometry = {
        // This explicit detached canvas has the allocation origin and size.
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = openapp_geo::Rect::new(
            BOUNDS.origin.x,
            BOUNDS.origin.y,
            BOUNDS.size.width,
            BOUNDS.size.height,
        );
        let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = theme;
        let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app_theme;
        let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
        let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = fixture_id();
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
    geometry.prepare_detached(&*w, BOUNDS);
    let mut painter = MockPainter::new();
    {
        let mut ctx = fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn openapp_paint::Painter,
            fixture_id(),
            &arena,
        );
        w.paint(&mut ctx, BOUNDS);
    }
    painter
}

/// Where the editor drew its text paragraph (the origin display byte 0 sits at).
fn text_origin(m: &MockPainter) -> Point {
    m.paragraph_records
        .last()
        .expect("fixture: the editor draws its text paragraph")
        .origin
}

/// The painted caret bar (the narrow fill).
fn caret_bar(m: &MockPainter) -> Option<Rect> {
    m.calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 4.0 && rect.size.height > 4.0 => {
            Some(*rect)
        }
        _ => None,
    })
}

fn span_width(para: &LaidOutParagraph, display: std::ops::Range<usize>) -> f32 {
    let rects = para.selection_rects(display);
    let lo = rects
        .iter()
        .map(|r| r.origin.x)
        .fold(f32::INFINITY, f32::min);
    let hi = rects
        .iter()
        .map(|r| r.origin.x + r.size.width)
        .fold(f32::NEG_INFINITY, f32::max);
    (hi - lo).max(0.0)
}

/// The window point on display boundary `display_byte`, vertically inside the
/// first line.
fn point_at(m: &MockPainter, para: &LaidOutParagraph, display_byte: usize) -> Point {
    let origin = text_origin(m);
    let r = para.caret_rect(BytePos(display_byte));
    openapp_geo::space::Point::new(
        origin.x + r.origin.x,
        origin.y + r.origin.y + r.size.height / 2.0,
    )
}

/// The four editors share these arms. `$make` builds the editor's builder from
/// a seed string; the arms configure it through `Styled` only.
macro_rules! editor_arms {
    ($module:ident, $make:expr) => {
        mod $module {
            use super::*;

            /// Register the text model so the caret exists, and seed it.
            fn armed<W: Widget + EditorCaret + openapp_widgets_testkit::EditorProbeExt>(
                w: W,
                setup: impl FnOnce(&openapp_text::caret::Caret),
            ) -> W {
                openapp_text::install_default_text_model_registry_factory();
                let mut registry = TextModelRegistryImpl::new();
                w.probe().register_model(&mut registry);
                setup(&w_caret(&w));
                w
            }

            #[test]
            fn capitalize_maps_each_cluster_in_context() {
                on_main(|| {
                    let theme =
                        openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
                    let mut w = armed(
                        ($make)("a\u{0149}x")
                            .text_transform(TextTransform::Capitalize)
                            .build(),
                        |_| {},
                    );
                    let mut w_geo = openapp_widgets_testkit::FixtureGeometry::default();
                    let m = frame(&mut w, &mut w_geo, &theme);
                    assert_eq!(
                        w.display_string_for_test(),
                        "A\u{0149}x",
                        "Capitalize folds the word as ONE word: the mid-word ŉ stays ŉ"
                    );
                    let para = w.probe().paragraph().expect("prepared paragraph");
                    // model USV 1..2 is the ŉ (display 1..3), 2..3 is the x (3..4).
                    for ((a, b), display) in [((1, 2), 1..3), ((2, 3), 3..4)] {
                        let caret = w_caret(&w);
                        caret.set_position(CaretPos(a));
                        caret.set_selection(CaretPos(a)..CaretPos(b));
                        let got = w.selection_local_rect_for_test().map(|r| r.size.width);
                        let want = span_width(&para, display.clone());
                        assert!(
                            got.is_some_and(|g| (g - want).abs() <= EPS),
                            "model USV {a}..{b} must highlight display {display:?} of \
                             \"A\u{0149}x\" (width {want}); got {got:?}"
                        );
                    }
                    // A click on the display boundary between ŉ and x (display 3)
                    // places the caret after the ŉ (model USV 2).
                    let caret = w_caret(&w);
                    caret.set_position(CaretPos(0));
                    assert!(w.place_caret_at_for_test(point_at(&m, &para, 3)));
                    assert_eq!(
                        caret.peek_position(),
                        CaretPos(2),
                        "a click on display byte 3 of \"A\u{0149}x\" is model USV 2"
                    );
                });
            }

            #[test]
            fn inherited_transform_reaches_the_editor() {
                on_main(|| {
                    let theme = cascade(TextTransform::Uppercase);
                    let mut w = armed(($make)("stra\u{00DF}e").build(), |_| {});
                    let mut w_geo = openapp_widgets_testkit::FixtureGeometry::default();
                    let m = frame(&mut w, &mut w_geo, &theme);
                    assert_eq!(
                        w.display_string_for_test(),
                        "STRASSE",
                        "a parent cascade `text_transform(Uppercase)` must fold the display"
                    );
                    let para = w.probe().paragraph().expect("prepared paragraph");
                    assert_eq!(
                        para.text_byte_len(),
                        "STRASSE".len(),
                        "the SHAPED text is folded"
                    );
                    let caret = w_caret(&w);
                    caret.set_position(CaretPos(4));
                    caret.set_selection(CaretPos(4)..CaretPos(5));
                    let got = w.selection_local_rect_for_test().map(|r| r.size.width);
                    let want = span_width(&para, 4..6);
                    assert!(
                        got.is_some_and(|g| (g - want).abs() <= EPS),
                        "the ß (model USV 4..5) must highlight the SS (display 4..6, \
                         width {want}); got {got:?}"
                    );
                    caret.set_position(CaretPos(0));
                    assert!(w.place_caret_at_for_test(point_at(&m, &para, 6)));
                    assert_eq!(
                        caret.peek_position(),
                        CaretPos(5),
                        "a click after the SS (display 6) is model USV 5, after the ß"
                    );
                });
            }

            #[test]
            fn local_transform_beats_the_cascade() {
                on_main(|| {
                    let theme = cascade(TextTransform::Uppercase);
                    for (local, want) in [
                        (TextTransform::Lowercase, "stra\u{00DF}e"),
                        (TextTransform::None, "Stra\u{00DF}e"),
                    ] {
                        let b = Styled::text_transform(($make)("Stra\u{00DF}e"), local);
                        let mut w = armed(b.build(), |_| {});
                        let mut w_geo = openapp_widgets_testkit::FixtureGeometry::default();
                        let _ = frame(&mut w, &mut w_geo, &theme);
                        assert_eq!(
                            w.display_string_for_test(),
                            want,
                            "a local {local:?} beats the inherited Uppercase"
                        );
                    }
                });
            }

            #[test]
            fn transform_signal_flip_relayouts_and_remaps() {
                on_main(|| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let theme = openapp_widgets_testkit::PaintFixture::new(
                            &openapp_style::Theme::light(),
                        );
                        let transform = Signal::new(TextTransform::None);
                        let b = Styled::text_transform(($make)("stra\u{00DF}e"), transform.clone());
                        // Caret after the ß: model USV 5.
                        let mut w = armed(b.build(), |c| c.set_position(CaretPos(5)));
                        let mut w_geo = openapp_widgets_testkit::FixtureGeometry::default();
                        let _ = frame(&mut w, &mut w_geo, &theme);
                        assert_eq!(w.display_string_for_test(), "stra\u{00DF}e");

                        // The layout pass subscribes (`TextTransform` is
                        // LayoutAffecting), so a flip schedules a relayout.
                        SignalRuntime::clear_pending_widget_dirty();
                        {
                            let _g = SignalRuntime::push_widget_tracking(
                                fixture_id(),
                                FieldTag::LayoutAffecting,
                            );
                            if let Some(measure) =
                                w.measure_context(&openapp_widget::MeasureCtx::new(
                                    theme.computed_style(),
                                    openapp_geo::LayoutDirection::Ltr,
                                    1.0,
                                ))
                            {
                                let _ = measure(openapp_widget::MeasureInput::new(
                                    Some(BOUNDS.size.width),
                                    None,
                                ))
                                .size;
                            }
                        }
                        SignalRuntime::clear_pending_widget_dirty();
                        transform.set(TextTransform::Uppercase);
                        let edges = SignalRuntime::peek_pending_widget_dirty();
                        SignalRuntime::clear_pending_widget_dirty();
                        assert!(
                            edges.contains(&(fixture_id(), FieldTag::LayoutAffecting)),
                            "a transform write must schedule a relayout: {edges:?}"
                        );

                        let m = frame(&mut w, &mut w_geo, &theme);
                        assert_eq!(w.display_string_for_test(), "STRASSE");
                        let para = w.probe().paragraph().expect("prepared paragraph");
                        assert_eq!(
                            para.text_byte_len(),
                            "STRASSE".len(),
                            "reshaped after the flip"
                        );
                        assert_eq!(
                            w_caret(&w).peek_position(),
                            CaretPos(5),
                            "the caret keeps its MODEL position across the flip"
                        );
                        let bar = caret_bar(&m).expect("focused caret paints");
                        let want = point_at(&m, &para, 6).x;
                        assert!(
                            (bar.origin.x - want).abs() <= EPS,
                            "the caret repaints on the NEW display boundary after SS \
                             (x {want}); got {}",
                            bar.origin.x
                        );
                    });
                });
            }
        }
    };
}

/// `caret_for_test` for any of the four editors (same name on each).
trait EditorCaret {
    fn test_caret(&self) -> openapp_text::caret::Caret;
}
macro_rules! editor_caret {
    ($($ty:ty),*) => {$(
        impl EditorCaret for $ty {
            fn test_caret(&self) -> openapp_text::caret::Caret {
                self.probe().caret().expect("caret installed at register")
            }
        }
    )*};
}
editor_caret!(
    openapp_widgets::TextField<EditHistory<openapp_text::GapBuffer>>,
    openapp_widgets::TextArea<EditHistory<openapp_text::GapBuffer>>,
    openapp_widgets::RichTextField<StyledString>,
    openapp_widgets::RichTextArea<StyledString>
);
fn w_caret(w: &impl EditorCaret) -> openapp_text::caret::Caret {
    w.test_caret()
}

fn styled(seed: &str) -> StyledString {
    StyledString::with_text(seed, RichStyle::default())
}

editor_arms!(text_field_arms, |s: &str| text_field(EditHistory::new(
    openapp_text::GapBuffer::from(s.to_string())
)));
editor_arms!(text_area_arms, |s: &str| text_area(EditHistory::new(
    openapp_text::GapBuffer::from(s.to_string())
)));
editor_arms!(rich_text_field_arms, |s: &str| rich_text_field(styled(s)));
editor_arms!(rich_text_area_arms, |s: &str| rich_text_area(styled(s)));

/// `Text` copies MODEL text for its selection through the same in-context
/// map: under `Capitalize`, `aŉx` shows `Aŉx`; the model-USV range `2..3` is
/// the `x` and `1..2` is the `ŉ`.
#[test]
fn text_copy_maps_capitalize_in_context() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            with_mock_backend(|| {
                let selection = Signal::new(None);
                let w = text("a\u{0149}x")
                    .selectable(true)
                    .selection(selection.clone())
                    .text_transform(TextTransform::Capitalize);
                let _ = crate::common::paint_into_mock(&w, BOUNDS);
                for ((a, b), want) in [((2, 3), "x"), ((1, 2), "\u{0149}"), ((0, 3), "a\u{0149}x")]
                {
                    let _ = Clipboard::set_text("__TT3_SENTINEL__");
                    selection.set(Some(a..b));
                    let mut interception = InterceptionStack::default();
                    let mut effects = openapp_widget::DispatchEffects::default();
                    let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
                    let _ = w.handle(
                        &mut ctx,
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Character("c".to_string()),
                            modifiers: Modifiers::NONE.with_accelerator(true),
                            repeat: false,
                        }
                        .build(),
                    );
                    assert_eq!(
                        Clipboard::get_text().unwrap_or_default(),
                        want,
                        "model USV {a}..{b} of \"A\u{0149}x\" copies the model text {want:?}"
                    );
                }
            });
        });
    });
}

/// Paint `ticks` frames and return the union of the painted editor paragraph
/// texts and the thin preedit-underline fills.
fn run_ticks(rt: &mut Runtime, events: &[UiEvent], ticks: usize) -> (Vec<String>, Vec<Rect>) {
    let (mut texts, mut underlines) = (Vec::new(), Vec::new());
    for i in 0..ticks {
        let mut p = MockPainter::default();
        rt.tick(if i == 0 { events } else { &[] }, BOUNDS.size, &mut p);
        texts.extend(
            p.paragraph_records
                .iter()
                .filter_map(|r| r.cache_key.as_ref())
                .map(|k| k.paragraph_inputs_for_test().0.to_string()),
        );
        underlines.extend(p.calls.iter().filter_map(|c| match c {
            PaintCall::FillRect { rect, .. }
                if (rect.size.height - 1.5).abs() < 0.01 && rect.size.width > 4.0 =>
            {
                Some(*rect)
            }
            _ => None,
        }));
    }
    (texts, underlines)
}

/// A transform flip DURING an IME composition re-maps the marked text: the
/// composition stays in the MODEL (not committed, not cancelled), the next frame
/// shapes the folded preedit and underlines the folded glyphs, and the commit
/// lands the model text.
#[test]
fn composition_survives_a_transform_flip() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let transform = Signal::new(TextTransform::None);
        let mut rt = Runtime::new(WindowId::MAIN);
        let bound = transform.clone();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let root: Box<dyn Widget> =
            rt.scope_run(move || Box::new(container().text_transform(bound).body(field)));
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        let _ = run_ticks(&mut rt, &[], 3);
        let id = handle.widget_id().expect("mounted");
        let field = rt
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(i, _)| *i == id)
            .map(|(_, r)| r)
            .expect("field laid out");
        let centre = openapp_geo::space::Point::new(
            field.origin.x + field.size.width / 2.0,
            field.origin.y + field.size.height / 2.0,
        );
        let (_, before) = run_ticks(
            &mut rt,
            &{
                let __w606_input_0 = centre;
                let at: openapp_geo::Point = __w606_input_0;

                [
                    openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                    openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                ]
            },
            2,
        );
        assert!(
            before.is_empty(),
            "fixture: no underline before the composition"
        );
        let _ = run_ticks(
            &mut rt,
            &[UiEvent::ImeComposition {
                preedit: "abc".to_string(),
                cursor: Some((3, 3)),
            }],
            2,
        );
        transform.set(TextTransform::Uppercase);
        let (texts, underlines) = run_ticks(&mut rt, &[], 3);
        assert!(
            texts.iter().any(|t| t == "ABC"),
            "the flip reshapes the marked text folded; painted {texts:?}"
        );
        assert!(
            !underlines.is_empty(),
            "the composition is still live after the flip: its underline repaints"
        );
        let _ = run_ticks(
            &mut rt,
            &[UiEvent::ImeCommit {
                text: "abc".to_string(),
            }],
            2,
        );
        assert_eq!(
            handle.text(),
            "abc",
            "the commit lands the MODEL text, unfolded"
        );
    });
}

/// `password` masking wins over any case fold: one bullet per model grapheme
/// cluster, whatever the cascade says.
#[test]
fn password_mask_wins_over_a_case_fold() {
    on_main(|| {
        let theme = cascade(TextTransform::Uppercase);
        // `a`, `b`, and a skin-toned thumbs-up (two scalars, one cluster).
        let seed = "ab\u{1F44D}\u{1F3FD}";
        let bullets = "\u{2022}\u{2022}\u{2022}";

        let mut field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            seed.to_string(),
        )))
        .password(true)
        .text_transform(TextTransform::Lowercase)
        .build();
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = frame(&mut field, &mut field_geo, &theme);
        assert_eq!(field.display_string_for_test(), bullets);

        let mut rich = rich_text_field(styled(seed)).password(true).build();
        let mut rich_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = frame(&mut rich, &mut rich_geo, &theme);
        assert_eq!(rich.display_string_for_test(), bullets);
    });
}

/// The accessibility VALUE stays the MODEL text under an inherited fold.
#[test]
fn accessibility_value_stays_the_model_text() {
    on_main(|| {
        let theme = cascade(TextTransform::Uppercase);
        let mut field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "stra\u{00DF}e".to_string(),
        )))
        .build();
        let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = frame(&mut field, &mut field_geo, &theme);
        assert_eq!(field.ax_value_for_test(), "stra\u{00DF}e");
        let mut area = rich_text_area(styled("stra\u{00DF}e")).build();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = frame(&mut area, &mut area_geo, &theme);
        assert_eq!(area.ax_value_for_test(), "stra\u{00DF}e");
    });
}
