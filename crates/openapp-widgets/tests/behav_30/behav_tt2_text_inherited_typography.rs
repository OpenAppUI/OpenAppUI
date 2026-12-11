//! tt-2 — `Text` honors the INHERITED `text_transform` / `text_decoration`
//! `Styled` properties, and keeps its model/display split honest.
//!
//! Geometry lives in DISPLAY space (the painted paragraph), content in MODEL
//! space: a selection is display bytes, but Cmd+C copies the MODEL text it
//! covers; the accessibility name is the MODEL text; a decoration flip is a
//! paint-only change. Styled spans are transformed as ONE text, so a
//! `Capitalize` word that crosses a run boundary is capitalized once.
//!
//! RED before tt-2: `Text` reads neither property (`text.rs` hard-coded
//! `decoration: None` and never applied a transform), so every paint-side
//! arm below observes the untransformed / undecorated label.

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers, WindowId};
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_style::{ComputedStyle, TextDecoration, TextTransform};
use openapp_widget::{EventCtx, InterceptionStack, Runtime, Widget};
use openapp_widgets::{button, column, container, text, text_run, text_spans, Styled};
use openapp_widgets_testkit::consumer_apply::ConsumerHarness;

use crate::common::{on_main, paint_into_mock};

const BOX: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 320.0,
        height: 32.0,
    },
};

fn cid(raw: u64) -> WidgetId {
    // Fixture id: a tracking-scope key for the RTP-1 edge probe —
    // never registered with, nor resolved against, an arena.
    WidgetId::from_raw(std::num::NonZeroU64::new(raw).unwrap())
}

fn painted_width(w: &dyn Widget) -> f32 {
    let m = paint_into_mock(w, BOX);
    assert_eq!(m.paragraph_records.len(), 1, "fixture: one paragraph");
    m.paragraph_records[0].intrinsic_size.width
}

fn painted_decoration(w: &dyn Widget) -> Option<u8> {
    let m = paint_into_mock(w, BOX);
    m.paragraph_records
        .iter()
        .find_map(|r| r.cache_key.as_ref())
        .expect("fixture: a keyed paragraph")
        .paragraph_decoration_for_test()
}

fn cmd_c(scope: &SignalScope, w: &dyn Widget) {
    let mut interception = InterceptionStack::default();
    let mut effects = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut effects);
    let _ = w.handle(
        &mut ctx,
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("c".to_string()),
            modifiers: Modifiers::NONE.with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
}

/// Under a parent `.text_transform(Uppercase)` the labels PAINT the display
/// text while the published accessibility names stay the MODEL text.
#[test]
fn published_ax_names_stay_the_model_text() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let root: Box<dyn Widget> = rt.scope_run(|| {
            Box::new(
                container()
                    .text_transform(TextTransform::Uppercase)
                    .body(column().child(text("straße")).child(button("weiß"))),
            )
        });
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        // The runtime paints only what is damaged after the first frame: take
        // the union of the labels over the ticks.
        let mut painted = Vec::new();
        for _ in 0..3 {
            let mut p = MockPainter::default();
            rt.tick(&[], BOX.size, &mut p);
            painted.extend(
                p.paragraph_records
                    .iter()
                    .filter_map(|r| r.cache_key.as_ref())
                    .map(|k| k.paragraph_inputs_for_test().0.to_string()),
            );
        }
        for display in ["STRASSE", "WEISS"] {
            assert!(
                painted.iter().any(|t| t == display),
                "a parent `.text_transform(Uppercase)` must reach the painted label \
                 {display:?}; painted {painted:?}"
            );
        }

        let update = rt.publish_full_ax_tree().into_accesskit();
        let ids: Vec<_> = update.nodes.iter().map(|(id, _)| *id).collect();
        let consumer = ConsumerHarness::seed(update);
        let names: Vec<String> = ids.iter().filter_map(|id| consumer.label_of(*id)).collect();
        for (model, display) in [("straße", "STRASSE"), ("weiß", "WEISS")] {
            assert!(
                names.iter().any(|n| n == model),
                "the accessibility name must be the MODEL text {model:?}; names {names:?}"
            );
            assert!(
                !names.iter().any(|n| n == display),
                "the display fold {display:?} leaked into the accessibility names {names:?}"
            );
        }
    });
}

/// Cmd+C copies MODEL text for the bound selection under a fold that changes
/// the byte length both ways (`ﬀ` → `FF` shrinks, `ŉ` → `ʼN` grows, `ß` →
/// `SS` keeps it): at EVERY model-USV pair the copy is exactly those model
/// characters (the range maps onto the painted display and back through the
/// same map) — never a panic, never a slice outside the model, never display
/// text.
///
/// The binding is the editors' normalized model-USV range (display bytes are
/// private to the gesture), so the arm writes model ranges and asserts the
/// exact text.
#[test]
fn copy_maps_a_display_selection_back_to_model_text() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            with_mock_backend(|| {
                for model in ["straße", "a\u{FB00}b", "\u{0149}x"] {
                    let display = {
                        use openapp_text::TextTransformExt;
                        TextTransform::Uppercase.apply(model).into_owned()
                    };
                    assert_ne!(display, model, "{model:?}: the fold changes the text");
                    let selection = Signal::new(None);
                    let w = text(model)
                        .selectable(true)
                        .selection(selection.clone())
                        .text_transform(TextTransform::Uppercase);
                    let _ = paint_into_mock(&w, BOX);
                    let chars = model.chars().count();
                    for a in 0..=chars {
                        for b in a..=chars {
                            let _ = Clipboard::set_text("__TT2_SENTINEL__");
                            selection.set(Some(a..b));
                            cmd_c(&scope, &w);
                            let got = Clipboard::get_text().unwrap_or_default();
                            let want: String = model.chars().skip(a).take(b - a).collect();
                            if a == b {
                                assert_eq!(got, "__TT2_SENTINEL__", "{model:?}: an empty range copies nothing");
                            } else {
                                assert_eq!(
                                    got, want,
                                    "{model:?} shown as {display:?}: model USV {a}..{b} must copy exactly the MODEL text"
                                );
                            }
                        }
                    }
                }
            });
        });
    });
}

/// A `text_decoration` flip is PAINT-only (`field_tag.rs`: `TextDecoration`
/// is `PaintOnly`): the measure path registers no `LayoutAffecting` edge, the
/// paint path registers the `PaintOnly` edge, and the repaint carries it.
#[test]
fn decoration_flip_repaints_without_a_layout_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let theme = ComputedStyle::root_default();
            let decoration = Signal::new(TextDecoration::None);
            let w = text("hello").text_decoration(decoration.clone());
            let id = cid(0x7702);

            SignalRuntime::clear_pending_widget_dirty();
            {
                let _g = SignalRuntime::push_widget_tracking(id, FieldTag::LayoutAffecting);
                if let Some(measure) = w.measure_context(&openapp_widget::MeasureCtx::new(
                    &theme,
                    openapp_geo::LayoutDirection::Ltr,
                    1.0,
                )) {
                    let _ = measure(openapp_widget::MeasureInput::new(Some(200.0), None)).size;
                }
            }
            {
                let _g = SignalRuntime::push_widget_tracking(id, FieldTag::PaintOnly);
                let _ = paint_into_mock(&w, BOX);
            }
            SignalRuntime::clear_pending_widget_dirty();
            decoration.set(TextDecoration::Underline);
            let edges = SignalRuntime::peek_pending_widget_dirty();
            SignalRuntime::clear_pending_widget_dirty();

            assert!(
                !edges.contains(&(id, FieldTag::LayoutAffecting)),
                "a decoration write must not relayout (it does not move glyphs): {edges:?}"
            );
            assert!(
                edges.contains(&(id, FieldTag::PaintOnly)),
                "a decoration write must schedule a repaint: {edges:?}"
            );
            assert_eq!(
                painted_decoration(&w),
                Some(TextDecoration::Underline.cache_discriminant()),
                "the repaint must carry the new decoration"
            );
        });
    });
}

/// Styled spans are transformed as ONE text: the transformed spans shape
/// exactly like the correctly pre-cased reference with the same run styles.
/// A per-run transform would capitalize `lo` in `hel|lo world` a second time.
#[test]
fn spans_are_transformed_as_one_text_across_run_boundaries() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cases = [
                (
                    TextTransform::Capitalize,
                    [("hel", false), ("lo world", true)],
                    [("Hel", false), ("lo World", true)],
                ),
                (
                    TextTransform::Uppercase,
                    [("stra", false), ("ße", true)],
                    [("STRA", false), ("SSE", true)],
                ),
            ];
            for (transform, subject, reference) in cases {
                let runs = |spec: [(&str, bool); 2]| {
                    spec.map(|(t, bold)| {
                        if bold {
                            text_run(t).bold()
                        } else {
                            text_run(t)
                        }
                    })
                };
                let got = painted_width(&text_spans(runs(subject)).text_transform(transform));
                let want = painted_width(&text_spans(runs(reference)));
                assert!(
                    (got - want).abs() < 0.01,
                    "{transform:?} over runs {subject:?} must shape like {reference:?}: \
                     width {got} vs {want}"
                );
            }
        });
    });
}
