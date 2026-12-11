use syn::visit::{self, Visit};
fn stores(source: &str) -> Vec<String> {
    struct Scan(Vec<String>);
    impl<'ast> Visit<'ast> for Scan {
        fn visit_field(&mut self, f: &'ast syn::Field) {
            let syn::Type::Path(p) = &f.ty else {
                return;
            };
            if !p
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident == "Cell" || s.ident == "RefCell")
            {
                return;
            }
            struct Shape(bool);
            impl<'ast> Visit<'ast> for Shape {
                fn visit_type_path(&mut self, p: &'ast syn::TypePath) {
                    self.0 |= p
                        .path
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "Rect" || s.ident == "SpaceRect");
                    visit::visit_type_path(self, p);
                }
            }
            let mut shape = Shape(false);
            shape.visit_type(&f.ty);
            if shape.0 || f.ident.as_ref().is_some_and(|n| n == "rtl") {
                self.0.push(f.ident.as_ref().unwrap().to_string());
            }
        }
    }
    let mut s = Scan(vec![]);
    s.visit_file(&syn::parse_file(source).unwrap());
    s.0
}
#[test]
fn number_calendar_color_have_no_mutable_current_geometry_store() {
    let mut findings = vec![];
    for file in ["number/mod.rs", "calendar_view.rs", "color_picker.rs"] {
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src")
                .join(file),
        )
        .unwrap();
        for field in stores(&source) {
            findings.push(format!("{file}::{field}"));
        }
    }
    assert!(
        findings.is_empty(),
        "derive current regions from canonical inputs: {findings:?}"
    );
}
#[test]
fn geometry_store_control_detects_renames_tuples_collections_and_direction_copy() {
    assert_eq!(stores("struct A { renamed: Cell<(Rect<Visual>, Rect<Visual>)>, alias: Cell<SpaceRect<Local>>, cells: RefCell<Vec<(Date, Rect<Local>)>>, rtl: Cell<bool> }"),["renamed","alias","cells","rtl"]);
    assert!(stores(
        "struct A { output: Rc<PreparedGeometry<Rc<Bundle>>>, drag: Cell<Option<DragTarget>> }"
    )
    .is_empty());
}
