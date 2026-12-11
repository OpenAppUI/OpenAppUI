//! Native variant intent and snapshot witnesses, outside-only preparation.
use super::*;
fn source(model: &mut RichDocModel) -> RegionId {
    model.create_region(vec![]).unwrap()
}
fn bind(region: RegionId) -> PageRegionBinding {
    PageRegionBinding {
        region,
        settings: Default::default(),
    }
}
#[test]
fn first_override_then_physical_parity_then_default_are_distinct_choices() {
    let mut m = RichDocModel::new();
    let default = source(&mut m);
    let odd = source(&mut m);
    let even = source(&mut m);
    let first = source(&mut m);
    let role = PageRegionRole::Header;
    m.set_page_region(role, Some(bind(default))).unwrap();
    m.set_page_region_override(
        PageRegionVariant::Odd,
        role,
        PageRegionOverride::Bound(bind(odd)),
    )
    .unwrap();
    m.set_page_region_override(
        PageRegionVariant::Even,
        role,
        PageRegionOverride::Bound(bind(even)),
    )
    .unwrap();
    assert_eq!(m.page_region_for_page(role, 0).unwrap().region, odd);
    assert_eq!(m.page_region_for_page(role, 1).unwrap().region, even);
    m.set_page_region_override(
        PageRegionVariant::First,
        role,
        PageRegionOverride::Bound(bind(first)),
    )
    .unwrap();
    assert_eq!(m.page_region_for_page(role, 0).unwrap().region, first);
    assert_eq!(m.page_region_for_page(role, 2).unwrap().region, odd);
    m.set_page_region_override(PageRegionVariant::First, role, PageRegionOverride::Blank)
        .unwrap();
    assert_eq!(m.page_region_for_page(role, 0), None);
    m.set_page_region_override(PageRegionVariant::First, role, PageRegionOverride::Inherit)
        .unwrap();
    m.set_page_region_override(PageRegionVariant::Odd, role, PageRegionOverride::Inherit)
        .unwrap();
    assert_eq!(m.page_region_for_page(role, 0).unwrap().region, default);
    assert_eq!(m.page_region_for_page(PageRegionRole::Footer, 0), None);
}
#[test]
fn native_history_restores_all_variant_intent_without_a_second_page_store() {
    let mut m = RichDocModel::new();
    let r = source(&mut m);
    let mut history = crate::DocHistory::new();
    let caret = crate::DocCaret::start();
    history.snapshot(&m, caret, crate::SnapshotSource::Structural);
    m.set_page_region_override(
        PageRegionVariant::First,
        PageRegionRole::Footer,
        PageRegionOverride::Bound(bind(r)),
    )
    .unwrap();
    m.set_page_region_override(
        PageRegionVariant::Even,
        PageRegionRole::Header,
        PageRegionOverride::Blank,
    )
    .unwrap();
    assert!(history.undo(&mut m, caret).is_some());
    assert_eq!(
        m.page_region_override(PageRegionVariant::First, PageRegionRole::Footer),
        PageRegionOverride::Inherit
    );
    assert!(history.redo(&mut m, caret).is_some());
    assert_eq!(
        m.page_region_for_page(PageRegionRole::Footer, 0)
            .unwrap()
            .region,
        r
    );
    assert_eq!(
        m.page_region_override(PageRegionVariant::Even, PageRegionRole::Header),
        PageRegionOverride::Blank
    );
}
#[test]
fn retiring_an_explicit_variant_source_keeps_blank_intent_and_never_resurrects_default() {
    let mut m = RichDocModel::new();
    let default = source(&mut m);
    let alternate = source(&mut m);
    let role = PageRegionRole::Header;
    m.set_page_region(role, Some(bind(default))).unwrap();
    for variant in [PageRegionVariant::First, PageRegionVariant::Odd] {
        m.set_page_region_override(variant, role, PageRegionOverride::Bound(bind(alternate)))
            .unwrap();
    }
    assert!(m.remove_region(alternate));
    assert_eq!(m.page_region_for_page(role, 0), None);
    assert_eq!(m.page_region_for_page(role, 2), None);
    assert_eq!(m.page_region_for_page(role, 1).unwrap().region, default);
    assert_eq!(
        m.page_region_override(PageRegionVariant::First, role),
        PageRegionOverride::Blank
    );
}
#[test]
fn noops_and_invalid_override_settings_are_version_silent_and_pure_page_reads_never_allocate() {
    let mut m = RichDocModel::new();
    let r = source(&mut m);
    let v = m.version();
    let role = PageRegionRole::Header;
    assert_eq!(
        m.set_page_region_override(PageRegionVariant::First, role, PageRegionOverride::Inherit),
        Ok(false)
    );
    let bad = PageRegionBinding {
        region: r,
        settings: PageRegionSettings {
            edge_distance: f32::NAN,
            ..Default::default()
        },
    };
    assert_eq!(
        m.set_page_region_override(
            PageRegionVariant::First,
            role,
            PageRegionOverride::Bound(bad)
        ),
        Err(RegionError::InvalidSettings)
    );
    for page in [0, 1, 2, 3, usize::MAX] {
        assert_eq!(m.page_region_for_page(role, page), None);
    }
    assert_eq!(m.version(), v);
    assert_eq!(m.region(r).unwrap().paragraphs().len(), 1);
}

#[test]
fn source_union_is_distinct_and_retains_variant_only_logical_sources() {
    let mut model = RichDocModel::new();
    let first = source(&mut model);
    let odd = source(&mut model);
    model
        .set_page_region_override(
            PageRegionVariant::First,
            PageRegionRole::Header,
            PageRegionOverride::Bound(bind(first)),
        )
        .unwrap();
    model
        .set_page_region_override(
            PageRegionVariant::Odd,
            PageRegionRole::Header,
            PageRegionOverride::Bound(bind(odd)),
        )
        .unwrap();
    model
        .set_page_region_override(
            PageRegionVariant::Even,
            PageRegionRole::Footer,
            PageRegionOverride::Bound(bind(first)),
        )
        .unwrap();
    let before = model.version();
    assert_eq!(model.page_region_sources(), vec![first, odd]);
    assert_eq!(model.version(), before);
    model
        .set_page_region_override(
            PageRegionVariant::First,
            PageRegionRole::Header,
            PageRegionOverride::Blank,
        )
        .unwrap();
    assert!(
        model.page_region_sources().contains(&first),
        "the same source's other explicit role keeps it logically bound"
    );
}
