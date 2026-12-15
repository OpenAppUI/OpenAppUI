//! **No motion literal outside the motion token** (card `w3-25`, the source
//! arm).
//!
//! Every animated widget reads its duration and easing from ONE place, the
//! theme's `MotionScale` through `openapp_style::defaults::motion(scale, role)`
//! (roles: Feedback, ExpandCollapse, SlideIn, CrossFade, ErrorShake). Before
//! the card, ten widgets each held their own: radio 140 ms, the segmented
//! indicator 150, the sidebar's speed 0.143 (≈116.55 ms), the reorder settle
//! 180, the disclosure 200, the toast and the banner 250, the CrossFade 300,
//! the NumberField shake 300 — and the easing beside each.
//!
//! The census reads the production lines of `openapp-widgets/src` and
//! `openapp-widget/src` and names every
//! - `Duration::from_*(..)` literal,
//! - `Easing::{Linear, EaseIn, EaseOut, EaseInOut}` token,
//! - `const …_MS` / `…_SPEED` numeric timing constant,
//!
//! that is not one of the named DWELLS below. **A dwell is a wait, not a
//! transition**: nothing interpolates during it, so it is not motion and the
//! motion scale (and reduce motion) must not touch it — do not "fix" these by
//! routing them through the token. The animation ENGINE (`animation.rs`, the
//! `Easing` `MemoEq` impls, the `MotionEasing` → `Easing` bridge) defines the
//! curves and is not a widget.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The engine files: they DEFINE durations and curves, they are not widgets.
const ENGINE_FILES: &[&str] = &[
    "openapp-widget/src/animation.rs",
    "openapp-widget/src/memo_eq_impls.rs",
];

/// The named dwells and periods — `(file, a substring of the line, the role)`.
/// A dwell is a wait, not a transition: nothing interpolates during it.
const DWELLS: &[(&str, &str, &str)] = &[
    (
        "openapp-widgets/src/tooltip.rs",
        "DEFAULT_TOOLTIP_DELAY",
        "hover delay before a tooltip shows",
    ),
    (
        "openapp-widget/src/popup.rs",
        "DEFAULT_DELAY",
        "hover delay before a popup shows",
    ),
    (
        "openapp-widgets/src/splitter.rs",
        "DOUBLE_CLICK_WINDOW",
        "an input window",
    ),
    (
        "openapp-widgets/src/toast.rs",
        "DEFAULT_DURATION",
        "a toast's dismiss dwell",
    ),
    (
        "openapp-widget/src/scrollbar.rs",
        "AUTOHIDE",
        "the auto scrollbar's visibility dwell (w5-81)",
    ),
    (
        "openapp-widget/src/edge_scroll.rs",
        "AUTOSCROLL_PERIOD",
        "the drag autoscroll interval (SheetView and the canvas editors' edge pan)",
    ),
    (
        "openapp-widget/src/reactive.rs",
        "PERSISTED_SIGNAL_FLUSH_DELAY",
        "the persisted-signal write debounce",
    ),
    (
        "openapp-widget/src/reactive.rs",
        "period.unwrap_or_else(|| Duration::from_secs(1))",
        "auto_refresh's default interval",
    ),
    (
        "openapp-widget/src/timer.rs",
        "MIN_PERIOD",
        "the timer engine's floor",
    ),
    (
        "openapp-widget/src/app.rs",
        "FRAME_BUDGET",
        "the frame budget",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "CARET_BLINK_PERIOD",
        "the caret blink (excluded by the card)",
    ),
    (
        "openapp-widgets/src/progress.rs",
        "ANIMATION_PERIOD",
        "the indeterminate sweep's LOOP period — a period, not a transition",
    ),
    (
        "openapp-widgets/src/progress.rs",
        "animated::<f32>(0.0, ANIMATION_PERIOD, Easing::Linear)",
        "the indeterminate sweep's linear loop",
    ),
];

/// PRODUCTION code of one file with line numbers: `//` comments stripped per
/// line, the `#[cfg(test)] mod …` tail dropped (the `style_support::scan`
/// rule).
fn production_lines(text: &str) -> Vec<(usize, String)> {
    // Comments are blanked by the one lexer (`xtask::walk`).
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let mut cut = lines.len();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("#[cfg(")
            && t.contains("test")
            && (1..=2).any(|k| {
                lines
                    .get(i + k)
                    .map(|n| n.trim_start().starts_with("mod "))
                    .unwrap_or(false)
            })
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

/// Every motion literal of one file's production lines, as `line — what`.
fn motion_literals(rel: &str, src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (n, line) in production_lines(src) {
        if DWELLS
            .iter()
            .any(|(file, needle, _)| *file == rel && line.contains(needle))
        {
            continue;
        }
        let mut what = Vec::new();
        for ctor in [
            "from_millis(",
            "from_secs(",
            "from_secs_f32(",
            "from_secs_f64(",
            "from_micros(",
            "from_nanos(",
        ] {
            if line.contains(&format!("Duration::{ctor}")) {
                what.push(format!("Duration::{}", ctor.trim_end_matches('(')));
            }
        }
        for easing in ["Linear", "EaseInOut", "EaseIn", "EaseOut"] {
            let token = format!("Easing::{easing}");
            if line.match_indices(&token).any(|(i, _)| {
                !line[i + token.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            }) {
                what.push(token);
            }
        }
        let trimmed = line.trim_start();
        let after_vis = trimmed
            .trim_start_matches("pub(crate) ")
            .trim_start_matches("pub ");
        if let Some(rest) = after_vis.strip_prefix("const ") {
            let name = rest.split(':').next().unwrap_or("").trim();
            if (name.ends_with("_MS") || name.ends_with("_SPEED")) && rest.contains('=') {
                what.push(format!("const {name}"));
            }
        }
        if !what.is_empty() {
            what.dedup();
            out.push(format!("{n} — {}", what.join(", ")));
        }
    }
    out
}

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            source_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=structural; mechanism=no production line of openapp-widgets/src or openapp-widget/src holds a motion duration or easing literal (Duration::from_*, Easing::{Linear,EaseIn,EaseOut,EaseInOut}, a *_MS / *_SPEED timing const) outside the animation engine and the named dwells — every animated widget reads defaults::motion(scale, role)
#[test]
fn no_motion_literal_outside_the_token() {
    let root = crates_dir();
    let mut files = Vec::new();
    for krate in ["openapp-widgets/src", "openapp-widget/src"] {
        source_files(&root.join(krate), &mut files);
    }
    assert!(
        files.len() > 100,
        "the census reads both crates ({} files)",
        files.len()
    );
    let mut findings = Vec::new();
    for f in &files {
        if crate::rda_source::is_test_only_module(f) {
            continue;
        }
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if ENGINE_FILES.contains(&rel.as_str()) {
            continue;
        }
        let src = std::fs::read_to_string(f).unwrap();
        for hit in motion_literals(&rel, &src) {
            findings.push(format!("{rel}:{hit}"));
        }
    }
    assert!(
        findings.is_empty(),
        "[w3-25 census] {} motion literal(s) outside the motion token (read `openapp_style::defaults::motion(scale, role)`; a DWELL — a wait, not a transition — is named in DWELLS with its role):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=structural; mechanism=the w3-25 census detector names a Duration literal, an easing token, a *_MS / *_SPEED const, skips a named dwell, a test module and a comment, and does not take Easing::EaseInOut for Easing::EaseIn
#[test]
fn the_motion_census_sees_every_literal() {
    let src = r#"const POP: Duration = Duration::from_millis(140);
fn a() { let x = animated(1.0, d, Easing::EaseOut); }
const DEFAULT_ANIMATION_DURATION_MS: u64 = 200;
pub const DEFAULT_ANIMATION_SPEED: f32 = 0.143;
fn b() { let y = animated(0.0, d, Easing::EaseInOut); }
const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(400);

// Duration::from_millis(1) in a comment
#[cfg(test)]
mod tests {
    fn t() { let _ = Duration::from_millis(5); }
}
"#;
    let got = motion_literals("openapp-widgets/src/splitter.rs", src);
    let want = vec![
        "1 — Duration::from_millis".to_string(),
        "2 — Easing::EaseOut".to_string(),
        "3 — const DEFAULT_ANIMATION_DURATION_MS".to_string(),
        "4 — const DEFAULT_ANIMATION_SPEED".to_string(),
        "5 — Easing::EaseInOut".to_string(),
    ];
    assert_eq!(
        got, want,
        "[w3-25 census self-test] the detector's findings"
    );
}
