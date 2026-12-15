//! The rendered field structure, planned once and consumed by construction and AX.
use super::{children_of, FormErrorTarget, FormField, FormFieldKind};
use openapp_geo::WidgetId;
use openapp_widget::WidgetArena;

pub(super) struct FieldMount {
    parent: Vec<usize>,
    label: Option<Vec<usize>>,
    control: Vec<usize>,
    help: Option<Vec<usize>>,
    error: Vec<usize>,
    children: usize,
    required: bool,
    target: FormErrorTarget,
    invalid: Option<openapp_signals::ReadSignal<bool>>,
}
impl FieldMount {
    pub(super) fn plan(field: &FormField, target: FormErrorTarget, base: usize) -> Self {
        let toggle = matches!(field.kind, FormFieldKind::Toggle { .. });
        let label = (!toggle).then(|| {
            if field.required {
                vec![base, 0]
            } else {
                vec![base]
            }
        });
        let control_index = base + usize::from(label.is_some());
        let control = if toggle && field.required {
            vec![control_index, 0]
        } else {
            vec![control_index]
        };
        let help = field.help_text.as_ref().map(|_| vec![control_index + 1]);
        let error_index = control_index + 1 + usize::from(help.is_some());
        Self {
            parent: Vec::new(),
            label,
            control,
            help,
            error: vec![error_index],
            children: error_index + 1 - base,
            required: field.required,
            target,
            invalid: None,
        }
    }
    pub(super) fn validation(&mut self, error: openapp_signals::ReadSignal<String>) {
        self.invalid = Some(crate::FieldValidation::new(error).invalid_signal());
    }
    pub(super) fn under(mut self, parent: Vec<usize>) -> Self {
        self.parent = parent;
        self
    }
    pub(super) fn has_label(&self) -> bool {
        self.label.is_some()
    }
    pub(super) fn wraps_label(&self) -> bool {
        self.label.as_ref().is_some_and(|path| path.len() > 1)
    }
    pub(super) fn wraps_control(&self) -> bool {
        self.control.len() > 1
    }
    pub(super) fn has_help(&self) -> bool {
        self.help.is_some()
    }
    pub(super) fn children(&self) -> usize {
        self.children
    }
    pub(super) fn target(&self) -> FormErrorTarget {
        self.target
    }
    pub(super) fn wire(&self, arena: &mut WidgetArena, wrapper: WidgetId) {
        let Some(parent) = resolve(arena, wrapper, &self.parent) else {
            return;
        };
        let Some(control) = resolve(arena, parent, &self.control) else {
            return;
        };
        let label = self
            .label
            .as_ref()
            .and_then(|path| resolve(arena, parent, path));
        let help = self
            .help
            .as_ref()
            .and_then(|path| resolve(arena, parent, path));
        arena.declare_ax(
            control,
            &openapp_widget::AxDecl::default().with_required(self.required),
        );
        let focus = crate::labeled::associate_control(arena, label, help, control);
        if let Some(invalid) = &self.invalid {
            crate::labeled::associate_validation(arena, control, Some(focus), invalid.clone());
        }
        if let Some(error) = resolve(arena, parent, &self.error) {
            crate::labeled::associate_error(arena, control, error);
        }
    }
}
fn resolve(arena: &WidgetArena, mut owner: WidgetId, path: &[usize]) -> Option<WidgetId> {
    for &index in path {
        owner = *children_of(arena, owner).get(index)?;
    }
    Some(owner)
}
