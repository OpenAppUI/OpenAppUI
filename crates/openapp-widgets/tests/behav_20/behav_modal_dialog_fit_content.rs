//! **A `ModalDialog` card sizes to its measured content** (born as the opt-in
//! `.fit_content()`; since w5-62 R1 fit is the default and that builder is
//! retired).
//!
//! Before this change a `ModalDialog` card could only be a declared px/percent
//! size or the 60%×60% window default ([`openapp_widget::dialog_panel_rect`]);
//! there was no way to size the card SNUG to whatever its content measures. A
//! consumer therefore hand-tuned a fixed `.height(..)` and had to keep it in
//! sync as the content changed (the model-chat settings dialog's `520×352`).
//!
//! These witnesses drive a real `Runtime::tick` loop and pin the fit:
//! - `fit_card_height_tracks_content_intrinsic` — an UNSET height axis is sized
//!   to `content_intrinsic + chrome`, NOT the 60% default.
//! - `fit_card_grows_when_content_grows` — when the content's intrinsic height
//!   grows (an inline error line appearing), the card grows with it.
//! - `fit_outside_click_boundary_follows_fit_card` — the dismiss boundary the
//!   runtime feeds tracks the FIT card, not the 60% card (a click in the dead
//!   margin between them dismisses; a click inside the fit card does not).
//! - `fit_declared_axis_wins_and_max_clamps` — a declared `.width()` overrides
//!   the fit on its axis, and `max_height` caps a tall fit card.
//! - `fit_with_actions_reserves_action_band` — with actions, the card reserves a
//!   bottom band so content + action row do not overlap.
//! - `no_fit_modal_still_60_percent` — (re-pointed by w5-62, name kept) the 60%
//!   card is an explicit declaration through the size door: a modal declaring
//!   `.min_height(Dimension::Percent(0.6))` is the 60% card.
//!
//! Authored RED against a no-op `.fit_content()` (the builder stored the flag
//! but nothing consumed it): the fit witnesses failed because the card stayed
//! at the declared/60% derivation.

#![allow(clippy::bool_assert_comparison)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{button, modal_dialog, ModalDialog};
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
/// `dialog::DEFAULT_CONTENT_PADDING`.
const PAD: f32 = 16.0;
/// The fit action-row band (action height + a `PAD` gap above it).
const ACTION_H: f32 = 32.0;
const ACTION_BAND: f32 = ACTION_H + PAD;

fn centered_card(w: f32, h: f32) -> Rect {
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

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn mouse_down(pos: Point) -> UiEventDown {
    UiEventDown { pos }
}

// Thin wrapper so the test reads naturally; the real event is built below.
struct UiEventDown {
    pos: Point,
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

fn first_child_of(runtime: &Runtime, parent: WidgetId) -> Option<WidgetId> {
    let arena = runtime.arena();
    let mut out = Vec::new();
    arena.get(parent)?.children(&mut out);
    out.first().copied()
}

// ─── Content leaves with a KNOWN intrinsic size ────────────────────────────

/// A leaf with a fixed width-independent intrinsic size — the fit target is a
/// deterministic function of it.
struct FixedLeaf {
    size: Size,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.size.into())
    }
}

/// A leaf whose intrinsic HEIGHT is a reactive `Signal<f32>` — models content
/// that grows (an inline error line appearing pushes the form taller).
struct GrowLeaf {
    w: f32,
    h: Signal<f32>,
}
impl Renderable for GrowLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GrowLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GrowLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: self.w,
                height: self.h.get(),
            }
            .into(),
        )
    }
}

/// A full-window structural root holding the modal, so `window = bounds[root]`
/// is the true viewport (rooting a sized/fit modal directly would let its card
/// width shrink the root box and confound the window derivation).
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
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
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
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(vec![
            openapp_widget::StructuralChildPlacement::new(
                self.child,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size: own_solved_size,
                },
            ),
        ]))
    }
}

/// Root a runtime at a `ModalDialog` (wrapped in a full-window box).
fn fit_modal_rig(
    content: impl Widget,
    apply: impl FnOnce(ModalDialog) -> ModalDialog,
) -> (Runtime, Signal<bool>, WidgetId, FallingEdges) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    // Owner ruling #1: the close notification is `visible`'s falling edge.
    let dismiss = count_falling_edges(&visible);
    let dialog: ModalDialog = runtime.scope_run(|| {
        // NOTE: intentionally UNtitled — a title reserves a header band that
        // shifts the content; these witnesses isolate the fit-SIZING geometry.
        // The title+fit interaction is covered by `behav_modal_dialog_title.rs`.
        apply(modal_dialog(visible.clone(), content))
    });
    let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    let (root_id, _) =
        runtime.insert_dyn_scoped(Box::new(FullWindowBox { child: modal_id }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, modal_id, dismiss)
}

// ════════════════════════════════════════════════════════════════════════
//  RED — the fit card is sized to the content
// ════════════════════════════════════════════════════════════════════════

#[test]
fn fit_card_height_tracks_content_intrinsic() {
    on_main(|| {
        // content 200×120, width declared 400, height fits → card 400 × (120+32).
        let (mut runtime, visible, modal_id, _d) = fit_modal_rig(
            FixedLeaf {
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
            |d| d.width(400.0),
        );
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "modal mounted");

        let want_card_h = 120.0 + 2.0 * PAD; // 152
        let content_id = first_child_of(&runtime, modal_id).expect("content child");
        let got = snapshot_of(&runtime, content_id).expect("content committed");
        // Content sits inside a 400×152 card, inset by PAD on both edges.
        assert!(
            approx(got.size.width, 400.0 - 2.0 * PAD) && approx(got.size.height, 120.0),
            "fit content should fill a 368×120 inner rect of a 400×152 card; got {got:?}"
        );
        // The card top edge = (600 - 152)/2; assert via content origin.y = card.top + PAD.
        let card_top = (VIEWPORT.height - want_card_h) * 0.5;
        assert!(
            approx(got.origin.y, card_top + PAD),
            "fit card height must be {want_card_h} (content+chrome), NOT the 60% default; \
             content origin.y {got:?} implies a taller card"
        );
    });
}

#[test]
fn fit_card_grows_when_content_grows() {
    on_main(|| {
        let h = Signal::new(120.0);
        let (mut runtime, visible, modal_id, _d) = fit_modal_rig(
            GrowLeaf {
                w: 200.0,
                h: h.clone(),
            },
            |d| d.width(400.0),
        );
        visible.set(true);
        tick(&mut runtime);
        let content_id = first_child_of(&runtime, modal_id).expect("content child");
        let before = snapshot_of(&runtime, content_id)
            .expect("content committed")
            .size
            .height;

        // The content grows by 60 (an inline error line appears).
        h.set(180.0);
        tick(&mut runtime);
        let after = snapshot_of(&runtime, content_id)
            .expect("content committed")
            .size
            .height;

        assert!(
            approx(before, 120.0) && approx(after, 180.0),
            "the fit card's content height must track the content intrinsic \
             (120 → 180); got before={before}, after={after}"
        );
    });
}

#[test]
fn fit_outside_click_boundary_follows_fit_card() {
    on_main(|| {
        // width 400, fit height = 152 → card y ∈ [(600-152)/2, ..] = [224, 376].
        let (mut runtime, visible, _modal_id, dismiss) = fit_modal_rig(
            FixedLeaf {
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
            |d| d.width(400.0),
        );
        visible.set(true);
        tick(&mut runtime);

        // (400, 200): inside the 60% card (y ∈ [120, 480]) but ABOVE the fit
        // card (y < 224) → dismisses ONLY if the boundary is the fit card.
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = mouse_down(openapp_geo::space::Point::new(400.0, 200.0));
            let runtime: &mut Runtime = __w606_input_0;
            let at: UiEventDown = __w606_input_1;
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at.pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            dismiss.get(),
            1,
            "a click above the short fit card (but inside the 60% card) must dismiss"
        );
    });
}

#[test]
fn fit_inside_click_does_not_dismiss() {
    on_main(|| {
        let (mut runtime, visible, _modal_id, dismiss) = fit_modal_rig(
            FixedLeaf {
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
            |d| d.width(400.0),
        );
        visible.set(true);
        tick(&mut runtime);
        // Window center is inside the fit card → not an outside click.
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = mouse_down(openapp_geo::space::Point::new(400.0, 300.0));
            let runtime: &mut Runtime = __w606_input_0;
            let at: UiEventDown = __w606_input_1;
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at.pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            dismiss.get(),
            0,
            "a click at the fit card center must NOT dismiss"
        );
    });
}

/// Pure-primitive unit test for the shared engine: a declared axis WINS over
/// the fit target, an unset axis TAKES the fit target, and `min_*`/`max_*` clamp
/// the result (the same machinery `dialog_panel_rect` uses, so this also guards
/// `FormDialog`'s future reuse). GREEN both sides — it exercises the exported
/// function directly, independent of the widget wiring.
#[test]
fn dialog_fit_panel_rect_declared_wins_fit_fills_and_clamps() {
    use openapp_style::Dimension;
    use openapp_widget::{dialog_fit_panel_rect, LayoutStyle};

    let window: openapp_geo::space::Rect<openapp_geo::space::Window> = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: VIEWPORT,
    };
    let fit = Size {
        width: 232.0,
        height: 152.0,
    };

    // Declared width wins; unset height takes the fit target.
    let s = LayoutStyle::default().with_width(Dimension::Px(400.0));
    let r = dialog_fit_panel_rect(window, &s, fit);
    assert!(
        approx(r.size.width, 400.0) && approx(r.size.height, 152.0),
        "declared width 400 wins, unset height fits to 152; got {r:?}"
    );

    // max_height clamps a tall fit target below it.
    let s = LayoutStyle::default().with_max_height(Dimension::Px(100.0));
    let r = dialog_fit_panel_rect(window, &s, fit);
    assert!(
        approx(r.size.height, 100.0),
        "max_height 100 must clamp the 152 fit target; got {r:?}"
    );

    // min_width floors a small fit target.
    let s = LayoutStyle::default().with_min_width(Dimension::Px(320.0));
    let r = dialog_fit_panel_rect(window, &s, fit);
    assert!(
        approx(r.size.width, 320.0),
        "min_width 320 must floor the 232 fit target; got {r:?}"
    );
}

#[test]
fn fit_with_actions_reserves_action_band() {
    on_main(|| {
        let (mut runtime, visible, modal_id, _d) = fit_modal_rig(
            FixedLeaf {
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
            |d| d.width(400.0).action(button("OK")),
        );
        visible.set(true);
        tick(&mut runtime);

        let content_id = first_child_of(&runtime, modal_id).expect("content child");
        let content = snapshot_of(&runtime, content_id).expect("content committed");
        // Content stays snug at its 120 intrinsic (the action band is separate).
        assert!(
            approx(content.size.height, 120.0),
            "with actions, content must stay snug at its 120 intrinsic (band is reserved \
             separately); got {content:?}"
        );
        // Card height = content(120) + 2*PAD + ACTION_BAND.
        let want_card_h = 120.0 + 2.0 * PAD + ACTION_BAND;
        let card_top = (VIEWPORT.height - want_card_h) * 0.5;
        assert!(
            approx(content.origin.y, card_top + PAD),
            "the action band must add {ACTION_BAND} to the fit card height; \
             content origin.y {content:?} implies otherwise"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  w5-62 (R1) re-point — fit is the DEFAULT; the 60% card is an explicit
//  declaration through the size door: `.min_height(Dimension::Percent(0.6))`
// ════════════════════════════════════════════════════════════════════════

#[test]
fn no_fit_modal_still_60_percent() {
    on_main(|| {
        let (mut runtime, visible, modal_id, _d) = fit_modal_rig(
            FixedLeaf {
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
            // The 60% floor, declared (fit is the default since w5-62).
            |d| {
                d.width(400.0)
                    .min_height(openapp_style::Dimension::Percent(0.6))
            },
        );
        visible.set(true);
        tick(&mut runtime);
        let content_id = first_child_of(&runtime, modal_id).expect("content child");
        let got = snapshot_of(&runtime, content_id).expect("content committed");
        // The declared 60% floor → 60% of 600 = 360; inner height 328.
        let card = centered_card(400.0, 360.0);
        assert!(
            approx(got.origin.y, card.origin.y + PAD) && approx(got.size.height, 360.0 - 2.0 * PAD),
            "a declared 60% min_height must give the 60% (360) card; got {got:?}"
        );
    });
}
