//! W5-208: held presses on full-bleed content reach the row host's Active layer.
use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_style::{Style, Styleable, Theme};
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{selectable_row, text};
use openapp_widgets_testkit::{on_main, Capture, MountSpec};

fn drive(kind: u8, cancel: bool) {
    on_main(move || {
        openapp_text::test_font::install_test_font();
        let opacity = Signal::new(1.0f32);
        let declared = opacity.clone();
        let app = WidgetApp::new(move || {
            // Isolate the Active layer from the collection's independent selection/wash look.
            let slot = Style::default()
                .with_opacity(0.25)
                .with_wash(openapp_paint::Color::rgba(0, 0, 0, 0));
            let neutral = Style::default().with_wash(openapp_paint::Color::rgba(0, 0, 0, 0));
            let child: Box<dyn Widget> = match kind {
                0 => Box::new(
                    selectable_row(text("Held content").width(200.0).height(24.0))
                        .height(24.0)
                        .opacity(declared.clone())
                        .active_style(slot)
                        .hover_style(neutral),
                ),
                1 => Box::new(
                    openapp_widgets::list_view(
                        openapp_model::VecModel::from(vec!["Held content".to_string()]),
                        |s: &String, _| text(s.clone()).width(200.0).height(24.0),
                    )
                    .selection(
                        openapp_signals::Signal::new(openapp_model::Selection::new(
                            openapp_model::SelectionMode::None,
                        )),
                        |s: &String| s.clone(),
                    )
                    .height(60.0)
                    .opacity(declared.clone())
                    .active_style(slot)
                    .hover_style(neutral),
                ),
                _ => Box::new(
                    crate::style_support::slot_fixtures::probe_table()
                        .cell_template(|_, _, s: &String| text(s.clone()).width(200.0).height(24.0))
                        .selection(
                            openapp_signals::Signal::new(openapp_model::Selection::new(
                                openapp_model::SelectionMode::None,
                            )),
                            |row| row.index(),
                        )
                        .height(80.0)
                        .opacity(declared.clone())
                        .active_style(slot)
                        .hover_style(neutral),
                ),
            };
            WidgetApp::root(
                openapp_widgets::column()
                    .child(child)
                    .child(text("Passive sibling").height(24.0)),
            )
        })
        .theme(Signal::new(Theme::light()));
        let mut h = MountSpec::new(Size {
            width: 240.0,
            height: 150.0,
        })
        .capture(Capture::Unpainted)
        .install(app);
        h.tick();
        // Locate a real full-bleed text child and its host through committed hit geometry.
        let name = ["SelectableRow", "ListView", "TableView"][kind as usize];
        let hosts = h.find(openapp_platform::query::Query::type_name(name));
        assert_eq!(hosts.len(), 1, "one mounted row host");
        let host = hosts[0].owner;
        let texts = h.find(openapp_platform::query::Query::type_name("Text").in_subtree(host));
        let rect = texts
            .iter()
            .find_map(|node| h.widget_bounds(node.owner))
            .expect("committed full-bleed text geometry");
        let point = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        assert!(
            h.hit_chain(point).first().unwrap().type_name == "Text",
            "full-bleed content owns the press leaf: point {point:?}, rect {rect:?}, chain {:?}",
            h.hit_chain(point)
        );
        h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(point).build());
        h.tick();
        let rest = h.snapshot();
        let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch11/w5208");
        rest.write_png(&output.join(format!("{name}-rest.png")));
        let ink = Theme::light().on_background;
        let wanted = [ink.r(), ink.g(), ink.b(), 255];
        let role_pixels: Vec<_> = rest
            .rgba()
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, p)| (p == wanted).then_some(i))
            .collect();
        assert!(!role_pixels.is_empty(), "role ink must be present at rest");
        // A native control at the same declared alpha, without an Active input.
        // This preserves the renderer's glyph/layer rounding instead of assuming an ideal byte blend.
        opacity.set(0.25);
        h.tick();
        let control = h.snapshot();
        control.write_png(&output.join(format!("{name}-opacity-control.png")));
        assert!(
            role_pixels
                .iter()
                .any(|i| control.rgba()[i * 4..i * 4 + 4] != wanted),
            "the native opacity control changes role ink"
        );
        opacity.set(1.0);
        h.tick();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.tick();
        let bits = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .arena()
            .pseudo_state_bits(host);
        // Independent numeric contract permits this RED-first witness to compile before the bit exists.
        assert_ne!(
            bits & (1 << 9),
            0,
            "the runtime publishes ACTIVE_WITHIN on the strict declaring ancestor"
        );
        let held = h.snapshot();
        held.write_png(&output.join(format!("{name}-held.png")));
        let host_rect = h.widget_bounds(host).unwrap();
        let damage = h.last_damage_rects();
        assert!(!damage.is_empty(), "the Active layer actually repaints");
        assert!(
            damage.iter().all(|r| r.origin.x >= host_rect.origin.x - 1.0
                && r.origin.y >= host_rect.origin.y - 1.0
                && r.origin.x + r.size.width <= host_rect.origin.x + host_rect.size.width + 1.0
                && r.origin.y + r.size.height <= host_rect.origin.y + host_rect.size.height + 1.0),
            "Active publication dirtied outside its consuming host: {damage:?}, host {host_rect:?}"
        );
        assert!(
            role_pixels
                .iter()
                .any(|i| control.rgba()[i * 4..i * 4 + 4] != wanted
                    && held.rgba()[i * 4..i * 4 + 4] == control.rgba()[i * 4..i * 4 + 4]),
            "the held Active layer reaches the role ink at the native control's declared opacity"
        );
        if cancel {
            h.dispatch_event(&UiEvent::PointerCancelled);
        } else {
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(239.0, 149.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }
        h.tick();
        let bits = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .arena()
            .pseudo_state_bits(host);
        assert_eq!(bits & (1 << 9), 0, "release/cancel clears the host fact");
        let cleared = h.snapshot();
        cleared.write_png(&output.join(format!("{name}-cleared.png")));
        assert!(
            role_pixels
                .iter()
                .any(|i| cleared.rgba()[i * 4..i * 4 + 4] == wanted),
            "cleared Active restores the role ink"
        );
    });
}
// SEAM-TEST-TAXONOMY: cell=STATES×SelectableRow; kind=ship-gate; mechanism=real held press reaches role ink through full-bleed mounted content, off-host release clears
#[test]
fn selectable_row_active_reaches_content_and_release_clears() {
    drive(0, false);
}
// SEAM-TEST-TAXONOMY: cell=STATES×ListView; kind=ship-gate; mechanism=real held press reaches role ink through full-bleed mounted row, cancellation clears
#[test]
fn list_active_reaches_content_and_cancel_clears() {
    drive(1, true);
}
// SEAM-TEST-TAXONOMY: cell=STATES×TableView; kind=ship-gate; mechanism=real held press reaches role ink through full-bleed mounted cell, off-host release clears
#[test]
fn table_active_reaches_content_and_release_clears() {
    drive(2, false);
}

fn active_writes(source: &str) -> usize {
    use syn::visit::Visit;
    struct Writes(usize);
    impl<'ast> Visit<'ast> for Writes {
        fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
            if node.method == "set_pseudo_state_bit" && node.args.iter().any(|arg| matches!(arg, syn::Expr::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="ACTIVE_WITHIN"))) {self.0+=1;}
            syn::visit::visit_expr_method_call(self, node);
        }
    }
    let mut writes = Writes(0);
    writes.visit_file(&syn::parse_file(source).unwrap());
    writes.0
}
// SEAM-TEST-TAXONOMY: cell=STATES×runtime; kind=structural; mechanism=AST sees exactly the runtime producer's two bit writes, comment/string decoys are rejected and the producer has no dirty-mark method
#[test]
fn active_within_has_one_runtime_producer_without_broad_dirty_marks() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let producer =
        std::fs::read_to_string(root.join("openapp-widget/src/runtime/hover_within.rs")).unwrap();
    assert_eq!(
        active_writes(&producer),
        2,
        "one runtime clear/stamp producer"
    );
    let tree = syn::parse_file(&producer).unwrap();
    let active = tree
        .items
        .iter()
        .filter_map(|item| {
            if let syn::Item::Impl(i) = item {
                Some(i)
            } else {
                None
            }
        })
        .flat_map(|i| &i.items)
        .find_map(|item| {
            if let syn::ImplItem::Fn(f) = item {
                (f.sig.ident == "produce_active_within_bits").then_some(f)
            } else {
                None
            }
        })
        .expect("the sole producer");
    use syn::visit::Visit;
    struct Dirty(bool);
    impl<'ast> Visit<'ast> for Dirty {
        fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
            self.0 |= node.method.to_string().contains("dirty");
            syn::visit::visit_expr_method_call(self, node);
        }
    }
    let mut dirty = Dirty(false);
    dirty.visit_block(&active.block);
    assert!(!dirty.0, "flips publish only to subscribed host consumers");
    for file in [
        "openapp-widget/src/runtime.rs",
        "openapp-widget/src/runtime/pointer.rs",
        "openapp-widgets/src/list_view.rs",
        "openapp-widgets/src/table_view.rs",
        "openapp-widgets/src/selectable_row.rs",
    ] {
        assert_eq!(
            active_writes(&std::fs::read_to_string(root.join(file)).unwrap()),
            0,
            "second bit producer in {file}"
        );
    }
    assert_eq!(active_writes("// arena.set_pseudo_state_bit(id,pseudo::ACTIVE_WITHIN,true);\nfn decoy(){let _=\"ACTIVE_WITHIN\";}"),0);
}
