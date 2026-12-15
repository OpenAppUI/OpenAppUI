//! w5-169: required is a painted label part and a published input property.
use crate::common::{on_main, published_node};
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};
#[path = "../support/native_paint_recorder.rs"]
mod native_paint_recorder;
use native_paint_recorder::NativePaintRecorder;
const SIZE: Size = Size {
    width: 640.0,
    height: 360.0,
};
struct Fields {
    required: Signal<String>,
    optional: Signal<String>,
    marker_style: openapp_widget::InkSurfaceStyle,
}
impl FormFields for Fields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::row(vec![
            FormField::new("Required", FormFieldKind::text(self.required.clone()), true)
                .required_marker_style(self.marker_style.clone()),
            FormField::new(
                "Optional",
                FormFieldKind::text(self.optional.clone()),
                false,
            ),
        ])]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}
fn styled_fixture(
    dir: LayoutDirection,
    dark: bool,
    marker_style: openapp_widget::InkSurfaceStyle,
) -> HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new_once(|| {
        WidgetApp::root(FormDialog::new(
            Signal::new(true),
            Fields {
                required: Signal::new(String::new()),
                optional: Signal::new(String::new()),
                marker_style,
            },
        ))
    })
    .theme(Signal::new(if dark {
        Theme::dark()
    } else {
        Theme::light()
    }));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, dir);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
fn fixture(dir: LayoutDirection, dark: bool) -> HeadlessHarness<WidgetApp> {
    styled_fixture(dir, dark, Default::default())
}
fn record_required_label(h: &mut HeadlessHarness<WidgetApp>) -> NativePaintRecorder {
    let (label, _, _) = inputs(h)
        .into_iter()
        .find(|(_, _, required)| *required)
        .unwrap();
    let rt = crate::common::main_runtime(h);
    let arena = rt.arena();
    let root = rt
        .live_geometry_roots_for_test()
        .into_iter()
        .find_map(|root| label_paint_root(rt, root, label))
        .unwrap_or(label);
    let mut owners = std::collections::HashSet::new();
    descendants(&arena, root, &mut owners);
    drop(arena);
    let mut painter = NativePaintRecorder::for_widgets(owners);
    let window = h.window_id();
    let rt = h.app_mut().runtime_mut(window).unwrap();
    rt.mark_window_paint_dirty_for_test();
    rt.paint(&mut painter);
    painter
}
fn inputs(h: &HeadlessHarness<WidgetApp>) -> Vec<(WidgetId, WidgetId, bool)> {
    let rt = crate::common::main_runtime(h);
    let arena = rt.arena();
    let mut found = Vec::new();
    for hit in rt.ax_hits() {
        if hit.node.role != openapp_a11y::AxRole::TextField {
            continue;
        }
        let openapp_platform::AxTarget::Widget(id) = hit.target else {
            continue;
        };
        let label = arena
            .resolved_labelled_by(id)
            .expect("form input's label edge");
        let node = published_node(rt, label).expect("published form label");
        let name = node
            .name
            .as_deref()
            .or(node.value.as_deref())
            .expect("label's spoken text");
        let required = match name {
            "Required" => true,
            "Optional" => false,
            other => panic!("unexpected form label: {other}"),
        };
        found.push((label, id, required));
    }
    assert_eq!(found.len(), 2, "both actual form inputs publish");
    found
}
fn descendants(
    arena: &openapp_widget::WidgetArena,
    id: WidgetId,
    ids: &mut std::collections::HashSet<WidgetId>,
) {
    if !ids.insert(id) {
        return;
    }
    let mut children = Vec::new();
    arena.get(id).expect("live label").children(&mut children);
    for child in children {
        descendants(arena, child, ids);
    }
}
fn label_paint_root(
    runtime: &openapp_widget::Runtime,
    id: WidgetId,
    label: WidgetId,
) -> Option<WidgetId> {
    let arena = runtime.arena();
    runtime
        .find(openapp_platform::query::Query::type_name("Row").in_subtree(id))
        .into_iter()
        .find(|candidate| {
            let mut children = Vec::new();
            arena.structural_children(*candidate, &mut children);
            children.first() == Some(&label)
        })
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=required/optional form inputs mount side by side and the actual published node's canonical AccessKit encoding carries required only for the required input
#[test]
fn required_is_published_on_the_input_optional_is_not() {
    on_main(|| {
        let h = fixture(LayoutDirection::Ltr, false);
        let rt = crate::common::main_runtime(&h);
        for (_, id, required) in inputs(&h) {
            let node = published_node(rt, id).expect("published input");
            let native = openapp_a11y::__private::ax_node_to_accesskit(&node);
            assert_eq!(
                native.is_required(),
                required,
                "required belongs to this field's input"
            );
        }
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=a required label submits a nonempty extra part at its own face and logical trailing side, while an optional label submits only itself in both directions/themes
#[test]
fn required_marker_paints_at_the_label_face_after_it_in_reading_order() {
    on_main(|| {
        let mut missing = Vec::new();
        for (dir, dir_name) in [(LayoutDirection::Ltr, "ltr"), (LayoutDirection::Rtl, "rtl")] {
            for dark in [false, true] {
                let mut h = fixture(dir, dark);
                if let Ok(phase) = std::env::var("W5169_CAPTURE_PHASE") {
                    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../target/codex-ten-evidence/w5169")
                        .join(phase);
                    std::fs::create_dir_all(&out).unwrap();
                    h.snapshot().write_png(&out.join(format!(
                        "{}-{dir_name}.png",
                        if dark { "dark" } else { "light" }
                    )));
                }
                let pairs = inputs(&h);
                let window = h.window_id();
                for (label, _, required) in pairs {
                    let rt = crate::common::main_runtime(&h);
                    let arena = rt.arena();
                    let root = if required {
                        rt.live_geometry_roots_for_test()
                            .into_iter()
                            .find_map(|root| label_paint_root(rt, root, label))
                            .unwrap_or(label)
                    } else {
                        label
                    };
                    let mut owners = std::collections::HashSet::new();
                    descendants(&arena, root, &mut owners);
                    drop(arena);
                    let mut painter = NativePaintRecorder::for_widgets(owners);
                    let rt = h.app_mut().runtime_mut(window).unwrap();
                    rt.mark_window_paint_dirty_for_test();
                    rt.paint(&mut painter);
                    let records = &painter.logical().paragraph_records;
                    let expected = if required { 2 } else { 1 };
                    if records.len() != expected {
                        missing.push(format!("{dir_name} dark={dark} required={required}: expected {expected} actual {}",records.len()));
                        continue;
                    }
                    assert_eq!(
                        records[0].glyph_count, 8,
                        "the unchanged label still paints"
                    );
                    if required {
                        assert!(records[1].glyph_count > 0, "missing marker text");
                        assert_eq!(
                            records[0].intrinsic_size.height, records[1].intrinsic_size.height,
                            "marker inherits the label face"
                        );
                        let label = painter.paragraph_rectangles[0];
                        let marker = painter.paragraph_rectangles[1];
                        if dir == LayoutDirection::Ltr {
                            assert!(
                                marker.origin.x >= label.origin.x + label.size.width,
                                "LTR marker trails the label"
                            );
                        } else {
                            assert!(
                                marker.origin.x + marker.size.width <= label.origin.x,
                                "RTL marker trails the label"
                            );
                        }
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "missing required marker part: {}",
            missing.join("; ")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=optional inputs retain the neutral native required flag as an independent positive control
#[test]
fn optional_input_retains_no_required_property() {
    on_main(|| {
        let h = fixture(LayoutDirection::Ltr, false);
        let rt = crate::common::main_runtime(&h);
        let (_, id, _) = inputs(&h)
            .into_iter()
            .find(|(_, _, required)| !*required)
            .unwrap();
        assert!(
            !openapp_a11y::__private::ax_node_to_accesskit(&published_node(rt, id).unwrap())
                .is_required()
        );
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=the required marker has the typed ink-surface part declaration instead of an unstyleable hardcoded glyph
#[test]
fn required_marker_has_a_typed_part_builder() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/form_dialog.rs"),
    )
    .unwrap();
    let parsed = syn::parse_file(&source).unwrap();
    let builder=parsed.items.iter().filter_map(|i|match i{syn::Item::Impl(i) if matches!(i.self_ty.as_ref(),syn::Type::Path(p) if p.path.segments.last().unwrap().ident=="FormField")=>Some(i),_=>None})
        .flat_map(|i|&i.items).find_map(|i|match i{syn::ImplItem::Fn(f) if f.sig.ident=="required_marker_style"=>Some(f),_=>None});
    let builder = builder.expect("FormField required marker part builder");
    assert!(matches!(builder.vis, syn::Visibility::Public(_)));
    assert!(builder.sig.inputs.iter().any(|a|matches!(a,syn::FnArg::Typed(t) if matches!(t.ty.as_ref(),syn::Type::Path(p) if p.path.segments.last().unwrap().ident=="InkSurfaceStyle"))));
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=the declared marker-part font source changes only the marker's actual paragraph and remains reactive through the stock styled widget path
#[test]
fn marker_part_typography_is_independent_and_reactive() {
    on_main(|| {
        let size = Signal::new(24.0_f32);
        let mut h = styled_fixture(
            LayoutDirection::Ltr,
            false,
            openapp_widget::InkSurfaceStyle::new().font_size(size.clone()),
        );
        let before = record_required_label(&mut h);
        let records = &before.logical().paragraph_records;
        assert_eq!(records.len(), 2);
        let label_height = records[0].intrinsic_size.height;
        let marker_height = records[1].intrinsic_size.height;
        assert!(marker_height > label_height);
        size.set(32.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = record_required_label(&mut h);
        let records = &after.logical().paragraph_records;
        assert_eq!(records[0].intrinsic_size.height, label_height);
        assert!(records[1].intrinsic_size.height > marker_height);
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=a live catalog locale switch relabels the same mounted marker to a word while retaining its input and label identities
#[test]
fn marker_relabels_from_the_catalog_without_remounting() {
    on_main(|| {
        let locale = openapp_i18n::install_locale_service(openapp_geo::Locale::EN_US);
        let french = "fr".parse::<openapp_geo::Locale>().unwrap();
        locale.set_available(vec![openapp_geo::Locale::EN_US, french.clone()]);
        let mut h = fixture(LayoutDirection::Ltr, false);
        let identities = inputs(&h);
        let before = record_required_label(&mut h);
        assert_eq!(before.logical().paragraph_records[1].glyph_count, 1);
        locale.set_locale(french);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = record_required_label(&mut h);
        assert_eq!(
            after.logical().paragraph_records[1].glyph_count,
            6,
            "French catalog spells requis"
        );
        assert_eq!(inputs(&h), identities);
        locale.set_locale(openapp_geo::Locale::EN_US);
    });
}
struct OtherInputs;
impl FormFields for OtherInputs {
    type Values = ();
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new(
                "Secret",
                FormFieldKind::password(Signal::new(String::new())),
                true,
            ),
            FormField::new("Consent", FormFieldKind::toggle(Signal::new(false)), true),
            FormField::new(
                "Quantity",
                FormFieldKind::number(Signal::new(Some(0.0))),
                true,
            ),
            FormField::new(
                "Choice",
                FormFieldKind::select(Signal::new(String::new()), Signal::new(vec!["One".into()])),
                true,
            ),
        ]
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=required targets the real password/checkbox/spinbutton/combobox nodes and does not create a wrapper semantic or automatic validation rule
#[test]
fn all_input_kinds_publish_required_and_the_app_still_owns_validation() {
    on_main(|| {
        let applied = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = applied.clone();
        let retained = std::rc::Rc::new(std::cell::RefCell::new(None));
        let anchor = retained.clone();
        let mut h = crate::common::mount(
            Size {
                width: 640.0,
                height: 700.0,
            },
            move || {
                let dialog = FormDialog::new(Signal::new(true), OtherInputs);
                *anchor.borrow_mut() = Some(
                    dialog
                        .applied()
                        .subscribe(move |_| count.set(count.get() + 1)),
                );
                dialog
            },
        );
        let hits = h.ax_walk();
        let mut roles = Vec::new();
        for hit in hits {
            let native = openapp_a11y::__private::ax_node_to_accesskit(&hit.node);
            if native.is_required() {
                roles.push(hit.node.role);
            }
        }
        assert_eq!(
            roles.len(),
            4,
            "one required property for each actual input"
        );
        for role in [
            openapp_a11y::AxRole::TextField,
            openapp_a11y::AxRole::Checkbox,
            openapp_a11y::AxRole::SpinButton,
            openapp_a11y::AxRole::ComboBox,
        ] {
            assert!(
                roles.contains(&role),
                "missing required input role {role:?}"
            );
        }
        assert!(h.ax_press("Apply").is_ok());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            applied.get(),
            1,
            "empty required values still obey the app's successful validator"
        );
        drop(retained);
    });
}
