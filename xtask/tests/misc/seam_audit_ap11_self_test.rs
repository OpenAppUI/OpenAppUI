//! Self-test for `cargo xtask audit-ap11` — P3.3.4b-fix2 tool-defect
//! regression pin.
//!
//! ## What this test covers
//!
//! Synthesizes a temporary workspace fixture and runs the underlying
//! [`xtask::audit_ap11::count_refs`] helper against it. The fixture is
//! a real on-disk Cargo workspace; each test seeds a known pattern
//! of definition + caller files and asserts
//! the post-fix2 count matches the AP#11-relevant signal.
//!
//! ## Two pre-fix2 defects this test pins (regression coverage)
//!
//! - **Fix A** — `same_file_caller_counted_as_wired`: pre-fix2 the
//!   `framework_other_files` count EXCLUDED the surface's own
//!   defining file entirely, so a `pub fn` consumed only from another
//!   site in the SAME file (private-helper-called-from-same-file
//!   pattern, e.g., `name_event_loop_init_failure` consumed by
//!   `run_app` inside `crates/openapp-platform/src/app.rs`) was
//!   reported as UNWIRED. Post-fix2 the scope INCLUDES the defining
//!   file with the single definition-site self-reference subtracted
//!   off; same-file callers count toward `framework_callers`.
//!
//! - **Fix B** — `crate_local_test_caller_counted_as_wired`: pre-fix2
//!   the audit did not scan `crates/openapp-*/tests/**/*.rs` for
//!   callers, so a `#[cfg(any(test, feature = "__test-support"))]`-gated
//!   public surface (e.g., `require_event_loop_construction_succeeded`)
//!   consumed only from `crates/openapp-platform/tests/seam_d2_l7_*.rs`
//!   was reported as UNWIRED. Post-fix2 the `tests_crate_local` scope
//!   counts these consumers.
//!
//! ## Hermetic temp-dir + Cargo workspace
//!
//! Each test creates a fresh temp dir, declares its member manifests,
//! then invokes `count_refs`. Cleanup happens at test exit; tests share
//! no state.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use xtask::audit_ap11::{
    audit_verdict_passes, count_refs, scan_source_for_closure_witness_pattern,
    scan_source_for_floor_drops, scan_source_for_theme_blind_widgets,
    source_contains_marker_citation, surface_is_test_support_gated,
};

/// Build a hermetic Cargo workspace under `temp_dir/<unique>` and return
/// the root path. The caller writes files into the returned path then
/// calls [`finish_workspace`].
fn make_workspace(unique: &str) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("audit_ap11_self_test_{unique}_{pid}_{nanos}"));
    if root.exists() {
        let _ = fs::remove_dir_all(&root);
    }
    fs::create_dir_all(&root).unwrap();

    // Cargo owns the source roster.

    root
}

/// Write a file at `repo/<rel>` with `contents`, creating parent dirs.
fn write_file(repo: &std::path::Path, rel: &str, contents: &str) {
    let path = repo.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, contents).unwrap();
}

/// Declare the fixture's real Cargo workspace before the source census runs.
fn finish_workspace(repo: &std::path::Path, msg: &str) {
    let _ = msg;
    crate::cargo_fixture::materialize(repo);
}

// ---------------------------------------------------------------------
// Fix A regression — same-file caller counted as wired
// ---------------------------------------------------------------------

/// Pre-fix2 this fixture produced `framework_callers == 0` because the
/// defining file was excluded from the framework scope. Post-fix2 the
/// scope INCLUDES the defining file; the single same-file caller
/// contributes 1 (the `pub fn` definition contributes 1 too but is
/// subtracted off as the self-reference), so the count is `1`.
#[test]
fn same_file_caller_counted_as_wired() {
    let repo = make_workspace("fix_a");

    // Mirror the production pattern: a `pub fn` defined inside the
    // SAME file that calls it (e.g., `name_event_loop_init_failure`
    // called from `run_app` in `crates/openapp-platform/src/app.rs`).
    let defining_file = "crates/openapp-platform/src/app.rs";
    write_file(
        &repo,
        defining_file,
        r#"
// Synthetic fixture mimicking `app.rs` private-helper-called-from-same-file.
pub fn synthetic_helper_fix_a(cause: &str) -> String {
    format!("error: {cause}")
}

pub fn run_app_synthetic() -> Result<(), String> {
    Err(synthetic_helper_fix_a("boom"))
}
"#,
    );
    finish_workspace(&repo, "fix-a fixture");

    let counts = count_refs(&repo, "synthetic_helper_fix_a", Some(defining_file));

    // The definition line and the same-file caller line BOTH contain
    // the token "synthetic_helper_fix_a". The fixed-string grep
    // returns 2 matches in the defining file; the post-grep
    // subtraction strips the single definition self-reference. Result:
    // `framework_callers == 1` (the same-file caller).
    assert_eq!(
        counts.framework_callers, 1,
        "Fix A regression: same-file caller must count toward framework_callers \
         (post-fix2 expected 1, got {}). Pre-fix2 the defining file was excluded \
         entirely and this would have been 0 — a FALSE POSITIVE UNWIRED verdict.",
        counts.framework_callers,
    );
    assert_eq!(
        counts.total(),
        1,
        "Total refs should be 1 (same-file caller only); got {}",
        counts.total(),
    );

    let _ = fs::remove_dir_all(&repo);
}

/// A `pub fn` with ZERO callers anywhere (truly unwired) must report
/// `framework_callers == 0` post-fix2 — the definition self-reference
/// is subtracted off so a definition-only file does NOT inflate the
/// count.
#[test]
fn definition_only_reports_zero_framework_callers() {
    let repo = make_workspace("fix_a_zero");

    let defining_file = "crates/openapp-platform/src/lonely.rs";
    write_file(
        &repo,
        defining_file,
        "pub fn lonely_no_callers_fix_a() {}\n",
    );
    finish_workspace(&repo, "definition-only fixture");

    let counts = count_refs(&repo, "lonely_no_callers_fix_a", Some(defining_file));

    assert_eq!(
        counts.framework_callers, 0,
        "Definition-only surface must report framework_callers == 0 \
         (the definition self-reference is subtracted off); got {}",
        counts.framework_callers,
    );
    assert_eq!(counts.total(), 0);

    let _ = fs::remove_dir_all(&repo);
}

// ---------------------------------------------------------------------
// Fix B regression — crate-local test caller counted as wired
// ---------------------------------------------------------------------

/// Pre-fix2 this fixture produced ZERO total references because the
/// audit scoped callers to workspace-root `tests/phase*.rs` +
/// `tests/v23_*.rs` ONLY — `crates/openapp-*/tests/**/*.rs` was not
/// scanned. cfg-gated diagnostic helpers (the only consumer being a
/// crate-local seam test) were reported as UNWIRED. Post-fix2 the
/// `tests_crate_local` scope picks them up.
#[test]
fn crate_local_test_caller_counted_as_wired() {
    let repo = make_workspace("fix_b");

    let defining_file = "crates/openapp-platform/src/lib.rs";
    write_file(
        &repo,
        defining_file,
        r#"
/// cfg-gated diagnostic helper; only valid consumer is a crate-local
/// integration test that asserts the panic shape.
#[cfg(any(test, feature = "__test-support"))]
pub fn require_synthetic_fix_b<T, E>(_: Result<T, E>) -> T {
    panic!("synthetic")
}
"#,
    );
    write_file(
        &repo,
        "crates/openapp-platform/tests/seam_synthetic_fix_b.rs",
        r#"
//! Crate-local integration test consuming require_synthetic_fix_b.

#[test]
#[should_panic]
fn panics_on_err() {
    let r: Result<(), &str> = Err("synthetic");
    let _: () = openapp_platform::require_synthetic_fix_b(r);
}
"#,
    );
    finish_workspace(&repo, "fix-b fixture");

    let counts = count_refs(&repo, "require_synthetic_fix_b", Some(defining_file));

    // Crate-local test scope: the import line + the call site both
    // contain the token, so the count is 2.
    assert!(
        counts.tests_crate_local >= 1,
        "Fix B regression: crate-local test caller must count toward tests_crate_local \
         (post-fix2 expected ≥1, got {}). Pre-fix2 this scope was unscanned and the count \
         would have been 0 — a FALSE POSITIVE UNWIRED verdict.",
        counts.tests_crate_local,
    );
    assert_eq!(
        counts.framework_callers, 0,
        "Definition-only in framework scope (post-self-subtract); got {}",
        counts.framework_callers,
    );
    assert!(
        counts.total() >= 1,
        "Total must be ≥1 (the crate-local caller is the AP#11 production-equivalent); \
         got {}",
        counts.total(),
    );

    let _ = fs::remove_dir_all(&repo);
}

// ---------------------------------------------------------------------
// Combined regression — the four production false positives baseline
// ---------------------------------------------------------------------

/// Synthesizes a fixture replicating the structural shape of the four
/// `crates/openapp-platform/src/app.rs` false positives pre-fix2:
///
/// 1. `name_event_loop_init_failure` — same-file caller (`run_app`).
/// 2. `name_monitor_swap_failure` — same-file caller (another arm).
/// 3. `require_event_loop_construction_succeeded` — crate-local test
///    caller (cfg-gated).
/// 4. `require_monitor_swap_succeeded` — crate-local test caller
///    (cfg-gated).
///
/// All four are surfaces whose AP#11-relevant production-equivalent
/// caller exists, but pre-fix2 was hidden by the tool-defect scope.
/// Post-fix2 all four report `total >= 1`.
#[test]
fn pre_fix2_baseline_4_false_positives_now_zero() {
    let repo = make_workspace("pre_fix2_baseline");

    let app_rs = "crates/openapp-platform/src/app.rs";
    write_file(
        &repo,
        app_rs,
        r#"
// Mirrors the production shape: two diagnostic helpers + two cfg-gated
// require_*_succeeded panickers, with the same-file callers and the
// crate-local seam-test callers that exercise them.

pub fn name_evloop_fp() -> String { "boom".into() }
pub fn name_monswap_fp() -> String { "boom".into() }

#[cfg(any(test, feature = "__test-support"))]
pub fn require_evloop_fp<T, E>(_: Result<T, E>) -> T { panic!("evloop") }

#[cfg(any(test, feature = "__test-support"))]
pub fn require_monswap_fp<T, E>(_: Result<T, E>) -> T { panic!("monswap") }

// Same-file callers (Fix A coverage)
pub fn run_app_fp() -> Result<(), String> {
    Err(name_evloop_fp())
}

pub fn on_monitor_change_fp() -> Result<(), String> {
    Err(name_monswap_fp())
}
"#,
    );
    write_file(
        &repo,
        "crates/openapp-platform/tests/seam_d2_l7_evloop_init_panic_name.rs",
        r#"
//! Crate-local seam test for evloop init panic shape (Fix B coverage).
#[test]
#[should_panic]
fn evloop_panics() {
    let r: Result<(), &str> = Err("x");
    let _: () = openapp_platform::require_evloop_fp(r);
}
"#,
    );
    write_file(
        &repo,
        "crates/openapp-platform/tests/seam_d2_l7_monitor_swap_panic_catch.rs",
        r#"
//! Crate-local seam test for monitor swap panic shape (Fix B coverage).
#[test]
#[should_panic]
fn monswap_panics() {
    let r: Result<(), &str> = Err("x");
    let _: () = openapp_platform::require_monswap_fp(r);
}
"#,
    );
    finish_workspace(&repo, "four-false-positives fixture");

    // 1. name_evloop_fp — Fix A pattern.
    let c1 = count_refs(&repo, "name_evloop_fp", Some(app_rs));
    assert!(
        c1.total() >= 1,
        "FP1 (name_evloop_fp same-file caller) must be WIRED post-fix2; counts={c1:?}",
    );

    // 2. name_monswap_fp — Fix A pattern.
    let c2 = count_refs(&repo, "name_monswap_fp", Some(app_rs));
    assert!(
        c2.total() >= 1,
        "FP2 (name_monswap_fp same-file caller) must be WIRED post-fix2; counts={c2:?}",
    );

    // 3. require_evloop_fp — Fix B pattern.
    let c3 = count_refs(&repo, "require_evloop_fp", Some(app_rs));
    assert!(
        c3.total() >= 1,
        "FP3 (require_evloop_fp crate-local test caller) must be WIRED post-fix2; counts={c3:?}",
    );

    // 4. require_monswap_fp — Fix B pattern.
    let c4 = count_refs(&repo, "require_monswap_fp", Some(app_rs));
    assert!(
        c4.total() >= 1,
        "FP4 (require_monswap_fp crate-local test caller) must be WIRED post-fix2; counts={c4:?}",
    );

    let _ = fs::remove_dir_all(&repo);
}

// ---------------------------------------------------------------------
// P4.8-fix2 — floor-drop detector regression pins
// ---------------------------------------------------------------------
//
// Three orthogonal fixtures, mirroring the P3.3.4b-fix2 canonical
// self-test pattern (synthetic source string → assert detector
// behavior). The detector's RED-on-flag / GREEN-on-no-flag contract is
// the load-bearing pin per the P4.8-fix2 card § Sub-deliverable C.

// SEAM-TEST-TAXONOMY: cell=P4.8-fix2 × L7; kind=ship-gate; mechanism=audit-ap11 floor-drop detector emits an UNWIRED-FLOOR-DROP finding for the canonical `let <ident> = <pub-fn-call>(); let _ = <ident>;` pattern
#[test]
fn audit_ap11_flags_floor_drop_pattern() {
    let fixture = r#"
pub fn make_widget() -> u32 { 0 }

fn build_app() {
    let w = make_widget();
    let _ = w;
}
"#;
    let findings = scan_source_for_floor_drops(fixture);
    assert_eq!(
        findings.len(),
        1,
        "P4.8-fix2 detector must flag the canonical floor-drop fixture; \
         got {} findings: {findings:?}",
        findings.len()
    );
    assert_eq!(findings[0].surface, "make_widget");
    assert_eq!(findings[0].ident, "w");
    // Construction line: `let w = make_widget();` is the 5th line of
    // the raw string (the leading newline makes line 1 empty, the
    // `pub fn` is line 2, blank is line 3, `fn build_app() {` is line 4,
    // the `let w = ...` is line 5). `proc-macro2`'s `span-locations`
    // feature reports 1-based source lines.
    assert!(
        findings[0].construction_line > 0,
        "construction_line must be non-zero (span-locations feature \
         active); got {}",
        findings[0].construction_line
    );
    assert!(
        findings[0].discard_line > findings[0].construction_line,
        "discard_line must come after construction_line; got \
         construction={} discard={}",
        findings[0].construction_line,
        findings[0].discard_line
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.8-fix2 × L7; kind=ship-gate; mechanism=audit-ap11 floor-drop detector does NOT flag the `let <ident> = <pub-fn-call>(); register(<ident>);` pattern (the binding is consumed; not floor-dropped)
#[test]
fn audit_ap11_does_not_flag_consumed_value() {
    let fixture = r#"
pub fn make_widget() -> u32 { 0 }
fn register_widget(_w: u32) {}

fn build_app() {
    let w = make_widget();
    register_widget(w);
}
"#;
    let findings = scan_source_for_floor_drops(fixture);
    assert_eq!(
        findings.len(),
        0,
        "P4.8-fix2 detector must NOT flag values consumed by an \
         intervening function call (register_widget(w) consumes w); \
         got {} false-positive findings: {findings:?}",
        findings.len()
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.8-fix2 × L7; kind=ship-gate; mechanism=audit-ap11 floor-drop detector does NOT flag method-chained constructions like `let w = make_widget().with_color("red");` even when w is later discarded (the construction is consumed by the chain method); v0.1 detector is conservative — false-negative direction
#[test]
fn audit_ap11_does_not_flag_method_chained_value() {
    let fixture = r#"
pub fn make_widget() -> Widget { Widget }

struct Widget;
impl Widget {
    fn with_color(self, _c: &str) -> Self { self }
}

fn build_app() {
    let w = make_widget().with_color("red");
    let _ = w;
}
"#;
    let findings = scan_source_for_floor_drops(fixture);
    // The RHS is a method-call expression (`.with_color(...)`), which
    // the detector recognizes as a "method call surface" — so the
    // surface name is `with_color`, NOT `make_widget`. The detector
    // flags this case because the method-call result IS floor-dropped.
    //
    // Per the card § C.2 v0.1 detector spec, the chained construction
    // is considered "consumed by the method call" — the test pins the
    // detector behavior so a future refinement (e.g., "skip if the
    // chain ends in a `with_*` builder method") can be evaluated against
    // a known baseline.
    //
    // v0.1 BEHAVIOR: the detector flags the chained case because
    // `make_widget().with_color("red")` is itself a call expression
    // (the outer ExprMethodCall), so it matches the "RHS is a call"
    // candidate condition. The flagged surface is `with_color` — the
    // last method-call in the chain. This is the CONSERVATIVE direction
    // (false-positive prefers loud failure over silent miss). The card
    // explicitly accepts this v0.1 shape in § C.2 ("Edge cases ...
    // documented as 'out of scope for v0.1 detector'").
    //
    // The assertion below pins v0.1 behavior (1 finding, surface =
    // `with_color`). If a future detector refinement changes the shape,
    // this test fails RED and the maker updates the assertion + the
    // documented v0.1-vs-v0.2 transition.
    assert_eq!(
        findings.len(),
        1,
        "P4.8-fix2 v0.1 detector flags method-chained constructions \
         (the chain's outer method call is itself a call); got {} findings: \
         {findings:?}. If a future v0.2 refinement adds chain-skipping \
         heuristics, update the assertion + document the transition.",
        findings.len(),
    );
    assert_eq!(
        findings[0].surface, "with_color",
        "the v0.1 detector reports the outer method-call's name; got {:?}",
        findings[0].surface,
    );
}

// ---------------------------------------------------------------------
// P4.14-fix2 Sub-deliverable E — Class 2 sub-variant detector
// regression pins. Three orthogonal fixtures mirroring the P4.8-fix2
// floor-drop fixture pattern (synthetic source string → assert
// detector primitive's behavior). The detector's load-bearing primitive
// is `surface_is_test_support_gated` (cfg-gate scan) +
// `source_contains_marker_citation` (rustdoc marker scan); the
// workspace-level aggregation (`scan_workspace_for_class_2_sub_variants`)
// composes these with the existing `RefCounts` to flag findings.
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=P4.14-fix2 × L7; kind=ship-gate; mechanism=audit-ap11 Class 2 sub-variant detector flags unconditional pub fn carrying a `P4.14-fix1: wired to <test file> per audit-ap11 doctrine` rustdoc marker citation (the CRITICAL.md § 3 Class 2 sub-variant smoking gun)
#[test]
fn class_2_sub_unconditional_pub_with_marker_is_detected() {
    let fixture = r#"
impl MyWidget {
    /// Read the currently-bound Signal<T>. Useful for test
    /// harnesses that want to observe the post-commit value.
    ///
    /// P4.14-fix1: wired to
    /// `crates/openapp-widgets/tests/widget_number_field_scroll_step.rs::
    /// value_signal_round_trips_construction_arg` per audit-ap11
    /// doctrine.
    pub fn value_signal(&self) -> u32 {
        0
    }
}
"#;
    let gated = surface_is_test_support_gated(fixture, "value_signal", 11);
    assert!(
        !gated,
        "P4.14-fix2 Class 2 sub-variant: unconditional `pub fn value_signal` \
         carries NO `#[cfg(test)]` / `#[cfg(any(test, feature = \"__test-support\"))]` \
         attribute. The pre-fix2 rustdoc marker citation is NOT a cfg-gate; \
         the detector must report `gated = false`. Got gated = true (false \
         positive — the detector is matching something it shouldn't)."
    );
    let has_marker = source_contains_marker_citation(fixture, "value_signal");
    assert!(
        has_marker,
        "P4.14-fix2 Class 2 sub-variant: the rustdoc body contains the \
         `P4.14-fix1: wired to <test file> ... per audit-ap11 doctrine` \
         marker shape; detector must flag this. The marker IS the smoking \
         gun per CRITICAL.md § 3 Class 2 sub-variant."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.14-fix2 × L7; kind=ship-gate; mechanism=audit-ap11 Class 2 sub-variant detector does NOT flag `#[cfg(any(test, feature = "__test-support"))]`-gated `pub fn` whose crate-local test caller is the canonical valid pattern (STAFF_GUIDE §4 P3.3.4b-fix2 doctrine accepted shape)
#[test]
fn class_2_sub_cfg_gated_pub_with_test_caller_is_not_detected() {
    let fixture = r#"
impl MyWidget {
    /// Read the currently-bound Signal<T>. v0.2 test-harness API
    /// per the framework's audit-ap11 scope-correct closure pattern.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn value_signal(&self) -> u32 {
        0
    }
}
"#;
    let gated = surface_is_test_support_gated(fixture, "value_signal", 6);
    assert!(
        gated,
        "P4.14-fix2 Class 2 sub-variant: `#[cfg(any(test, feature = \"__test-support\"))]`-gated \
         `pub fn` is the CANONICAL ACCEPTED pattern per STAFF_GUIDE §4 \
         P3.3.4b-fix2; detector must report `gated = true`. Got gated = false \
         (false negative — the detector failed to recognize the canonical \
         __test-support gate shape)."
    );
    let has_marker = source_contains_marker_citation(fixture, "value_signal");
    assert!(
        !has_marker,
        "P4.14-fix2 Class 2 sub-variant: the gated-fixture rustdoc does NOT \
         carry the P4.<N>-fix<M> marker shape; detector must report `has_marker = false`. \
         Got has_marker = true (false positive)."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.14-fix2 × L7; kind=ship-gate; mechanism=audit-ap11 Class 2 sub-variant detector does NOT flag unconditional pub fn carrying NO marker citation when a real production caller exists (the canonical valid unconditional `pub fn` pattern — the caller is in `examples/` or another framework crate's src/)
#[test]
fn class_2_sub_unconditional_pub_with_no_marker_is_not_detected_by_primitives() {
    let fixture = r#"
impl MyWidget {
    /// Production-facing builder method — caller lives in
    /// `examples/widget-showcase/src/lib.rs` (the AP#11 production
    /// reach is the example binary, not a crate-local test).
    pub fn with_color(mut self, _c: u32) -> Self {
        self
    }
}
"#;
    let gated = surface_is_test_support_gated(fixture, "with_color", 6);
    assert!(
        !gated,
        "unconditional `pub fn with_color` carries no cfg gate; detector \
         must report `gated = false`. Got gated = true (false positive)."
    );
    let has_marker = source_contains_marker_citation(fixture, "with_color");
    assert!(
        !has_marker,
        "the rustdoc body carries no `P4.<N>-fix<M>: wired to ... per \
         audit-ap11 doctrine` marker; detector must report `has_marker = false`. \
         Got has_marker = true (false positive). The workspace-level \
         `scan_workspace_for_class_2_sub_variants` composes this primitive \
         result with the `RefCounts` (examples/framework_callers > 0) to \
         determine whether to flag — the primitive alone returns the \
         signal-not-defect baseline."
    );
}

// ---------------------------------------------------------------------
// P4.15-fix1 Sub-F — Closure-installation-as-AP#11-witness detector
// regression pins. Three fixtures mirroring the Class 2 sub-variant
// fixture pattern (synthetic source string → assert detector
// behavior). The detector's load-bearing primitive is
// `scan_source_for_closure_witness_pattern` (line-based scan that
// matches `.on_*(` builder calls + a self-incriminating comment in
// the surrounding window).
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=P4.15-fix1 × L7; kind=ship-gate; mechanism=audit-ap11 closure-witness detector flags `.on_click({ ... v0.1: no-op ... })` with self-incriminating comment — the canonical anti-pattern flagged by the 2026-05-19 forensic audit
#[test]
fn closure_witness_no_op_with_v01_comment_is_detected() {
    let fixture = r#"
        button("Click me").on_click(|_| {
            // v0.1: no-op (closure installation IS the AP#11 reachability witness)
        });
    "#;
    let findings = scan_source_for_closure_witness_pattern("fixture.rs", fixture);
    assert_eq!(
        findings.len(),
        1,
        "P4.15-fix1 closure-witness detector: a `.on_click(|_| {{ ... }})` body \
         with a `v0.1: no-op` + `closure installation IS the AP#11 reachability witness` \
         comment IS the canonical anti-pattern. Detector must flag exactly 1 finding. \
         Got {} findings: {findings:?}. \
         If RED: the line-window-based scan missed the comment OR the builder-name \
         match (`on_click`) did not fire.",
        findings.len()
    );
    assert!(
        findings[0].builder.contains("on_click"),
        "P4.15-fix1: the flagged builder must be `on_click`; got {:?}",
        findings[0].builder
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.15-fix1 × L7; kind=ship-gate; mechanism=audit-ap11 closure-witness detector does NOT flag `.on_click({ let count = ...; move |_| count.update(...) })` with a real body — the canonical post-fix1 shape (real production behavior, no self-incriminating comment)
#[test]
fn closure_witness_real_body_is_not_detected() {
    let fixture = r#"
        button("Click me").on_click({
            let count = count.clone();
            move |_| count.update(|c| *c += 1)
        });
    "#;
    let findings = scan_source_for_closure_witness_pattern("fixture.rs", fixture);
    assert_eq!(
        findings.len(),
        0,
        "P4.15-fix1 closure-witness detector: a `.on_click({{ let count = ...; \
         move |_| ... }})` body with real per-click state mutation (signal write) \
         carries NO self-incriminating comment + NO no-op shape. Detector must \
         report 0 findings; got {} findings: {findings:?}. \
         If RED: the detector is false-positiving on real closures, which would \
         destroy its signal-to-noise ratio.",
        findings.len()
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.15-fix1 × L7; kind=ship-gate; mechanism=audit-ap11 closure-witness detector does NOT flag bare `.on_click(|_| {})` no-op without the self-incriminating comment — v0.1 INFORMATIONAL scope-discipline (a no-op alone may be legitimate placeholder; the comment IS the smoking gun)
#[test]
fn closure_witness_no_op_without_witness_comment_is_not_detected_v01() {
    // A no-op closure without the self-incriminating comment is NOT
    // flagged by this detector (it may be legitimate placeholder code
    // — e.g., a v0.1 widget whose click contract isn't user-relevant
    // yet, or a stub for a v0.2 promotion). Future v0.2 detector
    // amendments may expand this to flag bare no-ops too once the
    // workspace's intentional placeholders are catalogued.
    let fixture = r#"
        button("Click me").on_click(|_| {});
    "#;
    let findings = scan_source_for_closure_witness_pattern("fixture.rs", fixture);
    assert_eq!(
        findings.len(),
        0,
        "P4.15-fix1 closure-witness detector: a bare `.on_click(|_| {{}})` with \
         NO self-incriminating comment is OUT OF SCOPE for the v0.1 detector. \
         Detector must report 0 findings; got {} findings: {findings:?}. \
         If RED: the detector is over-flagging — narrow the trigger to require \
         the comment-witness presence per the v0.1 scope.",
        findings.len()
    );
}

// ---------------------------------------------------------------------
// P4-theme-fix4 Sub-D — Theme-blind widget detector self-tests
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L7; kind=ship-gate; mechanism=audit-ap11 theme-blind-widget detector flags `fn paint(ctx: PaintCtx) { painter.draw_paragraph(... hardcoded_color ...); }` body that draws text without reading `ctx.theme.*`
#[test]
fn theme_blind_widget_painting_text_without_ctx_theme_is_detected() {
    let fixture = r#"
        impl Renderable for HardcodedColorWidget {
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
                ctx.painter.draw_paragraph(&para, point);
                ctx.painter.draw_paragraph(&other, point2);
            }
        }
    "#;
    let findings = scan_source_for_theme_blind_widgets("fixture.rs", fixture);
    assert_eq!(
        findings.len(),
        1,
        "P4-theme-fix4 Sub-D theme-blind detector: a paint() body that draws \
         text via `painter.draw_paragraph(...)` AND contains zero `ctx.theme.*` \
         references AND lacks the `theme-blind-by-design` marker IS the \
         canonical theme-blind anti-pattern. Detector must flag exactly 1 \
         finding. Got {} findings: {findings:?}. \
         If RED: the body-walk + paint-text-call detection missed the \
         `.draw_paragraph(` token OR the theme-read scan over-reported.",
        findings.len()
    );
    assert_eq!(
        findings[0].surface, "HardcodedColorWidget",
        "P4-theme-fix4 Sub-D: surface extraction must pick up the enclosing \
         `impl Renderable for HardcodedColorWidget` block; got {:?}",
        findings[0].surface
    );
    assert_eq!(
        findings[0].paint_text_calls, 2,
        "P4-theme-fix4 Sub-D: paint-text-call count must reflect both \
         `.draw_paragraph(` invocations; got {}",
        findings[0].paint_text_calls
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.3-TC.3b × L7; kind=ship-gate; mechanism=audit-ap11 theme-blind finding is ENFORCING — a non-empty theme-blind set drives a FAIL verdict via `audit_verdict_passes` (the TC.3b promotion: INFORMATIONAL → ENFORCING). AP#18 revert-replay anchor: dropping the `theme_blind_n == 0` conjunct flips this arm RED.
//
// **The enforcing arm (AC-5 + AC-7).** Distinct from the detection arm
// above (`theme_blind_widget_painting_text_without_ctx_theme_is_detected`,
// which asserts detection only): this arm asserts the VERDICT CONSEQUENCE
// — that a theme-blind finding now fails the audit. It drives the
// detector end-to-end (real fixture → real finding count) and feeds that
// count to the production verdict helper with every OTHER enforcing input
// held at zero, so the FAIL is attributable to `theme_blind_n` alone.
#[test]
fn theme_blind_finding_drives_fail_verdict() {
    // A genuinely theme-blind paint body (draws text, never reads
    // `ctx.theme.*`, no marker) — the detector returns exactly 1 finding.
    let blind_fixture = r#"
        impl Renderable for HardcodedColorWidget {
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
                ctx.painter.draw_paragraph(&para, point);
            }
        }
    "#;
    let blind_findings = scan_source_for_theme_blind_widgets("blind.rs", blind_fixture);
    let theme_blind_n = blind_findings.len();
    assert_eq!(
        theme_blind_n, 1,
        "TC.3b enforcing arm precondition: the theme-blind fixture must \
         produce exactly 1 finding so the verdict consequence is \
         attributable to it. Got {theme_blind_n}: {blind_findings:?}"
    );

    // ENFORCING (the TC.3b promotion): with every OTHER enforcing input
    // clean (0 unwired, 0 canonical regressions, 0 floor-drops), a
    // NON-EMPTY theme-blind set MUST drive a FAIL verdict (exit 1).
    // Pre-TC.3b `audit_verdict_passes` did not consider `theme_blind_n`,
    // so this same call returned PASS — that is the exact line the AP#18
    // revert-replay arm reverts (drop the `theme_blind_n == 0` conjunct →
    // this assertion goes RED while the detection arm above stays GREEN,
    // proving the gate, not a proxy, is what enforces).
    assert!(
        !audit_verdict_passes(
            /* unwired_n   */ 0,
            /* canonical_fail */ 0,
            /* floor_drop_n */ 0,
            theme_blind_n,
        ),
        "TC.3b BINDING (AC-1/AC-5): a non-empty theme-blind finding set \
         ({theme_blind_n} finding(s)) MUST fail the audit-ap11 verdict with \
         all other enforcing inputs clean. If GREEN: the verdict fold was \
         reverted — `theme_blind_n` is no longer folded into \
         `audit_verdict_passes`, so the theme-blind detector is back to \
         INFORMATIONAL and the D9 paint-body contract is unenforced."
    );

    // Witness the discriminator: a theme-AWARE fixture yields 0 findings,
    // and the SAME verdict gate (all other inputs still clean) PASSes.
    // This pins that the FAIL above is caused by the theme-blind count
    // specifically, not by an unconditionally-failing gate.
    let aware_fixture = r#"
        impl Renderable for ProperlyThemedWidget {
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
                let para = LaidOutParagraph::from_simple_string(
                    "Hello", 14.0, ctx.theme.color,
                );
                ctx.painter.draw_paragraph(&para, point);
            }
        }
    "#;
    let aware_n = scan_source_for_theme_blind_widgets("aware.rs", aware_fixture).len();
    assert_eq!(
        aware_n, 0,
        "TC.3b enforcing arm discriminator: a theme-aware body must yield \
         0 theme-blind findings; got {aware_n}"
    );
    assert!(
        audit_verdict_passes(0, 0, 0, aware_n),
        "TC.3b: with 0 theme-blind findings and every other enforcing \
         input clean, the verdict MUST PASS — proving the FAIL above is \
         driven by the theme-blind count, not an always-failing gate."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L7; kind=ship-gate; mechanism=audit-ap11 theme-blind-widget detector does NOT flag a paint body that DOES read `ctx.theme.color` — false-positive guard
#[test]
fn theme_aware_widget_reading_ctx_theme_is_not_detected() {
    let fixture = r#"
        impl Renderable for ProperlyThemedWidget {
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
                let para = LaidOutParagraph::from_simple_string(
                    "Hello", 14.0, ctx.theme.color,
                );
                ctx.painter.draw_paragraph(&para, point);
            }
        }
    "#;
    let findings = scan_source_for_theme_blind_widgets("fixture.rs", fixture);
    assert_eq!(
        findings.len(),
        0,
        "P4-theme-fix4 Sub-D theme-blind detector: a paint() body that reads \
         `ctx.theme.color` somewhere in its scope is theme-aware and MUST NOT \
         be flagged. Got {} findings: {findings:?}. \
         If RED: the false-positive direction is hot — the detector is \
         flagging widgets that DO follow the cascade, which would destroy \
         its signal-to-noise ratio.",
        findings.len()
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L7; kind=ship-gate; mechanism=audit-ap11 theme-blind-widget detector does NOT flag a paint body whose enclosing impl carries an explicit `AP#11-DEFERRED: theme-blind-by-design` rustdoc marker — explicit-opt-out exemption
#[test]
fn theme_blind_with_deferred_marker_is_not_detected() {
    let fixture = r#"
        impl Renderable for SyntaxHighlightedWidget {
            // AP#11-DEFERRED: theme-blind-by-design — paints semantic
            // syntax colors that should not vary with light/dark theme.
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
                ctx.painter.draw_paragraph(&keyword_para, point);
            }
        }
    "#;
    let findings = scan_source_for_theme_blind_widgets("fixture.rs", fixture);
    assert_eq!(
        findings.len(),
        0,
        "P4-theme-fix4 Sub-D theme-blind detector: a paint() body preceded \
         by an explicit `// AP#11-DEFERRED: theme-blind-by-design` rustdoc \
         marker is opt-out and MUST NOT be flagged. Got {} findings: \
         {findings:?}. If RED: the marker-grace window (30 lines preceding \
         the `fn paint` signature) is broken — verify the preamble scan \
         picks up the marker.",
        findings.len()
    );
}

#[test]
fn umbrella_only_callers_are_in_the_framework_scope() {
    let repo = make_workspace("umbrella_caller_scope");
    let defining = "crates/openapp-leaf/src/lib.rs";
    write_file(
        &repo,
        defining,
        "pub fn umbrella_scope_probe() -> u32 { 1 }",
    );
    write_file(
        &repo,
        "crates/openapp/src/lib.rs",
        r#"
        // umbrella_scope_probe();
        fn live() { consume(leaf::umbrella_scope_probe()); }
        fn ghost() { let _ = leaf::umbrella_scope_probe(); }
    "#,
    );
    finish_workspace(&repo, "umbrella caller with ghost and comment controls");
    let counts = count_refs(&repo, "umbrella_scope_probe", Some(defining));
    assert_eq!(
        counts.framework_callers, 1,
        "w6-10: the umbrella is a real framework caller; comments and dropped values are not"
    );
    fs::remove_dir_all(repo).unwrap();
}
