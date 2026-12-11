//! alert / confirm — a modal that interrupts with a message and answers through an Event.
//!
//! Both are thin templates over [`ModalDialog`]
//! (focus trap, Escape, outside click, the default action, the mirrored
//! action row, focus back to the opener), published as an
//! [`AxRole::AlertDialog`] named by the title and described by the message.
//!
//! - [`alert`] — a title, a message and one OK button.
//! - [`confirm`] — a title, a message, Cancel and Confirm; it answers through
//!   [`Confirm::answered`] exactly once per opening: `Confirmed` from the
//!   Confirm button, `Cancelled` from every other ending (the Cancel button,
//!   Escape, an outside click, the app writing `open := false`).
//!
//! The `open` signal stays the one close channel: every ending writes
//! `open := false`. Return runs the default button — Confirm, or Cancel on a
//! [`Confirm::destructive`] confirm (Return never deletes); the initial focus
//! follows it.
//!
//! ```ignore
//! let open = Signal::new(false);
//! let ask = confirm(open.clone(), "Delete file?")
//!     .message("This cannot be undone.")
//!     .confirm_label("Delete")
//!     .destructive();
//! ask.answered().listen(|a| if *a == ConfirmAnswer::Confirmed { delete() });
//! ```

use std::cell::Cell;
use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::space::{Committed, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_signals::{
    derived, guarded_effect, EffectHandle, Event, EventSubscription, MaybeSignal, Signal,
};
use openapp_widget::{
    Accessible, ChildSlot, PaintCtx, Renderable, TaffyStyleContribution, Widget, WidgetArena,
};

use crate::bundled_i18n::tr;
use crate::button::{button, Button, ButtonVariant};
use crate::column::column;
use crate::dialog::{center_card_in, ModalDialog};
use crate::text::text;

/// How a [`confirm`] ended — fired once per opening by [`Confirm::answered`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAnswer {
    /// The Confirm button (a click, or Return when it is the default).
    Confirmed,
    /// Every other ending: the Cancel button, Escape, an outside click, or
    /// the app closing it (`open := false`).
    Cancelled,
}

/// One button of the action row: its label, rank, and what activating it does.
struct Action {
    label: MaybeSignal<String>,
    variant: ButtonVariant,
    on_click: Rc<dyn Fn()>,
}

/// What `alert` and `confirm` share: the modal's content, and the dialog it
/// is assembled into when the template registers its children.
///
/// The template IS the modal (`AboutDialog`'s shape): the inner
/// `ModalDialog` hands its modal control over ([`ModalDialog::into_wrapped_fitting`]),
/// so the runtime mounts, window-anchors and dismisses the template, and the
/// template places the inner dialog — which lays out its panel, message and
/// action row — over its whole box.
struct Template {
    /// The app's accessibility declaration, written onto the inner dialog's
    /// own when it is assembled (the dialog node is the template's node).
    ax: openapp_widget::AxDecl,
    open: openapp_signals::SignalBinding<bool>,
    title: MaybeSignal<String>,
    message: Option<MaybeSignal<String>>,
    /// The assembled `ModalDialog`; empty until [`Widget::register_children`].
    dialog: ChildSlot<ModalDialog>,
    /// The inner dialog's modal control, its panel sizing and its fit cache,
    /// handed over when it is assembled.
    modal: Option<(
        openapp_widget::ModalControl,
        openapp_widget::LayoutStyle,
        Signal<Option<Size>>,
    )>,
    /// The action buttons' `clicked()` subscriptions, owned for the dialog's lifetime.
    subscriptions: Vec<EventSubscription>,
}

impl Template {
    fn new(
        open: impl Into<openapp_signals::SignalBinding<bool>>,
        title: MaybeSignal<String>,
    ) -> Self {
        let open = open.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            open,
            title,
            message: None,
            dialog: ChildSlot::default(),
            modal: None,
            subscriptions: Vec::new(),
        }
    }

    /// Assemble the dialog — `row` first, `default` last (the default action
    /// joins the row last, takes the initial focus and answers Return) — and
    /// insert it. The message's node becomes the dialog's description.
    fn register(&mut self, arena: &mut WidgetArena, row: Vec<Action>, default: Action) {
        if self.modal.is_some() {
            return;
        }
        let mut subscriptions = Vec::new();
        let mut make = |action: Action| -> Button {
            let b = button(action.label).variant(action.variant);
            let on_click = action.on_click;
            subscriptions.push(b.clicked().subscribe(move |_| on_click()));
            b
        };
        let (open, title, message) = (self.open.clone(), self.title.clone(), self.message.clone());
        let declared = self.ax.clone();
        // Outside a build session: every child is held as a value and
        // realized when the dialog is inserted below.
        let dialog = openapp_widget::build_arena::paint_build(|| {
            let body = match message {
                Some(message) => column().child(text(message)),
                None => column(),
            };
            let mut dialog = ModalDialog::new(open, body)
                .title(title)
                .accessibility_role(AxRole::AlertDialog);
            declared.declare_onto(dialog.ax_decl_mut());
            for action in row {
                dialog = dialog.action(make(action));
            }
            dialog.default_action(make(default))
        });
        let (dialog, control, card_sizing, fit) = dialog.into_wrapped_fitting();
        self.modal = Some((control, card_sizing, fit));
        self.subscriptions = subscriptions;
        self.dialog = ChildSlot::deferred(dialog);
        let Some(dialog) = self.dialog.realize(arena) else {
            return;
        };
        // The body is the dialog's one Column child; its one child is the message.
        let mut kids = Vec::new();
        arena.structural_children(dialog, &mut kids);
        let body = kids
            .into_iter()
            .find(|id| arena.get(*id).is_some_and(|w| w.type_name() == "Column"));
        let mut lines = Vec::new();
        if let Some(body) = body {
            arena.structural_children(body, &mut lines);
        }
        if let [message] = lines[..] {
            arena.set_accessibility_described_by(dialog, message);
        }
    }

    /// The inner dialog, shown or not: like a `ModalDialog`'s own children it
    /// stays in the tree, and [`Self::mapping`]'s visibility hides it.
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.dialog.id());
    }

    /// The outside-click panel: the inner dialog's fitted panel over this box,
    /// else — only on a cold, unmeasured frame — its declared panel; hidden
    /// while `open` is false.
    fn mapping(&self) -> openapp_widget::Mapping {
        let Some((_, card_sizing, fit)) = &self.modal else {
            return openapp_widget::Mapping::new();
        };
        let surface = openapp_widget::MappingValue::<Option<Size>>::from(fit.clone())
            .zip::<openapp_widget::LayoutStyle>(*card_sizing)
            .with_bounds(|(fit, sizing), bounds| {
                Some(match fit {
                    Some(size) => center_card_in(bounds, size),
                    None => openapp_widget::dialog_panel_rect(bounds, &sizing),
                })
            });
        openapp_widget::Mapping::new()
            .surface(surface)
            .visible(self.open.read_only())
    }

    /// Before assembly the template fills the box it is given; after, it
    /// places its dialog itself ([`Self::placement`]).
    fn taffy_style_contribution(&self) -> TaffyStyleContribution {
        if self.dialog.child().is_none() {
            return TaffyStyleContribution::IntrinsicFill;
        }
        TaffyStyleContribution::structural(openapp_widget::OwnSize::Auto, Vec::new())
    }

    /// The inner dialog over the whole box: its own paint draws the scrim and
    /// the panel, its own placement the message and the action row.
    fn placement(&self, own_solved_size: Size) -> Option<openapp_widget::StructuralPlacement> {
        let dialog = self.dialog.child()?;
        let rect = Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(openapp_widget::StructuralPlacement::new(vec![
            openapp_widget::StructuralChildPlacement::new(dialog.id(), rect),
        ]))
    }
}

/// The catalog's "OK", live (it follows the window's language).
fn ok_word() -> MaybeSignal<String> {
    derived(|| tr!("alert-ok").into_owned()).into()
}

/// The catalog's "Cancel", live.
fn cancel_word() -> MaybeSignal<String> {
    derived(|| tr!("alert-cancel").into_owned()).into()
}

/// A modal message with one OK button, a thin template over [`ModalDialog`];
/// OK, Escape or an outside click closes it by writing `open := false`.
pub struct Alert {
    template: Template,
    sizing: openapp_widget::LayoutStyle,
    ok_label: MaybeSignal<String>,
}

/// A modal question with Cancel and Confirm that answers exactly once per
/// opening through [`Confirm::answered`]: `Confirmed` from the Confirm
/// button, `Cancelled` from every other ending.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Confirm {
    template: Template,
    sizing: openapp_widget::LayoutStyle,
    confirm_label: MaybeSignal<String>,
    cancel_label: MaybeSignal<String>,
    destructive: bool,
    answers: Event<ConfirmAnswer>,
    /// Set by the opening's answer; cleared when the modal opens again.
    answered: Rc<Cell<bool>>,
    /// Answers `Cancelled` on a close no button answered (Escape, an outside
    /// click, `open := false`).
    _close_edge: EffectHandle,
}

/// An alert over `open`: shown while `open` is `true`; OK, Return, Escape and
/// an outside click write `open := false`.
pub fn alert(
    open: impl Into<openapp_signals::SignalBinding<bool>>,
    title: impl Into<MaybeSignal<String>>,
) -> Alert {
    let open = open.into();
    Alert {
        template: Template::new(open, title.into()),
        sizing: openapp_widget::LayoutStyle::default(),
        ok_label: ok_word(),
    }
}

/// A confirm over `open`: shown while `open` is `true`; every ending writes
/// `open := false` and fires [`Confirm::answered`] once.
pub fn confirm(
    open: impl Into<openapp_signals::SignalBinding<bool>>,
    title: impl Into<MaybeSignal<String>>,
) -> Confirm {
    let open = open.into();
    let answers = Event::new();
    let answered = Rc::new(Cell::new(false));
    let close_edge = {
        let (open, answers, answered) = (open.clone(), answers.clone(), answered.clone());
        let was_open = Cell::new(false);
        guarded_effect(move || {
            let is_open = open.get();
            if is_open {
                // An open confirm is an opening no one has answered: a button
                // answers and closes in one step, so `answered` seen while open
                // is a close and reopen this run did not see apart (an app
                // asking again from its answer handler).
                answered.set(false);
            } else if was_open.get() && !answered.replace(true) {
                answers.fire(ConfirmAnswer::Cancelled);
            }
            was_open.set(is_open);
        })
    };
    Confirm {
        template: Template::new(open, title.into()),
        sizing: openapp_widget::LayoutStyle::default(),
        confirm_label: ok_word(),
        cancel_label: cancel_word(),
        destructive: false,
        answers,
        answered,
        _close_edge: close_edge,
    }
}

impl Alert {
    /// The message under the title (the dialog's accessible description).
    pub fn message(mut self, message: impl Into<MaybeSignal<String>>) -> Self {
        self.template.message = Some(message.into());
        self
    }

    /// The OK button's label (default: the catalog's "OK").
    pub fn ok_label(mut self, label: impl Into<MaybeSignal<String>>) -> Self {
        self.ok_label = label.into();
        self
    }
}

impl Confirm {
    /// The message under the title (the dialog's accessible description).
    pub fn message(mut self, message: impl Into<MaybeSignal<String>>) -> Self {
        self.template.message = Some(message.into());
        self
    }

    /// The Confirm button's label (default: the catalog's "OK").
    pub fn confirm_label(mut self, label: impl Into<MaybeSignal<String>>) -> Self {
        self.confirm_label = label.into();
        self
    }

    /// The Cancel button's label (default: the catalog's "Cancel").
    pub fn cancel_label(mut self, label: impl Into<MaybeSignal<String>>) -> Self {
        self.cancel_label = label.into();
        self
    }

    /// Confirm does something that cannot be undone: it paints the
    /// destructive rank ([`ButtonVariant::Destructive`]), and Cancel becomes
    /// the default — Return answers `Cancelled` and the focus starts on Cancel.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// The answer, fired once per opening (see [`ConfirmAnswer`]).
    pub fn answered(&self) -> Event<ConfirmAnswer> {
        self.answers.clone()
    }

    /// A button that answers `answer` (unless the opening already answered)
    /// and closes the confirm.
    fn answer(
        &self,
        answer: ConfirmAnswer,
        label: MaybeSignal<String>,
        variant: ButtonVariant,
    ) -> Action {
        let (open, answers, answered) = (
            self.template.open.clone(),
            self.answers.clone(),
            self.answered.clone(),
        );
        Action {
            label,
            variant,
            on_click: Rc::new(move || {
                if !answered.replace(true) {
                    answers.fire(answer);
                }
                open.set(false);
            }),
        }
    }
}

/// The shared accessibility builders: rename the alert dialog, give it
/// another role, or hide it. The declaration lands on the dialog node the
/// alert publishes (an `AlertDialog` named by its title otherwise).
impl Accessible for Alert {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.template.ax
    }
}

/// The shared accessibility builders, as on [`Alert`].
impl Accessible for Confirm {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.template.ax
    }
}

/// A template has no ink of its own: the runtime paints its dialog.
impl Renderable for Alert {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}

impl openapp_widget::Sizable for Alert {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Alert {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Alert"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        self.template.children(out);
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        let open = self.template.open.clone();
        let ok = Action {
            label: self.ok_label.clone(),
            variant: ButtonVariant::Primary,
            on_click: Rc::new(move || open.set(false)),
        };
        self.template.register(arena, Vec::new(), ok);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.template.dialog.forget(id);
    }

    /// The template is the modal: the runtime mounts it (focus trap, dialog
    /// stack, Escape / outside click) off the inner dialog's control.
    fn as_modal_control(&self) -> Option<openapp_widget::ModalControl> {
        self.template
            .modal
            .as_ref()
            .map(|(control, _, _)| control.clone())
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        self.template.mapping()
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::window_rooted(
            "a modal template: the runtime commits its box at the window rect and solves it in its own overlay tree",
        ))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(self.template.taffy_style_contribution())
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.template.placement(own_solved_size)
    }
}

/// A template has no ink of its own: the runtime paints its dialog.
impl Renderable for Confirm {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}

impl openapp_widget::Sizable for Confirm {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Confirm {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Confirm"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        self.template.children(out);
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        let rank = if self.destructive {
            ButtonVariant::Destructive
        } else {
            ButtonVariant::Primary
        };
        let confirm = self.answer(ConfirmAnswer::Confirmed, self.confirm_label.clone(), rank);
        let cancel = self.answer(
            ConfirmAnswer::Cancelled,
            self.cancel_label.clone(),
            ButtonVariant::Secondary,
        );
        // The default joins the row last: Confirm, or Cancel when destructive.
        let (row, default) = if self.destructive {
            (vec![confirm], cancel)
        } else {
            (vec![cancel], confirm)
        };
        self.template.register(arena, row, default);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.template.dialog.forget(id);
    }

    /// The template is the modal: the runtime mounts it (focus trap, dialog
    /// stack, Escape / outside click) off the inner dialog's control.
    fn as_modal_control(&self) -> Option<openapp_widget::ModalControl> {
        self.template
            .modal
            .as_ref()
            .map(|(control, _, _)| control.clone())
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        self.template.mapping()
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::window_rooted(
            "a modal template: the runtime commits its box at the window rect and solves it in its own overlay tree",
        ))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(self.template.taffy_style_contribution())
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.template.placement(own_solved_size)
    }
}
