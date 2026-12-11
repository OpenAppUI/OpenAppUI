//! **Debug leak sentinel: per-call-site LIVE cell counts for default-scope
//! mints.**
//!
//! The framework's leak class is a `Signal` /
//! `effect` minted on a path that runs more than once per process — per
//! widget, per URL, per turn, per window, per rebuild — and then *lost track
//! of*. This module makes that class *observable at its source* in debug
//! builds.
//!
//! # V2: "default scope" is a provenance filter, NOT an immortality claim
//!
//! Under the V1 scope-ownership model a default-scope cell was immortal: no
//! scope ever swept it, so a per-site MINT count was trivially a LIVE count
//! and could only grow. **That premise is gone.** Under the V2 token model a
//! `Signal<T>` handle *owns* its cell: when the last handle drops, the cell is
//! queued on the graveyard and reclaimed. A hot path that mints and drops is
//! therefore bounded, and a monotonic mint counter would libel it.
//!
//! So the signal side of this sentinel is **decrement-aware**: the mint site
//! is recorded against the minted cell's key (a debug-only side map), and the
//! owning token's `Drop` decrements that site. `live_count` for a
//! [`MintKind::Signal`] row is consequently a true count of cells from that
//! site **whose last handle has NOT yet dropped**, and pure churn reads as
//! zero.
//!
//! # `live_count` is a HANDLE count; the arena also holds a BACKLOG
//!
//! The V2 token model put a gap between those two facts, and it is the one
//! growth channel V2 introduced (under V1 a default-scope cell was immortal,
//! so the numbers could not diverge). A cell whose last handle drops is not
//! removed from the arena there: it is queued on the reclaim graveyard and
//! disposed at the next
//! [`flush`](crate::SignalRuntime::flush) /
//! [`drain_graveyard`](crate::SignalRuntime::drain_graveyard). Between those
//! two points the cell is live in every sense
//! `signal_count` measures while having
//! already left `live_count` — so a hot path that mints and drops without
//! pumping a flush would grow the arena under a diagnostic that reads flat.
//!
//! `live_count` is NOT widened to cover it — a retained handle and an
//! un-drained graveyard are different bugs, and folding them together would
//! libel the churn `live_count` exists to exonerate. The missing term is
//! published instead, as [`LeakSiteRow::backlog_count`], and the two
//! reconcile:
//!
//! ```text
//! signal_count() == Σ live_count + Σ backlog_count   (+ cells with a
//!                                                      reviewable owner,
//!                                                      which get no row)
//! ```
//!
//! # The filter: no *reviewable* owner — tested by EXISTENCE, not identity
//!
//! What survives V1 in spirit is the *filter*: a mint gets a row only when it
//! has no declared, reviewable owner. There are exactly two such provenances
//! ([`MintProvenance`]), and testing only the first — scope IDENTITY against
//! the default scope — would exclude the second, which is the shape with no
//! owner at all:
//!
//! - [`MintProvenance::DefaultScope`] — resolved outside any explicit
//!   [`SignalScope`](crate::SignalScope). Not immortal any more, but its
//!   lifetime rests entirely on whether the author kept the handle.
//! - [`MintProvenance::DroppedScope`] — resolved to an explicit scope that had
//!   **already been dropped**, so the "declared, reviewable owner" the
//!   exclusion assumes was swept before the mint executed.
//!
//! A mint into a LIVE explicit scope still adds no row and never warns.
//!
//! # What is tracked
//!
//! Every mint into the default scope records its `#[track_caller]`
//! [`Location`]:
//!
//! - **Signals** — [`Signal::new`](crate::Signal::new) /
//!   [`Signal::new_shared_payload`](crate::Signal::new_shared_payload) **and a
//!   [`derived`](crate::derived)'s output cell**, resolved to the default scope
//!   or to an already-dropped one. LIVE-counted:
//!   incremented at mint, **decremented when the cell's last owning handle
//!   drops** (`SignalToken::drop`). A site whose count keeps climbing is one
//!   whose handles are being retained — the V2 shape of the leak.
//!
//!   A `derived` output cell counts because it *is* an owned cell: the handle
//!   `derived()` returns owns it (and its recompute), and losing track of that
//!   handle leaks exactly as losing track of a `Signal::new` handle does. Its
//!   row is attributed to the user's `derived(..)` call site — `derived` and
//!   `allocate_signal_cell` are both `#[track_caller]`, so the location
//!   forwards through both.
//! - **Effects** — [`root_effect`](crate::root_effect) /
//!   [`guarded_root_effect`](crate::guarded_root_effect), and any
//!   [`effect`](crate::effect) that resolves to the default scope (the rooted
//!   per-work-item bridge class, the shape of `openapp_widget`'s
//!   `persist_signal`). LIVE-counted like signals:
//!   incremented at registration, **decremented when the effect is disposed**
//!   (its [`EffectHandle`](crate::EffectHandle) dropped). The leak class this
//!   targets (`root_effect` / guard-less bridges / retained handles)
//!   never disposes, so it still climbs; an effect owned and dropped with its
//!   work item nets to zero (see [`MintKind::Effect`]; a dropped-scope effect
//!   row stays cumulative — it reports an ownership mistake).
//!
//!   An [`Event`](crate::Event)'s internal dispatcher is NOT recorded: it is
//!   homed in the root scope only so a dropped creation scope cannot sweep it,
//!   and the event owns its handle and disposes it with the event — a
//!   declared, reviewable owner.
//!
//! **Excluded** (owner declared at the mint site — never this diagnostic's
//! business): mints into an explicit `SignalScope` **that still exists**.
//! Those add no row and never warn. A mint into a scope that has already been
//! dropped is NOT excluded — see [`MintProvenance::DroppedScope`].
//!
//! # The once-per-site warning
//!
//! (A "site" is `(file, line, column, kind, provenance)`: one source line that
//! mints in a live-then-swept scope produces two rows, because the two carry
//! different diagnoses.)
//!
//! When one site's live count first crosses a threshold (default
//! [`DEFAULT_THRESHOLD`] = 100, overridable in tests via
//! `set_threshold_for_test`) the sentinel emits a **single loud warning** for
//! that site — on stderr and via the [`log`] facade (`log::warn!`, for an app
//! that installs a logger) — naming the `file:line` and the fix. Subsequent mints
//! at the same site do not re-warn (once-per-site), and — because the count is
//! now decrement-aware — a site that mints and reclaims never reaches the
//! threshold at all.
//!
//! # Zero release cost — the `debug_assertions` gate
//!
//! All tracking STATE and RECORDING logic is `#[cfg(debug_assertions)]`. In a
//! release build (`debug_assertions` off) the recording is compiled out
//! entirely: the `record_*` hooks do not exist, their call sites in
//! [`Signal::new`](crate::Signal::new) / [`effect`](crate::effect) are `#[cfg(debug_assertions)]`-gated, and the
//! public read/test surface below ([`site_table`], the `*_for_test` hooks)
//! compiles to inert stubs returning empty. This gate — rather than a Cargo
//! feature — keeps the sentinel available in every dev/test build with no
//! cross-crate feature plumbing, at literally zero release cost (the compiler
//! removes the thread-locals and every touch of them).

// All three are used ONLY by the `#[cfg(debug_assertions)]` recording hooks
// below (`record_signal_mint` / `note_signal_reclaimed` /
// `record_effect_registration` signatures); in a release build the recording is
// compiled out and `site_table()` touches none of them, so gate the imports to
// match — otherwise release emits `unused_imports`.
#[cfg(debug_assertions)]
use crate::graph::{ComputationKey, ScopeKey, SignalKey};

#[cfg(debug_assertions)]
use core::panic::Location;

/// The default per-site live-count threshold at which the once-per-site warning
/// fires. Overridable in tests via `set_threshold_for_test`.
pub const DEFAULT_THRESHOLD: usize = 100;

/// The kind of never-disposed (default-scope) registration a sentinel site
/// tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MintKind {
    /// A default-scope signal cell ([`Signal::new`](crate::Signal::new) /
    /// [`Signal::new_shared_payload`](crate::Signal::new_shared_payload), or a
    /// [`derived`](crate::derived) output cell, called outside any explicit
    /// scope).
    ///
    /// The per-site count is a true LIVE cell count: **incremented at mint and
    /// decremented when the cell's last owning handle drops.** Under the V2
    /// token model the handle owns the cell, so mint-and-drop churn nets to
    /// zero and only *retained* handles accumulate.
    Signal,
    /// A default-scope effect registration ([`root_effect`](crate::root_effect)
    /// / [`guarded_root_effect`](crate::guarded_root_effect), or a default-scope
    /// [`effect`](crate::effect)).
    ///
    /// The per-site count is a LIVE registration count: **incremented at
    /// registration and decremented when the effect is disposed** (its
    /// [`EffectHandle`](crate::EffectHandle) dropped). The leak class this
    /// targets — fire-and-forget / persisted bridges, retained handles — never
    /// disposes, so it accumulates; an effect owned and dropped with its work
    /// item nets to zero.
    ///
    /// A [`MintProvenance::DroppedScope`] effect row stays CUMULATIVE: it
    /// reports an ownership mistake each such registration commits (the mint
    /// ran against an owner already swept, and the guard-less
    /// [`effect`](crate::effect) then disposes it for want of one), which a
    /// later disposal does not undo.
    Effect,
}

/// **Why a mint has no reviewable owner** — the two provenances this sentinel
/// tracks.
///
/// The filter this module applies is "does the mint have a declared,
/// reviewable owner?", and there are exactly two ways for the answer to be no.
/// They are different bug reports and are reported separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MintProvenance {
    /// The mint resolved to the never-disposed thread-local **default scope**
    /// — it was made outside any explicit [`SignalScope`](crate::SignalScope).
    /// Its lifetime rests entirely on whether the author kept the handle.
    DefaultScope,
    /// The mint resolved to an explicit scope that **had already been
    /// dropped**. Reachable without misuse: a `derived` outlives its
    /// registering scope by design and its body's mints inherit that dead
    /// owner, and an effect may drop its own owning scope mid-body and keep
    /// running. Testing scope IDENTITY alone (`== default_scope`) made this —
    /// the one mint shape with no owner at all — the one shape the sentinel
    /// refused to look at.
    DroppedScope,
}

/// One row of the leak-sentinel "mints without a reviewable owner by site"
/// table — the data the DevTools signals pane renders. Returned by
/// [`site_table`].
#[derive(Debug, Clone)]
pub struct LeakSiteRow {
    /// Source file of the `#[track_caller]` mint site.
    pub file: &'static str,
    /// Source line of the mint site.
    pub line: u32,
    /// Source column of the mint site.
    pub column: u32,
    /// Whether this site mints signals or registers effects.
    pub kind: MintKind,
    /// Why this site has no reviewable owner — the default scope, or a scope
    /// that was already dropped. A single source line can produce BOTH rows
    /// (a body that runs once in a live scope and again after it was swept),
    /// so this is part of the row's identity.
    pub provenance: MintProvenance,
    /// Number of cells from this site whose last owning handle has NOT dropped
    /// (signals) / registrations not yet disposed (effects). See [`MintKind`].
    ///
    /// **This is a handle count, not an arena count.** Under the V2 token
    /// model a cell whose last handle has dropped is queued on the reclaim
    /// graveyard and is not disposed until the next
    /// [`flush`](crate::SignalRuntime::flush) /
    /// [`drain_graveyard`](crate::SignalRuntime::drain_graveyard); those cells
    /// have left `live_count` and are counted by [`Self::backlog_count`]
    /// instead. `live_count + backlog_count` is what reconciles with the arena
    /// (`signal_count`) — see the
    /// [module docs](self).
    pub live_count: usize,
    /// Number of cells from this site whose last handle has dropped but which
    /// the reclaim graveyard has **not disposed yet**. Always `0`
    /// for [`MintKind::Effect`] (effects have no cell and no graveyard hop),
    /// and `0` for every site immediately after a drain.
    pub backlog_count: usize,
    /// `true` once this site crossed the threshold and emitted its (single)
    /// warning.
    pub warned: bool,
}

/// Return a snapshot of the per-site "mints without a reviewable owner by
/// site" table, sorted by `(file, line, column, kind, provenance)` for stable
/// rendering.
///
/// `provenance` is part of the sort key because it is part of the row's
/// IDENTITY: one source line that mints in a live-then-swept scope
/// produces two rows — one [`MintProvenance::DefaultScope`], one
/// [`MintProvenance::DroppedScope`] — which are different bug reports. A
/// renderer that prints only `file:line` will show them as duplicates, so it
/// must print the provenance too.
///
/// A row survives its site's cells: once a site is seen it keeps a row, whose
/// `live_count` falls back to `0` when every cell it minted has been reclaimed.
/// (A zero row is a legitimate "this site is fine" reading, and dropping rows
/// would make the table flicker under churn.)
///
/// Available in every build; in a release build (`debug_assertions` off) the
/// tracking is compiled out, so this always returns an empty `Vec`.
#[must_use]
pub fn site_table() -> Vec<LeakSiteRow> {
    #[cfg(debug_assertions)]
    {
        imp::with_sites(|sites| {
            let mut rows: Vec<LeakSiteRow> = sites
                .iter()
                .map(|e| LeakSiteRow {
                    file: e.file,
                    line: e.line,
                    column: e.column,
                    kind: e.kind,
                    provenance: e.provenance,
                    live_count: e.live_count,
                    backlog_count: e.backlog_count,
                    warned: e.warned,
                })
                .collect();
            rows.sort_by(|a, b| {
                (a.file, a.line, a.column, a.kind as u8, a.provenance as u8).cmp(&(
                    b.file,
                    b.line,
                    b.column,
                    b.kind as u8,
                    b.provenance as u8,
                ))
            });
            rows
        })
    }
    #[cfg(not(debug_assertions))]
    {
        Vec::new()
    }
}

// ── Recording hooks (debug-only; called from `Signal::new` / `effect`) ──────

/// Record a signal mint of cell `key` at `caller`, resolved to `scope`. No-op
/// unless `scope` is the default scope or a scope that no longer exists.
/// Debug-only.
///
/// `key` is what makes the count LIVE rather than monotonic: it is filed in a
/// side map so [`note_signal_reclaimed`] can find this exact site again when
/// the cell's last owning handle drops.
#[cfg(debug_assertions)]
pub(crate) fn record_signal_mint(
    scope: ScopeKey,
    key: SignalKey,
    caller: &'static Location<'static>,
) {
    imp::record_signal(scope, key, caller);
}

/// The reclaim half of [`record_signal_mint`]: the last owning handle of `key`
/// has dropped, so decrement the site that minted it. No-op for a `key` this
/// sentinel never recorded (a scoped mint, or any cell minted before a
/// [`reset_for_test`]). Debug-only.
///
/// Touches ONLY this module's thread-locals — no graph borrow, no runtime
/// access — because it runs from `SignalToken::drop`, which by construction
/// must be safe to run inside a live graph borrow.
#[cfg(debug_assertions)]
pub(crate) fn note_signal_reclaimed(key: SignalKey) {
    imp::reclaim_signal(key);
}

/// The DISPOSAL half: `key`'s cell has been removed from the arena,
/// so it leaves the graveyard backlog [`note_signal_reclaimed`] put it on.
/// No-op for a `key` this sentinel never recorded. Debug-only.
///
/// Runs from `graph::remove_signal_cell_locked` — the crate's single
/// arena-removal point — under the graph borrow, and like
/// [`note_signal_reclaimed`] touches only this module's thread-locals.
#[cfg(debug_assertions)]
pub(crate) fn note_signal_disposed(key: SignalKey) {
    imp::dispose_signal(key);
}

/// Record the registration of effect `key` at `caller` owned by `scope`.
/// No-op unless `scope` is the never-disposed default scope or a scope that no
/// longer exists. Debug-only.
///
/// `key` makes the effect count LIVE: it is filed so [`note_effect_disposed`]
/// can find this site again when the effect is disposed.
#[cfg(debug_assertions)]
pub(crate) fn record_effect_registration(
    scope: ScopeKey,
    key: ComputationKey,
    caller: &'static Location<'static>,
) {
    imp::record(
        scope,
        caller,
        MintKind::Effect,
        Some(imp::BackLink::Effect(key)),
    );
}

/// The disposal half of [`record_effect_registration`]: computation `key` has
/// been removed from the graph, so decrement the site that registered it.
/// No-op for a key this sentinel never recorded (a scoped effect, a derived,
/// or anything registered before a [`reset_for_test`]). Debug-only.
///
/// Runs from the graph's computation-removal points UNDER the graph borrow,
/// so like [`note_signal_disposed`] it touches only this module's
/// thread-locals.
#[cfg(debug_assertions)]
pub(crate) fn note_effect_disposed(key: ComputationKey) {
    imp::dispose_effect(key);
}

// ── Test-support surface (never enters the release API) ─────────────────────

/// Reset ALL sentinel state (site table, capture buffer, threshold) to
/// defaults. Test-support only. The sentinel's thread-local state accumulates
/// across `#[test]` fns that share a worker thread, so witnesses call this
/// first for determinism. In a release build this is an inert stub.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_for_test() {
    #[cfg(debug_assertions)]
    imp::reset();
}

/// Override the once-per-site warning threshold (default [`DEFAULT_THRESHOLD`]).
/// Test-support only; inert in a release build.
#[cfg(any(test, feature = "__test-support"))]
pub fn set_threshold_for_test(threshold: usize) {
    #[cfg(debug_assertions)]
    imp::set_threshold(threshold);
    #[cfg(not(debug_assertions))]
    let _ = threshold;
}

/// Begin capturing emitted warnings into an in-memory buffer (in ADDITION to
/// the `log::warn!` loud channel) so a witness can assert on them. Test-support
/// only; inert in a release build. Drain with [`take_captured_warnings_for_test`].
#[cfg(any(test, feature = "__test-support"))]
pub fn begin_capture_for_test() {
    #[cfg(debug_assertions)]
    imp::begin_capture();
}

/// Drain and return the warnings captured since [`begin_capture_for_test`].
/// Test-support only; in a release build (tracking compiled out) this always
/// returns an empty `Vec` — the compile-parity witness.
#[cfg(any(test, feature = "__test-support"))]
#[must_use]
pub fn take_captured_warnings_for_test() -> Vec<String> {
    #[cfg(debug_assertions)]
    {
        imp::take_captured()
    }
    #[cfg(not(debug_assertions))]
    {
        Vec::new()
    }
}

// ── Debug-only implementation ───────────────────────────────────────────────

#[cfg(debug_assertions)]
mod imp {
    use super::{MintKind, MintProvenance, DEFAULT_THRESHOLD};
    use crate::graph::{ComputationKey, ScopeKey, SignalKey};
    use crate::runtime::with_runtime;
    use core::panic::Location;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    /// One tracked site's mutable entry. Keyed (in the `SITES` vec) by
    /// `(file ptr, line, column, kind)`; `&'static str` identity is stable
    /// per source site.
    pub(super) struct SiteEntry {
        pub(super) file: &'static str,
        pub(super) line: u32,
        pub(super) column: u32,
        pub(super) kind: MintKind,
        pub(super) provenance: MintProvenance,
        pub(super) live_count: usize,
        pub(super) backlog_count: usize,
        pub(super) warned: bool,
    }

    thread_local! {
        /// The site table itself: one [`SiteEntry`] per recorded `file:line ×
        /// kind × provenance`, in first-mint order. APPEND-ONLY within a run —
        /// every other map here holds indices into it — and cleared only by
        /// [`reset`].
        static SITES: RefCell<Vec<SiteEntry>> = const { RefCell::new(Vec::new()) };
        /// Live-count at which a site emits its once-per-site warning.
        /// [`DEFAULT_THRESHOLD`] in every ordinary build; witnesses lower it
        /// through [`set_threshold`] so a test need not mint dozens of cells.
        static THRESHOLD: Cell<usize> = const { Cell::new(DEFAULT_THRESHOLD) };
        /// When `Some`, warnings are ALSO appended here instead of only going
        /// to `log::warn!` — the only way a witness can assert on text the
        /// `log` facade would otherwise swallow. Armed by [`begin_capture`].
        static CAPTURE: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
        /// The mint-site back-link that makes the signal count LIVE rather than
        /// monotonic: `SignalKey -> index into SITES`. Populated for a mint the
        /// sentinel actually recorded (default scope only), consumed and removed
        /// by `reclaim_signal` when that cell's last owning handle drops.
        ///
        /// Indices stay valid because `SITES` only ever grows *within* a
        /// generation: entries are appended, never removed or reordered. The one
        /// event that invalidates them — `reset()` — clears this map in the same
        /// breath, so a stale key can only miss (a no-op), never decrement the
        /// wrong row.
        ///
        /// Bounded by the number of LIVE default-scope cells, since every insert
        /// is paired with the removal its owning token's `Drop` performs.
        static SITE_OF_KEY: RefCell<HashMap<SignalKey, usize>> =
            RefCell::new(HashMap::new());

        /// **The graveyard backlog back-link.** A key moves here
        /// from [`SITE_OF_KEY`] when its last owning HANDLE drops, and leaves
        /// when the cell is actually removed from the arena. It is what lets
        /// [`SiteEntry::backlog_count`] name the one growth channel the V2
        /// token model created — cells with no owner left that the graveyard
        /// has not disposed yet — which the handle-keyed `live_count`, by
        /// construction, cannot see.
        ///
        /// Same index-validity argument as [`SITE_OF_KEY`], and cleared by the
        /// same `reset()`.
        static BACKLOG_OF_KEY: RefCell<HashMap<SignalKey, usize>> =
            RefCell::new(HashMap::new());

        /// The effect counterpart of [`SITE_OF_KEY`]: `ComputationKey ->
        /// index into SITES` for a registration the sentinel recorded,
        /// consumed by `dispose_effect` when the effect is removed from the
        /// graph — what makes the effect count LIVE. Same index-validity
        /// argument, cleared by the same `reset()`; bounded by the number of
        /// live recorded effects.
        static EFFECT_SITE_OF_KEY: RefCell<HashMap<ComputationKey, usize>> =
            RefCell::new(HashMap::new());
    }

    /// The registration a recorded row decrements later.
    pub(super) enum BackLink {
        /// A signal cell: decremented when its last owning handle drops.
        Signal(SignalKey),
        /// An effect: decremented when it is disposed.
        Effect(ComputationKey),
    }

    /// Run `f` over the site table under its borrow. The table is never handed
    /// out by value: `f` sees the live rows, and the borrow ends with the call.
    pub(super) fn with_sites<R>(f: impl FnOnce(&[SiteEntry]) -> R) -> R {
        // The thread-local is named only in the non-generic fn below
        // (tests/misc_12/conf_tls_outside_hot_patches.rs).
        let mut f = Some(f);
        let mut out = None;
        with_sites_dyn(&mut |sites| {
            out = Some((Option::take(&mut f)
                .expect("with_sites_dyn runs its closure once"))(
                sites
            ))
        });
        out.expect("with_sites_dyn ran its closure")
    }

    /// [`with_sites`]'s body: the one place the site table is named.
    #[cfg_attr(debug_assertions, inline(never))]
    fn with_sites_dyn(f: &mut dyn FnMut(&[SiteEntry])) {
        SITES.with(|s| f(&s.borrow()));
    }

    // These four helpers back the `*_for_test` public surface only; gate them to
    // their callers so a plain debug build (no `test`/`__test-support`) does not
    // emit `dead_code`. (`record` / `with_sites` — the production hooks — stay
    // ungated.)
    /// Clear the whole sentinel: table, both key maps, threshold and capture
    /// buffer. The sentinel is thread-local and `#[test]` bodies share one
    /// worker thread, so witnesses call this first for determinism.
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn reset() {
        SITES.with(|s| s.borrow_mut().clear());
        // In lockstep with SITES — the map holds indices INTO it, so clearing
        // one without the other would let a surviving handle's later drop
        // decrement whichever unrelated row landed at that index next.
        SITE_OF_KEY.with(|m| m.borrow_mut().clear());
        BACKLOG_OF_KEY.with(|m| m.borrow_mut().clear());
        EFFECT_SITE_OF_KEY.with(|m| m.borrow_mut().clear());
        THRESHOLD.with(|t| t.set(DEFAULT_THRESHOLD));
        CAPTURE.with(|c| *c.borrow_mut() = None);
    }

    /// Set the live-count warning threshold for the rest of this thread's
    /// run. Witnesses lower it so a test need not mint [`DEFAULT_THRESHOLD`]
    /// cells to reach the warning it is asserting on.
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn set_threshold(threshold: usize) {
        THRESHOLD.with(|t| t.set(threshold));
    }

    /// Start buffering warning text in [`CAPTURE`] as well as emitting it, so
    /// a witness can assert on wording the `log` facade would swallow.
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn begin_capture() {
        CAPTURE.with(|c| *c.borrow_mut() = Some(Vec::new()));
    }

    /// Take everything buffered since [`begin_capture`], leaving the buffer
    /// armed but empty. Empty when capture was never armed.
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn take_captured() -> Vec<String> {
        CAPTURE.with(|c| {
            c.borrow_mut()
                .as_mut()
                .map(std::mem::take)
                .unwrap_or_default()
        })
    }

    /// Signal-mint entry point: `record` plus the `key -> site` back-link that
    /// [`reclaim_signal`] needs to decrement this site later.
    pub(super) fn record_signal(
        scope: ScopeKey,
        key: SignalKey,
        caller: &'static Location<'static>,
    ) {
        record(scope, caller, MintKind::Signal, Some(BackLink::Signal(key)));
    }

    /// The reclaim half: the last owning handle of `key` dropped. Decrement the
    /// site that minted it, if this sentinel recorded that mint.
    ///
    /// Runs from `SignalToken::drop`, which may execute inside a live graph
    /// borrow — so this touches ONLY the two thread-locals below and takes no
    /// graph or runtime borrow. `try_with` guards thread teardown, mirroring
    /// `SignalToken::drop`'s own graveyard push: at process exit the TLS may
    /// already be destroyed, and a diagnostic count nobody will read again is
    /// correctly dropped on the floor.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn reclaim_signal(key: SignalKey) {
        let idx = match SITE_OF_KEY.try_with(|m| m.borrow_mut().remove(&key)) {
            Ok(Some(idx)) => idx,
            // Not ours: a scoped mint, a cell minted before a
            // `reset_for_test`, or TLS already torn down.
            Ok(None) | Err(_) => return,
        };
        let _ = SITES.try_with(|s| {
            if let Some(entry) = s.borrow_mut().get_mut(idx) {
                // `saturating_sub` rather than `-= 1`: the invariant (one
                // insert per mint, one removal per token drop) says this cannot
                // underflow, but a diagnostic must never be the thing that
                // panics a correct program.
                entry.live_count = entry.live_count.saturating_sub(1);
                // W5-BH-5: the cell is NOT gone — it is queued on the reclaim
                // graveyard and still occupies the arena until the next drain.
                // The handle count sheds it here; the backlog column picks it
                // up, so the two together still reconcile with
                // `SignalRuntime::signal_count`.
                entry.backlog_count += 1;
            }
        });
        let _ = BACKLOG_OF_KEY.try_with(|m| m.borrow_mut().insert(key, idx));
    }

    /// The disposal half: `key`'s cell has actually been removed
    /// from the arena, so it leaves the graveyard backlog.
    ///
    /// Runs from `graph::remove_signal_cell_locked` — the single arena-removal
    /// point — WHILE the graph borrow is held, so like [`reclaim_signal`] this
    /// touches only this module's thread-locals.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn dispose_signal(key: SignalKey) {
        let idx = match BACKLOG_OF_KEY.try_with(|m| m.borrow_mut().remove(&key)) {
            Ok(Some(idx)) => idx,
            // Not ours, or a cell disposed without its token ever dropping
            // (nothing does that today) — either way there is nothing to shed.
            Ok(None) | Err(_) => return,
        };
        let _ = SITES.try_with(|s| {
            if let Some(entry) = s.borrow_mut().get_mut(idx) {
                entry.backlog_count = entry.backlog_count.saturating_sub(1);
            }
        });
    }

    /// The effect disposal half: effect `key` left the graph, so
    /// decrement the site that registered it, if this sentinel recorded it.
    /// Runs under the graph borrow — touches only this module's thread-locals,
    /// and `try_with` guards thread teardown like [`reclaim_signal`].
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn dispose_effect(key: ComputationKey) {
        let idx = match EFFECT_SITE_OF_KEY.try_with(|m| m.borrow_mut().remove(&key)) {
            Ok(Some(idx)) => idx,
            Ok(None) | Err(_) => return,
        };
        let _ = SITES.try_with(|s| {
            if let Some(entry) = s.borrow_mut().get_mut(idx) {
                entry.live_count = entry.live_count.saturating_sub(1);
            }
        });
    }

    /// The core recording path. Runs on every default-scope mint in a debug
    /// build; a no-op (early return) for a mint with a declared scope owner.
    ///
    /// `back_link` names the registration (a signal cell or an effect) so the
    /// count can be decremented when it is reclaimed / disposed — both kinds
    /// are LIVE counts (see [`MintKind`]).
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn record(
        scope: ScopeKey,
        caller: &'static Location<'static>,
        kind: MintKind,
        back_link: Option<BackLink>,
    ) {
        // **W5-DU — the filter tests EXISTENCE, not only identity.**
        //
        // This diagnostic's business is a mint with no declared, reviewable
        // owner. It used to ask only "is `scope` the default scope?" and
        // return early otherwise, on the stated premise that "a mint inside an
        // explicit user scope has a declared owner". That premise is false for
        // exactly one shape, and it is the worst one: a mint whose resolved
        // scope was ALREADY DROPPED when it ran. Testing identity made the one
        // mint with no owner at all the one mint the sentinel skipped.
        //
        // Both reads run AFTER the mint's own graph borrow released (every
        // call site is documented to be outside it), and they are taken
        // sequentially, so neither nests inside the other.
        let provenance = {
            let is_default = with_runtime(|rt| *rt.default_scope.borrow() == Some(scope));
            if is_default {
                Some(MintProvenance::DefaultScope)
            } else {
                let scope_exists =
                    with_runtime(|rt| rt.graph().borrow().scopes.contains_key(scope));
                if scope_exists {
                    None
                } else {
                    Some(MintProvenance::DroppedScope)
                }
            }
        };
        let Some(provenance) = provenance else {
            return;
        };

        let threshold = THRESHOLD.with(Cell::get);

        // Update the site entry and decide whether THIS mint crosses the
        // threshold — all inside the SITES borrow. Build the warning message
        // but DEFER the emit (log::warn! + capture push) until the borrow drops,
        // so nothing re-enters SITES.
        let (idx, warning): (usize, Option<String>) = SITES.with(|s| {
            let mut sites = s.borrow_mut();
            let existing = sites.iter().position(|e| {
                e.line == caller.line()
                    && e.column == caller.column()
                    && e.kind == kind
                    && e.provenance == provenance
                    && std::ptr::eq(e.file.as_ptr(), caller.file().as_ptr())
            });
            let idx = match existing {
                Some(i) => i,
                None => {
                    sites.push(SiteEntry {
                        file: caller.file(),
                        line: caller.line(),
                        column: caller.column(),
                        kind,
                        provenance,
                        live_count: 0,
                        backlog_count: 0,
                        warned: false,
                    });
                    sites.len() - 1
                }
            };
            let entry = &mut sites[idx];
            entry.live_count += 1;
            let warning = if entry.live_count >= threshold && !entry.warned {
                entry.warned = true;
                Some(format_warning(
                    entry.file,
                    entry.line,
                    entry.live_count,
                    kind,
                    provenance,
                ))
            } else {
                None
            };
            (idx, warning)
        });

        // File the back-link only AFTER the SITES borrow released (separate
        // thread-local, but keep the borrows strictly non-overlapping so no
        // future edit can nest them).
        match back_link {
            Some(BackLink::Signal(key)) => {
                SITE_OF_KEY.with(|m| m.borrow_mut().insert(key, idx));
            }
            // A DROPPED-scope effect row stays cumulative: it reports an
            // ownership mistake the mint itself commits (the guard-less
            // `effect` then disposes it for want of an owner), so its disposal does
            // not undo the finding. Only the default-scope row is a live count.
            Some(BackLink::Effect(key)) if provenance == MintProvenance::DefaultScope => {
                EFFECT_SITE_OF_KEY.with(|m| m.borrow_mut().insert(key, idx));
            }
            Some(BackLink::Effect(_)) => {}
            None => {}
        }

        if let Some(msg) = warning {
            log::warn!("{msg}");
            // The framework installs no `log` backend: stderr is the channel a
            // developer sees without one (the warning is already once per site).
            eprintln!("[openapp] signals: {msg}");
            CAPTURE.with(|c| {
                if let Some(buf) = c.borrow_mut().as_mut() {
                    buf.push(msg);
                }
            });
        }
    }

    /// The once-per-site warning text for a site that crossed the threshold.
    ///
    /// Separated from the recording path so the wording is one function rather
    /// than an inline `format!` at each provenance: a dropped-scope mint and a
    /// default-scope mint are different bug reports and each gets its own
    /// sentence and its own fix instruction.
    fn format_warning(
        file: &str,
        line: u32,
        count: usize,
        kind: MintKind,
        provenance: MintProvenance,
    ) -> String {
        // A dropped-scope mint is a DIFFERENT bug report from a default-scope
        // one — "registered into a scope that had already been dropped" names
        // an ownership mistake, not a retained-handle one — so it gets its own
        // text rather than being folded into the default-scope wording.
        if provenance == MintProvenance::DroppedScope {
            let what = match kind {
                MintKind::Signal => "signal cells",
                MintKind::Effect => "effect registrations",
            };
            return format!(
                "openapp-signals leak sentinel: {file}:{line} has produced {count} \
                 {what} whose owning SignalScope had ALREADY BEEN DROPPED when the \
                 mint ran (threshold crossed). This happens when a computation \
                 outlives its registering scope — a `derived` (which does so by \
                 design) minting from its body, or an effect that drops the scope \
                 owning it and then registers a follow-up. Such a mint has no \
                 declared owner at all: a guard-less effect() has nothing to hand \
                 ownership to and is therefore disposed instead of leaked. Fix: give the mint a live owner — wrap it \
                 in `SignalScope::run` on a scope that outlives it (the rebuild \
                 idiom is to build the replacement INSIDE a fresh scope), or use \
                 root_effect for a deliberately app-lifetime effect."
            );
        }
        let (noun, diagnosis, fix) = match kind {
            MintKind::Signal => (
                "LIVE default-scope signal cells",
                "these cells are live because something is still HOLDING a handle \
                 to each one — the count is decremented as handles drop, so pure \
                 mint/drop churn never reaches this threshold",
                "find the container that accumulates the handles and drop them \
                 with the work item they belong to; if the holder is a long-lived \
                 registry or a back-reference that must not extend a cell's \
                 lifetime, store Signal::downgrade(&s) (WeakSignal) instead. \
                 Per-work-item state can also be minted inside a SignalScope so \
                 the owner is declared at the mint site",
            ),
            MintKind::Effect => (
                "LIVE default-scope effect registrations",
                "an effect registered against the default scope is never swept; \
                 these are live because nothing has disposed them — the count \
                 falls as their EffectHandles drop, so effects owned and \
                 dropped with their work item never reach this threshold",
                "per-work-item effects should be scoped (plain effect() inside a \
                 SignalScope, which is swept on drop) or held by a guarded_effect() guard \
                 dropped with the work item — not root_effect",
            ),
        };
        format!(
            "openapp-signals leak sentinel: {file}:{line} has accumulated {count} \
             {noun} from a single call site (threshold crossed). {diagnosis}. Fix: \
             {fix}."
        )
    }

    #[cfg(all(test, debug_assertions))]
    #[test]
    /// Contaminate, reset and observe this owner's actual registered state.
    fn w606_registered_sentinel_slots_restore_actual_values() {
        openapp_test_worker::on_main(|| {
            let mut registry = openapp_test_worker::reset_registry::Registry::new();

            let signal = crate::Signal::new(17u32);
            let key = signal.key();
            let site = std::panic::Location::caller();
            SITES.with(|c| {
                c.borrow_mut().push(SiteEntry {
                    file: site.file(),
                    line: site.line(),
                    column: site.column(),
                    kind: MintKind::Signal,
                    provenance: MintProvenance::DefaultScope,
                    live_count: 1,
                    backlog_count: 1,
                    warned: true,
                });
            });
            SITE_OF_KEY.with(|c| {
                c.borrow_mut().insert(key, 0);
            });
            BACKLOG_OF_KEY.with(|c| {
                c.borrow_mut().insert(key, 0);
            });
            THRESHOLD.with(|c| c.set(17));
            CAPTURE.with(|c| *c.borrow_mut() = Some(vec!["fixture".into()]));
            openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
                .unwrap();
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .unwrap();
            assert!(SITES.with(|c| c.borrow().is_empty()));
            assert!(SITE_OF_KEY.with(|c| c.borrow().is_empty()));
            assert!(BACKLOG_OF_KEY.with(|c| c.borrow().is_empty()));
            assert_eq!(THRESHOLD.with(|c| c.get()), DEFAULT_THRESHOLD);
            assert!(CAPTURE.with(|c| c.borrow().is_none()));
        });
    }
}

#[cfg(any(test, feature = "__test-support"))]
/// Declare this owner's actual reset slots for the composed registry.
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_signals::leak_sentinel",
        Affinity::OwnerThread,
        &[
            "openapp_signals::leak_sentinel::imp::SITES",
            "openapp_signals::leak_sentinel::imp::SITE_OF_KEY",
            "openapp_signals::leak_sentinel::imp::BACKLOG_OF_KEY",
            "openapp_signals::leak_sentinel::imp::EFFECT_SITE_OF_KEY",
            "openapp_signals::leak_sentinel::imp::THRESHOLD",
            "openapp_signals::leak_sentinel::imp::CAPTURE",
        ],
        reset_for_test,
    ))
}
