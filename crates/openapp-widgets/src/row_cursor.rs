//! One navigation controller bound to a collection's authoritative selection.
//! Keys can be row indices or stable model identities; traversal uses live positions.
//!
//! A collection's cursor DROPS a vanished key (see
//! [`RowCursor::dropping_vanished`]): the selection is keyed by the model, so
//! a key the model no longer has is simply not selected — the cursor never
//! retargets it onto another row. The next arrow resumes from the row nearest
//! to where the vanished key last stood. A picker's highlight (a position in
//! a short option list) keeps the clamp: its cursor is not a selection.
use openapp_geo::Orientation;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(crate) enum RowStep {
    Previous,
    Next,
    PagePrevious,
    PageNext,
    First,
    Last,
}
impl RowStep {
    pub(crate) fn for_key(key: &Key, modifiers: Modifiers, searchable: bool) -> Option<Self> {
        let platform = crate::editor::caret_edit::nav_platform();
        if searchable && !modifiers.shift && modifiers.is_accelerator_chord(platform) {
            return match (platform.accelerator_is_command(), key) {
                (true, Key::ArrowUp) | (false, Key::Home) => Some(Self::First),
                (true, Key::ArrowDown) | (false, Key::End) => Some(Self::Last),
                _ => None,
            };
        }
        if searchable && modifiers != Modifiers::NONE {
            return None;
        }
        match key {
            Key::PageUp => Some(Self::PagePrevious),
            Key::PageDown => Some(Self::PageNext),
            Key::Home | Key::End if searchable || modifiers != Modifiers::NONE => None,
            _ => Self::for_axis_key(key, Orientation::Vertical),
        }
    }
    /// The one declared-axis arrow/endpoint table. Callers mirror horizontal
    /// keys through LayoutDirection before this map; activation is separate.
    pub(crate) fn for_axis_key(key: &Key, axis: Orientation) -> Option<Self> {
        match (axis, key) {
            (Orientation::Horizontal, Key::ArrowLeft) | (Orientation::Vertical, Key::ArrowUp) => {
                Some(Self::Previous)
            }
            (Orientation::Horizontal, Key::ArrowRight)
            | (Orientation::Vertical, Key::ArrowDown) => Some(Self::Next),
            (_, Key::Home) => Some(Self::First),
            (_, Key::End) => Some(Self::Last),
            _ => None,
        }
    }
}

pub(crate) trait RowSource<K: Clone + Eq> {
    fn len(&self) -> usize;
    fn key_at(&self, index: usize) -> Option<K>;
    fn index_of(&self, key: &K) -> Option<usize> {
        (0..self.len()).find(|&index| self.key_at(index).as_ref() == Some(key))
    }
}
pub(crate) struct IndexRows(pub usize);
impl RowSource<usize> for IndexRows {
    fn len(&self) -> usize {
        self.0
    }
    fn key_at(&self, index: usize) -> Option<usize> {
        (index < self.0).then_some(index)
    }
    fn index_of(&self, key: &usize) -> Option<usize> {
        self.key_at(*key)
    }
}
impl<K: Clone + Eq> RowSource<K> for [K] {
    fn len(&self) -> usize {
        <[K]>::len(self)
    }
    fn key_at(&self, index: usize) -> Option<K> {
        self.get(index).cloned()
    }
}

/// A direct signal binding, not a second writable copy or deferred derived cache.
/// The reader tracks during preparation and reads the latest value during input.
/// Stored bindings are static; a scoped binding may borrow the host and call
/// its ordinary selection writer, preserving the writer's gates and effects.
#[derive(Clone)]
pub(crate) struct RowCursor<'a, K: Clone + Eq + 'static> {
    current: Rc<dyn Fn(bool) -> Option<K> + 'a>,
    publish: Rc<dyn Fn(Option<K>) + 'a>,
    wrap: bool,
    previous_from_none: bool,
    /// `Some` for a collection's cursor ([`Self::dropping_vanished`]): the
    /// last live position of the current key, where the next arrow resumes
    /// once the key vanished.
    last_position: Option<Rc<Cell<Option<usize>>>>,
}
impl<'a, K: Clone + Eq + 'static> RowCursor<'a, K> {
    pub(crate) fn bind(
        current: impl Fn(bool) -> Option<K> + 'a,
        publish: impl Fn(Option<K>) + 'a,
        wrap: bool,
    ) -> Self {
        Self {
            current: Rc::new(current),
            publish: Rc::new(publish),
            wrap,
            previous_from_none: true,
            last_position: None,
        }
    }
    /// A collection's cursor: a vanished key is dropped, never retargeted
    /// (see the module docs).
    pub(crate) fn dropping_vanished(mut self) -> Self {
        self.last_position = Some(Rc::new(Cell::new(None)));
        self
    }
    /// The live position of `current`, remembered for a collection's cursor.
    fn locate<R: RowSource<K> + ?Sized>(&self, current: Option<&K>, rows: &R) -> Option<usize> {
        let position = current.and_then(|key| rows.index_of(key));
        if let (Some(last), Some(position)) = (&self.last_position, position) {
            last.set(Some(position));
        }
        position
    }
    pub(crate) fn from_signal(current: Signal<Option<K>>, wrap: bool) -> Self {
        let read = current.clone();
        Self::bind(
            move |tracked| if tracked { read.get() } else { read.peek() },
            move |next| {
                current.set_if_changed(next);
            },
            wrap,
        )
    }
    pub(crate) fn with_wrap(&self, wrap: bool) -> Self {
        Self {
            wrap,
            ..self.clone()
        }
    }
    /// Reuse navigation's current/vanished-key policy with a host's ordinary
    /// modifier-aware selection writer. No additional cursor state is created.
    pub(crate) fn with_publish(&self, publish: impl Fn(Option<K>) + 'a) -> Self {
        Self {
            publish: Rc::new(publish),
            ..self.clone()
        }
    }
    /// Publish one host-computed spatial target through the same cursor owner.
    pub(crate) fn at_position<R: RowSource<K> + ?Sized>(
        &self,
        rows: &R,
        position: usize,
        mut enabled: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        let next = clamp_position(Some(position), rows.len(), |i| {
            rows.key_at(i).is_some() && enabled(i)
        });
        if let (Some(last), Some(index)) = (&self.last_position, next) {
            last.set(Some(index));
        }
        (self.publish)(next.and_then(|i| rows.key_at(i)));
        next
    }
    pub(crate) fn without_initial_previous(mut self) -> Self {
        self.previous_from_none = false;
        self
    }
    pub(crate) fn step<R: RowSource<K> + ?Sized>(
        &self,
        rows: &R,
        step: RowStep,
        page: usize,
        enabled: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        self.step_from((self.current)(false), rows, step, page, enabled)
    }
    /// Closed pickers navigate from their committed value; open pickers use highlight.
    pub(crate) fn step_from<R: RowSource<K> + ?Sized>(
        &self,
        current: Option<K>,
        rows: &R,
        step: RowStep,
        page: usize,
        mut enabled: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        let count = rows.len();
        let located = self.locate(current.as_ref(), rows);
        // A collection's vanished key: the arrow lands on the live row nearest
        // to where the key last stood (the last row when that is unknown) —
        // it does not step past it.
        let resumed = match &self.last_position {
            Some(last) if current.is_some() && located.is_none() => {
                last.get().or_else(|| count.checked_sub(1))
            }
            _ => None,
        };
        let next = if let Some(last) = resumed {
            clamp_position(Some(last), count, |index| {
                rows.key_at(index).is_some() && enabled(index)
            })
        } else if current.is_none() && !self.previous_from_none && matches!(step, RowStep::Previous)
        {
            None
        } else {
            let position = located.or_else(|| current.as_ref().and_then(|_| count.checked_sub(1)));
            step_position(position, count, step, page, self.wrap, |index| {
                rows.key_at(index).is_some() && enabled(index)
            })
        };
        // Exactly one publication through the model-specific adapter.
        (self.publish)(next.and_then(|index| rows.key_at(index)));
        next
    }
    /// Tracked reads make model/policy changes reconcile before paint.
    pub(crate) fn reconcile<R: RowSource<K> + ?Sized>(
        &self,
        rows: &R,
        prefer_first: bool,
        mut enabled: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        let current = (self.current)(true);
        let count = rows.len();
        let located = self.locate(current.as_ref(), rows);
        if current.is_some() && located.is_none() && self.last_position.is_some() {
            // A collection's vanished key is dropped by its selection, never
            // retargeted here; nothing to reconcile until the next arrow.
            return None;
        }
        let position = located
            .or_else(|| current.as_ref().and_then(|_| count.checked_sub(1)))
            .or_else(|| (prefer_first && count > 0).then_some(0));
        let next = clamp_position(position, count, |index| {
            rows.key_at(index).is_some() && enabled(index)
        });
        let key = next.and_then(|index| rows.key_at(index));
        if key != current {
            (self.publish)(key);
        }
        next
    }
}

pub(crate) fn page_size(viewport_h: f32, row_h: f32) -> usize {
    ((viewport_h.max(0.0) / row_h.max(1.0)).floor() as usize).max(1)
}
pub(crate) fn clamp_position(
    current: Option<usize>,
    count: usize,
    mut enabled: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let row = current?.min(count.checked_sub(1)?);
    (0..=row)
        .rev()
        .chain(row + 1..count)
        .find(|&index| enabled(index))
}
fn step_position(
    current: Option<usize>,
    count: usize,
    step: RowStep,
    page: usize,
    wrap: bool,
    mut enabled: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let forward = matches!(step, RowStep::Next | RowStep::PageNext | RowStep::First);
    let wrap = wrap && matches!(step, RowStep::Previous | RowStep::Next);
    let stride = if matches!(step, RowStep::PagePrevious | RowStep::PageNext) {
        page.max(1)
    } else {
        1
    };
    let start = match step {
        RowStep::First => 0,
        RowStep::Last => last,
        _ => match current.map(|index| index.min(last)) {
            None => {
                if forward {
                    0
                } else {
                    last
                }
            }
            Some(index) if wrap && forward => {
                if index == last {
                    0
                } else {
                    index + 1
                }
            }
            Some(index) if wrap => {
                if index == 0 {
                    last
                } else {
                    index - 1
                }
            }
            Some(index) if forward => index.saturating_add(stride).min(last),
            Some(index) => index.saturating_sub(stride),
        },
    };
    if wrap {
        let mut index = start;
        for _ in 0..count {
            if enabled(index) {
                return Some(index);
            }
            index = if forward {
                if index == last {
                    0
                } else {
                    index + 1
                }
            } else if index == 0 {
                last
            } else {
                index - 1
            };
        }
        None
    } else if forward {
        (start..count)
            .chain((0..start).rev())
            .find(|&index| enabled(index))
    } else {
        (0..=start)
            .rev()
            .chain(start + 1..count)
            .find(|&index| enabled(index))
    }
}

/// Recognized vertical collection navigation, decoded before a host fetches
/// its live rows. Horizontal expansion/column traversal remains host-owned.
pub(crate) struct RowNavigation(RowStep);
pub(crate) struct RowPage {
    pub(crate) viewport_height: f32,
    pub(crate) pitch: Option<f32>,
}
pub(crate) enum NavigationResult {
    Empty,
    NoTarget,
    Revealed,
}
impl NavigationResult {
    pub(crate) fn event_result(self) -> openapp_widget::EventResult {
        match self {
            Self::Empty => openapp_widget::EventResult::Ignored,
            _ => openapp_widget::EventResult::Handled,
        }
    }
}
enum NavigationStart<K> {
    Current,
    Explicit(Option<K>),
}
impl RowNavigation {
    pub(crate) fn for_key(key: &Key, modifiers: Modifiers) -> Option<Self> {
        RowStep::for_key(key, modifiers, false).map(Self)
    }
    pub(crate) fn advance<K: Clone + Eq + 'static, R: RowSource<K> + ?Sized>(
        self,
        cursor: &RowCursor<'_, K>,
        rows: &R,
        page: RowPage,
        enabled: impl FnMut(usize) -> bool,
        reveal: impl FnMut(usize),
    ) -> NavigationResult {
        self.apply(
            cursor,
            NavigationStart::Current,
            rows,
            page,
            enabled,
            reveal,
        )
    }
    pub(crate) fn advance_from<K: Clone + Eq + 'static, R: RowSource<K> + ?Sized>(
        self,
        cursor: &RowCursor<'_, K>,
        current: Option<K>,
        rows: &R,
        page: RowPage,
        enabled: impl FnMut(usize) -> bool,
        reveal: impl FnMut(usize),
    ) -> NavigationResult {
        self.apply(
            cursor,
            NavigationStart::Explicit(current),
            rows,
            page,
            enabled,
            reveal,
        )
    }
    fn apply<K: Clone + Eq + 'static, R: RowSource<K> + ?Sized>(
        self,
        cursor: &RowCursor<'_, K>,
        start: NavigationStart<K>,
        rows: &R,
        page: RowPage,
        enabled: impl FnMut(usize) -> bool,
        mut reveal: impl FnMut(usize),
    ) -> NavigationResult {
        let page = page
            .pitch
            .map_or(1, |pitch| page_size(page.viewport_height, pitch));
        let target = match start {
            NavigationStart::Current => cursor.step(rows, self.0, page, enabled),
            NavigationStart::Explicit(current) => {
                cursor.step_from(current, rows, self.0, page, enabled)
            }
        };
        if let Some(index) = target {
            reveal(index);
            return NavigationResult::Revealed;
        }
        if rows.len() == 0 {
            NavigationResult::Empty
        } else {
            NavigationResult::NoTarget
        }
    }
}

#[cfg(test)]
mod collection_navigation_tests {
    use super::*;
    #[test]
    fn navigation_publishes_once_and_reveals_only_live_targets() {
        let writes = Cell::new(0);
        let selected = Cell::new(Some(2));
        let cursor = RowCursor::bind(
            |_| selected.get(),
            |next| {
                writes.set(writes.get() + 1);
                selected.set(next);
            },
            false,
        );
        let revealed = Cell::new(None);
        let page = || RowPage {
            viewport_height: 105.0,
            pitch: Some(20.0),
        };
        let result = RowNavigation::for_key(&Key::PageDown, Modifiers::NONE)
            .unwrap()
            .advance(
                &cursor,
                &IndexRows(10),
                page(),
                |i| i != 7,
                |i| revealed.set(Some(i)),
            );
        assert!(matches!(result, NavigationResult::Revealed));
        assert_eq!(selected.get(), Some(8));
        assert_eq!(revealed.get(), Some(8));
        assert_eq!(writes.get(), 1);
        revealed.set(None);
        let result = RowNavigation::for_key(&Key::ArrowDown, Modifiers::NONE)
            .unwrap()
            .advance(
                &cursor,
                &IndexRows(10),
                page(),
                |_| false,
                |_| panic!("disabled rows cannot reveal"),
            );
        assert!(matches!(result, NavigationResult::NoTarget));
        assert_eq!(selected.get(), None);
        assert_eq!(writes.get(), 2);
        let result = RowNavigation::for_key(&Key::ArrowDown, Modifiers::NONE)
            .unwrap()
            .advance(
                &cursor,
                &IndexRows(0),
                page(),
                |_| panic!("empty rows have no enabled predicate"),
                |_| panic!("empty rows cannot reveal"),
            );
        assert!(matches!(result, NavigationResult::Empty));
        assert_eq!(selected.get(), None);
        assert_eq!(writes.get(), 3);
        assert_eq!(revealed.get(), None);
        assert!(RowNavigation::for_key(&Key::ArrowLeft, Modifiers::NONE).is_none());
        assert!(RowNavigation::for_key(&Key::Home, Modifiers::NONE.with_shift(true)).is_none());
    }
    #[test]
    fn explicit_visible_start_preserves_tree_filtering_and_one_row_fallback() {
        let selected = Cell::new(Some(99));
        let cursor = RowCursor::bind(|_| selected.get(), |next| selected.set(next), false);
        let rows = [10, 20, 30];
        let mut reveal = None;
        RowNavigation::for_key(&Key::PageDown, Modifiers::NONE)
            .unwrap()
            .advance_from(
                &cursor,
                None,
                &rows[..],
                RowPage {
                    viewport_height: 500.0,
                    pitch: None,
                },
                |_| true,
                |i| reveal = Some(i),
            );
        assert_eq!(selected.get(), Some(10));
        assert_eq!(reveal, Some(0));
    }
}
