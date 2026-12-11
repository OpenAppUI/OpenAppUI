//! One ordered recording across windows. Global updates appear once; window
//! input and frame boundaries retain their original window identity.
use crate::{
    input_trace::{parse_event, valid_geometry, write_event, TraceEvent},
    UiEvent, WindowId,
};
use openapp_geo::Size;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::input_trace::Recorder;

/// An operation in a multi-window recording.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    /// A native window was created with its initial logical geometry.
    Open {
        /// Window identity, never reused in a session.
        id: WindowId,
        /// Logical client size.
        size: Size,
        /// Device scale.
        scale: f32,
    },
    /// Native geometry changed without necessarily dispatching a Resize event.
    Geometry {
        /// Existing window identity.
        id: WindowId,
        /// Current logical client size.
        size: Size,
        /// Current device scale.
        scale: f32,
    },
    /// One global App::about_to_wait callback.
    Update,
    /// One App::on_window_close callback, which may refuse closure.
    CloseRequested(WindowId),
    /// The platform actually removed this window.
    Closed(WindowId),
    /// Input or a rendering boundary for a particular window.
    Window {
        /// Destination window.
        id: WindowId,
        /// Translated input or per-window rendering/lifecycle operation.
        event: TraceEvent,
    },
}
/// A timestamped operation. The first delta is zero.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionStep {
    /// Nanoseconds since the previous operation across all windows.
    pub delta: Duration,
    /// Operation to perform.
    pub event: SessionEvent,
}
/// A single ordered session; only `input-session 1` is supported.
#[derive(Clone, Debug, PartialEq)]
pub struct InputSession {
    /// Ordered operations, including window creation and teardown.
    pub steps: Vec<SessionStep>,
}
fn id(token: &str) -> Result<WindowId, String> {
    let raw = token
        .parse::<u64>()
        .ok()
        .and_then(std::num::NonZeroU64::new)
        .ok_or("invalid window id")?;
    Ok(WindowId::from_raw(raw))
}
fn write_operation(event: &SessionEvent, out: &mut impl std::fmt::Write) -> std::fmt::Result {
    match event {
        SessionEvent::Open { id, size, scale } | SessionEvent::Geometry { id, size, scale } => {
            write!(
                out,
                "{} {} {} {} scale {}",
                if matches!(event, SessionEvent::Open { .. }) {
                    "open"
                } else {
                    "geometry"
                },
                id.raw(),
                size.width,
                size.height,
                scale
            )
        }
        SessionEvent::Update => write!(out, "update"),
        SessionEvent::CloseRequested(id) => write!(out, "close-request {}", id.raw()),
        SessionEvent::Closed(id) => write!(out, "closed {}", id.raw()),
        SessionEvent::Window { id, event } => {
            write!(out, "window {} ", id.raw())?;
            write_event(event, out)
        }
    }
}
impl std::fmt::Display for InputSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "input-session 1")?;
        for step in &self.steps {
            write!(f, "+{} ", step.delta.as_nanos())?;
            write_operation(&step.event, f)?;
            writeln!(f)?;
        }
        Ok(())
    }
}
impl InputSession {
    /// Parse and validate the entire session before any application callbacks.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text
            .lines()
            .enumerate()
            .filter(|(_, s)| !s.trim().is_empty() && !s.trim().starts_with('#'));
        if lines.next().map(|(_, s)| s.trim()) != Some("input-session 1") {
            return Err("expected input-session 1".into());
        }
        let mut steps = Vec::new();
        for (line, text) in lines {
            let parse = || -> Result<SessionStep, String> {
                let (ns, body) = text
                    .trim()
                    .strip_prefix('+')
                    .ok_or("missing delta")?
                    .split_once(' ')
                    .ok_or("missing operation")?;
                let delta = Duration::from_nanos(ns.parse().map_err(|_| "invalid delta")?);
                let mut it = body.split_whitespace();
                let kind = it.next().ok_or("missing operation")?;
                let event = match kind {
                    "update" if it.next().is_none() => SessionEvent::Update,
                    "open" | "geometry" => {
                        let id = id(it.next().ok_or("missing window")?)?;
                        let width = it
                            .next()
                            .ok_or("missing width")?
                            .parse()
                            .map_err(|_| "invalid width")?;
                        let height = it
                            .next()
                            .ok_or("missing height")?
                            .parse()
                            .map_err(|_| "invalid height")?;
                        if it.next() != Some("scale") {
                            return Err("missing scale".into());
                        }
                        let scale = it
                            .next()
                            .ok_or("missing scale")?
                            .parse()
                            .map_err(|_| "invalid scale")?;
                        if it.next().is_some() {
                            return Err("trailing window metadata".into());
                        }
                        if kind == "open" {
                            SessionEvent::Open {
                                id,
                                size: Size { width, height },
                                scale,
                            }
                        } else {
                            SessionEvent::Geometry {
                                id,
                                size: Size { width, height },
                                scale,
                            }
                        }
                    }
                    "closed" | "close-request" => {
                        let id = id(it.next().ok_or("missing window")?)?;
                        if it.next().is_some() {
                            return Err("trailing close fields".into());
                        }
                        if kind == "closed" {
                            SessionEvent::Closed(id)
                        } else {
                            SessionEvent::CloseRequested(id)
                        }
                    }
                    "window" => {
                        let rest = body
                            .strip_prefix("window ")
                            .ok_or("missing window separator")?;
                        let (window, event) = rest.split_once(' ').ok_or("missing event")?;
                        SessionEvent::Window {
                            id: id(window)?,
                            event: parse_event(event)?,
                        }
                    }
                    _ => return Err("unknown session operation".into()),
                };
                Ok(SessionStep { delta, event })
            };
            steps.push(parse().map_err(|e| format!("line {}: {e}", line + 1))?);
        }
        let session = Self { steps };
        session.validate()?;
        Ok(session)
    }
    /// Reject missing/reused windows, invalid geometry and unprepared frames.
    pub fn validate(&self) -> Result<(), String> {
        let mut active = HashMap::new();
        let mut used = HashSet::new();
        for step in &self.steps {
            match &step.event {
                SessionEvent::Open { id, size, scale } => {
                    if !valid_geometry(*size, *scale) || !used.insert(*id) {
                        return Err("invalid or reused window metadata".into());
                    }
                    active.insert(*id, false);
                }
                SessionEvent::Geometry { id, size, scale } => {
                    if !active.contains_key(id) || !valid_geometry(*size, *scale) {
                        return Err("invalid window geometry".into());
                    }
                }
                SessionEvent::Update => {}
                SessionEvent::Closed(id) => {
                    if active.remove(id).is_none() {
                        return Err("closing unknown window".into());
                    }
                }
                SessionEvent::CloseRequested(id) => {
                    if !active.contains_key(id) {
                        return Err("close request for unknown window".into());
                    }
                }
                SessionEvent::Window { id, event } => {
                    let prepared = active
                        .get_mut(id)
                        .ok_or("operation targets unopened/closed window")?;
                    match event {
                        TraceEvent::Update => return Err("updates must be global".into()),
                        TraceEvent::PrepareFrame => *prepared = true,
                        TraceEvent::Frame => {
                            if !*prepared {
                                return Err("frame requires prepare-frame".into());
                            }
                            *prepared = false;
                        }
                        TraceEvent::Resize { size } if !valid_geometry(*size, 1.0) => {
                            return Err("invalid resize".into())
                        }
                        TraceEvent::Scale(scale) if !valid_geometry(Size::default(), *scale) => {
                            return Err("invalid scale".into())
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }
}
/// Production session writer. Uses the same event encoding and clock writer as
/// the single-window Recorder. A file or `Vec<u8>` can be supplied as the sink.
#[cfg(not(target_arch = "wasm32"))]
pub struct SessionRecorder<W: std::io::Write> {
    writer: Recorder<W>,
    windows: HashMap<WindowId, (Size, f32)>,
    used: HashSet<WindowId>,
}
#[cfg(not(target_arch = "wasm32"))]
impl<W: std::io::Write> SessionRecorder<W> {
    /// Start an empty recording; window metadata precedes its first event.
    pub fn new(sink: W) -> std::io::Result<Self> {
        Ok(Self {
            writer: Recorder::with_header(sink, "input-session 1")?,
            windows: HashMap::new(),
            used: HashSet::new(),
        })
    }
    fn operation(&mut self, event: SessionEvent) -> std::io::Result<()> {
        let mut body = String::new();
        write_operation(&event, &mut body).map_err(std::io::Error::other)?;
        self.writer.write_body(&body)
    }
    /// Register initial window geometry, or capture changed native size/device scale.
    pub fn window(&mut self, id: WindowId, size: Size, scale: f32) -> std::io::Result<()> {
        if !valid_geometry(size, scale) {
            return Err(std::io::Error::other("invalid geometry"));
        }
        if let Some(old) = self.windows.get(&id).copied() {
            if old != (size, scale) {
                self.operation(SessionEvent::Geometry { id, size, scale })?;
                self.windows.insert(id, (size, scale));
            }
        } else {
            if !self.used.insert(id) {
                return Err(std::io::Error::other("window id reused"));
            }
            self.operation(SessionEvent::Open { id, size, scale })?;
            self.windows.insert(id, (size, scale));
        }
        Ok(())
    }
    pub(crate) fn event(&mut self, id: WindowId, event: TraceEvent) -> std::io::Result<()> {
        if !self.windows.contains_key(&id) {
            return Err(std::io::Error::other("event before window metadata"));
        }
        self.operation(SessionEvent::Window { id, event })
    }
    /// Record translated input before delivery to the specified window.
    pub fn record(&mut self, id: WindowId, event: &UiEvent) -> std::io::Result<()> {
        if let Some(event) = TraceEvent::from_ui_event(event) {
            self.event(id, event)
        } else {
            self.writer.write_body("unsupported input")?;
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "unsupported session input",
            ))
        }
    }
    /// Record one global application update.
    pub fn update(&mut self) -> std::io::Result<()> {
        self.operation(SessionEvent::Update)
    }
    /// Record App::clear_color for a window.
    pub fn prepare_frame(&mut self, id: WindowId) -> std::io::Result<()> {
        self.event(id, TraceEvent::PrepareFrame)
    }
    /// Record an actual App::draw for a window.
    pub fn frame(&mut self, id: WindowId) -> std::io::Result<()> {
        self.event(id, TraceEvent::Frame)
    }
    /// Record App::on_window_close before calling it, including refused closes.
    pub fn close_requested(&mut self, id: WindowId) -> std::io::Result<()> {
        self.operation(SessionEvent::CloseRequested(id))
    }
    /// Record actual platform teardown. Future events for this id are rejected.
    pub fn closed(&mut self, id: WindowId) -> std::io::Result<()> {
        self.operation(SessionEvent::Closed(id))?;
        self.windows.remove(&id);
        Ok(())
    }
}
