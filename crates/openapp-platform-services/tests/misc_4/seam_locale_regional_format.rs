//! svc-13: an explicit format region never comes from UI-language fallback.
use openapp_platform_services::locale::{formatting_region_from_tag, parse_preferred_tags};
#[test]
fn explicit_regions_are_canonical_and_neutral_invalid_tags_do_not_invent_us() {
    assert_eq!(formatting_region_from_tag("en-US"), Some("US".into()));
    assert_eq!(formatting_region_from_tag("sr-Cyrl-RS"), Some("RS".into()));
    assert_eq!(formatting_region_from_tag("es-419"), Some("419".into()));
    for tag in ["en", "sr-Cyrl", "", "not--a-tag"] {
        assert_eq!(formatting_region_from_tag(tag), None, "{tag}");
    }
}
#[test]
fn format_region_remains_independent_of_preferred_ui_language_region() {
    let ui = parse_preferred_tags(["en-GB", "fr-FR"]);
    assert_eq!(ui[0].region(), "GB");
    assert_eq!(formatting_region_from_tag("en-US"), Some("US".into()));
}
