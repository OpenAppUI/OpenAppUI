//! **A Tree row drops where you drop it** (card `w6-07a`).
//!
//! A row dragged onto another row reaches the model as `move_node(payload,
//! parent, index)` resolved from the row under the pointer and the zone on it:
//!
//! - upper band → ABOVE the target: `(parent(target), index_of(target))`;
//! - middle third of an EXPANDABLE row → INTO it, as its last child;
//! - lower band → BELOW the target: `(parent(target), index_of(target) + 1)`,
//!   except below an EXPANDED row with children, which is the gap before its
//!   first child: `(target, 0)`;
//! - a release under the last row → the root's last child.
//!
//! `index` is the node's FINAL position among the parent's children, so a
//! payload that sits earlier in the same parent lands one lower. A drop onto
//! the payload itself, into its own subtree, or beside the root is REFUSED —
//! the model is not asked.
//!
//! Before w6-07a every drop went to `(root, 0)` whatever row it landed on
//! ("v0.1 drops at the root (index 0) regardless of `pos`").
//!
//! The drive is the real pointer path (the harness's mouse doors: press on the
//! payload row, moves past the drag threshold, release on the target). The
//! fixture only RECORDS the calls (it does not mutate), so each case reads
//! exactly one decision.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::tree::Tree;
use openapp_widgets::{TreeDrop, TreeMove};

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 400.0,
};
/// The fixed row pitch the test sets, so every zone has a known band.
const ROW: f32 = 30.0;

// The fixture tree (ids) — root 0 and A (1) are expanded:
//
//   row 0  Root   0   children [1, 2, 3]
//   row 1  A      1   children [4, 5]      (expanded)
//   row 2    A1   4
//   row 3    A2   5
//   row 4  B      2   leaf
//   row 5  C      3   children [6]         (collapsed)
//   (6 = C1, hidden)
const ROOT: u32 = 0;
const A: u32 = 1;
const B: u32 = 2;
const C: u32 = 3;
const A1: u32 = 4;
const A2: u32 = 5;

type Moves = Rc<RefCell<Vec<(u32, u32, usize)>>>;

#[derive(Clone)]
pub(crate) struct Row {
    label: &'static str,
    expandable: bool,
}

impl Row {
    fn label(&self) -> &str {
        self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

pub(crate) struct Recording {
    notifier: openapp_model::TreeNotifier,
    rows: Vec<Row>,
    moves: Moves,
    /// A destination parent this model refuses in `can_move` (a directory it
    /// cannot write, say) — `None` for the drop legs.
    refused_parent: Option<u32>,
}

impl Recording {
    fn new(moves: Moves) -> Self {
        Self::refusing(moves, None)
    }

    pub(crate) fn refusing(moves: Moves, refused_parent: Option<u32>) -> Self {
        let row = |label, expandable| Row { label, expandable };
        Self {
            refused_parent,
            notifier: Default::default(),
            rows: vec![
                row("Root", true),
                row("A", true),
                row("B", false),
                row("C", true),
                row("A1", false),
                row("A2", false),
                row("C1", false),
            ],
            moves,
        }
    }
}

impl openapp_model::TreeNavigation for Recording {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        ROOT
    }
    fn child_slots_untracked(&self, id: u32) -> openapp_model::TreeChildren<u32> {
        openapp_model::TreeChildren::dense(match id {
            ROOT => vec![A, B, C],
            A => vec![A1, A2],
            C => vec![6],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for Recording {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for Recording {
    type Item = Row;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<Row> {
        if !{ (id as usize) < self.rows.len() } {
            return None;
        }
        let node: &Row = { &self.rows[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        if !{ (id as usize) < self.rows.len() } {
            return false;
        }
        let node: &Row = { &self.rows[id as usize] };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for Recording {
    fn can_move(&self, _node: u32, parent: u32, _index: usize) -> bool {
        self.refused_parent != Some(parent)
    }

    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        position: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        self.moves.borrow_mut().push((src, dest, position));
        Ok(())
    }
}

/// Where on a row the pointer is released.
#[derive(Clone, Copy, Debug)]
enum Zone {
    /// The top edge band.
    Above,
    /// The middle.
    Middle,
    /// The bottom edge band.
    Below,
}

fn y_of(row: usize, zone: Zone) -> f32 {
    let top = row as f32 * ROW;
    match zone {
        Zone::Above => top + 3.0,
        Zone::Middle => top + ROW * 0.5,
        Zone::Below => top + ROW - 3.0,
    }
}

/// Drag the row at `from_row` and release at `to_y`; the calls the model saw.
fn drop_row(from_row: usize, to_y: f32) -> Vec<(u32, u32, usize)> {
    drop_row_in(None, from_row, to_y)
}

/// [`drop_row`] over a model that refuses `refused_parent` in `can_move`.
fn drop_row_in(refused_parent: Option<u32>, from_row: usize, to_y: f32) -> Vec<(u32, u32, usize)> {
    let moves: Moves = Rc::new(RefCell::new(Vec::new()));
    let model = Recording::refusing(Rc::clone(&moves), refused_parent);
    let app = WidgetApp::new_once(move || {
        let tree = Tree::new(model, openapp_widgets::TreeCell::display)
            .reorderable()
            .row_height(ROW)
            .height(WIN.height);
        tree.expand(ROOT);
        tree.expand(A);
        WidgetApp::root(tree)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.tick();
    drag(&mut h, from_row, to_y);
    moves.borrow().clone()
}

/// Press on the payload row, travel well past the drag threshold (to the right
/// edge, then down to the target band), release on the target. The detour
/// makes a release on the payload's own row a real drag too.
fn drag<A: openapp_platform::App>(h: &mut HeadlessHarness<A>, from_row: usize, to_y: f32) {
    let x = 80.0;
    let from = Point::new(x, y_of(from_row, Zone::Middle));
    let _ = h.mouse_down(from);
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        let _ = h.mouse_move(Point::new(x + 120.0 * t, from.y));
    }
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        let _ = h.mouse_move(Point::new(
            x + 120.0 * (1.0 - t),
            from.y + (to_y - from.y) * t,
        ));
    }
    let _ = h.mouse_up(Point::new(x, to_y));
    let _ = h.tick();
}

fn expect(
    what: &str,
    got: Vec<(u32, u32, usize)>,
    want: Option<(u32, u32, usize)>,
    failures: &mut Vec<String>,
) {
    let want: Vec<_> = want.into_iter().collect();
    if got != want {
        failures.push(format!(
            "{what}: the model saw {got:?} (payload, parent, index), want {want:?}"
        ));
    }
}

/// Non-vacuity: a refusal is only a refusal if the same drive onto a valid
/// target does reach the model (the drag really started and was delivered).
fn control(payload_row: usize, failures: &mut Vec<String>) {
    // Onto the collapsed C's middle (or B's lower band when C is the payload).
    let to = if payload_row == 5 {
        y_of(4, Zone::Above)
    } else {
        y_of(5, Zone::Middle)
    };
    if drop_row(payload_row, to).is_empty() {
        failures.push(format!(
            "[premise] the drive from row {payload_row} onto a valid target never reached the model — \
             the refusal legs below would pass vacuously"
        ));
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=the drop resolves the row under the pointer and its zone to (parent, final index)
#[test]
fn a_row_dropped_above_into_and_below_a_target_lands_there() {
    on_main(|| {
        let mut failures = Vec::new();
        expect(
            "C dropped ABOVE B (a later sibling moves up)",
            drop_row(5, y_of(4, Zone::Above)),
            Some((C, ROOT, 1)),
            &mut failures,
        );
        expect(
            "B dropped INTO A (the middle of an expandable row → its last child)",
            drop_row(4, y_of(1, Zone::Middle)),
            Some((B, A, 2)),
            &mut failures,
        );
        expect(
            "A2 dropped BELOW the collapsed C (another parent)",
            drop_row(3, y_of(5, Zone::Below)),
            Some((A2, ROOT, 3)),
            &mut failures,
        );
        expect(
            "A dropped BELOW B (an earlier sibling in the same parent lands one lower)",
            drop_row(1, y_of(4, Zone::Below)),
            Some((A, ROOT, 1)),
            &mut failures,
        );
        expect(
            "B dropped BELOW the expanded A (the gap before A's first child)",
            drop_row(4, y_of(1, Zone::Below)),
            Some((B, A, 0)),
            &mut failures,
        );
        expect(
            "A1 released under the last row (the root's last child)",
            drop_row(2, y_of(8, Zone::Middle)),
            Some((A1, ROOT, 3)),
            &mut failures,
        );
        assert!(
            failures.is_empty(),
            "[w6-07a drop]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=a drop into the payload's own subtree is refused (upward parent walk)
#[test]
fn a_drop_into_its_own_subtree_is_refused() {
    on_main(|| {
        let mut failures = Vec::new();
        control(1, &mut failures);
        expect(
            "A dropped ABOVE its own child A2",
            drop_row(1, y_of(3, Zone::Above)),
            None,
            &mut failures,
        );
        expect(
            "A dropped BELOW its own child A1",
            drop_row(1, y_of(2, Zone::Below)),
            None,
            &mut failures,
        );
        assert!(
            failures.is_empty(),
            "[w6-07a subtree]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=a drop onto the payload itself is refused
#[test]
fn a_drop_onto_itself_is_refused() {
    on_main(|| {
        let mut failures = Vec::new();
        control(5, &mut failures);
        control(4, &mut failures);
        expect(
            "C dropped INTO itself",
            drop_row(5, y_of(5, Zone::Middle)),
            None,
            &mut failures,
        );
        expect(
            "B dropped BELOW itself",
            drop_row(4, y_of(4, Zone::Below)),
            None,
            &mut failures,
        );
        assert!(
            failures.is_empty(),
            "[w6-07a self]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=the root has no parent — a drop above or below it is refused
#[test]
fn a_drop_beside_the_root_is_refused() {
    on_main(|| {
        let mut failures = Vec::new();
        control(4, &mut failures);
        expect(
            "B dropped ABOVE the root",
            drop_row(4, y_of(0, Zone::Above)),
            None,
            &mut failures,
        );
        assert!(
            failures.is_empty(),
            "[w6-07a root]\n{}",
            failures.join("\n")
        );
    });
}

// ── The opt-in move, the verdict, the commit ──────────────────────────────

/// A READ-ONLY model: the one contract only — it has no move method to write.
struct ReadOnly {
    notifier: openapp_model::TreeNotifier,
}

impl openapp_model::TreeNavigation for ReadOnly {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        ROOT
    }
    fn child_slots_untracked(&self, id: u32) -> openapp_model::TreeChildren<u32> {
        openapp_model::TreeChildren::dense(if id == ROOT { vec![A, B] } else { Vec::new() })
    }
}

impl openapp_model::ModelPublisher for ReadOnly {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for ReadOnly {
    type Item = String;
    fn parent_untracked(&self, id: u32) -> Option<u32> {
        (id == A || id == B).then_some(ROOT)
    }
    fn item_untracked(&self, id: u32) -> Option<String> {
        (id <= B).then(|| format!("row {id}"))
    }
}

fn no_moves() -> Moves {
    Rc::new(RefCell::new(Vec::new()))
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=row drag-reorder is possible only by the model's type and switched on by the app
#[test]
fn a_read_only_model_has_no_row_drag() {
    on_main(|| {
        use openapp_widget::WidgetArena;
        let mut arena = WidgetArena::new();
        let (read_only, _a) = arena.insert_dyn(Box::new(Tree::new(
            ReadOnly {
                notifier: Default::default(),
            },
            openapp_widgets::TreeCell::display,
        )));
        let (not_switched_on, _b) = arena.insert_dyn(Box::new(Tree::new(
            Recording::new(no_moves()),
            openapp_widgets::TreeCell::display,
        )));
        let (switched_on, _c) = arena.insert_dyn(Box::new(
            Tree::new(
                Recording::new(no_moves()),
                openapp_widgets::TreeCell::display,
            )
            .reorderable(),
        ));
        let mut failures = Vec::new();
        for (what, id, want) in [
            ("a read-only model's tree", read_only, false),
            (
                "a movable model's tree the app did not make reorderable",
                not_switched_on,
                false,
            ),
            ("a movable model's tree made reorderable", switched_on, true),
        ] {
            let source = arena.has_drag_source(id);
            let target = arena.has_drop_target::<u32>(id);
            if source != want || target != want {
                failures.push(format!(
                    "{what}: row drag source {source}, row drop target {target}; want {want} for both"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07a opt-in]\n{}",
            failures.join("\n")
        );
    });
}

/// The drag's verdict for payload B over `y` — the arena-registered
/// `can_accept`, the one the runtime asks while the drag hovers.
fn verdict(refused_parent: Option<u32>, y: f32) -> bool {
    // Feedback consumes the same receiving runtime's published geometry as the
    // real drop drive.
    let app = WidgetApp::new_once(move || {
        let tree = Tree::new(
            Recording::refusing(no_moves(), refused_parent),
            openapp_widgets::TreeCell::display,
        )
        .reorderable()
        .row_height(ROW);
        tree.expand(ROOT);
        tree.expand(A);
        WidgetApp::root(tree)
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    h.tick();
    let id = h.find(openapp_platform::query::Query::type_name("Tree"))[0].owner;
    let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
    runtime
        .arena()
        .can_accept_drop_target::<u32>(id, &B, openapp_geo::space::Point::new(80.0, y))
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=the drag's can_accept verdict and the release run the one resolver plus the model's can_move
#[test]
fn what_the_drag_shows_is_what_the_release_does() {
    on_main(|| {
        let mut failures = Vec::new();
        // B over every band of every row (and under the last one), with a
        // model that cannot move anything into A.
        let mut ys = Vec::new();
        for row in 0..6 {
            for zone in [Zone::Above, Zone::Middle, Zone::Below] {
                ys.push((format!("row {row} {zone:?}"), y_of(row, zone)));
            }
        }
        ys.push(("under the last row".into(), y_of(8, Zone::Middle)));
        let mut refused_by_the_model = 0;
        for (what, y) in ys {
            let shows = verdict(Some(A), y);
            let does = !drop_row_in(Some(A), 4, y).is_empty();
            if shows != does {
                failures.push(format!(
                    "B over {what}: the drag shows accept={shows}, the release moved={does}"
                ));
            }
            if verdict(None, y) && !shows {
                refused_by_the_model += 1;
            }
        }
        if refused_by_the_model == 0 {
            failures.push(
                "[premise] no band was refused by the model's can_move — the leg cannot see it"
                    .into(),
            );
        }
        assert!(
            failures.is_empty(),
            "[w6-07a verdict]\n{}",
            failures.join("\n")
        );
    });
}

type Map = openapp_model::MapTreeModel<u32, String>;

fn map_fixture() -> Map {
    let mut map = Map::new(ROOT, "root".into());
    for (id, label) in [(A, "a"), (B, "b"), (C, "c")] {
        map.insert_child(ROOT, id, label.into()).unwrap();
    }
    map
}

/// The visible preorder of the mounted `Tree<M>` in `h`.
fn visible<M>(h: &HeadlessHarness<WidgetApp>) -> Vec<u32>
where
    M: openapp_model::TreeModel<NodeId = u32> + 'static,
{
    let rt = openapp_widgets_testkit::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let tree = rt
        .find(openapp_platform::query::Query::of::<Tree<M>>().in_subtree(root))
        .first()
        .and_then(|id| arena.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<Tree<M>>())
        .expect("the tree is mounted");
    let mut rows = Vec::new();
    tree.walk_visible(|_, id| rows.push(id));
    rows
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=the stock model is movable — a reorderable Tree over it moves the row and repaints
#[test]
fn a_reorderable_map_tree_model_moves_on_drop() {
    on_main(|| {
        let model = map_fixture();
        let shared = model.clone();
        let app = WidgetApp::new_once(move || {
            let tree = Tree::new(model, openapp_widgets::TreeCell::display)
                .reorderable()
                .row_height(ROW)
                .height(WIN.height);
            tree.expand(ROOT);
            WidgetApp::root(tree)
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.tick();
        // c (row 3) above a (row 1).
        drag(&mut h, 3, y_of(1, Zone::Above));
        let mut failures = Vec::new();
        use openapp_model::TreeNavigation;
        if shared.children(ROOT) != [C, A, B] {
            failures.push(format!(
                "the model's children are {:?}, want [c, a, b]",
                shared.children(ROOT)
            ));
        }
        let rows = visible::<Map>(&h);
        if rows != [ROOT, C, A, B] {
            failures.push(format!(
                "the tree shows {rows:?} after the drop, want [root, c, a, b]"
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-07a stock move]\n{}",
            failures.join("\n")
        );
    });
}

/// A model whose moves are allowed but FAIL at commit (an I/O error, say):
/// it counts the attempts, changes nothing, and reports its own `error` as
/// `MoveRefused::Model`.
struct FailingMap {
    map: Map,
    attempts: Rc<std::cell::Cell<usize>>,
    error: std::sync::Arc<dyn std::error::Error + Send + Sync>,
}

impl openapp_model::TreeNavigation for FailingMap {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        self.map.root_untracked()
    }
    fn child_slots_untracked(&self, id: u32) -> openapp_model::TreeChildren<u32> {
        self.map.child_slots_untracked(id)
    }
}

impl openapp_model::ModelPublisher for FailingMap {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.map.notifier()
    }
}

impl openapp_model::TreeModel for FailingMap {
    type Item = String;
    fn parent_untracked(&self, id: u32) -> Option<u32> {
        self.map.parent_untracked(id)
    }
    fn item_untracked(&self, id: u32) -> Option<String> {
        self.map.item_untracked(id)
    }
}

impl openapp_model::MovableTreeModel for FailingMap {
    fn move_node(
        &mut self,
        _node: u32,
        _parent: u32,
        _index: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        // The commit fails: nothing changes, nothing is published.
        self.attempts.set(self.attempts.get() + 1);
        Err(openapp_model::MoveRefused::Model(std::sync::Arc::clone(
            &self.error,
        )))
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=a move that fails at commit publishes nothing, leaves the tree unchanged, clears the drag state and reports the refusal with its node, parent and index on Tree::moved (w7-19)
#[test]
fn a_move_that_fails_at_commit_changes_nothing() {
    on_main(|| {
        let map = map_fixture();
        let listened = map.clone();
        let attempts = Rc::new(std::cell::Cell::new(0));
        let error: std::sync::Arc<dyn std::error::Error + Send + Sync> =
            std::sync::Arc::new(std::io::Error::other("the rename failed"));
        let model = FailingMap {
            map,
            attempts: Rc::clone(&attempts),
            error: std::sync::Arc::clone(&error),
        };
        let moved: Rc<RefCell<Vec<TreeMove<u32>>>> = Rc::new(RefCell::new(Vec::new()));
        let moved_sink = Rc::clone(&moved);
        // The subscription must outlive the build closure: park it here.
        let keep: Rc<RefCell<Vec<Box<dyn std::any::Any>>>> = Rc::new(RefCell::new(Vec::new()));
        let parked = Rc::clone(&keep);
        let app = WidgetApp::new_once(move || {
            let tree = Tree::new(model, openapp_widgets::TreeCell::display)
                .reorderable()
                .row_height(ROW)
                .height(WIN.height);
            tree.expand(ROOT);
            let sub = tree
                .moved()
                .subscribe(move |m: &TreeMove<u32>| moved_sink.borrow_mut().push(m.clone()));
            parked.borrow_mut().push(Box::new(sub));
            WidgetApp::root(tree)
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.tick();
        let deltas = Rc::new(std::cell::Cell::new(0));
        let sink = Rc::clone(&deltas);
        let _sub = listened.subscribe(move |_| sink.set(sink.get() + 1));
        let revision = listened.reactivity().revision();
        drag(&mut h, 3, y_of(1, Zone::Above));
        let mut failures = Vec::new();
        if attempts.get() != 1 {
            failures.push(format!(
                "[premise] the release asked the model {} times, want 1",
                attempts.get()
            ));
        }
        if deltas.get() != 0 || listened.reactivity().revision() != revision {
            failures.push(format!(
                "a failed commit published: {} deltas, revision {} → {}",
                deltas.get(),
                revision,
                listened.reactivity().revision()
            ));
        }
        let rows = visible::<FailingMap>(&h);
        if rows != [ROOT, A, B, C] {
            failures.push(format!(
                "the tree shows {rows:?}, want the unchanged [root, a, b, c]"
            ));
        }
        // `moved` names the refusal: without it a failed commit could not be
        // told apart from a drop that never happened.
        match moved.borrow().as_slice() {
            [m] => {
                if (m.node, m.parent, m.index) != (C, ROOT, 0) {
                    failures.push(format!(
                        "moved named ({}, {}, {}), want the plan (c, root, 0)",
                        m.node, m.parent, m.index
                    ));
                }
                if m.outcome
                    != Err(openapp_model::MoveRefused::Model(std::sync::Arc::clone(
                        &error,
                    )))
                {
                    failures.push(format!(
                        "moved carried {:?}, want the model's own error",
                        m.outcome
                    ));
                }
                let source = m.outcome.as_ref().err().and_then(std::error::Error::source);
                if source
                    .and_then(|e| e.downcast_ref::<std::io::Error>())
                    .is_none()
                {
                    failures.push(format!(
                        "the refusal's source() is {source:?}, want the io::Error"
                    ));
                }
            }
            other => failures.push(format!(
                "a failed commit fired moved {} times, want once: {other:?}",
                other.len()
            )),
        }
        {
            let rt = openapp_widgets_testkit::main_runtime(&h);
            let root = rt.root().expect("mounted");
            let arena = rt.arena();
            let tree = rt
                .find(openapp_platform::query::Query::of::<Tree<FailingMap>>().in_subtree(root))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|widget| {
                    (widget as &dyn std::any::Any).downcast_ref::<Tree<FailingMap>>()
                })
                .expect("mounted");
            if tree.__active_drag_handle().borrow().is_some() {
                failures.push("the tree still holds a drag payload after the release".into());
            }
        }
        // A drop the VERDICT refuses (beside the root) never reaches the
        // tree's `on_drop`: it must leave no drag state behind either.
        drag(&mut h, 3, y_of(0, Zone::Above));
        if attempts.get() != 1 {
            failures.push(format!(
                "[premise] the refused drop reached the model ({} attempts)",
                attempts.get()
            ));
        }
        if moved.borrow().len() != 1 {
            failures.push(format!(
                "a drop with no plan fired moved: {:?}",
                moved.borrow()
            ));
        }
        {
            let rt = openapp_widgets_testkit::main_runtime(&h);
            let root = rt.root().expect("mounted");
            let arena = rt.arena();
            let tree = rt
                .find(openapp_platform::query::Query::of::<Tree<FailingMap>>().in_subtree(root))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|widget| {
                    (widget as &dyn std::any::Any).downcast_ref::<Tree<FailingMap>>()
                })
                .expect("mounted");
            if tree.__active_drag_handle().borrow().is_some() {
                failures.push("the tree still holds a drag payload after a refused drop".into());
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-07a failed commit]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=behavioural; mechanism=the row reorder channel never fires the external dropped() event
#[test]
fn a_row_move_never_fires_dropped() {
    on_main(|| {
        let model = map_fixture();
        let shared = model.clone();
        let fired: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&fired);
        // The subscription must outlive the build closure: park it here.
        let keep: Rc<RefCell<Vec<Box<dyn std::any::Any>>>> = Rc::new(RefCell::new(Vec::new()));
        let parked = Rc::clone(&keep);
        let app = WidgetApp::new_once(move || {
            let tree = Tree::new(model, openapp_widgets::TreeCell::display)
                .reorderable()
                .row_height(ROW)
                .height(WIN.height);
            tree.expand(ROOT);
            let sub = tree
                .dropped()
                .subscribe(move |d: &TreeDrop<u32>| sink.borrow_mut().push(d.target));
            parked.borrow_mut().push(Box::new(sub));
            WidgetApp::root(tree)
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.tick();
        drag(&mut h, 3, y_of(1, Zone::Above));
        let _ = h.tick();
        use openapp_model::TreeNavigation;
        let mut failures = Vec::new();
        if shared.children(ROOT) != [C, A, B] {
            failures.push(format!(
                "[premise] the row move did not happen: {:?}",
                shared.children(ROOT)
            ));
        }
        if !fired.borrow().is_empty() {
            failures.push(format!(
                "the row move fired dropped() for {:?}",
                fired.borrow()
            ));
        }
        drop(keep);
        assert!(
            failures.is_empty(),
            "[w6-07a dropped]\n{}",
            failures.join("\n")
        );
    });
}
