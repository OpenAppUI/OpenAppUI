//! The flame graph's window of completed frames, kept apart from the
//! trace ring.
//!
//! The ring alone is too short a window: a full
//! repaint of widget-showcase is ~2,000 records (a `widget::paint` span, its
//! event and an after-children span per painted widget), so the
//! 10,000-record ring holds about five frames, and Aggregate would "average"
//! four or five of them. [`FrameHistory`] assembles each frame's flame bars as its
//! records arrive and keeps the last [`FRAME_HISTORY`] completed frames; the
//! flame graph fills its window from it with the frames the ring has dropped.
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use openapp_trace::{SpanId, TraceKind, TraceRecord};

use super::panes::FlameBar;

/// Completed frames kept: the flame graph's default window.
pub(crate) const FRAME_HISTORY: usize = 60;
/// Frames assembled at once; past it (exits lost) the oldest is dropped.
const OPEN_FRAME_LIMIT: usize = 8;

/// One completed frame: its root span and its flame bars (the root first,
/// then span-entry order).
#[derive(Debug)]
pub(crate) struct KeptFrame {
    pub(crate) id: SpanId,
    pub(crate) origin: u64,
    pub(crate) bars: Vec<FlameBar>,
}

/// A frame whose root span has not exited yet.
#[derive(Clone, Debug)]
struct OpenFrame {
    id: SpanId,
    origin: u64,
    bars: Vec<FlameBar>,
}

/// See the module docs. Fed every record the ring takes, by
/// [`super::subscriber::DevToolsSubscriber`].
#[derive(Clone, Debug, Default)]
pub(crate) struct FrameHistory {
    kept: VecDeque<Arc<KeptFrame>>,
    open: Vec<OpenFrame>,
    /// Open span → (its frame's root id, its bar's index in that frame).
    owner: HashMap<SpanId, (SpanId, usize)>,
}

impl FrameHistory {
    /// Take note of `record`, the ring's append number `sequence`. The flame
    /// graph's own rules: a depth-0 `frame` span opens a frame; a span whose
    /// parent is in an open frame joins it; a `signal::set` inside one is an
    /// instant marker (the only event the flame graph draws).
    pub(crate) fn note(&mut self, sequence: usize, record: &TraceRecord) {
        match record.kind {
            TraceKind::SpanEnter => {
                let Some(id) = record.id else { return };
                if record.name == "frame" && record.parent.is_none() {
                    if self.open.len() >= OPEN_FRAME_LIMIT {
                        let dropped = self.open.remove(0);
                        self.owner.retain(|_, (frame, _)| *frame != dropped.id);
                    }
                    self.owner.insert(id, (id, 0));
                    self.open.push(OpenFrame {
                        id,
                        origin: record.origin_window.raw(),
                        bars: vec![bar(record, id)],
                    });
                } else if let Some(frame) = record
                    .parent
                    .and_then(|p| self.owner.get(&p))
                    .map(|(f, _)| *f)
                {
                    if let Some(open) = self.open.iter_mut().find(|o| o.id == frame) {
                        self.owner.insert(id, (frame, open.bars.len()));
                        open.bars.push(bar(record, id));
                    }
                }
            }
            TraceKind::Event if record.name == "signal::set" => {
                let Some(frame) = record
                    .parent
                    .and_then(|p| self.owner.get(&p))
                    .map(|(f, _)| *f)
                else {
                    return;
                };
                if let Some(open) = self.open.iter_mut().find(|o| o.id == frame) {
                    let mut marker = bar(record, SpanId::synthetic(sequence as u64));
                    marker.parent = record.parent;
                    open.bars.push(marker);
                }
            }
            TraceKind::SpanExit => {
                let Some(id) = record.id else { return };
                let Some((frame, index)) = self.owner.remove(&id) else {
                    return;
                };
                let Some(at) = self.open.iter().position(|o| o.id == frame) else {
                    return;
                };
                if let Some(bar) = self.open[at].bars.get_mut(index) {
                    bar.duration_ns = record.duration_ns;
                }
                if id == frame {
                    let done = self.open.remove(at);
                    self.owner.retain(|_, (f, _)| *f != frame);
                    if self.kept.len() >= FRAME_HISTORY {
                        self.kept.pop_front();
                    }
                    self.kept.push_back(Arc::new(KeptFrame {
                        id: done.id,
                        origin: done.origin,
                        bars: done.bars,
                    }));
                }
            }
            TraceKind::Event => {}
        }
    }

    /// Forget everything (the ring was cleared).
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The kept frames, oldest first — what a reader needs (the frames still
    /// being assembled are left out).
    pub(crate) fn for_reading(&self) -> Self {
        Self {
            kept: self.kept.clone(),
            open: Vec::new(),
            owner: HashMap::new(),
        }
    }

    /// The completed frames, oldest first.
    pub(crate) fn kept(&self) -> impl DoubleEndedIterator<Item = &KeptFrame> {
        self.kept.iter().map(|frame| frame.as_ref())
    }
}

fn bar(record: &TraceRecord, id: SpanId) -> FlameBar {
    FlameBar {
        name: record.name.clone(),
        id,
        parent: record.parent,
        duration_ns: None,
        start_wall_time_ns: record.wall_time_ns,
    }
}
