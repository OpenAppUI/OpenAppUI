//! ===========================================================================
//! **A collection paints no ground of its own** (family 4, plan §11).
//! ===========================================================================
//!
//! Measured by openapp-65: `Tree` filled its bounds with the cascaded PAGE
//! ground even inside a surface panel, so its rows measured against the page
//! colour instead of the panel's. Under the ground model a collection either
//! paints NO ground (the host's shows through) or names the ground it sits on
//! — it never repaints a different one over its host.
//!
//! The arm mounts each row host inside a `container()` filled with the
//! theme's SURFACE role and samples the pixels of the collection's box that no
//! row, label or ring covers: they must be the surface colour. A control mounts
//! the same host with no panel, where the page shows (the discriminator: a
//! host that paints the SURFACE unconditionally would pass the arm but fail the
//! control).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::HashSet;

use openapp_geo::Size;
// Pixel probes below use identity root fixtures: no ancestor scroll or transform.
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{ColorRole, Theme};
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{column, column_view, container, spacer_of};

use crate::common::on_main;
use crate::style_support::roster::{miller, sweep_tree, Build};

const WIN: Size = Size {
    width: 480.0,
    height: 320.0,
};

/// The row hosts under the ground rule: a short tree and a Miller view, each
/// taller than its rows so the box has area no row covers.
fn hosts() -> Vec<(&'static str, Build)> {
    vec![
        ("Tree", || {
            Box::new(
                openapp_widgets::Tree::new(sweep_tree(), openapp_widgets::TreeCell::display)
                    .width(300.0)
                    .height(200.0),
            )
        }),
        ("ColumnView", || {
            Box::new(
                column_view(miller(), openapp_widgets::TreeCell::display)
                    .width(300.0)
                    .height(200.0),
            )
        }),
    ]
}

fn mount(build: fn() -> Box<dyn Widget>, on_surface: bool) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let host = build();
        let panel = if on_surface {
            container().background(ColorRole::Surface).body(host)
        } else {
            container().body(host)
        };
        WidgetApp::root(column().child(spacer_of(24.0)).child(panel))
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
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The collection's box, from the arena (its type name).
fn box_of(
    h: &HeadlessHarness<WidgetApp>,
    type_name: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<_, _> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    rt.descendants(rt.root().expect("root"))
        .into_iter()
        .find(|id| {
            arena.get(*id).is_some_and(|w| {
                let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
                short.split('<').next() == Some(type_name)
            })
        })
        .and_then(|id| bounds.get(&id).copied())
        .unwrap_or_else(|| panic!("{type_name}: not laid out"))
}

/// The distinct colours of the box's LOWER half — below every row these
/// fixtures have — inside the first 100 px of its width (a Miller view's
/// column separators sit further right) and the ring inset.
fn lower_half_colours(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> HashSet<[u8; 3]> {
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let mut out = HashSet::new();
    let (x0, x1) = (
        r.origin.x as u32 + 4,
        (r.origin.x + r.size.width.min(100.0)) as u32,
    );
    let (y0, y1) = (
        (r.origin.y + r.size.height * 0.6) as u32,
        (r.origin.y + r.size.height) as u32 - 4,
    );
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y * w + x) as usize * 4;
            out.insert([rgba[o], rgba[o + 1], rgba[o + 2]]);
        }
    }
    out
}

fn rgb(c: openapp_paint::Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

#[test]
fn a_collection_on_a_surface_panel_shows_the_panel() {
    let offenders: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let surface = rgb(Theme::light().surface);
        let mut out = Vec::new();
        for (name, build) in hosts() {
            let mut h = mount(build, true);
            let r = box_of(&h, name);
            let seen = lower_half_colours(&mut h, r);
            if seen != HashSet::from([surface]) {
                out.push(format!(
                    "{name}: inside a SURFACE panel its empty box shows {seen:?}, not the panel's \
                     {surface:?} — a collection must paint no ground of its own (or name the \
                     ground it sits on), never the page over its host"
                ));
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} collection(s) repaint a ground over their host:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control: with no panel the page shows through the same box,
/// so a host that painted the SURFACE unconditionally cannot pass the arm.
#[test]
fn control_without_a_panel_the_page_shows() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let page = rgb(Theme::light().background);
        assert_ne!(
            page,
            rgb(Theme::light().surface),
            "the fixture needs two grounds"
        );
        for (name, build) in hosts() {
            let mut h = mount(build, false);
            let r = box_of(&h, name);
            let seen = lower_half_colours(&mut h, r);
            assert_eq!(
                seen,
                HashSet::from([page]),
                "{name}: with no panel the page shows"
            );
        }
    });
}

/// The corner of a SheetView's header strips — the top-left cell where the
/// column-header strip meets the row-header strip, which carries no label.
fn header_corner_colours(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> HashSet<[u8; 3]> {
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let mut out = HashSet::new();
    for y in (r.origin.y as u32 + 6)..(r.origin.y as u32 + 16) {
        for x in (r.origin.x as u32 + 10)..(r.origin.x as u32 + 30) {
            let o = (y * w + x) as usize * 4;
            out.insert([rgba[o], rgba[o + 1], rgba[o + 2]]);
        }
    }
    out
}

fn sheet() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::sheet_view(openapp_model::SparseGridModel::new())
            .width(300.0)
            .height(200.0),
    )
}

/// **A sheet's header strips paint the ground they sit on** (plan §11, routed
/// to family 4): the strips filled the cascaded PAGE ground, so inside a
/// surface panel the header chrome read as a page-coloured band. They paint no
/// ground of their own; the host's shows through.
#[test]
fn a_sheet_header_on_a_surface_panel_shows_the_panel() {
    let seen = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(sheet, true);
        let r = box_of(&h, "SheetView");
        header_corner_colours(&mut h, r)
    });
    let surface = rgb(Theme::light().surface);
    assert_eq!(
        seen,
        HashSet::from([surface]),
        "SheetView: inside a SURFACE panel its header corner shows {seen:?}, not the panel's \
         {surface:?} — the header strips must paint no ground of their own, never the page \
         over their host"
    );
}

/// Discriminator control: with no panel the page shows in the same corner.
#[test]
fn control_a_sheet_header_without_a_panel_shows_the_page() {
    let seen = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(sheet, false);
        let r = box_of(&h, "SheetView");
        header_corner_colours(&mut h, r)
    });
    assert_eq!(seen, HashSet::from([rgb(Theme::light().background)]));
}
