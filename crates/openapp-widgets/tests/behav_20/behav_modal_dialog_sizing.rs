//! **Modal card sizing — the declared `Sizing` drives the centered card.**
//!
//! Before this change the window-anchored modals (`ModalDialog` / `FormDialog`)
//! ALWAYS rendered their card at a hardcoded 60%×60% of the window
//! (`dialog::dialog_content_rect`), so the `Sizing` field both families already
//! carry (via `Sizable` — `.width()/.height()/.min_*()/.max_*()`) was INERT for
//! the card geometry. These witnesses drive a real `Runtime::tick` loop and
//! pin that the declared sizing now governs (a) where the realized content /
//! wrapper child is PLACED and (b) the outside-click dismiss BOUNDARY the
//! runtime feeds (`feed_modal_content_bounds`), while an unsized modal stays
//! byte-identical at 60%.
//!
//! Authored RED at the pre-fix HEAD (the card ignores `.width()/.height()`):
//! - `sized_modal_content_child_placed_at_sized_inner_rect` — content lands at
//!   the 60% inner rect, not the 400×300 card's inner rect.
//! - `sized_modal_outside_click_boundary_follows_size` — a click in the dead
//!   margin between the 400×300 card and the 60% card does NOT dismiss (it is
//!   inside the still-60% panel).
//! - `sized_form_wrapper_placed_at_sized_inner_rect` — same for `FormDialog`.
//!
//! `default_modal_content_child_still_60_percent` is GREEN on both sides — the
//! no-regression lock for every existing (unsized) dialog.
//!
//! AP#18 revert-replay: reverting the `dialog_panel_rect` sizing wiring (so the
//! card falls back to the 60% derivation) re-REDs the three sized witnesses,
//! proving they bind to the sizing path, not incidental geometry.

#![allow(clippy::bool_assert_comparison)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, Sizable, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, UiEvent, Widget,
};
use openapp_widgets::{
    modal_dialog, FormDialog, FormError, FormField, FormFieldKind, FormFields, ModalDialog, Pct,
};
use openapp_widgets_testkit::{count_falling_edges, FallingEdges};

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

/// The `ModalDialog` content padding (`dialog::DEFAULT_CONTENT_PADDING`).
const MODAL_PADDING: f32 = 16.0;
/// The `FormDialog` wrapper inset over the shared card rect.
const FORM_INSET: f32 = 8.0;

/// Centered card of `w`×`h` in the 800×600 viewport.
fn centered_card(w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            (VIEWPORT.width - w) * 0.5,
            (VIEWPORT.height - h) * 0.5,
        ),
        size: Size {
            width: w,
            height: h,
        },
    }
}

fn inset<S>(card: openapp_geo::space::Rect<S>, by: f32) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(card.origin.x + by, card.origin.y + by),
        size: Size {
            width: (card.size.width - 2.0 * by).max(0.0),
            height: (card.size.height - 2.0 * by).max(0.0),
        },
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

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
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

/// First arena child id of `parent` (the modal's realized content / the form's
/// wrapper), or `None`.
fn first_child_of(runtime: &Runtime, parent: WidgetId) -> Option<WidgetId> {
    let arena = runtime.arena();
    let mut out = Vec::new();
    arena.get(parent)?.children(&mut out);
    out.first().copied()
}

// ─── A minimal full-window content leaf ────────────────────────────────────

/// A focusable click-recorder that fills whatever rect it is given. Used as the
/// modal's content so its committed bounds ARE the card's inner rect.
struct ContentSpy {
    clicked: Rc<Cell<bool>>,
}
impl Renderable for ContentSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ContentSpy {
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
        "ContentSpy"
    }
}

/// A full-window structural container holding a single child at the full
/// viewport. Used as the ROOT so `window = bounds[root]` is the true viewport
/// (rooting a SIZED modal directly would let its `.width()` shrink the root box
/// and confound the window derivation in `anchor_modal_overlays`).
struct FullWindowBox {
    child: WidgetId,
}
impl Renderable for FullWindowBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullWindowBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FullWindowBox"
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
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::new(
                self.child,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size: own_solved_size,
                },
            ),
        ]))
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

/// Build a runtime rooted DIRECTLY at a `ModalDialog` (full-window child) with
/// the given per-axis sizing applied. Returns `(runtime, visible, modal_id,
/// dismiss_count)`.
fn sized_modal_rig(
    content: impl Widget,
    apply: impl FnOnce(ModalDialog) -> ModalDialog,
) -> (Runtime, Signal<bool>, WidgetId, FallingEdges) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    // Owner ruling #1: the close notification is `visible`'s falling edge.
    let dismiss = count_falling_edges(&visible);
    let dialog: ModalDialog = runtime.scope_run(|| {
        // NOTE: intentionally UNtitled — a rendered title reserves a header band
        // that shifts the content child; these witnesses isolate the CARD-sizing
        // geometry (content == card inner rect). Title rendering + its band are
        // covered by `behav_modal_dialog_title.rs`.
        apply(modal_dialog(visible.clone(), content))
    });
    let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(FullWindowBox { child: modal_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, modal_id, dismiss)
}

// ════════════════════════════════════════════════════════════════════════
//  RED — the declared card size drives child placement + dismiss boundary
// ════════════════════════════════════════════════════════════════════════

#[test]
fn sized_modal_content_child_placed_at_sized_inner_rect() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, modal_id, _dismiss) =
            sized_modal_rig(ContentSpy { clicked }, |d| d.width(400.0).height(300.0));
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "modal mounted");

        let content_id = first_child_of(&runtime, modal_id).expect("realized content child");
        let got = snapshot_of(&runtime, content_id).expect("content child committed bounds");

        // Card = centered 400×300; content = card inset by the 16px padding.
        let want = inset(centered_card(400.0, 300.0), MODAL_PADDING);
        assert!(
            rect_approx_eq(got, want),
            "sized modal content must land in the 400×300 card's inner rect: got {got:?}, want {want:?}"
        );
    });
}

#[test]
fn sized_modal_outside_click_boundary_follows_size() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, _modal_id, dismiss) =
            sized_modal_rig(ContentSpy { clicked }, |d| d.width(400.0).height(300.0));
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "modal mounted");

        // The 400×300 card spans x∈[200,600], y∈[150,450]. The DEAD-MARGIN point
        // (180,300) is OUTSIDE it but INSIDE the old 60% card (x∈[160,640]).
        let dead_margin = openapp_geo::space::Point::new(180.0, 300.0);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = dead_margin;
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
            "a click in the dead margin (outside the 400×300 card, inside the old 60% card) must dismiss"
        );
    });
}

#[test]
fn sized_modal_inside_click_does_not_dismiss() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, _modal_id, dismiss) =
            sized_modal_rig(ContentSpy { clicked }, |d| d.width(400.0).height(300.0));
        visible.set(true);
        tick(&mut runtime);

        // Window center (400,300) is inside the sized card → NOT an outside click.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(400.0, 300.0);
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
            "a click at the center of the sized card must NOT dismiss"
        );
        // Control — a far scrim click IS outside → dismisses (non-vacuous).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(10.0, 10.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(dismiss.get(), 1, "a far scrim click dismisses");
    });
}

#[test]
fn sized_form_wrapper_placed_at_sized_inner_rect() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));
        let dialog: FormDialog<TestFields> = runtime.scope_run(|| {
            // Intentionally UNtitled — a rendered title reserves a header band
            // that shifts the wrapper down; this witness isolates the CARD-sizing
            // geometry (wrapper == card inner rect). Title rendering is covered by
            // behav_form_dialog_title.rs.
            FormDialog::new(
                visible.clone(),
                TestFields {
                    important: Signal::new(false),
                },
            )
            .width(400.0)
            .height(300.0)
        });
        let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime
            .insert_dyn_scoped(Box::new(FullWindowBox { child: form_id }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "form dialog mounted");

        let wrapper_id = first_child_of(&runtime, form_id).expect("realized wrapper child");
        let got = snapshot_of(&runtime, wrapper_id).expect("wrapper committed bounds");

        // Card = centered 400×300; wrapper = card inset by the 8px FormDialog inset.
        let want = inset(centered_card(400.0, 300.0), FORM_INSET);
        assert!(
            rect_approx_eq(got, want),
            "sized form wrapper must land in the 400×300 card's inner rect: got {got:?}, want {want:?}"
        );
    });
}

#[test]
fn pct_modal_card_is_window_relative() {
    on_main(|| {
        // `.width(40.pct())` = 40% of the 800px window = 320; `.height(50.pct())`
        // = 50% of 600 = 300. Proves the `.pct()` ergonomic compiles on the
        // dialog builder AND that percent resolves against the WINDOW (device-
        // flexible), not a fixed px.
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, modal_id, _dismiss) =
            sized_modal_rig(ContentSpy { clicked }, |d| {
                d.width(40.pct()).height(50.pct())
            });
        visible.set(true);
        tick(&mut runtime);

        let content_id = first_child_of(&runtime, modal_id).expect("realized content child");
        let got = snapshot_of(&runtime, content_id).expect("content child committed bounds");

        // Card = centered 320×300; content = card inset by the 16px padding.
        let want = inset(centered_card(320.0, 300.0), MODAL_PADDING);
        assert!(
            rect_approx_eq(got, want),
            "percent modal card must be window-relative (40%×50% of 800×600 = 320×300): \
             got {got:?}, want {want:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  GREEN both sides — no-regression: an UNSIZED modal stays at 60%
// ════════════════════════════════════════════════════════════════════════

#[test]
fn default_modal_content_child_still_60_percent() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(false));
        let (mut runtime, visible, modal_id, _dismiss) =
            sized_modal_rig(ContentSpy { clicked }, |d| d);
        visible.set(true);
        tick(&mut runtime);

        let content_id = first_child_of(&runtime, modal_id).expect("realized content child");
        let got = snapshot_of(&runtime, content_id).expect("content child committed bounds");

        // Default = 60% card (480×360) inset by 16px.
        let want = inset(centered_card(480.0, 360.0), MODAL_PADDING);
        assert!(
            rect_approx_eq(got, want),
            "an unsized modal must stay at the 60% card inner rect: got {got:?}, want {want:?}"
        );
    });
}
