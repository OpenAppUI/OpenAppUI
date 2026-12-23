use super::*;
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_widget::Styled;
use openapp_widget::{EventCtx, EventResult, Renderable, UiEvent};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Node {
    Header(CalendarDate),
    Tick(CalendarDate, i64),
    Tail(CalendarDate),
    Event(ScheduleEventId, CalendarDate),
    Empty,
}
#[derive(Clone)]
struct Drag {
    owner: Weak<State>,
    id: ScheduleEventId,
    revision: u64,
    resize: bool,
    grab_seconds: i64,
    /// How many days into an all-day event the grabbed tile lies: a move keeps
    /// that day under the pointer.
    grab_days: i64,
}
pub(super) struct Layout {
    pub size: Size,
    pub placements: Vec<(Node, Rect<Local>)>,
    days: Vec<(f32, f32)>,
    top: f32,
    seconds_per_pixel: f32,
    scale: f32,
}
/// Every input [`State::build_layout`] reads. A pass whose key equals the
/// cached one reuses the cached [`Layout`] instead of re-running the interval
/// partitioner over every segment (measure and placement share one build).
pub(super) struct LayoutKey {
    projection: Arc<ScheduleProjection>,
    mode: ScheduleMode,
    scale: f32,
    hour_height: f32,
    viewport: Size,
}
impl LayoutKey {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.projection, &other.projection)
            && self.mode == other.mode
            && self.scale.to_bits() == other.scale.to_bits()
            && self.hour_height.to_bits() == other.hour_height.to_bits()
            && self.viewport.width.to_bits() == other.viewport.width.to_bits()
            && self.viewport.height.to_bits() == other.viewport.height.to_bits()
    }
}
fn intersects(r: Rect<Local>, offset: openapp_geo::Point, size: Size) -> bool {
    r.origin.x + r.size.width > offset.x
        && r.origin.x < offset.x + size.width
        && r.origin.y + r.size.height > offset.y
        && r.origin.y < offset.y + size.height
}
impl State {
    /// The viewport controller (see the field).
    pub(super) fn scroll(&self) -> openapp_widget::ScrollController {
        self.scroll.borrow().clone()
    }
    /// The layout for the current inputs, built at most once per input change.
    /// Reads every input signal, so the calling pass stays subscribed even when
    /// it reuses the cached layout.
    fn current_layout(&self) -> Option<Rc<Layout>> {
        let viewport = self.scroll().viewport_size_signal().get();
        let Ok(projection) = self.projection.get() else {
            *self.layout_key.borrow_mut() = None;
            *self.layout.borrow_mut() = None;
            return None;
        };
        let key = LayoutKey {
            projection,
            mode: self.mode.get(),
            scale: crate::typography::content_scale().max(1.),
            hour_height: self.hour_height.get(),
            viewport,
        };
        if let (Some(cached), Some(layout)) = (
            self.layout_key.borrow().as_ref(),
            self.layout.borrow().as_ref(),
        ) {
            if cached.same(&key) {
                return Some(layout.clone());
            }
        }
        let layout = self.build_layout(viewport).ok().map(Rc::new);
        *self.layout_key.borrow_mut() = layout.as_ref().map(|_| key);
        *self.layout.borrow_mut() = layout.clone();
        layout
    }
    fn build_layout(&self, viewport: Size) -> Result<Layout, PropertyError> {
        let p = self.projection.get()?;
        let scale = crate::typography::content_scale().max(1.);
        let mut placements = Vec::new();
        if self.mode.get() == ScheduleMode::Agenda {
            let mut seen = std::collections::HashSet::new();
            let events = p
                .segments
                .iter()
                .filter(|s| seen.insert(s.event))
                .collect::<Vec<_>>();
            let pitch = 100. * scale;
            let width = viewport.width.max(240. * scale);
            for (i, event) in events.iter().enumerate() {
                placements.push((
                    Node::Event(event.event, event.date),
                    Rect::new(0., i as f32 * pitch, width, pitch - 8. * scale),
                ));
            }
            if events.is_empty() {
                placements.push((Node::Empty, Rect::new(0., 0., width, 72. * scale)));
            }
            return Ok(Layout {
                size: Size {
                    width,
                    height: (events.len().max(1) as f32 * pitch).max(1.),
                },
                placements,
                days: vec![],
                top: 0.,
                seconds_per_pixel: 50. / scale,
                scale,
            });
        }
        let all_rows = p
            .segments
            .iter()
            .filter(|s| s.instants.is_none())
            .map(|s| s.lanes)
            .max()
            .unwrap_or(0);
        let header = 72. * scale;
        let all_pitch = 52. * scale;
        let top = header + (all_rows as f32 * all_pitch) + 24. * scale;
        let seconds_per_pixel = 3600. / (self.hour_height.get() * scale);
        let max_seconds = p
            .days
            .iter()
            .map(|d| d.duration_seconds())
            .max()
            .unwrap_or(86400)
            .max(3600);
        // Native controls have a minimum legible height. Use the SAME interval
        // partitioner for their visual extents so short, touching appointments
        // never occlude each other's title or resize grip. Authoritative times
        // and the pure projection's actual-overlap lanes are unchanged.
        let minimum_seconds = (44. * scale * seconds_per_pixel).ceil() as i64;
        let mut visual_lanes = HashMap::new();
        for index in 0..p.days.len() {
            let intervals = p
                .segments
                .iter()
                .enumerate()
                .filter(|(_, s)| s.day == index && s.instants.is_some())
                .map(|(i, s)| {
                    (
                        i,
                        s.elapsed_start,
                        s.elapsed_start + s.duration.max(minimum_seconds),
                        s.event,
                    )
                })
                .collect::<Vec<_>>();
            for (i, packing) in crate::schedule_model::partition(&intervals) {
                let seg = &p.segments[i];
                visual_lanes.insert((seg.day, seg.event), packing);
            }
        }
        let mut x = 0.;
        let mut days = Vec::new();
        for (i, day) in p.days.iter().enumerate() {
            let lanes = p
                .segments
                .iter()
                .filter(|s| s.day == i && s.instants.is_some())
                .map(|s| {
                    visual_lanes
                        .get(&(s.day, s.event))
                        .map_or(s.lanes, |(_, lanes)| *lanes)
                })
                .max()
                .unwrap_or(1);
            let width = (240. * scale)
                .max(104. * scale + lanes as f32 * 164. * scale)
                .max(if p.days.len() == 1 {
                    viewport.width
                } else {
                    0.
                });
            days.push((x, width));
            placements.push((
                Node::Header(day.date()),
                Rect::new(x, 0., width - 8. * scale, header),
            ));
            let mut second = 0;
            while second < day.duration_seconds() {
                placements.push((
                    Node::Tick(day.date(), second),
                    Rect::new(
                        x + 4. * scale,
                        top + second as f32 / seconds_per_pixel,
                        96. * scale,
                        42. * scale,
                    ),
                ));
                second += 3600;
            }
            if day.duration_seconds() < max_seconds {
                placements.push((
                    Node::Tail(day.date()),
                    Rect::new(
                        x,
                        top + day.duration_seconds() as f32 / seconds_per_pixel,
                        width - 8. * scale,
                        (max_seconds - day.duration_seconds()) as f32 / seconds_per_pixel,
                    ),
                ));
            }
            x += width;
        }
        for s in &p.segments {
            let (x, width) = days[s.day];
            let rect = if s.instants.is_none() {
                Rect::new(
                    x + 4. * scale,
                    header + s.lane as f32 * all_pitch,
                    width - 12. * scale,
                    48. * scale,
                )
            } else {
                let (lane, lanes) = visual_lanes
                    .get(&(s.day, s.event))
                    .copied()
                    .unwrap_or((s.lane, s.lanes));
                let lane_width = (width - 116. * scale) / lanes.max(1) as f32;
                Rect::new(
                    x + 108. * scale + lane as f32 * lane_width,
                    top + s.elapsed_start as f32 / seconds_per_pixel,
                    lane_width - 4. * scale,
                    (s.duration as f32 / seconds_per_pixel).max(44. * scale),
                )
            };
            placements.push((Node::Event(s.event, s.date), rect));
        }
        if p.segments.is_empty() {
            placements.push((
                Node::Empty,
                Rect::new(0., top + 32. * scale, x.max(240. * scale), 72. * scale),
            ));
        }
        // Native/AX child order is chronological, independent of overlap lanes.
        let event_ranks: HashMap<_, _> = p
            .segments
            .iter()
            .map(|s| ((s.event, s.date), (s.elapsed_start, s.event)))
            .collect();
        let rank = |node: &Node| match node {
            Node::Header(date) => (date_key(*date), 0, 0, 0),
            Node::Tick(date, t) => (date_key(*date), 2, *t, 0),
            Node::Event(id, date) => {
                let (start, id) = event_ranks.get(&(*id, *date)).copied().unwrap_or((0, *id));
                (date_key(*date), 1, start, id.get())
            }
            Node::Tail(date) => (date_key(*date), 3, 0, 0),
            Node::Empty => (date_key(p.window.start), 4, 0, 0),
        };
        placements.sort_by_key(|(node, _)| rank(node));
        Ok(Layout {
            size: Size {
                width: x,
                height: top + max_seconds as f32 / seconds_per_pixel + 64. * scale,
            },
            placements,
            days,
            top,
            seconds_per_pixel,
            scale,
        })
    }
    fn drag_edit(&self, drag: &Drag, pos: Point<Local>) -> Option<(ScheduleEdit, Rect<Local>)> {
        if !std::ptr::eq(self, drag.owner.as_ptr()) || self.mode.peek() == ScheduleMode::Agenda {
            return None;
        }
        let doc = self.edit.source().ok()?;
        if doc.revision != drag.revision {
            return None;
        }
        let layout = self.layout.borrow();
        let layout = layout.as_ref()?;
        let direction = self.bounds.direction().unwrap_or(LayoutDirection::Ltr);
        let x = direction
            .visual(
                Rect::new(0., 0., layout.size.width, layout.size.height),
                Rect::new(pos.x, pos.y, 0., 0.),
            )
            .origin
            .x;
        let index = layout
            .days
            .iter()
            .position(|(left, width)| x >= *left && x < left + width)?;
        let projection = self.projection.get().ok()?;
        let day = projection.days.get(index)?;
        if day.is_skipped() {
            return None;
        }
        let event = doc.events.iter().find(|e| e.id == drag.id)?;
        let edit = match event.range {
            ScheduleRange::AllDay(start, _) => {
                if pos.y >= layout.top {
                    return None;
                }
                if drag.resize {
                    ScheduleEdit::Resize(
                        drag.id,
                        ScheduleRange::AllDay(start, day.date().add_days(1)),
                    )
                } else {
                    ScheduleEdit::Move(
                        drag.id,
                        DateTime::new(day.date().add_days(-drag.grab_days), Time::default()),
                        ScheduleFold::RequireChoice,
                    )
                }
            }
            ScheduleRange::Timed(start, end) => {
                if pos.y < layout.top {
                    return None;
                }
                let raw =
                    (pos.y - layout.top) * layout.seconds_per_pixel - drag.grab_seconds as f32;
                let snap = self.snap.get();
                let seconds = ((raw as f64 / snap as f64).round() as i64).checked_mul(snap)?;
                // An event can end at the day's last instant but not start there.
                let last = day.duration_seconds() - i64::from(!drag.resize);
                if seconds < 0 || seconds > last {
                    return None;
                }
                let target = day.start().checked_add(seconds)?;
                if drag.resize {
                    ScheduleEdit::Resize(drag.id, ScheduleRange::Timed(start, target))
                } else {
                    // A move is the same `Move` the toolbar and the editor
                    // issue: the civil clock under the pointer, with the fold
                    // side that names this exact instant.
                    let _ = end;
                    let zone = self.zone.peek();
                    let civil = zone.at_instant(target).ok()?.date_time();
                    let fold = match zone.resolve_local(civil).ok()? {
                        openapp_civil::LocalResolution::Fold(earlier, _)
                            if earlier.unix_seconds() == target =>
                        {
                            ScheduleFold::Earlier
                        }
                        openapp_civil::LocalResolution::Fold(..) => ScheduleFold::Later,
                        _ => ScheduleFold::RequireChoice,
                    };
                    ScheduleEdit::Move(drag.id, civil, fold)
                }
            }
        };
        self.check(&doc, &edit, Some(drag.revision)).ok()?;
        let (left, width) = layout.days[index];
        let logical = Rect::new(
            left + 4. * layout.scale,
            pos.y.max(layout.top),
            width - 12. * layout.scale,
            4. * layout.scale,
        );
        let physical = direction.visual(
            Rect::new(0., 0., layout.size.width, layout.size.height),
            logical,
        );
        Some((
            edit,
            Rect::new(
                physical.origin.x,
                physical.origin.y,
                physical.size.width,
                physical.size.height,
            ),
        ))
    }
}
pub(super) struct ScheduleSurface {
    pub state: Rc<State>,
    pub sizing: openapp_widget::LayoutStyle,
}
impl openapp_widget::Sizable for ScheduleSurface {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Renderable for ScheduleSurface {
    fn paint(&self, _: &mut openapp_widget::PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for ScheduleSurface {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ScheduleSurface"
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.state.bounds))
    }
    fn mount(&self, m: &openapp_widget::MountCtx<'_>) {
        self.state.rows.bind(m);
        *self.state.focus.borrow_mut() = m.focus_requester();
        self.state.mounted.set(Some(m.mounted_node()));
        let (commit, resolve, enter, leave) = (
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.state),
        );
        let declaration = openapp_widget::DropDecl::new(move |drag: Drag, pos| {
            if let Some(s) = commit.upgrade() {
                if let Some((edit, _)) = s.drag_edit(&drag, pos) {
                    let _ = s.command(edit, Some(drag.revision));
                    s.pending_focus.set(Some(drag.id));
                }
            }
        })
        .resolve(move |drag, pos| {
            let s = resolve.upgrade()?;
            let (_, rect) = s.drag_edit(drag, pos)?;
            Some(openapp_widget::DropPlacement::Before(rect))
        })
        // Edge scrolling during the drag is the runtime's: the nearest
        // enclosing viewport, its axes and its clamped controller.
        .autoscroll(true);
        m.drop_target(openapp_widget::__private::drop_hover_hooks(
            declaration,
            Rc::new(move |drag: &Drag| {
                if let Some(s) = enter.upgrade() {
                    s.active.set(Some((drag.id, drag.revision)))
                }
            }),
            Rc::new(move || {
                if let Some(s) = leave.upgrade() {
                    s.active.set(None);
                }
            }),
        ));
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.state.rows.children(out)
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.state.rows.forget(id)
    }
    fn prepare_geometry(&self, _: &openapp_widget::GeometryCtx<'_>, _: Rect<Committed>) {
        self.state.restore_focus()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            vec![],
        ))
    }
    /// No child floor: the surface measures the whole schedule itself, so its
    /// box never hugs the tiles it places.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let size = self.state.current_layout().map_or(
            Size {
                width: 240.,
                height: 120.,
            },
            |l| l.size,
        );
        Some(Box::new(move |_| openapp_widget::Measured::new(size)))
    }
    fn structural_placement(
        &self,
        direction: LayoutDirection,
        _: &openapp_style::ComputedStyle,
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let layout = self.state.current_layout();
        let offset = self.state.scroll().offset_signal().get();
        let viewport = self.state.scroll().viewport_size_signal().get();
        let focused = self.state.rows.focused_keys();
        let mut requested = Vec::new();
        let mut rects = HashMap::new();
        if let Some(layout) = layout.as_ref() {
            for (node, rect) in &layout.placements {
                let pin = focused.contains(node)
                    || matches!(node,Node::Event(id,_) if self.state.active.get().is_some_and(|(event,_)|event==*id)||self.state.pending_focus.get()==Some(*id));
                if intersects(
                    *rect,
                    openapp_geo::Point::new((offset.x - 24.).max(0.), (offset.y - 24.).max(0.)),
                    Size {
                        width: viewport.width + 48.,
                        height: viewport.height + 48.,
                    },
                ) || pin
                {
                    requested.push(*node);
                    rects.insert(*node, *rect);
                }
            }
        }
        self.state
            .targets
            .borrow_mut()
            .retain(|key, _| requested.contains(key));
        let weak = Rc::downgrade(&self.state);
        let template: openapp_widget::RowTemplate<Node> =
            Rc::new(move |node, _| build_node(&weak, *node));
        let states: openapp_widget::RowState<Node> = Rc::new(|_| Default::default());
        self.state.rows.want(requested, Some(0), &states, &template);
        let size = layout.as_ref().map_or(Size::default(), |l| l.size);
        Some(openapp_widget::StructuralPlacement::new(
            self.state.rows.placements(|node| {
                rects
                    .get(node)
                    .map(|rect| direction.visual(Rect::new(0., 0., size.width, size.height), *rect))
            }),
        ))
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        let UiEvent::KeyDown { key, modifiers, .. } = event else {
            return EventResult::Ignored;
        };
        let own = self
            .state
            .targets
            .borrow()
            .iter()
            .find_map(|(key, target)| {
                (target.focus_target() == ctx.target() && ctx.target().is_some()).then_some(*key)
            });
        let Some(Node::Event(id, _)) = own else {
            return EventResult::Ignored;
        };
        if *key == openapp_platform::Key::Escape {
            SchedulerViewHandle::attached_to(&self.state).cancel_preview();
            return EventResult::Handled;
        }
        if *modifiers == openapp_platform::Modifiers::NONE
            && matches!(
                key,
                openapp_platform::Key::ArrowDown | openapp_platform::Key::ArrowUp
            )
        {
            if let Ok(p) = self.state.projection.get() {
                let ids = appointment_order(&p);
                if let Some(index) = ids.iter().position(|v| *v == id) {
                    let next = if *key == openapp_platform::Key::ArrowDown {
                        ids.get(index + 1)
                    } else {
                        index.checked_sub(1).and_then(|i| ids.get(i))
                    };
                    if let Some(next) = next {
                        let _ = self.state.select(*next);
                        self.state.focus_event(*next);
                    }
                }
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}
/// The appointments of a projection, each once, in the order Up and Down walk
/// them: by the first day an appointment shows on, all-day before timed, then
/// by start. An appointment shown on several days is one stop, at its first day.
pub(super) fn appointment_order(projection: &ScheduleProjection) -> Vec<ScheduleEventId> {
    let mut seen = std::collections::HashSet::new();
    projection
        .segments
        .iter()
        .map(|segment| segment.event)
        .filter(|id| seen.insert(*id))
        .collect()
}
fn build_node(weak: &Weak<State>, node: Node) -> Box<dyn Widget> {
    let Some(s) = weak.upgrade() else {
        return Box::new(crate::spacer());
    };
    match node {
        Node::Empty => Box::new(text(MaybeSignal::computed({
            let weak = weak.clone();
            move || {
                weak.upgrade()
                    .map_or_else(String::new, |s| match s.projection.get() {
                        Ok(p) if !p.complete => p.status.clone(),
                        Ok(_) => crate::bundled_i18n::message("schedule-empty"),
                        Err(e) => e.message().to_owned(),
                    })
            }
        }))),
        Node::Header(date) => Box::new(
            crate::container()
                .padding(8.)
                .body(
                    text(MaybeSignal::computed({
                        let weak = weak.clone();
                        move || {
                            let name = date_label(date, &s.label_locale());
                            weak.upgrade()
                                .and_then(|s| s.projection.get().ok())
                                .and_then(|p| p.days.iter().find(|d| d.date() == date).copied())
                                .map_or(name.clone(), |day| {
                                    let hours = if day.is_skipped() {
                                        crate::bundled_i18n::message("schedule-skipped")
                                    } else {
                                        unit_label(
                                            day.duration_seconds() as f64 / 3600.,
                                            "hour",
                                            &s.label_locale(),
                                        )
                                    };
                                    crate::bundled_i18n::tr!(
                                        "schedule-day-header",
                                        date = name.clone(),
                                        hours = hours
                                    )
                                    .into_owned()
                                })
                        }
                    }))
                    .font_weight(openapp_style::FontWeight::Bold)
                    .max_lines(2),
                )
                .background(openapp_style::ColorRole::Surface),
        ),
        Node::Tick(date, seconds) => Box::new(
            text(MaybeSignal::computed({
                let weak = weak.clone();
                move || {
                    weak.upgrade()
                        .and_then(|s| {
                            let p = s.projection.get().ok()?;
                            let day = p.days.iter().find(|d| d.date() == date)?;
                            let zone = s.zone.get();
                            zone.at_instant(day.start() + seconds).ok().map(|v| {
                                instant_label(v, &s.label_locale()).replace(" UTC", "\nUTC")
                            })
                        })
                        .unwrap_or_default()
                }
            }))
            // An axis tick is chrome: a label on the small step of the type
            // ramp, not a model value at a literal size.
            .text_kind(openapp_paint::TextKind::Label)
            .font_size(openapp_style::TypeStep::Small)
            .max_lines(2),
        ),
        Node::Tail(_) => Box::new(
            crate::container()
                .body(text(crate::bundled_i18n::live_message(
                    "schedule-day-ended",
                )))
                .background(openapp_style::ColorRole::Background)
                .padding(12.),
        ),
        Node::Event(id, date) => {
            let label = MaybeSignal::computed({
                let weak = weak.clone();
                move || {
                    weak.upgrade()
                        .and_then(|s| {
                            s.edit
                                .document()
                                .events
                                .iter()
                                .find(|e| e.id == id)
                                .map(|e| {
                                    let name = event_name(e, &s.zone.get(), &s.label_locale());
                                    if s.selected.get() == Some(id) {
                                        crate::bundled_i18n::tr!(
                                            "schedule-selected-event",
                                            label =
                                                crate::bundled_i18n::message("schedule-selected"),
                                            name = name
                                        )
                                        .into_owned()
                                    } else {
                                        name
                                    }
                                })
                        })
                        .unwrap_or_default()
                }
            });
            let title = crate::button(MaybeSignal::computed({
                let weak = weak.clone();
                move || {
                    weak.upgrade()
                        .and_then(|s| {
                            s.edit
                                .document()
                                .events
                                .iter()
                                .find(|e| e.id == id)
                                .map(|e| {
                                    if e.locked {
                                        crate::bundled_i18n::tr!(
                                            "schedule-locked-title",
                                            label = crate::bundled_i18n::message("editor-locked"),
                                            title = e.title.clone()
                                        )
                                        .into_owned()
                                    } else {
                                        e.title.clone()
                                    }
                                })
                        })
                        .unwrap_or_default()
                }
            }))
            .variant(crate::ButtonVariant::Toolbar)
            .accessibility_label(label);
            s.targets
                .borrow_mut()
                .insert(Node::Event(id, date), title.activation());
            title.clicked().listen({
                let weak = weak.clone();
                move |_| {
                    if let Some(s) = weak.upgrade() {
                        if let Err(e) = s.select(id) {
                            s.edit.property.report_error(e)
                        }
                    }
                }
            });
            let grip = drag_grip(weak, id, date, false);
            // The tile's foot: the resize grip, under the range caption in the
            // agenda. One swapped subtree, so no mode mounts an empty box.
            let foot = openapp_widget::dynamic(s.mode.read_only(), (), {
                let weak = weak.clone();
                move |mode, _| -> Box<dyn Widget> {
                    let resize = drag_grip(&weak, id, date, true);
                    if *mode == ScheduleMode::Agenda {
                        let caption = text(MaybeSignal::computed({
                            let weak = weak.clone();
                            move || {
                                weak.upgrade()
                                    .and_then(|s| {
                                        s.edit.document().events.iter().find(|e| e.id == id).map(
                                            |e| {
                                                event_range_label(
                                                    e,
                                                    &s.zone.get(),
                                                    &s.label_locale(),
                                                )
                                            },
                                        )
                                    })
                                    .unwrap_or_default()
                            }
                        }))
                        .max_lines(3);
                        Box::new(column().gap(0.).child(caption).child(resize))
                    } else {
                        Box::new(resize)
                    }
                }
            });
            let content = column()
                .gap(0.)
                .child(crate::row().child(grip).child(title))
                .child(foot);
            Box::new(
                crate::container()
                    .clip_content()
                    .padding(2.)
                    .body(content)
                    .background(MaybeSignal::computed({
                        let weak = weak.clone();
                        move || {
                            if weak.upgrade().is_some_and(|s| s.selected.get() == Some(id)) {
                                openapp_style::ThemeColor::from(openapp_style::ColorRole::Selection)
                                    .with_opacity(40)
                            } else {
                                openapp_style::ThemeColor::from(openapp_style::ColorRole::Surface)
                            }
                        }
                    })),
            )
        }
    }
}
/// Whole days from `from` to `to`.
fn days_between(from: CalendarDate, to: CalendarDate) -> i64 {
    let midnight = |date| DateTime::new(date, Time::default()).to_unix_seconds();
    (midnight(to) - midnight(from)) / 86_400
}
fn drag_grip(weak: &Weak<State>, id: ScheduleEventId, date: CalendarDate, resize: bool) -> Grip {
    let snapshot = weak.clone();
    let enabled = weak.clone();
    let bounds = openapp_widget::GeometryBounds::default();
    let press_bounds = bounds.clone();
    let declaration = openapp_widget::DragSourceDecl::new(move |press| {
        let owner = snapshot.upgrade();
        let grab_seconds = owner
            .as_ref()
            .and_then(|s| {
                if !press_bounds.is_bound() || !s.bounds.is_bound() {
                    return None;
                }
                let point = s.bounds.to_local(press_bounds.to_committed(press));
                let layout = s.layout.borrow();
                let layout = layout.as_ref()?;
                let doc = s.edit.source().ok()?;
                let event = doc.events.iter().find(|e| e.id == id)?;
                let ScheduleRange::Timed(start, end) = event.range else {
                    return None;
                };
                let projection = s.projection.peek().ok()?;
                let segment = projection
                    .segments
                    .iter()
                    .find(|seg| seg.event == id && seg.date == date)?;
                let target = if resize { end } else { start };
                let day = projection.days.get(segment.day)?;
                let pointer_seconds =
                    ((point.y - layout.top) * layout.seconds_per_pixel).round() as i64;
                Some(pointer_seconds - (target - day.start()))
            })
            .unwrap_or(0);
        let grab_days = owner
            .as_ref()
            .and_then(|s| {
                let doc = s.edit.source().ok()?;
                let event = doc.events.iter().find(|e| e.id == id)?;
                match event.range {
                    ScheduleRange::AllDay(start, _) => Some(days_between(start, date)),
                    ScheduleRange::Timed(..) => None,
                }
            })
            .unwrap_or(0);
        Drag {
            owner: snapshot.clone(),
            id,
            revision: owner
                .and_then(|s| s.edit.source().ok())
                .map_or(0, |d| d.revision),
            resize,
            grab_seconds,
            grab_days,
        }
    })
    .allowed(move || {
        enabled.upgrade().is_some_and(|s| {
            !s.gate.is_read_only()
                && s.mode.peek() != ScheduleMode::Agenda
                && s.edit
                    .source()
                    .is_ok_and(|doc| doc.events.iter().any(|e| e.id == id && !e.locked))
        })
    });
    let body = text(if resize { "↕\u{fe0e}" } else { "⠿" }).accessibility_hidden();
    let container = crate::container()
        .body(body)
        .accessibility_hidden()
        .drag_source(declaration);
    Grip {
        body: container,
        resize,
        bounds,
    }
}
// A native grip delegates its body and exposes its committed geometry through
// GeometryBounds, so a drag retains the exact pointer-to-event grab offset.
struct Grip {
    body: crate::Container,
    /// The resize grip is a band under the tile; the move grip a column
    /// beside its title.
    resize: bool,
    bounds: openapp_widget::GeometryBounds,
}
impl openapp_widget::Sizable for Grip {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl Renderable for Grip {
    fn paint(&self, c: &mut openapp_widget::PaintCtx<'_>, b: Rect<Committed>) {
        self.body.paint(c, b)
    }
}
impl Widget for Grip {
    fn mount(&self, m: &openapp_widget::MountCtx<'_>) {
        self.body.mount(m)
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(
            self.body
                .geometry()
                .unwrap_or_else(openapp_widget::GeometryMount::prepare)
                .also_bounds(&self.bounds),
        )
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.body.disabled_source()
    }
    fn prepare_geometry(&self, c: &openapp_widget::GeometryCtx<'_>, b: Rect<Committed>) {
        self.body.prepare_geometry(c, b)
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        Widget::children(&self.body, out)
    }
    fn register_children(&mut self, a: &mut openapp_widget::WidgetArena) {
        self.body.register_children(a)
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.body.forget_child(id)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        c: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        // The grip's extent follows the reading scale while mounted (a
        // tracked read), not the scale its tile was built under.
        let mut style = self.body.layout_style_resolved(c);
        let scale = crate::typography::content_scale().max(1.);
        if self.resize {
            style.height = Some(openapp_style::Dimension::Px(12. * scale));
        } else {
            style.width = Some(openapp_style::Dimension::Px(24. * scale));
        }
        style
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
    }
}
pub(super) fn date_label(date: CalendarDate, locale: &crate::Locale) -> String {
    openapp_i18n::format::value(
        &openapp_i18n::format::Value::date(date, openapp_i18n::format::DateStyle::Medium),
        locale,
    )
}
pub(super) fn instant_label(instant: openapp_civil::ZoneInstant, locale: &crate::Locale) -> String {
    let time = openapp_i18n::format::value(
        &openapp_i18n::format::Value::time(instant.date_time().time, true),
        locale,
    );
    let offset = openapp_i18n::format::utc_offset(instant.offset_seconds());
    crate::bundled_i18n::tr!("schedule-instant", time = time, offset = offset).into_owned()
}
fn event_name(event: &ScheduleEvent, zone: &CivilTimeZone, locale: &crate::Locale) -> String {
    let suffix = if event.locked {
        crate::bundled_i18n::message("schedule-locked")
    } else {
        crate::bundled_i18n::message("schedule-edit-event")
    };
    crate::bundled_i18n::tr!(
        "schedule-event-name",
        title = event.title.clone(),
        range = event_range_label(event, zone, locale),
        action = suffix
    )
    .into_owned()
}
fn event_range_label(
    event: &ScheduleEvent,
    zone: &CivilTimeZone,
    locale: &crate::Locale,
) -> String {
    match event.range {
        ScheduleRange::AllDay(a, b) => crate::bundled_i18n::tr!(
            "schedule-range-all-day",
            label = crate::bundled_i18n::message("schedule-all-day"),
            start = date_label(a, locale),
            end = date_label(b, locale)
        )
        .into_owned(),
        ScheduleRange::Timed(a, b) => {
            let start = zone.at_instant(a).ok();
            let end = zone.at_instant(b).ok();
            crate::bundled_i18n::tr!(
                "schedule-range-timed",
                start_date =
                    start.map_or_else(String::new, |v| date_label(v.date_time().date, locale)),
                start_time = start.map_or_else(String::new, |v| instant_label(v, locale)),
                end_date = end.map_or_else(String::new, |v| date_label(v.date_time().date, locale)),
                end_time = end.map_or_else(String::new, |v| instant_label(v, locale)),
                zone = zone.name().to_owned(),
                duration = duration_label(b - a, locale)
            )
            .into_owned()
        }
    }
}

fn unit_label(value: f64, unit: &str, locale: &crate::Locale) -> String {
    openapp_i18n::format::value(
        &openapp_i18n::format::Value::unit(value, unit, Default::default()),
        locale,
    )
}

fn duration_label(seconds: i64, locale: &crate::Locale) -> String {
    let (value, unit) = if seconds % 3600 == 0 {
        (seconds as f64 / 3600., "hour")
    } else if seconds % 60 == 0 {
        (seconds as f64 / 60., "minute")
    } else {
        (seconds as f64, "second")
    };
    unit_label(value, unit, locale)
}
