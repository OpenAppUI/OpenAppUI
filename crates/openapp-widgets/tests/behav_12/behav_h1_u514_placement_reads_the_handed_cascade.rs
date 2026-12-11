//! **Heat 1 / U5-14 — a structural placement resolves its insets from the
//! cascade it is HANDED, not from the cascade a previous resolve stashed.**
//!
//! The contract (`Widget::structural_placement`, openapp-widget `widget.rs`):
//! the placement borrows the `cascade` argument rather than caching another
//! live style authority. ModalDialog, FormDialog and NumberField read their
//! insets from the `LengthContext` stash (and the stamped padding cells) that
//! `layout_style_resolved` last wrote — an `_cascade` they never look at.
//!
//! The arm: each widget, mounted for real, is resolved under cascade A (the
//! baseline ramp) and then PLACED under cascade B (every spacing step
//! doubled). Its child rects must equal those of a resolve-and-place under B
//! alone. Precondition per row: B's placement differs from A's (the ramp
//! reaches the widget's insets at all — otherwise the row would be vacuous).
//! NumberField's stock box has no ramp-driven inset, so its row declares a
//! token padding (`SpacingStep::Lg`), the path a theme's ramp takes into it.
//!
//! RED before U5-14: all three rows place by A's ramp under B.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, Spacing, SpacingInsets, SpacingStep, Theme};
use openapp_widget::{Styled as _, Widget};
use openapp_widgets::{
    column, form_dialog, modal_dialog, number_field, stack, text, FormError, FormField,
    FormFieldKind, FormFields,
};

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};

struct OneToggle {
    on: Signal<bool>,
}
impl FormFields for OneToggle {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Flag",
            FormFieldKind::toggle(self.on.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Cascade B: the baseline ramp with every step doubled.
fn doubled_ramp() -> ComputedStyle {
    let mut theme = Theme::light();
    let s = &mut theme.spacing;
    s.xs *= 2.0;
    s.sm *= 2.0;
    s.md *= 2.0;
    s.lg *= 2.0;
    s.xl *= 2.0;
    ComputedStyle::from_theme(&theme)
}

type Placed = Vec<(WidgetId, (i64, i64, i64, i64))>;

fn placed(w: &dyn Widget, cascade: &ComputedStyle, size: Size) -> Placed {
    let centi = |v: f32| (v * 100.0).round() as i64;
    w.structural_placement(LayoutDirection::Ltr, cascade, size, &[])
        .map(|p| {
            p.children
                .into_iter()
                .map(|c| {
                    (
                        c.id,
                        (
                            centi(c.rect.origin.x),
                            centi(c.rect.origin.y),
                            centi(c.rect.size.width),
                            centi(c.rect.size.height),
                        ),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A row's widget, built inside the mount.
type Build = fn() -> Box<dyn Widget>;

/// The row's verdict: `None` when green, else the failure line.
fn row(name: &str, build: Build) -> Option<String> {
    let mut h =
        openapp_widgets_testkit::mount(VIEW, move || stack().child(column().child_boxed(build())));
    h.tick_until_idle();
    let rt = h
        .app()
        .runtime(h.app().primary_window())
        .expect("MAIN runtime");
    let (id, rect) = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| rt.arena().get(*id).is_some_and(|w| w.type_name() == name))
        .unwrap_or_else(|| panic!("{name}: the mounted node is not in the arena"));
    let arena = rt.arena();
    let w = arena.get(id).expect("node");
    let size = rect.size;
    let a = ComputedStyle::from_theme(&Theme::light());
    let b = doubled_ramp();
    w.layout_style_resolved(&a);
    let under_a = placed(w, &a, size);
    w.layout_style_resolved(&b);
    let want = placed(w, &b, size);
    if want.is_empty() || want == under_a {
        return Some(format!(
            "{name}: precondition — the doubled ramp does not reach its placement \
            (A {under_a:?}, B {want:?}): the row is vacuous"
        ));
    }
    w.layout_style_resolved(&a);
    let got = placed(w, &b, size);
    // Leave the node as the live solve left it.
    w.layout_style_resolved(&a);
    (got != want).then(|| {
        format!(
            "{name}: placed under cascade B after a resolve under A, its \
        children follow A's ramp — got {got:?}, B alone places {want:?}"
        )
    })
}

#[test]
fn structural_placement_follows_the_handed_cascade() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let rows: [(&str, Build); 3] = [
            ("ModalDialog", || {
                Box::new(modal_dialog(Signal::new(true), text("Body")).title("Title"))
            }),
            ("FormDialog", || {
                Box::new(
                    form_dialog(
                        Signal::new(true),
                        OneToggle {
                            on: Signal::new(false),
                        },
                    )
                    .title("Title"),
                )
            }),
            ("NumberField", || {
                Box::new(
                    number_field(Signal::new(Some(3.0f64)))
                        .padding(SpacingInsets::uniform(Spacing::Step(SpacingStep::Lg))),
                )
            }),
        ];
        let failures: Vec<String> = rows
            .iter()
            .filter_map(|(name, build)| row(name, *build))
            .collect();
        assert!(
            failures.is_empty(),
            "[U5-14] a structural placement ignores the cascade it is handed:\n{}",
            failures.join("\n")
        );
    });
}
