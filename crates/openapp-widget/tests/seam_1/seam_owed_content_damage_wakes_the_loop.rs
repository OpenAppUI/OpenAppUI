//! **An attributed owed repaint with no signal and no deadline wakes the loop
//! (the content-damage door's wake path).**
//!
//! `RepaintHandle::damage_rect` is the partial-repaint door for work that runs
//! OUTSIDE event dispatch (a timer fire, an async completion): it writes no
//! paint-subscribed signal, and the drain in `WidgetApp::about_to_wait`
//! resolves it into the owning window's paint-need. The deadline arm of the
//! wake decision already answered `Soon` for such an owed repaint; the
//! no-deadline arm answered `Soon` only for a pending SIGNAL, so a request
//! with neither parked the loop `Idle` and the requested region stayed stale
//! on screen until an unrelated repaint (headless never showed it: it paints
//! every tick). Pinned through the LIVE redraw gate (`advance_live`).
//!
//! No spin: an owed repaint that cannot be served — its window occluded,
//! minimised, or closed between the request and the wake — never answers
//! `Soon` forever.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, NextWake, WindowConfig, WindowId};
use openapp_widget::timer::IntervalHandle;
use openapp_widget::{PaintCtx, Renderable, RepaintHandle, Widget, WidgetApp};

use openapp_test_worker::on_main;

const SIDE: f32 = 40.0;
const PERIOD: Duration = Duration::from_millis(200);
const OFF: Color = Color::rgba(200, 30, 30, 255);
const ON: Color = Color::rgba(30, 200, 30, 255);

/// A 40 × 40 swatch that paints its ink from a PLAIN cell (read untracked —
/// no signal behind it). With `timer`, it arms a one-shot interval at mount
/// whose fire flips the cell and requests the swatch's damage through the
/// content-damage door, then disables itself (no deadline left armed).
struct Swatch {
    lit: Rc<Cell<bool>>,
    timer: bool,
    handle: Rc<RefCell<Option<IntervalHandle>>>,
    /// The swatch's `RepaintHandle`, kept at mount (the damage door's handle).
    node: Rc<RefCell<Option<RepaintHandle>>>,
}

impl Renderable for Swatch {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let ink = if self.lit.get() { ON } else { OFF };
        ctx.painter.fill_rect(bounds, &Paint::Solid(ink));
    }
}

impl Widget for Swatch {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SIDE,
            height: SIDE,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Swatch"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let node = mount.repaint_handle();
        *self.node.borrow_mut() = Some(node.clone());
        if !self.timer {
            return;
        }
        let lit = Rc::clone(&self.lit);
        let slot = Rc::clone(&self.handle);
        let weak = Rc::downgrade(&self.handle);
        *slot.borrow_mut() = Some(openapp_widget::timer::interval(PERIOD, move || {
            lit.set(true);
            node.paint();
            if let Some(slot) = weak.upgrade() {
                if let Some(handle) = slot.borrow().as_ref() {
                    handle.set_period(None);
                }
            }
        }));
    }
}

/// Where a swatch's mount leaves its `RepaintHandle`.
type NodeSink = Rc<RefCell<Option<RepaintHandle>>>;

fn swatch(timer: bool) -> (Swatch, Rc<Cell<bool>>, NodeSink) {
    let lit = Rc::new(Cell::new(false));
    let node = Rc::new(RefCell::new(None));
    (
        Swatch {
            lit: Rc::clone(&lit),
            timer,
            handle: Rc::new(RefCell::new(None)),
            node: Rc::clone(&node),
        },
        lit,
        node,
    )
}

type Built = (Rc<Cell<bool>>, NodeSink);

fn mount(timer: bool) -> (HeadlessHarness<WidgetApp>, Rc<Cell<bool>>, RepaintHandle) {
    let slot: Rc<RefCell<Option<Built>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    let app = WidgetApp::new(move || {
        let (w, lit, node) = swatch(timer);
        *sink.borrow_mut() = Some((lit, node));
        WidgetApp::root(w)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 200.0,
            height: 200.0,
        };
        openapp_widget::test_support::MountSpec::new(__w606_mount_size)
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
    for _ in 0..8 {
        if !h.advance_live(Duration::from_millis(1)).painted {
            break;
        }
    }
    let (lit, node) = slot.borrow_mut().take().expect("the swatch was built");
    let node = node.borrow().clone().expect("the swatch mounted");
    (h, lit, node)
}

fn ink_at_centre(h: &mut HeadlessHarness<WidgetApp>) -> [u8; 3] {
    let (w, _) = h.physical_size();
    let s = w / 200;
    let fb = h.framebuffer_rgba();
    let o = (((20 * s) * w + 20 * s) * 4) as usize;
    [fb[o], fb[o + 1], fb[o + 2]]
}

// SEAM-TEST-TAXONOMY: cell=WAKE × L6; kind=mechanism-witness; mechanism=a timer fire that requests content damage with NO signal pending and NO deadline armed is painted through the live redraw gate, and the next answer is Idle
#[test]
fn a_timer_requested_content_damage_is_painted_then_idles() {
    on_main(|| {
        let (mut h, lit, _node) = mount(true);
        assert!(
            !lit.get(),
            "precondition: the swatch is unlit before its timer fires"
        );
        let before = ink_at_centre(&mut h);
        let fire = h.advance_live(PERIOD + Duration::from_millis(50));
        assert!(lit.get(), "precondition: the timer fired");
        assert!(
            fire.painted,
            "the owed repaint (content damage, no signal, no deadline) must be painted through the live gate; \
             wake {:?}",
            fire.wake
        );
        let after = ink_at_centre(&mut h);
        assert_ne!(
            before, after,
            "the painted frame shows the swatch's new ink"
        );
        let settled = h.advance_live(Duration::from_secs(1));
        assert!(
            !settled.painted && matches!(settled.wake, NextWake::Idle),
            "once served, the loop idles: painted {} wake {:?}",
            settled.painted,
            settled.wake
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=WAKE × L6; kind=mechanism-witness; mechanism=NO SPIN — an owed content repaint whose window is OCCLUDED or MINIMISED cannot be served and never answers Soon
#[test]
fn an_owed_repaint_of_a_hidden_window_does_not_spin() {
    on_main(|| {
        for how in ["occluded", "minimised"] {
            let (mut h, _lit, node) = mount(false);
            match how {
                "occluded" => {
                    h.env().set_occluded(true);
                }
                _ => {
                    App::on_window_minimized(h.app_mut(), WindowId::MAIN, true);
                    let _ = h.tick();
                }
            }
            node.content(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0, 0.0, SIDE, SIDE,
            ));
            for step in 0..4 {
                let f = h.advance_live(Duration::from_millis(16));
                assert!(
                    !f.painted && !matches!(f.wake, NextWake::Soon),
                    "{how}: an owed repaint of a hidden window must not wake the loop (step {step}: painted {} \
                     wake {:?})",
                    f.painted,
                    f.wake
                );
            }
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=WAKE × L6; kind=mechanism-witness; mechanism=NO SPIN — a window CLOSED between the content-damage request and the wake owes nothing: the loop answers Idle, not Soon
#[test]
fn an_owed_repaint_of_a_closed_window_does_not_spin() {
    on_main(|| {
        let (mut h, _lit, _node) = mount(false);
        let second = h.app_mut().create_window(WindowConfig::default());
        let node = {
            let rt = h.app_mut().runtime_mut(second).expect("second runtime");
            let (w, _, node) = swatch(false);
            let (id, _) = rt.insert_dyn_scoped(Box::new(w) as Box<dyn Widget>);
            rt.set_root(id);
            rt.layout(Size {
                width: 100.0,
                height: 100.0,
            });
            node.borrow()
                .clone()
                .expect("the second window's swatch mounted")
        };
        node.content(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0, 0.0, SIDE, SIDE,
        ));
        let _ = App::on_window_close(h.app_mut(), second);
        // The setup's own writes (the second window's mount + layout) may owe
        // the primary a frame or two; the closed window's owed repaint must
        // not keep the loop awake: it settles to Idle and stays there.
        let mut settled = None;
        for step in 0..8 {
            if matches!(App::about_to_wait(h.app_mut()), NextWake::Idle) {
                settled = Some(step);
                break;
            }
            let _ = h.tick();
        }
        assert!(
            settled.is_some(),
            "a closed window's owed repaint keeps the loop answering Soon (spin)"
        );
        for step in 0..4 {
            let wake = App::about_to_wait(h.app_mut());
            assert!(
                matches!(wake, NextWake::Idle),
                "a closed window's owed repaint must not wake the loop again (step {step}: {wake:?})"
            );
        }
    });
}
