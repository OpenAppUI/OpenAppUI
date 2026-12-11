//! Source-presence arms for the picker / popup / menu / toast / scroll /
//! find-bar / avatar / overlay doors. Each arm reads the production source
//! (comments blanked by `xtask::walk::lex`) and names the offending spelling.
//!
//! - avatar: the background colour is a fixed-output hash, not
//!   `std::collections::hash_map::DefaultHasher`, and the rustdoc gives no
//!   "use another hash" advice.
//! - font picker: `font_picker` / `FontPicker::new` take
//!   `impl Into<SignalBinding<String>>`, the binding contract of every other
//!   picker.
//! - popup cursors: `Combobox::cursor_signal` / `Dropdown::cursor_signal` are
//!   test-support observers, gated like every other `*_for_test` read.
//! - toast: one shape — private fields, one `severity(..)` builder over the
//!   shared `Severity`, no `ToastLevel`.
//! - popup bodies: `DropdownBody`, `ComboboxBody` and `PopupPanel` are not
//!   reachable from the crate root outside the test-support door.
//! - find bar: the four part doors live on ONE type.
//! - overlays: `Splitter`, `MenuBar`, `Popover`, `Alert`, `Confirm` and
//!   `ToastQueue` implement the shared `Accessible` builders.
//! - scroll area: `ScrollArea` implements `Styleable`.

use std::path::{Path, PathBuf};

fn widgets_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn read(rel: &str) -> String {
    let p = widgets_src().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// The source with comments blanked (literals kept), whitespace runs
/// collapsed per line.
fn prod_lines(src: &str) -> Vec<String> {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    lexed
        .without_comments()
        .split('\n')
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// The comment-blanked source as ONE whitespace-collapsed string (signatures
/// that rustfmt wraps over several lines read as one).
fn prod_flat(src: &str) -> String {
    prod_lines(src)
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(" )", ")")
        .replace(", )", ")")
        .replace(",)", ")")
}

/// The body of the first `fn <name>(` in `src`, braces balanced.
fn fn_body(src: &str, name: &str) -> String {
    let flat = prod_flat(src);
    let at = flat
        .find(&format!("fn {name}("))
        .unwrap_or_else(|| panic!("fn {name} not found"));
    let rest = &flat[at..];
    let open = rest.find('{').expect("fn body opens");
    let mut depth = 0i32;
    for (i, c) in rest[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return rest[open..open + i + 1].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("fn {name} body unterminated")
}

/// The attribute lines directly above each line containing `needle`.
fn attrs_above(src: &str, needle: &str) -> Vec<(usize, Vec<String>)> {
    let lines = prod_lines(src);
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.contains(needle) {
            let mut attrs = Vec::new();
            let mut j = i;
            while j > 0 {
                j -= 1;
                let a = lines[j].trim();
                if a.is_empty() {
                    continue;
                }
                if a.starts_with("#[") {
                    attrs.push(a.to_string());
                } else {
                    break;
                }
            }
            out.push((i + 1, attrs));
        }
    }
    out
}

const TEST_GATE: &str = "#[cfg(any(test, feature = \"__test-support\"))]";

#[test]
fn avatar_colour_is_a_fixed_output_hash() {
    let src = read("avatar.rs");
    let body = fn_body(&src, "computed_background_color");
    assert!(
        !body.contains("DefaultHasher"),
        "avatar.rs `computed_background_color` hashes with std's DefaultHasher, whose \
         output may change with the toolchain; the colour contract needs a fixed-output \
         hash: {body}"
    );
    assert!(
        !src.contains("blake3"),
        "avatar.rs rustdoc still tells callers to bring their own hash (blake3) for a \
         stable colour; the widget's own colour must be stable"
    );
}

#[test]
fn font_picker_takes_the_picker_binding() {
    let flat = prod_flat(&read("font_picker.rs"));
    for sig in [
        "pub fn font_picker(selected: impl Into<SignalBinding<String>>) -> FontPicker",
        "pub fn new(selected: impl Into<SignalBinding<String>>) -> Self",
    ] {
        assert!(
            flat.contains(sig),
            "font_picker.rs: expected `{sig}` (the binding contract every other picker \
             takes), not a bare `Signal<String>`"
        );
    }
}

#[test]
fn popup_cursor_observers_are_test_support() {
    let mut offenders = Vec::new();
    for file in ["combobox.rs", "dropdown.rs"] {
        let src = read(file);
        let hits = attrs_above(&src, "pub fn cursor_signal(");
        assert!(!hits.is_empty(), "{file}: no `pub fn cursor_signal(` found");
        for (line, attrs) in hits {
            if !attrs.iter().any(|a| a == TEST_GATE) {
                offenders.push(format!(
                    "{file}:{line}: `cursor_signal` is app surface (attrs {attrs:?})"
                ));
            }
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

#[test]
fn toast_has_one_shape() {
    let src = read("toast.rs");
    let lines = prod_lines(&src);
    let mut offenders = Vec::new();
    for field in ["message", "duration", "kind", "action_label", "icon"] {
        let decl = format!("pub {field}:");
        for (i, l) in lines.iter().enumerate() {
            if l.trim_start().starts_with(&decl) {
                offenders.push(format!("toast.rs:{}: public field `{l}`", i + 1));
            }
        }
    }
    for (i, l) in lines.iter().enumerate() {
        if l.contains("pub fn level(") {
            offenders.push(format!(
                "toast.rs:{}: `level(..)` builder (one name: `severity`)",
                i + 1
            ));
        }
    }
    let flat = prod_flat(&src);
    if !flat.contains("pub fn severity(mut self, severity: Severity) -> Self") {
        offenders.push("toast.rs: no `severity(Severity)` builder".to_string());
    }
    for file in ["toast.rs", "lib.rs", "memo_eq_impls.rs"] {
        for (i, l) in prod_lines(&read(file)).iter().enumerate() {
            if l.contains("ToastLevel") {
                offenders.push(format!(
                    "{file}:{}: `{l}` (ToastLevel duplicates Severity)",
                    i + 1
                ));
            }
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

#[test]
fn popup_bodies_are_not_crate_root_surface() {
    let src = read("lib.rs");
    let mut offenders = Vec::new();
    for export in [
        "pub use dropdown::DropdownBody;",
        "pub use combobox::ComboboxBody;",
        "pub use popup_panel::PopupPanel;",
    ] {
        for (line, attrs) in attrs_above(&src, export) {
            if !attrs.iter().any(|a| a == TEST_GATE) {
                offenders.push(format!(
                    "lib.rs:{line}: `{export}` reaches app builds (attrs {attrs:?})"
                ));
            }
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

#[test]
fn find_bar_part_doors_live_on_one_type() {
    let lines = prod_lines(&read("find_bar.rs"));
    let mut hits = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        for part in [
            "panel_style",
            "search_field_style",
            "replace_button_style",
            "counter_style",
        ] {
            if l.contains(&format!("pub fn {part}(")) {
                hits.push(format!("find_bar.rs:{}: {part}", i + 1));
            }
        }
    }
    assert_eq!(
        hits.len(),
        4,
        "the find bar's four parts must have ONE door each (on the builder an app \
         holds), found {}:\n{}",
        hits.len(),
        hits.join("\n")
    );
}

#[test]
fn overlays_implement_accessible() {
    let mut offenders = Vec::new();
    for (file, ty) in [
        ("splitter.rs", "Splitter"),
        ("menu_bar.rs", "MenuBar"),
        ("popover.rs", "Popover"),
        ("alert.rs", "Alert"),
        ("alert.rs", "Confirm"),
        ("toast.rs", "ToastQueue"),
    ] {
        let flat = prod_flat(&read(file));
        if !flat.contains(&format!("Accessible for {ty} {{")) {
            offenders.push(format!(
                "{file}: no `impl Accessible for {ty}` — an app cannot name or hide it"
            ));
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

#[test]
fn scroll_area_is_styleable() {
    let flat = prod_flat(&read("scroll.rs"));
    assert!(
        flat.contains("Styleable for ScrollArea<C> {"),
        "scroll.rs: `ScrollArea` is not `Styleable` — a background needs an enclosing \
         container"
    );
}
