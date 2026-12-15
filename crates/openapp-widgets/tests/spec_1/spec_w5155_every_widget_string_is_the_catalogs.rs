//! **Every word a widget shows is the catalog's** (card `w5-155`).
//!
//! The widget catalogs were complete (w5-103) while ten user-visible words
//! never reached them: they were written into the source as English literals —
//! the Wizard's Back / Next / Cancel, the About dialog's OK and its name, the
//! empty dynamic submenu's row, the colour picker's "No color", the split
//! button's menu name, both command palettes' placeholder, and the palette's
//! toggle action title. An Arabic Wizard said "Back".
//!
//! The arms:
//! - the census — no production line of `openapp-widgets/src` hands a word
//!   literal to a position a user reads or hears: a button's label, a
//!   placeholder, a label / title / tooltip / accessibility-label builder, a
//!   `const …LABEL / …NAME / …TITLE / …PLACEHOLDER: &str`, an `ActionDef`'s
//!   display title. Each finding is named `file:line`. (An `ActionDef`'s FIRST
//!   argument is its identity, not a word — it stays.)
//!   Heat 1 / U6-9 extends the SAME census to the spoken positions: inside a
//!   `fn accessibility` / `fn accessibility_items` body, an `AccessibilityNode`
//!   `name: Some("…")` / `value: Some("…")` word literal and a `format!`
//!   template carrying a word outside its `{…}` placeholders (the Slider /
//!   RangeSlider / Dial "(min …, max …)", ProgressBar "busy", the Toolbar
//!   overflow "More" — VoiceOver spoke them in English under every locale).
//! - the detector self-test — the census reports every position on a
//!   synthetic source and passes the `tr!` forms;
//! - the Wizard — Back, Next, Cancel, and Finish on the last page read the
//!   catalog's word in every bundled language (the expected word is read from
//!   the catalog file, so a missing key is red by name), and a live locale
//!   change re-labels a mounted wizard.
//!
//! zh is not a bundled language (`BUNDLED_WIDGET_CATALOGS` has no row); the
//! card's zh arm was struck by the coordinator's ruling.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use openapp_geo::{Locale, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{text, wizard, Button, WizardPage};

use crate::common::on_main;

// ─── The census ─────────────────────────────────────────────────────────────

/// The builder calls whose first argument a user reads or hears.
const WORD_CALLS: &[&str] = &[
    "button(",
    ".placeholder(",
    ".label(",
    ".title(",
    ".tooltip(",
    ".accessibility_label(",
];

/// The const names that hold a word (`…_LABEL`, `…_NAME`, …).
const WORD_CONSTS: &[&str] = &["LABEL", "NAME", "TITLE", "PLACEHOLDER"];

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

/// The string literal that opens `rest` (after whitespace), if any.
fn opening_literal(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    let body = rest.strip_prefix('"')?;
    let end = body.find('"')?;
    Some(body[..end].to_string())
}

/// A literal a user would read: it carries a letter.
fn is_word(lit: &str) -> bool {
    lit.chars().any(char::is_alphabetic)
}

/// Every word literal at a user-visible position of `src`, as
/// `line — position — "literal"`.
fn word_literals(src: &str) -> Vec<String> {
    let lines = production_lines(src);
    // One text, with each byte's line, so a call spread over lines reads whole.
    let mut code = String::new();
    let mut line_of = Vec::new();
    for (n, l) in &lines {
        code.push_str(l);
        code.push('\n');
        line_of.extend(std::iter::repeat_n(*n, l.len() + 1));
    }
    let mut out = Vec::new();
    let mut push = |at: usize, what: &str, lit: String| {
        if is_word(&lit) {
            out.push(format!("{} — {what} — {lit:?}", line_of[at]));
        }
    };
    for call in WORD_CALLS {
        for (at, _) in code.match_indices(call) {
            // `button(` must be the free function, not `split_button(` / `.button(`.
            let before = code[..at].chars().next_back();
            if !call.starts_with('.')
                && before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
            {
                continue;
            }
            if let Some(lit) = opening_literal(&code[at + call.len()..]) {
                push(at, call.trim_end_matches('('), lit);
            }
        }
    }
    for (at, _) in code.match_indices("String::from(") {
        let line_start = code[..at].rfind('\n').map_or(0, |i| i + 1);
        if code[line_start..at].contains("placeholder") {
            if let Some(lit) = opening_literal(&code[at + "String::from(".len()..]) {
                push(at, "placeholder String::from", lit);
            }
        }
    }
    for (at, _) in code.match_indices("const ") {
        let rest = &code[at + "const ".len()..];
        let Some((name, after)) = rest.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if !name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            || !WORD_CONSTS.iter().any(|w| name.contains(w))
        {
            continue;
        }
        let Some(value) = after
            .trim_start()
            .strip_prefix("&str")
            .and_then(|v| v.trim_start().strip_prefix('='))
        else {
            continue;
        };
        if let Some(lit) = opening_literal(value) {
            push(at, &format!("const {name}"), lit);
        }
    }
    for (at, _) in code.match_indices("ActionDef::new(") {
        // The second argument at depth one is the display title.
        let args = &code[at + "ActionDef::new(".len()..];
        let (mut depth, mut arg) = (0usize, 0usize);
        for (i, c) in args.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => break,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    arg += 1;
                    if arg == 1 {
                        if let Some(lit) = opening_literal(&args[i + 1..]) {
                            push(at, "ActionDef title", lit);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for (start, end) in ax_bodies(&code) {
        let body = &code[start..end];
        for (slot, what) in [
            ("name: Some(", "name"),
            ("value: Some(", "value"),
            (".with_name(Some(", "name"),
            (".with_value(Some(", "value"),
        ] {
            for (at, _) in body.match_indices(slot) {
                if let Some(lit) = opening_literal(&body[at + slot.len()..]) {
                    push(start + at, &format!("AX {what}"), lit);
                }
            }
        }
        for (at, _) in body.match_indices("format!(") {
            if let Some(lit) = opening_literal(&body[at + "format!(".len()..]) {
                if is_word(&without_placeholders(&lit)) {
                    push(start + at, "AX format! template", lit);
                }
            }
        }
    }
    out
}

/// A `format!` template with its `{…}` placeholders removed (`{{` / `}}`
/// escapes read as one brace) — what is left is the template's own words.
fn without_placeholders(template: &str) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '{' => {
                for d in chars.by_ref() {
                    if d == '}' {
                        break;
                    }
                }
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            _ => out.push(c),
        }
    }
    out
}

/// The byte ranges of every `fn accessibility(` / `fn accessibility_items(`
/// body in `code` (string- and char-literal aware brace matching).
fn ax_bodies(code: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for head in ["fn accessibility(", "fn accessibility_items("] {
        for (at, _) in code.match_indices(head) {
            let Some(open) = code[at..].find('{').map(|i| at + i) else {
                continue;
            };
            let bytes = code.as_bytes();
            let (mut depth, mut i) = (0usize, open);
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => {
                        i += 1;
                        while i < bytes.len() && bytes[i] != b'"' {
                            if bytes[i] == b'\\' {
                                i += 1;
                            }
                            i += 1;
                        }
                    }
                    b'\'' if i + 2 < bytes.len() && bytes[i + 2] == b'\'' => i += 2,
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            out.push((open, i + 1));
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
    }
    out
}

fn widgets_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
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

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=structural; mechanism=no production line of openapp-widgets/src hands a word literal to a user-visible position (button label, placeholder, label/title/tooltip/accessibility-label builder, a LABEL/NAME/TITLE/PLACEHOLDER const, an ActionDef display title) — every such word is a catalog key behind tr!
#[test]
fn no_widget_word_is_written_in_the_source() {
    let workspace_root =
        xtask::walk::workspace_root(std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
            .expect("source audit workspace");
    let workspace = xtask::roster::load(&workspace_root).expect("actual non-test Cargo targets");
    let test_only: std::collections::BTreeSet<_> =
        xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
            .expect("compiler-declared source ownership")
            .into_iter()
            .collect();
    let production = workspace_root
        .join("crates/openapp-widgets/src/rich_doc_area/page_content.rs")
        .canonicalize()
        .expect("production page view");
    let fixture = workspace_root
        .join("crates/openapp-widgets/src/rich_doc_area/cowriter_gap_checks.rs")
        .canonicalize()
        .expect("test fixture module");
    assert!(
        !test_only.contains(&production),
        "the new production widget remains audited"
    );
    assert!(
        test_only.contains(&fixture),
        "only a provably test-only external module is excluded"
    );
    let mut files = Vec::new();
    source_files(&widgets_src(), &mut files);
    assert!(
        files.len() > 50,
        "the census reads the widgets crate ({} files)",
        files.len()
    );
    let mut findings = Vec::new();
    for f in &files {
        if test_only.contains(&f.canonicalize().expect("audited source")) {
            continue;
        }
        let src = std::fs::read_to_string(f).unwrap();
        let rel = f
            .strip_prefix(widgets_src())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        for hit in word_literals(&src) {
            findings.push(format!("src/{rel}:{hit}"));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-155 census] {} user-visible word(s) written in the source, not read from the catalog:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=structural; mechanism=the w5-155 census detector reports every user-visible position on a synthetic source (and its line), skips an ActionDef identity, a non-word literal, a test module and a comment, and passes the tr! forms
#[test]
fn the_census_sees_every_position() {
    let src = r#"fn a() {
    let b = button("Back");
    let s = split_button("x");
    f.placeholder("Type here");
    let p = RefCell::new(String::new()); placeholder: RefCell::new(String::from("Find…")),
    w.accessibility_label("Name");
}
const EMPTY_LABEL: &str = "No Items";
const SEPARATOR: &str = "Middle";
const GAP_LABEL: &str = " · ";
fn c() {
    ActionDef::new(
        id.clone(),
        "Toggle It",
    );
    ActionDef::new(ActionId::new("palette.toggle"), tr!("palette-toggle").into_owned());
    let ok = button(derived(|| tr!("about-dialog-ok").into_owned()));
    // button("In a comment")
}
fn accessibility(&self) -> Option<AccessibilityNode> {
    let v = format!("{} (min {}, max {})", a, b, c);
    let w = format!("{}  {suffix}", n);
    Some(AccessibilityNode::new(r).with_name(Some("More".into())).with_value(Some("busy".to_string())).with_state(AxState { c: '{' }))
}
fn accessibility_items(&self) -> Option<X> {
    let n = AccessibilityNode { name: Some(ax_readout(tr!("toolbar-more"))), value: Some(format!("{}%", p)) };
}
fn label(&self) -> Option<AccessibilityNode> { Some(AccessibilityNode { name: Some("Not AX"), value: None }) }
#[cfg(test)]
mod tests {
    fn t() { let b = button("Test only"); }
}
"#;
    let got = word_literals(src);
    let want = [
        "2 — button — \"Back\"",
        "4 — .placeholder — \"Type here\"",
        "5 — placeholder String::from — \"Find…\"",
        "6 — .accessibility_label — \"Name\"",
        "8 — const EMPTY_LABEL — \"No Items\"",
        "12 — ActionDef title — \"Toggle It\"",
        "21 — AX format! template — \"{} (min {}, max {})\"",
        "23 — AX name — \"More\"",
        "23 — AX value — \"busy\"",
    ];
    let mut got_sorted = got.clone();
    got_sorted.sort();
    let mut want_sorted: Vec<String> = want.iter().map(|s| s.to_string()).collect();
    want_sorted.sort();
    assert_eq!(
        got_sorted,
        want_sorted,
        "[w5-155 census self-test] the detector's findings:\n{}",
        got.join("\n")
    );
}

// ─── The Wizard ─────────────────────────────────────────────────────────────

const VP: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// The bundled languages (the table's rows; zh has none).
const LANGS: &[&str] = &["en-US", "ar", "de", "es", "fr", "it", "ja"];

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// `key`'s value in the bundled `tag` catalog file — the oracle is the file,
/// so a missing key names itself.
fn catalog_word(tag: &str, key: &str) -> Result<String, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("i18n")
        .join(tag)
        .join("widgets.ftl");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .ok_or_else(|| format!("the {tag} catalog has no `{key}`"))
}

/// The labels of every Button in the window, in tree order.
fn button_labels(rt: &Runtime) -> Vec<String> {
    rt.find(openapp_platform::query::Query::of::<Button>())
        .into_iter()
        .map(|id| {
            let arena = rt.arena();
            let w = arena.get(id).expect("a found button is in the arena");
            (w as &dyn std::any::Any)
                .downcast_ref::<Button>()
                .expect("a Button")
                .label_for_test()
        })
        .collect()
}

fn frame(rt: &mut Runtime) {
    let mut p = MockPainter::new();
    rt.tick(&[], VP, &mut p as &mut dyn Painter);
}

/// A two-page wizard whose cancel is observed (so the Cancel button shows).
fn wizard_window(step: Signal<usize>) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let root = rt.scope_run(move || {
        let w = wizard(step)
            .page(WizardPage::new("One", text("one")))
            .page(WizardPage::new("Two", text("two")));
        let _ = w.cancelled();
        Box::new(w) as Box<dyn Widget>
    });
    let root = rt.insert_dyn_scoped(root).0;
    rt.set_root(root);
    frame(&mut rt);
    rt
}

fn want_labels(tag: &str, primary: &str) -> Result<Vec<String>, String> {
    Ok(vec![
        catalog_word(tag, "wizard-back")?,
        catalog_word(tag, primary)?,
        catalog_word(tag, "wizard-cancel")?,
    ])
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a mounted Wizard's Back, Next, Cancel — and Finish on its last page — are the bundled catalog's words in every bundled language (en-US, ar, de, es, fr, it, ja), the expected word read from the catalog file
#[test]
fn the_wizard_speaks_every_bundled_language() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in LANGS {
            let scope = SignalScope::new();
            scope.run(|| {
                let _service = openapp_i18n::install_locale_service(locale(tag));
                let step = Signal::new(0usize);
                let mut rt = wizard_window(step.clone());
                for (page, primary) in [(0usize, "wizard-next"), (1, "wizard-finish")] {
                    step.set(page);
                    frame(&mut rt);
                    let got = button_labels(&rt);
                    match want_labels(tag, primary) {
                        Ok(want) if got == want => {}
                        Ok(want) => failures.push(format!(
                            "{tag}, page {page}: the buttons read {got:?}, want {want:?}"
                        )),
                        Err(e) => failures.push(format!(
                            "{tag}, page {page}: {e} (the buttons read {got:?})"
                        )),
                    }
                }
            });
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-155 wizard]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a live strings-locale change (en-US → ar) re-labels a mounted Wizard's Back, Next and Cancel to the ar catalog's words, with no rebuild
#[test]
fn a_live_locale_change_relabels_the_wizard() {
    on_main(|| {
        let scope = SignalScope::new();
        let result = scope.run(|| {
            let service = openapp_i18n::install_locale_service(Locale::EN_US);
            let mut rt = wizard_window(Signal::new(0usize));
            let before = button_labels(&rt);
            service.set_locale(Locale::AR);
            frame(&mut rt);
            let after = button_labels(&rt);
            (
                before,
                after,
                want_labels("en-US", "wizard-next"),
                want_labels("ar", "wizard-next"),
            )
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        let (before, after, want_en, want_ar) = result;
        let (want_en, want_ar) = (
            want_en.unwrap_or_else(|e| panic!("{e}")),
            want_ar.unwrap_or_else(|e| panic!("{e}")),
        );
        assert_ne!(
            want_en, want_ar,
            "[w5-155 live] non-vacuity: the ar words differ from the en-US words"
        );
        assert_eq!(
            before, want_en,
            "[w5-155 live] under en-US the buttons read the en-US words"
        );
        assert_eq!(
            after, want_ar,
            "[w5-155 live] after en-US → ar the mounted buttons read the ar words"
        );
    });
}
