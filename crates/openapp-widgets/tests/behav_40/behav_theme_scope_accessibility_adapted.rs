//! **theme-roles finding — a `with_theme` scope is accessibility-adapted like
//! the window root.**
//!
//! The window root runs every theme through `Theme::adapted_for_accessibility`
//! (increase-contrast, reduce-transparency) before it cascades
//! (`Runtime::subscribe_theme`). A `with_theme` scope re-roots BOTH channels for
//! its subtree — channel 1 the cascade root (`ctx.theme`), channel 2 the
//! resolved `Theme` (`ctx.app_theme()`) — so it must hand its subtree the
//! ADAPTED scope theme too, and re-resolve when the preferences flip while it
//! is mounted.
//!
//! # RED before the fix
//!
//! `ScopedTheme::resolve` was `spec.resolve()` + `from_theme` with no
//! adaptation and the scope's resolve effect never read the preferences
//! signal: a subtree under `with_theme` kept its un-strengthened accents and
//! its translucent roles when the user asked for more contrast / less
//! transparency.
//!
//! # Observables
//!
//! A probe leaf records, at paint, the two channel values it is handed: the
//! cascaded text colour (`ctx.theme.ink(ctx.app_theme())`, channel 1) and the resolved surface
//! and accent roles (`ctx.app_theme().surface` / `.primary`, channel 2 — card
//! `single-channel-roles`: colour roles ride the theme only). Expected
//! values come from the public transform (`Theme::adapted_for_accessibility`),
//! never hardcoded. The out-of-scope probe pins that the WINDOW root keeps its
//! own (already adapted) behaviour byte-identical.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{AccessibilityPreferences, ComputedStyle, Theme, ThemeSpec};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 240.0,
    height: 160.0,
};

/// What a probe saw at its last paint: (channel-1 text colour, channel-1
/// surface, channel-2 primary).
type Seen = Rc<RefCell<Option<(Color, Color, Color)>>>;

struct Probe(Seen);

impl Renderable for Probe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let app = ctx.app_theme();
        *self.0.borrow_mut() = Some((ctx.theme.ink(ctx.app_theme()), app.surface, app.primary));
    }
}

impl Widget for Probe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Three inks read from one theme.
type InkTriple = (Color, Color, Color);

/// The scope theme: a light-family theme with a WEAK accent (a light blue
/// under white ink — increase-contrast must strengthen it), a mid-grey text
/// (increase-contrast snaps it to the pole) and a TRANSLUCENT surface and
/// accent (reduce-transparency must opacify them).
fn scope_theme() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgba(0x66, 0xAA, 0xFF, 0x99);
    t.on_background = Color::rgb(0x77, 0x77, 0x77);
    t.surface = Color::rgba(0xF0, 0xF0, 0xF0, 0x80);
    t
}

fn prefs(increase_contrast: bool, reduce_transparency: bool) -> AccessibilityPreferences {
    let mut p = AccessibilityPreferences::default();
    p.increase_contrast = increase_contrast;
    p.reduce_transparency = reduce_transparency;
    p
}

/// The (text, surface, primary) triple a subtree under `theme` must see.
fn expected(theme: &Theme, p: &AccessibilityPreferences) -> (Color, Color, Color) {
    let adapted = theme.adapted_for_accessibility(p);
    let root = ComputedStyle::from_theme(&adapted);
    (root.ink(&adapted), adapted.surface, adapted.primary)
}

/// Mount [scope probe, window probe], paint under the default preferences,
/// flip the process-global preferences to `flipped` WHILE MOUNTED, paint again.
/// Returns the (scoped, window) sightings of both paints.
fn paint_before_and_after(flipped: AccessibilityPreferences) -> [(InkTriple, InkTriple); 2] {
    let scoped: Seen = Rc::default();
    let window: Seen = Rc::default();
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    SignalRuntime::flush();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7A11).unwrap()));
    runtime.subscribe_theme(Signal::new(Theme::light()));
    let (s, w) = (scoped.clone(), window.clone());
    let root_widget = runtime.scope_run(move || -> Box<dyn Widget> {
        Box::new(
            column()
                .child(with_theme(ThemeSpec::from(scope_theme()), Probe(s)))
                .child(Probe(w)),
        )
    });
    let (root, _h) = runtime.insert_dyn_scoped(root_widget);
    runtime.set_root(root);
    SignalRuntime::flush();

    let mut out = Vec::new();
    for step in 0..2 {
        if step == 1 {
            AccessibilityPreferences::set_system_for_test(flipped);
            SignalRuntime::flush();
        }
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        out.push((
            scoped.borrow().expect("the scoped probe painted"),
            window.borrow().expect("the window probe painted"),
        ));
    }
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    drop(runtime);
    SignalRuntime::flush();
    [out[0], out[1]]
}

fn check(flipped: AccessibilityPreferences, label: &str) {
    let [(scoped_before, window_before), (scoped_after, window_after)] =
        on_main(move || paint_before_and_after(flipped));
    let default = AccessibilityPreferences::default();

    // Before the flip: the scope's own (unadapted == identity) theme.
    assert_eq!(
        scoped_before,
        expected(&scope_theme(), &default),
        "{label}: before"
    );
    // After the flip, WHILE MOUNTED: both channels carry the ADAPTED scope
    // theme (text through the cascade, surface + primary through app_theme).
    let want = expected(&scope_theme(), &flipped);
    assert_ne!(
        want, scoped_before,
        "{label}: setup — the flip must change the scope theme"
    );
    assert_eq!(
        scoped_after, want,
        "{label}: a with_theme subtree must see the accessibility-ADAPTED scope \
         theme on both channels after the preferences flip (text, surface, \
         primary) — got {scoped_after:?}, want {want:?}"
    );
    // The window root keeps its own behaviour: adapted exactly as before.
    assert_eq!(
        window_before,
        expected(&Theme::light(), &default),
        "{label}: window before"
    );
    assert_eq!(
        window_after,
        expected(&Theme::light(), &flipped),
        "{label}: the window root's own adaptation is unchanged"
    );
}

#[test]
fn scoped_subtree_follows_increase_contrast() {
    check(prefs(true, false), "increase-contrast");
}

#[test]
fn scoped_subtree_follows_reduce_transparency() {
    check(prefs(false, true), "reduce-transparency");
}
