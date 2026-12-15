//! **G23 — FormDialog card fits its content; the action row is reachable.**
//!
//! Consumer-shaped repro (the CoWriter Page Setup dialog, dogfooded 2026-08):
//! a TITLED `FormDialog` with 7 fields (2 leading Selects, 4 `Number` margins,
//! 1 trailing Select), built by `dynamic(visible, ..)` with `.hug()` and
//! stacked over full-window content via `stack().align(Center)` — the
//! `mount_modal` discipline every CoWriter dialog uses.
//!
//! At HEAD the FormDialog card is a FIXED declared/60% `dialog_panel_rect`
//! with no relationship to the form's height: the wrapper content (title band
//! + 7 field rows + action row) exceeds the card, so
//!
//! * the `[ Cancel ][ Apply ]` action row lands (committed AND painted,
//!   unclipped) BELOW the card's bottom edge, floating over the scrim;
//! * the dialog-stack MouseDown arm (`runtime.rs` dialog-stack dispatch
//!   interception) consumes any click outside the fed panel rect BEFORE the
//!   hit-test walk runs — so clicking the painted Apply button DISMISSES the
//!   dialog instead of applying (measured: `applied=0 cancelled=1
//!   visible=false`). The dialog's primary control is unreachable by mouse.
//! * under the over-full column's flex pressure every `NumberField`
//!   (`StructuralContainer { own_size: Some(120×28) }`, shrink-capable per
//!   the Phase 7.1 F1-D rule, but with NO min floor) collapses to HEIGHT 0 —
//!   its stepper chrome paints negative-height rects and its embedded
//!   TextField paints outside it, overlapping the next label.
//!
//! GREEN once (a) `FormDialog` grows its card to FIT the measured form
//! (height-fit via `dialog_fit_panel_rect`, grow-only over the declared/60%
//! fallback, clamped to the window; resolved size fed to paint + the
//! outside-click feed so the painted card and the dismiss boundary stay one
//! rect), and (b) `NumberField` floors its `min_height` at the intrinsic so
//! an over-full column can compress it no further than a usable row.
//!
//! AP#18 revert-replay: neutralizing the FormDialog fit derivation (card back
//! to the bare `dialog_panel_rect`) re-REDs W1/W2; dropping the NumberField
//! `min_height` floor re-REDs W3.

#![allow(clippy::bool_assert_comparison)]
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Alignment, Point, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{EventSubscription, Signal, SignalScope};

use openapp_widget::{dynamic, Runtime, Sizable, Widget};
use openapp_widgets::{
    container, stack, FormDialog, FormError, FormField, FormFieldKind, FormFields,
};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

// ─── Rig ───────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 800.0,
};

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(9100));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

fn tick_capture(runtime: &mut Runtime) -> MockPainter {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
    painter
}

/// The CoWriter `PageSetupFields` shape: 2 leading Selects, 4 margin
/// Numbers, 1 trailing Select — 7 fields.
struct PageFields {
    margin_top: Signal<Option<f64>>,
    margin_bottom: Signal<Option<f64>>,
    margin_left: Signal<Option<f64>>,
    margin_right: Signal<Option<f64>>,
    margin_preset: Signal<String>,
    margin_preset_options: Signal<Vec<String>>,
    page_size: Signal<String>,
    page_size_options: Signal<Vec<String>>,
    columns: Signal<String>,
    columns_options: Signal<Vec<String>>,
}

impl FormFields for PageFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        let margin = |value: &Signal<Option<f64>>| {
            FormFieldKind::number(value.clone())
                .with_min(0.0)
                .with_max(5.0)
                .with_step(0.25)
        };
        vec![
            FormField::new(
                "Page size",
                FormFieldKind::select(self.page_size.clone(), self.page_size_options.clone()),
                true,
            ),
            FormField::new(
                "Margin preset (overrides the values below)",
                FormFieldKind::select(
                    self.margin_preset.clone(),
                    self.margin_preset_options.clone(),
                ),
                false,
            ),
            FormField::new("Top margin (in)", margin(&self.margin_top), true),
            FormField::new("Bottom margin (in)", margin(&self.margin_bottom), true),
            FormField::new("Left margin (in)", margin(&self.margin_left), true),
            FormField::new("Right margin (in)", margin(&self.margin_right), true),
            FormField::new(
                "Columns",
                FormFieldKind::select(self.columns.clone(), self.columns_options.clone()),
                true,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn page_fields() -> PageFields {
    PageFields {
        margin_top: Signal::new(Some(1.0)),
        margin_bottom: Signal::new(Some(1.0)),
        margin_left: Signal::new(Some(1.0)),
        margin_right: Signal::new(Some(1.0)),
        margin_preset: Signal::new("Custom (use the values below)".to_string()),
        margin_preset_options: Signal::new(vec![
            "Custom (use the values below)".to_string(),
            "Narrow (0.5 in)".to_string(),
            "Normal (1 in)".to_string(),
            "Wide (1.25 in)".to_string(),
        ]),
        page_size: Signal::new("Letter (8.5 × 11 in)".to_string()),
        page_size_options: Signal::new(vec![
            "Letter (8.5 × 11 in)".to_string(),
            "A4 (210 × 297 mm)".to_string(),
            "Legal (8.5 × 14 in)".to_string(),
            "Custom (keep current)".to_string(),
        ]),
        columns: Signal::new("1 Column".to_string()),
        columns_options: Signal::new(vec![
            "1 Column".to_string(),
            "2 Columns".to_string(),
            "3 Columns".to_string(),
        ]),
    }
}

/// The consumer rig: full-window content + the titled 7-field FormDialog in a
/// `dynamic(visible, ..).hug()` mounted over it via `stack()`. Returns
/// `(runtime, visible, applied, cancelled, root_id)` — the dialog is OPEN and
/// settled (4 ticks) on return.
#[allow(clippy::type_complexity)]
/// Owner ruling #1 — an OUTER-lived home for the one-shot subscriptions of a
/// `dynamic(visible)`-mounted dialog. A `EventSubscription` is anchored in an
/// effect owned by the scope that was current at `subscribe()`; the dynamic's
/// per-build scope dies with the very close it reports (scope drop disposes
/// its effects before the flush delivers — the programmatic-close arm pins
/// exactly this), so the subscriptions are registered under THIS scope, which
/// outlives every rebuild, and their handles are kept here too.
struct OuterSubs {
    scope: SignalScope,
    subs: RefCell<Vec<EventSubscription>>,
}

impl OuterSubs {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            scope: SignalScope::new(),
            subs: RefCell::new(Vec::new()),
        })
    }
}

/// `(runtime, visible, applied_count, cancelled_count, root_id, outer_subs)`.
type Rig = (
    Runtime,
    Signal<bool>,
    Rc<Cell<u32>>,
    Rc<Cell<u32>>,
    WidgetId,
    Rc<OuterSubs>,
);

fn open_page_setup_rig() -> Rig {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    let applied = Rc::new(Cell::new(0u32));
    let cancelled = Rc::new(Cell::new(0u32));
    let subs = OuterSubs::new();

    let body = {
        let visible_for_dyn = visible.clone();
        let applied = applied.clone();
        let cancelled = cancelled.clone();
        let subs = Rc::clone(&subs);
        runtime.scope_run(move || {
            let content = container();
            let dialog_holder = dynamic(
                visible_for_dyn.clone(),
                (),
                move |open: &bool, _| -> Box<dyn Widget> {
                    if *open {
                        let applied = applied.clone();
                        let cancelled = cancelled.clone();
                        let subs = Rc::clone(&subs);
                        let visible = visible_for_dyn.clone();
                        let dialog = FormDialog::new(visible, page_fields())
                            .title("Page Setup")
                            .card_style(
                                openapp_widget::SurfaceStyle::new()
                                    .background(Paint::Solid(CARD_MARKER)),
                            );
                        // Owner ruling #1: the one-shots are Events; subscribe
                        // under the OUTER scope (see `OuterSubs`).
                        subs.scope.run(|| {
                            let mut stash = subs.subs.borrow_mut();
                            stash.push(
                                dialog
                                    .applied()
                                    .subscribe(move |_| applied.set(applied.get() + 1)),
                            );
                            stash.push(
                                dialog
                                    .cancelled()
                                    .subscribe(move |_| cancelled.set(cancelled.get() + 1)),
                            );
                        });
                        dialog.into_boxed_widget()
                    } else {
                        container().width(0.0).height(0.0).into_boxed_widget()
                    }
                },
            )
            .hug();
            stack()
                .align(Alignment::Center)
                .child(content.fill())
                .child(dialog_holder)
        })
    };
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(body) as Box<dyn Widget>);
    runtime.set_root(root_id);

    tick(&mut runtime);
    visible.set(true);
    for _ in 0..4 {
        tick(&mut runtime);
    }
    assert_eq!(
        runtime.dialog_stack_depth(),
        1,
        "[rig] the page-setup FormDialog is mounted"
    );
    (runtime, visible, applied, cancelled, root_id, subs)
}

fn descendants(runtime: &Runtime, root: WidgetId, out: &mut Vec<WidgetId>) {
    let arena = runtime.arena();
    let Some(w) = arena.get(root) else { return };
    out.push(root);
    let mut kids = Vec::new();
    w.children(&mut kids);
    drop(arena);
    for k in kids {
        descendants(runtime, k, out);
    }
}

fn bounds_of(
    runtime: &Runtime,
    id: WidgetId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
}

/// The FormDialog node + its [cancel, apply] action buttons (the LAST two
/// `Button` descendants — earlier `Button`s, if any, would be field chrome).
fn dialog_and_buttons(runtime: &Runtime, root: WidgetId) -> (WidgetId, WidgetId, WidgetId) {
    let mut forms = Vec::new();
    {
        forms.extend(
            (runtime)
                .find(openapp_platform::query::Query::type_name("FormDialog").in_subtree(root)),
        );
    };
    assert_eq!(forms.len(), 1, "exactly one FormDialog in the rig");
    let form_id = forms[0];
    let mut buttons = Vec::new();
    {
        buttons.extend(
            (runtime).find(openapp_platform::query::Query::type_name("Button").in_subtree(form_id)),
        );
    };
    assert!(
        buttons.len() >= 2,
        "the FormDialog auto-appends Cancel + Apply"
    );
    let apply = buttons[buttons.len() - 1];
    let cancel = buttons[buttons.len() - 2];
    (form_id, cancel, apply)
}

// Identify the card by an explicit instance color, independent of theme radii.
const CARD_MARKER: Color = Color::rgb(63, 113, 151);

/// The actual card fill; geometry assertions must not pin a theme radius.
fn card_rect_from_paint(
    painter: &MockPainter,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    painter
        .calls
        .iter()
        .find_map(|c| match c {
            PaintCall::FillRrect {
                rect,
                paint: Paint::Solid(color),
                ..
            } if *color == CARD_MARKER => Some(*rect),
            _ => None,
        })
        .expect("the marked modal card is painted")
}

/// Count fills (rect or rrect) whose rect approx-equals `target`.
fn count_fills_at(
    painter: &MockPainter,
    target: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> usize {
    painter
        .calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| {
            (r.origin.x - target.origin.x).abs() < 0.75
                && (r.origin.y - target.origin.y).abs() < 0.75
                && (r.size.width - target.size.width).abs() < 0.75
                && (r.size.height - target.size.height).abs() < 0.75
        })
        .count()
}

fn rect_contains_rect<S>(
    outer: openapp_geo::space::Rect<S>,
    inner: openapp_geo::space::Rect<S>,
    eps: f32,
) -> bool {
    outer.origin.x <= inner.origin.x + eps
        && outer.origin.y <= inner.origin.y + eps
        && outer.origin.x + outer.size.width + eps >= inner.origin.x + inner.size.width
        && outer.origin.y + outer.size.height + eps >= inner.origin.y + inner.size.height
}

// This fixture has no scroll or transform; native and committed origins coincide.
// Construct the independent native click center from that explicit premise.
fn center_of(r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — clicking the PAINTED Apply button fires on_apply (not a dismissal).
//
//  The button's painted rect IS its committed rect (asserted via the paint
//  stream), so clicking its center is exactly the user's click on the
//  visible button. At HEAD the row sits below the card, the dialog-stack
//  outside-click arm eats the click, and the dialog dismisses with
//  `applied == 0` (the measured CoWriter symptom). GREEN: `applied == 1`
//  and the dialog closes as a successful Apply.
//
//  `cancelled == 0` rides along since G23b: a successful Apply's own close
//  no longer relays through the every-close cancel notification (the
//  own-action-close latch; behav_g23b_formdialog_close_semantics.rs).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w1_click_on_painted_apply_fires_on_apply() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, root_id, _subs) = open_page_setup_rig();
        let (_form_id, _cancel, apply) = dialog_and_buttons(&runtime, root_id);
        let apply_rect = bounds_of(&runtime, apply).expect("[W1] apply committed bounds");

        // Painted == committed: the button's chrome is filled at exactly its
        // committed rect (radius-6 rrect) — so the committed center IS a
        // click on the painted button.
        let painter = tick_capture(&mut runtime);
        assert_eq!(
            count_fills_at(&painter, apply_rect),
            1,
            "[W1] the Apply button paints exactly once, at its committed rect \
             {apply_rect:?} — painted geometry == hit geometry"
        );

        let center = center_of(apply_rect);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = center;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = center;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        tick(&mut runtime);

        assert_eq!(
            applied.get(),
            1,
            "[W1] clicking the PAINTED Apply button must fire on_apply — at HEAD \
             the row sits outside the card and the dialog-stack outside-click arm \
             eats the click as a dismissal (applied stays 0)"
        );
        assert!(!visible.peek(), "[W1] a successful Apply closes the dialog");
        assert_eq!(
            cancelled.get(),
            0,
            "[W1] a successful Apply does not fire on_cancel (G23b)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — the card CONTAINS the whole form (fit-to-content), and the action
//        row renders exactly once.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w2_card_contains_every_dialog_descendant_and_row_paints_once() {
    on_main(|| {
        let (mut runtime, _visible, _applied, _cancelled, root_id, _subs) = open_page_setup_rig();
        let (form_id, cancel, apply) = dialog_and_buttons(&runtime, root_id);
        let painter = tick_capture(&mut runtime);
        let card = card_rect_from_paint(&painter);

        // Every laid-out descendant of the dialog (title, wrapper, every
        // field row, the action row) is committed WITHIN the card. Zero-area
        // committed rects (a collapsed error-text line, the flex spacer) are
        // exempt — they paint nothing.
        let mut ids = Vec::new();
        descendants(&runtime, form_id, &mut ids);
        for id in ids {
            if id == form_id {
                continue; // the dialog's own box IS the full-window scrim
            }
            let Some(r) = bounds_of(&runtime, id) else {
                continue;
            };
            if r.size.width <= 0.5 || r.size.height <= 0.5 {
                continue;
            }
            assert!(
                rect_contains_rect(card, r, 1.0),
                "[W2] every visible dialog descendant must sit INSIDE the card \
                 {card:?} — widget {id:?} is at {r:?} (at HEAD the action row \
                 overflows below the card onto the scrim)"
            );
        }

        // The action row's buttons each paint exactly ONCE (no second copy —
        // the CoWriter observation reported a second scrim-dimmed row copy).
        for (label, id) in [("cancel", cancel), ("apply", apply)] {
            let r = bounds_of(&runtime, id).expect("button committed bounds");
            assert_eq!(
                count_fills_at(&painter, r),
                1,
                "[W2] the {label} button must render exactly one copy at {r:?}"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W3 — NumberField keeps its intrinsic height under over-full pressure.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w3_numberfield_keeps_intrinsic_height_under_overfull_pressure() {
    on_main(|| {
        let (runtime, _visible, _applied, _cancelled, root_id, _subs) = open_page_setup_rig();
        let mut fields = Vec::new();
        {
            fields.extend(runtime.find(
                openapp_platform::query::Query::type_name("NumberField").in_subtree(root_id),
            ));
        };
        assert_eq!(fields.len(), 4, "[W3] the four margin NumberFields");
        for id in fields {
            let r = bounds_of(&runtime, id).expect("[W3] NumberField committed bounds");
            assert!(
                r.size.height >= 27.5,
                "[W3] a NumberField must never compress below its intrinsic row \
                 height (28) — got {:?} (at HEAD the over-full column's flex \
                 shrink collapses it to 0, its steppers paint negative-height \
                 rects and its TextField overlaps the next label)",
                r
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W4 — the keyboard path (the CoWriter workaround) STAYS green:
//        Shift+Tab wraps onto Apply, Return activates it.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w4_keyboard_shift_tab_return_applies() {
    on_main(|| {
        let (mut runtime, visible, applied, _cancelled, _root_id, _subs) = open_page_setup_rig();
        // w5-62: the form opens focused on the first focus stop of its body —
        // the first margin NumberField's field — so Shift+Tab wraps onto Apply.
        let opened_on = runtime
            .focus()
            .focused()
            .map(|h| h.id())
            .and_then(|id| runtime.arena().get(id).map(|w| w.type_name()));
        assert_eq!(
            opened_on,
            Some("TextField"),
            "[W4] the page setup opens on its first field"
        );

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let __w606_input_1 = Modifiers::NONE.with_shift(true);
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        });
        tick(&mut runtime);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let __w606_input_1 = Modifiers::default();
            let key: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build()
        });
        tick(&mut runtime);

        assert_eq!(
            applied.get(),
            1,
            "[W4] Shift+Tab (wrap onto Apply) + Return must fire on_apply — the \
             keyboard activation path the CoWriter ship-gate relies on"
        );
        assert!(!visible.peek(), "[W4] the Apply closed the dialog");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W5 — a genuine scrim click still dismisses (the fit change must not
//        break outside-click dismissal).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn w5_scrim_click_still_dismisses() {
    on_main(|| {
        let (mut runtime, visible, applied, cancelled, _root_id, _subs) = open_page_setup_rig();

        let far = openapp_geo::space::Point::new(20.0, 20.0);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = far;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = far;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        tick(&mut runtime);

        assert!(
            !visible.peek(),
            "[W5] a far scrim click dismisses the dialog"
        );
        assert!(cancelled.get() >= 1, "[W5] the dismissal routed via cancel");
        assert_eq!(applied.get(), 0, "[W5] a scrim click must never apply");
    });
}
