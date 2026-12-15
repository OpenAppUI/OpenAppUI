//! **The reconcile skips hidden interiors** (card `w5-75`, a work witness).
//!
//! The cost of a reconcile is its topology walk and the passes over that
//! topology; a hidden subtree is `display: None` and nothing under it is
//! solved, yet the walk visited its whole interior every reconcile. The rule:
//! a hidden subtree's ROOT is walked (it carries the placement fact teardown
//! and reveal read); its INTERIOR is not walked while hidden; the frame that
//! reveals it (a switch — the placement flips the fact mid-solve) reconciles
//! once more, so the committed solve has the interior in its topology; layout
//! dirt that arrives while it is hidden is parked and restyled exactly once
//! when it is revealed.
//!
//! Tree: a label written every frame (so every frame reconciles) above a
//! TabPanel of 1 + H bodies of M rows. The expected walk is computed by the
//! test from the arena — every mounted widget minus the interiors of the
//! bodies not selected — never from the code under test.
//!
//! Legs: steady (walk == N + H, per reconcile); dirt written into tab 1 while
//! hidden is neither walked nor restyled; the switch frame's last (committed)
//! reconcile walks tab 1's interior and the parked row is restyled exactly once; steady again with tab 1
//! shown; hide it again; dirt inside a still-hidden interior (tab 2) neither
//! reads as a parked subtree (`geometry::unreachable_invalidated`) nor keeps
//! the app awake.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};

use openapp_geo::Size;
use openapp_platform::app::NextWake;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_trace::TestSubscriber;
use openapp_widget::test_support::{arm_reconcile_walk_log_for_test, reconcile_walks_for_test};
use openapp_widget::{for_each, WidgetApp, WidgetId};
use openapp_widgets::{column, modal_dialog, tab_panel, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 600.0,
    height: 800.0,
};
/// Bodies (one shown, `BODIES - 1` hidden) and rows per body.
const BODIES: u8 = 4;
const ROWS: usize = 12;

struct Fixture {
    h: HeadlessHarness<WidgetApp>,
    selected: Signal<u8>,
    label: Signal<String>,
    /// Tab 1's first row, written while tab 1 is hidden, then revealed.
    parked_row: Signal<String>,
    /// Tab 2's first row, written while tab 2 stays hidden.
    hidden_row: Signal<String>,
}

fn mount() -> Fixture {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let selected = Signal::new(0u8);
    let label = Signal::new(String::from("frame 0"));
    let parked_row = Signal::new(String::from("row"));
    let hidden_row = Signal::new(String::from("row"));
    let (sel, lab, row1, row2) = (
        selected.clone(),
        label.clone(),
        parked_row.clone(),
        hidden_row.clone(),
    );
    let app = WidgetApp::new_once(move || {
        let body = |k: u8| {
            let mut c = column();
            for i in 0..ROWS {
                c = if k == 1 && i == 0 {
                    c.child(text(row1.clone()))
                } else if k == 2 && i == 0 {
                    c.child(text(row2.clone()))
                } else {
                    c.child(text(format!("tab {k} row {i}")))
                };
            }
            c
        };
        let mut panel = tab_panel(sel.clone());
        for k in 0..BODIES {
            panel = panel.tab(k, format!("Tab {k}"), body(k));
        }
        WidgetApp::root(column().child(text(lab.clone())).child(panel))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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
    Fixture {
        h,
        selected,
        label,
        parked_row,
        hidden_row,
    }
}

/// `(every mounted widget, the interior of each body by tab value)`.
fn census(h: &HeadlessHarness<WidgetApp>) -> (HashSet<WidgetId>, HashMap<u8, HashSet<WidgetId>>) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let mut all: HashSet<WidgetId> = rt.descendants(root).into_iter().collect();
    all.insert(root);
    let panel = rt.find(openapp_platform::query::Query::type_name("TabPanel").mounted())[0];
    let arena = rt.arena();
    let mut kids = Vec::new();
    arena.get(panel).expect("panel").children(&mut kids);
    // The panel's children are its bodies, one per tab, in tab order.
    let bodies = kids;
    assert_eq!(
        bodies.len(),
        usize::from(BODIES),
        "premise: one body per tab"
    );
    // A body is its hidden subtree's ROOT; its interior is everything below
    // it (`descendants` includes the widget itself).
    let interiors: HashMap<u8, HashSet<WidgetId>> = bodies
        .iter()
        .enumerate()
        .map(|(k, b)| {
            let below: HashSet<WidgetId> =
                rt.descendants(*b).into_iter().filter(|d| d != b).collect();
            (k as u8, below)
        })
        .collect();
    assert!(
        interiors.values().all(|i| i.len() >= ROWS),
        "premise: each body holds its {ROWS} rows"
    );
    (all, interiors)
}

/// What a reconcile must walk while `shown` is selected: everything but the
/// other bodies' interiors.
fn expected_walk(h: &HeadlessHarness<WidgetApp>, shown: u8) -> HashSet<WidgetId> {
    let (all, interiors) = census(h);
    let hidden: HashSet<WidgetId> = interiors
        .iter()
        .filter(|(k, _)| **k != shown)
        .flat_map(|(_, i)| i.iter().copied())
        .collect();
    all.difference(&hidden).copied().collect()
}

/// `frames` frames, the label written before each so each reconciles: its
/// width changes every write (a same-size edit is downgraded to paint-only).
fn frames(f: &mut Fixture, n: usize) {
    for _ in 0..n {
        let len = f.label.peek().len() % 7 + 1;
        f.label.set("x".repeat(len));
        let _ = f.h.tick();
    }
}

fn check_steady(f: &mut Fixture, shown: u8, leg: &str, failures: &mut Vec<String>) {
    let want = expected_walk(&f.h, shown);
    let _ = reconcile_walks_for_test();
    frames(f, 3);
    let log = reconcile_walks_for_test();
    if log.is_empty() {
        failures.push(format!(
            "{leg}: premise — the label writes ran no reconcile"
        ));
    }
    for (i, (walked, _)) in log.iter().enumerate() {
        let walked: HashSet<WidgetId> = walked.iter().copied().collect();
        if walked != want {
            failures.push(format!(
                "{leg}, reconcile {i}: walked {} widgets, want {} (N + H); {} hidden-interior \
                 widgets walked, {} shown widgets missed",
                walked.len(),
                want.len(),
                walked.difference(&want).count(),
                want.difference(&walked).count()
            ));
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=work-count; mechanism=the reconcile's topology walk stops at a hidden root; dirt under it is parked and served once at the reveal
#[test]
fn a_reconcile_walks_hidden_roots_not_their_interiors() {
    on_main(|| {
        let mut f = mount();
        arm_reconcile_walk_log_for_test(true);
        let mut failures = Vec::new();

        check_steady(&mut f, 0, "steady (tab 0 shown)", &mut failures);

        // Dirt in tab 1 while it is hidden: parked — neither walked nor restyled.
        let (_, interiors) = census(&f.h);
        let parked = {
            let rt = f.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let texts = rt.find(openapp_platform::query::Query::type_name("Text").mounted());
            *texts
                .iter()
                .find(|t| interiors[&1].contains(t))
                .expect("premise: tab 1 has a row")
        };
        let _ = reconcile_walks_for_test();
        f.parked_row
            .set(String::from("row, rewritten while tab 1 is hidden"));
        frames(&mut f, 2);
        for (i, (walked, visited)) in reconcile_walks_for_test().iter().enumerate() {
            if walked.contains(&parked) || visited.contains(&parked) {
                failures.push(format!(
                    "dirt in hidden tab 1, reconcile {i}: the row was walked or restyled while hidden"
                ));
            }
        }

        // Reveal tab 1: the switch frame's last reconcile — the one whose solve
        // the frame commits — has its interior in its topology; the parked row
        // is restyled exactly once.
        f.selected.set(1);
        frames(&mut f, 1);
        let switch = reconcile_walks_for_test();
        match switch.last() {
            None => failures.push("switch to tab 1: premise — the frame ran no reconcile".into()),
            Some((walked, _)) => {
                let missing = interiors[&1]
                    .iter()
                    .filter(|id| !walked.contains(id))
                    .count();
                if missing != 0 {
                    failures.push(format!(
                        "switch to tab 1: {missing} of its {} interior widgets are not in the \
                         topology of the frame's last (committed) reconcile",
                        interiors[&1].len()
                    ));
                }
            }
        }
        frames(&mut f, 2);
        let restyles = switch
            .iter()
            .chain(reconcile_walks_for_test().iter())
            .filter(|(_, visited)| visited.contains(&parked))
            .count();
        if restyles != 1 {
            failures.push(format!(
                "reveal tab 1: the row dirtied while hidden was restyled {restyles} times, want \
                 exactly once"
            ));
        }
        check_steady(&mut f, 1, "steady (tab 1 shown)", &mut failures);

        // Hide it again.
        f.selected.set(0);
        frames(&mut f, 2);
        check_steady(&mut f, 0, "steady (tab 0 shown again)", &mut failures);

        // Dirt inside a hidden interior (tab 2's first row): not "parked", no spin.
        let installed = TestSubscriber::install();
        f.hidden_row
            .set(String::from("row, rewritten while hidden"));
        {
            let __w606_frame_count: u64 = 3;
            let _ = f.h.now();
            for _ in 0..__w606_frame_count {
                let _ = f.h.tick();
            }
        };
        let parked = installed
            .subscriber()
            .count_events_named("geometry::unreachable_invalidated");
        drop(installed);
        if parked != 0 {
            failures.push(format!(
                "dirt in a hidden interior read as a parked subtree \
                 (`geometry::unreachable_invalidated` ×{parked})"
            ));
        }
        let wake = f.h.tick();
        if !matches!(wake, NextWake::Idle) {
            failures.push(format!(
                "dirt in a hidden interior keeps the app awake ({wake:?})"
            ));
        }
        arm_reconcile_walk_log_for_test(false);
        assert!(failures.is_empty(), "[w5-75]\n{}", failures.join("\n"));
    });
}

// ── Nested hidden subtrees, rows mounted / removed while hidden ─────────────

/// Rows per body in the nested fixture.
const NESTED_ROWS: usize = 6;

struct Nested {
    h: HeadlessHarness<WidgetApp>,
    outer: Signal<u8>,
    inner: Signal<u8>,
    items: Signal<Vec<u32>>,
    label: Signal<String>,
}

/// A label above an OUTER TabPanel: body 0 holds rows; body 1 holds an INNER
/// TabPanel (3 bodies of rows) and a keyed `for_each` list of rows.
fn mount_nested() -> Nested {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let outer = Signal::new(1u8);
    let inner = Signal::new(0u8);
    let items = Signal::new(vec![0u32, 1, 2]);
    let label = Signal::new(String::from("frame 0"));
    let (o, i, it, lab) = (outer.clone(), inner.clone(), items.clone(), label.clone());
    let app = WidgetApp::new_once(move || {
        let rows = |name: String| {
            let mut c = column();
            for r in 0..NESTED_ROWS {
                c = c.child(text(format!("{name} row {r}")));
            }
            c
        };
        let mut inner_panel = tab_panel(i.clone());
        for k in 0..3u8 {
            inner_panel = inner_panel.tab(k, format!("Inner {k}"), rows(format!("inner {k}")));
        }
        let list = {
            let it = it.clone();
            for_each(
                move || it.get(),
                |k: &u32| *k,
                |k: &u32| text(format!("item {k}")),
            )
        };
        let panel = tab_panel(o.clone())
            .tab(0u8, "Outer 0", rows(String::from("outer 0")))
            .tab(
                1u8,
                "Outer 1",
                column().child(inner_panel).child(column().child(list)),
            );
        WidgetApp::root(column().child(text(lab.clone())).child(panel))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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
    Nested {
        h,
        outer,
        inner,
        items,
        label,
    }
}

/// `(outer panel, inner panel)`: the inner one is the panel inside another's
/// subtree.
fn panels(h: &HeadlessHarness<WidgetApp>) -> (WidgetId, WidgetId) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let found = rt.find(openapp_platform::query::Query::type_name("TabPanel").mounted());
    assert_eq!(found.len(), 2, "premise: an outer and an inner TabPanel");
    let (a, b) = (found[0], found[1]);
    if rt.descendants(a).contains(&b) {
        (a, b)
    } else {
        (b, a)
    }
}

fn bodies_of(h: &HeadlessHarness<WidgetApp>, panel: WidgetId) -> Vec<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = rt.arena();
    let mut kids = Vec::new();
    arena.get(panel).expect("panel").children(&mut kids);
    kids
}

/// The interior (everything strictly below) of `body`.
fn interior(h: &HeadlessHarness<WidgetApp>, body: WidgetId) -> HashSet<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.descendants(body)
        .into_iter()
        .filter(|d| *d != body)
        .collect()
}

/// What a reconcile must walk with `outer` / `inner` selected: every mounted
/// widget but the interiors of the bodies not selected (an inner body's
/// interior is inside outer body 1's when that one is hidden).
fn nested_expected_walk(h: &HeadlessHarness<WidgetApp>, outer: u8, inner: u8) -> HashSet<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let mut all: HashSet<WidgetId> = rt.descendants(root).into_iter().collect();
    all.insert(root);
    let (op, ip) = panels(h);
    let hidden = bodies_of(h, op)
        .into_iter()
        .enumerate()
        .filter(|(k, _)| *k != usize::from(outer))
        .chain(
            bodies_of(h, ip)
                .into_iter()
                .enumerate()
                .filter(|(k, _)| *k != usize::from(inner)),
        )
        .flat_map(|(_, b)| interior(h, b))
        .collect::<HashSet<_>>();
    all.difference(&hidden).copied().collect()
}

fn nested_frames(f: &mut Nested, n: usize) {
    for _ in 0..n {
        let len = f.label.peek().len() % 7 + 1;
        f.label.set("x".repeat(len));
        let _ = f.h.tick();
    }
}

/// Three frames: one reconcile each (no leftover reveal round), each walking
/// exactly `nested_expected_walk`.
fn nested_steady(f: &mut Nested, outer: u8, inner: u8, leg: &str, failures: &mut Vec<String>) {
    let want = nested_expected_walk(&f.h, outer, inner);
    let _ = reconcile_walks_for_test();
    nested_frames(f, 3);
    let log = reconcile_walks_for_test();
    if log.len() != 3 {
        failures.push(format!(
            "{leg}: 3 steady frames ran {} reconciles, want 3 (a leftover reveal round?)",
            log.len()
        ));
    }
    for (i, (walked, _)) in log.iter().enumerate() {
        let walked: HashSet<WidgetId> = walked.iter().copied().collect();
        if walked != want {
            failures.push(format!(
                "{leg}, reconcile {i}: walked {} widgets, want {}; {} hidden-interior widgets \
                 walked, {} shown widgets missed",
                walked.len(),
                want.len(),
                walked.difference(&want).count(),
                want.difference(&walked).count()
            ));
        }
    }
}

/// The widgets under outer body 1 that are alive but have no shadow node.
fn nodeless_under_outer_body(h: &HeadlessHarness<WidgetApp>) -> usize {
    let (op, _) = panels(h);
    let body = bodies_of(h, op)[1];
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    interior(h, body)
        .into_iter()
        .filter(|id| !rt.shadow_contains_node_for_test(*id))
        .count()
}

/// The rows of the `for_each` list, in item order, read off the arena.
fn list_rows(h: &HeadlessHarness<WidgetApp>) -> Vec<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let list = rt.find(openapp_platform::query::Query::type_name("ForEach").mounted())[0];
    let arena = rt.arena();
    let mut kids = Vec::new();
    arena.get(list).expect("list").children(&mut kids);
    kids
}

fn laid_out(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    h.widget_bounds(id)
        .is_some_and(|r| r.size.width > 0.0 && r.size.height > 0.0)
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=work-count; mechanism=a nested reveal settles in bounded reconcile + solve rounds; the shadow nodes of a nested hidden interior stay warm across the outer hide and reveal; rows mounted while hidden are served by parked dirt, rows removed while hidden are freed while hidden
#[test]
fn nested_reveals_settle_and_hidden_rows_mount_and_unmount() {
    on_main(|| {
        let mut f = mount_nested();
        arm_reconcile_walk_log_for_test(true);
        let mut failures = Vec::new();

        nested_steady(
            &mut f,
            1,
            0,
            "steady (outer 1, inner 0 shown)",
            &mut failures,
        );

        // Hide outer body 1: the interior's shadow nodes stay warm — including
        // those of inner bodies 1 and 2, hidden roots of their own.
        f.outer.set(0);
        nested_frames(&mut f, 2);
        nested_steady(&mut f, 0, 0, "steady (outer 1 hidden)", &mut failures);
        let nodeless = nodeless_under_outer_body(&f.h);
        if nodeless != 0 {
            failures.push(format!(
                "outer body 1 hidden: {nodeless} alive widgets under it lost their shadow node"
            ));
        }

        // While it is hidden: the inner selection changes, a row is mounted and
        // a row is removed.
        let before = list_rows(&f.h);
        assert_eq!(before.len(), 3, "premise: three list rows");
        let removed = before[0];
        f.inner.set(1);
        f.items.set(vec![1, 2, 3]);
        nested_frames(&mut f, 3);
        let after = list_rows(&f.h);
        assert_eq!(after.len(), 3, "premise: three list rows after the edit");
        assert_eq!(
            after[..2],
            before[1..],
            "premise: the kept rows keep their ids"
        );
        let mounted = after[2];
        {
            let rt = f.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                rt.arena().get(removed).is_none(),
                "premise: the removed row is dead"
            );
            if rt.shadow_contains_node_for_test(removed) {
                failures
                    .push("a row removed while hidden kept its shadow node while hidden".into());
            }
        }
        nested_steady(
            &mut f,
            0,
            1,
            "steady (outer 1 hidden, after the edits)",
            &mut failures,
        );

        // Reveal outer body 1: the frame settles the nested reveal (outer, then
        // inner body 1) — its committed solve lays out inner body 1's rows and
        // the mounted row, served by the parked dirt (no full-visit fallback).
        let installed = TestSubscriber::install();
        let _ = reconcile_walks_for_test();
        f.outer.set(1);
        nested_frames(&mut f, 1);
        let reveal = reconcile_walks_for_test();
        let sub = installed.subscriber();
        let exhausted = sub.count_events_named("layout::reveal_rounds_exhausted");
        let fallbacks = sub.count_events_named("widget::reconcile_fallback");
        drop(installed);
        if exhausted != 0 {
            failures.push(format!(
                "reveal: the reveal rounds were exhausted ×{exhausted}"
            ));
        }
        if fallbacks != 0 {
            failures.push(format!(
                "reveal: the frame fell back to a full visit ×{fallbacks} — the mounted row \
                 must be served by the dirt parked while hidden"
            ));
        }
        let want = nested_expected_walk(&f.h, 1, 1);
        match reveal.last() {
            None => failures.push("reveal: premise — the frame ran no reconcile".into()),
            Some((walked, _)) => {
                let walked: HashSet<WidgetId> = walked.iter().copied().collect();
                let missing = want.difference(&walked).count();
                if missing != 0 {
                    failures.push(format!(
                        "reveal: {missing} shown widgets are not in the topology of the frame's \
                         last (committed) reconcile ({} reconciles)",
                        reveal.len()
                    ));
                }
            }
        }
        if !reveal.iter().any(|(_, visited)| visited.contains(&mounted)) {
            failures.push("reveal: the row mounted while hidden was never restyled".into());
        }
        let (_, ip) = panels(&f.h);
        let inner_shown = bodies_of(&f.h, ip)[1];
        let unplaced = interior(&f.h, inner_shown)
            .into_iter()
            .chain([mounted])
            .filter(|id| !laid_out(&f.h, *id))
            .count();
        if unplaced != 0 {
            failures.push(format!(
                "reveal: {unplaced} rows of inner body 1 / the mounted row have no laid-out box \
                 after the reveal frame"
            ));
        }
        let nodeless = nodeless_under_outer_body(&f.h);
        if nodeless != 0 {
            failures.push(format!(
                "revealed: {nodeless} widgets under outer body 1 have no shadow node"
            ));
        }
        nested_steady(
            &mut f,
            1,
            1,
            "steady (outer 1, inner 1 shown)",
            &mut failures,
        );
        arm_reconcile_walk_log_for_test(false);
        assert!(
            failures.is_empty(),
            "[w5-75 nested]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=invariant; mechanism=only widgets under a recorded hidden root are parked; a modal's detached content never is
#[test]
fn only_dirt_under_a_hidden_root_is_parked() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let selected = Signal::new(0u8);
        let hidden_row = Signal::new(String::from("row"));
        let modal_text = Signal::new(String::from("modal"));
        let open = Signal::new(true);
        let (sel, row, mt, op) = (
            selected.clone(),
            hidden_row.clone(),
            modal_text.clone(),
            open.clone(),
        );
        let app = WidgetApp::new_once(move || {
            let panel = tab_panel(sel.clone())
                .tab(0u8, "Shown", column().child(text("shown row")))
                .tab(1u8, "Hidden", column().child(text(row.clone())));
            WidgetApp::root(
                column()
                    .child(panel)
                    .child(modal_dialog(op.clone(), column().child(text(mt.clone())))),
            )
        })
        .theme(Signal::new(Theme::light()));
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
        let (hidden_interior, modal_leaf) = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let panel = rt.find(openapp_platform::query::Query::type_name("TabPanel").mounted())[0];
            let arena = rt.arena();
            let mut kids = Vec::new();
            arena.get(panel).expect("panel").children(&mut kids);
            let body = kids[1];
            let interior: HashSet<WidgetId> = rt
                .descendants(body)
                .into_iter()
                .filter(|d| *d != body)
                .collect();
            let modal =
                rt.find(openapp_platform::query::Query::type_name("ModalDialog").mounted())[0];
            let texts: HashSet<WidgetId> = rt
                .find(openapp_platform::query::Query::type_name("Text").mounted())
                .into_iter()
                .collect();
            let modal_leaf = rt
                .descendants(modal)
                .into_iter()
                .find(|id| texts.contains(id))
                .expect("premise: the modal's text is mounted");
            (interior, modal_leaf)
        };
        // One frame: dirt in the hidden tab and in the modal's content.
        hidden_row.set(String::from("row, rewritten while hidden"));
        modal_text.set(String::from("modal, rewritten"));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let parked: HashSet<WidgetId> = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .shadow_parked_dirt_for_test()
            .into_iter()
            .collect();
        let mut failures = Vec::new();
        if parked.is_empty() {
            failures.push("premise: the hidden tab's rewritten row was not parked".into());
        }
        if parked.contains(&modal_leaf) {
            failures.push("the modal's (detached) content was parked as hidden dirt".into());
        }
        let stray = parked.difference(&hidden_interior).count();
        if stray != 0 {
            failures.push(format!(
                "{stray} parked widgets are not under a hidden root"
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-75 parked dirt]\n{}",
            failures.join("\n")
        );
    });
}

/// Nesting depth of the chain that exceeds the reveal-round bound.
const DEPTH: usize = 7;

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=convergence; mechanism=a reveal deeper than the round bound stays pending past the frame (the frame end re-dirties the root) and converges over the following frames, then idles
#[test]
fn a_reveal_deeper_than_the_round_bound_converges_then_idles() {
    deep_reveal_converges(false);
}

#[test]
fn an_independent_scroll_root_reveal_exhausts_then_converges_without_more_writes() {
    deep_reveal_converges(true);
}

fn deep_reveal_converges(in_scroll: bool) {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        // Level k's body 1 holds level k + 1; the deepest body 1 holds rows.
        // Every inner level starts on body 0, so each inner body 1 is a
        // recorded hidden root.
        let sels: Vec<Signal<u8>> = (0..DEPTH).map(|k| Signal::new(u8::from(k == 0))).collect();
        let s = sels.clone();
        let app = WidgetApp::new_once(move || {
            let mut inner = column();
            for r in 0..NESTED_ROWS {
                inner = inner.child(text(format!("deepest row {r}")));
            }
            for k in (0..DEPTH).rev() {
                let panel = tab_panel(s[k].clone())
                    .tab(
                        0u8,
                        format!("L{k} a"),
                        column().child(text(format!("level {k} body 0"))),
                    )
                    .tab(1u8, format!("L{k} b"), inner);
                inner = column().child(panel);
            }
            if in_scroll {
                WidgetApp::root(openapp_widgets::scroll_area(inner))
            } else {
                WidgetApp::root(inner)
            }
        })
        .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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

        // Hide the chain at the top; while hidden, every inner level switches
        // to body 1; then reveal the top — one reveal round per level.
        sels[0].set(0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for s in &sels[1..] {
            s.set(1);
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let installed = TestSubscriber::install();
        sels[0].set(1);
        let _ = h.tick();
        let exhausted = installed
            .subscriber()
            .count_events_named("layout::reveal_rounds_exhausted");
        drop(installed);
        assert!(
            exhausted > 0,
            "premise: a {DEPTH}-level reveal exceeds the round bound in one frame"
        );

        // No further writes: the pending reveal must drive the next frames on
        // its own, and the chain must then go idle.
        let mut idle_after = None;
        for frame in 0..8 {
            if matches!(h.tick(), NextWake::Idle) {
                idle_after = Some(frame);
                break;
            }
        }
        let deepest_rows: Vec<WidgetId> = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let panels = rt.find(openapp_platform::query::Query::type_name("TabPanel").mounted());
            let deepest = *panels
                .iter()
                .find(|p| {
                    rt.descendants(**p)
                        .iter()
                        .all(|d| !panels.contains(d) || d == *p)
                })
                .expect("premise: a deepest panel");
            let arena = rt.arena();
            let mut kids = Vec::new();
            arena.get(deepest).expect("panel").children(&mut kids);
            let body = kids[1];
            rt.descendants(body)
                .into_iter()
                .filter(|d| *d != body)
                .collect()
        };
        let unplaced = deepest_rows.iter().filter(|id| !laid_out(&h, **id)).count();
        let mut failures = Vec::new();
        if unplaced != 0 {
            failures.push(format!(
                "{unplaced} of the deepest body's {} widgets have no laid-out box after the \
                 reveal settled (the pending reveal was dropped)",
                deepest_rows.len()
            ));
        }
        if idle_after.is_none() {
            failures.push("the window never went idle after the reveal".into());
        }
        assert!(
            failures.is_empty(),
            "[w5-75 round bound]\n{}",
            failures.join("\n")
        );
    });
}

/// Count actual declaration/model reads, not just a wrapper around geometry.get.
struct ParkedScrollProbe {
    height: Signal<f32>,
    reads: std::rc::Rc<std::cell::Cell<usize>>,
}
impl openapp_widget::Renderable for ParkedScrollProbe {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for ParkedScrollProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ParkedScrollProbe"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.reads.set(self.reads.get() + 1);
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: self.height.get(),
        }))
    }
}

#[test]
fn hidden_scroll_content_has_no_owner_until_reveal_then_parks_exact_publication_and_work() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let selected = Signal::new(0u8);
        let height = Signal::new(140.0f32);
        let reads = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let (sel, hgt, seen) = (selected.clone(), height.clone(), reads.clone());
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(tab_panel(sel).tab(0u8, "Shown", text("shown")).tab(
                1u8,
                "Parked",
                openapp_widgets::scroll_area(ParkedScrollProbe {
                    height: hgt,
                    reads: seen,
                }),
            ))
        })
        .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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
        let window = h.window_id();
        let content = h
            .app()
            .runtime(window)
            .unwrap()
            .find(openapp_platform::query::Query::type_name("ParkedScrollProbe").mounted())[0];
        let work = |h: &HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(window)
                .unwrap()
                .root_solve_work_for_test()
                .into_iter()
                .find(|(id, _, _, _)| *id == content)
                .map(|(_, _, _, count)| count)
        };
        assert_eq!(
            work(&h),
            None,
            "initially hidden scroll content must not mint a root owner"
        );
        reads.set(0);
        height.set(210.0);
        h.resize(Size {
            width: WIN.width - 37.0,
            height: WIN.height - 41.0,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            reads.get(),
            0,
            "parked initial content must not read its model/declaration"
        );
        assert_eq!(work(&h), None);
        selected.set(1);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            reads.get() > 0,
            "first reveal must measure the current model"
        );
        let count = work(&h).expect("revealed content owns its persistent solve");
        let published = h
            .app()
            .runtime(window)
            .unwrap()
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == content)
            .unwrap()
            .1;
        assert!(published.size.height >= 210.0);
        selected.set(0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let parked_count = work(&h).unwrap();
        assert!(parked_count >= count);
        let parked = h
            .app()
            .runtime(window)
            .unwrap()
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == content)
            .unwrap()
            .1;
        reads.set(0);
        height.set(350.0);
        h.resize(WIN);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            reads.get(),
            0,
            "published parked content must not read current hidden model"
        );
        assert_eq!(
            work(&h),
            Some(parked_count),
            "hidden edit/resize must not solve the parked owner"
        );
        let after = h
            .app()
            .runtime(window)
            .unwrap()
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == content)
            .unwrap()
            .1;
        assert_eq!(
            after, parked,
            "hidden forest keeps its exact prior committed publication"
        );
        h.app()
            .runtime(window)
            .unwrap()
            .check_root_layouts_for_test()
            .expect("parked raw-root and canonical-publication contracts");
        assert_eq!(
            reads.get(),
            0,
            "the checker must not recompute a hidden model"
        );
        selected.set(1);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(reads.get() > 0);
        let current = h
            .app()
            .runtime(window)
            .unwrap()
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| *id == content)
            .unwrap()
            .1;
        assert!(
            current.size.height >= 350.0,
            "reveal serves the hidden edit"
        );
        let settled = work(&h);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(work(&h), settled, "revealed settled owner returns to idle");
    });
}
