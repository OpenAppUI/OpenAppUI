//! **A node's lifecycle state: one value per node, one writer,
//! consumers read a state — never a set.**
//!
//! "Is this subtree on screen / in the tree / going away" has ONE answer per
//! node. Separate sets per question (placed-hidden, overlay, dropping,
//! exclusion, …) would each need their own producer, and every consumer would
//! have to pick and OR the right ones — three consumers asking "shown?" could
//! read three different subsets.
//!
//! Every node has ONE [`NodeState`], written by ONE function
//! ([`crate::WidgetArena::transition`]) and read through the derived
//! [`Visibility`] ([`crate::WidgetArena::visibility`]).
//!
//! # The producers (one per transition)
//!
//! | transition | producer |
//! |---|---|
//! | `Live ⇄ Hidden` | the structural placement pass (`record_hidden`, shadow tree) |
//! | `→ Overlay` / `Overlay →` | the owner-set funnel `Runtime::root_owner_changed`, called at every mutation of the five root owner sets (modal mounts, grid-editor mounts, the popup stack, detached presenter mounts) |
//! | `Overlay { active }` | the one per-frame presenter origin resolution (`anchor_detached_widgets`) |
//! | `→ Dropping` | [`crate::WidgetArena::enqueue_drop`] (`Runtime::remove_widget` and `PaintCtx::queue_drop` route through it) |
//! | `→ Severed` | the arena's `remove` (the drain's teardown and every immediate removal) |
//! | `Lend` / `Return` | a borrower's mount (`MountCtx::borrow_children`) lends; the popup funnel `Runtime::dismiss_popup` (and the two immediate popup removals) return every loan held under the popup BEFORE its drop |
//!
//! **Why the owner-set funnel and not `RootLayout` creation.** A root's
//! `RootLayout` is created lazily at its first solve; a popup pushed this
//! frame would stay `Live` until that solve — one frame late. The owner sets
//! change at the moment the root does.
//!
//! # The transition table
//!
//! A node's record holds the facts its producers wrote — the container that
//! placed it hidden, the root it is, whether its drop is pending — and its
//! state is DERIVED with a fixed priority, so one producer never erases
//! another's fact (a modal root that its container also places hidden is an
//! `Overlay`; unrooted, it is `Hidden` again without a second placement):
//!
//! `Dropping` > `Overlay` > `Hidden` > `Live`; a node not in the arena is
//! `Severed`.
//!
//! | from \ transition | Hide / Reveal | Root / Unroot | Drop | Sever | Lend | Return |
//! |---|---|---|---|---|---|---|
//! | Live / Hidden / Overlay, not lent | the hidden fact | the root fact | → `Dropping` | → `Severed` | the loan fact | **illegal** ("returned without a loan") |
//! | Live / Hidden / Overlay, lent | the hidden fact | the root fact | the loan ends first (the writer returns it), → `Dropping` | "Severed while lent: the loan ends first" (the writer returns it), → `Severed` | "lent twice: Illegal" | the loan ends |
//! | Dropping | **refused** (the drop wins; reported) | Root **refused**, Unroot absorbed (an owner retiring a dropping root is its teardown) | unchanged | → `Severed` (the loan ends first) | **refused** | the loan ends |
//! | Severed | **illegal** | **illegal** | **illegal** | unchanged | **illegal** | **illegal** |
//!
//! And the BORROWER's row, applied by the writer at its `Drop` / `Sever`:
//! "borrower dropped: its loans return first" — every loan held by the node or
//! a node below it is returned before it drops, so the lenders' trees stay
//! whole whatever route drops it (`Runtime::remove_widget` of the popup, a
//! reactive rebuild inside it). The NORMAL return is the popup funnel's
//! (`Runtime::dismiss_popup`, before the drop); the
//! writer's is the BACKSTOP, and the two are told apart by the
//! `lifecycle::loan_returned` event's `by` (`dismiss` / `writer_backstop`) —
//! the normal route raises no backstop event. Silent while the runtime itself
//! is dropped (the whole arena goes at once). Neither return moves focus: the
//! popup's dismissal rule is the one focus rule on dismiss.
//!
//! (Ruled at the plan gate as three illegal edges; re-ruled 2026-10-03 after
//! Reconcile's LOOK, HIGH-1 / HIGH-2: public routes reach a borrower's drop
//! and a lent node's sever, so those are legal endings with an observable
//! backstop, and the PUBLIC door — `MountCtx::borrow_children` — refuses an
//! invalid loan with a typed [`LoanRefused`] before the writer sees it.)
//!
//! `Dropping → Live` is unreachable: nothing un-drops a node. An ILLEGAL
//! transition (any but `Sever` on a severed node; on a loan "lent twice",
//! "returned without a loan" and "lent into its own subtree" — crate-internal
//! misuse the public door refuses first) is a `debug_assert!` and, in release,
//! a `lifecycle::illegal_transition` trace event — never a release panic in
//! the middle of a frame. A REFUSED one is a `lifecycle::refused` event and
//! leaves the state as it was.
//!
//! # The loan
//!
//! A LENT node is shown, laid out, hit and published under its BORROWER for
//! the loan's life — the overflow drawer lists the toolbar's overflowed
//! children themselves. Its lender keeps it in its declared `children()`;
//! every structure walker reads [`crate::WidgetArena::structural_children`],
//! the ONE view that hides a lent id from its lender and lists it under its
//! borrower, and `parent_of` follows the loan. A return to a lender that is
//! dropping or gone drops the returned node with it (reported).
//!
//! # The derived view
//!
//! [`Visibility`] is resolved by ancestry: any `Dropping` node on the whole
//! parent chain makes the node `Dropping` (a pending-drop subtree is already
//! gone for every consumer); otherwise, walking up to the nearest ACTIVE
//! `Overlay` root (a root's subtree is shown under it), any `Hidden` node or
//! INACTIVE `Overlay` root makes it `HiddenSubtree`; else `Shown`. The answer
//! is memoised per node and generation — a transition or a parent-link change
//! bumps the generation — so a frame resolves each consulted node's ancestry
//! at most once.
//!
//! Geometry stays out of this state: Mapping.visible is resolved per
//! publication, and zero area is read from the canonical committed rectangle.
//! The consumer view excludes the node’s own paint/preparation, AX, focus and
//! find presence for zero area, while still traversing visible descendants.
//! Initial autofocus may be declared before layout; the committed ring validates
//! it. Severance retires mounted registrations and their root-layout ending in
//! the same arena removal, including direct removal through the arena.

use std::cell::{Cell, RefCell};

use openapp_geo::WidgetId;

/// The kind of root an `Overlay` node is — the owner set that mounted it. The
/// runtime uses this classification with the node lifecycle state to distinguish
/// an accessory surface from a modal or ordinary popup root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayKind {
    /// Runtime-owned in-window menu-bar chrome.
    WindowChrome,
    /// A mounted modal dialog.
    Modal,
    /// An entry of the popup stack (menus, pickers, the find bar).
    Popup,
    /// An in-cell grid editor.
    GridEditor,
    /// A detached presenter (toast, tooltip, `WidgetApp::with_detached`).
    Presenter,
}

/// A node's lifecycle state. See the [module docs](self) for the producers and
/// the transition table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    /// In the tree and shown (as far as its own state goes).
    Live,
    /// Placed hidden by the container `by`: mounted and reported by
    /// `children()`, but no paint, hit, AX node, focus or layout for its
    /// subtree.
    Hidden {
        /// The container that placed it hidden.
        by: WidgetId,
    },
    /// The root of a window-space subtree mounted by an owner set; `active`
    /// is false for a detached presenter whose origin does not resolve (a
    /// tooltip with no target) — its subtree is then hidden.
    Overlay {
        /// Which owner set mounted it.
        kind: OverlayKind,
        /// Whether its subtree is shown.
        active: bool,
    },
    /// Its removal is queued; it is torn down at the next drain and is
    /// already gone for every consumer.
    Dropping,
    /// Not in the arena.
    Severed,
}

/// A node's derived view: its own state folded with its ancestry. The ONE
/// question every consumer asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Lifecycle allows participation. Published Mapping visibility and committed
    /// geometry determine this frame’s paint, hit, AX, focus and find presence.
    Shown,
    /// Inside a hidden subtree or an inactive presenter: takes part in none.
    HiddenSubtree,
    /// Inside a subtree whose drop is pending: already removed for every
    /// consumer.
    Dropping,
}

/// A request to change one fact of a node's record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transition {
    /// The container `by` places the node hidden.
    Hide { by: WidgetId },
    /// The placing container shows the node.
    Reveal,
    /// An owner set mounts the node as a root (or updates its `active`).
    Root { kind: OverlayKind, active: bool },
    /// The owner set no longer mounts the node as a root.
    Unroot,
    /// The node's removal is queued.
    Drop,
    /// The node leaves the arena.
    Sever,
    /// The node, a child of `lender`, is lent to `borrower`.
    Lend {
        lender: WidgetId,
        borrower: WidgetId,
    },
    /// The loan ends: the node is its lender's again.
    Return,
}

impl Transition {
    /// The transition's name, for the lifecycle trace events.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Transition::Hide { .. } => "hide",
            Transition::Reveal => "reveal",
            Transition::Root { .. } => "root",
            Transition::Unroot => "unroot",
            Transition::Drop => "drop",
            Transition::Sever => "sever",
            Transition::Lend { .. } => "lend",
            Transition::Return => "return",
        }
    }
}

impl NodeState {
    /// The state's name, for the lifecycle trace events.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            NodeState::Live => "live",
            NodeState::Hidden { .. } => "hidden",
            NodeState::Overlay { .. } => "overlay",
            NodeState::Dropping => "dropping",
            NodeState::Severed => "severed",
        }
    }
}

/// What [`crate::WidgetArena::transition`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// A fact of the node's record changed (the memo is invalidated).
    Changed,
    /// No fact changed.
    Unchanged,
    /// The table refuses the transition (the drop wins); reported, no effect.
    Refused,
    /// The table has no such edge (a severed node); reported, no effect.
    Illegal,
}

/// The facts a node's producers wrote. Absent record = `Live` with no facts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) hidden_by: Option<WidgetId>,
    pub(crate) root: Option<(OverlayKind, bool)>,
    pub(crate) dropping: bool,
    /// `(lender, borrower)` while the node is lent.
    pub(crate) lent: Option<(WidgetId, WidgetId)>,
}

impl Record {
    /// The derived state (priority Dropping > Overlay > Hidden > Live).
    pub(crate) fn state(&self) -> NodeState {
        if self.dropping {
            NodeState::Dropping
        } else if let Some((kind, active)) = self.root {
            NodeState::Overlay { kind, active }
        } else if let Some(by) = self.hidden_by {
            NodeState::Hidden { by }
        } else {
            NodeState::Live
        }
    }

    fn is_empty(&self) -> bool {
        *self == Record::default()
    }
}

/// Why the public door refused a loan: a refused loan never reaches the
/// writer's illegal edges, and the refusal is recorded as a
/// `lifecycle::loan_refused` event naming the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoanRefused {
    /// The borrower is the child itself.
    SelfLoan,
    /// The borrower lies inside the child's own subtree (a `parent_of`
    /// cycle).
    OwnSubtree,
    /// The borrower is the child's current parent (a loan that only
    /// reorders).
    ToItsLender,
    /// The child has no parent: a root is not lent.
    Root,
    /// The child is not in the arena.
    Absent,
    /// The child is lent already.
    AlreadyLent,
}

impl LoanRefused {
    /// The reason's name, for the `lifecycle::loan_refused` event.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            LoanRefused::SelfLoan => "self_loan",
            LoanRefused::OwnSubtree => "own_subtree",
            LoanRefused::ToItsLender => "to_its_lender",
            LoanRefused::Root => "root",
            LoanRefused::Absent => "absent",
            LoanRefused::AlreadyLent => "already_lent",
        }
    }
}

impl std::fmt::Display for LoanRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SelfLoan => "a widget cannot be lent to itself",
            Self::OwnSubtree => "the borrower lies inside the lent widget's own subtree",
            Self::ToItsLender => "the borrower is already the widget's parent",
            Self::Root => "a root widget is not lent",
            Self::Absent => "the widget is not in the tree",
            Self::AlreadyLent => "the widget is already lent",
        })
    }
}

impl std::error::Error for LoanRefused {}

/// The table: the record after `t`, or why `t` is refused / illegal. `None`
/// record = the node is not in the arena (severed).
pub(crate) fn apply(
    record: Option<Record>,
    t: Transition,
) -> Result<Option<Record>, (Outcome, &'static str)> {
    let Some(mut r) = record else {
        return match t {
            Transition::Sever => Ok(None),
            _ => Err((
                Outcome::Illegal,
                "a severed node has no lifecycle (only Sever is defined)",
            )),
        };
    };
    // The loan's own edges, in every live or dropping state.
    match t {
        Transition::Sever if r.lent.is_some() => {
            return Err((Outcome::Illegal, SEVERED_WHILE_LENT))
        }
        Transition::Return if r.lent.is_none() => {
            return Err((Outcome::Illegal, RETURNED_WITHOUT_A_LOAN))
        }
        Transition::Return => {
            r.lent = None;
            return Ok(Some(r));
        }
        Transition::Lend { .. } if r.lent.is_some() => return Err((Outcome::Illegal, LENT_TWICE)),
        _ => {}
    }
    if r.dropping {
        return match t {
            Transition::Drop | Transition::Unroot => Ok(Some(r)),
            Transition::Sever => Ok(None),
            Transition::Hide { .. } | Transition::Reveal => Err((
                Outcome::Refused,
                "a dropping node is not placed again (the drop wins)",
            )),
            Transition::Root { .. } => {
                Err((Outcome::Refused, "a dropping node does not become a root"))
            }
            Transition::Lend { .. } => Err((
                Outcome::Refused,
                "a dropping node is not lent (the drop wins)",
            )),
            Transition::Return => unreachable!("handled with the loan's edges above"),
        };
    }
    match t {
        Transition::Hide { by } => r.hidden_by = Some(by),
        Transition::Reveal => r.hidden_by = None,
        Transition::Root { kind, active } => r.root = Some((kind, active)),
        Transition::Unroot => r.root = None,
        Transition::Drop => r.dropping = true,
        Transition::Sever => return Ok(None),
        Transition::Lend { lender, borrower } => r.lent = Some((lender, borrower)),
        Transition::Return => unreachable!("handled with the loan's edges above"),
    }
    Ok(Some(r))
}

/// The loan's edges, by the names the table uses.
pub(crate) const LENT_TWICE: &str =
    "lent twice: Illegal — a lent node is returned before it is lent again";
pub(crate) const RETURNED_WITHOUT_A_LOAN: &str = "returned without a loan";
pub(crate) const LENT_INTO_ITS_OWN_SUBTREE: &str =
    "lent into its own subtree: a borrower under the child makes a parent cycle";
/// The writer returns a lent node's loan before its sever, so the pure table
/// meets this only if that order is broken.
pub(crate) const SEVERED_WHILE_LENT: &str = "Severed while lent: the loan ends first";

/// The arena's lifecycle storage: the sparse records, the drop roots in queue
/// order, and the generation-keyed visibility memo.
#[derive(Default)]
pub(crate) struct Lifecycle {
    pub(crate) records: RefCell<crate::widget_id_map::WidgetIdMap<Record>>,
    pub(crate) dropping_roots: RefCell<Vec<WidgetId>>,
    pub(crate) generation: Cell<u64>,
    pub(crate) memo: RefCell<crate::widget_id_map::WidgetIdMap<(u64, Visibility)>>,
    /// Ancestry resolutions performed (memo misses) — the perf witness's count.
    pub(crate) resolutions: Cell<u64>,
    /// Each borrower's loans, in loan order (the reverse of
    /// the lent nodes' `Record::lent`; written with it by the one writer).
    /// Insertion-ordered, so returns and their events are deterministic.
    pub(crate) loans: RefCell<indexmap::IndexMap<WidgetId, Vec<WidgetId>>>,
    /// Set while the runtime itself is dropped: the whole arena goes at once,
    /// so the writer's backstop returns raise no `lifecycle::loan_returned`
    /// event then.
    pub(crate) tearing_down: Cell<bool>,
    /// Bumped whenever the pending-drop set changes (an enqueue or a non-empty
    /// drain), so geometry caches keyed on the bounds generation can observe a
    /// drop without diffing a snapshot of the set.
    pub(crate) drop_epoch: Cell<u64>,
}

impl Lifecycle {
    /// The record of `id` (absent = no facts).
    pub(crate) fn record(&self, id: WidgetId) -> Record {
        self.records.borrow().get(&id).copied().unwrap_or_default()
    }

    /// Store `record` for `id` (or drop the entry when it holds no fact).
    pub(crate) fn store(&self, id: WidgetId, record: Option<Record>) {
        let mut records = self.records.borrow_mut();
        match record {
            Some(r) if !r.is_empty() => {
                records.insert(id, r);
            }
            _ => {
                records.remove(&id);
            }
        }
    }

    /// Invalidate every memoised visibility (a transition or a parent-link
    /// change).
    pub(crate) fn bump(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
    }

    /// Whether any node's drop is pending (the steady state answers `false`
    /// without a walk).
    pub(crate) fn any_dropping(&self) -> bool {
        !self.dropping_roots.borrow().is_empty()
    }

    /// Whether any node carries a fact at all (the steady state of a tree with
    /// no hidden placement, no root and no drop answers `Shown` without a walk).
    pub(crate) fn any_record(&self) -> bool {
        !self.records.borrow().is_empty()
    }

    /// Whether any loan is outstanding (the steady state answers `false`
    /// without a lookup).
    pub(crate) fn any_loan(&self) -> bool {
        !self.loans.borrow().is_empty()
    }
}

#[cfg(test)]
mod transition_table_tests {
    //! The table refuses each edge it does not define (coordinator ruling Q6):
    //! a severed node takes no transition but `Sever`; a dropping node never
    //! becomes `Live` again (every transition leaves it `Dropping` or severs
    //! it); and through the arena's one writer an ILLEGAL edge is a
    //! `debug_assert!`.
    use super::*;

    fn id(n: u64) -> WidgetId {
        // Fixture id: transition-table probe ids, never inserted; the two
        // arena legs hand them to a fresh arena precisely as ids it never minted.
        WidgetId::from_raw(std::num::NonZeroU64::new(n).unwrap())
    }

    fn every_transition() -> Vec<Transition> {
        vec![
            Transition::Hide { by: id(9) },
            Transition::Reveal,
            Transition::Root {
                kind: OverlayKind::Popup,
                active: true,
            },
            Transition::Root {
                kind: OverlayKind::Presenter,
                active: false,
            },
            Transition::Unroot,
            Transition::Drop,
            Transition::Sever,
            Transition::Lend {
                lender: id(4),
                borrower: id(5),
            },
            Transition::Return,
        ]
    }

    #[test]
    fn a_severed_node_takes_no_transition_but_sever() {
        for t in every_transition() {
            let got = apply(None, t);
            if t == Transition::Sever {
                assert_eq!(got, Ok(None));
            } else {
                assert!(
                    matches!(got, Err((Outcome::Illegal, _))),
                    "Severed --{t:?}--> must be illegal, got {got:?}"
                );
            }
        }
    }

    #[test]
    fn a_dropping_node_never_becomes_live_again() {
        let dropping = Record {
            hidden_by: Some(id(3)),
            root: Some((OverlayKind::Modal, true)),
            dropping: true,
            lent: None,
        };
        for t in every_transition() {
            match apply(Some(dropping), t) {
                Ok(Some(r)) => {
                    assert_eq!(r.state(), NodeState::Dropping, "Dropping --{t:?}--> {r:?}")
                }
                Ok(None) => assert_eq!(t, Transition::Sever),
                Err((Outcome::Illegal, why)) => {
                    assert_eq!((t, why), (Transition::Return, RETURNED_WITHOUT_A_LOAN));
                }
                Err((outcome, _)) => {
                    assert_eq!(
                        outcome,
                        Outcome::Refused,
                        "Dropping --{t:?}--> is refused, not illegal"
                    );
                    assert!(matches!(
                        t,
                        Transition::Hide { .. }
                            | Transition::Reveal
                            | Transition::Root { .. }
                            | Transition::Lend { .. }
                    ));
                }
            }
        }
    }

    #[test]
    fn producers_do_not_erase_each_others_facts() {
        let r = apply(Some(Record::default()), Transition::Hide { by: id(2) }).unwrap();
        let r = apply(
            r,
            Transition::Root {
                kind: OverlayKind::Modal,
                active: true,
            },
        )
        .unwrap();
        assert_eq!(
            r.unwrap().state(),
            NodeState::Overlay {
                kind: OverlayKind::Modal,
                active: true
            }
        );
        let r = apply(r, Transition::Unroot).unwrap();
        assert_eq!(
            r.unwrap().state(),
            NodeState::Hidden { by: id(2) },
            "unrooted, the container's hidden fact holds again"
        );
        let r = apply(r, Transition::Drop).unwrap();
        assert_eq!(r.unwrap().state(), NodeState::Dropping);
    }

    /// A placement naming a child severed earlier this tick (a stale
    /// container list) is no transition: no illegal edge, no ghost record.
    #[test]
    fn a_stale_placement_of_a_severed_child_is_no_transition() {
        crate::runtime::tests_support::on_main(|| {
            let arena = crate::WidgetArena::new();
            for hidden in [true, false] {
                arena.record_hidden(id(1), id(77), hidden);
            }
            assert!(
                !arena.lifecycle.any_record(),
                "no record for a severed child"
            );
            assert_eq!(arena.state(id(77)), NodeState::Severed);
        });
    }

    /// The loan's edges through the pure table.
    #[test]
    fn the_loan_edges() {
        let lend = Transition::Lend {
            lender: id(4),
            borrower: id(5),
        };
        let lent = apply(Some(Record::default()), lend).unwrap();
        assert_eq!(lent.unwrap().lent, Some((id(4), id(5))));
        assert_eq!(apply(lent, lend), Err((Outcome::Illegal, LENT_TWICE)));
        assert_eq!(
            apply(lent, Transition::Sever),
            Err((Outcome::Illegal, SEVERED_WHILE_LENT))
        );
        let returned = apply(lent, Transition::Return).unwrap();
        assert_eq!(
            returned,
            Some(Record::default()),
            "the return ends the loan and nothing else"
        );
        assert_eq!(
            apply(returned, Transition::Return),
            Err((Outcome::Illegal, RETURNED_WITHOUT_A_LOAN))
        );
        // The loan does not mask the other producers' facts.
        let hidden_lent = apply(
            apply(lent, Transition::Hide { by: id(2) }).unwrap(),
            Transition::Reveal,
        )
        .unwrap();
        assert_eq!(hidden_lent.unwrap().lent, Some((id(4), id(5))));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "illegal lifecycle transition")]
    fn the_arena_asserts_an_illegal_edge_in_debug() {
        crate::runtime::tests_support::on_main(|| {
            let arena = crate::WidgetArena::new();
            // Never inserted: severed. Hiding it is an edge the table lacks.
            let _ = arena.transition(id(77), Transition::Hide { by: id(1) });
        });
    }
}
