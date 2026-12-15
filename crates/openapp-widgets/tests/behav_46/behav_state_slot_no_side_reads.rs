//! **state-slot-overlay — slot fields are read only through the resolver.**
//!
//! A user state slot overlays the stock slot per field, and that rule lives in
//! ONE place: `openapp_style::resolve_style_slots` (with its sibling
//! `armed_outline_reach`). A widget that reads a slot's field itself
//! (`slots.base.as_ref().and_then(|s| s.padding)`, `slots.base.is_none()`, a
//! stock pack's `.base` …) applies its own rule beside it — the retired
//! "padding honoured while the fill is dropped" split was exactly that.
//!
//! This arm scans the widget crates' production source (everything before a
//! file's first `#[cfg(test)]`, `//` comments stripped, method-chain
//! continuation lines joined) and fails, naming file and line, on any field
//! access of a state slot on a slot carrier: a `slots` / `*_slots` / `pack` /
//! `fallback` value, a `*_slots(..)` stock-pack call, or a name the file binds
//! to either (`let x = defaults::text_field_slots(..)`, `x: &StyleSlots`).
//!
//! # The ONE sanctioned read: the declared-base accessor
//!
//! `Widget::style_properties` IS the declared base (card
//! `style-one-storage`): its body returns `self.slots.base.as_ref()` and
//! nothing else, so the runtime can read what the widget DECLARED — its group
//! opacity, its cursor, the inherited fields it hands to the structural
//! cascade. That is a handover, not a resolution: it applies no precedence and
//! competes with no slot. The scan therefore skips a line that is the body of
//! `fn style_properties`, and ONLY that; a `.base` read in any other function
//! is still a side read. This is a shape exemption, not a name list — no
//! widget is exempt, only that one accessor body.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

const STATES: [&str; 5] = ["base", "hover", "focus", "active", "disabled"];

/// The state name read off a slot carrier in `line`, if any: `<recv>.<state>`
/// where `<recv>` ends in `slots` / `pack` / `fallback` or one of the file's
/// `carriers`, or is a call to a `*_slots(..)` stock pack.
fn slot_field_read(line: &str, carriers: &[String]) -> Option<&'static str> {
    let bytes = line.as_bytes();
    for state in STATES {
        let needle = format!(".{state}");
        let mut from = 0;
        while let Some(off) = line[from..].find(&needle) {
            let at = from + off;
            from = at + 1;
            // Whole word after the dot.
            let end = at + needle.len();
            if bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'(')
            {
                continue;
            }
            let recv = line[..at].trim_end();
            let ident: String = recv
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let is_carrier = ident == "slots"
                || ident.ends_with("_slots")
                || ident == "pack"
                || ident == "fallback"
                || carriers.contains(&ident);
            let is_pack_call = recv.ends_with(')') && {
                let head = recv[..recv.rfind('(').unwrap_or(0)].trim_end();
                head.ends_with("_slots")
            };
            if is_carrier || is_pack_call {
                return Some(state);
            }
        }
    }
    None
}

/// Production logical lines: before the first `#[cfg(test)]`, `//` comments
/// stripped, a line that starts with `.` joined onto the previous one. Each
/// keeps the 1-based number of its first physical line.
///
/// (A `fn style_properties` signature stays a line of its own, so the scan can
/// recognise its body — see the module docs.)
fn logical_lines(src: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (i, raw) in xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
    {
        if raw.trim() == "#[cfg(test)]" {
            break;
        }
        let line = raw;
        match out.last_mut() {
            Some((_, prev)) if line.trim_start().starts_with('.') => {
                prev.push_str(line.trim());
            }
            _ => out.push((i + 1, line.to_string())),
        }
    }
    out
}

/// Names a file binds to a slot carrier: `let [mut] x[: T] = …_slots(…`,
/// `let [mut] x = [path::]StyleSlots {…`, and `x: [&][mut ][path::]StyleSlots`.
fn carriers(lines: &[(usize, String)]) -> Vec<String> {
    let ident_before = |text: &str| -> String {
        text.trim_end()
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    };
    let mut out = Vec::new();
    for (_, line) in lines {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("let ") {
            if let Some(eq) = rest.find('=') {
                if rest[eq..].contains("_slots(")
                    || rest[eq + 1..].trim_start().starts_with("StyleSlots {")
                    || rest[eq + 1..]
                        .trim_start()
                        .starts_with("openapp_style::StyleSlots {")
                {
                    let lhs = rest[..eq].split(':').next().unwrap_or("");
                    let name = lhs.trim().trim_start_matches("mut ").trim();
                    if !name.is_empty() {
                        out.push(name.to_string());
                    }
                }
            }
        }
        let mut from = 0;
        while let Some(off) = line[from..].find("StyleSlots") {
            let at = from + off;
            from = at + 1;
            let before = line[..at]
                .trim_end_matches("openapp_style::")
                .trim_end()
                .trim_end_matches("mut")
                .trim_end()
                .trim_end_matches('&')
                .trim_end();
            if let Some(head) = before.strip_suffix(':') {
                let name = ident_before(head);
                if !name.is_empty() {
                    out.push(name);
                }
            }
        }
    }
    out
}

fn declared_base_accessor(signature: &str, body: &str) -> bool {
    signature.contains("fn style_properties(")
        && body
            .trim()
            .strip_prefix("self.")
            .and_then(|s| s.strip_suffix(".base.as_ref()"))
            .is_some_and(|receiver| {
                receiver.rsplit('.').next() == Some("slots")
                    && receiver.split('.').all(|field| {
                        !field.is_empty()
                            && field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    })
            })
}

#[test]
fn no_state_slot_field_is_read_outside_the_resolver() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    let mut scanned = 0;
    for root in [manifest.join("src"), manifest.join("../openapp/src")] {
        let mut files = Vec::new();
        walk(&root, &mut files);
        for file in files {
            let src = fs::read_to_string(&file).expect("read source");
            scanned += 1;
            let lines = logical_lines(&src);
            let carriers = carriers(&lines);
            let mut previous = String::new();
            for (n, line) in &lines {
                // The declared-base accessor's body is the ONE sanctioned read.
                let declared_base_accessor = declared_base_accessor(&previous, line);
                previous = line.trim().to_string();
                if declared_base_accessor {
                    continue;
                }
                if let Some(state) = slot_field_read(line, &carriers) {
                    offenders.push(format!(
                        "{}:{n}: reads the `{state}` slot directly — `{}`",
                        file.strip_prefix(&manifest).unwrap_or(&file).display(),
                        line.trim()
                    ));
                }
            }
        }
    }
    assert!(
        scanned > 50,
        "harness control: scanned only {scanned} files"
    );
    assert!(
        offenders.is_empty(),
        "{} state-slot side-read(s) — resolve through \
         openapp_style::resolve_style_slots:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control for [`slot_field_read`].
#[test]
fn control_slot_field_read_detector() {
    for body in ["self.slots.base.as_ref()", "self.flex.slots.base.as_ref()"] {
        assert!(declared_base_accessor("fn style_properties(&self)", body));
        assert!(!declared_base_accessor("fn paint(&self)", body));
        assert!(slot_field_read(body, &[]).is_some());
    }
    assert!(!declared_base_accessor(
        "fn style_properties(&self)",
        "self.flex.slots.hover.as_ref()"
    ));
    assert!(!declared_base_accessor(
        "fn style_properties(&self)",
        "self.make().slots.base.as_ref()"
    ));
    for hit in [
        "let p = slots.base.as_ref().and_then(|s| s.padding);",
        "if self.slots.base.is_none() {",
        "let f = fallback.hover.clone();",
        "defaults::button_slots(theme, v).focus.unwrap()",
        "let x = text_slots.disabled;",
    ] {
        assert!(slot_field_read(hit, &[]).is_some(), "missed: {hit}");
    }
    for miss in [
        "states.hover && !disabled",
        "psr.focus_ring()",
        "self.slots.any_explicit()",
        "resolve_style_slots(&ctx.theme, &self.slots, &pack, prefs, states)",
        "let base = cascade(parent, &base_style);",
        "focus_visible: states.focus_visible,",
    ] {
        assert!(slot_field_read(miss, &[]).is_none(), "false hit: {miss}");
    }
    // A multi-line chain on a name bound to a stock pack (the TimePicker shape).
    let src = "let field_style = defaults::text_field_slots(theme);\n\
               let r = field_style\n    .base\n    .and_then(|s| s.corner_radius);\n\
               fn f(user: &openapp_style::StyleSlots) { let x = user.hover; }\n\
               let styled_fallback = StyleSlots {\n    base: None,\n};\n\
               let a = styled_fallback\n    .active\n    .as_ref();\n";
    let lines = logical_lines(src);
    let found = carriers(&lines);
    assert!(
        ["field_style", "user", "styled_fallback"]
            .iter()
            .all(|n| found.contains(&n.to_string())),
        "carriers: {found:?}"
    );
    let hits = lines
        .iter()
        .filter(|(_, l)| slot_field_read(l, &found).is_some())
        .count();
    assert_eq!(
        hits, 3,
        "the chained `.base`, the typed `user.hover`, the literal-bound `.active`"
    );
    // The declared-base accessor's body is the one sanctioned read — and the
    // exemption is its SHAPE, so the same expression in another function is
    // still a hit.
    assert!(
        slot_field_read("self.slots.base.as_ref()", &[]).is_some(),
        "the detector still sees the accessor's expression; the scan skips it \
         only as the body of `fn style_properties`"
    );
}
