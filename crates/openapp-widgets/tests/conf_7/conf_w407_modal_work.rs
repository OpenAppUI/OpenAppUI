//! w4-07 / w3-30: the SAME stock twenty-field form, connected, modal and popup.
//! The forwarding wrapper changes only modal registration. No layout or
//! measure algorithm is reproduced, and the work assertion has no time bound.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::common::{on_main, MockPainter};
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::test_support::layout_work_counts_for_test;
use openapp_widget::{PaintCtx, Renderable, Runtime, UiEvent, Widget, WidgetArena, WidgetHandle};
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

const FIELDS: usize = 20;
const VIEW: Size = Size {
    width: 900.0,
    height: 1800.0,
};

struct TwentyFields(Vec<Signal<String>>);
impl FormFields for TwentyFields {
    type Values = Vec<String>;
    fn fields(&self) -> Vec<FormField> {
        self.0
            .iter()
            .enumerate()
            .map(|(index, value)| {
                FormField::new(
                    format!("Field {index:02}"),
                    FormFieldKind::text(value.clone()),
                    false,
                )
            })
            .collect()
    }
    fn values(&self) -> Self::Values {
        self.0.iter().map(|value| value.peek()).collect()
    }
    // The production validation door (card w7-18a: `last_error` goes out
    // read-only): an edited first field fails, so Apply writes the error.
    fn validate(&self) -> Result<(), FormError> {
        if self.0[0].peek() == "seed" {
            Ok(())
        } else {
            Err(FormError::field(0, "Check first field"))
        }
    }
}

/// Same FormDialog implementation and child instances, with its modal-control
/// opt-in deliberately absent. Every non-default production hook is forwarded.
/// Thus the in-page control uses the connected layout, not a handcrafted form.
struct InPage(FormDialog<TwentyFields>, bool);
#[derive(Clone, Copy, Debug)]
enum Placement {
    Page,
    Modal,
    Popup,
}
impl Renderable for InPage {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.paint(ctx, bounds);
    }
}
impl Widget for InPage {
    fn handle(
        &self,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        self.0.handle(ctx, event)
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.0.geometry()
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.prepare_geometry(ctx, bounds);
    }
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.0.paint_overflow()
    }
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.0.ink_overflow()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.0.style_properties()
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.0.ax_decl()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.0.layout_style()
    }
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let mut sizing = self.0.layout_style_resolved(cascade);
        if self.1 {
            // The intrinsic popup receives the same literal form allocation as
            // the page and modal. This changes only its root constraints.
            sizing.width = Some(openapp_style::Dimension::Px(VIEW.width));
            sizing.height = Some(openapp_style::Dimension::Px(VIEW.height));
            sizing.min_width = sizing.width;
            sizing.max_width = sizing.width;
            sizing.min_height = sizing.height;
            sizing.max_height = sizing.height;
        }
        sizing
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.0.measure_context(ctx)
    }
    fn type_name(&self) -> &'static str {
        self.0.type_name()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.0.children(out);
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        self.0.mapping()
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.0.register_children(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.0.forget_child(id);
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        self.0.content_floor()
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.0.taffy_style_contribution()
    }
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        self.0.structural_children_align()
    }
    fn structural_placement(
        &self,
        direction: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.0
            .structural_placement(direction, _cascade, size, children)
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Widget::accessibility(&self.0)
    }
    fn as_modal_control(&self) -> Option<openapp_widget::ModalControl> {
        None
    }
}

struct Rig {
    runtime: Runtime,
    values: Vec<Signal<String>>,
    error: openapp_signals::ReadSignal<Option<FormError>>,
    fields: Vec<WidgetId>,
}

fn tick(runtime: &mut Runtime, events: &[UiEvent]) {
    runtime.tick(events, VIEW, &mut MockPainter::new());
}

fn mount(placement: Placement) -> Rig {
    static NEXT: AtomicU64 = AtomicU64::new(407_000);
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).expect("window id"),
    ));
    let values = runtime.scope_run(|| {
        (0..FIELDS)
            .map(|_| Signal::new("seed".to_owned()))
            .collect::<Vec<_>>()
    });
    let dialog =
        runtime.scope_run(|| FormDialog::new(Signal::new(true), TwentyFields(values.clone())));
    assert_eq!(
        dialog.text_field_handles().len(),
        FIELDS,
        "stock form must own twenty real models"
    );
    let error = dialog.last_error_signal();
    let root = match placement {
        Placement::Popup => {
            let background = runtime.scope_run(openapp_widgets::container);
            let (background, _) = runtime.insert_dyn_scoped(Box::new(background));
            runtime.set_root(background);
            tick(&mut runtime, &[]);
            runtime
                .push_popup(
                    openapp_widget::Popup::new(InPage(dialog, true)).anchor(
                        openapp_widget::PopupAnchor::AtPoint(openapp_geo::space::Point::ZERO),
                    ),
                    openapp_widget::OverlayOrigin::Window,
                )
                .widget_id()
        }
        Placement::Page | Placement::Modal => {
            let widget: Box<dyn Widget> = if matches!(placement, Placement::Modal) {
                Box::new(dialog)
            } else {
                Box::new(InPage(dialog, false))
            };
            let (root, _) = runtime.insert_dyn_scoped(widget);
            runtime.set_root(root);
            root
        }
    };
    for _ in 0..3 {
        tick(&mut runtime, &[]);
    }
    assert_eq!(
        runtime.dialog_stack_depth(),
        usize::from(matches!(placement, Placement::Modal)),
        "the control must use the intended lifecycle"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        usize::from(matches!(placement, Placement::Popup))
    );
    let fields = {
        let arena = runtime.arena();
        let mut pending = vec![root];
        let mut fields = Vec::new();
        while let Some(id) = pending.pop() {
            let widget = arena.get(id).expect("live form node");
            if widget.type_name() == "TextField" {
                fields.push(id);
            }
            let mut children = Vec::new();
            widget.children(&mut children);
            pending.extend(children.into_iter().rev());
        }
        fields
    };
    assert_eq!(
        fields.len(),
        FIELDS,
        "the arena must contain every input, not just model handles"
    );
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(fields[0]));
    for _ in 0..3 {
        tick(&mut runtime, &[]);
    }
    assert_eq!(
        runtime.focus().focused().map(|handle| handle.id()),
        Some(fields[0])
    );
    let _ = layout_work_counts_for_test();
    tick(&mut runtime, &[]);
    assert_eq!(
        layout_work_counts_for_test(),
        (0, 0),
        "warm control must be idle before the measured edit"
    );
    Rig {
        runtime,
        values,
        error,
        fields,
    }
}

fn field_geometry(rig: &Rig) -> Vec<[u32; 4]> {
    let bounds: std::collections::HashMap<_, _> =
        rig.runtime.bounds_snapshot_for_test().into_iter().collect();
    rig.fields
        .iter()
        .map(|id| {
            let rect = bounds[id];
            assert!(
                rect.size.width > 0.0 && rect.size.height > 0.0,
                "every real input must have nonempty geometry"
            );
            [
                rect.origin.x.to_bits(),
                rect.origin.y.to_bits(),
                rect.size.width.to_bits(),
                rect.size.height.to_bits(),
            ]
        })
        .collect()
}

fn edit_first(rig: &mut Rig) -> (u64, u64) {
    assert!(rig.values.iter().all(|value| value.peek() == "seed"));
    tick(
        &mut rig.runtime,
        &[openapp_platform::input_recipe::TextInput {
            text: "W".to_owned(),
        }
        .build()],
    );
    assert_ne!(
        rig.values[0].peek(),
        "seed",
        "the real input event must edit the first model"
    );
    assert!(
        rig.values[1..].iter().all(|value| value.peek() == "seed"),
        "the edit must stay local to one field"
    );
    // TextField's intrinsic measure is content-independent: a keystroke may
    // correctly stay paint-only. A field-local validation message changes a
    // real child Text's height, making the measured layout work non-vacuous.
    assert!(rig.error.peek().is_none());
    let _ = layout_work_counts_for_test();
    // w5-159: a FormError names its field by POSITION.
    // A plain Return from the focused field runs Apply, whose validation
    // fails.
    tick(
        &mut rig.runtime,
        &[openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::Enter,
            modifiers: openapp_platform::Modifiers::NONE,
            repeat: false,
        }
        .build()],
    );
    assert!(
        rig.error.peek().is_some(),
        "Apply must report the failed validation"
    );
    let work = layout_work_counts_for_test();
    let error_id = rig
        .runtime
        .arena()
        .accessibility_error_message_of(rig.fields[0])
        .expect("validation message must be attached to the edited field");
    let bounds: std::collections::HashMap<_, _> =
        rig.runtime.bounds_snapshot_for_test().into_iter().collect();
    assert!(
        bounds[&error_id].size.height > 0.0,
        "validation must create a nonempty error layout"
    );
    assert_eq!(
        rig.runtime
            .arena()
            .get(error_id)
            .expect("live error widget")
            .accessibility()
            .and_then(|node| node.name)
            .as_deref(),
        Some("Check first field")
    );
    work
}

#[test]
fn twenty_field_modal_and_in_page_controls_have_identical_input_geometry() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let inline = mount(Placement::Page);
        let modal = mount(Placement::Modal);
        assert_eq!(field_geometry(&inline), field_geometry(&modal),
            "same stock form, viewport and field declarations must establish an equal-geometry work comparison");
    });
}

#[test]
fn one_field_validation_change_in_a_modal_measures_only_the_same_work_as_in_page() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut inline = mount(Placement::Page);
        let mut modal = mount(Placement::Modal);
        assert_eq!(
            field_geometry(&inline),
            field_geometry(&modal),
            "work comparison fixture geometry differs"
        );
        let inline_work = edit_first(&mut inline);
        let modal_work = edit_first(&mut modal);
        assert!(inline_work.1 > 0, "the in-page validation edit must observe positive leaf work, not skip the operation: {inline_work:?}");
        assert!(
            modal_work.1 > 0,
            "the modal validation edit must observe positive leaf work: {modal_work:?}"
        );
        assert_eq!(modal_work.1, inline_work.1,
            "one field validation change must not remeasure the whole modal: modal (solves, leaves)={modal_work:?}, in-page={inline_work:?}");
    });
}

#[test]
fn twenty_field_popup_measures_the_same_leaf_work_as_page_and_modal() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut page = mount(Placement::Page);
        let mut modal = mount(Placement::Modal);
        let mut popup = mount(Placement::Popup);
        // Native anchoring may translate the popup. Compare every field in
        // the same first-field-relative frame, preserving all sizes/spacing.
        let relative = |rig: &Rig| {
            let rects = field_geometry(rig);
            let x = f32::from_bits(rects[0][0]);
            let y = f32::from_bits(rects[0][1]);
            rects
                .into_iter()
                .map(|r| {
                    [
                        (f32::from_bits(r[0]) - x).to_bits(),
                        (f32::from_bits(r[1]) - y).to_bits(),
                        r[2],
                        r[3],
                    ]
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            relative(&popup),
            relative(&page),
            "popup must have identical field constraints"
        );
        assert_eq!(relative(&modal), relative(&page));
        let page_work = edit_first(&mut page);
        let modal_work = edit_first(&mut modal);
        let popup_work = edit_first(&mut popup);
        assert!(
            page_work.1 > 0 && modal_work.1 > 0 && popup_work.1 > 0,
            "all three must measure the actual field-local validation change"
        );
        assert_eq!(popup_work.1, page_work.1);
        assert_eq!(popup_work.1, modal_work.1);
        assert!(popup.runtime.check_root_layouts_for_test().unwrap() >= 2);
    });
}
