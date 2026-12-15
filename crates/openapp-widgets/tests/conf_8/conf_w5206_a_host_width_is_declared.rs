//! **An item host's width is a DECLARED fact** (card `w5-206`).
//!
//! A list (VirtualList, ListView) and a table (TableView) reported a
//! max-content width of 0 (`input.width.unwrap_or(0.0)`). So alone in a
//! HUGGING parent they collapsed: the w3-12 sweep's zero fixpoint, five rows
//! with their ItemRow / TableRowCells rows.
//!
//! The rule: the max-content width comes from the host's declared width
//! policy, never from its mounted rows (w6-05b2a's limit):
//! - a list's `item_width(..)`;
//! - a table's column policy (Fixed, Auto, Flex at the resize floor, resized).
//!
//! A list with none declared is an honest FILL (0), and a debug diagnostic
//! reports it when a hugging parent leaves it 0 wide (the behavioural legs:
//! `behav_w5206_a_host_width_is_declared`).
//!
//! Source presence (AP#15), comments dropped:
//! 1. No host's `measure_context` reports a hard `unwrap_or(0.0)` width.
//! 2. `item_width` is declared on VirtualList and on ListView.
//! 3. The hosts' `measure_context` bodies read no rows (no `rows`, `ItemRows`,
//!    `children`, `bounds`).
//!
//! RED before the card (sniff a53d436855): arm 1 (VirtualList, TableView) and
//! arm 2.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

fn src(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The code (comments dropped) of the FIRST `fn measure_context(` body in
/// `text` — brace-balanced from its signature.
fn measure_body(text: &str) -> Option<String> {
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let start = code.find("fn measure_context(")?;
    let open = start + code[start..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(code[open..open + i + 1].to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

const HOSTS: [&str; 3] = ["virtual_list/widget.rs", "list_view.rs", "table_view.rs"];

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=conformance; mechanism=source presence over the item hosts' measure_context bodies (virtual_list/widget.rs, list_view.rs, table_view.rs; comments dropped): no `unwrap_or(0.0)` width — the max-content width is the declared policy
#[test]
fn no_item_host_reports_a_hard_zero_max_content_width() {
    let mut findings = Vec::new();
    for host in HOSTS {
        let Some(body) = measure_body(&src(host)) else {
            findings.push(format!("{host}: no `fn measure_context(` body found"));
            continue;
        };
        // The measured width falls back to a hard 0 (the input width's
        // fallback) — not a declared value that happens to default to 0.
        if body.contains("width: width.unwrap_or(0.0)")
            || body.contains("input.width.unwrap_or(0.0)")
        {
            findings.push(format!("{host}: measure_context reports `width.unwrap_or(0.0)` — a 0 max-content width, not the declared policy"));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-206] {} item host(s) have no declared width:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=conformance; mechanism=source presence: `pub fn item_width(` on VirtualList (virtual_list/widget.rs) and ListView (list_view.rs), and the table's preferred width is the shared column arithmetic (`fn table_preferred_width(` in table_view.rs, read by its measure_context)
#[test]
fn every_item_host_declares_its_width_policy() {
    let mut findings = Vec::new();
    for host in ["virtual_list/widget.rs", "list_view.rs"] {
        if !src(host).contains("pub fn item_width(") {
            findings.push(format!("{host}: no `item_width(..)` declaration"));
        }
    }
    let table = src("table_view.rs");
    if !table.contains("fn table_preferred_width") {
        findings.push(
            "table_view.rs: no `table_preferred_width` (the column policy as the table's width)"
                .to_owned(),
        );
    }
    if !measure_body(&table).is_some_and(|b| b.contains("table_preferred_width(")) {
        findings.push(
            "table_view.rs: measure_context does not read `table_preferred_width`".to_owned(),
        );
    }
    assert!(
        findings.is_empty(),
        "[w5-206] {} missing width declarations:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=conformance; mechanism=source presence: the item hosts' measure_context bodies read no mounted rows / children / bounds (`rows`, `ItemRows`, `children(`, `bounds`) — a host never sizes itself from its rows (w6-05b2a)
#[test]
fn no_item_host_measures_its_width_from_its_rows() {
    let mut findings = Vec::new();
    for host in HOSTS {
        let Some(body) = measure_body(&src(host)) else {
            continue;
        };
        for needle in ["self.rows", "ItemRows", "children(", "bounds"] {
            if body.contains(needle) {
                findings.push(format!("{host}: measure_context reads `{needle}`"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-206] {} host measure(s) read their rows:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=conformance; mechanism=CONTROL — the body reader drops comments and balances braces
#[test]
fn the_measure_reader_balances_braces_and_drops_comments() {
    let text = "fn a() {}\n    fn measure_context(&self) -> X { // width: width.unwrap_or(0.0)\n  if x { y } else { z }\n}\nfn b() { width: width.unwrap_or(0.0) }";
    let body = measure_body(text).unwrap();
    assert!(body.contains("if x { y } else { z }"));
    assert!(!body.contains("unwrap_or"), "{body}");
}
