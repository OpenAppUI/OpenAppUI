//! **P4.9.6 — focus-ring boundary-stroke pixel witnesses (Groups B + C).**
//!
//! - **Group B (`fr-1`)** — `number_field` / `segmented_control` / `chip` /
//!   `combobox` *already paint* a focus ring, but their p4_22 focus cell
//!   only runs a center-ish whole-buffer `d > 0` differential that would
//!   PASS with the ring deleted. B1–B4 add the BOUNDARY witness those cells
//!   lack: the focus accent must trace a hollow frame at the widget edge.
//! - **Group C (`fr-2`)** — `breadcrumb` / `disclosure_group` / `toolbar` /
//!   `toast` / `command_palette` call `focus_ring_color(is_dark)` in
//!   production but have ZERO pixel test that the ring renders. C1–C5 are
//!   the first.
//!
//! Both groups' rings exist today, so the witnesses are GREEN-on-disk; the
//! AP#15 LOAD-BEARING proof is the named ring-branch-delete MUTATION (run
//! once at authoring, restored): deleting that widget's `focus_ring_color`
//! stroke branch RE-REDs its witness — and, for Group B, the OLD p4_22
//! center cell stays GREEN, the literal demonstration the boundary witness
//! catches a deleted ring the center cell cannot. Ring legibility cites the
//! P4.9.8 `region_contrast_ratio` pattern.

#![forbid(unsafe_code)]

#[path = "../support/toast_fixture.rs"]
mod toast_fixture;

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget, WidgetArena};
use openapp_widgets::{Breadcrumb, Combobox, DisclosureGroup};

use common::focus_ring::{assert_focus_ring_boundary, assert_focus_ring_legible, read_rgba};
use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

/// Minimum Euclidean RGB color distance the focus ring must hold from its
/// backdrop (the legibility floor for a COLORED ring — luminance-contrast
/// under-reports blue). Real rings measure ~150-200; 60 sits well above
/// noise and well below a real ring, so a faint wash / deleted ring fails.
const RING_MIN_COLOR_DIST: f64 = 60.0;

/// Widget-paint harness — identical shape to the canonical `v22_p4_22_*`
/// `paint_to_surface` (does NOT fork it). Paints `widget` into the standard
/// bounds with `bit` set on its arena id.
fn paint_to_surface<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    theme: Theme,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    paint_to_surface_target(widget, bit, theme, false)
}

fn paint_to_surface_target<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    theme: Theme,
    popup_content: bool,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    // Register the palette's real embedded editor against its concrete model
    // registry before this fixture's arena recursively installs popup children.
    openapp_text::install_default_text_model_registry_factory();
    // The recipe chooses its typed owner before the immutable view is
    // published.
    let input = if popup_content {
        openapp_widget::DetachedPaintState::OnlyChild(bit)
    } else {
        openapp_widget::DetachedPaintState::Root(bit)
    };
    let (arena, widget_id) = WidgetArena::for_detached_widget_paint(Box::new(widget), input);

    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(&theme)
            .clone()
            .scale_factor(1.0)
            .context(&mut painter as &mut dyn Painter, widget_id, &arena);
        let w = arena.get(widget_id).expect("widget");
        geometry_owner.publish_with_theme(
            w,
            bounds,
            ctx.theme.clone(),
            ctx.app_theme_handle(),
            ctx.direction,
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
        );
        openapp_signals::SignalRuntime::settle_derived();
        let geometry_ctx = {
            let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
                openapp_geo::space::Window,
            > = openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
            let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &ctx.theme;
            let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = ctx.app_theme();
            let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
            let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = widget_id;
            let __geometry_ctx_migration_0_scale_factor: f32 = 1.0;
            let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection =
                openapp_geo::LayoutDirection::Ltr;
            openapp_widget::GeometryCtx::new_detached(
                __geometry_ctx_migration_0_theme,
                __geometry_ctx_migration_0_app_theme,
                __geometry_ctx_migration_0_arena,
                __geometry_ctx_migration_0_widget_id,
                __geometry_ctx_migration_0_viewport,
                __geometry_ctx_migration_0_scale_factor,
                __geometry_ctx_migration_0_direction,
            )
        };
        geometry_ctx.prepare_detached(w, bounds);
        openapp_signals::SignalRuntime::settle_derived();
        geometry_owner.paint_body(&mut ctx, w);
    }
    drain_test_painter(painter).expect("surface")
}

/// Ordinary mounted Toast fixture with the existing host-state input. Focus
/// remains an unrelated host bit; it must not become a pill focus ring.
fn paint_toast_to_surface(bit: openapp_widget::PseudoBits, theme: Theme) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let queue = openapp_widgets::ToastQueue::new();
    queue.push(openapp_widgets::Toast::info("Hello"));

    let viewport = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::ZERO,
        size: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    };
    // Preserve this chrome fixture's established x=0 animation sample.
    queue.set_viewport_size(viewport.size);
    queue.pin_slide_coordinate_for_test(0, 0.0);
    let mut mounted = toast_fixture::ToastFixture::with_host_states(queue, viewport, &theme, bit);
    mounted.direction(openapp_geo::LayoutDirection::Ltr);
    mounted.draw(&mut painter as &mut dyn Painter);
    drain_test_painter(painter).expect("surface")
}

fn theme_for(is_dark: bool) -> Theme {
    if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    }
}

/// Shared: paint a widget idle + focused, run the boundary witness + the
/// legibility cite. `min_accent` is the per-widget accent-pixel floor.
fn witness_widget<W, B>(build: B, min_accent: usize, ctx: &str, dark: bool)
where
    W: Widget + 'static,
    B: Fn() -> W,
{
    let theme = theme_for(dark);
    let mut idle = paint_to_surface(build(), 0, theme.clone());
    let mut focused = paint_to_surface(build(), pseudo::FOCUS, theme.clone());
    let idle_f = read_rgba(&mut idle);
    let focused_f = read_rgba(&mut focused);
    let bbox = assert_focus_ring_boundary(&idle_f, &focused_f, min_accent, ctx);
    assert_focus_ring_legible(&focused_f, &mut focused, bbox, RING_MIN_COLOR_DIST, ctx);
}

fn witness_popup_content<B>(build: B, min_accent: usize, ctx: &str, dark: bool)
where
    B: Fn() -> openapp_widget::Popup,
{
    let theme = theme_for(dark);
    let mut idle = paint_to_surface_target(build(), 0, theme.clone(), true);
    let mut focused = paint_to_surface_target(build(), pseudo::FOCUS, theme.clone(), true);
    let idle_f = read_rgba(&mut idle);
    let focused_f = read_rgba(&mut focused);
    let bbox = assert_focus_ring_boundary(&idle_f, &focused_f, min_accent, ctx);
    assert_focus_ring_legible(&focused_f, &mut focused, bbox, RING_MIN_COLOR_DIST, ctx);
}

// ═════════════════════ Group B — fr-1 (ring present today) ═════════════════
// The widget bounds are (10,10,200,80); a full-bounds ring traces a long
// perimeter, so 200 accent px is a safe floor.

// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=fr-1; mechanism=focus_ring_color stroke at bounds; SEAM-WITNESS-REVERT=delete number/mod.rs:445 focus-ring branch (old p4_22 center cell stays GREEN)
#[test]
fn number_field_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                witness_widget(
                    || openapp_widgets::number_field(Signal::new(Some(0.0_f64))),
                    200,
                    &format!("number_field/{tname}"),
                    dark,
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=fr-1; mechanism=focus_ring_color stroke at bounds; SEAM-WITNESS-REVERT=delete segmented_control/mod.rs:313 focus-ring branch (old p4_22 center cell stays GREEN)
#[test]
fn segmented_control_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                let selected: Signal<&'static str> = Signal::new("a");
                witness_widget(
                    || {
                        openapp_widgets::segmented_control(selected.clone())
                            .segment("a", "A")
                            .segment("b", "B")
                    },
                    200,
                    &format!("segmented_control/{tname}"),
                    dark,
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=fr-1; mechanism=focus_ring_color stroke at bounds; SEAM-WITNESS-REVERT=delete chip/chip_widget.rs:229 focus-ring branch (old p4_22 center cell stays GREEN)
#[test]
fn chip_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                witness_widget(
                    || openapp_widgets::chip(String::from("Test")),
                    150,
                    &format!("chip/{tname}"),
                    dark,
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=fr-1; mechanism=focus_ring_color stroke at input_rect; SEAM-WITNESS-REVERT=delete combobox.rs:878 focus-ring branch (old p4_22 center cell stays GREEN)
#[test]
fn combobox_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                let text: Signal<String> = Signal::new(String::new());
                let options: Signal<Vec<&'static str>> = Signal::new(vec!["a", "b"]);
                witness_widget(
                    || {
                        Combobox::new(text.clone())
                            .options(options.clone())
                            .option_label(|s: &&'static str| (*s).to_string())
                    },
                    150,
                    &format!("combobox/{tname}"),
                    dark,
                );
            }
        });
    });
}

// ═════════════════════ Group C — fr-2 (first-ever ring pixel witness) ══════

// SEAM-TEST-TAXONOMY: kind=ship-gate; gap=fr-2; mechanism=THE focus ring on the keyboard-cursor chip; SEAM-WITNESS-REVERT=delete the cursor-chip ring in breadcrumb.rs paint
//
// w3-19 → family 4 RE-POINT: the C4 cell pinned "not focusable, the focus bit
// changes no pixel" (a ring on a node no input could focus was dead paint).
// The breadcrumb IS a Tab stop now (ruled: a keyboard user activates its
// segments), so the invariant is the ring again — THE theme ring around the
// keyboard cursor's chip (the first chip at rest), legible, like every other
// focusable control here. A chip is small, so the accent floor is its
// perimeter's, not a full-bounds ring's.
#[test]
fn breadcrumb_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                let path: Signal<Vec<&'static str>> = Signal::new(vec!["Home", "Docs"]);
                let build = || Breadcrumb::new(path.clone(), |s: &&'static str| (*s).to_string());
                assert!(
                    build().is_focusable(),
                    "breadcrumb/{tname}: a breadcrumb is a Tab stop"
                );
                witness_widget(build, 60, &format!("breadcrumb/{tname}"), dark);
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=fr-2; mechanism=focus_ring_color stroke at header_rect; SEAM-WITNESS-REVERT=delete disclosure_group.rs:459 focus-ring branch
#[test]
fn disclosure_group_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                let expanded = Signal::new(true);
                witness_widget(
                    || DisclosureGroup::new("Section", expanded.clone()),
                    150,
                    &format!("disclosure_group/{tname}"),
                    dark,
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; gap=fr-2; mechanism=a node that can never hold FOCUS paints no ring; SEAM-WITNESS-REVERT=restore a focus-ring branch in toolbar.rs paint
//
// styleable-adoption family 4 RE-POINT (not a weakening), the breadcrumb
// cell's shape: this cell pinned a whole-bar ring the toolbar painted under a
// SYNTHETIC focus bit — the bar is not focusable (its buttons are), so no real
// input could ever light it (dead paint, deleted with the family-4 plan's
// ruling: a bar is not a control). The invariant now: it is not focusable,
// and the focus bit changes no pixel — no focus accent, no ring.
#[test]
fn toolbar_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                assert!(
                    !openapp_widgets::toolbar().is_focusable(),
                    "toolbar/{tname}: the bar is not in the tab ring (its buttons are)"
                );
                let theme = theme_for(dark);
                let mut idle = paint_to_surface(openapp_widgets::toolbar(), 0, theme.clone());
                let mut focused =
                    paint_to_surface(openapp_widgets::toolbar(), pseudo::FOCUS, theme);
                let (idle_f, focused_f) = (read_rgba(&mut idle), read_rgba(&mut focused));
                assert!(
                    idle_f.rgba == focused_f.rgba,
                    "toolbar/{tname}: a focus bit it can never hold must change no pixel"
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; gap=fr-2; mechanism=a toast wears no focus of the node it paints under; SEAM-WITNESS-REVERT=restore a focus-ring branch in toast.rs paint_one_toast
//
// styleable-adoption family 4 RE-POINT (not a weakening), the breadcrumb /
// toolbar cells' shape: this cell pinned a ring every pill painted from the
// HOST's focus bit. The queue is an overlay painted under the window root, so
// those bits were the ROOT's — a focusable root ringed every toast (C9, real
// input: `conf_5::a_toast_never_wears_the_window_roots_focus_ring`). No toast
// can hold keyboard focus, so the ring is gone. The invariant now: the host's
// focus bit changes no toast pixel.
#[test]
fn toast_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                let theme = theme_for(dark);
                let mut idle = paint_toast_to_surface(0, theme.clone());
                let mut focused = paint_toast_to_surface(pseudo::FOCUS, theme);
                let (idle_f, focused_f) = (read_rgba(&mut idle), read_rgba(&mut focused));
                assert!(
                    idle_f.rgba == focused_f.rgba,
                    "toast/{tname}: the host's focus bit must change no toast pixel"
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=diagnostic→ship-gate; gap=fr-2; mechanism=focus_ring_color stroke at bounds; SEAM-WITNESS-REVERT=delete command_palette.rs:530 focus-ring branch
#[test]
fn command_palette_focus_ring_boundary_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            #[derive(Clone)]
            struct Item {
                label: String,
            }
            impl std::fmt::Display for Item {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str(&self.label)
                }
            }
            for dark in [false, true] {
                let tname = if dark { "dark" } else { "light" };
                let items: Signal<Vec<Item>> = Signal::new(vec![
                    Item {
                        label: "One".to_string(),
                    },
                    Item {
                        label: "Two".to_string(),
                    },
                ]);
                let visible: Signal<bool> = Signal::new(true);
                witness_popup_content(
                    || {
                        openapp_widgets::command_palette(visible.clone())
                            .items(items.clone())
                            .__into_popup_for_test()
                    },
                    200,
                    &format!("command_palette/{tname}"),
                    dark,
                );
            }
        });
    });
}
