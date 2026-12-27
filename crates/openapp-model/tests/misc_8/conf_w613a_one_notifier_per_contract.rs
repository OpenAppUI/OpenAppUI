//! **A model contract carries ONE publisher** (card `w6-13a`).
//!
//! Every model contract (`ListModel`, `TableModel`, `TreeNavigation` /
//! `TreeModel`, and the grid model `SparseGridModel`) has two channels: `reactivity()` (the invalidation
//! the widgets track) and `subscribe()` (the precise deltas). Before w6-13a an
//! implementor WROTE both, so it could wire `reactivity()` to a different
//! publisher than the one behind `subscribe()`, or invalidate through the public
//! `ModelReactivity::publish_*` without a delta — the two channels diverged.
//!
//! The contract: each model contract requires ONE `ModelPublisher::notifier()`
//! and PROVIDES both channels from it through the sealed `ModelChannels`
//! (one blanket impl; nothing to override), and publication is crate-private.
//!
//! - arms a / b / b2 / c — decided from the tree (AP#15 source-presence), each
//!   naming its offenders by exact line;
//! - the divergent shape (a model whose `reactivity()` is its own publisher and
//!   whose `subscribe()` forwards elsewhere) is a trybuild compile-FAIL fixture
//!   (`ui/model_contract_writes_its_own_reactivity_fail.rs`); was the
//!   behavioural arm d here, RED before the door closed.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// The contract traits and the file each is declared in.
const CONTRACTS: &[(&str, &str)] = &[
    ("ListModel", "crates/openapp-model/src/list.rs"),
    ("TableModel", "crates/openapp-model/src/table.rs"),
    (
        "TreeNavigation",
        "crates/openapp-model/src/tree_navigation.rs",
    ),
    ("TreeModel", "crates/openapp-model/src/tree.rs"),
];

/// The contracts that carry the publisher themselves (`TreeModel` inherits it
/// from `TreeNavigation`), with their change type.
const PUBLISHING: &[(&str, &str)] = &[
    ("ListModel", "ListChange"),
    ("TableModel", "TableChange"),
    ("TreeNavigation", "TreeChange"),
];

const CHANNELS: &[&str] = &["fn reactivity(", "fn subscribe("];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            // Build output, and the trybuild compile-FAIL fixtures (which
            // write the forbidden shape on purpose).
            if name == "target" || name == "ui" || name.starts_with('.') {
                continue;
            }
            rust_files(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// The compiled code of a file, line by line: comments blanked, and the code
/// of fenced doc examples (doctests compile) un-prefixed.
fn code_lines(text: &str) -> Vec<String> {
    let lexed = openapp_test_source::walk::lex(text).expect("source-presence input must lex");
    // A doc line comment's prose, by its line (the one lexer types it).
    let docs: std::collections::HashMap<usize, &str> = lexed
        .comments()
        .filter(|c| !c.block && c.kind != openapp_test_source::walk::CommentKind::Plain)
        .map(|c| (c.line, c.text))
        .collect();
    let mut out = Vec::new();
    let mut in_fence = false;
    for (i, line) in lexed.without_comments().lines().enumerate() {
        if let Some(rest) = docs.get(&(i + 1)).filter(|_| line.trim().is_empty()) {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            if rest.trim_start().starts_with("```") {
                in_fence = !in_fence;
                out.push(String::new());
            } else if in_fence {
                // `# ` hides a doctest line from the rendered docs; it still compiles.
                out.push(rest.strip_prefix("# ").unwrap_or(rest).to_string());
            } else {
                out.push(String::new());
            }
            continue;
        }
        in_fence = false;
        out.push(line.to_string());
    }
    out
}

// Heat 3 / U5-4: `strip_comment` (a hand-rolled per-line `//` cutter) is retired —
// `code_lines` reads the one lexer (`openapp_test_source::walk`).

fn last_path_ident(token: &str) -> &str {
    let token = token.split('<').next().unwrap_or(token);
    token.rsplit("::").next().unwrap_or(token).trim()
}

/// `impl<…> Trait<…> for Type<…> {` → `(Some(Trait), Type)`; `impl<…> Type<…> {`
/// → `(None, Type)`.
fn impl_header(line: &str) -> Option<(Option<String>, String)> {
    let t = line.trim_start();
    let rest = t.strip_prefix("impl")?;
    if !(rest.starts_with('<') || rest.starts_with(' ')) {
        return None;
    }
    // Skip the impl's own generics.
    let mut rest = rest.trim_start();
    if rest.starts_with('<') {
        let mut depth = 0usize;
        let mut end = 0;
        for (i, c) in rest.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        end = i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = rest[end..].trim_start();
    }
    let head = rest
        .split('{')
        .next()
        .unwrap_or(rest)
        .split(" where ")
        .next()
        .unwrap_or(rest);
    match head.split_once(" for ") {
        Some((tr, ty)) => Some((
            Some(last_path_ident(tr.trim()).to_string()),
            last_path_ident(ty.trim()).to_string(),
        )),
        None => Some((None, last_path_ident(head.trim()).to_string())),
    }
}

/// One `impl` block: the trait (if any), the type, and its lines.
struct ImplBlock {
    file: String,
    tr: Option<String>,
    ty: String,
    lines: Vec<(usize, String)>,
}

/// Every `impl` block of the files that name a contract. Arms b and b2 pair an
/// implementor with its channels inside one file, so no other file can offend.
fn impl_blocks() -> Vec<ImplBlock> {
    let root = root();
    let mut files = Vec::new();
    for dir in ["crates", "examples", "tests"] {
        rust_files(&root.join(dir), &mut files);
    }
    files.sort();
    let mut blocks = Vec::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !text.contains("impl") || !contract_names().iter().any(|name| text.contains(name)) {
            continue;
        }
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let lines = code_lines(&text);
        let mut i = 0;
        while i < lines.len() {
            let Some((tr, ty)) = impl_header(&lines[i]) else {
                i += 1;
                continue;
            };
            let mut depth: i64 = 0;
            let mut opened = false;
            let mut body = Vec::new();
            let mut j = i;
            while j < lines.len() {
                for c in lines[j].chars() {
                    match c {
                        '{' => {
                            depth += 1;
                            opened = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                body.push((j + 1, lines[j].clone()));
                if opened && depth <= 0 {
                    break;
                }
                j += 1;
            }
            blocks.push(ImplBlock {
                file: rel.clone(),
                tr,
                ty,
                lines: body,
            });
            i = j + 1;
        }
    }
    blocks
}

fn channel_lines(block: &ImplBlock) -> Vec<String> {
    block
        .lines
        .iter()
        .filter(|(_, l)| CHANNELS.iter().any(|c| l.contains(c)))
        .map(|(n, l)| format!("  {}:{}: {}", block.file, n, l.trim()))
        .collect()
}

fn contract_names() -> Vec<&'static str> {
    CONTRACTS.iter().map(|(name, _)| *name).collect()
}

/// The `pub trait Name` block of `file`: its header (to the `{`) and its body.
fn trait_block(file: &str, name: &str) -> (String, Vec<(usize, String)>) {
    let text = std::fs::read_to_string(root().join(file)).expect("contract source");
    let lines = code_lines(&text);
    let start = lines
        .iter()
        .position(|l| l.trim_start().starts_with(&format!("pub trait {name}")))
        .unwrap_or_else(|| panic!("`pub trait {name}` not found in {file}"));
    let mut header = String::new();
    let mut body = Vec::new();
    let mut depth: i64 = 0;
    let mut opened = false;
    for (k, line) in lines.iter().enumerate().skip(start) {
        if !opened {
            header.push_str(line.split('{').next().unwrap_or(line));
            header.push(' ');
        }
        for c in line.chars() {
            match c {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        body.push((k + 1, line.clone()));
        if opened && depth <= 0 {
            break;
        }
    }
    (header, body)
}

/// **(a)** Each publishing contract declares `ModelPublisher<Change = …> +
/// ModelChannels` as its supertraits, and no contract declares a channel of its
/// own.
#[test]
fn a_each_contract_requires_one_publisher_and_declares_no_channel() {
    let mut failures = Vec::new();
    for (name, file) in CONTRACTS {
        let (header, body) = trait_block(file, name);
        // Whitespace- and `crate::`-insensitive: a contract inside openapp-model may
        // path-qualify its change type.
        let compact: String = header
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .replace("crate::", "");
        if let Some((_, change)) = PUBLISHING.iter().find(|(n, _)| n == name) {
            if !compact.contains(&format!("ModelPublisher<Change={change}>"))
                || !compact.contains("ModelChannels")
            {
                failures.push(format!(
                    "  {file}: `{}` does not require `ModelPublisher<Change = {change}> + ModelChannels`",
                    header.trim()
                ));
            }
        }
        for (n, l) in body
            .iter()
            .filter(|(_, l)| CHANNELS.iter().any(|c| l.contains(c)))
        {
            failures.push(format!(
                "  {file}:{n}: `{name}` declares its own channel: {}",
                l.trim()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} contract line(s) still let an implementor write a channel (want: one `notifier()`, both channels provided):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// **(b)** No implementor of a model contract writes `reactivity()` or
/// `subscribe()`.
#[test]
fn b_no_implementor_writes_its_own_channels() {
    let contracts = contract_names();
    let mut failures = Vec::new();
    for block in impl_blocks() {
        if block.tr.as_deref().is_some_and(|t| contracts.contains(&t)) {
            failures.extend(channel_lines(&block));
        }
    }
    assert!(
        failures.is_empty(),
        "{} implementor line(s) write a channel the contract should provide from `notifier()`:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// **(b2)** No implementor of a model contract carries an INHERENT
/// `reactivity()` / `subscribe()` (an inherent method shadows the provided one).
#[test]
fn b2_no_contract_implementor_has_inherent_channels() {
    let contracts = contract_names();
    let blocks = impl_blocks();
    let implementors: std::collections::HashSet<(String, String)> = blocks
        .iter()
        .filter(|b| b.tr.as_deref().is_some_and(|t| contracts.contains(&t)))
        .map(|b| (b.file.clone(), b.ty.clone()))
        .collect();
    let mut failures = Vec::new();
    for block in &blocks {
        if block.tr.is_none() && implementors.contains(&(block.file.clone(), block.ty.clone())) {
            failures.extend(channel_lines(block));
        }
    }
    assert!(
        failures.is_empty(),
        "{} inherent channel line(s) on a contract implementor shadow the provided channel:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// **(c)** Publication is crate-private: only `Notifier::notify` publishes.
#[test]
fn c_publication_is_crate_private() {
    let file = "crates/openapp-model/src/reactivity.rs";
    let text = std::fs::read_to_string(root().join(file)).expect("reactivity source");
    let failures: Vec<String> = code_lines(&text)
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("pub fn publish_"))
        .map(|(n, l)| format!("  {file}:{}: {}", n + 1, l.trim()))
        .collect();
    assert!(
        failures.is_empty(),
        "{} public publication door(s) let a model invalidate without a delta:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
