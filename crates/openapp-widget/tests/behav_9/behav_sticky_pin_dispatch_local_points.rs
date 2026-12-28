//! **STICKY-ON-SCROLL (v1) — the DISPATCH-side local-point mirrors must fold
//! the accumulated sticky pin (`−pin_y`), exactly like paint / hit-test /
//! damage do.**
//!
//! Hit-test ROUTING to a pinned sticky subtree is pin-aware
//! (`hit_test.rs` maps the point by `−pin_y` before descending a sticky
//! child). But the runtime's dispatch path re-derives per-widget LOCAL
//! points in several places with the pin-BLIND `pos + off` idiom
//! (`accumulated_scroll_offset_for` only), so every widget inside a PINNED
//! sticky subtree receives a local point skewed by exactly `pin_y`:
//!
//! - **cursor-icon walk** (`runtime.rs` §5.4 MouseMove arm): a
//!   region-dependent cursor (Splitter seam, canvas hot-zone) resolves the
//!   wrong band while pinned;
//! - **drag-source `local_press`** (`runtime.rs` threshold-cross promotion):
//!   a sub-item drag-payload snapshot picks the wrong row while pinned;
//! - **drop-target `node_local`** (typed Drop arm + erased MouseUp Drop arm
//!   + `update_drag_hover` can_accept consult): `can_accept`/`on_drop` in a
//!   pinned header get a position off by `pin_y`.
//!
//! # House RED-witness idiom (AP#15)
//!
//! Authored RED-FIRST at HEAD (sticky mechanism landed, dispatch mirrors
//! pin-blind): every arm fails with the local point skewed by exactly
//! `pin_y = 20`. GREENS when each dispatch-side mirror folds
//! `accumulated_sticky_pin_for` into its content-space mapping (the single
//! source of truth the damage map + skip filter already consume). The
//! ghost-click gate half of the same class is pinned consumer-level in
//! `openapp-widgets/tests/behav_sticky_scrollarea_pinning.rs` (arms 6/7).
//!
//! # Fixtures + geometry (the card-1 `Placer`/spy-leaf stubs)
//!
//! Root(0,0,400×200) → viewport rel(20,20) 160×80 with `off = (0,60)` →
//! content rel(0,0) 160×200 (committed OFFSET-FREE) →
//!   A rel(0,0)  160×40  (committed window y 20..60)
//!   S rel(0,40) 160×30  (committed window y 60..90)  ← sticky SPY leaf
//!   B rel(0,70) 160×130 (committed window y 90..220)
//!
//! `pin_y = off.y − (S.y − vp.y) = 60 − 40 = 20` → S's ink lands PINNED at
//! screen y 20..50 (x 20..180). The probe point `P = (100, 45)` is inside
//! that pinned ink. The correct S-local point is
//! `P − origin + off − pin = (80, 25)`; the pin-blind mapping yields
//! `(80, 45)` — BELOW S's own 30px height, an impossible in-bounds local.
//! That 25-vs-45 split (exactly `pin_y`) is the band-aid-immune
//! discriminator every arm turns on.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, CursorIcon, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::drag::DragEvent;
use openapp_widget::{
    EventCtx, LayoutStyle, PaintCtx, Renderable, Runtime, StickyEdge, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetApp, WidgetArena,
};

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// The drag payload the spy leaf's snapshot mints.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RowPayload(u32);

/// The sticky SPY leaf — records every dispatch-side LOCAL point handed to
/// it: `cursor_icon`'s arg, the drag-source snapshot's `press_pos`, and the
/// drop-target `can_accept`/`on_drop` positions.
struct SpyLeaf {
    size: Size,
    id: openapp_widget::IdPublication,
    /// `cursor_icon` → `Some(NsResize)` iff `local.y ∈ [band.0, band.1)`.
    cursor_band: (f32, f32),
    cursor_locals: Rc<RefCell<Vec<openapp_geo::space::Point<openapp_geo::space::Local>>>>,
    drag_source: bool,
    press_locals: Rc<RefCell<Vec<openapp_geo::space::Point<openapp_geo::space::Local>>>>,
    drop_target: bool,
    can_accept_locals: Rc<RefCell<Vec<openapp_geo::space::Point<openapp_geo::space::Local>>>>,
    drop_locals: Rc<RefCell<Vec<openapp_geo::space::Point<openapp_geo::space::Local>>>>,
}

impl SpyLeaf {
    fn new(size: Size) -> Self {
        Self {
            size,
            id: openapp_widget::IdPublication::new(),
            cursor_band: (20.0, 30.0),
            cursor_locals: Rc::new(RefCell::new(Vec::new())),
            drag_source: false,
            press_locals: Rc::new(RefCell::new(Vec::new())),
            drop_target: false,
            can_accept_locals: Rc::new(RefCell::new(Vec::new())),
            drop_locals: Rc::new(RefCell::new(Vec::new())),
        }
    }
}

impl Renderable for SpyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SpyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _ev: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        self.cursor_locals.borrow_mut().push(local_pos);
        let (top, bot) = self.cursor_band;
        (local_pos.y >= top && local_pos.y < bot).then_some(CursorIcon::NsResize)
    }

    fn type_name(&self) -> &'static str {
        "SpyLeaf"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().sticky({
            openapp_widget::MappingValue::computed(move |_bounds| Some(StickyEdge::Top))
        })
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
        {
            if self.drop_target {
                let accept_locals = Rc::clone(&self.can_accept_locals);
                let drop_locals = Rc::clone(&self.drop_locals);
                // The erased drop-target closure type mirrors the production
                // `Rc<dyn Fn(&dyn Any, Point) -> bool>` registry signature; a type
                // alias would not clarify a one-off test spy. Same disposition as
                // `toolbar.rs`'s module-level `type_complexity` allow.
                #[allow(clippy::type_complexity)]
                let can_accept: Rc<dyn Fn(&dyn std::any::Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool> =
                    Rc::new(move |any: &dyn std::any::Any, pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                        if any.downcast_ref::<RowPayload>().is_some() {
                            accept_locals.borrow_mut().push(pos);
                            true
                        } else {
                            false
                        }
                    });
                let on_drop: Rc<dyn Fn(RowPayload, openapp_geo::space::Point<openapp_geo::space::Local>)> =
                    Rc::new(move |_p: RowPayload, pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                        drop_locals.borrow_mut().push(pos);
                    });
                // Register BOTH sidecars — the production `register_drop_targets`
                // idiom (see Breadcrumb): the typed registry serves
                // `dispatch_drag_event::<T>` (arm 2), the erased registry serves the
                // live-pointer MouseMove-hover + MouseUp-Drop arms (arm 3).

                mount.drop_target({
                    let handler = on_drop;
                    let accept = can_accept;
                    let enter = Rc::new(|_any: &dyn std::any::Any| {});
                    let leave = Rc::new(|| {});
                    openapp_widget::DropDecl::new(move |value: RowPayload, pos| handler(value, pos))
                        .resolve(move |value, pos| {
                            accept(value as &dyn std::any::Any, pos)
                                .then_some(openapp_widget::DropPlacement::Accept)
                        })
                        .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                        .leave_probe_for_test(move || leave())
                });
            }
        }
        {
            if self.drag_source {
                let locals = Rc::clone(&self.press_locals);
                mount.drag_source(
                    openapp_widget::DragSourceDecl::<RowPayload>::new(
                        move |press_pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                            locals.borrow_mut().push(press_pos);
                            RowPayload(7)
                        },
                    )
                    .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
                );
            }
        }
    }
}

/// Plain solid leaf (non-sticky filler).
struct Filler {
    size: Size,
}
impl Renderable for Filler {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Filler {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Filler"
    }
}

/// Structural container placing children at explicit PARENT-RELATIVE rects
/// (the card-1 `Placer` stub); `scroll: Some(off)` makes it a scroll
/// viewport (content committed offset-free, painted under `translate(−off)`).
struct Placer {
    sizing: LayoutStyle,
    scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
    child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Placer {
    fn new(
        w: f32,
        h: f32,
        scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
        children: Vec<(
            openapp_geo::space::Rect<openapp_geo::space::Local>,
            Box<dyn Widget>,
        )>,
    ) -> Self {
        let (child_rects, inline) = children.into_iter().unzip();
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(w))
                .with_height(Dimension::Px(h)),
            scroll,
            child_rects,
            inline,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Placer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Placer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Placer"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(offset) = self.scroll {
            declare_scroll::<Self>(mount, offset);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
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
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.child_rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

// ── Geometry ──────────────────────────────────────────────────────────

const WINDOW: Size = Size {
    width: 400.0,
    height: 200.0,
};
const OFF: openapp_geo::space::Point<openapp_geo::space::Content> =
    openapp_geo::space::Point::new(0.0, 60.0);
/// `pin_y = off.y − (S.y − vp.y) = 60 − (60 − 20) = 20`.
const PIN_Y: f32 = 20.0;
/// Probe inside S's PINNED ink (screen x 20..180, y 20..50).
const PROBE: Point = openapp_geo::space::Point::new(100.0, 45.0);
/// S's committed (offset-free) window rect.
const S_RECT: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 60.0),
    size: Size {
        width: 160.0,
        height: 30.0,
    },
};

fn rel(x: f32, y: f32, w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// The correct (pin-aware) S-local point for a window-space `p`:
/// `p − origin + off − pin`.
fn expected_local(p: Point) -> openapp_geo::space::Point<openapp_geo::space::Local> {
    openapp_geo::space::Point::new(
        p.x - S_RECT.origin.x + OFF.x,
        p.y - S_RECT.origin.y + OFF.y - PIN_Y,
    )
}

fn approx(
    a: openapp_geo::space::Point<openapp_geo::space::Local>,
    b: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> bool {
    (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
}

/// Build the shared A/S/B tree around a configured spy leaf; returns the
/// root Placer.
fn build_tree(spy: SpyLeaf) -> Placer {
    let content = Placer::new(
        160.0,
        200.0,
        None,
        vec![
            (
                rel(0.0, 0.0, 160.0, 40.0),
                Box::new(Filler {
                    size: Size {
                        width: 160.0,
                        height: 40.0,
                    },
                }) as Box<dyn Widget>,
            ),
            (rel(0.0, 40.0, 160.0, 30.0), Box::new(spy)),
            (
                rel(0.0, 70.0, 160.0, 130.0),
                Box::new(Filler {
                    size: Size {
                        width: 160.0,
                        height: 130.0,
                    },
                }),
            ),
        ],
    );
    let viewport = Placer::new(
        160.0,
        80.0,
        Some(OFF),
        vec![(
            rel(0.0, 0.0, 160.0, 200.0),
            Box::new(content) as Box<dyn Widget>,
        )],
    );
    Placer::new(
        WINDOW.width,
        WINDOW.height,
        None,
        vec![(
            rel(20.0, 20.0, 160.0, 80.0),
            Box::new(viewport) as Box<dyn Widget>,
        )],
    )
}

/// Assert S's committed rect is the documented geometry (so every arm's
/// expected-local math is anchored to REAL layout, not doc drift).
fn assert_s_geometry(app: &mut WidgetApp, s_id: WidgetId) {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(s_id)
        .expect("S committed bounds");
    assert_eq!(
        rect, S_RECT,
        "GEOMETRY: S must commit offset-free at {S_RECT:?}; got {rect:?}"
    );
}

// ── Null painter ──────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;

// ─────────────────────────────────────────────────────────────────────
// Arm 1 — CURSOR-ICON walk (§5.4 MouseMove arm): the local point handed to
// `Widget::cursor_icon` on a PINNED sticky widget must be pin-aware.
// The spy returns NsResize only over local y ∈ [20, 30) — the band VISUALLY
// under the probe. Pin-blind local y = 45 falls outside (below the widget's
// own 30px height!) and resolves no cursor.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn cursor_icon_local_pos_is_pin_aware_on_pinned_sticky() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let spy = SpyLeaf::new(Size {
                width: 160.0,
                height: 30.0,
            });
            let s_id = spy.id.clone();
            let cursor_locals = Rc::clone(&spy.cursor_locals);
            let root = || WidgetApp::root(build_tree(spy));

            let mut app = WidgetApp::new_once(root);
            let recorder: Rc<Cell<Option<CursorIcon>>> = Rc::new(Cell::new(None));
            {
                let rec = Rc::clone(&recorder);
                app.runtime_mut(WindowId::MAIN)
                    .expect("registered window")
                    .bind_window_sink(std::rc::Rc::new(
                        openapp_widget::test_support::RecordingWindowSink::with_observer({
                            let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                                Rc::new(move |icon: CursorIcon| rec.set(Some(icon)));
                            std::rc::Rc::new(move |event| match event {
                                openapp_widget::test_support::WindowSinkEvent::CursorIcon(
                                    value,
                                ) => {
                                    callback(value);
                                    true
                                }
                                _ => true,
                            })
                        }),
                    ));
            }
            let mut painter = MockPainter::default();
            app.draw(WindowId::MAIN, &mut painter, WINDOW);
            let s_id = s_id.read_only().peek().expect("S id after insert");
            assert_s_geometry(&mut app, s_id);

            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = PROBE;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });

            let expected = expected_local(PROBE); // (80, 25)
            let seen = cursor_locals.borrow().clone();
            assert!(
                seen.iter().any(|&p| approx(p, expected)),
                "CURSOR WALK (the bug): a MouseMove at {PROBE:?} — inside S's PINNED \
                 ink (screen y 20..50) — must hand cursor_icon the pin-aware local \
                 {expected:?} (pos − origin + off − pin_y). Got {seen:?}: the walk \
                 folds +off but not −pin_y, skewing the local by exactly \
                 pin_y = {PIN_Y}.",
            );
            assert_eq!(
                recorder.get(),
                Some(CursorIcon::NsResize),
                "CURSOR WALK (consequence): the band cursor (local y ∈ [20,30)) is \
                 VISUALLY under {PROBE:?}, so the resolved cursor must be NsResize. \
                 Pin-blind local y = 45 lands outside the band (and outside the \
                 widget's own height) → no cursor resolves.",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Arm 2 — TYPED Drop arm (`dispatch_drag_event::<T>` Drop): a pinned drop
// target's `can_accept` + `on_drop` must receive the pin-aware local point.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn typed_drop_arm_hands_pinned_target_pin_aware_local_pos() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut spy = SpyLeaf::new(Size {
                width: 160.0,
                height: 30.0,
            });
            spy.drop_target = true;
            let can_accept_locals = Rc::clone(&spy.can_accept_locals);
            let drop_locals = Rc::clone(&spy.drop_locals);
            let root = build_tree(spy);

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x57_1c_11).unwrap()));
            let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(root) as Box<dyn Widget>);
            rt.set_root(root_id);
            let mut painter = MockPainter::default();
            rt.tick(&[], WINDOW, &mut painter);

            let source_id = rt.root().expect("the mounted root is the live drag source");
            rt.dispatch_drag_event::<RowPayload>(DragEvent::Start {
                source_id,
                payload: RowPayload(7),
                cursor: PROBE,
            });
            let accepted = rt.dispatch_drag_event::<RowPayload>(DragEvent::Drop { cursor: PROBE });
            assert!(
                accepted,
                "vacuity: the Drop at {PROBE:?} must be ACCEPTED by the pinned spy \
                 target (pin-aware hit-test routes to it) — if this fails, routing \
                 broke, not the local-point mapping",
            );

            let expected = expected_local(PROBE); // (80, 25)
            let accepts = can_accept_locals.borrow().clone();
            let drops = drop_locals.borrow().clone();
            assert!(
                !accepts.is_empty() && accepts.iter().all(|&p| approx(p, expected)),
                "TYPED DROP ARM (the bug): can_accept on the PINNED target must \
                 receive the pin-aware local {expected:?}; got {accepts:?} — the \
                 node_local mirror folds +off but not −pin_y (skew = pin_y {PIN_Y}).",
            );
            assert!(
                drops.len() == 1 && approx(drops[0], expected),
                "TYPED DROP ARM (the bug): on_drop on the PINNED target must receive \
                 the pin-aware local {expected:?}; got {drops:?}.",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Arm 3 — ERASED pointer-driven drag flow, all three remaining mirrors in
// one production sequence (MouseDown → threshold-cross MouseMove → MouseUp):
//   * drag-source `local_press` (threshold-cross promotion),
//   * drag-hover erased `can_accept` (`update_drag_hover`),
//   * erased MouseUp Drop arm `node_local`.
// The spy is BOTH the drag source and the drop target, pinned throughout.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn erased_drag_flow_hands_pinned_widgets_pin_aware_local_points() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut spy = SpyLeaf::new(Size {
                width: 160.0,
                height: 30.0,
            });
            spy.drag_source = true;
            spy.drop_target = true;
            let s_id = spy.id.clone();
            let press_locals = Rc::clone(&spy.press_locals);
            let can_accept_locals = Rc::clone(&spy.can_accept_locals);
            let drop_locals = Rc::clone(&spy.drop_locals);
            let root = || WidgetApp::root(build_tree(spy));

            let mut app = WidgetApp::new_once(root);
            let mut painter = MockPainter::default();
            app.draw(WindowId::MAIN, &mut painter, WINDOW);
            let s_id = s_id.read_only().peek().expect("S id after insert");
            assert_s_geometry(&mut app, s_id);

            // Press on the PINNED ink, drag 10px right (> 4px Manhattan
            // threshold → promotion), release there (still on the pinned ink).
            let move_pos = openapp_geo::space::Point::new(PROBE.x + 10.0, PROBE.y);
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = PROBE;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = move_pos;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            let _ = app.on_event(WindowId::MAIN, &{
                let __w606_input_0 = move_pos;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });

            // (a) drag-source local_press — from the PRESS point.
            let expected_press = expected_local(PROBE); // (80, 25)
            let presses = press_locals.borrow().clone();
            assert!(
                presses.len() == 1 && approx(presses[0], expected_press),
                "DRAG-SOURCE local_press (the bug): the threshold-cross snapshot on \
                 the PINNED source must receive the pin-aware local {expected_press:?} \
                 for press {PROBE:?}; got {presses:?} — a sub-item payload resolution \
                 picks a row off by exactly pin_y = {PIN_Y}.",
            );

            // (b) drag-hover + drop-arm consults — from the CURSOR point.
            let expected_cursor = expected_local(move_pos); // (90, 25)
            let accepts = can_accept_locals.borrow().clone();
            assert!(
                !accepts.is_empty() && accepts.iter().all(|&p| approx(p, expected_cursor)),
                "DRAG-HOVER / DROP-GATE can_accept (the bug): every consult on the \
                 PINNED target must receive the pin-aware local {expected_cursor:?} \
                 for cursor {move_pos:?}; got {accepts:?}.",
            );

            // (c) erased MouseUp Drop arm — on_drop position.
            let drops = drop_locals.borrow().clone();
            assert!(
                drops.len() == 1 && approx(drops[0], expected_cursor),
                "ERASED DROP ARM (the bug): on_drop on the PINNED target must receive \
                 the pin-aware local {expected_cursor:?}; got {drops:?}.",
            );
        });
    });
}

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
