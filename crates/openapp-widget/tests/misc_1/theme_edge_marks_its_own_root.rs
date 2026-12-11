//! **w5-131 — the window theme edge marks ITS OWN, CURRENT root.**
//!
//! A window's theme change marks the window's root through the id-keyed path
//! (`SignalRuntime::enqueue_pending_widget_dirty`) under the window's
//! subscription owner; the mark reopens the geometry preparation gate and the
//! walk's per-node check re-prepares every look whose theme moved. The root it
//! marks is the one `set_root` last installed. These legs pin the edges of
//! that: a REPLACED root, a flip BEFORE any root, a FIRST subscription after a
//! drawn frame, and two windows whose roots
//! share a `WidgetId` (each arena mints from 1) — a flip of one window marks
//! only its own root. FINDING (w5-140, registered): when the other window
//! DRAWS in the same frame, its apply of the flat queue marks its colliding
//! root too (an extra paint, not a stale look; older than w5-131 —
//! `Widget::mark_dirty` shares the path).
//!
//! The probe records the ink it PREPARED (`prepare_geometry`, from
//! `GeometryCtx::app_theme`) and paints that ink — the shape of a Text whose
//! paragraph is shaped in preparation. A frame is `layout` + `paint` (both run
//! the preparation gate), after the signal flush that runs the theme effect.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widget::{GeometryCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Prepares its ink from the resolved theme and paints the prepared ink.
struct InkProbe {
    prepared: Cell<Option<Color>>,
    painted: Rc<RefCell<Vec<Color>>>,
}

impl InkProbe {
    fn new() -> (Self, Rc<RefCell<Vec<Color>>>) {
        let painted = Rc::new(RefCell::new(Vec::new()));
        (
            Self {
                prepared: Cell::new(None),
                painted: painted.clone(),
            },
            painted,
        )
    }
}

impl Renderable for InkProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if let Some(ink) = self.prepared.get() {
            self.painted.borrow_mut().push(ink);
        }
    }
}

impl Widget for InkProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        ctx: &GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.prepared.set(Some(ctx.app_theme.on_background));
    }
}

fn runtime(window_raw: u64, theme: &Signal<Theme>) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    rt.subscribe_theme(theme.clone());
    rt
}

fn frame(rt: &mut Runtime) {
    rt.layout(Size {
        width: 200.0,
        height: 200.0,
    });
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.paint(&mut spy);
}

fn last(painted: &Rc<RefCell<Vec<Color>>>) -> Option<Color> {
    painted.borrow().last().copied()
}

fn inks() -> (Color, Color) {
    let (dark, light) = (Theme::dark().on_background, Theme::light().on_background);
    assert_ne!(dark, light, "precondition: the dark and light inks differ");
    (dark, light)
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=a window whose root was REPLACED marks the NEW root on a theme change: the new root's look shows the new theme in the frame after the flip
#[test]
fn a_theme_change_after_the_root_is_replaced_reaches_the_new_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (dark, light) = inks();
            let theme = Signal::new(Theme::dark());
            let mut rt = runtime(1, &theme);
            let (first, _) = InkProbe::new();
            let (first_id, _h1) = rt.arena_mut().insert(Box::new(first));
            rt.set_root(first_id);
            frame(&mut rt);
            let (second, painted) = InkProbe::new();
            let (second_id, _h2) = rt.arena_mut().insert(Box::new(second));
            rt.set_root(second_id);
            frame(&mut rt);
            frame(&mut rt);
            assert_eq!(last(&painted), Some(dark), "setup: the new root paints the dark ink");

            theme.set(Theme::light());
            SignalRuntime::flush();
            frame(&mut rt);
            assert_eq!(
                last(&painted),
                Some(light),
                "[w5-131] after the root was replaced, a theme change must reach the NEW root's look \
                 in the frame after the flip"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=a theme change BEFORE any root is set marks nothing and does not panic; the root set afterwards shows the current theme
#[test]
fn a_theme_change_before_any_root_marks_nothing() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (_, light) = inks();
            let theme = Signal::new(Theme::dark());
            let mut rt = runtime(1, &theme);
            let clock = SignalRuntime::widget_invalidation_clock();
            theme.set(Theme::light());
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::widget_invalidation_clock(),
                clock,
                "[w5-131] a theme change with no root must mark nothing"
            );
            let (probe, painted) = InkProbe::new();
            let (id, _h) = rt.arena_mut().insert(Box::new(probe));
            rt.set_root(id);
            frame(&mut rt);
            assert_eq!(
                last(&painted),
                Some(light),
                "the root set after the flip shows the current theme"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=a window that drew with its default theme and is subscribed to a theme only AFTERWARDS (the DevTools bridge's SystemTheme request, WidgetApp::theme on allocated runtimes) shows the subscribed theme in the frame after the subscription
#[test]
fn a_first_theme_subscription_after_a_drawn_frame_reaches_the_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (dark, light) = inks();
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (probe, painted) = InkProbe::new();
            let (id, _h) = rt.arena_mut().insert(Box::new(probe));
            rt.set_root(id);
            frame(&mut rt);
            frame(&mut rt);
            assert_eq!(last(&painted), Some(light), "setup: an unsubscribed window draws its default (light) theme");

            rt.subscribe_theme(Signal::new(Theme::dark()));
            SignalRuntime::flush();
            frame(&mut rt);
            assert_eq!(
                last(&painted),
                Some(dark),
                "[w5-131] a FIRST theme subscription after a drawn frame must reach the root's look in the \
                 frame after it"
            );
        });
    });
}

/// Two windows whose roots share a `WidgetId`, each following its own theme,
/// after one frame each.
struct TwoWindows {
    theme_a: Signal<Theme>,
    rt_a: Runtime,
    rt_b: Runtime,
    id_a: openapp_widget::WidgetId,
    id_b: openapp_widget::WidgetId,
    painted_a: Rc<RefCell<Vec<Color>>>,
    painted_b: Rc<RefCell<Vec<Color>>>,
}

fn two_windows() -> TwoWindows {
    let theme_a = Signal::new(Theme::dark());
    let theme_b = Signal::new(Theme::dark());
    let mut rt_a = runtime(1, &theme_a);
    let mut rt_b = runtime(2, &theme_b);
    let (probe_a, painted_a) = InkProbe::new();
    let (probe_b, painted_b) = InkProbe::new();
    let (id_a, _) = rt_a.arena_mut().insert(Box::new(probe_a));
    let (id_b, _) = rt_b.arena_mut().insert(Box::new(probe_b));
    rt_a.set_root(id_a);
    rt_b.set_root(id_b);
    assert_ne!(
        id_a, id_b,
        "precondition: live arenas mint process-unique ids, so the two roots differ"
    );
    frame(&mut rt_a);
    frame(&mut rt_b);
    TwoWindows {
        theme_a,
        rt_a,
        rt_b,
        id_a,
        id_b,
        painted_a,
        painted_b,
    }
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=two windows whose roots share a WidgetId, each with its own theme, fanned out as WidgetApp::draw does (a window applies the queue only when it owes widget dirt): a flip of one window's theme marks only that window's root — the other window owes nothing, stays clean and keeps its look
#[test]
fn a_theme_change_marks_only_its_own_windows_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (dark, light) = inks();
            let mut w = two_windows();
            w.theme_a.set(Theme::light());
            SignalRuntime::flush();
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(1),
                "[w5-131] A's theme change must leave A owing widget dirt"
            );
            assert!(
                !SignalRuntime::owner_has_pending_widget_dirty(2),
                "[w5-131] A's theme change must NOT leave window B owing widget dirt"
            );
            w.rt_a.apply_pending_signal_dirty();
            let bits_a = w
                .rt_a
                .arena()
                .dirty_bits_for(w.id_a)
                .expect("A's root has a sidecar");
            let bits_b = w
                .rt_b
                .arena()
                .dirty_bits_for(w.id_b)
                .expect("B's root has a sidecar");
            assert!(
                bits_a.paint_dirty(),
                "[w5-131] A's theme change must mark A's root"
            );
            assert!(
                !bits_b.paint_dirty() && !bits_b.layout_dirty(),
                "B's root stays clean"
            );
            Runtime::clear_pending_signal_dirty();
            frame(&mut w.rt_a);
            frame(&mut w.rt_b);
            assert_eq!(last(&w.painted_a), Some(light), "A shows its new theme");
            assert_eq!(last(&w.painted_b), Some(dark), "B keeps its theme");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=finding; mechanism=two windows whose roots share a WidgetId; window B DRAWS in the frame window A's theme flips (its own draw applies the whole flat widget-dirty queue): A's root mark must not mark B's colliding root — an id-keyed mark carries its owner, so another window's apply must skip it
#[test]
fn a_theme_change_does_not_mark_a_drawing_sibling_windows_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let w = two_windows();
            w.theme_a.set(Theme::light());
            SignalRuntime::flush();
            // B draws this frame for its own reasons: its draw applies the
            // queue (`Runtime::flush_signals` in WidgetApp's per-window draw).
            w.rt_b.apply_pending_signal_dirty();
            let bits_b = w.rt_b.arena().dirty_bits_for(w.id_b).expect("B's root has a sidecar");
            assert!(
                !bits_b.paint_dirty() && !bits_b.layout_dirty(),
                "[w5-131 → w5-140] window A's theme mark (enqueued under A's owner) marked window B's colliding root \
                 when B applied the queue: the apply skips another owner's id-keyed mark only when that \
                 owner also SUBSCRIBES the id (`widget_owned_by_other`), and a root holds no subscription"
            );
            Runtime::clear_pending_signal_dirty();
        });
    });
}
