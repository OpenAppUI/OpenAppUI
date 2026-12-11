//! **Heat 1 / U6-5 — one public repeating-timer door.**
//!
//! The umbrella root carried two repeating timers with different contracts:
//! `openapp::interval` / `IntervalHandle` (frame-driven, paused while the window
//! is occluded or power-paused) and `openapp::spawn_interval` / `IntervalTask`
//! (an async loop that woke the app through the frameless drain whatever the
//! window's state), plus two 1 ms `MIN_PERIOD` constants of which only the
//! async one was nameable. The door: `openapp::interval` (with `timeout`) is
//! the only public scheduled-callback door, and `openapp::MIN_PERIOD` names the
//! widget-timer floor.
//!
//! The arms:
//! - **source (AP#15)** — no `spawn_interval` / `IntervalTask` item or
//!   re-export in `crates/*/src`, and exactly one lexed `pub const MIN_PERIOD`
//!   across `crates/*/src` (RED at base: the async crate's and the widget
//!   crate's). Each finding is `file:line`.
//! - **behavioural (public door)** — `openapp::interval` does not advance while
//!   `HeadlessEnv::set_occluded(true)` or a power pause is in effect, and
//!   resumes after. This holds at base (the door already pauses); it pins the
//!   contract the migrated pumps now rely on.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use openapp::{Size, WidgetApp};
use openapp_platform::headless::HeadlessHarness;

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 200.0,
    height: 120.0,
};
const PERIOD: Duration = Duration::from_millis(100);

// ── The source arm ──────────────────────────────────────────────────────────

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Production code of a file: comments blanked through the one lexer
/// (`xtask::walk`), the `#[cfg(test)] mod …` tail dropped.
fn production(src: &str) -> Vec<(usize, String)> {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let mut cut = lines.len();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("#[cfg(")
            && t.contains("test")
            && lines
                .get(i + 1)
                .is_some_and(|n| n.trim_start().starts_with("mod "))
        {
            cut = i;
            break;
        }
    }
    lines[..cut]
        .iter()
        .enumerate()
        .map(|(i, l)| (i + 1, l.to_string()))
        .collect()
}

/// `true` when `word` occurs in `line` as a whole identifier.
fn has_ident(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = line[at + word.len()..].chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// The census over `(file, production lines)`: every line naming the retired
/// async timer door, and every `pub const MIN_PERIOD`.
fn census(files: &[(String, Vec<(usize, String)>)]) -> (Vec<String>, Vec<String>) {
    let (mut retired, mut floors) = (Vec::new(), Vec::new());
    for (rel, lines) in files {
        for (n, l) in lines {
            if has_ident(l, "spawn_interval") || has_ident(l, "IntervalTask") {
                retired.push(format!("{rel}:{n} — {}", l.trim()));
            }
            let t = l.trim_start();
            if t.starts_with("pub const MIN_PERIOD") || t.starts_with("pub const MIN_PERIOD:") {
                floors.push(format!("{rel}:{n}"));
            }
        }
    }
    (retired, floors)
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=crates/*/src names no spawn_interval / IntervalTask (the async repeating timer is retired, openapp::interval is the one door) and lexes exactly one pub const MIN_PERIOD (the widget-timer floor the umbrella re-exports)
#[test]
fn one_repeating_timer_door_and_one_floor() {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(crates_dir()).expect("read crates/") {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            rs_files(&src, &mut paths);
        }
    }
    assert!(
        paths.len() > 200,
        "the census reads crates/*/src ({} files)",
        paths.len()
    );
    let files: Vec<(String, Vec<(usize, String)>)> = paths
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(crates_dir())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (
                format!("crates/{rel}"),
                production(&std::fs::read_to_string(p).unwrap()),
            )
        })
        .collect();
    let (retired, floors) = census(&files);
    let mut problems = Vec::new();
    if !retired.is_empty() {
        problems.push(format!(
            "{} line(s) still name the retired async timer door:\n{}",
            retired.len(),
            retired.join("\n")
        ));
    }
    if floors.len() != 1 {
        problems.push(format!(
            "want exactly one `pub const MIN_PERIOD`, found {}:\n{}",
            floors.len(),
            floors.join("\n")
        ));
    }
    assert!(
        problems.is_empty(),
        "[U6-5 source]\n{}",
        problems.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=the U6-5 census reports a spawn_interval / IntervalTask name (fn, struct, re-export) and each pub const MIN_PERIOD, and passes a comment, a longer identifier and a test module
#[test]
fn the_timer_door_census_sees_every_shape() {
    let src = "pub use openapp_async::{spawn_interval, IntervalTask};\n\
               pub fn spawn_interval_like() {}\n\
               // spawn_interval in a comment\n\
               pub const MIN_PERIOD: Duration = Duration::from_millis(1);\n\
               const MIN_PERIOD_X: u8 = 0;\n\
               #[cfg(test)]\n\
               mod tests { fn t() { spawn_interval(); } }\n";
    let (retired, floors) = census(&[("x.rs".to_string(), production(src))]);
    assert_eq!(
        retired.len(),
        1,
        "[U6-5 census self-test] retired: {retired:?}"
    );
    assert!(retired[0].starts_with("x.rs:1 "), "{retired:?}");
    assert_eq!(
        floors,
        vec!["x.rs:4".to_string()],
        "[U6-5 census self-test] floors"
    );
}

// ── The public door (behavioural) ───────────────────────────────────────────

fn harness() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| WidgetApp::root(openapp::text("timer")));
    openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app)
}

fn advance_periods(h: &mut HeadlessHarness<WidgetApp>, n: u32) {
    for _ in 0..n {
        let _ = h.advance(PERIOD);
    }
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=openapp::interval (the one public repeating timer) does not fire while the window is occluded or power-paused and fires again once the pause lifts
#[test]
fn the_public_interval_pauses_while_occluded_or_power_paused() {
    on_main(|| {
        let mut h = harness();
        let _ = h.tick();
        let fired = Rc::new(Cell::new(0u32));
        let _interval = {
            let fired = Rc::clone(&fired);
            openapp::interval(PERIOD, move || fired.set(fired.get() + 1))
        };
        let _ = h.tick();
        advance_periods(&mut h, 3);
        assert!(
            fired.get() >= 2,
            "[U6-5 non-vacuity] a live interval fires each period (fired {})",
            fired.get()
        );

        for (axis, pause) in [("occluded", true), ("power-paused", false)] {
            if pause {
                h.env().set_occluded(true);
            } else {
                h.env().set_power_paused(true);
            }
            let at = fired.get();
            advance_periods(&mut h, 5);
            assert_eq!(
                fired.get(),
                at,
                "[U6-5] openapp::interval fired {} time(s) while the window was {axis}",
                fired.get() - at
            );
            if pause {
                h.env().set_occluded(false);
            } else {
                h.env().set_power_paused(false);
            }
            advance_periods(&mut h, 3);
            assert!(
                fired.get() > at,
                "[U6-5] openapp::interval resumes once the window is no longer {axis}"
            );
        }
    });
}
