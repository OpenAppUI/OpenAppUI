//! **E2 enabler, wave 2 — mode-parity + end-to-end witnesses for the
//! RichDocArea context-menu / hover seams.**
//!
//! The chip's P3 promise, proven live: both seams speak MODEL vocabulary and
//! ride the mode-agnostic `DocViewTransform`, so the SAME document reports
//! the SAME payloads whether the widget is in continuous or paged
//! presentation — the paged view reuses the seams unchanged. Plus the
//! full consumer round-trip: a policy menu row whose action mutates the
//! SHARED document model (a table row insert), observed in the model.
//!
//! # Band-aid immunity (AP#15)
//!
//! Geometry is taken from the widget's OWN `block_rects` query (Card B3 —
//! the same fragments the paint walk places), never re-derived from
//! constants, so the parity assertions hold under any layout change that
//! keeps the two presentations honest. Observables:
//!
//! 1. **Menu-request parity** — right-clicks at the 25% / 75% width points
//!    of a 1×2 table's own fragment rect resolve to cells (0,0) / (0,1)
//!    with identical `block_index` / `block_id` / `block_kind` in BOTH
//!    presentations.
//! 2. **Hover parity + paged col edge** — the same fractional points
//!    classify to the same `DocHoverTarget` cells in both presentations,
//!    and the column MIDLINE (the col-0/col-1 boundary of an equal split)
//!    reports `DocTableEdge::Col { 0 }` in the PAGED view too.
//! 3. **End-to-end table op** — firing the policy menu's row (the real
//!    `Menu` row dispatch, not a direct closure call) drives the app action
//!    through the surfaced `RichDocAreaHandle::insert_table_row` mirror
//!    (G28 K8) — the widget's own history/damage path, not a raw shared-model
//!    poke — and the table grows 2 → 3 rows.
//! 4. **Modifier threading** — a Shift+right-click's request carries
//!    `modifiers.shift` (the alternate-menu seam).
//! 5. **Rule kind** — hovering a rule block's own band reports
//!    `DocBlockKind::Rule` with no cell.
//!
//! # AP#18 revert-replay
//!
//! Rewiring `block_at_point` / `cell_addr_in_block` off the shared
//! `DocViewTransform` (e.g. back to continuous-only math) re-REDs the
//! paged arms of 1/2; dropping the modifier threading re-REDs 4; breaking
//! the entry-action plumb re-REDs 3 (the model never grows).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{Popup, WidgetApp};
use openapp_widgets::{
    rich_doc_area_shared, DocBlockKind, DocHoverReporter, DocMenuTarget, DocTableEdge, Menu,
    MenuDefaults, MenuRequest, MenuTarget, RichDocArea,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};

/// Block indices: seed paragraph 0, table 1, trailing paragraph 2.
const TABLE_BLOCK: usize = 1;

/// The compact page the paged arms carve (the `rda_mode_matrix` shape —
/// small enough that page 0 is fully on-screen at scroll 0).
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(420.0)
        .with_page_height(300.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

/// A model with a `rows`×`cols` table at block 1, page setup pre-set so the
/// SAME model drives both presentations.
fn table_model(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

type RequestLog = Rc<RefCell<Vec<MenuRequest>>>;

/// The request's document target.
fn doc(req: &MenuRequest) -> &DocMenuTarget {
    match &req.target {
        MenuTarget::Document(target) => target,
        MenuTarget::Host => panic!("a RichDocArea request names its document target, got Host"),
    }
}
/// Present-or-absent toggle for the op-row (the app-side "insert row below"
/// menu action). When `Some`, `harness` prepends a menu row whose `'static`
/// closure drives the surfaced `RichDocAreaHandle::insert_table_row` mirror
/// (G28 K8) through the widget's OWN history + damage path. Note: the
/// widget-tier `RichDocArea::insert_table_row` is `with_area`-only and
/// unreachable from such a menu closure — the K8 handle mirror is what closed
/// this gap, so the action no longer has to fall back to a raw
/// `RichDocModel::insert_row` on the shared model (which bypassed history,
/// damage, and the FT-9 gate).
type ModelSlot = openapp_text::SharedRichDocModel;

/// Mount a `RichDocArea` (continuous or paged) with the recording policy
/// and a hover reporter attached. `answer_menu = false` → the policy logs
/// the request but answers `None` (no popup — lets a test right-click
/// repeatedly without a mounted menu swallowing the next click);
/// `with_op_row` prepends the handle-driving "insert row below" row.
fn harness(
    paged: bool,
    model: openapp_text::SharedRichDocModel,
    log: RequestLog,
    reporter: DocHoverReporter,
    op_model: Option<ModelSlot>,
    answer_menu: bool,
    with_op_row: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let log = Rc::clone(&log);
        let has_op_model = op_model.is_some();
        let mut area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .with_hover_reporter(reporter.clone());
        // Grab a handle sharing the widget's state BEFORE the builder moves the
        // area into the app closure — the op-row action drives the surfaced
        // handle-tier table op (G28 K8), routed through the widget's own
        // history/damage path, NOT a raw shared-model mutation.
        let handle = area.handle();
        // W5 (A6-15): the app resolves the target from its own last request
        // and drives the surfaced `RichDocAreaHandle::insert_table_row` mirror
        // when the row's id arrives — the reactive successor of the row closure.
        area.context_menu_activated().listen({
            let handle = handle.clone();
            let log = Rc::clone(&log);
            move |id| {
                if id.as_str() == "e2.insert-row-below" {
                    let req = log
                        .borrow()
                        .last()
                        .cloned()
                        .expect("a request preceded the row");
                    let req = doc(&req);
                    let at = req.cell.map(|c| c.row + 1).unwrap_or(0);
                    handle.insert_table_row(handle.block_id_for_test(req.block_index), at);
                }
            }
        });
        // U4-5: configure presentation before attaching the shared carrier.
        if paged {
            area = area.paged(true);
        }
        let area = area.context_menu(move |req: &MenuRequest, defaults: MenuDefaults| {
            log.borrow_mut().push(req.clone());
            if !answer_menu {
                return None;
            }
            // Replace-all shape (the default rows are deliberately ignored
            // here) — mode PARITY of the request payload is what this suite
            // pins.
            let mut rows = Vec::new();
            if with_op_row && has_op_model {
                // W5 (A6-15): the row carries its `ActionId`; the app performs
                // the op from its `context_menu_activated()` subscription below.
                rows.push(defaults.item("e2-insert-row-below", "e2.insert-row-below"));
            }
            rows.push(defaults.item("e2-noop", "test.e2-noop"));
            Some(Menu::new(rows))
        });
        WidgetApp::root(area)
    });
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
    // Resolve the editor's native identity under the carrier.
    let roots = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .find(openapp_platform::query::Query::type_name("RichDocArea"));
    assert_eq!(
        roots.len(),
        1,
        "one native document host under the context carrier"
    );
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

/// The block's own placed fragment rect, from the widget's `block_rects`
/// query (content coordinates == window coordinates at scroll 0 for a root
/// widget) — the SSOT geometry both presentations publish.
fn block_band(h: &HeadlessHarness<WidgetApp>, root: WidgetId, block: usize) -> Rect {
    let id = with_area(h, root, |a| {
        let m = a.model_rc_for_test();
        m.borrow().block(block).id()
    });
    let rects = with_area(h, root, |a| a.handle().block_rects(id));
    assert_eq!(
        rects.len(),
        1,
        "an atomic block places exactly one fragment (got {rects:?})"
    );
    // These root fixtures have no scrolling: the published content band is
    // an independent native input oracle under this verified identity placement.
    let owner = h.widget_bounds(root).expect("native editor allocation");
    assert_eq!((owner.origin.x, owner.origin.y), (0.0, 0.0));
    let band = rects[0].rect;
    Rect::new(
        band.origin.x,
        band.origin.y,
        band.size.width,
        band.size.height,
    )
}

/// A point at fractional `(fx, fy)` of `band`.
fn frac(band: Rect, fx: f32, fy: f32) -> Point {
    openapp_geo::space::Point::new(
        band.origin.x + band.size.width * fx,
        band.origin.y + band.size.height * fy,
    )
}

fn right_click(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = pos;
        let __w606_input_2 = Modifiers::default();
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let modifiers: Modifiers = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Right,
                    modifiers,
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
}

/// Fire row `row` of the mounted topmost popup's `Menu`.
///
/// Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its ITEMS —
/// the RUNTIME resolves the row under a press — so the fire goes through the
/// runtime: the pointer moves onto row `row`'s band (`Menu::row_anchor_rect`,
/// the menu's one row geometry, at its committed origin) and presses and
/// releases there.
fn fire_menu_row(h: &mut HeadlessHarness<WidgetApp>, row: usize) {
    let (pos, bounds) = {
        let runtime = h
            .app()
            .runtime(h.window_id())
            .expect("the harness's runtime");
        let id = runtime
            .popup_stack_topmost_id()
            .expect("a popup must be mounted to fire a row")
            .widget_id();
        let arena = runtime.arena();
        let popup = (arena.get(id).expect("mounted popup present in arena") as &dyn std::any::Any)
            .downcast_ref::<Popup>()
            .expect("topmost popup is a Popup");
        let mut kids = Vec::new();
        openapp_widget::Widget::children(popup, &mut kids);
        let menu_id = *kids.first().expect("popup has a content child");
        let menu = (arena.get(menu_id).expect("menu content present in arena")
            as &dyn std::any::Any)
            .downcast_ref::<Menu>()
            .expect("popup content is a Menu");
        let bounds = runtime
            .bounds_snapshot_for_test()
            .iter()
            .find(|(w, _)| *w == menu_id)
            .map(|(_, r)| *r)
            .expect("the mounted menu has committed bounds");
        let band = menu
            .row_anchor_rect(row)
            .unwrap_or_else(|| panic!("the menu has no row {row}"));
        let pos = openapp_geo::space::Point::new(
            bounds.origin.x + band.origin.x + 10.0,
            bounds.origin.y + band.origin.y + band.size.height / 2.0,
        );
        (pos, bounds)
    };
    // Fail LOUDLY if the target row lies outside the committed rect (e.g. the
    // menu was viewport-clamped): the press would resolve no row and fire
    // nothing, turning a real routing regression into a green test.
    assert!(
        pos.y < bounds.origin.y + bounds.size.height,
        "row {row} (y = {}) is OUTSIDE the menu's committed rect {bounds:?} — widen \
         the window rather than weakening this assertion",
        pos.y
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Default::default(),
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
        }
        .build(),
    );
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — menu-request cell parity across presentations.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn menu_request_cell_parity_across_presentations() {
    on_main(|| {
        let mut per_mode: Vec<Vec<(usize, DocBlockKind, Option<CellAddr>)>> = Vec::new();
        for paged in [false, true] {
            let model = table_model(1, 2);
            let log: RequestLog = Rc::default();
            let (mut h, root) = harness(
                paged,
                model.clone(),
                Rc::clone(&log),
                DocHoverReporter::new(),
                None,
                false,
                false,
            );
            let band = block_band(&h, root, TABLE_BLOCK);
            // Left half, then right half of the equal 1×2 split.
            right_click(&mut h, frac(band, 0.25, 0.5));
            right_click(&mut h, frac(band, 0.75, 0.5));
            let reqs = log.borrow();
            assert_eq!(reqs.len(), 2, "paged={paged}: policy invoked per click");
            per_mode.push(
                reqs.iter()
                    .map(doc)
                    .map(|r| (r.block_index, r.block_kind, r.cell))
                    .collect(),
            );
            // The stable id round-trips to the model's table in EITHER mode.
            for r in reqs.iter().map(doc) {
                assert_eq!(
                    r.block_id,
                    model.borrow().block(TABLE_BLOCK).id(),
                    "paged={paged}: stable id of the clicked table"
                );
            }
        }
        let expect = vec![
            (TABLE_BLOCK, DocBlockKind::Table, Some(CellAddr::new(0, 0))),
            (TABLE_BLOCK, DocBlockKind::Table, Some(CellAddr::new(0, 1))),
        ];
        assert_eq!(per_mode[0], expect, "continuous payloads");
        assert_eq!(
            per_mode[0], per_mode[1],
            "PARITY: the paged view reports byte-identical model payloads"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — hover parity + the paged col-boundary classification.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn hover_parity_and_paged_col_edge() {
    on_main(|| {
        let mut per_mode: Vec<Vec<(Option<CellAddr>, Option<DocTableEdge>)>> = Vec::new();
        for paged in [false, true] {
            let model = table_model(1, 2);
            let reporter = DocHoverReporter::new();
            let (mut h, root) = harness(
                paged,
                model,
                Rc::default(),
                reporter.clone(),
                None,
                false,
                false,
            );
            let band = block_band(&h, root, TABLE_BLOCK);
            let mut seen = Vec::new();
            // Cell interiors, then the exact column midline (the col-0/col-1
            // boundary of an equal split).
            // 1px past the midline: robustly in col 1, still deep inside the
            // boundary slop band (no float knife-edge on the exact boundary).
            let past_mid = openapp_geo::space::Point::new(
                band.origin.x + band.size.width * 0.5 + 1.0,
                band.origin.y + band.size.height * 0.5,
            );
            for pos in [frac(band, 0.25, 0.5), frac(band, 0.75, 0.5), past_mid] {
                h.mouse_move(pos);
                let t = reporter
                    .target()
                    .unwrap_or_else(|| panic!("paged={paged}: target at {pos:?}"));
                assert_eq!(t.block_index, TABLE_BLOCK, "paged={paged}");
                assert_eq!(t.block_kind, DocBlockKind::Table, "paged={paged}");
                seen.push((t.cell, t.table_edge));
            }
            per_mode.push(seen);
        }
        let expect = vec![
            (Some(CellAddr::new(0, 0)), None),
            (Some(CellAddr::new(0, 1)), None),
            // Just past the midline: cell (0,1), within col-0's boundary band.
            (
                Some(CellAddr::new(0, 1)),
                Some(DocTableEdge::Col { index: 0 }),
            ),
        ];
        assert_eq!(per_mode[0], expect, "continuous hover classifications");
        assert_eq!(
            per_mode[0], per_mode[1],
            "PARITY: paged hover reports byte-identical classifications"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — end-to-end: menu row → handle op → model grows a row.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn menu_row_action_inserts_table_row_end_to_end() {
    on_main(|| {
        let model = table_model(2, 2);
        let log: RequestLog = Rc::default();
        let (mut h, root) = harness(
            false,
            model.clone(),
            Rc::clone(&log),
            DocHoverReporter::new(),
            Some(model.clone()),
            true,
            true,
        );

        assert_eq!(
            model.borrow().block(TABLE_BLOCK).as_table().unwrap().rows(),
            2,
            "precondition: 2 rows"
        );
        let band = block_band(&h, root, TABLE_BLOCK);
        right_click(&mut h, frac(band, 0.25, 0.25));
        assert_eq!(log.borrow().len(), 1, "policy invoked");

        fire_menu_row(&mut h, 0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            model.borrow().block(TABLE_BLOCK).as_table().unwrap().rows(),
            3,
            "the fired menu row drove the app action — the MODEL grew a row"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — Shift+right-click threads the modifiers.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn shift_right_click_threads_modifiers() {
    on_main(|| {
        let model = table_model(1, 2);
        let log: RequestLog = Rc::default();
        let (mut h, root) = harness(
            false,
            model,
            Rc::clone(&log),
            DocHoverReporter::new(),
            None,
            false,
            false,
        );
        let band = block_band(&h, root, TABLE_BLOCK);
        let mods = Modifiers::NONE.with_shift(true);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = frac(band, 0.25, 0.5);
            let __w606_input_2 = mods;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Right,
                        modifiers,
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
        assert_eq!(reqs.len(), 1);
        assert!(
            reqs[0].modifiers.shift,
            "the request carries the Shift held at right-click time"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 5 — hovering a rule block reports the Rule kind.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn hover_rule_reports_rule_kind() {
    on_main(|| {
        let mut m = RichDocModel::new();
        m.push_paragraph("above the rule", RichStyle::plain());
        m.insert_rule_after_block(0);
        let model = openapp_text::SharedRichDocModel::new(m);
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(
            false,
            model,
            Rc::default(),
            reporter.clone(),
            None,
            false,
            false,
        );
        let band = block_band(&h, root, 1);
        h.mouse_move(frac(band, 0.5, 0.5));
        let t = reporter.target().expect("a target over the rule");
        assert_eq!(t.block_index, 1);
        assert_eq!(t.block_kind, DocBlockKind::Rule);
        assert_eq!(t.cell, None);
        assert_eq!(t.object, None);
    });
}
