//! **w5-188 — the reading scale meets editor text ONCE; CodeArea's family is the
//! live cascade's.** (AP#15 source-presence arm; the behaviour is
//! `behav_47/behav_w5188_editor_text_reads_the_reading_scale`.)
//!
//! 1. **One reader.** `openapp-widgets/src` reads `AccessibilityPreferences::
//!    text_scale` in exactly one place, `typography::content_scale()`; every
//!    scaled size (labels' `font_size` / `part_font_size`, content's
//!    `scaled_content_size`, the editors' run scale) goes through it.
//! 2. **One run fold.** openapp-text applies `TextStyle::content_scale` to a
//!    run's OWN size in exactly the two folds that resolve it
//!    (`run_effective_size`, `resolved_over_base`) — the base arrives scaled.
//! 3. **Code family.** The theme declares `code_font_family` (theme file
//!    `font.code`), and CodeArea's family resolves against the live cascade —
//!    never `ComputedStyle::root_default()` with default preferences.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap()
}

/// The CODE of a source file: comments blanked by the one lexer (`xtask::walk`),
/// so a needle in a comment never counts.
fn read(rel: &str) -> String {
    let text = std::fs::read_to_string(crates().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    xtask::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The body of `fn name(` in `src` (brace-matched), or `None`.
fn fn_body<'a>(src: &'a str, name: &str) -> Option<&'a str> {
    let at = src.find(&format!("fn {name}("))?;
    let open = at + src[at..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&src[open..open + i + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_reading_scale_has_one_reader_in_the_widget_crate() {
    let mut files = Vec::new();
    rust_files(&crates().join("openapp-widgets/src"), &mut files);
    files.retain(|file| !crate::rda_source::is_test_only_module(file));
    files.sort();
    let mut reads = Vec::new();
    for file in &files {
        let src = std::fs::read_to_string(file).unwrap();
        for (n, line) in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            if line.contains(".text_scale") {
                let rel = file.strip_prefix(crates()).unwrap().display().to_string();
                reads.push(format!("{rel}:{} {}", n + 1, line.trim()));
            }
        }
    }
    let typography = read("openapp-widgets/src/typography.rs");
    let in_reader = fn_body(&typography, "content_scale")
        .is_some_and(|b| b.lines().any(|l| l.contains(".text_scale")));
    assert!(
        reads.len() == 1 && in_reader,
        "w5-188 — `text_scale` must be read ONCE in openapp-widgets/src, in `typography::content_scale()` \
         (found {} read(s){}):\n  {}",
        reads.len(),
        if in_reader { "" } else { "; `fn content_scale` reads none" },
        reads.join("\n  ")
    );
}

#[test]
fn a_runs_own_size_takes_the_content_scale_in_the_two_folds() {
    let layout = read("openapp-text/src/layout.rs");
    let mut findings = Vec::new();
    for fold in ["run_effective_size", "resolved_over_base"] {
        match fn_body(&layout, fold) {
            None => findings.push(format!("openapp-text/src/layout.rs: `fn {fold}` is gone")),
            // Both folds call the ONE own_size helper, which must apply the
            // factor to the model override.
            Some(body) if !body.lines().any(|l| l.contains("base.own_size(style.size)")) => {
                findings.push(format!("openapp-text/src/layout.rs `fn {fold}`: a run's own size does not take `content_scale`"))
            }
            Some(_) => {}
        }
    }
    let style = read("openapp-text/src/style.rs");
    let helper = fn_body(&style, "own_size").unwrap_or("");
    if !(helper.lines().any(|l| l.contains("self.content_scale"))
        && helper.lines().any(|l| l.contains("s * scale")))
    {
        findings.push(
            "openapp-text/src/style.rs: own_size does not scale the model override".to_string(),
        );
    }
    if !style.lines().any(|l| l.contains("pub content_scale: f32")) {
        findings.push(
            "openapp-text/src/style.rs: `TextStyle` declares no `pub content_scale: f32`"
                .to_string(),
        );
    }
    assert!(
        findings.is_empty(),
        "w5-188 — one run fold:\n  {}",
        findings.join("\n  ")
    );
}

#[test]
fn code_areas_family_is_the_live_cascades() {
    let mut findings = Vec::new();
    let tokens = read("openapp-style/src/theme_tokens.rs");
    let declared = tokens
        .lines()
        .any(|l| l.trim_start().starts_with("code_font_family: String"));
    let file_key = tokens
        .lines()
        .any(|l| l.contains(r#"toml: "font" . "code""#));
    if !(declared && file_key) {
        findings.push(format!(
            "openapp-style/src/theme_tokens.rs: no `code_font_family` token (declared: {declared}, theme file `font.code`: {file_key})"
        ));
    }
    let code_area = read("openapp-widgets/src/code_area.rs");
    // Pin the resolver that consumes the live cascade.
    match fn_body(&code_area, "resolve_family") {
        None => findings
            .push("openapp-widgets/src/code_area.rs: `fn resolve_family` is gone".to_string()),
        Some(body) => {
            if !body
                .lines()
                .any(|l| l.contains("self.app_theme.borrow().code_font_family"))
            {
                findings.push("openapp-widgets/src/code_area.rs: resolve_family does not consume the painting theme code_font_family".to_string());
            }
            for needle in [
                "ComputedStyle::root_default()",
                "AccessibilityPreferences::default()",
            ] {
                if body.lines().any(|l| l.contains(needle)) {
                    findings.push(format!("openapp-widgets/src/code_area.rs `fn resolve_family` resolves against `{needle}`"));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "w5-188 — CodeArea's family is the live cascade's:\n  {}",
        findings.join("\n  ")
    );
}
