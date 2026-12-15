//! **The runtime's pseudo-state bits are the ONE producer a widget's paint
//! reads** (card `styleable-adoption` family 3, the focus-within ruling).
//!
//! A composite whose keyboard focus holder is an internal part (NumberField's
//! embedded field) still has to show ITS focus look while that part holds
//! focus. Before family 3 the NumberField did it with a PRIVATE mirror: it
//! captured the embedded field's `has_focus_signal`, ORed it into a
//! `PseudoStateRead` it built itself, and painted from that — a second focus
//! producer beside the runtime's, the class card `w3-05` removed for DISABLED
//! ("paint reads the runtime's bit, never a private one"). The ruling: the
//! runtime produces `FOCUS_WITHIN` on every strict ancestor of the focused
//! node, `PseudoStateRead` carries it, and the composite maps it into the one
//! resolver's `focus`.
//!
//! This arm pins the other half: no widget ASSEMBLES its own
//! [`PseudoStateRead`] — a struct literal outside `pseudo_state_paint.rs`, the
//! reader's home, is a widget deciding its own pseudo-state. The widget takes
//! the runtime's read (`read_pseudo_state` / `read_pseudo_state_id` /
//! `read_pseudo_state_geometry`) and passes what it needs to the resolver.
//!
//! RED before family 3: `number/mod.rs` (the focus mirror).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

/// The reader's own home: it defines the struct and builds it from the bits.
const READER_HOME: &str = "pseudo_state_paint.rs";

/// Every production line of `src` that builds a `PseudoStateRead` by struct
/// literal (a definition, an `impl` header or a return type is not one).
fn assembled_reads(src: &str) -> Vec<(usize, String)> {
    production_lines(src)
        .into_iter()
        .filter(|(_, code)| {
            let t = code.trim_start();
            code.contains("PseudoStateRead {")
                && !t.starts_with("impl")
                && !t.starts_with("pub struct")
                && !t.starts_with("struct")
                && !code.contains("->")
        })
        .collect()
}

#[test]
fn no_widget_assembles_its_own_pseudo_state_read() {
    let mut offenders = Vec::new();
    for rel in all_source_files() {
        if rel == READER_HOME {
            continue;
        }
        let path = widgets_src().join(&rel);
        let src =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        for (line, code) in assembled_reads(&src) {
            offenders.push(format!("{rel}:{line}: `{}`", code.trim()));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget paint site(s) assemble their own `PseudoStateRead` — a second \
         pseudo-state producer beside the runtime's bits (a composite whose focus \
         holder is inside reads `focus_within`, produced by the runtime):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The popup triggers of the field family and the file each lives in. (The
/// Combobox left this roster in card `w3-33`: its trigger IS an editable text
/// field and reads the text family's one pack — see
/// `the_editable_combobox_reads_the_text_family_pack`.)
const POPUP_TRIGGERS: &[(&str, &str)] = &[
    ("Dropdown", "dropdown.rs"),
    ("DatePicker", "date_picker.rs"),
    ("TimePicker", "time_picker.rs"),
    ("ColorWell", "color_picker.rs"),
];

fn production_source(rel: &str) -> String {
    let path = widgets_src().join(rel);
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    production_lines(&src)
        .into_iter()
        .map(|(_, code)| code)
        .collect::<Vec<_>>()
        .join("\n")
}

/// **ONE trigger chrome** (ruling on the family-3 gate, the "picker trigger
/// chrome" unification): every popup trigger of the field family resolves its
/// stock look from the one pack `defaults::trigger_slots(theme)` — hover and
/// press as wash rungs, the border following the fill's radius — instead of
/// five hand-rolled trigger paints that disagree (Dropdown hovered, DatePicker
/// and ColorWell did not; Dropdown and ColorWell stroked a square border under
/// a rounded fill).
///
/// RED before family 3: all five.
#[test]
fn every_popup_trigger_reads_the_one_trigger_pack() {
    let offenders: Vec<String> = POPUP_TRIGGERS
        .iter()
        .filter(|(_, rel)| !production_source(rel).contains("defaults::trigger_slots("))
        .map(|(ty, rel)| format!("{ty} ({rel}): never reads `defaults::trigger_slots(`"))
        .collect();
    assert!(
        offenders.is_empty(),
        "{} popup trigger(s) paint their own trigger chrome instead of the one pack:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **One path to a primary box**: a field control whose box is its primary
/// surface is styled through its `Styleable` slots, so the kind-typed part
/// that used to carry the same box (`frame_style`, Dropdown's
/// `trigger_style`) is retired — two builders for one frame is the fork
/// `badge-chip-styled` removed elsewhere. Parts that are NOT the primary
/// surface (the stepper, the popup panels) stay.
///
/// RED before family 3: NumberField / DatePicker / TimePicker `frame_style`,
/// Dropdown `trigger_style`.
#[test]
fn no_field_control_keeps_a_second_builder_for_its_primary_box() {
    let retired: &[(&str, &str, &str)] = &[
        ("NumberField", "number/mod.rs", "pub fn frame_style("),
        ("DatePicker", "date_picker.rs", "pub fn frame_style("),
        ("TimePicker", "time_picker.rs", "pub fn frame_style("),
        ("Dropdown", "dropdown.rs", "pub fn trigger_style("),
    ];
    let offenders: Vec<String> = retired
        .iter()
        .filter(|(_, rel, sig)| production_source(rel).contains(sig))
        .map(|(ty, rel, sig)| {
            format!("{ty} ({rel}): still defines `{sig}..)` beside its style slots")
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "{} field control(s) keep a part builder for the box their slots style:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The detector discriminates: a literal is found, a definition, an `impl`
/// header, a return type, a comment and a test-module literal are not.
#[test]
fn the_pseudo_state_read_detector_discriminates() {
    let synthetic = "\
pub struct PseudoStateRead {
impl PseudoStateRead {
pub fn read(ctx: &Ctx) -> PseudoStateRead {
    let psr = crate::pseudo_state_paint::PseudoStateRead {
    // let psr = PseudoStateRead { focused: true };
#[cfg(test)]
mod tests {
    let psr = PseudoStateRead {
}
";
    let found: Vec<usize> = assembled_reads(synthetic)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(
        found,
        vec![4],
        "only the production struct literal on line 4 is an assembled read"
    );
}

/// **`focus_within` is read only through the subscribing reader.** The runtime
/// marks nothing dirty when `FOCUS_WITHIN` flips, so a paint that reads the
/// field through the plain arena read goes stale for the frame (the ring
/// stays after focus left the part, or never appears). Every production file
/// that reads `.focus_within` / `.with_focus_within()` must read its
/// pseudo-state through `read_pseudo_state_source(`.
///
/// The reader's home defines both and is exempt.
#[test]
fn every_focus_within_reader_subscribes_to_the_bit() {
    let offenders: Vec<String> = all_source_files()
        .into_iter()
        .filter(|rel| rel != READER_HOME)
        .filter_map(|rel| {
            let src = production_source(&rel);
            let reads = src.contains(".focus_within") || src.contains("with_focus_within(");
            (reads && !src.contains("read_pseudo_state_source(")).then(|| {
                format!("{rel}: reads `focus_within` but never `read_pseudo_state_source(`")
            })
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "{} file(s) paint from FOCUS_WITHIN without subscribing to it:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The body of every `UiEvent::<event> =>` match arm in `lines` (brace-matched,
/// production lines only), as `(first line number, body lines)`.
fn event_arms<'a>(lines: &'a [(usize, String)], event: &str) -> Vec<(usize, Vec<&'a str>)> {
    let head = format!("UiEvent::{event}");
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let code = &lines[i].1;
        let Some(at) = code.find(&head) else {
            i += 1;
            continue;
        };
        let rest = &code[at + head.len()..];
        // An arm head: `UiEvent::FocusGained => {` (a `|`-joined arm counts).
        if !(rest.trim_start().starts_with("=>") || rest.trim_start().starts_with('|')) {
            i += 1;
            continue;
        }
        let mut depth = 0i32;
        let mut body = Vec::new();
        let mut opened = false;
        let mut j = i;
        while j < lines.len() {
            let l = &lines[j].1;
            for c in l.chars() {
                if c == '{' {
                    depth += 1;
                    opened = true;
                } else if c == '}' {
                    depth -= 1;
                }
            }
            body.push(l.as_str());
            if opened && depth <= 0 {
                break;
            }
            if !opened && l.trim_end().ends_with(',') {
                break;
            }
            j += 1;
        }
        out.push((lines[i].0, body));
        i = j + 1;
    }
    out
}

/// The receivers written `.set(<value>)` in `arms` (the text before `.set(`).
fn set_receivers(arms: &[(usize, Vec<&str>)], value: &str) -> Vec<(usize, String)> {
    let needle = format!(".set({value})");
    let mut out = Vec::new();
    for (line, body) in arms {
        for l in body {
            if let Some(at) = l.find(&needle) {
                let recv = l[..at].trim().trim_start_matches("self.").to_string();
                out.push((*line, recv));
            }
        }
    }
    out
}

/// Every production file's FOCUS MIRRORS: a receiver its `FocusGained` arm
/// writes `true` and its `FocusLost` arm writes `false`.
fn focus_mirrors(src: &str) -> Vec<(usize, String)> {
    let lines = production_lines(src);
    let gained = set_receivers(&event_arms(&lines, "FocusGained"), "true");
    let lost = set_receivers(&event_arms(&lines, "FocusLost"), "false");
    gained
        .into_iter()
        .filter(|(_, r)| lost.iter().any(|(_, l)| l == r))
        .collect()
}

/// **No editor keeps a private focus mirror** (card `w5-42`).
///
/// The runtime's FOCUS bit is the one focus producer. A widget that writes a
/// signal `true` in its `FocusGained` arm and `false` in its `FocusLost` arm
/// keeps a SECOND producer beside it. Before w5-42 the four editors did
/// (`observation.has_focus`), and TextField / TextArea sized their content
/// insets from it while their paint read the bit: a focus slot with its own
/// border or padding was measured from one producer and painted from the
/// other. A reader derives from the bit instead (`MountBound` + `derived`).
///
/// RED before w5-42: text_field.rs, text_area.rs, rich_text_field.rs,
/// rich_text_area.rs (`observation.has_focus`).
#[test]
fn no_widget_keeps_a_private_focus_mirror() {
    let mut offenders = Vec::new();
    for rel in all_source_files() {
        let path = widgets_src().join(&rel);
        let src =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        for (line, recv) in focus_mirrors(&src) {
            offenders.push(format!(
                "{rel}:{line}: `{recv}` set true on FocusGained, false on FocusLost"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) keep a private focus mirror beside the runtime's FOCUS bit (derive \
         from the bit through the node's mount-bound pseudo-state source instead):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Control: the mirror detector finds a mirror and ignores a one-sided write.
#[test]
fn the_focus_mirror_detector_discriminates() {
    let mirror = "match e {\n    UiEvent::FocusGained => {\n        self.obs.focused.set(true);\n    }\n    UiEvent::FocusLost => {\n        self.dragging.set(false);\n        self.obs.focused.set(false);\n    }\n    _ => {}\n}\n";
    let found: Vec<String> = focus_mirrors(mirror).into_iter().map(|(_, r)| r).collect();
    assert_eq!(found, vec!["obs.focused".to_string()]);
    let one_sided = "match e {\n    UiEvent::FocusLost => {\n        self.dragging.set(false);\n    }\n    _ => {}\n}\n";
    assert!(focus_mirrors(one_sided).is_empty());
}

/// **`has_focus_signal` is read-only** (card `w5-42`): an editor's focus is
/// the runtime's, so the handle hands out a `ReadSignal` derived from the bit,
/// never a writable `Signal` a caller could `.set()` into a lie.
///
/// RED before w5-42: the four editor handles returned `Signal<bool>`.
#[test]
fn every_has_focus_signal_is_read_only() {
    let mut offenders = Vec::new();
    for rel in all_source_files() {
        let path = widgets_src().join(&rel);
        let src =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        for (line, code) in production_lines(&src) {
            if code.contains("fn has_focus_signal(") && !code.contains("ReadSignal<bool>") {
                offenders.push(format!("{rel}:{line}: `{}`", code.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} `has_focus_signal` getter(s) hand out a writable focus signal:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **Card `w3-33` — the editable Combobox is a text-family box.** Its trigger IS
/// a `TextField`, so it resolves the text family's ONE pack
/// (`defaults::text_field_slots(`) — no pointer rungs — and never the popup
/// trigger pack, whose hover / press washes a text field does not wear.
#[test]
fn the_editable_combobox_reads_the_text_family_pack() {
    let src = production_source("combobox.rs");
    assert!(
        src.contains("defaults::text_field_slots") && !src.contains("defaults::trigger_slots"),
        "combobox.rs must resolve the text family's pack (`defaults::text_field_slots`) and \
         never the popup trigger pack (`defaults::trigger_slots`)"
    );
}

/// The decoded read's home since api-leftovers-5 (openapp-widget).
fn read_home() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-widget/src/pseudo_state_read.rs")
}

fn walk_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            walk_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every `PseudoStateRead { .. }` struct expression or pattern in `src`
/// (comments stripped; a definition, an `impl` header or a return type opens a
/// body, not a literal), as 1-based line numbers. Test modules count: a test
/// that builds a read the runtime never produces proves nothing about it.
fn read_literals(src: &str) -> Vec<usize> {
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .filter(|(_, code)| {
            let mut rest = *code;
            while let Some(i) = rest.find("PseudoStateRead") {
                let before = &rest[..i];
                let after = rest[i + "PseudoStateRead".len()..].trim_start();
                let starts = !before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
                let head = before
                    .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == ':')
                    .trim_end();
                let body = ["->", "impl", "for", "struct"]
                    .iter()
                    .any(|k| head.ends_with(k));
                if starts && after.starts_with('{') && !body {
                    return true;
                }
                rest = &rest[i + 1..];
            }
            false
        })
        .map(|(i, _)| i + 1)
        .collect()
}

/// **`PseudoStateRead` has one shape** (api-leftovers-5, owner ruling: the same
/// tightening as `PseudoStates`). `#[non_exhaustive]`, no `pub` field, read
/// through accessors named after the old fields; built only by the runtime's
/// reader (`read` / `read_id` / `read_arena` / the internal decoder) and the
/// combinators that keep its invariants (DISABLED dominates every interactive
/// state; pointer modality only with focus). So no literal anywhere outside
/// its home can build a read the runtime never produces.
///
/// RED before the tightening: nine `pub` fields, no `#[non_exhaustive]`, and
/// literals in openapp-widgets (`over_items` and the reader's unit tests).
#[test]
fn pseudo_state_read_has_one_shape() {
    let home = fs::read_to_string(read_home()).expect("read pseudo_state_read.rs");
    let at = home
        .find("pub struct PseudoStateRead")
        .expect("the definition");
    // Comments are blank in the one lexer's view, so the walk up passes them.
    let lexed = xtask::walk::lex(&home).expect("source-presence input must lex");
    let view = lexed.without_comments();
    let attrs: Vec<&str> = view[..at]
        .lines()
        .rev()
        .map(str::trim)
        .take_while(|l| l.is_empty() || l.starts_with("#["))
        .filter(|l| l.starts_with("#["))
        .collect();
    let mut offenders = Vec::new();
    if !attrs.contains(&"#[non_exhaustive]") {
        offenders.push(format!(
            "pseudo_state_read.rs: `PseudoStateRead` is not `#[non_exhaustive]` ({attrs:?})"
        ));
    }
    let open = at + home[at..].find('{').expect("a body");
    let close = open + home[open..].find("\n}").expect("the body closes");
    for field in view[open..close].lines().map(str::trim) {
        if field.starts_with("pub ") {
            offenders.push(format!("pseudo_state_read.rs: public field `{field}`"));
        }
    }
    for door in [
        "pub fn hovered(self) -> bool",
        "pub fn focused(self) -> bool",
        "pub fn disabled(self) -> bool",
        "pub fn active_within(self) -> bool",
    ] {
        if !home.contains(door) {
            offenders.push(format!("pseudo_state_read.rs: no `{door}` accessor"));
        }
    }
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let home_dir = read_home().parent().unwrap().canonicalize().unwrap();
    let mut files = Vec::new();
    for top in ["crates", "examples", "tests"] {
        walk_rs(&root.join(top), &mut files);
    }
    files.sort();
    assert!(
        files.len() > 1000,
        "non-vacuity: walked {} files",
        files.len()
    );
    for file in &files {
        // The home builds it; this file's own discriminator fixtures are text.
        if file.canonicalize().is_ok_and(|f| f.starts_with(&home_dir))
            || file.ends_with(file!().rsplit('/').next().unwrap())
        {
            continue;
        }
        let Ok(src) = fs::read_to_string(file) else {
            continue;
        };
        for line in read_literals(&src) {
            offenders.push(format!(
                "{}:{line}: a `PseudoStateRead` literal",
                file.strip_prefix(&root).unwrap_or(file).display()
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} way(s) to build or reach `PseudoStateRead` outside its reader:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator for [`read_literals`].
#[test]
fn read_literal_scan_control() {
    let red = "let a = PseudoStateRead { focused: true, ..PseudoStateRead::default() };\n\
               let b = crate::pseudo_state_paint::PseudoStateRead {\n    hovered: true,\n};\n\
               PseudoStateRead { hovered, .. } => {}";
    assert_eq!(read_literals(red), vec![1, 2, 5]);
    let green = "pub struct PseudoStateRead {\nimpl PseudoStateRead {\n\
                 fn f() -> PseudoStateRead {\nfn g() -> openapp_widget::PseudoStateRead {\n\
                 // PseudoStateRead { hovered: true }\nlet r = PseudoStateRead::default().with_disabled(true);";
    assert!(
        read_literals(green).is_empty(),
        "{:?}",
        read_literals(green)
    );
}
