//! The model layer's public surface names nothing an app cannot reach, and
//! carries nothing an app cannot use.
//!
//! The observable is the rendered public-API baseline `api/openapp.txt`
//! (`cargo xtask api-baseline --write`), the one record of what `openapp::`
//! resolves, plus the source of the item where the baseline cannot show the
//! defect. Each test names the exact lines a fix must produce.
//!
//! - **Selection bounds.** `Selection::shift_click` and
//!   `Selection::retain_present` are bounded on `KeyOrder` / `Presence`, and
//!   `OrderSnapshot::shared` takes an `Arc<dyn KeyOrder<K> + ..>`. The bound
//!   traits must have an `openapp::` path, so app code can spell the bound and
//!   the shared order's type.
//! - **`SubscriptionId`.** Nothing took or returned it; it was a public type
//!   with no use. It is gone from the surface and from the crate.
//! - **`GridModel`.** The trait carried only `type Cell`: no read, so no
//!   third-party model could back a grid view. `SparseGridModel` is the grid
//!   model; the method-less trait is gone.
//! - **`ColumnSpec::sortable`.** The flag was written and never read. The
//!   table view reads it: a click on a sortable column's header writes the
//!   table's sort (`TableView::sort`), which the app applies to its model.
//!   The behavioural arms live with the table view's tests
//!   (`behav_table_view_header_click_sorts`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn repo_file(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn baseline() -> String {
    repo_file("api/openapp.txt")
}

/// The baseline lines of `item` (the item path followed by `: `).
fn lines_of<'a>(api: &'a str, item: &str) -> Vec<&'a str> {
    let prefix = format!("{item}: ");
    api.lines()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

fn assert_clean(findings: Vec<String>) {
    assert!(
        findings.is_empty(),
        "public surface findings:\n  {}",
        findings.join("\n  ")
    );
}

#[test]
fn selection_bounds_name_traits_the_umbrella_exports() {
    let api = baseline();
    let mut findings = Vec::new();
    // The `(canonical ..)` note names the defining path, and the seal
    // supertrait (`selection::sealed::`) is unnameable on purpose: neither is
    // a path a signature asks the app to spell.
    let foreign: Vec<&str> = api
        .lines()
        .filter(|line| {
            let line = line.split(" (canonical ").next().unwrap_or(line);
            line.replace("openapp_model::selection::sealed::", "")
                .contains("openapp_model::selection::")
        })
        .collect();
    if !foreign.is_empty() {
        findings.push(format!(
            "{} baseline line(s) name a selection trait by its crate path, which app code \
             cannot spell: {foreign:?}",
            foreign.len()
        ));
    }
    for item in ["openapp::KeyOrder", "openapp::Presence"] {
        if !lines_of(&api, item)
            .iter()
            .any(|line| line.contains("trait"))
        {
            findings.push(format!("`{item}` is not on the umbrella as a trait"));
        }
    }
    let shared = lines_of(&api, "openapp::OrderSnapshot::shared");
    if !shared
        .iter()
        .any(|line| line.contains("dyn openapp::KeyOrder<K>"))
    {
        findings.push(format!(
            "`OrderSnapshot::shared` must take an order app code can spell \
             (`Arc<dyn openapp::KeyOrder<K> + ..>`), got {shared:?}"
        ));
    }
    assert_clean(findings);
}

#[test]
fn subscription_id_is_not_public_api() {
    let api = baseline();
    let mut findings = Vec::new();
    let lines: Vec<&str> = api
        .lines()
        .filter(|line| line.contains("SubscriptionId"))
        .collect();
    if !lines.is_empty() {
        findings.push(format!(
            "the baseline still names `SubscriptionId`: {lines:?}"
        ));
    }
    let source = repo_file("crates/openapp-model/src/subscription.rs");
    if source.contains("pub struct SubscriptionId") {
        findings.push(
            "`openapp_model::SubscriptionId` is still a public type that nothing takes or returns"
                .to_string(),
        );
    }
    assert_clean(findings);
}

#[test]
fn grid_model_is_not_a_method_less_trait() {
    let api = baseline();
    let mut findings = Vec::new();
    let lines = lines_of(&api, "openapp::GridModel");
    if !lines.is_empty() {
        findings.push(format!(
            "`openapp::GridModel` is still public with no read for an implementer to give: {lines:?}"
        ));
    }
    let source = repo_file("crates/openapp-model/src/grid.rs");
    if source.contains("pub trait GridModel") {
        findings.push("`openapp_model::GridModel` is still declared".to_string());
    }
    assert_clean(findings);
}

#[test]
fn column_sortable_is_read_by_the_table_view() {
    let api = baseline();
    let mut findings = Vec::new();
    let view = repo_file("crates/openapp-widgets/src/table_view.rs");
    if !view.contains(".sortable") {
        findings.push("no `TableView` code reads `ColumnSpec::sortable`".to_string());
    }
    for (item, contains) in [
        (
            "openapp::TableView::sort",
            "SignalBinding<option::Option<openapp::ColumnSort<",
        ),
        (
            "openapp::TableView::sort_signal",
            "ReadSignal<option::Option<openapp::ColumnSort<",
        ),
        ("openapp::ColumnSort", "struct"),
        ("openapp::SortOrder", "enum"),
    ] {
        if !lines_of(&api, item)
            .iter()
            .any(|line| line.contains(contains))
        {
            findings.push(format!(
                "`{item}` has no baseline line containing `{contains}`"
            ));
        }
    }
    assert_clean(findings);
}
