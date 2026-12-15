//! Editor door shapes (source presence): the document editor addresses
//! tables and blocks by `BlockId`, names its two font-size tiers, reads text
//! in one shape and binds its page view reactively; CodeArea's Tab arm guards
//! Ctrl directly; and every text-family editor resolves its caret, selection
//! and find inks (CodeArea its gutter, RichDocArea its rule and embed
//! placeholder) through kind-typed parts.
//!
//! Each arm reads production source (comments blanked, inline
//! `#[cfg(test)] mod` bodies blanked, whitespace collapsed so a rustfmt line
//! break never hides a signature), reports every offender and is GREEN only at
//! zero. No allow list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let p = crates_dir().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// Production lines of `src` (comments blanked; inline `#[cfg(test)] mod`
/// bodies blanked), line-aligned.
fn production_lines(src: &str) -> Vec<String> {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let mut prod: Vec<String> = lexed
        .without_comments()
        .split('\n')
        .map(str::to_owned)
        .collect();
    let code: Vec<String> = lexed.code().split('\n').map(str::to_owned).collect();
    let mut i = 0;
    while i < code.len() {
        let attr = code[i].trim_start().starts_with("#[cfg(test)]");
        let opens_mod = |l: &str| {
            let t = l
                .trim_start()
                .trim_start_matches("#[cfg(test)]")
                .trim_start();
            (t.starts_with("mod ") || t.starts_with("pub mod ") || t.starts_with("pub(crate) mod "))
                && (t.contains('{') || t.ends_with(';'))
        };
        if attr && (opens_mod(&code[i]) || code.get(i + 1).is_some_and(|n| opens_mod(n))) {
            let (mut depth, mut opened, mut j) = (0i32, false, i);
            while j < code.len() {
                for c in code[j].chars() {
                    if c == '{' {
                        depth += 1;
                        opened = true;
                    } else if c == '}' {
                        depth -= 1;
                    }
                }
                let ends_decl = !opened && code[j].trim_end().ends_with(';') && j > i;
                prod[j].clear();
                if (opened && depth <= 0) || ends_decl {
                    break;
                }
                j += 1;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    prod
}

/// The production text of `rel` with every whitespace run collapsed to one
/// space, so a signature split by rustfmt reads as one line.
fn flat(rel: &str) -> String {
    production_lines(&read(rel))
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The body (signature through the matching brace) of the first item whose
/// flattened production text starts with `head`.
fn body_after(text: &str, head: &str) -> Option<String> {
    let at = text.find(head)?;
    let (mut depth, mut opened) = (0i32, false);
    let mut out = String::new();
    for c in text[at..].chars() {
        out.push(c);
        if c == '{' {
            depth += 1;
            opened = true;
        } else if c == '}' {
            depth -= 1;
            if opened && depth <= 0 {
                break;
            }
        }
    }
    Some(out)
}

const RDA: &str = "openapp-widgets/src/rich_doc_area.rs";
const RDA_HANDLE: &str = "openapp-widgets/src/rich_doc_area/handle.rs";
const RDA_AX: &str = "openapp-widgets/src/rich_doc_area/accessibility.rs";
const RDA_BUILDERS: &str = "openapp-widgets/src/rich_doc_area/builders.rs";
const RDA_QUERY: &str = "openapp-widgets/src/rich_doc_area/query.rs";
const RDA_CONTENT: &str = "openapp-widgets/src/rich_doc_area/content.rs";
const CODE_AREA: &str = "openapp-widgets/src/code_area.rs";

fn report(arm: &str, findings: &[String]) {
    assert!(
        findings.is_empty(),
        "{arm}: {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

/// The table-insert affordance, the table accessibility read and block
/// selection take the stable `BlockId` every other table door takes; an index
/// goes stale after an insert above.
#[test]
fn rich_doc_table_and_block_doors_take_block_ids() {
    let mut findings = Vec::new();
    let rda = flat(RDA);
    match body_after(&rda, "pub enum DocTableInsert {") {
        Some(body) => {
            let block_id_fields = body.matches("table: BlockId").count();
            if block_id_fields != 2 {
                findings.push(format!(
                    "{RDA}: `DocTableInsert` carries `table: BlockId` in {block_id_fields} of its 2 variants"
                ));
            }
            if body.contains("table: usize") {
                findings.push(format!(
                    "{RDA}: `DocTableInsert` still carries a block index (`table: usize`)"
                ));
            }
        }
        None => findings.push(format!("{RDA}: `pub enum DocTableInsert` not found")),
    }
    if !rda.contains("pub fn table(self) -> BlockId") {
        findings.push(format!(
            "{RDA}: `DocTableInsert::table` does not return `BlockId`"
        ));
    }
    let ax = flat(RDA_AX);
    if !ax.contains("pub fn table_accessibility(&self, block: BlockId)")
        && !ax.contains("pub fn table_accessibility(&self, table: BlockId)")
    {
        findings.push(format!(
            "{RDA_AX}: `table_accessibility` does not take a `BlockId`"
        ));
    }
    let handle = flat(RDA_HANDLE);
    if !handle.contains("pub fn select_block(&self, id: BlockId)") {
        findings.push(format!(
            "{RDA_HANDLE}: `select_block` does not take a `BlockId`"
        ));
    }
    report("block-id addressing", &findings);
}

/// One verb family, two tiers, each named: the paragraph tier is
/// `set_paragraph_font_size` / `step_paragraph_font_size` /
/// `CaretFormat::paragraph_font_size`; no unqualified name remains.
#[test]
fn rich_doc_font_size_doors_name_their_tier() {
    let mut findings = Vec::new();
    let handle = flat(RDA_HANDLE);
    for (gone, door) in [
        ("pub fn set_font_size(", "set_paragraph_font_size"),
        ("pub fn step_font_size(", "step_paragraph_font_size"),
    ] {
        if handle.contains(gone) {
            findings.push(format!(
                "{RDA_HANDLE}: unqualified `{gone}..)` remains (the paragraph tier is `{door}`)"
            ));
        }
        if !handle.contains(&format!("pub fn {door}(")) {
            findings.push(format!("{RDA_HANDLE}: `{door}` is missing"));
        }
    }
    let rda = flat(RDA);
    match body_after(&rda, "pub struct CaretFormat {") {
        Some(body) => {
            if body.contains("pub font_size:") {
                findings.push(format!(
                    "{RDA}: `CaretFormat::font_size` is unqualified (the paragraph tier is `paragraph_font_size`)"
                ));
            }
            for field in ["pub paragraph_font_size:", "pub run_font_size:"] {
                if !body.contains(field) {
                    findings.push(format!("{RDA}: `CaretFormat` lacks `{field}`"));
                }
            }
        }
        None => findings.push(format!("{RDA}: `pub struct CaretFormat` not found")),
    }
    report("font-size tier names", &findings);
}

/// The handle reads document text in one shape: the whole text and the
/// selection are both `TextView` snapshots.
#[test]
fn rich_doc_text_reads_share_one_shape() {
    let handle = flat(RDA_HANDLE);
    let mut findings = Vec::new();
    if !handle.contains("pub fn text(&self) -> openapp_text::TextView") {
        findings.push(format!("{RDA_HANDLE}: `text()` is not a `TextView`"));
    }
    if !handle.contains("pub fn selected_text(&self) -> Option<openapp_text::TextView>") {
        findings.push(format!(
            "{RDA_HANDLE}: `selected_text()` is not an `Option<TextView>`"
        ));
    }
    report("text read shape", &findings);
}

/// The paged / continuous presentation takes a reactive input like every other
/// presentation builder of the editor.
#[test]
fn rich_doc_paged_takes_a_reactive_input() {
    let builders = flat(RDA_BUILDERS);
    let mut findings = Vec::new();
    if !builders.contains("pub fn paged(self, paged: impl Into<MaybeSignal<bool>>) -> Self")
        && !builders.contains("pub fn paged(mut self, paged: impl Into<MaybeSignal<bool>>) -> Self")
    {
        findings.push(format!(
            "{RDA_BUILDERS}: `RichDocArea::paged` does not take `impl Into<MaybeSignal<bool>>`"
        ));
    }
    report("reactive paged", &findings);
}

/// Ctrl+Tab and Ctrl+Shift+Tab move focus out of an editor on every host:
/// CodeArea's Tab arm guards `modifiers.ctrl` directly instead of relying on
/// the accelerator class happening to include the physical Control key.
#[test]
fn code_area_tab_arm_guards_ctrl_directly() {
    let code = flat(CODE_AREA);
    let mut findings = Vec::new();
    match body_after(&code, "Key::Tab => {") {
        Some(body) => {
            if !body.contains("modifiers.ctrl") {
                findings.push(format!(
                    "{CODE_AREA}: the Tab arm has no direct `modifiers.ctrl` guard"
                ));
            }
        }
        None => findings.push(format!("{CODE_AREA}: no `Key::Tab =>` arm")),
    }
    report("Ctrl+Tab guard", &findings);
}

/// Every text-family editor offers the editor-ink part; CodeArea its gutter;
/// RichDocArea its rule and embed placeholder beside its outline and table
/// rule parts.
#[test]
fn text_family_editors_offer_their_ink_parts() {
    let mut findings = Vec::new();
    for (file, doors) in [
        (
            "openapp-widgets/src/text_field.rs",
            &["pub fn ink_style(mut self, style: EditorInkStyle)"][..],
        ),
        (
            "openapp-widgets/src/text_area.rs",
            &["pub fn ink_style(mut self, style: EditorInkStyle)"][..],
        ),
        (
            "openapp-widgets/src/rich_text_field.rs",
            &["pub fn ink_style(mut self, style: EditorInkStyle)"][..],
        ),
        (
            "openapp-widgets/src/rich_text_area.rs",
            &["pub fn ink_style(mut self, style: EditorInkStyle)"][..],
        ),
        (
            CODE_AREA,
            &[
                "pub fn ink_style(mut self, style: EditorInkStyle)",
                "pub fn gutter_style(mut self, style: GutterStyle)",
            ][..],
        ),
        (
            RDA_BUILDERS,
            &[
                "pub fn ink_style(mut self, style: EditorInkStyle)",
                "pub fn rule_style(mut self, style: HairlineStyle)",
                "pub fn embed_placeholder_style(mut self, style: FillStyle)",
            ][..],
        ),
    ] {
        let text = flat(file);
        for door in doors {
            if !text.contains(door) {
                findings.push(format!("{file}: `{door}` is missing"));
            }
        }
    }
    report("editor ink parts", &findings);
}

/// No editor paints its caret, selection or find colour straight from a
/// palette: the ONE resolution site of each palette-backed editor folds every
/// ink through its part, the document's rule and embed placeholder paint
/// through theirs, and the shared editor paint reads the theme helpers only
/// as the defaults of the editor-ink part.
#[test]
fn editor_inks_resolve_through_their_parts() {
    let mut findings = Vec::new();
    for (file, palette, parts) in [
        (
            CODE_AREA,
            "openapp_style::defaults::code_area(",
            &["ink_style", "gutter_style"][..],
        ),
        (
            RDA_QUERY,
            "openapp_style::defaults::rich_doc_area(",
            &["ink_style", "block_outline_style", "table_rule_style"][..],
        ),
    ] {
        let lines = production_lines(&read(file));
        let sites: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.contains(palette))
            .map(|(i, _)| i)
            .collect();
        if sites.is_empty() {
            findings.push(format!("{file}: no `{palette}..)` resolution site"));
        }
        for at in sites {
            // The resolution window: the palette read through the end of the
            // enclosing statement block (the next 40 production lines).
            let window = lines[at..lines.len().min(at + 40)].join("\n");
            for part in parts {
                if !window.contains(part) {
                    findings.push(format!(
                        "{file}:{}: the palette resolved here does not fold the `{part}` part",
                        at + 1
                    ));
                }
            }
        }
    }
    // The document's rule and embed placeholder paint through their parts.
    let content = flat(RDA_CONTENT);
    match body_after(&content, "BlockLayoutKind::Rule => {") {
        Some(body) => {
            for need in ["parts.rule.resolve_thickness(", "parts.rule.resolve_color("] {
                if !body.contains(need) {
                    findings.push(format!(
                        "{RDA_CONTENT}: the rule paint does not read `{need}..)`"
                    ));
                }
            }
        }
        None => findings.push(format!("{RDA_CONTENT}: no rule paint arm")),
    }
    if content
        .matches("Paint::Solid(th.embed_placeholder)")
        .count()
        > 0
    {
        findings.push(format!(
            "{RDA_CONTENT}: an embed placeholder paints the palette fill directly"
        ));
    }
    // The shared model-editor paint reads the theme helpers only as the
    // defaults of an editor-ink resolution.
    for file in [
        "openapp-widgets/src/editor/paint.rs",
        "openapp-widgets/src/editor/mod.rs",
    ] {
        let lines = production_lines(&read(file));
        for (i, line) in lines.iter().enumerate() {
            for helper in ["defaults::text_selection(", "defaults::find_highlight("] {
                if line.contains(helper) {
                    let around = lines[i.saturating_sub(3)..lines.len().min(i + 3)].join("\n");
                    if !around.contains(".resolve_selection(")
                        && !around.contains(".resolve_find_highlight(")
                    {
                        findings.push(format!(
                            "{file}:{}: paints `{helper}..)` straight from the theme, not through the editor-ink part",
                            i + 1
                        ));
                    }
                }
            }
        }
    }
    report("editor inks through parts", &findings);
}
