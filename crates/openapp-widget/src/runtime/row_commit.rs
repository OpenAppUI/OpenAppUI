//! **The post-walk row commit.**
//!
//! A host that learns from its committed geometry which rows it must show (a
//! windowed list: its committed height decides how many rows exist) cannot
//! mint them inside the layout walk — the walk performs no arena mutation
//! (CLASS D / G99). It enqueues the mint through [`request_row_commit`]; the
//! layout-end commit ([`Runtime::commit_deferred_popup_reconcile`]) runs it,
//! and [`Runtime::lay_out_committed_rows`] then lays out ONLY that host's
//! subtree at the host's already-committed rect, before `prepare_geometry`
//! and paint. The rows therefore paint in the frame that minted them, with no
//! second tree walk and no second frame.
//!
//! **The step is host-local.** It reuses the shared root solver
//! (`RootLayout::solve_root`, the `anchor_modal_overlays` precedent) on a
//! SCRATCH `RootLayout` rooted at the host and anchored at its committed rect
//! (`RootStamp::Anchored { placement: RootPlacement::Committed(..) }`). The
//! scratch owns no measure cache any persistent root relies on and is dropped
//! after the step. Work is O(host subtree): the scratch's revision walk and
//! reconcile see only the host's subtree; the window root is not solved.
//!
//! **What the step never does.** It never changes the host's own committed
//! rect (asserted). Registered size reporters publish through the same guarded
//! path as ordinary root commits; size-dependent hosts use the normal bounded
//! settle round. Rows without reporters enqueue no extra size work. Insert dirt is
//! cleared with every other bit at the end of paint; the next skip-gated pass
//! re-publishes the bounds this step committed. The host is recorded as owed
//! (`Runtime::row_hosts_owed`): the next REAL solve re-marks it before its
//! reconcile, so the window's persistent tree adopts the rows — without that,
//! a later solve would drop their bounds (`the_next_window_solve_agrees_with_the_step`).
//!
//! **Limits (documented, not silent).**
//! - A host must not size itself from its rows: the step pins the host at its
//!   committed rect. A content-sized host reflows on the next real solve.
//! - A row that is itself a scroll root: its content root gets no layout and
//!   no extent commit in the step (that needs the root forest). Measured: the
//!   viewport's mount leaves signal work, so the bounded settle round
//!   solves the window once more IN THE SAME TICK and commits the extent there
//!   (at most one extra window walk). Without that round the
//!   host is re-marked at paint's end, so the NEXT frame's real solve commits
//!   it — one frame late, bounded (`row_commit_tests`, the two scroll-root
//!   legs).
//! - A commit requested during PAINT (detached popup content) is minted at the
//!   paint-end commit and laid out by the next frame's solve — its insert dirt
//!   is minted after the paint-end clear, so that solve is a real one.
//! - Bounded: a request made while the step runs (a minted row's commit hook,
//!   or a host whose window changed again) is REFUSED with
//!   `widget::row_commit_refused`; [`request_row_commit`] returns `false` and
//!   the host re-requests on its next layout.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};

use super::{
    RootKind, RootLayout, RootPlacement, RootPurpose, RootSolve, RootStamp, Runtime,
    ACTIVE_MOUNT_OWNER,
};
use crate::Widget;

/// One queued row commit: run once with the host's [`RowCommit`].
type RowCommitClosure = Box<dyn FnOnce(&mut RowCommit<'_>)>;

thread_local! {
    /// The row-commit queue, keyed like `DEFERRED_LAYOUT_MOUNTS` by the
    /// window whose pass enqueued it, so a drain only ever runs its
    /// own window's closures.
    static ROW_COMMITS: RefCell<Vec<(u64, WidgetId, RowCommitClosure)>> =
        const { RefCell::new(Vec::new()) };

    /// `true` while [`Runtime::lay_out_committed_rows`] runs. A request made
    /// then is refused: the step lays out each host once per pass.
    static ROW_STEP_ACTIVE: Cell<bool> = const { Cell::new(false) };

    /// **Test-support** — `(refused requests, host re-solves)` since the last
    /// take ([`take_row_commit_counts`]).
    #[cfg(any(test, feature = "__test-support"))]
    static ROW_COMMIT_COUNTS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

/// Request a post-walk row commit for `host` from inside a layout pass (a
/// `Renderable::layout` body or a `commit_layout_side_effect` hook). `mint`
/// runs with a [`RowCommit`] at the end of the SAME window's layout pass; the
/// rows it mints are laid out at the host's committed rect before paint.
///
/// Returns `false` when the request is REFUSED — outside any pass (no owning
/// window), or while the row-commit step itself runs (a second change in one
/// pass). A refusal drops `mint` and emits `widget::row_commit_refused`; the
/// host keeps its current rows and re-requests on its next layout.
pub(crate) fn request_row_commit(
    host: WidgetId,
    mint: impl FnOnce(&mut RowCommit<'_>) + 'static,
) -> bool {
    // The thread-locals are named only in the non-generic fn below
    // (tests/misc_12/conf_tls_outside_hot_patches.rs).
    request_row_commit_boxed(host, Box::new(mint))
}

#[cfg_attr(debug_assertions, inline(never))]
fn request_row_commit_boxed(host: WidgetId, mint: RowCommitClosure) -> bool {
    if ROW_STEP_ACTIVE.with(Cell::get) {
        refuse(
            host,
            "requested while the row-commit step lays out this pass's hosts",
        );
        return false;
    }
    match ACTIVE_MOUNT_OWNER.with(Cell::get) {
        Some(window_raw) => {
            ROW_COMMITS.with(|q| q.borrow_mut().push((window_raw, host, mint)));
            true
        }
        None => {
            refuse(
                host,
                "enqueued outside a layout/paint pass (no owning window)",
            );
            false
        }
    }
}

fn refuse(host: WidgetId, reason: &'static str) {
    openapp_trace::event!(
        "widget::row_commit_refused",
        "host" => host.raw().get(),
        "reason" => reason,
    );
    #[cfg(any(test, feature = "__test-support"))]
    ROW_COMMIT_COUNTS.with(|c| {
        let (refused, solves) = c.get();
        c.set((refused + 1, solves));
    });
}

/// **Test-support** — read AND reset `(refused requests, host re-solves)`.
#[cfg(test)]
pub(super) fn take_row_commit_counts() -> (u64, u64) {
    ROW_COMMIT_COUNTS.with(|c| c.replace((0, 0)))
}

/// **Test-support** — the reset-registry hook for [`ROW_COMMIT_COUNTS`].
#[cfg(any(test, feature = "__test-support"))]
fn reset_row_commit_counts_for_test() {
    ROW_COMMIT_COUNTS.with(|c| c.set((0, 0)));
}

/// **Test-support** — registers this module's reset beside its slot (the
/// reset census pairs a reset with a registration in its own file). Called by
/// the runtime's `register_resets`.
#[cfg(any(test, feature = "__test-support"))]
pub(super) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    registry.register(openapp_trace::__test_reset::Reset::new(
        "openapp_widget::runtime::row_commit_counts",
        openapp_trace::__test_reset::Affinity::OwnerThread,
        &["openapp_widget::runtime::row_commit::ROW_COMMIT_COUNTS"],
        reset_row_commit_counts_for_test,
    ))
}

/// Bracket-invariant probe: is the row-commit queue empty?
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn row_commits_is_empty() -> bool {
    ROW_COMMITS.with(|q| q.borrow().is_empty())
}

/// Drain the row commits owned by `window_raw`, leaving other windows' entries.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn take_row_commits_for(window_raw: u64) -> Vec<(WidgetId, RowCommitClosure)> {
    ROW_COMMITS.with(|q| {
        let mut q = q.borrow_mut();
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *q)
            .into_iter()
            .partition(|(w, _, _)| *w == window_raw);
        *q = rest;
        mine.into_iter()
            .map(|(_, host, mint)| (host, mint))
            .collect()
    })
}

/// RAII flag for the step: refuses requests while it runs, restores on drop.
struct RowStepScope {
    prev: bool,
}

impl RowStepScope {
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter() -> Self {
        RowStepScope {
            prev: ROW_STEP_ACTIVE.with(|c| c.replace(true)),
        }
    }
}

impl Drop for RowStepScope {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // `try_with`: stack-scoped, never dropped at thread teardown (see
        // `MountOwnerScope`).
        let _ = ROW_STEP_ACTIVE.try_with(|c| c.set(self.prev));
    }
}

/// The one handle a queued row commit gets. It can only mint a row UNDER its
/// host (the parent link is stamped to the host) or drop one of the host's
/// rows; it reaches nothing else of the runtime.
///
/// The host adopts each minted id into its own `children()` (through state
/// its closure captured). A minted row the host did not adopt by the time the
/// closure returns is dropped — no row outlives the commit as an orphan.
pub(crate) struct RowCommit<'a> {
    rt: &'a mut Runtime,
    host: WidgetId,
    minted: Vec<WidgetId>,
    dropped: bool,
}

impl RowCommit<'_> {
    /// The host this commit mints under.
    #[cfg(test)]
    pub(crate) fn host(&self) -> WidgetId {
        self.host
    }

    /// The host's row a drag in flight came from: the drag's source or an
    /// ancestor of it.
    pub(crate) fn dragged_row(&self) -> Option<WidgetId> {
        let arena = self.rt.arena.borrow();
        let mut row = self.rt.drag_source_id()?;
        loop {
            let parent = arena.parent_of(row)?;
            if parent == self.host {
                return Some(row);
            }
            row = parent;
        }
    }

    /// Mint one row under the host. Returns the row's scope (the host owns
    /// it: dropping it retires the row's effects) and id, or `None` when the
    /// host is no longer live.
    pub(crate) fn mint(
        &mut self,
        build: impl FnOnce() -> Box<dyn Widget>,
    ) -> Option<(SignalScope, WidgetId)> {
        let host = self.host;
        if !self.rt.row_host_is_live(host) {
            return None;
        }
        let (scope, id) = self
            .rt
            .with_build_scopes(|_| crate::reactive_mount::mint_in_ambient_arena(build));
        self.rt.arena.borrow().record_parent_link(id, host);
        self.minted.push(id);
        Some((scope, id))
    }

    /// Drop one of the host's rows (deferred, like every removal). Refused —
    /// `false` — when `row` is not a child of the host.
    pub(crate) fn drop_row(&mut self, row: WidgetId) -> bool {
        if self.rt.arena.borrow().parent_of(row) != Some(self.host) {
            return false;
        }
        self.rt.settle_focus_and_ime_for_teardown(&[row]);
        self.rt.remove_widget(row);
        self.minted.retain(|id| *id != row);
        self.dropped = true;
        true
    }
}

impl Runtime {
    fn row_host_is_live(&self, host: WidgetId) -> bool {
        let arena = self.arena.borrow();
        arena.get(host).is_some() && !arena.in_dropping_subtree(host)
    }

    /// Run one drained row commit. Returns whether the host's rows changed.
    pub(super) fn run_row_commit(&mut self, host: WidgetId, mint: RowCommitClosure) -> bool {
        if !self.row_host_is_live(host) {
            return false;
        }
        let mut commit = RowCommit {
            rt: self,
            host,
            minted: Vec::new(),
            dropped: false,
        };
        mint(&mut commit);
        let RowCommit {
            minted, dropped, ..
        } = commit;
        if minted.is_empty() && !dropped {
            return false;
        }
        // A row the host did not adopt would be an arena orphan. Drop it.
        let adopted: HashSet<WidgetId> = {
            let mut children = Vec::new();
            self.arena.borrow().structural_children(host, &mut children);
            children.into_iter().collect()
        };
        let (rows, orphans): (Vec<_>, Vec<_>) =
            minted.into_iter().partition(|id| adopted.contains(id));
        for orphan in orphans {
            openapp_trace::event!(
                "widget::row_commit_orphan_dropped",
                "host" => host.raw().get(),
                "row" => orphan.raw().get(),
            );
            self.remove_widget(orphan);
        }
        // The host's child list changed: re-publish it (and emit new rows).
        self.relink_ax(&rows, host);
        // A changed child list is a layout input, as for a reactive rebuild.
        // At the layout-end commit the row-commit step lays the host out and
        // paint's end clears this dirt; after any other commit (paint end, the
        // settle round) it makes the next pass a real solve.
        self.arena
            .borrow()
            .with_dirty_bits(host, |bits| bits.mark_layout_only());
        self.ancestor_walk_for_layout(host);
        true
    }

    /// **The row-commit step.** Lay out each host whose rows the
    /// layout-end commit changed, ONCE, at its committed rect, and commit its
    /// descendants' bounds. Runs after the layout-end commit and before
    /// `prepare_geometry`; see the module docs for the contract.
    pub(super) fn lay_out_committed_rows(&mut self, hosts: &[WidgetId]) {
        if hosts.is_empty() {
            return;
        }
        let _step = RowStepScope::enter();
        let mut seen = HashSet::new();
        for &host in hosts {
            if !seen.insert(host) || !self.row_host_is_live(host) {
                continue;
            }
            // A host that was never committed (hidden, detached) has no rect
            // to lay its rows out in; its next real solve places them.
            let Some(placed) = self.bounds.get(host) else {
                continue;
            };
            let detached: HashSet<WidgetId> = self
                .live_roots(RootPurpose::Geometry)
                .into_iter()
                .filter(|candidate| candidate.kind == RootKind::Modal && candidate.id != host)
                .map(|candidate| candidate.id)
                .collect();
            let ((publication, rects, _), owes_frame) = {
                let arena = self.arena.borrow();
                // The host resolves its style from its parent, as in the
                // window's solve.
                let theme = match arena.parent_of(host) {
                    Some(parent) => {
                        let _tracking =
                            SignalRuntime::push_widget_tracking(host, FieldTag::LayoutAffecting);
                        self.overlay_cascade_root(&arena, crate::OverlayOrigin::Node(parent))
                            .0
                    }
                    None => self.theme.borrow().clone(),
                };
                let frame = self.layout_frame_counter.get();
                let mut scratch = RootLayout::new();
                let solved = scratch.solve_root(RootSolve {
                    id: host,
                    stamp: RootStamp::Anchored {
                        placement: RootPlacement::Committed(placed),
                    },
                    arena: &arena,
                    theme: &theme,
                    direction: self.direction.peek(),
                    scale_factor: self.scale_factor(),
                    memo_pass: frame,
                    restamp_pass: self.last_populated_layout_frame,
                    restamp: &HashSet::new(),
                    detached: &detached,
                });
                // A row's nested scroll content is a separate root the step
                // does not solve: its extent waits for the next real solve.
                (solved, !scratch.tree.child_scroll_roots().is_empty())
            };
            #[cfg(any(test, feature = "__test-support"))]
            ROW_COMMIT_COUNTS.with(|c| {
                let (refused, solves) = c.get();
                c.set((refused, solves + 1));
            });
            // The pin: the step lays out the host's INTERIOR only.
            assert_eq!(
                publication.committed, placed,
                "[w6-05b2a] the row-commit step moved its host {host:?}'s committed rect"
            );
            if let Some(own) = rects.get(&host) {
                assert_eq!(
                    *own, placed,
                    "[w6-05b2a] the row-commit step re-sized its host {host:?}"
                );
            }
            // The window's persistent tree adopts these rows on its next
            // real solve (see `row_hosts_owed`).
            self.row_hosts_owed.push((host, owes_frame));
            let mut committed = Vec::new();
            for (&id, &rect) in &rects {
                if id == host {
                    continue;
                }
                if self.bounds.get(id) != Some(rect) {
                    self.arena
                        .borrow()
                        .with_dirty_bits(id, |bits| bits.mark_paint());
                }
                self.bounds.insert(id, rect);
                self.publish_committed_size(id, rect.size);
                committed.push((id, rect));
            }
            // Commit-then-fire, as the window's commit walk does. A request a
            // hook makes here is refused (the step is active).
            for (id, rect) in committed {
                if let Some(widget) = self.arena.borrow().get(id) {
                    widget.commit_layout_side_effect(rect);
                }
            }
        }
    }
}
