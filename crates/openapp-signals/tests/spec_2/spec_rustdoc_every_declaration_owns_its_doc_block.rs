//! SPEC WITNESS (area: production rustdoc — STRUCTURAL, doc-block ownership).
//!
//! # The class this exists to catch: an item wedged between a doc block and
//! # the item that block documents
//!
//! Rustdoc attaches a `///` run to **whatever declaration comes next**. So
//! inserting a new declaration between an existing block and its item silently
//! does two things at once: the new item renders with somebody else's prose
//! glued on top of its own, and the ORIGINAL item is left with no
//! documentation at all. Neither shows up as a compiler warning, neither
//! changes behaviour, and neither is visible in a diff that is read as "a new
//! `static` was added here".
//!
//! It has happened TWICE in this crate, in consecutive commits, in the two
//! different item kinds it can happen to:
//!
//! * `9d1583faa` — `enrol_computation_in_scope` was inserted between
//!   `detach_computation_from_scope`'s doc block and its `fn`. Detach lost its
//!   documentation; enrol rendered with detach's text prepended, including a
//!   "clean no-op" sentence that is the exact OPPOSITE of what enrol does.
//! * the commit that carries this file — `WIDGET_TRACKING_SERIAL` was inserted
//!   between `WIDGET_TRACKING_STACK`'s 13-line block and its `static`, so a
//!   `Cell<u64>` was documented as a "stack of `(widget_id, field_tag)`
//!   entries … the top of the stack is the widget whose body is currently
//!   executing", and the stack itself was undocumented.
//!
//! Both were found by a human reading the diff. The second was found in the
//! review of the commit that fixed the first. That is the signature of a class
//! that needs a MECHANISM, not another careful reader.
//!
//! # The mechanism, and why it is exactly this rule
//!
//! Both instances left the victim item **with no doc line immediately above
//! it**. So the invariant that was broken — twice, in both item kinds — is:
//!
//! > every `static`, and every `fn` that is not a trait-impl member, is
//! > immediately preceded by its own `///` block.
//!
//! That is checked here over the live `src/`. It is a real documentation rule
//! in its own right (this crate documents its declarations), and it happens to
//! be the precise negation of the failure mode: you cannot steal an item's doc
//! block without leaving that item bare, and a bare declaration is RED.
//!
//! **What is deliberately NOT required.** Members of an `impl Trait for Type`
//! block (`Drop::drop`, `Clone::clone`, `From::from`, `Default::default`) are
//! exempt: their contract is the trait's, documenting them individually is
//! noise, and the class cannot hide there — a stolen doc block on a trait
//! member is a block on `fn drop`, which is not where anybody puts prose.
//!
//! **Keyed on (file, item-name), never on line numbers.** The wave-6 lesson:
//! a location-keyed assertion encodes the bug, goes stale on any edit above
//! it, and can be "fixed" by moving code. Every observable this file compares
//! is a `(file, kind, name)` triple, which is a property of the source and
//! survives every refactor that does not change the API.
//!
//! Classification: GREEN_COVERAGE (see the AP#18 revert-replay in the
//! commit message: re-wedging `WIDGET_TRACKING_SERIAL` above
//! `WIDGET_TRACKING_STACK`'s block turns this file RED, naming
//! `runtime.rs::WIDGET_TRACKING_STACK`).
//!
//! Run: `cargo nextest run -p openapp-signals -E \
//!   'test(every_declaration_is_immediately_preceded_by_its_own_doc_block)'`

use std::fs;

/// Every `src/` file this rule covers. The whole crate — a doc block can be
/// stolen anywhere, and the two observed instances were in two different
/// files.
///
/// This list is NOT an allow-list that a new file can be omitted from by
/// inaction: [`every_src_file_is_covered_by_this_witness`] reads the directory
/// and fails if `src/` holds a `.rs` this list does not name. That is the
/// same deny-by-default correction the sibling thread-affinity witness took,
/// applied here before the same hole can open — a coverage list somebody has
/// to remember to extend is a hole with a countdown on it.
const FILES: &[&str] = &[
    "src/lib.rs",
    "src/signal.rs",
    "src/binding.rs",
    "src/aggregate_binding.rs",
    "src/edit_session.rs",
    "src/subscribers.rs",
    "src/read_signal.rs",
    "src/read_observer.rs",
    "src/derived.rs",
    "src/effect.rs",
    "src/evaluation_probe.rs",
    "src/event.rs",
    "src/scope.rs",
    "src/runtime.rs",
    "src/graph.rs",
    "src/field_tag.rs",
    "src/memo_eq_impls.rs",
    "src/leak_check.rs",
    "src/leak_sentinel.rs",
    // Moved in from openapp-widget by card `style-one-storage`, and named
    // here by the coverage arm that refuses to let a file arrive unwatched.
    "src/maybe_signal.rs",
];

/// Read a source file under this crate's `src/` by crate-relative path.
fn read_src(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The declaration kinds this rule covers, for the report's own legibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Static,
    Fn,
}

/// Is `line`, with leading indent removed, the start of a `static` declaration?
/// Returns its name.
fn static_name(trimmed: &str) -> Option<String> {
    let rest = trimmed
        .strip_prefix("pub ")
        .map_or(trimmed, str::trim_start);
    // `pub(crate) static` / `pub(super) static` too.
    let rest = if let Some(open) = rest.strip_prefix("pub(") {
        open.split_once(')').map_or(rest, |(_, r)| r.trim_start())
    } else {
        rest
    };
    let rest = rest.strip_prefix("static ")?;
    let rest = rest.strip_prefix("mut ").unwrap_or(rest);
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    // A `static` declaration always types itself; `static` in prose does not.
    if name.is_empty() || !rest[name.len()..].trim_start().starts_with(':') {
        return None;
    }
    Some(name)
}

/// Is `line`, with leading indent removed, the start of a `fn` declaration?
/// Returns its name. Crosses the visibility and the optional
/// `const` / `async` / `unsafe` / `extern "ABI"` qualifiers in any order, so no
/// spelling of a function declaration is invisible to this scan.
fn fn_name(trimmed: &str) -> Option<String> {
    let mut rest = trimmed;
    if let Some(r) = rest.strip_prefix("pub") {
        rest = if let Some(open) = r.strip_prefix('(') {
            open.split_once(')').map(|(_, r)| r)?
        } else {
            r
        };
        rest = rest.trim_start();
    }
    loop {
        if let Some(r) = rest.strip_prefix("fn ") {
            let name: String = r
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            return (!name.is_empty()).then_some(name);
        }
        let mut advanced = None;
        for kw in ["const ", "async ", "unsafe ", "default "] {
            if let Some(r) = rest.strip_prefix(kw) {
                advanced = Some(r.trim_start());
                break;
            }
        }
        if advanced.is_none() {
            if let Some(r) = rest.strip_prefix("extern ") {
                let r = r.trim_start();
                advanced = Some(match r.strip_prefix('"') {
                    Some(abi) => abi.split_once('"').map(|(_, r)| r.trim_start())?,
                    None => r,
                });
            }
        }
        rest = advanced?;
    }
}

/// Every covered declaration in `src`, as `(kind, name, has_own_doc_block)`.
///
/// "Has its own doc block" = the nearest preceding line that is not blank, not
/// an attribute and not a `//` implementation comment is a `///` line. That is
/// precisely the relationship rustdoc itself uses to attach a block, so the
/// check cannot drift away from what rustdoc renders.
fn declarations(src: &str) -> Vec<(Kind, String, bool)> {
    // The one lexer (`openapp_test_source::walk`): declarations are found in its
    // comment-blanked view, and a doc block is the one rustdoc attaches.
    let lexed = openapp_test_source::walk::lex(src).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let mut out = Vec::new();
    // `impl Trait for Type` bodies are exempt (see the banner). Tracked by
    // brace depth so a nested block inside one stays exempt.
    let mut depth: i32 = 0;
    let mut trait_impl_depth: Option<i32> = None;

    for (i, raw) in lines.iter().enumerate() {
        let t = raw.trim_start();

        if trait_impl_depth.is_none()
            && (t == "impl" || t.starts_with("impl ") || t.starts_with("impl<"))
        {
            // Gather the header across line breaks until its opening brace.
            let mut head = String::from(t);
            let mut j = i;
            while !head.contains('{') && j + 1 < lines.len() {
                j += 1;
                head.push(' ');
                head.push_str(lines[j].trim());
            }
            if head.contains(" for ") {
                trait_impl_depth = Some(depth);
            }
        }

        if trait_impl_depth.is_none() {
            let found = static_name(t)
                .map(|n| (Kind::Static, n))
                .or_else(|| fn_name(t).map(|n| (Kind::Fn, n)));
            if let Some((kind, name)) = found {
                let documented = !lexed.doc_before(starts[i]).is_empty();
                out.push((kind, name, documented));
            }
        }

        depth += raw.matches('{').count() as i32 - raw.matches('}').count() as i32;
        if let Some(d) = trait_impl_depth {
            if depth <= d {
                trait_impl_depth = None;
            }
        }
    }
    out
}

#[test]
fn every_declaration_is_immediately_preceded_by_its_own_doc_block() {
    let mut scanned = 0usize;
    let mut bare: Vec<String> = Vec::new();

    for file in FILES {
        for (kind, name, documented) in declarations(&read_src(file)) {
            scanned += 1;
            if !documented {
                bare.push(format!("{file}::{name} ({kind:?})"));
            }
        }
    }

    // AP#15 no-empty-observable floor: a scanner that stopped matching (a
    // syntax it cannot see, a moved file) would otherwise produce a vacuous
    // green. The crate declares hundreds of covered items; 200 is a floor the
    // real number is nowhere near, chosen so ordinary growth never touches it
    // and a parser that has fallen off the source always does.
    assert!(
        scanned >= 200,
        "the declaration scan found only {scanned} covered items across \
         {FILES:?} — the parser has drifted off the source. Fix the scan; do \
         not lower this floor."
    );

    assert!(
        bare.is_empty(),
        "these declarations have NO doc block of their own — the nearest \
         line above each (skipping blanks, attributes and `//` implementation \
         comments) is not a `///` line: {bare:?}\n\
         \n\
         If you just INSERTED an item here, check what happened to the block \
         that used to sit above the item below yours: rustdoc attaches a \
         `///` run to whatever declaration comes next, so wedging a \
         declaration between a block and its item silently re-points that \
         block onto YOUR item and leaves the original bare. That is the \
         failure this witness exists to catch, and it has occurred twice in \
         this crate (`graph.rs::detach_computation_from_scope`, \
         `runtime.rs::WIDGET_TRACKING_STACK`).\n\
         \n\
         Otherwise: write the doc block. Members of an `impl Trait for Type` \
         block are already exempt, so anything named here is a declaration \
         this crate documents."
    );
}

/// The coverage list must name every source file that exists — otherwise a
/// new module joins the crate carrying undocumented declarations and this
/// witness says nothing, which is the allow-list failure mode one layer up.
#[test]
fn every_src_file_is_covered_by_this_witness() {
    let dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut on_disk: Vec<String> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read_dir {dir}: {e}"))
        .map(|e| {
            e.expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|n| n.ends_with(".rs"))
        .map(|n| format!("src/{n}"))
        .collect();
    on_disk.sort();

    let missing: Vec<&String> = on_disk
        .iter()
        .filter(|f| !FILES.contains(&f.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "`src/` holds source file(s) this witness's FILES list does not name: \
         {missing:?}. Add them — a doc block can be stolen in any file, and a \
         coverage list that has to be remembered is a hole with a countdown \
         on it. (On disk: {on_disk:?})"
    );

    let stale: Vec<&&str> = FILES
        .iter()
        .filter(|f| !on_disk.contains(&(**f).to_string()))
        .collect();
    assert!(
        stale.is_empty(),
        "these FILES entries name a source file that no longer exists: \
         {stale:?}. Delete them — a stale entry makes the scan panic on the \
         next run for a reason that has nothing to do with the rule."
    );
}
