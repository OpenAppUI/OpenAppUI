//! **w5-62 — the dialog action tier: rank, fit, one action row, a default
//! action (G102 + G104).**
//!
//! Measured on sniff db8606c5a (1000 × 700 window) before this card:
//!
//! * every action of every dialog painted as an identical Primary pill —
//!   FormDialog's Apply AND Cancel (bare `button(..)`), the About `OK`, the
//!   caller's confirm pair;
//! * FormDialog, the ModalDialog compositions and About sat in a fixed 60 %
//!   card: a two-field form left a wide empty band under its action row;
//! * the non-modal `Dialog` stacked its actions VERTICALLY at full width;
//! * a just-opened modal focused nothing, so Return did nothing at all; in a
//!   focused single-line field Return bubbled and nobody took it.
//!
//! The tier's invariants, each through the real runtime:
//!
//! * **rank** — FormDialog's Apply paints as a Primary button, its Cancel as
//!   a Secondary one (a stock button of each variant is the reference);
//! * **fit** — a dialog's card ends where its content does: the band under
//!   the action row equals the card's inset beside it (the card padding),
//!   never a leftover of a 60 % card;
//! * **one action row** — `Dialog`'s actions share one row, right-aligned;
//! * **default action** — Return on a JUST-OPENED dialog runs its default
//!   action (FormDialog: Apply; About: OK; a ModalDialog's
//!   `default_action(button)`, never a disabled one), Return in a focused
//!   single-line field does the same, a focused multi-line editor keeps its
//!   Return, and Esc still dismisses without applying;
//! * **initial focus** — every open (a reopen too) takes the dialog's
//!   declared initial focus (a form: the first focus stop of its body, of any
//!   field kind), and its ring follows the OPENING modality (a
//!   click-opened dialog shows none, a keyboard-opened one does);
//! * **the caller's pair** — `FormDialog::actions(apply, cancel)` replaces
//!   the stock pair and drives the dialog's Apply / Cancel bodies;
//! * **the card holds its row** — a fitted card is never narrower than its
//!   action row, and a form's fields take the form-field band.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp, WidgetArena, WidgetId};
use openapp_widgets::{
    about_dialog, button, column, dialog, modal_dialog, text, ButtonVariant, FormDialog, FormError,
    FormField, FormFieldKind, FormFields,
};

/// A case's fixture builder.
type Build = fn() -> Box<dyn Widget>;

const WIN: Size = Size {
    width: 1000.0,
    height: 700.0,
};

struct TwoFields {
    name: Signal<String>,
    city: Signal<String>,
}

impl FormFields for TwoFields {
    type Values = (String, String);
    fn values(&self) -> (String, String) {
        (self.name.peek(), self.city.peek())
    }
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Name", FormFieldKind::text(self.name.clone()), false),
            FormField::new("City", FormFieldKind::text(self.city.clone()), false),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn two_fields() -> TwoFields {
    TwoFields {
        name: Signal::new(String::new()),
        city: Signal::new(String::new()),
    }
}

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app =
        WidgetApp::new(move || WidgetApp::root(column().child(text("page")).child_boxed(build())));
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

fn walk(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        walk(arena, k, out);
    }
}

/// Every mounted `Button`'s committed rect, in tree order (the dialog stack
/// first, then the page).
fn buttons(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let mut ids = Vec::new();
    for root in rt.dialog_stack_ids_for_test().into_iter().chain(rt.root()) {
        walk(&rt.arena(), root, &mut ids);
    }
    let mut seen = Vec::new();
    ids.into_iter()
        .filter(|id| {
            rt.arena()
                .get(*id)
                .is_some_and(|w| w.type_name() == "Button")
        })
        .filter_map(|id| h.widget_bounds(id))
        .filter(|r| {
            let fresh = !seen.contains(r);
            seen.push(*r);
            fresh
        })
        .collect()
}

fn px(h: &mut HeadlessHarness<WidgetApp>, p: Point) -> [u8; 3] {
    let (w, _) = h.physical_size();
    let fb = h.framebuffer_rgba();
    let o = ((p.y as u32 * w + p.x as u32) * 4) as usize;
    [fb[o], fb[o + 1], fb[o + 2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| x.abs_diff(*y) <= 4)
}

/// A button's fill: a pixel just inside its leading edge, mid-height (clear
/// of the label, which is centred).
fn fill_of(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> [u8; 3] {
    px(
        h,
        Point::new(r.origin.x + 4.0, r.origin.y + r.size.height * 0.5),
    )
}

/// The card's inset beside and below `last` (the last action) and the card's
/// full height: how far the card surface continues to the right of and below
/// the action, and — along the right padding band, a column no content
/// reaches — from the card's top edge to its bottom edge. Scans the card's own
/// colour from just outside the action.
fn card_insets(h: &mut HeadlessHarness<WidgetApp>, last: Rect) -> (f32, f32, f32) {
    let right = last.origin.x + last.size.width;
    let bottom = last.origin.y + last.size.height;
    let mid_y = last.origin.y + last.size.height * 0.5;
    let surface = px(h, Point::new(right + 2.0, mid_y));
    let mut x = right + 2.0;
    while x < WIN.width - 1.0 && near(px(h, Point::new(x + 1.0, mid_y)), surface) {
        x += 1.0;
    }
    let cx = last.origin.x + 4.0;
    let mut y = bottom + 2.0;
    while y < WIN.height - 1.0 && near(px(h, Point::new(cx, y + 1.0)), surface) {
        y += 1.0;
    }
    let (beside, below) = (x + 1.0 - right, y + 1.0 - bottom);
    let band_x = right + beside * 0.5;
    let mut top = mid_y;
    while top > 1.0 && near(px(h, Point::new(band_x, top - 1.0)), surface) {
        top -= 1.0;
    }
    let mut foot = mid_y;
    while foot < WIN.height - 1.0 && near(px(h, Point::new(band_x, foot + 1.0)), surface) {
        foot += 1.0;
    }
    (beside, below, foot + 1.0 - top)
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=FormDialog's Apply paints as a Primary button and its Cancel as a Secondary one — each compared with a stock button of that variant rendered in the same window
#[test]
fn form_dialog_ranks_apply_over_cancel() {
    crate::common::on_main(|| {
        let mut reference = mount(|| {
            Box::new(
                openapp_widgets::row()
                    .child(button("Primary"))
                    .child(button("Secondary").variant(ButtonVariant::Secondary)),
            )
        });
        let refs = buttons(&reference);
        let (primary, secondary) = (
            fill_of(&mut reference, refs[0]),
            fill_of(&mut reference, refs[1]),
        );
        let mut h =
            mount(|| Box::new(FormDialog::new(Signal::new(true), two_fields()).title("Add")));
        let actions = buttons(&h);
        let (cancel, apply) = (actions[actions.len() - 2], actions[actions.len() - 1]);
        let (cancel_fill, apply_fill) = (fill_of(&mut h, cancel), fill_of(&mut h, apply));
        assert!(
            near(apply_fill, primary) && near(cancel_fill, secondary),
            "[w5-62] FormDialog must rank its actions: Apply {apply_fill:?} should be the Primary fill \
             {primary:?}, Cancel {cancel_fill:?} the Secondary fill {secondary:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=fit is the tier's default — FormDialog, a ModalDialog confirm composition and AboutDialog end their card where their content ends: the card band below the last action equals the card inset beside it (the card padding), never the leftover of a 60 % card
#[test]
fn every_modal_dialog_fits_its_content_by_default() {
    crate::common::on_main(|| {
        let cases: [(&str, Build); 3] = [
            ("FormDialog", || {
                Box::new(FormDialog::new(Signal::new(true), two_fields()).title("Add"))
            }),
            ("ModalDialog (confirm)", || {
                Box::new(
                    modal_dialog(Signal::new(true), text("Delete this item?"))
                        .title("Delete")
                        .action(button("Cancel"))
                        .action(button("Delete")),
                )
            }),
            ("AboutDialog", || {
                Box::new(
                    about_dialog(Signal::new(true))
                        .app_name("Probe")
                        .version("1.0"),
                )
            }),
        ];
        let mut failures = Vec::new();
        for (name, build) in cases {
            let mut h = mount(build);
            let last = *buttons(&h).last().expect("the dialog has an action");
            let (beside, below, height) = card_insets(&mut h, last);
            if (below - beside).abs() > 2.0 {
                failures.push(format!(
                    "{name}: {below} px of card below the action row vs a {beside} px inset beside it — the card does not end at its content"
                ));
            }
            // A small content in a fitted card leaves the scrim well visible:
            // the card is not the 60 % default any more (R1). The scan stops
            // at the card's edge ink, so a 60 % card measures a few px short.
            let sixty = WIN.height * openapp_widget::DEFAULT_DIALOG_FRACTION;
            if height >= sixty - 8.0 {
                failures.push(format!(
                    "{name}: the card is {height} px tall — the 60 % default ({sixty} px), not its content"
                ));
            }
        }
        assert!(failures.is_empty(), "[w5-62]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=geometry-invariant; mechanism=the non-modal Dialog lays its actions out as ONE row (shared centre line, declaration order left to right, trailing-aligned), the FormDialog / ModalDialog action-row composition
#[test]
fn dialog_actions_share_one_row() {
    crate::common::on_main(|| {
        let h = mount(|| {
            Box::new(
                dialog(text("Save changes?"))
                    .title("Save")
                    .action(button("Don't Save"))
                    .action(button("Save")),
            )
        });
        let b = buttons(&h);
        let (first, second) = (b[0], b[1]);
        let same_row = ((first.origin.y + first.size.height * 0.5)
            - (second.origin.y + second.size.height * 0.5))
            .abs()
            < 0.5;
        let ordered = first.origin.x + first.size.width <= second.origin.x;
        assert!(
            same_row && ordered,
            "[w5-62] Dialog's actions must share one row, left to right: {first:?} then {second:?}"
        );
    });
}

/// Mount a FormDialog, press `keys`, report (applied, cancelled, visible).
fn form_keys(keys: &[Key]) -> (usize, usize, bool) {
    let applied = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let cancelled = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let visible = Signal::new(true);
    let (a, c, v) = (applied.clone(), cancelled.clone(), visible.clone());
    let mut h = mount(move || {
        let d = FormDialog::new(v.clone(), two_fields()).title("Add");
        let (a, c) = (a.clone(), c.clone());
        d.applied().listen(move |_| a.set(a.get() + 1));
        d.cancelled().listen(move |_| c.set(c.get() + 1));
        Box::new(d)
    });
    for key in keys {
        let _ = h.press_key(key.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    (applied.get(), cancelled.get(), visible.peek())
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=G104 — Return on a JUST-OPENED FormDialog runs its default action (Apply: applied fires, the dialog closes) with no prior focus move; Esc still dismisses as a cancel
#[test]
fn return_on_a_just_opened_form_dialog_applies() {
    crate::common::on_main(|| {
        let on_return = form_keys(&[Key::Enter]);
        let on_escape = form_keys(&[Key::Escape]);
        assert!(
            on_return == (1, 0, false) && on_escape == (0, 1, false),
            "[w5-62] Return on a just-opened FormDialog must apply and close ((applied, cancelled, \
             visible) = (1, 0, false)): got {on_return:?}; Esc must cancel and close (0, 1, false): \
             got {on_escape:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=G104 — Return in a focused single-line field (which leaves plain Enter unconsumed since w3-33) bubbles to the FormDialog and runs its default action
#[test]
fn return_in_a_focused_single_line_field_applies() {
    crate::common::on_main(|| {
        // Tab moves focus into a field (the first one before the tier's initial
        // focus, the second after it — both single-line), then Return in it.
        let got = form_keys(&[Key::Tab, Key::Enter]);
        assert!(
            got == (1, 0, false),
            "[w5-62] Return in a focused single-line FormDialog field must apply and close: got \
             (applied, cancelled, visible) {got:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=G104 — Return on a JUST-OPENED AboutDialog activates its default (and only) action, OK, which closes it
#[test]
fn return_on_a_just_opened_about_dialog_closes_it() {
    crate::common::on_main(|| {
        let visible = Signal::new(true);
        let v = visible.clone();
        let mut h =
            mount(move || Box::new(about_dialog(v.clone()).app_name("Probe").version("1.0")));
        let _ = h.press_key(Key::Enter);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !visible.peek(),
            "[w5-62] Return on a just-opened AboutDialog must activate OK (its default action) and close it"
        );
    });
}

fn counter() -> (Rc<Cell<usize>>, impl Fn() + Clone + 'static) {
    let n = Rc::new(Cell::new(0usize));
    let m = n.clone();
    (n, move || m.set(m.get() + 1))
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=`FormDialog::actions(apply, cancel)` replaces the stock pair with the caller's own buttons (labels, rank) and those buttons drive the dialog's Apply and Cancel bodies: a click on the caller's apply applies and closes, on its cancel cancels and closes
#[test]
fn form_dialog_actions_reach_the_callers_pair() {
    crate::common::on_main(|| {
        let run = |pick_apply: bool| {
            let (applied, on_applied) = counter();
            let (cancelled, on_cancelled) = counter();
            let visible = Signal::new(true);
            let v = visible.clone();
            let mut h = mount(move || {
                let d = FormDialog::new(v.clone(), two_fields())
                    .title("Add")
                    .actions(
                        button("Add city").variant(ButtonVariant::Primary),
                        button("Discard").variant(ButtonVariant::Secondary),
                    );
                let (a, c) = (on_applied.clone(), on_cancelled.clone());
                d.applied().listen(move |_| a());
                d.cancelled().listen(move |_| c());
                Box::new(d)
            });
            let b = buttons(&h);
            let dialog_buttons = b.len();
            let (cancel, apply) = (b[b.len() - 2], b[b.len() - 1]);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = if pick_apply { apply } else { cancel };
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let r: Rect = __w606_input_1;

                let at = Point::new(
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            (
                dialog_buttons,
                applied.get(),
                cancelled.get(),
                visible.peek(),
            )
        };
        let on_apply = run(true);
        let on_cancel = run(false);
        assert!(
            on_apply == (2, 1, 0, false) && on_cancel == (2, 0, 1, false),
            "[w5-62] FormDialog::actions: the caller's pair must be the dialog's only actions and drive \
             its bodies — (buttons, applied, cancelled, visible) after clicking apply {on_apply:?} (want \
             (2, 1, 0, false)), after clicking cancel {on_cancel:?} (want (2, 0, 1, false))"
        );
    });
}

/// A ModalDialog confirm whose default action is `default`; Return right
/// after it opens. Returns (default activations, visible after).
fn confirm_return(default_disabled: bool) -> (usize, bool) {
    let (fired, on_fired) = counter();
    let visible = Signal::new(true);
    let v = visible.clone();
    let mut h = mount(move || {
        let delete = button("Delete").disabled(default_disabled);
        let f = on_fired.clone();
        delete.clicked().listen(move |_| f());
        Box::new(
            modal_dialog(v.clone(), text("Delete this item?"))
                .title("Delete")
                .action(button("Cancel"))
                .default_action(delete),
        )
    });
    let _ = h.press_key(Key::Enter);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (fired.get(), visible.peek())
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=G104 — `ModalDialog::default_action(button)`: Return on a JUST-OPENED confirm activates the default button (its `clicked` fires once); a DISABLED default is not activated by Return
#[test]
fn return_on_a_just_opened_confirm_runs_its_default_action() {
    crate::common::on_main(|| {
        let enabled = confirm_return(false);
        let disabled = confirm_return(true);
        assert!(
            enabled.0 == 1 && disabled.0 == 0,
            "[w5-62] Return on a just-opened ModalDialog must activate its default action once \
             (got {} activations), and never a disabled one (got {})",
            enabled.0,
            disabled.0
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=G104 — a focused MULTI-line editor keeps Return (a newline in its text); the dialog's default action does not fire
#[test]
fn a_multi_line_editor_keeps_return() {
    crate::common::on_main(|| {
        let (fired, on_fired) = counter();
        let text_out = Rc::new(std::cell::RefCell::new(None));
        let t = text_out.clone();
        let mut h = mount(move || {
            let area = openapp_widgets::text_area(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("ab"),
            ));
            *t.borrow_mut() = Some(area.handle());
            let ok = button("OK");
            let f = on_fired.clone();
            ok.clicked().listen(move |_| f());
            Box::new(
                modal_dialog(
                    Signal::new(true),
                    openapp_widget::Sizable::height(area.build(), 120.0),
                )
                .title("Note")
                .default_action(ok),
            )
        });
        let rt_ids = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.find(openapp_platform::query::Query::type_name("TextArea"))
        };
        let area_rect = h
            .widget_bounds(*rt_ids.first().expect("the editor is mounted"))
            .expect("editor bounds");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = area_rect;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let at = Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let _ = h.press_key(Key::Enter);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let text = text_out.borrow().as_ref().expect("handle").text();
        assert!(
            fired.get() == 0 && text.with(|text|text.contains('\n')),
            "[w5-62] Return in a focused multi-line editor must stay the editor's (a newline): the \
             default action fired {} time(s), the text is {text:?}",
            fired.get()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=the modal's declared initial focus is taken on EVERY open: after an Esc close and a reopen, focus is inside the dialog again (its first field) and Return applies
#[test]
fn a_reopened_modal_takes_its_initial_focus_again() {
    crate::common::on_main(|| {
        let (applied, on_applied) = counter();
        let visible = Signal::new(true);
        let v = visible.clone();
        let mut h = mount(move || {
            let d = FormDialog::new(v.clone(), two_fields()).title("Add");
            let a = on_applied.clone();
            d.applied().listen(move |_| a());
            Box::new(d)
        });
        let _ = h.press_key(Key::Escape);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        visible.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let focused = h.focused_widget().and_then(|id| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .arena()
                .get(id)
                .map(|w| w.type_name())
        });
        let _ = h.press_key(Key::Enter);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            focused == Some("TextField") && applied.get() == 1 && !visible.peek(),
            "[w5-62] a reopened FormDialog must focus its first field again (focused: {focused:?}) \
             and Return must apply ({} applied, visible {})",
            applied.get(),
            visible.peek()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=a fitted ModalDialog card is at least as wide as its ACTION ROW: with a one-word content and a wide action pair, the card surface continues beside both the first and the last action (no button sticks out of the card onto the scrim)
#[test]
fn a_fitted_card_holds_its_action_row() {
    crate::common::on_main(|| {
        let mut h = mount(|| {
            Box::new(
                modal_dialog(Signal::new(true), text("Sure?"))
                    .action(button("Keep everything as it is"))
                    .action(button("Delete permanently")),
            )
        });
        let b = buttons(&h);
        let (first, last) = (b[0], b[b.len() - 1]);
        let (beside, below, _) = card_insets(&mut h, last);
        let surface = px(
            &mut h,
            Point::new(last.origin.x + last.size.width + 2.0, last.origin.y + 2.0),
        );
        let left_of_first = px(
            &mut h,
            Point::new(
                first.origin.x - 4.0,
                first.origin.y + first.size.height * 0.5,
            ),
        );
        assert!(
            (beside - below).abs() <= 2.0 && near(left_of_first, surface),
            "[w5-62] a fitted card must hold its action row: {beside} px of card beside the last \
             action vs {below} px below it, and the card surface {surface:?} must continue left of \
             the first action (got {left_of_first:?})"
        );
    });
}

/// The focus ring band around the default button after the dialog is
/// opened by `open` (click or keyboard on the page's Open button): how many
/// pixels in a 3 px band around the default action differ from the card.
fn ring_pixels(by_keyboard: bool) -> usize {
    let visible = Signal::new(false);
    let v = visible.clone();
    let mut h = mount(move || {
        let open = button("Open");
        let v2 = v.clone();
        open.clicked().listen(move |_| v2.set(true));
        Box::new(
            column().child(open).child(
                modal_dialog(v.clone(), text("Delete this item?"))
                    .title("Delete")
                    .default_action(button("Delete")),
            ),
        )
    });
    let opener = buttons(&h)[0];
    if by_keyboard {
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Enter);
    } else {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = opener;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let at = Point::new(
                r.origin.x + r.size.width * 0.5,
                r.origin.y + r.size.height * 0.5,
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        visible.peek(),
        "[w5-62 ring] the Open button opened the dialog (keyboard: {by_keyboard})"
    );
    let b = buttons(&h);
    let d = b[0];
    let surface = px(
        &mut h,
        Point::new(
            d.origin.x + d.size.width + 10.0,
            d.origin.y + d.size.height * 0.5,
        ),
    );
    let mut n = 0;
    for dy in 1..=3 {
        let y = d.origin.y + d.size.height + dy as f32;
        let mut x = d.origin.x + 2.0;
        while x < d.origin.x + d.size.width - 2.0 {
            if !near(px(&mut h, Point::new(x, y)), surface) {
                n += 1;
            }
            x += 1.0;
        }
    }
    n
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=pixel-witness; mechanism=R3 — the initial focus's ring follows the OPENING modality: a dialog opened by a click focuses its default action without a ring, one opened from the keyboard shows the ring (pixels in a band just below the default button differ from the card)
#[test]
fn the_focus_ring_follows_the_opening_modality() {
    crate::common::on_main(|| {
        let by_click = ring_pixels(false);
        let by_keyboard = ring_pixels(true);
        assert!(
            by_click == 0 && by_keyboard > 0,
            "[w5-62] the default action's focus ring must follow how the dialog was opened: \
             click-opened {by_click} ring px (want 0), keyboard-opened {by_keyboard} (want > 0)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=geometry-invariant; mechanism=a fitted FormDialog's fields take the form-field BAND as their width (`defaults::form_field_band_width` over the theme's type ramp) — the card follows the band, never a card of minimum-width fields
#[test]
fn form_dialog_fields_take_the_band() {
    crate::common::on_main(|| {
        let band = openapp_style::defaults::form_field_band_width(
            &openapp_style::Theme::light().type_scale,
        );
        let h = mount(|| Box::new(FormDialog::new(Signal::new(true), two_fields()).title("Add")));
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let widths: Vec<f32> = rt
            .find(openapp_platform::query::Query::type_name("TextField"))
            .into_iter()
            .filter_map(|id| h.widget_bounds(id))
            .map(|r| r.size.width)
            .collect();
        assert!(
            !widths.is_empty() && widths.iter().all(|w| (w - band).abs() <= 1.0),
            "[w5-62] a fitted FormDialog's fields must take the form-field band ({band} px): got {widths:?}"
        );
    });
}

/// A `modal` (ModalDialog) or non-modal `Dialog` whose content holds a
/// single-line field and whose default action is `default`: click into the
/// field (focus leaves the default button), then Return. Returns the default
/// action's activations.
fn return_in_a_content_field(modal: bool) -> usize {
    let (fired, on_fired) = counter();
    let mut h = mount(move || {
        let ok = button("OK");
        let f = on_fired.clone();
        ok.clicked().listen(move |_| f());
        let content = column().child(text("Name it")).child(
            openapp_widgets::text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::new(),
            ))
            .build(),
        );
        if modal {
            Box::new(
                modal_dialog(Signal::new(true), content)
                    .title("Rename")
                    .default_action(ok),
            )
        } else {
            Box::new(dialog(content).title("Rename").default_action(ok))
        }
    });
    let field = {
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        *rt.find(openapp_platform::query::Query::type_name("TextField"))
            .first()
            .expect("the field is mounted")
    };
    let r = h.widget_bounds(field).expect("field bounds");
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = r;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let r: Rect = __w606_input_1;

        let at = Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: at,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: at,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let focused_field = h.focused_widget() == Some(field);
    let _ = h.press_key(Key::Enter);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        focused_field,
        "[w5-62 pre] the click focused the content field (modal: {modal})"
    );
    fired.get()
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=G104 — the DIALOG's own default-action arm: Return in a focused single-line field of a ModalDialog's / a non-modal Dialog's content (the default button NOT focused) bubbles to the dialog, which activates its `default_action` button once
#[test]
fn return_in_a_content_field_runs_the_default_action() {
    crate::common::on_main(|| {
        let modal = return_in_a_content_field(true);
        let non_modal = return_in_a_content_field(false);
        assert!(
            modal == 1 && non_modal == 1,
            "[w5-62] Return in a focused single-line field must reach the dialog's default action \
             once: ModalDialog {modal} activation(s), Dialog {non_modal}"
        );
    });
}

struct ToggleFirst {
    remember: Signal<bool>,
    name: Signal<String>,
}

impl FormFields for ToggleFirst {
    type Values = (bool, String);
    fn values(&self) -> (bool, String) {
        (self.remember.peek(), self.name.peek())
    }
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new(
                "Remember me",
                FormFieldKind::toggle(self.remember.clone()),
                false,
            ),
            FormField::new("Name", FormFieldKind::text(self.name.clone()), false),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=a FormDialog opens focused on the FIRST FOCUS STOP of its body — of any field kind (here a Toggle's checkbox ahead of a text field), never the action pair
#[test]
fn a_form_opens_on_its_first_focus_stop() {
    crate::common::on_main(|| {
        let h = mount(|| {
            Box::new(
                FormDialog::new(
                    Signal::new(true),
                    ToggleFirst {
                        remember: Signal::new(false),
                        name: Signal::new(String::new()),
                    },
                )
                .title("Sign in"),
            )
        });
        let focused = h.focused_widget().and_then(|id| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .arena()
                .get(id)
                .map(|w| w.type_name())
        });
        assert_eq!(
            focused,
            Some("Checkbox"),
            "[w5-62] a FormDialog must open on the first focus stop of its body (the Toggle's checkbox)"
        );
    });
}
