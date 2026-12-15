//! **One trace-origin door** (card `w5-78`, a source arm).
//!
//! A trace record's origin is the window whose work emitted it, stamped at
//! emission through ONE door: `openapp_platform::enter_window_trace_scope`.
//! Both platform drivers enter it at their per-window entry points, and
//! `Runtime::trace_scope` delegates to it for the app's per-window work (the
//! runtime's frame and dispatch, `scope_run`, `WidgetApp`'s per-window
//! iteration). Before w5-78 the origin was entered at five scattered sites and
//! the work between them minted records with origin 0.
//!
//! Pinned here: in production code (comment lines stripped, in-file
//! `#[cfg(test)] mod tests` cut off) no crate calls `TraceOriginScope::enter`
//! except inside that one door. `openapp-trace` defines the scope and is not a
//! caller. The behavioural half is devtools behav
//! `behav_w578_inspector_never_records_itself`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::fs;
use std::path::{Path, PathBuf};

const DOOR_FILE: &str = "openapp-platform/src/app.rs";
const DOOR_FN: &str = "fn enter_window_trace_scope";
const ENTER: &str = "TraceOriginScope::enter(";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Production lines of a source file: everything before its in-file test
/// module, comment lines dropped (a name in prose cannot trip or green this).
fn production_lines(src: &str) -> Vec<(usize, String)> {
    // The one lexer's comment-blanked view (`xtask::walk`); comment lines drop out.
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let end = lines
        .windows(2)
        .position(|w| w[0].trim() == "#[cfg(test)]" && w[1].trim_start().starts_with("mod tests"))
        .unwrap_or(lines.len());
    lines[..end]
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| (i + 1, l.to_string()))
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=source-arm; mechanism=every TraceOriginScope::enter in production code sits inside openapp_platform::enter_window_trace_scope
#[test]
fn the_trace_origin_is_entered_through_one_door() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&crates, &mut files);
    let mut door_calls = 0;
    let mut outside = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&crates)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let in_src = rel.split('/').nth(1) == Some("src");
        if !in_src || rel.starts_with("openapp-trace/") {
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let lines = production_lines(&src);
        let door = (rel == DOOR_FILE).then(|| {
            let start = lines.iter().position(|(_, l)| l.contains(DOOR_FN));
            let start = start.expect(
                "the door `enter_window_trace_scope` is defined in openapp-platform/src/app.rs",
            );
            let end = lines[start..]
                .iter()
                .position(|(_, l)| *l == "}")
                .map_or(lines.len(), |e| start + e);
            lines[start].0..=lines[end.min(lines.len() - 1)].0
        });
        for (n, line) in &lines {
            if line.contains(ENTER) {
                if door.as_ref().is_some_and(|d| d.contains(n)) {
                    door_calls += 1;
                } else {
                    outside.push(format!("{rel}:{n}: {}", line.trim()));
                }
            }
        }
    }
    assert_eq!(
        door_calls, 1,
        "premise: the door itself enters the origin exactly once"
    );
    assert!(
        outside.is_empty(),
        "[w5-78] a window's trace origin is entered only through \
         `openapp_platform::enter_window_trace_scope` (or `Runtime::trace_scope`, which \
         delegates to it); these production sites enter it directly:\n  {}",
        outside.join("\n  ")
    );
}
