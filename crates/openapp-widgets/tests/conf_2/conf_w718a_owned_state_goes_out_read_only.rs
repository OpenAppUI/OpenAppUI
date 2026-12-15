//! Card `w7-18a` (RED-first) — owned state goes out READ-ONLY.
//!
//! The rule (w7-18 ruling (2), absolute, ledger-free): no public method on a
//! public type hands out a writable `Signal<T>` / `&Signal<T>`, and no `pub`
//! field of a public struct is a `Signal`. Owned state goes out as
//! `ReadSignal<T>` (or `Memo<T>`); a getter for a value the app bound returns
//! `ReadSignal` too — the app holds the writable handle it passed in; a
//! default-owned, app-replaceable cell likewise (an app that writes binds its
//! own); a `_for_test` getter returns `ReadSignal` or becomes a
//! `set_*_for_test` writer. A writable handle out of a type is a second owner
//! of its state: anyone can `set` what the widget or the runtime decides.
//!
//! The scan: production code of every crate (`crates/*/src`) except
//! `openapp-signals` (the Signal type's own API) and the __test-support crates
//! (`openapp-widgets-testkit`, `openapp-test-worker`); `#[cfg(test)]` module
//! bodies and comment lines are skipped. The scanned functions are every
//! `pub fn` inside an inherent `impl` of a type declared `pub` in the same
//! crate — methods AND associated functions (w5-191: `Theme::system_signal`
//! had no `self`) — and every FREE `pub fn` (outside any `impl`; w5-191:
//! `window_size()`, `print_pdf`); its return type is read up to the body's
//! `{` (multi-line signatures included). An `impl` block runs from its header
//! to the closing `}` at the header's own indentation. The writable handle
//! types are a ROSTER (hunt U6-3): `Signal<` and `SignalBinding<` (the
//! writable view of a source), each matched at a word start, so
//! `ReadSignal<` never matches.
//!
//! RED by file:line until w7-18a lands (55 getters + the `pub` fields on the
//! measurement, sniff 52eddd483); green with no allow-list. Extended by w5-191
//! (free + associated functions; RED on the four it re-typed). Extended by
//! heat 1 lane D (hunt U6-3): the `SignalBinding` getters — RED on the nine
//! (`selection_signal` on DatePicker / TimePicker / CalendarView,
//! `spellcheck_binding` on the six editor handles).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

const EXCLUDED_CRATES: &[&str] = &[
    "openapp-signals",
    "openapp-widgets-testkit",
    "openapp-test-worker",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The 0-based line indices inside `#[cfg(test)] mod … { … }` bodies.
fn test_module_lines(lines: &[&str]) -> HashSet<usize> {
    let mut skipped = HashSet::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_start().starts_with("#[cfg(test)]") {
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim_start().starts_with("#[") {
                j += 1;
            }
            if j < lines.len() && lines[j].trim_start().contains("mod ") && lines[j].contains('{') {
                let mut depth: i32 = 0;
                let mut k = j;
                loop {
                    depth += lines[k].matches('{').count() as i32;
                    depth -= lines[k].matches('}').count() as i32;
                    skipped.insert(k);
                    if depth <= 0 || k + 1 >= lines.len() {
                        break;
                    }
                    k += 1;
                }
                i = k + 1;
                continue;
            }
        }
        i += 1;
    }
    skipped
}

/// The writable reactive handle types (hunt U6-3): `Signal<T>` and
/// `SignalBinding<T>` (a writable view of a source, openapp-signals
/// binding.rs). A getter returning either hands out a second writer.
const WRITABLE_HANDLES: &[&str] = &["Signal<", "SignalBinding<"];

/// A writable handle type from [`WRITABLE_HANDLES`] at a word start (so
/// `ReadSignal<` / `MySignal<` never match), optionally path-qualified
/// (`openapp_signals::Signal<`, `openapp_signals::SignalBinding<`).
fn mentions_writable_signal(text: &str) -> bool {
    let bytes = text.as_bytes();
    WRITABLE_HANDLES.iter().any(|token| {
        let mut from = 0;
        while let Some(at) = text[from..].find(token) {
            let start = from + at;
            let word_start = start == 0
                || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
            if word_start {
                return true;
            }
            from = start + 1;
        }
        false
    })
}

/// The identifier right after `struct` / `enum` on a declaration line, with
/// whether it is plainly `pub` (not `pub(crate)` / `pub(super)` / private).
fn declared_type(line: &str) -> Option<(String, bool)> {
    let t = line.trim_start();
    let public = t.starts_with("pub struct ") || t.starts_with("pub enum ");
    let rest = [
        "pub struct ",
        "pub enum ",
        "pub(crate) struct ",
        "pub(crate) enum ",
        "pub(super) struct ",
        "struct ",
        "enum ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some((name, public))
}

/// The self type of an `impl` header line (`impl<T> Foo<T> {`,
/// `impl Foo {`); `None` for a trait impl (`impl X for Y`, its methods are
/// not `pub fn`).
fn impl_self_type(line: &str) -> Option<String> {
    let t = line.trim_start();
    let mut rest = t.strip_prefix("impl")?;
    if !(rest.starts_with(' ') || rest.starts_with('<')) {
        return None;
    }
    if rest.starts_with('<') {
        let mut depth = 0;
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
        rest = &rest[end..];
    }
    let head = rest.split('{').next()?.trim();
    if head.contains(" for ") {
        return None;
    }
    let path = head.split('<').next()?.trim();
    let name = path.rsplit("::").next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// `file` from its crate directory on (`openapp-widgets/src/…`).
fn crate_relative(file: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in file.components() {
        match c {
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::CurDir => {}
            other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    match parts.iter().rposition(|p| p == "crates") {
        Some(i) => parts[i + 1..].join("/"),
        None => file.display().to_string(),
    }
}

struct Source {
    file: PathBuf,
    lines: Vec<String>,
}

/// A source file's lines as the one lexer (`xtask::walk`) sees them: comments
/// blanked, so a commented-out signature is no line of code.
fn source(file: PathBuf, text: &str) -> Source {
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    Source {
        file,
        lines: lexed
            .without_comments()
            .lines()
            .map(str::to_string)
            .collect(),
    }
}

/// Every finding in one crate's sources: `file:line — what`.
fn scan_crate(sources: &[Source]) -> Vec<String> {
    // The crate's plainly-`pub` types.
    let mut public_types = HashSet::new();
    for src in sources {
        for line in &src.lines {
            if let Some((name, true)) = declared_type(line) {
                public_types.insert(name);
            }
        }
    }
    let mut found = Vec::new();
    for src in sources {
        let lines: Vec<&str> = src.lines.iter().map(String::as_str).collect();
        let skipped = test_module_lines(&lines);
        // The open `impl` block: its self type (`None` for a trait impl) and
        // the indentation of its header, whose `}` closes it.
        let mut current_impl: Option<(Option<String>, usize)> = None;
        let mut current_struct: Option<(String, bool)> = None;
        for (n, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            if skipped.contains(&n) {
                continue;
            }
            if trimmed.starts_with("impl ") || trimmed.starts_with("impl<") {
                let opens = trimmed.matches('{').count();
                let closes = trimmed.matches('}').count();
                current_impl =
                    (opens == 0 || opens > closes).then(|| (impl_self_type(trimmed), indent));
                current_struct = None;
            } else if let Some(decl) = declared_type(line) {
                current_struct = Some(decl);
            } else if trimmed.starts_with('}') {
                current_struct = None;
                if current_impl.as_ref().is_some_and(|(_, at)| *at == indent) {
                    current_impl = None;
                }
            }
            // (1) A public method, associated function or free function
            // handing out a writable Signal.
            if trimmed.starts_with("pub fn ") {
                let owner = match &current_impl {
                    None => None,
                    Some((Some(owner), _)) if public_types.contains(owner) => Some(owner.as_str()),
                    Some(_) => continue,
                };
                let mut signature = String::new();
                for next in lines.iter().skip(n).take(12) {
                    signature.push_str(next);
                    signature.push(' ');
                    if next.contains('{') || next.trim_end().ends_with(';') {
                        break;
                    }
                }
                let signature = signature.split('{').next().unwrap_or("").to_string();
                let returns = signature.split_once("->").map(|(_, r)| r).unwrap_or("");
                if mentions_writable_signal(returns) {
                    let name = trimmed
                        .split(['(', '<'])
                        .next()
                        .unwrap_or(trimmed)
                        .trim_start_matches("pub fn ");
                    let what = match owner {
                        Some(owner) => format!("{owner}::{name}"),
                        None => format!("{name} (free fn)"),
                    };
                    found.push(format!("{}:{} — {what}", crate_relative(&src.file), n + 1));
                }
            }
            // (2) A `pub` Signal field of a public struct.
            if let Some((owner, true)) = &current_struct {
                if let Some(rest) = trimmed.strip_prefix("pub ") {
                    if let Some((name, ty)) = rest.split_once(':') {
                        let name = name.trim();
                        if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                            && mentions_writable_signal(ty)
                        {
                            found.push(format!(
                                "{}:{} — {owner}.{name} (pub field)",
                                crate_relative(&src.file),
                                n + 1
                            ));
                        }
                    }
                }
            }
        }
    }
    found
}

fn crate_sources(src_dir: &Path) -> Vec<Source> {
    let mut files = Vec::new();
    rust_files(src_dir, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|file| {
            let text = std::fs::read_to_string(&file).expect("readable source");
            source(file, &text)
        })
        .collect()
}

/// Binding FACTORIES (owner ruling 2026-11-11): a function whose whole purpose
/// is to mint a binding over a read-only source and the owner's own write
/// operation. It hands out no owned cell — every write goes through the
/// owner's edit door — so it is not a second owner of the state.
/// `(crate-relative file, Owner::name, the constructor its body must use)`.
/// The premise is checked: the function must exist, and its body must build the
/// binding with that owner-write constructor (never clone a stored `Signal`).
const BINDING_FACTORIES: &[(&str, &str, &str)] = &[
    (
        "openapp-model/src/edit_store.rs",
        "EditStore::binding",
        "SignalBinding::with_writer(",
    ),
    (
        "openapp-model/src/keyed_items.rs",
        "KeyedItems::item",
        "SignalBinding::with_accessors(",
    ),
];

/// The body of the `pub fn` declared on 1-based `line` of `file` (to the
/// closing brace at the declaration's own indentation).
fn function_body(crates: &Path, file: &str, line: usize) -> String {
    let text = std::fs::read_to_string(crates.join(file)).expect("readable factory source");
    let lines: Vec<&str> = text.lines().collect();
    let head = lines[line - 1];
    let indent = head.len() - head.trim_start().len();
    let close = format!("{}}}", " ".repeat(indent));
    lines[line - 1..]
        .iter()
        .take_while(|l| **l != close)
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn no_public_method_or_field_hands_out_a_writable_signal() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut names: Vec<_> = std::fs::read_dir(&crates)
        .expect("the crates dir")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.join("src").is_dir())
        .collect();
    names.sort();
    let mut found = Vec::new();
    for dir in names {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        if EXCLUDED_CRATES.contains(&name.as_str()) {
            continue;
        }
        found.extend(scan_crate(&crate_sources(&dir.join("src"))));
    }
    // Each registered factory must be a real finding (no stale entry) whose
    // body proves the owner-write shape; only then is it not a finding.
    for (file, what, constructor) in BINDING_FACTORIES {
        let at = found
            .iter()
            .position(|f| f.starts_with(&format!("{file}:")) && f.ends_with(&format!("— {what}")))
            .unwrap_or_else(|| {
                panic!(
                    "binding factory `{what}` in {file} is not a finding: remove the stale entry"
                )
            });
        let line: usize = found[at]
            .split(':')
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|n| n.parse().ok())
            .expect("a finding names its line");
        let body = function_body(&crates, file, line);
        assert!(
            body.contains(constructor),
            "binding factory `{what}` no longer builds its binding with `{constructor}` over the owner's \
             write operation — it may hand out an owned cell. Re-audit before keeping the entry."
        );
        found.remove(at);
    }
    assert!(
        found.is_empty(),
        "{} public writable Signal handle(s) — owned state must go out READ-ONLY (`ReadSignal<T>`): an app-bound \
         value's getter returns `ReadSignal` too (the app holds the writable it passed in), a writer gets a NAMED door \
         (w7-18 ruling (2)):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

/// The scanner's own rules: a writable `Signal<` return or `pub` field on a
/// public type is caught, and so are a `self`-less associated function and a
/// FREE function (w5-191) — at the top level, after an `impl` has closed, and
/// inside an inline module, and a writable `SignalBinding<` getter (U6-3);
/// `ReadSignal<`, a private type, a trait impl, a
/// `pub(crate)` free fn, a `#[cfg(test)]` module and a comment are not.
#[test]
fn the_scanner_catches_writable_handles_and_nothing_else() {
    let src = [
        "pub struct Widget {",
        "    pub value: Signal<u32>,",
        "    pub read: ReadSignal<u32>,",
        "}",
        "struct Private {",
        "    pub cell: Signal<u32>,",
        "}",
        "impl Widget {",
        "    pub fn value_signal(&self) -> Signal<u32> {",
        "    pub fn read_signal(&self) -> ReadSignal<u32> {",
        "    pub fn bound(&self)",
        "        -> &openapp_signals::Signal<String>",
        "    {",
        "    pub fn new() -> Signal<u32> {",
        "    // pub fn commented(&self) -> Signal<u32> {",
        "    pub fn binding(&self) -> openapp_signals::SignalBinding<bool> {",
        "    pub fn read_binding(&self) -> ReadSignal<bool> {",
        "    // pub fn commented_binding(&self) -> SignalBinding<bool> {",
        "}",
        "impl Private {",
        "    pub fn cell(&self) -> Signal<u32> {",
        "}",
        "impl Clone for Widget {",
        "}",
        "pub fn window_size() -> Signal<Size> {",
        "pub fn read_size() -> ReadSignal<Size> {",
        "pub(crate) fn writer() -> Signal<Size> {",
        "pub fn print<F: Fn()>(job: F)",
        "    -> openapp_signals::Signal<Outcome>",
        "{",
        "pub mod inner {",
        "    pub fn nested() -> Signal<u8> {",
        "}",
        "#[cfg(test)]",
        "mod tests {",
        "    pub fn t(&self) -> Signal<u32> {",
        "    pub fn free_in_test() -> Signal<u32> {",
        "}",
    ];
    let found = scan_crate(&[source(
        PathBuf::from("/x/crates/openapp-widgets/src/w.rs"),
        &src.join("\n"),
    )]);
    assert_eq!(
        found,
        vec![
            "openapp-widgets/src/w.rs:2 — Widget.value (pub field)",
            "openapp-widgets/src/w.rs:9 — Widget::value_signal",
            "openapp-widgets/src/w.rs:11 — Widget::bound",
            "openapp-widgets/src/w.rs:14 — Widget::new",
            "openapp-widgets/src/w.rs:16 — Widget::binding",
            "openapp-widgets/src/w.rs:25 — window_size (free fn)",
            "openapp-widgets/src/w.rs:28 — print (free fn)",
            "openapp-widgets/src/w.rs:32 — nested (free fn)",
        ],
        "the pub Signal field, the getters (a `SignalBinding` one included, a `ReadSignal` one and a commented one not), the self-less associated fn and the three free fns; got {found:?}"
    );
}
