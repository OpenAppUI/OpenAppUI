//! The numeric binding carries absence in its value when the app's number is
//! optional, and binds a plain number directly when it is not.
#[test]
fn number_field_has_one_optional_binding_and_needs_no_placeholder_gesture() {
    let source = include_str!("../../src/number/mod.rs");
    let code: String = source.split_whitespace().collect();
    assert!(
        code.contains("pubfnnumber_field<T:Number>(value:implInto<NumberBinding<T>>)"),
        "NumberField binds through the one NumberBinding"
    );
    // Absence stays a value: an optional number binds `Signal<Option<T>>`.
    assert!(
        code.contains("impl<T:Number>From<Signal<Option<T>>>forNumberBinding<T>"),
        "an optional number must bind Signal<Option<T>>, absence as None"
    );
    // The shared table must build an absent number, rather than clearing a seed.
    let cases = include_str!("../placeholder_support/mod.rs");
    let number = cases
        .split("name: \"NumberField\"")
        .nth(1)
        .unwrap()
        .split("PlaceholderCase")
        .next()
        .unwrap();
    assert!(
        number.contains("prepare: at_rest"),
        "{} must show its placeholder at rest",
        "NumberField"
    );
}
