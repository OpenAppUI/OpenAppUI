#![cfg(feature = "ui-testing")]
//! The `ui-testing` feature end to end: the public harness mounts an
//! application, drives it by role, and reads the result back from both the
//! application's own state and the accessibility tree it dumps.
use openapp::{
    prelude::*,
    testing::{role, run, Ui},
    AxRole,
};

#[test]
fn the_public_harness_mounts_drives_and_reads_back_an_application() {
    run(|| {
        let model = Signal::new((String::new(), 7));
        let query = model.project(|v| v.0.clone(), |v, x| v.0 = x);
        let app = WidgetApp::new(move || WidgetApp::root(search_field(query.clone()).width(300.0)));
        let mut ui = Ui::new(
            app,
            Size {
                width: 500.0,
                height: 300.0,
            },
        );
        ui.click(role(AxRole::SearchField));
        ui.type_text("needle");
        ui.settle();
        assert_eq!(model.peek(), ("needle".to_owned(), 7));
        let tree = ui.tree();
        assert!(
            tree.find("needle").is_some(),
            "the dumped tree carries the typed value:\n{tree}"
        );
    });
}
