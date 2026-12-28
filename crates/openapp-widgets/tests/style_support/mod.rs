//! **Shared infrastructure of the style conformance families (not a test
//! module).** The crate `openapp-widgets-style-support` compiles it once for
//! every test target that uses it: it builds each public widget, which is slow
//! to compile. It holds no tests.
//!
//! * [`roster`] — every public widget constructor as a sweep case, the
//!   re-branded themes and the per-token theme moves the sweeps apply;
//! * [`overlay`] — the real-pipeline harness of the pixel lanes: mount in a
//!   definite frame, input, frames, and the overlay openers;
//! * [`scan`] — the production-source reader of the source-scanning arms;
//! * [`surface_primitives`] — which `Painter` calls paint a SURFACE, derived
//!   from the painter trait itself rather than hand-picked.

pub mod overlay;
pub mod roster;
pub mod scan;
pub mod surface_primitives;

pub mod census;
pub mod census_identities;
pub mod slot_fixtures;
pub use census_identities::source_census;
pub mod census_adapters;

pub mod new_fixture_support;

pub mod canvas_editor_fixtures;
pub mod styleable_fixtures;

/// The folder of `openapp-widgets`, whose sources the readers here read.
pub(crate) fn widgets_crate() -> &'static std::path::Path {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("this crate is at tests/style_support of openapp-widgets")
}
