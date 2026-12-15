//! Self-test for `cargo xtask audit-rustdoc` — Phase 3.3 P3.3.13a-2
//! Sub-deliverable A.
//!
//! ## What this test covers
//!
//! Synthesizes a temporary workspace fixture containing the two scan
//! crates (`crates/openapp-widgets/src/` + `crates/openapp-widget/src/`)
//! and seeds a known false-claim widget — a `pub struct Checkbox` whose
//! rustdoc claims "renders the field label" but whose paint body only
//! calls `fill_rect`. The V-27 linter MUST flag this widget.
//!
//! Why `Checkbox`: the production main has no `pub struct Checkbox`
//! (per P3.3.13a-1 impl doc §"Self-test verdict" — bridged via
//! `FormFieldKind::Toggle` Button). The audit's `widgets_not_found`
//! bucket reports it informationally. In the synthetic fixture we
//! provide the missing `pub struct Checkbox` with a deliberate
//! false claim, so the audit's heuristic catches it.
//!
//! ## Why an integration test
//!
//! The unit tests in `xtask/src/audit_rustdoc.rs` cover the heuristic
//! primitives at unit granularity (whole-word noun matching, brace
//! tracking, escape-marker detection, `audit_one_widget` outcomes
//! against a single fixture file). This integration test exercises
//! the full `audit_widgets` pipeline end-to-end — including:
//!
//! - Directory enumeration (`SCAN_DIRS`).
//! - `.rs` file filtering + recursive walk.
//! - Per-widget dispatch over [`xtask::ap11_widgets::AP11_WIDGETS`].
//! - The `audit_one_widget` heuristic application + the `Finding`
//!   reporting shape.
//! - The escape-marker detection inside a flagged widget.
//!
//! ## Ship-gate contract (P3.3.13a-2 atomic flip)
//!
//! P3.3.13a-1 shipped `run()` informational-only (exit 0 even with
//! findings). P3.3.13a-2 flips the contract: `run()` returns 1 on
//! findings + 0 on clean. This self-test pins the heuristic shape;
//! the `run()` exit-code unit-test inside `audit_rustdoc::tests`
//! (`audit_report_is_clean_iff_findings_empty`) pins the contract.
//! Together they witness the ship-gate semantics end-to-end.
//!
//! ## Hermetic temp-dir pattern
//!
//! Each test creates its workspace fixture under `std::env::temp_dir()`
//! with a unique per-process suffix, runs the audit, then cleans up
//! via the `Drop` of a `TempDirGuard` (same pattern as the
//! `audit_rustdoc::tests` inner unit-test scaffold + the
//! `audit_sketches` self-test).

use std::fs;
use std::path::PathBuf;

use xtask::audit_rustdoc::{audit_widgets, is_v27_ok_escape_present, ESCAPE_MARKER};

/// Hand-rolled tempdir guard (no `tempfile` dep). Cleans up on drop
/// best-effort. Pattern mirrors
/// `xtask::audit_rustdoc::tests::TempDirGuard`.
struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Build a workspace fixture under `temp_dir/<unique>` mirroring the
/// production SCAN_DIRS layout. Returns the guard (holds the path) +
/// the workspace root path.
fn make_fixture(unique: &str) -> (TempDirGuard, PathBuf) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let pid = std::process::id();
    let root = std::env::temp_dir().join(format!(
        "openapp_audit_rustdoc_seam_self_test_{}_{}_{}",
        pid, n, unique
    ));
    if root.exists() {
        let _ = fs::remove_dir_all(&root);
    }
    fs::create_dir_all(root.join("crates/openapp-widgets/src")).expect("create widgets dir");
    fs::create_dir_all(root.join("crates/openapp-widget/src")).expect("create widget dir");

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
    let guard = TempDirGuard(root.clone());
    (guard, root)
}

fn write_file(path: PathBuf, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, body).expect("write file");
}

// SEAM-TEST-TAXONOMY: cell=D13 × L3; kind=mechanism-witness; mechanism=audit_rustdoc heuristic flags synthetic Checkbox widget with false paint-claim in temp-dir fixture — pins V-27 short-paint-body smell detection
#[test]
fn self_test_synthetic_false_claim_widget_is_flagged() {
    // Synthesize a `pub struct Checkbox` (Checkbox is in AP11_WIDGETS
    // but absent from production scan dirs per P3.3.13a-1 impl doc;
    // here we provide it deliberately with a false claim). The
    // rustdoc claims "renders the field label" but the paint body
    // only calls `fill_rect` — the V-27 heuristic must flag this.
    let (_guard, root) = make_fixture("flagged");

    let widget_src = r#"
//! Synthetic Checkbox widget for the V-27 audit self-test.

use openapp_widget::{PaintCtx, Renderable};
use openapp_geo::Rect;

/// Checkbox renders the field label and a toggle indicator.
///
/// (Deliberate false claim — the paint body only fills a rect.)
pub struct Checkbox {
    pub checked: bool,
}

impl Renderable for Checkbox {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &bg);
    }
}
"#;
    write_file(
        root.join("crates/openapp-widgets/src/checkbox.rs"),
        widget_src,
    );

    let report = audit_widgets(&root).expect("audit succeeds against fixture");

    // The synthetic Checkbox MUST be in the `findings` bucket.
    assert!(
        !report.is_clean(),
        "audit should NOT be clean — synthetic false-claim Checkbox must be flagged; \
         findings: {:#?}, clean: {:?}, exempt: {:?}, not-found: {:?}",
        report.findings,
        report.widgets_clean,
        report.widgets_exempt,
        report.widgets_not_found,
    );
    let checkbox_finding = report
        .findings
        .iter()
        .find(|f| f.widget == "Checkbox")
        .expect("Checkbox must appear in findings");
    assert!(
        checkbox_finding
            .file
            .to_string_lossy()
            .ends_with("checkbox.rs"),
        "unexpected file: {:?}",
        checkbox_finding.file
    );
    assert!(
        !checkbox_finding.claims.is_empty(),
        "Finding must record the behavioral claims that triggered the flag"
    );
    // The rationale must cite the text-claim-unsatisfied or short-body
    // shape — whichever fires first (`only fill_rect` short body
    // matches BOTH; the text-claim branch is checked first).
    assert!(
        checkbox_finding.rationale.contains("draw_paragraph")
            || checkbox_finding.rationale.contains("V-27 canonical"),
        "rationale must mention the heuristic that fired; got: {:?}",
        checkbox_finding.rationale
    );
}

// SEAM-TEST-TAXONOMY: cell=D13 × L3; kind=mechanism-witness; mechanism=audit_rustdoc returns exit 0 against fixture containing only legitimate widgets with substantive paint bodies — no false positives at GREEN baseline
#[test]
fn self_test_audit_clean_when_no_synthetic_widgets() {
    // A fixture with no AP11_WIDGETS-named files. Every entry should
    // land in `widgets_not_found` (informational); no flagged findings.
    let (_guard, root) = make_fixture("clean");

    // Leave both scan dirs empty (except for one placeholder file in
    // the widget crate to ensure the SCAN_DIRS enumeration walks
    // something).
    write_file(
        root.join("crates/openapp-widget/src/placeholder.rs"),
        "//! Empty placeholder for the audit fixture.\n",
    );

    let report = audit_widgets(&root).expect("audit succeeds against clean fixture");

    assert!(
        report.is_clean(),
        "audit must be clean; got findings: {:#?}",
        report.findings
    );
    assert_eq!(report.findings.len(), 0);
    assert_eq!(
        report.widgets_clean.len(),
        0,
        "no widgets should be clean when no AP11_WIDGETS-named files exist"
    );
    // Every AP11_WIDGETS entry should be `not_found` in this minimal
    // fixture (no production widget files seeded). The exact length
    // mirrors `AP11_WIDGETS.len()`.
    assert_eq!(
        report.widgets_not_found.len(),
        xtask::ap11_widgets::AP11_WIDGETS.len(),
        "every AP11 entry must surface in widgets_not_found in the empty fixture"
    );
}

// SEAM-TEST-TAXONOMY: cell=D13 × L3; kind=mechanism-witness; mechanism=audit_rustdoc V27-OK escape marker exempts otherwise-flagged widget paint body — pins escape-comment honoring contract
#[test]
fn self_test_escape_marker_exempts_otherwise_flagged_widget() {
    // Same synthetic Checkbox shape as the "flagged" test, but with a
    // `// V27-OK:` escape comment in the rustdoc. The audit MUST move
    // it to `widgets_exempt` instead of `findings`.
    let (_guard, root) = make_fixture("exempt");

    let widget_src = r#"
//! Synthetic Checkbox widget with a V27-OK escape annotation.

use openapp_widget::{PaintCtx, Renderable};
use openapp_geo::Rect;

/// Checkbox renders the field label via a delegated child widget.
///
/// // V27-OK: label rendered via child `Text` widget; the chrome-only
/// // paint body here intentionally calls fill_rect and dispatches via
/// // `register_children` (not visible to this single-file scan).
pub struct Checkbox {
    pub checked: bool,
}

impl Renderable for Checkbox {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        ctx.painter.fill_rect(bounds, &bg);
    }
}
"#;
    write_file(
        root.join("crates/openapp-widgets/src/checkbox.rs"),
        widget_src,
    );

    let report = audit_widgets(&root).expect("audit succeeds against exempt fixture");

    assert!(
        report.is_clean(),
        "exempt widget must NOT be flagged; findings: {:#?}",
        report.findings
    );
    assert!(
        report.widgets_exempt.contains(&"Checkbox"),
        "Checkbox must surface in widgets_exempt; got: {:?}",
        report.widgets_exempt
    );

    // Sanity: the escape marker constant matches the comment shape
    // used in the fixture above.
    assert_eq!(ESCAPE_MARKER, "V27-OK:");
    assert!(is_v27_ok_escape_present(
        "// V27-OK: label rendered via child"
    ));
}
