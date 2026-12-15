//! **Heat 2 / U5-1 a1 — a `popup_when` mounts and unmounts with its signal
//! whatever kind of parent hosts it.**
//!
//! PopupWhen's open/close reconcile rode its `Renderable::layout`, which the
//! connected solve runs only through the no-hook LEAF arm: a childless,
//! hookless node that is not a grid child, not a full-bleed child and not the
//! window root. So the same host as a Grid cell child (a Form row field is
//! one), as the full-bleed child of a `FillContainer { full_bleed_child: true }`
//! parent (the shape Form, GridCellEditor and InlineFilePicker declare; none of
//! the three takes an arbitrary child, so a local parent declares it), or as
//! the window root never mounted its popup. The reconcile is a mount-scoped
//! effect on the host now; the kind of parent no longer matters.
//!
//! Behavioural arms (open == true ⇒ a popup on the stack, open == false ⇒
//! none, twice over): (a) Row child, (b) Grid cell child, (b') Form row field,
//! (c) full-bleed child, (d) window root. And the doc claim at the no-hook arm
//! ("built-in leaves … NEVER reach here") is made true: the built-in popup
//! owners and a bare host leave the capture-from-bridge leaf arm unreached.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use crate::common::on_main;
use openapp_geo::{Size, WidgetId};
use openapp_platform::{App as _, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    popup_when, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetApp,
    WidgetArena,
};
use openapp_widgets::{color_well, column, combobox, dropdown, form, grid, row, text};

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};

fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
}

fn draw(app: &mut WidgetApp) {
    for _ in 0..8 {
        app.draw(
            WindowId::MAIN,
            &mut openapp_paint::test_support::MockPainter::new(),
            VIEW,
        );
    }
}

fn depth(app: &WidgetApp) -> usize {
    app.runtime(WindowId::MAIN)
        .expect("main runtime")
        .popup_stack_depth()
}

/// Mount `root(host)` with a closed host, then open and close it twice.
fn mounts_and_unmounts_with_its_signal<W: Widget + 'static>(
    what: &'static str,
    root: fn(openapp_widget::PopupWhen) -> W,
) {
    on_main(move || {
        setup();
        let open = Signal::new(false);
        let o = open.clone();
        let mut app =
            WidgetApp::new(move || WidgetApp::root(root(popup_when(o.clone(), || text("probe")))));
        draw(&mut app);
        assert_eq!(
            depth(&app),
            0,
            "[U5-1 a1] {what}: a closed host mounts nothing"
        );
        for round in 0..2 {
            open.set(true);
            draw(&mut app);
            assert_eq!(
                depth(&app),
                1,
                "[U5-1 a1] {what}, round {round}: open == true must mount the popup root. The \
                 reconcile rides `Renderable::layout`, which the connected solve runs only for a \
                 no-hook leaf that is not a grid child, a full-bleed child or the window root",
            );
            open.set(false);
            draw(&mut app);
            assert_eq!(
                depth(&app),
                0,
                "[U5-1 a1] {what}, round {round}: open == false unmounts it"
            );
        }
    });
}

#[test]
fn a_row_child_mounts_and_unmounts() {
    mounts_and_unmounts_with_its_signal("(a) Row child", |host| {
        row().child(text("left")).child(host)
    });
}

#[test]
fn a_grid_cell_child_mounts_and_unmounts() {
    mounts_and_unmounts_with_its_signal("(b) Grid cell child", |host| grid().child(host));
}

#[test]
fn a_form_row_field_mounts_and_unmounts() {
    mounts_and_unmounts_with_its_signal("(b') Form row field (a Grid cell)", |host| {
        form().row("Label", host)
    });
}

#[test]
fn a_full_bleed_child_mounts_and_unmounts() {
    mounts_and_unmounts_with_its_signal("(c) full-bleed child", |host| {
        column().child(FullBleed::new(host))
    });
}

#[test]
fn the_window_root_mounts_and_unmounts() {
    mounts_and_unmounts_with_its_signal("(d) window root", |host| host);
}

/// The no-hook arm's own claim, made true: no built-in leaf enters the
/// capture-from-bridge leaf arm, the popup hosts of the owner popups
/// (Dropdown, ColorWell) and of the Combobox included.
#[test]
fn built_in_popup_hosts_never_reach_the_capture_arm() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4825_1a01).unwrap()));
            let view = rt.scope_run(|| {
                column()
                    .child(dropdown(Signal::new("a")).option("a", "Apple"))
                    .child(color_well(Signal::new(Some(openapp_paint::Color::rgb(
                        0x20, 0x80, 0xC0,
                    )))))
                    .child(combobox::<i32>(Signal::new(String::new())))
                    .child(popup_when(Signal::new(false), || text("bare")))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);
            // Heat 3 / U5-1 c deleted the arm and its counter: a childless
            // widget with no size door now trips the reconcile's debug
            // refusal, so this solve completing over every built-in popup
            // host IS the witness.
            let report = rt.shadow_parity_report_for_test(VIEW);
            assert!(
                !report.is_empty(),
                "[U5-1 a1] the connected solve placed no node for the popup-host column",
            );
        });
    });
}

/// A single-child parent declaring the full-bleed fill Form, GridCellEditor
/// and InlineFilePicker declare.
struct FullBleed {
    inline: Option<Box<dyn Widget>>,
    child: Option<WidgetId>,
}
impl FullBleed {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            inline: Some(Box::new(child)),
            child: None,
        }
    }
}
impl Renderable for FullBleed {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullBleed {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "FullBleed"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline.take() {
            self.child = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::fill().with_full_bleed_child(true))
    }
}
