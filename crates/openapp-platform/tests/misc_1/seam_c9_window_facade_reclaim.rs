//! **C-9 (AMENDMENTS A3)** — window facades → `SharedDisposableSignal`-backed
//! refcounted handles (zero-leak). Witnesses W9-1 … W9-4.
//!
//! ## The leak these witnesses close
//!
//! Today (`window_size_registry` / `ime_registry`) a per-window facade is a
//! bare `Signal::new(..)` allocated in the never-disposed DEFAULT scope. Opening
//! then closing a window mints one facade cell per registry and NEVER reclaims
//! it — `unregister_window` parks the value at identity but leaves the cell
//! live forever. A real window carries TWO facades (size + IME), so each
//! open/close cycle leaks **+2** signal cells, unbounded for the process life.
//!
//! The C-9 refactor backs each facade with a `SharedDisposableSignal`: the
//! registry holds ONE guard clone, `window_size_for` / `ime_state_for` hand out
//! a `Clone`-not-`Copy` wrapper handle whose reads keep the cell alive, and
//! `unregister_window` parks the identity value BEFORE dropping the registry
//! clone — so the cell reclaims when the LAST stashed handle drops. Memory now
//! exactly tracks reachability: zero unreachable cells.
//!
//! ## Band-aid immunity
//!
//! * **W9-1** pins the leak axis directly: N open/close cycles with NO stashed
//!   handles must leave `SignalRuntime::signal_count` FLAT. Today it grows +2N.
//! * **W9-2** pins the reclaim + ledger-#5 parked-value contract together: a
//!   handle stashed while the window was alive reads the PARKED identity value
//!   after close (no panic, no stale size, no other window's data), and dropping
//!   the last stashed handle returns the count to baseline. A fix that leaked
//!   the cell (never reclaimed) fails the count-return; a fix that disposed the
//!   cell at unregister (ignoring live stashes) would panic the parked read.
//! * **W9-3** guards that the live-window mirror-write behaviour is unchanged
//!   (resize propagates through the handle).
//! * **W9-4** guards cross-window independence (no shared/global cell).
//!
//! Gated `#![cfg(feature = "__test-support")]` for `SignalRuntime::signal_count`
//! (`openapp-signals` __test-support), mirroring
//! `seam_fix61_ime_state_fallback_no_leak.rs`.

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::ime::ImeState;
use openapp_platform::ime_registry as ime_reg;
use openapp_platform::window::WindowId;
use openapp_platform::window_size_registry as size_reg;
use openapp_signals::{Signal, SignalRuntime};

// ── Singleton worker thread (signals pin to the first-touching thread) ──

use openapp_test_worker::on_main;

fn id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero raw window id"))
}

fn sz(w: f32, h: f32) -> Size {
    Size {
        width: w,
        height: h,
    }
}

fn composing() -> ImeState {
    ImeState::Composing {
        preedit_text: "あ".to_string(),
        cursor_range: (0, 3),
    }
}

const SOAK_CYCLES: usize = 200;

/// **W9-1 — open/close soak with NO stashes → `signal_count` FLAT.**
///
/// Each cycle registers BOTH the size and IME facade for a window, mirror-writes
/// a value, then unregisters both. With no handle stashed across the close, the
/// facade cell for each registry must reclaim on unregister, leaving the live
/// signal-cell count unchanged across all cycles.
///
/// Under V2 ownership the facade cell's last handle drop at unregister queues
/// it on the GRAVEYARD; `signal_count()` shrinks only at a drain, so every
/// count comparison below drains first (the house pattern for deterministic
/// counts — see ARCH §4.3).
#[test]
fn w9_1_open_close_soak_no_stash_signal_count_flat() {
    on_main(|| {
        // Reused runtime-side seed signals (register only PEEKs them to seed the
        // facade — it never stores them). Allocated ONCE before the baseline so
        // they don't perturb the per-cycle delta.
        let seed_size: Signal<Size> = Signal::new(Size::default());
        let seed_ime: Signal<ImeState> = Signal::new(ImeState::Idle);

        // Prime one full cycle so any one-time lazy allocation (shared anchor
        // scope, etc.) settles before we baseline.
        {
            let wid = id(0xC9_0001);
            size_reg::register_window(wid, seed_size.clone());
            ime_reg::register_window(wid, seed_ime.clone());
            size_reg::write_size(wid, sz(640.0, 480.0));
            ime_reg::write_state(wid, composing());
            size_reg::unregister_window(wid);
            ime_reg::unregister_window(wid);
        }
        SignalRuntime::drain_graveyard();

        let baseline = SignalRuntime::signal_count();

        for n in 0..SOAK_CYCLES {
            let wid = id(0xC9_0100 + n as u64);
            size_reg::register_window(wid, seed_size.clone());
            ime_reg::register_window(wid, seed_ime.clone());
            size_reg::write_size(wid, sz(1280.0, 720.0));
            ime_reg::write_state(wid, composing());
            size_reg::unregister_window(wid);
            ime_reg::unregister_window(wid);
        }

        SignalRuntime::drain_graveyard();
        let after = SignalRuntime::signal_count();
        assert_eq!(
            after,
            baseline,
            "W9-1: {SOAK_CYCLES} open/close cycles with NO stashed handles leaked \
             {} signal cells (baseline {baseline} -> {after}). Each window \
             open/close must reclaim BOTH facade cells (size + IME) — the \
             default-scope facade leaks +2 per cycle.",
            after.saturating_sub(baseline),
        );
    });
}

/// **W9-2 — stashed handle reads the PARKED identity after close (no panic),
/// and dropping the last stash reclaims the cell.**
///
/// Stash a handle from `window_size_for` / `ime_state_for` while the window is
/// alive, drive a real value through it, close the window, then read: the read
/// observes the parked identity value (`Size::default()` / `ImeState::Idle`),
/// never panics, never another window's data. Dropping the stash returns the
/// live signal-cell count to the pre-open baseline.
///
/// Under V2 the stash is a co-owner: the cell survives close exactly as long
/// as the stash lives, and reclaims at the drain after the last drop. Counts
/// drain first, per the deterministic-count pattern.
#[test]
fn w9_2_stashed_handle_parked_read_then_reclaims_on_drop() {
    on_main(|| {
        let seed_size: Signal<Size> = Signal::new(Size::default());

        // Prime so lazy allocations settle.
        {
            let wid = id(0xC9_0201);
            size_reg::register_window(wid, seed_size.clone());
            size_reg::unregister_window(wid);
        }
        SignalRuntime::drain_graveyard();

        let baseline = SignalRuntime::signal_count();

        let wid = id(0xC9_0202);
        // Clone, not move: the test holds the seed to the end so the baseline
        // arithmetic below never absorbs the seed cell's own reclamation.
        size_reg::register_window(wid, seed_size.clone());
        let stash = size_reg::window_size_for(wid);

        // Live read observes a real mirror-write.
        size_reg::write_size(wid, sz(1024.0, 768.0));
        assert_eq!(
            stash.peek(),
            sz(1024.0, 768.0),
            "W9-2: a live stashed handle must observe the mirror-write."
        );

        // Close the window: park identity THEN drop the registry clone.
        size_reg::unregister_window(wid);

        // Ledger #5: the stashed handle reads the PARKED identity — never a
        // panic, never the last live size.
        assert_eq!(
            stash.peek(),
            Size::default(),
            "W9-2: after close, a stashed handle must read the parked identity \
             value (Size::default()), never the stale last size, never panic."
        );

        // The cell is still alive (the stash holds the last guard clone).
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "W9-2: while a stashed handle is alive after close, its facade cell \
             is retained (memory tracks reachability)."
        );

        // Dropping the last stash reclaims the cell at the next drain.
        drop(stash);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "W9-2: dropping the last stashed handle must reclaim the facade cell \
             (count back to the pre-open baseline)."
        );
    });
}

/// **W9-2b — IME twin of W9-2.**
#[test]
fn w9_2b_ime_stashed_handle_parked_read_then_reclaims_on_drop() {
    on_main(|| {
        let seed_ime: Signal<ImeState> = Signal::new(ImeState::Idle);

        // Prime.
        {
            let wid = id(0xC9_0211);
            ime_reg::register_window(wid, seed_ime.clone());
            ime_reg::unregister_window(wid);
        }
        SignalRuntime::drain_graveyard();

        let baseline = SignalRuntime::signal_count();

        let wid = id(0xC9_0212);
        ime_reg::register_window(wid, seed_ime.clone());
        let stash = ime_reg::ime_state_for(wid);

        ime_reg::write_state(wid, composing());
        assert!(
            matches!(stash.peek(), ImeState::Composing { .. }),
            "W9-2b: a live stashed IME handle must observe the transition."
        );

        ime_reg::unregister_window(wid);
        assert!(
            matches!(stash.peek(), ImeState::Idle),
            "W9-2b: after close, a stashed IME handle reads the parked Idle \
             identity, never mid-composition, never panic."
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "W9-2b: the facade cell is retained while the stash is alive."
        );

        drop(stash);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "W9-2b: dropping the last stashed IME handle reclaims the cell."
        );
    });
}

/// **W9-3 — live-window mirror-write behaviour unchanged (resize propagates).**
#[test]
fn w9_3_live_window_mirror_write_propagates() {
    on_main(|| {
        let seed_size: Signal<Size> = Signal::new(Size::default());
        let wid = id(0xC9_0301);
        size_reg::register_window(wid, seed_size);

        size_reg::write_size(wid, sz(800.0, 600.0));
        assert_eq!(
            size_reg::window_size_for(wid).peek(),
            sz(800.0, 600.0),
            "W9-3: a mirror-write to a live window must propagate to the handle."
        );

        size_reg::write_size(wid, sz(1440.0, 900.0));
        assert_eq!(
            size_reg::window_size_for(wid).peek(),
            sz(1440.0, 900.0),
            "W9-3: a second mirror-write must propagate too."
        );

        size_reg::unregister_window(wid);
    });
}

/// **W9-4 — two concurrent windows stay independent (no shared/global cell).**
#[test]
fn w9_4_two_windows_independent() {
    on_main(|| {
        let seed_size: Signal<Size> = Signal::new(Size::default());
        let a = id(0xC9_04_0A);
        let b = id(0xC9_04_0B);
        size_reg::register_window(a, seed_size.clone());
        size_reg::register_window(b, seed_size);

        size_reg::write_size(a, sz(500.0, 400.0));
        size_reg::write_size(b, sz(1000.0, 800.0));

        assert_eq!(
            size_reg::window_size_for(a).peek(),
            sz(500.0, 400.0),
            "W9-4: window A carries its own size."
        );
        assert_eq!(
            size_reg::window_size_for(b).peek(),
            sz(1000.0, 800.0),
            "W9-4: window B carries its own size — resizing A must not bleed."
        );

        // Closing A must not perturb B's value.
        size_reg::unregister_window(a);
        assert_eq!(
            size_reg::window_size_for(b).peek(),
            sz(1000.0, 800.0),
            "W9-4: closing window A must not change window B's size."
        );

        size_reg::unregister_window(b);
    });
}
