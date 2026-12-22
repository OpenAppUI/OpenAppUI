//! **One modal card layout.** `modal_dialog`, `form_dialog`, `about_dialog`, `alert` and
//! `confirm` take their card from one place (`src/modal_card.rs`), so for each of them:
//!
//! - the scrim covers the window, and the card painted on it is the outside-click boundary;
//! - a declared size (`.width(..)`) sizes the card and nothing else;
//! - content taller than the card is cut at the card, never painted over the scrim, where a
//!   click would dismiss the dialog.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Rect};
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{
    about_dialog, alert, button, column, confirm, container, form_dialog, modal_dialog, text,
    ConfirmAnswer, FormError, FormField, FormFieldKind, FormFields,
};

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};
const MARKER: Color = Color::rgb(200, 30, 120);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Modal,
    Form,
    About,
    Alert,
    Confirm,
}

const KINDS: [Kind; 5] = [
    Kind::Modal,
    Kind::Form,
    Kind::About,
    Kind::Alert,
    Kind::Confirm,
];

struct NameField(Signal<String>);

impl FormFields for NameField {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Name",
            FormFieldKind::text(self.0.clone()),
            true,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn sized(dialog: impl Sizable + Widget, width: Option<f32>) -> Box<dyn Widget> {
    match width {
        Some(width) => Box::new(dialog.width(width)),
        None => Box::new(dialog),
    }
}

fn dialog(kind: Kind, open: Signal<bool>, width: Option<f32>) -> Box<dyn Widget> {
    match kind {
        Kind::Modal => sized(
            modal_dialog(open, text("Body"))
                .title("Title")
                .action(button("OK")),
            width,
        ),
        Kind::Form => sized(
            form_dialog(open, NameField(Signal::new(String::new()))).title("Title"),
            width,
        ),
        Kind::About => sized(about_dialog(open).app_name("App").version("1.0"), width),
        Kind::Alert => sized(alert(open, "Saved").message("All changes."), width),
        Kind::Confirm => sized(confirm(open, "Delete file?").message("Forever."), width),
    }
}

/// `build`'s dialog, open over a page.
fn show(build: impl Fn(Signal<bool>) -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        let open = Signal::new(true);
        WidgetApp::root(column().child(text("page")).child_boxed(build(open)))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    let _ = h.tick_until_idle();
    h
}

/// The open dialog's outside-click boundary.
fn boundary(h: &HeadlessHarness<WidgetApp>) -> Rect<Committed> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let id = rt.dialog_stack_ids_for_test()[0];
    let (_, bounds) = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(node, _)| *node == id)
        .expect("the dialog is laid out");
    let arena = rt.arena();
    arena
        .get(id)
        .expect("the dialog is mounted")
        .mapping()
        .resolve(LayoutDirection::Ltr, bounds)
        .surface
        .expect("a modal declares its card")
}

struct Pixels {
    rgba: Vec<u8>,
    width: u32,
    scale: f32,
}

impl Pixels {
    fn of(h: &mut HeadlessHarness<WidgetApp>) -> Self {
        let (width, _) = h.physical_size();
        Self {
            rgba: h.framebuffer_rgba().to_vec(),
            width,
            scale: width as f32 / WIN.width,
        }
    }

    fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let (x, y) = ((x * self.scale) as u32, (y * self.scale) as u32);
        let i = ((y * self.width + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }
}

// SEAM-TEST-TAXONOMY: cell=D5 × L5; kind=geometry-invariant; mechanism=for each of the five modal dialogs, fitted and with a declared width: the scrim dims every corner of the window, the card is painted exactly inside the outside-click boundary, the boundary is centered, and a declared width is the card's width
#[test]
fn the_painted_card_is_the_outside_click_boundary() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        for kind in KINDS {
            for width in [None, Some(420.0)] {
                let mut h = show(move |open| dialog(kind, open, width));
                let card = boundary(&h);
                let px = Pixels::of(&mut h);
                let (l, t) = (card.origin.x, card.origin.y);
                let (r, b) = (l + card.size.width, t + card.size.height);
                let mut fail = |what: String| f.push(format!("{kind:?} width {width:?}: {what}"));

                if width.is_some_and(|w| w != card.size.width) {
                    fail(format!("the card is {} wide", card.size.width));
                }
                if width.is_none() && card.size.width > WIN.width * 0.5 {
                    fail(format!("the card does not fit its content: {card:?}"));
                }
                if (l + r - WIN.width).abs() > 0.01 || (t + b - WIN.height).abs() > 0.01 {
                    fail(format!("the boundary is not centered: {card:?}"));
                }
                let scrim = px.at(4.0, WIN.height - 4.0);
                for (x, y) in [(WIN.width - 4.0, 4.0), (WIN.width - 4.0, WIN.height - 4.0)] {
                    if px.at(x, y) != scrim || scrim == [255; 3] {
                        fail(format!(
                            "({x}, {y}) is {:?} and the bottom left is {scrim:?}: the scrim does not cover the window",
                            px.at(x, y)
                        ));
                    }
                }
                // Inside each edge, clear of the content: the card's surface. Outside: not.
                let (mx, my) = (l + card.size.width / 2.0, t + card.size.height / 2.0);
                for (inside, outside) in [
                    ((l + 2.0, my), (l - 2.0, my)),
                    ((r - 2.0, my), (r + 2.0, my)),
                    ((mx, t + 2.0), (mx, t - 2.0)),
                    ((mx, b - 2.0), (mx, b + 2.0)),
                ] {
                    let (i, o) = (px.at(inside.0, inside.1), px.at(outside.0, outside.1));
                    if i != [255; 3] || o == [255; 3] {
                        fail(format!(
                            "at the edge near {inside:?} the pixels are {i:?} inside and {o:?} outside: the painted card is not {card:?}"
                        ));
                    }
                }
            }
        }
        assert!(f.is_empty(), "[one card] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=a confirm with a declared width answers Confirmed when its Confirm button is clicked (the click lands inside the outside-click boundary, so it is not a dismissal)
#[test]
fn a_sized_confirm_answers_its_confirm_button() {
    crate::common::on_main(|| {
        let answers = Rc::new(RefCell::new(Vec::new()));
        let log = answers.clone();
        let mut h = show(move |open| {
            let ask = confirm(open, "Delete file?").confirm_label("Delete");
            let log = log.clone();
            ask.answered().listen(move |a| log.borrow_mut().push(*a));
            Box::new(ask.width(420.0))
        });
        let delete = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let buttons: Vec<_> = rt
                .find(
                    openapp_platform::query::Query::type_name("Button")
                        .in_subtree(rt.dialog_stack_ids_for_test()[0]),
                )
                .into_iter()
                .collect();
            h.widget_bounds(*buttons.last().expect("the Confirm button is last"))
                .expect("the Confirm button is laid out")
        };
        let _ = h.click_at(Point::new(
            delete.origin.x + delete.size.width / 2.0,
            delete.origin.y + delete.size.height / 2.0,
        ));
        let _ = h.tick_until_idle();
        assert_eq!(*answers.borrow(), vec![ConfirmAnswer::Confirmed]);
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L5; kind=geometry-invariant; mechanism=content taller than a modal's card is painted down to the card's edge and not below it
#[test]
fn content_is_cut_at_the_card() {
    crate::common::on_main(|| {
        let mut h = show(|open| {
            Box::new(
                modal_dialog(
                    open,
                    column().child(
                        container()
                            .width(300.0)
                            .min_height(500.0)
                            .background(MARKER),
                    ),
                )
                .height(200.0),
            )
        });
        let card = boundary(&h);
        let px = Pixels::of(&mut h);
        let (x, bottom) = (WIN.width / 2.0, card.origin.y + card.size.height);
        let marker = [MARKER.r(), MARKER.g(), MARKER.b()];
        assert_eq!(card.size.height, 200.0);
        assert_eq!(px.at(x, bottom - 2.0), marker, "the content overflows");
        assert_ne!(
            px.at(x, bottom + 2.0),
            marker,
            "the content is painted over the scrim"
        );
    });
}
