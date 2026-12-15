//! **A node's pseudo-state is ONE channel: the runtime's bits** (card
//! `w5-56`).
//!
//! "Is the pointer inside my subtree" used to reach Container and
//! SelectableRow on a second channel: a per-node `Signal<bool>` the runtime
//! wrote through `MountCtx::hover_reporter`, which the widget read into its
//! own `PseudoStates`. FOCUS_WITHIN (family 3) had already made the analogous
//! focus fact a runtime BIT. `pseudo::HOVER_WITHIN` is its hover twin.
//!
//! The pseudo byte was full, so the bits widened: they are one storage and one
//! signal per node, typed through ONE alias, `openapp_widget::PseudoBits`. No
//! second "extended bits" signal and no side map.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::fs;
use std::path::{Path, PathBuf};

use crate::style_support::scan::production_lines;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).expect("read_dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `(crate-relative path, production lines)` of every source file of `krates`.
fn sources(krates: &[&str]) -> Vec<(String, Vec<(usize, String)>)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = Vec::new();
    for krate in krates {
        let mut files = Vec::new();
        walk(&root.join(krate).join("src"), &mut files);
        files.sort();
        for f in files {
            let text = rda_source::read_to_string(&f).unwrap_or_default();
            let rel = f
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, production_lines(&text)));
        }
    }
    out
}

/// `(crate-relative path, production lines)` of every test source of `krate`.
fn test_sources(krate: &str) -> Vec<(String, Vec<(usize, String)>)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    walk(&root.join(krate).join("tests"), &mut files);
    files.sort();
    files
        .into_iter()
        .map(|f| {
            let text = rda_source::read_to_string(&f).unwrap_or_default();
            let rel = f
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, production_lines(&text))
        })
        .collect()
}

/// **No widget reads its hover from a second channel** (W1). The hover
/// argument of a `PseudoStates` (`.with_hover(..)`; a `hover:` literal field
/// before api-leftovers-5) takes the runtime read (`psr.hovered`,
/// after `psr.with_hover_within()` for a subtree), never a reporter signal.
///
/// RED before w5-56: container.rs ×2 (`HoverReporter::hovered`),
/// selectable_row.rs ×2 (`hovered_within.get()`).
#[test]
fn no_widget_reads_its_hover_from_a_second_channel() {
    let mut offenders = Vec::new();
    for (rel, lines) in sources(&["openapp-widgets"]) {
        for (line, code) in lines {
            let t = code.trim_start();
            // api-leftovers-5: `PseudoStates` is built through `.with_hover(..)`
            // now; the literal `hover:` field form cannot compile outside
            // openapp-style, so the scan reads both spellings.
            let hover_arg = t.starts_with("hover:") || t.contains(".with_hover(");
            if hover_arg
                && (t.contains("HoverReporter")
                    || t.contains("hovered_within")
                    || t.contains("hover_reporter"))
            {
                offenders.push(format!("{rel}:{line}: `{}`", t.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} `hover:` read(s) from a second channel beside the runtime's bits (read \
         `psr.hovered_within` through the node's mount-bound source):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **`HoverReporter` is a read-only view** (W4): an app observes hover-within
/// through it, but the flag is the runtime's bit. The reporter hands out a
/// `ReadSignal`, never a writable `Signal` a caller could `.set()` into a lie.
///
/// RED before w5-56: `HoverReporter::signal() -> Signal<bool>`.
#[test]
fn hover_reporter_is_a_read_only_view() {
    let mut offenders = Vec::new();
    for (rel, lines) in sources(&["openapp-widgets"]) {
        for (line, code) in lines {
            let t = code.trim_start();
            if t.starts_with("pub fn signal(&self) -> Signal<bool>")
                && rel.ends_with("container.rs")
            {
                offenders.push(format!("{rel}:{line}: `{}`", t.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "HoverReporter hands out a writable signal:\n  {}",
        offenders.join("\n  ")
    );
}

/// The `u8` spellings the pseudo bits used before the alias.
const U8_SPELLINGS: &[&str] = &[
    "bits: u8",
    "ReadSignal<u8>",
    "MountBound<u8>",
    "fn pseudo_state_bits(&self, id: WidgetId) -> u8",
    "fn produced_pseudo_state(widget: &dyn openapp_widget::Widget) -> u8",
    ": u8 = 1 <<",
    // w5-67: the devtools spellings the w5-56 scan never saw.
    "bit: u8",
    "(u8, &str)",
];

/// **No `u8` spelling of the pseudo bits outside the alias.** Every reader and
/// writer goes through `openapp_widget::PseudoBits`, so the next bit is one
/// line in the alias's module and never another widening.
///
/// Card `w5-67` widened the scan to openapp-devtools (src AND tests): the
/// devtools feature world (`--features devtools,widget-body`) is built by no
/// five-crate / `--workspace` loop, and w5-56's retype missed its pane
/// pseudo-state tests (25 compile errors that only `devtools_gate.py` sees).
///
/// RED before w5-56: every spelling (the arena storage and API, the pseudo
/// consts, `Widget::state_opacity` and its overrides, `MountBound<u8>`, the
/// paint helpers, the testkit seed).
#[test]
fn no_u8_spelling_of_the_pseudo_bits_remains() {
    let mut offenders = Vec::new();
    let mut scanned = sources(&[
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ]);
    scanned.extend(test_sources("openapp-devtools"));
    for (rel, lines) in scanned {
        for (line, code) in lines {
            for needle in U8_SPELLINGS {
                if code.contains(needle) {
                    offenders.push(format!("{rel}:{line}: `{}`", code.trim()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} `u8` spelling(s) of the pseudo bits outside `PseudoBits`:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The hover-reporter door's spellings: the runtime-written per-node
/// `Signal<bool>` registry that `pseudo::HOVER_WITHIN` replaced.
const HOVER_DOOR: &[&str] = &[
    "fn hover_reporter(",
    "mount.hover_reporter(",
    "hover_reporter_for",
    "register_hover_reporter",
    "has_hover_reporters",
];

/// **No hover-reporter door in the widget crates** (card `w5-61`). A
/// widget's hover-within fact is the runtime's `HOVER | HOVER_WITHIN` bits,
/// read through the node's mount-bound source; there is no second, per-node
/// signal the runtime writes into. `DocHoverReporter::within` was the door's
/// last consumer; it reads the bits now, and owns no writable `within`
/// signal of its own.
///
/// RED before w5-61: `MountCtx::hover_reporter`, the arena registry
/// (`register_hover_reporter` / `hover_reporter_for` /
/// `has_hover_reporters`), the runtime's reporter walk, and RichDocArea's
/// registration of `DocHoverReporter::within`.
#[test]
fn no_hover_reporter_door_in_the_widget_crates() {
    let mut offenders = Vec::new();
    for (rel, lines) in sources(&["openapp-widget", "openapp-widgets"]) {
        for (line, code) in lines {
            for needle in HOVER_DOOR {
                if code.contains(needle) {
                    offenders.push(format!("{rel}:{line}: `{}` ({needle})", code.trim()));
                }
            }
            if rel.ends_with("rich_doc_area.rs")
                && code.trim_start().starts_with("within: Signal<bool>")
            {
                offenders.push(format!(
                    "{rel}:{line}: `{}` (DocHoverReporter::within as a writable signal)",
                    code.trim()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} hover-reporter door site(s) (hover-within is the runtime's bits):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The attribute lines directly above the first line of `src` that starts
/// (after indentation) with `item`.
fn attrs_above(src: &str, item: &str) -> Option<Vec<String>> {
    // Comments (docs included) are blank in the one lexer's view (`xtask::walk`),
    // so the walk up passes them and keeps the attributes.
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with(item))?;
    Some(
        lines[..at]
            .iter()
            .rev()
            .map(|l| l.trim())
            .take_while(|l| l.is_empty() || l.starts_with("#["))
            .filter(|l| l.starts_with("#["))
            .map(str::to_owned)
            .collect(),
    )
}

/// `true` when `attrs` hold a cfg that admits only the framework-internal
/// worlds (`test`, `__test-support`, `__runtime-internal`) — outside the app API.
fn framework_internal(attrs: &[String]) -> bool {
    attrs.iter().any(|a| {
        a.starts_with("#[cfg(any(")
            && a.contains("feature = \"__runtime-internal\"")
            && !a.contains("not(")
    })
}

fn widget_src(file: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src");
    fs::read_to_string(root.join(file))
        .unwrap_or_else(|e| panic!("read openapp-widget/src/{file}: {e}"))
}

/// **The raw bits are framework-internal; the app reads `PseudoStateRead`**
/// (card api-leftovers-5, the one-representation half of P6 / A26).
///
/// `PseudoBits` is the runtime's input-state storage (ten bits, five of them
/// runtime-only facts `PseudoStates` does not model). It stays ONE storage, but
/// it is no longer app API: the alias, the `pseudo` constants, the arena's raw
/// reads and the fixture opacity door are `__runtime-internal` (the workspace-only
/// world the census excludes), and the umbrella-reachable `Widget::state_opacity`
/// / `GeometryCtx::pseudo_state` carry the decoded `PseudoStateRead`.
///
/// RED before api-leftovers-5: every one of them was ungated and `u16`-typed.
#[test]
fn the_pseudo_bits_are_framework_internal() {
    let mut offenders = Vec::new();
    let lib = widget_src("lib.rs");
    match attrs_above(&lib, "pub use arena::{pseudo, PseudoBits};") {
        Some(attrs) if framework_internal(&attrs) => {}
        other => offenders.push(format!(
            "lib.rs: `pub use arena::{{pseudo, PseudoBits}};` is app API ({other:?})"
        )),
    }
    match attrs_above(&lib, "pub use styled::node_layer_opacity;") {
        Some(attrs) if framework_internal(&attrs) => {}
        other => offenders.push(format!(
            "lib.rs: `node_layer_opacity` (a raw-bits fixture door) is app API ({other:?})"
        )),
    }
    let arena = widget_src("arena.rs");
    for method in ["pub fn pseudo_state_bits(", "pub fn pseudo_state_source("] {
        match attrs_above(&arena, method) {
            Some(attrs) if framework_internal(&attrs) => {}
            other => offenders.push(format!("arena.rs: `{method}..` is app API ({other:?})")),
        }
    }
    // Each whole signature, from the name to its body or `;` (rustfmt puts a
    // long one's parameters on lines of their own).
    let signatures = |src: &str, name: &str| -> Vec<String> {
        src.match_indices(name)
            .map(|(at, _)| {
                let rest = &src[at..];
                let end = rest.find(['{', ';']).unwrap_or(rest.len());
                rest[..end].split_whitespace().collect::<Vec<_>>().join(" ")
            })
            .collect()
    };
    let widget = widget_src("widget.rs");
    for sig in signatures(&widget, "fn state_opacity(") {
        if sig.contains("PseudoBits") || !sig.contains("PseudoStateRead") {
            offenders.push(format!(
                "widget.rs: `{sig}` — the trait must carry the decoded read"
            ));
        }
    }
    let geometry = widget_src("geometry.rs");
    for sig in signatures(&geometry, "pub fn pseudo_state(") {
        if sig.contains("PseudoBits") || !sig.contains("PseudoStateRead") {
            offenders.push(format!(
                "geometry.rs: `{sig}` — geometry reads the decoded state"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} raw pseudo-bit surface(s) still app API:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator for the gate reader above.
#[test]
fn framework_internal_cfg_control() {
    let src = "#[cfg(any(test, feature = \"__test-support\", feature = \"__runtime-internal\"))]\n/// doc\npub fn a() {}\n\
               #[cfg(not(any(test, feature = \"__runtime-internal\")))]\npub(crate) fn b() {}\npub fn c() {}\n\
               #[cfg(any(test, feature = \"__test-support\"))]\npub fn d() {}";
    assert!(framework_internal(&attrs_above(src, "pub fn a(").unwrap()));
    assert!(!framework_internal(
        &attrs_above(src, "pub(crate) fn b(").unwrap()
    ));
    assert!(!framework_internal(&attrs_above(src, "pub fn c(").unwrap()));
    assert!(
        !framework_internal(&attrs_above(src, "pub fn d(").unwrap()),
        "__test-support alone is not the internal world"
    );
}
