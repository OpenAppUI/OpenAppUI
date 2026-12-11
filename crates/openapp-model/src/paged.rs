//! Atomic, bounded materialized-window paging. Transport and async ownership
//! live above this model; all collection views observe its one publisher.
use crate::{ListChange, ListModel, ModelChannels, ModelPublisher, Notifier};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    hash::Hash,
    rc::Rc,
};

/// The edge of the retained window requested by a provider.
/// Exhaustive: paging extends before or after the current window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PageSide {
    /// Earlier records, returned in ordinary display order.
    Before,
    /// Later records; also the initial and refresh request.
    #[default]
    After,
}

/// One complete response. A missing continuation means an exact end.
///
/// Built with `Page::new(items, next)` and handed to the paged model's `admit` together with the request's [`PageTicket`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Page<T, C> {
    /// Newly returned records, in server order.
    pub items: Vec<T>,
    /// Opaque next-page token; never interpreted by the framework.
    pub next: Option<C>,
    /// Opaque token for the page before this response, or its exact beginning.
    pub previous: Option<C>,
    /// Optional exact snapshot cardinality, independent of loaded length.
    pub total: Option<usize>,
}
impl<T, C> Page<T, C> {
    /// A response with an opaque next token; None means exhausted.
    pub fn new(items: Vec<T>, next: Option<C>) -> Self {
        Self {
            items,
            next,
            previous: None,
            total: None,
        }
    }
    /// Enable backward traversal from this page. Earlier responses are also
    /// returned in ordinary display order, never reversed.
    pub fn with_previous(mut self, previous: Option<C>) -> Self {
        self.previous = previous;
        self
    }

    /// Declare an exact remote snapshot total, or leave it unknown.
    pub fn with_total(mut self, total: Option<usize>) -> Self {
        self.total = total;
        self
    }
}
/// Application request snapshot. `continuation = None` requests the first page.
///
/// The paged model creates one for each load it asks the application to perform.
/// Read its fields in the loader; to make one (a test, a loader of your own),
/// use [`PageRequest::new`] and [`PageRequest::with_side`]. The struct cannot
/// be written as a literal outside this crate, so a field can be added later.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PageRequest<Q, C> {
    /// Complete filter and sort query.
    pub query: Q,
    /// Provider continuation, or first page.
    pub continuation: Option<C>,
    /// Maximum accepted page size.
    pub limit: usize,
    /// Requested edge; After with no continuation is an initial/refresh request.
    pub side: PageSide,
}
impl<Q, C> PageRequest<Q, C> {
    /// Snapshot a first/continuation request for a provider. It asks for the
    /// records after the continuation ([`PageSide::After`]); ask for earlier
    /// records with [`with_side`](Self::with_side).
    pub fn new(query: Q, continuation: Option<C>, limit: usize) -> Self {
        Self {
            query,
            continuation,
            limit,
            side: PageSide::After,
        }
    }

    /// The same request for the records on `side` of the continuation.
    pub fn with_side(mut self, side: PageSide) -> Self {
        self.side = side;
        self
    }
}
/// Retention policy for complete accepted pages.
/// Exhaustive: the policies are keep-all or an opt-in rolling window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageRetention {
    /// Stop at the configured budget, retaining all accepted records.
    #[default]
    KeepAll,
    /// Evict complete unprotected pages at the opposite edge of arrival. Cursor and
    /// duplicate history cover the retained window; providers must maintain
    /// stable snapshot identity beyond that window.
    EvictOldest,
}

/// Retention and response limits. Eviction requires explicit PageRetention.
///
/// Passed to the paged model's constructor, which applies them to every page it admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PageLimits {
    /// Maximum retained record count.
    pub max_items: usize,
    /// Maximum retained pages, also bounding continuation history.
    pub max_pages: usize,
    /// Maximum records in one response.
    pub max_page_items: usize,
    /// Maximum estimated retained weight (items and continuation tokens).
    pub max_weight: usize,
}
impl PageLimits {
    /// Configure maximum accepted records.
    pub fn max_items(mut self, count: usize) -> Self {
        self.max_items = count;
        self
    }
    /// Configure maximum retained pages and retained continuation history.
    pub fn max_pages(mut self, count: usize) -> Self {
        self.max_pages = count;
        self
    }
    /// Configure the provider request and response-size limit.
    pub fn max_page_items(mut self, count: usize) -> Self {
        self.max_page_items = count;
        self
    }
    /// Configure the item/cursor weight budget using the model's estimators.
    pub fn max_weight(mut self, weight: usize) -> Self {
        self.max_weight = weight;
        self
    }
}
impl Default for PageLimits {
    fn default() -> Self {
        Self {
            max_items: 100_000,
            max_pages: 2_000,
            max_page_items: 1_000,
            max_weight: usize::MAX,
        }
    }
}
/// A whole response was refused without changing accepted data.
///
/// `Stale` for an outdated ticket; `DuplicateKey`, `CursorCycle` and `InconsistentTotal` for a response that contradicts accepted data; `Limit` and `RetentionBlocked` for the configured [`PageLimits`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAdmissionError {
    /// The query/model changed since this request was issued.
    Stale,
    /// Duplicate record identity, within this page or earlier pages.
    DuplicateKey,
    /// A continuation repeats a previously visited token.
    CursorCycle,
    /// Exact totals contradict accepted data or each other.
    InconsistentTotal,
    /// A response or retention limit would be exceeded.
    Limit,
    /// The opposite-edge page is retained by a mounted row or an application draft.
    RetentionBlocked,
}
impl std::fmt::Display for PageAdmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Stale => "The page belongs to an older collection revision",
            Self::DuplicateKey => "The page repeats a record identity",
            Self::CursorCycle => "The page repeats a continuation token",
            Self::InconsistentTotal => "The page contradicts the declared total",
            Self::Limit => "The page exceeds a response or retention limit",
            Self::RetentionBlocked => "The opposite-edge page is protected by a live record",
        })
    }
}
impl std::error::Error for PageAdmissionError {}
/// Compact terminal result; contains no second copy of records.
///
/// Returned by a successful `admit`, for a host that reports what one page changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PageReceipt {
    /// Number of newly accepted records.
    pub added: usize,
    /// Edge extended by this response.
    pub side: PageSide,
    /// Number of records evicted by this admission.
    pub evicted: usize,
    /// Records currently retained and addressable by ListModel.
    pub retained: usize,
    /// Distinct discovered record span, including evicted records; refetches do not inflate it.
    pub loaded: usize,
    /// True when the provider returned no continuation.
    pub exhausted: bool,
}
/// Data consistency ticket. Created by the model, invalidated by every commit.
///
/// Returned by the model's `request` calls and passed back to `admit` with the response.
#[derive(Clone, Debug)]
pub struct PageTicket<C> {
    revision: u64,
    continuation: Option<C>,
    replace: bool,
    side: PageSide,
}
impl<C: Clone> PageTicket<C> {
    /// Edge this ticket extends.
    pub fn side(&self) -> PageSide {
        self.side
    }
    /// Continuation to send to the provider.
    pub fn continuation(&self) -> Option<C> {
        self.continuation.clone()
    }
}
struct StoredPage<C> {
    len: usize,
    weight: usize,
    next: Option<Rc<C>>,
    previous: Option<Rc<C>>,
    pin: Rc<()>,
}
struct Data<T, K, C> {
    items: VecDeque<(K, T)>,
    retained: VecDeque<StoredPage<C>>,
    first: i128,
    covered: std::ops::Range<i128>,
    keys: HashMap<K, i128>,
    visited: HashSet<(PageSide, Rc<C>)>,
    next: Option<Rc<C>>,
    previous: Option<Rc<C>>,
    total: Option<usize>,
    started: bool,
    bidirectional: bool,
    pages: usize,
    weight: usize,
    revision: u64,
}
impl<T, K, C> Data<T, K, C> {
    fn empty(revision: u64) -> Self {
        Self {
            items: VecDeque::new(),
            retained: VecDeque::new(),
            first: 0,
            covered: 0..0,
            keys: HashMap::new(),
            visited: HashSet::new(),
            next: None,
            previous: None,
            total: None,
            started: false,
            bidirectional: false,
            pages: 0,
            weight: 0,
            revision,
        }
    }
}
/// ListModel over accepted pages. `len` is the retained window, never a count of
/// inaccessible placeholders. Key and weight callbacks run outside data borrows.
pub struct PagedListModel<T, K, C> {
    data: RefCell<Data<T, K, C>>,
    notifier: Notifier<ListChange>,
    limits: PageLimits,
    retention: PageRetention,
    key: Rc<dyn Fn(&T) -> K>,
    item_weight: Rc<dyn Fn(&T) -> usize>,
    cursor_weight: Rc<dyn Fn(&C) -> usize>,
}
impl<T: Clone + 'static, K: Clone + Eq + Hash + 'static, C: Clone + Eq + Hash + 'static>
    PagedListModel<T, K, C>
{
    /// Construct an empty bounded collection with durable record identities.
    pub fn new(key: impl Fn(&T) -> K + 'static, limits: PageLimits) -> Self {
        Self {
            data: RefCell::new(Data::empty(0)),
            notifier: Notifier::new(),
            limits,
            retention: PageRetention::KeepAll,
            key: Rc::new(key),
            item_weight: Rc::new(|_| 1),
            cursor_weight: Rc::new(|_| 1),
        }
    }
    /// Opt into opposite-edge page eviction under the configured limits. Native rows
    /// and explicit retain_key guards protect pages; blocked admission is atomic.
    pub fn retention(mut self, policy: PageRetention) -> Self {
        self.retention = policy;
        self
    }

    /// Distinct discovered record span, including discarded records. Refetches do not inflate it.
    pub fn loaded_items(&self) -> usize {
        self.reactivity().track_content();
        let d = self.data.borrow();
        usize::try_from(d.covered.end - d.covered.start).unwrap_or(usize::MAX)
    }
    /// Number of discovered records outside the retained window at either edge.
    pub fn discarded_items(&self) -> usize {
        self.reactivity().track_content();
        let d = self.data.borrow();
        usize::try_from(d.covered.end - d.covered.start)
            .unwrap_or(usize::MAX)
            .saturating_sub(d.items.len())
    }
    /// Number of complete pages currently retained.
    pub fn retained_pages(&self) -> usize {
        self.reactivity().track_content();
        self.data.borrow().retained.len()
    }
    /// Retain a stable record identity for an application-owned edit/draft.
    /// The guard protects its whole page, never a copy of the record.
    pub fn retain_key(&self, key: &K) -> Option<crate::ItemRetention> {
        let index = self.data.borrow().keys.get(key).copied()?;
        let base = self.data.borrow().first;
        self.retain_item(usize::try_from(index.checked_sub(base)?).ok()?)
    }

    /// Estimate retained heap/byte cost. Defaults count each record/token as one.
    /// Include owned allocations in these estimates when a byte bound is needed.
    pub fn weights(
        mut self,
        item: impl Fn(&T) -> usize + 'static,
        cursor: impl Fn(&C) -> usize + 'static,
    ) -> Self {
        self.item_weight = Rc::new(item);
        self.cursor_weight = Rc::new(cursor);
        self
    }
    /// Configured response and retention limits.
    pub fn limits(&self) -> PageLimits {
        self.limits
    }
    /// Cumulative accepted pages in the current query. Reset/replacement starts again;
    /// consumers can reset demand budgets from this existing model metadata.
    pub fn accepted_pages(&self) -> usize {
        self.reactivity().track_content();
        self.data.borrow().pages
    }
    /// Exact remote total, when declared; tracks model publication.
    pub fn total(&self) -> Option<usize> {
        self.reactivity().track_content();
        self.data.borrow().total
    }
    /// True only after an accepted terminal page.
    pub fn exhausted(&self) -> bool {
        self.reactivity().track_content();
        let d = self.data.borrow();
        d.started && d.next.is_none()
    }
    /// True when the accepted retention budget has been reached.
    pub fn limited(&self) -> bool {
        self.reactivity().track_content();
        let d = self.data.borrow();
        if self.retention == PageRetention::EvictOldest {
            return self.limits.max_page_items == 0
                || self.limits.max_items == 0
                || self.limits.max_pages == 0
                || self.limits.max_weight == 0;
        }
        self.limits.max_page_items == 0
            || d.items.len() >= self.limits.max_items
            || d.pages >= self.limits.max_pages
            || d.weight >= self.limits.max_weight
    }
    /// Whether this query has advertised reverse traversal. Remains true at
    /// the beginning so native loading controls can keep their identity/focus.
    pub fn bidirectional(&self) -> bool {
        self.reactivity().track_content();
        self.data.borrow().bidirectional
    }
    /// True when no earlier page can be requested from the retained window.
    pub fn beginning(&self) -> bool {
        self.reactivity().track_content();
        let d = self.data.borrow();
        !d.started || d.previous.is_none()
    }
    /// A ticket for earlier records, when the provider supplied a reverse token.
    pub fn request_before(&self) -> Option<PageTicket<C>> {
        self.request_at(PageSide::Before, false)
    }
    /// A ticket for the next page after the retained window, or None after
    /// exhaustion or the retention limit.
    pub fn request_next(&self) -> Option<PageTicket<C>> {
        self.request_at(PageSide::After, false)
    }
    /// A ticket for the first page again, replacing the retained window on
    /// admission (a same-query refresh). Never refused by exhaustion.
    pub fn request_first(&self) -> Option<PageTicket<C>> {
        self.request_at(PageSide::After, true)
    }
    fn request_at(&self, side: PageSide, replace: bool) -> Option<PageTicket<C>> {
        if !replace
            && (self.limited()
                || match side {
                    PageSide::Before => self.beginning(),
                    PageSide::After => self.exhausted(),
                })
        {
            return None;
        }
        let (revision, next) = {
            let d = self.data.borrow();
            (
                d.revision,
                if replace {
                    None
                } else {
                    match side {
                        PageSide::Before => d.previous.clone(),
                        PageSide::After => d.next.clone(),
                    }
                },
            )
        };
        Some(PageTicket {
            revision,
            continuation: next.map(|c| c.as_ref().clone()),
            replace,
            side,
        })
    }
    /// Discard a query and invalidate outstanding tickets. Drops run unborrowed.
    ///
    /// # Panics
    /// Panics if the model exhausts its u64 commit counter.
    pub fn reset(&self) {
        let revision = self
            .data
            .borrow()
            .revision
            .checked_add(1)
            .expect("paging revision exhausted");
        let old = self.data.replace(Data::empty(revision));
        self.notifier.notify(&ListChange::Reset);
        drop(old);
    }
    /// Validate and atomically publish a whole response against its ticket.
    ///
    /// # Panics
    /// Panics if the u64 commit counter is exhausted. Identity/weight callbacks
    /// run before mutation and may propagate an application panic.
    pub fn admit(
        &self,
        ticket: &PageTicket<C>,
        page: Page<T, C>,
    ) -> Result<PageReceipt, PageAdmissionError> {
        use PageAdmissionError::*;
        let side = ticket.side;
        let mut keys = Vec::with_capacity(page.items.len());
        let mut unique = HashSet::new();
        let mut weight = 0usize;
        for item in &page.items {
            let key = (self.key)(item);
            if !unique.insert(key.clone()) {
                return Err(DuplicateKey);
            }
            keys.push(key);
            weight = weight.checked_add((self.item_weight)(item)).ok_or(Limit)?;
        }
        for c in [page.previous.as_ref(), page.next.as_ref()]
            .into_iter()
            .flatten()
        {
            weight = weight.checked_add((self.cursor_weight)(c)).ok_or(Limit)?;
        }
        let added = page.items.len();
        let next = page.next.map(Rc::new);
        let previous = page.previous.map(Rc::new);
        let (receipt, changes, old, removed_items, removed_pages, removed_keys) = {
            let mut d = self.data.borrow_mut();
            let continuation = match side {
                PageSide::Before => d.previous.as_deref(),
                PageSide::After => d.next.as_deref(),
            };
            if ticket.revision != d.revision
                || (!ticket.replace && ticket.continuation.as_ref() != continuation)
            {
                return Err(Stale);
            }
            let start = if ticket.replace { 0 } else { d.items.len() };
            let first = if ticket.replace { 0 } else { d.first };
            let arriving = if side == PageSide::Before {
                first.checked_sub(added as i128).ok_or(Limit)?
            } else {
                first + start as i128
            };
            let new_first = if side == PageSide::Before {
                arriving
            } else {
                first
            };
            let new_end = if side == PageSide::Before {
                first + start as i128
            } else {
                arriving + added as i128
            };
            let covered = if ticket.replace || !d.started {
                new_first..new_end
            } else {
                d.covered.start.min(new_first)..d.covered.end.max(new_end)
            };
            let loaded = usize::try_from(covered.end - covered.start).map_err(|_| Limit)?;
            let pages = if ticket.replace {
                1
            } else {
                d.pages.checked_add(1).ok_or(Limit)?
            };
            if added > self.limits.max_page_items
                || added > self.limits.max_items
                || weight > self.limits.max_weight
                || self.limits.max_pages == 0
            {
                return Err(Limit);
            }
            if !ticket.replace && keys.iter().any(|k| d.keys.contains_key(k)) {
                return Err(DuplicateKey);
            }
            let outgoing = match side {
                PageSide::Before => previous.as_ref(),
                PageSide::After => next.as_ref(),
            };
            if outgoing.is_some_and(|c| {
                Some(c.as_ref()) == ticket.continuation.as_ref()
                    || (!ticket.replace && d.visited.contains(&(side, c.clone())))
            }) {
                return Err(CursorCycle);
            }
            let total = page.total.or(if ticket.replace { None } else { d.total });
            let before_end = if ticket.replace || start == 0 || side == PageSide::Before {
                previous.is_none()
            } else {
                d.previous.is_none()
            };
            let after_end = if ticket.replace || start == 0 || side == PageSide::After {
                next.is_none()
            } else {
                d.next.is_none()
            };
            if total.is_some_and(|n| n < loaded || (before_end && after_end && n != loaded))
                || (!ticket.replace
                    && page.total.is_some()
                    && d.total.is_some()
                    && page.total != d.total)
            {
                return Err(InconsistentTotal);
            }
            let mut retained = start.checked_add(added).ok_or(Limit)?;
            let mut retained_weight = weight
                .checked_add(if ticket.replace { 0 } else { d.weight })
                .ok_or(Limit)?;
            let mut retained_pages = if ticket.replace {
                1
            } else {
                d.retained.len().checked_add(1).ok_or(Limit)?
            };
            let mut evict = 0;
            let mut evicted = 0;
            while retained > self.limits.max_items
                || retained_weight > self.limits.max_weight
                || retained_pages > self.limits.max_pages
            {
                if self.retention == PageRetention::KeepAll || ticket.replace {
                    return Err(Limit);
                }
                let old = match side {
                    PageSide::After => d.retained.get(evict),
                    PageSide::Before => d
                        .retained
                        .len()
                        .checked_sub(evict + 1)
                        .and_then(|i| d.retained.get(i)),
                }
                .ok_or(Limit)?;
                if Rc::strong_count(&old.pin) > 1 {
                    return Err(RetentionBlocked);
                }
                retained -= old.len;
                retained_weight -= old.weight;
                retained_pages -= 1;
                evicted += old.len;
                evict += 1;
            }
            let revision = d
                .revision
                .checked_add(1)
                .expect("paging revision exhausted");
            let old = ticket
                .replace
                .then(|| std::mem::replace(&mut *d, Data::empty(revision)));
            let mut removed_pages = Vec::with_capacity(evict);
            for _ in 0..evict {
                removed_pages.push(
                    match side {
                        PageSide::After => d.retained.pop_front(),
                        PageSide::Before => d.retained.pop_back(),
                    }
                    .unwrap(),
                );
            }
            let trim = match side {
                PageSide::After => 0..evicted,
                PageSide::Before => d.items.len() - evicted..d.items.len(),
            };
            let removed_items: Vec<_> = d.items.drain(trim).collect();
            let removed_keys: Vec<_> = removed_items
                .iter()
                .filter_map(|(k, _)| d.keys.remove_entry(k))
                .collect();
            d.first = if side == PageSide::Before {
                new_first
            } else {
                first + evicted as i128
            };
            let entries: Vec<_> = keys
                .into_iter()
                .zip(page.items)
                .enumerate()
                .map(|(i, (key, item))| {
                    d.keys.insert(key.clone(), arriving + i as i128);
                    (key, item)
                })
                .collect();
            d.bidirectional |= previous.is_some() || side == PageSide::Before;
            let stored = StoredPage {
                len: added,
                weight,
                next: next.clone(),
                previous: previous.clone(),
                pin: Rc::new(()),
            };
            match side {
                PageSide::After => {
                    d.items.extend(entries);
                    d.retained.push_back(stored);
                }
                PageSide::Before => {
                    for entry in entries.into_iter().rev() {
                        d.items.push_front(entry);
                    }
                    d.retained.push_front(stored);
                }
            }
            d.next = d.retained.back().and_then(|p| p.next.clone());
            d.previous = d.retained.front().and_then(|p| p.previous.clone());
            // Only cursor metadata is rebuilt on eviction, never record data.
            // Edge-specific history permits a reversible token in both directions.
            if evict > 0 {
                let mut visited = HashSet::new();
                for p in &d.retained {
                    if let Some(c) = &p.next {
                        visited.insert((PageSide::After, c.clone()));
                    }
                    if let Some(c) = &p.previous {
                        visited.insert((PageSide::Before, c.clone()));
                    }
                }
                d.visited = visited;
            } else {
                if let Some(c) = next {
                    d.visited.insert((PageSide::After, c));
                }
                if let Some(c) = previous {
                    d.visited.insert((PageSide::Before, c));
                }
            }
            d.covered = covered;
            d.revision = revision;
            d.total = total;
            d.started = true;
            d.pages = pages;
            d.weight = retained_weight;
            let changes = if ticket.replace || added == 0 {
                vec![ListChange::Reset]
            } else {
                let mut changes = Vec::new();
                if evicted > 0 {
                    changes.push(ListChange::Removed {
                        start: if side == PageSide::After {
                            0
                        } else {
                            start - evicted
                        },
                        len: evicted,
                    });
                }
                changes.push(ListChange::Inserted {
                    start: if side == PageSide::After {
                        start - evicted
                    } else {
                        0
                    },
                    len: added,
                });
                changes
            };
            (
                PageReceipt {
                    added,
                    side,
                    loaded,
                    retained,
                    evicted,
                    exhausted: match side {
                        PageSide::Before => d.previous.is_none(),
                        PageSide::After => d.next.is_none(),
                    },
                },
                changes,
                old,
                removed_items,
                removed_pages,
                removed_keys,
            )
        };
        self.notifier.notify_batch(&changes);
        drop((old, removed_items, removed_pages, removed_keys));
        Ok(receipt)
    }
}
impl<T: Clone + 'static, K: 'static, C: 'static> ModelPublisher for PagedListModel<T, K, C> {
    type Change = ListChange;
    fn notifier(&self) -> Notifier<ListChange> {
        self.notifier.clone()
    }
}
impl<T: Clone + 'static, K: 'static, C: 'static> ListModel for PagedListModel<T, K, C> {
    type Item = T;
    fn len_untracked(&self) -> usize {
        self.data.borrow().items.len()
    }
    fn item_untracked(&self, index: usize) -> Option<T> {
        self.data
            .borrow()
            .items
            .get(index)
            .map(|(_, item)| item.clone())
    }
    fn retain_item(&self, index: usize) -> Option<crate::ItemRetention> {
        if self.retention == PageRetention::KeepAll {
            return None;
        }
        let d = self.data.borrow();
        if index >= d.items.len() {
            return None;
        }
        let mut end = 0;
        for page in &d.retained {
            end += page.len;
            if index < end {
                return Some(crate::ItemRetention::new(page.pin.clone()));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_values_use_total_memo_equality_for_nan_payloads() {
        use openapp_geo::MemoEq;
        let page = Page::new(vec![f32::NAN], Some(1u32));
        assert!(page.memo_eq(&page.clone()));
        let request = PageRequest::<_, u32>::new(f64::NAN, None, 24);
        assert!(request.memo_eq(&request.clone()));
    }
    fn store() -> PagedListModel<u32, u32, u32> {
        PagedListModel::new(|v| *v, PageLimits::default())
    }
    fn page(items: &[u32], next: Option<u32>, total: Option<usize>) -> Page<u32, u32> {
        Page {
            items: items.to_vec(),
            next,
            previous: None,
            total,
        }
    }
    #[test]
    fn loaded_prefix_and_precise_batches_are_one_publication() {
        let m = Rc::new(store());
        let changes = Rc::new(RefCell::new(Vec::new()));
        let out = changes.clone();
        let read = m.clone();
        let _sub = m.subscribe(move |c| {
            out.borrow_mut().push((c.clone(), read.len(), read.total()));
        });
        assert!(!m.exhausted());
        m.admit(
            &m.request_next().unwrap(),
            page(&[10, 11], Some(1), Some(3)),
        )
        .unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m.item(2), None);
        m.admit(&m.request_next().unwrap(), page(&[12], None, Some(3)))
            .unwrap();
        assert!(m.exhausted());
        assert!(m.request_next().is_none());
        assert_eq!(
            *changes.borrow(),
            vec![
                (ListChange::Inserted { start: 0, len: 2 }, 2, Some(3)),
                (ListChange::Inserted { start: 2, len: 1 }, 3, Some(3))
            ]
        );
    }
    #[test]
    fn duplicate_cycle_and_inconsistent_totals_are_atomic() {
        let m = store();
        m.admit(&m.request_next().unwrap(), page(&[1, 2], Some(1), Some(4)))
            .unwrap();
        let t = m.request_next().unwrap();
        for (p, error) in [
            (
                page(&[3, 3], Some(2), Some(4)),
                PageAdmissionError::DuplicateKey,
            ),
            (
                page(&[2], Some(2), Some(4)),
                PageAdmissionError::DuplicateKey,
            ),
            (
                page(&[3], Some(1), Some(4)),
                PageAdmissionError::CursorCycle,
            ),
            (
                page(&[3], None, Some(4)),
                PageAdmissionError::InconsistentTotal,
            ),
            (
                page(&[3], Some(2), Some(5)),
                PageAdmissionError::InconsistentTotal,
            ),
        ] {
            assert_eq!(m.admit(&t, p), Err(error));
            assert_eq!(m.len(), 2);
        }
        m.admit(&t, page(&[3], Some(2), None)).unwrap();
        assert_eq!(
            m.admit(&m.request_next().unwrap(), page(&[4], Some(1), None)),
            Err(PageAdmissionError::CursorCycle)
        );
    }
    #[test]
    fn refresh_is_atomic_and_old_tickets_cannot_append_to_new_query() {
        let m = store();
        m.admit(&m.request_next().unwrap(), page(&[1, 2], Some(1), None))
            .unwrap();
        let old = m.request_next().unwrap();
        let refresh = m.request_first().unwrap();
        assert_eq!(m.len(), 2);
        m.admit(&refresh, page(&[9], Some(1), None)).unwrap();
        assert_eq!(m.item(0), Some(9));
        assert_eq!(
            m.admit(&old, page(&[3], None, None)),
            Err(PageAdmissionError::Stale)
        );
        let next = m.request_next().unwrap();
        m.reset();
        assert_eq!(
            m.admit(&next, page(&[4], None, None)),
            Err(PageAdmissionError::Stale)
        );
        assert!(!m.exhausted());
        assert_eq!(m.len(), 0);
    }
    #[test]
    fn item_page_and_estimated_weight_limits_preserve_prior_data() {
        for limits in [
            PageLimits {
                max_items: 2,
                ..PageLimits::default()
            },
            PageLimits {
                max_page_items: 1,
                ..PageLimits::default()
            },
            PageLimits {
                max_weight: 3,
                ..PageLimits::default()
            },
        ] {
            let m = PagedListModel::new(|v: &u32| *v, limits);
            m.admit(&m.request_next().unwrap(), page(&[1], Some(1), None))
                .unwrap();
            assert_eq!(
                m.admit(&m.request_next().unwrap(), page(&[2, 3], None, None)),
                Err(PageAdmissionError::Limit)
            );
            assert_eq!(m.len(), 1);
        }
        let m = PagedListModel::new(
            |v: &u32| *v,
            PageLimits {
                max_pages: 1,
                ..PageLimits::default()
            },
        );
        m.admit(&m.request_next().unwrap(), page(&[1], Some(1), None))
            .unwrap();
        assert!(m.limited());
        assert!(m.request_next().is_none());
        let m = store().weights(|_| usize::MAX, |_| 1);
        assert_eq!(
            m.admit(&m.request_next().unwrap(), page(&[1], Some(1), None)),
            Err(PageAdmissionError::Limit)
        );
    }
    #[test]
    fn reentrant_reset_delivers_reset_instead_of_stale_coordinates() {
        let m = Rc::new(store());
        let weak = Rc::downgrade(&m);
        let once = Cell::new(false);
        let _first = m.subscribe(move |_| {
            if !once.replace(true) {
                weak.upgrade().unwrap().reset();
            }
        });
        let seen = Rc::new(RefCell::new(Vec::new()));
        let out = seen.clone();
        let _second = m.subscribe(move |c| out.borrow_mut().push(c.clone()));
        m.admit(&m.request_next().unwrap(), page(&[1], Some(1), None))
            .unwrap();
        assert_eq!(m.len(), 0);
        assert!(seen.borrow().iter().all(|c| *c == ListChange::Reset));
    }
    #[test]
    fn empty_nonterminal_page_advances_without_fabricated_rows() {
        let m = store();
        let receipt = m
            .admit(&m.request_next().unwrap(), page(&[], Some(1), None))
            .unwrap();
        assert_eq!(receipt.added, 0);
        assert!(!receipt.exhausted);
        assert_eq!(m.len(), 0);
        assert_eq!(m.request_next().unwrap().continuation(), Some(1));
    }
    use std::cell::Cell;
}

#[cfg(test)]
mod retention_tests {
    use super::*;
    use crate::{ChainedListModel, FilteredListModel, MappedListModel, SortedListModel};

    fn rolling() -> PagedListModel<u32, u32, u32> {
        PagedListModel::new(
            |v| *v,
            PageLimits::default()
                .max_items(4)
                .max_pages(2)
                .max_page_items(2),
        )
        .retention(PageRetention::EvictOldest)
    }
    fn append(
        m: &PagedListModel<u32, u32, u32>,
        values: Vec<u32>,
        next: Option<u32>,
    ) -> Result<PageReceipt, PageAdmissionError> {
        m.admit(
            &m.request_next().unwrap(),
            Page::new(values, next).with_total(Some(6)),
        )
    }
    #[test]
    fn rolling_releases_complete_pages_preserves_exact_totals_and_batches_atomically() {
        let m = Rc::new(rolling());
        append(&m, vec![0, 1], Some(2)).unwrap();
        append(&m, vec![2, 3], Some(4)).unwrap();
        let before = m.reactivity().revision();
        m.reactivity().row_changes_since(before);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let out = seen.clone();
        let read = m.clone();
        let _sub = m.subscribe(move |change| {
            out.borrow_mut()
                .push((change.clone(), read.item(0), read.len()))
        });
        let receipt = append(&m, vec![4, 5], None).unwrap();
        assert_eq!(
            (receipt.loaded, receipt.retained, receipt.evicted),
            (6, 4, 2)
        );
        assert_eq!(
            (
                m.loaded_items(),
                m.discarded_items(),
                m.retained_pages(),
                m.accepted_pages()
            ),
            (6, 2, 2, 3)
        );
        assert_eq!(*seen.borrow(), vec![(ListChange::Reset, Some(2), 4)]);
        assert_eq!(
            m.reactivity().row_changes_since(before),
            Some(vec![
                ListChange::Removed { start: 0, len: 2 },
                ListChange::Inserted { start: 2, len: 2 }
            ])
        );
        assert!(m.exhausted());
        assert_eq!(m.total(), Some(6));
        assert!(m.retain_key(&0).is_none());
    }
    #[test]
    fn a_draft_pin_refuses_whole_page_then_retry_succeeds_after_release() {
        let m = rolling();
        append(&m, vec![0, 1], Some(2)).unwrap();
        append(&m, vec![2, 3], Some(4)).unwrap();
        let guard = m.retain_key(&1).unwrap();
        let ticket = m.request_next().unwrap();
        let revision = m.reactivity().revision();
        assert_eq!(
            m.admit(&ticket, Page::new(vec![4, 5], None).with_total(Some(6))),
            Err(PageAdmissionError::RetentionBlocked)
        );
        assert_eq!(m.reactivity().revision(), revision);
        assert_eq!(m.item(0), Some(0));
        drop(guard);
        m.admit(&ticket, Page::new(vec![4, 5], None).with_total(Some(6)))
            .unwrap();
        assert_eq!(m.item(0), Some(2));
    }
    #[test]
    fn rolling_bounds_payload_and_cursor_history_over_many_pages() {
        let m = PagedListModel::new(
            |v: &u32| *v,
            PageLimits::default()
                .max_items(3)
                .max_pages(3)
                .max_page_items(1)
                .max_weight(6),
        )
        .retention(PageRetention::EvictOldest);
        for n in 0..1000 {
            m.admit(&m.request_next().unwrap(), Page::new(vec![n], Some(n + 1)))
                .unwrap();
            assert!(m.len() <= 3);
            assert!(m.data.borrow().visited.len() <= 3);
            assert!(m.data.borrow().weight <= 6);
        }
        assert_eq!(m.loaded_items(), 1000);
        assert_eq!(m.item(0), Some(997));
        m.reset();
        assert_eq!(m.loaded_items(), 0);
        assert_eq!(m.discarded_items(), 0);
    }
    #[test]
    fn pins_follow_source_records_through_sorted_filtered_mapped_and_chained_proxies() {
        let m = Rc::new(rolling());
        append(&m, vec![0, 1], Some(2)).unwrap();
        append(&m, vec![2, 3], Some(4)).unwrap();
        let mapped = MappedListModel::new(m.clone(), |v: &u32| *v);
        let filtered = FilteredListModel::new(mapped, |v: &u32| *v < 2);
        let sorted = SortedListModel::new(filtered, |a: &u32, b: &u32| b.cmp(a));
        let chained =
            ChainedListModel::new(Rc::new(crate::VecModel::from(vec![99])), Rc::new(sorted));
        let pin = chained.retain_item(1).unwrap();
        assert_eq!(
            append(&m, vec![4, 5], None),
            Err(PageAdmissionError::RetentionBlocked)
        );
        drop(pin);
        append(&m, vec![4, 5], None).unwrap();
    }
}

#[cfg(test)]
mod bidirectional_tests {
    use super::*;
    fn page(items: &[u32], previous: Option<u32>, next: Option<u32>) -> Page<u32, u32> {
        Page::new(items.to_vec(), next)
            .with_previous(previous)
            .with_total(Some(6))
    }
    #[test]
    fn both_edges_preserve_order_totals_and_refetch_without_inflating_loaded_count() {
        let m = PagedListModel::new(
            |v: &u32| *v,
            PageLimits::default().max_items(4).max_pages(2),
        )
        .retention(PageRetention::EvictOldest);
        m.admit(&m.request_next().unwrap(), page(&[2, 3], Some(2), Some(4)))
            .unwrap();
        m.admit(&m.request_next().unwrap(), page(&[4, 5], Some(4), None))
            .unwrap();
        assert!(m.exhausted());
        assert!(!m.beginning());
        assert!(m.bidirectional());
        let guard = m.retain_key(&5).unwrap();
        let before = m.request_before().unwrap();
        assert_eq!(
            m.admit(&before, page(&[0, 1], None, Some(2))),
            Err(PageAdmissionError::RetentionBlocked)
        );
        assert_eq!(m.item(0), Some(2));
        drop(guard);
        let r = m.admit(&before, page(&[0, 1], None, Some(2))).unwrap();
        assert_eq!((r.side, r.loaded, r.evicted), (PageSide::Before, 6, 2));
        assert_eq!(
            (0..m.len()).map(|i| m.item(i).unwrap()).collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        assert!(m.beginning());
        assert!(!m.exhausted());
        assert_eq!(m.request_next().unwrap().continuation(), Some(4));
        m.admit(&m.request_next().unwrap(), page(&[4, 5], Some(4), None))
            .unwrap();
        assert_eq!(m.loaded_items(), 6);
        assert_eq!(m.discarded_items(), 2);
        assert_eq!(m.request_before().unwrap().continuation(), Some(2));
    }
    #[test]
    fn before_admission_is_atomic_rejects_duplicates_cycles_and_stale_queries() {
        let m = PagedListModel::new(|v: &u32| *v, PageLimits::default());
        m.admit(&m.request_next().unwrap(), page(&[2, 3], Some(2), Some(4)))
            .unwrap();
        let before = m.request_before().unwrap();
        assert_eq!(
            m.admit(&before, page(&[0, 1], Some(2), Some(2))),
            Err(PageAdmissionError::CursorCycle)
        );
        assert_eq!(
            m.admit(&before, page(&[1, 2], None, Some(2))),
            Err(PageAdmissionError::DuplicateKey)
        );
        assert_eq!(m.len(), 2);
        assert_eq!(m.request_before().unwrap().continuation(), Some(2));
        m.admit(&before, page(&[0, 1], None, Some(2))).unwrap();
        assert_eq!(m.item(0), Some(0));
        assert_eq!(m.request_next().unwrap().continuation(), Some(4));
        m.reset();
        assert_eq!(
            m.admit(&before, page(&[0, 1], None, Some(2))),
            Err(PageAdmissionError::Stale)
        );
        assert!(!m.bidirectional());
        assert!(m.request_before().is_none());
    }
}
