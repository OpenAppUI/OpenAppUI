//! Checked occurrence data and immutable zone-aware visible-window projection.
use crate::{document_session::RevisionedDocument, PropertyError, PropertyErrorKind};
use openapp_civil::{CalendarDate, CivilTimeZone, DateTime, LocalResolution, ZoneDay};
use std::collections::{HashMap, HashSet};
/// An occurrence's range. All-day dates never become midnight instants.
///
/// `Timed` is a half-open interval of Unix seconds and `AllDay` an end-exclusive range of calendar dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleRange {
    /// Half-open instant interval, in Unix seconds.
    Timed(i64, i64),
    /// End-exclusive civil date range.
    AllDay(CalendarDate, CalendarDate),
}
/// A schedule occurrence's nonzero stable identity, independent of title/series.
///
/// Names a [`ScheduleEvent`](crate::ScheduleEvent) in [`ScheduleEdit`](crate::ScheduleEdit) commands and the scheduler handle's selection.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ScheduleEventId(u64);
impl ScheduleEventId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for ScheduleEventId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// One expanded occurrence. Recurrence expansion remains application-owned.
///
/// Built with [`ScheduleEvent::new`](crate::ScheduleEvent::new) from an id, a title and a [`ScheduleRange`](crate::ScheduleRange).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleEvent {
    /// Nonzero stable occurrence ID, independent of title/series.
    pub id: ScheduleEventId,
    /// Native/accessible title.
    pub title: String,
    /// Timed or all-day range.
    pub range: ScheduleRange,
    /// Refuse edit/delete/move/resize for this occurrence.
    pub locked: bool,
    /// Optional source-zone metadata; display-zone changes never overwrite it.
    pub source_zone: Option<String>,
    /// Optional application series ID; edits affect only this occurrence.
    pub series: Option<String>,
}
impl ScheduleEvent {
    /// An unlocked expanded occurrence. Source admission validates its range.
    pub fn new(id: ScheduleEventId, title: impl Into<String>, range: ScheduleRange) -> Self {
        Self {
            id,
            title: title.into(),
            range,
            locked: false,
            source_zone: None,
            series: None,
        }
    }
    /// Mark this occurrence as uneditable.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}
/// The visible source window's completeness. An unloaded window is not free time.
///
/// `Complete` and `Window` describe loaded data, `Loading` and `Failed` a window the host has not delivered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleCoverage {
    /// The entire supplied source is complete.
    Complete,
    /// A complete half-open civil date window, interpreted in the named zone.
    ///
    /// The name is compared as text with the display zone's
    /// [`CivilTimeZone::name`]: the window counts as loaded only when the two
    /// are the same identifier, so an alias of the same zone (`"Etc/UTC"` for
    /// `"UTC"`) reads as still loading. Take the name from
    /// the window being loaded, [`ScheduleWindow::zone`](crate::ScheduleWindow),
    /// rather than typing it again.
    Window(CalendarDate, CalendarDate, String),
    /// Host loading is pending; the previous data is not announced as complete.
    Loading,
    /// Host loading failed with a user-visible reason.
    Failed(String),
}
/// Authoritative explicit occurrence document, shared with host persistence.
///
/// Built with [`ScheduleDocument::new`](crate::ScheduleDocument::new) from its [`ScheduleEvent`](crate::ScheduleEvent)s.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleDocument {
    /// The change count compared before an edit applies. The scheduler
    /// advances it by one with each edit it applies; advance it yourself when
    /// your own code changes the events or the coverage outside the scheduler.
    pub revision: u64,
    /// Expanded occurrences; no recurrence engine or second records collection.
    pub events: Vec<ScheduleEvent>,
    /// Whether the host has supplied all events for the visible window.
    pub coverage: ScheduleCoverage,
}
impl Default for ScheduleDocument {
    fn default() -> Self {
        Self::new(vec![])
    }
}
impl ScheduleDocument {
    /// Revision-zero complete explicit source.
    pub fn new(events: Vec<ScheduleEvent>) -> Self {
        Self {
            revision: 0,
            events,
            coverage: ScheduleCoverage::Complete,
        }
    }
    /// Start from a stored revision instead of zero.
    pub fn revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }
    /// Validate IDs, finite checked ranges and source metadata. Maximum 10,000 events.
    pub fn validate(&self) -> Result<(), PropertyError> {
        if self.events.len() > 10_000 {
            return Err(error(PropertyErrorKind::Limit, "schedule-limit"));
        }
        let mut ids = HashSet::new();
        let utc = CivilTimeZone::named("UTC").map_err(zone_error)?;
        for e in &self.events {
            if e.id.get() == 0
                || e.id.get() > (u64::MAX - 9) / 9
                || !ids.insert(e.id)
                || e.title.len() > 4096
            {
                return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
            }
            validate_range(&utc, &e.range)?;
            if let Some(zone) = &e.source_zone {
                CivilTimeZone::named(zone).map_err(zone_error)?;
            }
        }
        if let ScheduleCoverage::Window(start, end, zone) = &self.coverage {
            let z = CivilTimeZone::named(zone).map_err(zone_error)?;
            z.day(*start).map_err(zone_error)?;
            z.day(*end).map_err(zone_error)?;
            if date_key(*start) >= date_key(*end) {
                return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
            }
        }
        Ok(())
    }
}
impl RevisionedDocument for ScheduleDocument {
    fn revision(&self) -> u64 {
        self.revision
    }
    fn set_revision(&mut self, r: u64) {
        self.revision = r
    }
}
fn valid_date(date: CalendarDate) -> bool {
    CalendarDate::from_ymd(date.year, date.month, date.day) == date
        && (-9998..=9998).contains(&date.year)
}
pub(crate) fn date_key(date: CalendarDate) -> (i32, u8, u8) {
    (date.year, date.month, date.day)
}
fn validate_range(zone: &CivilTimeZone, range: &ScheduleRange) -> Result<(), PropertyError> {
    match range {
        ScheduleRange::Timed(start, end) => {
            if start >= end {
                return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
            }
            zone.at_instant(*start).map_err(zone_error)?;
            zone.at_instant(*end).map_err(zone_error)?;
        }
        ScheduleRange::AllDay(start, end) => {
            if !valid_date(*start) || !valid_date(*end) || date_key(*start) >= date_key(*end) {
                return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
            }
        }
    }
    Ok(())
}
/// Calendar presentation, all using the same operations and source selection.
///
/// `Agenda` lists occurrences, `Day` and `Week` place them on a time grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleMode {
    /// Compact chronological list for seven visible civil dates.
    Agenda,
    /// One civil day's actual elapsed-time axis.
    Day,
    /// Seven civil dates, starting at the explicit anchor date.
    Week,
}
/// An explicit resolution decision for a repeated wall clock.
///
/// `Earlier` and `Later` pick one of the two instants; `RequireChoice` refuses until the user picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleFold {
    /// Refuse the ambiguous edit and retain the draft.
    RequireChoice,
    /// Choose the earlier of the displayed instants.
    Earlier,
    /// Choose the later of the displayed instants.
    Later,
}
/// A checked single-occurrence command. All input routes call the same admission.
///
/// `Create`, `Replace`, `Delete`, `Move` and `Resize`; a refused edit changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleEdit {
    /// Insert one explicit occurrence, refusing a reused ID.
    Create(ScheduleEvent),
    /// Replace the title/range/metadata of one unlocked occurrence.
    Replace(ScheduleEvent),
    /// Remove one unlocked occurrence.
    Delete(ScheduleEventId),
    /// Move to a civil date/clock; timed duration and all-day day count are preserved.
    Move(ScheduleEventId, DateTime, ScheduleFold),
    /// Resize to an explicit checked range.
    Resize(ScheduleEventId, ScheduleRange),
}
/// One visible window identity for host async loading and stale-result checks.
///
/// Read it from [`SchedulerViewHandle::window_signal`](crate::SchedulerViewHandle::window_signal) and check a late result with [`SchedulerViewHandle::accepts_window`](crate::SchedulerViewHandle::accepts_window).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleWindow {
    /// First displayed date.
    pub start: CalendarDate,
    /// End-exclusive displayed date.
    pub end: CalendarDate,
    /// Named display zone, not a fixed offset.
    pub zone: CivilTimeZone,
    /// First actual instant in the displayed window.
    pub start_instant: i64,
    /// End-exclusive actual instant.
    pub end_instant: i64,
}
/// One split display segment, retaining the original occurrence identity.
///
/// An occurrence that crosses midnight yields one segment for each day it touches.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleSegment {
    /// Original stable occurrence ID.
    pub event: ScheduleEventId,
    /// Local date represented by this segment.
    pub date: CalendarDate,
    /// Zero-based date column.
    pub day: usize,
    /// Timed segment start/end instants; None for all-day.
    pub instants: Option<(i64, i64)>,
    /// Elapsed seconds from this day's actual start, zero for all-day.
    pub elapsed_start: i64,
    /// Actual segment duration; display minimum height does not change it.
    pub duration: i64,
    /// Deterministic overlap lane.
    pub lane: usize,
    /// Maximum concurrency of this connected overlap component.
    pub lanes: usize,
}
/// Immutable projection, computed outside painting from one accepted source/window.
///
/// Read it from [`SchedulerViewHandle::projection_signal`](crate::SchedulerViewHandle::projection_signal) to mirror what the view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleProjection {
    /// Request identity for the host.
    pub window: ScheduleWindow,
    /// Actual day boundaries, including skipped dates.
    pub days: Vec<ZoneDay>,
    /// Chronological split segments.
    pub segments: Vec<ScheduleSegment>,
    /// False for loading/failed/uncovered windows; never shown as an empty free calendar.
    pub complete: bool,
    /// Visible completeness/validation explanation.
    pub status: String,
}
/// Resolve an interactive local clock, refusing gaps and unchosen folds.
///
/// Answers the instant in Unix seconds; [`ScheduleFold`](crate::ScheduleFold) chooses between the two instants of a repeated wall clock.
pub fn resolve_schedule_local(
    zone: &CivilTimeZone,
    civil: DateTime,
    fold: ScheduleFold,
) -> Result<i64, PropertyError> {
    match zone.resolve_local(civil).map_err(zone_error)? {
        LocalResolution::Unique(v) => Ok(v.unix_seconds()),
        LocalResolution::Fold(a, b) => match fold {
            ScheduleFold::Earlier => Ok(a.unix_seconds()),
            ScheduleFold::Later => Ok(b.unix_seconds()),
            ScheduleFold::RequireChoice => {
                Err(error(PropertyErrorKind::LocalTime, "schedule-fold"))
            }
        },
        LocalResolution::Gap => Err(error(PropertyErrorKind::LocalTime, "schedule-gap")),
    }
}
/// Apply one checked edit to a draft. DocumentSession owns revision and atomic apply.
pub(crate) fn apply_edit(
    doc: &mut ScheduleDocument,
    edit: &ScheduleEdit,
    zone: &CivilTimeZone,
) -> Result<(), PropertyError> {
    let id = match edit {
        ScheduleEdit::Create(e) | ScheduleEdit::Replace(e) => e.id,
        ScheduleEdit::Delete(id) | ScheduleEdit::Move(id, ..) | ScheduleEdit::Resize(id, ..) => *id,
    };
    let index = doc.events.iter().position(|e| e.id == id);
    if !matches!(edit, ScheduleEdit::Create(_)) && index.is_none() {
        return Err(error(PropertyErrorKind::Missing, "schedule-missing"));
    }
    if index.is_some_and(|i| doc.events[i].locked) {
        return Err(error(PropertyErrorKind::Locked, "schedule-locked"));
    }
    match edit {
        ScheduleEdit::Create(e) => {
            if index.is_some() {
                return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
            }
            doc.events.push(e.clone())
        }
        ScheduleEdit::Replace(e) => doc.events[index.unwrap()] = e.clone(),
        ScheduleEdit::Delete(_) => {
            doc.events.remove(index.unwrap());
        }
        ScheduleEdit::Resize(_, range) => doc.events[index.unwrap()].range = range.clone(),
        ScheduleEdit::Move(_, local, fold) => {
            let range = match doc.events[index.unwrap()].range {
                ScheduleRange::Timed(start, end) => {
                    let next = resolve_schedule_local(zone, *local, *fold)?;
                    ScheduleRange::Timed(
                        next,
                        next.checked_add(end - start)
                            .ok_or_else(|| error(PropertyErrorKind::Invalid, "schedule-invalid"))?,
                    )
                }
                ScheduleRange::AllDay(start, end) => {
                    if !valid_date(local.date) {
                        return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
                    }
                    let days = DateTime::new(end, Default::default()).to_unix_seconds() / 86400
                        - DateTime::new(start, Default::default()).to_unix_seconds() / 86400;
                    ScheduleRange::AllDay(local.date, local.date.add_days(days))
                }
            };
            doc.events[index.unwrap()].range = range;
        }
    }
    doc.validate()
}
/// Project one day or seven anchor-relative dates. Limits source work and segment
/// cardinality, and uses half-open intersections for instants and civil dates.
pub fn project_schedule(
    doc: &ScheduleDocument,
    anchor: CalendarDate,
    mode: ScheduleMode,
    zone: &CivilTimeZone,
) -> Result<ScheduleProjection, PropertyError> {
    doc.validate()?;
    if !valid_date(anchor) {
        return Err(error(PropertyErrorKind::Invalid, "schedule-invalid"));
    }
    let z = zone;
    let count = if mode == ScheduleMode::Day { 1 } else { 7 };
    let days = (0..count)
        .map(|i| z.day(anchor.add_days(i)).map_err(zone_error))
        .collect::<Result<Vec<_>, _>>()?;
    let end = anchor.add_days(count);
    let end_instant = z.day(end).map_err(zone_error)?.start();
    let window = ScheduleWindow {
        start: anchor,
        end,
        zone: zone.clone(),
        start_instant: days[0].start(),
        end_instant,
    };
    let (complete, status) = match &doc.coverage {
        ScheduleCoverage::Complete => (true, String::new()),
        ScheduleCoverage::Window(a, b, tz)
            if tz == zone.name()
                && date_key(*a) <= date_key(anchor)
                && date_key(*b) >= date_key(end) =>
        {
            (true, String::new())
        }
        ScheduleCoverage::Failed(reason) => (false, reason.clone()),
        _ => (false, crate::bundled_i18n::message("schedule-loading")),
    };
    let mut segments = Vec::new();
    for (index, day) in days.iter().enumerate() {
        for event in &doc.events {
            let segment = match event.range {
                ScheduleRange::Timed(start, end)
                    if !day.is_skipped() && start < day.end() && end > day.start() =>
                {
                    let a = start.max(day.start());
                    let b = end.min(day.end());
                    Some((Some((a, b)), a - day.start(), b - a))
                }
                ScheduleRange::AllDay(start, end)
                    if date_key(start) <= date_key(day.date())
                        && date_key(day.date()) < date_key(end) =>
                {
                    Some((None, 0, 0))
                }
                _ => None,
            };
            if let Some((instants, elapsed_start, duration)) = segment {
                segments.push(ScheduleSegment {
                    event: event.id,
                    date: day.date(),
                    day: index,
                    instants,
                    elapsed_start,
                    duration,
                    lane: 0,
                    lanes: 1,
                })
            }
        }
    }
    if segments.len() > 70_000 {
        return Err(error(PropertyErrorKind::Limit, "schedule-limit"));
    }
    // Both timed and all-day packing use one half-open interval partitioner.
    for index in 0..days.len() {
        let intervals = segments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.day == index && s.instants.is_some())
            .map(|(i, s)| (i, s.elapsed_start, s.elapsed_start + s.duration, s.event))
            .collect::<Vec<_>>();
        for (i, (lane, lanes)) in partition(&intervals) {
            segments[i].lane = lane;
            segments[i].lanes = lanes;
        }
    }
    let all_day = doc
        .events
        .iter()
        .enumerate()
        .filter_map(|(i, event)| match event.range {
            ScheduleRange::AllDay(start, end)
                if date_key(start) < date_key(window.end)
                    && date_key(end) > date_key(window.start) =>
            {
                Some((
                    i,
                    DateTime::new(start, Default::default()).to_unix_seconds() / 86400,
                    DateTime::new(end, Default::default()).to_unix_seconds() / 86400,
                    event.id,
                ))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let packed = partition(&all_day);
    let event_index: HashMap<_, _> = doc
        .events
        .iter()
        .enumerate()
        .map(|(i, event)| (event.id, i))
        .collect();
    for segment in &mut segments {
        if segment.instants.is_none() {
            if let Some((lane, lanes)) = event_index.get(&segment.event).and_then(|i| packed.get(i))
            {
                segment.lane = *lane;
                segment.lanes = *lanes;
            }
        }
    }
    segments.sort_by_key(|s| (s.day, s.instants.is_some(), s.elapsed_start, s.event));
    Ok(ScheduleProjection {
        window,
        days,
        segments,
        complete,
        status,
    })
}
pub(crate) fn error(kind: PropertyErrorKind, key: &str) -> PropertyError {
    PropertyError::new(kind, crate::bundled_i18n::message(key))
}
pub(crate) fn zone_error(e: openapp_civil::ZoneError) -> PropertyError {
    match e {
        openapp_civil::ZoneError::UnknownZone => {
            error(PropertyErrorKind::Invalid, "schedule-unknown-zone")
        }
        openapp_civil::ZoneError::InvalidCivil => {
            error(PropertyErrorKind::Invalid, "schedule-invalid-clock")
        }
        openapp_civil::ZoneError::OutOfRange => {
            error(PropertyErrorKind::Limit, "schedule-out-of-range")
        }
    }
}

// End-before-start ties and stable-ID ordering give deterministic lane reuse.
pub(crate) fn partition(
    intervals: &[(usize, i64, i64, ScheduleEventId)],
) -> HashMap<usize, (usize, usize)> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut order = intervals.to_vec();
    order.sort_by_key(|(_, start, end, id)| (*start, *end, *id));
    let mut active = BinaryHeap::<Reverse<(i64, usize)>>::new();
    let mut free = BinaryHeap::<Reverse<usize>>::new();
    let mut component = Vec::new();
    let mut peak = 0;
    let mut next_lane = 0;
    let mut lanes = HashMap::new();
    for (index, start, end, _) in order {
        while active.peek().is_some_and(|Reverse((end, _))| *end <= start) {
            let Reverse((_, lane)) = active.pop().unwrap();
            free.push(Reverse(lane));
        }
        if active.is_empty() && !component.is_empty() {
            for i in component.drain(..) {
                if let Some(value) = lanes.get_mut(&i) {
                    let value: &mut (usize, usize) = value;
                    value.1 = peak;
                }
            }
            peak = 0;
            next_lane = 0;
            free.clear();
        }
        let lane = free.pop().map_or_else(
            || {
                let lane = next_lane;
                next_lane += 1;
                lane
            },
            |Reverse(lane)| lane,
        );
        active.push(Reverse((end, lane)));
        peak = peak.max(active.len());
        component.push(index);
        lanes.insert(index, (lane, 0));
    }
    for i in component {
        if let Some(value) = lanes.get_mut(&i) {
            value.1 = peak;
        }
    }
    lanes
}
