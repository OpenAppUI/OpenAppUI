//! A reloaded URL image shows the reload, whatever order the fetches finish in.
//!
//! `url_image_invalidate` (and an evict followed by a new request) starts a
//! fetch while an older one for the same URL may still be running. The older
//! one can finish last. Its picture is the one the app asked to replace.

#![forbid(unsafe_code)]

use super::behav_w311_image_source::deliveries;
use crate::common::on_main;
use openapp_paint::ImageSource;
use openapp_widgets::{url_image_evict, url_image_invalidate, url_image_state, UrlImageState};
use std::path::Path;

fn write(path: &Path, side: u32) {
    std::fs::write(
        path,
        openapp_paint::test_support::fixtures::sample_png_bytes(side, side, [30, 150, 220, 255]),
    )
    .unwrap();
}

/// The width of the picture `source` shows, `None` when it shows none.
fn shown(source: &ImageSource) -> Option<u32> {
    match url_image_state(source) {
        UrlImageState::Ready(image) => Some(image.width()),
        _ => None,
    }
}

/// Start a fetch, `restart` it, finish the newer one on a 20px picture and then
/// the older one on `older` (`None`: it fails), and return what is shown.
fn after_a_late_older_fetch(
    restart: fn(&ImageSource),
    older: Option<u32>,
) -> (Option<u32>, Option<u32>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("avatar.png");
    write(&path, 10);
    let source = ImageSource::file_url(&path).unwrap();
    let jobs = deliveries();
    openapp_async::install_spawner(jobs.clone());
    let _ = url_image_state(&source);
    restart(&source);
    write(&path, 20);
    jobs.deliver(1);
    let newer = shown(&source);
    match older {
        Some(side) => write(&path, side),
        None => std::fs::remove_file(&path).unwrap(),
    }
    jobs.deliver(0);
    let last = shown(&source);
    url_image_evict(&source);
    (newer, last)
}

fn evict_and_ask_again(source: &ImageSource) {
    url_image_evict(source);
    let _ = url_image_state(source);
}

#[test]
fn an_older_picture_does_not_replace_the_reloaded_one() {
    on_main(|| {
        assert_eq!(
            after_a_late_older_fetch(url_image_invalidate, Some(10)),
            (Some(20), Some(20))
        );
        assert_eq!(
            after_a_late_older_fetch(evict_and_ask_again, Some(10)),
            (Some(20), Some(20))
        );
    });
}

#[test]
fn an_older_failure_does_not_replace_the_reloaded_picture() {
    on_main(|| {
        assert_eq!(
            after_a_late_older_fetch(url_image_invalidate, None),
            (Some(20), Some(20))
        );
    });
}
