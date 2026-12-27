//! Card `w5-90` (RED-first) — the plain-text model owns its IME composition
//! and version state.
//!
//! The cause of w5-90's load-dependent panic ("EditHistory::abort_composition
//! restored over a mis-aligned composition range"): `impl TextModel for
//! String` kept the composition range and version counter in a THREAD-LOCAL
//! map keyed by the String's heap address. A String dropped (or handed off)
//! while composing left its entry behind; the next model that got the same
//! allocation was born "composing" a range of someone else's text, and its
//! teardown abort deleted text (aligned range) or panicked (mid-codepoint).
//! Which address the allocator reuses depends on timing — hence "under load".
//!
//! Witness 1 forces the reuse without the allocator: a composing model's
//! buffer is taken out (`into_inner` → `Into<String>`), refilled with other
//! text and handed to a FRESH `EditHistory`. A model that owns its state
//! starts clean; the sidecar model reports the stale composition and its
//! abort deletes a character.
//!
//! Witness 2 (source): no pointer-keyed state anywhere in openapp-text, and
//! `String` is no TextModel (the AP#15 presence arm on the retired impl).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_text::{BytePos, EditHistory, TextModel};

/// The production plain-text model (`EditHistory<PlainModel>` is what
/// `text_field_bound` and the plain editors wrap). Was `String` (the RED
/// commit); the owned `GapBuffer` since w5-90's fix.
type PlainModel = openapp_text::GapBuffer;

fn text_of<M: TextModel>(model: &M) -> String {
    model.text_slice(BytePos(0)..model.len()).into_owned()
}

#[test]
fn a_fresh_model_over_a_reused_allocation_is_not_composing() {
    // A composing model: "ﬁx" + a marked "y" (the w5-90 display-map text).
    let mut first: EditHistory<PlainModel> =
        EditHistory::new(PlainModel::from(String::with_capacity(64)));
    first.replace(BytePos(0)..BytePos(0), "ﬁx").expect("seed");
    first.set_composition(4..4, "y");
    assert_eq!(first.composition_range(), Some(4..5), "setup: composing");

    // Its buffer leaves while composing and is refilled with OTHER text —
    // the same allocation, exactly what the allocator does under load.
    let mut buffer: String = first.into_inner().into();
    buffer.clear();
    buffer.push_str("abcdef");
    let mut fresh: EditHistory<PlainModel> = EditHistory::new(PlainModel::from(buffer));

    assert_eq!(
        fresh.composition_range(),
        None,
        "a fresh model that never composed reports an active composition — its state \
         is keyed by the allocation, not owned by the model (w5-90)"
    );
    fresh.abort_composition();
    assert_eq!(
        text_of(&fresh),
        "abcdef",
        "aborting a composition the model never had must not edit its text"
    );
}

fn openapp_text_sources() -> Vec<(String, String)> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("readable source dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("readable source");
                let label = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                out.push((label, text));
            }
        }
    }
    let mut out = Vec::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    walk(&root, &root, &mut out);
    out.sort();
    out
}

/// Non-comment lines of `text` containing `needle`, as `file:line`.
fn code_lines(file: &str, text: &str, needle: &str) -> Vec<String> {
    openapp_test_source::walk::lex(text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains(needle))
        .map(|(n, _)| format!("{file}:{}", n + 1))
        .collect()
}

#[test]
fn no_text_model_state_is_keyed_by_an_address() {
    let sources = openapp_text_sources();
    assert!(sources.len() > 20, "the openapp-text sources are readable");
    let mut found = Vec::new();
    for (file, text) in &sources {
        found.extend(code_lines(file, text, "as_ptr() as usize"));
        found.extend(code_lines(file, text, "impl TextModel for String"));
    }
    assert!(
        found.is_empty(),
        "openapp-text keys model state by a heap address, or `String` is still a \
         TextModel (a foreign type cannot own composition / version state; w5-90):\n  {}",
        found.join("\n  ")
    );
}
