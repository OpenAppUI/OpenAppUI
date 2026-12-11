//! Scene readouts use the process translator and the framework's Fluent layers.
/// Compiled scene catalogs, for layering beneath an application's messages.
/// The umbrella installs these alongside the widget catalogs. Lower-level
/// consumers can include this root in `FluentTranslator::from_static_roots`.
/// Non-English translations are machine-written and await speaker review.
/// The locales come in the order of `openapp_widgets::BUNDLED_WIDGET_CATALOGS`
/// (source language first), so a locale list read from either table is the
/// same list.
pub const BUNDLED_SCENE_CATALOGS: &[(&str, &str)] = &[
    ("en-US", include_str!("../i18n/en-US/scene.ftl")),
    ("ja", include_str!("../i18n/ja/scene.ftl")),
    ("ar", include_str!("../i18n/ar/scene.ftl")),
    ("de", include_str!("../i18n/de/scene.ftl")),
    ("fr", include_str!("../i18n/fr/scene.ftl")),
    ("es", include_str!("../i18n/es/scene.ftl")),
    ("it", include_str!("../i18n/it/scene.ftl")),
];
