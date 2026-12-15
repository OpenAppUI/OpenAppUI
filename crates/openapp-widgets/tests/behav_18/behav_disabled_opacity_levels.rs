//! **THE disabled dim is ONE token, tweakable at three levels** (card `w3-03`,
//! owner ruling 2026-09-21: "someone building with the widgets should be able
//! to tweak this").
//!
//! A disabled subtree composites ONCE, at its root, at the root's disabled
//! opacity: the theme token `disabled_opacity` for a container or plain
//! content, a control's own disabled rung (its pack declares the token; a
//! caller's `.disabled_style(Style { opacity, .. })` replaces it). So:
//!
//! - app: `theme.disabled_opacity` sets the dim of everything;
//! - subtree: a `with_theme` scope with its own token sets it for that subtree;
//! - one widget: `.disabled_style(Style { opacity })` on a control disabled by
//!   its OWN input;
//! - the ROOT wins: inside a disabled container, a descendant's own disabled
//!   opacity is not applied on top (no compounding).
//!
//! Each level is measured on real pixels: every channel the subtree inks
//! strongly enough (|enabled − background| ≥ 48) must satisfy
//! `disabled − bg = f · (enabled − bg)` for the ONE expected `f`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable, Theme, ThemeSpec};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, container, text, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 200.0,
};

fn frame(theme: &Theme, root: impl Fn() -> Box<dyn Widget> + 'static) -> Vec<u8> {
    let app = WidgetApp::new(move || WidgetApp::root(root())).theme(Signal::new(theme.clone()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

/// Every strongly-inked channel's `(off − bg) / (on − bg)`.
fn factors(on: &[u8], off: &[u8], bg: Color) -> Vec<f32> {
    let bg = [bg.r(), bg.g(), bg.b()];
    let mut out = Vec::new();
    for (e, d) in on.chunks_exact(4).zip(off.chunks_exact(4)) {
        for c in 0..3 {
            let span = f32::from(e[c]) - f32::from(bg[c]);
            if span.abs() >= 48.0 {
                out.push((f32::from(d[c]) - f32::from(bg[c])) / span);
            }
        }
    }
    out
}

fn assert_one_factor(level: &str, on: &[u8], off: &[u8], bg: Color, expected: f32) {
    let f = factors(on, off, bg);
    assert!(
        f.len() > 50,
        "{level}: precondition — the subtree inks pixels ({})",
        f.len()
    );
    let (min, max) = f
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &x| {
            (lo.min(x), hi.max(x))
        });
    assert!(
        (min - expected).abs() <= 0.04 && (max - expected).abs() <= 0.04,
        "{level}: every inked channel must dim by the ONE factor {expected}; measured \
         [{min:.3}, {max:.3}] over {} samples",
        f.len()
    );
}

/// Plain content and a control under one container — the subtree the dim
/// applies to.
fn subtree(disabled: bool) -> Box<dyn Widget> {
    Box::new(
        container()
            .disabled(disabled)
            .body(column().child(text("Plain caption")).child(button("OK"))),
    )
}

#[test]
fn the_app_token_sets_the_dim_of_a_disabled_subtree() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = ThemeSpec::light().with_disabled_opacity(0.3).resolve();
        let on = frame(&theme, || subtree(false));
        let off = frame(&theme, || subtree(true));
        assert_one_factor("app token", &on, &off, theme.background, 0.3);
    });
}

#[test]
fn a_theme_scope_sets_the_dim_of_its_subtree() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = Theme::light();
        let scoped = |disabled: bool| -> Box<dyn Widget> {
            Box::new(with_theme(
                ThemeSpec::light().with_disabled_opacity(0.3),
                subtree(disabled),
            ))
        };
        let on = frame(&theme, move || scoped(false));
        let off = frame(&theme, move || scoped(true));
        assert_one_factor("with_theme scope", &on, &off, theme.background, 0.3);
    });
}

#[test]
fn a_widgets_disabled_style_sets_its_own_dim() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = Theme::light();
        let control = |disabled: bool| -> Box<dyn Widget> {
            Box::new(
                column().child(
                    button("OK")
                        .disabled(disabled)
                        .disabled_style(Style::default().with_opacity(0.2)),
                ),
            )
        };
        let on = frame(&theme, move || control(false));
        let off = frame(&theme, move || control(true));
        assert_one_factor(".disabled_style(opacity)", &on, &off, theme.background, 0.2);
    });
}

#[test]
fn inside_a_disabled_container_the_roots_dim_wins() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = Theme::light();
        let nested = |disabled: bool| -> Box<dyn Widget> {
            Box::new(container().disabled(disabled).body(
                column().child(button("OK").disabled_style(Style::default().with_opacity(0.2))),
            ))
        };
        let on = frame(&theme, move || nested(false));
        let off = frame(&theme, move || nested(true));
        assert_one_factor(
            "root wins",
            &on,
            &off,
            theme.background,
            openapp_style::defaults::disabled_opacity(&theme),
        );
    });
}
