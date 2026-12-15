//! The docs of every crate the umbrella re-exports speak to the public reader:
//! no doc comment carries a key only the framework's own planning documents
//! decode — a work-item id, a planning stage name, a rule tag, a section of a
//! document that does not ship with the crate docs, a decision-log entry, a
//! process word, an internal consumer's name or a history note.
//!
//! The scope is the umbrella itself plus every workspace crate among its
//! normal dependencies (read from `crates/openapp/Cargo.toml`, every target
//! table), because their items render through `openapp::`. Each crate's
//! `src/` is read through the one source lexer, and only doc comments count
//! (`///`, `//!`, `/** */`, `/*! */`), so a string literal or a plain comment
//! never does.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use toml::{Table, Value};
use xtask::walk::CommentKind;

/// The one pattern set: what each pattern names, and the pattern.
const PATTERNS: &[(&str, &str)] = &[
    (
        "work-item id",
        r"\b(?:[Ww][0-9]+-[0-9]+[a-z0-9]*|[Pp][0-9]+[a-z0-9]*(?:\.[0-9]+)*-(?:fix)?[0-9]+[a-z0-9]*|[A-Z][0-9]+-[0-9]+[a-z]?|P[0-9]+\.[0-9]+(?:\.[0-9]+)*[a-z]?|(?:du|hu|svc|lsvc|plat|lplat|ldev|sizing-ssot|api-leftovers|api-residue)-[0-9]+[a-z0-9]*|D-?[0-9]{1,2}|SA[0-9]+)\b",
    ),
    (
        "planning stage",
        r"\b(?:[Pp]hase|[Hh]eat|[Ww]ave)(?:[ -][0-9]|[ -][A-Z]\b|[0-9])",
    ),
    ("rule tag", r"\bAP ?#[0-9]"),
    ("section of an unshipped document", r"§"),
    ("decision log", r"\bDECISIONS\b"),
    (
        "process word",
        r"\b(?:[Cc]ards?|[Ll]edgers?|[Ss]niff[a-z]*|[Tt]rains?|[Ff]inals)\b",
    ),
    ("internal consumer", r"CoWriter"),
    ("history note", r"\bWas:"),
];

/// Phrases in which a matched word is ordinary English, each with its reason.
/// A finding inside one of these phrases does not count.
const ALLOWED: &[(&str, &str)] = &[
    (
        "sniffed",
        "content-type sniffing: the standard name for guessing a type from bytes",
    ),
    (
        "sniffing",
        "content-type sniffing: the standard name for guessing a type from bytes",
    ),
    (
        "focus ledger",
        "the headless focus record the code keeps: an ordinary bookkeeping noun",
    ),
    (
        "action ledger",
        "the per-owner action record the code keeps: an ordinary bookkeeping noun",
    ),
    (
        "kanban card",
        "the item of a kanban board: the standard product name, and `KanbanCard`'s own",
    ),
    (
        "kanban cards",
        "the items of a kanban board: the standard product name, and `KanbanCard`'s own",
    ),
    (
        "owner ledger",
        "the weak-owner record the code keeps: an ordinary bookkeeping noun",
    ),
];

/// A `§` that cites an external specification (`RFC 9110 §10.2.3`, or the next
/// section in the same citation) is a public reference, not an internal one.
const EXTERNAL_SECTION: &str = r"RFC [0-9]+(?: ?§[0-9.]+,?)* ?$";

/// A planning-stage word glued to a digit and then to `_`, `/` or `.` is part
/// of a file or path name (`phase1_counter_e2e.rs`), not a stage name.
const STAGE_IN_PATH: &str = r"^[Pp]hase[0-9]";

/// The workspace crates whose items render through the umbrella: the umbrella
/// and its normal `openapp-*` dependencies.
fn rendered_crates(root: &Path) -> BTreeSet<String> {
    let manifest = root.join("crates/openapp/Cargo.toml");
    let text = std::fs::read_to_string(&manifest)
        .unwrap_or_else(|error| panic!("{}: {error}", manifest.display()));
    let table: Table = text
        .parse()
        .unwrap_or_else(|error| panic!("{}: {error}", manifest.display()));
    let mut tables: Vec<&Table> = Vec::new();
    if let Some(Value::Table(deps)) = table.get("dependencies") {
        tables.push(deps);
    }
    if let Some(Value::Table(targets)) = table.get("target") {
        for target in targets.values() {
            if let Some(Value::Table(deps)) = target.get("dependencies") {
                tables.push(deps);
            }
        }
    }
    let mut crates: BTreeSet<String> = tables
        .iter()
        .flat_map(|deps| deps.keys())
        .filter(|name| {
            name.starts_with("openapp-") && root.join("crates").join(name.as_str()).is_dir()
        })
        .cloned()
        .collect();
    crates.insert("openapp".to_owned());
    for expected in [
        "openapp-widgets",
        "openapp-widget",
        "openapp-text",
        "openapp-paint",
        "openapp-platform",
    ] {
        assert!(
            crates.contains(expected),
            "the umbrella's dependency read lost `{expected}`: {crates:?}"
        );
    }
    crates
}

/// The compiled pattern set.
struct Vocabulary {
    patterns: Vec<(&'static str, Regex)>,
    external_section: Regex,
    stage_in_path: Regex,
}

impl Vocabulary {
    fn new() -> Self {
        let patterns = PATTERNS
            .iter()
            .map(|(name, pattern)| {
                (
                    *name,
                    Regex::new(pattern).unwrap_or_else(|error| panic!("{name}: {error}")),
                )
            })
            .collect();
        Self {
            patterns,
            external_section: Regex::new(EXTERNAL_SECTION)
                .expect("the external-section pattern compiles"),
            stage_in_path: Regex::new(STAGE_IN_PATH).expect("the stage-in-path pattern compiles"),
        }
    }

    /// Every internal key in one line of doc prose: the pattern's name and the
    /// matched text.
    fn findings(&self, line: &str) -> Vec<(&'static str, String)> {
        let allowed: Vec<std::ops::Range<usize>> = ALLOWED
            .iter()
            .flat_map(|(phrase, _)| {
                line.match_indices(phrase)
                    .map(|(at, phrase)| at..at + phrase.len())
            })
            .collect();
        let mut found = Vec::new();
        for (name, pattern) in &self.patterns {
            for hit in pattern.find_iter(line) {
                if allowed
                    .iter()
                    .any(|range| range.start <= hit.start() && hit.end() <= range.end)
                {
                    continue;
                }
                if *name == "section of an unshipped document"
                    && self.external_section.is_match(&line[..hit.start()])
                {
                    continue;
                }
                if *name == "planning stage"
                    && self.stage_in_path.is_match(hit.as_str())
                    && line[hit.end()..].starts_with(['_', '/', '.'])
                {
                    continue;
                }
                found.push((*name, hit.as_str().to_owned()));
            }
        }
        found
    }
}

#[test]
fn umbrella_crate_docs_carry_no_internal_vocabulary() {
    let root = xtask::walk::resolve_workspace_root();
    let vocabulary = Vocabulary::new();
    let mut findings = Vec::new();
    let mut per_crate: BTreeMap<String, usize> = BTreeMap::new();
    let mut files_read = 0usize;
    for name in rendered_crates(&root) {
        let src = root.join("crates").join(&name).join("src");
        let mut files: Vec<PathBuf> = Vec::new();
        xtask::walk::collect_rs_files(&src, &mut files)
            .unwrap_or_else(|error| panic!("{}: {error}", src.display()));
        files.sort();
        for file in files {
            files_read += 1;
            let lexed = xtask::walk::read_source(&file)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            let rel = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .display()
                .to_string();
            for comment in lexed
                .comments()
                .filter(|comment| comment.kind != CommentKind::Plain)
            {
                for (offset, line) in comment.text.lines().enumerate() {
                    for (pattern, text) in vocabulary.findings(line) {
                        *per_crate.entry(name.clone()).or_default() += 1;
                        findings.push(format!(
                            "{rel}:{}: [{pattern}: {text}] {}",
                            comment.line + offset,
                            line.trim()
                        ));
                    }
                }
            }
        }
    }
    assert!(
        files_read > 500,
        "the walk read only {files_read} source files"
    );
    assert!(
        findings.is_empty(),
        "state the present rule in plain English; the public reader has no key to these ({} findings, per crate {per_crate:?}):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// The pattern set itself: each internal key counts, ordinary English and
/// external citations do not.
#[test]
fn the_internal_vocabulary_rule() {
    let vocabulary = Vocabulary::new();
    let counts = |line: &str| !vocabulary.findings(line).is_empty();
    for internal in [
        "the stock ring (card `w3-03`)",
        "per W5-201",
        "p6-08 moved it",
        "P3.5.1-fix3 landed",
        "A4-21",
        "U5-1 b1",
        "sizing-ssot-22",
        "p5i18n-19",
        "P4.7.14b",
        "DECISIONS.md D5",
        "Phase 6 adds",
        "heat 3",
        "Wave B",
        "AP#11",
        "ARCH §9.12",
        "the finals run",
        "a train merge",
        "the sniff branch",
        "the review ledger",
        "CoWriterOA reads it",
        "Was: a callback",
    ] {
        assert!(counts(internal), "`{internal}` is internal vocabulary");
    }
    for public in [
        "a UTF-8 buffer",
        "RFC 9110 §10.2.3 allows two forms",
        "RFC 9110 §8.3, §12.5",
        "the type is sniffed from the bytes",
        "see tests/phase1_counter_e2e.rs",
        "the layout phase runs first",
        "a wildcard pattern",
        "the scorecard view",
        "A4 paper",
        "F1 opens help",
        "Direct3D 12",
    ] {
        assert!(
            !counts(public),
            "`{public}` is ordinary English: {:?}",
            vocabulary.findings(public)
        );
    }
}
