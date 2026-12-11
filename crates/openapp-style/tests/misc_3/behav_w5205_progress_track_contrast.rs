//! w5-205: measured stock bar relation, independently composited on both grounds.
use openapp_paint::Color;
use openapp_style::{defaults, AccessibilityPreferences, Theme};

// SEAM-TEST-TAXONOMY: cell=THEME×ProgressTrack; kind=ship-gate; mechanism=one door chooses the strongest feasible tint across the complete adapted ring ground set; impossible sets return transparent and leave the separately witnessed stock ink unchanged
#[test]
fn every_stock_track_is_the_strongest_feasible_indicator_tint() {
    for (name, ctor) in [
        ("light", Theme::light as fn() -> Theme),
        ("dark", Theme::dark),
        ("graphite", Theme::devtools_graphite),
        ("system", Theme::system),
    ] {
        for adapted in [false, true] {
            let mut prefs = AccessibilityPreferences::default();
            prefs.increase_contrast = true;
            let t = if adapted {
                ctor().adapted_for_accessibility(&prefs)
            } else {
                ctor()
            };
            for indicator in [
                defaults::indicator(&t),
                t.primary,
                Color::rgb(10, 20, 30),
                Color::rgb(230, 240, 250),
                t.primary.with_alpha(80),
            ] {
                let ceiling = (f32::from(indicator.a())
                    * openapp_style::stock_literals::PROGRESS_TRACK_FRACTION)
                    .round() as u8;
                let grounds = [t.background, t.surface, t.secondary];
                let feasible: Vec<u8> = (0..=ceiling)
                    .filter(|&a| {
                        grounds.iter().all(|&g| {
                            let under = indicator.with_alpha(a).over(g);
                            indicator.over(under).contrast_against(under)
                                >= Color::AA_GRAPHIC_CONTRAST
                        })
                    })
                    .collect();
                let got = defaults::track(indicator, &t);
                assert_eq!(
                    got,
                    indicator.with_alpha(feasible.last().copied().unwrap_or(0)),
                    "{name}/increase_contrast={adapted}: strongest tint across every ground"
                );
            }
            for (ground, g) in [
                ("background", t.background),
                ("surface", t.surface),
                ("secondary", t.secondary),
            ] {
                let tint = defaults::track(t.primary, &t).over(g);
                eprintln!("{name}/increase_contrast={adapted}/{ground}: alpha={}, indicator/track={:.6}, indicator/ground={:.6}", defaults::track(t.primary, &t).a(), t.primary.over(tint).contrast_against(tint), t.primary.over(g).contrast_against(g));
            }
        }
    }
    let mut t = Theme::light();
    t.secondary = t.primary;
    assert_eq!(defaults::track(t.primary, &t).a(), 0, "secondary belongs to the ground set; this deliberately impossible set cannot be repaired by a track");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let defaults_ast = syn::parse_file(
        &std::fs::read_to_string(root.join("crates/openapp-style/src/defaults.rs")).unwrap(),
    )
    .unwrap();
    assert!(
        !defaults_ast
            .items
            .iter()
            .any(|i| matches!(i, syn::Item::Fn(f) if f.sig.ident == "progress_track")),
        "AP15: progress_track is retired, no delegate or alias"
    );
    struct Calls(usize);
    impl<'a> syn::visit::Visit<'a> for Calls {
        fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
            if let syn::Expr::Path(p) = &*e.func {
                let names: Vec<_> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                if names.ends_with(&["defaults".into(), "track".into()]) {
                    self.0 += 1;
                }
            }
            syn::visit::visit_expr_call(self, e);
        }
    }
    let progress = syn::parse_file(
        &std::fs::read_to_string(root.join("crates/openapp-widgets/src/progress.rs")).unwrap(),
    )
    .unwrap();
    let mut calls = Calls(0);
    syn::visit::Visit::visit_file(&mut calls, &progress);
    assert_eq!(calls.0, 2, "both progress painters read the one track door");
}

// SEAM-TEST-TAXONOMY: cell=THEME×IndicatorGround; kind=ship-gate; mechanism=the stock progress indicator clears the complete adapted ring ground set before any track exists
#[test]
fn every_stock_indicator_clears_the_ring_ground_set() {
    let mut failures = Vec::new();
    for (name, ctor) in [
        ("light", Theme::light as fn() -> Theme),
        ("dark", Theme::dark),
        ("graphite", Theme::devtools_graphite),
        ("system", Theme::system),
    ] {
        for adapted in [false, true] {
            let original = ctor();
            let mut prefs = AccessibilityPreferences::default();
            prefs.increase_contrast = true;
            let t = if adapted {
                original.adapted_for_accessibility(&prefs)
            } else {
                original
            };
            for (ground, g) in [
                ("background", t.background),
                ("surface", t.surface),
                ("secondary", t.secondary),
            ] {
                let ratio = defaults::indicator(&t).over(g).contrast_against(g);
                eprintln!(
                    "{name}/increase_contrast={adapted}/{ground}: indicator/ground={ratio:.6}"
                );
                if ratio < Color::AA_GRAPHIC_CONTRAST {
                    failures.push(format!("{name}/increase_contrast={adapted}/{ground}: indicator/ground={ratio:.6} (<3)"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "Derived stock indicator ground failures (W5-213; primary token remains unchanged):\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME×IndicatorOwner; kind=conformance; mechanism=both stock progress painters call the one derived role, not a copied colour recipe
#[test]
fn both_stock_progress_painters_read_the_indicator_door() {
    struct Calls(usize);
    impl<'a> syn::visit::Visit<'a> for Calls {
        fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
            if let syn::Expr::Path(p) = &*e.func {
                let names: Vec<_> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                if names.ends_with(&["defaults".into(), "indicator".into()]) {
                    self.0 += 1;
                }
            }
            syn::visit::visit_expr_call(self, e);
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ast = syn::parse_file(
        &std::fs::read_to_string(root.join("crates/openapp-widgets/src/progress.rs")).unwrap(),
    )
    .unwrap();
    let mut calls = Calls(0);
    syn::visit::Visit::visit_file(&mut calls, &ast);
    assert_eq!(
        calls.0, 2,
        "bar and spinner both read the one derived indicator door"
    );
}
