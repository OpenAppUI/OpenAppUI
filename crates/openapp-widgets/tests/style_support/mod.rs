//! **Shared infrastructure of the style conformance families `conf_2` and
//! `conf_3` (not a test module).** ONE source copy, `#[path]`-included by
//! both families; it holds no tests.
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

pub(crate) mod census;
pub(crate) mod census_identities;
pub(crate) mod slot_fixtures;
pub(crate) use census_identities::source_census;
pub(crate) mod census_adapters;

pub(crate) mod new_fixture_support;

pub(crate) mod canvas_editor_fixtures;
