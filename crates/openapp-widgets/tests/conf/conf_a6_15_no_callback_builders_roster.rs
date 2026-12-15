//! ===========================================================================
//! **Card W0 / A6-15 (owner ruling #1)** — NO `pub fn on_*(` callback builder
//! survives in `crates/openapp-widgets/src`.
//! ===========================================================================
//!
//! OWNER RULING #1 (audit 2026-09, D10) draws one line through the reactive
//! surface: **state is `Signal<T>`; a transient occurrence is
//! `openapp_signals::Event<T>`; NO widget builder takes a callback.** The
//! `on_*(closure)` builder zoo (59 `pub fn on_*` hits on the base — 56
//! definitions + 3 comment mentions) is deleted in four compile-atomic
//! batches:
//!
//!   * W1 — STATE callbacks (`on_change` ×20, `on_toggle` ×3, …) are simply
//!     deleted: the widget WRITES its bound `Signal` and the consumer watches
//!     that Signal with an `effect`.
//!   * W2 — ONE-SHOT callbacks (`on_click`, `on_submit`, `on_blur`, `on_drop`,
//!     `on_remove`, `on_key`, `on_drag`, …) become `Event<T>` accessors the
//!     consumer `subscribe`s to.
//!   * W3 — dialog / lifecycle one-shots (`on_dismiss`, `on_cancel`,
//!     `on_finish`, `on_apply`, `on_close`, `on_detach`): deleted where the
//!     information is already a state (`visible` → `false`), an `Event<T>`
//!     only where the payload carries what the state does not.
//!   * W4 — examples + docs sweep; THIS witness goes GREEN.
//!
//! ## Idiom — source-presence, comment-blind, string-literal-blind (AP#15)
//!
//! The walk reads every committed `src/**/*.rs` of this crate, strips `//`
//! line comments, `/* … */` block comments (nesting-aware, multi-line) and
//! string literals (`"…"` with escapes, `r"…"` / `r#"…"#` raw strings), and
//! then asserts that no remaining line STARTS (after `trim_start`) with
//! `pub fn on_`. A doc-comment mention, a tombstone comment, or a rustdoc
//! example inside a `///` block therefore never counts; only a live public
//! definition does. Every survivor is listed `file:line: <signature>` in the
//! failure message.
//!
//! ## RED at W0, GREEN at W4
//!
//! At the W0 commit this test is RED by design (the base ships 56 live
//! builders); batches W1–W3 shrink the survivor list and W4 empties it. Every
//! OTHER test stays green at each batch commit.
//!
//! ## AP#18 revert-replay
//!
//! Re-adding any `pub fn on_*(` builder anywhere under `src/` re-REDs this
//! test — the walk reads the live source tree, not a roster.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// Recursively collect every `*.rs` under `dir`, sorted for a stable report.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Blank out comments and string literals, preserving line structure (every
/// `\n` survives so reported line numbers match the file). Handles nested
/// `/* /* */ */` block comments, `//` line comments, `"…"` strings with
/// backslash escapes, `r"…"` / `r#…#"…"#…#` raw strings, and `b"…"` /
/// `br"…"` byte-string prefixes. Char literals (`'x'`) are left alone —
/// they cannot contain `pub fn on_`.
pub(crate) fn strip_comments_and_strings(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .code()
        .to_owned()
}

/// Every live `pub fn on_*` definition under `src/`, as `file:line: <sig>`.
fn live_callback_builders() -> Vec<String> {
    let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&src_root, &mut files);
    assert!(
        files.len() > 50,
        "source walk found only {} files under {} — the walk is broken",
        files.len(),
        src_root.display()
    );

    let mut survivors = Vec::new();
    for path in files {
        let raw = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let code = strip_comments_and_strings(&raw);
        for (idx, line) in code.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("pub fn on_") {
                let rel = path.strip_prefix(&src_root).unwrap_or(&path).display();
                survivors.push(format!("{rel}:{}: {}", idx + 1, t.trim_end()));
            }
        }
    }
    survivors
}

/// OWNER RULING #1 / A6-15: no widget builder takes a callback. State is a
/// `Signal<T>`, a one-shot is an `Event<T>`; `pub fn on_*(` must not exist.
#[test]
fn no_pub_fn_on_callback_builder_survives_in_openapp_widgets_src() {
    let survivors = live_callback_builders();
    assert!(
        survivors.is_empty(),
        "OWNER RULING #1 (A6-15): NO widget builder takes a callback — state is a \
         `Signal<T>`, a one-shot is an `openapp_signals::Event<T>`. {} live \
         `pub fn on_*(` builder(s) survive under crates/openapp-widgets/src:\n  {}",
        survivors.len(),
        survivors.join("\n  ")
    );
}

/// The stripper is the load-bearing half of the witness: pin that a builder
/// mentioned ONLY in a comment / doc-comment / string literal does not count,
/// and that a live one does (so the GREEN run cannot be a blind stripper).
#[test]
fn stripper_is_comment_and_string_blind_but_sees_live_definitions() {
    let sample = r##"
//! pub fn on_click(self, h: impl Fn()) -> Self;   // doc mention
/// pub fn on_change(self) -> Self
/* pub fn on_drop() /* nested */ still comment */
const S: &str = "pub fn on_submit(";
const R: &str = r#"pub fn on_blur("#;
impl W {
    pub fn on_key(self) -> Self { self }
}
"##;
    let code = strip_comments_and_strings(sample);
    let live: Vec<&str> = code
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("pub fn on_"))
        .collect();
    assert_eq!(live, vec!["pub fn on_key(self) -> Self { self }"]);
    assert_eq!(
        code.lines().count(),
        sample.lines().count(),
        "line structure must survive stripping (reported line numbers)"
    );
}

// U4-3 A widens the inbound roster across the app and platform crates.
// Quit policy and final teardown are a separately ruled stage B.
#[test]
fn no_inbound_launch_callback_builders_or_latest_value_slots_survive() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for name in [
        "openapp",
        "openapp-widget",
        "openapp-platform",
        "openapp-platform-services",
    ] {
        collect_rs(&root.join(name).join("src"), &mut files);
    }
    let mut survivors = Vec::new();
    for path in files {
        let source = fs::read_to_string(&path).expect("inbound source");
        let code = strip_comments_and_strings(&source);
        for (index, line) in code.lines().enumerate() {
            let line = line.trim_start();
            if inbound_legacy_door(line) {
                survivors.push(format!("{}:{}: {}", path.display(), index + 1, line));
            }
        }
    }
    assert!(
        survivors.is_empty(),
        "U4-3 A: inbound occurrences use Event payloads, not callbacks or latest-value slots:\n{}",
        survivors.join("\n")
    );
}

fn inbound_legacy_door(line: &str) -> bool {
    [
        "pub fn on_deep_link",
        "pub fn on_open_documents",
        "pub fn build_deep_link_bridge",
        "pub fn register_deep_link_sink",
        "pub fn register_open_documents_sink",
        "fn deep_link_signal(",
        "fn secondary_launch_signal(",
    ]
    .iter()
    .any(|prefix| line.starts_with(prefix))
}

#[test]
fn inbound_roster_discriminates_live_doors_from_events_and_quit_policy() {
    let source = r#"
// pub fn on_deep_link(self, h: impl Fn(Url)) {}
const NOTE: &str = "fn deep_link_signal(&self) -> Signal<Option<Url>>";
fn deep_link_signal(&self) -> Signal<Option<Url>>;
pub fn on_open_documents(self, h: impl Fn(Vec<PathBuf>)) {}
pub fn on_before_quit(self, h: impl Fn() -> bool) {}
pub fn on_final_teardown(self, h: impl Fn()) {}
pub fn deep_links(&self) -> Event<Url> {}
"#;
    let code = strip_comments_and_strings(source);
    let live: Vec<_> = code
        .lines()
        .map(str::trim_start)
        .filter(|line| inbound_legacy_door(line))
        .collect();
    assert_eq!(
        live,
        vec![
            "fn deep_link_signal(&self) -> Signal<Option<Url>>;",
            "pub fn on_open_documents(self, h: impl Fn(Vec<PathBuf>)) {}",
        ]
    );
}

fn retired_theme_door(src: &str) -> bool {
    strip_comments_and_strings(src).contains("pub fn follow_system_theme")
}
#[test]
fn u4_b17_theme_door_detector_controls() {
    assert!(retired_theme_door(
        "pub fn follow_system_theme(self) -> Self { self }"
    ));
    assert!(!retired_theme_door(
        "// pub fn follow_system_theme\nlet text = \"pub fn follow_system_theme\";"
    ));
    assert!(!retired_theme_door(
        "pub fn appearance(self) -> Self { self }"
    ));
}
#[test]
fn u4_b17_no_follow_system_theme_alias() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for relative in [
        "crates/openapp-widget/src/app.rs",
        "crates/openapp/src/widget_app.rs",
    ] {
        assert!(
            !retired_theme_door(&fs::read_to_string(root.join(relative)).unwrap()),
            "retired follow_system_theme definition: {relative}"
        );
    }
}
