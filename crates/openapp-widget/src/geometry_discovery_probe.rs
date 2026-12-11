//! Scoped test-only observations of the real geometry-discovery path.
//! Counts, clocks and allocation attribution run separately. No shipping state.
use std::cell::{Cell, RefCell};
use std::time::Instant;

/// Separate observations so per-node counting does not masquerade as stage time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Deterministic operation counts; no clocks.
    Counts,
    /// Inclusive stage wall time; no per-node counter updates.
    Timing,
    /// Stage labels only, for an external test-binary allocation counter.
    Allocations,
}
/// Timed scopes; Prepare includes its children and must not be added to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Stage {
    /// Entire public preparation call, including gate checks.
    Prepare,
    /// Arena candidate discovery and first binding.
    Discovery,
    /// Ancestor-path construction or dense fallback.
    Paths,
    /// Ordinary-tree preparation loop, including its convergence checks.
    Ordinary,
    /// The prepare_overlay_geometry call (other anchors remain in Prepare).
    Overlays,
    /// Second tree/overlay preparation loop, including convergence checks.
    OverlayWalk,
    /// Resolved mapping publication inside preparation.
    Mapping,
    /// Final mapping commit, including calls outside preparation.
    MappingCommit,
    /// Entire Runtime::dispatch_event (inclusive of nested preparation).
    Dispatch,
}
/// Number of labeled scopes, excluding unclassified work.
pub const STAGES: usize = 9;
/// All labeled scopes in array order.
pub const ALL_STAGES: [Stage; STAGES] = [
    Stage::Prepare,
    Stage::Discovery,
    Stage::Paths,
    Stage::Ordinary,
    Stage::Overlays,
    Stage::OverlayWalk,
    Stage::Mapping,
    Stage::MappingCommit,
    Stage::Dispatch,
];

/// Operation counts across the measured calls, not estimated CPU cost.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Work {
    /// Public prepare calls, including gate hits.
    pub prepare_requests: u64,
    /// Whole-call revision-gate skips.
    pub gate_skips: u64,
    /// Actual widget prepare_geometry invocations.
    pub preparations: u64,
    /// Overlay passes that kept the converged ordinary walk of the root and
    /// traversed only the overlays.
    pub overlay_root_reuses: u64,
    /// Overlay passes that traversed the root again.
    pub overlay_root_walks: u64,
    /// New mounted declarations removed from the pending queue.
    pub registrations_drained: u64,
    /// Existing binding boundary invocations.
    pub discovery_calls: u64,
    /// Arena IDs copied into candidate vectors.
    pub ids_collected: u64,
    /// Candidates already recorded as bound.
    pub bound_skips: u64,
    /// Unbound candidates skipped due to pending removal.
    pub pending_skips: u64,
    /// Pending-drop helper calls made by discovery.
    pub pending_checks: u64,
    /// wants_geometry calls during discovery, excluding traversal checks.
    pub participation_checks: u64,
    /// Actual once-only bounds binding invocations.
    pub bindings: u64,
    /// Ancestor-path function invocations.
    pub path_calls: u64,
    /// Dense-tree fallback decisions.
    pub dense_fallbacks: u64,
    /// Bound identities considered while constructing sparse paths.
    pub path_candidates: u64,
    /// Hash-set insertion attempts, including shared ancestor termination.
    pub path_attempts: u64,
    /// Parent links followed while constructing sparse paths.
    pub parent_links: u64,
    /// Sum of final sparse path-set cardinalities.
    pub path_nodes: u64,
}
/// Scoped observations. Stage times are inclusive and only populated in Timing.
#[derive(Clone, Copy, Default, Debug)]
pub struct Report {
    /// Operation counts, populated only in Counts mode.
    pub work: Work,
    /// Inclusive wall nanoseconds by Stage discriminant.
    pub stage_ns: [u128; STAGES],
    /// Timed invocation counts by Stage discriminant.
    pub stage_calls: [u64; STAGES],
}
thread_local! {
    static MODE: Cell<Option<Mode>> = const { Cell::new(None) };
    static CURRENT: Cell<Option<Stage>> = const { Cell::new(None) };
    static REPORT: RefCell<Report> = RefCell::new(Report::default());
}
/// Whether a counting capture is active on this thread.
pub(crate) fn counting() -> bool {
    MODE.with(|m| m.get() == Some(Mode::Counts))
}
/// The innermost stage, read without allocation by a test allocator.
pub fn active_stage() -> Option<Stage> {
    CURRENT.try_with(Cell::get).ok().flatten()
}
pub(crate) fn add(f: impl FnOnce(&mut Work)) {
    if counting() {
        REPORT.with(|r| f(&mut r.borrow_mut().work));
    }
}
/// Measure one closure; a panic also restores the inactive probe state.
/// Nested captures are rejected so results cannot silently contaminate each other.
pub fn capture<R>(mode: Mode, f: impl FnOnce() -> R) -> (R, Report) {
    MODE.with(|m| {
        assert!(m.get().is_none(), "nested geometry probe capture");
        m.set(Some(mode));
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            let _ = CURRENT.try_with(|c| c.set(None));
            let _ = MODE.try_with(|m| m.set(None));
        }
    }
    let reset = Reset;
    REPORT.with(|r| *r.borrow_mut() = Report::default());
    let result = f();
    let report = REPORT.with(|r| *r.borrow());
    drop(reset);
    (result, report)
}
pub(crate) struct Timer {
    stage: Stage,
    previous: Option<Stage>,
    start: Option<Instant>,
    active: bool,
}
impl Timer {
    pub(crate) fn new(stage: Stage) -> Self {
        let mode = MODE.with(Cell::get);
        let active = matches!(mode, Some(Mode::Timing | Mode::Allocations));
        let previous = if active {
            CURRENT.with(|c| c.replace(Some(stage)))
        } else {
            None
        };
        Self {
            stage,
            previous,
            start: (mode == Some(Mode::Timing)).then(Instant::now),
            active,
        }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            let _ = REPORT.try_with(|r| {
                let mut r = r.borrow_mut();
                r.stage_ns[self.stage as usize] += start.elapsed().as_nanos();
                r.stage_calls[self.stage as usize] += 1;
            });
        }
        if self.active {
            let _ = CURRENT.try_with(|c| c.set(self.previous));
        }
    }
}

/// Canonical mounted owner key: receiving window plus arena widget id.
pub type DerivedOwner = (u64, u64);
/// Snapshot totals per mounted owner, independent of geometry read count.
pub type DerivedCounts = std::collections::BTreeMap<DerivedOwner, u64>;
struct DerivedEntry {
    owner: DerivedOwner,
    output: openapp_signals::SignalId,
    counter: openapp_signals::evaluation_probe::EvaluationCounter,
}
thread_local! {
    static DERIVED: RefCell<Vec<Option<DerivedEntry>>> = const { RefCell::new(Vec::new()) };
}
#[must_use = "Dropping this owner removes its live work or registration; retain it for that lifetime"]
pub(crate) struct DerivedRegistration(usize);
impl Drop for DerivedRegistration {
    fn drop(&mut self) {
        let _ = DERIVED.try_with(|all| {
            all.borrow_mut()[self.0].take();
        });
    }
}
pub(crate) fn register_derived(
    owner: DerivedOwner,
    output: openapp_signals::SignalId,
) -> DerivedRegistration {
    let entry = DerivedEntry {
        owner,
        output,
        counter: openapp_signals::evaluation_probe::observe(output),
    };
    DERIVED.with(|all| {
        let mut all = all.borrow_mut();
        let index = all.iter().position(Option::is_none).unwrap_or(all.len());
        if index == all.len() {
            all.push(Some(entry));
        } else {
            all[index] = Some(entry);
        }
        DerivedRegistration(index)
    })
}
/// Counts only mounted PreparedGeometry sources registered by GeometryMount::derived.
/// A snapshot performs no source read, evaluation, or signal subscription.
pub fn derived_counts() -> DerivedCounts {
    DERIVED.with(|all| {
        let mut result = DerivedCounts::new();
        let mut sources = std::collections::HashSet::new();
        for entry in all.borrow().iter().flatten() {
            if sources.insert((entry.owner, entry.output)) {
                *result.entry(entry.owner).or_default() += entry.counter.get();
            }
        }
        result
    })
}
