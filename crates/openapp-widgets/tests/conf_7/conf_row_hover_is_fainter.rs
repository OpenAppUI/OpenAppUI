//! ===========================================================================
//! **A hovered row is fainter than a quietly selected row** (family 4, the
//! owner's row-hover pick 2026-09-25: R1 LIGHTER).
//! ===========================================================================
//!
//! Measured on the owner's sheet: a row's hover wash (`on_background` @ the
//! hover token, 0x18) was byte-identical to the quiet (unfocused) selection
//! (`on_background` @ `SELECTION_INACTIVE_ALPHA`, 0x18) — a pointer over a row
//! read as "selected". The owner's pick: rows wash under the pointer, FAINTER
//! than the quiet selection, so hover, unfocused selection and focused
//! selection are three distinct looks.
//!
//! Rendered, for every stock theme, on both grounds a collection sits on
//! (`background`, `surface`), for every row host of the quiet-fill roster
//! (ListView, Tree, ColumnView, TableView, SelectableRow):
//! * the quiet selection's fill is the dominant changed colour of the host
//!   with vs without a selected row (the quiet-fill arm's measurement);
//! * the hover's fill is the dominant changed colour of the host with no
//!   selection, before vs after a REAL pointer move onto that same row (its
//!   centre = the centroid of the selection's changed pixels).
//!
//! A hover must SHOW (some pixel changes, its contrast on the ground > 1) and
//! be strictly FAINTER than the quiet selection (a lower contrast on the same
//! ground).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::HashMap;

use openapp_geo::{Alignment, Point};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;

use openapp_style::Theme;
use openapp_widget::{Sizable as _, Styled as _, Widget, WidgetApp};
use openapp_widgets::{column, container, row, spacer_of};

use crate::common::on_main;
use crate::conf_quiet_resting_fills::{cases, hex, Case, PAD, STOCK, WIN};

/// `build(wearing)` mounted exactly as the quiet-fill arm mounts it.
fn mount(
    theme: &Theme,
    ground: Color,
    build: fn(bool) -> Box<dyn Widget>,
    wearing: bool,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            container()
                .width(WIN.width)
                .height(WIN.height)
                .background(Paint::Solid(ground))
                .align(Alignment::TopLeft)
                .body(
                    column().child(spacer_of(PAD)).child(
                        row()
                            .child(spacer_of(PAD))
                            .child(container().width(420.0).body(build(wearing))),
                    ),
                ),
        )
    })
    .theme(Signal::new(theme.clone()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn dominant(counts: HashMap<[u8; 4], usize>) -> Option<Color> {
    counts
        .into_iter()
        .max_by_key(|(px, n)| (*n, *px))
        .map(|(px, _)| Color::rgba(px[0], px[1], px[2], px[3]))
}

/// `(fill, under, changed pixel count, centroid in logical px)` of the pixels
/// that differ between two frames of the same size.
fn diff(a: &[u8], b: &[u8], width: u32, scale: f32) -> Option<(Color, Color, usize, Point)> {
    let (mut fill, mut under) = (HashMap::new(), HashMap::new());
    let (mut n, mut sx, mut sy) = (0usize, 0f64, 0f64);
    for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if p != q {
            n += 1;
            sx += (i as u32 % width) as f64;
            sy += (i as u32 / width) as f64;
            *fill.entry([p[0], p[1], p[2], p[3]]).or_insert(0) += 1;
            *under.entry([q[0], q[1], q[2], q[3]]).or_insert(0) += 1;
        }
    }
    let centroid = Point::new(
        (sx / n.max(1) as f64) as f32 / scale,
        (sy / n.max(1) as f64) as f32 / scale,
    );
    Some((dominant(fill)?, dominant(under)?, n, centroid))
}

fn frame(h: &mut HeadlessHarness<WidgetApp>) -> (Vec<u8>, u32, f32) {
    let (w, _) = h.physical_size();
    (h.framebuffer_rgba(), w, w as f32 / WIN.width)
}

/// One host on one ground: the finding, if the hover is not a fainter,
/// visible look than the quiet selection.
fn check(
    theme_name: &str,
    theme: &Theme,
    ground_name: &str,
    ground: Color,
    case: &Case,
) -> Option<String> {
    let at = format!("Theme::{theme_name}() on {ground_name}: {}", case.name);
    let (with, width, scale) = frame(&mut mount(theme, ground, case.build, true));
    let mut h = mount(theme, ground, case.build, false);
    let (rest, _, _) = frame(&mut h);
    let Some((selected, under, _, row_centre)) = diff(&with, &rest, width, scale) else {
        return Some(format!(
            "{at}: the quiet selection painted nothing to measure"
        ));
    };
    h.mouse_move(row_centre);
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (hovered_frame, _, _) = frame(&mut h);
    let Some((hovered, hover_under, changed, _)) = diff(&hovered_frame, &rest, width, scale) else {
        return Some(format!(
            "{at}: a pointer on the row at {row_centre:?} changes no pixel — rows must wash under \
             the pointer"
        ));
    };
    let quiet = (selected).contrast_against(under);
    let hover = (hovered).contrast_against(hover_under);
    (hover >= quiet || hover <= 1.0).then(|| {
        format!(
            "{at}: hover {} on {} = {hover:.3}:1 is not fainter than the quiet selection {} on {} \
             = {quiet:.3}:1 ({changed} px changed)",
            hex(hovered),
            hex(hover_under),
            hex(selected),
            hex(under)
        )
    })
}

#[test]
fn a_hovered_row_is_fainter_than_a_quietly_selected_row() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let hosts = cases()
            .iter()
            .filter(|c| c.fill == "Theme::derived_selection_inactive")
            .count();
        assert_eq!(
            hosts, 5,
            "the row-host roster shrank: the arm would pass vacuously"
        );
        let mut out = Vec::new();
        for (theme_name, ctor) in STOCK {
            let theme = ctor();
            for (ground_name, ground) in
                [("background", theme.background), ("surface", theme.surface)]
            {
                for case in cases()
                    .iter()
                    .filter(|c| c.fill == "Theme::derived_selection_inactive")
                {
                    out.extend(check(theme_name, &theme, ground_name, ground, case));
                }
            }
        }
        out
    });
    assert!(
        findings.is_empty(),
        "{} row hover look(s) are not fainter than the quiet selection:\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}
