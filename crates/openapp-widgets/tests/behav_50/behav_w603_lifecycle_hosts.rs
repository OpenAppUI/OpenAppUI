//! **w6-03 — the lifecycle sweep over the REAL hidden-capable hosts.**
//!
//! The runtime half (`openapp-widget` behav_8 `behav_w603_lifecycle_sweep`)
//! measures the shapes with a bare host; this half puts the same kind of probe
//! (focusable, publishes AX, counts its `paint` and `handle`) inside the
//! roster's hosts: an inactive TabPanel tab, an inactive Wizard page, a CLOSED
//! modal dialog, and — as controls — the active tab and an OPEN modal. Each
//! consumer is asked whether the probe takes part.
//!
//! Stage split: hit + dispatch legs are **w6-03a**'s; paint / AX / focus /
//! find close in **w6-03b** and say so.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{AxTarget, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Widget, WidgetApp,
};
use openapp_widgets::{modal_dialog, tab_panel, wizard, WizardPage};
use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 360.0,
};

#[derive(Clone, Default)]
struct Counts {
    paints: Rc<Cell<u32>>,
    handled: Rc<Cell<u32>>,
    id: Rc<Cell<Option<WidgetId>>>,
}

struct Probe(Counts);

impl Renderable for Probe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.paints.set(self.0.paints.get() + 1);
    }
}

impl Widget for Probe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "LifecycleProbe"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.0.id.set(Some(mount.widget_id()));
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.0.handled.set(self.0.handled.get() + 1);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("lifecycle probe".into())))
    }
}

#[derive(Debug, Clone, Copy)]
struct Answers {
    paint: bool,
    hit: bool,
    dispatch: bool,
    ax: bool,
    focus: bool,
    find: bool,
}

fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let build = std::cell::RefCell::new(Some(build));
    let app =
        WidgetApp::new(move || WidgetApp::root((build.borrow_mut().take().expect("built once"))()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Ask every consumer about `probe`, hitting at `at` (the point where the probe
/// is — or would be — drawn).
fn observe(h: &mut HeadlessHarness<WidgetApp>, probe: &Counts, at: Point) -> Answers {
    let id = probe.id.get().expect("the probe mounted");
    probe.paints.set(0);
    h.app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .mark_root_paint_dirty_window_scoped();
    let _ = h.tick();
    let paint = probe.paints.get() > 0;
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let hit = rt.hit_chain(at).iter().any(|e| e.widget == id);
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
    let before = probe.handled.get();
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    Answers {
        paint,
        hit,
        dispatch: probe.handled.get() > before,
        ax,
        focus,
        find,
    }
}

fn center_of(h: &HeadlessHarness<WidgetApp>, probe: &Counts) -> Point {
    let id = probe.id.get().expect("mounted");
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    // A popup root's subtree has no connected-root native frame; its AX hit
    // carries the same window-local rect the pointer walk tests.
    let r = rt
        .native_bounds_for_test(id)
        .or_else(|| {
            rt.ax_hits()
                .into_iter()
                .find(|a| a.target == AxTarget::Widget(id))
                .and_then(|a| a.bounds)
        })
        .expect("the control probe is on screen");
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

fn takes_no_part(host: &str, got: Answers, hit_legs: bool) {
    let cells: Vec<(&str, bool)> = if hit_legs {
        vec![("hit", got.hit), ("dispatch", got.dispatch)]
    } else {
        vec![
            ("paint", got.paint),
            ("ax", got.ax),
            ("focus", got.focus),
            ("find", got.find),
        ]
    };
    let wrong: Vec<_> = cells.iter().filter(|(_, v)| *v).map(|(l, _)| *l).collect();
    assert!(wrong.is_empty(),
        "[w6-03] {host}: a node in a hidden / inactive subtree takes part in {wrong:?} (all answers: {got:?}; closer {})",
        if hit_legs { "w6-03a" } else { "w6-03b" });
}

fn takes_part(host: &str, got: Answers) {
    let cells = [
        ("paint", got.paint),
        ("hit", got.hit),
        ("dispatch", got.dispatch),
        ("ax", got.ax),
        ("focus", got.focus),
    ];
    let wrong: Vec<_> = cells.iter().filter(|(_, v)| !*v).map(|(l, _)| *l).collect();
    assert!(wrong.is_empty(), "[w6-03] {host} (control): the shown node takes no part in {wrong:?} (all answers: {got:?})");
}

// ── TabPanel: the inactive tab's body is placed HIDDEN ──────────────────

fn tabs() -> (HeadlessHarness<WidgetApp>, Counts, Counts) {
    let (shown, hidden) = (Counts::default(), Counts::default());
    let (s, d) = (shown.clone(), hidden.clone());
    let h = mount(move || {
        Box::new(
            tab_panel(Signal::new(0usize))
                .tab(0usize, "Shown", Probe(s))
                .tab(1usize, "Hidden", Probe(d)),
        )
    });
    (h, shown, hidden)
}

#[test]
fn tab_panel_active_tab_control() {
    on_main(|| {
        let (mut h, shown, _) = tabs();
        let at = center_of(&h, &shown);
        takes_part("TabPanel active tab", observe(&mut h, &shown, at));
    });
}

#[test]
fn tab_panel_inactive_tab_hit_and_dispatch() {
    on_main(|| {
        let (mut h, shown, hidden) = tabs();
        let at = center_of(&h, &shown);
        takes_no_part("TabPanel inactive tab", observe(&mut h, &hidden, at), true);
    });
}

#[test]
fn tab_panel_inactive_tab_other_consumers() {
    on_main(|| {
        let (mut h, shown, hidden) = tabs();
        let at = center_of(&h, &shown);
        takes_no_part("TabPanel inactive tab", observe(&mut h, &hidden, at), false);
    });
}

// ── Wizard: the inactive page ────────────────────────────────────────────

fn pages() -> (HeadlessHarness<WidgetApp>, Counts, Counts) {
    let (shown, hidden) = (Counts::default(), Counts::default());
    let (s, d) = (shown.clone(), hidden.clone());
    let h = mount(move || {
        Box::new(
            wizard(Signal::new(0usize))
                .page(WizardPage::new("One", Probe(s)))
                .page(WizardPage::new("Two", Probe(d))),
        )
    });
    (h, shown, hidden)
}

#[test]
fn wizard_inactive_page_hit_and_dispatch() {
    on_main(|| {
        let (mut h, shown, hidden) = pages();
        let at = center_of(&h, &shown);
        takes_no_part("Wizard inactive page", observe(&mut h, &hidden, at), true);
    });
}

#[test]
fn wizard_inactive_page_other_consumers() {
    on_main(|| {
        let (mut h, shown, hidden) = pages();
        let at = center_of(&h, &shown);
        takes_no_part("Wizard inactive page", observe(&mut h, &hidden, at), false);
    });
}

// ── a modal dialog: closed (inactive) and open (an active root) ──────────

fn dialog(open: bool) -> (HeadlessHarness<WidgetApp>, Counts) {
    let probe = Counts::default();
    let p = probe.clone();
    let h = mount(move || Box::new(modal_dialog(Signal::new(open), Probe(p))));
    (h, probe)
}

#[test]
fn open_modal_dialog_control() {
    on_main(|| {
        let (mut h, probe) = dialog(true);
        let at = center_of(&h, &probe);
        takes_part("open modal dialog", observe(&mut h, &probe, at));
    });
}

#[test]
fn closed_modal_dialog_hit_and_dispatch() {
    on_main(|| {
        let (mut h, probe) = dialog(false);
        let at = Point::new(WIN.width * 0.5, WIN.height * 0.5);
        takes_no_part("closed modal dialog", observe(&mut h, &probe, at), true);
    });
}

#[test]
fn closed_modal_dialog_other_consumers() {
    on_main(|| {
        let (mut h, probe) = dialog(false);
        let at = Point::new(WIN.width * 0.5, WIN.height * 0.5);
        takes_no_part("closed modal dialog", observe(&mut h, &probe, at), false);
    });
}

// An open `popup_when` is not a control here: this probe declares no size the
// popup solve reads, so its content is 0×0 — the zero-area shape the runtime
// half quotes. The active Overlay root's control is the runtime half's
// `control_an_active_presenter_is_a_root_everywhere_but_the_document_find`.
