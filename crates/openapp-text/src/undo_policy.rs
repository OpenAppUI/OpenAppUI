//! # One undo policy for the text tier
//!
//! [`UndoRunPolicy`] is the single coalescing-and-capacity policy object
//! shared by the three text-tier history engines —
//! [`EditHistory`](crate::EditHistory), [`StyledString`](crate::StyledString)
//! and [`DocHistory`](crate::DocHistory). Before this consolidation the three
//! engines each shipped a *different* policy:
//!
//! - `EditHistory`: per-keystroke transactions, **unbounded**, no coalescing.
//! - `StyledString`: a full `(text, runs, objects)` snapshot per edit,
//!   **unbounded** — the ~100 KB-rich-text × 10 k-keystroke ≈ 1 GB memory bomb.
//! - `DocHistory`: snapshot clone, **capped at 100**, run-coalesced — the
//!   good citizen whose shape this object generalises.
//!
//! Every engine now holds one of these and defers to it for the two policy
//! decisions that used to diverge:
//!
//! 1. **Typing-run coalescing.** [`UndoRunPolicy::note_edit`] answers, for each
//!    recorded edit, whether it opens a fresh undo step ([`StepDecision::NewStep`])
//!    or folds into the step already on the stack while a typing run is live
//!    ([`StepDecision::Coalesce`]). A plain single-grapheme insertion is the
//!    coalescible unit; a structural edit (delete, paste, newline, style change)
//!    always opens a new step and ends the run. The explicit run-break rule is
//!    [`UndoRunPolicy::break_run`] (caret move / click / focus change) and
//!    [`UndoRunPolicy::note_restore`] (an undo or a redo ends the run).
//! 2. **Capacity.** [`UndoRunPolicy::cap`] drops the oldest steps once a stack
//!    exceeds [`UndoRunPolicy::max_steps`] (default [`DEFAULT_MAX_UNDO_STEPS`]).
//!    This is what defuses the `StyledString` memory bomb: the snapshot stack is
//!    bounded regardless of session length.
//!
//! The object is intentionally payload-agnostic: it holds *no* snapshot data,
//! only the run-live flag and the cap. Each engine keeps its own representation
//! (transaction deltas / `(text, runs, objects)` snapshots / `RichDocModel`
//! clones) and applies the shared decisions to it. That is why `EditHistory`'s
//! coalescing *extends the open transaction* while `StyledString`/`DocHistory`
//! coalescing *skips the snapshot* — the same [`StepDecision`], two mechanics
//! dictated by whether the engine is delta-based or snapshot-based.

use std::time::Duration;
use web_time::Instant;

const TYPING_IDLE: Duration = Duration::from_secs(1);

/// Default maximum number of undo steps every text-tier history engine
/// retains. Older steps are dropped once the stack exceeds this — the
/// `DocHistory` document-editor lineage's cap, now shared by all three.
pub(crate) const DEFAULT_MAX_UNDO_STEPS: usize = 100;

/// Whether a recorded edit opens a NEW undo step or COALESCES into the step
/// already on the stack (a live typing run).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepDecision {
    /// Record this edit as its own undo step.
    NewStep,
    /// Fold this edit into the current (live typing-run) step — the engine
    /// must NOT push a new step. Snapshot engines skip their snapshot;
    /// delta engines append the edit to the open transaction.
    Coalesce,
}

/// The one coalescing + capacity policy shared by [`EditHistory`](crate::EditHistory),
/// [`StyledString`](crate::StyledString) and [`DocHistory`](crate::DocHistory).
///
/// See the [module docs](self) for the full contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UndoRunPolicy {
    /// Maximum retained undo steps; `>= 1` by construction.
    max_steps: usize,
    /// A typing run is live: further typing edits coalesce into the step
    /// already on the stack until a structural edit, a [`Self::break_run`],
    /// or a [`Self::note_restore`] ends it.
    text_run_live: bool,
    last_typing: Option<Instant>,
}

impl UndoRunPolicy {
    /// A policy capped at [`DEFAULT_MAX_UNDO_STEPS`] with no run live.
    pub(crate) fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_UNDO_STEPS)
    }

    /// A policy capped at `max_steps` (clamped to `>= 1`) with no run live.
    pub(crate) fn with_capacity(max_steps: usize) -> Self {
        Self {
            max_steps: max_steps.max(1),
            text_run_live: false,
            last_typing: None,
        }
    }

    /// The retained-step cap.
    pub(crate) fn max_steps(&self) -> usize {
        self.max_steps
    }

    /// Whether a typing run is currently live (a typing edit right now would
    /// coalesce).
    #[cfg(test)]
    pub(crate) fn is_run_live(&self) -> bool {
        self.text_run_live
    }

    /// Decide whether the edit being recorded opens a new undo step or
    /// coalesces into the current one, updating the run-live state.
    ///
    /// `typing` is `true` for the coalescible unit (a plain single-grapheme
    /// insertion) and `false` for a structural edit (delete, multi-grapheme
    /// paste, newline, style change). A structural edit always opens a new
    /// step AND ends the run; a typing edit coalesces only while a run is
    /// already live, otherwise it opens the run's first step.
    pub(crate) fn note_edit(&mut self, typing: bool) -> StepDecision {
        self.note_edit_at(typing, openapp_clock::now())
    }

    fn note_edit_at(&mut self, typing: bool, now: Instant) -> StepDecision {
        if self
            .last_typing
            .is_some_and(|last| now.saturating_duration_since(last) >= TYPING_IDLE)
        {
            self.text_run_live = false;
        }
        self.last_typing = typing.then_some(now);
        if typing && self.text_run_live {
            StepDecision::Coalesce
        } else {
            self.text_run_live = typing;
            StepDecision::NewStep
        }
    }

    /// End the live typing run (caret move / click / focus change) so the
    /// next typing edit opens a fresh step.
    pub(crate) fn break_run(&mut self) {
        self.text_run_live = false;
        self.last_typing = None;
    }

    /// An undo or a redo ended the run (the next typing edit opens a fresh
    /// step, matching every modern editor).
    pub(crate) fn note_restore(&mut self) {
        self.break_run();
    }

    /// Drop the oldest steps until `stack` fits [`Self::max_steps`]. Called
    /// after an engine pushes a new step onto its undo stack.
    pub(crate) fn cap<T>(&self, stack: &mut Vec<T>) {
        while stack.len() > self.max_steps {
            stack.remove(0);
        }
    }
}

impl Default for UndoRunPolicy {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_capacity_clamps_zero_to_one() {
        assert_eq!(UndoRunPolicy::with_capacity(0).max_steps(), 1);
        assert_eq!(UndoRunPolicy::with_capacity(7).max_steps(), 7);
        assert_eq!(UndoRunPolicy::new().max_steps(), DEFAULT_MAX_UNDO_STEPS);
    }

    #[test]
    fn first_typing_edit_opens_a_step_then_the_run_coalesces() {
        let mut p = UndoRunPolicy::new();
        assert!(!p.is_run_live());
        // First typing edit opens the run's first step.
        assert_eq!(p.note_edit(true), StepDecision::NewStep);
        assert!(p.is_run_live());
        // Subsequent typing edits coalesce.
        assert_eq!(p.note_edit(true), StepDecision::Coalesce);
        assert_eq!(p.note_edit(true), StepDecision::Coalesce);
    }

    #[test]
    fn structural_edit_always_opens_a_step_and_ends_the_run() {
        let mut p = UndoRunPolicy::new();
        assert_eq!(p.note_edit(true), StepDecision::NewStep); // run live
        assert_eq!(p.note_edit(false), StepDecision::NewStep); // structural breaks run
        assert!(!p.is_run_live());
        // The typing edit right after a structural one opens a fresh step,
        // not a coalesce.
        assert_eq!(p.note_edit(true), StepDecision::NewStep);
    }

    #[test]
    fn break_run_and_note_restore_end_the_run() {
        let mut p = UndoRunPolicy::new();
        assert_eq!(p.note_edit(true), StepDecision::NewStep);
        p.break_run();
        assert!(!p.is_run_live());
        assert_eq!(p.note_edit(true), StepDecision::NewStep, "break closed run");

        p.note_restore();
        assert!(!p.is_run_live());
        assert_eq!(
            p.note_edit(true),
            StepDecision::NewStep,
            "restore closed run"
        );
    }

    #[test]
    fn cap_drops_oldest_beyond_max() {
        let p = UndoRunPolicy::with_capacity(3);
        let mut stack = vec![1, 2, 3, 4, 5];
        p.cap(&mut stack);
        assert_eq!(stack, vec![3, 4, 5], "oldest dropped, newest kept");
        // Idempotent when already within cap.
        p.cap(&mut stack);
        assert_eq!(stack, vec![3, 4, 5]);
    }

    #[test]
    fn idle_boundary_uses_elapsed_input_time_without_sleeping() {
        let mut policy = UndoRunPolicy::new();
        let start = openapp_clock::now();
        assert_eq!(policy.note_edit_at(true, start), StepDecision::NewStep);
        let next = start + Duration::from_millis(999);
        assert_eq!(policy.note_edit_at(true, next), StepDecision::Coalesce);
        assert_eq!(
            policy.note_edit_at(true, next + Duration::from_secs(1)),
            StepDecision::NewStep
        );
        assert_eq!(
            policy.note_edit_at(true, next + Duration::from_secs(2)),
            StepDecision::NewStep
        );
    }
}
