//! Every `MenuRole` variant's rustdoc names the chord the code binds for it on
//! every host: the macOS form (⌘) and the Windows/Linux form (Ctrl), both
//! rendered by `Shortcut::display_for` from `MenuRole::shortcut()`. A role the
//! code binds no chord for says so ("no chord"). The docs are read from
//! `src/menu.rs`, so a doc that shows only one host's chord, or a chord the
//! code no longer binds, is RED here.

use std::collections::BTreeMap;

use openapp_geo::Platform;
use openapp_platform_services::menu::MenuRole;

const ROLES: [(&str, MenuRole); 10] = [
    ("Undo", MenuRole::Undo),
    ("Redo", MenuRole::Redo),
    ("Cut", MenuRole::Cut),
    ("Copy", MenuRole::Copy),
    ("Paste", MenuRole::Paste),
    ("SelectAll", MenuRole::SelectAll),
    ("CloseWindow", MenuRole::CloseWindow),
    ("Minimize", MenuRole::Minimize),
    ("Zoom", MenuRole::Zoom),
    ("Quit", MenuRole::Quit),
];

/// Variant name -> its joined rustdoc, read from the `MenuRole` enum body
/// through the one source lexer.
fn variant_docs() -> BTreeMap<String, String> {
    let lexed = openapp_test_source::walk::read_source(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/menu.rs"
    )))
    .expect("lex src/menu.rs");
    let code = lexed.code();
    let start = code
        .find("pub enum MenuRole {")
        .expect("MenuRole enum in src/menu.rs");
    let open = start + code[start..].find('{').expect("enum body");
    let close = open + code[open..].find('}').expect("end of the MenuRole enum");
    let mut docs = BTreeMap::new();
    let mut at = open + 1;
    for item in code[open + 1..close].split(',') {
        let name = item.trim();
        let offset = at + item.find(name).unwrap_or(0);
        at += item.len() + 1;
        if name.is_empty() || !name.chars().all(char::is_alphanumeric) {
            continue;
        }
        let doc: Vec<String> = lexed
            .doc_before(offset)
            .iter()
            .map(|comment| comment.text.trim().to_owned())
            .collect();
        docs.insert(name.to_owned(), doc.join(" "));
    }
    docs
}

#[test]
fn every_menu_role_doc_names_the_chord_on_every_host() {
    let docs = variant_docs();
    let names: Vec<&str> = ROLES.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        docs.keys().map(String::as_str).collect::<Vec<_>>(),
        {
            let mut sorted = names.clone();
            sorted.sort_unstable();
            sorted
        },
        "the probed roles are exactly the MenuRole variants in src/menu.rs"
    );
    let mut failures = Vec::new();
    for (name, role) in ROLES {
        let doc = &docs[name];
        match role.shortcut() {
            Some(shortcut) => {
                for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
                    let chord = shortcut.display_for(platform);
                    if !doc.contains(&chord) {
                        failures.push(format!("MenuRole::{name}: the doc does not name the {platform:?} chord `{chord}`: {doc}"));
                    }
                }
            }
            None => {
                if !doc.contains("no chord") {
                    failures.push(format!("MenuRole::{name}: the code binds no chord, and the doc does not say \"no chord\": {doc}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
