//! A `ColumnView` never changes the selection an app binds: the bound
//! `Selection` carries its own mode (`Selection::new(mode)`), the same rule as
//! `ListView`, `TableView` and `Tree`. A view builder that rewrites the bound
//! signal's mode depends on being called after `.selection(..)`.

use crate::public_baseline::declarations;

#[test]
fn no_view_builder_rewrites_the_bound_selection_mode() {
    let rewrite = declarations("openapp::ColumnView::selection_mode");
    assert!(
        rewrite.is_empty(),
        "ColumnView still rewrites the bound selection's mode: {rewrite:?}"
    );
}
