//! **The engine takes its fallback direction at every entry** (card `w5-147`).
//!
//! A [`openapp_text::TextStyle`] whose direction is `Auto` resolves a text by
//! its first strong character. A text with NONE ("1 – 2", "12:30 – 13:00")
//! needs a fallback, and the engine used to take left-to-right for it
//! silently: this crate knows no window. The window is known where the text is
//! laid out — not where a style is built (one style is laid out in many
//! windows) — so every engine entry takes the fallback as a REQUIRED argument
//! (`fallback: Direction`, no default, no `Option`), and `Auto` resolves to
//! "first strong, else the entry's fallback". The stock-label fast path
//! (`LaidOutParagraph::from_simple_string` and its twins) already does
//! (w5-105c).
//!
//! Source arm (AP#15, source presence): every public `TextLayoutEngine::layout*`
//! entry and `bidi::resolve_direction` carry `fallback: Direction`, and the
//! style doc no longer says the engine's left-to-right fallback "is visible".
//! Behaviour legs per entry follow the signature (they cannot compile before
//! it).
//!
//! RED before the card: no entry takes a fallback.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

fn src(file: &str) -> String {
    std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).expect(file)
}

/// The signature text of every `pub fn <name>` in `src`: from `pub fn` up to
/// the body's opening brace.
fn signatures<'a>(src: &'a str, prefix: &str) -> Vec<(String, &'a str)> {
    let mut out = Vec::new();
    let mut from = 0;
    let needle = format!("pub fn {prefix}");
    while let Some(i) = src[from..].find(&needle) {
        let start = from + i;
        let end = src[start..].find('{').map_or(src.len(), |j| start + j);
        let name: String = src[start + "pub fn ".len()..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        out.push((name, &src[start..end]));
        from = end;
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=every public TextLayoutEngine::layout* entry and bidi::resolve_direction take `fallback: LayoutDirection` (the one reading direction, A36) as a required argument, and the style doc no longer calls the engine's left-to-right fallback "visible"
#[test]
fn every_engine_entry_takes_its_fallback_direction() {
    let mut failures = Vec::new();
    let layout = src("layout.rs");
    let entries = signatures(&layout, "layout");
    if entries.len() < 7 {
        failures.push(format!(
            "layout.rs: found {} `pub fn layout*` entries; the census named 7",
            entries.len()
        ));
    }
    for (name, sig) in &entries {
        if !sig.contains("fallback: LayoutDirection")
            && !sig.contains("fallback: crate::LayoutDirection")
        {
            failures.push(format!(
                "layout.rs: `{name}` takes no `fallback: LayoutDirection`"
            ));
        }
    }
    let bidi = src("bidi.rs");
    match signatures(&bidi, "resolve_direction").first() {
        Some((_, sig)) if sig.contains("fallback: LayoutDirection") => {}
        _ => failures
            .push("bidi.rs: `resolve_direction` takes no `fallback: LayoutDirection`".to_owned()),
    }
    if src("style.rs").contains("and that is visible") {
        failures.push("style.rs: the direction doc still says the engine's left-to-right fallback \"is visible\"".to_owned());
    }
    assert!(
        failures.is_empty(),
        "[w5-147] an engine entry decides the fallback direction itself\n{}",
        failures.join("\n")
    );
}
