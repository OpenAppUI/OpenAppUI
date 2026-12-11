//! CARD A6 — Container-level witnesses that the ad-hoc RESET builders were
//! REPLACED by the [`Styled`] trait with byte-identical behaviour, plus the two
//! NEW capabilities the standardization brings (a reactive `padding`, and the
//! `cursor` property that absorbs the consumer's G87 ask).
//!
//! The reactive-repaint of `background`/`border`/`corner_radius`/`shadow` and
//! the opacity node-cascade are already pinned by the pre-existing
//! `seam_*_reactive` / `behav_container_opacity_*` / `behav_node_opacity_*`
//! suites (kept green through this migration — that IS the byte-identical
//! proof). This file adds only what those do not cover.

use openapp_geo::Insets;
use openapp_paint::{Paint, Shadow};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{Border, CursorIcon};
use openapp_widget::Widget;
use openapp_widgets::Styled;
use openapp_widgets::{container, Container};

// ── inline single-threaded worker (signals runtime is main-only) ──

use openapp_widgets_testkit::on_main;

/// The old ad-hoc call-site spellings must compile UNCHANGED against the trait:
/// same method names, same `impl Into<MaybeSignal<T>>` argument coercions (a
/// plain `Paint`/`Insets`/`Border`/`f32`/`Shadow` value, the pre-A6 args).
/// This is a compile witness — if it builds, the "same names, same Into bounds"
/// contract holds.
#[allow(dead_code)]
fn old_call_sites_compile_unchanged() -> Container {
    container()
        .background(Paint::TRANSPARENT)
        .padding(Insets::default())
        .border(Border::NONE)
        .corner_radius(8.0)
        .shadow(Shadow::NONE)
        .opacity(0.5)
}

/// The migrated RESET reads resolve to the pre-A6 defaults on a bare container
/// (byte-identical): transparent background, zero radius, `Border::NONE`,
/// zero padding.
#[test]
fn bare_container_resolves_reset_defaults() {
    on_main(|| {
        let c = container();
        assert_eq!(c.corner_radius_for_test(), 0.0, "default radius is 0.0");
        assert_eq!(
            c.padding_for_test(),
            Insets::default(),
            "default padding is zero"
        );
        assert!(
            !c.has_background_for_test(),
            "default background is transparent"
        );
        let b = c.border_for_test();
        assert_eq!(
            b.width,
            Border::NONE.width,
            "default border width matches NONE"
        );
    });
}

/// A static `.padding(Insets)` (the pre-A6 spelling) resolves to exactly that
/// value — the migration to a `MaybeSignal<Insets>` carrier is transparent to a
/// static caller.
#[test]
fn static_padding_resolves_verbatim() {
    on_main(|| {
        let p = Insets::symmetric(4.0, 8.0);
        let c = container().padding(p);
        assert_eq!(c.padding_for_test(), p, "static padding resolves verbatim");
    });
}

/// NEW capability: `padding` is now reactive. A `Signal<Insets>` bound through
/// the builder is read back through the resolver, so a later `set()` is visible
/// (the pre-A6 `padding(Insets)` was static-only). Read under a `SignalScope`
/// exactly as the layout pass reads it.
#[test]
fn padding_bound_to_signal_tracks_writes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::new(Insets::uniform(2.0));
            let c = container().padding(sig.clone());
            assert_eq!(
                c.padding_for_test(),
                Insets::uniform(2.0),
                "initial padding"
            );
            sig.set(Insets::uniform(10.0));
            assert_eq!(
                c.padding_for_test(),
                Insets::uniform(10.0),
                "a Signal-bound padding must reflect a later set() — padding is now reactive"
            );
        });
    });
}

/// The cursor declaration is available in storage borrowed through
/// Widget::style_properties. An unset props.cursor contributes no cursor;
/// an explicit declaration supplies the icon read centrally by the runtime.
#[test]
fn cursor_property_surfaces_through_style_properties() {
    on_main(|| {
        let bare = container();
        assert_eq!(
            Widget::style_properties(&bare)
                .and_then(|props| props.cursor.as_ref())
                .map(|cursor| cursor.get()),
            None,
            "an unset cursor property yields None (inherited fall-through)"
        );
        // Container declares no BUILT-IN cursor — the property is its only
        // cursor channel, and CARD A9 routes it through `style_properties`.
        assert_eq!(
            Widget::cursor_icon(
                &bare,
                openapp_geo::space::Point::<openapp_geo::space::Local>::new(1.0, 1.0)
            ),
            None,
            "Container has no built-in cursor_icon"
        );

        let with_cursor = container().cursor(CursorIcon::Pointer);
        assert_eq!(
            Widget::style_properties(&with_cursor)
                .and_then(|props| props.cursor.as_ref())
                .map(|cursor| cursor.get()),
            Some(CursorIcon::Pointer),
            "a set cursor property surfaces through style_properties (G87)"
        );
    });
}
