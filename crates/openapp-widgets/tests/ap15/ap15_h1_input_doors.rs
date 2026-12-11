//! Heat 1 lane A (input routing) — AP#15 source-census arms for U5-2, U5-16,
//! U5-3 and U6-16 (`docs/build/style-axes/reports/heat1/PLAN.md`).
//!
//! Each arm scans production source (comments and inline `#[cfg(test)] mod`
//! bodies stripped), reports every offender as `file:line`, keeps no allow
//! list, and is GREEN only at zero. Each scanner is first run over inline
//! fixtures (an offender control and a non-offender control) so a scanner
//! that stopped seeing its pattern cannot pass vacuously.
//!
//! - U5-2: every pointer-press latch set in openapp-widgets is dominated by a
//!   runtime hold call in the SAME block (per arm, not per file: SheetView's
//!   body drag sits beside held divider drags); no `UiEvent::PointerCancelled`
//!   arm is left in openapp-widgets; `SelectionModel::start_drag` takes the hold.
//! - U5-16: no hand-spelled `command() ||/&& …ctrl` guard in openapp-widgets;
//!   `Shortcut::accelerator_class` is the public door.
//! - U5-3: no edit-command letter literal (z/y/x/c/v/a, ⇧ only for z) under an
//!   accelerator guard outside the `EditCommand` table; no `cfg!(target_os)` in
//!   the app.rs menu-role drain; `is_copy_shortcut` / `is_undo_or_redo_chord`
//!   are gone.
//! - U6-16: Splitter reads no clock (`clock::now`, `Instant`) and keeps no
//!   private double-click constants.

use std::path::{Path, PathBuf};

pub(crate) fn repo_crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .to_path_buf()
}

pub(crate) fn read(rel: &str) -> String {
    let p = repo_crates().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// Lexed views of one source, line-aligned: `prod` = comments blanked
/// (literals kept), `code` = comments and literals blanked (for brace
/// analysis). Both come from the one source-presence lexer
/// (`xtask::walk::lex`); inline `#[cfg(test)] mod name { … }` bodies are then
/// blanked in both so a unit-test fixture never counts as production.
pub(crate) struct Views {
    pub(crate) prod: Vec<String>,
    pub(crate) code: Vec<String>,
}

pub(crate) fn views(src: &str) -> Views {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let mut prod: Vec<String> = lexed
        .without_comments()
        .split('\n')
        .map(str::to_owned)
        .collect();
    let mut code: Vec<String> = lexed.code().split('\n').map(str::to_owned).collect();
    let mut i = 0;
    while i < code.len() {
        let attr = code[i].trim_start().starts_with("#[cfg(test)]");
        let opens_mod = |l: &str| {
            let t = l
                .trim_start()
                .trim_start_matches("#[cfg(test)]")
                .trim_start();
            (t.starts_with("mod ") || t.starts_with("pub mod ") || t.starts_with("pub(crate) mod "))
                && t.contains('{')
        };
        if attr && (opens_mod(&code[i]) || code.get(i + 1).is_some_and(|n| opens_mod(n))) {
            let (mut depth, mut opened, mut j) = (0i32, false, i);
            while j < code.len() {
                for c in code[j].chars() {
                    if c == '{' {
                        depth += 1;
                        opened = true;
                    } else if c == '}' {
                        depth -= 1;
                    }
                }
                prod[j].clear();
                code[j].clear();
                if opened && depth <= 0 {
                    break;
                }
                j += 1;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    Views { prod, code }
}

pub(crate) fn production_lines(src: &str) -> Vec<String> {
    views(src).prod
}

/// Production `.rs` files of one crate (`crates/<krate>/src`), excluding the
/// test-only module files the compiler's module graph reaches under
/// `cfg(test)` (`xtask::feature_test_inventory`).
pub(crate) fn rust_files(krate: &str) -> Vec<(String, String)> {
    let root = repo_crates();
    let workspace = xtask::walk::workspace_root(&root).expect("workspace root");
    let src_dir = root.join(krate).join("src");
    let test_only: std::collections::BTreeSet<PathBuf> =
        xtask::feature_test_inventory::test_only_module_sources(
            &workspace,
            &src_dir.join("lib.rs"),
        )
        .expect("compiler module graph")
        .into_iter()
        .collect();
    let mut files = Vec::new();
    xtask::walk::collect_rs_files(&src_dir, &mut files).expect("collect sources");
    files.sort();
    files
        .into_iter()
        .filter(|f| !test_only.contains(&f.canonicalize().expect("canonical source")))
        .map(|f| {
            let rel = f.strip_prefix(&root).unwrap().to_string_lossy().to_string();
            (
                format!("crates/{rel}"),
                std::fs::read_to_string(&f).expect("read source"),
            )
        })
        .collect()
}

pub(crate) fn report(arm: &str, offenders: &[String]) {
    assert!(
        offenders.is_empty(),
        "{arm}: {} offender(s):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ───────────────────────────── U5-2 ─────────────────────────────

/// Byte column of a pointer-press latch set on this line, if any.
fn press_latch_col(line: &str) -> Option<usize> {
    if line.contains("fn start_drag") {
        return None;
    }
    for pat in [".start_drag(", "set(Some(DividerDrag"] {
        if let Some(i) = line.find(pat) {
            return Some(i);
        }
    }
    // `.<field>.set(Some(` / `.<field>.set(true)` / `.set_if_changed(Some(` on a
    // drag/thumb latch field.
    for (i, _) in line.match_indices(".set") {
        let tail = &line[i..];
        let latching = tail.starts_with(".set(Some(")
            || tail.starts_with(".set(true)")
            || tail.starts_with(".set_if_changed(Some(");
        if !latching {
            continue;
        }
        let field: String = line[..i]
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if field.contains("drag") || field == "active_thumb" {
            return Some(i);
        }
    }
    None
}

fn is_hold_call(text: &str) -> bool {
    text.contains("hold_pointer_gesture(")
        || text.contains("hold_cursor_until_release(")
        || text.contains("start_drag(ctx")
}

/// Every press latch must be dominated by a hold call in its OWN arm: the
/// latch line itself holds (`start_drag(ctx)`), or a hold call appears at
/// nesting depth 0 between the innermost enclosing `{` and the latch. A hold
/// inside a sibling block that closed before the latch does not count.
fn unheld_latches(file: &str, src: &str) -> Vec<String> {
    let Views {
        prod: lines,
        code: view,
    } = views(src);
    let text = view.join("\n");
    let mut line_start = Vec::with_capacity(view.len());
    let mut acc = 0usize;
    for l in &view {
        line_start.push(acc);
        acc += l.len() + 1;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for (n, l) in view.iter().enumerate() {
        let Some(col) = press_latch_col(l) else {
            continue;
        };
        if is_hold_call(l) {
            continue;
        }
        // Press code only: the enclosing fn handles a `MouseDown` above the
        // latch, or is a press fn (`on_press`). A move/autoscroll arm that
        // re-writes an already-latched drag is an update, not a latch.
        let mut f = n;
        while f > 0 && !(view[f].contains("fn ") && view[f].contains('(')) {
            f -= 1;
        }
        let press_fn = view[f]
            .split("fn ")
            .nth(1)
            .is_some_and(|name| name.split('(').next().unwrap_or("").contains("press"));
        if !press_fn && !(f..=n).any(|k| view[k].contains("MouseDown")) {
            continue;
        }
        let mut depth = 0i32;
        let mut same_arm: Vec<u8> = Vec::new();
        let mut p = line_start[n] + col;
        while p > 0 {
            p -= 1;
            match bytes[p] {
                b'}' => depth += 1,
                b'{' if depth == 0 => break,
                b'{' => depth -= 1,
                b if depth == 0 => same_arm.push(b),
                _ => {}
            }
        }
        same_arm.reverse();
        if !is_hold_call(&String::from_utf8_lossy(&same_arm)) {
            out.push(format!(
                "{file}:{} `{}` sets a press latch with no runtime hold in its arm",
                n + 1,
                lines[n].trim()
            ));
        }
    }
    out
}

#[test]
fn u5_2_census_controls_discriminate_per_arm() {
    let fixture = r#"
fn on_press(&self, ctx: &mut EventCtx<'_>) {
    if let Some(col) = self.divider_col_at(pos) {
        ctx.hold_cursor_until_release(CursorIcon::EwResize);
        self.col_drag.set(Some(col));
        return;
    }
    if let Some(cell) = self.cell_under(pos) {
        self.body_drag.set(Some(cell));
    }
    match event {
        UiEvent::MouseDown { .. } => {
            ctx.hold_pointer_gesture();
            self.is_dragging.set(true);
        }
        UiEvent::KeyDown { .. } => { self.is_dragging.set(true); }
        _ => {}
    }
    if text { self.selection.start_drag(ctx); }
    if label { self.gesture.start_drag(); }
}
fn on_pointer_move(&self) {
    if let Some(mut drag) = self.fill_drag.get() {
        self.fill_drag.set_if_changed(Some(drag));
    }
}
"#;
    let found = unheld_latches("fixture.rs", fixture);
    let lines: Vec<usize> = found
        .iter()
        .map(|f| {
            f.split(':')
                .nth(1)
                .unwrap()
                .split(' ')
                .next()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    assert_eq!(
        lines,
        vec![9, 16, 20],
        "U5-2 census controls: the unheld body drag (sibling of a held divider drag), the \
         latch in an arm whose sibling arm holds, and a bare start_drag() must be flagged; \
         the held col drag, the held MouseDown latch, start_drag(ctx) and a move-arm update of an \
         already-latched drag must not. Got {found:#?}"
    );
}

#[test]
fn u5_2_every_press_latch_takes_the_runtime_hold_in_its_arm() {
    let mut offenders = Vec::new();
    for (file, src) in rust_files("openapp-widgets") {
        offenders.extend(unheld_latches(&file, &src));
    }
    report(
        "U5-2 (one gesture-cancel door): every latch set is dominated by a hold call in the same arm",
        &offenders,
    );
}

#[test]
fn u5_2_no_pointer_cancelled_arm_in_widgets() {
    let control = production_lines("match e {\n    UiEvent::PointerCancelled => {}\n    // UiEvent::PointerCancelled in a comment\n}\n");
    assert_eq!(
        control
            .iter()
            .filter(|l| l.contains("UiEvent::PointerCancelled"))
            .count(),
        1,
        "control: the arm counts, the comment does not"
    );
    let mut offenders = Vec::new();
    for (file, src) in rust_files("openapp-widgets") {
        for (n, l) in production_lines(&src).iter().enumerate() {
            if l.contains("UiEvent::PointerCancelled") {
                offenders.push(format!("{file}:{} `{}`", n + 1, l.trim()));
            }
        }
    }
    report(
        "U5-2: PointerCancelled is retired by the runtime hold (cancel_pointer_gesture); no widget arm may handle it",
        &offenders,
    );
}

#[test]
fn u5_2_selection_start_drag_takes_the_hold() {
    let src = production_lines(&read("openapp-widgets/src/editor/selection.rs")).join("\n");
    let norm: String = src.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        norm.contains("pub(crate) struct SelectionModel"),
        "precondition: SelectionModel lives in editor/selection.rs"
    );
    // The text drag's hold carries the I-beam.
    let wanted = "pub(crate) fn start_drag(&self, ctx: &mut EventCtx<'_>) { ctx.hold_cursor_until_release(CursorIcon::IBeam);";
    assert!(
        norm.contains(wanted),
        "U5-2 b (U5-9) + heat-3 follow-up: a text drag requests the runtime hold on the press that arms it, \
         holding the I-beam until release — `SelectionModel::start_drag` must take the EventCtx and call \
         `hold_cursor_until_release(CursorIcon::IBeam)` (expected normalized source `{wanted}`)"
    );
}

// ───────────────────────────── U5-16 ─────────────────────────────

fn hand_spelled_command_ctrl(line: &str) -> bool {
    let compact: String = line.split_whitespace().collect();
    let pats = [
        "command()||modifiers.ctrl",
        "command()&&!modifiers.ctrl",
        "command()||mods.ctrl",
        "command()&&!mods.ctrl",
        "ctrl||modifiers.command()",
        "ctrl&&!modifiers.command()",
    ];
    pats.iter().any(|p| compact.contains(p))
}

#[test]
fn u5_16_census_controls() {
    assert!(hand_spelled_command_ctrl(
        "} if !modifiers.command() && !modifiers.ctrl => {"
    ));
    assert!(hand_spelled_command_ctrl(
        "if !(modifiers.command() || modifiers.ctrl || modifiers.accelerator || open) {"
    ));
    assert!(!hand_spelled_command_ctrl(
        "} if !openapp_platform::Shortcut::accelerator_class(*modifiers, nav_platform()) => {"
    ));
    assert!(!hand_spelled_command_ctrl(
        "let accel = modifiers.command() && !(modifiers.ctrl && modifiers.alt);"
    ));
    assert!(!hand_spelled_command_ctrl(
        "} else if mods.accelerator || mods.ctrl {"
    ));
}

#[test]
fn u5_16_no_hand_spelled_command_ctrl_guard_in_widgets() {
    let mut offenders = Vec::new();
    for (file, src) in rust_files("openapp-widgets") {
        for (n, l) in production_lines(&src).iter().enumerate() {
            if hand_spelled_command_ctrl(l) {
                offenders.push(format!("{file}:{} `{}`", n + 1, l.trim()));
            }
        }
    }
    report(
        "U5-16: a command-class guard is `Shortcut::accelerator_class(mods, nav_platform())`, never a hand-spelled `command() ||/&& …ctrl`",
        &offenders,
    );
}

#[test]
fn u5_16_accelerator_class_is_the_public_door() {
    let src = production_lines(&read("openapp-platform/src/shortcut.rs")).join("\n");
    let norm: String = src.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        norm.contains("pub struct Shortcut"),
        "precondition: Shortcut lives in shortcut.rs"
    );
    let wanted = "pub fn accelerator_class(modifiers: Modifiers, platform: Platform) -> bool";
    assert!(
        norm.contains(wanted),
        "U5-16: `Shortcut::accelerator_class` must be public so widgets read the command class \
         through a pinnable platform (expected `{wanted}`)"
    );
}

// ───────────────────────────── U5-3 ─────────────────────────────

/// Lines holding one of the six edit-command letters as a quoted literal
/// (⇧ only for z; a `("x", true)` formatting chord is not Cut) inside a fn
/// that reads an accelerator guard on or above that line.
fn edit_letter_literals(file: &str, src: &str) -> Vec<String> {
    let lines = production_lines(src);
    let guard = |l: &str| {
        l.contains("command()")
            || l.contains("is_accelerator_chord")
            || l.contains(".accelerator")
            || l.contains("ACCELERATOR")
            || l.contains("accelerator_class")
    };
    let mut out = Vec::new();
    for (n, l) in lines.iter().enumerate() {
        let bytes = l.as_bytes();
        let mut hit = false;
        for (i, _) in l.match_indices('"') {
            if i + 2 >= bytes.len() || bytes[i + 2] != b'"' {
                continue;
            }
            let letter = (bytes[i + 1] as char).to_ascii_lowercase();
            if !"zyxcva".contains(letter) || (i > 0 && bytes[i - 1] == b'"') {
                continue;
            }
            let after: String = l[i + 3..]
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(6)
                .collect();
            if after.starts_with(",true") && letter != 'z' {
                continue;
            }
            hit = true;
        }
        if !hit {
            continue;
        }
        let mut f = n;
        while f > 0 && !(lines[f].contains("fn ") && lines[f].contains('(')) {
            f -= 1;
        }
        if (f..=n).any(|k| guard(&lines[k])) {
            out.push(format!("{file}:{} `{}`", n + 1, l.trim()));
        }
    }
    out
}

#[test]
fn u5_3_census_controls() {
    let fixture = r#"
fn handle_shortcut(&self, key: &Key, modifiers: Modifiers) -> bool {
    if !modifiers.command() { return false; }
    match (c.as_str(), modifiers.shift) {
        ("c", false) => true,
        ("x", true) => strike(),
        ("Z", true) => redo(),
        _ => false,
    }
}
fn emacs(&self, key: &Key, mods: Modifiers) -> bool {
    if mods.ctrl { return matches!(key, Key::Character(c) if c == "a"); }
    false
}
fn decode(&self, key: &Key, mods: Modifiers) -> bool {
    matches!(EditCommand::from_key(key, mods, nav_platform()), Some(EditCommand::Copy))
}
"#;
    let found = edit_letter_literals("fixture.rs", fixture);
    let lines: Vec<&str> = found
        .iter()
        .map(|f| f.split(':').nth(1).unwrap().split(' ').next().unwrap())
        .collect();
    assert_eq!(
        lines,
        vec!["5", "7"],
        "U5-3 census controls: ⌘C and ⇧⌘Z literals under command() are flagged; ⇧⌘X (formatting), \
         a ctrl-only Emacs binding and an EditCommand decode are not. Got {found:#?}"
    );
}

#[test]
fn u5_3_no_edit_letter_under_an_accelerator_guard_outside_edit_command() {
    let mut offenders = Vec::new();
    for dir in ["openapp-widgets", "openapp-widget", "openapp-devtools"] {
        for (file, src) in rust_files(dir) {
            offenders.extend(edit_letter_literals(&file, &src));
        }
    }
    report(
        "U5-3: the six edit commands are decoded only through `EditCommand::from_key` (one table, Exact, case-insensitive)",
        &offenders,
    );
}

#[test]
fn u5_3_private_decoders_are_gone() {
    let mut offenders = Vec::new();
    for (file, needle) in [
        ("openapp-widgets/src/text.rs", "fn is_copy_shortcut("),
        ("openapp-widget/src/runtime.rs", "fn is_undo_or_redo_chord("),
    ] {
        for (n, l) in production_lines(&read(file)).iter().enumerate() {
            if l.contains(needle) {
                offenders.push(format!("crates/{file}:{} `{}`", n + 1, l.trim()));
            }
        }
    }
    report(
        "U5-3: private edit-chord decoders retired in favour of EditCommand::from_key",
        &offenders,
    );
}

fn role_drain_cfg_forks(src: &str) -> Vec<String> {
    let lines = production_lines(src);
    // The drain hands Quit and the window roles to their home
    // (`MenuRole::perform_window_role`, api-h2 lane E2).
    let Some(anchor) = lines
        .iter()
        .position(|l| l.contains(".perform_window_role("))
    else {
        return vec!["role drain anchor `.perform_window_role(` not found".into()];
    };
    let mut start = anchor;
    while start > 0 && !(lines[start].contains("fn ") && lines[start].contains('(')) {
        start -= 1;
    }
    let mut end = anchor;
    while end + 1 < lines.len() && !(lines[end + 1].contains("fn ") && lines[end + 1].contains('('))
    {
        end += 1;
    }
    (start..=end)
        .filter(|k| lines[*k].contains("cfg!(target_os"))
        .map(|k| {
            format!(
                "crates/openapp-widget/src/app.rs:{} `{}`",
                k + 1,
                lines[k].trim()
            )
        })
        .collect()
}

#[test]
fn u5_3_role_drain_reifies_without_a_cfg_fork() {
    let control = "fn drain(&mut self) {\n    if role.perform_window_role(window) {\n        continue;\n    }\n    if cfg!(target_os = \"macos\") {}\n}\nfn other() { if cfg!(target_os = \"linux\") {} }\n";
    assert_eq!(
        role_drain_cfg_forks(control).len(),
        1,
        "control: the drain's fork counts, a sibling fn's does not"
    );
    report(
        "U5-3: the menu-role drain builds its KeyDown through the platform accelerator stamp (Platform is the one cfg fold)",
        &role_drain_cfg_forks(&read("openapp-widget/src/app.rs")),
    );
}

// ───────────────────────────── U6-16 ─────────────────────────────

#[test]
fn u6_16_splitter_reads_no_clock() {
    let control = production_lines("// Was: openapp_platform::clock::now() and Instant\nlet t = openapp_platform::clock::now();\n");
    assert_eq!(
        control.iter().filter(|l| l.contains("clock::now")).count(),
        1,
        "control: tombstone comments do not count"
    );
    let mut offenders = Vec::new();
    for (n, l) in production_lines(&read("openapp-widgets/src/splitter.rs"))
        .iter()
        .enumerate()
    {
        if l.contains("clock::now") || l.contains("Instant") || l.contains("DOUBLE_CLICK_") {
            offenders.push(format!(
                "crates/openapp-widgets/src/splitter.rs:{} `{}`",
                n + 1,
                l.trim()
            ));
        }
    }
    report(
        "U6-16: Splitter's collapse double-click reads MouseDown.click_count (ClickCounter is the one tracker); no clock, Instant or private window/slop",
        &offenders,
    );
}
