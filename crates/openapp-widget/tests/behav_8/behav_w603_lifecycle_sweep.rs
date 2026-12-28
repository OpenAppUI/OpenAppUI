//! **w6-03 — the lifecycle sweep: every consumer gives the answer the
//! transition table gives, for every lifecycle shape.**
//!
//! One PROBE widget (it counts its own `prepare_geometry` and `paint` calls,
//! its `handle` calls, is focusable and publishes an AX node) is placed in each
//! lifecycle shape, and each consumer is asked whether the probe takes part:
//!
//! | consumer | read through |
//! |---|---|
//! | prepare | the probe's `prepare_geometry` ran in the frame |
//! | paint | the probe's `paint` ran in the frame |
//! | hit | `Runtime::hit_chain` at the probe's point |
//! | dispatch | a `MouseDown` at that point reached the probe's `handle` |
//! | ax | `Runtime::ax_hits` has a node for the probe |
//! | focus | `Runtime::tab_order` lists the probe |
//! | find | the document's find participants list the probe |
//!
//! The transition table (w6-03): a `Live` node takes part everywhere; a node
//! inside a `Hidden` subtree, an INACTIVE detached presenter or a `Dropping`
//! subtree takes part nowhere; an ACTIVE presenter is a root — everywhere
//! except the document's find. A node dropped this frame is observed before the
//! drain, so the frame-bound consumers (prepare, paint) do not apply to it.
//!
//! Stage split: the hit + dispatch legs of every shape and the Dropping row's
//! drop-set readers (hit, dispatch, AX) are **w6-03a**'s; the other legs close
//! in **w6-03b** and say so. The two
//! `quote_*` legs measure shapes the card's ruling keeps out of `NodeState` for
//! now (a `Mapping.visible == false` node, a zero-area node): every consumer
//! must at least AGREE — w6-03b rules on them.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{AxTarget, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    AccessibilityNode, AxRole, EventCtx, OwnSize, PaintCtx, Renderable, SolvedChild,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetApp,
    WidgetArena,
};

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};
const AT: Point = Point::new(200.0, 150.0);

// ── the probe ────────────────────────────────────────────────────────────

#[derive(Clone)]
struct Counts {
    /// Read by the probe's `prepare_geometry`: a write invalidates its prepared
    /// geometry, so the next frame's walk re-prepares it IF it visits it.
    epoch: Signal<u32>,
    prepares: Rc<Cell<u32>>,
    paints: Rc<Cell<u32>>,
    handled: Rc<Cell<u32>>,
    id: Rc<Cell<Option<WidgetId>>>,
    /// Queue the probe's own drop from its next paint (`PaintCtx::queue_drop`).
    drop_from_paint: Rc<Cell<bool>>,
}

impl Default for Counts {
    fn default() -> Self {
        Self {
            epoch: Signal::new(0),
            prepares: Rc::default(),
            paints: Rc::default(),
            handled: Rc::default(),
            id: Rc::default(),
            drop_from_paint: Rc::default(),
        }
    }
}

struct Probe {
    counts: Counts,
    size: Option<Size>,
    invisible: bool,
    follows_tooltip: Option<
        openapp_widget::MountBound<Option<(openapp_widget::TooltipTarget, std::time::Instant)>>,
    >,
}

impl Probe {
    fn new(counts: &Counts) -> Self {
        Self {
            counts: counts.clone(),
            size: None,
            invisible: false,
            follows_tooltip: None,
        }
    }
}

impl Renderable for Probe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.counts.paints.set(self.counts.paints.get() + 1);
        if self.counts.drop_from_paint.replace(false) {
            if let Some(id) = self.counts.id.get() {
                ctx.queue_drop(id);
            }
        }
    }
}

impl Widget for Probe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "LifecycleProbe"
    }
    // A declared size when it has one, otherwise it fills its box.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.size.map(openapp_widget::IntrinsicSize::new)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.size
            .is_none()
            .then_some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.counts.id.set(Some(mount.widget_id()));
        if let Some(target) = &self.follows_tooltip {
            mount.bind_tooltip_target(target);
        }
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        _ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.counts.epoch.get();
        self.counts.prepares.set(self.counts.prepares.get() + 1);
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        if self.invisible {
            openapp_widget::Mapping::new().visible(false)
        } else {
            openapp_widget::Mapping::new()
        }
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.counts.handled.set(self.counts.handled.get() + 1);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("lifecycle probe".to_string())))
    }
}

// ── a host that places one of its children HIDDEN (the w3-16 shape) ─────

struct Host {
    active: Signal<usize>,
    pending: Vec<Box<dyn Widget>>,
    ids: RefCell<Vec<WidgetId>>,
}

impl Renderable for Host {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Host {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "LifecycleHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        let _ = self.active.get();
        out.extend(self.ids.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own: Size,
        solved: &[SolvedChild],
    ) -> Option<StructuralPlacement> {
        let ids = self.ids.borrow();
        let active = *ids.get(self.active.get())?;
        Some(StructuralPlacement::new(
            ids.iter()
                .copied()
                .map(|id| {
                    let size = solved.iter().find(|s| s.id == id).map_or(own, |s| s.size);
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local> {
                            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                0.0, 0.0,
                            ),
                            size,
                        },
                    )
                    .with_hidden(id != active)
                })
                .collect(),
        ))
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in self.pending.drain(..) {
            let (id, _) = arena.insert_dyn(child);
            self.ids.borrow_mut().push(id);
        }
    }
}

/// A plain filler under the presenters (it takes no part in any answer).
struct Filler;
impl Renderable for Filler {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Filler {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ── the shapes ───────────────────────────────────────────────────────────

/// The probe as child `index` of a two-child host whose ACTIVE child is
/// `active` (`index == active` → Live, else Hidden).
fn hosted(probe: Probe, index: usize, active: usize) -> HeadlessHarness<WidgetApp> {
    let probe = RefCell::new(Some(probe));
    let app = WidgetApp::new(move || {
        let probe: Box<dyn Widget> = Box::new(probe.borrow_mut().take().expect("built once"));
        let other: Box<dyn Widget> = Box::new(Filler);
        let pending = if index == 0 {
            vec![probe, other]
        } else {
            vec![other, probe]
        };
        WidgetApp::root(Host {
            active: Signal::new(active),
            pending,
            ids: RefCell::new(Vec::new()),
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

/// The probe as a detached presenter over a filler root.
fn presented(probe: Probe) -> HeadlessHarness<WidgetApp> {
    let probe = RefCell::new(Some(probe));
    let app = WidgetApp::new(|| WidgetApp::root(Filler)).with_detached(
        WindowId::MAIN,
        openapp_widget::OverlayOrigin::Window,
        move || probe.borrow_mut().take().expect("built once"),
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

// ── the consumers ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Answers {
    prepare: Option<bool>,
    paint: Option<bool>,
    hit: bool,
    dispatch: bool,
    ax: bool,
    focus: bool,
    find: bool,
}

impl Answers {
    fn cells(&self) -> Vec<(&'static str, Option<bool>)> {
        vec![
            ("prepare", self.prepare),
            ("paint", self.paint),
            ("hit", Some(self.hit)),
            ("dispatch", Some(self.dispatch)),
            ("ax", Some(self.ax)),
            ("focus", Some(self.focus)),
            ("find", Some(self.find)),
        ]
    }
}

/// The queries that read no frame: hit chain, AX, tab order, find.
fn queries(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> (bool, bool, bool, bool) {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let hit = rt.hit_chain(AT).iter().any(|e| e.widget == id);
    let ax = rt
        .ax_hits()
        .iter()
        .any(|a| a.target == AxTarget::Widget(id));
    let focus = rt.tab_order().contains(&id);
    let find = rt
        .arena()
        .find_participants_in_document_order()
        .iter()
        .any(|(p, _)| *p == id);
    (hit, ax, focus, find)
}

/// Run ONE frame (prepare + paint observed), then ask every other consumer.
fn observe_frame(h: &mut HeadlessHarness<WidgetApp>, c: &Counts) -> Answers {
    let id = c.id.get().expect("the probe mounted");
    c.prepares.set(0);
    c.paints.set(0);
    c.epoch.set(c.epoch.peek() + 1);
    // A full repaint, so "not painted" is the consumer's answer, not damage.
    h.app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .mark_root_paint_dirty_window_scoped();
    let _ = h.tick();
    let (prepare, paint) = (c.prepares.get() > 0, c.paints.get() > 0);
    let (hit, ax, focus, find) = queries(h, id);
    let before = c.handled.get();
    let _ = h.dispatch_event(&{
        openapp_platform::input_recipe::MouseDown {
            pos: AT,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    let dispatch = c.handled.get() > before;
    Answers {
        prepare: Some(prepare),
        paint: Some(paint),
        hit,
        dispatch,
        ax,
        focus,
        find,
    }
}

/// Ask every consumer about a probe whose drop is pending (no drain between).
fn observe_dropping(h: &mut HeadlessHarness<WidgetApp>, c: &Counts) -> Answers {
    let id = c.id.get().expect("the probe mounted");
    let (hit, ax, focus, find) = queries(h, id);
    let before = c.handled.get();
    let _ = h.dispatch_event(&{
        openapp_platform::input_recipe::MouseDown {
            pos: AT,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    let dispatch = c.handled.get() > before;
    Answers {
        prepare: None,
        paint: None,
        hit,
        dispatch,
        ax,
        focus,
        find,
    }
}

fn expect(shape: &str, got: Answers, want: bool, legs: &[&str], closer: &str) {
    let wrong: Vec<String> = got
        .cells()
        .into_iter()
        .filter(|(leg, v)| legs.contains(leg) && v.is_some_and(|v| v != want))
        .map(|(leg, v)| format!("{leg} = {}", v.unwrap()))
        .collect();
    assert!(wrong.is_empty(),
        "[w6-03] {shape}: the transition table says every one of {legs:?} answers {want}; these do not: {wrong:?} \
         (all answers: {got:?}; closer {closer})");
}

const HIT: &[&str] = &["hit", "dispatch"];
const OTHERS: &[&str] = &["prepare", "paint", "ax", "focus", "find"];
const ALL: &[&str] = &["prepare", "paint", "hit", "dispatch", "ax", "focus", "find"];
/// The Dropping row's consumers that read the drop set today (step (2) moves
/// them onto `in_dropping_subtree`); focus and find read no drop set — 03b.
const DROP_03A: &[&str] = &["hit", "dispatch", "ax"];

// ── controls: the shapes that take part ──────────────────────────────────

#[test]
fn control_a_live_node_takes_part_everywhere() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 0, 0);
        let got = observe_frame(&mut h, &c);
        expect("a Live node", got, true, ALL, "control");
    });
}

#[test]
fn control_an_active_presenter_is_a_root_everywhere_but_the_document_find() {
    on_main(|| {
        let c = Counts::default();
        let mut h = presented(Probe::new(&c));
        let got = observe_frame(&mut h, &c);
        expect(
            "an ACTIVE detached presenter",
            got,
            true,
            &["prepare", "paint", "hit", "dispatch", "ax", "focus"],
            "control",
        );
        expect(
            "an ACTIVE detached presenter (not document content)",
            got,
            false,
            &["find"],
            "control",
        );
    });
}

// ── Hidden ───────────────────────────────────────────────────────────────

#[test]
fn hidden_subtree_hit_and_dispatch() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 1, 0);
        let got = observe_frame(&mut h, &c);
        expect("a node placed HIDDEN", got, false, HIT, "w6-03a");
    });
}

#[test]
fn hidden_subtree_every_other_consumer() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 1, 0);
        let got = observe_frame(&mut h, &c);
        expect("a node placed HIDDEN", got, false, OTHERS, "w6-03b");
    });
}

// ── the inactive detached presenter (wave 4's tenth notion) ─────────────

fn inactive_presenter(c: &Counts) -> HeadlessHarness<WidgetApp> {
    let mut probe = Probe::new(c);
    probe.follows_tooltip = Some(openapp_widget::MountBound::new());
    presented(probe)
}

#[test]
fn inactive_presenter_hit_and_dispatch() {
    on_main(|| {
        let c = Counts::default();
        let mut h = inactive_presenter(&c);
        let got = observe_frame(&mut h, &c);
        expect(
            "an INACTIVE detached presenter (no tooltip target)",
            got,
            false,
            HIT,
            "w6-03a",
        );
    });
}

#[test]
fn inactive_presenter_every_other_consumer() {
    on_main(|| {
        let c = Counts::default();
        let mut h = inactive_presenter(&c);
        let got = observe_frame(&mut h, &c);
        expect(
            "an INACTIVE detached presenter (no tooltip target)",
            got,
            false,
            OTHERS,
            "w6-03b",
        );
    });
}

// ── Dropping (the whole row is w6-03a's) ─────────────────────────────────

#[test]
fn dropping_by_remove_widget_hit_dispatch_and_ax() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 0, 0);
        let id = c.id.get().expect("the probe mounted");
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .remove_widget(id);
        let got = observe_dropping(&mut h, &c);
        expect(
            "a node whose drop is pending (Runtime::remove_widget, before the drain)",
            got,
            false,
            DROP_03A,
            "w6-03a",
        );
    });
}

#[test]
fn dropping_by_remove_widget_focus_and_find() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 0, 0);
        let id = c.id.get().expect("the probe mounted");
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .remove_widget(id);
        let got = observe_dropping(&mut h, &c);
        expect(
            "a node whose drop is pending (Runtime::remove_widget, before the drain)",
            got,
            false,
            &["focus", "find"],
            "w6-03b",
        );
    });
}

#[test]
fn dropping_by_paint_time_queue_drop_hit_dispatch_and_ax() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 0, 0);
        c.drop_from_paint.set(true);
        h.app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = h.tick();
        assert!(
            !c.drop_from_paint.get(),
            "the probe painted and queued its own drop"
        );
        let got = observe_dropping(&mut h, &c);
        expect(
            "a node whose drop was queued by PaintCtx::queue_drop this frame",
            got,
            false,
            DROP_03A,
            "w6-03a",
        );
    });
}

#[test]
fn dropping_by_paint_time_queue_drop_focus_and_find() {
    on_main(|| {
        let c = Counts::default();
        let mut h = hosted(Probe::new(&c), 0, 0);
        c.drop_from_paint.set(true);
        h.app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = h.tick();
        assert!(
            !c.drop_from_paint.get(),
            "the probe painted and queued its own drop"
        );
        let got = observe_dropping(&mut h, &c);
        expect(
            "a node whose drop was queued by PaintCtx::queue_drop this frame",
            got,
            false,
            &["focus", "find"],
            "w6-03b",
        );
    });
}

// ── shapes kept OUT of NodeState by the 03a ruling: they must at least agree ──

fn quote(shape: &str, got: Answers) {
    let cells = got.cells();
    let yes: Vec<_> = cells
        .iter()
        .filter(|(_, v)| *v == Some(true))
        .map(|(l, _)| *l)
        .collect();
    let no: Vec<_> = cells
        .iter()
        .filter(|(_, v)| *v == Some(false))
        .map(|(l, _)| *l)
        .collect();
    assert!(
        yes.is_empty() || no.is_empty(),
        "[w6-03] {shape}: the consumers DISAGREE — take part: {yes:?}; do not: {no:?} \
         (the 03a ruling keeps this shape out of NodeState; closer w6-03b rules on it)"
    );
}

#[test]
fn quote_a_mapping_invisible_live_node() {
    on_main(|| {
        let c = Counts::default();
        let mut probe = Probe::new(&c);
        probe.invisible = true;
        let mut h = hosted(probe, 0, 0);
        quote(
            "a Live node whose Mapping declares visible = false",
            observe_frame(&mut h, &c),
        );
    });
}

#[test]
fn quote_a_zero_area_live_node() {
    on_main(|| {
        let c = Counts::default();
        let mut probe = Probe::new(&c);
        probe.size = Some(Size {
            width: 0.0,
            height: 0.0,
        });
        let mut h = hosted(probe, 0, 0);
        quote("a Live node of zero area", observe_frame(&mut h, &c));
    });
}

// ── the perf witness (w6-03a): one ancestry resolution per node per frame ──
//
// `WidgetArena::visibility` memoises per node and lifecycle generation, and a
// frame bumps the generation only when a transition CHANGES a record (or a
// parent link changes). Every consumer of a frame — the prepare and paint
// walks, the hit chain, dispatch, AX, tab order, find — together resolve each
// node's ancestry at most ONCE; a steady frame resolves nothing a previous
// frame already resolved. The pending-drop set is the arena's own (no copy is
// rebuilt per pass — the retired `excluded` scan visited every arena slot).

/// The probe as the active child of a host with `n - 1` HIDDEN filler
/// siblings (`n - 1` lifecycle records, so no consumer takes the steady-state
/// "no record" shortcut).
fn wide(probe: Probe, n: usize) -> HeadlessHarness<WidgetApp> {
    let probe = RefCell::new(Some(probe));
    let app = WidgetApp::new(move || {
        let mut pending: Vec<Box<dyn Widget>> =
            vec![Box::new(probe.borrow_mut().take().expect("built once"))];
        pending.extend((1..n).map(|_| Box::new(Filler) as Box<dyn Widget>));
        WidgetApp::root(Host {
            active: Signal::new(0),
            pending,
            ids: RefCell::new(Vec::new()),
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

fn resolutions(h: &HeadlessHarness<WidgetApp>) -> (u64, u64) {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let arena = rt.arena();
    (arena.visibility_resolutions_for_test(), arena.len() as u64)
}

#[test]
fn perf_every_consumer_of_a_frame_resolves_a_node_at_most_once() {
    on_main(|| {
        let c = Counts::default();
        let mut h = wide(Probe::new(&c), 400);
        let mut spent = Vec::new();
        for _ in 0..4 {
            let (before, nodes) = resolutions(&h);
            let got = observe_frame(&mut h, &c);
            assert!(got.hit && got.dispatch, "the probe stays live: {got:?}");
            let (after, _) = resolutions(&h);
            spent.push((after - before, nodes));
        }
        eprintln!("W603A_PERF frame resolutions (spent, nodes): {spent:?}");
        for (frame, (n, nodes)) in spent.iter().enumerate() {
            assert!(
                n <= nodes,
                "frame {frame}: {n} ancestry resolutions for {nodes} nodes — the visibility memo \
                is not holding across the frame's consumers (want at most one per node)"
            );
            assert!(
                frame == 0 || *n == 0,
                "steady frame {frame} resolved {n} ancestries — no transition \
                changed a record, so every answer is a memo hit"
            );
        }
    });
}

#[test]
fn perf_a_pending_drop_is_read_without_a_copy_or_a_rescan() {
    on_main(|| {
        let c = Counts::default();
        let mut h = wide(Probe::new(&c), 400);
        let host = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .root()
            .expect("the host is the root");
        let mut fillers = Vec::new();
        h.app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .arena()
            .get(host)
            .expect("host")
            .children(&mut fillers);
        let doomed: Vec<WidgetId> = fillers
            .into_iter()
            .filter(|id| Some(*id) != c.id.get())
            .take(100)
            .collect();
        let (before, nodes) = resolutions(&h);
        {
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("main runtime");
            for id in &doomed {
                rt.remove_widget(*id);
            }
        }
        // Every pre-drain consumer, twice: the second pass is all memo hits.
        let first = observe_dropping(&mut h, &c);
        let (mid, _) = resolutions(&h);
        let second = observe_dropping(&mut h, &c);
        let (after, _) = resolutions(&h);
        assert!(first.hit && second.hit, "the live probe is still hit");
        eprintln!(
            "W603A_PERF pending drop: first pass {} / second pass {} for {nodes} nodes, {} doomed",
            mid - before,
            after - mid,
            doomed.len()
        );
        assert!(
            mid - before <= nodes,
            "{} resolutions for {nodes} nodes with {} drops pending",
            mid - before,
            doomed.len()
        );
        assert_eq!(
            after - mid,
            0,
            "an unchanged pending-drop set is answered from the memo"
        );
    });
}
