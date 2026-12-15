//! **A rich-document editor takes its document's undo depth.**
//!
//! `DocHistory::with_capacity` was public, but the editor built its history
//! with the fixed default depth and no builder reached it: an app could not
//! give a `RichDocArea` a shorter or longer Undo. The door is
//! `RichDocArea::undo_limit(steps)`: the document keeps its most recent
//! `steps` edits.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp::{rich_doc_area_shared, RichDocModel, SharedRichDocModel, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn ticks(harness: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = harness.tick();
    }
}

/// Mount an editor (with `limit`, when given), insert three rules through its
/// handle (one undo step each), then undo until Undo refuses. Returns how many
/// undos took effect and the block count before and after.
fn undo_steps(limit: Option<usize>) -> (usize, usize, usize) {
    install_defaults();
    let model = SharedRichDocModel::new(RichDocModel::new());
    let area = rich_doc_area_shared(model.clone());
    let area = match limit {
        Some(steps) => area.undo_limit(steps),
        None => area,
    };
    let handle = area.handle();
    let app = WidgetApp::new_once(move || WidgetApp::root(area));
    let mut harness = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
        .unpainted()
        .install(app);
    ticks(&mut harness, 3);
    let empty = model.borrow().block_count();
    for _ in 0..3 {
        assert!(
            handle.insert_rule().is_some(),
            "fixture: the handle inserts a rule"
        );
        ticks(&mut harness, 1);
    }
    let full = model.borrow().block_count();
    assert!(
        full >= empty + 3,
        "fixture: three rules were inserted ({empty} -> {full} blocks)"
    );
    let mut undone = 0;
    while undone < 10 && handle.undo() {
        undone += 1;
        ticks(&mut harness, 1);
    }
    (undone, full, model.borrow().block_count())
}

#[test]
fn the_default_editor_undoes_every_recent_edit() {
    on_main(|| {
        let (undone, _, _) = undo_steps(None);
        assert_eq!(
            undone, 3,
            "control: with the default depth all three inserts undo"
        );
    });
}

#[test]
fn an_undo_limit_keeps_only_the_most_recent_edits() {
    on_main(|| {
        let (undone, full, after) = undo_steps(Some(2));
        assert_eq!(
            undone, 2,
            "undo_limit(2) keeps two steps; the oldest insert stays"
        );
        assert!(
            after < full,
            "the two recent inserts were undone ({full} -> {after} blocks)"
        );
    });
}
