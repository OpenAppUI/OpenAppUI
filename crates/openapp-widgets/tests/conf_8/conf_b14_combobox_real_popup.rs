//! B#14: actual receiving-runtime PopupWhen is the only list receiver.
#![forbid(unsafe_code)]
#[test]
fn combobox_has_no_never_mounted_popup_inspection_path() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/combobox.rs"),
    )
    .unwrap();
    let tree = syn::parse_file(&source).unwrap();
    #[derive(Default)]
    struct Doors {
        stale: Vec<String>,
        real: usize,
    }
    impl<'a> syn::visit::Visit<'a> for Doors {
        fn visit_field(&mut self, f: &'a syn::Field) {
            if f.ident
                .as_ref()
                .is_some_and(|name| name == "dropdown_popup")
            {
                self.stale.push("dropdown_popup".into());
            }
            syn::visit::visit_field(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
            if ["build_dropdown_popup", "popup"].contains(&f.sig.ident.to_string().as_str()) {
                self.stale.push(f.sig.ident.to_string());
            }
            if f.sig.ident == "build_list_host" {
                self.real += 1;
            }
            syn::visit::visit_impl_item_fn(self, f);
        }
    }
    let mut doors = Doors::default();
    syn::visit::Visit::visit_file(&mut doors, &tree);
    assert_eq!(doors.real, 1, "the production PopupWhen list host remains");
    assert!(
        doors.stale.is_empty(),
        "B#14: never-mounted duplicate popup doors: {:?}",
        doors.stale
    );
}
