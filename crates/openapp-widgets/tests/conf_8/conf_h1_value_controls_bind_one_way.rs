//! Heat 1 lane D — hunt U6-12 (RED-first, AP#15 source-presence idiom).
//!
//! Value controls bind their state ONE way:
//!
//! 1. Switch, Checkbox and ToggleButton take the app's binding in the
//!    constructor (`switch(value)`, `checkbox(label, value)`,
//!    `toggle_button(label, value)`): no impl block of theirs mints a
//!    `Signal::new` for the bound value, and none has a replacing
//!    `pub fn value(` builder.
//! 2. No single-value control hands out an UNGATED public echo of the value
//!    the app passed in (`selection_signal` / `value_signal`): the app holds
//!    the signal; the echo is a test observer gated
//!    `#[cfg(any(test, feature = "__test-support"))]`, as at NumberField.
//!    Collections keep their ruled default-owned getters (ruling #4) and are
//!    not scanned.
//! 3. Chip's `value` is ONE contract: a two-way `Signal<bool>` binder the chip
//!    flips on activation.
//!
//! Comment lines are skipped; findings are `file:line — what`; GREEN only at
//! zero (no allow-list).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// The constructor-bound bool controls (rule 1).
const BOUND_BOOL_CONTROLS: &[&str] = &["Switch", "Checkbox", "ToggleButton"];

/// The single-value controls whose echo getter must be test-gated (rule 2).
const SINGLE_VALUE_CONTROLS: &[&str] = &[
    "ToggleButton",
    "Chip",
    "DatePicker",
    "TimePicker",
    "CalendarView",
    "DateTimePicker",
    "FontPicker",
    "Dropdown",
    "RadioGroup",
    "SegmentedControl",
    "TabPanel",
];

const ECHO_GETTERS: &[&str] = &["pub fn selection_signal(", "pub fn value_signal("];
const TEST_GATE: &str = "#[cfg(any(test, feature = \"__test-support\"))]";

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

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn relative(file: &Path) -> String {
    file.strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")))
        .unwrap_or(file)
        .display()
        .to_string()
}

/// The self type of an inherent `impl` header (`impl<T> Dropdown<T> {`);
/// `None` for a trait impl or a non-impl line.
fn inherent_impl_type(line: &str) -> Option<String> {
    let t = line.trim_start();
    let mut rest = t.strip_prefix("impl")?;
    if !(rest.starts_with(' ') || rest.starts_with('<')) {
        return None;
    }
    if rest.starts_with('<') {
        let mut depth = 0;
        for (i, c) in rest.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        rest = &rest[i + 1..];
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    let head = rest.split('{').next()?.trim();
    if head.contains(" for ") {
        return None;
    }
    let path = head.split('<').next()?.trim();
    Some(path.rsplit("::").next()?.trim().to_string())
}

/// Every `(file, 0-based line, impl self type, line text)` of a code line
/// (comments skipped) inside an inherent impl block of one of `types`.
fn impl_lines(types: &[&str]) -> Vec<(PathBuf, usize, String, String)> {
    let mut files = Vec::new();
    rust_files(&src_dir(), &mut files);
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("readable source");
        // The one lexer's comment-blanked view (`xtask::walk`).
        let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
        let lines: Vec<&str> = lexed.without_comments().lines().collect();
        let mut open: Option<(String, usize)> = None;
        for (n, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((ty, at)) = &open {
                if trimmed.starts_with('}') && *at == indent {
                    open = None;
                    continue;
                }
                out.push((file.clone(), n, ty.clone(), line.to_string()));
                continue;
            }
            if let Some(ty) = inherent_impl_type(trimmed) {
                if types.contains(&ty.as_str()) && trimmed.ends_with('{') {
                    open = Some((ty, indent));
                }
            }
        }
    }
    out
}

#[test]
fn bound_bool_controls_mint_no_cell_and_have_no_replacing_value_builder() {
    let mut found = Vec::new();
    for (file, n, ty, line) in impl_lines(BOUND_BOOL_CONTROLS) {
        if line.contains("Signal::new(") {
            found.push(format!(
                "{}:{} — {ty} mints its own cell: {}",
                relative(&file),
                n + 1,
                line.trim()
            ));
        }
        if line.trim_start().starts_with("pub fn value(") {
            found.push(format!(
                "{}:{} — {ty} has a replacing `.value(..)` builder",
                relative(&file),
                n + 1
            ));
        }
    }
    // The free constructors take the binding.
    let wants = [
        ("switch.rs", "pub fn switch(", "SignalBinding<bool>"),
        ("checkbox.rs", "pub fn checkbox(", "CheckValue"),
        ("button.rs", "pub fn toggle_button(", "SignalBinding<bool>"),
    ];
    for (file, door, binding) in wants {
        let path = src_dir().join(file);
        let text = std::fs::read_to_string(&path).expect("readable source");
        // The whole signature: rustfmt breaks a long parameter list over lines.
        let lines: Vec<&str> = text.lines().collect();
        let signature = lines
            .iter()
            .position(|l| l.trim_start().starts_with(door))
            .map(|n| {
                let end = lines[n..]
                    .iter()
                    .position(|l| l.contains('{'))
                    .map_or(lines.len(), |k| n + k + 1);
                (n, lines[n..end].join(" "))
            });
        match signature.as_ref().map(|(n, line)| (*n, line.as_str())) {
            Some((n, line)) if !line.contains(binding) => found.push(format!(
                "{}:{} — `{door}..)` does not take the app's `{binding}` binding: {}",
                relative(&path),
                n + 1,
                line.trim()
            )),
            Some(_) => {}
            None => found.push(format!("{} — `{door}..)` is missing", relative(&path))),
        }
    }
    assert!(
        found.is_empty(),
        "{} value-control binding finding(s) — Switch / Checkbox / ToggleButton take the app's binding in the \
         constructor, mint no internal cell, and have no replacing `.value(..)` (hunt U6-12):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn no_single_value_control_hands_out_an_ungated_echo_getter() {
    let mut found = Vec::new();
    for (file, n, ty, line) in impl_lines(SINGLE_VALUE_CONTROLS) {
        let trimmed = line.trim_start();
        if !ECHO_GETTERS.iter().any(|g| trimmed.starts_with(g)) {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("readable source");
        // The attribute / doc lines directly above the fn (comments, docs
        // included, are blank in the one lexer's view).
        let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
        let lines: Vec<&str> = lexed.without_comments().lines().collect();
        let mut k = n;
        let mut gated = false;
        while k > 0 {
            k -= 1;
            let above = lines[k].trim_start();
            if above.starts_with("#[") {
                gated |= above == TEST_GATE;
            } else if !above.is_empty() {
                break;
            }
        }
        if !gated {
            let name = trimmed
                .trim_start_matches("pub fn ")
                .split('(')
                .next()
                .unwrap_or("");
            found.push(format!(
                "{}:{} — {ty}::{name} is an ungated public echo",
                relative(&file),
                n + 1
            ));
        }
    }
    assert!(
        found.is_empty(),
        "{} ungated single-value echo getter(s) — the app holds the signal it passed in; the echo is a test observer \
         gated `{TEST_GATE}` (hunt U6-12, the NumberField precedent):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn chip_value_is_one_two_way_contract() {
    let path = src_dir().join("chip/chip_widget.rs");
    let text = std::fs::read_to_string(&path).expect("readable source");
    let mut found = Vec::new();
    let mut seen = 0;
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("pub fn value(") {
            seen += 1;
            if !trimmed.contains("SignalBinding<bool>") || trimmed.contains("MaybeSignal") {
                found.push(format!(
                    "{}:{} — Chip::value is not the two-way `SignalBinding<bool>` binder: {}",
                    relative(&path),
                    n + 1,
                    trimmed
                ));
            }
        }
    }
    if seen != 1 {
        found.push(format!(
            "{} — {seen} `pub fn value(` on Chip (want exactly one)",
            relative(&path)
        ));
    }
    assert!(
        found.is_empty(),
        "Chip's `value` must be ONE contract — a two-way `SignalBinding<bool>` flipped on activation (hunt U6-12):\n  {}",
        found.join("\n  ")
    );
}

/// The impl-block scanner's own rules: an inherent impl of a listed type is
/// scanned to its closing brace at the header's indentation; a trait impl, an
/// unlisted type and comment lines are not.
#[test]
fn the_impl_scanner_reads_inherent_impls_only() {
    assert_eq!(
        inherent_impl_type("impl<T: Clone> Dropdown<T> {").as_deref(),
        Some("Dropdown")
    );
    assert_eq!(
        inherent_impl_type("impl Switch {").as_deref(),
        Some("Switch")
    );
    assert_eq!(inherent_impl_type("impl Widget for Switch {"), None);
    assert_eq!(inherent_impl_type("fn impl_thing() {"), None);
}
