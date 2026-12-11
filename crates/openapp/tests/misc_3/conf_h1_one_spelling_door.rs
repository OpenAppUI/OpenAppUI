//! Heat 1 lane D — hunt U6-13 residue (RED-first, AP#15 source-presence idiom).
//!
//! The host spelling backend has ONE door on every host,
//! `openapp::SystemSpellCheckerProvider` (card api-host-neutral, PR #164), and
//! the framework's own editors reach the host dictionary through THAT door:
//!
//! 1. The umbrella's spelling exports carry no `target_os` cfg and name no
//!    objc2 type (`NSInteger`, `NSSpellCheckerProvider`).
//! 2. The macOS-only helpers behind the door are crate-private in
//!    openapp-platform-services: `os_learn_word`, `os_ignore_word`,
//!    `os_ignore_word_with_tag` are not `pub fn`, `NSSpellCheckerProvider` is
//!    not a `pub struct`.
//! 3. The correction menu's capability (`spell_dictionary_actions`) and the
//!    editors' default provider (`default_provider`) are built ON the door:
//!    their bodies go through `SystemSpellCheckerProvider` and name no host
//!    backend directly, so "Add to Dictionary" in a menu and an app's
//!    `SystemSpellCheckerProvider::shared()?.learn_word(..)` are one path.
//! 4. RichDocArea's `spell_provider` rustdoc names the door, not the retired
//!    macOS type, and states the Linux default (Hunspell).
//!
//! Comment lines are skipped where code is scanned; findings are
//! `file:line — what`; GREEN only at zero.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(crates().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The body of `fn <name>(` in `text` (from its line to the closing brace at
/// the definition's indentation), comments blanked by the one lexer.
fn fn_body(text: &str, name: &str) -> Option<(usize, String)> {
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let at = lines.iter().position(|l| {
        let t = l.trim_start();
        t.contains(&format!("fn {name}(")) || t.contains(&format!("fn {name}<"))
    })?;
    let indent = lines[at].len() - lines[at].trim_start().len();
    let mut body = String::new();
    for l in &lines[at..] {
        body.push_str(l);
        body.push('\n');
        if l.trim_start().starts_with('}') && l.len() - l.trim_start().len() == indent {
            break;
        }
    }
    Some((at + 1, body))
}

#[test]
fn umbrella_spelling_exports_are_host_neutral() {
    let lib = read("openapp/src/lib.rs");
    let lines: Vec<&str> = lib.lines().collect();
    let mut found = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if !t.starts_with("pub use ") || !(t.contains("Spell") || t.contains("spell")) {
            continue;
        }
        for objc in ["NSInteger", "NSSpellChecker", "objc2"] {
            if t.contains(objc) {
                found.push(format!(
                    "openapp/src/lib.rs:{} — umbrella spelling export names `{objc}`",
                    n + 1
                ));
            }
        }
        let mut k = n;
        while k > 0 {
            k -= 1;
            let above = lines[k].trim_start();
            if !above.starts_with("#[") {
                break;
            }
            if above.contains("target_os") {
                found.push(format!(
                    "openapp/src/lib.rs:{} — spelling export under a host cfg: {above}",
                    n + 1
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "umbrella spelling exports must be host-neutral (hunt U6-13):\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn the_host_helpers_behind_the_door_are_crate_private() {
    let rel = "openapp-platform-services/src/spellcheck.rs";
    let text = read(rel);
    let mut found = Vec::new();
    let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
    for (n, line) in lexed.without_comments().lines().enumerate() {
        let t = line.trim_start();
        for item in [
            "pub fn os_learn_word(",
            "pub fn os_ignore_word(",
            "pub fn os_ignore_word_with_tag(",
            "pub struct NSSpellCheckerProvider",
        ] {
            if t.starts_with(item) {
                found.push(format!(
                    "{rel}:{} — `{}` is public beside the one door",
                    n + 1,
                    item.trim_end_matches('(')
                ));
            }
        }
    }
    let text_lib = read("openapp-text/src/lib.rs");
    let lexed_lib = xtask::walk::lex(&text_lib).expect("source-presence input must lex");
    for (n, line) in lexed_lib.without_comments().lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("pub use")
            && (t.contains("os_learn_word") || t.contains("NSSpellCheckerProvider"))
        {
            found.push(format!(
                "openapp-text/src/lib.rs:{} — re-exports a macOS-only spelling helper: {t}",
                n + 1
            ));
        }
    }
    assert!(
        found.is_empty(),
        "{} public host-only spelling helper(s) — `SystemSpellCheckerProvider` is the one dictionary door; the \
         objc2-backed helpers behind it are crate-private (hunt U6-13):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn the_menu_capability_and_the_default_provider_are_built_on_the_door() {
    let rel = "openapp-platform-services/src/spellcheck.rs";
    let text = read(rel);
    let mut found = Vec::new();
    for name in ["spell_dictionary_actions", "default_provider"] {
        let Some((line, body)) = fn_body(&text, name) else {
            found.push(format!("{rel} — `fn {name}` is missing"));
            continue;
        };
        if !body.contains("SystemSpellCheckerProvider") {
            found.push(format!(
                "{rel}:{line} — `{name}` does not go through `SystemSpellCheckerProvider`"
            ));
        }
        for backend in [
            "os_learn_word",
            "os_ignore_word",
            "NSSpellCheckerProvider",
            "HunspellProvider",
            "WindowsSpellCheckerProvider",
        ] {
            if body.contains(backend) {
                found.push(format!(
                    "{rel}:{line} — `{name}` names the host backend `{backend}` directly"
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "the correction menu's dictionary capability and the editors' default provider must be the app's door \
         (hunt U6-13 identity):\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn rich_doc_area_spell_provider_doc_names_the_door() {
    let rel = "openapp-widgets/src/rich_doc_area/editing.rs";
    let text = read(rel);
    let (line, _) = fn_body(&text, "spell_provider").expect("RichDocArea::spell_provider");
    // The rustdoc block directly above the builder, read through the one lexer.
    let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
    let fn_at = text
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    let doc = lexed
        .doc_before(fn_at)
        .iter()
        .map(|c| c.text)
        .collect::<Vec<_>>()
        .join("\n");
    let mut found = Vec::new();
    if doc.contains("NSSpellCheckerProvider") {
        found.push(format!(
            "{rel}:{line} — the doc names the retired macOS-only `NSSpellCheckerProvider`"
        ));
    }
    if !doc.contains("SystemSpellCheckerProvider") {
        found.push(format!(
            "{rel}:{line} — the doc does not name the one door `SystemSpellCheckerProvider`"
        ));
    }
    if !doc.contains("Hunspell") {
        found.push(format!(
            "{rel}:{line} — the doc does not state the Linux default (Hunspell)"
        ));
    }
    assert!(
        found.is_empty(),
        "RichDocArea::spell_provider rustdoc (hunt U6-13):\n  {}",
        found.join("\n  ")
    );
}

/// Identity, observed (preservation arm): an "Ignore" through the correction
/// menu's capability is visible to the app's door. With the `spellcheck`
/// feature off (or no host checker) both are absent.
#[test]
fn the_menu_ignore_and_the_app_door_share_one_scope() {
    let door = openapp::SystemSpellCheckerProvider::shared();
    let menu = openapp_platform_services::spellcheck::spell_dictionary_actions();
    assert_eq!(
        door.is_some(),
        menu.is_some(),
        "the door and the menu capability exist together or not at all"
    );
    assert_eq!(
        door.is_some(),
        openapp::SystemSpellCheckerProvider::is_available()
    );
    #[cfg(target_os = "macos")]
    if let (Some(door), Some(menu)) = (door, menu) {
        use openapp::SpellCheckProvider as _;
        let locale = openapp::Locale::EN_US;
        let nonce = "qzxvbnmwlkjh";
        if door.check_word(nonce, &locale) == openapp::WordVerdict::MisSpelled {
            (menu.ignore)(nonce, &locale);
            assert_eq!(
                door.check_word(nonce, &locale),
                openapp::WordVerdict::Correct,
                "an Ignore through the menu's capability is one scope with the app's door"
            );
        }
    }
}
