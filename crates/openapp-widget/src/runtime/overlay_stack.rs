//! A single opening-order owner for dialogs and popups. Typed views are
//! projections into that owner, never separately ordered collections.
use super::{DialogStackEntry, PopupStackEntry};
use openapp_geo::WidgetId;
use std::{
    cell::{Ref, RefCell, RefMut},
    marker::PhantomData,
};

pub(super) enum Entry {
    Dialog(DialogStackEntry),
    Popup(PopupStackEntry),
}
impl Entry {
    pub(super) fn id(&self) -> WidgetId {
        match self {
            Self::Dialog(e) => e.id.widget_id(),
            Self::Popup(e) => e.id.widget_id(),
        }
    }
    pub(super) fn is_popup(&self) -> bool {
        matches!(self, Self::Popup(_))
    }
}
pub(super) trait Member: Sized {
    fn get(entry: &Entry) -> Option<&Self>;
    fn get_mut(entry: &mut Entry) -> Option<&mut Self>;
    fn wrap(self) -> Entry;
    fn take(entry: Entry) -> Self;
}
macro_rules! member {
    ($ty:ty, $variant:ident) => {
        impl Member for $ty {
            fn get(entry: &Entry) -> Option<&Self> {
                if let Entry::$variant(e) = entry {
                    Some(e)
                } else {
                    None
                }
            }
            fn get_mut(entry: &mut Entry) -> Option<&mut Self> {
                if let Entry::$variant(e) = entry {
                    Some(e)
                } else {
                    None
                }
            }
            fn wrap(self) -> Entry {
                Entry::$variant(self)
            }
            fn take(entry: Entry) -> Self {
                if let Entry::$variant(e) = entry {
                    e
                } else {
                    unreachable!("typed overlay projection")
                }
            }
        }
    };
}
member!(DialogStackEntry, Dialog);
member!(PopupStackEntry, Popup);
#[derive(Default)]
pub(super) struct OverlayStack(RefCell<Vec<Entry>>);
impl OverlayStack {
    pub(super) fn view<T: Member>(&self) -> View<'_, T> {
        View {
            entries: self.0.borrow(),
            kind: PhantomData,
        }
    }
    pub(super) fn view_mut<T: Member>(&self) -> ViewMut<'_, T> {
        ViewMut {
            entries: self.0.borrow_mut(),
            kind: PhantomData,
        }
    }
    pub(super) fn order(&self) -> Vec<WidgetId> {
        self.0.borrow().iter().map(Entry::id).collect()
    }
    pub(super) fn topmost(&self, eligible: impl Fn(&Entry) -> bool) -> Option<(WidgetId, bool)> {
        self.0
            .borrow()
            .iter()
            .rev()
            .find(|e| eligible(e))
            .map(|e| (e.id(), e.is_popup()))
    }
}
pub(super) struct View<'a, T> {
    entries: Ref<'a, Vec<Entry>>,
    kind: PhantomData<T>,
}
impl<T: Member> View<'_, T> {
    pub(super) fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.entries.iter().filter_map(T::get)
    }
    pub(super) fn last(&self) -> Option<&T> {
        self.iter().next_back()
    }
    pub(super) fn len(&self) -> usize {
        self.iter().count()
    }
    pub(super) fn is_empty(&self) -> bool {
        self.last().is_none()
    }
}
pub(super) struct ViewMut<'a, T> {
    entries: RefMut<'a, Vec<Entry>>,
    kind: PhantomData<T>,
}
impl<T: Member> ViewMut<'_, T> {
    pub(super) fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.entries.iter().filter_map(T::get)
    }
    pub(super) fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        self.entries.iter_mut().filter_map(T::get_mut)
    }
    pub(super) fn last(&self) -> Option<&T> {
        self.iter().next_back()
    }
    pub(super) fn last_mut(&mut self) -> Option<&mut T> {
        self.iter_mut().next_back()
    }
    pub(super) fn push(&mut self, entry: T) {
        self.entries.push(entry.wrap());
    }
    pub(super) fn pop(&mut self) -> Option<T> {
        let i = self.entries.iter().rposition(|e| T::get(e).is_some())?;
        Some(T::take(self.entries.remove(i)))
    }
    pub(super) fn remove(&mut self, index: usize) -> T {
        let i = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| T::get(e).is_some())
            .nth(index)
            .expect("overlay index")
            .0;
        T::take(self.entries.remove(i))
    }
}
