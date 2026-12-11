//! Ship-gate: the p4_9_11 perf witnesses pin WORK, not milliseconds (card
//! `w5-59`).
//!
//! A witness that reads wall-clock nanoseconds against a committed constant
//! pins the machine, the load and the build profile, not the invariant: it
//! goes red on a loaded host or a slower profile, and green on a faster one
//! while a real 3× regression hides inside the band. Each p4_9_11 budget is a
//! WORK count now (evaluations run, hit-test visits, handler calls, layout
//! solves and measures), with the bound derived from the algorithm.
//!
//! Exactly ONE wall-clock arm stays: the real-frame smoke, budgeted from the
//! ARCH §15.4 vsync interval, and it runs only in the full gate (the nextest
//! default-filter excludes it; `scripts/staff_test.sh --workspace` runs it).
//! No witness retries: a witness that retries expects to be wrong.
//!
//! Decided from the tree (AP#15 source-presence).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

/// The p4_9_11 budget witnesses (workspace-relative).
const WITNESSES: &[&str] = &[
    "crates/openapp-signals/tests/p4_9_11_signal_cascade_budget.rs",
    "crates/openapp-widgets/tests/p4_9_11_real_frame_budget.rs",
];

/// The one wall-clock smoke arm.
const SMOKE: &str = "real_frame_within_budget_p99";

/// A wall-clock band read, a retry, or an env arm that only exists to move a
/// band.
const BAND_READS: &[&str] = &[
    "assert_p99_within_baseline",
    "measure_p99_ns",
    "measure_p75_ns",
    "baseline_ns(",
    "OPENAPP_PERF_INJECT_SLOWDOWN",
    "OPENAPP_PERF_BUDGET_2X",
    "revert_multiplier",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// **No p4_9_11 witness reads a wall-clock band** outside the one smoke arm,
/// and the smoke arm itself reads the vsync budget, not a committed baseline.
#[test]
fn no_p4_9_11_witness_reads_a_wall_clock_band() {
    let mut offenders = Vec::new();
    for rel in WITNESSES {
        let text = read(rel);
        let mut current_fn = String::new();
        for (i, line) in xtask::walk::lex(&text)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            let t = line.trim_start();
            if let Some(rest) = line.strip_prefix("fn ") {
                current_fn = rest.split('(').next().unwrap_or("").to_string();
            }
            let in_smoke = current_fn == SMOKE;
            for needle in BAND_READS {
                // The smoke arm measures (p99 over frames) but never reads a
                // committed baseline, a retry or an env band mover.
                let allowed_in_smoke = *needle == "measure_p99_ns";
                if line.contains(needle) && !(in_smoke && allowed_in_smoke) {
                    offenders.push(format!("{rel}:{}: `{}` ({needle})", i + 1, t.trim()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} wall-clock band read(s) in the p4_9_11 witnesses (pin a WORK count derived from \
         the algorithm; only `{SMOKE}` keeps a wall clock, budgeted from the vsync interval):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **No perf witness retries.** The retry helper is gone from both copies of
/// the shared harness, and no committed p4_9_11 baseline remains to retry
/// against.
#[test]
fn no_perf_witness_retries_or_reads_a_committed_p4_9_11_baseline() {
    let mut offenders = Vec::new();
    for rel in [
        "crates/openapp-widget/tests/perf_baselines/harness.rs",
        "crates/openapp-widgets/tests/perf_baselines/harness.rs",
    ] {
        // A deleted copy holds no retry helper.
        let Ok(text) = fs::read_to_string(root().join(rel)) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if line.contains("fn assert_p99_within_baseline_retrying")
                || line.contains("p4_9_11_hot_paths.toml")
            {
                offenders.push(format!("{rel}:{}: `{}`", i + 1, line.trim()));
            }
        }
    }
    for rel in [
        "crates/openapp-widget/tests/perf_baselines/p4_9_11_hot_paths.toml",
        "crates/openapp-widgets/tests/perf_baselines/p4_9_11_hot_paths.toml",
    ] {
        if root().join(rel).exists() {
            offenders.push(format!(
                "{rel}: the committed wall-clock baseline still exists"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "retry / committed-band residue:\n  {}",
        offenders.join("\n  ")
    );
}

/// **The smoke arm runs only in the full gate**: the nextest default-filter
/// excludes it and the staff_test workspace leg names it.
#[test]
fn the_wall_clock_smoke_is_gate_only() {
    let filter = read(".config/nextest.toml");
    let default_filter = filter
        .lines()
        .find(|l| l.trim_start().starts_with("default-filter"))
        .unwrap_or("");
    let staff = xtask::audit_all::staff_commands(&root())
        .expect("parsed executable staff legs")
        .join("\n");
    let mut offenders = Vec::new();
    if !default_filter.contains(SMOKE) {
        offenders.push(format!(
            "the nextest default-filter does not exclude `{SMOKE}`"
        ));
    }
    if !staff.contains(SMOKE) {
        offenders.push(format!(
            "the executable staff roster has no gate leg running `{SMOKE}`"
        ));
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// A clock read: the wall time a witness could compare against a constant.
const CLOCK_READS: &[&str] = &[
    "elapsed()",
    "as_nanos()",
    "as_millis()",
    "as_micros()",
    "measure_p99_ns(",
];

/// A line that WAITS on the clock (a deadline, a timeout, a poll loop)
/// rather than asserting a budget.
const WAITS: &[&str] = &["while ", "loop ", "until", "deadline", "timeout", "sleep"];

fn perf_witness_files() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        if let Ok(read) = fs::read_dir(dir) {
            for e in read.flatten() {
                let p = e.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if p.is_dir() {
                    if name != "target" && !name.starts_with('.') {
                        walk(&p, out);
                    }
                } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                    out.push(p);
                }
            }
        }
    }
    let root = root();
    let mut dirs = vec![root.join("tests")];
    for parent in ["crates", "examples"] {
        if let Ok(read) = fs::read_dir(root.join(parent)) {
            for e in read.flatten() {
                dirs.push(e.path().join("tests"));
            }
        }
    }
    let mut files = Vec::new();
    for d in dirs {
        walk(&d, &mut files);
    }
    let mut out: Vec<String> = files
        .into_iter()
        .filter_map(|p| {
            let rel = p
                .strip_prefix(&root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            let stem = p.file_stem()?.to_str()?.to_string();
            (stem.contains("perf") || stem.contains("budget") || stem.ends_with("_cost"))
                .then_some(rel)
        })
        .collect();
    out.sort();
    out
}

/// Whether an assertion's text compares against a bound (`<`, `<=`, `>`,
/// `>=` as spaced operators): an `assert_eq!` on a count is not a budget.
fn compares_against_a_bound(assertion: &str) -> bool {
    [" < ", " <= ", " > ", " >= "]
        .iter()
        .any(|op| assertion.contains(op))
}

/// The identifier tokens of a line.
fn tokens(line: &str) -> Vec<&str> {
    line.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|t| !t.is_empty())
        .collect()
}

/// The fn a line declares, if it does (`fn x`, `pub fn x`, `pub(crate) fn x`).
fn declared_fn(line: &str) -> Option<String> {
    let t = line.trim_start();
    let rest = t
        .strip_prefix("fn ")
        .or_else(|| t.strip_prefix("pub fn "))
        .or_else(|| t.strip_prefix("pub(crate) fn "))
        .or_else(|| t.strip_prefix("pub(super) fn "))?;
    Some(rest.split(['(', '<']).next().unwrap_or("").to_string())
}

/// The file cut into fn bodies: `(fn name, lines)`, the first segment being
/// everything before the first fn (named "").
fn fn_segments(text: &str) -> Vec<(String, Vec<&str>)> {
    let mut segs = vec![(String::new(), Vec::new())];
    for line in text.lines() {
        if let Some(name) = declared_fn(line) {
            segs.push((name, vec![line]));
        } else if let Some(last) = segs.last_mut() {
            last.1.push(line);
        }
    }
    segs
}

/// The scalar a clock-reading helper may return.
const CLOCK_SCALARS: &[&str] = &["u128", "u64", "u32", "usize", "f64", "f32", "Duration"];

/// `let x = ..` (single name, optional `mut` and type) → `(x, rhs)`.
fn let_binding(t: &str) -> Option<(&str, &str)> {
    let rest = t.strip_prefix("let ")?;
    let rest = rest.strip_prefix("mut ").unwrap_or(rest);
    let name_end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    let (name, after) = rest.split_at(name_end);
    let eq = after.find('=')?;
    let rhs = &after[eq + 1..];
    (!name.is_empty() && !rhs.starts_with('=') && !after[..eq].contains('(')).then_some((name, rhs))
}

/// `x = ..` / `x += ..` (and `-=`, `*=`, `/=`) → `(x, rhs)`.
fn assignment(t: &str) -> Option<(&str, &str)> {
    let name_end = t.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    let (name, after) = t.split_at(name_end);
    let after = after.trim_start();
    let after = after.strip_prefix(['+', '-', '*', '/']).unwrap_or(after);
    let rhs = after.strip_prefix('=')?;
    (!name.is_empty() && !rhs.starts_with('=')).then_some((name, rhs))
}

/// The names one fn derives from the clock (card `w5-67`: the taint rule).
/// `base` carries the file's clock-reading helpers that return a scalar. A
/// name becomes tainted when a single-name `let`, an assignment (`=`, `+=`,
/// ..) or the receiver of a `.push(..)` takes an expression that reads the
/// clock or names a tainted token. Scoped to the fn: the same name in
/// another fn is another binding. Propagated to a fixpoint.
fn clock_tainted_names(
    lines: &[&str],
    base: &std::collections::BTreeSet<String>,
) -> std::collections::BTreeSet<String> {
    let mut tainted = base.clone();
    loop {
        let before = tainted.len();
        for line in lines {
            // `lines` come from the one lexer's comment-blanked view.
            let t = line.trim();
            let reads = |rhs: &str| {
                CLOCK_READS.iter().any(|c| rhs.contains(c))
                    || tokens(rhs).iter().any(|tok| tainted.contains(*tok))
            };
            let bound = if let Some((name, rhs)) = let_binding(t) {
                reads(rhs).then(|| name.to_string())
            } else if t.starts_with("let ") {
                None
            } else if let Some((name, rhs)) = assignment(t) {
                reads(rhs).then(|| name.to_string())
            } else if let Some((recv, arg)) = t.split_once(".push(") {
                if reads(arg) {
                    tokens(recv).last().map(|x| (*x).to_string())
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(b) = bound {
                tainted.insert(b);
            }
        }
        if tainted.len() == before {
            return tainted;
        }
    }
}

/// The file's clock-reading helpers that return a scalar: a fn whose body
/// reads the clock and whose signature returns one of [`CLOCK_SCALARS`]. A
/// helper that returns a struct taints nothing by itself.
fn clock_helpers(segs: &[(String, Vec<&str>)]) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for (name, lines) in segs {
        if name.is_empty() {
            continue;
        }
        let sig = lines[0];
        let returns_scalar = sig.split_once("->").is_some_and(|(_, ret)| {
            let ret = ret.trim_start().trim_start_matches("std::time::");
            CLOCK_SCALARS.iter().any(|s| {
                ret.starts_with(s)
                    && !ret[s.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            })
        });
        let reads = lines[1..]
            .iter()
            .any(|l| CLOCK_READS.iter().any(|c| l.contains(c)));
        if returns_scalar && reads {
            out.insert(name.clone());
        }
    }
    out
}

/// **No perf witness reads a wall-clock budget** outside the one gate-only
/// smoke (card `w5-64`, widening `w5-59` to every crate; the taint rule is
/// card `w5-67`). A perf witness is a test file named for it (`perf`,
/// `budget`, `_cost`) in any `tests/` dir.
///
/// **Budget vs wait vs report.** A clock read is a BUDGET when an assertion
/// compares against a bound (`<`, `<=`, `>`, `>=`) AND reads the clock or
/// names a binding its fn derived from the clock (see
/// [`clock_tainted_names`]): a sanity assertion on a count in a measurement
/// harness (`r.pages > 10`) is not. A clock read on a line that WAITS
/// (`while` / `loop` / `until` / `deadline` / `timeout` / `sleep`: a poll
/// loop or a timeout) is not a perf claim and is not counted. The one
/// exemption is the real-frame smoke `real_frame_within_budget_p99` (and its
/// sampler in `perf_baselines/harness.rs`).
#[test]
fn no_perf_witness_reads_a_wall_clock_budget() {
    let this_file = "tests/misc_1/conf_perf_witnesses_pin_work.rs";
    let mut offenders = Vec::new();
    for rel in perf_witness_files() {
        if rel.ends_with("perf_baselines/harness.rs") || rel == this_file {
            continue;
        }
        let raw = read(&rel);
        // The one lexer's comment-blanked view (`xtask::walk`).
        let lexed = xtask::walk::lex(&raw).expect("source-presence input must lex");
        let text = lexed.without_comments();
        let segs = fn_segments(text);
        let helpers = clock_helpers(&segs);
        let mut clock_reads = Vec::new();
        let mut budget_assert = false;
        let mut line_no = 0usize;
        for (name, lines) in &segs {
            let in_smoke = rel.ends_with("p4_9_11_real_frame_budget.rs") && name == SMOKE;
            let tainted = clock_tainted_names(lines, &helpers);
            let mut assertion: Option<(String, i32)> = None;
            for line in lines {
                line_no += 1;
                let t = line.trim_start();
                if in_smoke {
                    continue;
                }
                // One assertion's text across its lines (paren depth).
                if assertion.is_none() && t.starts_with("assert") {
                    assertion = Some((String::new(), 0));
                }
                if let Some((buf, depth)) = assertion.as_mut() {
                    buf.push(' ');
                    buf.push_str(t);
                    *depth += t.matches('(').count() as i32 - t.matches(')').count() as i32;
                    if *depth <= 0 {
                        let on_the_clock = CLOCK_READS.iter().any(|c| buf.contains(c))
                            || tokens(buf).iter().any(|tok| tainted.contains(*tok));
                        if compares_against_a_bound(buf) && on_the_clock {
                            budget_assert = true;
                        }
                        assertion = None;
                    }
                }
                let reads_clock = CLOCK_READS.iter().any(|c| line.contains(c));
                let waits = WAITS.iter().any(|w| line.contains(w));
                if reads_clock && !waits {
                    clock_reads.push(format!("{rel}:{line_no}: `{}`", t.trim()));
                }
            }
        }
        if budget_assert {
            offenders.extend(clock_reads);
        }
    }
    assert!(
        offenders.is_empty(),
        "{} wall-clock budget read(s) in perf witnesses outside the gate-only smoke (pin a WORK \
         count derived from the algorithm):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
