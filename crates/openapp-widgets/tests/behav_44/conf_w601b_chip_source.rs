fn group_producer(item: &syn::ItemImpl) -> bool {
    use syn::visit::{self, Visit};
    fn receiver(expr: &syn::Expr, name: &str) -> bool {
        matches!(expr, syn::Expr::Field(field) if matches!(&*field.base, syn::Expr::Path(p) if p.path.is_ident("self"))
            && matches!(&field.member, syn::Member::Named(member) if member == name))
    }
    #[derive(Default)]
    struct Scan {
        bound: bool,
        wrap: bool,
        publish: bool,
        want: bool,
    }
    impl<'a> Visit<'a> for Scan {
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func {
                let names: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|p| p.ident.to_string())
                    .collect();
                self.bound |= names.ends_with(&["GeometryMount".into(), "bounds".into()])
                    && matches!(call.args.first(), Some(syn::Expr::Reference(arg)) if receiver(&arg.expr, "geometry_bounds"));
                self.wrap |= path.path.is_ident("wrap_chips") && call.args.len() == 4;
            }
            visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            self.publish |=
                call.method == "set_detached" && receiver(&call.receiver, "prepared_chips");
            self.want |= call.method == "want" && receiver(&call.receiver, "rows");
            visit::visit_expr_method_call(self, call);
        }
    }
    let method = |name: &str| {
        item.items.iter().find_map(|member| match member {
            syn::ImplItem::Fn(f) if f.sig.ident == name => Some(f),
            _ => None,
        })
    };
    let (Some(geometry), Some(placement)) = (method("geometry"), method("structural_placement"))
    else {
        return false;
    };
    let mut binding = Scan::default();
    binding.visit_block(&geometry.block);
    let mut producer = Scan::default();
    producer.visit_block(&placement.block);
    let children = matches!(placement.block.stmts.last(), Some(syn::Stmt::Expr(syn::Expr::Call(some), _))
        if matches!(&*some.func, syn::Expr::Path(p) if p.path.is_ident("Some"))
        && matches!(some.args.first(), Some(syn::Expr::Call(value))
            if matches!(&*value.func, syn::Expr::Path(p) if p.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>().ends_with(&["StructuralPlacement".into(), "new".into()]))
            && matches!(value.args.first(), Some(syn::Expr::MethodCall(call)) if call.method == "placements" && receiver(&call.receiver, "rows"))));
    binding.bound && producer.wrap && producer.publish && producer.want && children
}

#[test]
fn chip_geometry_has_no_mutable_rectangle_snapshot_or_prepare_writer() {
    use syn::visit::{self, Visit};
    struct Scan(usize);
    impl<'a> Visit<'a> for Scan {
        fn visit_type_path(&mut self, path: &'a syn::TypePath) {
            let wrapper = path.path.segments.last().unwrap();
            if wrapper.ident == "Cell" || wrapper.ident == "RefCell" {
                struct Rects(bool);
                impl<'a> Visit<'a> for Rects {
                    fn visit_type_path(&mut self, path: &'a syn::TypePath) {
                        self.0 |= path.path.segments.last().is_some_and(|p| p.ident == "Rect");
                        visit::visit_type_path(self, path);
                    }
                }
                let mut rects = Rects(false);
                visit::visit_type_path(&mut rects, path);
                self.0 += usize::from(rects.0);
            }
            visit::visit_type_path(self, path);
        }
    }
    let mut control = Scan(0);
    control.visit_file(
        &syn::parse_file("struct Renamed { x: Rc<RefCell<Vec<Rect<Local>>>> }").unwrap(),
    );
    assert_eq!(control.0, 1);
    for path in ["src/chip/chip_widget.rs", "src/chip/group.rs"] {
        let src =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
                .unwrap();
        let ast = syn::parse_file(&src).unwrap();
        let mut scan = Scan(0);
        scan.visit_file(&ast);
        assert_eq!(
            scan.0, 0,
            "{path}: geometry must derive, not store mutable rectangles"
        );
        let widget = if path.ends_with("chip_widget.rs") {
            "Chip"
        } else {
            "ChipGroup"
        };
        if widget == "Chip" {
            assert!(
                super::conf_w601_transient_templates_a::has_derived_binding(&ast, widget),
                "{path}: actual derived production binding required"
            );
            assert!(
                super::conf_w601_transient_templates_a::explicit_unbound_preparation(&src, widget)
                    .is_ok(),
                "{path}: only the explicit unbound fallback may publish geometry"
            );
        } else {
            let implementation = ast.items.iter().find_map(|item| match item {
                syn::Item::Impl(item) if item.trait_.as_ref().is_some_and(|(_, p, _)| p.segments.last().is_some_and(|p|p.ident == "Widget"))
                    && matches!(&*item.self_ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|p|p.ident == "ChipGroup")) => Some(item), _ => None,
            }).expect("real ChipGroup Widget implementation");
            assert!(group_producer(implementation), "mounted ChipGroup must publish the real structural wrap and owned child placements");
            for (from, to) in [
                ("self.rows.want(", "other.rows.want("),
                (
                    "self.prepared_chips.set_detached(",
                    "other.prepared_chips.set_detached(",
                ),
                (
                    "GeometryMount::bounds(&self.geometry_bounds)",
                    "GeometryMount::bounds(&other.geometry_bounds)",
                ),
                ("wrap_chips(", "orphan_wrap("),
            ] {
                assert!(
                    src.contains(from),
                    "negative control must mutate a real producer"
                );
                let altered = syn::parse_file(&src.replace(from, to)).unwrap();
                let changed = altered.items.iter().find_map(|item| match item {
                    syn::Item::Impl(item) if matches!(&*item.self_ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|p|p.ident == "ChipGroup"))
                        && item.trait_.as_ref().is_some_and(|(_,p,_)|p.segments.last().is_some_and(|p|p.ident == "Widget")) => Some(item), _ => None,
                }).unwrap();
                assert!(
                    !group_producer(changed),
                    "accepted unrelated producer {from}"
                );
            }
            assert!(
                !implementation.items.iter().any(
                    |item| matches!(item, syn::ImplItem::Fn(f) if f.sig.ident == "prepare_geometry")
                ),
                "mounted ChipGroup must derive its geometry"
            );
        }
    }
}
