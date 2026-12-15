//! Integer timeline vocabulary and pure validation.
use crate::{PropertyError, PropertyErrorKind};
/// A timeline track's identity; tracks, clips and markers share one nonzero document-wide space.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct TimelineTrackId(u64);
impl TimelineTrackId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for TimelineTrackId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// A timeline clip's identity; tracks, clips and markers share one nonzero document-wide space.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct TimelineClipId(u64);
impl TimelineClipId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for TimelineClipId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// A timeline marker's identity; tracks, clips and markers share one nonzero document-wide space.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct TimelineMarkerId(u64);
impl TimelineMarkerId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for TimelineMarkerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
use std::collections::HashSet;

/// Integer time units per second; clips never store floating-point seconds.
///
/// Passed to [`TimelineDocument::new`](crate::TimelineDocument::new).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimelineTimebase {
    /// Positive ticks per second.
    pub ticks_per_second: u32,
}
impl Default for TimelineTimebase {
    fn default() -> Self {
        Self {
            ticks_per_second: 1000,
        }
    }
}
impl TimelineTimebase {
    /// A timebase of `ticks_per_second` integer ticks per second.
    pub fn new(ticks_per_second: u32) -> Self {
        Self { ticks_per_second }
    }
    /// Convert a rational frame rate exactly, refusing unrepresentable frames.
    pub fn ticks_for_frames(
        self,
        frames: i64,
        fps_numerator: u32,
        fps_denominator: u32,
    ) -> Result<i64, PropertyError> {
        if self.ticks_per_second == 0 || fps_numerator == 0 || fps_denominator == 0 {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("timeline-error-timebase"),
            ));
        }
        let n =
            i128::from(frames) * i128::from(self.ticks_per_second) * i128::from(fps_denominator);
        if n % i128::from(fps_numerator) != 0 {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("timeline-error-timebase-inexact"),
            ));
        }
        i64::try_from(n / i128::from(fps_numerator)).map_err(|_| {
            error(
                PropertyErrorKind::Limit,
                crate::bundled_i18n::tr!("timeline-error-time-overflow"),
            )
        })
    }
}
/// One selectable object of a timeline: a track, a clip or a marker.
///
/// Read from [`TimelineViewHandle::selection_signal`](crate::TimelineViewHandle::selection_signal)
/// and passed to [`TimelineViewHandle::select`](crate::TimelineViewHandle::select).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimelineObject {
    /// A track.
    Track(TimelineTrackId),
    /// A clip.
    Clip(TimelineClipId),
    /// A marker.
    Marker(TimelineMarkerId),
}
impl TimelineObject {
    /// The document-wide number the three kinds share.
    pub(super) fn raw(self) -> u64 {
        match self {
            Self::Track(id) => id.get(),
            Self::Clip(id) => id.get(),
            Self::Marker(id) => id.get(),
        }
    }
}
/// One stable track. All IDs share a document-wide namespace; zero is reserved.
///
/// Passed to [`TimelineDocument::new`](crate::TimelineDocument::new); a [`TimelineClip`](crate::TimelineClip) names its track by id.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimelineTrack {
    /// Stable ID.
    pub id: TimelineTrackId,
    /// Human-readable name.
    pub label: String,
    /// Prevent user edits to clips on this track.
    pub locked: bool,
}
/// A half-open, strictly positive-duration interval in integer ticks.
///
/// A [`TimelineDocument`](crate::TimelineDocument) holds the clips of every [`TimelineTrack`](crate::TimelineTrack).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimelineClip {
    /// Stable ID.
    pub id: TimelineClipId,
    /// Owning track.
    pub track: TimelineTrackId,
    /// Accessible clip name.
    pub label: String,
    /// Inclusive start tick.
    pub start: i64,
    /// Exclusive end tick.
    pub end: i64,
    /// Prevent this clip's edits.
    pub locked: bool,
}
/// A point marker, deliberately distinct from a zero-duration clip.
///
/// Set on a document with [`TimelineDocument::markers`](crate::TimelineDocument::markers).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimelineMarker {
    /// Stable ID.
    pub id: TimelineMarkerId,
    /// Human-readable name.
    pub label: String,
    /// Exact tick.
    pub tick: i64,
}
/// Authoritative application-owned timeline data.
///
/// `revision` counts the document's changes. The timeline advances it by one
/// with each edit it applies, and refuses an edit prepared against another
/// revision. Advance it yourself only when your own code changes the document
/// outside the timeline (a reload, a remote change), so an edit in flight is
/// refused as stale instead of overwriting that change.
///
/// Built by [`TimelineDocument::new`](crate::TimelineDocument::new) from a [`TimelineTimebase`](crate::TimelineTimebase), its [`TimelineTrack`](crate::TimelineTrack)s and its [`TimelineClip`](crate::TimelineClip)s.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimelineDocument {
    /// The change count compared before an edit applies; see the type's docs.
    pub revision: u64,
    /// Time unit definition.
    pub timebase: TimelineTimebase,
    /// Track order.
    pub tracks: Vec<TimelineTrack>,
    /// Intervals; overlaps are allowed unless the host rejects them.
    pub clips: Vec<TimelineClip>,
    /// Point markers.
    pub markers: Vec<TimelineMarker>,
}
impl TimelineTrack {
    /// An unlocked track.
    pub fn new(id: TimelineTrackId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            locked: false,
        }
    }
    /// Refuse edits to this track's clips.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}
impl TimelineClip {
    /// An unlocked clip on `track` spanning the ticks `start..end`.
    pub fn new(
        id: TimelineClipId,
        track: TimelineTrackId,
        label: impl Into<String>,
        start: i64,
        end: i64,
    ) -> Self {
        Self {
            id,
            track,
            label: label.into(),
            start,
            end,
            locked: false,
        }
    }
    /// Refuse moving or trimming this clip.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}
impl TimelineMarker {
    /// A marker at `tick`.
    pub fn new(id: TimelineMarkerId, label: impl Into<String>, tick: i64) -> Self {
        Self {
            id,
            label: label.into(),
            tick,
        }
    }
}
impl TimelineDocument {
    /// A revision-zero document without markers. The timeline constructor
    /// validates its contents.
    pub fn new(
        timebase: TimelineTimebase,
        tracks: Vec<TimelineTrack>,
        clips: Vec<TimelineClip>,
    ) -> Self {
        Self {
            revision: 0,
            timebase,
            tracks,
            clips,
            markers: Vec::new(),
        }
    }
    /// Replace the markers.
    pub fn markers(mut self, markers: Vec<TimelineMarker>) -> Self {
        self.markers = markers;
        self
    }
    /// Start from a stored revision instead of zero.
    pub fn revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }
}
impl crate::canvas_editor::RevisionedDocument for TimelineDocument {
    fn revision(&self) -> u64 {
        self.revision
    }
    fn set_revision(&mut self, v: u64) {
        self.revision = v;
    }
}
impl TimelineDocument {
    /// Query intersecting intervals on one track. Empty queries return no clips.
    /// Linear in the bounded input; painting itself is culled by SceneView.
    pub fn clips_in(
        &self,
        track: TimelineTrackId,
        range: std::ops::Range<i64>,
    ) -> Vec<&TimelineClip> {
        self.clips
            .iter()
            .filter(|c| {
                range.start < range.end
                    && c.track == track
                    && c.start < range.end
                    && range.start < c.end
            })
            .collect()
    }
}
/// A semantic edit shared by pointer, keyboard, numeric controls and host commands.
///
/// Each is applied to a [`TimelineDocument`](crate::TimelineDocument) as one change or refused whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineEdit {
    /// Insert an application-created track.
    AddTrack(TimelineTrack),
    /// Remove an empty, unlocked track. A locked track refuses as
    /// [`PropertyErrorKind::Locked`], a track that still holds clips as
    /// [`PropertyErrorKind::Rule`].
    RemoveTrack(TimelineTrackId),
    /// Insert an interval with a fresh application-owned ID.
    AddClip(TimelineClip),
    /// Atomically move to another track/start, preserving exact duration.
    MoveClip {
        /// Clip ID.
        id: TimelineClipId,
        /// Target track.
        track: TimelineTrackId,
        /// Target inclusive start.
        start: i64,
    },
    /// Replace both endpoints as one validated operation.
    TrimClip {
        /// Clip ID.
        id: TimelineClipId,
        /// New inclusive start.
        start: i64,
        /// New exclusive end.
        end: i64,
    },
    /// Rename an interval.
    RenameClip {
        /// Clip ID.
        id: TimelineClipId,
        /// New label.
        label: String,
    },
    /// Remove an unlocked interval.
    RemoveClip(TimelineClipId),
    /// Insert a point marker.
    AddMarker(TimelineMarker),
    /// Move a point marker.
    MoveMarker {
        /// Marker ID.
        id: TimelineMarkerId,
        /// Target tick.
        tick: i64,
    },
    /// Rename an unlocked track.
    RenameTrack {
        /// Track ID.
        id: TimelineTrackId,
        /// New name.
        label: String,
    },
    /// Rename a point marker.
    RenameMarker {
        /// Marker ID.
        id: TimelineMarkerId,
        /// New name.
        label: String,
    },
    /// Remove a point marker.
    RemoveMarker(TimelineMarkerId),
}
/// A shown edit/validation error; callers pass the catalog's message.
pub(super) fn error(kind: crate::PropertyErrorKind, message: impl Into<String>) -> PropertyError {
    PropertyError::new(kind, message)
}
/// Check a document's own shape: a positive timebase, nonzero IDs unique
/// across tracks, clips and markers, every clip on an existing track with a
/// positive half-open range, and at most 1,024 tracks, 10,000 clips and 1,024
/// markers. Locks are not looked at here: a locked clip or track refuses an
/// edit in [`TimelineEdit::apply`], and a document holding locked objects is valid.
pub fn validate_timeline(doc: &TimelineDocument) -> Result<(), PropertyError> {
    if doc.timebase.ticks_per_second == 0 {
        return Err(error(
            PropertyErrorKind::Invalid,
            crate::bundled_i18n::tr!("timeline-error-ticks-positive"),
        ));
    }
    if doc.tracks.len() > 1024 || doc.clips.len() > 10_000 || doc.markers.len() > 1024 {
        return Err(error(
            PropertyErrorKind::Limit,
            crate::bundled_i18n::tr!("timeline-error-size-limit"),
        ));
    }
    let mut ids = HashSet::new();
    for id in doc
        .tracks
        .iter()
        .map(|t| t.id.get())
        .chain(doc.clips.iter().map(|c| c.id.get()))
        .chain(doc.markers.iter().map(|m| m.id.get()))
    {
        if id == 0 || !ids.insert(id) {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("timeline-error-ids-unique"),
            ));
        }
    }
    let tracks: HashSet<_> = doc.tracks.iter().map(|t| t.id).collect();
    for clip in &doc.clips {
        if !tracks.contains(&clip.track) || clip.start >= clip.end {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("timeline-error-invalid-clip"),
            ));
        }
        if clip.end.checked_sub(clip.start).is_none() {
            return Err(error(
                PropertyErrorKind::Limit,
                crate::bundled_i18n::tr!("timeline-error-clip-duration-overflow"),
            ));
        }
    }
    Ok(())
}
impl TimelineEdit {
    /// Apply to a candidate snapshot. The document session owns validation,
    /// revision publication and the single host commit; do not edit live data here.
    pub fn apply(&self, doc: &mut TimelineDocument) -> Result<(), PropertyError> {
        let editable = |d: &TimelineDocument, id: TimelineClipId| -> Result<usize, PropertyError> {
            let i = d.clips.iter().position(|c| c.id == id).ok_or_else(|| {
                error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("timeline-error-clip-removed"),
                )
            })?;
            let c = &d.clips[i];
            if c.locked || d.tracks.iter().any(|t| t.id == c.track && t.locked) {
                Err(error(
                    PropertyErrorKind::Locked,
                    crate::bundled_i18n::tr!("timeline-error-clip-locked"),
                ))
            } else {
                Ok(i)
            }
        };
        match self {
            Self::AddTrack(track) => doc.tracks.push(track.clone()),
            Self::RemoveTrack(id) => {
                let i = doc.tracks.iter().position(|t| t.id == *id).ok_or_else(|| {
                    error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("timeline-error-track-removed"),
                    )
                })?;
                if doc.tracks[i].locked {
                    return Err(error(
                        PropertyErrorKind::Locked,
                        crate::bundled_i18n::tr!("timeline-error-track-locked"),
                    ));
                }
                if doc.clips.iter().any(|c| c.track == *id) {
                    return Err(error(
                        PropertyErrorKind::Rule,
                        crate::bundled_i18n::tr!("timeline-error-track-not-empty"),
                    ));
                }
                doc.tracks.remove(i);
            }
            Self::AddClip(c) => {
                if doc.tracks.iter().any(|t| t.id == c.track && t.locked) {
                    return Err(error(
                        PropertyErrorKind::Locked,
                        crate::bundled_i18n::tr!("timeline-error-target-track-locked"),
                    ));
                }
                doc.clips.push(c.clone());
            }
            Self::MoveClip { id, track, start } => {
                let i = editable(doc, *id)?;
                if doc.tracks.iter().any(|t| t.id == *track && t.locked) {
                    return Err(error(
                        PropertyErrorKind::Locked,
                        crate::bundled_i18n::tr!("timeline-error-target-track-locked"),
                    ));
                }
                let duration = doc.clips[i]
                    .end
                    .checked_sub(doc.clips[i].start)
                    .ok_or_else(|| {
                        error(
                            PropertyErrorKind::Limit,
                            crate::bundled_i18n::tr!("timeline-error-duration-overflow"),
                        )
                    })?;
                let end = start.checked_add(duration).ok_or_else(|| {
                    error(
                        PropertyErrorKind::Limit,
                        crate::bundled_i18n::tr!("timeline-error-time-overflow"),
                    )
                })?;
                doc.clips[i].track = *track;
                doc.clips[i].start = *start;
                doc.clips[i].end = end;
            }
            Self::TrimClip { id, start, end } => {
                let i = editable(doc, *id)?;
                doc.clips[i].start = *start;
                doc.clips[i].end = *end;
            }
            Self::RenameClip { id, label } => {
                let i = editable(doc, *id)?;
                doc.clips[i].label = label.clone();
            }
            Self::RemoveClip(id) => {
                let i = editable(doc, *id)?;
                doc.clips.remove(i);
            }
            Self::AddMarker(marker) => doc.markers.push(marker.clone()),
            Self::MoveMarker { id, tick } => {
                let m = doc
                    .markers
                    .iter_mut()
                    .find(|m| m.id == *id)
                    .ok_or_else(|| {
                        error(
                            PropertyErrorKind::Missing,
                            crate::bundled_i18n::tr!("timeline-error-marker-removed"),
                        )
                    })?;
                m.tick = *tick;
            }
            Self::RenameTrack { id, label } => {
                let t = doc.tracks.iter_mut().find(|t| t.id == *id).ok_or_else(|| {
                    error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("timeline-error-track-removed"),
                    )
                })?;
                if t.locked {
                    return Err(error(
                        PropertyErrorKind::Locked,
                        crate::bundled_i18n::tr!("timeline-error-track-locked"),
                    ));
                }
                t.label = label.clone();
            }
            Self::RenameMarker { id, label } => {
                let m = doc
                    .markers
                    .iter_mut()
                    .find(|m| m.id == *id)
                    .ok_or_else(|| {
                        error(
                            PropertyErrorKind::Missing,
                            crate::bundled_i18n::tr!("timeline-error-marker-removed"),
                        )
                    })?;
                m.label = label.clone();
            }
            Self::RemoveMarker(id) => {
                let i = doc
                    .markers
                    .iter()
                    .position(|m| m.id == *id)
                    .ok_or_else(|| {
                        error(
                            PropertyErrorKind::Missing,
                            crate::bundled_i18n::tr!("timeline-error-marker-removed"),
                        )
                    })?;
                doc.markers.remove(i);
            }
        }
        validate_timeline(doc)
    }
}
