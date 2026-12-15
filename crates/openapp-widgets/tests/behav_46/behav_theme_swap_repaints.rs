//! ===========================================================================
//! **A live theme change repaints, with nothing else to invalidate it.**
//! ===========================================================================
//!
//! role-valued-colors half 2 — the invalidation half of the card's risk. A
//! `ThemeColor` compares equal to itself across a theme change (two roles are
//! equal because they name the same thing), so the moment style values can be
//! roles, NOTHING about the style tells the framework that a theme swap
//! changed the pixels. Whatever makes a theme swap repaint today has to be the
//! theme itself, not a style diff — and that is worth pinning BEFORE the flip,
//! because if it is not true, role-valued colours inherit a hole.
//!
//! # The headless trap this module is written around
//!
//! `tick()` force-paints EVERY call, so a test that swaps the theme, ticks and
//! compares pixels proves NOTHING about invalidation — the new pixels would
//! appear even if nothing marked the window dirty, and a missing invalidation
//! (the one that would leave a real app showing the old theme until something
//! else happened to repaint) is invisible. Both arms therefore go through
//! `advance_live`, which consults the REAL wake gate
//! (`App::window_needs_redraw` through `should_request_redraw`, the same
//! function the production winit handler uses) and paints only when the live
//! loop would. `painted == true` is the assertion that carries the weight;
//! the pixel comparison is the corroboration.
//!
//! Both arms change ONLY the theme — no relayout, no signal the widget reads,
//! no content change — and require the framework to KNOW it must repaint:
//!
//! * the app theme signal swapped light → dark;
//! * a `with_theme` scope entered and left around the same widget.
//!
//! The widget under test declares NO colour of its own: its ink comes from the
//! cascade root, which comes from the theme. That is the same path a role will
//! take, one door further along.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, with_theme};

use crate::common::on_main;

const WIN: Size = Size {
    width: 200.0,
    height: 80.0,
};

/// One live frame — painted only if the real wake gate says the production
/// loop would have painted.
const STEP: std::time::Duration = std::time::Duration::from_millis(16);

// Run live frames until the loop stops asking to paint, so the arm starts
// from a settled window and the swap is the ONLY thing that can dirty it.
// Returns the settled framebuffer.
// w6-06b5: record bounded LIVE paint-gate samples directly before each theme mutation.

/// Did the live loop decide to paint within a few frames of `change`?
fn painted_after(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    (0..4).any(|_| h.advance_live(STEP).painted)
}

#[test]
fn swapping_the_app_theme_repaints_with_no_other_invalidation() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let theme = Signal::new(Theme::light());
        let app =
            WidgetApp::new(|| WidgetApp::root(column().child(text("Ag")))).theme(theme.clone());
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let light = {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let mut stopped = false;
            for i in 0..40 {
                if !h.advance_live(STEP).painted {
                    assert!(i + 1 < 40, "theme baseline reached its live sample limit");
                    stopped = true;
                    break;
                }
            }
            assert!(
                stopped,
                "the window never settled — something repaints every frame"
            );
            h.framebuffer_rgba()
        };

        // The ONE change: the theme. Nothing the widget reads, no relayout, no
        // content edit.
        theme.set(Theme::dark());
        assert!(
            painted_after(&mut h),
            "the live wake gate must ASK for a repaint after a theme swap. \
             `tick()` would have painted regardless and hidden this."
        );
        let dark = h.framebuffer_rgba();

        assert_ne!(
            light, dark,
            "a live theme swap must repaint. Once a style colour can be a \
             ROLE, the style compares EQUAL across this swap — so the repaint \
             cannot come from a style diff, and if it does not come from the \
             theme itself, role-valued colours are stale by construction."
        );
    });
}

#[test]
fn entering_and_leaving_a_with_theme_scope_repaints() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let scoped: Signal<ThemeSpec> = Signal::new(ThemeSpec::from(Theme::light()));
        let spec = scoped.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(column().child(with_theme(spec.clone(), text("Ag"))))
        })
        .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let outer = {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let mut stopped = false;
            for i in 0..40 {
                if !h.advance_live(STEP).painted {
                    assert!(i + 1 < 40, "theme baseline reached its live sample limit");
                    stopped = true;
                    break;
                }
            }
            assert!(
                stopped,
                "the window never settled — something repaints every frame"
            );
            h.framebuffer_rgba()
        };

        // The scope's OWN theme changes; the app theme does not.
        scoped.set(ThemeSpec::from(Theme::dark()));
        assert!(
            painted_after(&mut h),
            "a `with_theme` scope whose theme changes must ASK the live loop \
             for a repaint"
        );
        let inner = h.framebuffer_rgba();

        assert_ne!(
            outer, inner,
            "a `with_theme` scope whose theme changes must repaint what is \
             inside it — the scope resolves its own cascade root, and a role \
             set outside the scope is supposed to resolve against the inner \
             one"
        );

        scoped.set(ThemeSpec::from(Theme::light()));
        assert!(painted_after(&mut h), "and back again");
        assert_eq!(
            h.framebuffer_rgba(),
            outer,
            "and leaving the scope's theme where it started paints what it \
             painted before — the swap is a function of the theme, not a \
             one-way latch"
        );
    });
}

/// **Discriminator control — the gate can say NO.**
///
/// Both arms above assert that the live wake gate ASKS for a repaint. That
/// assertion is only worth something if the gate is capable of declining: a
/// settled window that nobody touches must not paint. Without this control a
/// framework that repainted every frame would pass the arms above while
/// telling us nothing.
#[test]
fn a_settled_window_that_nothing_touches_does_not_repaint() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let app = WidgetApp::new(|| WidgetApp::root(column().child(text("Ag"))))
            .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let settled = {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let mut stopped = false;
            for i in 0..40 {
                if !h.advance_live(STEP).painted {
                    assert!(i + 1 < 40, "theme baseline reached its live sample limit");
                    stopped = true;
                    break;
                }
            }
            assert!(
                stopped,
                "the window never settled — something repaints every frame"
            );
            h.framebuffer_rgba()
        };

        assert!(
            !painted_after(&mut h),
            "a settled window with no change must NOT ask the live loop to \
             paint — otherwise the two arms above are vacuous"
        );
        assert_eq!(h.framebuffer_rgba(), settled, "and its pixels stand still");
    });
}
