//! Adversarial-conformance CARD B (C6 — async completion after teardown /
//! stale edit) — **RichDocArea embed / object renderers + format handle**.
//!
//! ## The adversary
//!
//! An app renders an inline object / embed (image, equation, chart) OFF the
//! main thread and delivers the result LATER — mutating the object's shared
//! payload, or driving a `RichDocAreaHandle` op (`insert_object`,
//! `toggle_format`, …). Between the snapshot and the delivery the document can
//! move on (an out-of-band model edit that invalidates the target caret) or
//! the whole view can be torn down (a reactive rebuild). This file drives each
//! race DETERMINISTICALLY through the real `HeadlessHarness` pipeline and
//! asserts the documented / most-defensible post-conditions with
//! band-aid-immune observables (live model + object-table state, the recording
//! renderer's measure count, whole-framebuffer equality), never no-crash alone.
//!
//! The teardown cell used to name the dropped-scope diagnostic among those
//! observables. Under the V2 signal token redesign a scope owns COMPUTATIONS
//! only and a cell rides its handles, so that panic is unreachable through a
//! held handle; the cell is re-baselined onto the property that replaced it —
//! an orphaned handle is INERT against the live tree — with the reasoning
//! written out at the test.
//!
//! Framedumps for the human review live under
//! `…/scratchpad/adversarial_framedumps/B/`.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_text::{BytePos, DocCaret, DocEmbedEvent, DocObjectRenderer, RichDocModel, RichStyle};
use openapp_widget::{dynamic, EventCtx, Sizable, UiEvent, WidgetApp};
use openapp_widgets::{container, rich_doc_area_shared, RichDocAreaHandle, TextAlign};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

fn caret(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// The app's inline-object payload: an interior-mutable reported size (the
/// "async render finished, here is the real size" channel).
struct TestObj {
    size: Cell<Size>,
}

/// A recording [`DocObjectRenderer`] — counts `measure` calls so a test can
/// prove the renderer is (not) re-invoked across a teardown / model edit.
#[derive(Clone)]
struct Recorder {
    measures: Rc<Cell<usize>>,
}

impl DocObjectRenderer for Recorder {
    fn measure(&self, payload: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        payload
            .downcast_ref::<TestObj>()
            .map(|o| o.size.get())
            .unwrap_or(Size {
                width: 20.0,
                height: 20.0,
            })
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
    fn handle(
        &self,
        _payload: &dyn Any,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> DocEmbedEvent {
        DocEmbedEvent::Ignored
    }
}

/// How many inline objects the LIVE document holds, counted off the document's
/// own text: `insert_object` writes one U+FFFC OBJECT REPLACEMENT CHARACTER per
/// object into the paragraph run (the same anchor the layout resolves against),
/// so this is the model's real state, not a widget-side tally.
fn inline_object_count(m: &RichDocModel) -> usize {
    m.full_text().matches('\u{FFFC}').count()
}

/// Seed a one-paragraph model `"pre<obj>post"` and return the shared model
/// plus the object payload `Rc` (interior-mutable size).
fn seeded_with_object() -> (openapp_text::SharedRichDocModel, Rc<dyn Any>) {
    let mut m = RichDocModel::new();
    m.push_paragraph("prepost", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(TestObj {
        size: Cell::new(Size {
            width: 30.0,
            height: 24.0,
        }),
    });
    m.insert_object(caret(0, 3), payload.clone());
    (openapp_text::SharedRichDocModel::new(m), payload)
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 1 — the headline C6 cell: an async completion delivered through a
// *held* `RichDocAreaHandle` AFTER the widget's owning build scope was torn
// down.
//
// NO_SPEC at the handle-API rustdoc level (teardown is undocumented), so this
// witness pins the framework's most-defensible coherent behavior. What that IS
// changed with the V2 signal token redesign, and the pin follows the contract
// rather than being weakened around it.
//
// ── V2 RE-BASELINE (signals-v2 token redesign) ──────────────────────────────
//
// V1: a `SignalScope` owned the signal CELLS minted while it was active. Every
// handle mutator writes the widget's `version` / `full_damage` Signals, minted
// in the per-build reactive scope, so disposing that scope made them DEAD cells
// and the next op hit `graph.rs::guard_signal_alive` — the legible
// dropped-scope diagnostic. This test asserted that panic.
//
// V2: a scope owns COMPUTATIONS (effects) and only computations; a `Signal<T>`
// cell rides its HANDLES' lifetimes exclusively (ARCH §4.3, `SignalScope`'s
// "What a scope owns"). The held `RichDocAreaHandle` is one of those handles,
// so tearing the build scope down cannot kill the cells it writes, and
// `guard_signal_alive` has nothing to fire on. The panic is UNREACHABLE by
// construction, so asserting it would be asserting a contract the framework no
// longer has.
//
// The hazard went QUIET, not away, so the pin moves onto the real safety
// property — a stronger claim than the panic was: an orphaned handle is
// **INERT against the live tree**. Three arms:
//
//   (a) NO PANIC — the V2 ownership contract, stated directly.
//   (b) THE OP LANDED — the insert really mutated the app's shared
//       `RichDocModel` (its object count grew). The handle is genuinely live;
//       without this arm (c) would also be satisfied by a handle that had
//       degenerated into a no-op stub, a DIFFERENT behavior wearing the same
//       green. Note this write is legitimate: the model is APP-owned and
//       outlives the widget. What must not happen is the third arm.
//   (c) INERT — the whole framebuffer after the stranded op + 3 ticks is
//       BYTE-IDENTICAL to the frame right after teardown. The torn-down
//       RichDocArea does not re-ink, resurrect, or perturb the live window,
//       even though the document it was showing just changed underneath it.
//
// (c) is non-vacuous: the mounted control proves the same op DOES move the
// rendered frame while mounted, and the teardown arm proves the frame really
// changed when the widget left (a paint-skip band-aid that tore nothing down
// fails that arm). A whole-framebuffer equality is band-aid-immune in a way
// `outcome.is_err()` never was — no diagnostic-message edit can drift it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn richdoc_handle_op_after_scope_teardown_is_inert_against_the_live_tree() {
    let model = openapp_text::SharedRichDocModel::new({
        let mut m = RichDocModel::new();
        m.push_paragraph("hello", RichStyle::plain());
        m
    });
    let show = Signal::new(true);
    let handles: Rc<RefCell<Vec<RichDocAreaHandle>>> = Rc::new(RefCell::new(Vec::new()));

    // V2 signals are owning handles (no `Copy`): the app body keeps its own
    // handle onto the SAME cell the `show.set(..)` below drives.
    let show_body = show.clone();
    let body = {
        let model = model.clone();
        let handles = handles.clone();
        move || {
            let model = model.clone();
            let handles = handles.clone();
            let view = dynamic(
                {
                    // V2 signals are owning handles (no `Copy`): the visibility
                    // closure takes its own clone of the SAME cell, so the
                    // `show.set(..)` below still drives it.

                    show_body.clone()
                },
                (),
                move |visible: &bool, _| {
                    if *visible {
                        let area = rich_doc_area_shared(model.clone());
                        handles.borrow_mut().push(area.handle());
                        // A `RichDocArea` is `IntrinsicFill` (grow 1 / basis 0) —
                        // it fills a DEFINITE parent but a bare `column()` hugs to
                        // basis 0 under the pass-through `Dynamic` and collapses to
                        // 0×0 (identically to `TextArea`). Mount it in a fill
                        // context so it renders (the pre-fix `c.max` no-hook-leaf
                        // that inflated the bare column was the sibling-displacing
                        // bug this fix removed).
                        container().fill().body(area)
                    } else {
                        container()
                    }
                },
            );
            WidgetApp::root(view)
        }
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(body);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handles.borrow().len(),
        1,
        "precondition: one build captured a handle"
    );
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/richdoc_c1_before_teardown",
    )
    .expect("scenario dump");

    // MOUNTED CONTROL — the op is live AND it moves the rendered frame, so the
    // inertness arm below is a real claim rather than a dead paint path.
    let handle = handles.borrow()[0].clone();
    let frame_before_mounted_insert = h.framebuffer_rgba();
    let objects_before = inline_object_count(&model.borrow());
    let obj: Rc<dyn Any> = Rc::new(TestObj {
        size: Cell::new(Size {
            width: 12.0,
            height: 12.0,
        }),
    });
    handle.insert_object(obj.clone());
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let mounted_frame = h.framebuffer_rgba();
    assert_eq!(
        inline_object_count(&model.borrow()),
        objects_before + 1,
        "precondition: a handle op lands in the shared model while mounted"
    );
    assert_ne!(
        mounted_frame, frame_before_mounted_insert,
        "precondition: while MOUNTED the same op repaints the window — so the \
         byte-equality assertion at the end of this test is a claim about \
         teardown, not about a paint path that never inks"
    );

    // Tear down: dispose the widget's per-build scope.
    show.set(false);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/B/richdoc_c1_after_teardown")
        .expect("scenario dump");

    // The teardown is REAL, not a paint skip: the frame changed when the
    // RichDocArea left.
    let torn_down_frame = h.framebuffer_rgba();
    assert_ne!(
        torn_down_frame, mounted_frame,
        "precondition: the teardown actually removed the RichDocArea from the \
         rendered tree (the frame changed)"
    );

    // The async render completion arrives through the held handle AFTER
    // teardown.
    //
    // (a) NO PANIC — wrapped in `catch_unwind` (hook silenced) so a regression
    //     that reintroduces one is reported here as a failed assertion rather
    //     than as an unrelated process abort.
    let prev = std::panic::take_hook();
    // The panic hook is a process-global `Box<dyn Fn + Send + Sync>`, so the
    // captured sink must be `Send + Sync` — `Arc<Mutex<_>>`, not `Rc<RefCell<_>>`.
    let msg: std::sync::Arc<std::sync::Mutex<Option<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    {
        let msg = msg.clone();
        std::panic::set_hook(Box::new(move |info| {
            *msg.lock().unwrap() = Some(info.to_string());
        }));
    }
    let obj2: Rc<dyn Any> = Rc::new(TestObj {
        size: Cell::new(Size {
            width: 8.0,
            height: 8.0,
        }),
    });
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        handle.insert_object(obj2);
    }));
    std::panic::set_hook(prev);

    assert!(
        outcome.is_ok(),
        "V2 ownership: a `Signal` cell rides its HANDLES' lifetimes, not the \
         scope's (a scope owns COMPUTATIONS only — ARCH §4.3). The held \
         RichDocAreaHandle keeps the `version` / `full_damage` cells alive \
         across the build scope's disposal, so a post-teardown op has no dead \
         cell to trip over and `guard_signal_alive` cannot fire. Got a panic: \
         {:?}",
        msg.lock().unwrap().clone()
    );

    // (b) THE OP LANDED in the APP-owned model — legitimate (the model outlives
    //     the widget), and proof the handle is fully live rather than a
    //     degenerate no-op that would satisfy (c) for the wrong reason.
    assert_eq!(
        inline_object_count(&model.borrow()),
        objects_before + 2,
        "the stranded handle is fully live: the post-teardown op reached the \
         app-owned RichDocModel. (If this stays at +1, the handle degraded into \
         a silent no-op — a different behavior that must not pass as 'inert'.)"
    );

    // (c) INERT. Even though the document the torn-down widget was showing just
    //     changed underneath it, the live tree does not move a single pixel.
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/richdoc_c1_after_stranded_op",
    )
    .expect("scenario dump");
    assert_eq!(
        h.framebuffer_rgba(),
        torn_down_frame,
        "an orphaned RichDocAreaHandle must be INERT against the live tree: \
         driving it after teardown must not re-ink, resurrect, or otherwise \
         perturb a single pixel of the rendered window"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 2 — the async result is delivered through a handle op AFTER the shared
// document moved on out-of-band (an external delete that leaves the handle's
// caret/anchor past the new end). Documented `commit` contract: the caret is
// re-clamped to the model. Band-aid-immune: no panic, the model text is intact
// (the op doesn't corrupt it), and select-all/read-back is coherent with the
// live, shrunken model — proving the stale caret was clamped, not indexed raw.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn richdoc_handle_op_after_external_model_shrink_clamps_and_stays_coherent() {
    let model = openapp_text::SharedRichDocModel::new({
        let mut m = RichDocModel::new();
        m.push_paragraph("the quick brown fox jumps", RichStyle::plain());
        m
    });
    let area = rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let a = RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Push the caret/anchor to the far end of the ORIGINAL text.
    handle.select_all();

    // The document moves on OUT OF BAND: delete most of the paragraph, leaving
    // "the" (3 bytes). The handle's caret/anchor now point past the new end.
    {
        let mut m = model.borrow_mut();
        let end = caret(0, m.paragraph(0).len().0);
        m.delete_range(caret(0, 3), end);
    }
    assert_eq!(
        model.borrow().full_text(),
        "the",
        "precondition: model shrank out-of-band"
    );

    // The async completion lands: a handle op that MUST clamp its stale caret.
    // `set_alignment` records + commits (the clamp path).
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        handle.set_alignment(TextAlign::Center);
    }));
    assert!(
        outcome.is_ok(),
        "a handle op after an out-of-band shrink must clamp its stale caret, not panic on an \
         out-of-bounds index"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/richdoc_c2_handle_op_after_shrink_coherent",
    )
    .expect("scenario dump");

    // Coherence: the op changed alignment, NOT the text; and select-all read
    // back through the live (shrunken) model is exactly the surviving text —
    // proving the caret/anchor machinery is clamped-coherent post-move.
    assert_eq!(
        model.borrow().full_text(),
        "the",
        "the op must not corrupt the live text"
    );
    handle.select_all();
    assert_eq!(
        handle.selected_text().map(|t| t.to_string()).as_deref(),
        Some("the"),
        "select-all over the moved-on model is coherent — the stale caret was clamped"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 3 — an async object-render completion (payload size mutation) is
// delivered while NO widget is mounted (the view was torn down). It must be
// FAIL-CLEAN: the shared model + payload survive, the torn-down renderer is
// never re-invoked, and a FRESH widget re-mounted over the same model measures
// the object again with its new size — proving the teardown + async mutation
// corrupted neither the model nor the object table.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn richdoc_object_render_completion_after_teardown_is_fail_clean() {
    let (model, payload) = seeded_with_object();
    let recorder = Recorder {
        measures: Rc::new(Cell::new(0)),
    };
    let show = Signal::new(true);

    // V2 signals are owning handles (no `Copy`): the app body keeps its own
    // handle onto the SAME cell the `show.set(..)` below drives.
    let show_body = show.clone();
    let body = {
        let model = model.clone();
        let recorder = recorder.clone();
        move || {
            let model = model.clone();
            let recorder = recorder.clone();
            let view = dynamic(
                {
                    // V2 signals are owning handles (no `Copy`): the visibility
                    // closure takes its own clone of the SAME cell, so the
                    // `show.set(..)` below still drives it.

                    show_body.clone()
                },
                (),
                move |visible: &bool, _| {
                    if *visible {
                        let area =
                            rich_doc_area_shared(model.clone()).object_renderer(recorder.clone());
                        // Fill context — an `IntrinsicFill` `RichDocArea` collapses
                        // in a bare `column()` under the pass-through `Dynamic`
                        // (see the handle-op cell above).
                        container().fill().body(area)
                    } else {
                        container()
                    }
                },
            );
            WidgetApp::root(view)
        }
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(body);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let measured_mounted = recorder.measures.get();
    assert!(
        measured_mounted >= 1,
        "precondition: the mounted widget measured the object"
    );
    openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/B/richdoc_c3_mounted_object")
        .expect("scenario dump");

    // Tear the view down.
    show.set(false);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let measured_after_teardown = recorder.measures.get();
    openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/B/richdoc_c3_after_teardown")
        .expect("scenario dump");

    // The async render finishes AFTER teardown: mutate the (still-shared)
    // payload's reported size. No mounted widget → the renderer is never called.
    payload
        .downcast_ref::<TestObj>()
        .expect("payload is a TestObj")
        .size
        .set(Size {
            width: 64.0,
            height: 48.0,
        });
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        recorder.measures.get(),
        measured_after_teardown,
        "no widget is mounted — the async payload mutation must not re-invoke the renderer"
    );

    // FAIL-CLEAN + no corruption: the model + object table survived the
    // teardown and the async mutation. Re-mount a fresh widget over the SAME
    // model; it must measure the object again (fresh version-keyed cache),
    // picking up the new size — no panic, no lost object.
    show.set(true);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/richdoc_c3_remounted_object",
    )
    .expect("scenario dump");
    assert!(
        recorder.measures.get() > measured_after_teardown,
        "a fresh widget re-mounted over the surviving model must re-measure the object \
         (proving neither the model nor the object table was corrupted by teardown + async \
         payload mutation)"
    );
    // The object is still exactly one addressable char in the model.
    let obj_count = {
        let m = model.borrow();
        (0..m.block_count())
            .filter_map(|i| m.block(i).as_paragraph())
            .map(|p| p.text().objects().count())
            .sum::<usize>()
    };
    assert_eq!(
        obj_count, 1,
        "the object survived teardown + async mutation intact"
    );
}
