//! **Unsafe tests, T4 — every `unsafe` site macOS compiles names the test
//! that runs it.**
//!
//! The owner's rule (`docs/build/style-axes/reports/unsafe-tests/PLAN.md`):
//! every `unsafe` a macOS test can execute is executed by one. The census
//! (`scripts/unsafe_census.py`, `CENSUS.md`) measures that with line coverage;
//! this gate keeps the claim in the tree, next to each site.
//!
//! - A site is what the SAFETY-note gate reads (`unsafe { .. }`, an `unsafe
//!   impl` outside an objc2 class macro) plus a bodied `unsafe fn`. An `unsafe
//!   impl` with an empty body (`Send` / `Sync`) declares and runs nothing: it
//!   is no site here.
//! - A site macOS compiles carries EXACTLY ONE marker in the comment zone its
//!   SAFETY note lives in (its statement, or the comment / attribute run
//!   directly above the statement):
//!   `// TESTED-BY: <package>::<target>[::<module>..]::<test fn>` or
//!   `// UNTESTABLE-ON-MACOS: <reason>`. macOS compiles it when no `#[cfg]` on
//!   its statement, its enclosing items, its file (`#![cfg]`) or its file's
//!   `mod` / `#[path]` declaration chain evaluates false for macOS
//!   (`target_os`, `target_family`, `target_vendor`, `unix`, `windows`;
//!   features and `test` are unknown, never false).
//! - A TESTED-BY is the nextest binary-id joined with the test name: a
//!   workspace package, then one of its test targets (`tests/<t>/main.rs`,
//!   `tests/<t>.rs`, a `[[test]]`) — or, when the second segment names none of
//!   them, the package's own unit tests in `src/` — and a `#[test]` fn of that
//!   name in that target (in the named module's file when a module path is
//!   given; a helper the tests call is no test) —
//!   or, in a `harness = false` target, a fn or the name it lists (a `"<name>"` or
//!   `"<name>: test"` literal its `main()` prints for nextest's `--list`).
//! - An UNTESTABLE reason is not empty.
//! - A marker belongs to a macOS site: one on a site macOS never compiles, or
//!   in no site's zone, is stale.
//!
//! RED until the step-2 lanes T1–T4 have marked every site, so it lands last.
//! RED with file:line, no allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::conf_unsafe_every_block_has_a_safety_note::{
    class_macro_spans, rs_files, shipping_crates, sites, statement_start, workspace, Site,
};
use xtask::audit_foreign_types::{parse_cfg_attr, CfgPredicate};
use xtask::walk::CommentKind;

const TESTED_BY: &str = "TESTED-BY:";
const UNTESTABLE: &str = "UNTESTABLE-ON-MACOS:";

/// What one marker comment says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Marker {
    TestedBy(String),
    Untestable(String),
}

/// One `unsafe` site of a file, as the rule reads it.
#[derive(Debug)]
pub(crate) struct UnsafeSite {
    /// The 1-based line of its `unsafe` keyword.
    pub line: usize,
    /// `block`, `impl` or `fn`.
    pub kind: &'static str,
    /// The `#[cfg]`s on its statement and enclosing items, and the file's `#![cfg]`s.
    pub cfgs: Vec<CfgPredicate>,
    /// The markers in its zone, with their 1-based lines.
    pub markers: Vec<(usize, Marker)>,
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The closer matching the bracket at `open` (code view).
fn closer(code: &str, open: usize) -> usize {
    let bytes = code.as_bytes();
    let (o, c) = match bytes[open] {
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        _ => (b'{', b'}'),
    };
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        if b == o {
            depth += 1;
        } else if b == c {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
    }
    bytes.len()
}

/// The first `{` or `;` after `from` outside parentheses / brackets.
fn item_end(code: &str, from: usize) -> Option<(usize, u8)> {
    let mut depth = 0isize;
    for (i, &b) in code.as_bytes().iter().enumerate().skip(from) {
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' | b';' if depth == 0 => return Some((i, b)),
            _ => {}
        }
    }
    None
}

/// Byte offsets of every bodied `unsafe fn` (a bodiless one in a trait or an
/// `extern` block declares).
fn unsafe_fns(code: &str) -> Vec<usize> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("unsafe").map(|i| i + from) {
        from = at + "unsafe".len();
        if (at > 0 && is_ident(bytes[at - 1])) || bytes.get(from).copied().is_some_and(is_ident) {
            continue;
        }
        let rest = code[from..].trim_start();
        if !rest.starts_with("fn") || rest.as_bytes().get(2).copied().is_some_and(is_ident) {
            continue;
        }
        if item_end(code, code.len() - rest.len()).is_some_and(|(_, b)| b == b'{') {
            out.push(at);
        }
    }
    out
}

/// Every `#[cfg(..)]` (or, `inner`, `#![cfg(..)]`) opening inside `span` of the
/// code view, parsed from `text` — the literal-keeping view, since the code
/// view blanks the `"macos"` a predicate compares to.
fn cfgs_in(code: &str, text: &str, span: Range<usize>, inner: bool) -> Vec<CfgPredicate> {
    let open = if inner { "#![" } else { "#[" };
    let mut out = Vec::new();
    let mut from = span.start;
    while let Some(at) = code[from..span.end].find(open).map(|i| i + from) {
        let end = closer(code, at + open.len() - 1);
        from = at + open.len();
        if let Some(pred) = text.get(at..=end).and_then(parse_cfg_attr) {
            out.push(pred);
        }
    }
    out
}

/// Every `{` that encloses byte `at`, innermost first.
fn enclosing_braces(code: &str, at: usize) -> Vec<usize> {
    let bytes = code.as_bytes();
    let mut depth = 0usize;
    let mut out = Vec::new();
    for i in (0..at).rev() {
        match bytes[i] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
            b'{' => out.push(i),
            _ => {}
        }
    }
    out
}

/// Where the item (or statement) whose `{` / keyword sits at `at` begins its
/// header: past the previous `;` / `}` / `{`, so its attributes are inside.
fn header_start(code: &str, at: usize) -> usize {
    code[..at].rfind([';', '}', '{']).map_or(0, |i| i + 1)
}

/// The sites of one source file, and every marker comment in it (1-based line).
pub(crate) fn file_sites(source: &str) -> (Vec<UnsafeSite>, Vec<(usize, Marker)>) {
    let lexed = xtask::walk::lex(source).expect("shipping source lexes");
    let code = lexed.code();
    let text = lexed.without_comments();
    let newlines: Vec<usize> = source
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b == b'\n')
        .map(|(i, _)| i)
        .collect();
    let line_of = |byte: usize| newlines.partition_point(|&nl| nl < byte);
    let lines: Vec<&str> = code.split('\n').collect();
    let comments: Vec<_> = lexed.comments().collect();
    let comment_lines: BTreeSet<usize> = comments
        .iter()
        .flat_map(|c| {
            line_of(c.range.start)..=line_of(c.range.end.saturating_sub(1).max(c.range.start))
        })
        .collect();
    let markers: Vec<(usize, usize, Marker)> = comments
        .iter()
        .filter(|c| !c.block && c.kind == CommentKind::Plain)
        .filter_map(|c| {
            let said = c.text.trim();
            let marker = if let Some(rest) = said.strip_prefix(TESTED_BY) {
                Marker::TestedBy(rest.trim().to_string())
            } else {
                Marker::Untestable(said.strip_prefix(UNTESTABLE)?.trim().to_string())
            };
            Some((c.range.start, line_of(c.range.start), marker))
        })
        .collect();
    let file_cfgs = cfgs_in(code, text, 0..code.len(), true);
    let classes = class_macro_spans(code);
    let mut found: Vec<(usize, &'static str)> = sites(code)
        .into_iter()
        .filter_map(|(at, site)| match site {
            Site::Block => Some((at, "block")),
            Site::Impl if classes.iter().any(|span| span.contains(&at)) => None,
            Site::Impl => {
                let open = at + code[at..].find('{')?;
                (!code[open + 1..closer(code, open)].trim().is_empty()).then_some((at, "impl"))
            }
        })
        .collect();
    found.extend(unsafe_fns(code).into_iter().map(|at| (at, "fn")));
    found.sort();
    let mut out = Vec::new();
    for (at, kind) in found {
        let start = statement_start(code, at);
        let mut cfgs = file_cfgs.clone();
        for open in enclosing_braces(code, at) {
            cfgs.extend(cfgs_in(code, text, header_start(code, open)..open, false));
        }
        cfgs.extend(cfgs_in(code, text, start..at, false));
        // The comment / attribute run directly above the statement.
        let mut above = BTreeSet::new();
        let mut line = line_of(start);
        while line > 0 {
            line -= 1;
            let t = lines[line].trim();
            if t.is_empty() && comment_lines.contains(&line) {
                above.insert(line);
            } else if !t.starts_with("#[") {
                break;
            }
        }
        let mine = markers
            .iter()
            .filter(|(byte, line, _)| (start <= *byte && *byte < at) || above.contains(line))
            .map(|(_, line, marker)| (line + 1, marker.clone()))
            .collect();
        out.push(UnsafeSite {
            line: line_of(at) + 1,
            kind,
            cfgs,
            markers: mine,
        });
    }
    (
        out,
        markers
            .into_iter()
            .map(|(_, line, marker)| (line + 1, marker))
            .collect(),
    )
}

/// A predicate leaf as macOS decides it; `None` is unknown (features, `test`).
fn macos_leaf(key: &str, value: Option<&str>) -> Option<bool> {
    match (key, value) {
        ("target_os", Some(v)) => Some(v == "macos"),
        ("target_family", Some(v)) => Some(v == "unix"),
        ("target_vendor", Some(v)) => Some(v == "apple"),
        ("unix", None) => Some(true),
        ("windows", None) => Some(false),
        _ => None,
    }
}

fn admits_macos<'a>(cfgs: impl IntoIterator<Item = &'a CfgPredicate>) -> bool {
    cfgs.into_iter()
        .all(|pred| pred.eval(&macos_leaf) != Some(false))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The declaring span of `mod name;` in `parent` (its attributes included), if any.
fn mod_decl_cfgs(parent: &Path, name: &str) -> Option<Vec<CfgPredicate>> {
    let source = read(parent);
    let lexed = xtask::walk::lex(&source).expect("shipping source lexes");
    let (code, text) = (lexed.code(), lexed.without_comments());
    let bytes = code.as_bytes();
    let mut from = 0;
    while let Some(at) = code[from..].find("mod").map(|i| i + from) {
        from = at + 3;
        if (at > 0 && is_ident(bytes[at - 1]))
            || !bytes.get(from).is_some_and(u8::is_ascii_whitespace)
        {
            continue;
        }
        let rest = code[from..].trim_start();
        let Some(after) = rest.strip_prefix(name) else {
            continue;
        };
        if after.as_bytes().first().copied().is_some_and(is_ident)
            || !after.trim_start().starts_with(';')
        {
            continue;
        }
        let semi = code.len() - after.trim_start().len();
        return Some(cfgs_in(code, text, header_start(code, at)..semi, false));
    }
    None
}

/// `#[path = ".."] mod x;` declarations under `src`: (declared file, declaring file, cfgs).
fn path_decls(src: &Path) -> Vec<(PathBuf, PathBuf, Vec<CfgPredicate>)> {
    let mut files = Vec::new();
    rs_files(src, &mut files);
    let mut out = Vec::new();
    for file in files {
        let source = read(&file);
        let lexed = xtask::walk::lex(&source).expect("shipping source lexes");
        let (code, text) = (lexed.code(), lexed.without_comments());
        let mut from = 0;
        while let Some(at) = code[from..].find("#[path").map(|i| i + from) {
            from = at + 6;
            let end = closer(code, at + 1);
            let attr = &text[at..end];
            let Some(literal) = attr.split('"').nth(1) else {
                continue;
            };
            let Some(semi) = code[end..].find(';').map(|i| i + end) else {
                continue;
            };
            let dir = file.parent().expect("a source file has a directory");
            let stem = dir.join(file.file_stem().expect("a source file has a stem"));
            for candidate in [dir.join(literal), stem.join(literal)] {
                if let Ok(target) = std::fs::canonicalize(&candidate) {
                    out.push((
                        target,
                        file.clone(),
                        cfgs_in(code, text, header_start(code, at)..semi, false),
                    ));
                    break;
                }
            }
        }
    }
    out
}

/// The cfgs on `file`'s `mod` / `#[path]` declaration chain up to its crate root.
fn module_cfgs(
    file: &Path,
    paths: &[(PathBuf, PathBuf, Vec<CfgPredicate>)],
    cache: &mut BTreeMap<PathBuf, Vec<CfgPredicate>>,
) -> Vec<CfgPredicate> {
    let key = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }
    let mut out = Vec::new();
    if let Some((_, declaring, cfgs)) = paths.iter().find(|(declared, _, _)| *declared == key) {
        out.extend(cfgs.iter().cloned());
        out.extend(module_cfgs(declaring, paths, cache));
    } else {
        let dir = key.parent().expect("a source file has a directory");
        let file_name = key.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let crate_root = matches!(file_name, "lib.rs" | "main.rs") && dir.ends_with("src");
        if !crate_root {
            let (name, parent_dir) = if file_name == "mod.rs" {
                (
                    dir.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                        .to_string(),
                    dir.parent()
                        .expect("a module dir has a parent")
                        .to_path_buf(),
                )
            } else {
                (
                    file_name.trim_end_matches(".rs").to_string(),
                    dir.to_path_buf(),
                )
            };
            let parents = [
                parent_dir.join("mod.rs"),
                parent_dir.with_extension("rs"),
                parent_dir.join("lib.rs"),
                parent_dir.join("main.rs"),
            ];
            if let Some(parent) = parents.iter().find(|p| p.is_file()) {
                out.extend(mod_decl_cfgs(parent, &name).unwrap_or_default());
                out.extend(module_cfgs(parent, paths, cache));
            }
        }
    }
    cache.insert(key, out.clone());
    out
}

/// One test target's files, each with its module path inside the target.
#[derive(Default)]
struct Target {
    files: Vec<(Vec<String>, PathBuf)>,
    /// A `harness = false` target lists its tests itself (nextest `--list`).
    harness_less: bool,
}

impl Target {
    /// A tree rooted at `dir` (a family `main.rs` or a crate `src/`).
    fn tree(dir: &Path) -> Self {
        let mut files = Vec::new();
        rs_files(dir, &mut files);
        let files = files
            .into_iter()
            .map(|file| {
                let rel = file
                    .strip_prefix(dir)
                    .expect("under the target dir")
                    .with_extension("");
                let mut module: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                if module
                    .last()
                    .is_some_and(|last| matches!(last.as_str(), "mod" | "main" | "lib"))
                {
                    module.pop();
                }
                (module, file)
            })
            .collect();
        Self {
            files,
            harness_less: false,
        }
    }

    /// A single-file target and the files it includes by `#[path]`.
    fn single(file: &Path) -> Self {
        let mut files = vec![(Vec::new(), file.to_path_buf())];
        let source = read(file);
        for literal in source
            .split("#[path = \"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
        {
            if let Some(dir) = file.parent() {
                let included = dir.join(literal);
                if included.is_file() {
                    files.push((Vec::new(), included));
                }
            }
        }
        Self {
            files,
            harness_less: false,
        }
    }
}

/// A workspace package: its test targets and its `src/` unit tests.
struct Package {
    targets: BTreeMap<String, Target>,
    lib: Target,
}

fn quoted_value(line: &str, key: &str) -> Option<String> {
    let (k, v) = line.split_once('=')?;
    (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
}

/// Every workspace package by name (the root `openapp-workspace-tests` included).
fn packages(root: &Path) -> BTreeMap<String, Package> {
    let manifest = read(&root.join("Cargo.toml"));
    let members_at = manifest.find("members").expect("workspace members");
    let list = &manifest[members_at
        ..members_at
            + manifest[members_at..]
                .find(']')
                .expect("members list closes")];
    let mut dirs = vec![root.to_path_buf()];
    dirs.extend(
        list.split('"')
            .skip(1)
            .step_by(2)
            .map(|member| root.join(member)),
    );
    let mut out = BTreeMap::new();
    for dir in dirs {
        let manifest = read(&dir.join("Cargo.toml"));
        let mut section = String::new();
        let mut name = None;
        let mut declared: Vec<(Option<String>, Option<String>, bool)> = Vec::new();
        for line in manifest.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                section = line.to_string();
                if section == "[[test]]" {
                    declared.push((None, None, false));
                }
                continue;
            }
            if section == "[package]" && name.is_none() {
                name = quoted_value(line, "name");
            } else if section == "[[test]]" {
                let last = declared.last_mut().expect("inside a [[test]]");
                last.0 = last.0.take().or_else(|| quoted_value(line, "name"));
                last.1 = last.1.take().or_else(|| quoted_value(line, "path"));
                last.2 |= quoted_value(line, "harness").is_some_and(|v| v == "false");
            }
        }
        let Some(name) = name else { continue };
        let mut targets = BTreeMap::new();
        let tests = dir.join("tests");
        if let Ok(entries) = std::fs::read_dir(&tests) {
            for entry in entries.flatten() {
                let path = entry.path();
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                if path.is_dir() && path.join("main.rs").is_file() {
                    targets.insert(stem, Target::tree(&path));
                } else if path.extension().is_some_and(|e| e == "rs") {
                    targets.insert(stem, Target::single(&path));
                }
            }
        }
        for (test, path, harness_less) in declared {
            let Some(test) = test else { continue };
            let file = match path {
                Some(path) => dir.join(path),
                None if tests.join(&test).join("main.rs").is_file() => {
                    tests.join(&test).join("main.rs")
                }
                None => tests.join(format!("{test}.rs")),
            };
            if !file.is_file() {
                continue;
            }
            let mut target = if file.file_name().is_some_and(|n| n == "main.rs") {
                Target::tree(file.parent().expect("main.rs has a dir"))
            } else {
                Target::single(&file)
            };
            target.harness_less = harness_less;
            targets.insert(test, target);
        }
        let lib = if dir.join("src").is_dir() {
            Target::tree(&dir.join("src"))
        } else {
            Target::default()
        };
        out.insert(name, Package { targets, lib });
    }
    out
}

/// Whether the code view of `source` defines `fn name` — with `test`, as a
/// test: a `#[test]` / `#[<path>::test]` attribute (a proptest case's
/// included) in the attribute run above it, not a helper the tests call.
fn defines_fn(source: &str, name: &str, test: bool) -> bool {
    let Ok(lexed) = xtask::walk::lex(source) else {
        return false;
    };
    let code = lexed.code();
    let bytes = code.as_bytes();
    let mut from = 0;
    while let Some(at) = code[from..].find("fn").map(|i| i + from) {
        from = at + 2;
        if (at > 0 && is_ident(bytes[at - 1]))
            || !bytes.get(from).is_some_and(u8::is_ascii_whitespace)
        {
            continue;
        }
        let rest = code[from..].trim_start();
        if rest
            .strip_prefix(name)
            .is_some_and(|after| !after.as_bytes().first().copied().is_some_and(is_ident))
        {
            let attributes = &code[header_start(code, at)..at];
            if !test || attributes.contains("#[test]") || attributes.contains("::test]") {
                return true;
            }
        }
    }
    false
}

/// Resolve a TESTED-BY to a test fn that exists, or say why it does not.
fn resolve(
    packages: &BTreeMap<String, Package>,
    spec: &str,
    cache: &mut BTreeMap<PathBuf, String>,
) -> Result<(), String> {
    let segments: Vec<&str> = spec.split("::").map(str::trim).collect();
    if segments.len() < 2
        || segments
            .iter()
            .any(|s| s.is_empty() || s.contains(char::is_whitespace))
    {
        return Err("is not `<package>::<target>[::<module>..]::<test fn>`".into());
    }
    let package = packages
        .get(segments[0])
        .ok_or_else(|| format!("names no workspace package `{}`", segments[0]))?;
    let (target, label, rest) = match package.targets.get(segments[1]) {
        Some(target) if segments.len() >= 3 => (target, segments[1], &segments[2..]),
        _ => (&package.lib, "its unit tests (src/)", &segments[1..]),
    };
    let (name, modules) = rest.split_last().expect("at least one segment");
    let found = target
        .files
        .iter()
        .filter(|(module, _)| {
            modules.is_empty()
                || (module.len() <= modules.len()
                    && module.iter().zip(modules.iter()).all(|(a, b)| a == b))
        })
        .any(|(_, file)| {
            let source = cache.entry(file.clone()).or_insert_with(|| read(file));
            defines_fn(source, name, !target.harness_less)
                || (target.harness_less
                    && (source.contains(&format!("\"{name}\""))
                        || source.contains(&format!("\"{name}: test\""))))
        });
    if found {
        Ok(())
    } else {
        Err(format!("names no `fn {name}` in `{}` {label}", segments[0]))
    }
}

// SEAM-TEST-TAXONOMY: cell=unsafe-tests × L1; kind=source-census; mechanism=every `unsafe { .. }`, non-empty `unsafe impl` and bodied `unsafe fn` in the src/ of openapp and its workspace dependency closure that macOS compiles carries exactly one `// TESTED-BY:` (resolving to an existing test fn) or `// UNTESTABLE-ON-MACOS: <reason>` marker in its SAFETY zone, and no marker is stale; RED with file:line, no allow-list
#[test]
fn every_macos_unsafe_site_names_the_test_that_runs_it() {
    let root = workspace();
    let packages = packages(&root);
    let mut chain = BTreeMap::new();
    let mut sources = BTreeMap::new();
    let mut findings = Vec::new();
    let (mut macos, mut elsewhere) = (0usize, 0usize);
    for krate in shipping_crates(&root) {
        let src = root.join("crates").join(&krate).join("src");
        let paths = path_decls(&src);
        let mut files = Vec::new();
        rs_files(&src, &mut files);
        for file in files {
            let rel = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .display()
                .to_string();
            let module = module_cfgs(&file, &paths, &mut chain);
            let (sites, markers) = file_sites(&read(&file));
            let mut claimed = BTreeSet::new();
            for site in &sites {
                claimed.extend(site.markers.iter().map(|(line, _)| *line));
                if !admits_macos(site.cfgs.iter().chain(module.iter())) {
                    elsewhere += 1;
                    for (line, _) in &site.markers {
                        findings.push(format!("{rel}:{line}: a marker on the `unsafe` {} at line {}, which macOS never compiles (stale)", site.kind, site.line));
                    }
                    continue;
                }
                macos += 1;
                match site.markers.as_slice() {
                    [] => findings.push(format!(
                        "{rel}:{}: an `unsafe` {} macOS compiles names no test — mark it `// {TESTED_BY} <package>::<target>::<test fn>` or `// {UNTESTABLE} <reason>`",
                        site.line, site.kind
                    )),
                    [(line, Marker::TestedBy(spec))] => {
                        if let Err(why) = resolve(&packages, spec, &mut sources) {
                            findings.push(format!("{rel}:{line}: `{TESTED_BY} {spec}` {why}"));
                        }
                    }
                    [(line, Marker::Untestable(reason))] if reason.is_empty() => findings.push(format!("{rel}:{line}: `{UNTESTABLE}` gives no reason")),
                    [_] => {}
                    many => findings.push(format!(
                        "{rel}:{}: an `unsafe` {} carries {} markers (lines {:?}) — exactly one",
                        site.line,
                        site.kind,
                        many.len(),
                        many.iter().map(|(line, _)| *line).collect::<Vec<_>>()
                    )),
                }
            }
            for (line, _) in markers.iter().filter(|(line, _)| !claimed.contains(line)) {
                findings.push(format!(
                    "{rel}:{line}: a marker in no `unsafe` site's zone (stale)"
                ));
            }
        }
    }
    assert!(macos > 250 && elsewhere > 100, "the census reads the shipping sources ({macos} macOS sites, {elsewhere} elsewhere — CENSUS.md counted 273 and 174)");
    assert!(
        findings.is_empty(),
        "{} unsafe marker finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=unsafe-tests × L1; kind=mechanism-witness; mechanism=the marker rule on synthetic sources — a marker in the statement or the run above it belongs to its site, one above a DIFFERENT statement does not, a doc comment is no marker, an empty `unsafe impl` and a bodiless `unsafe fn` are no sites, a bodied `unsafe fn` is one, cfgs on the statement / enclosing items / file decide macOS; and the resolver finds an integration test, a unit test and a harness-less target's fn while rejecting a missing fn, package or shape
#[test]
fn the_marker_rule_reads_zones_cfgs_and_test_names() {
    type Case = (
        &'static str,
        &'static str,
        Vec<(usize, &'static str, bool, usize)>,
    );
    // (name, source, [(site line, kind, macOS compiles it, markers in its zone)])
    let cases: [Case; 9] = [
        ("marker above the SAFETY note", "fn f() {\n    // TESTED-BY: a::b::c\n    // SAFETY: p is live.\n    let x = unsafe { *p };\n}\n", vec![(4, "block", true, 1)]),
        ("marker inside the statement", "fn f() {\n    let x = // TESTED-BY: a::b::c\n        unsafe { *p };\n}\n", vec![(3, "block", true, 1)]),
        ("marker above another statement", "fn f() {\n    // TESTED-BY: a::b::c\n    let frame = make();\n    unsafe { call(frame) }\n}\n", vec![(4, "block", true, 0)]),
        ("doc comment is no marker", "/// TESTED-BY: a::b::c\nunsafe fn f() {}\n", vec![(2, "fn", true, 0)]),
        ("declarations are no sites", "unsafe impl Send for S {}\ntrait T { unsafe fn g(); }\nunsafe extern \"C\" { fn h(); }\n", vec![]),
        ("a non-empty impl is a site", "// UNTESTABLE-ON-MACOS: a signed bundle\nunsafe impl GlobalAlloc for A { fn alloc() {} }\n", vec![(2, "impl", true, 1)]),
        ("statement cfg", "fn f() {\n    #[cfg(windows)]\n    let x = unsafe { g() };\n}\n", vec![(3, "block", false, 0)]),
        ("enclosing item cfg", "#[cfg(all(feature = \"gpu-vulkan\", any(windows, target_os = \"linux\")))]\nmod m {\n    fn f() { unsafe { g() } }\n}\n#[cfg(target_os = \"macos\")]\nfn k() { unsafe { g() } }\n", vec![(3, "block", false, 0), (6, "block", true, 0)]),
        ("file cfg", "#![cfg(target_os = \"linux\")]\nfn f() { unsafe { g() } }\n", vec![(2, "block", false, 0)]),
    ];
    let mut f = Vec::new();
    for (name, source, want) in cases {
        let (sites, _) = file_sites(source);
        let got: Vec<_> = sites
            .iter()
            .map(|s| (s.line, s.kind, admits_macos(&s.cfgs), s.markers.len()))
            .collect();
        if got != want {
            f.push(format!("{name}: {got:?}, want {want:?}"));
        }
    }
    let packages = packages(&workspace());
    let mut cache = BTreeMap::new();
    let resolves = [
        ("integration test", "openapp-workspace-tests::misc_6::conf_unsafe_every_macos_site_names_its_test::the_marker_rule_reads_zones_cfgs_and_test_names", true),
        ("unit test", "openapp-platform::app::native_quit_descriptors_read_enum_attributes_and_optional_parameters", true),
        ("harness-less target's fn", "openapp-platform::seam_a11y_change_observer_live::main", true),
        ("harness-less target's listed name", "openapp-platform::seam_a11y_change_observer_live::a11y_change_observer_band", true),
        ("a listed name is no fn elsewhere", "openapp-platform::misc_4::a11y_change_observer_band", false),
        ("missing fn", "openapp-workspace-tests::misc_6::no_such_test_fn", false),
        ("a test helper is no test", "openapp-platform::macos::open_documents_apple_event::tests::file_descriptor", false),
        ("missing package", "openapp-nowhere::misc::t", false),
        ("bare name", "a_test_fn", false),
    ];
    for (name, spec, ok) in resolves {
        let got = resolve(&packages, spec, &mut cache);
        if got.is_ok() != ok {
            f.push(format!("resolve {name} `{spec}`: {got:?}"));
        }
    }
    assert!(f.is_empty(), "[marker rule] {}", f.join("\n"));
}
