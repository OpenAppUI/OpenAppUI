//! **style-one-storage — a declared PAINT-ONLY field never schedules a layout,
//! for any widget that carries the one style storage.**
//!
//! The one resolver has two read modes: paint subscribes every declared field,
//! a measure subscribes only the LAYOUT-AFFECTING ones and PEEKS the rest
//! (`openapp_style::classify`). So a bound `Signal<Color>` written after the
//! first frame must dirty the widget's PAINT and never its LAYOUT — writing a
//! colour must not re-measure a paragraph, a padding band or a whole subtree.
//!
//! Roster-driven over every `impl Styleable` widget (the shared
//! `styleable_roster`), not a hand-picked few: the layout read mode is one
//! resolver's behaviour, so one widget resolving through the paint reader on
//! its measure path is a finding here.
//!
//! # Discriminator controls
//!
//! * `a_declared_layout_field_does_relayout` — the same harness, the same
//!   roster, a declared `font_size` instead: at least one widget's write DOES
//!   set `layout_dirty`, so the negative assertion above cannot pass by the
//!   harness simply observing nothing.
//! * `harness_control_the_paint_edge_is_observed` — the colour write sets
//!   `paint_dirty` on the widgets that read a colour at all, so the sweep is
//!   reading live edges.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Runtime, Widget, WidgetId};

use crate::common::on_main;
use crate::styleable_roster::{roster, Decl};

const VIEW: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// Mount `widget` as the root of a fresh runtime and paint one frame.
fn mounted(build: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root_widget = rt.scope_run(build);
    let (root, _) = rt.insert_dyn_scoped(root_widget);
    rt.set_root(root);
    let mut p = MockPainter::default();
    rt.tick(&[], VIEW, &mut p);
    (rt, root)
}

/// `(paint_dirty, layout_dirty)` of `node` after `write` has been flushed.
fn dirty_after(build: impl FnOnce() -> Box<dyn Widget>, write: impl FnOnce()) -> (bool, bool) {
    let (mut rt, root) = mounted(build);
    write();
    let _ = rt.flush_signals();
    let bits = rt
        .arena()
        .dirty_bits_for(root)
        .expect("the mounted root has dirty bits");
    (bits.paint_dirty(), bits.layout_dirty())
}

#[test]
fn a_declared_paint_only_field_never_relayouts() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        let mut painted = Vec::new();
        for case in roster() {
            let ink = Signal::new(Color::rgb(0x11, 0x22, 0x33));
            let decl = Decl::PaintSignal(ink.clone());
            let build = case.build;
            let (paint, layout) =
                dirty_after(|| build(&decl), || ink.set(Color::rgb(0xEE, 0x22, 0x33)));
            if layout {
                offenders.push(format!(
                    "{}: writing a declared `color` (a PAINT-ONLY field) scheduled a \
                     LAYOUT — its measure path resolves through the paint reader",
                    case.name
                ));
            }
            if paint {
                painted.push(case.name);
            }
        }
        assert!(
            offenders.is_empty(),
            "{} widget(s) re-measure on a paint-only write:\n  {}",
            offenders.len(),
            offenders.join("\n  ")
        );
        assert!(
            !painted.is_empty(),
            "harness control: no widget even repainted on the colour write — the \
             sweep is observing no edges at all"
        );
    });
}

/// Discriminator: the same harness DOES see a layout edge when the declared
/// field is layout-affecting, so the negative assertion above is not vacuous.
#[test]
fn a_declared_layout_field_does_relayout() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut relaid_out = Vec::new();
        for case in roster() {
            let size = Signal::new(15.0_f32);
            let decl = Decl::LayoutSignal(size.clone());
            let build = case.build;
            let (_, layout) = dirty_after(|| build(&decl), || size.set(27.0));
            if layout {
                relaid_out.push(case.name);
            }
        }
        assert!(
            !relaid_out.is_empty(),
            "harness control: NO widget re-measured on a declared `font_size` write — \
             the sweep cannot observe a layout edge, so its paint-only sibling proves \
             nothing"
        );
        eprintln!("[paint-only sweep] font_size re-measures: {relaid_out:?}");
    });
}
