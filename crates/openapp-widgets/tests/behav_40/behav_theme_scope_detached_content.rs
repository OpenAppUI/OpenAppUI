//! **B8 — a `with_theme` scope inside DETACHED overlay content is honoured, not
//! a silent no-op** (`docs/build/with_theme/SPEC.md` §V3, retired footgun [N5]).
//!
//! The phase7.3 arena migration made the popup non-find-bar pass, the modal
//! pass, and the grid-editor pass descend their committed subtree through the
//! SAME scope-aware `paint_subtree` walk the connected tree uses, so a
//! REGISTERED `with_theme` inside that content is bracketed for free. What
//! stayed broken — and what B8 fixes — is the paint-time TRANSIENT: an
//! `item_template` row of a virtualized `list_view` / `table_view` /
//! `command_palette` (the very rows a dropdown/combobox/command-palette POPUP
//! renders) is built through `build_arena::paint_build` and painted
//! through `PaintCtx::paint_detached`, which calls `widget.paint` DIRECTLY and
//! never installs the dual-channel scope bracket. A `with_theme` in such a row
//! therefore rendered UNTINTED with no diagnostic.
//!
//! # Witnesses (band-aid-immune, real production paint path)
//!
//! - **`transient_with_theme_brackets_both_channels`** (RED→GREEN, the root
//!   cause) — a `with_theme(spec, probe)` built as a paint-time transient and
//!   rendered through the sanctioned `ctx.paint_detached` seam (the exact call
//!   `list_view`/`table_view`/`command_palette` use for a custom row). The probe
//!   records CHANNEL 1 (the cascaded ink `ctx.theme.ink(ctx.app_theme())`) AND CHANNEL 2
//!   (`ctx.app_theme()` base). Both must read the SCOPED values,
//!   each computed through the public resolver — never a literal. At HEAD both
//!   read the WINDOW theme (the no-op); the fix brackets the detached child
//!   paint, so both read scoped. Reverting the bracket (AP#18) re-REDs it.
//!
//! - **`list_view_item_template_with_theme_renders_scoped`** (RED→GREEN,
//!   app-reachable) — the SAME fix reached through a real widget: a live
//!   `list_view` whose `item_template` wraps a theme-surface leaf in
//!   `with_theme(distinct-surface spec, …)`. A physical-pixel scan inside the
//!   committed `ListView` bounds must find many DISTINCT-surface pixels. At HEAD
//!   the rows paint the window surface (≈0 distinct pixels); the fix tints them.
//!   This proves the seam fix is reachable through the production
//!   virtualization path, not just the raw `paint_detached` call.
//!
//! - **`registered_popup_content_with_theme_paints_scoped`** (GREEN regression
//!   pin) — a `with_theme` as REGISTERED popup content already renders scoped
//!   via the migrated popup `paint_subtree` descent. Pinned so a future overlay
//!   refactor that reverts the popup pass to a direct (non-`paint_subtree`)
//!   paint — reintroducing the original footgun — re-REDs here.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'test(behav_theme_scope_detached_content::)'
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::VecModel;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, ScopedTheme,
    StyleSlots, Theme, ThemeSpec,
};

fn primary_fallback(theme: &openapp_style::Theme) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(theme, openapp_style::ButtonVariantKind::Primary)
}
use openapp_widget::{PaintCtx, Popup, Renderable, Runtime, Sizable, Widget, WidgetApp};
use openapp_widgets::{container, list_view, with_theme, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A DISTINCT surface role (channel 2 — `ctx.app_theme().surface`) so the
/// scope's surface cannot coincide with the window default surface.
const DISTINCT_SURFACE: Color = Color::rgb(0x2b, 0x2b, 0x38);
/// A DISTINCT primary role (channel 2 — the button palette).
const DISTINCT_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);
/// A DISTINCT `on_background` — the scope root's inherited ink (channel 1).
const DISTINCT_INK: Color = Color::rgb(0x55, 0x22, 0x66);

/// The scope spec: light-family, re-pointed at a DISTINCT surface, primary and
/// ink.
fn scope_spec() -> ThemeSpec {
    ThemeSpec::from(Theme::light())
        .with_surface(DISTINCT_SURFACE)
        .with_primary(DISTINCT_PRIMARY)
        .with_on_background(DISTINCT_INK)
}

fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

/// Prime the process-global accessibility-prefs signal inside a leaked scope so
/// paint bodies reading it have a live handle (the `behav_menu_button_widget`
/// idiom).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// The channel-2 base fill a default Primary Button paints under `app_theme` —
/// the public resolver over the theme palette (never a literal).
fn primary_base(app_theme: &Theme, root: &ComputedStyle) -> Color {
    solid(
        &resolve_style_slots(
            root,
            &StyleSlots::default(),
            &primary_fallback(app_theme),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
        .fill(app_theme),
    )
}

// ─────────────────────────────────────────────────────────────────────────
// A probe leaf that records BOTH theme channels at paint time.
// ─────────────────────────────────────────────────────────────────────────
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
        self.ch2_primary_base
            .set(Some(primary_base(ctx.app_theme(), &ctx.theme)));
        let surface = Paint::Solid(ctx.app_theme().surface);
        ctx.painter.fill_rect(bounds, &surface);
    }
}

impl Widget for ThemeProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "B8ThemeProbe"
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

// ═════════════════════════════════════════════════════════════════════════
// ROOT CAUSE — a with_theme in a paint-time transient brackets both channels.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn mounted_with_theme_brackets_both_channels() {
    let (ch1, ch2) = on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ch1: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
                let ch2: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
                let ch1c = Rc::clone(&ch1);
                let ch2c = Rc::clone(&ch2);
                // Build the composite the way every virtualization consumer
                // does: a paint-time transient in a PENDING detached build
                // session (ADR §6.2), rooted at a `ThemeScope`.
                let transient = openapp_widget::build_arena::paint_build(|| {
                    with_theme(
                        scope_spec(),
                        ThemeProbe {
                            ch1_ink: Rc::clone(&ch1c),
                            ch2_primary_base: Rc::clone(&ch2c),
                        },
                    )
                });
                let mut painter = MockPainter::new();
                // A KNOWN window cascade root, DISTINCT from the scope.
                let window = (Theme::light()).clone();
                let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                    transient,
                    Size {
                        width: 120.0,
                        height: 40.0,
                    },
                    window,
                );
                probe.harness_mut().tick_until_idle();
                openapp_widgets_testkit::paint_frame_into(probe.harness_mut(), &mut painter);
                (ch1.get(), ch2.get())
            })
        })
    });

    let ch1 = ch1.expect("the transient probe must have painted");
    let ch2 = ch2.expect("the transient probe must have painted");

    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let expected_ch1 = scoped.root.ink(&scoped.theme);
    let expected_ch2 = primary_base(&scoped.theme, &scoped.root);
    let window_ch1 = ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light());

    assert_ne!(
        expected_ch1, window_ch1,
        "setup invariant — the scoped ink must differ from the window ink, else \
         the channel-1 assertion is vacuous."
    );
    assert_eq!(
        ch1, expected_ch1,
        "B8 (channel 1): a `with_theme` inside a paint-time transient rendered \
         through `ctx.paint_detached` must read the SCOPED ink {expected_ch1:?} \
         through `ctx.theme.ink(ctx.app_theme())`. Got {ch1:?}. If it is the window ink, the \
         detached-paint arm of `ThemeScope::paint` did not install channel 1 (the \
         retired footgun, or AP#18 revert)."
    );
    assert_eq!(
        ch2, expected_ch2,
        "B8 (channel 2): the transient must read the SCOPED Primary palette base \
         {expected_ch2:?} through `ctx.app_theme()`. Got {ch2:?}. If it is the \
         window palette, the detached-paint arm did not swap `ctx.app_theme` \
         (channel 2)."
    );
}

// ═════════════════════════════════════════════════════════════════════════
// APP-REACHABLE — a live list_view item_template using with_theme paints scoped.
// ═════════════════════════════════════════════════════════════════════════

const WINDOW: Size = Size {
    width: 520.0,
    height: 420.0,
};
const LIST_W: f32 = 300.0;
const LIST_H: f32 = 320.0;
const ROW_H: f32 = 40.0;

fn model() -> VecModel<String> {
    (0..6)
        .map(|i| format!("row {i}"))
        .collect::<Vec<_>>()
        .into()
}

/// A leaf that FILLS its rect with the theme's `surface` role
/// (`ctx.app_theme().surface`) — so the scoped surface, if installed, appears
/// as a large solid block a pixel scan
/// can count. A plain `container()` is transparent by default and would paint
/// nothing theme-derived, so a purpose-built theme-surface leaf is used.
struct ThemeSurfaceLeaf;
impl Renderable for ThemeSurfaceLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let surface = Paint::Solid(ctx.app_theme().surface);
        ctx.painter.fill_rect(bounds, &surface);
    }
}
impl Widget for ThemeSurfaceLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "B8ThemeSurfaceLeaf"
    }
}

fn list_view_bounds(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Rect {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<WidgetId, Rect> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(w) = rt.arena().get(id) {
            if w.type_name() == "ListView" {
                return bounds.get(&id).copied().expect("ListView bounds present");
            }
            let mut kids = Vec::new();
            w.children(&mut kids);
            stack.extend(kids);
        }
    }
    panic!("no ListView node reachable from root");
}

fn distinct_surface_pixels(harness: &mut HeadlessHarness<WidgetApp>, list: Rect) -> u32 {
    let (pw, ph) = harness.physical_size();
    let x0 = list.origin.x.floor().max(0.0) as u32;
    let y0 = list.origin.y.floor().max(0.0) as u32;
    let x1 = ((list.origin.x + list.size.width).ceil() as u32).min(pw);
    let y1 = ((list.origin.y + list.size.height).ceil() as u32).min(ph);
    let mut found = 0u32;
    for py in y0..y1 {
        for px in x0..x1 {
            let p = harness.pixel_at(px, py);
            if p[0].abs_diff(DISTINCT_SURFACE.r()) <= 6
                && p[1].abs_diff(DISTINCT_SURFACE.g()) <= 6
                && p[2].abs_diff(DISTINCT_SURFACE.b()) <= 6
            {
                found += 1;
            }
        }
    }
    found
}

#[test]
fn list_view_item_template_with_theme_renders_scoped() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                container().body(
                    list_view(model(), |_s: &String, _| {
                        with_theme(scope_spec(), ThemeSurfaceLeaf)
                    })
                    .row_height(ROW_H)
                    .width(Dimension::Px(LIST_W))
                    .height(Dimension::Px(LIST_H)),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 40;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let root_id = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .root()
            .expect("root set");

        let lv = list_view_bounds(&h, root_id);
        assert!(
            lv.size.width > 1.0 && lv.size.height > 1.0,
            "ListView must have a positive committed rect, got {:?}",
            lv.size
        );

        let scoped_px = distinct_surface_pixels(&mut h, lv);
        assert!(
            scoped_px > 500,
            "B8 (app-reachable): a `list_view` `item_template` wrapping its \
             content in `with_theme(distinct-surface spec, …)` must paint the \
             SCOPED surface {DISTINCT_SURFACE:?} across its rows — expected many \
             matching pixels inside the ListView bounds, got {scoped_px}. If ~0, \
             the virtualization rows painted the WINDOW surface: the \
             `ThemeScope` detached-paint bracket is missing (the retired \
             footgun / AP#18 revert)."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════
// REGRESSION PIN (GREEN) — a with_theme as REGISTERED popup content is scoped.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn registered_popup_content_with_theme_paints_scoped() {
    let (ch1, ch2) = on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ch1: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
                let ch2: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
                let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB8_0100).unwrap()));
                let (root, _h) = rt.insert_dyn_scoped(Box::new(container()));
                rt.set_root(root);
                rt.set_theme(ComputedStyle::from_theme(&Theme::light()));
                // with_theme as the REGISTERED popup content root — the migrated
                // popup pass descends it through `paint_subtree`.
                let popup = Popup::new(with_theme(
                    scope_spec(),
                    ThemeProbe {
                        ch1_ink: Rc::clone(&ch1),
                        ch2_primary_base: Rc::clone(&ch2),
                    },
                ));
                let _pid = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
                let mut painter = MockPainter::new();
                rt.tick(&[], WINDOW, &mut painter as &mut dyn Painter);
                let out = (ch1.get(), ch2.get());
                drop(rt);
                out
            })
        })
    });

    let resolved = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let scoped = resolved.root.ink(&resolved.theme);
    let window = ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light());
    assert_ne!(
        scoped, window,
        "setup invariant — scoped must differ from window"
    );
    assert_eq!(
        ch1,
        Some(scoped),
        "B8 regression pin: a `with_theme` as REGISTERED popup content must read \
         the SCOPED ink {scoped:?} — the migrated popup pass descends the \
         content through the scope-aware `paint_subtree` walk. Got {ch1:?}. If it \
         is the window ink {window:?}, the popup pass reverted to a direct \
         (non-`paint_subtree`) paint and the original footgun is back."
    );
    let scoped_base = primary_base(&resolved.theme, &resolved.root);
    assert_eq!(
        ch2,
        Some(scoped_base),
        "B8 regression pin (channel 2): the REGISTERED popup content must read the \
         SCOPED Primary palette base {scoped_base:?} through `ctx.app_theme()`. \
         Got {ch2:?}."
    );
}
