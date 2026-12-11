//! **A cargo build is a gate step, not a test** (card `w5-68`).
//!
//! No test and no example spawns a cargo subcommand that BUILDS or RUNS
//! (`build`, `run`, `test`, `nextest`, `check`, `clippy`, `doc`, `bench`,
//! `rustc`) through `Command::new` of `env!("CARGO")`, `var_os("CARGO")` /
//! `var("CARGO")`, `"cargo"`, a path ending in `/cargo`, or a binding made
//! from one of those. A nested build is slow, toolchain- and
//! profile-sensitive, and rebuilds into the shared target under another
//! configuration (w5-68 found 59 `ring` errors from exactly that); trybuild
//! left the test worlds for the same reason (w5-58). Such a check is a script
//! step of a gate (`scripts/release_symbol_gate.py` in `devtools_gate.py`,
//! `scripts/shared_target_dir_check.py` in `staff_test.sh`), with its own
//! exit code. `cargo metadata` and `cargo locate-project` are QUERIES — they
//! build nothing and touch no target dir — and are allowed.
//!
//! Decided from the tree (source presence): every `Command::new(..)` whose
//! program is cargo, and whose subcommand — the first literal of its
//! `.arg(..)` / `.args([..])`, or, when the args come from a binding, the
//! first literal of an array in the same file — is a building one.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::fs;
use std::path::{Path, PathBuf};

const BUILDING: [&str; 9] = [
    "build", "run", "test", "nextest", "check", "clippy", "doc", "bench", "rustc",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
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

/// Every test and example source, workspace-wide.
fn sources() -> Vec<PathBuf> {
    let root = root();
    let mut files = Vec::new();
    walk(&root.join("tests"), &mut files);
    walk(&root.join("examples"), &mut files);
    if let Ok(read) = fs::read_dir(root.join("crates")) {
        for krate in read.flatten() {
            walk(&krate.path().join("tests"), &mut files);
            walk(&krate.path().join("examples"), &mut files);
        }
    }
    files.sort();
    files
}

/// The text of the balanced `(..)` group opening at `open` (exclusive).
fn group(src: &str, open: usize) -> &str {
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    &src[open + 1..]
}

/// The statement starting at `at`: up to the first `;` outside brackets.
fn statement(src: &str, at: usize) -> &str {
    let mut depth = 0i32;
    for (i, c) in src[at..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ';' if depth <= 0 => return &src[at..at + i],
            _ => {}
        }
    }
    &src[at..]
}

fn names_cargo(expr: &str) -> bool {
    expr.contains("\"CARGO\"") || expr.contains("\"cargo\"") || expr.contains("/cargo\"")
}

/// Identifiers bound from a cargo program (`let cargo = var_os("CARGO")…`).
fn cargo_bindings(src: &str) -> Vec<String> {
    src.lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix("let ")?;
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let (ident, value) = rest.split_once('=')?;
            let ident = ident.split(':').next()?.trim();
            names_cargo(value).then(|| ident.to_string())
        })
        .collect()
}

/// The first string literal in `text`, if any.
fn first_literal(text: &str) -> Option<&str> {
    let start = text.find('"')? + 1;
    let end = start + text[start..].find('"')?;
    Some(&text[start..end])
}

/// The first literal of every array literal in `src` (`["x", ..]`,
/// `&["x", ..]`, `vec!["x", ..]` — not an index `name["x"]`).
fn array_heads(src: &str) -> Vec<&str> {
    let bytes = src.as_bytes();
    let mut heads = Vec::new();
    for (i, _) in src.match_indices('[') {
        let before = i.checked_sub(1).map(|j| bytes[j] as char);
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ']' || c == ')') {
            continue;
        }
        let rest = src[i + 1..].trim_start();
        if let Some(lit) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) {
            heads.push(lit);
        }
    }
    heads
}

fn spawns_a_building_cargo(src: &str) -> bool {
    let bindings = cargo_bindings(src);
    for (at, _) in src.match_indices("Command::new(") {
        let program = group(src, at + "Command::new".len()).trim();
        let bare = program.trim_start_matches(['&', '*']).trim();
        if !(names_cargo(program) || bindings.iter().any(|b| b == bare)) {
            continue;
        }
        let stmt = statement(src, at);
        let direct = stmt
            .find(".arg(")
            .into_iter()
            .chain(stmt.find(".args("))
            .min()
            .and_then(|i| {
                let args = &stmt[i..];
                let open = args.find('(').expect("an arg call");
                let inner = group(args, open).trim_start();
                // `.args(["build", ..])` / `.arg("build")` vs `.args(&list)`.
                inner
                    .trim_start_matches(['[', '&'])
                    .trim_start()
                    .starts_with('"')
                    .then(|| first_literal(inner))
                    .flatten()
            });
        let building = match direct {
            Some(sub) => BUILDING.contains(&sub),
            None => array_heads(src).iter().any(|h| BUILDING.contains(h)),
        };
        if building {
            return true;
        }
    }
    false
}

#[test]
fn no_test_or_example_spawns_a_building_cargo() {
    let root = root();
    let sites: Vec<String> = sources()
        .into_iter()
        .filter(|p| fs::read_to_string(p).is_ok_and(|src| spawns_a_building_cargo(&src)))
        .map(|p| p.strip_prefix(&root).unwrap_or(&p).display().to_string())
        .collect();
    assert!(
        sites.is_empty(),
        "a cargo build is a gate step, not a test: move each check to a script step of a \
         gate (its own exit code), never a nested build inside a test:\n  {}",
        sites.join("\n  ")
    );
}

/// The matcher itself: a query is allowed, a build through a binding or an
/// inline literal is found, an index is not an array.
#[test]
fn the_matcher_tells_a_build_from_a_query() {
    // The fixtures spell the call as `Command::` + `new(` so this file's own
    // source holds no call the arm would find.
    let call = concat!("Command::", "new(");
    let fixture = |s: &str| s.replace("CALL(", call);
    let query = fixture(
        r#"let o = CALL(std::env::var_os("CARGO").unwrap()).args(["metadata", "--no-deps"]).output();
        let x = site["test"];"#,
    );
    assert!(
        !spawns_a_building_cargo(&query),
        "cargo metadata is a query"
    );
    let inline = fixture(r#"let o = CALL("cargo").arg("build").output();"#);
    assert!(spawns_a_building_cargo(&inline), "an inline build literal");
    let bound = fixture(
        r#"let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        const C: &[&str] = &["build", "-p", "x"];
        let s = CALL(&cargo).args(C).status();"#,
    );
    assert!(
        spawns_a_building_cargo(&bound),
        "a binding + a building args array"
    );
    let other = fixture(r#"let o = CALL("python3").args(["-c", "build"]).output();"#);
    assert!(!spawns_a_building_cargo(&other), "not cargo");
}
