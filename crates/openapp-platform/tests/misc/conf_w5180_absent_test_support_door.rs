//! **Card `w5-180` — a __test-support door that is not built is ABSENT.**
//!
//! The headless harness reaches an app through `App` trait methods — its
//! DOORS (`set_headless_accessibility_prefs`, `focused_caret_visible`, …). A
//! door used to be able to lie twice: `WidgetApp`'s override kept a
//! `#[cfg(not(any(test, feature = "__test-support")))] { let _ = …; }` arm, and
//! behind it the trait DEFAULT was the same `let _ = …; 0 / None`. A test
//! target that did not build `openapp-widget/__test-support` called
//! `env().set_accessibility_prefs(..)`, got no error, and asserted against an
//! unadapted theme (found live by w3-29's first R3).
//!
//! These doors are reachable only from the headless harness, which exists
//! only under `openapp-platform/__test-support` — test code. A door's
//! panicking default is therefore "fail loudly in a test", never a
//! production panic (the w7-17 boundary).
//!
//! R1 (source, shape-based — a NEW door of the shape is caught, not a list):
//! - (a) no `#[cfg(not(any(test, feature = "__test-support")))]` arm whose body
//!   is only discards (`let _ = …;`) plus a sentinel, inside any
//!   `impl … App for …` block of `crates/*/src`;
//! - (b) every `App` trait method that is reached ONLY from the headless
//!   harness (`headless.rs` / `headless_session.rs`; a same-named forwarding
//!   override is not a caller) is a door, and its default is not
//!   discard-plus-sentinel: a USER door panics naming the fix, a MACHINERY
//!   door (the harness's own construct / paint / drain path calls it on every
//!   app, raw apps included) answers the TYPED `HeadlessAnswer::NoFacility`,
//!   which the machinery skips and every public accessor turns into a panic.
//!   No exemption list and no marker comment: a typed answer is not a
//!   sentinel.
//!
//! R2 (behaviour): a harness over a raw `App` that calls a user door panics
//! naming the door and the fix.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

const DISCARD_CFG: &str = "#[cfg(not(any(test, feature = \"__test-support\")))]";
/// A bare answer that says nothing about whether the App has the facility.
/// `None` is NOT one of them for a trait default: on an `Option` observer door
/// it is the D7 typed answer "this App does not implement it", which every
/// public accessor turns into a panic (`expect_probe`). Inside a discard ARM it
/// still counts — the arm itself is the defect (the override must be absent).
const SENTINELS: &[&str] = &[
    "",
    "0",
    "false",
    "true",
    "()",
    "Vec::new()",
    "Default::default()",
];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name != "target" && name != "tests" && !name.starts_with('.') {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `src` with every `//` comment line blanked (line numbers kept).
fn code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The byte range of the balanced region opened by the first `open` at or after `from`.
fn balanced(src: &str, from: usize, open: char, close: char) -> Option<(usize, usize)> {
    let start = from + src[from..].find(open)?;
    let mut depth = 0usize;
    for (i, c) in src[start..].char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some((start, start + i + 1));
            }
        }
    }
    None
}

fn line_of(src: &str, at: usize) -> usize {
    src[..at].lines().count().max(1)
}

/// A block body (`{ … }`, braces included) that only discards its inputs and
/// answers a sentinel: every statement is `let _ = …;`, and what remains is a
/// sentinel or nothing.
fn is_discard_and_sentinel(block: &str, none_is_sentinel: bool) -> bool {
    let inner = block.trim().trim_start_matches('{').trim_end_matches('}');
    let mut rest = inner.to_string();
    let mut discards = 0;
    while let Some(at) = rest.find("let _ =") {
        let Some(end) = rest[at..].find(';') else {
            return false;
        };
        rest.replace_range(at..at + end + 1, "");
        discards += 1;
    }
    let rest = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    discards > 0 && (SENTINELS.contains(&rest.as_str()) || (none_is_sentinel && rest == "None"))
}

/// Every `impl … App for …` body in `src` (byte ranges).
fn app_impls(src: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (at, _) in src.match_indices("impl") {
        let head_end = src[at..].find('{').map(|i| at + i).unwrap_or(src.len());
        let head = &src[at..head_end];
        if head.contains('\n') && head.lines().count() > 3 {
            continue;
        }
        let words: Vec<&str> = head.split_whitespace().collect();
        let is_app = words
            .windows(2)
            .any(|w| (w[0] == "App" || w[0].ends_with("::App")) && w[1] == "for");
        if is_app {
            if let Some(range) = balanced(src, head_end, '{', '}') {
                out.push(range);
            }
        }
    }
    out
}

/// (a) the discard arms inside `impl … App for` blocks of `src`.
fn discard_arms(src: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for (start, end) in app_impls(src) {
        let body = &src[start..end];
        for (at, _) in body.match_indices(DISCARD_CFG) {
            let after = at + DISCARD_CFG.len();
            let tail = body[after..].trim_start();
            let block = if tail.starts_with('{') {
                balanced(body, after, '{', '}').map(|(s, e)| &body[s..e])
            } else if tail.starts_with("let _ =") {
                let s = after + body[after..].find("let _ =").unwrap();
                body[s..].find(';').map(|e| &body[s..=s + e])
            } else {
                None
            };
            let is_discard = block.is_some_and(|b| {
                if b.starts_with('{') {
                    is_discard_and_sentinel(b, true)
                } else {
                    true
                }
            });
            if is_discard {
                out.push(line_of(src, start + at));
            }
        }
    }
    out
}

/// The `App` trait's default methods: (name, body, line).
fn trait_defaults(raw: &str) -> Vec<(String, String, usize)> {
    let src = code(raw);
    let at = src
        .find("pub trait App")
        .expect("`pub trait App` is in openapp-platform/src/app.rs");
    let (start, end) = balanced(&src, at, '{', '}').expect("the App trait has a body");
    let mut out = Vec::new();
    let mut cursor = start + 1;
    while let Some(i) = src[cursor..end].find("fn ") {
        let fn_at = cursor + i;
        let name: String = src[fn_at + 3..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let Some((_, params_end)) = balanced(&src, fn_at, '(', ')') else {
            break;
        };
        let next_brace = src[params_end..end].find('{').map(|i| params_end + i);
        let next_semi = src[params_end..end].find(';').map(|i| params_end + i);
        match (next_brace, next_semi) {
            (Some(b), s) if s.is_none_or(|s| b < s) => {
                let (bs, be) = balanced(&src, b, '{', '}').expect("a default body closes");
                out.push((name, src[bs..be].to_string(), line_of(&src, fn_at)));
                cursor = be;
            }
            (_, Some(s)) => {
                cursor = s + 1;
            }
            _ => break,
        }
    }
    out
}

/// Where `.name(` is called in `crates/*/src`: `true` when EVERY call sits in
/// the headless harness, in a same-named forwarding override, or inside another
/// DOOR (`doors`: a door calling a door is still the harness reaching in —
/// `reset_headless_env` restores the prefs through their door), and there is
/// at least one.
fn reached_only_from_the_harness(
    name: &str,
    files: &[(String, String)],
    doors: &std::collections::BTreeSet<String>,
) -> bool {
    let needle = format!(".{name}(");
    let mut harness = 0;
    for (rel, src) in files {
        for (at, _) in src.match_indices(&needle) {
            if rel.ends_with("/headless.rs") || rel.ends_with("/headless_session.rs") {
                harness += 1;
                continue;
            }
            // The enclosing fn: a same-named fn is a forwarding override.
            let before = &src[..at];
            let enclosing = before.rfind("fn ").map(|i| {
                before[i + 3..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect::<String>()
            });
            if enclosing.as_deref() == Some(name) {
                continue;
            }
            if enclosing.as_ref().is_some_and(|e| doors.contains(e)) {
                harness += 1;
                continue;
            }
            return false;
        }
    }
    harness > 0
}

// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=source-arm; mechanism=card w5-180 R1 — no cfg(not(__test-support)) discard-and-sentinel arm inside an `impl … App for` block of crates/*/src (a), and every App trait method reached only from the headless harness (a door) has a default that is not discard-and-sentinel unless it carries a HEADLESS-MACHINERY: line (b); shape-based, so a new door of the shape is caught
#[test]
fn no_test_support_door_answers_quietly() {
    let root = workspace();
    let mut paths = Vec::new();
    for e in std::fs::read_dir(root.join("crates"))
        .expect("crates/")
        .flatten()
    {
        rust_files(&e.path().join("src"), &mut paths);
    }
    paths.sort();
    let files: Vec<(String, String, String)> = paths
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            let raw = std::fs::read_to_string(p).unwrap_or_default();
            (rel, code(&raw), raw)
        })
        .collect();
    let mut problems = Vec::new();

    // (a)
    let mut impls_seen = 0;
    for (rel, src, _) in &files {
        impls_seen += app_impls(src).len();
        for line in discard_arms(src) {
            problems.push(format!(
                "{rel}:{line}: a `cfg(not(any(test, feature = \"__test-support\")))` arm that only discards and answers a sentinel, inside an `impl App for` — a door that is not built must be ABSENT (gate the whole override)"
            ));
        }
    }
    assert!(
        impls_seen >= 2,
        "non-vacuity: found {impls_seen} `impl … App for` blocks in crates/*/src"
    );

    // (b)
    let (_, _, app_raw) = files
        .iter()
        .find(|(rel, _, _)| rel == "crates/openapp-platform/src/app.rs")
        .expect("openapp-platform/src/app.rs");
    let code_files: Vec<(String, String)> = files
        .iter()
        .map(|(r, c, _)| (r.clone(), c.clone()))
        .collect();
    let defaults = trait_defaults(app_raw);
    // The door set, to a fixpoint (a call from inside a door is the harness
    // reaching in).
    let mut door_names = std::collections::BTreeSet::new();
    loop {
        let next: std::collections::BTreeSet<String> = defaults
            .iter()
            .filter(|(name, _, _)| reached_only_from_the_harness(name, &code_files, &door_names))
            .map(|(name, _, _)| name.clone())
            .collect();
        if next == door_names {
            break;
        }
        door_names = next;
    }
    let mut doors = 0;
    for (name, body, line) in defaults {
        if !door_names.contains(&name) {
            continue;
        }
        doors += 1;
        if is_discard_and_sentinel(&body, false) {
            problems.push(format!(
                "crates/openapp-platform/src/app.rs:{line}: the headless door `{name}`'s default discards its input and answers a sentinel — a test that calls it on an App that does not implement it must fail loudly: a user door's default panics naming the door and the fix, a machinery door's answers the typed `HeadlessAnswer::NoFacility`"
            ));
        }
    }
    assert!(
        doors >= 8,
        "non-vacuity: only {doors} App trait methods read as headless doors"
    );

    assert!(
        problems.is_empty(),
        "[w5-180 R1] {} headless door(s) that can answer quietly:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=mechanism-witness; mechanism=card w5-180 R1's shape readers — a discard-and-sentinel block is recognised (and a real body is not), a cfg(not(__test-support)) discard arm inside an `impl App for` is found with its line, the same arm outside an App impl is not, and the trait reader splits default bodies from required methods
#[test]
fn the_shape_readers_have_negative_controls() {
    assert!(
        is_discard_and_sentinel("{ let _ = window; None }", true),
        "in a discard arm, None is a sentinel"
    );
    assert!(
        !is_discard_and_sentinel("{ let _ = window; None }", false),
        "as an Option door's default, None is the D7 no-facility answer"
    );
    assert!(is_discard_and_sentinel(
        "{\n    let _ = (window, enabled);\n}",
        false
    ));
    assert!(!is_discard_and_sentinel(
        "{ let _ = window; self.count }",
        true
    ));
    assert!(!is_discard_and_sentinel("{ panic!(\"door\") }", true));
    let src = "impl App for X {\n    fn a(&self) -> usize {\n        #[cfg(not(any(test, feature = \"__test-support\")))]\n        {\n            let _ = self;\n            0\n        }\n    }\n}\nimpl Other for X {\n    fn b(&self) {\n        #[cfg(not(any(test, feature = \"__test-support\")))]\n        let _ = self;\n    }\n}\n";
    assert_eq!(
        discard_arms(src),
        vec![3],
        "only the arm inside the App impl, at its line"
    );
    assert!(
        !is_discard_and_sentinel("{ let _ = window; HeadlessAnswer::NoFacility }", false),
        "a typed no-facility answer is not a sentinel"
    );
    let tr = "pub trait App {\n    fn req(&self);\n    fn quiet(&self) { let _ = self; }\n    fn loud(&self) -> usize { panic!(\"x\") }\n}\n";
    let defaults = trait_defaults(tr);
    let names: Vec<&str> = defaults.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(
        names,
        ["quiet", "loud"],
        "required methods carry no default"
    );
    assert!(
        is_discard_and_sentinel(&defaults[0].1, false)
            && !is_discard_and_sentinel(&defaults[1].1, false)
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=card w5-180 R2 — a headless harness over a raw App (no WidgetApp, so no implementation of the door) that flips the accessibility preferences PANICS naming the door and the fix, instead of ticking on as if the flip had happened
#[test]
fn a_door_the_app_does_not_implement_fails_loudly() {
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowId};

    struct Raw;
    impl App for Raw {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn about_to_wait(&mut self) -> NextWake {
            NextWake::Idle
        }
    }

    let mut h = HeadlessHarness::new(
        Raw,
        Size {
            width: 200.0,
            height: 100.0,
        },
    );
    let mut prefs = openapp_style::AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        h.env().set_accessibility_prefs(prefs);
    }));
    let message = match &outcome {
        Ok(()) => String::new(),
        Err(payload) => payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
    };
    assert!(
        outcome.is_err() && message.contains("set_headless_accessibility_prefs") && message.contains("__test-support"),
        "[w5-180 R2] flipping the accessibility preferences on an App that does not implement the door must PANIC naming the door and the fix; got {}",
        if outcome.is_ok() { "a silent return".to_owned() } else { format!("the panic {message:?}") }
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=card w5-180 R2 machinery leg — a MACHINERY door's typed NoFacility is skipped by the harness's own construct path (a raw App builds a harness fine) but a public accessor that NEEDS the door (`with_ax_demand`) panics naming the door and the fix, so no test reads the quiet answer as a fact
#[test]
fn a_machinery_door_is_quiet_for_the_harness_and_loud_for_a_test() {
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{App, EventResult, HeadlessAxDemand, NextWake, UiEvent, WindowId};

    struct Raw;
    impl App for Raw {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn about_to_wait(&mut self) -> NextWake {
            NextWake::Idle
        }
    }

    // The construct path installs the Inactive demand, the frame probe and
    // the scale on EVERY app: a raw App answers NoFacility and the harness
    // builds (a quiet skip, not a failure).
    let h = HeadlessHarness::new(
        Raw,
        Size {
            width: 200.0,
            height: 100.0,
        },
    );
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _ = h.with_ax_demand(HeadlessAxDemand::Incremental);
    }));
    let message = match &outcome {
        Ok(()) => String::new(),
        Err(payload) => payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
    };
    assert!(
        outcome.is_err() && message.contains("set_headless_ax_demand") && message.contains("__test-support"),
        "[w5-180 R2] asking a raw App for an AX demand (a test that NEEDS the machinery door) must PANIC naming the door and the fix; got {}",
        if outcome.is_ok() { "a silent return".to_owned() } else { format!("the panic {message:?}") }
    );
}
