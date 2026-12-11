//! **CARD C — hot-reload lifecycle (worklist fix_items[5] + [6]).**
//!
//! Three witnesses for the hot-reload pump lifecycle:
//!
//! 1. **REGISTRY LEAK (fix[5], AP#18).** `register_pump` only `push`es
//!    into the thread-local `PUMP_REGISTRY`; pre-fix
//!    `pump_pending_reloads` never removed an entry — so the registry
//!    grew unbounded across `theme_from_path` calls (each entry holds a
//!    `Signal` + `Receiver` + `PathBuf` plus O(1) per-pump cost). The
//!    root fix has `pump_pending_reloads` retain-drop any entry whose
//!    `Receiver` is `Disconnected` (a disconnected receiver can never
//!    produce another value). REVERT-REPLAY: drop the retain → the
//!    registry stays at K after pumping disconnected entries → RED.
//!
//! 2. **SCOPE-DROP (fix[6], AP#18).** `theme_from_path` constructed the
//!    theme signal with the v1 scope-affine `Signal::new` — a latent
//!    slotmap panic if built inside a transient `SignalScope::run` frame
//!    that drops before a reload pumps (the pumped `signal.set` would
//!    index a removed slotmap key). The v1 root fix anchored the cell in
//!    the never-disposed default scope (`Signal::new_process_global`).
//!    // V2 SEMANTIC CHANGE: scopes no longer own CELLS — the registry's
//!    Signal handle itself keeps the cell alive past any scope drop, so
//!    plain `Signal::new` gives the same immortality. The witness still
//!    proves the pump survives a transient-scope drop end-to-end.
//!
//! 3. **BEST-EFFORT-RECOVERY (by-design pin).** A mid-edit parse failure
//!    / `NotFound` during `handle_debounced_event` keeps the prior
//!    signal value and does NOT panic or propagate. This now also covers
//!    a multibyte-color theme file mid-edit yielding a clean parse `Err`
//!    in the worker (CARD A's toml_parser char-boundary fix) — NOT a
//!    panic that would kill the debouncer thread.
//!
//! Signal-touching tests are main-thread-pinned (`Signal` is `!Send`),
//! so all three run on a single singleton worker thread via the
//! `on_main` shim and are `#[serial(theme_system_signal)]` — the same
//! convention as the sibling `seam_hot_reload_*` files.

#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::Color;
use openapp_signals::{guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_style::{pump_registry_len_for_test, register_pump_for_test, theme_from_path, Theme};
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker thread (mirror of the other seam_hot_reload_*
//    tests). The closure runs ENTIRELY on the worker thread, so its
//    `!Send` captures never cross a thread boundary.

use openapp_test_worker::on_main;

const WAIT_BUDGET: Duration = Duration::from_millis(400);
const POLL_STEP: Duration = Duration::from_millis(10);

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 1 — REGISTRY LEAK (fix[5], AP#18)
// ─────────────────────────────────────────────────────────────────────────

#[test]
#[serial(theme_system_signal)]
fn pump_registry_drops_disconnected_entries_instead_of_growing_unbounded() {
    on_main(|| {
        // The production `Sender` lives inside the `Box::leak`'d
        // debouncer, so a `theme_from_path` entry can never disconnect
        // externally — to pin the retain-drop FIX we register K entries
        // whose Sender WE own (via the __test-support `register_pump_for_test`
        // helper), then drop those senders to force `Disconnected`.
        //
        // First establish a clean baseline for THIS worker thread: drain
        // any entries left registered by an earlier test in the serial
        // group whose senders have since dropped.
        let _ = pump_pending_reloads();
        let baseline = pump_registry_len_for_test();

        const K: usize = 5;
        // Hold the senders so the entries are CONNECTED (try_recv =>
        // Empty, not Disconnected) right after registration.
        let mut senders: Vec<mpsc::Sender<Theme>> = Vec::with_capacity(K);
        // An entry holds its signal weakly (a watch lives as long as its
        // signal), so the witness owns the K signals for the whole body:
        // the entries below are dropped for DISCONNECTING, not for a dead
        // signal.
        let mut signals: Vec<Signal<Theme>> = Vec::with_capacity(K);
        for i in 0..K {
            let (tx, rx) = mpsc::channel::<Theme>();
            let signal = Signal::new(Theme::light());
            register_pump_for_test(rx, signal.clone(), format!("leak-witness-{i}.toml").into());
            senders.push(tx);
            signals.push(signal);
        }

        // (1) The registry grew by exactly K — the leak observable.
        assert_eq!(
            pump_registry_len_for_test(),
            baseline + K,
            "registering {K} pumps must grow the registry by exactly {K}"
        );

        // (2) Pumping while the senders are STILL ALIVE must NOT drop the
        //     entries — `Empty` keeps them (a future edit may still
        //     arrive). This guards against an over-eager retain that
        //     would discard live watchers.
        let sets_while_connected = pump_pending_reloads();
        assert_eq!(
            sets_while_connected, 0,
            "no value was sent, so pump must perform zero Signal::set calls"
        );
        assert_eq!(
            pump_registry_len_for_test(),
            baseline + K,
            "pumping CONNECTED-but-empty entries must NOT drop them \
             (Empty != Disconnected)"
        );

        // (3) Drop every sender → every one of our K entries is now
        //     `Disconnected`. The next pump must retain-DROP them, so the
        //     registry returns to baseline. PRE-FIX (push-only, no
        //     retain) the registry stays at baseline + K → RED.
        drop(senders);
        let sets_after_disconnect = pump_pending_reloads();
        assert_eq!(
            sets_after_disconnect, 0,
            "disconnected entries carry no pending value => zero sets"
        );
        assert_eq!(
            pump_registry_len_for_test(),
            baseline,
            "pump_pending_reloads MUST retain-drop the {K} now-Disconnected \
             entries — the registry must NOT grow unbounded (fix[5]); \
             got {} after dropping the senders",
            pump_registry_len_for_test()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 2 — SCOPE-DROP (fix[6], AP#18)
// ─────────────────────────────────────────────────────────────────────────

#[test]
#[serial(theme_system_signal)]
fn theme_signal_built_in_dropped_scope_survives_a_reload_pump() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#000000\"\n").expect("init write");

        // Build the signal INSIDE a transient SignalScope::run frame, then
        // DROP that scope. Under v1 a scope-affine cell would be reclaimed
        // with the scope and the next pumped `signal.set` panicked.
        // V2 SEMANTIC CHANGE: the returned handle (held here + by the pump
        // registry) is the reclaim anchor, so the cell survives the scope
        // drop by construction — this witness pins that survival.
        let signal = {
            let transient = SignalScope::new();
            let s = transient.run(|| theme_from_path(&path).expect("theme_from_path"));
            // `transient` drops here at end of block — disposing its scope.
            s
        };

        // The pre-drop value is observable.
        assert_eq!(
            signal.peek().background,
            Color::rgb(0, 0, 0),
            "initial value must be the black we seeded"
        );

        // Edit the file and pump. The pump calls `signal.set` from the
        // (now-disposed-scope) handle. Post-fix this does NOT panic and
        // the new value is observable; pre-fix this panics — and because
        // the whole body runs under `on_main`'s catch_unwind, the panic
        // propagates out of `on_main` and FAILS the test (RED).
        std::thread::sleep(Duration::from_millis(150));
        std::fs::write(&path, "[colors]\nbackground = \"#ffffff\"\n").expect("reload write");

        let deadline = Instant::now() + WAIT_BUDGET;
        loop {
            // This is the line that panics pre-fix (signal.set on a
            // dropped-scope handle).
            pump_pending_reloads();
            SignalRuntime::flush();
            if signal.peek().background == Color::rgb(0xff, 0xff, 0xff) {
                break;
            }
            if Instant::now() >= deadline {
                panic!(
                    "timed out waiting for the dropped-scope signal to flip to white; \
                     last value: {:?}",
                    signal.peek().background
                );
            }
            std::thread::sleep(POLL_STEP);
        }

        // The reloaded value is observable on the signal whose owning
        // scope was dropped — proves the signal outlived the UI scope.
        assert_eq!(
            signal.peek().background,
            Color::rgb(0xff, 0xff, 0xff),
            "the dropped-scope signal must observe the reload (white)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 3 — BEST-EFFORT-RECOVERY (by-design pin)
// ─────────────────────────────────────────────────────────────────────────

#[test]
#[serial(theme_system_signal)]
fn mid_edit_parse_failure_keeps_prior_value_and_never_panics() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#123456\"\n").expect("init write");
        let signal = theme_from_path(&path).expect("theme_from_path");

        let initial = signal.peek().background;
        assert_eq!(initial, Color::rgb(0x12, 0x34, 0x56));

        // Record every fire so we can prove no Signal::set landed a bad
        // value through the subscriber.
        let recorded: Rc<RefCell<Vec<Color>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded_for_effect = recorded.clone();
        let signal_for_effect = signal.clone();
        let _effect_handle = guarded_effect(move || {
            recorded_for_effect
                .borrow_mut()
                .push(signal_for_effect.get().background);
        });
        SignalRuntime::flush();

        // ── A first valid reload, so the "good value sticks" baseline is
        //    real (white). Accumulate the Signal::set count the pump
        //    reports so the "good reload was a real set" marker is exact.
        let mut good_sets = 0usize;
        std::thread::sleep(Duration::from_millis(150));
        std::fs::write(&path, "[colors]\nbackground = \"#ffffff\"\n").expect("good reload");
        wait_for_value(&signal, Color::rgb(0xff, 0xff, 0xff), &mut good_sets);
        assert_eq!(
            signal.peek().background,
            Color::rgb(0xff, 0xff, 0xff),
            "a VALID reload must update the signal (sanity)"
        );

        // ── Now write a SEQUENCE of mid-edit-invalid files that exercise
        //    handle_debounced_event's recovery paths. None may panic;
        //    none may change the signal value off white.
        //
        // NOTE: an EMPTY file is intentionally NOT in this set — empty
        // input is a VALID parse (light-theme defaults), not a failure,
        // so writing it would legitimately reset the signal. The
        // truncate-then-write empty mid-state that a real editor save
        // produces is suppressed by the 100ms debounce window (it never
        // surfaces as a settled event), not by treating empty as an error.
        let invalid_edits: &[&str] = &[
            // garbage / not TOML at all
            "this is not valid toml at all @@@@",
            // a multibyte-color hex whose inner slice would split inside
            // the `é` — CARD A's char-boundary fix turns this into a clean
            // parse Err instead of a panic in the worker thread. (é = 2
            // bytes => the inner hex `X\u{e9}BCD` is 6 bytes.) Probed:
            // theme_from_path => Err "malformed color hex digits", no panic.
            "[colors]\nbackground = \"#X\u{00E9}BCD\"\n",
            // a byte-aligned multibyte (3-byte € at offset 0) — already a
            // clean Err pre-CARD-A; must STAY a clean Err (negative control).
            "[colors]\nbackground = \"#\u{20AC}ABC\"\n",
            // a dotted overflow exponent — float Inf must not leak; clean
            // Err "non-finite number is not allowed".
            "[typography]\nfont_size_body = 1.0e999\n",
        ];
        for content in invalid_edits {
            std::thread::sleep(Duration::from_millis(150));
            std::fs::write(&path, content).expect("invalid reload write");
            // Pump several cycles so the debouncer's parse-fail callback
            // has time to fire and push NOTHING through the channel.
            let deadline = Instant::now() + Duration::from_millis(250);
            while Instant::now() < deadline {
                // Each pump must be panic-free — the worker's parse Err
                // never reaches this thread, so the channel stays empty.
                pump_pending_reloads();
                SignalRuntime::flush();
                std::thread::sleep(POLL_STEP);
            }
            // The signal value is byte-identical to the last GOOD value.
            assert_eq!(
                signal.peek().background,
                Color::rgb(0xff, 0xff, 0xff),
                "a mid-edit parse failure ({content:?}) must keep the prior \
                 valid value (white) — best-effort-recovery contract"
            );
        }

        // No invalid edit caused a Signal::set: the recorded history must
        // contain NO color other than the initial (#123456) and the one
        // good white reload. In particular it must never contain a
        // mangled/garbage color from a partial parse.
        let history = recorded.borrow().clone();
        for c in &history {
            assert!(
                *c == Color::rgb(0x12, 0x34, 0x56) || *c == Color::rgb(0xff, 0xff, 0xff),
                "subscriber must only ever observe the initial or the good-reload \
                 color — never a value from a failed parse; saw {c:?} in {history:?}"
            );
        }
        // And the good reload DID fire at least once (recovery is not
        // achieved by simply never firing anything).
        assert!(
            history.iter().any(|c| *c == Color::rgb(0xff, 0xff, 0xff)),
            "the one valid reload must have fired the subscriber; history {history:?}"
        );
        // `good_sets` is a marker that the good reload produced a real
        // set; reference it so the binding is load-bearing.
        assert!(
            good_sets >= 1,
            "the good reload must have produced at least one Signal::set; got {good_sets}"
        );
    });
}

// Drain + flush until `expected` is observed or the budget elapses,
// accumulating the documented Signal::set count the pump reports.
fn wait_for_value(signal: &ReadSignal<Theme>, expected: Color, sets: &mut usize) {
    let deadline = Instant::now() + WAIT_BUDGET;
    loop {
        *sets += pump_pending_reloads();
        SignalRuntime::flush();
        if signal.peek().background == expected {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {}ms waiting for signal to flip to {expected:?}; \
                 last value: {:?}",
                WAIT_BUDGET.as_millis(),
                signal.peek().background
            );
        }
        std::thread::sleep(POLL_STEP);
    }
}
