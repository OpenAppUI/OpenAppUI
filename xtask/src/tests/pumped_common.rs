//! Shared machinery for the pumped-seam lifecycle probes.
//!
//! Each pumped scenario drives [`openapp_platform::run_app_pumped`] —
//! the bounded real-winit-loop test seam — and winit allows exactly ONE
//! pumped run per process (the process-global `EVENT_LOOP_CREATED`
//! recreation latch; see `super::pumped_ledger1`'s module rustdoc for
//! the full rationale). The registered `test-real-winit` scenarios
//! therefore re-exec the current xtask binary with a per-probe
//! subcommand and translate the subprocess exit code into the house
//! PASSED/FAILED result. This module holds the pieces every probe
//! shares: the re-exec wrapper and the common pump cadence constant.

use std::process::Command;
use std::time::Duration;

use crate::error::TestError;

/// Per-pump-tick timeout shared by the lifecycle probes. More generous
/// than the harness's 8 ms cadence for two reasons: (a) the lifecycle
/// probes hold the loop in `NextWake::Soon` (→ `ControlFlow::Poll`)
/// while they work, so this is an upper bound the pump rarely sleeps
/// to; (b) it is one leg of the wall-clock exit discrimination below —
/// a BIGGER per-tick wait makes a failed loop exit slower and the
/// discrimination safer.
pub const PROBE_TICK_TIMEOUT: Duration = Duration::from_millis(50);

/// Pump budget shared by the lifecycle probes that finish via a
/// last-window close. See [`EXIT_WALL_CLOCK_CEILING`] for how this and
/// [`PROBE_TICK_TIMEOUT`] together discriminate "loop exited" from
/// "loop ran to exhaustion".
pub const PROBE_MAX_TICKS: u32 = 600;

/// Wall-clock ceiling a finishing probe asserts on the WHOLE
/// `run_app_pumped` call to witness that the last-window close
/// actually latched `event_loop.exit()`.
///
/// Why wall-clock and not the `about_to_wait` tick clock: once the
/// exit latches, AppKit's window-close teardown (fade animation,
/// nested run-loop drains, winit's stop-via-dummy-event unwind) keeps
/// firing the run-loop observer — and therefore `about_to_wait` —
/// a NONDETERMINISTIC number of extra times inside the final pump
/// (observed 0..~240 on this machine), so no fixed tick slack is
/// sound. The wall-clock signal IS sound: probes switch to
/// `NextWake::Idle` (→ `ControlFlow::Wait`) once their final close is
/// issued, so if the exit gate were broken the remaining
/// ~[`PROBE_MAX_TICKS`] pumps each block the full
/// [`PROBE_TICK_TIMEOUT`] — ≈ 29 s of real waiting — while a healthy
/// run finishes its handful of Poll-phase ticks plus the sub-second
/// exit unwind in well under this ceiling (~1 s observed, ceiling
/// 10× that for loaded-host / llvm-cov headroom).
pub const EXIT_WALL_CLOCK_CEILING: Duration = Duration::from_secs(10);

/// Re-exec the current xtask binary with `subcommand` (a probe
/// dispatch arm in `xtask::main`), forward the probe's report into the
/// runner's output stream, and map the exit code: `0` → scenario
/// PASSES; anything else → FAILED with the code surfaced. Each probe
/// module documents its distinct nonzero code per assertion in its
/// module rustdoc.
pub fn run_probe_subprocess(subcommand: &'static str) -> Result<(), TestError> {
    let exe = std::env::current_exe()
        .map_err(|e| TestError::Other(format!("current_exe() failed: {e}")))?;
    let output = Command::new(&exe).arg(subcommand).output().map_err(|e| {
        TestError::Other(format!(
            "failed to spawn pumped probe subprocess {}: {e}",
            exe.display()
        ))
    })?;

    // Forward the probe's report so the observation lands in the
    // runner's output stream.
    eprint!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));

    match output.status.code() {
        Some(0) => Ok(()),
        code => Err(TestError::Assertion(format!(
            "{subcommand} subprocess exited {code:?} — see the forwarded \
             [{subcommand}] report above; the exit-code map lives in the \
             probe's module rustdoc"
        ))),
    }
}
