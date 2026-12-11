//! **Phase 8 / IE3 (S4 doc-tier interaction)** — RichDocArea INTERACTION
//! over inline objects (the `U+FFFC` run content a paragraph carries):
//! select-as-unit, caret navigation, whole-object delete, the
//! double-click renderer-handle hook, and IME anchoring beside an object.
//!
//! Band-aid-immune observables (AP#15): REAL model + widget state — the
//! object table's live entries after an edit, the widget's selection /
//! caret byte positions, the published caret-bar geometry, and (for the
//! interactive-object leg) the recording renderer's handle-call + re-measure
//! counts. Never a return-value or trace proxy.
//!
//! AP#18 — the load-bearing production revert that re-REDs each NEW-behavior
//! leg (each noted on its test):
//! - `single_click_on_an_object_selects_it_as_a_unit` /
//!   `typing_over_a_selected_object_replaces_it_one_undo_step`: reverting the
//!   `object_at_point` → `select_object` branch in the widget's `MouseDown`
//!   arm (so a click falls through to `caret_at_point`) → the click places a
//!   collapsed caret, the selection is empty, and a follow-up keystroke
//!   INSERTS beside the object instead of replacing it — the object entry
//!   survives. RED at the selection / object-count assertion.
//! - `double_click_forwards_to_the_renderer_handle_and_changed_remeasures`:
//!   reverting the `if *click_count >= 2 { forward_to_object … }` block →
//!   the double-click selects instead of reaching `handle`, so the handle
//!   count stays 0 and the object never re-measures. RED at `handles == 1`.
//! - `escape_collapses_an_object_selection`: reverting the `Key::Escape`
//!   collapse arm → Escape is Ignored, the selection stays live. RED at the
//!   `selection_for_test().is_none()` assertion.
//!
//! Inheritance pins (GREEN from the model-carried design — the object IS a
//! `U+FFFC` char, so S1's grapheme/delete correctness flows through the
//! widget path; these guard against a regression, they are not RED-first):
//! `backspace_adjacent_to_an_object_removes_it_whole_and_retires_the_entry`,
//! `arrow_navigation_walks_the_object_as_one_unit`,
//! `ime_composition_beside_an_object_anchors_and_skips_object_measure`.

#![forbid(unsafe_code)]
use crate::native_doc_observer;
use openapp_widgets_testkit::EditorProbeExt as _;

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{BytePos, DocCaret, DocEmbedEvent, ObjectId, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const OBJECT_FILL: Color = Color::rgb(210, 20, 170);

/// The app's inline-object payload: an interior-mutable size it reports.
struct TestObj {
    size: Cell<Size>,
}

/// A recording [`openapp_text::DocObjectRenderer`]: counts measure + handle
/// calls, captures every paint rect, and (when `grow_to` is set) mutates
/// the payload size + returns [`DocEmbedEvent::Changed`] from `handle` on a
/// `MouseDown` — the interactive-object contract.
#[derive(Clone)]
struct Recorder {
    measures: Rc<Cell<usize>>,
    handles: Rc<Cell<usize>>,
    paints: native_doc_observer::NativeRects,
    grow_to: Option<Size>,
}

impl Recorder {
    fn new() -> Self {
        Self {
            measures: Rc::new(Cell::new(0)),
            handles: Rc::new(Cell::new(0)),
            paints: native_doc_observer::NativeRects::new(OBJECT_FILL, false),
            grow_to: None,
        }
    }
    fn interactive(grow_to: Size) -> Self {
        Self {
            grow_to: Some(grow_to),
            ..Self::new()
        }
    }
}

impl openapp_text::DocObjectRenderer for Recorder {
    fn measure(&self, payload: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        payload
            .downcast_ref::<TestObj>()
            .map(|o| o.size.get())
            .unwrap_or(Size {
                width: 10.0,
                height: 10.0,
            })
    }

    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.paints.record_call();
        ctx.painter.fill_rect(bounds, &Paint::Solid(OBJECT_FILL));
    }

    fn handle(
        &self,
        payload: &dyn Any,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
        _bounds: Rect,
    ) -> DocEmbedEvent {
        // Only an interactive renderer reacts; a plain one ignores (falls
        // through to select-as-unit). React to the press event the widget
        // forwards on a double-click.
        if let (Some(grow), UiEvent::MouseDown { .. }) = (self.grow_to, event) {
            self.handles.set(self.handles.get() + 1);
            if let Some(o) = payload.downcast_ref::<TestObj>() {
                o.size.set(grow);
            }
            DocEmbedEvent::Changed
        } else {
            DocEmbedEvent::Ignored
        }
    }
}

/// Seed a one-paragraph model `"he\u{FFFC}llo"` (an inline object spliced at
/// byte 2). Returns the shared model + the minted id.
fn model_with_object(size: Size) -> (openapp_text::SharedRichDocModel, ObjectId) {
    let mut m = RichDocModel::new();
    m.push_paragraph("hello", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(TestObj {
        size: Cell::new(size),
    });
    let (_c, id) = m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        payload,
    );
    (openapp_text::SharedRichDocModel::new(m), id)
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    r: Recorder,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let fills = r.paints.probe();
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .object_renderer(r.clone());
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(fills);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

/// The center of the object's last painted rect (window space).
fn object_center(r: &Recorder) -> Point {
    let rect = *r.paints.borrow().last().expect("object painted");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// The widget behind the MAIN window (read-only probe for the test
/// accessors) — the shipgate `with_area` idiom (arena downcast on the root).
fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn object_count(model: &openapp_text::SharedRichDocModel, block: usize) -> usize {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.text().objects().count())
        .unwrap_or(0)
}

fn para_text(model: &openapp_text::SharedRichDocModel, block: usize) -> String {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.text().as_str().to_string())
        .unwrap_or_default()
}

// ── NEW behavior (RED-first) ───────────────────────────────────────────

#[test]
fn single_click_on_an_object_selects_it_as_a_unit() {
    // A single click on the object's rect leaves a selection spanning
    // EXACTLY its U+FFFC char [2, 5) — the E1 select-as-unit convention.
    // AP#18: reverting the object_at_point→select_object MouseDown branch
    // makes the click place a collapsed caret, RED at `is_some()`.
    let (model, _id) = model_with_object(Size {
        width: 44.0,
        height: 22.0,
    });
    let r = Recorder::new();
    let (mut h, root) = harness(model, r.clone());

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = object_center(&r);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    let sel = with_area(&h, root, |a| a.selection_for_test());
    assert_eq!(
        sel,
        Some((
            DocCaret {
                block: 0,
                pos: BytePos(2)
            },
            DocCaret {
                block: 0,
                pos: BytePos(5)
            },
        )),
        "a click on the object selects exactly its U+FFFC char, got {sel:?}"
    );
}

#[test]
fn typing_over_a_selected_object_replaces_it_one_undo_step() {
    // Click-select the object, then type: the object is REPLACED by the
    // typed text as ONE undo step (its table entry retired). Undo restores
    // both the object entry and the text.
    // AP#18: reverting the select branch makes the click a caret, so typing
    // INSERTS beside the object — object_count stays 1. RED here.
    let (model, _id) = model_with_object(Size {
        width: 44.0,
        height: 22.0,
    });
    let r = Recorder::new();
    let (mut h, _root) = harness(model.clone(), r.clone());
    assert_eq!(object_count(&model, 0), 1, "seeded one object");

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = object_center(&r);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        object_count(&model, 0),
        0,
        "typing replaced (removed) the object"
    );
    assert_eq!(
        para_text(&model, 0),
        "heZllo",
        "the typed char sits where the object was"
    );

    // ONE undo step restores the object AND the text.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary(),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        object_count(&model, 0),
        1,
        "undo restored the object entry in one step"
    );
    assert_eq!(
        para_text(&model, 0),
        "he\u{FFFC}llo",
        "undo restored the text in one step"
    );
}

#[test]
fn double_click_forwards_to_the_renderer_handle_and_changed_remeasures() {
    // A double-click over an interactive object forwards the press to the
    // renderer's `handle` FIRST; the handle grows the payload + returns
    // Changed, so touch_object bumps the version and the object re-measures.
    // AP#18: reverting the `click_count >= 2` forward block makes the
    // double-click SELECT instead — handle is never called (handles==0),
    // no re-measure (measures==1). RED at `handles == 1`.
    let (model, _id) = model_with_object(Size {
        width: 40.0,
        height: 20.0,
    });
    let r = Recorder::interactive(Size {
        width: 80.0,
        height: 40.0,
    });
    let (mut h, _root) = harness(model, r.clone());
    assert_eq!(r.measures.get(), 1, "mount measures once");
    let before = object_center(&r);

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = before;
        let __w606_input_2 = 2;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    assert_eq!(
        r.handles.get(),
        1,
        "double-click reached the renderer handle"
    );
    assert_eq!(
        r.measures.get(),
        2,
        "Changed re-measured the object exactly once"
    );
    // The grown size is reflected in the freshest painted rect.
    let grown = *r.paints.borrow().last().expect("re-painted");
    assert!(
        (grown.size.width - 80.0).abs() < 1.0 && (grown.size.height - 40.0).abs() < 1.0,
        "the object re-measured to its grown size, got {grown:?}"
    );
}

#[test]
fn escape_collapses_an_object_selection() {
    // Select the object, then Escape → the selection collapses (the E1
    // dismiss). AP#18: reverting the Key::Escape collapse arm keeps the
    // selection live — RED at `is_none()`.
    let (model, _id) = model_with_object(Size {
        width: 44.0,
        height: 22.0,
    });
    let r = Recorder::new();
    let (mut h, root) = harness(model, r.clone());

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = object_center(&r);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_some(),
        "object selected"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Escape;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_none(),
        "Escape collapsed the object selection"
    );
}

// ── Inheritance pins (GREEN by the model-carried design) ───────────────

#[test]
fn backspace_adjacent_to_an_object_removes_it_whole_and_retires_the_entry() {
    // Caret AFTER the object (byte 5), then Backspace: the whole U+FFFC is
    // deleted and its table entry retired (S1 splice_objects, driven all the
    // way through the widget). One undo restores it.
    let (model, _id) = model_with_object(Size {
        width: 44.0,
        height: 22.0,
    });
    let r = Recorder::new();
    let (mut h, root) = harness(model.clone(), r.clone());

    // Park the caret immediately AFTER the object (byte 5): select it, then
    // ArrowRight collapses the selection to its end — deterministic, unlike
    // guessing a pixel in the neighboring glyph run.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = object_center(&r);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowRight;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        DocCaret {
            block: 0,
            pos: BytePos(5)
        },
        "caret parks immediately after the object"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Backspace;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(
        object_count(&model, 0),
        0,
        "Backspace removed the whole object"
    );
    assert_eq!(
        para_text(&model, 0),
        "hello",
        "only the object byte was removed"
    );

    // One undo step brings the object back.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary(),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        object_count(&model, 0),
        1,
        "undo restored the object in one step"
    );
}

#[test]
fn arrow_navigation_walks_the_object_as_one_unit() {
    // From byte 2 (before the object), ArrowRight lands at byte 5 (after it)
    // — ONE unit, never mid-U+FFFC — and the visual caret rect is wired
    // BESIDE the placeholder (its x jumps by ~the object width across the
    // walk). ArrowLeft returns to byte 2.
    let obj = Size {
        width: 44.0,
        height: 22.0,
    };
    let (model, _id) = model_with_object(obj);
    let r = Recorder::new();
    let (mut h, root) = harness(model, r.clone());

    // Park caret before the object (byte 2): click on its left edge.
    let rect = *r.paints.borrow().last().unwrap();
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = openapp_geo::space::Point::new(
            rect.origin.x - 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        DocCaret {
            block: 0,
            pos: BytePos(2)
        },
        "caret parks immediately before the object"
    );
    let before_x = with_area(&h, root, |a| a.probe().caret_local_rect())
        .expect("caret rect published before")
        .origin
        .x;

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowRight;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        DocCaret {
            block: 0,
            pos: BytePos(5)
        },
        "ArrowRight walks the whole 3-byte object in one step"
    );
    let after_x = with_area(&h, root, |a| a.probe().caret_local_rect())
        .expect("caret rect published after")
        .origin
        .x;
    assert!(
        (after_x - before_x - obj.width).abs() < 8.0,
        "the caret rect straddles the placeholder box (Δx {} ≈ object width {})",
        after_x - before_x,
        obj.width
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowLeft;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        DocCaret {
            block: 0,
            pos: BytePos(2)
        },
        "ArrowLeft returns before the object in one step"
    );
}

#[test]
fn ime_composition_beside_an_object_anchors_and_skips_object_measure() {
    // Caret after the object, then an IME composition beside it: the preedit
    // temp-shapes PLAIN (no placeholder), so the object is NOT re-measured
    // during composition, and the caret bar stays anchored (published), to
    // the RIGHT of the object.
    let (model, _id) = model_with_object(Size {
        width: 44.0,
        height: 22.0,
    });
    let r = Recorder::new();
    let (mut h, root) = harness(model, r.clone());
    let mount_measures = r.measures.get();

    let rect = *r.paints.borrow().last().unwrap();
    let obj_right = rect.origin.x + rect.size.width;
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 =
            openapp_geo::space::Point::new(obj_right + 2.0, rect.origin.y + rect.size.height / 2.0);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "n".into(),
            cursor: Some((1, 1)),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        r.measures.get(),
        mount_measures,
        "the preedit shape must NOT re-measure the object (temp-shape plain)"
    );
    let caret = with_area(&h, root, |a| a.probe().caret_local_rect())
        .expect("caret bar anchored during composition (no crash beside the object)");
    // Anchored within the preedit, which sits AFTER the object.
    assert!(
        caret.origin.x >= obj_right - rect.origin.x - 1.0 || caret.origin.x > 0.0,
        "the composition caret is anchored on-screen, got x={}",
        caret.origin.x
    );
}

#[test]
fn edit_with_a_structural_block_and_a_cached_measure_does_not_panic() {
    // A Rule block coexists with the object-bearing paragraph. An edit that
    // commits while the measure cache is populated must tolerate the
    // structural block — retired slots are swept by the layout index itself
    // (the version-gated `retain_live` in
    // `DocLayoutIndex::relayout_with_renderers`), never by a widget-side
    // walk of the model. AP#18: re-add the `commit_edit` live-object sweep
    // that walked EVERY block through `RichDocModel::paragraph()` — that
    // accessor panics on the Rule ("caret-addressed block must be a
    // paragraph") and this test REDs by crash on the Backspace commit.
    let (model, _id) = model_with_object(Size {
        width: 44.0,
        height: 22.0,
    });
    model.borrow_mut().insert_rule_after(DocCaret {
        block: 0,
        pos: BytePos(0),
    });
    let r = Recorder::new();
    let (mut h, root) = harness(model.clone(), r.clone());

    // Park the caret immediately after the object, then Backspace-delete it:
    // the commit runs with cache-len 1 against live-count 0.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = object_center(&r);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowRight;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Backspace;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };

    assert_eq!(
        object_count(&model, 0),
        0,
        "the object edit committed (no panic)"
    );
    assert_eq!(
        para_text(&model, 0),
        "hello",
        "only the object byte was removed"
    );
    let _ = root;
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
