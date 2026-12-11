//! Chart heat lane D — every public chart name is a flat `openapp-widgets`
//! crate-root export AND reachable through the `openapp` umbrella.
//!
//! The chart lives in `openapp-widgets/src/chart/` (one file per lane) as a
//! PRIVATE module (under `test-support` its internal model is reachable as
//! `chart_model`, for test doors). Its
//! public names are therefore exactly what `chart/mod.rs` declares `pub` at
//! top level or re-exports with `pub use`; a `pub` item in a private submodule
//! (the internal model: `ChartModel`, `Mark`, `Scale`, ...) is unreachable.
//! The release ships the umbrella only, so a public chart name the umbrella
//! cannot name is an unreachable API. The sibling gate
//! `misc_1/apih_umbrella_surface_gate.rs` diffs the widgets crate ROOT against
//! the umbrella; it cannot see a name that never reached the root. This arm
//! closes that gap: chart module → crate root → umbrella.
//!
//! Source-presence (AP#15 idiom): the names are parsed from the chart sources,
//! no hand-kept list; `#[doc(hidden)]` and test-only items are not part of the
//! catalog. GREEN only at zero findings.
//!
//! RED at the chart heat base (68d792bfca, 40 findings) and on the chart
//! candidate (058112ecb5, 60): every public name was reachable only through
//! the `chart` module path. Lane D's integration commit adds the re-exports
//! (and, per the coordinator's public-surface ruling, the model internals are
//! no longer public names).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(rel)
}

fn uncommented(path: &PathBuf) -> String {
    let src = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    xtask::walk::lex(&src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The `pub use …;` statements of `src`, each joined onto one line.
fn pub_use_statements(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = rest.find("pub use ") {
        let tail = &rest[at..];
        let end = tail.find(';').map_or(tail.len(), |e| e + 1);
        out.push(tail[..end].split_whitespace().collect::<Vec<_>>().join(" "));
        rest = &tail[end..];
    }
    out
}

/// The names a `pub use` statement brings in: the last segment of each path
/// (or its `as` alias); globs and `self` are not names.
fn used_names(stmt: &str) -> Vec<String> {
    let body = stmt.trim_start_matches("pub use ").trim_end_matches(';');
    let mut names = Vec::new();
    for piece in body.split([',', '{', '}']) {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let name = match piece.split_once(" as ") {
            Some((_, alias)) => alias.trim(),
            None => piece.rsplit("::").next().unwrap_or(piece).trim(),
        };
        if !name.is_empty()
            && name != "*"
            && name != "self"
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            names.push(name.to_string());
        }
    }
    names
}

/// Top-level (column 0) public items of one chart file, skipping those whose
/// attribute lines say `doc(hidden)` or test-only.
fn top_level_pub_items(src: &str) -> Vec<String> {
    const KINDS: [&str; 5] = [
        "pub fn ",
        "pub struct ",
        "pub enum ",
        "pub trait ",
        "pub type ",
    ];
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(kind) = KINDS.iter().find(|k| line.starts_with(**k)) else {
            continue;
        };
        let mut attrs = Vec::new();
        let mut j = i;
        while j > 0 && lines[j - 1].trim_start().starts_with("#[") {
            j -= 1;
            attrs.push(lines[j]);
        }
        if attrs.iter().any(|a| {
            a.contains("doc(hidden)")
                || (a.contains("cfg(") && a.contains("test") && !a.contains("not("))
        }) {
            continue;
        }
        let name: String = line[kind.len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            out.push(name);
        }
    }
    out
}

fn contains_word(hay: &str, name: &str) -> bool {
    let bytes = hay.as_bytes();
    let mut start = 0;
    while let Some(pos) = hay[start..].find(name) {
        let at = start + pos;
        let before = at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        let after = at + name.len();
        let after_ok =
            after >= bytes.len() || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
        if before && after_ok {
            return true;
        }
        start = at + 1;
    }
    false
}

/// Every public chart name: the top-level pub items of `chart/mod.rs` and the
/// names it re-exports with `pub use` (every other chart file is a private
/// submodule).
fn public_chart_names() -> BTreeSet<String> {
    let src = uncommented(&repo("openapp-widgets/src/chart/mod.rs"));
    let mut names: BTreeSet<String> = top_level_pub_items(&src).into_iter().collect();
    for stmt in pub_use_statements(&src) {
        names.extend(used_names(&stmt));
    }
    names
}

// SEAM-TEST-TAXONOMY: cell=D1 × L5; kind=finding; mechanism=source-presence over chart/mod.rs (the chart's only public face): each top-level public item and each name it re-exports is named by a crate-root `pub use` in openapp-widgets/src/lib.rs AND by an `openapp_widgets` re-export in the openapp umbrella; RED at the chart base (model types and Chart reachable only as openapp_widgets::chart::…)
#[test]
fn every_public_chart_name_is_a_flat_root_export_and_reaches_the_umbrella() {
    let names = public_chart_names();
    assert!(
        names.contains("Chart")
            && names.contains("line_chart")
            && names.contains("XValue")
            && names.len() >= 15,
        "the chart name parser regressed: found only {names:?}"
    );

    let widgets_root = uncommented(&repo("openapp-widgets/src/lib.rs"));
    let root_uses: Vec<String> = pub_use_statements(&widgets_root)
        .into_iter()
        .filter(|s| s.contains("chart"))
        .collect();
    let umbrella = uncommented(&repo("openapp/src/lib.rs"));
    let umbrella_uses: Vec<String> = pub_use_statements(&umbrella)
        .into_iter()
        .filter(|s| s.contains("openapp_widgets"))
        .collect();

    let mut findings = Vec::new();
    for name in &names {
        if !root_uses.iter().any(|s| used_names(s).contains(name)) {
            findings.push(format!("`{name}`: no `pub use chart::…` at the openapp-widgets crate root (crates/openapp-widgets/src/lib.rs)"));
        }
        if !umbrella_uses.iter().any(|s| contains_word(s, name)) {
            findings.push(format!(
                "`{name}`: not re-exported by the openapp umbrella (crates/openapp/src/lib.rs)"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[chart lane D — umbrella reachability] {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}
