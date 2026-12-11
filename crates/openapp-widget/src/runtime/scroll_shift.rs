//! **Scroll by moving pixels.** A scroll step moves the content of a viewport
//! by a whole number of device pixels. Where the window store is retained,
//! the runtime moves those pixels and repaints only what the move exposed,
//! instead of repainting the whole viewport.
//!
//! The move is only right where every pixel of the viewport's clip either
//! belongs to the scrolled content or is accounted for. The evidence is the
//! painter's ink log ([`openapp_paint::__private::InkEvent`]): the runtime
//! names each widget entry it runs and brackets each viewport's content, so
//! after a frame that repainted a viewport's whole clip it knows, for that
//! viewport,
//!
//! - its exact device clip,
//! - which ancestor body, if any, laid one opaque colour under all of it, and
//! - every rectangle inside it that something other than its content drew
//!   into (its scrollbar, a neighbour's shadow, a widget stacked above).
//!
//! Those rectangles stay put when the content moves, so a move repaints each
//! of them both where it is and where its old pixels landed. Anything the log
//! cannot bound counts as the whole clip, which turns the move back into the
//! plain repaint. A viewport with no such record is repainted whole, and that
//! frame is what records it.

use super::*;
use openapp_paint::__private::{DeviceRect, InkEvent, InkPhase};

/// More remembered rectangles than this and the record is dropped.
const PINNED_LIMIT: usize = 12;

/// What the last whole repaint of one viewport's clip established.
#[derive(Clone, Debug)]
struct Observed {
    /// The content's device clip.
    clip: DeviceRect,
    /// The ancestor (or the viewport itself) whose body covers the clip with
    /// one opaque colour. Everything painted before that body is hidden.
    cover: Option<u64>,
    /// Device rectangles inside `clip` that hold ink which does not scroll.
    pinned: Vec<DeviceRect>,
    /// For a band: where its declared clip sat in the window when this was
    /// recorded. A band whose clip sits elsewhere now is not moved.
    anchor: Option<[u32; 4]>,
}

/// One scroll move a frame is asked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Scrolled {
    /// The content's key in the ink log.
    key: u64,
    /// The viewport, or the node that paints the band.
    owner: WidgetId,
    /// A band's clip in its owner's paint frame; `None` for a viewport that
    /// scrolls its children.
    band: Option<CommittedRect>,
    /// How far the content moved since its pixels were brought up to date.
    by: (f32, f32),
}

/// A pixel move applied at the start of this frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct AppliedShift {
    clip: DeviceRect,
    dx: i32,
    dy: i32,
}

#[derive(Default)]
pub(super) struct ScrollShift {
    /// Each viewport's content offset as the store's pixels show it.
    painted: HashMap<u64, (f32, f32)>,
    observed: HashMap<u64, Observed>,
    /// Window rectangles this frame owes because of a move.
    damage: Vec<Rect>,
    /// The same in device pixels, while the frame's moves are applied.
    owed: Vec<DeviceRect>,
    /// A viewport's scroll inputs changed and no frame has looked yet.
    owes_frame: bool,
}

impl ScrollShift {
    pub(super) fn damage(&self) -> &[Rect] {
        &self.damage
    }
    /// A scroll input changed: the next frame must look at the offsets.
    pub(super) fn owe_frame(&mut self) {
        self.owes_frame = true;
    }
    pub(super) fn owes_frame(&self) -> bool {
        self.owes_frame
    }
}

/// Remember `rect` as ink that does not scroll. Rectangles that line up
/// along one axis and meet are kept as one, so ink that creeps along a line
/// (a scrollbar thumb) does not grow the list.
fn add_pinned(pinned: &mut Vec<DeviceRect>, rect: DeviceRect) {
    if rect.is_empty() || pinned.iter().any(|have| have.contains(rect)) {
        return;
    }
    pinned.retain(|have| !rect.contains(*have));
    let mut rect = rect;
    while let Some(at) = pinned.iter().position(|have| {
        let column = have.left == rect.left
            && have.right == rect.right
            && have.top <= rect.bottom
            && rect.top <= have.bottom;
        let row = have.top == rect.top
            && have.bottom == rect.bottom
            && have.left <= rect.right
            && rect.left <= have.right;
        column || row
    }) {
        let have = pinned.swap_remove(at);
        rect = DeviceRect::new(
            rect.left.min(have.left),
            rect.top.min(have.top),
            rect.right.max(have.right),
            rect.bottom.max(have.bottom),
        );
    }
    pinned.push(rect);
}

/// Add the part of `rect` that no rectangle of `list` already holds, as
/// rectangles that overlap nothing in it.
fn add_disjoint(list: &mut Vec<DeviceRect>, rect: DeviceRect) {
    let mut parts = vec![rect];
    for have in list.iter() {
        let mut next = Vec::new();
        for part in parts {
            let Some(common) = part.intersection(*have) else {
                next.push(part);
                continue;
            };
            let bands = [
                DeviceRect::new(part.left, part.top, part.right, common.top),
                DeviceRect::new(part.left, common.bottom, part.right, part.bottom),
                DeviceRect::new(part.left, common.top, common.left, common.bottom),
                DeviceRect::new(common.right, common.top, part.right, common.bottom),
            ];
            next.extend(bands.into_iter().filter(|band| !band.is_empty()));
        }
        parts = next;
    }
    list.extend(parts);
}

fn area(rect: DeviceRect) -> i64 {
    i64::from(rect.width()) * i64::from(rect.height())
}

/// More owed rectangles than this are gathered whatever it costs: the damage
/// set would join them itself, into boxes that overlap and grow.
const OWED_LIMIT: usize = 6;

/// `rects` as fewer rectangles that hold every pixel they held, and overlap
/// nowhere. Two are gathered into the box around them while that adds at
/// most `allow` pixels; the damage set holds a handful, and joins what
/// overlaps into one box, so many thin strips handed over as they are end up
/// as one box around all of them.
fn gathered(mut rects: Vec<DeviceRect>, allow: i64) -> Vec<DeviceRect> {
    let around = |a: DeviceRect, b: DeviceRect| {
        DeviceRect::new(
            a.left.min(b.left),
            a.top.min(b.top),
            a.right.max(b.right),
            a.bottom.max(b.bottom),
        )
    };
    loop {
        let mut best: Option<(i64, usize, usize)> = None;
        for a in 0..rects.len() {
            for b in a + 1..rects.len() {
                let grows = area(around(rects[a], rects[b])) - area(rects[a]) - area(rects[b]);
                if best.is_none_or(|(least, _, _)| grows < least) {
                    best = Some((grows, a, b));
                }
            }
        }
        match best {
            Some((grows, a, b)) if grows <= allow || rects.len() > OWED_LIMIT => {
                let other = rects.swap_remove(b);
                rects[a] = around(rects[a], other);
            }
            _ => break,
        }
    }
    // Largest first, each cut down to what the ones before it leave.
    rects.sort_by_key(|rect| std::cmp::Reverse(area(*rect)));
    let mut out = Vec::new();
    for rect in rects {
        add_disjoint(&mut out, rect);
    }
    out
}

fn to_window(rect: DeviceRect, scale: f32) -> Rect {
    Rect::new(
        rect.left as f32 / scale,
        rect.top as f32 / scale,
        rect.width() as f32 / scale,
        rect.height() as f32 / scale,
    )
}

fn whole_pixels(value: f32) -> Option<i32> {
    let rounded = value.round();
    ((value - rounded).abs() <= 1.0 / 512.0 && rounded.abs() < 1.0e6).then_some(rounded as i32)
}

impl Runtime {
    /// `node` or its ancestor with the raw id `wanted`, if there is one.
    fn self_or_ancestor(&self, wanted: u64, node: WidgetId) -> Option<WidgetId> {
        let arena = self.arena.borrow();
        let mut current = Some(node);
        let mut hops = 0u32;
        while let Some(id) = current {
            if id.raw().get() == wanted {
                return Some(id);
            }
            hops += 1;
            if hops > 4096 {
                return None;
            }
            current = arena.parent_of(id);
        }
        None
    }

    /// Whether `ancestor` is `node` or one of its ancestors.
    fn is_self_or_ancestor(&self, ancestor: u64, node: WidgetId) -> bool {
        self.self_or_ancestor(ancestor, node).is_some()
    }

    /// The device clip a viewport's content has, from published geometry
    /// alone. `None` when it is not a whole-pixel rectangle.
    fn expected_scroll_clip(&self, id: WidgetId) -> Option<DeviceRect> {
        let rect = self.bounds.get(id)?;
        let clip = {
            let arena = self.arena.borrow();
            let clip = crate::paint::scroll_clip(&arena, id, rect).unwrap_or_else(|rect| rect);
            match arena.mapping_for(id, rect).clip {
                Some(own) if own.corner_radius > 0.0 => return None,
                Some(own) => clip.intersection(own.band)?,
                None => clip,
            }
        };
        let window = self.last_painted_window_ink(id, clip);
        let scale = self.scale_factor();
        let edges = [
            window.origin.x * scale,
            window.origin.y * scale,
            (window.origin.x + window.size.width) * scale,
            (window.origin.y + window.size.height) * scale,
        ];
        let rect = DeviceRect::new(
            whole_pixels(edges[0])?,
            whole_pixels(edges[1])?,
            whole_pixels(edges[2])?,
            whole_pixels(edges[3])?,
        );
        (!rect.is_empty()).then_some(rect)
    }

    /// The device rectangles a viewport's shown scrollbars run in.
    fn scrollbar_strips(&self, id: WidgetId) -> Vec<DeviceRect> {
        let Some(rect) = self.bounds.get(id) else {
            return Vec::new();
        };
        let tracks: Vec<CommittedRect> = {
            let arena = self.arena.borrow();
            let Some(viewport) = arena.scroll_viewport_for(id) else {
                return Vec::new();
            };
            let Some(bar) = viewport.bar() else {
                return Vec::new();
            };
            let direction = self.direction.peek();
            bar.bars(
                direction,
                viewport.horizontal_runs(direction),
                viewport.committed_body(rect),
                viewport.axes,
                &viewport.controller,
            )
            .into_iter()
            .flatten()
            .map(|bar| bar.track)
            .collect()
        };
        let scale = self.scale_factor();
        tracks
            .into_iter()
            .map(|track| {
                let window = self.last_painted_window_ink(id, track);
                DeviceRect::new(
                    (window.origin.x * scale).floor() as i32 - 1,
                    (window.origin.y * scale).floor() as i32 - 1,
                    ((window.origin.x + window.size.width) * scale).ceil() as i32 + 1,
                    ((window.origin.y + window.size.height) * scale).ceil() as i32 + 1,
                )
            })
            .collect()
    }

    /// Where a band's declared clip sits in the window, as bits.
    fn band_anchor(&self, owner: WidgetId, clip: CommittedRect) -> [u32; 4] {
        let window = self.last_painted_window_ink(owner, clip);
        [
            window.origin.x.to_bits(),
            window.origin.y.to_bits(),
            window.size.width.to_bits(),
            window.size.height.to_bits(),
        ]
    }

    /// Bring the dirty bits in line with every current scroll offset, before
    /// this frame's damage is computed. Everything that scrolled is marked
    /// for a whole repaint, except what may instead have its pixels moved:
    /// one viewport, or the bands of one self-painting node. Those are
    /// returned, unmarked, for [`Self::apply_scroll_shifts`] to settle once
    /// the frame's other damage is known.
    pub(super) fn scroll_shift_candidates(&self, may_move: bool) -> Vec<Scrolled> {
        let (current, scoped) = {
            let arena = self.arena.borrow();
            (arena.mappings.scrolled(), arena.scoped_scrolls())
        };
        let mut state = self.scroll_shift.borrow_mut();
        state.damage.clear();
        state.owed.clear();
        state.owes_frame = false;
        let mut scrolled: Vec<Scrolled> = Vec::new();
        for &(id, offset) in &current {
            match state.painted.get(&id.raw().get()) {
                Some(&shown) if shown == offset => {}
                // The content moves against the offset.
                Some(&shown) => scrolled.push(Scrolled {
                    key: id.raw().get(),
                    owner: id,
                    band: None,
                    by: (shown.0 - offset.0, shown.1 - offset.1),
                }),
                // Never painted at any offset: its first paint is a whole one.
                None => {}
            }
        }
        let mut live: HashSet<u64> = current.iter().map(|(id, _)| id.raw().get()).collect();
        // Nodes whose offset moved with no band to account for it.
        let mut whole: Vec<WidgetId> = Vec::new();
        // Nodes whose offset changed by less than the pixels can show.
        let mut nudged: Vec<WidgetId> = Vec::new();
        let scale = self.scale_factor();
        for (id, entry) in &scoped {
            // Only a band snaps its content to the pixels. An offset no band
            // accounts for places its content exactly, so any change of it
            // shows.
            let unaccounted = (0..entry.sources.len()).any(|at| {
                entry.sources[at].0.peek() != entry.sources[at].1
                    && !entry.bands.iter().any(|band| band.source == at)
            });
            let changed = entry
                .sources
                .iter()
                .any(|(source, seen)| source.peek() != *seen);
            let mut shown = Vec::new();
            let mut own = Vec::new();
            for band in &entry.bands {
                live.insert(band.key(*id));
                let now = crate::arena::ScrollBand::placed(
                    band.motion,
                    entry.sources[band.source].0.peek(),
                    scale,
                );
                if now != band.shown {
                    shown.push((band.index, now));
                    own.push(Scrolled {
                        key: band.key(*id),
                        owner: *id,
                        band: Some(band.clip),
                        by: (
                            (now.0 - band.shown.0) as f32 / scale,
                            (now.1 - band.shown.1) as f32 / scale,
                        ),
                    });
                }
            }
            if unaccounted {
                whole.push(*id);
            } else if own.is_empty() && changed {
                nudged.push(*id);
            } else {
                scrolled.extend(own);
            }
            // Moved or repainted, the window shows these offsets after this
            // frame.
            self.arena.borrow().scoped_scroll_seen(*id, &shown);
        }
        let mut candidates = Vec::new();
        if may_move
            && let Some(first) = scrolled.first()
            && scrolled.iter().all(|other| other.owner == first.owner)
            && (first.band.is_some() || scrolled.len() == 1)
        {
            let mut dirty = false;
            self.arena
                .borrow()
                .with_dirty_bits(first.owner, |bits| dirty = bits.paint_dirty());
            if !dirty
                && scrolled
                    .iter()
                    .all(|one| state.observed.contains_key(&one.key))
            {
                candidates = scrolled.clone();
            }
        }
        if candidates.is_empty() {
            whole.extend(scrolled.iter().map(|one| one.owner));
        }
        // No band moved, but a scrollbar's thumb follows the offset itself
        // and leaves its repaint to the scroll: its strips are owed.
        for id in nudged {
            if whole.contains(&id) {
                continue;
            }
            // Two bars' strips meet in a corner; the damage set would join
            // rectangles that overlap into the box around both.
            let strips = gathered(self.scrollbar_strips(id), 0);
            state
                .damage
                .extend(strips.into_iter().map(|strip| to_window(strip, scale)));
        }
        for id in whole {
            self.arena
                .borrow()
                .with_dirty_bits(id, |bits| bits.mark_paint());
        }
        state.painted = current
            .iter()
            .map(|&(id, offset)| (id.raw().get(), offset))
            .collect();
        state.observed.retain(|key, _| live.contains(key));
        candidates
    }

    /// Move the candidates' pixels, given the damage `others` every other
    /// source asked for this frame. `None` means the frame does not rest on
    /// a move: the node is now marked for a whole repaint, which also covers
    /// any band already moved, so the caller computes the damage again.
    pub(super) fn apply_scroll_shifts(
        &self,
        painter: &mut dyn Painter,
        candidates: &[Scrolled],
        others: &DamageSet,
    ) -> Option<Vec<AppliedShift>> {
        let mut applied = Vec::new();
        {
            let mut state = self.scroll_shift.borrow_mut();
            for &one in candidates {
                let worthwhile = state.observed.get(&one.key).is_some_and(|record| {
                    // Moving pixels the frame repaints anyway is wasted work.
                    let clip = to_window(record.clip, self.scale_factor());
                    let repainted: f32 = others
                        .rects()
                        .filter_map(|rect| rect.intersection(clip))
                        .map(|rect| rect.size.width * rect.size.height)
                        .sum();
                    !others.is_full_repaint()
                        && repainted * 4.0 <= clip.size.width * clip.size.height
                });
                let shift = if worthwhile {
                    self.try_scroll_shift(painter, &mut state, one)
                } else {
                    None
                };
                match shift {
                    Some(shift) => applied.push(shift),
                    None => {
                        applied.clear();
                        break;
                    }
                }
            }
        }
        {
            // The damage set holds a handful of rectangles and joins more
            // into bounding boxes, so strips of neighbouring bands that make
            // one rectangle go in as one.
            let mut state = self.scroll_shift.borrow_mut();
            let mut owed = std::mem::take(&mut state.owed);
            // A scrollbar leaves its repaint on an offset change to the
            // move. Each moved band repaints the part of the bar that runs
            // inside it; the rest of the bar, over bands that stayed and
            // beside them, is owed here.
            if let Some(first) = candidates.first().filter(|one| one.band.is_some())
                && !applied.is_empty()
            {
                let mut outside: Vec<DeviceRect> = applied.iter().map(|shift| shift.clip).collect();
                let moved = outside.len();
                for strip in self.scrollbar_strips(first.owner) {
                    add_disjoint(&mut outside, strip);
                }
                for rect in outside.split_off(moved) {
                    add_disjoint(&mut owed, rect);
                }
            }
            let moved: i64 = applied.iter().map(|shift| area(shift.clip)).sum();
            let owed = gathered(owed, moved / 8);
            let scale = self.scale_factor();
            state
                .damage
                .extend(owed.into_iter().map(|rect| to_window(rect, scale)));
        }
        if applied.is_empty() {
            for one in candidates {
                self.arena
                    .borrow()
                    .with_dirty_bits(one.owner, |bits| bits.mark_paint());
            }
            return None;
        }
        Some(applied)
    }

    fn try_scroll_shift(
        &self,
        painter: &mut dyn Painter,
        state: &mut ScrollShift,
        Scrolled {
            key,
            owner: id,
            band,
            by,
        }: Scrolled,
    ) -> Option<AppliedShift> {
        let observed = state.observed.get(&key)?;
        let clip = observed.clip;
        let in_place = match band {
            None => self.expected_scroll_clip(id) == Some(clip),
            Some(band) => observed.anchor == Some(self.band_anchor(id, band)),
        };
        if !in_place {
            return None;
        }
        let scale = self.scale_factor();
        let dx = whole_pixels(by.0 * scale)?;
        let dy = whole_pixels(by.1 * scale)?;
        if (dx == 0 && dy == 0) || dx.abs() >= clip.width() || dy.abs() >= clip.height() {
            return None;
        }
        // The strips the move leaves without content: one full-width band
        // and one full-height band of what is left beside it.
        let rows = if dy > 0 {
            (clip.top, clip.top + dy)
        } else {
            (clip.bottom + dy, clip.bottom)
        };
        let kept_rows = if dy > 0 {
            (rows.1, clip.bottom)
        } else {
            (clip.top, rows.0)
        };
        let columns = if dx > 0 {
            (clip.left, clip.left + dx)
        } else {
            (clip.right + dx, clip.right)
        };
        let kept_columns = if dx > 0 {
            (columns.1, clip.right)
        } else {
            (clip.left, columns.0)
        };
        let mut owed: Vec<DeviceRect> = vec![
            DeviceRect::new(clip.left, rows.0, clip.right, rows.1),
            DeviceRect::new(columns.0, kept_rows.0, columns.1, kept_rows.1),
        ];
        // The damage set merges rectangles that overlap into their bounding
        // box, so everything else is cut down to the kept area first.
        let kept = DeviceRect::new(kept_columns.0, kept_rows.0, kept_columns.1, kept_rows.1);
        // Ink that stays put: repaint it where it is and where the move
        // carried its old pixels.
        let mut still: Vec<DeviceRect> = Vec::new();
        for &pinned in &observed.pinned {
            still.push(pinned);
            still.push(pinned.translated(dx, dy));
        }
        // The scrollbar's thumb moves to a place of its own; repaint the
        // strips it runs in.
        for strip in self.scrollbar_strips(id) {
            still.push(strip);
            still.push(strip.translated(dx, dy));
        }
        let mut merged: Vec<DeviceRect> = Vec::new();
        for rect in still {
            if let Some(rect) = rect.intersection(kept) {
                add_pinned(&mut merged, rect);
            }
        }
        owed.retain(|rect| !rect.is_empty());
        for rect in merged {
            add_disjoint(&mut owed, rect);
        }
        // A step along both axes cuts the bars' strips into many pieces.
        // The damage set holds a handful and joins more into large boxes, so
        // they are gathered here; if what is left to repaint is most of the
        // clip, the plain repaint is cheaper.
        let whole = area(clip);
        let owed = gathered(owed, whole / 16);
        let repainted: i64 = owed.iter().map(|rect| area(*rect)).sum();
        if repainted * 2 > whole {
            return None;
        }
        if !openapp_paint::__private::shift_pixels(painter, clip, dx, dy) {
            return None;
        }
        state.owed.extend(owed);
        // Whatever sits inside the moved clip moved with it; a record taken
        // at its old place no longer describes it.
        state
            .observed
            .retain(|other, record| *other == key || record.clip.intersection(clip).is_none());
        Some(AppliedShift { clip, dx, dy })
    }

    /// Finish a frame's damage after its moves. `set` is the damage every
    /// other source asked for. Where it names ink by window position inside
    /// a moved clip, that ink is now somewhere else too, so both places are
    /// repainted; then the moves' own strips are added.
    pub(super) fn follow_scroll_shifts(
        &self,
        set: DamageSet,
        shifts: &[AppliedShift],
    ) -> DamageSet {
        if set.is_full_repaint() {
            return set;
        }
        let scale = self.scale_factor();
        let mut out = set.clone();
        for shift in shifts {
            let clip = to_window(shift.clip, scale);
            let (dx, dy) = (shift.dx as f32 / scale, shift.dy as f32 / scale);
            for rect in set.rects() {
                let Some(inside) = rect.intersection(clip) else {
                    continue;
                };
                let carried = Rect::new(
                    inside.origin.x + dx,
                    inside.origin.y + dy,
                    inside.size.width,
                    inside.size.height,
                );
                if let Some(carried) = carried.intersection(clip) {
                    out.add(carried);
                }
            }
        }
        for rect in self.scroll_shift.borrow().damage() {
            out.add(*rect);
        }
        out
    }

    /// Fold one frame's ink log into the per-viewport records. `covered`
    /// answers whether this frame repainted every pixel of a device rect.
    pub(super) fn observe_ink(&self, log: &[InkEvent], covered: &dyn Fn(DeviceRect) -> bool) {
        // Each viewport's content range in the log.
        let mut ranges: HashMap<u64, (usize, usize, Option<DeviceRect>)> = HashMap::new();
        let mut repeated: HashSet<u64> = HashSet::new();
        let mut open: Vec<(u64, usize, Option<DeviceRect>)> = Vec::new();
        let mut pinned_spans: Vec<(usize, usize)> = Vec::new();
        let mut pinned_open: Vec<usize> = Vec::new();
        for (at, event) in log.iter().enumerate() {
            match *event {
                InkEvent::ScopeBegin { key, clip } => open.push((key, at, clip)),
                InkEvent::ScopeEnd => {
                    if let Some((key, begin, clip)) = open.pop()
                        && ranges.insert(key, (begin, at, clip)).is_some()
                    {
                        repeated.insert(key);
                    }
                }
                InkEvent::Pinned(true) => pinned_open.push(at),
                InkEvent::Pinned(false) => {
                    if let Some(begin) = pinned_open.pop() {
                        pinned_spans.push((begin, at));
                    }
                }
                _ => {}
            }
        }
        let unbalanced = !open.is_empty() || !pinned_open.is_empty();
        let viewports: Vec<(WidgetId, u64, Option<CommittedRect>)> = {
            let arena = self.arena.borrow();
            let mut all: Vec<_> = arena
                .mappings
                .scrolled()
                .into_iter()
                .map(|(id, _)| (id, id.raw().get(), None))
                .collect();
            for (id, entry) in arena.scoped_scrolls() {
                all.extend(
                    entry
                        .bands
                        .iter()
                        .map(|band| (id, band.key(id), Some(band.clip))),
                );
            }
            all
        };
        let mut state = self.scroll_shift.borrow_mut();
        for (id, key, band) in viewports {
            if unbalanced || repeated.contains(&key) {
                state.observed.remove(&key);
                continue;
            }
            let range = ranges.get(&key).copied();
            let clip = match (range, state.observed.get(&key)) {
                (Some((_, _, Some(clip))), _) => clip,
                // Painted, but not as a movable clip.
                (Some((_, _, None)), _) => {
                    state.observed.remove(&key);
                    continue;
                }
                (None, Some(record)) => record.clip,
                (None, None) => continue,
            };
            if let Some(record) = state.observed.get(&key)
                && record.clip != clip
            {
                state.observed.remove(&key);
            }
            let (begin, end) = range.map_or((usize::MAX, usize::MAX), |(b, e, _)| (b, e));
            // Content that stays put inside the viewport is not handled.
            if pinned_spans.iter().any(|&(b, e)| b > begin && e < end) {
                state.observed.remove(&key);
                continue;
            }
            let mut pending: Vec<(u64, InkPhase, DeviceRect)> = Vec::new();
            let mut cover: Option<u64> = None;
            let mut bodies: HashSet<u64> = HashSet::new();
            for (at, event) in log.iter().enumerate() {
                if at > begin && at < end {
                    continue;
                }
                match *event {
                    InkEvent::Dispatch {
                        owner,
                        phase: InkPhase::Body,
                    } => {
                        bodies.insert(owner);
                    }
                    InkEvent::Op {
                        owner,
                        phase,
                        outer,
                        hole,
                        cover: covers,
                    } => {
                        let Some(touched) = outer.intersection(clip) else {
                            continue;
                        };
                        if hole.is_some_and(|hole| hole.contains(clip)) {
                            continue;
                        }
                        let before_content = range.is_none() || at < begin;
                        if before_content
                            && owner != 0
                            && phase == InkPhase::Body
                            && covers.is_some_and(|covers| covers.contains(clip))
                            && self.is_self_or_ancestor(owner, id)
                        {
                            // One opaque colour under the whole clip hides
                            // everything painted before it.
                            cover = Some(owner);
                            pending.clear();
                        } else {
                            pending.push((owner, phase, touched));
                        }
                    }
                    _ => {}
                }
            }
            let whole = range.is_some() && covered(clip);
            if whole {
                let mut pinned = Vec::new();
                for (_, _, rect) in pending {
                    add_pinned(&mut pinned, rect);
                }
                if pinned.len() > PINNED_LIMIT {
                    state.observed.remove(&key);
                } else {
                    state.observed.insert(
                        key,
                        Observed {
                            clip,
                            cover,
                            pinned,
                            anchor: band.map(|band| self.band_anchor(id, band)),
                        },
                    );
                }
                continue;
            }
            let Some(record) = state.observed.get_mut(&key) else {
                continue;
            };
            // A partial frame. The recorded cover still hides the bodies of
            // its own ancestors unless it was itself repainted without
            // covering the clip.
            if let Some(known) = record.cover {
                if bodies.contains(&known) && cover != Some(known) {
                    state.observed.remove(&key);
                    continue;
                }
                // The cover is the viewport or one of its ancestors.
                let Some(cover_id) = self.self_or_ancestor(known, id) else {
                    state.observed.remove(&key);
                    continue;
                };
                pending.retain(|&(owner, phase, _)| {
                    !(owner != 0
                        && owner != known
                        && phase == InkPhase::Body
                        && self.is_self_or_ancestor(owner, cover_id))
                });
            }
            // Where this frame repainted every pixel of a remembered
            // rectangle, what it holds now is what this frame drew there:
            // the scrolled content, and the ink `pending` names.
            record.pinned.retain(|have| !covered(*have));
            for (_, _, rect) in pending {
                add_pinned(&mut record.pinned, rect);
            }
            if record.pinned.len() > PINNED_LIMIT {
                state.observed.remove(&key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(l: i32, t: i32, r: i32, b: i32) -> DeviceRect {
        DeviceRect::new(l, t, r, b)
    }

    /// Whether some rectangle of `rects` holds the pixel.
    fn holds(rects: &[DeviceRect], x: i32, y: i32) -> bool {
        rects
            .iter()
            .any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    }

    #[test]
    fn gathered_strips_keep_every_pixel_and_overlap_nowhere() {
        // What a vertical step of a sheet owes: the bottom strip of three
        // bands side by side, a scrollbar's track down the side in pieces,
        // its copy above the strip, and a rule's column.
        let owed = vec![
            rect(110, 1328, 530, 1408),
            rect(110, 1303, 530, 1328),
            rect(530, 1328, 2068, 1408),
            rect(2043, 652, 2068, 1328),
            rect(530, 1303, 2043, 1328),
            rect(0, 1328, 110, 1408),
            rect(108, 652, 110, 1328),
            rect(2043, 383, 2069, 652),
            rect(2068, 652, 2069, 1385),
            rect(109, 1408, 2045, 1409),
        ];
        let before: i64 = {
            let mut disjoint = Vec::new();
            for r in &owed {
                add_disjoint(&mut disjoint, *r);
            }
            disjoint.iter().map(|r| area(*r)).sum()
        };
        let out = gathered(owed.clone(), 200_000);
        assert!(out.len() <= OWED_LIMIT, "{} rectangles", out.len());
        for (i, a) in out.iter().enumerate() {
            for b in &out[i + 1..] {
                assert!(a.intersection(*b).is_none(), "{a:?} overlaps {b:?}");
            }
        }
        for r in &owed {
            for (x, y) in [(r.left, r.top), (r.right - 1, r.bottom - 1)] {
                assert!(holds(&out, x, y), "lost a pixel of {r:?}");
            }
        }
        let after: i64 = out.iter().map(|r| area(*r)).sum();
        assert!(after >= before);
        assert!(
            after < before * 2,
            "thin strips grew into {after} pixels from {before}"
        );
    }

    #[test]
    fn strips_far_apart_are_not_gathered_into_the_box_around_them() {
        let owed = vec![rect(0, 0, 1000, 40), rect(0, 960, 1000, 1000)];
        assert_eq!(gathered(owed.clone(), 50_000).len(), 2);
        // Past the limit they are, whatever it costs.
        let many: Vec<DeviceRect> = (0..12)
            .map(|i| rect(0, i * 100, 10, i * 100 + 10))
            .collect();
        assert!(gathered(many, 0).len() <= OWED_LIMIT);
    }
}
