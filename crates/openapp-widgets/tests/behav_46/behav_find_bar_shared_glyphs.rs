//! ===========================================================================
//! **The find bar draws its glyphs from the shared, parse-once resource.**
//! ===========================================================================
//!
//! Card `icon-intent` (item B). The find bar's field glyphs (magnifier, swap)
//! were built with `openapp_icons::owned_icon(g).tint(c)` inside `paint`: a
//! fresh SVG parse on EVERY paint, and a fresh raster cache that died with it.
//! They now come from `openapp_icons::shared_icon(g)` — the per-thread, parse-once
//! `Rc` every other consumer shares — coloured through the ladder with
//! `IconInk { own: Some(chrome ink) }`.
//!
//! Observable: the shared resource's own raster cache. A find bar that paints
//! through it leaves a raster there on the first paint, and a second paint at
//! the same size is a cache HIT (no new raster). A find bar that parses its own
//! copy leaves the shared cache empty.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_icons::OpenIcon;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Key, Modifiers, WindowConfig, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::text;

use crate::common::on_main;

const VIEW: Size = Size {
    width: 480.0,
    height: 240.0,
};

#[test]
fn find_bar_glyphs_rasterize_through_the_shared_resource() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut app = WidgetApp::new(|| WidgetApp::root(text("haystack")))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let shared = openapp_icons::shared_icon(OpenIcon::Search);
        assert_eq!(
            shared.raster_cache_len_for_test(),
            0,
            "precondition: nothing has painted the shared magnifier yet"
        );

        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let first = shared.raster_cache_len_for_test();
        assert!(
            first >= 1,
            "the open find bar painted its magnifier WITHOUT the shared resource \
             (its raster cache is empty): it parsed a private copy of the SVG"
        );

        // A second paint of the same glyph at the same size is a cache hit.
        h.type_str("hay");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            shared.raster_cache_len_for_test(),
            first,
            "a repaint at the same size minted a new raster instead of hitting \
             the shared one"
        );
    });
}
