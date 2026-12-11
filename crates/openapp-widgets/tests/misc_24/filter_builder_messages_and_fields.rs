//! What the filter builder shows the user, and how an app declares a schema
//! field.
//!
//! A refused Apply puts the error's text in the builder's summary. That text
//! is the localized message alone: the offending node stays the error's
//! `node` field, and a node number is no part of what the user reads.
//! A schema field's nullability and closed choices are builders on
//! `FilterField`, and `FilterBuilder::locale` pins the format of the numbers
//! the builder displays.
use openapp_a11y::AxRole;
use openapp_model::{CellKind, CellValue};
use openapp_signals::Signal;
use openapp_widgets::{
    validate_filter, FilterBuilder, FilterError, FilterField, FilterGroup, FilterLogic, FilterNode,
    FilterNodeId, FilterOperator, FilterRule,
};
use std::{cell::RefCell, rc::Rc};

/// The node every refused rule of this file carries.
const RULE: FilterNodeId = FilterNodeId::new(7);

fn group(rule: FilterRule) -> FilterGroup {
    FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![FilterNode::Rule(rule)])
}

fn count_fields() -> Vec<FilterField> {
    vec![FilterField::new("count", "Count", CellKind::Int)]
}

/// A rule that names a field the schema does not have.
fn unknown_field() -> FilterGroup {
    group(FilterRule::new(
        RULE,
        "missing",
        FilterOperator::Equals,
        vec![CellValue::Int(3)],
    ))
}

/// A rule the draft may hold but Apply refuses: no operand yet.
fn incomplete_rule() -> FilterGroup {
    group(FilterRule::new(
        RULE,
        "count",
        FilterOperator::Equals,
        Vec::new(),
    ))
}

#[test]
fn filter_error_displays_the_message_without_the_node_id() {
    openapp_widgets_testkit::on_main(|| {
        let error = validate_filter(&unknown_field(), &count_fields())
            .expect_err("a rule on an unknown field is refused");
        assert_eq!(error.node, RULE, "the error names the offending rule");
        assert!(!error.message.is_empty());
        assert_eq!(
            error.to_string(),
            error.message,
            "Display is the message the user reads, with no node number in front"
        );
    });
}

#[test]
fn refused_apply_shows_the_message_without_the_node_id() {
    openapp_widgets_testkit::on_main(|| {
        let refused: Rc<RefCell<Option<FilterError>>> = Rc::new(RefCell::new(None));
        let out = refused.clone();
        let nodes = openapp_widgets_testkit::published_tree(move || {
            let builder = FilterBuilder::new(Signal::new(incomplete_rule()), count_fields())
                .expect("the applied expression is structurally valid");
            *out.borrow_mut() = builder.handle().apply().err();
            builder.build()
        });
        let error = refused
            .borrow_mut()
            .take()
            .expect("Apply refuses a rule with no operand");
        assert_eq!(error.node, RULE);
        let shown: Vec<String> = nodes.into_iter().filter_map(|node| node.name).collect();
        assert!(
            shown.contains(&error.message),
            "the summary shows the message {:?}; published names: {shown:?}",
            error.message
        );
        let prefix = format!("{}:", error.node);
        assert!(
            !shown.iter().any(|text| text.starts_with(&prefix)),
            "no text shown to the user starts with the node number; published names: {shown:?}"
        );
    });
}

#[test]
fn filter_field_builders_declare_nullable_and_choices() {
    openapp_widgets_testkit::on_main(|| {
        use FilterOperator::{Equals, In, IsNotNull, IsNull, NotEquals};
        let plain = FilterField::new("status", "Status", CellKind::Text);
        assert!(!plain.nullable);
        assert!(plain.choices.is_empty());

        let open = CellValue::Text("open".into());
        let done = CellValue::Text("done".into());
        let status = FilterField::new("status", "Status", CellKind::Text)
            .nullable(true)
            .choices(vec![open.clone(), done.clone()]);
        assert!(status.nullable);
        assert_eq!(status.choices, vec![open.clone(), done]);
        assert_eq!(
            status.operators(),
            vec![Equals, NotEquals, In, IsNull, IsNotNull],
            "a closed nullable field offers equality, membership and the null tests"
        );

        let fields = vec![status];
        let rule = |operator, operands| group(FilterRule::new(RULE, "status", operator, operands));
        validate_filter(&rule(Equals, vec![open]), &fields).expect("a declared choice is accepted");
        validate_filter(&rule(IsNull, Vec::new()), &fields)
            .expect("a nullable field accepts the null test");
        let outside = validate_filter(
            &rule(Equals, vec![CellValue::Text("closed".into())]),
            &fields,
        )
        .expect_err("a value outside the declared choices is refused");
        assert_eq!(outside.node, RULE);
        validate_filter(&rule(IsNull, Vec::new()), &[plain])
            .expect_err("a field that is not nullable refuses the null test");
    });
}

#[test]
fn builder_locale_formats_displayed_choices() {
    openapp_widgets_testkit::on_main(|| {
        let nodes = openapp_widgets_testkit::published_tree(|| {
            let fields = vec![FilterField::new("ratio", "Ratio", CellKind::Float)
                .choices(vec![CellValue::Float(1.5), CellValue::Float(2.5)])];
            let applied = group(FilterRule::new(
                RULE,
                "ratio",
                FilterOperator::Equals,
                vec![CellValue::Float(1.5)],
            ));
            FilterBuilder::new(Signal::new(applied), fields)
                .expect("the applied expression is structurally valid")
                .locale(openapp_widgets::Locale::from_bcp47("de"))
                .build()
        });
        let choices: Vec<String> = nodes
            .into_iter()
            .filter(|node| node.role == AxRole::ComboBox)
            .filter_map(|node| node.value)
            .collect();
        assert!(
            choices.iter().any(|value| value == "1,5"),
            "the operand's choice reads with the German decimal comma; combo boxes show {choices:?}"
        );
    });
}
