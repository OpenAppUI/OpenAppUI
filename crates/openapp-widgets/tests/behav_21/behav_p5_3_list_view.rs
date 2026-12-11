//! **B18 (p5-3-15 slice) — `ListView` selection / scroll / item_template.**
//! Phase 5.3 p5-3-15. INDEX behavioral registry row B18 ("selection/scroll
//! (ListView)").
//!
//! Three band-aid-immune behavioral witnesses + a D3 boundary arm, driving the
//! genuine production path through `ListView`'s `Widget::handle` /
//! `Renderable::paint` / `scroll_to_index`. The observables are REAL: a
//! `Selection<usize>` BitSet membership read, the painted selection-overlay
//! rect+color, the shipped `ScrollController` clamped offset, and a per-call
//! `item_template` spy proving the paint-only-visible-window contract holds at
//! the `ListView` layer (NOT eager-all-N).
//!
//! ## Harness shape
//!
//! All bodies route through the `on_main` single-worker serializer (the
//! `task_7cb0d392` flake guard — the main-thread-pinned signals runtime is
//! never touched off a fresh cargo OS thread). Events are dispatched by
//! constructing an `EventCtx::new(...)` and calling `lv.handle(...)` directly —
//! the established crate idiom (`conf_s3_3_8_entry.rs`,
//! `command_palette_widget_behavior.rs`) — which exercises the SAME production
//! `Widget::handle` arm the runtime drives, without the runtime-thread
//! flake. Each test pumps ≥2 paint frames before asserting so the
//! `ScrollController.viewport_size` / `content_size` are committed by the
//! PRODUCTION paint pass (hunt712 C4 — no manual priming; the real
//! `ListView::paint` metrics commit is the path under test), the visible
//! window is computed, and the selection write's repaint has settled.
//!
//! ## AP#18 revert-replay (per-witness, in-file)
//!
//! - **B-LV-1**: reverting the MouseDown `Selection` routing (or the paint
//!   overlay block) leaves `is_selected(k)` false / the overlay fill absent →
//!   re-RED.
//! - **B-LV-2**: reverting `scroll_to_index` → `ensure_visible` leaves the
//!   offset un-clamped (row 150 stays off-screen) → re-RED.
//! - **B-LV-3**: reverting the per-visible-row delegate build (e.g. iterating
//!   `0..len()`) drives the spy to `model.len()` (1000) → re-RED the
//!   `<= window` bound.
//!
//! Do NOT weaken, ignore, invert, or delete any witness to pass.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_model::{RangeModel, SelectionMode, VecModel};
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, Modifiers};
use openapp_signals::SignalScope;
use openapp_widget::{EventResult, Renderable, Widget};
use openapp_widgets::{list_view, ListView, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

const ROW_H: f32 = 24.0;

// ── A tiny leaf row widget the `item_template` builds (paints a fill so the
//    delegated row content lands real ink in the mock, separable from the
//    selection overlay by color). ──────────────────────────────────────────
const ROW_FILL: Color = Color::from_rgba_u32(0x10_20_30_FF);
struct SpyRow;
impl Renderable for SpyRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(ROW_FILL));
    }
}
impl openapp_widget::Widget for SpyRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// Build a ListView over a RangeModel and pump it into the production paint
// path. hunt712 C4: NO manual metric priming — `ListView::paint` itself
// commits `viewport_size` (painted bounds) + `content_size` (rows * row_h)
// to the controller, and that production commit is part of what these
// witnesses exercise.
fn pump_frames<M>(lv: &ListView<M, SpyRow>, bounds: Rect)
where
    M: openapp_model::ListModel,
    M::Item: Clone + 'static,
{
    // b46801d00 builds the visible window + commits the scroll metrics in
    // prepare_geometry, not paint; run it the sanctioned way so the window and
    // committed viewport/content sizes are live before the frames settle.
    crate::common::refresh_widget_geometry(lv, bounds);
    // >= 2 frames: layout-equivalent prime + paint settle.
    let _p1 = paint_into_mock(lv, bounds);
    let _p2 = paint_into_mock(lv, bounds);
}

// A center-of-row press position in window-local coordinates (bounds origin 0).
fn row_center(i: usize) -> Point {
    Point::new(10.0, i as f32 * ROW_H + ROW_H / 2.0)
}

// ─────────────────────────────────────────────────────────────────────────
// B-LV-1 — selection-state (click → Selection → painted overlay)
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b_lv_1_selection_state_click_routes_to_selection_and_paints_overlay() {
    // 30 rows; viewport tall enough that all are visible (so the overlay-rect
    // assertion does not depend on the visible-window math).
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: 30.0 * ROW_H,
        },
    };

    // Card `w6-05a` re-point (SUBJECT): the clicks go through the production
    // runtime (the list is the window's root; a click's row is the runtime's
    // item host's). The paint backstop reads a DETACHED twin over
    // the SAME selection signal: the selection state is the signal's.
    let (sel_k3_after_single, sel_k7_after_single, overlay_present, len_after_modifier) =
        on_main(move || {
            let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::new(
                SelectionMode::MultipleWithModifier,
            ));
            let make = |sel: &openapp_signals::Signal<openapp_model::Selection<usize>>| {
                list_view(RangeModel::new(0..30usize), |_v: &usize, _| SpyRow)
                    .selection(sel.clone(), |v: &usize| *v)
                    .row_height(ROW_H)
                    .scroll(ScrollController::new())
            };
            let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
                make(&lv_sel),
                bounds.size,
                openapp_style::Theme::light(),
            );
            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };

            // ── Bare click on row 3 ──────────────────────────────────
            let r = probe.harness_mut().mouse_down(row_center(3));
            let _ = probe.harness_mut().mouse_up(row_center(3));
            // U4 dispatch R1: capture selects and passes to the row; SpyRow ignores.
            assert_eq!(
                r,
                EventResult::Ignored,
                "B-LV-1: selection leaves an unhandled child press unconsumed"
            );

            // REAL BitSet membership reads on the shipped Selection.
            let sel = lv_sel.get();
            let sel_k3 = sel.contains(&3);

            // ── Bare click on row 7 — MultipleWithModifier => bare click
            //    REPLACES (selection.rs:155) ──────────────────────────
            let _ = probe.harness_mut().click_at(row_center(7));
            let sel2 = lv_sel.get();
            // After the replace, row 3 is cleared, row 7 selected.
            let sel_k3_after = sel2.contains(&3);
            let sel_k7_after = sel2.contains(&7);
            assert!(
                !sel_k3_after && sel_k7_after,
                "B-LV-1: a bare click in MultipleWithModifier REPLACES (row 3 cleared, \
                 row 7 selected), got is_selected(3)={sel_k3_after} is_selected(7)={sel_k7_after}"
            );

            // ── Pixel backstop: paint the twin and confirm the overlay reaches
            //    PAINT on the selected row 7's rect. ───────────────────
            let scope = SignalScope::new();
            let overlay_present = scope.run(|| {
                let mut twin = make(&lv_sel);
                let _geo = crate::common::prepare_widget_geometry(&mut twin, bounds);
                pump_frames(&twin, bounds);
                let mock: MockPainter = paint_into_mock(&twin, bounds);
                let expected_top = 7.0 * ROW_H; // offset 0 → content-space == window-space
                                                // styleable-adoption family 4 RE-POINT (not a weakening): the
                                                // selected band is the resolved `selected` surface, filled as a
                                                // radius-0 rrect.
                mock.calls.iter().any(|c| match c {
                    PaintCall::FillRect {
                        rect,
                        paint: Paint::Solid(color),
                    }
                    | PaintCall::FillRrect {
                        rect,
                        paint: Paint::Solid(color),
                        ..
                    } => {
                        *color == selection_fill()
                            && (rect.origin.y - expected_top).abs() < 0.5
                            && (rect.size.height - ROW_H).abs() < 0.5
                    }
                    _ => false,
                })
            });

            // ── Modifier-click on row 9 — MultipleWithModifier => ADD
            //    (selection.rs:177) → cardinality 2. ───────────────────
            let _ = probe
                .harness_mut()
                .click_with(row_center(9), Modifiers::ACCELERATOR);
            let len_after_modifier = lv_sel.get().len();

            (sel_k3, sel_k7_after, overlay_present, len_after_modifier)
        });

    assert!(
        sel_k3_after_single,
        "B-LV-1: a bare MouseDown on row 3 must route through `Selection::click` so \
         `selection_signal().get().contains(&3)` is true (a REAL BitSet membership read). \
         Reverting the MouseDown selection routing leaves it false → re-RED."
    );
    assert!(
        sel_k7_after_single,
        "B-LV-1: after a bare click on row 7 the selection must include row 7 (REPLACE in \
         MultipleWithModifier)."
    );
    assert!(
        overlay_present,
        "B-LV-1: the selection must reach PAINT — a `selection_fill()` fill on the \
         selected row's rect must appear in the painted buffer (the pixel backstop, mirroring \
         `Tree<N>` tree/widget.rs:615). Reverting the paint overlay block leaves the value set \
         but no overlay painted → re-RED."
    );
    assert_eq!(
        len_after_modifier, 2,
        "B-LV-1: a Cmd modifier-click in MultipleWithModifier ADDS a second member \
         (`Selection::modifier_click` → cardinality 2), got {len_after_modifier}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// B-LV-2 — scroll-into-view (scroll_to_index → ensure_visible → clamped offset)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn b_lv_2_scroll_into_view_clamps_offset_to_show_target_row() {
    // 200 rows, viewport ~10 rows. Row 150 is far below the initial window.
    let viewport_h = 10.0 * ROW_H;
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: viewport_h,
        },
    };

    let (offset_after_scroll_to, offset_after_arrow) = on_main(move || {
        // w7-15b — the list reveals through the runtime (`MountedNode::
        // reveal_content`), so both paths mount it (`RuntimeProbe`) and the
        // reveal lands at the next frame.
        let make = |sel: &openapp_signals::Signal<openapp_model::Selection<usize>>,
                    controller: &ScrollController| {
            list_view(RangeModel::new(0..200usize), |_v: &usize, _| SpyRow)
                .selection(sel.clone(), |v: &usize| *v)
                .row_height(ROW_H)
                .scroll(controller.clone())
        };
        type Lv = openapp_widgets::ListView<RangeModel, SpyRow, usize>;

        // ── Path A: programmatic scroll_to_index(150) ────────────────
        let controller_a = ScrollController::new();
        let lv_a_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
        let mut probe_a = crate::common::runtime_probe::RuntimeProbe::mount(
            make(&lv_a_sel, &controller_a),
            bounds.size,
            openapp_style::Theme::light(),
        );
        {
            let __w606_frame_h = &mut (probe_a.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        let id = probe_a.find("ListView").expect("the list is mounted");
        probe_a.with_widget::<Lv, _>(id, |lv| lv.scroll_to_index(150));
        probe_a.harness_mut().tick_until_idle();
        let offset_after_scroll_to = controller_a.offset_signal().get().y;

        // ── Path B: ArrowDown from row 149 through the real dispatcher,
        //    asserting the scroll-follow keeps row 150 on screen. ────
        let controller_b = ScrollController::new();
        let lv_b_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
        let mut probe_b = crate::common::runtime_probe::RuntimeProbe::mount(
            make(&lv_b_sel, &controller_b),
            bounds.size,
            openapp_style::Theme::light(),
        );
        {
            let __w606_frame_h = &mut (probe_b.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        let id = probe_b.find("ListView").expect("the list is mounted");
        probe_b.with_widget::<Lv, _>(id, |lv| lv.scroll_to_index(149));
        // w6-05a re-point (SETUP): the anchor is SEEDED on row 149 (the subject
        // is the ArrowDown scroll-follow, not the click).
        lv_b_sel.update(|s| s.select_only(149));
        let h = probe_b.harness_mut();
        let window = h.window_id();
        h.app_mut()
            .runtime_mut(window)
            .expect("the runtime")
            .focus_mut()
            .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
        h.tick_until_idle();
        assert!(
            lv_b_sel.get().contains(&149),
            "B-LV-2 setup: row 149 is selected"
        );
        // ArrowDown → select 150 + scroll-follow.
        let r = h.press_key(Key::ArrowDown);
        assert_eq!(r, EventResult::Handled, "B-LV-2: ArrowDown is Handled");
        h.tick_until_idle();
        assert!(
            lv_b_sel.get().contains(&150),
            "B-LV-2: ArrowDown from row 149 selects row 150"
        );
        let offset_after_arrow = controller_b.offset_signal().get().y;

        (offset_after_scroll_to, offset_after_arrow)
    });

    // Row 150's content rect is [150*ROW_H, 151*ROW_H). After ensure_visible
    // it must lie fully inside [offset.y, offset.y + viewport_h].
    let row_top = 150.0 * ROW_H;
    let row_bottom = 151.0 * ROW_H;

    assert!(
        offset_after_scroll_to <= row_top + 0.5
            && row_bottom <= offset_after_scroll_to + viewport_h + 0.5,
        "B-LV-2: after `scroll_to_index(150)` the clamped ScrollController offset Y \
         ({offset_after_scroll_to}) must place row 150's rect [{row_top}, {row_bottom}) fully \
         inside the viewport [{offset_after_scroll_to}, {}). A no-op (revert the \
         scroll_to_index → ensure_visible call) leaves the offset at 0 and FAILS here.",
        offset_after_scroll_to + viewport_h
    );
    assert!(
        offset_after_arrow <= row_top + 0.5 && row_bottom <= offset_after_arrow + viewport_h + 0.5,
        "B-LV-2: after ArrowDown-to-150 the scroll-follow must keep row 150 on screen — the \
         clamped offset Y ({offset_after_arrow}) must place [{row_top}, {row_bottom}) inside \
         [{offset_after_arrow}, {}). Reverting the keyboard scroll-follow leaves row 150 \
         off-screen and FAILS here.",
        offset_after_arrow + viewport_h
    );
}

// ─────────────────────────────────────────────────────────────────────────
// B-LV-3 — item_template + virtualization (per-visible-row build, NOT eager-N)
//           + the D3 boundary arm.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b_lv_3_item_template_builds_only_visible_rows_and_model_edge_is_subscription() {
    const N: usize = 1000;
    const VISIBLE_ROWS: usize = 12;
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: VISIBLE_ROWS as f32 * ROW_H,
        },
    };

    // Card `w6-05b2-i` re-point. A row is a MOUNTED node now:
    // a detached list mounts none, and the template runs once per row MINT.
    // The list mounted in the production runtime; `calls` counts the
    // settled mints (the visible window plus the overscan), an idle frame
    // mints nothing, and the row ink is read from the runtime-painted pixels.
    let (calls, built_first, idle_calls, row_pixel) = on_main(move || {
        // Spy: per-template-call counter + built-index recorder.
        let template_calls = Rc::new(AtomicUsize::new(0));
        let built_indices: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let tc = Rc::clone(&template_calls);
        let bi = Rc::clone(&built_indices);

        // A VecModel<String> seeded with 1000 rows — the model DATA edge is
        // the `openapp-model` Subscription channel (push notifications),
        // NOT a Signal write (the D3 boundary).
        let model: VecModel<String> = (0..N)
            .map(|i| format!("row {i}"))
            .collect::<Vec<_>>()
            .into();
        let controller = ScrollController::new();
        let lv = list_view(model, move |s: &String, _| {
            tc.fetch_add(1, Ordering::SeqCst);
            // Record the row index parsed back from "row {i}" so the
            // recorder length tracks the per-call count exactly (one
            // record per invocation).
            let idx = s
                .trim_start_matches("row ")
                .parse::<usize>()
                .unwrap_or(usize::MAX);
            bi.borrow_mut().push(idx);
            SpyRow
        })
        .row_height(ROW_H)
        .scroll(controller.clone());

        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            lv,
            bounds.size,
            openapp_style::Theme::light(),
        );
        let tick = |probe: &mut crate::common::runtime_probe::RuntimeProbe, n: usize| {
            let h = probe.harness_mut();
            for _ in 0..n {
                let _ = h.now();
                let _ = h.tick();
            }
        };
        tick(&mut probe, 2);
        let calls = template_calls.load(Ordering::SeqCst);
        let built_first = built_indices.borrow().len();
        tick(&mut probe, 1);
        let idle_calls = template_calls.load(Ordering::SeqCst) - calls;

        // The delegated row content reached PAINT: the pixel at row 1's
        // centre is SpyRow's ROW_FILL.
        let scale = probe.physical_size().0 as f32 / bounds.size.width;
        let row_pixel = probe.pixel_at((10.0 * scale) as u32, ((ROW_H * 1.5) * scale) as u32);

        (calls, built_first, idle_calls, row_pixel)
    });
    let row_ink_present = {
        let [r, g, b, _] = row_pixel;
        let want = [0x10u8, 0x20, 0x30];
        [r, g, b]
            .iter()
            .zip(want)
            .all(|(got, want)| got.abs_diff(want) <= 2)
    };
    assert_eq!(
        idle_calls, 0,
        "B-LV-3: an idle frame must mint no row (the rows are kept, not rebuilt per frame)."
    );

    let window_upper_bound = VISIBLE_ROWS + 4;
    assert!(
        calls <= window_upper_bound,
        "B-LV-3: a ListView over {N} rows must build ONLY the visible window (<= \
         {window_upper_bound} rows) via the delegated item_template, but it fired {calls} times. \
         A non-virtualizing paint (iterate 0..len()) drives this to {N} and FAILS here."
    );
    assert_ne!(
        calls, N,
        "B-LV-3: the item_template MUST NOT fire once per model row — the exact \
         non-virtualizing regression this witness exists to catch."
    );
    assert!(
        calls >= VISIBLE_ROWS,
        "B-LV-3: the visible window must actually be painted — expected >= {VISIBLE_ROWS} \
         rows built, got {calls}."
    );
    assert_eq!(
        built_first, calls,
        "B-LV-3: the built-index recorder and the call counter must agree (one record per \
         template invocation)."
    );
    assert!(
        row_ink_present,
        "B-LV-3: the delegated per-row widget must reach PAINT — a SpyRow ROW_FILL fill must \
         appear in the painted buffer (proves the item_template's widget is painted, not just \
         constructed); the pixel at row 1's centre is {row_pixel:?}."
    );
}

// ── B-LV-3 boundary arm (D3): the model DATA edge is the model-owned
//    reactive publication (tracked `ListModel` reads through
//    `ModelReactivity`), delegated to the composed `VirtualList`, and
//    `list_view.rs` does NOT use `for_each` / construct a `Signal<Vec<T>>`
//    for its rows. (The view-side selection Signal + the ScrollController
//    offset Signal are SANCTIONED view-local state, MODEL_VIEW.md §6 — the
//    boundary does NOT assert ListView is signal-free.)
//
//    RE-POINTED for model-owned publication (docs/model-publication-plan.md,
//    "Scope and removals" → "VirtualList/ListView and TableView: remove model
//    subscription/wakeup adapters"). Before that wave `ListView` delegated a
//    `register_children` → `model.subscribe` mount hook to the inner
//    `VirtualList`; the plan DELIBERATELY removed that adapter — models now own
//    reactive publication and the composed `VirtualList` tracks it through its
//    ordinary `ListModel` reads at prepare/paint. This arm therefore pins the
//    NEW seam: `list_view.rs` names `ListModel` and DELEGATES to the composed
//    `VirtualList` (the tracked-read paint substrate), with the same three
//    NEGATIVE arms proving the model edge is NOT a `for_each` / `Signal<Vec>`
//    rebuild. The subscription-adapter's absence is pinned below.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn b_lv_3_boundary_model_edge_is_subscription_not_for_each() {
    let src = read_list_view_source();
    let norm = normalize_ws(&strip_comments(&src));

    // POSITIVE: the model channel is consumed via `ListModel` + delegation to
    // the composed `VirtualList`, whose ordinary tracked reads participate in
    // the signal graph (the model-owned publication channel).
    assert!(
        norm.contains("ListModel"),
        "B-LV-3 boundary: list_view.rs must name `ListModel` (the model seam)."
    );
    assert!(
        norm.contains("VirtualList"),
        "B-LV-3 boundary: list_view.rs must delegate to the composed `VirtualList` (the \
         tracked-read paint substrate that owns the visible-window math) — the model DATA \
         channel is `VirtualList`'s ordinary `ListModel` reads under `ModelReactivity`, NOT a \
         removed `register_children`/`model.subscribe` adapter \
         (docs/model-publication-plan.md, model subscription/wakeup adapters removed)."
    );
    // The removed subscription-adapter must NOT be re-introduced: model-owned
    // publication replaces it. A `register_children` → `subscribe` mount hook
    // here would resurrect the deleted adapter.
    assert!(
        !norm.contains("register_children"),
        "B-LV-3 boundary: list_view.rs must NOT install a `register_children` model-subscription \
         mount hook — docs/model-publication-plan.md removed that adapter; the model edge is now \
         the composed VirtualList's tracked reads through ModelReactivity."
    );

    // NEGATIVE: no for_each / reactive-rebuild / Signal<Vec<_>> model data edge.
    assert!(
        !norm.contains("for_each("),
        "B-LV-3 boundary (D3): list_view.rs must NOT call `for_each(` — the model edge is the \
         tracked `ListModel` read, not a reactive-rebuild channel."
    );
    assert!(
        !norm.contains("reactive_rebuild_queue"),
        "B-LV-3 boundary (D3): list_view.rs must NOT touch the `reactive_rebuild_queue` \
         (the dynamic/for_each substrate)."
    );
    assert!(
        !norm.contains("Signal<Vec<"),
        "B-LV-3 boundary (D3): list_view.rs must NOT read a `Signal<Vec<...>>` for its rows \
         — the model DATA channel is the model-owned publication (tracked `ListModel` reads), \
         NOT a signal-of-vec."
    );
}

// ── Source-presence helpers (the established spec_red idiom). ──────────────

fn read_list_view_source() -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), "src/list_view.rs");
    std::fs::read_to_string(&abs).unwrap_or_else(|_| {
        panic!(
            "RED (setup): crates/openapp-widgets/src/list_view.rs must exist — the p5-3-15 \
             ListView delegate lands it. (INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        )
    })
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Card `w3-03`: the stock SELECTED-row fill in this fixture — the quiet
/// inactive selection (`Theme::derived_selection_inactive`: `on_background` at
/// the owner's 0x18, translucent), since the fixture paints under
/// `Theme::light()` without focusing the view. (The retired
/// `SELECTION_OVERLAY_COLOR` grey was theme-blind.)
fn selection_fill() -> openapp_paint::Color {
    let t = openapp_style::Theme::light();
    t.derived_selection_inactive().resolve(&t)
}
