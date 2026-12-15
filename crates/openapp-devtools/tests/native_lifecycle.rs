//! **Native inspector lifecycle on the REAL process main thread** — the
//! inspector moves natively. The probe opens real OS windows on a pumped event
//! loop and reads the answer back from the OS.
//!
//! # What a probe may assert (card `w5-68`)
//!
//! Only what the probe process owns: its windows' native geometry. Never key
//! focus or stacking: whether a background-launched process becomes key — and
//! so how macOS orders its new window — depends on which app the OS considers
//! active (the focus and z-order probes flipped red / green / red across three
//! runs of the same code; relative stacking read `inspector=1, main=0` in 4 of
//! 4 background runs). A gate line that depends on the host is not a witness.
//!
//! The target runs in `scripts/staff_test.sh`'s native leg
//! (`OPENAPP_NATIVE_E2E=1`, a GUI session), never in the dev loop or the
//! devtools gate.
//!
//! # Why `harness = false` (and why not a re-exec of a libtest binary)
//!
//! AppKit windows need the process MAIN thread, and libtest never runs a
//! `#[test]` there: it spawns a thread per test even at `--test-threads=1`
//! (rustc 1.96 `library/test/src/lib.rs`, `run_test`: `thread::Builder::new()
//! ...spawn` whenever the platform supports threads). So re-executing a
//! libtest binary does NOT reach the main thread. With `harness = false` this
//! `main()` IS the main thread (the house `print_macos_smoke` pattern).
//!
//! # No nested cargo (card `w5-68`)
//!
//! The probes used to run through `cargo run --example native_lifecycle_probe`
//! from inside a test: slow, toolchain/profile-sensitive, and it rebuilt into
//! the shared target (59 `ring` errors from an artifact another rustc built).
//! No test spawns cargo. nextest runs every listed test in its own process, so
//! each probe runs in-process here; a bare run (no test name, e.g. `cargo
//! test`) runs each probe in a fresh process of THIS binary, because a native
//! event loop can be created only once per process.
//!
//! # The nextest / libtest `--list` protocol
//!
//! `--list` prints the probe as `<name>: test` (none when `--ignored`
//! is asked for); a run names its test (`<name> --exact --nocapture`).

#[path = "common/native_lifecycle_probe.rs"]
mod probe;

/// Each listed test and the probe mode it runs.
const PROBES: &[(&str, &str)] = &[
    ("devtools_window_drag_repositions_correctly", "move"),
    #[cfg(target_os = "macos")]
    (
        "devtools_declared_native_owner_reorders_and_detaches_on_close",
        "owner",
    ),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            for (name, _) in PROBES {
                println!("{name}: test");
            }
        }
        return;
    }
    let named: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with("--"))
        .collect();
    let selected: Vec<(&str, &str)> = PROBES
        .iter()
        .copied()
        .filter(|(name, _)| named.is_empty() || named.contains(name))
        .collect();
    match selected.as_slice() {
        [] => {
            eprintln!("native_lifecycle: no probe named {named:?}");
            std::process::exit(2);
        }
        [(_, mode)] => {
            // Parallel probes would reorder one another's windows: one at a time.
            use fs2::FileExt as _;
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(std::env::temp_dir().join("openapp-devtools-native-probe.lock"))
                .expect("open the native-probe lock");
            lock.lock_exclusive().expect("serialize native probes");
            probe::run(mode);
        }
        several => {
            let exe = std::env::current_exe().expect("this probe binary");
            let mut failed = Vec::new();
            for (name, _) in several {
                let status = std::process::Command::new(&exe)
                    .args([*name, "--exact", "--nocapture"])
                    .status()
                    .expect("run one probe in a fresh process");
                println!("native_lifecycle {name}: {status}");
                if !status.success() {
                    failed.push(*name);
                }
            }
            if !failed.is_empty() {
                eprintln!("native_lifecycle: failed probes {failed:?}");
                std::process::exit(1);
            }
        }
    }
}
