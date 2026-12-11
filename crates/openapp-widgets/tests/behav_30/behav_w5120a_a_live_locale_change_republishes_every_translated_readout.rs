//! **A live locale change republishes every translated readout** (card
//! `w5-120a`, the RED pair).
//!
//! A widget's accessibility readouts are resolved from the widget catalog (the
//! divider's name, a percent, a list's size, the DateTimePicker's "Date" /
//! "Time", the toast layer's "Notifications") or written by the format locale
//! (a time, a date). When the locale changes while the window is open, a
//! screen reader must hear the new strings — the tree the platform adapter
//! holds must equal the tree a window built under the new locale publishes.
//!
//! The oracle, per readout (one window each, fixed sizes — see [`CENSUS`]):
//! the adapter's mirror (a full snapshot, then every forwarded update applied
//! on top) of a live window, against a SECOND window built after the change.
//! Both are walked from the root; each node reads as its role, name, value and
//! description. The change must move readouts (non-vacuity) and no widget's
//! bounds (so no relayout can stand in for the republish), and an idle frame
//! after the change forwards what an idle frame forwarded before it.
//!
//! Three changes: the strings locale (en-US → de), the region (ar with the MA
//! region → the EG region: the format locale moves from Latin digits to
//! Arabic-Indic, the strings do not), and a hot reload
//! (a new catalog is installed and the strings signal re-fires with the value
//! it holds — the two steps the catalog reload drain takes).
//!
//! RED before the card: a translation lookup reads the locale without
//! tracking, `accessibility()` runs outside any tracking scope, and two
//! readouts (the DateTimePicker's halves, the toast layer) are resolved once.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::cell::RefCell;
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::{Locale, Size};
use openapp_i18n::LocaleService;
use openapp_model::VecModel;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{Runtime, Sizable, Widget, WidgetApp};
use openapp_widgets::{
    date_time_picker, list_view, progress_bar, time_picker, CalendarDate, DateTime, Splitter, Time,
    ToastQueue,
};

use crate::common::on_main;

const VP: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// The platform adapter's side: every forwarded tree update.
struct Rec(Rc<RefCell<Vec<accesskit::TreeUpdate>>>);
impl openapp_widget::AdapterBackendSeal for Rec {}
impl AdapterBackend for Rec {
    fn update_if_active(&self, u: openapp_widget::AxTreeUpdate) {
        let u = u.into_accesskit();
        self.0.borrow_mut().push(u);
    }
}

/// A pane / list row with no accessibility of its own.
struct Leaf;
impl openapp_widget::Renderable for Leaf {
    fn paint(
        &self,
        _c: &mut openapp_widget::PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 18.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// One window per readout of the census, each with a fixed size: a
/// TimePicker (its time, in the format locale), a SplitView (its divider's
/// name and percent), a ProgressBar (its percent), a named ListView (its size),
/// a DateTimePicker (its halves' names, its date and time), and the toast
/// layer (its name).
///
/// A window of its own and a fixed size, so a republish must come from the
/// readout itself: in one shared column a TimePicker whose layout reads the
/// format locale relays its neighbours out, and a relaid-out widget
/// republishes whatever it reads — the neighbours then pass on the base by
/// coincidence.
type Build = fn() -> Box<dyn Widget>;
const CENSUS: [(&str, Build, bool); 6] = [
    (
        "TimePicker",
        || {
            Box::new(
                time_picker(Signal::new(Time::from_hms(14, 5, 0)))
                    .width(240.0)
                    .height(28.0),
            )
        },
        false,
    ),
    (
        "SplitView",
        || {
            Box::new(
                Splitter::new_boxed(vec![(Leaf).into_boxed_widget(), (Leaf).into_boxed_widget()])
                    .width(240.0)
                    .height(60.0),
            )
        },
        false,
    ),
    (
        "ProgressBar",
        || Box::new(progress_bar(Signal::new(0.5_f32)).width(240.0).height(8.0)),
        false,
    ),
    (
        "ListView",
        || {
            let rows = VecModel::from((0..3).map(|i| format!("row {i}")).collect::<Vec<_>>());
            Box::new(
                list_view(rows, |_: &String, _| Leaf)
                    .accessibility_label("rows")
                    .width(240.0)
                    .height(60.0),
            )
        },
        false,
    ),
    (
        "DateTimePicker",
        || {
            Box::new(
                date_time_picker(Signal::new(DateTime::new(
                    CalendarDate {
                        year: 2026,
                        month: 9,
                        day: 30,
                    },
                    Time::from_hms(9, 30, 0),
                )))
                .width(400.0)
                .height(28.0),
            )
        },
        false,
    ),
    ("the toast layer", || Box::new(Leaf), true),
];

fn frame(rt: &mut Runtime) {
    let mut p = MockPainter::new();
    rt.tick(&[], VP, &mut p as &mut dyn Painter);
}

/// Retain the application that owns the receiving window and its presenters.
/// Deref keeps the existing per-runtime AX oracle and explicit multi-window
/// dirty-queue fan-out unchanged.
struct CensusWindow {
    app: WidgetApp,
    window: WindowId,
}
impl std::ops::Deref for CensusWindow {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        self.app.runtime(self.window).expect("census window")
    }
}
impl std::ops::DerefMut for CensusWindow {
    fn deref_mut(&mut self) -> &mut Runtime {
        self.app.runtime_mut(self.window).expect("census window")
    }
}
fn window(raw: u64, build: Build, toast: bool) -> CensusWindow {
    let window = WindowId::from_raw(NonZeroU64::new(raw).unwrap());
    let mut app = WidgetApp::new_as(window, move || WidgetApp::root(build()));
    if toast {
        // The single installer executes the queue factory in this actual
        // window's signal/timer/animation/build scopes.
        app = app.with_detached(
            window,
            openapp_widget::OverlayOrigin::Window,
            ToastQueue::new,
        );
    }
    CensusWindow { app, window }
}

type Mirror = HashMap<accesskit::NodeId, accesskit::Node>;

/// Every node reachable from `root`, depth first, as `role name value
/// description` (or, with `bounds`, as `role bounds`).
fn readouts(nodes: &Mirror, root: accesskit::NodeId) -> Vec<String> {
    walk_as(nodes, root, false)
}

fn bounds(nodes: &Mirror, root: accesskit::NodeId) -> Vec<String> {
    walk_as(nodes, root, true)
}

fn walk_as(nodes: &Mirror, root: accesskit::NodeId, bounds: bool) -> Vec<String> {
    fn walk(nodes: &Mirror, id: accesskit::NodeId, bounds: bool, out: &mut Vec<String>) {
        let Some(n) = nodes.get(&id) else {
            out.push(format!("<missing node {}>", id.0));
            return;
        };
        out.push(if bounds {
            format!("{:?} bounds={:?}", n.role(), n.bounds())
        } else {
            format!(
                "{:?} name={:?} value={:?} description={:?}",
                n.role(),
                n.label(),
                n.value(),
                n.description()
            )
        });
        for &c in n.children() {
            walk(nodes, c, bounds, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, root, bounds, &mut out);
    out
}

fn full(rt: &Runtime) -> (Mirror, accesskit::NodeId) {
    let t = rt.publish_full_ax_tree().into_accesskit();
    let root = t.tree.as_ref().expect("a full tree names its root").root;
    (t.nodes.into_iter().collect(), root)
}

/// Apply the forwarded updates to the mirror; the number of nodes forwarded.
fn forward(u: &Rc<RefCell<Vec<accesskit::TreeUpdate>>>, mirror: &mut Mirror) -> usize {
    let mut n = 0;
    for g in u.borrow_mut().drain(..) {
        n += g.nodes.len();
        mirror.extend(g.nodes);
    }
    n
}

/// A live census window: its runtime, the adapter's mirror, and what it
/// published before the change.
struct Live {
    rt: CensusWindow,
    u: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
    mirror: Mirror,
    root: accesskit::NodeId,
    idle_before: usize,
    before: Vec<String>,
    bounds_before: Vec<String>,
}

/// Mount every census window, apply `change` live, and compare each adapter
/// mirror with a window built after the change. `Err` names every failure.
fn live_change_leg(what: &str, change: impl FnOnce()) -> Result<(), String> {
    let mut live: Vec<Live> = CENSUS
        .iter()
        .enumerate()
        .map(|(i, &(_, build, toast))| {
            let mut rt = window(0x5120C0 + i as u64, build, toast);
            let u = Rc::new(RefCell::new(Vec::new()));
            let router = Arc::new(register_action_handler(|_r| {}));
            rt.set_adapter_handle(AdapterHandle::new(Box::new(Rec(Rc::clone(&u))), router));
            frame(&mut rt);
            frame(&mut rt);
            let (mut mirror, root) = full(&rt);
            u.borrow_mut().clear();
            frame(&mut rt);
            let idle_before = forward(&u, &mut mirror);
            let before = readouts(&mirror, root);
            let bounds_before = bounds(&mirror, root);
            Live {
                rt,
                u,
                mirror,
                root,
                idle_before,
                before,
                bounds_before,
            }
        })
        .collect();

    change();
    // Deliver the change to EVERY window the way the multi-window orchestrator
    // does: the signal graph's pending widget-dirty queue is one per thread, so
    // each window applies what is its own, and the queue is cleared once, after
    // all of them. (A bare `tick` drains AND clears — the first window's tick
    // would swallow every other window's entries.)
    SignalRuntime::flush();
    for w in &live {
        w.rt.apply_pending_signal_dirty();
    }
    Runtime::clear_pending_signal_dirty();

    let mut failures = Vec::new();
    let mut moved_total = 0;
    for (i, (w, &(name, build, toast))) in live.iter_mut().zip(CENSUS.iter()).enumerate() {
        for _ in 0..3 {
            frame(&mut w.rt);
        }
        forward(&w.u, &mut w.mirror);
        let now = readouts(&w.mirror, w.root);
        frame(&mut w.rt);
        let idle_after = forward(&w.u, &mut w.mirror);

        let mut fresh_rt = window(0x5120D0 + i as u64, build, toast);
        frame(&mut fresh_rt);
        frame(&mut fresh_rt);
        let (fresh_nodes, fresh_root) = full(&fresh_rt);
        let fresh = readouts(&fresh_nodes, fresh_root);
        let bounds_fresh = bounds(&fresh_nodes, fresh_root);

        moved_total += w.before.iter().zip(&fresh).filter(|(b, f)| b != f).count();
        if w.before.len() != fresh.len() {
            failures.push(format!(
                "{what}, {name}: {} nodes before the change, {} in a new window",
                w.before.len(),
                fresh.len()
            ));
        }
        if w.bounds_before != bounds_fresh {
            failures.push(format!(
                "{what}, {name}: precondition — the change moved the widget (its bounds before and in a new \
                 window differ), so a republish could come from the move\n  before {:?}\n  fresh  {bounds_fresh:?}",
                w.bounds_before
            ));
        }
        if now != fresh {
            let stale: Vec<String> = now
                .iter()
                .zip(&fresh)
                .filter(|(l, f)| l != f)
                .map(|(l, f)| format!("  the adapter holds {l}\n    a new window says {f}"))
                .collect();
            failures.push(format!(
                "{what}, {name}: the adapter's tree is not the tree a window built after the change publishes\n{}",
                stale.join("\n")
            ));
        }
        if idle_after != w.idle_before {
            failures.push(format!(
                "{what}, {name}: an idle frame after the change forwarded {idle_after} nodes, before it {}",
                w.idle_before
            ));
        }
    }
    if moved_total == 0 {
        failures.push(format!(
            "{what}: the change moved no readout in any window — the leg would be vacuous"
        ));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

fn setup(locale: Locale) -> LocaleService {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_i18n::install_locale_service(locale)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a live strings-locale change (en-US → de) republishes every translated accessibility readout — the TimePicker's time, the SplitView divider's name and percent, the ProgressBar's percent, a named ListView's size, the DateTimePicker halves' names and values, the toast layer's name: the adapter's tree equals the tree a window built under de publishes
#[test]
fn a_live_locale_change_republishes_every_translated_readout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = setup(Locale::EN_US);
            if let Err(e) = live_change_leg("en-US → de", || svc.set_locale(Locale::DE)) {
                panic!("[w5-120a live locale]\n{e}");
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a live region change (strings ar, the region MA → EG: the format locale moves from Latin digits to Arabic-Indic, the strings locale does not) republishes every readout that prints a number through NUMBER() (the percents, the list's size): the adapter's tree equals the tree a window built after the change publishes
#[test]
fn a_live_region_change_republishes_every_formatted_readout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Arabic strings with the MA region print Latin digits, with the
            // EG region Arabic-Indic ones: only the format locale moves. (A
            // region change that moves a picker's date or time republishes on
            // the base already — the pickers read the format locale in paint,
            // and a painted widget republishes; a number inside a translation
            // has no such path.)
            let svc = setup("ar".parse().expect("ar"));
            svc.set_system_region(Some("MA"));
            if let Err(e) =
                live_change_leg("ar, region MA → EG", || svc.set_system_region(Some("EG")))
            {
                panic!("[w5-120a live region]\n{e}");
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a hot reload (a new en-US catalog installed, the strings signal re-fired with the value it holds — the pump's two steps) republishes the readouts whose messages changed (the divider's name, the DateTimePicker's "Date", the toast layer's name): the adapter's tree equals the tree a window built after the reload publishes
#[test]
fn a_hot_reload_republishes_a_translated_readout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = setup(Locale::EN_US);
            let edited = include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/i18n/en-US/widgets.ftl"
            ))
            .replace(
                "split-divider-label = Divider",
                "split-divider-label = Pane divider",
            )
            .replace(
                "date-time-picker-date-label = Date",
                "date-time-picker-date-label = Day",
            )
            .replace(
                "toast-overlay-container-label = Notifications",
                "toast-overlay-container-label = Alerts",
            );
            let reload = || {
                openapp_i18n::install_translator(std::rc::Rc::new(
                    openapp_i18n::FluentTranslator::from_test_catalogs(&[("en-US", &edited)]),
                ));
                // The hot-reload pump's re-fire (w7-18a: through the named
                // test writer; the strings cell goes out read-only).
                svc.set_strings_locale_for_test(svc.strings_locale_signal().peek());
            };
            if let Err(e) = live_change_leg("hot reload (en-US catalog edited)", reload) {
                panic!("[w5-120a hot reload]\n{e}");
            }
        });
    });
}
