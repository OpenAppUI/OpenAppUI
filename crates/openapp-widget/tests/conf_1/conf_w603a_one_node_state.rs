//! **w6-03a — a node's lifecycle state has ONE producer per transition.**
//!
//! Architecture arms (AP#15, source presence) over the production sources of
//! openapp-widget, openapp-widgets and openapp-devtools. Before the card a
//! subtree's "on screen / in the tree / going away" was nine sets with nine
//! producers (w6-03's Evidence) plus a tenth since wave 4 (the inactive
//! detached presenter); every consumer picked two and ORed them. Each arm below
//! names the exact lines that still build, write or read one of those sets.
//!
//! Stage split (the parent card w6-03 is an INDEX): the arms prefixed `a_`,
//! `d_`, `e_` and `b_excluded_*` are w6-03a's; the four other `b_` doors and
//! `c_` close in **w6-03b** (paint, prepare walk, AX, focus, find, layout,
//! severance) and say so in their message.
//!
//! The scanner masks comments, strings and char literals, skips
//! `#[cfg(test)]` / __test-support items and `*_tests.rs` files, and knows the
//! enclosing `fn` and `enum` of every line — so a doc comment that NAMES a
//! retired door, or a unit test that drives it, is not a hit.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// One production source line: file, 1-based line, original text, the
/// enclosing `fn` (innermost) and `enum` names.
struct Line {
    file: String,
    no: usize,
    text: String,
    code: String,
    func: Option<String>,
    enum_name: Option<String>,
}

impl Line {
    fn at(&self) -> String {
        format!("{}:{}  {}", self.file, self.no, self.text.trim())
    }
}

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("readable src dir")
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let stem = path.file_stem().unwrap().to_string_lossy().to_string();
            if stem == "tests" || stem.ends_with("_tests") {
                continue;
            }
            out.push(path);
        }
    }
}

// Heat 3 / U5-4: `mask` (a hand-rolled char walker blanking comments and
// literals) is retired — the one lexer's `code()` view (`xtask::walk`) is the
// same projection, so a pattern only ever matches executable syntax.

/// Whether the attribute text gates its item to tests / test support.
fn test_only_attr(attr: &str) -> bool {
    let a: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
    a.starts_with("#[cfg(")
        && !a.starts_with("#[cfg(not(")
        && (a.contains("cfg(test)")
            || a.contains("any(test")
            || a.contains("__test-support")
            || a.contains("test_support"))
}

fn lines_of(path: &Path) -> Vec<Line> {
    let src = std::fs::read_to_string(path).expect("readable source");
    let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
    let masked = lexed.code();
    let crates = crates_dir();
    let file = path
        .strip_prefix(&crates)
        .unwrap_or(path)
        .display()
        .to_string();
    // Attributes keep their string contents (`feature = "__test-support"`), so
    // read them from the ORIGINAL text at the masked attribute's position. The
    // lexer's views are BYTE-aligned with the original, so both sides index
    // bytes (the code they scan is ASCII; blanked prose may not be).
    let orig: Vec<char> = src.bytes().map(char::from).collect();
    let m: Vec<char> = masked.bytes().map(char::from).collect();
    // stack of open braces: (fn name, enum name, test-only)
    let mut stack: Vec<(Option<String>, Option<String>, bool)> = Vec::new();
    let mut pending_fn: Option<String> = None;
    let mut pending_enum: Option<String> = None;
    let mut pending_test = false;
    let mut line_state: Vec<(Option<String>, Option<String>, bool)> = Vec::new();
    let mut cur = (None, None, false);
    // A line's context is the DEEPEST one reached on it (`fn f() { x(); }`
    // on one line belongs to `f`), not the one left at its end.
    let mut best: (usize, (Option<String>, Option<String>, bool)) = (0, (None, None, false));
    let mut paren = 0i32;
    let mut i = 0;
    let ident_at = |k: usize| -> String {
        let mut s = String::new();
        let mut j = k;
        while j < m.len() && m[j].is_whitespace() {
            j += 1;
        }
        while j < m.len() && (m[j].is_alphanumeric() || m[j] == '_') {
            s.push(m[j]);
            j += 1;
        }
        s
    };
    let word_at = |k: usize, w: &str| -> bool {
        let wc: Vec<char> = w.chars().collect();
        k + wc.len() <= m.len()
            && m[k..k + wc.len()] == wc[..]
            && (k == 0 || !(m[k - 1].is_alphanumeric() || m[k - 1] == '_'))
            && m.get(k + wc.len())
                .is_none_or(|c| !(c.is_alphanumeric() || *c == '_'))
    };
    while i < m.len() {
        let c = m[i];
        if c == '\n' {
            line_state.push(std::mem::replace(&mut best, (stack.len(), cur.clone())).1);
            i += 1;
            continue;
        }
        if c == '#' && m.get(i + 1) == Some(&'[') {
            let mut depth = 0;
            let start = i;
            while i < m.len() {
                if m[i] == '[' {
                    depth += 1;
                }
                if m[i] == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                if m[i] == '\n' {
                    line_state.push(std::mem::replace(&mut best, (stack.len(), cur.clone())).1);
                }
                i += 1;
            }
            let attr: String = orig[start..=i.min(orig.len() - 1)].iter().collect();
            if test_only_attr(&attr) {
                pending_test = true;
            }
            i += 1;
            continue;
        }
        if word_at(i, "fn") {
            // `fn name` opens an item; `fn(..)` is a function-pointer TYPE.
            let name = ident_at(i + 2);
            if !name.is_empty() {
                pending_fn = Some(name);
            }
            i += 2;
            continue;
        }
        if word_at(i, "enum") {
            pending_enum = Some(ident_at(i + 4));
            i += 4;
            continue;
        }
        if c == '(' || c == '[' {
            paren += 1;
        }
        if c == ')' || c == ']' {
            paren -= 1;
        }
        if c == ',' && paren == 0 {
            // A gated struct field / enum variant / match arm ends here, not at
            // the next block.
            pending_test = false;
        }
        if c == '{' {
            let parent_test = stack.last().is_some_and(|s| s.2);
            let parent_fn = stack.iter().rev().find_map(|s| s.0.clone());
            let parent_enum = stack.last().and_then(|s| s.1.clone());
            let entry = (
                pending_fn.take().or(parent_fn),
                pending_enum.take().or(parent_enum),
                parent_test || std::mem::take(&mut pending_test),
            );
            stack.push(entry.clone());
            cur = entry;
            if stack.len() > best.0 {
                best = (stack.len(), cur.clone());
            }
        } else if c == '}' {
            pending_test = false;
            stack.pop();
            cur = stack.last().cloned().unwrap_or((None, None, false));
        } else if c == ';' && stack.last().is_none_or(|s| s.1.is_none()) {
            // `fn f();` / `mod m;` / an attribute-gated statement end here.
            pending_fn = None;
            pending_test = false;
        }
        i += 1;
    }
    line_state.push(best.1);
    let masked_lines: Vec<&str> = masked.split('\n').collect();
    src.split('\n')
        .enumerate()
        .filter_map(|(n, text)| {
            let (func, enum_name, test) = line_state.get(n).cloned().unwrap_or((None, None, false));
            (!test).then(|| Line {
                file: file.clone(),
                no: n + 1,
                text: text.to_string(),
                code: masked_lines.get(n).unwrap_or(&"").to_string(),
                func,
                enum_name,
            })
        })
        .collect()
}

fn production_lines(crates: &[&str]) -> Vec<Line> {
    let mut files = Vec::new();
    for name in crates {
        rust_files(&crates_dir().join(name).join("src"), &mut files);
    }
    files.iter().flat_map(|p| lines_of(p)).collect()
}

const ALL: &[&str] = &["openapp-widget", "openapp-widgets", "openapp-devtools"];

fn hits(lines: &[Line], pred: impl Fn(&Line) -> bool) -> Vec<String> {
    lines.iter().filter(|l| pred(l)).map(Line::at).collect()
}

fn calls(code: &str, method: &str) -> bool {
    code.match_indices(method).any(|(k, _)| {
        let before = code[..k].chars().next_back();
        let after = &code[k + method.len()..];
        before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
            && after.trim_start().starts_with('(')
    })
}

fn report(rule: &str, closer: &str, found: &[String]) {
    assert!(
        found.is_empty(),
        "{rule} — {} line(s) (closer {closer}):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

// ── w6-03a ────────────────────────────────────────────────────────────────

/// (a) The drop-pending set is a STATE (`Dropping`), not a set rebuilt from
/// the queue at every consumer.
#[test]
fn a_drop_queue_snapshot_is_never_hand_built() {
    let lines = production_lines(ALL);
    let found = hits(&lines, |l| {
        let c: String = l.code.split_whitespace().collect();
        c.contains("drop_queue.borrow().iter().copied().collect()")
    });
    report(
        "a drop_queue snapshot is hand-built — read `arena.in_dropping_subtree(id)`",
        "w6-03a",
        &found,
    );
}

/// (b, w6-03a) `excluded` was a second copy of "inside a pending drop",
/// derived by scanning every arena slot each prepare pass.
#[test]
fn b_excluded_set_doors_are_retired() {
    let lines = production_lines(ALL);
    report(
        "the `excluded` set is still written or read — read `visibility(id) == Dropping`",
        "w6-03a",
        &hits(&lines, |l| {
            calls(&l.code, "is_excluded") || calls(&l.code, "set_excluded")
        }),
    )
}

/// (d) `NodeState` is the one lifecycle type: no other enum spells `Hidden`.
#[test]
fn d_node_state_is_the_only_hidden_variant() {
    let lines = production_lines(&["openapp-widget"]);
    let mut enums: Vec<String> = lines
        .iter()
        .filter(|l| {
            l.enum_name.is_some() && l.func.is_none() && {
                let t = l.code.trim_start();
                t.starts_with("Hidden")
                    && t[6..]
                        .chars()
                        .next()
                        .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
            }
        })
        .map(|l| format!("{} ({})", l.enum_name.clone().unwrap(), l.at()))
        .collect();
    enums.dedup();
    assert!(enums.len() == 1 && enums[0].starts_with("NodeState "),
        "exactly one enum in openapp-widget has a `Hidden` variant, and it is `NodeState` — found {}:\n  {}",
        enums.len(), if enums.is_empty() { "none (no `NodeState` yet)".to_string() } else { enums.join("\n  ") });
}

/// (e) One writer per transition: the hidden bit is written only by
/// `WidgetArena::transition`, and the drop queue is pushed only by
/// `WidgetArena::enqueue_drop` (`Runtime::remove_widget` and
/// `PaintCtx::queue_drop` keep their signatures and route through it).
#[test]
fn e_hidden_and_drop_have_one_writer() {
    let lines = production_lines(ALL);
    let mut found = hits(&lines, |l| {
        let c: String = l.code.split_whitespace().collect();
        c.contains("hidden_children.borrow_mut()") && l.func.as_deref() != Some("transition")
    });
    found.extend(hits(&lines, |l| {
        let c: String = l.code.split_whitespace().collect();
        let pushes = c.contains(".push(") || c.contains(".extend(");
        let on_queue = c.contains("drop_queue")
            || c.contains("dropping_roots")
            || l.func.as_deref() == Some("queue_drop");
        pushes && on_queue && l.func.as_deref() != Some("enqueue_drop")
    }));
    report(
        "a lifecycle set is written outside its one producer",
        "w6-03a",
        &found,
    );
}

// ── w6-03b (named here; each closes when its consumers read `visibility`) ──

/// (b) `WidgetArena::is_hidden` — the hidden SET's door (one argument; a
/// widget's own zero-argument `is_hidden()`, e.g. Badge's, is not it).
#[test]
fn b_is_hidden_door_is_retired() {
    let lines = production_lines(ALL);
    report(
        "`is_hidden(id)` reads the hidden set — read `visibility(id)`",
        "w6-03b",
        &hits(&lines, |l| {
            l.code.match_indices("is_hidden(").any(|(k, _)| {
                let before = l.code[..k].chars().next_back();
                let arg = l.code[k + "is_hidden(".len()..].trim_start();
                before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                    && !arg.starts_with(')')
                    && l.func.as_deref() != Some("is_hidden")
            }) || l.code.contains("hidden_snapshot(")
        }),
    )
}

/// (b) The overlay sets' doors: `overlay_managed` / `is_overlay_root`.
#[test]
fn b_overlay_managed_doors_are_retired() {
    let lines = production_lines(ALL);
    report(
        "an overlay set door is still called — read `state(id)` (an `Overlay` root)",
        "w6-03b",
        &hits(&lines, |l| {
            [
                "is_overlay_managed",
                "mark_overlay_managed",
                "is_overlay_root",
            ]
            .iter()
            .any(|m| calls(&l.code, m))
        }),
    )
}

/// (b) `find_visible_snapshot` — zero area is a geometry fact the find walk
/// reads from the committed rect; a snapshot of it was a cache of a cache.
#[test]
fn b_find_visible_snapshot_is_retired() {
    let lines = production_lines(ALL);
    report(
        "the find-visible snapshot is still kept",
        "w6-03b",
        &hits(&lines, |l| l.code.contains("find_visible_snapshot")),
    )
}

/// (b) The tenth notion (wave 4, w4-07): "inside an inactive detached
/// presenter" walked per call. w6-03a produces it as
/// `NodeState::Overlay { active: false }`; its AX readers move in w6-03b.
#[test]
fn b_inactive_detached_subtree_reader_is_retired() {
    let lines = production_lines(ALL);
    report(
        "`inactive_detached_subtree` is still walked — read `visibility(id)`",
        "w6-03b",
        &hits(&lines, |l| calls(&l.code, "inactive_detached_subtree")),
    )
}

/// (c) `Display::None` is the layout ENCODING of `Hidden`, written once.
#[test]
fn c_display_none_is_written_once() {
    let mut files = Vec::new();
    let shadow = crates_dir().join("openapp-widget").join("src");
    files.push(shadow.join("shadow.rs"));
    let sub = shadow.join("shadow");
    if sub.is_dir() {
        rust_files(&sub, &mut files);
    }
    let lines: Vec<Line> = files.iter().flat_map(|p| lines_of(p)).collect();
    let writes = hits(&lines, |l| {
        let c = &l.code;
        c.contains("Display::None") && !c.contains("==") && !c.contains("!=")
    });
    assert!(writes.len() == 1,
        "`Display::None` is WRITTEN in {} places in the shadow tree (want exactly one — the reconcile's read of `NodeState::Hidden`; closer w6-03b):\n  {}",
        writes.len(), writes.join("\n  "));
}

// ── the scanner's own controls ──────────────────────────────────────────

#[test]
fn scanner_ignores_comments_strings_and_test_items() {
    let src = "// is_excluded(x)\nfn real() { let s = \"set_excluded(y)\"; is_excluded(z); }\n\
               #[cfg(test)]\nmod t { fn f() { is_excluded(q); } }\n\
               #[cfg(any(test, feature = \"__test-support\"))]\nfn g() { set_excluded(w); }\n\
               /* is_excluded(c) */ fn h() { let c = 'x'; let l: &'static str = \"\"; }\n\
               enum NodeState { Live, Hidden { by: u32 } }\n";
    let dir = std::env::temp_dir().join(format!("w603a_scan_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("probe.rs");
    std::fs::write(&path, src).unwrap();
    let lines = lines_of(&path);
    let found: Vec<usize> = lines
        .iter()
        .filter(|l| calls(&l.code, "is_excluded") || calls(&l.code, "set_excluded"))
        .map(|l| l.no)
        .collect();
    assert_eq!(found, vec![2], "only the executable call on line 2 counts");
    assert_eq!(
        lines
            .iter()
            .find(|l| l.no == 2)
            .and_then(|l| l.func.clone())
            .as_deref(),
        Some("real")
    );
    let hidden: Vec<_> = lines
        .iter()
        .filter(|l| l.enum_name.as_deref() == Some("NodeState") && l.code.contains("Hidden"))
        .map(|l| l.no)
        .collect();
    assert_eq!(hidden, vec![8]);
    std::fs::remove_dir_all(&dir).ok();
}
