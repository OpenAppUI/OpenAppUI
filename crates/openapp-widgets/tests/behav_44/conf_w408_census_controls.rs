// Register in an existing conf family; source_census is shared support.
use crate::style_support::source_census::{reconcile, Inventory};

#[test]
fn source_inventory_keeps_production_after_test_modules_and_feature_arms() {
    let mut found = Inventory::default();
    found.add_source(
        "fixture",
        r#"
        #[cfg(test)] mod tests { impl Styleable for TestOnly {} }
        impl openapp_style::Styleable for Dial {}
        #[cfg(not(test))] impl<T> Styleable for Generic<T> {}
        #[cfg(any(test, feature = "devtools"))] mod feature {
            impl Styleable for Featured {}
        }
        #[cfg(all(test, feature = "devtools"))] impl Styleable for AlsoTestOnly {}
        // impl Styleable for CommentOnly {}
        const TEXT: &str = "impl Styleable for StringOnly {}";
    "#,
    );
    assert_eq!(
        found.styleable,
        ["Dial", "Featured", "Generic"].map(str::to_owned).into()
    );
}

#[test]
fn unresolved_macro_producers_are_findings_instead_of_silent_omissions() {
    let mut found = Inventory::default();
    found.add_source(
        "fixture",
        r#"
        macro_rules! produce { ($ty:ty) => { impl Styleable for $ty {} }; }
        produce!(NewWidget);
    "#,
    );
    assert!(found.unresolved_producers.contains("fixture::produce"));
}

#[test]
fn identity_reconciliation_names_missing_stale_and_empty_populations() {
    let source = ["A", "B"].map(str::to_owned).into();
    let fixtures = ["A", "C", "A"].map(str::to_owned).into();
    assert_eq!(
        reconcile(&source, &fixtures),
        ["missing fixture: B", "stale fixture: C"]
    );
    assert_eq!(reconcile(&Default::default(), &Default::default()).len(), 2);
    assert!(reconcile(&source, &source).is_empty());
}

#[test]
fn typed_adapters_cannot_return_successful_subsets_or_discard_observations() {
    use crate::style_support::census_adapters::{require_all, Adapter, Identity, Observations};
    let a = Identity {
        production: "A",
        mounted: "A",
    };
    let b = Identity {
        production: "Builder",
        mounted: "Built",
    };
    let rows = [
        (a, "plain", Ok(1)),
        (b, "plain", Err("needs an opener".into())),
    ];
    let errors = require_all(rows)
        .err()
        .expect("a missing fixture refuses the entire adapter");
    assert!(errors[0].contains("Builder") && errors[0].contains("opener"));
    let cases = [
        Adapter {
            identity: a,
            variant: "plain",
            fixture: (),
        },
        Adapter {
            identity: a,
            variant: "alternate",
            fixture: (),
        },
    ];
    let mut observations = Observations::new(&cases);
    observations.record(&cases[0], vec!["pixel mismatch".into()]);
    let errors = observations.finish();
    assert!(errors
        .iter()
        .any(|s| s.contains("unobserved") && s.contains("alternate")));
    assert!(errors.iter().any(|s| s.contains("pixel mismatch")));
    let mut observations = Observations::new(&cases);
    for case in &cases {
        observations.record(case, Vec::new());
    }
    assert!(observations.finish().is_empty());
    let duplicate = [
        Adapter {
            identity: a,
            variant: "plain",
            fixture: (),
        },
        Adapter {
            identity: a,
            variant: "plain",
            fixture: (),
        },
    ];
    assert!(Observations::new(&duplicate)
        .finish()
        .iter()
        .any(|s| s.contains("duplicate identity")));
    let empty: Vec<Adapter<()>> = Vec::new();
    assert!(Observations::new(&empty)
        .finish()
        .iter()
        .any(|s| s.contains("empty")));
}

#[test]
fn current_module_graph_includes_dial_and_exported_widget_builders() {
    use crate::style_support::source_census::CrateGraph;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let graph = CrateGraph::read(&root);
    assert!(graph.inventory.styleable.contains("Dial"));
    assert!(
        graph.inventory.styleable.len() >= 46,
        "source inventory: {:?}",
        graph.inventory.styleable
    );
    for name in ["Dial", "dial", "TextFieldBuilder", "text_field"] {
        assert!(graph.exports.contains(name), "missing public export {name}");
    }
    assert!(
        graph.inventory.unresolved_producers.is_empty(),
        "macro producers require explicit expansion adapters: {:?}",
        graph.inventory.unresolved_producers
    );
}

// Cross-owner and resolved-export controls.
#[test]
fn support_exports_stay_private_but_public_aliases_and_hidden_modules_are_enrolled() {
    use crate::style_support::source_census::CrateGraph;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("w408-support-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("lib.rs"),
        r#"
        pub mod __private {
            pub struct Internal; impl Widget for Internal {}
            pub struct Exposed; impl Widget for Exposed {}
        }
        pub use __private::Exposed as PublicAlias;
        #[doc(hidden)] pub mod ordinary {
            pub struct HiddenWidget; impl Widget for HiddenWidget {}
        }
        pub struct AppWidget; impl Widget for AppWidget {}
    "#,
    )
    .unwrap();
    let graph = CrateGraph::read(&root.join("lib.rs"));
    let identities = graph.public_widget_identities();
    assert!(graph
        .inventory
        .qualified_widgets
        .contains("__private::Internal"));
    assert!(!identities.contains("__private::Internal"));
    for public in ["__private::Exposed", "ordinary::HiddenWidget", "AppWidget"] {
        assert!(
            identities.contains(public),
            "missing app-facing identity {public}"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resolved_exports_follow_private_module_aliases_and_do_not_match_homonyms() {
    use crate::style_support::source_census::CrateGraph;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("w408-source-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("lib.rs"),
        r#"
        mod private;
        mod other { pub struct Leaf; impl Widget for Leaf {} }
        pub use private::Leaf as Renamed;
        pub use external_crate::Leaf;
        #[cfg(test)] mod absent_test_module;
        #[cfg(feature = "devtools")] pub mod gated {
            pub struct FeatureLeaf; impl Widget for FeatureLeaf {}
        }
    "#,
    )
    .unwrap();
    std::fs::write(
        root.join("private.rs"),
        "pub struct Leaf; impl Widget for Leaf {}",
    )
    .unwrap();
    let graph = CrateGraph::read(&root.join("lib.rs"));
    assert_eq!(
        graph.export_targets.get("Renamed").map(String::as_str),
        Some("private::Leaf")
    );
    let identities = graph.public_widget_identities();
    assert!(identities.contains("private::Leaf"));
    assert!(identities.contains("gated::FeatureLeaf"));
    assert!(
        !identities.contains("other::Leaf"),
        "an external export's spelling cannot expose a private homonym"
    );
    assert_eq!(
        graph.files.len(),
        2,
        "test-only external module must not be read"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn cross_owner_inventory_includes_feature_gated_devtools_and_testkit_widgets() {
    let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let owners = crate::style_support::source_census::owner_inventory(crate_dir.parent().unwrap());
    assert_eq!(owners.len(), 4);
    assert!(owners["openapp-widgets"]
        .inventory
        .styleable
        .contains("Dial"));
    assert!(
        owners["openapp-devtools"]
            .inventory
            .widget
            .contains("DevToolsRoot"),
        "the devtools feature world must be inventoried even in a default build"
    );
    assert!(owners["openapp-widgets-testkit"]
        .inventory
        .widget
        .contains("TestBox"));
    assert!(owners["openapp-widget"]
        .inventory
        .widget
        .contains("PopupWhen"));
    for (owner, graph) in owners {
        assert!(!graph.files.is_empty(), "{owner}: empty module graph");
        eprintln!("w408 source owner {owner}: {} source files; public Widget identities {:?}; Styleable identities {:?}", graph.files.len(), graph.public_widget_identities(), graph.inventory.styleable);
    }
}

#[test]
fn thread_local_widget_storage_is_not_a_generated_widget_impl() {
    let mut found = Inventory::default();
    found.add_source(
        "fixture",
        "thread_local! { static BODY: RefCell<Option<Box<dyn Widget>>> = RefCell::new(None); }",
    );
    assert!(found.unresolved_producers.is_empty());
    assert!(found.widget.is_empty());
    found.add_source("fixture", "thread_local! { impl Widget for Hidden {} }");
    assert!(found.unresolved_producers.contains("fixture::thread_local"));
}

use crate::style_support::census_identities as actual_census_identities;

#[test]
fn actual_widget_identity_consumer_preserves_qualified_source_paths() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let graph = crate::style_support::source_census::CrateGraph::read(&root);
    assert_eq!(
        actual_census_identities::public_widgets(),
        graph.public_widget_identities(),
        "the consumed census must not collapse module-qualified identities to leaf names"
    );
}
#[test]
fn actual_geometry_and_theme_adapters_validate_override_keys_before_population_mapping() {
    let source = include_str!("../style_support/census.rs");
    let file = syn::parse_file(source).unwrap();
    for name in ["geometry", "theme"] {
        let function = file
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Fn(f) if f.sig.ident == name => Some(f),
                _ => None,
            })
            .expect("actual adapter");
        let calls: Vec<_> = function
            .block
            .stmts
            .iter()
            .enumerate()
            .filter_map(|(index, statement)| match statement {
                syn::Stmt::Expr(syn::Expr::Call(call), Some(_)) => match call.func.as_ref() {
                    syn::Expr::Path(path)
                        if path.path.segments.last().unwrap().ident
                            == "assert_live_fixture_overrides" =>
                    {
                        Some(index)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(
            calls.len(),
            1,
            "{name}: actual partial override keys require one fail-closed validation"
        );
        assert!(
            calls[0] < function.block.stmts.len() - 1,
            "{name}: validation must precede population mapping"
        );
    }
}

#[test]
fn fixture_identity_resolution_refuses_homonyms_and_accepts_explicit_qualified_cases() {
    use crate::style_support::source_census::reconcile_widget_identities;
    let source = ["left::Leaf", "right::Leaf", "single::Button"]
        .map(str::to_owned)
        .into();
    let ambiguous = ["Leaf", "Button"].map(str::to_owned).into();
    let errors = reconcile_widget_identities(&source, &ambiguous);
    assert!(errors
        .iter()
        .any(|s| s.contains("ambiguous fixture identity Leaf")
            && s.contains("left::Leaf")
            && s.contains("right::Leaf")));
    assert!(errors.iter().any(|s| s == "missing fixture: left::Leaf"));
    assert!(errors.iter().any(|s| s == "missing fixture: right::Leaf"));
    let explicit = ["left::Leaf", "right::Leaf", "Button"]
        .map(str::to_owned)
        .into();
    assert!(reconcile_widget_identities(&source, &explicit).is_empty());
    let stale = ["left::Leaf", "right::Leaf", "Button", "old::Gone"]
        .map(str::to_owned)
        .into();
    assert!(reconcile_widget_identities(&source, &stale)
        .iter()
        .any(|s| s == "stale fixture: old::Gone"));
}
#[test]
fn partial_override_keys_reject_stale_duplicate_and_vacuous_metadata() {
    let live = ["Button", "Button (Secondary)"].map(str::to_owned).into();
    let valid = r#"fn fixture(name:&str)->Option<()> {match name {"Button"=>Some(()),_=>None}}"#;
    assert!(
        actual_census_identities::fixture_override_findings(valid, "fixture", &live).is_empty()
    );
    let stale = valid.replace("Button", "Retired");
    assert_eq!(
        actual_census_identities::fixture_override_findings(&stale, "fixture", &live),
        ["stale override key: Retired"]
    );
    let duplicate = r#"fn fixture(name:&str)->Option<()> {match name {"Button"=>Some(()),"Button"=>Some(()),_=>None}}"#;
    assert_eq!(
        actual_census_identities::fixture_override_findings(duplicate, "fixture", &live),
        ["duplicate override key: Button"]
    );
    assert!(!actual_census_identities::fixture_override_findings(
        valid,
        "fixture",
        &Default::default()
    )
    .is_empty());
    let comment = r#"fn fixture(name:&str)->Option<()> {match name {// "Retired"=>Some(()),
    "Button"=>Some(()),_=>None}}"#;
    assert!(
        actual_census_identities::fixture_override_findings(comment, "fixture", &live).is_empty()
    );
}

#[test]
fn styleable_homonyms_cannot_silently_collapse_into_one_fixture_identity() {
    let panic = std::panic::catch_unwind(|| {
        let mut inventory = Inventory::default();
        inventory.add_source("left", "impl Styleable for Leaf {}");
        inventory.add_source("right", "impl Styleable for Leaf {}");
    })
    .expect_err("two qualified Styleable identities must not silently become one Leaf case");
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic");
    assert!(
        message.contains("left::Leaf") && message.contains("right::Leaf"),
        "name both ambiguous source identities: {message}"
    );
}

#[test]
fn styleable_qualification_preserves_feature_duplicates_and_distinct_types() {
    let mut inventory = Inventory::default();
    inventory.add_source(
        "module",
        r#"
        #[cfg(feature="first")] impl Styleable for Leaf {}
        #[cfg(not(feature="first"))] impl Styleable for Leaf {}
        impl Styleable for Another {}
    "#,
    );
    assert_eq!(
        inventory.styleable,
        ["Leaf", "Another"].map(str::to_owned).into()
    );
    assert_eq!(
        inventory.qualified_styleable,
        ["module::Leaf", "module::Another"]
            .map(str::to_owned)
            .into()
    );
    let panic = std::panic::catch_unwind(|| {
        let mut inventory = Inventory::default();
        inventory.add_source(
            "fixture",
            r#"
            mod left {impl Styleable for Leaf {}}
            mod right {impl Styleable for Leaf {}}
        "#,
        );
    });
    assert!(
        panic.is_err(),
        "inline namespaces must not disappear during the standalone inventory walk"
    );
}
