//! Cross-window isolation (P1 #2) — `size_class()` captures its
//! window's `Signal<Size>` at CONSTRUCTION, so a foreign window's
//! flush can neither misclassify it nor steal its dependency.
//!
//! Mechanism (pre-fix): `SignalRuntime::flush()` is process-global —
//! it re-runs EVERY window's dirty deriveds under whichever window is
//! currently ticking, and tracked dep sets are re-recorded per run.
//! `size_class()` used to resolve the ambient window-size scope INSIDE
//! its derived closure, so when window A's tick flushed a
//! B-constructed derived that also depped on a cross-window-writable
//! signal:
//!
//! - the recompute read A's `Signal<Size>` → B's SizeClass became
//!   `classify(A.size)` (wrong value), AND
//! - the re-recorded dep set now pointed at A's size signal → B's own
//!   resizes PERMANENTLY stopped re-firing it (dep migration).
//!
//! Fix: capture-at-construction (`let ws = window_size();
//! derived(move || classify(ws.get()))`) — the `Copy` handle is
//! scope-independent, so the derived stays pinned to its window no
//! matter whose flush re-runs it. Both arms are pinned below.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widget::{size_class, Runtime, SizeClass};

// ── Singleton-worker thread pin (signal thread-affinity) ──────────────

use openapp_test_worker::on_main;

fn make_runtime(window_raw: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(window_raw).expect("non-zero"),
    ))
}

/// Resize `runtime`'s window through the production writer: the top-of-tick
/// viewport write (`window_size()` is read-only, w5-191).
fn resize(runtime: &mut Runtime, width: f32) {
    runtime.tick(&[], sz(width), &mut MockPainter::new());
}

fn sz(width: f32) -> Size {
    Size {
        width,
        height: 400.0,
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=xwin-size-class-survives-foreign-window-flush-value-and-dep-arms
#[test]
fn size_class_survives_a_foreign_windows_flush() {
    on_main(|| {
        let mut runtime_a = make_runtime(1);
        let mut runtime_b = make_runtime(2);

        // Window A: wide (Expanded). Its size arrives through a real tick —
        // the runtime's resize path, the one writer (`window_size()` is
        // read-only, w5-191).
        resize(&mut runtime_a, 1200.0);

        // Window B: narrow (Compact). Build the MIXED derived the bug
        // class requires: size_class + a cross-window-writable signal.
        resize(&mut runtime_b, 500.0);
        let (shared, b_responsive) = runtime_b.scope_run(|| {
            let shared: Signal<u32> = Signal::new(0);
            let sc = size_class();
            let responsive = derived({
                let shared = shared.clone();
                move || {
                    // Dep on BOTH: the shared signal (dirtied from window A)
                    // and this window's size class.
                    let _ = shared.get();
                    sc.get()
                }
            });
            (shared, responsive)
        });
        SignalRuntime::flush();
        assert_eq!(
            b_responsive.peek(),
            SizeClass::Compact,
            "setup: window B (500px) classifies Compact"
        );

        // ── Arm 1 (wrong value): window A writes the shared signal and
        // ticks — ITS scope wraps the process-global flush that re-runs
        // B's dirty derived. Pre-fix the in-closure ambient resolve read
        // A's 1200px → Expanded; the captured handle must keep reading
        // B's 500px.
        shared.set(1);
        runtime_a.scope_run(|| {
            SignalRuntime::flush();
        });
        assert_eq!(
            b_responsive.peek(),
            SizeClass::Compact,
            "window B's responsive derived must classify B's OWN size \
             even when recomputed inside window A's flush scope — \
             pre-fix it became classify(A.size) = Expanded"
        );

        // ── Arm 2 (dep migration): window B resizes across a
        // breakpoint. Pre-fix the foreign recompute had re-subscribed
        // the derived to A's size signal, so B's resize no longer
        // re-fired it and it stayed stuck. The captured handle keeps the
        // dep pinned to B.
        resize(&mut runtime_b, 700.0);
        SignalRuntime::flush();
        assert_eq!(
            b_responsive.peek(),
            SizeClass::Medium,
            "window B's resize must still re-fire its responsive derived \
             — pre-fix the dependency had migrated to window A's size \
             signal and B's resizes were dead forever"
        );

        // Sanity: A's own resizes do NOT re-fire B's derived.
        resize(&mut runtime_a, 900.0);
        SignalRuntime::flush();
        assert_eq!(b_responsive.peek(), SizeClass::Medium);
    });
}
