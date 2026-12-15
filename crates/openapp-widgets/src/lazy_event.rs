//! `crate::lazy_event::LazyEvent` — the lazily-minted [`Event`] slot every
//! widget's one-shot accessor (`clicked()`, `submitted()`, `removed()`, …) is
//! built on. The type lives in the substrate as
//! [`openapp_widget::LazyEvent`] (W4: `Popup::dismissed()` needs the same slot
//! one crate down); this module is the crate-local path the widget sources
//! import it by. Semantics, the "why lazy" cost model and the subscriber-scope
//! footgun for lifecycle one-shots are documented on the type itself.
//!
//! [`Event`]: openapp_signals::Event

pub(crate) use openapp_widget::LazyEvent;
