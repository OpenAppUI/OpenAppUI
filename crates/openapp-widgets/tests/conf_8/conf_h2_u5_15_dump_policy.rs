//! Heat 2 lane D — U5-15 stage S1: `openapp_env::dump_dir` is the only
//! dump-directory policy in every test lane (crate tests, examples/*/tests,
//! root tests/, __test-support modules). The census rule is shape-based:
//! - `private-dump-env`: a dump-directory env var by its name's shape
//!   (`*_OUT`, `*DUMP_DIR*`) other than the policy's OPENAPP_DUMP_DIR;
//! - `dump-dir-bypass`: a hard-coded `target/` / `/tmp` path, `temp_dir()` or
//!   `CARGO_TARGET_TMPDIR` inside a test-lane fn that writes a PNG.
//! Reference / capture flows (`*CAPTURE*` / `*REFERENCE*` variables, e.g.
//! OPENAPP_REFERENCE_OUTPUT and the V22 / W601602 capture dirs) are another
//! door and stay out of scope. Findings are `file:line`, no baseline list.
use crate::w606_source_census as census;

fn kinds(rows: &[census::Row]) -> Vec<&str> {
    rows.iter()
        .map(|r| r.kind.as_str())
        .filter(|k| matches!(*k, "private-dump-env" | "dump-dir-bypass" | "shared-door"))
        .collect()
}

#[test]
fn u5_15_s1_census_controls() {
    let offender = r#"
fn out_dir() -> String {
    std::env::var("OPENAPP_CAD_OUT").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned())
}
fn dump(h: &mut H, name: &str) {
    let _ = std::fs::create_dir_all("target/devtools-dumps/du-04");
    h.dump_png(std::path::Path::new(&format!("target/devtools-dumps/du-04/{name}.png")));
}
#[test]
fn panics_with_a_frame() { h.dump_png(std::path::Path::new("/tmp/frame_fail.png")); }
fn scratch_png(name: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("{name}.png")) }
fn paint_to_png(out: &str) { openapp_paint::test_support::golden::write_png(std::path::Path::new(out), 1, 1, &[0; 4]).unwrap(); }
fn smoke() { paint_to_png("/tmp/smoke.png"); }
"#;
    let rows = census::inspect("crates/demo/tests/dumps.rs", offender);
    let found = kinds(&rows);
    assert_eq!(
        found.iter().filter(|k| **k == "private-dump-env").count(),
        1,
        "OPENAPP_CAD_OUT is a private dump dir: {found:?}"
    );
    assert!(found.iter().filter(|k| **k == "dump-dir-bypass").count() >= 5, "target/ (x2), /tmp, temp_dir in a dump-path helper and a /tmp path handed to the file's own PNG writer bypass the policy: {found:?}");
    let clean = r#"
fn dump(h: &mut H, name: &str) {
    h.dump_png(&openapp_env::dump_dir("cadence").join(format!("{name}.png")));
}
fn capture(h: &mut H) {
    let dir = std::env::var_os("OPENAPP_V22_CAPTURE_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    h.dump_png(&dir.join("a.png"));
}
fn fixture() -> std::path::PathBuf { std::env::temp_dir().join("tree") }
fn read_policy() -> Option<std::ffi::OsString> { std::env::var_os("OPENAPP_DUMP_DIR") }
fn tray_icon() { let _ = TrayIcon::from_path("/tmp/openapp-tray.png"); }
fn dump_over_a_fixture(h: &mut H) {
    let fixture = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    h.dump_png(&openapp_env::dump_dir("demo").join("tree.png"));
    drop(fixture);
}
"#;
    let rows = census::inspect("crates/demo/tests/clean.rs", clean);
    let found = kinds(&rows);
    assert!(found.is_empty(), "the policy door, a capture flow, a non-PNG temp fixture, the policy variable, a .png path handed to a non-writer and a fixture root are not findings: {found:?}");
}

#[test]
fn u5_15_s1_the_census_has_no_inert_shared_door_row() {
    let rows = census::inspect(
        "crates/demo/tests/doors.rs",
        "fn dump() {}\nfn compare() {}\n",
    );
    assert!(
        rows.iter().all(|r| r.kind != "shared-door"),
        "U5-15 S1: the `shared-door` row had no consumer (inert); it is removed"
    );
}

#[test]
fn u5_15_s1_every_test_lane_dump_takes_the_one_directory_policy() {
    census::no_findings(
        "U5-15 S1 (openapp_env::dump_dir is the only dump-directory policy)",
        census::select(&["private-dump-env", "dump-dir-bypass"], |r| {
            census::test_lane(&r.file)
        }),
    );
}
