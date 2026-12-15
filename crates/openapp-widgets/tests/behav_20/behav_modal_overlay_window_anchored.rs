//! **Fix #2 (C) — window-anchored modal overlay (the "detached root overlay").**
//!
//! A MOUNTED `ModalDialog` / `FormDialog` must render its dim SCRIM over the
//! ENTIRE window and CENTER its panel in the window (and capture clicks
//! modally), REGARDLESS of where the widget sits in the tree. Before Fix #2
//! this only worked when the dialog was a DIRECT full-window child (taffy
//! happened to give it the whole window). NESTED under a small
//! offset/padded container, its solved box COLLAPSES to that small box and it
//! renders as a tiny corner card with no full-window scrim and an off-center
//! panel.
//!
//! These witnesses drive a REAL `tick` + `paint` loop through
//! `Runtime::tick` and assert on `Runtime::bounds_snapshot_for_test` +
//! recorded `MockPainter` calls + the dialog-stack dismissal path. They are
//! authored RED at 19ba92e0d (the modal collapses to the nested box) and go
//! GREEN once the runtime solves + paints the mounted modal WINDOW-anchored
//! in the dedicated overlay pass. Covered for BOTH `ModalDialog` AND
//! `FormDialog`.
//!
//! AP#18 revert-replay: neutralizing `Runtime::anchor_modal_overlays` (so the
//! committed→window override is dropped) re-REDs W1–W5, proving the witnesses
//! bind to the anchoring, not incidental state.

#![allow(clippy::bool_assert_comparison)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Popup, PopupAnchor, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, UiEvent, Widget,
};
use openapp_widgets::{
    modal_dialog, scroll_area, text, FormDialog, FormError, FormField, FormFieldKind, FormFields,
    ModalDialog,
};
use openapp_widgets_testkit::{count_falling_edges, count_fires, FallingEdges, Fires};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── Geometry ──────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// A deliberately COLLAPSED corner box for the modal's nested taffy slot.
/// Chosen so it (a) is not at the window origin, (b) does not contain the
/// window-centered panel test point (400,300), and (c) does not contain the
/// far scrim point (10,10).
const NESTED_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(520.0, 440.0),
    size: Size {
        width: 120.0,
        height: 90.0,
    },
};

// Negative reference in this identity-window fixture: the wrong collapsed
// native placement. Keep it independent of the actual Local layout declaration.
const NESTED_REFERENCE: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect::new(520.0, 440.0, 120.0, 90.0);

/// A point on the WINDOW-CENTERED panel (dialog_content_rect(VIEWPORT) is
/// 480×360 at (160,120), so (400,300) is well inside it) — but OUTSIDE the
/// nested box.
const CENTER_POINT: Point = openapp_geo::space::Point::new(400.0, 300.0);
/// A far corner point on the window scrim, outside both the nested box AND
/// the window-centered panel.
const FAR_POINT: Point = openapp_geo::space::Point::new(10.0, 10.0);

const PADDING: f32 = 16.0;

/// Local mirror of `openapp_widgets::dialog_content_rect` (private geometry):
/// centered 60% of `bounds`.
fn content_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    let w = bounds.size.width * 0.6;
    let h = bounds.size.height * 0.6;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bounds.origin.x + (bounds.size.width - w) * 0.5,
            bounds.origin.y + (bounds.size.height - h) * 0.5,
        ),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Local mirror of the private `inner_content_rect` (16px inset).
fn inner_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bounds.origin.x + PADDING,
            bounds.origin.y + PADDING,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * PADDING).max(0.0),
            height: (bounds.size.height - 2.0 * PADDING).max(0.0),
        },
    }
}

fn full_viewport() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: VIEWPORT,
    }
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn rect_approx_eq<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    approx(a.origin.x, b.origin.x)
        && approx(a.origin.y, b.origin.y)
        && approx(a.size.width, b.size.width)
        && approx(a.size.height, b.size.height)
}

/// Tick once, discarding paint output.
fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

/// Tick once, RETURNING the recording painter so a witness can inspect the
/// paint stream (scrim / card fills).
fn tick_capture(runtime: &mut Runtime) -> MockPainter {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
    painter
}

fn snapshot_of(
    runtime: &Runtime,
    id: WidgetId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
}

/// Every recorded `fill_rect` (NOT rrect) whose rect matches `target`.
fn count_fill_rects_at(
    painter: &MockPainter,
    target: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> usize {
    painter
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRect { .. }))
        .filter_map(|c| c.rect())
        .filter(|r| rect_approx_eq(*r, target))
        .count()
}

/// Whether any recorded fill (rect OR rrect) matches `target`.
fn any_fill_at(
    painter: &MockPainter,
    target: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> bool {
    painter
        .calls
        .iter()
        .filter_map(|c| c.rect())
        .any(|r| rect_approx_eq(r, target))
}

// ─── Test widgets ────────────────────────────────────────────────────────────

/// A structural container that places its single child at a FIXED collapsed
/// corner rect (`NESTED_RECT`) — the taffy-collapse the modal suffers when it
/// is wrapped in a small/offset container rather than being a direct
/// full-window child. Its OWN box fills the viewport.
struct NestedBox {
    child: WidgetId,
}
impl Renderable for NestedBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NestedBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NestedBox"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.child);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::new(self.child, NESTED_RECT),
        ]))
    }
}

/// A structural container that overlaps TWO children at the full viewport
/// (`behind` bottom, `top` topmost). `top` here is the NestedBox wrapping the
/// modal; `behind` is a full-window `ClickSpy`. Lets a witness prove the modal
/// blocks/routes clicks window-wide.
struct OverlapRoot {
    behind: WidgetId,
    top: WidgetId,
}
impl Renderable for OverlapRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OverlapRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OverlapRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.behind);
        out.push(self.top);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let full = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(StructuralPlacement::new(vec![
            // `behind` at full viewport; the NestedBox `top` ALSO at full
            // viewport (it collapses the modal internally via NESTED_RECT).
            StructuralChildPlacement::new(self.behind, full),
            StructuralChildPlacement::new(self.top, full),
        ]))
    }
}

/// A structural container that overlaps N children at the full viewport, in
/// declaration order (`ids[0]` bottom → `ids[last]` topmost). Lets a witness
/// stack 3+ modals to pin the deterministic z-order source (WC).
struct MultiOverlapRoot {
    ids: Vec<WidgetId>,
}
impl Renderable for MultiOverlapRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MultiOverlapRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MultiOverlapRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let full = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|id| StructuralChildPlacement::new(*id, full))
                .collect(),
        ))
    }
}

/// A focusable click-recorder — used both as a modal's CONTENT (to prove a
/// window-centered click reaches the panel content via overlay-z) and as a
/// BEHIND sibling (to prove the modal blocks input window-wide).
struct ClickSpy {
    clicked: Rc<Cell<bool>>,
}
impl Renderable for ClickSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ClickSpy {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.clicked.set(true);
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "ClickSpy"
    }
}

struct TestFields {
    important: Signal<bool>,
}
impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Important",
            FormFieldKind::toggle(self.important.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// A FIXED-size focusable leaf that PAINTS a distinctive solid color over its
/// bounds. Used as POPUP content (base-content popup for M3, and a modal-owned
/// popup for the over-dismissal guard): its distinctive fill lets a witness
/// detect whether the popup was painted, and its fixed intrinsic size makes the
/// popup's resolved rect deterministic for a hit-test.
struct FixedFillSpy {
    size: Size,
    color: u32,
    clicked: Rc<Cell<bool>>,
}
impl Renderable for FixedFillSpy {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(self.color)));
    }
}
impl Widget for FixedFillSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.clicked.set(true);
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "FixedFillSpy"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(self.size))
    }
}

/// A distinctive fill color for a BASE-content popup (M3 witness A).
const BASE_POPUP_COLOR: u32 = 0xff12_3456;
/// A distinctive fill color for a MODAL-OWNED popup (over-dismissal guard B).
const OWNED_POPUP_COLOR: u32 = 0xff65_4321;

/// Whether any recorded fill uses the given SOLID color.
fn any_solid_fill_color(painter: &MockPainter, color: u32) -> bool {
    painter
        .calls
        .iter()
        .filter_map(|c| c.fill_paint())
        .filter_map(paint_solid_color)
        .any(|c| c.to_rgba_u32() == color)
}

/// Whether `outer` fully COVERS `inner` (contains it on all four edges, with a
/// small epsilon slack).
// Damage is native Window; this modal root is anchored in that same identity frame.
fn covers(
    outer: openapp_geo::space::Rect<openapp_geo::space::Window>,
    inner: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> bool {
    let eps = 0.75;
    outer.origin.x <= inner.origin.x + eps
        && outer.origin.y <= inner.origin.y + eps
        && outer.origin.x + outer.size.width + eps >= inner.origin.x + inner.size.width
        && outer.origin.y + outer.size.height + eps >= inner.origin.y + inner.size.height
}

fn covers_committed(
    outer: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    inner: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> bool {
    let eps = 0.75;
    outer.origin.x <= inner.origin.x + eps
        && outer.origin.y <= inner.origin.y + eps
        && outer.origin.x + outer.size.width + eps >= inner.origin.x + inner.size.width
        && outer.origin.y + outer.size.height + eps >= inner.origin.y + inner.size.height
}

// ════════════════════════════════════════════════════════════════════════
//  Rigs — a modal NESTED under a collapsed corner box.
// ════════════════════════════════════════════════════════════════════════

/// (runtime, visible, modal_id, dismiss_count) for a `ModalDialog` whose
/// content is `content`, nested under a `NestedBox`.
fn modal_nested_rig(content: impl Widget) -> (Runtime, Signal<bool>, WidgetId, FallingEdges) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    // Owner ruling #1: the close notification is `visible`'s falling edge.
    let dismiss = count_falling_edges(&visible);
    let dialog: ModalDialog = runtime.scope_run(|| {
        // Intentionally UNtitled — a rendered title reserves a header band that
        // shifts the content child down; this W2 witness isolates WINDOW-ANCHOR
        // geometry (content centered in the window's inner card rect). Title
        // rendering is covered by `behav_modal_dialog_title.rs`.
        modal_dialog(visible.clone(), content)
    });
    let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(NestedBox { child: modal_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, modal_id, dismiss)
}

/// (runtime, visible, form_id, dismiss_count) for a `FormDialog` nested under a
/// `NestedBox`.
fn form_nested_rig() -> (Runtime, Signal<bool>, WidgetId, Fires) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    // Build INSIDE the runtime's arena scope (scope_run installs the build-arena
    // scope pointing at the runtime arena), so the FormDialog's wrapper +
    // per-field children are adopted cx-live into the RUNTIME arena — NOT a
    // throwaway `detached_build` arena (which would leave `wrapper_id` pointing
    // at an id absent from the runtime arena, so no wrapper node/bounds).
    let dialog: FormDialog<TestFields> = runtime.scope_run(|| {
        // Intentionally UNtitled — a rendered title reserves a header band that
        // shifts the wrapper down; this W2 witness isolates WINDOW-ANCHOR geometry
        // (wrapper centered in the window's inner card rect). Title rendering is
        // covered by behav_form_dialog_title.rs.
        //
        // w5-62 (R1): a card FITS its content by default; these witnesses pin
        // WINDOW ANCHORING against the `content_rect` mirror (the 60 % card),
        // so the rig declares that card through the size door.
        openapp_widget::Sizable::min_height(
            openapp_widget::Sizable::min_width(
                FormDialog::new(
                    visible.clone(),
                    TestFields {
                        important: Signal::new(false),
                    },
                ),
                openapp_style::Dimension::Percent(0.6),
            ),
            openapp_style::Dimension::Percent(0.6),
        )
    });
    // Owner ruling #1: a cancel-class close (Esc / scrim) is the `cancelled()`
    // one-shot — the exact successor of the old `on_cancel` spy.
    let dismiss = count_fires(&dialog.cancelled());
    let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(NestedBox { child: form_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, form_id, dismiss)
}

/// First arena child id of `parent` (the modal's realized content / the form's
/// wrapper), or `None`.
fn first_child_of(runtime: &Runtime, parent: WidgetId) -> Option<WidgetId> {
    let arena = runtime.arena();
    let mut out = Vec::new();
    arena.get(parent)?.children(&mut out);
    out.first().copied()
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — NESTED SCRIM COVERS THE WINDOW
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w1_modal_nested_scrim_covers_full_window() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, modal_id, _dc) = modal_nested_rig(ClickSpy { clicked });
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W1 modal] mounted");

        let committed = snapshot_of(&runtime, modal_id)
            .expect("[W1 modal] the mounted modal has committed bounds");
        assert!(
            rect_approx_eq(committed, full_viewport()),
            "[W1 modal] a mounted modal's committed (scrim) bounds must cover the FULL \
             window {:?}, not the collapsed nested box {committed:?}",
            full_viewport()
        );
    });
}

#[test]
fn w1_form_nested_scrim_covers_full_window() {
    on_main(|| {
        let (mut runtime, visible, form_id, _dc) = form_nested_rig();
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W1 form] mounted");

        let committed = snapshot_of(&runtime, form_id)
            .expect("[W1 form] the mounted form dialog has committed bounds");
        assert!(
            rect_approx_eq(committed, full_viewport()),
            "[W1 form] a mounted FormDialog's committed (scrim) bounds must cover the FULL \
             window {:?}, not the collapsed nested box {committed:?}",
            full_viewport()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — PANEL CENTERED IN THE WINDOW (geometry + paint)
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w2_modal_nested_panel_centered_in_window() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, modal_id, _dc) = modal_nested_rig(ClickSpy { clicked });
        visible.set(true);
        let painter = tick_capture(&mut runtime);

        // (a) geometry — the content child is placed at the WINDOW-centered
        //     inner card rect, not the nested-box-centered one.
        let content_id =
            first_child_of(&runtime, modal_id).expect("[W2 modal] modal has a content child");
        let content_committed = snapshot_of(&runtime, content_id)
            .expect("[W2 modal] the content child has committed bounds");
        let want = inner_rect(content_rect(full_viewport()));
        assert!(
            rect_approx_eq(content_committed, want),
            "[W2 modal] the panel content must be centered in the WINDOW at {want:?}, \
             not at {content_committed:?}"
        );

        // (b) paint — the card surface is drawn at the window-centered card
        //     rect, and NOT at the nested-box card rect.
        assert!(
            any_fill_at(&painter, content_rect(full_viewport())),
            "[W2 modal] the card must be PAINTED at the window-centered rect {:?}",
            content_rect(full_viewport())
        );
        assert!(
            !any_fill_at(&painter, content_rect(NESTED_REFERENCE)),
            "[W2 modal] the card must NOT be painted at the nested-box rect {:?}",
            content_rect(NESTED_REFERENCE)
        );
    });
}

#[test]
fn w2_form_nested_panel_centered_in_window() {
    on_main(|| {
        let (mut runtime, visible, form_id, _dc) = form_nested_rig();
        visible.set(true);
        let painter = tick_capture(&mut runtime);

        // (a) geometry — the wrapper child is placed at the WINDOW-centered
        //     wrapper-inner rect (dialog_content_rect(window) inset 8).
        let wrapper_id =
            first_child_of(&runtime, form_id).expect("[W2 form] form has a wrapper child");
        let wrapper_committed = snapshot_of(&runtime, wrapper_id)
            .expect("[W2 form] the wrapper child has committed bounds");
        let card = content_rect(full_viewport());
        let want = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(card.origin.x + 8.0, card.origin.y + 8.0),
            size: Size {
                width: card.size.width - 16.0,
                height: card.size.height - 16.0,
            },
        };
        assert!(
            rect_approx_eq(wrapper_committed, want),
            "[W2 form] the wrapper must be centered in the WINDOW at {want:?}, \
             not at {wrapper_committed:?}"
        );

        // (b) paint — the card surface at the window-centered rect, not nested.
        assert!(
            any_fill_at(&painter, content_rect(full_viewport())),
            "[W2 form] the card must be PAINTED at the window-centered rect"
        );
        assert!(
            !any_fill_at(&painter, content_rect(NESTED_REFERENCE)),
            "[W2 form] the card must NOT be painted at the nested-box rect"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W3 — OUTSIDE-CLICK DISMISSAL KEYS ON THE WINDOW-CENTERED PANEL
//
//  `feed_modal_content_bounds` feeds `panel_rect(committed)` into the
//  dialog-stack outside-click hit-test. Once `committed == window`, the panel
//  rect the dispatch arm compares against is the WINDOW-centered card:
//   * a click ON that card (400,300) is INSIDE → does NOT dismiss;
//   * a click on the far scrim (10,10) is OUTSIDE → dismisses.
//  At HEAD the fed panel is the nested-box card, so (400,300) is OUTSIDE and
//  spuriously dismisses (RED).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w3_modal_center_click_does_not_dismiss() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, _modal_id, dismiss) = modal_nested_rig(ClickSpy { clicked });
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W3 modal] mounted");

        // Click on the WINDOW-centered panel → inside → NO dismissal.
        let r = runtime.dispatch_event(&{
            let __w606_input_0 = CENTER_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            dismiss.get(),
            0,
            "[W3 modal] a click on the window-centered panel must NOT dismiss the modal"
        );
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W3 modal] still mounted");
        // Inside-click is not an outside-dismiss consume; it falls through.
        let _ = r;

        // Control — a FAR scrim click IS outside → dismisses (non-vacuous).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = FAR_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            dismiss.get(),
            1,
            "[W3 modal control] a far scrim click must dismiss (outside the panel)"
        );
    });
}

#[test]
fn w3_form_center_click_does_not_dismiss() {
    on_main(|| {
        let (mut runtime, visible, _form_id, dismiss) = form_nested_rig();
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W3 form] mounted");

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = CENTER_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            dismiss.get(),
            0,
            "[W3 form] a click on the window-centered panel must NOT dismiss the form dialog"
        );
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W3 form] still mounted");

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = FAR_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            dismiss.get(),
            1,
            "[W3 form control] a far scrim click must dismiss the form dialog"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W4 — WINDOW-WIDE HIT CAPTURE via overlay-z
//
//  A click on the window-centered panel reaches the modal's CONTENT (routed
//  through the detached overlay's window-anchored committed bounds), NOT the
//  full-window `ClickSpy` sitting BEHIND the nested modal. At HEAD the panel
//  is at the nested box, so the same click is treated as an outside-click,
//  consumed+dismissed by the dialog-stack arm, and the content is never
//  reached (RED — content spy stays unclicked).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w4_modal_center_click_reaches_panel_content_not_behind() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        // BEHIND: a full-window click spy.
        let behind_clicked = Rc::new(Cell::new(false));
        let (behind_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
            clicked: behind_clicked.clone(),
        }) as Box<dyn Widget>);

        // MODAL content: a click spy, nested inside a collapsed corner box.
        let content_clicked = Rc::new(Cell::new(false));
        let dialog: ModalDialog = runtime.scope_run(|| {
            modal_dialog(
                visible.clone(),
                ClickSpy {
                    clicked: content_clicked.clone(),
                },
            )
            .title("Confirm")
        });
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (nested_id, _) =
            runtime.insert_dyn_scoped(Box::new(NestedBox { child: modal_id }) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            behind: behind_id,
            top: nested_id,
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W4] mounted");

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = CENTER_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            content_clicked.get(),
            "[W4] a window-centered click must reach the modal's PANEL CONTENT via the \
             window-anchored overlay hit-capture"
        );
        assert!(
            !behind_clicked.get(),
            "[W4] the click must NOT leak to the full-window widget BEHIND the modal"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W5 — NO DOUBLE-PAINT / Z-ORDER
//
//  Exactly ONE scrim `fill_rect` at the FULL window (the overlay pass), and
//  NONE at the collapsed nested box (the normal walk must not also paint the
//  modal at its in-tree collapsed geometry).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w5_modal_nested_paints_one_window_scrim_no_double() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, _modal_id, _dc) = modal_nested_rig(ClickSpy { clicked });
        visible.set(true);
        let painter = tick_capture(&mut runtime);

        assert_eq!(
            count_fill_rects_at(&painter, full_viewport()),
            1,
            "[W5 modal] exactly one full-window scrim fill (the overlay pass)"
        );
        assert_eq!(
            count_fill_rects_at(&painter, NESTED_REFERENCE),
            0,
            "[W5 modal] the modal must NOT paint a scrim at the collapsed nested box"
        );
    });
}

#[test]
fn w5_form_nested_paints_one_window_scrim_no_double() {
    on_main(|| {
        let (mut runtime, visible, _form_id, _dc) = form_nested_rig();
        visible.set(true);
        let painter = tick_capture(&mut runtime);

        assert_eq!(
            count_fill_rects_at(&painter, full_viewport()),
            1,
            "[W5 form] exactly one full-window scrim fill (the overlay pass)"
        );
        assert_eq!(
            count_fill_rects_at(&painter, NESTED_REFERENCE),
            0,
            "[W5 form] the form dialog must NOT paint a scrim at the collapsed nested box"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W6 — REGRESSION: the DIRECT full-window child still works
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w6_direct_modal_still_window_anchored_and_dismisses() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));
        let dismiss = count_falling_edges(&visible);
        // w5-62 (R1): a card fits by default; this witness pins WINDOW
        // anchoring against the `content_rect` mirror (the 60 % card), so it
        // declares that card through the size door.
        let dialog: ModalDialog = runtime.scope_run(|| {
            openapp_widget::Sizable::min_height(
                openapp_widget::Sizable::min_width(
                    modal_dialog(visible.clone(), text("Body")).title("Confirm"),
                    openapp_style::Dimension::Percent(0.6),
                ),
                openapp_style::Dimension::Percent(0.6),
            )
        });

        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        runtime.set_root(modal_id);

        visible.set(true);
        let painter = tick_capture(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[W6] mounted");

        // Scrim covers the window; card centered.
        assert!(
            rect_approx_eq(
                snapshot_of(&runtime, modal_id).expect("[W6] committed"),
                full_viewport()
            ),
            "[W6] direct modal scrim still covers the window"
        );
        assert_eq!(
            count_fill_rects_at(&painter, full_viewport()),
            1,
            "[W6] direct modal paints exactly one window scrim"
        );
        assert!(
            any_fill_at(&painter, content_rect(full_viewport())),
            "[W6] direct modal card centered in the window"
        );

        // Center click does not dismiss; far click dismisses.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = CENTER_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(dismiss.get(), 0, "[W6] center click does not dismiss");
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = FAR_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(dismiss.get(), 1, "[W6] far click dismisses");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WA (M3) — a mounting modal SUPERSEDES a base-content popup  [RED → GREEN]
//
//  A popup opened from BASE content (open BEFORE the modal) must NOT render
//  above the modal scrim — a modal occludes base content. When the modal
//  mounts, `mount_modal` dismisses every base-content popup (reason
//  `Superseded`, excluding the persistent find bar). RED at e1d3c8fd5: the
//  base popup stays on the stack and paints ABOVE the scrim (the modal overlay
//  pass runs before the popup pass); GREEN after M3 dismisses it on mount.
//  Run for BOTH ModalDialog and FormDialog.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wa_modal_mount_supersedes_base_content_popup() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, _modal_id, _dc) = modal_nested_rig(ClickSpy { clicked });
        // A base-content popup OPEN before the modal mounts.
        let base_clicked = Rc::new(Cell::new(false));
        let _pid = runtime.push_popup(
            Popup::new(FixedFillSpy {
                size: Size {
                    width: 120.0,
                    height: 90.0,
                },
                color: BASE_POPUP_COLOR,
                clicked: base_clicked,
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::space::Point::new(
                300.0, 250.0,
            ))),
            openapp_widget::OverlayOrigin::Window,
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[WA modal] a base-content popup is open before the modal mounts"
        );

        // Mount the modal.
        visible.set(true);
        let painter = tick_capture(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WA modal] modal mounted");
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[WA modal] the mounting modal must SUPERSEDE (dismiss) the base-content popup"
        );
        assert!(
            !any_solid_fill_color(&painter, BASE_POPUP_COLOR),
            "[WA modal] the superseded base popup must NOT paint above the modal scrim"
        );
    });
}

#[test]
fn wa_form_mount_supersedes_base_content_popup() {
    on_main(|| {
        let (mut runtime, visible, _form_id, _dc) = form_nested_rig();
        let base_clicked = Rc::new(Cell::new(false));
        let _pid = runtime.push_popup(
            Popup::new(FixedFillSpy {
                size: Size {
                    width: 120.0,
                    height: 90.0,
                },
                color: BASE_POPUP_COLOR,
                clicked: base_clicked,
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::space::Point::new(
                300.0, 250.0,
            ))),
            openapp_widget::OverlayOrigin::Window,
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[WA form] a base-content popup is open before the form dialog mounts"
        );

        visible.set(true);
        let painter = tick_capture(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WA form] form mounted");
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[WA form] the mounting form dialog must SUPERSEDE the base-content popup"
        );
        assert!(
            !any_solid_fill_color(&painter, BASE_POPUP_COLOR),
            "[WA form] the superseded base popup must NOT paint above the modal scrim"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WB (M3 GUARD) — a MODAL-OWNED popup survives + stays topmost + interactive
//
//  The over-dismissal guard: a popup opened from WITHIN the dialog (models a
//  combobox/menu) — pushed on a frame AFTER mount — must NOT be swept. It
//  survives, paints, is topmost over the scrim in `overlay_z`, and is
//  clickable. GREEN at HEAD and MUST STAY GREEN after M3 (M3 dismisses only at
//  the mount transition; this popup was pushed later).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wb_modal_owned_popup_survives_topmost_and_interactive() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, modal_id, _dc) = modal_nested_rig(ClickSpy { clicked });
        visible.set(true);
        tick(&mut runtime); // MOUNT first — the popup is opened on a LATER frame.
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WB] modal mounted");

        // Open a popup from within the dialog (models a combobox opening inside
        // the modal).
        let owned_clicked = Rc::new(Cell::new(false));
        let pid = runtime.push_popup(
            Popup::new(FixedFillSpy {
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
                color: OWNED_POPUP_COLOR,
                clicked: owned_clicked.clone(),
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::space::Point::new(
                300.0, 250.0,
            ))),
            openapp_widget::OverlayOrigin::Window,
        );
        let popup_wid = pid.widget_id();
        let painter = tick_capture(&mut runtime);

        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[WB] a popup opened from WITHIN the dialog must survive (not be swept)"
        );
        assert!(
            any_solid_fill_color(&painter, OWNED_POPUP_COLOR),
            "[WB] the modal-owned popup must paint"
        );

        // Z-order: the popup is topmost — yielded BEFORE the modal id.
        let z: Vec<WidgetId> = runtime
            .bounds_for_test_support()
            .overlay_z_topmost_first()
            .collect();
        let popup_pos = z.iter().position(|id| *id == popup_wid);
        let modal_pos = z.iter().position(|id| *id == modal_id);
        assert!(
            popup_pos.is_some() && modal_pos.is_some() && popup_pos < modal_pos,
            "[WB] the modal-owned popup must be topmost over the modal scrim in overlay_z: z={z:?}"
        );

        // Interactive: a click at the popup's committed center reaches its
        // content spy.
        let popup_rect = snapshot_of(&runtime, popup_wid).expect("[WB] popup committed bounds");
        let center = openapp_geo::space::Point::new(
            popup_rect.origin.x + popup_rect.size.width * 0.5,
            popup_rect.origin.y + popup_rect.size.height * 0.5,
        );
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = center;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            owned_clicked.get(),
            "[WB] a click on the modal-owned popup must reach its content (still interactive)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WC (INVARIANT-PIN) — STACKED z-order sources from the dialog_stack Vec.
//
//  Two stacked modals: `overlay_z_topmost_first()` filtered to the modal ids
//  MUST equal the `dialog_stack` id list REVERSED (topmost = top of stack).
//  HONESTY: this is GREEN at HEAD (anchor + paint already source dialog_stack).
//  AP#18 confirmation is a DOCUMENTED MANUAL MUTATION, not a clean HEAD-RED:
//  temporarily source both the anchor (runtime.rs `anchor_modal_overlays`) and
//  the modal paint pass from `self.modal_mounts.keys()` (a RandomState HashMap)
//  and replay — the order becomes seed-random and this assertion flips RED. Do
//  NOT claim a clean HEAD-RED for this witness.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wc_stacked_modal_z_order_sources_from_dialog_stack() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        // THREE stacked modals (not two): with a 2-key RandomState HashMap the
        // documented `modal_mounts.keys()` mutation would flip WC RED only ~50%
        // of the time (accidental-match); three keys drop the accidental-match
        // odds to ~1/6, so the pin discriminates the exact regression it names.
        let va = runtime.scope_run(|| Signal::<bool>::new(false));
        let vb = runtime.scope_run(|| Signal::<bool>::new(false));
        let vc = runtime.scope_run(|| Signal::<bool>::new(false));
        let da: ModalDialog = runtime.scope_run(|| modal_dialog(va.clone(), text("A")).title("A"));
        let db: ModalDialog = runtime.scope_run(|| modal_dialog(vb.clone(), text("B")).title("B"));
        let dc: ModalDialog = runtime.scope_run(|| modal_dialog(vc.clone(), text("C")).title("C"));
        let (a_id, _) = runtime.insert_dyn_scoped(Box::new(da) as Box<dyn Widget>);
        let (b_id, _) = runtime.insert_dyn_scoped(Box::new(db) as Box<dyn Widget>);
        let (c_id, _) = runtime.insert_dyn_scoped(Box::new(dc) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(MultiOverlapRoot {
            ids: vec![a_id, b_id, c_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        va.set(true);
        vb.set(true);
        vc.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            3,
            "[WC] all three modals mounted"
        );

        let stack = runtime.dialog_stack_ids_for_test();
        let modal_set: std::collections::HashSet<WidgetId> = stack.iter().copied().collect();
        let z_modals: Vec<WidgetId> = runtime
            .bounds_for_test_support()
            .overlay_z_topmost_first()
            .filter(|id| modal_set.contains(id))
            .collect();
        let mut expected = stack.clone();
        expected.reverse(); // topmost-first == dialog_stack (bottom→top) reversed.
        assert_eq!(
            z_modals, expected,
            "[WC] stacked modal z-order (overlay_z_topmost_first) MUST source from the \
             deterministic dialog_stack Vec (reversed), NOT the modal_mounts HashMap"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WD (INVARIANT-PIN) — the DISMISS frame ERASES the full-window scrim.
//
//  Unmounting a still-resident (NON-severed) mounted modal must damage the
//  FULL prior window scrim (no ghost). HONESTY: GREEN at HEAD (the mark_paint
//  block in `unmount_modal` unions the prior window rect into the damage set).
//  AP#18 confirmation is a FIX-REVERT: neutralizing that `mark_paint` block
//  (runtime.rs `unmount_modal`) drops the window from the damage set → RED. Run
//  for BOTH ModalDialog and FormDialog.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wd_modal_dismiss_frame_erases_full_window_scrim() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, _modal_id, _dc) = modal_nested_rig(ClickSpy { clicked });
        visible.set(true);
        tick(&mut runtime); // mounted + anchored: the scrim covers the window.
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WD modal] mounted");

        visible.set(false);
        let _painter = tick_capture(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[WD modal] unmounted");

        let bbox = runtime
            .last_damage_bbox_for_test()
            .expect("[WD modal] the unmount frame produced damage");
        assert!(
            covers(bbox, full_viewport()),
            "[WD modal] the unmount frame's damage must COVER the full window scrim (no ghost); \
             got {bbox:?}"
        );
    });
}

#[test]
fn wd_form_dismiss_frame_erases_full_window_scrim() {
    on_main(|| {
        let (mut runtime, visible, _form_id, _dc) = form_nested_rig();
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WD form] mounted");

        visible.set(false);
        let _painter = tick_capture(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[WD form] unmounted");

        let bbox = runtime
            .last_damage_bbox_for_test()
            .expect("[WD form] the unmount frame produced damage");
        assert!(
            covers(bbox, full_viewport()),
            "[WD form] the unmount frame's damage must COVER the full window scrim (no ghost); \
             got {bbox:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WE (COVERAGE) — FormDialog W4 + FAR-point blocks the behind sibling.
//
//  Fills the FormDialog gap in the window-wide input-block coverage (previously
//  ModalDialog-only + only inferred transitively for FormDialog). A FAR scrim
//  click (10,10 — on the scrim, OUTSIDE the centered card) must NOT leak to a
//  full-window ClickSpy sitting BEHIND the nested FormDialog. Family-generic
//  mechanism (overlay_z window-wide capture + the dispatch dialog-stack
//  swallow), so classified as COVERAGE, not RED→GREEN.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn we_form_far_point_blocks_behind_sibling() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        let behind_clicked = Rc::new(Cell::new(false));
        let (behind_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
            clicked: behind_clicked.clone(),
        }) as Box<dyn Widget>);

        let dialog: FormDialog<TestFields> = runtime.scope_run(|| {
            FormDialog::new(
                visible.clone(),
                TestFields {
                    important: Signal::new(false),
                },
            )
            .title("Edit")
        });
        let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (nested_id, _) =
            runtime.insert_dyn_scoped(Box::new(NestedBox { child: form_id }) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            behind: behind_id,
            top: nested_id,
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WE] form mounted");

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = FAR_POINT;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(
            !behind_clicked.get(),
            "[WE] a FAR scrim click must NOT leak to the full-window widget BEHIND a nested \
             FormDialog (window-wide modal input block)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WF (M1/M2) — a mounted modal's DESCENDANTS are detached from the connected
//               solve (no double-solve / no perpetual-dirty). [RED → GREEN]
//
//  A mounted modal is solved+committed WINDOW-anchored by
//  `anchor_modal_overlays` in its OWN detached (ephemeral) pass every frame. At
//  e1d3c8fd5 the persistent CONNECTED solve ALSO reconciles + solves the same
//  descendants at their collapsed in-tree box (the double-solve #3), and their
//  collapsed connected rects are what make the commit-walk stale-diff churn the
//  descendants (M1). M2 threads a `detached_roots` prune through
//  `ShadowTree::reconcile`: the mounted modal id is pushed as a LEAF, so its
//  descendants NEVER enter the connected tree — no shadow node, no second solve,
//  no collapsed rect to churn. anchor becomes the SOLE solver/committer.
//
//  Observable (band-aid-immune): after mount, a modal DESCENDANT has NO node in
//  the persistent connected shadow tree. RED at HEAD (present — double-solved);
//  GREEN after M2 (pruned). Guard arms: the modal id ITSELF stays live (its
//  parent still references it → it gets its own constraint box), and an
//  unrelated sibling OUTSIDE the modal subtree stays in the connected tree (M2's
//  prune must be scoped to the modal subtree only — no over-pruning).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wf_mounted_modal_descendants_detached_from_connected_solve() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        // GUARD: an unrelated sibling that must STAY in the connected tree.
        let guard_clicked = Rc::new(Cell::new(false));
        let (guard_id, _) = runtime.insert_dyn_scoped(Box::new(ClickSpy {
            clicked: guard_clicked,
        }) as Box<dyn Widget>);

        let content_clicked = Rc::new(Cell::new(false));
        let dialog: ModalDialog = runtime.scope_run(|| {
            modal_dialog(
                visible.clone(),
                ClickSpy {
                    clicked: content_clicked,
                },
            )
            .title("Confirm")
        });
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (nested_id, _) =
            runtime.insert_dyn_scoped(Box::new(NestedBox { child: modal_id }) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            behind: guard_id,
            top: nested_id,
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        visible.set(true);
        tick(&mut runtime); // mount + anchor.
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WF] mounted");

        let content_id =
            first_child_of(&runtime, modal_id).expect("[WF] the modal has a content descendant");

        // The modal id itself STAYS live in the connected tree (its parent still
        // references it, so it gets its own constraint-driven box — feed /
        // hit-test / the overlay-managed(root) special-case depend on this).
        assert!(
            runtime.shadow_contains_node_for_test(modal_id),
            "[WF] the modal id itself must remain live in the connected tree"
        );
        // The MODAL DESCENDANT must NOT be in the connected shadow tree — it is
        // solved solely by the detached anchor pass (no double-solve / no
        // collapsed rect to churn the commit-walk stale-diff).
        assert!(
            !runtime.shadow_contains_node_for_test(content_id),
            "[WF] a mounted modal's descendant ({content_id:?}) must be PRUNED from the connected \
             solve (M2 detach) — at HEAD it is double-solved (present)"
        );
        // GUARD: an unrelated sibling OUTSIDE the modal subtree stays connected.
        assert!(
            runtime.shadow_contains_node_for_test(guard_id),
            "[WF] an unrelated sibling outside the modal subtree must stay in the connected tree \
             (M2's prune must be scoped to the modal subtree only)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WF-FORM (M1/M2 coverage) — the detach is dialog-type-AGNOSTIC: a mounted
//  FormDialog's descendants are pruned from the connected solve too.
//
//  The prune is keyed on `modal_mounts` membership (populated identically for
//  FormDialog via the shared `reconcile_modal_dialogs` path), so it applies to
//  a FormDialog's Column wrapper subtree exactly as to a ModalDialog's body.
//  Pins that the detach is not accidentally ModalDialog-specific.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wf_form_mounted_descendants_detached_from_connected_solve() {
    on_main(|| {
        let (mut runtime, visible, form_id, _dc) = form_nested_rig();
        visible.set(true);
        tick(&mut runtime); // mount + anchor.
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WF-form] mounted");

        let wrapper_id =
            first_child_of(&runtime, form_id).expect("[WF-form] the form has a wrapper descendant");

        // The FormDialog id itself STAYS live in the connected tree (its parent
        // references it → it gets its own constraint box; the overlay pass +
        // feed depend on it).
        assert!(
            runtime.shadow_contains_node_for_test(form_id),
            "[WF-form] the FormDialog id itself must remain live in the connected tree"
        );
        // Its wrapper DESCENDANT must be PRUNED from the connected solve — solved
        // solely by the detached anchor pass (dialog-type-agnostic detach).
        assert!(
            !runtime.shadow_contains_node_for_test(wrapper_id),
            "[WF-form] a mounted FormDialog's wrapper descendant ({wrapper_id:?}) must be PRUNED \
             from the connected solve, exactly like a ModalDialog's body"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  WG (COVERAGE) — a scroll area NESTED inside a mounted modal is
//                  WINDOW-anchored (its viewport is solved + committed within
//                  the window-centered panel, not the collapsed nested corner).
//
//  The council flagged modal-nested scroll as an untested interaction: the
//  anchor ephemeral pass solves the modal subtree (incl. any scroll viewport)
//  detached with an empty detached set, so a scroll root inside is solved
//  inline. This pins that the nested scroll viewport lands WINDOW-anchored
//  inside the panel and is non-degenerate — i.e. the anchor solve reaches the
//  nested scroll subtree correctly rather than leaving it at the collapsed box.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wg_modal_nested_scroll_area_is_window_anchored() {
    on_main(|| {
        // A scroll area whose content is TALLER than the panel, nested as the
        // modal's content — the modal itself is nested under the collapsed
        // NESTED_RECT corner. Built INSIDE the runtime's build-arena scope (like
        // `form_nested_rig`) so `scroll_area`'s child adoption lands in the
        // runtime arena, not a throwaway session.
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));
        let clicked = Rc::new(Cell::new(false));
        let dialog: ModalDialog = runtime.scope_run(|| {
            let tall_content = FixedFillSpy {
                size: Size {
                    width: 300.0,
                    height: 2_000.0,
                },
                color: BASE_POPUP_COLOR,
                clicked,
            };
            modal_dialog(visible.clone(), scroll_area(tall_content)).title("Confirm")
        });
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) =
            runtime.insert_dyn_scoped(Box::new(NestedBox { child: modal_id }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        visible.set(true);
        tick(&mut runtime); // mount + anchor.
        assert_eq!(runtime.dialog_stack_depth(), 1, "[WG] mounted");

        // The scroll VIEWPORT (the modal's content child) must be committed
        // WITHIN the window-centered inner panel — proving the anchor solve
        // window-anchored the nested scroll subtree, not left it collapsed.
        let scroll_id =
            first_child_of(&runtime, modal_id).expect("[WG] the modal has a scroll-area child");
        let scroll_committed = snapshot_of(&runtime, scroll_id)
            .expect("[WG] the scroll viewport has committed bounds");
        let panel_inner = inner_rect(content_rect(full_viewport()));
        assert!(
            covers_committed(panel_inner, scroll_committed),
            "[WG] the nested scroll viewport must be committed WITHIN the window-centered panel \
             {panel_inner:?} (window-anchored) — got {scroll_committed:?}"
        );
        // Non-degenerate (real area) and NOT at the collapsed nested corner.
        assert!(
            scroll_committed.size.width > 1.0 && scroll_committed.size.height > 1.0,
            "[WG] the nested scroll viewport must have real area (anchor solve reached it); \
             got {scroll_committed:?}"
        );
        assert!(
            !rect_approx_eq(scroll_committed, NESTED_REFERENCE),
            "[WG] the nested scroll viewport must NOT stay at the collapsed nested corner \
             {NESTED_RECT:?}"
        );
    });
}
