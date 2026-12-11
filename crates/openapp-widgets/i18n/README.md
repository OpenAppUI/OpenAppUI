# `openapp-widgets` crate-bundle i18n catalogs

These `.ftl` catalogs are the **crate-bundle layer** for `openapp-widgets`'
user-visible strings (the `DefaultTextContextMenu` labels, the `FormDialog`
Apply/Cancel labels, and the `FindBar` placeholder / button labels / match
counter). Landed by card **p5i18n-15** (C8a).

## Layout

```
i18n/
  en-US/widgets.ftl   ← the SOURCE language + the macro-time validation source
  fr/widgets.ftl
  de/widgets.ftl
  ja/widgets.ftl
  ar/widgets.ftl      ← RTL; the e2e golden prong is p5i18n-21's (ruling R12)
  es/widgets.ftl      ← w5-103, machine-written (not yet reviewed by a speaker)
  it/widgets.ftl      ← w5-103, machine-written (not yet reviewed by a speaker)
```

Every directory here is a row of `BUNDLED_WIDGET_CATALOGS` (and the reverse), and
every catalog defines every message of `en-US` with the same placeables and a
variant for every CLDR plural category of its language — both pinned by
`tests/spec_1/spec_w5103_bundled_catalogs_are_complete.rs` (card w5-103).

Directory names are the locale BCP-47 tag (`openapp_geo::Locale::as_bcp47()`),
matching `FluentTranslator`'s `root/<locale-bcp47>/*.ftl` walk and I18N.md:77.

## Registration contract (D-C8.1)

- **Crate-bundle layer, BELOW app bundles.** These catalogs register as the
  LOWEST-priority root through `openapp_i18n::FluentTranslator::from_roots`'s
  ordered-root mechanism (`roots[0]` = highest = the app; later roots =
  crate-shipped). An app-level catalog that redefines any key here **overrides**
  the crate string; a crate-only key still resolves from this bundle
  (I18N.md:109 app-over-crate priority).

- **Macro-time validation source.** The `tr!` proc-macro
  (`openapp-i18n-macros`) parses `en-US/widgets.ftl` at macro-EXPANSION time and
  validates every `tr!(<key>[, <arg> = …])` call site in this crate against the
  message ids + `{ $var }` reference sets here. The crate's `build.rs` points
  the macro at this directory by emitting
  `cargo:rustc-env=OPENAPP_I18N_DIR=<crate>/i18n` unconditionally, so an
  `OPENAPP_I18N_DIR` set for a whole app build never redirects it.
  A typo'd key or a mismatched arg set is therefore a **compile error at the
  call site**, not a runtime miss.

## Keys (14)

`context-menu-{cut,copy,paste,select-all}`,
`form-dialog-{apply,cancel}`,
`find-bar-{placeholder,prev,next,replace,replace-all,close,no-matches,match-counter}`.

`find-bar-match-counter` carries the `$current` / `$total` interpolation args
(D-C8.5); every other key is argument-free.
