//! HARD-RED truth-bomb witnesses (house policy; precedent commit `4e72d7bb`
//! and `crates/openapp-platform/tests/misc_4/spec_red_arch_s11_platform_2.rs`) for
//! **ledger entry #5** of the "Untestable-band inspection ledger" in
//! `docs/openapp-platform-deficiency.md`:
//!
//! > **Stashed `ime_state()`/find-bar `Signal` handles panic after window
//! > close** — cells live in the per-window Runtime's SignalScope; scope
//! > drop removes them; `Signal::get` panics `invalid SlotMap key`
//! > (contradicts the "never panic on a stale handle" doc at
//! > `window.rs:787`).
//!
//! These tests are **deliberately un-`#[ignore]`'d and RED today**. They
//! assert the DOCUMENTED contract; only the real production fix greens them.
//! Do NOT weaken the asserts, `#[ignore]` them, or delete the doc sentences
//! they cite — that is a band-aid, not a fix (AP#18 class).
//!
//! # Mechanism (re-verified 2026-06-12 against the cited sources)
//!
//! 1. `openapp_widget::Runtime::new` (`runtime.rs:975-993`) allocates the
//!    per-window find-bar `visible`/`search_text` signals AND the
//!    `ime_state` signal INSIDE the runtime's owned `SignalScope`
//!    (`scope.run(...)`), then registers clones with the platform-side
//!    thread-local registries (`find_bar::register_find_bar_state`,
//!    `ime_registry::register_window`).
//! 2. `WindowHandle::ime_state()` (`window.rs:849`) and
//!    `WindowHandle::find_bar().visible_signal()/search_text_signal()`
//!    (`window.rs:788`, `find_bar.rs:301-333`) hand user code clones of
//!    those scope-owned cells. The rustdoc invites STASHING them (the
//!    `window.rs` example builds a long-lived `derived` label from one).
//! 3. Window close drops the per-window `Runtime`; `Runtime::drop`
//!    (`runtime.rs:7493+`) unregisters the registry entries, then the
//!    `SignalScope` drops and **removes the signal cells from the global
//!    slotmap** (`openapp-signals/src/scope.rs:135-141`).
//! 4. Any read through a stashed handle now panics: `Signal::get`
//!    (`signal.rs:197`) trips the debug_assert "Signal::get on a signal
//!    whose owning scope was already dropped" in debug builds and the
//!    slotmap `Index` panic `invalid SlotMap key used` in release;
//!    `Signal::peek` (`signal.rs:234`) has no scope guard and hits the raw
//!    slotmap panic in BOTH profiles.
//!
//! # The documented contract these tests assert
//!
//! * `window.rs:787` (`WindowHandle::find_bar` rustdoc): "Outstanding
//!   controllers gracefully no-op when the bound runtime has dropped —
//!   **operations never panic on a stale handle**."
//! * `ime_registry.rs:33-36` (module rustdoc): "dropping the runtime
//!   disposes the cell, after which any outstanding
//!   `WindowHandle::ime_state` reads **gracefully fall back via the
//!   unregister path**" — i.e. observe `ImeState::Idle`, never panic.
//!
//! # Witness shape: BEHAVIORAL RED (ladder rung 1)
//!
//! The bug is fully reachable headless: the registries are thread-locals
//! resolved per-call, so a `__test-support`-minted `WindowHandle` (no OS
//! window, no winit) exercises the GENUINE production resolution path
//! (`window_ime_state_for` / `FIND_BAR_STATES`) against a genuine
//! `openapp_widget::Runtime`. Abstraction distance from a real window
//! close: only the OS shell is absent — the panicking object (a stashed
//! scope-owned `Signal` clone) and the disposing event (`Runtime` drop)
//! are the exact production ones.
//!
//! # Thread discipline
//!
//! `openapp-signals` pins its runtime to the FIRST-touching thread via an
//! unresettable `OnceLock`, so every signal touch in this binary routes
//! through ONE singleton worker thread (`on_main`, the house pattern from
//! `seam_xwindow_signal_window_scoped_isolation.rs`). Each test uses a
//! distinct `WindowId` so the shared thread-local registries never
//! cross-talk.
//!
//! # Pre-drop binding proof (false-green guard)
//!
//! Each test FIRST proves the stashed handle is bound to the runtime's
//! scope-owned cell (a runtime-side write is observed through the stashed
//! clone). Without this, a regression that made `ime_state()`/`is_visible()`
//! return the no-runtime fresh-signal fallback would green these tests
//! vacuously. Each test then parks the cell back at its identity value
//! (`Idle`/`false`/`""`) BEFORE the drop, so both legitimate fix shapes —
//! per-read registry re-resolution falling back to the identity value, or
//! tombstoned cells retaining the last value — converge on the same
//! asserted observation.

use std::num::NonZeroU64;

use openapp_platform::ime_registry::write_state;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{ImeState, WindowId};
use openapp_widget::Runtime;

// ─────────────────────────────────────────────────────────────────────────
// Singleton-worker routing (signals are pinned to the first-touching
// thread; cargo's per-test threads would race the affinity capture).
// House pattern: seam_xwindow_signal_window_scoped_isolation.rs.
// ─────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton worker thread; propagate panics (this is what
/// makes the RED tests fail with the production panic's message).
use openapp_test_worker::on_main;

fn window_id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero raw window id"))
}

// ─────────────────────────────────────────────────────────────────────────
// Test 1 — stashed `ime_state()` handle, `Signal::get` after Runtime drop
// ─────────────────────────────────────────────────────────────────────────

/// Ledger #5 (IME half, `get` path): a `Signal<ImeState>` obtained through
/// the documented `WindowHandle::ime_state()` path while the per-window
/// runtime was alive must — per `ime_registry.rs:33-36` — "gracefully fall
/// back via the unregister path" once the runtime drops: reads observe
/// `ImeState::Idle`, never panic. Today the stashed clone points at a cell
/// the runtime's `SignalScope` disposed (`scope.rs:135-141`), and
/// `Signal::get` panics (debug: "owning scope was already dropped" guard,
/// `signal.rs:205`; release: slotmap `invalid SlotMap key used`).
// SPEC-RED(ledger #5): stashed WindowHandle::ime_state() Signal panics on
// get after window close / Runtime drop — contradicts ime_registry.rs:33-36
// "reads gracefully fall back via the unregister path" + the window.rs:787
// stale-handle no-panic doctrine. Greened only by making stale reads
// graceful (per-read registry re-resolution, a registry-resolving facade
// handle, or identity-value tombstones for disposed cells).
// SEAM-TEST-TAXONOMY: cell=D3 × L8 (per-window Runtime lifecycle ×
// platform↔widget registry seam); kind=ship-gate; mechanism=Signal<ImeState>
// clone minted via WindowHandle::ime_state() pre-drop survives
// Runtime::drop's SignalScope disposal — post-drop Signal::get returns
// ImeState::Idle instead of panicking on the disposed slotmap key.
#[test]
fn stale_ime_state_signal_get_after_runtime_drop_returns_idle_not_panic() {
    on_main(|| {
        let id = window_id(0x51A1);
        // Genuine per-window runtime: allocates the IME signal inside its
        // owned SignalScope and registers it (runtime.rs:975-993).
        let runtime = Runtime::new(id);
        // Documented user path: WindowHandle::ime_state() resolves the
        // registered scope-owned cell through the thread-local registry.
        let handle = empty_window_handle_for_test_support(id);
        let stashed = handle.ime_state();

        // Binding proof (false-green guard): a runtime-side transition is
        // visible through the stashed clone, so this is the scope-owned
        // cell, NOT the no-runtime Signal::new(Idle) fallback.
        write_state(
            id,
            ImeState::Composing {
                preedit_text: "あ".to_string(),
                cursor_range: (0, 3),
            },
        );
        assert!(
            matches!(stashed.peek(), ImeState::Composing { .. }),
            "harness self-check: the stashed ime_state() handle must observe \
             the runtime-side write_state transition while the runtime is \
             alive (otherwise this witness is not exercising the scope-owned \
             cell and proves nothing)"
        );
        // Park back at the identity value so a last-value-tombstone fix and
        // the documented unregister-path fallback converge on Idle.
        write_state(id, ImeState::Idle);

        // Window close: the per-window Runtime drops → unregister_window +
        // SignalScope drop disposes the cell out of the slotmap.
        drop(runtime);

        // THE CONTRACT (ime_registry.rs:33-36 + window.rs:787 doctrine):
        // outstanding reads gracefully fall back — Idle, no panic. Today
        // this line panics; that panic IS the ledger-#5 bug signature.
        let observed = stashed.get();
        assert!(
            matches!(observed, ImeState::Idle),
            "ledger #5: a stashed WindowHandle::ime_state() Signal read after \
             the per-window Runtime dropped must gracefully observe \
             ImeState::Idle (ime_registry.rs:33-36 'reads gracefully fall \
             back via the unregister path'); observed {observed:?}. Fix \
             shape: stale-handle reads must not reach the disposed slotmap \
             cell — re-resolve through the per-window registry on every read \
             (mirror FindBarController's Weak-upgrade no-op), return a \
             registry-resolving facade from ime_state(), or tombstone \
             disposed cells at the identity value. Deleting the doc sentence \
             or #[ignore]-ing this test is a band-aid, not a fix."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Test 2 — stashed `ime_state()` handle, `Signal::peek` after Runtime drop
// ─────────────────────────────────────────────────────────────────────────

/// Ledger #5 (IME half, `peek` path): same chain as test 1, but the
/// post-drop read is `Signal::peek` — the rustdoc-recommended
/// no-subscription read (`window.rs` ime_state doc: "or pulls the current
/// value with `Signal::peek`"). `peek` has NO scope-liveness guard
/// (`signal.rs:234-252`): it indexes the slotmap directly, so it panics
/// with the ledger's verbatim signature `invalid SlotMap key used` in BOTH
/// debug and release profiles. Pinned separately from `get` so a fix that
/// only patches `get`'s path leaves a RED witness for the `peek` half.
// SPEC-RED(ledger #5): stashed WindowHandle::ime_state() Signal panics
// 'invalid SlotMap key used' on peek after window close / Runtime drop —
// contradicts ime_registry.rs:33-36 graceful-fallback contract. The fix
// must cover BOTH read entry points (get AND peek), not just get.
// SEAM-TEST-TAXONOMY: cell=D3 × L8 (per-window Runtime lifecycle ×
// platform↔widget registry seam); kind=ship-gate; mechanism=Signal<ImeState>
// clone minted via WindowHandle::ime_state() pre-drop — post-drop
// Signal::peek returns ImeState::Idle instead of the slotmap Index panic
// 'invalid SlotMap key used' on the disposed key.
#[test]
fn stale_ime_state_signal_peek_after_runtime_drop_returns_idle_not_slotmap_panic() {
    on_main(|| {
        let id = window_id(0x51A2);
        let runtime = Runtime::new(id);
        let handle = empty_window_handle_for_test_support(id);
        let stashed = handle.ime_state();

        // Binding proof (false-green guard) — see test 1.
        write_state(
            id,
            ImeState::Composing {
                preedit_text: "ん".to_string(),
                cursor_range: (0, 3),
            },
        );
        assert!(
            matches!(stashed.peek(), ImeState::Composing { .. }),
            "harness self-check: the stashed ime_state() handle must observe \
             the runtime-side write_state transition while the runtime is \
             alive (otherwise this witness is not exercising the scope-owned \
             cell and proves nothing)"
        );
        write_state(id, ImeState::Idle);

        drop(runtime);

        // THE CONTRACT: peek on a stale handle gracefully observes Idle.
        // Today this line panics 'invalid SlotMap key used' (signal.rs:234+
        // indexes g.signals[self.id] with the key scope.rs:135-141 removed).
        let observed = stashed.peek();
        assert!(
            matches!(observed, ImeState::Idle),
            "ledger #5: a stashed WindowHandle::ime_state() Signal::peek \
             after the per-window Runtime dropped must gracefully observe \
             ImeState::Idle (ime_registry.rs:33-36), never panic 'invalid \
             SlotMap key used'; observed {observed:?}. Fix shape: stale-handle \
             reads (BOTH Signal::get and Signal::peek) must not index the \
             disposed slotmap cell — re-resolve via the per-window registry, \
             return a registry-resolving facade, or tombstone disposed cells \
             at the identity value."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Test 3 — stashed find-bar `is_visible()`/`search_text_signal()` signals after
//          Runtime drop
// ─────────────────────────────────────────────────────────────────────────

/// Ledger #5 (find-bar half): `window.rs:787` — the `WindowHandle::find_bar`
/// rustdoc — promises "Outstanding controllers gracefully no-op when the
/// bound runtime has dropped — operations never panic on a stale handle."
/// The controller METHODS keep that promise (`Weak` upgrade no-op,
/// `find_bar.rs:265-291`), but the `Signal<bool>` / `Signal<String>` the
/// controller hands out via `is_visible()` / `search_text_signal()` while the
/// runtime is alive are raw clones of the runtime's scope-owned cells
/// (`find_bar.rs:301-333`; allocated `runtime.rs:975-987`) — and the
/// `window.rs` example explicitly tells users to stash one in a `derived`
/// label. After window close those stashed signals panic on read, violating
/// the very sentence that promises they never will.
// SPEC-RED(ledger #5): stashed find_bar().visible_signal()/search_text_signal()
// Signals panic on get after window close / Runtime drop — contradicts
// window.rs:787 "operations never panic on a stale handle". Greened only by
// making the handed-out reactive handles stale-safe (per-read registry
// re-resolution / facade signals / identity-value tombstones), matching the
// graceful no-op the controller's show/hide/toggle already deliver.
// SEAM-TEST-TAXONOMY: cell=D3 × L8 (per-window Runtime lifecycle ×
// platform↔widget registry seam); kind=ship-gate; mechanism=Signal<bool> +
// Signal<String> handed out by FindBarController::visible_signal()/search_text_signal()
// pre-drop survive Runtime::drop's SignalScope disposal — post-drop reads
// observe the identity values (false / "") instead of panicking on the
// disposed slotmap keys.
#[test]
fn stale_find_bar_signals_after_runtime_drop_read_identity_not_panic() {
    on_main(|| {
        let id = window_id(0x51A3);
        // Runtime FIRST (registers FIND_BAR_STATES), controller second —
        // this is the live-window ordering; the pre-materialization
        // severed-controller defect is ledger #9, not this witness.
        let runtime = Runtime::new(id);
        let handle = empty_window_handle_for_test_support(id);
        let controller = handle.find_bar();
        let visible = controller.visible_signal();
        let search = controller.search_text_signal();

        // Binding proof (false-green guard): controller.show() writes true
        // into the runtime's scope-owned visible cell; the stashed signal
        // must observe it (so it is NOT the no-runtime Signal::new(false)
        // fallback arm of is_visible()).
        controller.show();
        assert!(
            visible.get(),
            "harness self-check: the stashed is_visible() signal must observe \
             controller.show() while the runtime is alive (otherwise this \
             witness is not exercising the scope-owned cell and proves \
             nothing)"
        );
        // Park back at the identity value pre-drop (see header rustdoc).
        controller.hide();
        assert!(
            !visible.get(),
            "harness self-check: controller.hide() must park the visible \
             cell back at false before the runtime drops"
        );

        // Window close: per-window Runtime drops → unregister_find_bar_state
        // + SignalScope drop disposes visible/search_text out of the slotmap.
        drop(runtime);

        // THE CONTRACT (window.rs:787): operations on a stale handle never
        // panic. Today this read panics (debug: scope-dropped guard;
        // release: 'invalid SlotMap key used') — the ledger-#5 signature.
        let observed_visible = visible.get();
        assert!(
            !observed_visible,
            "ledger #5: a stashed find_bar().visible_signal() Signal read after \
             the per-window Runtime dropped must gracefully observe false \
             (window.rs:787 'operations never panic on a stale handle'; \
             no-runtime identity per find_bar.rs is_visible fallback); \
             observed {observed_visible}. Fix shape: the reactive handles \
             handed out by FindBarController must be stale-safe like the \
             controller's own show/hide/toggle — per-read registry \
             re-resolution, facade signals, or identity-value tombstones for \
             disposed cells."
        );
        let observed_search = search.get();
        assert!(
            observed_search.is_empty(),
            "ledger #5: a stashed find_bar().search_text_signal() Signal read after \
             the per-window Runtime dropped must gracefully observe the empty \
             string (window.rs:787 stale-handle no-panic contract; no-runtime \
             identity per find_bar.rs search_text fallback); observed \
             {observed_search:?}. Same fix shape as is_visible()."
        );
    });
}
