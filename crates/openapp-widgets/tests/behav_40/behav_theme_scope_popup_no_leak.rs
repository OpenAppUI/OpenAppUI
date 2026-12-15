//! **w5 — a popup INHERITS its mount-site `with_theme` scope
//! (overlay-cascade, `docs/build/style-axes/modal-cascade.md`; was the SPEC
//! "structural non-leak" + the `Popup::scope_theme` opt-in).**
//!
//! **CONTRACT REWRITE (overlay-cascade, owner-approved).** The with_theme SPEC
//! shipped v1 with popups painting under the WINDOW theme and called that a
//! limitation ("Popup auto-capture of mount-site scope: v1 iceberg"). The
//! ruling: every overlay is window-rooted for GEOMETRY and STACKING only; its
//! style cascade — inherited properties AND the theme scope — starts at the
//! node that declared it. A popup's declaring node is its mount site.
//!
//! Old expectation (`dropdown_does_not_inherit_mount_site_scope`): a
//! `MenuButton` inside a DISTINCT-surface scope opens a dropdown whose surface
//! is the WINDOW surface and never the scoped one. New expectation
//! (`dropdown_inherits_its_mount_site_scope`): the dropdown surface IS the
//! scoped surface and the window surface is absent. The opt-in
//! `Popup::scope_theme` is deleted (one mechanism: `with_theme` at the mount
//! site or inside the content) — `popup_scope_theme_opt_in_is_gone` pins it.
//!
//! # Observables (real production-path fills)
//!
//! A real `MenuButton` inside the scope, opened via genuine dispatch (focus +
//! KeyDown Enter through `Runtime::dispatch_event`) + a clean frame. The
//! trigger pill (`fill_rrect` of the theme's `surface` role, connected walk)
//! records the SCOPED surface — the scope is live — and the `Menu` dropdown
//! surface (overlay pass) records it too. (Card `single-channel-roles`: the
//! `surface` role is read from `ctx.app_theme()`, not the cascade.)
//!
//! # AP#18 (revert-replay)
//!
//! Root the popup's measure + paint at the window again (ignore the mount-site
//! origin in the overlay cascade resolver) ⇒ `dropdown_inherits_its_mount_site_scope`
//! re-REDs (the dropdown paints the window surface).
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, ScopedTheme,
    StyleSlots, Theme, ThemeSpec,
};

fn primary_fallback(theme: &openapp_style::Theme) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(theme, openapp_style::ButtonVariantKind::Primary)
}
use openapp_widget::{PaintCtx, Popup, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{container, menu_button, with_theme, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A surface comfortably fitting the trigger + its dropdown.
const SURFACE: Size = Size {
    width: 360.0,
    height: 260.0,
};
/// The trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`); the
/// `PopupAnchor::below()` dropdown's top edge sits at the trigger bottom.
const TRIGGER_HEIGHT: f32 = 28.0;

/// A DISTINCT surface role so the scope's surface cannot coincide with the
/// window's default surface.
const DISTINCT_SURFACE: Color = Color::rgb(0x2b, 0x2b, 0x38);
/// A DISTINCT primary role (channel-2 button palette) for the opt-in arm.
const DISTINCT_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);
/// A DISTINCT `on_background` — the scope root's inherited ink (channel 1).
const DISTINCT_INK: Color = Color::rgb(0x55, 0x22, 0x66);

/// The scope spec: light-family, re-pointed at a DISTINCT surface (the surface
/// fill both `Menu` and the trigger pill paint), a DISTINCT primary (channel 2
/// — the probe's button-palette read) AND a DISTINCT ink (channel 1 — the
/// cascade's inherited `color`, seeded from `on_background`).
fn scope_spec() -> ThemeSpec {
    ThemeSpec::from(Theme::light())
        .with_surface(DISTINCT_SURFACE)
        .with_primary(DISTINCT_PRIMARY)
        .with_on_background(DISTINCT_INK)
}

/// Extract the solid `Color` from a `Paint`; panics on any non-solid paint so a
/// gradient/image regression surfaces loudly rather than passing vacuously.
fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked scope so paint bodies reading the prefs signal have a
/// live handle (the `behav_menu_button_widget` idiom).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A one-action File-menu fixture def.
fn fixture_def() -> MenuDef {
    MenuDef::new("File", vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_40.behav_theme_scope_popup_no_leak.rs:112", openapp_signals::Event::new())])
}

/// Every solid `FillRrect` fill color in the recorded stream.
fn fillrrect_solids(painter: &MockPainter) -> Vec<Color> {
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

/// **GAPS G83 re-pin.** Every solid fill (`FillRect` OR `FillRrect`) recorded
/// AFTER the composite boundary marker — i.e. in the OVERLAY passes, which is
/// exactly where the detached `Popup<Menu>` dropdown paints.
///
/// The pre-G83 discriminator was the OP KIND: the trigger pill was the only
/// `fill_rrect` and the `Menu` panel the only `fill_rect`. G83 rounded the
/// menu panel, so both are `fill_rrect` and the op kind no longer separates
/// them. `Painter::begin_overlay_phase` — which `Runtime::paint` calls
/// exactly once, between the tree walk and the overlay passes — names the
/// SURFACE UNDER TEST directly instead of an incidental primitive choice, so
/// this discriminator is strictly stronger and survives any future chrome
/// change on either side.
fn overlay_solids(painter: &MockPainter) -> Vec<Color> {
    let start = painter
        .calls
        .iter()
        .position(|c| matches!(c, PaintCall::BeginOverlayPhase))
        .map(|i| i + 1)
        .unwrap_or(painter.calls.len());
    painter.calls[start..]
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect {
                paint: Paint::Solid(color),
                ..
            }
            | PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────
// NON-LEAK — a MenuButton inside a DISTINCT-surface scope opens a dropdown
// painted with the WINDOW surface; the trigger chrome is SCOPED (proving the
// scope is live), and the scoped surface never appears in the dropdown.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dropdown_inherits_its_mount_site_scope() {
    let (rrect_solids, rect_solids) = on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // MenuButton mounted INSIDE the scope (the realistic header
                // shape: a themed header band hosting a command-menu trigger).
                let mut runtime =
                    Runtime::new(WindowId::from_raw(NonZeroU64::new(0x75001).unwrap()));
                // phase7.3 06c §1 idiom — composite construction runs inside
                // `scope_run` (the mounting runtime's build-arena session).
                let root = runtime.scope_run(|| {
                    container()
                        .width(Dimension::Px(SURFACE.width))
                        .height(Dimension::Px(TRIGGER_HEIGHT))
                        .body(with_theme(scope_spec(), menu_button(fixture_def())))
                });
                let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
                runtime.set_root(id);
                // Establish a KNOWN window cascade root (a bare runtime seeds
                // `ComputedStyle::root_default`) next to the runtime's stock
                // light app theme, so the window's surface role is the
                // light-window surface — the value the non-leak arm asserts.
                runtime.set_theme(ComputedStyle::from_theme(&Theme::light()));
                // Warm frame commits the trigger's bounds so the dropdown
                // anchors below it.
                runtime.layout(SURFACE);
                {
                    let mut warm = MockPainter::new();
                    runtime.paint(&mut warm as &mut dyn Painter);
                }

                // Open the dropdown via GENUINE dispatch through the keyboard
                // route: focus the trigger (tree-order focus traversal — the
                // MenuButton is the only focusable), then dispatch KeyDown Enter
                // (the `behav_menu_button_widget` arm-4 real-dispatch open path).
                // This is bounds-independent — it sidesteps the separate C6
                // ThemeScope zero-own-bounds hit-test gap (a scope node commits
                // no own rect, so `hit_test::visit` prunes a click at the trigger
                // — out of C8 scope) while still driving the real activation
                // route the runtime uses for a keyboard menu open.
                runtime.focus_mut().focus_next();
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                runtime.flush_signals();
                runtime.layout(SURFACE);
                assert_eq!(
                    runtime.popup_stack_depth(),
                    1,
                    "w5 harness: Enter on the focused trigger must open the \
                     dropdown (depth 0 → 1) before the paint capture."
                );

                // Capture a full CLEAN frame (the first paint after the popup
                // mounted — a full frame, not a damage-scoped partial repaint):
                // the trigger pill (scoped, connected walk) + the Menu dropdown
                // surface (window, overlay pass under the window `ctx.theme`).
                runtime.layout(SURFACE);
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);
                let out = (fillrrect_solids(&painter), overlay_solids(&painter));
                drop(runtime);
                out
            })
        })
    });

    let scoped_surface = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    )
    .theme
    .surface;
    let window_surface = Theme::light().surface;
    assert_ne!(
        scoped_surface, window_surface,
        "w5 setup invariant — the DISTINCT-surface scope must resolve a surface \
         ({scoped_surface:?}) different from the window default ({window_surface:?})."
    );

    // Trigger chrome is SCOPED — the scope IS live (non-vacuity for the leak).
    assert!(
        rrect_solids.contains(&scoped_surface),
        "w5 (non-leak) non-vacuity: the trigger pill (a `fill_rrect` of the \
         theme's `surface` role, painted under the scope bracket in the connected \
         walk) must record the SCOPED surface {scoped_surface:?}, proving the \
         mount-site scope is active. Recorded FillRrect solids = {rrect_solids:?}."
    );
    // The dropdown surface is SCOPED: the popup's cascade starts at its mount
    // site, inside the scope, and the window surface never reaches it.
    assert!(
        rect_solids.contains(&scoped_surface),
        "w5 (inherit): the `Menu` dropdown surface (a solid fill of the \
         theme's `surface` role, painted in the overlay pass) must record the \
         mount-site SCOPED surface {scoped_surface:?} — the popup is declared \
         inside the scope. Recorded OVERLAY-pass solids = {rect_solids:?}."
    );
    assert!(
        !rect_solids.contains(&window_surface),
        "w5 (inherit): the WINDOW surface {window_surface:?} must NOT appear in \
         the dropdown — its presence means the overlay cascade restarted at the \
         window root. Recorded OVERLAY-pass solids = {rect_solids:?}."
    );
}

/// **AP#15 — the `Popup::scope_theme` opt-in is gone.** With popups inheriting
/// their mount-site scope, `with_theme` (at the mount site or inside the
/// content) is the one mechanism; a second, popup-only theming builder would be
/// a parallel path. Source-presence on `crates/openapp-widget/src/popup.rs`.
#[test]
fn popup_scope_theme_opt_in_is_gone() {
    let src = include_str!("../../../openapp-widget/src/popup.rs");
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !code.contains("fn scope_theme("),
        "overlay-cascade: `Popup::scope_theme` must be deleted — a popup inherits \
         its mount-site `with_theme` scope; `with_theme` is the one mechanism"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// BOTH CHANNELS — a Popup DECLARED inside a scope (its `OverlayOrigin` is a
// node under `with_theme`) renders SCOPED on both channels: the overlay
// cascade resolver re-roots `ctx.theme` AND `ctx.app_theme` at the mount site.
// ─────────────────────────────────────────────────────────────────────────

/// A self-painting popup-content probe that records BOTH scoped channels: the
/// cascade's inherited ink `ctx.theme.ink(ctx.app_theme())` (channel 1) and the
/// `ctx.app_theme()`-derived Primary button base fill (channel 2 — a pure
/// `app_theme` observable, since colour roles live only on the resolved
/// `Theme`, never on `ComputedStyle`).
struct ThemeProbe {
    ch1_ink: Rc<Cell<Option<Color>>>,
    ch2_primary_base: Rc<Cell<Option<Color>>>,
}

impl Renderable for ThemeProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.ch1_ink.set(Some(ctx.theme.ink(ctx.app_theme())));
        // The exact base fill a default Primary Button paints under this
        // `ctx.app_theme()` — the public resolver over the theme palette.
        let base = resolve_style_slots(
            &ctx.theme,
            &StyleSlots::default(),
            &primary_fallback(ctx.app_theme()),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
        .fill(ctx.app_theme());
        self.ch2_primary_base.set(Some(solid(&base)));
        let surface = Paint::Solid(ctx.app_theme().surface);
        ctx.painter.fill_rect(bounds, &surface);
    }
}

impl Widget for ThemeProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W5ThemeProbe"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: 120.0,
                    height: 40.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

#[test]
fn a_popup_declared_inside_a_scope_reads_both_scoped_channels() {
    let (ch1, ch2) = on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ch1: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
                let ch2: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));

                let mut runtime =
                    Runtime::new(WindowId::from_raw(NonZeroU64::new(0x75002).unwrap()));
                // The declaring site: the window root IS a `with_theme` scope.
                let root_widget = runtime.scope_run(|| with_theme(scope_spec(), container()));
                let (root, _h) = runtime.insert_dyn_scoped(Box::new(root_widget));
                runtime.set_root(root);

                // A Popup mounted FROM that scope node: its measure + paint
                // resolve the mount site's cascade (both channels).
                let popup = Popup::new(ThemeProbe {
                    ch1_ink: Rc::clone(&ch1),
                    ch2_primary_base: Rc::clone(&ch2),
                });
                let _pid = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Node(root));

                let mut painter = MockPainter::new();
                runtime.tick(&[], SURFACE, &mut painter);

                let out = (ch1.get(), ch2.get());
                drop(runtime);
                out
            })
        })
    });

    let ch1 = ch1.expect("w5 (both channels): the popup probe must have painted");
    let ch2 = ch2.expect("w5 (both channels): the popup probe must have painted");

    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let expected_ch1 = scoped.root.ink(&scoped.theme);
    let expected_ch2 = solid(
        &resolve_style_slots(
            &scoped.root,
            &StyleSlots::default(),
            &primary_fallback(&scoped.theme),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
        .fill(&scoped.theme),
    );
    let window_ch1 = ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light());

    assert_ne!(
        expected_ch1, window_ch1,
        "w5 (both channels) setup invariant — the scoped ink must differ from the \
         window ink, else the channel-1 assertion is vacuous."
    );
    assert_eq!(
        ch1, expected_ch1,
        "w5 (both channels, channel 1): the popup content must read the mount \
         site's SCOPED ink {expected_ch1:?} through ctx.theme.ink(ctx.app_theme()) — the \
         overlay cascade resolver roots the popup at its declaring node. Got \
         {ch1:?}. The window ink means the resolver ignores the origin (AP#18)."
    );
    assert_eq!(
        ch2, expected_ch2,
        "w5 (both channels, channel 2): the popup content must read the mount \
         site's SCOPED Primary palette base {expected_ch2:?} through \
         ctx.app_theme() — the resolver re-roots the resolved Theme too. Got \
         {ch2:?}. The window palette means channel 2 is not installed (AP#18)."
    );
}
