//! Integer-time editor composed from SceneView and existing property sessions.
mod model;
use crate::bundled_i18n::live_message;
use crate::canvas_editor::{DocumentSession, EdgePan, EditorCanvas};
use crate::{
    Column, Property, PropertyError, PropertyErrorKind, PropertyInspector, PropertyValueState,
};
pub use model::*;
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_paint::{Paint, PathBuilder, Stroke};
use openapp_platform::{Key, MouseButton, UiEvent};
use openapp_scene::{
    SceneNode, SceneNodeId, SceneNodeSemantics, SceneView, ScrollAction, ViewportGestures,
    ZoomBounds,
};
use openapp_signals::{EffectHandle, MaybeSignal, ReadSignal, Signal};
use openapp_widget::{EventCtx, EventResult, Renderable, Sizable, Styled, Widget};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
fn header() -> f32 {
    120. * crate::typography::content_scale().max(1.)
}
fn row_height() -> f32 {
    52. * crate::typography::content_scale().max(1.)
}
fn ruler() -> f32 {
    28. * crate::typography::content_scale().max(1.)
}
const SECOND: f64 = 80.;
struct Drag {
    base: TimelineDocument,
    id: u64,
    anchor: i64,
    mode: Option<TimelineDragMode>,
}
/// Which part of a clip a pointer gesture changes.
///
/// `Move` shifts the whole clip, `TrimStart` and `TrimEnd` move one edge; passed to [`TimelineViewHandle::begin_clip_edit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineDragMode {
    /// Move, preserving duration.
    Move,
    /// Trim the inclusive start.
    TrimStart,
    /// Trim the exclusive end.
    TrimEnd,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Object {
    Track(usize),
    Clip(usize),
    Marker(usize),
}
struct State {
    edit: DocumentSession<TimelineDocument>,
    view: Rc<SceneView<Node>>,
    bounds: Rc<openapp_widget::GeometryBounds>,
    selection: Signal<Option<u64>>,
    /// `selection` as a typed object, minted once for every handle.
    selected_object: Signal<Option<TimelineObject>>,
    playhead: Signal<i64>,
    origin: Signal<i64>,
    snap: Signal<Option<i64>>,
    drag: RefCell<Option<Drag>>,
    scrubbing: Cell<bool>,
    index: ReadSignal<std::sync::Arc<std::collections::HashMap<u64, Object>>>,
}
impl State {
    /// Select the raw document-wide `id` and publish it as a typed object.
    fn set_selection(&self, id: Option<u64>) {
        self.selection.set_if_changed(id);
        let d = self.edit.document();
        let object = id.and_then(|id| {
            None.or_else(|| {
                d.clips
                    .iter()
                    .any(|o| o.id.get() == id)
                    .then(|| TimelineObject::Clip(TimelineClipId::new(id)))
            })
            .or_else(|| {
                d.tracks
                    .iter()
                    .any(|o| o.id.get() == id)
                    .then(|| TimelineObject::Track(TimelineTrackId::new(id)))
            })
            .or_else(|| {
                d.markers
                    .iter()
                    .any(|o| o.id.get() == id)
                    .then(|| TimelineObject::Marker(TimelineMarkerId::new(id)))
            })
        });
        self.selected_object.set_if_changed(object);
    }
    /// Zoom time about `focal`, clamped into the scene view's configured
    /// [`ViewportGestures::zoom_bounds`]; the vertical (track) scale stays.
    fn zoom_time_at(&self, focal: Point<Local>, factor: f32) {
        let bounds = self.view.view_handle().zoom_bounds();
        let next = self
            .view
            .viewport_peek()
            .zoomed_axes_at(focal, factor, 1., bounds);
        self.view.set_viewport(next);
    }
    fn clips<'a>(&self, d: &'a TimelineDocument, id: u64) -> Option<&'a TimelineClip> {
        let index = self.index.get();
        if let Some(Object::Clip(i)) = index.get(&id) {
            d.clips.get(*i)
        } else {
            None
        }
    }

    fn tracks<'a>(&self, d: &'a TimelineDocument, id: u64) -> Option<&'a TimelineTrack> {
        let index = self.index.get();
        if let Some(Object::Track(i)) = index.get(&id) {
            d.tracks.get(*i)
        } else {
            None
        }
    }

    fn markers<'a>(&self, d: &'a TimelineDocument, id: u64) -> Option<&'a TimelineMarker> {
        let index = self.index.get();
        if let Some(Object::Marker(i)) = index.get(&id) {
            d.markers.get(*i)
        } else {
            None
        }
    }

    fn x(&self, tick: i64, doc: &TimelineDocument) -> f32 {
        header()
            + ((i128::from(tick) - i128::from(self.origin.get())) as f64 * SECOND
                / f64::from(doc.timebase.ticks_per_second)) as f32
    }
    fn tick(&self, x: f32, doc: &TimelineDocument) -> Result<i64, PropertyError> {
        let relative =
            (f64::from(x - header()) * f64::from(doc.timebase.ticks_per_second) / SECOND).round();
        if !relative.is_finite() {
            return Err(model::error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("timeline-error-coordinate-not-finite"),
            ));
        }
        i64::try_from(
            i128::from(self.origin.peek())
                .checked_add(relative as i128)
                .ok_or_else(|| {
                    model::error(
                        PropertyErrorKind::Limit,
                        crate::bundled_i18n::tr!("timeline-error-coordinate-overflow"),
                    )
                })?,
        )
        .map_err(|_| {
            model::error(
                PropertyErrorKind::Limit,
                crate::bundled_i18n::tr!("timeline-error-coordinate-overflow"),
            )
        })
    }
    fn clip_rect(&self, c: &TimelineClip, doc: &TimelineDocument) -> Rect<Local> {
        let row = match self.index.get().get(&c.track.get()) {
            Some(Object::Track(i)) => *i,
            _ => 0,
        };
        let x = self.x(c.start, doc);
        Rect::new(
            x,
            ruler() + row as f32 * row_height() + 8.,
            (self.x(c.end, doc) - x).max(1.),
            row_height() - 16.,
        )
    }
    fn visible_scene(&self) -> Rect<Local> {
        let size = self
            .bounds
            .peek()
            .map(|r| r.size)
            .unwrap_or(openapp_geo::Size {
                width: 800.,
                height: 400.,
            });
        let v = self.view.viewport_peek();
        let a = v.screen_to_scene(Point::new(0., 0.));
        let b = v.screen_to_scene(Point::new(size.width, size.height));
        Rect::new(a.x, a.y, (b.x - a.x).max(1.), (b.y - a.y).max(1.))
    }
    fn snap_tick(&self, tick: i64, doc: &TimelineDocument, except: u64) -> i64 {
        let Some(step) = self.snap.peek() else {
            return tick;
        };
        let mut candidates = vec![];
        let q = i128::from(tick).div_euclid(i128::from(step));
        for n in [q, q + 1] {
            if let Ok(v) = i64::try_from(n * i128::from(step)) {
                candidates.push(v)
            }
        }
        candidates.push(self.playhead.peek());
        for c in &doc.clips {
            if c.id.get() != except {
                candidates.extend([c.start, c.end]);
            }
        }
        candidates.extend(
            doc.markers
                .iter()
                .filter(|m| m.id.get() != except)
                .map(|m| m.tick),
        );
        candidates
            .into_iter()
            .filter(|v| {
                ((i128::from(*v) - i128::from(tick)).abs() as f64 * SECOND
                    / f64::from(doc.timebase.ticks_per_second)
                    * f64::from(self.view.viewport_peek().zoom().get()))
                    <= 8.
            })
            .min_by_key(|v| ((i128::from(*v) - i128::from(tick)).abs(), *v))
            .unwrap_or(tick)
    }
    fn command(&self, command: TimelineEdit) -> Result<bool, PropertyError> {
        if self.drag.borrow().is_some() {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("timeline-error-finish-pointer-edit"),
            ));
        }
        self.edit.edit(|doc| command.apply(doc))
    }
    fn cancel(&self) {
        self.scrubbing.set(false);
        self.drag.borrow_mut().take();
        self.edit.cancel();
    }
    fn begin(&self, id: u64, mode: TimelineDragMode, anchor: i64) -> Result<(), PropertyError> {
        if self.drag.borrow().is_some() {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("timeline-error-clip-edit-active"),
            ));
        }
        let base = self.edit.begin()?;
        let c = base
            .clips
            .iter()
            .find(|c| c.id.get() == id)
            .ok_or_else(|| {
                model::error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("timeline-error-clip-removed"),
                )
            })?;
        if c.locked
            || base
                .tracks
                .iter()
                .any(|t| t.id.get() == c.track.get() && t.locked)
        {
            return Err(model::error(
                PropertyErrorKind::Locked,
                crate::bundled_i18n::tr!("timeline-error-clip-locked"),
            ));
        }
        *self.drag.borrow_mut() = Some(Drag {
            base,
            id,
            anchor,
            mode: Some(mode),
        });
        Ok(())
    }
    fn finish(&self) -> Result<bool, PropertyError> {
        if self.drag.borrow_mut().take().is_none() {
            return Ok(false);
        }
        if self.edit.property.error_signal().peek().is_some() {
            self.edit.property.rollback_after_failure();
            return Err(model::error(
                PropertyErrorKind::Rejected,
                crate::bundled_i18n::tr!("editor-error-gesture-rejected"),
            ));
        }
        self.edit.commit()
    }
    fn pointer_move(&self, pos: Point<Local>) -> Result<(), PropertyError> {
        let drag = self.drag.borrow();
        let Some(d) = drag.as_ref() else {
            return Ok(());
        };
        let tick = self.tick(pos.x, &d.base)?;
        let delta = i128::from(tick) - i128::from(d.anchor);
        // Only a moved pointer snaps: a click leaves the object where it is.
        let snap = |v: i64, except: u64| {
            if delta == 0 {
                v
            } else {
                self.snap_tick(v, &d.base, except)
            }
        };
        let add = |v: i64| {
            i64::try_from(i128::from(v) + delta).map_err(|_| {
                model::error(
                    PropertyErrorKind::Limit,
                    crate::bundled_i18n::tr!("timeline-error-time-overflow"),
                )
            })
        };
        if d.mode.is_none() {
            let m = d
                .base
                .markers
                .iter()
                .find(|m| m.id.get() == d.id)
                .ok_or_else(|| {
                    model::error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("timeline-error-marker-removed"),
                    )
                })?;
            return self.edit.preview(&d.base, |doc| {
                TimelineEdit::MoveMarker {
                    id: TimelineMarkerId::new(d.id),
                    tick: snap(add(m.tick)?, d.id),
                }
                .apply(doc)
            });
        }
        let c = d
            .base
            .clips
            .iter()
            .find(|c| c.id.get() == d.id)
            .ok_or_else(|| {
                model::error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("timeline-error-clip-removed"),
                )
            })?;
        let edit = match d.mode.unwrap() {
            TimelineDragMode::Move => {
                let index = (((pos.y - ruler()) / row_height()).floor().max(0.) as usize)
                    .min(d.base.tracks.len().saturating_sub(1));
                let track = d
                    .base
                    .tracks
                    .get(index)
                    .ok_or_else(|| {
                        model::error(
                            PropertyErrorKind::Missing,
                            crate::bundled_i18n::tr!("timeline-error-no-target-track"),
                        )
                    })?
                    .id;
                TimelineEdit::MoveClip {
                    id: c.id,
                    track,
                    start: snap(add(c.start)?, c.id.get()),
                }
            }
            TimelineDragMode::TrimStart => TimelineEdit::TrimClip {
                id: c.id,
                start: snap(add(c.start)?, c.id.get()).min(c.end.saturating_sub(1)),
                end: c.end,
            },
            TimelineDragMode::TrimEnd => TimelineEdit::TrimClip {
                id: c.id,
                start: c.start,
                end: snap(add(c.end)?, c.id.get()).max(c.start.saturating_add(1)),
            },
        };
        self.edit.preview(&d.base, |doc| edit.apply(doc))
    }
    fn begin_marker(&self, id: u64, anchor: i64) -> Result<(), PropertyError> {
        if self.drag.borrow().is_some() {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("timeline-error-edit-active"),
            ));
        }
        let base = self.edit.begin()?;
        if !base.markers.iter().any(|m| m.id.get() == id) {
            return Err(model::error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("timeline-error-marker-removed"),
            ));
        }
        *self.drag.borrow_mut() = Some(Drag {
            base,
            id,
            anchor,
            mode: None,
        });
        Ok(())
    }
    fn pointer_update(&self, pos: Point<Local>) {
        if self.scrubbing.get() {
            if let Ok(t) = self.tick(pos.x, &self.edit.document()) {
                self.playhead.set_if_changed(t);
            }
        } else if let Err(e) = self.pointer_move(pos) {
            self.edit.property.report_error(e);
        }
    }
    fn remove_selected(&self) -> Result<bool, PropertyError> {
        let id = self.selection.peek().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("editor-error-select-object"),
            )
        })?;
        let d = self.edit.document();
        self.command(if d.clips.iter().any(|c| c.id.get() == id) {
            TimelineEdit::RemoveClip(TimelineClipId::new(id))
        } else if d.markers.iter().any(|m| m.id.get() == id) {
            TimelineEdit::RemoveMarker(TimelineMarkerId::new(id))
        } else {
            TimelineEdit::RemoveTrack(TimelineTrackId::new(id))
        })
    }
    fn nudge(&self, delta: i64) -> Result<bool, PropertyError> {
        let id = self.selection.peek().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("timeline-error-select-clip"),
            )
        })?;
        let doc = self.edit.source()?;
        let result = if let Some(c) = doc.clips.iter().find(|c| c.id.get() == id) {
            self.command(TimelineEdit::MoveClip {
                id: c.id,
                track: c.track,
                start: c.start.checked_add(delta).ok_or_else(|| {
                    model::error(
                        PropertyErrorKind::Limit,
                        crate::bundled_i18n::tr!("timeline-error-time-overflow"),
                    )
                })?,
            })
        } else if let Some(m) = doc.markers.iter().find(|m| m.id.get() == id) {
            self.command(TimelineEdit::MoveMarker {
                id: m.id,
                tick: m.tick.checked_add(delta).ok_or_else(|| {
                    model::error(
                        PropertyErrorKind::Limit,
                        crate::bundled_i18n::tr!("timeline-error-time-overflow"),
                    )
                })?,
            })
        } else {
            Err(model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("timeline-error-select-clip-or-marker"),
            ))
        };
        if let Err(e) = &result {
            self.edit.property.report_error(e.clone());
        }
        result
    }
}
struct Node {
    state: Weak<State>,
    id: u64,
    sizing: openapp_widget::LayoutStyle,
}
impl openapp_widget::Sizable for Node {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Renderable for Node {
    fn paint(&self, _: &mut openapp_widget::PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn cancel_pointer_gesture(&self) {
        if let Some(s) = self.state.upgrade() {
            s.cancel();
        }
    }
}
impl SceneNode for Node {
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        let s = self.state.upgrade()?;
        let doc = s.edit.document();
        let name = if self.id == 0 {
            crate::bundled_i18n::tr!("timeline-ruler").into_owned()
        } else if let Some(c) = s.clips(&doc, self.id) {
            let track = doc
                .tracks
                .iter()
                .find(|t| t.id.get() == c.track.get())
                .map(|t| t.label.as_str())
                .unwrap_or("");
            format!("{}; {}; {}..{}", c.label, track, c.start, c.end)
        } else if let Some(t) = s.tracks(&doc, self.id) {
            format!("{} [{}]", t.label, t.id.get())
        } else {
            let m = s.markers(&doc, self.id)?;
            format!("{}; {}", m.label, m.tick)
        };
        Some(
            SceneNodeSemantics::new(SceneNodeId(self.id), name)
                .selected(s.selection.get() == Some(self.id)),
        )
    }
    fn activate_scene(&self, _: &mut EventCtx<'_>) {
        if let Some(s) = self.state.upgrade() {
            if self.id != 0 {
                s.set_selection(Some(self.id));
            }
        }
    }
    /// The clips. The ruler, the track headers and the markers follow the view.
    fn scene_fit_bounds(&self) -> Option<Rect<Local>> {
        let s = self.state.upgrade()?;
        let d = s.edit.document();
        Some(s.clip_rect(s.clips(&d, self.id)?, &d))
    }
    fn scene_bounds(&self) -> Rect<Local> {
        let Some(s) = self.state.upgrade() else {
            return Rect::new(0., 0., 0., 0.);
        };
        let d = s.edit.document();
        let v = s.visible_scene();
        if self.id == 0 {
            return Rect::new(v.origin.x, v.origin.y, v.size.width, ruler());
        }
        if let Some(c) = s.clips(&d, self.id) {
            return s.clip_rect(c, &d);
        }
        if let Some(i) = s.index.get().get(&self.id).and_then(|o| {
            if let Object::Track(i) = o {
                Some(*i)
            } else {
                None
            }
        }) {
            return Rect::new(
                v.origin.x,
                ruler() + i as f32 * row_height(),
                header() / s.view.viewport_peek().zoom().get(),
                row_height(),
            );
        }
        if let Some(m) = s.markers(&d, self.id) {
            return Rect::new(
                s.x(m.tick, &d) - 3. / s.view.viewport_peek().zoom().get(),
                v.origin.y + ruler(),
                6. / s.view.viewport_peek().zoom().get(),
                (v.size.height - ruler()).max(1.),
            );
        }
        Rect::new(0., 0., 0., 0.)
    }
    fn z_index(&self) -> i32 {
        if self.id == 0 {
            100
        } else if self
            .state
            .upgrade()
            .is_some_and(|s| matches!(s.index.get().get(&self.id), Some(Object::Track(_))))
        {
            90
        } else {
            0
        }
    }
    fn paint_scene(&self, ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, b: Rect<Local>) {
        let Some(s) = self.state.upgrade() else {
            return;
        };
        let d = s.edit.document();
        let zoom = (
            s.view.viewport_peek().zoom().get(),
            s.view.viewport_peek().vertical_zoom().get(),
        );
        let theme = ctx.app_theme();
        let ink = if s.selection.get() == Some(self.id) {
            theme.on_selection
        } else {
            theme.on_background
        };
        let accent = theme.primary;
        let bg = if self.id == 0 || s.tracks(&d, self.id).is_some() {
            theme.surface
        } else if s.markers(&d, self.id).is_some() {
            theme.primary
        } else if s.selection.get() == Some(self.id) {
            theme.selection
        } else {
            theme.surface
        };
        ctx.painter.fill_rect(b, &Paint::Solid(bg));
        ctx.painter.stroke_path(
            &PathBuilder::new()
                .move_to(b.origin)
                .line_to(Point::new(b.origin.x + b.size.width, b.origin.y))
                .line_to(Point::new(
                    b.origin.x + b.size.width,
                    b.origin.y + b.size.height,
                ))
                .line_to(Point::new(b.origin.x, b.origin.y + b.size.height))
                .close()
                .build(),
            &Paint::Solid(accent),
            &Stroke::default().with_width(1. / zoom.0),
        );
        if self.id == 0 {
            let first = s.tick(b.origin.x, &d).unwrap_or(i64::MIN);
            let last = s.tick(b.origin.x + b.size.width, &d).unwrap_or(i64::MAX);
            let raw = 70. * f64::from(d.timebase.ticks_per_second) / (SECOND * f64::from(zoom.0));
            let step = crate::chart::nice_step(raw)
                .ceil()
                .clamp(1., i64::MAX as f64) as i64;
            let mut tick = i128::from(first).div_euclid(i128::from(step)) * i128::from(step);
            for _ in 0..256 {
                if tick > i128::from(last) {
                    break;
                }
                if let Ok(t) = i64::try_from(tick) {
                    let x = s.x(t, &d);
                    if x >= s.visible_scene().origin.x + header() / zoom.0 {
                        crate::canvas_editor::label(
                            ctx,
                            &t.to_string(),
                            x,
                            b.origin.y + 5.,
                            ink,
                            zoom,
                            Some(b),
                        );
                    }
                }
                tick += i128::from(step);
            }
            let x = s.x(s.playhead.get(), &d);
            ctx.painter.stroke_path(
                &PathBuilder::new()
                    .move_to(Point::new(x, b.origin.y))
                    .line_to(Point::new(x, b.origin.y + s.visible_scene().size.height))
                    .build(),
                &Paint::Solid(accent),
                &Stroke::default().with_width(2. / zoom.0),
            );
        } else if let Some(c) = s.clips(&d, self.id) {
            crate::canvas_editor::label(
                ctx,
                &c.label,
                b.origin.x + 4. / zoom.0,
                b.origin.y + 8.,
                ink,
                zoom,
                Some(b),
            );
        } else if let Some(t) = s.tracks(&d, self.id) {
            crate::canvas_editor::label(
                ctx,
                &format!("{} [{}]", t.label, t.id.get()),
                b.origin.x + 6. / zoom.0,
                b.origin.y + 16.,
                ink,
                zoom,
                Some(b),
            );
        }
    }
    fn handle_scene(&self, _: &mut EventCtx<'_>, event: &UiEvent<Local>) -> EventResult {
        let Some(s) = self.state.upgrade() else {
            return EventResult::Ignored;
        };
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.id == 0 {
                    s.scrubbing.set(true);
                    if let Ok(t) = s.tick(pos.x, &s.edit.document()) {
                        s.playhead.set_if_changed(t);
                    }
                    return EventResult::Handled;
                }
                s.set_selection(Some(self.id));
                let d = s.edit.document();
                if let Some(c) = s.clips(&d, self.id) {
                    let b = s.clip_rect(c, &d);
                    let edge = 6. / s.view.viewport_peek().zoom().get();
                    let mode = if pos.x - b.origin.x < edge {
                        TimelineDragMode::TrimStart
                    } else if b.origin.x + b.size.width - pos.x < edge {
                        TimelineDragMode::TrimEnd
                    } else {
                        TimelineDragMode::Move
                    };
                    let result = s.tick(pos.x, &d).and_then(|t| s.begin(c.id.get(), mode, t));
                    if let Err(e) = result {
                        s.edit.property.report_error(e);
                        return EventResult::Ignored;
                    }
                    return EventResult::Handled;
                }
                if s.markers(&d, self.id).is_some() {
                    let result = s.tick(pos.x, &d).and_then(|t| s.begin_marker(self.id, t));
                    if let Err(e) = result {
                        s.edit.property.report_error(e);
                    } else {
                        return EventResult::Handled;
                    }
                }
                EventResult::Ignored
            }
            UiEvent::MouseMove { pos, .. } if s.drag.borrow().is_some() || s.scrubbing.get() => {
                s.pointer_update(*pos);
                EventResult::Handled
            }
            UiEvent::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                s.pointer_update(*pos);
                s.scrubbing.set(false);
                let _ = s.finish();
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
}
/// Observation and semantic commands; the application's property callback owns history.
///
/// Create one up front with [`TimelineViewHandle::new`] and give it to a
/// timeline with [`TimelineView::with_handle`],
/// or take one from a built timeline with [`TimelineView::handle`].
///
/// - **Before** a timeline given this handle mounts, it is inert: fallible
///   commands refuse with [`PropertyErrorKind::Unavailable`],
///   the others do nothing, [`Self::view_handle`] is inert (its own before-mount contract), and the signals
///   read no selection, playhead 0 and no error.
/// - **On a rebuild**, the new timeline given the same handle attaches when it
///   mounts; signals and events taken before the first attach follow it.
/// - **After unmount**, the handle keeps the last timeline; nothing it does
///   reaches the live tree.
///
/// The `*_signal()` accessors mint nothing per call: attached, they return the
/// timeline's own signals; before the first attach, one cached signal per
/// accessor that follows the attach. A signal taken while attached belongs to
/// that timeline: after a rebuild, take it again.
#[derive(Clone)]
pub struct TimelineViewHandle {
    slot: openapp_widget::__private::HandleSlot<State>,
    applied: Rc<crate::property_inspector::HandleEvent<TimelineDocument>>,
    /// The canvas's view commands, attached to its SceneView with the widget.
    view: openapp_scene::SceneViewHandle,
}
impl Default for TimelineViewHandle {
    fn default() -> Self {
        Self::new()
    }
}
impl TimelineViewHandle {
    /// A handle with no timeline yet: inert until a timeline given it with
    /// [`TimelineView::with_handle`] mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            applied: crate::property_inspector::HandleEvent::new(),
            view: openapp_scene::SceneViewHandle::new(),
        }
    }
    fn attach(&self, state: &Rc<State>) {
        self.slot.attach(state.clone());
        openapp_scene::__private::attach_view_handle(&self.view, &state.view.view_handle());
        let source = state.clone();
        self.applied.follow(Rc::as_ptr(state) as usize, move || {
            source.edit.property.applied()
        });
    }
    fn state(&self) -> Result<Rc<State>, PropertyError> {
        self.slot
            .current()
            .ok_or_else(crate::property_inspector::unattached_handle_error)
    }
    /// Current source snapshot, excluding drag previews.
    pub fn document(&self) -> Result<TimelineDocument, PropertyError> {
        self.state()?.edit.source()
    }
    /// The selected track, clip or marker.
    pub fn selection_signal(&self) -> ReadSignal<Option<TimelineObject>> {
        self.slot
            .signal("selection", |s| s.selected_object.read_only(), || None)
    }
    /// Select an existing clip, track or marker. `true` means it is now the
    /// selection; `false` means the document has no such object, or no
    /// timeline is attached. The canvas's keyboard position moves to it and,
    /// once the timeline is laid out, it is scrolled into view. Keyboard focus
    /// stays where it is (an inspector field keeps it).
    pub fn select(&self, object: TimelineObject) -> bool {
        let Ok(state) = self.state() else {
            return false;
        };
        let id = object.raw();
        let d = state.edit.document();
        if !d.clips.iter().any(|c| c.id.get() == id)
            && !d.tracks.iter().any(|t| t.id.get() == id)
            && !d.markers.iter().any(|m| m.id.get() == id)
        {
            return false;
        }
        state.set_selection(Some(id));
        // Best effort: an object not laid out yet is revealed on focus entry.
        let _ = state.view.focus_node(SceneNodeId(id));
        true
    }
    /// Apply a single validated semantic command through Property's compare/apply.
    pub fn edit(&self, command: TimelineEdit) -> Result<bool, PropertyError> {
        self.state()?.command(command)
    }
    /// Begin a clip transaction at its current start tick.
    pub fn begin_clip_edit(
        &self,
        id: TimelineClipId,
        mode: TimelineDragMode,
    ) -> Result<(), PropertyError> {
        let state = self.state()?;
        let id = id.get();
        let d = state.edit.document();
        let anchor = d
            .clips
            .iter()
            .find(|c| c.id.get() == id)
            .ok_or_else(|| {
                model::error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("timeline-error-clip-removed"),
                )
            })?
            .start;
        state.begin(id, mode, anchor)
    }
    /// Preview a command against the transaction's original snapshot.
    pub fn preview(&self, command: TimelineEdit) -> Result<(), PropertyError> {
        let state = self.state()?;
        let drag = state.drag.borrow();
        let d = drag.as_ref().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("timeline-error-no-active-clip-edit"),
            )
        })?;
        if !matches!(&command,TimelineEdit::MoveClip{id,..}|TimelineEdit::TrimClip{id,..} if id.get()==d.id)
        {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("timeline-error-preview-active-clip"),
            ));
        }
        state.edit.preview(&d.base, |doc| command.apply(doc))
    }
    /// Commit once; failed host commits restore the authoritative source.
    pub fn commit(&self) -> Result<bool, PropertyError> {
        self.state()?.finish()
    }
    /// Cancel the active preview without publishing a source edit.
    pub fn cancel(&self) {
        if let Some(state) = self.slot.current() {
            state.view.cancel_pointer_gesture();
            state.cancel();
        }
    }
    /// Current playhead, in exact ticks.
    pub fn playhead_signal(&self) -> ReadSignal<i64> {
        self.slot
            .signal("playhead", |s| s.playhead.read_only(), || 0)
    }
    /// Move the view-owned playhead, independent of document history.
    ///
    /// The playhead is view state with no refusal to report, so this command
    /// returns nothing: before a timeline given this handle mounts it does
    /// nothing, and [`Self::playhead_signal`] keeps reading 0.
    pub fn set_playhead(&self, tick: i64) {
        if let Some(state) = self.slot.current() {
            state.playhead.set_if_changed(tick);
        }
    }
    /// Set the projection origin without changing source times.
    ///
    /// Like [`Self::set_playhead`], this does nothing before a timeline given
    /// this handle mounts.
    pub fn set_origin(&self, tick: i64) {
        if let Some(state) = self.slot.current() {
            state.origin.set_if_changed(tick);
        }
    }
    /// Set optional positive grid snapping; marker/clip-edge snapping uses the same threshold.
    ///
    /// # Errors
    ///
    /// [`PropertyErrorKind::Invalid`] for a
    /// step that is zero or negative, and
    /// [`PropertyErrorKind::Unavailable`]
    /// before a timeline given this handle mounts.
    pub fn set_snap_step(&self, step: Option<i64>) -> Result<(), PropertyError> {
        if step.is_some_and(|s| s <= 0) {
            return Err(model::error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("timeline-error-snap-positive"),
            ));
        }
        self.state()?.snap.set_if_changed(step);
        Ok(())
    }
    /// The timeline canvas's view commands: pan, fit and the viewport
    /// signal, shared with every other SceneView. Its `zoom_at` scales both
    /// axes; [`Self::zoom_time_at`] is the timeline's time-only zoom. The same
    /// handle before mount (inert), while mounted and across a rebuild: it
    /// follows the timeline.
    pub fn view_handle(&self) -> openapp_scene::SceneViewHandle {
        self.view.clone()
    }
    /// Zoom time horizontally around a local screen point, clamped into the
    /// view's configured zoom bounds. Track heights stay fixed.
    pub fn zoom_time_at(&self, focal: Point<Local>, factor: f32) {
        if let Some(state) = self.slot.current() {
            state.zoom_time_at(focal, factor);
        }
    }
    /// Existing property validation/conflict channel; `None` while there is nothing to report.
    pub fn error_signal(&self) -> ReadSignal<Option<PropertyError>> {
        self.slot
            .signal("error", |s| s.edit.property.error_signal(), || None)
    }
    /// One occurrence per effective document commit, suitable for application integration.
    pub fn applied(&self) -> openapp_signals::Event<TimelineDocument> {
        match self.slot.current() {
            Some(state) => state.edit.property.applied(),
            None => self.applied.event(),
        }
    }
}
/// A bounded integer-time editor built from a native SceneView and property controls.
///
/// Built by [`timeline_view`](fn@crate::timeline_view); [`TimelineView::handle`] gives programmatic commands and observation.
///
/// # Accessibility
///
/// The view is a group holding its toolbar, the timeline canvas and the
/// inspector. An accessibility name or description declared on the view names
/// that group. The canvas inside keeps its own name from the catalog
/// ("Timeline"), and its tracks, clips and markers are its items; the view has
/// no builder that renames the canvas.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct TimelineView {
    body: Column,
    state: Rc<State>,
    handle: Option<TimelineViewHandle>,
    _observe: EffectHandle,
}
impl TimelineView {
    /// Construct inside the usual widget build session from an application signal.
    pub fn new(
        source: impl Into<openapp_signals::SignalBinding<TimelineDocument>>,
    ) -> Result<Self, PropertyError> {
        let source = source.into();

        Self::from_property(Property::bound(
            "timeline-document",
            crate::bundled_i18n::live_tr!("timeline-title"),
            source,
        ))
    }
    /// Use an existing validated/versioned property callback for persistence and undo.
    pub fn from_property(property: Property<TimelineDocument>) -> Result<Self, PropertyError> {
        let edit = DocumentSession::new(property, validate_timeline)?;
        let view = Rc::new(
            SceneView::new().gestures(
                ViewportGestures::default()
                    .accel_scroll(ScrollAction::Ignore)
                    .pinch_zoom(false),
            ),
        );
        let draft = edit.property.draft_cell();
        let index = openapp_signals::derived_with_eq(
            |a: &std::sync::Arc<std::collections::HashMap<u64, Object>>, b| a == b,
            move || {
                let d = draft.get();
                std::sync::Arc::new(
                    d.tracks
                        .iter()
                        .enumerate()
                        .map(|(i, t)| (t.id.get(), Object::Track(i)))
                        .chain(
                            d.clips
                                .iter()
                                .enumerate()
                                .map(|(i, c)| (c.id.get(), Object::Clip(i))),
                        )
                        .chain(
                            d.markers
                                .iter()
                                .enumerate()
                                .map(|(i, m)| (m.id.get(), Object::Marker(i))),
                        )
                        .collect::<std::collections::HashMap<_, _>>(),
                )
            },
        );
        let selection = Signal::new(None);
        let state = Rc::new(State {
            selected_object: Signal::new(None),
            index,
            edit,
            view: view.clone(),
            bounds: Rc::new(openapp_widget::GeometryBounds::default()),
            selection,
            playhead: Signal::new(0),
            origin: Signal::new(0),
            snap: Signal::new(Some(1)),
            drag: RefCell::new(None),
            scrubbing: Cell::new(false),
        });
        let weak = Rc::downgrade(&state);
        let observe = openapp_signals::guarded_root_effect(move || {
            let Some(s) = weak.upgrade() else { return };
            s.edit.property.sync_if_clean();
            let source = s.edit.source().ok();
            let stale = s.drag.borrow().as_ref().is_some_and(|d| {
                source
                    .as_ref()
                    .is_none_or(|v| v.revision != d.base.revision)
            });
            if stale {
                s.view.cancel_pointer_gesture();
                s.drag.borrow_mut().take();
                s.edit.property.report_error(model::error(
                    PropertyErrorKind::Stale,
                    crate::bundled_i18n::tr!("editor-error-document-changed"),
                ));
                s.edit.property.rollback_after_failure();
            }
            let d = s.edit.document();
            let keys = if s.edit.validate_current() {
                std::iter::once(SceneNodeId(0))
                    .chain(d.tracks.iter().map(|t| SceneNodeId(t.id.get())))
                    .chain(d.clips.iter().map(|c| SceneNodeId(c.id.get())))
                    .chain(d.markers.iter().map(|m| SceneNodeId(m.id.get())))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if s.selection
                .peek()
                .is_some_and(|id| !keys.contains(&SceneNodeId(id)))
            {
                s.set_selection(None);
            }
            let w = Rc::downgrade(&s);
            s.view.reconcile_nodes(&keys, move |id| Node {
                state: w.clone(),
                id: id.0,
                sizing: openapp_widget::LayoutStyle::default(),
            });
        });
        let handle = state.clone();
        let weak = Rc::downgrade(&state);
        let cancel = Rc::downgrade(&state);
        let active = Rc::downgrade(&state);
        let update = active.clone();
        let edge = EdgePan::new(
            view.clone(),
            state.bounds.clone(),
            move || {
                active
                    .upgrade()
                    .is_some_and(|s| s.drag.borrow().is_some() || s.scrubbing.get())
            },
            move |p| {
                if let Some(s) = update.upgrade() {
                    s.pointer_update(p);
                }
            },
        );
        let canvas = EditorCanvas {
            sizing: openapp_widget::LayoutStyle::default(),
            edge,
            view,
            bounds: state.bounds.clone(),
            label: MaybeSignal::computed(|| {
                crate::bundled_i18n::tr!("timeline-title").into_owned()
            }),
            cancel: Rc::new(move || {
                if let Some(s) = cancel.upgrade() {
                    s.cancel();
                }
            }),
            key: Rc::new(move |_, event| {
                let Some(s) = weak.upgrade() else {
                    return EventResult::Ignored;
                };
                match event {
                    UiEvent::KeyDown {
                        key: Key::Escape, ..
                    } => {
                        s.view.cancel_pointer_gesture();
                        s.cancel();
                        EventResult::Handled
                    }
                    UiEvent::KeyDown {
                        key: Key::ArrowLeft,
                        modifiers,
                        ..
                    } if modifiers.alt => {
                        let _ = s.nudge(-s.snap.peek().unwrap_or(1));
                        EventResult::Handled
                    }
                    UiEvent::KeyDown {
                        key: Key::ArrowRight,
                        modifiers,
                        ..
                    } if modifiers.alt => {
                        let _ = s.nudge(s.snap.peek().unwrap_or(1));
                        EventResult::Handled
                    }
                    UiEvent::KeyDown {
                        key: Key::Delete | Key::Backspace,
                        ..
                    } => {
                        if let Err(e) = s.remove_selected() {
                            s.edit.property.report_error(e);
                        }
                        EventResult::Handled
                    }
                    UiEvent::Magnify { pos, delta, .. } => {
                        s.zoom_time_at(s.bounds.to_local(*pos), delta.exp());
                        EventResult::Handled
                    }
                    UiEvent::Scroll {
                        pos,
                        delta_y,
                        modifiers,
                        ..
                    } if modifiers.accelerator => {
                        s.zoom_time_at(s.bounds.to_local(*pos), (-*delta_y * 0.01).exp());
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }),
        };
        let mut toolbar = crate::toolbar();
        for (key, delta) in [("timeline-earlier", -1), ("timeline-later", 1)] {
            let b = crate::button(live_message(key)).variant(crate::ButtonVariant::Toolbar);
            let h = handle.clone();
            b.clicked().listen(move |_| {
                let _ = h.nudge(delta);
            });
            toolbar = toolbar.child(b);
        }
        for (key, factor) in [("editor-zoom-in", 1.25), ("editor-zoom-out", 0.8)] {
            let b = crate::button(live_message(key)).variant(crate::ButtonVariant::Toolbar);
            let h = handle.clone();
            b.clicked()
                .listen(move |_| h.zoom_time_at(Point::new(header(), 0.), factor));
            toolbar = toolbar.child(b);
        }
        let b = crate::button(crate::bundled_i18n::live_tr!("editor-cancel"))
            .variant(crate::ButtonVariant::Toolbar);
        let h = handle.clone();
        b.clicked().listen(move |_| {
            h.view.cancel_pointer_gesture();
            h.cancel();
        });
        toolbar = toolbar.child(b);
        let play = Property::bound(
            "playhead",
            crate::bundled_i18n::live_tr!("timeline-playhead"),
            state.playhead.clone(),
        )
        .number();
        let read = state.clone();
        let build = state.clone();
        let inspector = openapp_widget::for_each(
            move || read.selection.get().into_iter().collect::<Vec<_>>(),
            |id| *id,
            move |id| object_inspector(build.clone(), *id),
        );
        let body = crate::column()
            .fill()
            .child(toolbar)
            .child(
                crate::row().fill().gap(8.).child(canvas).child(
                    crate::scroll_area(
                        crate::column()
                            .gap(8.)
                            .padding(8.)
                            .child(play)
                            .child(inspector),
                    )
                    .width(280.)
                    .height(openapp_widget::Dimension::Percent(1.)),
                ),
            )
            .child(crate::form_error_summary(state.edit.property.error_text()));
        Ok(Self {
            body,
            state,
            handle: None,
            _observe: observe,
        })
    }
    /// A [`TimelineViewHandle`] attached to this timeline now. For a handle
    /// that must exist before the timeline (or outlive a rebuild), use
    /// [`Self::with_handle`].
    pub fn handle(&self) -> TimelineViewHandle {
        let handle = TimelineViewHandle::new();
        handle.attach(&self.state);
        handle
    }
    /// Attach `handle` to this timeline when it mounts (see
    /// [`TimelineViewHandle`] for the before/after-mount contract).
    pub fn with_handle(mut self, handle: &TimelineViewHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
    /// The band every time zoom (pinch, accelerator-scroll and
    /// [`TimelineViewHandle::zoom_time_at`]) is clamped into. Defaults to
    /// [`ZoomBounds::default`].
    pub fn zoom_bounds(self, bounds: ZoomBounds) -> Self {
        self.state.view.view_handle().set_zoom_bounds(bounds);
        self
    }
}
fn object_inspector(state: Rc<State>, id: u64) -> Column {
    let mut inspector = PropertyInspector::new();
    let read = state.clone();
    let apply = state.clone();
    let version = state.clone();
    let name = Property::new(
        format!("{id}-name"),
        crate::bundled_i18n::live_tr!("editor-name"),
        String::new(),
        move || {
            let d = read.edit.document();
            d.clips
                .iter()
                .find(|c| c.id.get() == id)
                .map(|c| c.label.clone())
                .or_else(|| {
                    d.tracks
                        .iter()
                        .find(|t| t.id.get() == id)
                        .map(|t| t.label.clone())
                })
                .or_else(|| {
                    d.markers
                        .iter()
                        .find(|m| m.id.get() == id)
                        .map(|m| m.label.clone())
                })
                .map(PropertyValueState::Value)
                .unwrap_or(PropertyValueState::Unavailable(
                    crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                ))
        },
        move |_, label| {
            let d = apply.edit.document();
            let command = if d.clips.iter().any(|c| c.id.get() == id) {
                TimelineEdit::RenameClip {
                    id: TimelineClipId::new(id),
                    label,
                }
            } else if d.markers.iter().any(|m| m.id.get() == id) {
                TimelineEdit::RenameMarker {
                    id: TimelineMarkerId::new(id),
                    label,
                }
            } else {
                TimelineEdit::RenameTrack {
                    id: TimelineTrackId::new(id),
                    label,
                }
            };
            apply.command(command).map(|_| ())
        },
    )
    .versioned(move || version.edit.source().map_or(0, |d| d.revision));
    inspector = inspector
        .property_session(name, |p| p.text())
        .expect("the editor inspector's property ids are distinct by construction");
    if state
        .edit
        .document()
        .markers
        .iter()
        .any(|m| m.id.get() == id)
    {
        let read = state.clone();
        let apply = state.clone();
        let version = state.clone();
        let tick = Property::new(
            format!("{id}-tick"),
            crate::bundled_i18n::live_tr!("timeline-marker-time"),
            0i64,
            move || {
                read.edit
                    .document()
                    .markers
                    .iter()
                    .find(|m| m.id.get() == id)
                    .map(|m| PropertyValueState::Value(m.tick))
                    .unwrap_or(PropertyValueState::Unavailable(
                        crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                    ))
            },
            move |_, tick| {
                apply
                    .command(TimelineEdit::MoveMarker {
                        id: TimelineMarkerId::new(id),
                        tick,
                    })
                    .map(|_| ())
            },
        )
        .versioned(move || version.edit.source().map_or(0, |d| d.revision));
        return inspector
            .property_session(tick, |p| p.number())
            .expect("the editor inspector's property ids are distinct by construction")
            .build();
    }
    if !state.edit.document().clips.iter().any(|c| c.id.get() == id) {
        return inspector.build();
    }
    clip_inspector(state, id, inspector)
}
fn clip_inspector(state: Rc<State>, id: u64, mut inspector: PropertyInspector) -> Column {
    for (key, label) in [("start", "timeline-start"), ("end", "timeline-end")] {
        let read = state.clone();
        let apply = state.clone();
        let version = state.clone();
        let property = Property::new(
            format!("{id}-{key}"),
            live_message(label),
            0i64,
            move || {
                read.edit
                    .source()
                    .ok()
                    .and_then(|d| d.clips.into_iter().find(|c| c.id.get() == id))
                    .map(|c| {
                        PropertyValueState::Value(if key == "start" { c.start } else { c.end })
                    })
                    .unwrap_or(PropertyValueState::Unavailable(
                        crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                    ))
            },
            move |_, value| {
                let d = apply.edit.source()?;
                let c = d.clips.iter().find(|c| c.id.get() == id).ok_or_else(|| {
                    model::error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("timeline-error-clip-removed"),
                    )
                })?;
                apply
                    .command(TimelineEdit::TrimClip {
                        id: TimelineClipId::new(id),
                        start: if key == "start" { value } else { c.start },
                        end: if key == "end" { value } else { c.end },
                    })
                    .map(|_| ())
            },
        )
        .versioned(move || version.edit.source().map_or(0, |d| d.revision));
        inspector = inspector
            .property_session(property, |p| p.number())
            .expect("the editor inspector's property ids are distinct by construction");
    }
    let read = state.clone();
    let apply = state.clone();
    let version = state.clone();
    let property = Property::new(
        format!("{id}-track"),
        crate::bundled_i18n::live_tr!("timeline-track"),
        0u64,
        move || {
            read.edit
                .source()
                .ok()
                .and_then(|d| d.clips.into_iter().find(|c| c.id.get() == id))
                .map(|c| PropertyValueState::Value(c.track.get()))
                .unwrap_or(PropertyValueState::Unavailable(
                    crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                ))
        },
        move |_, track| {
            let d = apply.edit.source()?;
            let c = d.clips.iter().find(|c| c.id.get() == id).ok_or_else(|| {
                model::error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("timeline-error-clip-removed"),
                )
            })?;
            apply
                .command(TimelineEdit::MoveClip {
                    id: c.id,
                    track: TimelineTrackId::new(track),
                    start: c.start,
                })
                .map(|_| ())
        },
    )
    .versioned(move || version.edit.source().map_or(0, |d| d.revision));
    inspector
        .property_session(property, |p| p.number())
        .expect("the editor inspector's property ids are distinct by construction")
        .build()
}
impl openapp_widget::Renderable for TimelineView {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(c, b)
    }
}
impl openapp_widget::Widget for TimelineView {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        if let Some(handle) = &self.handle {
            handle.attach(&self.state);
        }
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn prepare_geometry(
        &self,
        c: &openapp_widget::GeometryCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(c, b)
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn children(&self, o: &mut Vec<openapp_geo::WidgetId>) {
        openapp_widget::Widget::children(&self.body, o)
    }
    fn register_children(&mut self, a: &mut openapp_widget::WidgetArena) {
        self.body.register_children(a)
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.body.forget_child(id)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        c: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.body.layout_style_resolved(c)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
    }
}
impl openapp_widget::Sizable for TimelineView {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl openapp_style::Styleable for TimelineView {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots(&self.body)
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots_mut(&mut self.body)
    }
    fn supports(&self, t: openapp_style::StyleTarget) -> bool {
        openapp_style::Styleable::supports(&self.body, t)
    }
}
impl openapp_widget::Accessible for TimelineView {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        openapp_widget::Accessible::ax_decl_mut(&mut self.body)
    }
}

/// Construct a TimelineView from an authoritative application signal.
///
/// The same widget as [`TimelineView::new`]; an invalid initial document is refused with a [`PropertyError`].
pub fn timeline_view(
    source: impl Into<openapp_signals::SignalBinding<TimelineDocument>>,
) -> Result<TimelineView, PropertyError> {
    let source = source.into();

    TimelineView::new(source)
}
