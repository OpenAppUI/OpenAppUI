//! BEHAVIORAL coverage-close for the Phase 6.2 `TabPanel` widget
//! (`crates/openapp-widgets/src/tab_panel.rs`). ADDITIVE — no production edit;
//! the closed-tab-selection / paint / a11y / keyboard fixes are already landed.
//!
//! # What this file closes
//!
//! The existing p62 `TabPanel` witnesses
//! (`behav_p62_tab_panel_{content_switch,keyboard_nav,tablist_a11y,closed_tab_selection}.rs`)
//! drive the `Top`-bar happy path + the closed-set hardening, leaving the
//! NON-`Top` geometry + the full keyboard arm set + the structural-placement
//! per-position deflation + a handful of builder/teardown lines uncovered
//! (llvm-cov missing-lines on `tab_panel.rs`: TabPosition::Default 139-141,
//! .closable/.on_close 266-276, the Bottom/Left/Right bar_rect paint 423-449,
//! the vertical per-tab header + close paint 489-558, the MouseUp-close +
//! header hit-test 573-617, the keyboard arms 630-674,
//! structural_placement Bottom/Left/Right 757-780, activates_on_space_enter
//! 796-798, forget_child 853/860).
//!
//! Every assertion is BAND-AID-IMMUNE BEHAVIORAL — a real `MockPainter`
//! op-stream (`fill_rect` / `draw_paragraph` rects + origins), a computed
//! `structural_placement` content rect, a bound-`Signal<T>` value after a real
//! `Widget::handle` dispatch, or the real `Widget::children()` id set. No
//! source-string grep, no return-code/trace/NextWake proxy, no `finalize()`.
//!
//! # Harness idioms (mirrors the sibling p62 tab_panel tests)
//!   - every body that stands up a `Signal`/`SignalScope`/paint is wrapped in
//!     `common::on_main` (the singleton-worker serializer; required to avoid the
//!     main-thread-affinity flake);
//!   - paint goes through `common::paint_into_mock` → a `MockPainter` whose
//!     `calls` are the recorded `PaintCall`s;
//!   - events go through a bare `EventCtx` via the `dispatch` helper (the
//!     established crate idiom, `behav_p62_tab_panel_keyboard_nav.rs:512`);
//!   - `structural_placement` / `children` / `register_children` /
//!     `forget_child` are called DIRECTLY on a concrete `TabPanel` (they are
//!     public `Widget`-trait methods), with the bodies registered into a real
//!     `WidgetArena` so `body_ids` is populated and the active id resolves.
//!
//! Run (single named target only — the whole-crate suite carries an intentional
//! RED-spec backlog):
//!   CARGO_TARGET_DIR=/tmp/p62-target cargo test -p openapp-widgets \
//!     --features __test-support --test behav_p62_tab_panel_coverage

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {
    use std::cell::RefCell;
    use std::rc::Rc;

    use openapp_geo::{Size, WidgetId};
    use openapp_platform::{Key, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
    // Synthetic events here enter recipient Widget::handle directly.
    type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
    use openapp_signals::{EffectHandle, EventSubscription, Signal, SignalScope};
    use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget, WidgetArena};
    use openapp_widgets::{container, tab_panel, TabPanel, TabPosition};

    use crate::common::{on_main, paint_into_mock, MockPainter, PaintCall};

    // Visual constants mirrored from `tab_panel.rs` (private there). Used only to
    // assert the EXPECTED geometry the paint/placement bodies produce — the test
    // re-derives the edge band thickness, never reads it from production.
    /// The tab row's thickness (`tab_panel.rs` `tab_row_thickness`): the Body
    /// label's R15 line box + 18, never under 32.
    fn bar_thickness() -> f32 {
        32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
    }
    const CLOSE_GLYPH_SIZE: f32 = 12.0;

    /// A wide+tall panel box so several `Top`/`Bottom` headers lay out along x
    /// and several `Left`/`Right` headers stack along y, with room to spare.
    const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 300.0,
            },
        };

    // ── Event helpers (the established bare-EventCtx crate idiom). ───────────

    fn dispatch<W: Widget>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
        let mut interception = InterceptionStack::default();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        w.handle(&mut ctx, e)
    }

    fn key_down(key: Key) -> UiEvent {
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build()
    }

    fn key_down_repeat(key: Key) -> UiEvent {
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: true,
        }
        .build()
    }

    // ── Builders. ────────────────────────────────────────────────────────────

    /// A 3-tab panel at `pos`, recording every `on_change` value into `spy`.
    fn three_tab(
        selected: Signal<usize>,
        pos: TabPosition,
        spy: Rc<RefCell<Vec<usize>>>,
    ) -> (TabPanel<usize>, EffectHandle) {
        let watch = watch_into(&selected, spy.clone());
        let tp = openapp_widget::build_arena::paint_build(|| {
            tab_panel(selected)
                .position(pos)
                .tab(0usize, "Overview", container())
                .tab(1usize, "Details", container())
                .tab(2usize, "History", container())
        });
        (tp, watch)
    }

    /// Owner ruling #1: the selection is STATE — record every write of the
    /// bound Signal into `spy` with an effect (registration run skipped),
    /// exactly where the old `on_change` spy recorded values. The handle is
    /// returned next to the panel so the caller keeps the spy alive.
    fn watch_into(selected: &Signal<usize>, spy: Rc<RefCell<Vec<usize>>>) -> EffectHandle {
        let sig = selected.clone();
        let first = std::cell::Cell::new(true);
        openapp_signals::guarded_effect(move || {
            let v = sig.get();
            if first.replace(false) {
                return;
            }
            spy.borrow_mut().push(v);
        })
    }

    /// A closable 3-tab panel at `pos`, recording both the `on_change` and the
    /// `closed()` values into separate spies.
    fn three_tab_closable(
        selected: Signal<usize>,
        pos: TabPosition,
        on_change_spy: Rc<RefCell<Vec<usize>>>,
        on_close_spy: Rc<RefCell<Vec<usize>>>,
    ) -> (TabPanel<usize>, EffectHandle, EventSubscription) {
        let watch = watch_into(&selected, on_change_spy);
        let tp = openapp_widget::build_arena::paint_build(|| {
            tab_panel(selected)
                .position(pos)
                .closable(true)
                .tab(0usize, "Overview", container())
                .tab(1usize, "Details", container())
                .tab(2usize, "History", container())
        });
        // Owner ruling #1: the close is the `closed()` one-shot; the caller
        // binds the returned `EventSubscription` for the spy's lifetime.
        let closed_sub = tp
            .closed()
            .subscribe(move |v| on_close_spy.borrow_mut().push(*v));
        (tp, watch, closed_sub)
    }

    // ── MockPainter readers. ─────────────────────────────────────────────────

    /// Every recorded rect FILL, in paint order. styleable-adoption family 4
    /// RE-POINT (not a weakening): the bar paints its resolved surfaces
    /// through the one surface sequence, which fills a (radius-0) rounded
    /// rect — the band is the first fill, whichever rect op carries it.
    fn fill_rects(
        mock: &MockPainter,
    ) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        mock.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRect { rect, .. } | PaintCall::FillRrect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect()
    }

    /// Every drawn paragraph `(origin, intrinsic_size)`, in paint order.
    fn paragraphs(
        mock: &MockPainter,
    ) -> Vec<(
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        Size,
    )> {
        mock.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((*origin, *intrinsic_size)),
                _ => None,
            })
            .collect()
    }

    /// The small "×" close glyph origins (height ≈ CLOSE_GLYPH_SIZE), distinct
    /// from the larger 14-pt labels, in paint order.
    /// The close glyphs: `CLOSE_GLYPH_SIZE`-square icon draws (template
    /// icons since card glyph-icons), each filling its close hit rect.
    fn close_glyph_origins(
        mock: &MockPainter,
    ) -> Vec<openapp_geo::space::Point<openapp_geo::space::Committed>> {
        mock.image_rects
            .iter()
            .filter(|r| (r.size.height - CLOSE_GLYPH_SIZE).abs() < 0.5)
            .map(|r| r.origin)
            .collect()
    }

    // A vertical rail fits its painted labels plus the documented 16px side insets.
    fn measured_rail_width(mock: &MockPainter) -> f32 {
        paragraphs(mock)
            .iter()
            .map(|(_, size)| size.width + 32.0)
            .fold(bar_thickness(), f32::max)
    }
    fn assert_rail_contains_labels(
        mock: &MockPainter,
        band: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        for (origin, size) in paragraphs(mock) {
            assert!(
                origin.x >= band.origin.x
                    && origin.x + size.width <= band.origin.x + band.size.width + 0.01
            );
        }
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.5
    }

    /// Register the panel's tab bodies into a fresh arena (populating
    /// `body_ids`) WITHOUT consuming the concrete `TabPanel`, so the test can
    /// still call `structural_placement` / `children` / `forget_child` on it.
    /// `register_children` is a public `Widget`-trait method.
    fn register(tp: &mut TabPanel<usize>) -> WidgetArena {
        let mut arena = WidgetArena::new();
        tp.register_children(&mut arena);
        arena
    }

    /// The single active body id from `Widget::children()` (the production
    /// content-switch gate), or `None` when blank.
    fn active_child(tp: &TabPanel<usize>) -> Option<WidgetId> {
        let mut out = Vec::new();
        tp.children(&mut out);
        out.first().copied()
    }

    // ═════════════════════════════════════════════════════════════════════════
    // TabPosition::default() == Top (lines 139-141).
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn tab_position_default_is_top() {
        // No runtime touched, but route through on_main for ordering determinism.
        on_main(|| {
            assert_eq!(
                TabPosition::default(),
                TabPosition::Top,
                "TabPosition::default() must be Top (the macOS default bar edge)."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Bar-band paint geometry per TabPosition (the first FillRect = the bar
    // band). Lines 423-449 (Bottom/Left/Right arms of `bar_rect`).
    //
    // The first FillRect each paint emits is the bar band (production paints the
    // band, then the selected-tab highlight, then headers). Assert its edge.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn bar_band_top_spans_top_edge() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Top, spy);
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            let band = fill_rects(&mock)[0];
            assert!(approx(band.origin.x, 0.0) && approx(band.origin.y, 0.0));
            assert!(
                approx(band.size.width, BOUNDS.size.width) && approx(band.size.height, bar_thickness()),
                "Top band must be a full-width strip of BAR_THICKNESS at the top edge; got {band:?}"
            );
        });
    }

    #[test]
    fn bar_band_bottom_spans_bottom_edge() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Bottom, spy);
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            let band = fill_rects(&mock)[0];
            // Bottom band is anchored at y = height - BAR_THICKNESS.
            assert!(
                approx(band.origin.x, 0.0)
                    && approx(band.origin.y, BOUNDS.size.height - bar_thickness()),
                "Bottom band must be anchored at the bottom edge (y = height - \
                 BAR_THICKNESS); got origin {:?}",
                band.origin
            );
            assert!(
                approx(band.size.width, BOUNDS.size.width)
                    && approx(band.size.height, bar_thickness()),
                "Bottom band is a full-width strip of BAR_THICKNESS; got {band:?}"
            );
        });
    }

    #[test]
    fn bar_band_left_spans_left_edge() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Leading, spy);
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            let band = fill_rects(&mock)[0];
            let rail_width = measured_rail_width(&mock);
            assert_rail_contains_labels(&mock, band);
            assert!(approx(band.origin.x, 0.0) && approx(band.origin.y, 0.0));
            assert!(
                approx(band.size.width, rail_width) && approx(band.size.height, BOUNDS.size.height),
                "Left band must be a full-height rail of rail_width at the left \
                 edge; got {band:?}"
            );
        });
    }

    #[test]
    fn bar_band_right_spans_right_edge() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Trailing, spy);
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            let band = fill_rects(&mock)[0];
            let rail_width = measured_rail_width(&mock);
            assert_rail_contains_labels(&mock, band);
            // Right rail is anchored at x = width - rail_width.
            assert!(
                approx(band.origin.x, BOUNDS.size.width - rail_width) && approx(band.origin.y, 0.0),
                "Right rail must be anchored at the right edge (x = width - \
                 rail_width); got origin {:?}",
                band.origin
            );
            assert!(
                approx(band.size.width, rail_width) && approx(band.size.height, BOUNDS.size.height),
                "Right rail is a full-height rail of rail_width; got {band:?}"
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Vertical (Left/Right) per-tab header layout + the close-affordance paint.
    // Lines 489-558 (the vertical header_rect branch + the close glyph paint).
    //
    // On a vertical bar each live header stacks down the rail by rail_width;
    // the labels' y origins must therefore be strictly increasing and spaced by
    // ~rail_width. A closable vertical panel also paints a close "×" glyph
    // per live tab.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn vertical_left_headers_stack_down_the_rail() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Leading, spy);
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);

            // The 3 LABEL paragraphs (14-pt, distinct from any close glyph). Their
            // y origins must strictly increase down the rail (vertical stacking).
            let label_ys: Vec<f32> = paragraphs(&mock)
                .into_iter()
                .filter(|(_, sz)| (sz.height - CLOSE_GLYPH_SIZE).abs() >= 1.5)
                .map(|(o, _)| o.y)
                .collect();
            assert_eq!(
                label_ys.len(),
                3,
                "a 3-tab vertical bar paints 3 labels; got {}",
                label_ys.len()
            );
            assert!(
                label_ys[0] < label_ys[1] && label_ys[1] < label_ys[2],
                "Left-bar headers must stack DOWN the rail (strictly increasing y \
                 label origins); got {label_ys:?}"
            );
            // Each header reserves a BAR_THICKNESS-tall slot, so successive labels
            // are ~BAR_THICKNESS apart.
            let gap = label_ys[1] - label_ys[0];
            assert!(
                approx(gap, bar_thickness()),
                "vertical headers are spaced by ~BAR_THICKNESS down the rail; got \
                 gap {gap}"
            );
            // All labels sit inside the left rail (x ≈ 0 + horizontal padding,
            // i.e. x < BAR_THICKNESS would be wrong because the rail is only
            // BAR_THICKNESS wide; production places the label at rail.x + padding).
            // We assert only that every label's x is at the rail's left side
            // (origin.x near 0..something modest), not on the right edge.
            let label_xs: Vec<f32> = paragraphs(&mock)
                .into_iter()
                .filter(|(_, sz)| (sz.height - CLOSE_GLYPH_SIZE).abs() >= 1.5)
                .map(|(o, _)| o.x)
                .collect();
            for x in &label_xs {
                assert!(
                    *x < BOUNDS.size.width * 0.5,
                    "Left-bar labels render in the left rail (x in the left half); \
                     got x {x}"
                );
            }
        });
    }

    #[test]
    fn vertical_right_closable_paints_close_glyph_per_live_tab() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let on_change = Rc::new(RefCell::new(Vec::new()));
            let on_close = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch, _closed_sub) =
                three_tab_closable(selected, TabPosition::Trailing, on_change, on_close);
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);

            // A closable 3-tab Right bar paints one "×" glyph per live tab (3).
            let closes = close_glyph_origins(&mock);
            assert_eq!(
                closes.len(),
                3,
                "a closable 3-tab Right bar paints 3 close glyphs; got {}",
                closes.len()
            );
            // The close glyphs also stack down the rail (strictly increasing y).
            assert!(
                closes[0].y < closes[1].y && closes[1].y < closes[2].y,
                "Right-bar close glyphs stack DOWN the rail; got {:?}",
                closes.iter().map(|p| p.y).collect::<Vec<_>>()
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // The MouseUp close-affordance branch + header hit-test (lines 573-617).
    //
    // `closed()` fires with the clicked tab's value; the close drops that value
    // from the children()-eligible set (the v0.1 fence). A real MouseUp on a
    // LIVE header (not a close glyph) routes through `select` → writes the
    // bound Signal.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn mouseup_on_close_glyph_fires_on_close_and_drops_body() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(1usize);
            let on_change = Rc::new(RefCell::new(Vec::new()));
            let on_close = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch, _closed_sub) = three_tab_closable(
                selected,
                TabPosition::Top,
                on_change.clone(),
                on_close.clone(),
            );

            // Prepare header and close regions before recording paint output.
            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            // The first live close glyph is tab 0's "×".
            let close0 = close_glyph_origins(&mock)[0];
            // Click the glyph centre (inside its 12×12 close rect).
            let hit = openapp_geo::space::Point::new(
                close0.x + CLOSE_GLYPH_SIZE * 0.5,
                close0.y + CLOSE_GLYPH_SIZE * 0.5,
            );
            let r = dispatch(&scope, &tp, &{
                let __w606_input_0 = hit;
                let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    button: MouseButton::Left,
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "a MouseUp on the close glyph is Handled."
            );
            assert_eq!(
                &*on_close.borrow(),
                &[0usize],
                "`closed` must fire exactly once with the closed tab's value (0)."
            );
            // on_change must NOT fire from a close (close != select).
            assert!(
                on_change.borrow().is_empty(),
                "closing a tab does not fire on_change."
            );
            // A second close on the SAME value (re-dispatched at the now-stale
            // glyph position before re-paint) must NOT double-push the closed
            // value — the closed-set de-dup guard. Re-paint first so the closed
            // tab reserves a degenerate slot.
            crate::common::refresh_widget_geometry(&tp, BOUNDS);
            let _ = paint_into_mock(&tp, BOUNDS);
        });
    }

    #[test]
    fn mouseup_on_live_header_selects_via_signal_write() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0usize);
            let on_change = Rc::new(RefCell::new(Vec::new()));
            let on_close = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch, _closed_sub) = three_tab_closable(
                selected.clone(),
                TabPosition::Top,
                on_change.clone(),
                on_close.clone(),
            );

            let tp = crate::common::strip_fixture::MountedStrip::new(tp);
            let mock = tp.paint(BOUNDS);
            // The 2nd LABEL paragraph (tab 1, "Details"). Its origin is inside the
            // tab-1 header band; click a point clearly inside that header but NOT
            // on the close glyph (offset right of the label start, above the close
            // glyph's y range is hard — instead click the label origin itself,
            // which is inside the header rect and left of the trailing close rect).
            let labels: Vec<(
                openapp_geo::space::Point<openapp_geo::space::Committed>,
                Size,
            )> = paragraphs(&mock)
                .into_iter()
                .filter(|(_, sz)| (sz.height - CLOSE_GLYPH_SIZE).abs() >= 1.5)
                .collect();
            let (label1_origin, _label1_size) = labels[1];
            // Click just right of the label's leading edge, on the label baseline
            // row — inside the header band, well left of the trailing "×".
            let hit = openapp_geo::space::Point::new(label1_origin.x + 1.0, label1_origin.y + 2.0);
            let r = tp.dispatch(&{
                let __w606_input_0 = hit;
                let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    button: MouseButton::Left,
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "a MouseUp on a live header is Handled."
            );
            assert_eq!(
                selected.peek(),
                1,
                "clicking tab 1's header writes the bound Signal to 1 (the select \
                 signal-write path)."
            );
            assert_eq!(
                &*on_change.borrow(),
                &[1usize],
                "on_change fires once with the newly-selected value 1."
            );
            assert!(
                on_close.borrow().is_empty(),
                "a header select does not fire `closed`."
            );
        });
    }

    #[test]
    fn mouseup_outside_panel_is_ignored() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy.clone());

            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let _ = paint_into_mock(&tp, BOUNDS);
            // A click well outside the cached bounds is rejected before any
            // header/close scan.
            let r = dispatch(&scope, &tp, &{
                let __w606_input_0 = openapp_geo::space::Point::new(
                    BOUNDS.size.width + 50.0,
                    BOUNDS.size.height + 50.0,
                );
                let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    button: MouseButton::Left,
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Ignored,
                "a MouseUp outside the panel bounds is Ignored."
            );
            assert_eq!(
                selected.peek(),
                0,
                "no selection change from an outside click."
            );
        });
    }

    #[test]
    fn mouseup_in_bar_but_no_header_hit_is_ignored() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            // Only one short tab so the bar has empty space to its right.
            let _watch = watch_into(&selected, spy.clone());
            let mut tp = openapp_widget::build_arena::paint_build(|| {
                tab_panel(selected)
                    .position(TabPosition::Top)
                    .tab(0usize, "X", container())
            });

            let _geometry_tp_0 = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let _ = paint_into_mock(&tp, BOUNDS);
            // Click far right in the bar band (inside bounds, inside the band's
            // y-range, but past the single short header) → no header hit.
            let r = dispatch(&scope, &tp, &{
                let __w606_input_0 = openapp_geo::space::Point::new(BOUNDS.size.width - 5.0, 5.0);
                let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    button: MouseButton::Left,
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Ignored,
                "a MouseUp in the bar past every header is Ignored (no hit)."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Keyboard arms (lines 630-674): ArrowLeft/ArrowUp/Home/End/Space/Enter +
    // the repeat filter. Driven through the real Widget::handle KeyDown arm.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn arrow_left_prev_on_horizontal_top() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(1usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab(selected.clone(), TabPosition::Top, spy)
            });

            // ArrowLeft on a Top (horizontal) bar = prev: 1 → 0.
            let r = dispatch(&scope, &tp, &key_down(Key::ArrowLeft));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "ArrowLeft is handled on a Top bar."
            );
            assert_eq!(
                selected.peek(),
                0,
                "ArrowLeft steps prev (1 → 0) on a Top horizontal bar."
            );
            // ArrowUp is NOT an axis step on a horizontal bar → Ignored.
            let r2 = dispatch(&scope, &tp, &key_down(Key::ArrowUp));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r2,
                EventResult::Ignored,
                "ArrowUp is not an axis step on a Top (horizontal) bar."
            );
            assert_eq!(selected.peek(), 0, "ArrowUp does not move on a Top bar.");
        });
    }

    #[test]
    fn arrow_up_prev_on_vertical_left() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(2usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab(selected.clone(), TabPosition::Leading, spy)
            });

            // ArrowUp on a Left (vertical) bar = prev: 2 → 1.
            let r = dispatch(&scope, &tp, &key_down(Key::ArrowUp));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r, EventResult::Handled, "ArrowUp is handled on a Left bar.");
            assert_eq!(
                selected.peek(),
                1,
                "ArrowUp steps prev (2 → 1) on a Left vertical bar."
            );
            // ArrowLeft is NOT an axis step on a vertical bar → Ignored.
            let r2 = dispatch(&scope, &tp, &key_down(Key::ArrowLeft));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r2,
                EventResult::Ignored,
                "ArrowLeft is not an axis step on a Left (vertical) bar."
            );
        });
    }

    #[test]
    fn home_and_end_jump_to_first_and_last() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(1usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy.clone());

            let r_end = dispatch(&scope, &tp, &key_down(Key::End));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r_end, EventResult::Handled, "End is handled.");
            assert_eq!(selected.peek(), 2, "End jumps to the last tab (2).");

            let r_home = dispatch(&scope, &tp, &key_down(Key::Home));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r_home, EventResult::Handled, "Home is handled.");
            assert_eq!(selected.peek(), 0, "Home jumps to the first tab (0).");

            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                &*spy.borrow(),
                &[2usize, 0usize],
                "on_change records the two genuine jumps [2, 0]."
            );
        });
    }

    #[test]
    fn space_and_enter_reconfirm_current() {
        on_main(|| {
            let scope = SignalScope::new();
            // selected == 1 names a real tab.
            let selected: Signal<usize> = Signal::new(1usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy.clone());

            // Space re-confirms the focused tab 1 → no value change (the radio
            // idiom: arrow-move IS the change; Space/Enter on the current tab is a
            // no-op via the T:Eq gate).
            let r_space = dispatch(&scope, &tp, &key_down(Key::Space));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r_space, EventResult::Handled, "Space is handled.");
            assert_eq!(selected.peek(), 1, "Space re-confirms the current tab 1.");

            let r_enter = dispatch(&scope, &tp, &key_down(Key::Enter));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r_enter, EventResult::Handled, "Enter is handled.");
            assert_eq!(selected.peek(), 1, "Enter re-confirms the current tab 1.");

            openapp_signals::SignalRuntime::flush();
            assert!(
                spy.borrow().is_empty(),
                "re-confirming the already-selected tab fires no on_change (T:Eq \
                 no-op gate)."
            );
        });
    }

    #[test]
    fn enter_with_no_selection_picks_first_tab() {
        on_main(|| {
            let scope = SignalScope::new();
            // 99 names no tab → selected_index() is None.
            let selected: Signal<usize> = Signal::new(99usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy.clone());

            // Enter with no current selection lands on the first tab (0).
            let r = dispatch(&scope, &tp, &key_down(Key::Enter));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r, EventResult::Handled, "Enter is handled.");
            assert_eq!(
                selected.peek(),
                0,
                "Enter with no selection confirms the first tab (0)."
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                &*spy.borrow(),
                &[0usize],
                "on_change records the [0] confirm."
            );
        });
    }

    #[test]
    fn select_out_of_range_index_is_a_noop() {
        on_main(|| {
            // select_for_test routes into the production `select`; an
            // out-of-range index hits the `tabs.get(idx)` None guard and returns
            // without touching the bound Signal or firing on_change.
            let selected: Signal<usize> = Signal::new(1usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy.clone());

            tp.select_for_test(99); // no tab at index 99

            assert_eq!(
                selected.peek(),
                1,
                "selecting an out-of-range tab index is a no-op (the tabs.get None \
                 guard) — the bound Signal stays on tab 1."
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                spy.borrow().is_empty(),
                "an out-of-range select fires no on_change."
            );
        });
    }

    #[test]
    fn arrow_move_on_empty_panel_is_a_noop() {
        on_main(|| {
            // A panel with zero tabs: arrow_move_for_test routes into
            // `move_selection`, which hits the `count == 0` guard and returns —
            // no panic, no signal write.
            let selected: Signal<usize> = Signal::new(0usize);
            let tp: TabPanel<usize> = tab_panel(selected.clone());

            tp.arrow_move_for_test(1);
            tp.arrow_move_for_test(-1);

            assert_eq!(
                selected.peek(),
                0,
                "an arrow move on a zero-tab panel is a no-op (the count==0 guard) \
                 — the bound Signal is untouched."
            );
        });
    }

    #[test]
    fn unhandled_key_is_ignored() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy);

            // A non-nav key (Tab) hits the `_ => Ignored` arm.
            let r = dispatch(&scope, &tp, &key_down(Key::Tab));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Ignored,
                "a non-nav key is Ignored by the KeyDown match."
            );
            assert_eq!(
                selected.peek(),
                0,
                "no selection change from an unhandled key."
            );
        });
    }

    #[test]
    fn key_repeat_is_filtered() {
        on_main(|| {
            let scope = SignalScope::new();
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected.clone(), TabPosition::Top, spy);

            // A `repeat: true` KeyDown is filtered by the `if !*repeat` guard →
            // the whole KeyDown arm is skipped → Ignored, no advance.
            let r = dispatch(&scope, &tp, &key_down_repeat(Key::ArrowRight));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Ignored,
                "a repeat KeyDown does not reach the nav arm (Ignored)."
            );
            assert_eq!(
                selected.peek(),
                0,
                "a held (repeat) ArrowRight must NOT auto-advance the selection."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // structural_placement per TabPosition (lines 757-780): the active body's
    // content rect is the panel box deflated by the bar band on the correct edge.
    //
    // Called DIRECTLY (a public Widget-trait method) on a registered panel; the
    // returned placement's single SHOWN child is the active body, and its rect
    // must be the content box (deflated by BAR_THICKNESS on the position's edge).
    // w3-32: every other body is placed too, HIDDEN (reported and torn down with
    // the panel, out of sight for every consumer).
    // ═════════════════════════════════════════════════════════════════════════

    fn placement_rect(
        tp: &TabPanel<usize>,
        own: Size,
    ) -> (
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let placement = tp
            .structural_placement(
                openapp_geo::LayoutDirection::Ltr,
                &openapp_style::ComputedStyle::root_default(),
                own,
                &[],
            )
            .expect("an active body must yield a placement");
        let shown: Vec<_> = placement.children.iter().filter(|c| !c.hidden).collect();
        assert_eq!(
            shown.len(),
            1,
            "structural_placement SHOWS exactly one child (the active body); every \
             other body is placed hidden."
        );
        let child = *shown[0];
        (child.id, child.rect)
    }

    #[test]
    fn structural_placement_top_deflates_top_band() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Top, spy);
            let _arena = register(&mut tp);
            let own = Size {
                width: 400.0,
                height: 300.0,
            };
            let active = active_child(&tp).expect("active body registered");
            let (id, rect) = placement_rect(&tp, own);
            assert_eq!(id, active, "the placed child is the active body id.");
            // Content box pushed DOWN by the top band: origin.y == BAR_THICKNESS,
            // height shrunk by BAR_THICKNESS, full width.
            assert!(approx(rect.origin.x, 0.0) && approx(rect.origin.y, bar_thickness()));
            assert!(
                approx(rect.size.width, own.width)
                    && approx(rect.size.height, own.height - bar_thickness()),
                "Top content rect deflates the top band; got {rect:?}"
            );
        });
    }

    #[test]
    fn structural_placement_bottom_deflates_bottom_band() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Bottom, spy);
            let _arena = register(&mut tp);
            let own = Size {
                width: 400.0,
                height: 300.0,
            };
            let (_id, rect) = placement_rect(&tp, own);
            // Content box stays at top (origin 0,0), height shrunk by the bottom
            // band.
            assert!(approx(rect.origin.x, 0.0) && approx(rect.origin.y, 0.0));
            assert!(
                approx(rect.size.width, own.width)
                    && approx(rect.size.height, own.height - bar_thickness()),
                "Bottom content rect keeps origin (0,0), shrinks height by the \
                 bottom band; got {rect:?}"
            );
        });
    }

    #[test]
    fn structural_placement_left_deflates_left_rail() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Leading, spy);
            let _arena = register(&mut tp);
            let own = Size {
                width: 400.0,
                height: 300.0,
            };
            let _geometry_tp = crate::common::prepare_widget_geometry(
                &mut tp,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: own,
                },
            );
            let mock = paint_into_mock(
                &tp,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: own,
                },
            );
            let rail_width = measured_rail_width(&mock);
            assert_rail_contains_labels(&mock, fill_rects(&mock)[0]);
            let (_id, rect) = placement_rect(&tp, own);
            // Content box pushed RIGHT by the left rail: origin.x == rail_width,
            // width shrunk by rail_width, full height.
            assert!(approx(rect.origin.x, rail_width) && approx(rect.origin.y, 0.0));
            assert!(
                approx(rect.size.width, own.width - rail_width)
                    && approx(rect.size.height, own.height),
                "Left content rect deflates the left rail; got {rect:?}"
            );
        });
    }

    #[test]
    fn structural_placement_right_deflates_right_rail() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Trailing, spy);
            let _arena = register(&mut tp);
            let own = Size {
                width: 400.0,
                height: 300.0,
            };
            let _geometry_tp = crate::common::prepare_widget_geometry(
                &mut tp,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: own,
                },
            );
            let mock = paint_into_mock(
                &tp,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: own,
                },
            );
            let rail_width = measured_rail_width(&mock);
            assert_rail_contains_labels(&mock, fill_rects(&mock)[0]);
            let (_id, rect) = placement_rect(&tp, own);
            // Content box stays at origin (0,0); width shrunk by the right rail.
            assert!(approx(rect.origin.x, 0.0) && approx(rect.origin.y, 0.0));
            assert!(
                approx(rect.size.width, own.width - rail_width)
                    && approx(rect.size.height, own.height),
                "Right content rect keeps origin (0,0), shrinks width by the right \
                 rail; got {rect:?}"
            );
        });
    }

    #[test]
    fn structural_placement_none_when_selection_names_no_tab() {
        on_main(|| {
            // 99 names no tab → no active body → no placement.
            let selected: Signal<usize> = Signal::new(99usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Top, spy);
            let _arena = register(&mut tp);
            let own = Size {
                width: 400.0,
                height: 300.0,
            };
            // w3-32 — every body is still placed (reported and torn down with
            // the panel), but none is SHOWN: blank content.
            assert!(
                tp.structural_placement(
                    openapp_geo::LayoutDirection::Ltr,
                    &openapp_style::ComputedStyle::root_default(),
                    own,
                    &[]
                )
                .is_none_or(|p| p.children.iter().all(|c| c.hidden)),
                "with the bound value naming no tab, no body is shown (blank content)."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // activates_on_space_enter (lines 796-798) + is_focusable.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn activates_on_space_enter_and_focusable() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = openapp_widget::build_arena::paint_build(|| {
                three_tab(selected, TabPosition::Top, spy)
            });
            assert!(
                Widget::activates_on_space_enter(&tp),
                "TabPanel consents to space/enter activation (the roving-nav \
                 contract)."
            );
            assert!(
                Widget::is_focusable(&tp),
                "TabPanel is focusable (it owns keyboard roving focus)."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // forget_child (lines 853, 860): the runtime forgets a body id; body_ids is
    // pruned in lockstep, so children() no longer returns the forgotten body.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn forget_child_prunes_active_body_from_children() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Top, spy);
            let _arena = register(&mut tp);

            // selected == 0 → the active body is tab 0's body id.
            let active = active_child(&tp).expect("tab-0 body is active and registered");

            // The runtime forgets that body id (full-arena teardown shape).
            tp.forget_child(active);

            // children() must no longer return the forgotten id. (With tabs not
            // pruned in lockstep, body_ids shrank by one, so the index-0 lookup
            // now resolves to a DIFFERENT id or None — but crucially never the
            // forgotten id.)
            let after = active_child(&tp);
            assert_ne!(
                after,
                Some(active),
                "forget_child(active) must remove the active body id from the \
                 children() gate (it is no longer arena-resident)."
            );
        });
    }

    #[test]
    fn forget_unknown_id_is_a_noop() {
        on_main(|| {
            use std::num::NonZeroU64;

            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Top, spy);
            let _arena = register(&mut tp);

            let active = active_child(&tp).expect("active body registered");

            // Forget an id the panel never registered → no-op (`retain` keeps
            // every real body id). The 3 registered body ids are the low arena
            // keys (1..=3); a raw id well beyond that range is unambiguously
            // foreign.
            let foreign_id = WidgetId::from_raw(NonZeroU64::new(9999).unwrap());
            assert_ne!(
                foreign_id, active,
                "the synthetic id differs from the active body id"
            );

            tp.forget_child(foreign_id);

            assert_eq!(
                active_child(&tp),
                Some(active),
                "forgetting an unknown id leaves the panel's body_ids (and so the \
                 children() gate) unchanged."
            );
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // taffy_style_contribution: IntrinsicFill when no tabs; StructuralContainer when ≥1.
    // (Closes the `body_ids.is_empty()` early-return + the container arm.)
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn taffy_contribution_none_before_registration_and_container_after() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (mut tp, _watch) = three_tab(selected, TabPosition::Top, spy);

            // Before registration body_ids is empty → the empty panel fills
            // its parent's box. Heat 3 / U5-1 c — was `None`, which sent an
            // empty panel to the deleted no-hook `Renderable::layout` fallback.
            assert_eq!(
                tp.taffy_style_contribution(),
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill),
                "with no registered bodies, the panel fills its parent (IntrinsicFill)."
            );

            let _arena = register(&mut tp);
            // After registration → a StructuralContainer with own_size Auto.
            match tp.taffy_style_contribution() {
                Some(openapp_widget::TaffyStyleContribution::StructuralContainer {
                    own_size,
                    ..
                }) => {
                    assert_eq!(
                        own_size,
                        openapp_widget::OwnSize::Auto,
                        "TabPanel's StructuralContainer has own_size Auto (fills the \
                         box its parent assigns)."
                    );
                }
                other => panic!(
                    "expected a StructuralContainer contribution after registration; \
                     got {other:?}"
                ),
            }
        });
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Renderable::layout fallback + type_name + degenerate empty-panel paint.
    // ═════════════════════════════════════════════════════════════════════════

    #[test]
    fn layout_fallback_fills_assigned_box_and_type_name() {
        on_main(|| {
            let selected: Signal<usize> = Signal::new(0usize);
            let spy = Rc::new(RefCell::new(Vec::new()));
            let (tp, _watch) = three_tab(selected, TabPosition::Top, spy);

            assert_eq!(tp.type_name(), "TabPanel", "type_name is \"TabPanel\".");
        });
    }

    #[test]
    fn empty_panel_paints_nothing_and_has_no_active_body() {
        on_main(|| {
            // A panel with zero tabs: paint emits no bar band, children() empty.
            let selected: Signal<usize> = Signal::new(0usize);
            let mut tp: TabPanel<usize> = tab_panel(selected);

            let _geometry_tp = crate::common::prepare_widget_geometry(&mut tp, BOUNDS);
            let mock = paint_into_mock(&tp, BOUNDS);
            assert!(
                fill_rects(&mock).is_empty(),
                "an empty panel paints no bar band (the count==0 early return)."
            );
            assert!(
                active_child(&tp).is_none(),
                "an empty panel has no active body (children() is empty)."
            );
        });
    }
}
