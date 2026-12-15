//! Card `w7-15b` — the engine's own follows, its stick-to-end and its
//! leading anchor (rulings D1–D4), each pinned on a bare host that declares
//! one capability and paints nothing but a probe of the offset it painted at.
//!
//! - **D1 — a dispatch-time reveal paints on its own frame.** The reveal
//!   queue drains right after dispatch + flush, before layout: a key follow's
//!   FIRST painted frame shows the new offset. (Reveals queued later — in
//!   geometry preparation or paint — and the focus reveal still land a frame
//!   later; the w7-15b report names them.)
//! - **D2 — `ScrollViewport::stick_to_end()`.** A tail snap keeps x; a user
//!   scroll up disarms; later growth does not snap until a user scroll
//!   re-arms it at the end; the outer viewport never moves on a snap.
//! - **D3 — `ScrollViewport::follow(..)`.** A followed rect set before a
//!   frame is on screen in that frame; a wheel between two moves is kept (the
//!   same rect again reveals nothing); the outward chain lands.
//! - **D4 — `ScrollViewport::anchor_leading(..)`.** Content inserted at the
//!   leading edge moves a scrolled-away offset with its rows (also at the
//!   very end, where a reveal against the old extents would fall short); a
//!   viewport at the start stays; the outer never moves; a tail truncation
//!   with a prepend still anchors.
//! - **The viewport keys' arrows**: unbound on ScrollArea, one row on a
//!   VirtualList (`arrow_step`).
//!
//! The frame probe is pinned BEFORE the tick a leg measures (the probe is
//! cleared; a signal-writing act also owes the window a frame), so what the
//! tick paints is that frame's.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Content, Point as SpacePoint, Rect};
use openapp_geo::{Point, Size};
use openapp_model::RangeModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers, ScrollPhase, UiEvent};
use openapp_signals::Signal;
use openapp_widget::{
    EdgePolicy, EventCtx, MountCtx, MountedNode, PaintCtx, Renderable, ScrollAxes, ScrollViewport,
    Sizable, Widget, WidgetApp, WidgetHandle,
};
use openapp_widgets::{
    button, column, container, scroll_area, spacer_of, virtual_list, ScrollController,
};

use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 300.0,
    height: 200.0,
};
const BODY_H: f32 = 200.0;
const ROW: f32 = 20.0;

#[derive(Clone, Copy, PartialEq)]
enum Capability {
    /// ArrowDown jumps the host's cursor 40 rows and reveals it through
    /// `MountedNode::reveal_content` (a dispatch-time follow).
    KeyFollow,
    StickToEnd,
    Follow,
    AnchorLeading,
}

/// A host painting its own content (rows that are not nodes) in a 200 px
/// viewport it declares with ONE engine capability. Its paint records the
/// offset it painted at.
struct Host {
    scroll: ScrollController,
    capability: Capability,
    axes: ScrollAxes,
    extent: Signal<Size>,
    cursor: Signal<Option<usize>>,
    inserted: Signal<f64>,
    key_row: Cell<usize>,
    node: Cell<Option<MountedNode>>,
    painted: Rc<Cell<Option<f32>>>,
}

impl Renderable for Host {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {
        // Read TRACKED, as a host painting its own content does: an offset
        // write repaints it.
        self.painted.set(Some(self.scroll.offset_signal().get().y));
    }
}

impl Widget for Host {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: BODY_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W715bHost"
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        match event {
            UiEvent::KeyDown {
                key: Key::ArrowDown,
                ..
            } if self.capability == Capability::KeyFollow => {
                let row = self.key_row.get() + 40;
                self.key_row.set(row);
                if let Some(node) = self.node.get() {
                    node.reveal_content(Rect::<Content>::new(0.0, row as f32 * ROW, 100.0, ROW));
                }
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        let mut viewport = ScrollViewport::new(&self.scroll, self.axes, EdgePolicy::Chain)
            .extent(|host: &Host, _, _| host.extent.get())
            .keyboard();
        viewport = match self.capability {
            Capability::KeyFollow => viewport,
            Capability::StickToEnd => viewport.stick_to_end(),
            Capability::Follow => viewport.follow(|host: &Host, _, _| {
                host.cursor
                    .get()
                    .map(|row| Rect::<Content>::new(0.0, row as f32 * ROW, 100.0, ROW))
            }),
            Capability::AnchorLeading => viewport.anchor_leading(|host: &Host| host.inserted.get()),
        };
        mount.scroll_viewport(viewport);
        self.node.set(Some(mount.mounted_node()));
    }
}

/// The handles a leg drives: the host's controller, its extent, its followed
/// cursor, its cumulative leading insert and its paint probe.
struct Handles {
    scroll: ScrollController,
    extent: Signal<Size>,
    cursor: Signal<Option<usize>>,
    inserted: Signal<f64>,
    painted: Rc<Cell<Option<f32>>>,
}

fn host(capability: Capability, axes: ScrollAxes, extent: Size) -> (Host, Handles) {
    let handles = Handles {
        scroll: ScrollController::new(),
        extent: Signal::new(extent),
        cursor: Signal::new(None),
        inserted: Signal::new(0.0),
        painted: Rc::new(Cell::new(None)),
    };
    let widget = Host {
        scroll: handles.scroll.clone(),
        capability,
        axes,
        extent: handles.extent.clone(),
        cursor: handles.cursor.clone(),
        inserted: handles.inserted.clone(),
        key_row: Cell::new(0),
        node: Cell::new(None),
        painted: Rc::clone(&handles.painted),
    };
    (widget, handles)
}

type Harness = HeadlessHarness<WidgetApp>;

/// The host alone in the window (its 200 px body at the top-left).
fn alone(capability: Capability, axes: ScrollAxes, extent: Size) -> (Harness, Handles) {
    let (widget, handles) = host(capability, axes, extent);
    let mut h = common::mount(WINDOW, move || widget);
    focus_host(&mut h);
    (h, handles)
}

/// The host in a 200 px box BELOW the fold of an outer ScrollArea (600 px
/// above it, 1000 below); returns the outer controller too.
fn below_the_fold(capability: Capability, extent: Size) -> (Harness, Handles, ScrollController) {
    let (widget, handles) = host(capability, ScrollAxes::Vertical, extent);
    let outer = ScrollController::new();
    let oc = outer.clone();
    let mut h = common::mount(WINDOW, move || {
        scroll_area(
            column()
                .child(spacer_of(600.0))
                .child(container().height(BODY_H).body(widget))
                .child(spacer_of(1000.0)),
        )
        .with_controller(oc)
    });
    h.tick_until_idle();
    (h, handles, outer)
}

fn focus_host(h: &mut Harness) {
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name("W715bHost"));
    assert_eq!(ids.len(), 1, "one host in the fixture");
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(ids[0]));
    h.tick_until_idle();
}

/// Pin the frame probe BEFORE the measured tick: the probe is cleared (and,
/// when the act wrote a signal, the window owes a frame), so what the tick
/// paints is this frame's. A reveal-only act owes no frame by itself: the
/// loop's `about_to_wait` drains it; the headless tick paints FIRST, which is
/// the order D1's in-frame drain guarantees.
fn pin_probe(h: &Harness, handles: &Handles, what: &str, owes_frame: bool) {
    use openapp_platform::App as _;
    if owes_frame {
        assert!(
            h.app().window_needs_redraw(h.window_id()),
            "{what}: the window owes a frame before the measured tick"
        );
    }
    handles.painted.set(None);
}

fn painted(handles: &Handles, what: &str) -> f32 {
    handles
        .painted
        .get()
        .unwrap_or_else(|| panic!("{what}: the measured tick painted the host"))
}

/// A latched wheel gesture of `dy` over the window point `pos`.
fn wheel(h: &mut Harness, pos: Point, dy: f32) {
    for (phase, delta) in [(ScrollPhase::Started, dy), (ScrollPhase::Ended, 0.0)] {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            pos,
            delta_x: 0.0,
            delta_y: delta,
            modifiers: Modifiers::NONE,
            phase,
        });
        h.tick();
    }
    h.tick_until_idle();
}

fn y(scroll: &ScrollController) -> f32 {
    scroll.offset_signal().get().y
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.5
}

// ── D1 ─────────────────────────────────────────────────────────────────────

#[test]
fn d1_a_key_follows_first_painted_frame_shows_the_new_offset() {
    on_main(|| {
        let (mut h, handles) = alone(
            Capability::KeyFollow,
            ScrollAxes::Vertical,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        assert!(
            close(y(&handles.scroll), 0.0),
            "precondition: the host opens at the top"
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        pin_probe(&h, &handles, "D1", false);
        h.tick();
        // Row 40 (800..820) bottom-aligned in the 200 px body.
        let expected = 40.0 * ROW + ROW - BODY_H;
        assert!(
            close(y(&handles.scroll), expected),
            "D1: the key follow scrolled the host to {expected}; got {}",
            y(&handles.scroll)
        );
        let p = painted(&handles, "D1");
        assert!(
            close(p, expected),
            "D1: the frame the key's tick painted must show the NEW offset {expected} — the reveal a dispatch queued \
             drains before layout; painted at {p} (a reveal drained after paint shows the old offset for a frame)"
        );
    });
}

// ── D2 ─────────────────────────────────────────────────────────────────────

#[test]
fn d2_stick_to_end_keeps_x_disarms_on_a_user_scroll_up_and_rearms_at_the_end() {
    on_main(|| {
        let (mut h, handles) = alone(
            Capability::StickToEnd,
            ScrollAxes::Both,
            Size {
                width: 1000.0,
                height: 1000.0,
            },
        );
        let s = &handles.scroll;
        assert!(
            close(y(s), 800.0),
            "a stuck viewport opens at its end (800); got {}",
            y(s)
        );
        // A programmatic x (not a user scroll) leaves it stuck.
        s.scroll_to(SpacePoint::new(30.0, 800.0));
        h.tick_until_idle();
        handles.extent.set(Size {
            width: 1000.0,
            height: 1200.0,
        });
        h.tick_until_idle();
        assert!(
            close(y(s), 1000.0),
            "D2: growth while stuck snaps y to the new end (1000); got {}",
            y(s)
        );
        assert!(
            close(s.offset_signal().get().x, 30.0),
            "D2: a tail snap keeps x (30); got {}",
            s.offset_signal().get().x
        );

        // A user scroll up disarms: growth leaves the reader where they are.
        wheel(&mut h, Point::new(50.0, 100.0), -300.0);
        let read_at = y(s);
        assert!(
            read_at < 1000.0 - 24.0,
            "precondition: the wheel took the reader above the slop (y {read_at})"
        );
        handles.extent.set(Size {
            width: 1000.0,
            height: 1400.0,
        });
        h.tick_until_idle();
        assert!(
            close(y(s), read_at),
            "D2: after a user scroll up, growth does not snap (y {read_at}); got {}",
            y(s)
        );
        handles.extent.set(Size {
            width: 1000.0,
            height: 1600.0,
        });
        h.tick_until_idle();
        assert!(
            close(y(s), read_at),
            "D2: nor does later growth, until re-armed (y {read_at}); got {}",
            y(s)
        );

        // A user scroll back to the end (End) re-arms it.
        h.press_key(Key::End);
        h.tick_until_idle();
        assert!(
            close(y(s), 1400.0),
            "precondition: End took the reader to the end (1400); got {}",
            y(s)
        );
        handles.extent.set(Size {
            width: 1000.0,
            height: 1800.0,
        });
        h.tick_until_idle();
        assert!(
            close(y(s), 1600.0),
            "D2: re-armed at the end, growth snaps again (1600); got {}",
            y(s)
        );
    });
}

#[test]
fn d2_a_tail_snap_never_moves_the_outer_viewport() {
    on_main(|| {
        let (mut h, handles, outer) = below_the_fold(
            Capability::StickToEnd,
            Size {
                width: 100.0,
                height: 1000.0,
            },
        );
        assert!(
            close(y(&outer), 0.0),
            "precondition: the outer rests at its top"
        );
        handles.extent.set(Size {
            width: 100.0,
            height: 1500.0,
        });
        h.tick_until_idle();
        assert!(
            close(y(&handles.scroll), 1300.0),
            "the host snapped to its new end (1300); got {}",
            y(&handles.scroll)
        );
        assert!(
            close(y(&outer), 0.0),
            "D2: a tail snap is not a reveal — the outer stays at 0; got {}",
            y(&outer)
        );
    });
}

// ── D3 ─────────────────────────────────────────────────────────────────────

#[test]
fn d3_a_followed_rect_is_on_screen_in_the_frame_it_was_set_before() {
    on_main(|| {
        let (mut h, handles) = alone(
            Capability::Follow,
            ScrollAxes::Vertical,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        handles.cursor.set(Some(80));
        pin_probe(&h, &handles, "D3", true);
        h.tick();
        let expected = 80.0 * ROW + ROW - BODY_H;
        let p = painted(&handles, "D3");
        assert!(
            close(p, expected),
            "D3: the first frame after the followed rect changed shows it (offset {expected}) — the engine reveals at \
             its commit, before paint; painted at {p}"
        );
    });
}

#[test]
fn d3_a_wheel_between_two_moves_is_kept_and_the_same_rect_does_not_re_reveal() {
    on_main(|| {
        let (mut h, handles) = alone(
            Capability::Follow,
            ScrollAxes::Vertical,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        handles.cursor.set(Some(80));
        h.tick_until_idle();
        let followed = y(&handles.scroll);
        wheel(&mut h, Point::new(50.0, 100.0), -300.0);
        let wheeled = y(&handles.scroll);
        assert!(
            wheeled < followed - 100.0,
            "precondition: the wheel moved the host up (from {followed} to {wheeled})"
        );
        // A commit that re-evaluates the follow with the SAME rect.
        handles.extent.set(Size {
            width: 100.0,
            height: 2001.0,
        });
        h.tick_until_idle();
        assert!(
            close(y(&handles.scroll), wheeled),
            "D3: the same followed rect again reveals nothing — the wheel's offset {wheeled} is kept; got {}",
            y(&handles.scroll)
        );
        // The next move follows again.
        handles.cursor.set(Some(81));
        h.tick_until_idle();
        let expected = 81.0 * ROW + ROW - BODY_H;
        assert!(
            close(y(&handles.scroll), expected),
            "D3: a moved rect is followed ({expected}); got {}",
            y(&handles.scroll)
        );
    });
}

#[test]
fn d3_the_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        let (mut h, handles, outer) = below_the_fold(
            Capability::Follow,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        handles.cursor.set(Some(80));
        h.tick_until_idle();
        assert!(
            close(y(&handles.scroll), 80.0 * ROW + ROW - BODY_H),
            "the host followed its rect; got {}",
            y(&handles.scroll)
        );
        assert!(
            close(y(&outer), 600.0),
            "D3: the outward chain brings the host's box (600..800) into the outer's 200 px window (outer 600); got {}",
            y(&outer)
        );
    });
}

// ── D4 ─────────────────────────────────────────────────────────────────────

/// Insert `rows` rows at the leading edge: the cumulative height grows, and
/// the extent with it unless `truncated` (a cap dropped as many at the tail).
fn prepend(h: &mut Harness, handles: &Handles, rows: usize, truncated: bool) {
    let height = rows as f32 * ROW;
    handles.inserted.update(|total| *total += f64::from(height));
    if !truncated {
        handles.extent.update(|extent| extent.height += height);
    }
    h.tick_until_idle();
}

#[test]
fn d4_a_prepend_keeps_a_scrolled_away_reader_on_the_same_rows_even_at_the_very_end() {
    on_main(|| {
        let (mut h, handles) = alone(
            Capability::AnchorLeading,
            ScrollAxes::Vertical,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        let s = &handles.scroll;
        s.scroll_to(SpacePoint::new(0.0, 500.0));
        h.tick_until_idle();
        prepend(&mut h, &handles, 5, false);
        assert!(
            close(y(s), 600.0),
            "D4: 5 rows (100 px) above a reader at 500 move them to 600; got {}",
            y(s)
        );

        // At the very end: the new end is only reachable against the NEW extent.
        s.scroll_to(SpacePoint::new(0.0, 1900.0));
        h.tick_until_idle();
        assert!(
            close(y(s), 1900.0),
            "precondition: the reader is at the end (1900)"
        );
        prepend(&mut h, &handles, 5, false);
        assert!(
            close(y(s), 2000.0),
            "D4: at the very end the anchor moves the reader to the NEW end (2000), clamped against the extents just \
             committed; got {}",
            y(s)
        );

        // A cap that drops as many rows at the tail: the extent stays, the rows still shifted.
        s.scroll_to(SpacePoint::new(0.0, 500.0));
        h.tick_until_idle();
        prepend(&mut h, &handles, 5, true);
        assert!(
            close(y(s), 600.0),
            "D4: a prepend with a tail truncation still anchors (600); got {}",
            y(s)
        );
    });
}

#[test]
fn d4_a_reader_at_the_start_stays_on_the_newest_rows() {
    on_main(|| {
        let (mut h, handles) = alone(
            Capability::AnchorLeading,
            ScrollAxes::Vertical,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        prepend(&mut h, &handles, 5, false);
        assert!(
            close(y(&handles.scroll), 0.0),
            "D4: at the start the viewport stays at 0 (the newest show); got {}",
            y(&handles.scroll)
        );
    });
}

#[test]
fn d4_an_anchor_never_moves_the_outer_viewport() {
    on_main(|| {
        let (mut h, handles, outer) = below_the_fold(
            Capability::AnchorLeading,
            Size {
                width: 100.0,
                height: 2000.0,
            },
        );
        handles.scroll.scroll_to(SpacePoint::new(0.0, 500.0));
        h.tick_until_idle();
        prepend(&mut h, &handles, 5, false);
        assert!(
            close(y(&handles.scroll), 600.0),
            "the host anchored (600); got {}",
            y(&handles.scroll)
        );
        assert!(
            close(y(&outer), 0.0),
            "D4: an anchor is not a reveal — the outer stays at 0; got {}",
            y(&outer)
        );
    });
}

// ── The arrows ─────────────────────────────────────────────────────────────

struct Row;
impl Renderable for Row {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Row {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn the_arrows_are_unbound_on_a_scroll_area_and_one_row_on_a_virtual_list() {
    on_main(|| {
        let area = ScrollController::new();
        let ac = area.clone();
        let mut h = common::mount(WINDOW, move || {
            scroll_area(column().child(button("Top")).child(spacer_of(2000.0))).with_controller(ac)
        });
        let window = h.window_id();
        let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
        let ids = runtime.find(openapp_platform::query::Query::type_name("Button"));
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(ids[0]));
        h.tick_until_idle();
        h.press_key(Key::ArrowDown);
        h.tick_until_idle();
        assert!(
            close(y(&area), 0.0),
            "ScrollArea: ArrowDown is not a viewport key (no arrow_step); got {}",
            y(&area)
        );

        let list = ScrollController::new();
        let lc = list.clone();
        let mut h = common::mount(WINDOW, move || {
            virtual_list(RangeModel::new(0..100), |_: &usize, _| Row)
                .row_height(24.0)
                .scroll(lc)
        });
        let window = h.window_id();
        let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
        let ids = runtime.find(openapp_platform::query::Query::type_name("VirtualList"));
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(ids[0]));
        h.tick_until_idle();
        h.press_key(Key::ArrowDown);
        h.tick_until_idle();
        assert!(
            close(y(&list), 24.0),
            "VirtualList: ArrowDown scrolls one row (arrow_step 24); got {}",
            y(&list)
        );
    });
}
