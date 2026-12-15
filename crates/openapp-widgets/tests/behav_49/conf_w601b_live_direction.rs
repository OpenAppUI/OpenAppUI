//! w6-01b: direction is a canonical bound input, not a prepared snapshot.
use std::{fs, path::Path};
use syn::visit::{self, Visit};

fn stored_direction_fields(source: &str) -> Vec<String> {
    struct Scan {
        fields: Vec<String>,
    }
    impl<'ast> Visit<'ast> for Scan {
        fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
            if item.attrs.iter().any(|a| {
                a.path().is_ident("cfg")
                    && a.parse_args::<syn::Path>()
                        .is_ok_and(|p| p.is_ident("test"))
            }) {
                return;
            }
            visit::visit_item_mod(self, item);
        }
        fn visit_field(&mut self, field: &'ast syn::Field) {
            let syn::Type::Path(cell) = &field.ty else {
                return;
            };
            let Some(last) = cell.path.segments.last() else {
                return;
            };
            if last.ident != "Cell" && last.ident != "RefCell" {
                return;
            }
            let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
                return;
            };
            if args.args.iter().any(|arg| matches!(arg, syn::GenericArgument::Type(syn::Type::Path(ty)) if ty.path.segments.last().is_some_and(|part| part.ident == "LayoutDirection"))) {
                self.fields.push(field.ident.as_ref().map(ToString::to_string).unwrap_or_else(|| "<tuple>".into()));
            }
        }
    }
    let mut scan = Scan { fields: Vec::new() };
    scan.visit_file(&syn::parse_file(source).expect("parse direction source"));
    scan.fields
}

#[test]
fn widgets_do_not_store_direction_in_prepare_cells() {
    fn scan(dir: &Path, findings: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                scan(&path, findings);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let source = fs::read_to_string(&path).unwrap();
                findings.extend(
                    stored_direction_fields(&source)
                        .into_iter()
                        .map(|field| format!("{}::{field}", path.display())),
                );
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut findings = Vec::new();
    for owner in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-devtools",
        "openapp-widgets-testkit",
    ] {
        scan(&crates.join(owner).join("src"), &mut findings);
    }
    assert!(
        findings.is_empty(),
        "stored direction copies must read their bound GeometryBounds direction: {findings:#?}"
    );
}

#[test]
fn direction_copy_source_control_detects_renamed_and_qualified_fields() {
    assert_eq!(
        stored_direction_fields(
            "struct Probe { renamed: std::cell::Cell<openapp_geo::LayoutDirection> }"
        ),
        ["renamed"]
    );
    assert_eq!(
        stored_direction_fields("struct Probe { direction: RefCell<LayoutDirection> }"),
        ["direction"]
    );
    assert!(
        stored_direction_fields("struct Probe { geometry: GeometryBounds, width: Cell<f32> }")
            .is_empty()
    );
    assert!(stored_direction_fields(
        "#[cfg(test)] mod tests { struct Probe { copied: Cell<LayoutDirection> } }"
    )
    .is_empty());
}

#[test]
#[cfg(feature = "__test-support")]
fn toolbar_reads_direction_flip_without_another_prepare_layout_or_paint() {
    use openapp_geo::{space::Rect, LayoutDirection};
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_widget::{GeometryBinding, Widget};
    openapp_test_worker::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let toolbar = openapp_widgets::toolbar()
                .child(openapp_widgets::button("first"))
                .child(openapp_widgets::button("second"));
            let bounds = Rect::new(40.0, 20.0, 100.0, 40.0);
            let bounds_source = Signal::new(Some(bounds));
            let direction = Signal::new(LayoutDirection::Ltr);
            let _binding = toolbar
                .geometry()
                .expect("toolbar geometry declaration")
                .bind(GeometryBinding::detached(
                    bounds_source.read_only(),
                    direction.read_only(),
                ));
            let theme = openapp_style::ComputedStyle::from_theme(&openapp_style::Theme::light());
            // The overflow decision the connected solve publishes for two
            // 80-px buttons in the 100-px bar. Heat 3 / U5-1 b2: was the
            // retired `Renderable::layout` estimate pass on a hand-built
            // `LayoutCtx`.
            toolbar.publish_overflow_for_test(&theme, vec![80.0, 80.0], bounds.size.width);
            openapp_widgets_testkit::refresh_widget_geometry(&toolbar, bounds);
            assert!(
                toolbar.overflow_snapshot().2,
                "initial layout must publish actual overflow membership"
            );
            let before = toolbar
                .overflow_chip_rect_for_test()
                .expect("fixture must overflow");
            let expected_x = bounds.origin.x + bounds.size.width
                - (before.origin.x - bounds.origin.x)
                - before.size.width;
            assert_ne!(
                before.origin.x, expected_x,
                "fixture must distinguish the two directions"
            );
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            // No prepare, layout or paint call between these two observations.
            let after = toolbar
                .overflow_chip_rect_for_test()
                .expect("same overflow membership");
            assert_eq!(after.origin.x, expected_x);
            assert_eq!(after.origin.y, before.origin.y);
            assert_eq!(after.size, before.size);
            assert_eq!(bounds_source.peek(), Some(bounds));
            direction.set(LayoutDirection::Ltr);
            SignalRuntime::settle_derived();
            assert_eq!(toolbar.overflow_chip_rect_for_test(), Some(before));
        });
    });
}
