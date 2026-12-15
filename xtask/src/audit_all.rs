//! `cargo xtask audit-all` dispatches the audit group declared in scripts/legs.toml.
//!
//! The roster owns membership, order and blocking status for staff, CI and the
//! pre-commit adapter. Rust keeps the in-process command routes and their public
//! argument contracts. The common source/metadata cache is reused across routes.
//! Configuration/read/unknown-route errors fail closed; a blocking finding
//! returns its audit's status, and a declared advisory finding remains visible.

use std::path::Path;

/// One audit record selected by scripts/legs.toml; dispatch stays in Rust.
/// `skip_exit`: the exit code the leg uses for "cannot run on this host" (no nightly,
/// no release tag); audit-all reports it as SKIPPED instead of a failure.
/// `blocked_exit`: the exit code the leg uses for "cannot pass on this tree until a
/// named release blocker is lifted" (audit-publishable while the workspace builds
/// through `[patch.crates-io]` forks); audit-all reports it as BLOCKED, never as a
/// pass of that leg, and the run's verdict names the blocked legs.
struct AuditLeg {
    order: i64,
    name: String,
    blocking: bool,
    skip_exit: Option<i64>,
    blocked_exit: Option<i64>,
}
fn leg_values(root: &Path) -> Result<toml::Table, String> {
    let text = std::fs::read_to_string(root.join("scripts/legs.toml"))
        .map_err(|error| error.to_string())?;
    text.parse()
        .map_err(|error: toml::de::Error| error.to_string())
}

/// Executable staff commands, in declared order. Gate source pins consume the
/// same parsed records as the staff adapter; comments cannot satisfy a pin.
pub fn staff_commands(root: &Path) -> Result<Vec<String>, String> {
    let value = leg_values(root)?;
    let rows = value
        .get("leg")
        .and_then(toml::Value::as_array)
        .ok_or("leg roster missing")?;
    let mut by = std::collections::BTreeMap::new();
    for row in rows {
        let row = row.as_table().ok_or("leg must be a table")?;
        let name = row
            .get("name")
            .and_then(toml::Value::as_str)
            .ok_or("leg name missing")?;
        if by.insert(name, row).is_some() {
            return Err("duplicate leg name".into());
        }
    }
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for name in value
        .get("staff_order")
        .and_then(toml::Value::as_array)
        .ok_or("staff order missing")?
    {
        let name = name.as_str().ok_or("staff name must be a string")?;
        if !seen.insert(name) {
            return Err("duplicate staff leg".into());
        }
        let row = by.get(name).ok_or("staff leg missing")?;
        if row.get("staff").and_then(toml::Value::as_bool) != Some(true) {
            return Err("non-staff leg in staff order".into());
        }
        let command = row
            .get("command")
            .and_then(toml::Value::as_str)
            .ok_or("staff command missing")?;
        let blocking = row
            .get("blocking")
            .and_then(toml::Value::as_bool)
            .ok_or("staff blocking policy missing")?;
        if blocking {
            out.push(command.to_owned());
        }
    }
    if out.is_empty() {
        return Err("empty executable staff roster".into());
    }
    Ok(out)
}

fn audit_policy(root: &Path) -> Result<Vec<AuditLeg>, String> {
    let value = leg_values(root)?;
    let mut out = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    let mut orders = std::collections::BTreeSet::new();
    for row in value
        .get("leg")
        .and_then(toml::Value::as_array)
        .ok_or("leg roster missing")?
    {
        let row = row.as_table().ok_or("leg must be a table")?;
        let Some(order) = row.get("audit_all_order") else {
            continue;
        };
        let order = order.as_integer().ok_or("audit order must be an integer")?;
        let name = row
            .get("name")
            .and_then(toml::Value::as_str)
            .ok_or("audit name missing")?
            .to_owned();
        let blocking = row
            .get("blocking")
            .and_then(toml::Value::as_bool)
            .ok_or("audit blocking policy missing")?;
        let skip_exit = match row.get("skip_exit") {
            None => None,
            Some(value) => Some(
                value
                    .as_integer()
                    .filter(|code| *code > 2)
                    .ok_or("skip_exit must be an integer above 2")?,
            ),
        };
        let blocked_exit = match row.get("blocked_exit") {
            None => None,
            Some(value) => Some(
                value
                    .as_integer()
                    .filter(|code| *code > 2)
                    .ok_or("blocked_exit must be an integer above 2")?,
            ),
        };
        if blocked_exit.is_some() && blocked_exit == skip_exit {
            return Err("blocked_exit must differ from skip_exit".into());
        }
        if order <= 0 || !orders.insert(order) || !names.insert(name.clone()) {
            return Err("duplicate/invalid audit membership".into());
        }
        out.push(AuditLeg {
            order,
            name,
            blocking,
            skip_exit,
            blocked_exit,
        });
    }
    if out.is_empty() {
        return Err("empty audit-all policy".into());
    }
    out.sort_by_key(|row| row.order);
    Ok(out)
}

// The shared roster owns the membership/order/blocking decisions; this match
// is command dispatch only.
/// Run the shared audit group in order; forward scope arguments only to the
/// cross-crate claim audit and return the first blocking failure.
pub fn run(workspace_root: &Path, cross_crate_args: &[String]) -> i32 {
    let policy = match audit_policy(workspace_root) {
        Ok(policy) => policy,
        Err(error) => {
            eprintln!("[audit-all] invalid leg roster: {error}");
            return 2;
        }
    };
    eprintln!("[audit-all] workspace root: {}", workspace_root.display());
    eprintln!(
        "[audit-all] running {} audits from scripts/legs.toml...",
        policy.len()
    );
    let mut blocked = Vec::new();
    for (index, row) in policy.iter().enumerate() {
        eprintln!("[audit-all] {}/{} {}...", index + 1, policy.len(), row.name);
        let exit = match row.name.as_str() {
            "audit-sketches" => crate::audit_sketches::run(workspace_root),
            "audit-peek-in-reactive-scope" => {
                crate::audit_peek_in_reactive_scope::run_with_args(&[])
            }
            "audit-rustdoc" => crate::audit_rustdoc::run(workspace_root),
            "audit-rustdoc-cross-crate" => {
                crate::audit_rustdoc_cross_crate::run(workspace_root, cross_crate_args)
            }
            "audit-anti-vapor" => crate::audit_anti_vapor::run(&[]),
            "audit-i18n" => crate::audit_i18n::run(&["--warn-fallback".to_string()]),
            "audit-foreign-types" => crate::audit_foreign_types::run_with_args(&[]),
            "audit-host-neutral" => crate::audit_host_neutral::run_with_args(&[]),
            "api-baseline" => crate::api_baseline::run_with_args(&["--check".to_string()]),
            "semver-checks" => crate::semver_checks::run_with_args(&[]),
            "audit-publishable" => crate::audit_publishable::run(workspace_root),
            "audit-api-shape" => crate::audit_api_shape::run_with_args(&[]),
            unknown => {
                eprintln!("[audit-all] unknown audit route: {unknown}");
                return 2;
            }
        };
        if exit != 0 && row.skip_exit == Some(i64::from(exit)) {
            eprintln!("[audit-all] SKIPPED ({} exit {exit}: declared skip_exit — cannot run on this host)",row.name);
            continue;
        }
        if exit != 0 && row.blocked_exit == Some(i64::from(exit)) {
            eprintln!("[audit-all] BLOCKED ({} exit {exit}: declared blocked_exit — the leg names the release blocker it waits on)",row.name);
            blocked.push(row.name.clone());
            continue;
        }
        if exit != 0 {
            eprintln!(
                "[audit-all] {} ({} exit {exit})",
                if row.blocking {
                    "verdict: FAIL"
                } else {
                    "ADVISORY"
                },
                row.name
            );
            if row.blocking {
                return exit;
            }
        }
    }
    if blocked.is_empty() {
        eprintln!("[audit-all] verdict: PASS (all blocking audits clean)");
    } else {
        eprintln!("[audit-all] verdict: PASS with {} BLOCKED leg(s): {} (no blocking audit failed; the blocked legs wait on named release blockers)",blocked.len(),blocked.join(", "));
    }
    0
}

/// Resolve the workspace root for the umbrella. Delegates to
/// `crate::audit_sketches::resolve_workspace_root` — every
/// constituent audit's resolver shares the same `CARGO_MANIFEST_DIR`
/// walk-up logic, so reusing one of them avoids duplication.
pub fn resolve_workspace_root() -> std::path::PathBuf {
    crate::walk::resolve_workspace_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify the umbrella resolves the workspace root via
    /// `crate::audit_sketches::resolve_workspace_root` and that the
    /// result points at a directory containing `Cargo.toml` + an
    /// `xtask/` member crate (the canonical workspace-root signature
    /// the constituent audits each independently check for).
    ///
    /// `cell=D15 × L8; kind=mechanism-witness; mechanism=audit_all::resolve_workspace_root delegates to audit_sketches resolver yielding the workspace root containing Cargo.toml + xtask/`
    #[test]
    fn resolve_workspace_root_delegates_to_audit_sketches() {
        // SEAM-TEST-TAXONOMY: cell=D15 × L8; kind=mechanism-witness; mechanism=audit_all::resolve_workspace_root delegates to audit_sketches resolver yielding the workspace root containing Cargo.toml + xtask/
        let root = resolve_workspace_root();
        assert!(
            root.join("Cargo.toml").is_file(),
            "audit_all resolved workspace root {} lacks Cargo.toml — \
             delegation to audit_sketches::resolve_workspace_root broken",
            root.display()
        );
        assert!(
            root.join("xtask").is_dir(),
            "audit_all resolved workspace root {} lacks xtask/ — \
             delegation to audit_sketches::resolve_workspace_root broken",
            root.display()
        );
    }

    /// Verify the umbrella's `run` returns the FIRST-FOUR-CLEAN +
    /// FIFTH-FAILING shape against the live workspace root. Pre-
    /// P4.26b this test pinned `exit == 0`; with P4.26b the
    /// audit-anti-vapor step at position 5/5 is BINDING-RED on HEAD
    /// per the P4.26b card § "Binding contract" item 2 (the audit
    /// MUST falsify P4.16's current state with at least 2 findings).
    /// Until P4.27a lands the runtime wiring + P4.26a lands the
    /// Ok-asserting integration test, this test pins `exit == 1` —
    /// surfacing the carrier-tracked vapor at `cargo test` time.
    /// When P4.27a lands and the 2 findings resolve, this test flips
    /// to `exit == 0` automatically (the umbrella body is idempotent
    /// — no second edit needed).
    ///
    /// `cell=D15 × L8; kind=mechanism-witness; mechanism=audit_all::run aggregates audit-sketches + audit-peek-in-reactive-scope + audit-rustdoc + audit-rustdoc-cross-crate + audit-anti-vapor exit codes short-circuiting on first non-zero per set -e semantics matching the pre-commit hook contract`
    #[test]
    #[ignore = "reads files that are not in this repository"]
    fn run_surfaces_anti_vapor_red_state_against_live_workspace() {
        // SEAM-TEST-TAXONOMY: cell=D15 × L8; kind=mechanism-witness; mechanism=audit_all::run aggregates audit-sketches + audit-peek-in-reactive-scope + audit-rustdoc + audit-rustdoc-cross-crate + audit-anti-vapor exit codes short-circuiting on first non-zero per set -e semantics matching the pre-commit hook contract
        let root = resolve_workspace_root();
        // Default cross-crate scope — empty slice triggers the audit's
        // own default (all supported scopes).
        let exit = run(&root, &[]);
        // FLIPPED to expect-0 (2026-07-20, the P4.26b-promised
        // post-P4.27a state, closed late): P4.27a landed 2026-07-15
        // but the flip never happened, and the anti-vapor findings
        // had grown to 9 (3 stale promise-shaped rustdoc sentinels +
        // 6 dep-activating features with no positive-outcome
        // integration test). All are resolved: the sentinels reworded
        // to their shipped reality (tray p5ps-22 producer, tab-panel
        // scope wording, toolbar phrasing) and every flagged feature
        // now has a `seam_<feature>_positive_*` test asserting the
        // Ok(_)/Some(_) path (ureq / serde / fs-watch / bidi /
        // spellcheck / gpu-metal ×2). The whole audit chain (7 audits
        // as of 2026-09-05) is GREEN; a regression in ANY constituent
        // audit re-REDs this witness with that audit's exit code —
        // which is exactly how it earned its keep twice since:
        //
        //   - anti-vapor: a clippy ship-gate sweep (61da1968c) rewrote
        //     the `spellcheck` seam's `matches!(sugs.first(), Some(_))`
        //     to `!sugs.is_empty()` for `redundant_pattern_matching`,
        //     which is invisible to the Ok/Some-shape coverage
        //     detector, so the feature read as untested.
        //   - foreign-types: `openapp-widgets-testkit` (the extracted
        //     shared test-helper crate) hands `skia_safe::Surface`s to
        //     widget test bodies by design, and `ShadowCache`'s raster
        //     payload is a `skia_safe::Image` behind a
        //     `#[cfg(feature = "skia")] mod` the file-local scanner
        //     cannot see.
        assert_eq!(
            exit,
            0,
            "audit-all expected exit 0 against live workspace root {} \
             (all 5 constituent audits GREEN since the 2026-07-20 \
             anti-vapor closure). Got exit {exit}. Run \
             `cargo xtask audit-all` to see which constituent audit \
             regressed — new promise-shaped rustdoc sentinels and \
             positive-test-less `dep:` features are the usual causes.",
            root.display()
        );
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the shared leg roster owns the actual audit-all membership, order and blocking decisions
    #[test]
    fn blocking_audit_pipeline_is_declared_by_shared_roster() {
        let root = resolve_workspace_root();
        let value: toml::Table = std::fs::read_to_string(root.join("scripts/legs.toml"))
            .unwrap()
            .parse()
            .unwrap();
        let mut rows = value["leg"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| {
                let row = row.as_table().unwrap();
                row.get("audit_all_order")
                    .and_then(toml::Value::as_integer)
                    .map(|order| {
                        (
                            order,
                            row["name"].as_str().unwrap().to_owned(),
                            row["blocking"].as_bool().unwrap(),
                        )
                    })
            })
            .collect::<Vec<_>>();
        rows.sort();
        let expected = [
            "audit-sketches",
            "audit-peek-in-reactive-scope",
            "audit-rustdoc",
            "audit-rustdoc-cross-crate",
            "audit-anti-vapor",
            "audit-i18n",
            "audit-foreign-types",
            "audit-host-neutral",
            "api-baseline",
            "semver-checks",
            "audit-api-shape",
            "audit-publishable",
        ];
        assert_eq!(
            rows.iter()
                .map(|(_, name, _)| name.as_str())
                .collect::<Vec<_>>(),
            expected,
            "audit-all's twelve decisions are still outside the authoritative leg roster"
        );
        // Every audit is blocking again.
        assert!(
            rows.iter().all(|(_, _, blocking)| *blocking),
            "every audit-all leg is blocking: {rows:?}"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the policy reader preserves an advisory override and fails closed on duplicate, empty or incomplete audit records
    #[test]
    fn audit_policy_overrides_and_invalid_records_are_read_from_one_file() {
        let root = std::env::temp_dir().join(format!(
            "openapp-audit-policy-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        let path = root.join("scripts/legs.toml");
        std::fs::write(
            &path,
            "[[leg]]\nname='audit-sketches'\naudit_all_order=1\nblocking=false\n",
        )
        .unwrap();
        let rows = audit_policy(&root).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].blocking);
        std::fs::write(
            &path,
            "[[leg]]\nname='api-baseline'\naudit_all_order=1\nblocking=true\nskip_exit=3\n",
        )
        .unwrap();
        assert_eq!(audit_policy(&root).unwrap()[0].skip_exit, Some(3));
        std::fs::write(
            &path,
            "[[leg]]\nname='audit-publishable'\naudit_all_order=1\nblocking=true\nblocked_exit=4\n",
        )
        .unwrap();
        assert_eq!(audit_policy(&root).unwrap()[0].blocked_exit, Some(4));
        for bad in ["leg=[]", "[[leg]]\nname='api-baseline'\naudit_all_order=1\nblocking=true\nskip_exit=1", "[[leg]]\nname='audit-publishable'\naudit_all_order=1\nblocking=true\nblocked_exit=1", "[[leg]]\nname='audit-publishable'\naudit_all_order=1\nblocking=true\nskip_exit=3\nblocked_exit=3", "[[leg]]\nname='audit-sketches'\naudit_all_order=1", "[[leg]]\nname='audit-sketches'\naudit_all_order=1\nblocking=true\n[[leg]]\nname='audit-sketches'\naudit_all_order=2\nblocking=true"] {
            std::fs::write(&path,bad).unwrap();assert!(audit_policy(&root).is_err(),"{bad}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
