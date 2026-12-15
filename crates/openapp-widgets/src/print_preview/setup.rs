//! One existing Property session for the complete native PageSetup.
use super::*;
use crate::{Accessible, Property, PropertyError, PropertyValueState};
use openapp_signals::SignalBinding;
use openapp_widget::Sizable;

pub(super) fn tr(key: &str) -> String {
    crate::canvas_editor::tr(key)
}
pub(super) fn validate(s: &PageSetup) -> Result<(), PrintPreviewError> {
    let dimensions = [s.page_width, s.page_height];
    let margins = [s.margin_top, s.margin_right, s.margin_bottom, s.margin_left];
    if dimensions.iter().any(|v| !v.is_finite() || *v <= 0.)
        || margins.iter().any(|v| !v.is_finite() || *v < 0.)
        || s.page_width - s.margin_left - s.margin_right < 1.
        || s.page_height - s.margin_top - s.margin_bottom < 1.
    {
        Err(PrintPreviewError::InvalidSetup)
    } else {
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Paper {
    Letter,
    A4,
    Custom,
}
impl openapp_signals::ReflexiveEq for Paper {}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Orientation {
    Portrait,
    Landscape,
}
impl openapp_signals::ReflexiveEq for Orientation {}

pub(super) fn build(handle: Preview) -> crate::Column {
    let read = handle.clone();
    let apply = handle.clone();
    let property = Property::new(
        "print-page-setup",
        crate::bundled_i18n::tr!("preview-page-setup").into_owned(),
        PageSetup::default(),
        move || {
            if !read.is_live() || read.is_printing() {
                return PropertyValueState::Unavailable(
                    crate::bundled_i18n::tr!("preview-setup-unavailable").into_owned(),
                );
            }
            read.state.setup.get().map_or_else(
                || {
                    PropertyValueState::Unavailable(
                        crate::bundled_i18n::tr!("preview-setup-unavailable").into_owned(),
                    )
                },
                PropertyValueState::Value,
            )
        },
        move |expected, setup| {
            if *expected
                != apply.state.setup.peek().map_or_else(
                    || {
                        PropertyValueState::Unavailable(
                            crate::bundled_i18n::tr!("preview-setup-unavailable").into_owned(),
                        )
                    },
                    PropertyValueState::Value,
                )
            {
                return Err(PropertyError::new(
                    crate::PropertyErrorKind::Stale,
                    crate::bundled_i18n::tr!("preview-source-changed").into_owned(),
                ));
            }
            apply
                .set_page_setup(setup)
                .map_err(|e| PropertyError::new(crate::PropertyErrorKind::Invalid, e.to_string()))
        },
    );
    let version = handle.clone();
    let property = property.versioned(move || version.state.generation.get());
    crate::PropertyInspector::new()
        .property_session(property, move |p| {
            let draft = SignalBinding::from(p.draft_cell());
            let paper = draft.project(
                |s| {
                    let w = s.page_width.min(s.page_height);
                    let h = s.page_width.max(s.page_height);
                    if (w - 612.).abs() < 0.1 && (h - 792.).abs() < 0.1 {
                        Paper::Letter
                    } else if (w - 595.276).abs() < 0.1 && (h - 841.89).abs() < 0.1 {
                        Paper::A4
                    } else {
                        Paper::Custom
                    }
                },
                |s, value| {
                    let (w, h) = match value {
                        Paper::Letter => (612., 792.),
                        Paper::A4 => (595.276, 841.89),
                        Paper::Custom => return,
                    };
                    let landscape = s.page_width > s.page_height;
                    (s.page_width, s.page_height) = if landscape { (h, w) } else { (w, h) };
                },
            );
            let orientation = draft.project(
                |s| {
                    if s.page_width > s.page_height {
                        Orientation::Landscape
                    } else {
                        Orientation::Portrait
                    }
                },
                |s, value| {
                    let w = s.page_width.min(s.page_height);
                    let h = s.page_width.max(s.page_height);
                    (s.page_width, s.page_height) = match value {
                        Orientation::Portrait => (w, h),
                        Orientation::Landscape => (h, w),
                    };
                },
            );
            let mut fields = crate::column()
                .child(crate::labeled(
                    crate::bundled_i18n::tr!("preview-paper").into_owned(),
                    crate::dropdown(paper).options(vec![
                        (
                            Paper::Letter,
                            crate::bundled_i18n::tr!("preview-letter")
                                .into_owned()
                                .into(),
                        ),
                        (
                            Paper::A4,
                            crate::bundled_i18n::tr!("preview-a4").into_owned().into(),
                        ),
                        (
                            Paper::Custom,
                            crate::bundled_i18n::tr!("preview-custom")
                                .into_owned()
                                .into(),
                        ),
                    ]),
                ))
                .child(crate::labeled(
                    crate::bundled_i18n::tr!("preview-orientation").into_owned(),
                    crate::dropdown(orientation).options(vec![
                        (
                            Orientation::Portrait,
                            crate::bundled_i18n::tr!("preview-portrait")
                                .into_owned()
                                .into(),
                        ),
                        (
                            Orientation::Landscape,
                            crate::bundled_i18n::tr!("preview-landscape")
                                .into_owned()
                                .into(),
                        ),
                    ]),
                ));
            let mut preparations = Vec::new();
            for (key, index) in [
                ("preview-width", 0),
                ("preview-height", 1),
                ("preview-margin-top", 2),
                ("preview-margin-right", 3),
                ("preview-margin-bottom", 4),
                ("preview-margin-left", 5),
            ] {
                let binding = draft.project(
                    move |s| match index {
                        0 => s.page_width,
                        1 => s.page_height,
                        2 => s.margin_top,
                        3 => s.margin_right,
                        4 => s.margin_bottom,
                        _ => s.margin_left,
                    },
                    move |s, v| match index {
                        0 => s.page_width = v,
                        1 => s.page_height = v,
                        2 => s.margin_top = v,
                        3 => s.margin_right = v,
                        4 => s.margin_bottom = v,
                        _ => s.margin_left = v,
                    },
                );
                let field = crate::number_field(binding)
                    .min(if index < 2 { 1. } else { 0. })
                    .step(1.)
                    .precision(2)
                    .scroll_to_step(false)
                    .accessibility_label(tr(key))
                    .width(130.);
                preparations.push(field.preparation());
                fields = fields.child(crate::labeled(tr(key), field));
            }
            let preparation = crate::EditorPreparation::all(preparations);
            p.editor(
                fields.child(crate::text(
                    crate::bundled_i18n::tr!("preview-units").into_owned(),
                )),
                Some(preparation),
            )
        })
        .expect("page setup is the inspector's only property")
        .build()
}
