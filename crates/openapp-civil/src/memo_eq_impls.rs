//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! Every civil value is integer-only and `Eq`, so each takes the
//! [`reflexive_eq!`](openapp_geo::reflexive_eq) marker.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::reflexive_eq;

use crate::{CalendarDate, DateTime, Time, Weekday};

reflexive_eq!(
    CalendarDate,
    Time,
    DateTime,
    Weekday,
    crate::ZoneInstant,
    crate::ZoneDay,
    crate::ZoneError,
    crate::LocalResolution,
    crate::CivilTimeZone
);
