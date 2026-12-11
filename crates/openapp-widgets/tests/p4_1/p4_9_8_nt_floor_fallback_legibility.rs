//! **P4.9.8 (nt-floor-1) — the `.no_theme()` FALLBACK_* legibility floor
//! (rendered-pixel witness).**
//!
//! Phase 4.3 TC.2 keeps 7 `FALLBACK_*` literals live as "the legibility
//! floor", with the rationale that a `.no_theme()` window must still
//! render legibly via `solid_or_fallback` (`find_bar.rs:700`). Today no
//! witness proves the **rendered** `FALLBACK_*` pair is legible — a maker
//! zeroing a `FALLBACK_*` constant goes uncaught. This file closes that.
//!
//! It mounts a FindBar overlay (and a MenuBar root) in a `.no_theme()`
//! window through the **production runtime path** (`WidgetApp::new` →
//! `window_created` default-flip → `HeadlessHarness::tick` → overlay /
//! root paint — the exact mount the antidote probe
//! `seam_p4_2_0c_findbar_paint_body_samples_dark_theme.rs` establishes),
//! types a real query so the FindBar paints its `FALLBACK_TEXT_COLOR`
//! (`#000000`) query text against the `FALLBACK_BACKDROP_COLOR`
//! (`#FFFFFFEE`) backdrop, captures the framebuffer, and asserts the
//! rendered backdrop+text region clears WCAG AA (≥4.5:1). The
//! `.no_theme()` window resolves `solid_or_fallback(&ctx.app_theme().surface,
//! FALLBACK_BACKDROP_COLOR)` against `Paint::TRANSPARENT`, so the
//! rendered pair IS the `FALLBACK_*` pair — exactly the floor the
//! literals exist to guarantee.
//!
//! # AP#15 diagnostic-first / AP#18 revert-replay (load-bearing)
//!
//! RED-on-disk first via the mutation experiment: zero/collapse a
//! `FALLBACK_*` constant — e.g. in `find_bar.rs` set
//! `FALLBACK_BACKDROP_COLOR` to `FALLBACK_TEXT_COLOR` (both `#000000`) —
//! → the rendered region drops to a single luminance cluster (ratio→1.0)
//! and this arm fires RED with the floor-violation diagnostic. Restore →
//! GREEN. This is the literal "a maker zeroing a `FALLBACK_*` constant
//! wouldn't be caught" regression made catchable. The MenuBar arm uses
//! the identical mutation against `FALLBACK_MENU_BAR_BACKDROP`
//! (`#ECECEC`). Load-bearing because it samples the RENDERED fallback
//! pair, not the constant's source text.
//!
//! # Production caller (AP#11)
//!
//! The FindBar overlay is surfaced via the per-window `FindBarController`
//! (`WindowHandle::find_bar().show()`) — the same controller path
//! `examples/text-playground` uses for its Cmd+F find bar — and painted
//! by `Runtime::paint`'s overlay pass. The MenuBar is mounted as the
//! arena root and painted by `Runtime::paint`'s subtree walk. No
//! synthetic widget copy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

// `common` already declares `pub mod contrast_probe;`, so re-use it via a
// `use` rather than a second `#[path]` load of the same file (clippy 1.96
// duplicate_mod).
use common::contrast_probe;

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, FindBarController, UiEvent, WindowConfig, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::MenuBar;

// ── Stub root for the FindBar mount (the bar paints as a runtime overlay,
//    so the root content is irrelevant to the sampled backdrop pixel). ──
struct StubRoot;
impl Renderable for StubRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StubRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubRoot"
    }
}

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

// SEAM-TEST-TAXONOMY: cell=nt-floor-1; kind=diagnostic; mechanism=FindBar in a .no_theme() window renders the FALLBACK_BACKDROP_COLOR (#FFFFFFEE) + FALLBACK_TEXT_COLOR (#000000) query-text pair at ≥4.5:1 through the production runtime overlay path — zeroing a FALLBACK_* constant re-REDs it
#[test]
fn nt_floor_findbar_no_theme_window_renders_fallback_legibly() {
    common::on_main(|| {
        // phase6.7 (p6-7) — post-Wave-2 the find bar embeds a real search
        // `TextField`, which `surface_find_bar` drains into the arena
        // (`overlay_register_children` → `insert_dyn` → `register_text_model`
        // → live `Caret`). That registration needs openapp-text's text-model
        // factory installed (token `>= 1`, SA49) or `from_token` panics
        // ("token was 0 — NoopTextModelRegistry"). This raw `openapp_widget::
        // WidgetApp` test installs registry factories by hand (the umbrella
        // `openapp::WidgetApp::new` auto-installs BOTH in production via
        // `install_default_factories`); mirror that production contract — the
        // exact provisioning the sibling antidote
        // `seam_p4_2_0c_findbar_paint_body_samples_dark_theme.rs` performs.
        // Observable (the FALLBACK_* legibility-floor pixel sample) is
        // unchanged — this only provisions the harness for the embed.
        openapp_text::caret::install_default_text_model_registry_factory();

        // `.no_theme()` opt-out — the FindBar paint body's
        // `solid_or_fallback(&ctx.app_theme().surface, FALLBACK_BACKDROP_COLOR)`
        // resolves against Paint::TRANSPARENT → the rendered pair IS the
        // FALLBACK_* pair (the floor the literals guarantee).
        let mut app = WidgetApp::new_once(|| WidgetApp::root(StubRoot))
            .with_find_bar(openapp_widgets::find_bar_surface)
            .no_theme();
        assert!(
            app.theme_explicitly_disabled(),
            "precondition: .no_theme() must flip the opt-out so the FindBar \
             hits the FALLBACK_* path (not a cascaded theme.surface)."
        );
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-9-8-nt-floor-findbar");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Surface the FindBar via its per-window controller (Cmd+F path).
        let controller: FindBarController = main_handle.find_bar();
        controller.show();

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Drain the Show command (a FocusGained dispatch routes through
        // drain_find_bar_commands → surface_find_bar), then populate a query
        // so the bar paints its REAL FALLBACK_TEXT_COLOR (#000000) text
        // rather than the dimmed placeholder.
        let _ = harness.dispatch_event(&UiEvent::FocusGained);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Seed the query via the D1 forwarding shim
        // (`FindBarView::set_search_query` → `bar.set_search_query` →
        // `search_handle.set_text` → the embedded search field's bound model,
        // the painted query SSOT the paint body subscribes to via
        // `text_signal()`). Post-Wave-2 the bespoke greedy TextInput intercept
        // is deleted (a `TextInput` now routes into the embedded field's caret,
        // not a query-edit shim), so this programmatic D1 write is the seam
        // that populates the painted `query`. With a non-empty query the paint
        // body draws it in `text_color` (= FALLBACK_TEXT_COLOR under
        // `.no_theme()`), not the dimmed placeholder `counter_color`
        // (find_bar.rs:1222-1236) — exactly the legibility-floor pair this
        // arm samples.
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by window_created")
            .find_bar_view()
            .expect("FindBar surfaced by controller.show() + FocusGained drain")
            .set_search_query("find");
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Bar-rect for a 600×400 viewport (find_bar.rs::compute_bar_rect):
        //   x = 600 - BAR_WIDTH(360) - MARGIN(12) = 228, y = MARGIN(12),
        //   BAR_WIDTH=360, BAR_HEIGHT=32. The query text is drawn at
        //   bar_rect.x + 10 = 238 (find_bar.rs:924), vertically centered.
        //
        // Sample the QUERY-TEXT band ONLY (238..308 × 14..38): the
        // FALLBACK_TEXT_COLOR glyphs over the FALLBACK_BACKDROP_COLOR
        // backdrop. Deliberately EXCLUDES the bottom hairline border
        // (FALLBACK_BORDER_COLOR #CCCCCC at y≈43) and the right-side
        // button cluster (x≥464) — those are different FALLBACK pairs and
        // would mask the backdrop+text collapse the AP#18 mutation drives.
        let (fb_w, fb_h) = harness.physical_size();
        let rgba = harness.framebuffer_rgba();
        let png = contrast_probe::framebuffer_to_png_bytes(fb_w, fb_h, &rgba);
        let field = harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .find_bar_region_rect_for_test(openapp_widget::FindBarRegion::SearchField, false)
            .expect("prepared search field");
        // Sample the query glyph band inside the capsule, excluding its
        // magnifier and inside border; those are not text/background contrast.
        let region = contrast_probe::region(
            field.origin.x + 26.0,
            field.origin.y + 6.0,
            70.0,
            field.size.height - 12.0,
        );

        // FALLBACK_TEXT_COLOR (#000000) is the DARK side of the midpoint
        // against the near-white FALLBACK_BACKDROP_COLOR.
        contrast_probe::assert_region_legible(
            &png,
            region,
            /*expected_fg_is_dark*/ true,
            /*min_fg_pixels*/ 12,
            "FindBar .no_theme() window — the query text on the bar's backdrop \
             (since w3-04 the fallbacks are roles: `on_background` ink on the \
             mode's surface floor). AP#18: collapse the backdrop onto the ink in \
             find_bar.rs → single cluster → RED",
        );
    });
}

// ── MenuBar arm — the strip backdrop + label FALLBACK_* pair. ──────────

// SEAM-TEST-TAXONOMY: cell=nt-floor-1; kind=diagnostic; mechanism=MenuBar root in a .no_theme() window renders the FALLBACK_MENU_BAR_BACKDROP (#ECECEC) + FALLBACK_MENU_BAR_LABEL_COLOR (#222222) strip pair at ≥4.5:1 through the production runtime subtree paint — zeroing FALLBACK_MENU_BAR_BACKDROP re-REDs it
#[test]
fn nt_floor_menubar_no_theme_window_renders_fallback_legibly() {
    common::on_main(|| {
        // One top-level submenu item "App" so the strip renders a label.
        let def = MenuDef::new("App", vec![MenuItem::submenu(MenuDef::new("File", vec![]))]);
        let menu_bar = || WidgetApp::root(MenuBar::new(def));

        let mut app = WidgetApp::new_once(menu_bar)
            .with_find_bar(openapp_widgets::find_bar_surface)
            .no_theme();
        assert!(
            app.theme_explicitly_disabled(),
            "precondition: .no_theme() must flip the opt-out flag for the \
             MenuBar window."
        );
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-9-8-nt-floor-menubar");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Two ticks: first settles the (opted-out) cascade, second paints
        // the strip with the FALLBACK_* pair.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The MenuBar root is laid out at origin (0,0); the 28px strip
        // fills the top. The "App" label is drawn at x=12, y=strip.y+6=6
        // (menu_bar.rs:340,355). Sample the LABEL band ONLY (12..70 ×
        // 4..24): the FALLBACK_MENU_BAR_LABEL_COLOR glyphs over the
        // FALLBACK_MENU_BAR_BACKDROP. Deliberately EXCLUDES the bottom
        // hairline border (FALLBACK_MENU_BAR_BORDER #D0D0D0 at y=27) so
        // the AP#18 backdrop-collapse mutation actually re-REDs this arm.
        let (fb_w, fb_h) = harness.physical_size();
        let rgba = harness.framebuffer_rgba();
        let png = contrast_probe::framebuffer_to_png_bytes(fb_w, fb_h, &rgba);
        let region = contrast_probe::region(12.0, 4.0, 58.0, 20.0);

        // FALLBACK_MENU_BAR_LABEL_COLOR (#222222 near-black) is the DARK
        // side against the FALLBACK_MENU_BAR_BACKDROP (#ECECEC light-grey).
        contrast_probe::assert_region_legible(
            &png,
            region,
            /*expected_fg_is_dark*/ true,
            /*min_fg_pixels*/ 12,
            "MenuBar .no_theme() window — the strip label on the strip backdrop \
             (since w3-04 the fallbacks are roles: `on_background` ink on the \
             mode's surface floor). AP#18: collapse the backdrop onto the label \
             colour in menu_bar.rs → single cluster → RED",
        );
    });
}
