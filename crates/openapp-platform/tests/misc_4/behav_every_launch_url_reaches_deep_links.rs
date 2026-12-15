//! A URL in the launch arguments reaches the app's deep-link stream whether or
//! not this process registered its scheme.
//!
//! An app registers its URL scheme with the OS at install time (an installer,
//! a `.desktop` file, a Flatpak manifest). The OS then starts the app with the
//! URL in argv. The launch scanner used to deliver such a URL only when the
//! scheme sat in an in-process allowlist that only a successful
//! `register_scheme` call filled, so on Windows and Linux an app that did not
//! call `register_scheme` in the same run (and every Flatpak or Snap app, where
//! that call always fails) dropped its own links without a trace. macOS hands
//! the URL over without any such filter.
//!
//! The contract pinned here is the one every host shares: every non-`file:` URL
//! in the launch arguments is delivered once on the deep-link stream, and the
//! app filters by scheme. A `file:` URL stays a document.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_platform::launch_routes::{bind_deep_links, bind_opened_documents, push_launch_args};
use openapp_signals::{Event, SignalRuntime};
use url::Url;

fn reset_routes() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
        .expect("register reset owners");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset launch routes");
}

#[test]
fn a_launch_url_with_a_scheme_never_registered_in_process_is_delivered() {
    openapp_test_worker::on_main(|| {
        reset_routes();
        let links: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
        let docs: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
        let deep_links = Event::new();
        let sink = Rc::clone(&links);
        let _links = deep_links.subscribe(move |url: &Url| sink.borrow_mut().push(url.clone()));
        let documents = Event::new();
        let sink = Rc::clone(&docs);
        let _docs =
            documents.subscribe(move |paths: &Vec<PathBuf>| sink.borrow_mut().push(paths.clone()));
        bind_deep_links(deep_links);
        bind_opened_documents(documents);

        // No register_scheme ran in this process for either scheme.
        push_launch_args([
            "app",
            "--verbose",
            "witness-installed-scheme://note/1",
            "https://example.org/page",
        ]);
        SignalRuntime::flush();

        assert_eq!(
            links.borrow().iter().map(Url::as_str).collect::<Vec<_>>(),
            vec![
                "witness-installed-scheme://note/1",
                "https://example.org/page"
            ],
            "every launch URL reaches deep_links in argv order; the app filters by scheme"
        );
        assert!(
            docs.borrow().is_empty(),
            "a URL is never delivered as a document"
        );
        reset_routes();
    });
}
