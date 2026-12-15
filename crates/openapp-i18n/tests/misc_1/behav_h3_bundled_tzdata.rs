//! Heat 3 follow-up (owner, 2026-10-21) — **a named IANA zone resolves even
//! when the system's zone database lacks it.** RED-first.
//!
//! `CalendarDate::today()` reads the user's zone (heat 2 / U6-1 c). A minimal
//! Linux container or sandbox may ship no zoneinfo, or one that lacks the
//! user's zone; today that reads as UTC. With a bundled IANA database the
//! zone still resolves, and UTC is left only for a process that names no
//! zone at all.
//!
//! The witness runs `CalendarDate::today()` in a CHILD process (the zone is
//! process-wide environment): `TZ=Europe/Berlin` and `TZDIR` pointing at a
//! zone database that does not carry Europe/Berlin (a directory holding only
//! `UTC`, copied from the system's zoneinfo when it has one — jiff 0.2.37
//! reads `TZDIR` first and trusts a non-empty directory). The shared clock is
//! pinned at 2026-01-15T23:30Z, whose UTC date (Jan 15) differs from its
//! Berlin date (Jan 16). Control: the same child under `TZ=UTC` reads Jan 15.
//!
//! RED at base: jiff resolves Europe/Berlin only through the system database
//! (`tzdb-bundle-platform` bundles nothing on macOS / Linux), so the child
//! reads the UTC date.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// Set in the child: run the probe instead of spawning.
const CHILD: &str = "OPENAPP_H3_TZDATA_CHILD";
/// This test's own path inside the `misc_1` binary.
const SELF: &str = "behav_h3_bundled_tzdata::a_named_zone_resolves_without_the_system_database";

/// From the clock owner's wall epoch (2026-01-01T00:00Z) to 2026-01-15T23:30Z.
const ADVANCE: Duration = Duration::from_secs(14 * 86_400 + 23 * 3_600 + 30 * 60);

/// A zone database without Europe/Berlin: only `UTC`, when the system has one.
fn zoneless_tzdir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openapp-h3-tzdir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp TZDIR");
    if let Ok(utc) = std::fs::read("/usr/share/zoneinfo/UTC") {
        std::fs::write(dir.join("UTC"), utc).expect("copy UTC into the temp TZDIR");
    }
    dir
}

/// Run the probe in a child with `tz`; returns the date it printed.
fn child_today(tz: &str, tzdir: &std::path::Path) -> String {
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([SELF, "--exact", "--nocapture", "--test-threads", "1"])
        .env(CHILD, "1")
        .env("TZ", tz)
        .env("TZDIR", tzdir)
        .output()
        .expect("spawn the child test");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "child under TZ={tz} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // libtest prints the probe on its own `test … ...` line under --nocapture.
    stdout
        .split("today=")
        .nth(1)
        .and_then(|rest| rest.get(..10))
        .map(str::to_owned)
        .unwrap_or_else(|| panic!("no today= in:\n{stdout}"))
}

#[test]
fn a_named_zone_resolves_without_the_system_database() {
    if openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        let clock = openapp_platform::clock_scope::ClockOwner::new();
        clock.advance(ADVANCE);
        let today = openapp_civil::CalendarDate::today();
        println!("today={}-{:02}-{:02}", today.year, today.month, today.day);
        return;
    }
    let tzdir = zoneless_tzdir();
    let utc = child_today("UTC", &tzdir);
    assert_eq!(
        utc, "2026-01-15",
        "control: at 2026-01-15T23:30Z the UTC date is the 15th"
    );
    let berlin = child_today("Europe/Berlin", &tzdir);
    let _ = std::fs::remove_dir_all(&tzdir);
    assert_eq!(
        berlin, "2026-01-16",
        "TZ=Europe/Berlin resolves through the bundled IANA database when the system's lacks it \
         (00:30 on the 16th in Berlin), not as UTC"
    );
}
