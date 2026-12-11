# p5i18n-17 (C8) umbrella-surface witness fixture catalog — the source-language
# (en-US) bundle the `tr!` macro parses at macro-EXPANSION time for compile-time
# key/arg validation (DECISIONS.md Q6) when compiling the `openapp` crate's
# `p5i18n_c8_umbrella_i18n_surface` test target.
#
# `tr!` validates the call site (`openapp::tr!("greeting")`) against THIS bundle:
# `greeting` must exist and reference NO `{ $var }` (the witness calls it with no
# args). The RUNTIME resolution is independent — the macro only emits
# `translate("greeting", &args)`; the witness installs its own in-memory
# `FluentTranslator::from_test_catalogs([("en-US", "greeting = Hello"),
# ("fr-FR", "greeting = Bonjour")])` for the runtime round-trip. The catalog's
# `crates/openapp/build.rs` points `OPENAPP_I18N_DIR` here for that compile.
greeting = Hello
