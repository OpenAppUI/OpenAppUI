use xtask::audit_presentation_values::scan_source;

#[test]
fn discovers_unknown_widgets_helpers_constants_and_property_fallbacks() {
    let source = r#"
        const CARD_RADIUS: f32 = 12.0;
        fn newly_added_widget(painter: &mut Painter, props: Props) {
            let radius = CARD_RADIUS;
            painter.fill_rrect(bounds, radius, &fill);
            painter.stroke_rrect(bounds, props.radius.unwrap_or(6.0), &fill, &stroke);
            text("hello").font_size(11.0);
            column().gap(8.0);
            let style = Style { corner_radius: Some(4.0), ..default() };
        }
        fn shared_helper() { Path::rounded_rect(bounds, CARD_RADIUS); }
    "#;
    let a = scan_source("new_widget.rs", source).unwrap();
    assert_eq!(a.findings.len(), 6, "{a:?}");
    assert!(a
        .findings
        .iter()
        .any(|f| f.function == "shared_helper" && f.value == 12.0));
    assert!(a.findings.iter().all(|f| f.line > 1));
}

#[test]
fn theme_read_elsewhere_does_not_excuse_a_fixed_radius() {
    let a = scan_source(
        "w.rs",
        r#"
        fn paint() {
            let fill = theme.surface;
            painter.fill_rrect(bounds, 12.0, &fill);
        }
    "#,
    )
    .unwrap();
    assert_eq!(a.findings.len(), 1);
}

#[test]
fn ignores_comments_tests_and_square_geometry_but_reports_uncertainty() {
    let a = scan_source(
        "w.rs",
        r#"
        // painter.fill_rrect(bounds, 99.0, &fill);
        #[cfg(test)] mod tests { fn fixture() { text().font_size(99.0); } }
        fn paint() {
            painter.fill_rrect(bounds, 0.0, &fill);
            painter.fill_rrect(bounds, bounds.height * 0.5, &fill);
            painter.fill_rrect(bounds, theme.radius.lg, &fill);
            text().font_size(props.font_size);
            let s = "text().font_size(99.0)";
        }
    "#,
    )
    .unwrap();
    assert!(a.findings.is_empty(), "{a:?}");
    assert_eq!(a.inputs, 4);
    assert_eq!(a.unresolved, 3);
}

#[test]
fn aliases_are_lexically_scoped_and_invalid_source_is_an_error() {
    let a = scan_source(
        "w.rs",
        r#"
        fn paint() {
            let r = 6.0;
            { let r = theme.radius.lg; painter.fill_rrect(bounds, r, &fill); }
            painter.fill_rrect(bounds, r, &fill);
        }
    "#,
    )
    .unwrap();
    assert_eq!(a.findings.len(), 1);
    assert_eq!(a.findings[0].value, 6.0);
    assert_eq!(a.unresolved, 1);
    assert!(scan_source("broken.rs", "fn broken(").is_err());
}

#[test]
fn newly_added_files_are_automatically_included() {
    let dir = std::env::temp_dir().join(format!(
        "presentation-audit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for layer in ["openapp-widget", "openapp-widgets"] {
        std::fs::create_dir_all(dir.as_path().join("crates").join(layer).join("src/nested"))
            .unwrap();
    }
    let file = dir
        .as_path()
        .join("crates/openapp-widgets/src/nested/future_widget.rs");
    std::fs::write(
        &file,
        "fn paint() { painter.fill_rrect(bounds, 9.0, &fill); }",
    )
    .unwrap();
    // Cargo owns membership.
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers=['crates/openapp-widget','crates/openapp-widgets']\nresolver='2'\n",
    )
    .unwrap();
    for layer in ["openapp-widget", "openapp-widgets"] {
        let member = dir.join("crates").join(layer);
        std::fs::write(
            member.join("__fixture_target.rs"),
            "const _FIXTURE: ()=();\n",
        )
        .unwrap();
        std::fs::write(member.join("Cargo.toml"), format!("[package]\nname='{layer}'\nversion='0.1.0'\nedition='2024'\n[lib]\npath='__fixture_target.rs'\n")).unwrap();
    }
    assert_eq!(
        xtask::audit_presentation_values::workspace_root(file.parent().unwrap()),
        Some(dir.canonicalize().unwrap())
    );
    let audit = xtask::audit_presentation_values::scan_workspace(dir.as_path()).unwrap();
    assert_eq!(audit.files, 1);
    assert_eq!(audit.findings.len(), 1);
    assert!(audit.findings[0].file.ends_with("future_widget.rs"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mutable_alias_does_not_keep_stale_constant_evidence() {
    let a = scan_source(
        "w.rs",
        r#"
        fn paint() {
            let mut radius = 12.0;
            radius = theme.radius.xl;
            painter.fill_rrect(bounds, radius, &fill);
        }
    "#,
    )
    .unwrap();
    assert!(a.findings.is_empty());
    assert_eq!(a.unresolved, 1);
}

#[test]
fn shadowed_and_mutable_bindings_are_not_constant_evidence() {
    for body in [
        "fn paint(FONT: f32) { text().font_size(FONT); }",
        "fn paint() { let (FONT, other) = props(); text().font_size(FONT); }",
        "fn paint() { let mut FONT = 12.; FONT += theme.size; text().font_size(FONT); }",
        "fn paint() { let mut FONT = 12.; change(&mut FONT); text().font_size(FONT); }",
    ] {
        let a = scan_source("shadow.rs", &format!("const FONT: f32 = 12.; {body}")).unwrap();
        assert!(a.findings.is_empty(), "{body}: {a:?}");
        assert_eq!(a.unresolved, 1);
    }
}

#[test]
fn unknown_report_retains_source_evidence() {
    let a = scan_source(
        "future.rs",
        "fn paint() {\n text().font_size(theme.échelle\n * props.scale);\n}",
    )
    .unwrap();
    assert_eq!(a.unresolved_inputs.len(), a.unresolved);
    let u = &a.unresolved_inputs[0];
    assert_eq!(
        (&*u.file, u.line, &*u.function, &*u.sink),
        ("future.rs", 2, "paint", "font_size")
    );
    assert_eq!(u.expression, "theme.échelle\n * props.scale");
}

#[test]
fn cli_rejects_unknown_arguments_and_missing_root() {
    use xtask::audit_presentation_values::run_with_args;
    assert_eq!(run_with_args(&["--typo".into()]), 2);
    assert_eq!(run_with_args(&["--root".into()]), 2);
}

#[test]
fn compound_test_cfg_is_excluded_but_feature_alternatives_are_not() {
    let a = scan_source(
        "cfg.rs",
        r#"
        #[cfg(all(test, feature = "__test-support"))]
        mod tests { fn paint() { text().font_size(99.); } }
        #[cfg(any(test, feature = "production"))]
        mod optional { fn paint() { text().font_size(props.size); } }
        #[cfg(not(test))]
        fn production() { text().font_size(props.size); }
    "#,
    )
    .unwrap();
    assert!(a.findings.is_empty());
    assert_eq!(a.unresolved, 2);
}
