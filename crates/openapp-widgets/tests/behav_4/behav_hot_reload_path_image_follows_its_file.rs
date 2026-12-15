//! Tier 1c — under `hot-reload`, an `ImageWidget` whose source is a file
//! PATH follows that file: a save re-decodes it and the unsized widget takes
//! the new native size, with no app code. RED while a `Path` source is read
//! once at construction (the widget keeps the old size forever).
//! PR #230: a named `AppAsset` with a development file rides the same `Path`
//! watcher in debug builds (second arm, beside the original `Path` witness).

use crate::common::on_main;
use openapp_geo::Size;
use openapp_layout::AlignItems;
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::{AppAsset, ImageSource};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, ImageWidget};
use std::path::Path;
use std::time::{Duration, Instant};

const VIEW: Size = Size {
    width: 240.0,
    height: 200.0,
};
/// Far above the 100 ms debounce window: a gate runs on a loaded host.
const BUDGET: Duration = Duration::from_secs(10);
/// How often an unapplied file is written again (a lost FS event is re-issued).
const REWRITE_EVERY: Duration = Duration::from_secs(1);

fn image_size(rt: &Runtime) -> Size {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| {
            rt.arena()
                .get(*id)
                .is_some_and(|w| w.type_name() == "Image")
        })
        .expect("mounted image")
        .1
        .size
}

#[test]
fn an_unsized_path_image_takes_the_size_of_the_saved_file() {
    on_main(|| follow_saved_file(|path| ImageSource::Path(path.to_path_buf())));
}

#[cfg(debug_assertions)]
#[test]
fn an_app_asset_image_follows_its_development_file() {
    on_main(|| {
        follow_saved_file(|path| {
            // AppAsset delegates to the existing Path watcher; no asset-specific
            // reload engine is needed. This test-only static path lives for the process.
            let development_path = Box::leak(path.to_str().unwrap().to_owned().into_boxed_str());
            let source =
                AppAsset::new("fixture.picture", b"", Some(development_path)).image_source();
            assert!(
                matches!(source, ImageSource::Path(_)),
                "debug builds source the file"
            );
            source
        })
    });
}

/// Mount an unsized image over `source(file)` and save a new size to the file.
fn follow_saved_file(source: impl FnOnce(&Path) -> ImageSource) {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let path = temp.path().join("picture.png");
    std::fs::write(&path, sample_png_bytes(20, 10, [255, 0, 0, 255])).expect("initial png");

    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let source = source(&path);
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        // Start-aligned, so the unsized image keeps its native size.
        Box::new(
            column()
                .width(240.0)
                .height(200.0)
                .align(AlignItems::Start)
                .child(ImageWidget::new(source)),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt.layout(VIEW);
    let first = image_size(&rt);
    assert!(
        (first.width - 20.0).abs() < 0.1 && (first.height - 10.0).abs() < 0.1,
        "fixture: the unsized image starts at the file's native 20x10, got {first:?}"
    );

    let saved = sample_png_bytes(40, 30, [0, 0, 255, 255]);
    std::fs::write(&path, &saved).expect("save");
    let start = Instant::now();
    let mut last_write = start;
    loop {
        let _ = openapp_async::pump_pending_reloads();
        SignalRuntime::flush();
        rt.layout(VIEW);
        let now = image_size(&rt);
        if (now.width - 40.0).abs() < 0.1 && (now.height - 30.0).abs() < 0.1 {
            break;
        }
        assert!(
            start.elapsed() < BUDGET,
            "the saved 40x30 file never reached the widget (still {now:?}) — a Path \
             source must follow its file under hot-reload"
        );
        if last_write.elapsed() >= REWRITE_EVERY {
            std::fs::write(&path, &saved).expect("rewrite");
            last_write = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
