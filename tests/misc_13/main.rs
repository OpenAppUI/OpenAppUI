//! Consolidated test target `misc_13`: the umbrella public-API surface gates.
//! Split from `misc_12` at the 8500-line family cap (api heat 2 closer): the
//! `conf_api_*` arms, the w6-10 umbrella reachability graph they all read
//! (`conf_w610_umbrella_reachability`) with its two other consumers, and the
//! reviewed registries those arms check (`*.txt` beside them).
//! Run one file: `cargo nextest run -p <crate> -E "test(<module>::)"`.

// w6-10: the umbrella reachability graph (source walk of `pub use` edges); every arm below reads it.

// No foreign crate's item reaches the umbrella surface; `__private` seams stay unexported.

// api-compat-residue: no alias / as-rename reaches the umbrella.
mod conf_api_compat_residue;

// api-plumbing-drop: no doc-hidden definition re-exported visibly, no framework plumbing in
// the root exports of openapp_widget / openapp_model.

// api-globs-aliases: no glob and no crate alias on the umbrella — every export is a written list.
mod conf_api_globs_aliases;

// api-host-neutral: the umbrella's surface is the same on every host.

// api-tuning-consts (policy P11): no umbrella-reachable numeric / Duration `pub const`
// outside the reviewed semantic registry (tests/misc_13/semantic_consts.txt).

// api-leftovers-5 (policy P11): no umbrella-reachable `pub fn` registers a `fn(..)` /
// owned `dyn Fn` callback — an occurrence is an `Event<T>` door.

// api-root-only: one documented umbrella path per item — the root unless a
// registered namespace module (tests/misc_13/umbrella_namespaces.txt) owns it.

// api-deref-removal: openapp::WidgetApp has no Deref, apps cannot set the menu policy, and its
// methods are a reviewed registry (tests/misc_13/widget_app_methods.txt).

// api-h1-snapshot (audit S2 / A16): every publishable crate has a non-empty api/ baseline
// (the stable shadow of `cargo xtask api-baseline --check`).
mod conf_api_baseline_present;

// api-h1-publish (audit S1: A1, A34, A41): no published crate names a publish=false crate,
// intra-workspace edges are `=` pins, release metadata is real, test-only features are `__`,
// and rust-version is the floor the tree needs.

// api-h1-census, enum rules inverted by api-h2 (policy P1): an umbrella-reachable enum is
// exhaustive unless growable_enums.txt registers it; an all-pub struct is #[non_exhaustive]
// or a reviewed closed value (closed_set_structs.txt).

// api-h1-census (policy P2): every umbrella-reachable trait is sealed or marked
// `User-implementable:` with its required items listed.

// api-h3 lane E (policy P5, audit A33): every umbrella-reachable error type implements Display +
// std::error::Error, embeds no foreign type and is named *Error / *Refused; no reachable
// signature carries Result<_, String>, Result<_, &str> or Result<_, Box<dyn Error>>.

// api-h3 lane P (audit A31, A35): every reachable fn's panic claim is true and
// every panic path documented, no part-style builder rejects a field of its
// kind at runtime, and WidgetId is minted only through the registered runtime
// door (tests/misc_13/widget_id_mint_sites.txt).

// api-h3 lane W (audit A20b): Widget carries only the widget author's contract
// (widget_contract_items.txt); the framework probes live on the sealed
// WidgetInternals, which nothing outside openapp-widget implements and the
// umbrella does not re-export (API W2; the erasure into_boxed_widget is contract).

// api-h3 lane D (audit A36): one umbrella-reachable reading direction, navigation direction and
// cell address (openapp::LayoutDirection, openapp::CellDirection, openapp::CellAddr).

// api-residue (audit A25 stage b, A26, A8, A38, A13, A40): an opaque MaybeSignal, no public
// Color field, a typed trace origin, gated test and platform plumbing, no enumeration array
// consts, and the accessor naming table (docs/CRATES.md, API policy 12, every crate).

// pre-release audit: a door that exists only for the framework (`__runtime-internal`, which a published
// crate always turns on) is #[doc(hidden)], and the API baseline names none of them.
mod conf_runtime_internal_off_the_surface;

// The umbrella WidgetApp doors an app can reach: no `&mut` door after run_app, no
// WindowId-keyed title builder, read-signal inputs, a reachable audit, no ordering
// panic or process exit at launch, and no native build without skia.
mod conf_widget_app_launch_surface;
