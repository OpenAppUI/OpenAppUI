//! **Adversarial conformance — Card A / RichDocArea × C2**: a programmatic
//! [`RichDocAreaHandle`] mutation (`insert_object` / `toggle_format` /
//! `undo` / `redo`) applied *while a text selection is live or an IME
//! composition is in flight* — the selection / caret / object-table / format
//! state must reconcile to the DOCUMENTED post-condition, not merely
//! "not panic".
//!
//! Census cell (P0): *"RichDocArea × C2 — external RichDocAreaHandle mutation
//! (set_text/insert_object/toggle_format) while a selection or IME composition
//! is active; undo/redo vs external edit."* (There is no `set_text` on the
//! handle; `insert_object` is the structural-replace seam it names.)
//!
//! Idiom mirrors `rich_doc_area_scaffold_shipgate.rs` /
//! `rich_doc_area_inline_object_interaction.rs`: a real `RichDocModel` behind a
//! `HeadlessHarness<WidgetApp>`, live shift-arrow / drag selection, and
//! band-aid-immune observables — the widget's `selection_for_test` /
//! `caret_for_test`, the model's paragraph text + live object-table entries,
//! and the handle's `caret_format` (tri-state read-back). No return-value or
//! no-panic proxy stands in for these.
#![forbid(unsafe_code)]
use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, RunFormat};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, CaretFormat, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD`.
const PAD: f32 = 16.0;
/// The `U+FFFC` object replacement char is 3 UTF-8 bytes.
const OBJ: &str = "\u{FFFC}";

/// A one-paragraph model over `text`.
fn seeded(text: &str) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(text, RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// Mount a `rich_doc_area` over `model`, returning the harness, the root
/// widget id, and the programmatic handle (whose caret/anchor signals are the
/// SAME cells the widget's live selection uses).
fn harness(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, WidgetId, RichDocAreaHandle) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let handle = area.handle();
    let cell = RefCell::new(Some(area));
    let app =
        WidgetApp::new(move || WidgetApp::root(cell.borrow_mut().take().expect("built once")));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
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
    (h, root, handle)
}

/// Read the RichDocArea behind the root (shipgate `with_area` idiom).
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

fn para_text(model: &openapp_text::SharedRichDocModel, block: usize) -> String {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.text().as_str().to_string())
        .unwrap_or_default()
}

fn object_count(model: &openapp_text::SharedRichDocModel, block: usize) -> usize {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.text().objects().count())
        .unwrap_or(0)
}

fn shift_right(h: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowRight,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Focus the field and place the caret at document start, then select `n`
/// characters to the right (a REAL live selection through the widget).
fn select_first(h: &mut HeadlessHarness<WidgetApp>, n: usize) {
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = Point::new(PAD + 1.0, PAD + 8.0);
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    shift_right(h, n);
}

fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    let dir = &openapp_platform::headless::dump_dir("adversarial_framedumps/A");
    let _ = std::fs::create_dir_all(dir);
    openapp_widgets_testkit::dump(
        h,
        &format!("adversarial_framedumps/A/{}", name.trim_end_matches(".png")),
    )
    .expect("scenario dump");
}

// ───────────────────────────────────────────────────────────────────────
// RD1 — live text selection + programmatic insert_object.
// DOC (`RichDocAreaHandle::insert_object`): "Insert an inline object at the
// caret (REPLACING ANY SELECTION) as ONE undo step … Mints a `U+FFFC` char".
// So the selected span is deleted, exactly one object char takes its place,
// the anchor clears (no stale selection), and the un-selected tail survives.
// EXPECT: GREEN.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn rd1_insert_object_replaces_a_live_selection() {
    let model = seeded("hello world");
    let (mut h, root, handle) = harness(model.clone());

    // Live selection over "hello" (5 chars).
    select_first(&mut h, 5);
    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_some(),
        "precondition: a live text selection over 'hello'"
    );
    dump(&mut h, "rd1_before_selection_over_hello.png");

    // Programmatic structural mutation mid-selection.
    let payload: Rc<dyn Any> = Rc::new(42u32);
    let _id = handle.insert_object(payload);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    dump(&mut h, "rd1_after_insert_object_replaced_selection.png");

    assert_eq!(
        para_text(&model, 0),
        format!("{OBJ} world"),
        "insert_object must REPLACE the selected 'hello' with one object char, \
         leaving ' world' intact"
    );
    assert_eq!(
        object_count(&model, 0),
        1,
        "exactly one object entry minted"
    );
    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_none(),
        "the anchor must clear — no stale selection may survive the replace"
    );
    // Caret lands right after the object char (byte 3 in block 0).
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        DocCaret {
            block: 0,
            pos: BytePos(3)
        },
        "caret sits immediately after the inserted object"
    );
}

// ───────────────────────────────────────────────────────────────────────
// RD2 — undo / redo vs the structural edit that replaced a selection.
// Census: "undo/redo vs external edit". DOC (`RichDocAreaHandle::undo`, via
// `apply_history`): a restore sets `anchor = None` and clamps the caret. So
// undoing the insert_object of RD1 must restore "hello world" verbatim, retire
// the object entry, clear the selection, and land the caret in-bounds; redo
// must re-apply it. No stale selection may point past the restored buffer.
// EXPECT: GREEN.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn rd2_undo_redo_reconcile_selection_and_object_table() {
    let model = seeded("hello world");
    let (mut h, root, handle) = harness(model.clone());

    select_first(&mut h, 5);
    let original_selection =
        with_area(&h, root, |a| a.selection_for_test()).expect("real five-byte selection");
    assert_eq!(
        (original_selection.0.pos.0, original_selection.1.pos.0),
        (0, 5)
    );
    let _id = handle.insert_object(Rc::new(7u32) as Rc<dyn Any>);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(object_count(&model, 0), 1, "precondition: object inserted");

    // Undo the structural edit.
    assert!(handle.undo(), "undo applies");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        para_text(&model, 0),
        "hello world",
        "undo restores the pre-edit paragraph verbatim"
    );
    assert_eq!(
        object_count(&model, 0),
        0,
        "the object entry is retired on undo"
    );
    assert_eq!(
        with_area(&h, root, |a| a.selection_for_test()),
        Some(original_selection),
        "Undo restores the canonical pre-edit selection alongside the document"
    );
    // Caret must be a valid clamped position in the restored (longer) doc.
    let c = with_area(&h, root, |a| a.probe().doc_caret());
    assert_eq!(c.block, 0, "caret in the sole block");
    assert!(
        c.pos.0 <= "hello world".len(),
        "caret re-clamped in-bounds of the restored buffer; got {}",
        c.pos.0
    );

    // Redo re-applies the structural edit.
    assert!(handle.redo(), "redo applies");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        para_text(&model, 0),
        format!("{OBJ} world"),
        "redo re-applies the object replacement"
    );
    assert_eq!(
        object_count(&model, 0),
        1,
        "the object entry returns on redo"
    );
    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_none(),
        "redo leaves no stale selection"
    );
}

// ───────────────────────────────────────────────────────────────────────
// RD3 — toggle_format over a live selection.
// DOC (`RichDocAreaHandle::toggle_format`): "Toggle a run format over the
// selection". The op mutates the model (does not change text length), so the
// selection must SURVIVE it (endpoints unmoved) and the format must actually
// apply — the handle's `caret_format` reads Bold = fully-On across the span.
// EXPECT: GREEN.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn rd3_toggle_format_over_selection_preserves_it_and_applies() {
    let model = seeded("hello world");
    let (mut h, root, handle) = harness(model.clone());

    select_first(&mut h, 5); // "hello"
    let before = with_area(&h, root, |a| a.selection_for_test()).expect("selection live");
    dump(&mut h, "rd3_before_toggle_bold_selection.png");

    handle.toggle_format(RunFormat::Bold);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    dump(&mut h, "rd3_after_toggle_bold.png");

    // The text is unchanged and the selection endpoints are unmoved.
    assert_eq!(
        para_text(&model, 0),
        "hello world",
        "toggle_format changes no text"
    );
    let after = with_area(&h, root, |a| a.selection_for_test());
    assert_eq!(
        after,
        Some(before),
        "a length-preserving format op must leave the selection endpoints intact"
    );

    // The format actually landed: Bold reads fully-On across the span.
    let CaretFormat { bold, .. } = handle.caret_format();
    assert_eq!(
        bold,
        openapp_widgets::FormatState::On,
        "Bold must read fully-On over the still-live selection after the toggle"
    );
}

// ───────────────────────────────────────────────────────────────────────
// RD4 — IME composition in flight + programmatic insert_object, then commit.
// G208 ordinary-object commands refuse while native composition is active.
// Refusal preserves the live composition and its genuine commit; insertion is
// then permitted, and another composition preserves object/block identity.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn rd4_insert_object_during_composition_stays_coherent_on_commit() {
    let model = seeded("hello world");
    let (mut h, root, handle) = harness(model.clone());

    // Focus + caret at start, then begin an inline IME composition.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Point::new(PAD + 1.0, PAD + 8.0);
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    let sink = Rc::new(openapp_widgets_testkit::RecordingWindowSink::default());
    h.app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .bind_window_sink(sink.clone());
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ZZ".to_string(),
            cursor: Some((2, 2)),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    dump(&mut h, "rd4_during_composition_before_insert_object.png");

    assert!(
        with_area(&h, root, |a| a.preedit_for_test().is_some()),
        "native composition is actually live"
    );
    let revision = model.revision();
    let state = handle.edit_state();
    assert!(
        handle.insert_object(Rc::new(1u32) as Rc<dyn Any>).is_none(),
        "busy compatibility command must refuse"
    );
    {
        let _ = h.tick();
        let _ = h.tick();
    }
    dump(&mut h, "rd4_after_refused_object_mid_composition.png");
    assert_eq!(
        object_count(&model, 0),
        0,
        "no object is minted during composition"
    );
    assert_eq!(model.revision(), revision);
    assert_eq!(handle.edit_state(), state);
    assert_eq!(para_text(&model, 0), "hello world");
    assert!(with_area(&h, root, |a| a.preedit_for_test().is_some()));
    assert_eq!(
        sink.events()
            .iter()
            .filter(|e| matches!(e, openapp_widgets_testkit::WindowSinkEvent::ImeReset))
            .count(),
        0,
        "refusal must not cancel native input"
    );
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "QQ".to_string(),
        });
        let _ = h.tick();
        let _ = h.tick();
    }
    dump(&mut h, "rd4_after_genuine_commit.png");
    assert_eq!(
        model.borrow().block_count(),
        1,
        "no paragraph lost or duplicated"
    );
    assert_eq!(
        para_text(&model, 0),
        "QQhello world",
        "the original genuine commit lands exactly once"
    );
    assert_eq!(object_count(&model, 0), 0);
    assert!(with_area(&h, root, |a| a.preedit_for_test().is_none()));
    assert_eq!(
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .ime_state(),
        openapp_platform::ImeState::Idle
    );
    assert_eq!(
        sink.events()
            .iter()
            .filter(|e| matches!(e, openapp_widgets_testkit::WindowSinkEvent::ImeReset))
            .count(),
        0,
        "normal commit needs no forced platform reset"
    );
    let _id = handle
        .insert_object(Rc::new(1u32) as Rc<dyn Any>)
        .expect("ordinary insertion is admitted after composition");
    {
        let _ = h.tick();
        let _ = h.tick();
    }
    assert_eq!(object_count(&model, 0), 1);
    assert_eq!(para_text(&model, 0), format!("QQ{OBJ}hello world"));
    let after_external = format!("{OBJ}hello world");
    // The caret must be a valid clamped position.
    let c = with_area(&h, root, |a| a.probe().doc_caret());
    assert!(
        c.pos.0 <= para_text(&model, 0).len(),
        "caret in-bounds after the commit; got {} over len {}",
        c.pos.0,
        para_text(&model, 0).len()
    );
    h.compose("fresh", None);
    h.commit("QQ");
    let fresh = para_text(&model, 0);
    assert_eq!(
        fresh.matches("QQ").count(),
        2,
        "both genuine compositions commit exactly once"
    );
    assert_eq!(fresh.replace("QQ", ""), after_external);
    assert_eq!(object_count(&model, 0), 1);
    assert!(with_area(&h, root, |a| a.preedit_for_test().is_none()));
}
