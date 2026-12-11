use syn::visit::{self, Visit};
fn copies(src: &str) -> Vec<String> {
    struct Scan(Vec<String>);
    impl<'a> Visit<'a> for Scan {
        fn visit_item_struct(&mut self, s: &'a syn::ItemStruct) {
            if s.ident != "Breadcrumb" {
                return;
            }
            visit::visit_item_struct(self, s);
        }
        fn visit_field(&mut self, f: &'a syn::Field) {
            struct Shape {
                mutable: bool,
                geometry: bool,
                index: bool,
            }
            impl<'a> Visit<'a> for Shape {
                fn visit_type_path(&mut self, p: &'a syn::TypePath) {
                    for s in &p.path.segments {
                        self.mutable |= s.ident == "Cell" || s.ident == "RefCell";
                        self.geometry |= s.ident == "Rect" || s.ident == "Point";
                        self.index |= s.ident == "usize";
                    }
                    visit::visit_type_path(self, p);
                }
            }
            let mut shape = Shape {
                mutable: false,
                geometry: false,
                index: false,
            };
            shape.visit_type(&f.ty);
            if shape.mutable && (shape.geometry || shape.index) {
                self.0.push(f.ident.as_ref().unwrap().to_string());
            }
        }
    }
    let mut scan = Scan(vec![]);
    scan.visit_file(&syn::parse_file(src).unwrap());
    scan.0
}
#[test]
fn breadcrumb_has_no_mutable_chip_rect_index_or_second_origin_snapshot() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/breadcrumb.rs"),
    )
    .unwrap();
    assert!(
        copies(&src).is_empty(),
        "live chip bundle replaces copied placement: {:?}",
        copies(&src)
    );
    assert!(
        !src.contains("fn prepare_chips("),
        "remove the old preparation writer"
    );
}
#[test]
fn source_control_detects_nested_renamed_bands_indices_and_origin() {
    assert_eq!(copies("struct Breadcrumb { a: Rc<RefCell<Vec<Rect<Committed>>>>, b: Rc<RefCell<Vec<Option<usize>>>>, c: Rc<Cell<Point<Committed>>>, d: Cell<Option<usize>> }"),["a","b","c","d"]);
    assert!(copies("struct Breadcrumb { layout: Rc<PreparedGeometry<Rc<Geometry>>>, cursor: Signal<usize> } struct Other { current: Cell<Rect> }").is_empty());
}
