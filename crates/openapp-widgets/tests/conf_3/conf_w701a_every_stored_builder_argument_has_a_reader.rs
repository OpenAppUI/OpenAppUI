//! Card `w7-01` stage a (RED-first) — every stored builder argument has a
//! reader.
//!
//! A public builder that stores a value nothing reads is an API that does
//! nothing: `Toast::action(label)` (w5-161), `WizardPage::new(title, ..)`
//! (w5-163) and the unconsumed drag preview were found one at a time. The census
//! (support/w701a_builder_reader_census.rs) walks every `pub fn x(mut self, ..)
//! -> Self` builder of openapp-widgets and openapp-widget, takes each field it
//! writes, and asks the crate's surface — the paint, layout, hit-test, event,
//! publish and lowering paths, derived from the source — for a read. Every
//! unread store is red by `file:line`, with the builder's name.
//!
//! Two arms, so the sites inside the files the Codex batches 7 / 8 own stay red
//! on their own until those batches land (the coordinator's keep-out; closer
//! w7-01). The full census — every store with its reader — is written to
//! `target/style-axes-evidence/w7-01a/census.txt` on every run; the control
//! arm (`conf_w701a_census_control`) pins what the census must find.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use super::w701a_builder_reader_census as census;

/// The files Codex batch 7 / batch 8 edit; their findings close after those
/// batches land (w7-01).
pub(super) const BATCH_FILES: &[&str] = &[
    "crates/openapp-widget/src/app.rs",
    "crates/openapp-widget/src/arena.rs",
    "crates/openapp-widget/src/build_arena.rs",
    "crates/openapp-widget/src/mount.rs",
    "crates/openapp-widget/src/mounted_deadline.rs",
    "crates/openapp-widget/src/native_overlay.rs",
    "crates/openapp-widget/src/runtime.rs",
    "crates/openapp-widget/src/scrollbar_autohide.rs",
    "crates/openapp-widget/src/timer.rs",
    "crates/openapp-widget/src/lib.rs",
    "crates/openapp-widget/src/parts.rs",
    "crates/openapp-widget/src/reactive.rs",
    "crates/openapp-widgets/src/badge.rs",
    "crates/openapp-widgets/src/breadcrumb.rs",
    "crates/openapp-widgets/src/calendar_view.rs",
    "crates/openapp-widgets/src/code_area.rs",
    "crates/openapp-widgets/src/find_bar.rs",
    "crates/openapp-widgets/src/number/mod.rs",
    "crates/openapp-widgets/src/rich_doc_area.rs",
    "crates/openapp-widgets/src/splitter.rs",
    "crates/openapp-widgets/src/time_picker.rs",
    "crates/openapp-widgets/src/toast.rs",
    "crates/openapp-widgets/src/tooltip.rs",
    "crates/openapp-widgets/src/tree/widget.rs",
    "crates/openapp-widgets/src/form.rs",
    "crates/openapp-widgets/src/form_dialog.rs",
    "crates/openapp-widgets/src/labeled.rs",
    "crates/openapp-widgets/src/split_button.rs",
];

fn census_with_evidence() -> census::Census {
    let run = census::run();
    let mut text = format!(
        "w7-01a census: {} builders, {} stores, {} of {} fns on the surface, {} unread\n",
        run.builders,
        run.stores.len(),
        run.surface_fns,
        run.fns,
        run.unread().len()
    );
    for (store, reader) in &run.stores {
        let by = reader
            .as_ref()
            .map_or_else(|| "UNREAD".to_string(), census::Reader::display);
        text.push_str(&format!("{} <- {by}\n", store.display()));
    }
    let dir = census::root().join("target/style-axes-evidence/w7-01a");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("census.txt"), text).unwrap();
    run
}

fn assert_read(batch: bool) {
    let run = census_with_evidence();
    assert!(
        run.builders > 300 && run.stores.len() > 300,
        "precondition: the census sees the builders ({} builders, {} stores)",
        run.builders,
        run.stores.len()
    );
    let unread: Vec<String> = run
        .unread()
        .into_iter()
        .filter(|s| BATCH_FILES.contains(&s.file.as_str()) == batch)
        .map(census::Store::display)
        .collect();
    assert!(unread.is_empty(),
        "{} stored builder argument(s) nothing reads — no paint, layout, hit-test, event, publish or lowering path of the crate reads the field (w7-01: one reader per stored argument, or the door goes):\n{}",
        unread.len(), unread.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=w7-01a — every field a public `mut self` builder of openapp-widgets / openapp-widget writes, outside the batch-7/8 files, is read by the crate's surface (paint / layout / hit-test / event / publish / lowering, reachable from a trait impl or a consuming lowering), or is app-read (a pub getter), or its declared type is a lifetime anchor (EffectHandle / Subscription, Option / Vec of one); precondition: the census sees > 300 builders
#[test]
fn every_stored_builder_argument_has_a_reader() {
    assert_read(false);
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=w7-01a — the same census over the files Codex batches 7 / 8 edit; closes with w7-01 after those batches land
#[test]
fn every_stored_builder_argument_in_the_batch_files_has_a_reader() {
    assert_read(true);
}
