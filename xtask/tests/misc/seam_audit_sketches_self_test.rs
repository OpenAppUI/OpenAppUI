//! Self-test for `cargo xtask audit-sketches` — Phase 3.3 P3.3.6
//! Sub-deliverable D.
//!
//! ## What this test covers
//!
//! Synthesizes a temporary workspace fixture containing two crates
//! that mirror the production layout (`crates/openapp-widgets/src/`
//! and `crates/openapp-widget/src/`) and seeds known sketch
//! admissions into widget paint bodies. The audit MUST report exactly
//! the seeded admissions and nothing else.
//!
//! ## Why an integration test
//!
//! The unit tests in `xtask/src/audit_sketches.rs` cover the
//! brace-counter heuristic + the method-signature detector at unit
//! granularity. This integration test exercises the full audit
//! pipeline end-to-end, including:
//!
//! - Directory enumeration (`SCAN_DIRS`).
//! - File-extension filtering (`.rs` only).
//! - The full body-scope check (paint method body vs rustdoc above
//!   the method).
//! - False-positive filtering via [`xtask::ap11_widgets::KNOWN_FALSE_POSITIVES`]
//!   (NOT tested here directly — the production audit already
//!   exercises this against the real codebase per the in-commit
//!   verification step; the synthetic fixture has no FPs to filter).
//!
//! ## Hermetic temp-dir pattern
//!
//! Each test creates its workspace fixture under `std::env::temp_dir()`
//! with a unique per-process suffix, runs the audit, then cleans up.
//! No shared state between tests.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use xtask::ap11_widgets::KNOWN_FALSE_POSITIVES;
use xtask::audit_sketches::{audit, SKETCH_PATTERNS};

/// Build a workspace fixture under `temp_dir/<unique>` mirroring the
/// production layout. Returns the workspace root path.
///
/// Also materializes a stub copy of every file referenced in
/// [`KNOWN_FALSE_POSITIVES`] so the audit's startup uniqueness check
/// passes. Each stub contains exactly one occurrence of the entry's
/// `line_substring` inside an isolated dummy module (NOT inside any
/// paint method body — so the substring exists once for the
/// uniqueness check but does not produce a finding).
fn make_fixture(unique: &str) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root =
        std::env::temp_dir().join(format!("audit_sketches_self_test_{unique}_{pid}_{nanos}"));
    if root.exists() {
        let _ = fs::remove_dir_all(&root);
    }
    fs::create_dir_all(root.join("crates/openapp-widgets/src")).unwrap();
    fs::create_dir_all(root.join("crates/openapp-widget/src")).unwrap();

    // Materialize allowlist anchor files. Each file gets the
    // line_substring placed in a top-level rustdoc comment OUTSIDE
    // any paint method body, so:
    // - validate_false_positive_uniqueness sees exactly one match
    //   (the uniqueness check passes).
    // - The body-scope-restricted match never fires (no false-positive
    //   matches added to either report bucket).
    for fp in KNOWN_FALSE_POSITIVES {
        let path = root.join(fp.file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        // Only materialize if a previous fixture call didn't already
        // create this anchor (re-used across the multiple fixtures in
        // pattern test).
        if !path.exists() {
            let body = format!(
                "//! Audit-fixture anchor for KNOWN_FALSE_POSITIVES.\n\
                 //! {}\n",
                fp.line_substring
            );
            write_file(path, &body);
        }
    }

    // The fixture exercises the same Cargo enrollment as production.
    let members = ["crates/openapp-widget", "crates/openapp-widgets"];
    fs::write(
        root.join("Cargo.toml"),
        format!("[workspace]\nmembers={:?}\nresolver='2'\n", members),
    )
    .unwrap();
    for member in members {
        let directory = root.join(member);
        fs::create_dir_all(directory.join("src")).unwrap();
        let name = directory.file_name().unwrap().to_string_lossy();
        fs::write(
            directory.join("__fixture_target.rs"),
            "const _FIXTURE: ()=();\n",
        )
        .unwrap();
        fs::write(directory.join("Cargo.toml"), format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\nautobins=false\n[lib]\npath='__fixture_target.rs'\n")).unwrap();
    }

    root
}

fn write_file(path: PathBuf, body: &str) {
    let mut f = fs::File::create(path).unwrap();
    f.write_all(body.as_bytes()).unwrap();
}

#[test]
fn self_test_synthetic_sketch_admission_is_reported() {
    let root = make_fixture("blocking");

    // A synthetic widget with a sketch admission inside a `fn paint`
    // body. The audit MUST report this.
    let widget_src = r#"
use openapp_widget::{PaintCtx, Renderable};
use openapp_geo::Rect;

struct FakeWidget;

impl Renderable for FakeWidget {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect) {
        // v0.1 sketch — replace with real impl in v0.2.
        return;
    }
}
"#;
    write_file(
        root.join("crates/openapp-widgets/src/fake_widget.rs"),
        widget_src,
    );

    // A second file with the same sketch substring INSIDE a rustdoc
    // comment, OUTSIDE any paint body. The audit MUST NOT report
    // this (the body-scope check filters it out per Pitfall 1 of the
    // P3.3.6 card spec).
    let rustdoc_only = r#"
/// Some widget. The field below is v0.1 sketch — kept for future
/// extension per v0.2 roadmap.
pub struct OtherWidget {
    pub data: String,
}

impl OtherWidget {
    pub fn helper(&self) -> u32 { 0 }
}
"#;
    write_file(
        root.join("crates/openapp-widget/src/other_widget.rs"),
        rustdoc_only,
    );

    let report = audit(&root).expect("audit should succeed against fixture");

    // Exactly one blocking finding: the synthetic sketch admission in
    // the paint body.
    assert_eq!(
        report.blocking_findings.len(),
        1,
        "expected exactly 1 blocking finding; got: {:#?}",
        report.blocking_findings
    );
    assert!(report.blocking_findings[0]
        .line_content
        .contains("v0.1 sketch"));
    assert!(
        report.blocking_findings[0].file.ends_with("fake_widget.rs"),
        "unexpected file: {:?}",
        report.blocking_findings[0].file
    );

    // No exempt findings either (fixture has no KNOWN_FALSE_POSITIVES
    // entries — those reference paths in the real workspace).
    assert_eq!(
        report.exempt_findings.len(),
        0,
        "expected zero exempt findings in synthetic fixture; got: {:#?}",
        report.exempt_findings
    );

    // The rustdoc-only file was scanned but produced no findings.
    let scanned_other = report
        .files_scanned
        .iter()
        .any(|p| p.ends_with("other_widget.rs"));
    assert!(scanned_other, "rustdoc-only file should be scanned");

    // Two real fixtures + N false-positive anchor stubs (materialized
    // by `make_fixture` to satisfy `validate_false_positive_uniqueness`).
    // Each anchor stub contains exactly one occurrence of its
    // `line_substring` inside a top-level `//!` comment, so it's
    // scanned but produces no findings (outside any paint method body).
    let expected = 2 + KNOWN_FALSE_POSITIVES.len();
    assert_eq!(
        report.files_scanned.len(),
        expected,
        "expected {expected} files scanned (2 real + {} FP anchors)",
        KNOWN_FALSE_POSITIVES.len()
    );

    fs::remove_dir_all(&root).ok();
}

#[test]
fn self_test_audit_clean_when_no_sketches_seeded() {
    let root = make_fixture("clean");

    // A real-shaped widget with NO sketch admissions.
    let widget_src = r#"
use openapp_widget::{PaintCtx, Renderable};
use openapp_geo::Rect;

struct CleanWidget;

impl Renderable for CleanWidget {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect) {
        // Real paint implementation: fill the bounds with the theme
        // background color and let the runtime's paint_subtree walk
        // handle child widgets.
        let _ = _ctx;
        let _ = _bounds;
    }
}
"#;
    write_file(root.join("crates/openapp-widgets/src/clean.rs"), widget_src);

    // Empty placeholder for the widget crate.
    write_file(
        root.join("crates/openapp-widget/src/lib.rs"),
        "// empty stub for the audit fixture\n",
    );

    let report = audit(&root).expect("audit should succeed against clean fixture");

    assert!(
        report.is_clean(),
        "audit should be clean; got blocking: {:#?}",
        report.blocking_findings
    );
    assert_eq!(report.blocking_findings.len(), 0);
    // Exempt findings: zero too — the FP anchors materialized by
    // `make_fixture` place the substring inside top-level `//!`
    // comments OUTSIDE any paint method body, so the body-scope
    // restriction filters them out.
    assert_eq!(report.exempt_findings.len(), 0);

    fs::remove_dir_all(&root).ok();
}

#[test]
fn self_test_every_pattern_in_sketch_patterns_is_caught() {
    // Verify the audit catches every pattern enumerated in
    // SKETCH_PATTERNS — not just the v0.1 sketch one.
    for &pattern in SKETCH_PATTERNS {
        let root = make_fixture(&format!(
            "pattern_{}",
            pattern.replace([' ', '.', ':'], "_")
        ));

        let widget_src = format!(
            r#"
use openapp_widget::{{PaintCtx, Renderable}};
use openapp_geo::Rect;

struct PatternWidget;

impl Renderable for PatternWidget {{
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect) {{
        // {pattern} — sentinel for the audit.
        let _ = _ctx;
        let _ = _bounds;
    }}
}}
"#
        );
        write_file(
            root.join("crates/openapp-widgets/src/pattern.rs"),
            &widget_src,
        );
        write_file(
            root.join("crates/openapp-widget/src/lib.rs"),
            "// empty stub\n",
        );

        let report =
            audit(&root).unwrap_or_else(|e| panic!("audit failed for pattern {pattern:?}: {e}"));
        assert_eq!(
            report.blocking_findings.len(),
            1,
            "pattern {pattern:?} produced unexpected blocking count: {:#?}",
            report.blocking_findings
        );
        assert_eq!(report.blocking_findings[0].pattern, pattern);

        fs::remove_dir_all(&root).ok();
    }
}
