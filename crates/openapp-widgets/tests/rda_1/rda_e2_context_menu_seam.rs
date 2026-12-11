//! **E2 enabler — RichDocArea `.context_menu(..)` seam witnesses.**
//!
//! The document tier's app-facing context-menu policy: on right-click the
//! widget resolves WHAT was clicked into a model-vocabulary
//! request's document target (`MenuTarget::Document(DocMenuTarget)`, card
//! w5-192; was `DocMenuRequest`) (caret, block index + stable id + kind, table cell
//! address, inline-object id, in-selection flag) and hands it to the
//! installed policy; `Some(menu)` pops through the family presenter,
//! `None` suppresses. Absent policy = the family-default text/correction
//! menu, pinned here so the seam's default cannot drift.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables are REAL runtime / model state — the recorded request the
//! LIVE dispatch built (not a synthesized one), `popup_stack_depth`, and
//! the mounted `Popup<Menu>`'s actual row labels (the
//! `spec_red_p6_correction_menu_mounts` introspection idiom):
//!
//! 1. **Table cell** — right-click at the CENTER of cell (1,2) of a 2×3
//!    table: the request carries `block_kind == Table`, the table's block
//!    index + stable id, `cell == Some((1,2))`, and the policy's menu
//!    MOUNTS (depth 0 → 1) with exactly the policy's row labels.
//! 2. **Inline object** — right-click inside an object's painted
//!    placeholder rect: the request carries `object == Some(<minted id>)`
//!    on a `Paragraph` block.
//! 3. **Policy `None` = suppression** — the right-click is consumed and
//!    NOTHING mounts (depth stays 0): an installed policy REPLACES the
//!    default rows (no default-menu fallback).
//! 4. **Absent policy = family default** — without `.context_menu(..)`
//!    the same right-click mounts the default editable-text menu
//!    (`context-menu-select-all` key under the translator-free harness).
//! 5. **`in_selection`** — a right-click inside a live select-all reports
//!    `true`; the selection-free clicks of (1)/(2) report `false`.
//! 6. **Cell-edit containment (FT-5)** — while a table cell edit is LIVE,
//!    right-click stays suppressed: the policy is NOT consulted and no
//!    menu mounts.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `doc_menu` branch in `open_context_menu` re-REDs 1-3
//! (the policy is never called / the default rows mount instead);
//! reverting the request assembly (`menu_request_at`) re-REDs the
//! payload assertions; reverting the FT-5 whitelist right-click arm
//! re-REDs 6.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

#[path = "../style_support/native_doc_observer.rs"]
mod native_doc_observer;

use openapp_widget::Styled as _;
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_paint::{Color, Paint};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{BytePos, DocCaret, DocEmbedEvent, ObjectId, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, WidgetApp};
use openapp_widgets::{
    rich_doc_area_shared, DocBlockKind, DocMenuTarget, Menu, MenuDefaults, MenuRequest, MenuTarget,
    RichDocArea,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// The table block index: `RichDocModel::new` seeds one paragraph (block 0),
/// `insert_table_block` splices the table after it (block 1) plus a trailing
/// paragraph (block 2).
const TABLE_BLOCK: usize = 1;

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1.
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

/// The shared recorder the policy writes the LIVE dispatch-built request
/// into (plus what the policy answered).
type RequestLog = Rc<RefCell<Vec<MenuRequest>>>;

/// The request's document target (card w5-192: the `Document` arm of the one
/// door's `MenuTarget`).
fn doc(req: &MenuRequest) -> &DocMenuTarget {
    match &req.target {
        MenuTarget::Document(target) => target,
        MenuTarget::Host => panic!("a RichDocArea request names its document target, got Host"),
    }
}

/// Mount a `RichDocArea` over `model` with the recording policy installed:
/// every request is logged; `answer_menu` decides whether a menu (two
/// fixed rows) is returned.
fn harness_with_policy(
    model: openapp_text::SharedRichDocModel,
    log: RequestLog,
    answer_menu: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let log = Rc::clone(&log);
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .context_menu(move |req: &MenuRequest, defaults: MenuDefaults| {
                log.borrow_mut().push(req.clone());
                // Deliberately IGNORES the default rows: this suite pins the
                // replace-all shape (the compose shape is pinned by
                // `rda_e2_context_menu_compose`).
                answer_menu.then(|| {
                    Menu::new(vec![
                        defaults.item("e2-row-above", "test.e2-row-above"),
                        defaults.item("e2-remove-table", "test.e2-remove-table"),
                    ])
                })
            });
        WidgetApp::root(area)
    });
    finish_harness(app)
}

/// Mount a `RichDocArea` over `model` with NO policy (the family default).
fn harness_default(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        WidgetApp::root(area)
    });
    finish_harness(app)
}

fn finish_harness(app: WidgetApp) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    finish_harness_with_probe(app, None)
}

fn finish_harness_with_probe(
    app: WidgetApp,
    probe: Option<openapp_paint::test_support::NativeFillProbe>,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    if let Some(probe) = probe {
        h.observe_native_fills(probe);
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // A custom policy attaches a transparent carrier.
    let roots = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .find(openapp_platform::query::Query::type_name("RichDocArea"));
    assert_eq!(roots.len(), 1, "one native document editor");
    let root = roots[0];
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

/// The center of table cell (row, col) in window space.
fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn popup_depth(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Read the mounted topmost popup's `Menu` item labels in row order, or
/// `None` if no popup is mounted / the topmost widget is not a `Popup<Menu>`
/// (the `spec_red_p6_correction_menu_mounts` introspection idiom). Delegates
/// to the shared `common::popup_menu_labels` harness helper.
fn labels(h: &HeadlessHarness<WidgetApp>) -> Option<Vec<String>> {
    common::popup_menu_labels(h.app().runtime(WindowId::MAIN).expect("MAIN runtime"))
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 + 5(false-arm) — table-cell right-click: correct cell
// address in the request, the policy's menu mounts with its labels.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn table_cell_right_click_carries_cell_address_and_mounts_policy_menu() {
    on_main(|| {
        let log: RequestLog = Rc::default();
        let model = model_with_table(2, 3);
        let (mut h, root) = harness_with_policy(model.clone(), log.clone(), true);

        assert_eq!(popup_depth(&h), 0, "no popup before the right-click");
        let pos = cell_center(&h, root, 1, 2);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = pos;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Right,
                        modifiers: Modifiers::default(),
                        click_count: 1,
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

        // The LIVE dispatch invoked the policy exactly once, with the
        // model-vocabulary payload of the clicked cell.
        let reqs = log.borrow();
        assert_eq!(reqs.len(), 1, "policy invoked exactly once per open");
        let req = doc(&reqs[0]);
        assert_eq!(req.block_index, TABLE_BLOCK, "table block index");
        assert_eq!(req.block_kind, DocBlockKind::Table, "table block kind");
        assert_eq!(
            req.block_id,
            model.borrow().block(TABLE_BLOCK).id(),
            "stable block id of the clicked table"
        );
        assert_eq!(
            req.cell,
            Some(CellAddr::new(1, 2)),
            "the clicked cell's address"
        );
        assert_eq!(req.object, None, "no inline object under a table click");
        assert!(!req.in_selection, "nothing selected — in_selection false");
        assert_ne!(
            req.caret.block, TABLE_BLOCK,
            "the caret clamps to a PARAGRAPH, never the atomic table block"
        );
        // The position is the window-space click point (identity map for an
        // unscrolled root widget).
        let at = reqs[0].position;
        assert!(
            (at.x - pos.x).abs() < 0.5 && (at.y - pos.y).abs() < 0.5,
            "position == the click point for the unscrolled root: {at:?} vs {pos:?}"
        );
        drop(reqs);

        // The policy's menu MOUNTED with exactly its rows — not the
        // default text rows.
        assert_eq!(popup_depth(&h), 1, "the policy menu mounts (depth 0 → 1)");
        let rows = labels(&h).expect("a Popup<Menu> must be mounted");
        assert_eq!(
            rows,
            vec!["e2-row-above".to_owned(), "e2-remove-table".to_owned()],
            "exactly the policy's rows — the default rows are replaced"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — inline-object right-click carries the object id.
// ──────────────────────────────────────────────────────────────────────────

/// Minimal recording object renderer: fixed measure, paints a fill and
/// records the painted rect so the test can aim inside it.
#[derive(Clone)]
struct ObjRecorder {
    paints: native_doc_observer::NativeRects,
}

struct ObjPayload;

impl openapp_text::DocObjectRenderer for ObjRecorder {
    fn measure(&self, _payload: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 40.0,
            height: 16.0,
        }
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.paints.record_call();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(210, 20, 170)));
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

#[test]
fn inline_object_right_click_carries_object_id() {
    on_main(|| {
        // "he\u{FFFC}llo" — an inline object spliced at byte 2 of block 0.
        let mut m = RichDocModel::new();
        m.push_paragraph("hello", RichStyle::plain());
        let payload: Rc<dyn Any> = Rc::new(ObjPayload);
        let (_c, minted): (DocCaret, ObjectId) = m.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(2),
            },
            payload,
        );
        let model = openapp_text::SharedRichDocModel::new(m);

        let log: RequestLog = Rc::default();
        let recorder = ObjRecorder {
            paints: native_doc_observer::NativeRects::new(Color::rgb(210, 20, 170), false),
        };
        let paints = recorder.paints.clone();
        let log_in = Rc::clone(&log);
        let model_in = model.clone();
        let app = WidgetApp::new(move || {
            let log = Rc::clone(&log_in);
            let area = rich_doc_area_shared(model_in.clone())
                .font_size(16.0)
                .object_renderer(recorder.clone())
                .context_menu(move |req: &MenuRequest, defaults: MenuDefaults| {
                    log.borrow_mut().push(req.clone());
                    Some(Menu::new(vec![
                        defaults.item("e2-object-row", "test.e2-object-row")
                    ]))
                });
            WidgetApp::root(area)
        });
        let (mut h, _root) = finish_harness_with_probe(app, Some(paints.probe()));

        let rect = *paints.borrow().last().expect("object painted");
        let pos = openapp_geo::space::Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = pos;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Right,
                        modifiers: Modifiers::default(),
                        click_count: 1,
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

        let reqs = log.borrow();
        assert_eq!(reqs.len(), 1, "policy invoked exactly once");
        let req = doc(&reqs[0]);
        assert_eq!(req.block_index, 0, "the object's paragraph block");
        assert_eq!(req.block_kind, DocBlockKind::Paragraph, "paragraph kind");
        assert_eq!(
            req.object,
            Some(minted),
            "the request carries the MINTED object id"
        );
        assert_eq!(req.cell, None, "no table cell on a paragraph click");
        assert!(!req.in_selection, "nothing selected");
        drop(reqs);
        assert_eq!(popup_depth(&h), 1, "the policy menu mounts");
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — policy `None` suppresses: nothing mounts, ever.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn policy_none_suppresses_menu_entirely() {
    on_main(|| {
        let log: RequestLog = Rc::default();
        let model = model_with_table(2, 3);
        let (mut h, root) = harness_with_policy(model, Rc::clone(&log), false);

        let pos = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = pos;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Right,
                        modifiers: Modifiers::default(),
                        click_count: 1,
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
            log.borrow().len(),
            1,
            "the policy WAS consulted (this is suppression, not a dead seam)"
        );
        assert_eq!(
            popup_depth(&h),
            0,
            "policy `None` = deliberate suppression — no menu, no default fallback"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — absent policy: the family-default menu is pinned.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn absent_policy_mounts_family_default_menu() {
    on_main(|| {
        with_mock_backend(|| {
            let mut m = RichDocModel::new();
            m.push_paragraph("hello world", RichStyle::plain());
            let model = openapp_text::SharedRichDocModel::new(m);
            let (mut h, _root) = harness_default(model);

            // A point inside the first text line (PAD = 16, font 16).
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = openapp_geo::space::Point::new(30.0, 24.0);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Right,
                            modifiers: Modifiers::default(),
                            click_count: 1,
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

            assert_eq!(popup_depth(&h), 1, "the default menu mounts");
            let rows = labels(&h).expect("a Popup<Menu> must be mounted");
            // Translator-free harness: `tr!` echoes keys. No selection and
            // an EMPTY mock clipboard → exactly the Select All row.
            assert_eq!(
                rows,
                vec!["Select All".to_owned()],
                "the family-default editable-text rows, unchanged"
            );
        });
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 5 — in_selection: a click inside a live select-all is true.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn right_click_inside_selection_reports_in_selection() {
    on_main(|| {
        let mut m = RichDocModel::new();
        m.push_paragraph("hello world", RichStyle::plain());
        let model = openapp_text::SharedRichDocModel::new(m);

        let log: RequestLog = Rc::default();
        let (mut h, root) = harness_with_policy(model, Rc::clone(&log), true);

        with_area(&h, root, |a| a.handle().select_all());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(30.0, 24.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Right,
                        modifiers: Modifiers::default(),
                        click_count: 1,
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

        let reqs = log.borrow();
        assert_eq!(reqs.len(), 1, "policy invoked once");
        assert!(
            doc(&reqs[0]).in_selection,
            "a right-click inside the live select-all reports in_selection"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 6 — FT-5: right-click during a LIVE cell edit stays suppressed
// (the policy is not consulted; nothing mounts).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn live_cell_edit_keeps_right_click_suppressed_from_policy() {
    on_main(|| {
        let log: RequestLog = Rc::default();
        let model = model_with_table(2, 2);
        let (mut h, root) = harness_with_policy(model, Rc::clone(&log), true);

        // A left click on a cell begins the cell edit (the GR3 boundary).
        let pos = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = pos;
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
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert!(
            with_area(&h, root, |a| a.editing_cell_for_test().get().is_some()),
            "precondition: the cell edit is LIVE"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = pos;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Right,
                        modifiers: Modifiers::default(),
                        click_count: 1,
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
            log.borrow().len(),
            0,
            "FT-5: the policy is NOT consulted while a cell edit is live"
        );
        assert_eq!(popup_depth(&h), 0, "and nothing mounts");
    });
}
