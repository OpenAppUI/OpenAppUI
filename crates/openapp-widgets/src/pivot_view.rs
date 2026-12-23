//! Aggregation configuration and TreeGrid presentation over PivotModel.
use crate::{column, row, text, Column, Property, PropertyError, PropertyValueState};
use openapp_model::{
    ColumnSort, ColumnSpec, ColumnWidth, PivotCell, PivotColumn, PivotColumnId, PivotMeasureId,
    PivotModel, PivotNodeId, PivotSpec, PivotStatus, Selection, TreeModel,
};
use openapp_signals::{EffectHandle, MaybeSignal, ReadSignal, Signal};
use openapp_widget::{Accessible, Sizable, Widget};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    hash::Hash,
    rc::Rc,
};
/// Native TreeGrid column identity. Group is the disclosure/label column.
///
/// `Value` names a generated measure column; read the active sort from [`PivotViewHandle::sort_signal`](crate::PivotViewHandle::sort_signal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PivotColumnKey {
    /// Full row path label and native disclosure.
    Group,
    /// A generated, interned aggregate-column identity.
    Value(PivotColumnId),
}
struct State<K: Clone + Eq + Hash + Send + 'static> {
    model: PivotModel<K>,
    config: Property<PivotSpec>,
    expanded: Signal<HashSet<PivotNodeId>>,
    selected: Signal<Selection<PivotNodeId>>,
    sort: Signal<Option<ColumnSort<PivotColumnKey>>>,
    /// The table's viewport controller; a view given an up-front handle
    /// adopts the handle's ([`PivotView::with_handle`]).
    scroll: RefCell<openapp_widget::ScrollController>,
    /// The drill-through event, adopted from an up-front handle likewise.
    drilled: RefCell<Rc<crate::lazy_event::LazyEvent<Vec<K>>>>,
    /// Bumped when [`PivotView::with_handle`] swaps `scroll`: the table is
    /// built at construction, so it rebuilds around the adopted controller.
    scroll_epoch: Signal<u64>,
    alive: Cell<bool>,
    table_id: openapp_widget::Attached<ReadSignal<Option<openapp_geo::WidgetId>>>,
    table_states: openapp_widget::Attached<openapp_widget::MountBound<openapp_widget::PseudoBits>>,
    locale: RefCell<Option<crate::Locale>>,
    pending_focus: Cell<bool>,
    focus: RefCell<Option<openapp_widget::FocusRequester>>,
    /// Every measure the host has offered: the construction-time spec's plus
    /// any a later `set_spec` adds. A measure deselected in the editor stays
    /// offered; the observer below folds in the current spec's measures.
    measures: RefCell<Vec<openapp_model::PivotMeasure>>,
    /// The measure editor's options, one per entry of `measures`.
    measure_options: Signal<Vec<crate::TokenOption<PivotMeasureId>>>,
}
impl<K: Clone + Eq + Hash + Send + 'static> State<K> {
    /// Fold the accepted spec's measures into the offered set: a new id is
    /// appended, a changed definition replaces the offered one. The editor's
    /// options republish only when the set changed.
    fn offer_measures(&self, accepted: Vec<openapp_model::PivotMeasure>) {
        let mut offered = self.measures.borrow_mut();
        let mut changed = false;
        for measure in accepted {
            match offered.iter_mut().find(|m| m.id == measure.id) {
                Some(known) if *known == measure => {}
                Some(known) => {
                    *known = measure;
                    changed = true;
                }
                None => {
                    offered.push(measure);
                    changed = true;
                }
            }
        }
        if changed {
            self.measure_options.set(measure_options(&offered));
        }
    }
}
/// Typed commands and observations over the original aggregation model.
/// Clones are the same handle.
///
/// Create one up front with [`PivotViewHandle::new`] and give it to a view
/// with [`PivotView::with_handle`](crate::PivotView::with_handle), or take one
/// from a built view with [`PivotView::handle`](crate::PivotView::handle).
///
/// - **Before** a view given this handle mounts, it is inert: [`Self::model`]
///   and [`Self::configuration`] are `None`, commands refuse
///   ([`Self::apply_configuration`] errs, [`Self::select`] is `false`) and the
///   signals read a fresh view's state (the grand total selected and
///   expanded, no sort). [`Self::controller`] and [`Self::drilled`] are
///   already the ones the view will use.
/// - **On a rebuild**, the new view given the same handle attaches when it
///   mounts; signals taken before the first attach follow it.
/// - **After unmount**, the view's own commands are gone:
///   [`Self::configuration`] is `None`, [`Self::apply_configuration`] refuses
///   as retired and [`Self::select`] is `false`. [`Self::model`] and
///   [`Self::drill_through`] still answer, because they read the shared model.
///
/// The `*_signal()` accessors mint nothing per call: while a view is attached
/// they return that view's own signals; before the first attach they return
/// one cached signal per accessor that follows the attach. A signal taken
/// while attached belongs to that view: after a rebuild, take it again.
pub struct PivotViewHandle<K: Clone + Eq + Hash + Send + 'static> {
    slot: openapp_widget::__private::HandleSlot<State<K>>,
    scroll: openapp_widget::ScrollController,
    drilled: Rc<crate::lazy_event::LazyEvent<Vec<K>>>,
}
impl<K: Clone + Eq + Hash + Send + 'static> Clone for PivotViewHandle<K> {
    fn clone(&self) -> Self {
        Self {
            slot: self.slot.clone(),
            scroll: self.scroll.clone(),
            drilled: self.drilled.clone(),
        }
    }
}
impl<K: Clone + Eq + Hash + Send + 'static> Default for PivotViewHandle<K> {
    fn default() -> Self {
        Self::new()
    }
}
impl<K: Clone + Eq + Hash + Send + 'static> PivotViewHandle<K> {
    /// A handle with no view yet: inert until a view given it with
    /// [`PivotView::with_handle`](crate::PivotView::with_handle) mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            scroll: openapp_widget::ScrollController::new(),
            drilled: Rc::new(crate::lazy_event::LazyEvent::new()),
        }
    }
    fn state(&self) -> Option<Rc<State<K>>> {
        self.slot.current()
    }
    /// The live attached view's state; `None` before mount and after teardown.
    fn live(&self) -> Option<Rc<State<K>>> {
        self.state().filter(|s| s.alive.get())
    }
    /// Existing accepted aggregation model, shared with other consumers;
    /// `None` before a view attaches. The model is the application's own, so
    /// it stays readable after the view is gone.
    pub fn model(&self) -> Option<PivotModel<K>> {
        self.state().map(|s| s.model.clone())
    }
    /// The view's configuration session; draft edits are not accepted model
    /// state. `None` before a view attaches and after the view is gone: the
    /// session belongs to the view, as [`Self::apply_configuration`] does.
    pub fn configuration(&self) -> Option<Property<PivotSpec>> {
        self.live().map(|s| s.config.clone())
    }
    /// Prepare native queries and atomically accept configuration.
    pub fn apply_configuration(&self) -> Result<bool, PropertyError> {
        match self.live() {
            Some(state) => state.config.apply(),
            None => Err(PropertyError::new(
                crate::PropertyErrorKind::Retired,
                crate::bundled_i18n::message("pivot-retired"),
            )),
        }
    }
    /// Discard pending configuration and reload the accepted specification.
    pub fn cancel_configuration(&self) {
        if let Some(state) = self.live() {
            state.config.cancel()
        }
    }
    /// Current TreeGrid row selection.
    pub fn selection_signal(&self) -> ReadSignal<Selection<PivotNodeId>> {
        self.slot.signal(
            "selection",
            |s| s.selected.read_only(),
            || Selection::single(PivotNodeId::GRAND_TOTAL),
        )
    }
    /// Existing table sort intent, retained across schema replacement.
    pub fn sort_signal(&self) -> ReadSignal<Option<ColumnSort<PivotColumnKey>>> {
        self.slot.signal("sort", |s| s.sort.read_only(), || None)
    }
    /// Shared expansion, retained across schema replacement.
    pub fn expanded_signal(&self) -> ReadSignal<HashSet<PivotNodeId>> {
        self.slot.signal(
            "expanded",
            |s| s.expanded.read_only(),
            || HashSet::from([PivotNodeId::GRAND_TOTAL]),
        )
    }
    /// Expand/reveal a current semantic row through the native TreeGrid state.
    pub fn select(&self, node: PivotNodeId) -> bool {
        let Some(state) = self.live() else {
            return false;
        };
        if state.model.item_untracked(node).is_none() {
            return false;
        }
        let mut parent = state.model.parent_untracked(node);
        state.expanded.update(|set| {
            set.insert(PivotNodeId::GRAND_TOTAL);
            while let Some(id) = parent {
                set.insert(id);
                parent = state.model.parent_untracked(id);
            }
        });
        state.selected.set_if_changed(Selection::single(node));
        true
    }
    /// Share the original two-axis table viewport controller; the same
    /// before mount, while mounted and across a rebuild given this handle.
    pub fn controller(&self) -> openapp_widget::ScrollController {
        self.scroll.clone()
    }
    /// Source record keys for a semantic cell (none before a view attaches).
    /// It reads the shared model, so it still answers after the view is gone.
    /// No copied record viewer is added.
    pub fn drill_through(&self, node: PivotNodeId, column: PivotColumnId) -> Vec<K> {
        self.state()
            .map_or_else(Vec::new, |s| s.model.drill_through(node, column))
    }
    /// Fired by the view's "Show source records" button, carrying the keys of
    /// the source records behind one cell: the selected row (the grand total
    /// when no row is selected) at the first value column. The view has no
    /// current cell, so the button cannot drill another column; for a cell of
    /// your choosing call [`drill_through`](Self::drill_through), which
    /// returns the keys and does not fire this event. An application may open
    /// its own list or table when this occurs. The same event before mount,
    /// while mounted and across a rebuild.
    pub fn drilled(&self) -> openapp_signals::Event<Vec<K>> {
        self.drilled.get()
    }
    /// Native schema-root identity for retention/replacement regression tests.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn table_widget_id_for_test(&self) -> Option<openapp_geo::WidgetId> {
        self.state()?.table_id.peek().and_then(|id| id.peek())
    }
}
/// A thin composition of Property configuration and the existing TreeGrid.
/// Value-only updates use PivotModel's publisher; only generated column schema
/// changes rebuild the table subtree. Outer selection/expansion/sort/scroll live
/// through that replacement. No pivot-specific table adapter or renderer exists.
///
/// The record key `K` must be `Send` here, though
/// [`PivotModel`](openapp_model::PivotModel) does not ask for it: the keys are
/// the payload of [`PivotViewHandle::drilled`], and an event's payload must be
/// `Send`. Integer and string keys are; wrap any other key in a `Send` id.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct PivotView<K: Clone + Eq + Hash + Send + 'static> {
    body: Column,
    state: Rc<State<K>>,
    /// The up-front handle ([`Self::with_handle`]) this view attaches to when
    /// it mounts.
    handle: Option<PivotViewHandle<K>>,
    _observe: EffectHandle,
}
fn column_name(column: &PivotColumn) -> String {
    let path = if column.grand_total {
        crate::bundled_i18n::message("pivot-total")
    } else {
        column
            .path
            .iter()
            .map(|(_, v)| {
                v.as_ref().map_or_else(
                    || crate::bundled_i18n::message("pivot-missing"),
                    ToString::to_string,
                )
            })
            .collect::<Vec<_>>()
            .join(" / ")
    };
    crate::bundled_i18n::tr!(
        "pivot-column-name",
        path = path,
        measure = column.measure.label.clone()
    )
    .into_owned()
}
fn error_label(error: &openapp_model::PivotError) -> String {
    use openapp_model::PivotError::*;
    crate::bundled_i18n::message(match error {
        InvalidSpec => "pivot-invalid-spec",
        Unavailable => "pivot-unavailable",
        Limit => "pivot-limit",
        DuplicateKey => "pivot-duplicate",
        TypeMismatch => "pivot-type",
        NonFinite => "pivot-nonfinite",
        Overflow => "pivot-overflow",
        SourceChanged => "pivot-source-changed",
    })
}
fn measure_options(
    measures: &[openapp_model::PivotMeasure],
) -> Vec<crate::TokenOption<PivotMeasureId>> {
    measures
        .iter()
        .map(|m| crate::TokenOption::new(m.id, m.label.clone()))
        .collect()
}
/// "Aggregation error: <reason>" — order and separator are the catalog's.
fn error_detail(error: &openapp_model::PivotError) -> String {
    crate::bundled_i18n::tr!(
        "pivot-error-detail",
        label = crate::bundled_i18n::message("pivot-error"),
        error = error_label(error)
    )
    .into_owned()
}
fn cell_label(value: Option<&PivotCell>, locale: &Option<crate::Locale>) -> String {
    match value {
        Some(PivotCell::Value(v)) => crate::numeric_domain::cell_value_display(
            v,
            &crate::numeric_domain::format_locale(locale),
        ),
        Some(PivotCell::Error(e)) => error_detail(e),
        _ => "—".into(),
    }
}
impl<K: Clone + Eq + Hash + Send + 'static> PivotView<K> {
    /// Configure/present a previously admitted aggregation model.
    pub fn new(model: PivotModel<K>) -> Self {
        let read = model.clone();
        let write = model.clone();
        let config = Property::new(
            "pivot-configuration",
            crate::bundled_i18n::live_message("pivot-config"),
            model.spec(),
            move || PropertyValueState::Value(read.spec()),
            move |expected, next| {
                if *expected != PropertyValueState::Value(write.spec()) {
                    return Err(PropertyError::new(
                        crate::PropertyErrorKind::Stale,
                        crate::bundled_i18n::message("pivot-conflict"),
                    ));
                }
                write.set_spec(next).map(|_| ()).map_err(|e| {
                    PropertyError::new(crate::PropertyErrorKind::Invalid, error_label(&e))
                })
            },
        );
        let measures = model.spec().measures;
        let measure_options = Signal::new(measure_options(&measures));
        let state = Rc::new(State {
            model,
            measures: RefCell::new(measures),
            measure_options,
            config,
            expanded: Signal::new(HashSet::from([PivotNodeId::GRAND_TOTAL])),
            selected: Signal::new(Selection::single(PivotNodeId::GRAND_TOTAL)),
            sort: Signal::new(None),
            scroll: RefCell::new(openapp_widget::ScrollController::new()),
            drilled: RefCell::new(Rc::new(crate::lazy_event::LazyEvent::new())),
            scroll_epoch: Signal::new(0),
            alive: Cell::new(true),
            table_id: Default::default(),
            table_states: Default::default(),
            locale: RefCell::new(None),
            pending_focus: Cell::new(false),
            focus: RefCell::new(None),
        });
        let weak = Rc::downgrade(&state);
        let _observe = openapp_signals::guarded_root_effect({
            let weak = weak.clone();
            move || {
                let Some(s) = weak.upgrade() else { return };
                s.config.sync_if_clean();
                let cols = s.model.columns();
                let requested = s.sort.get();
                let order = requested.and_then(|sort| match *sort.column() {
                    PivotColumnKey::Value(id) => Some(ColumnSort::new(id, sort.order())),
                    _ => None,
                });
                s.model.set_sort(order);
                Selection::retain_present(&s.selected, |id: &PivotNodeId| {
                    s.model.item_untracked(*id).is_some()
                });
                let mut expanded = s.expanded.peek();
                expanded.retain(|id| s.model.item_untracked(*id).is_some());
                s.expanded.set_if_changed(expanded);
                if s.sort.peek().is_some_and(|sort|matches!(sort.column(),PivotColumnKey::Value(id) if !cols.iter().any(|c|c.id==*id))){s.sort.set(None)}
                s.offer_measures(s.model.spec().measures);
            }
        });
        let definitions = state
            .model
            .fields()
            .iter()
            .map(|f| crate::TokenOption::new(f.id, f.label.clone()))
            .collect::<Vec<_>>();
        let draft = state.config.draft_cell();
        let rows = crate::multi_select(
            draft.project(|s| s.rows.clone(), |s, v| s.rows = v),
            Signal::new(definitions.clone()),
        )
        .label(crate::bundled_i18n::live_message("pivot-rows"));
        let columns = crate::multi_select(
            draft.project(|s| s.columns.clone(), |s, v| s.columns = v),
            Signal::new(definitions),
        )
        .label(crate::bundled_i18n::live_message("pivot-columns"));
        let measures = crate::multi_select(
            draft.project(|s| s.measures.iter().map(|m| m.id).collect::<Vec<_>>(), {
                let weak = weak.clone();
                move |s: &mut openapp_model::PivotSpec, ids: Vec<PivotMeasureId>| {
                    // The current spec's own measures first (a host `set_spec`
                    // may have changed or added one), then every measure
                    // offered so far (one the editor deselected earlier).
                    let current = std::mem::take(&mut s.measures);
                    let offered = weak
                        .upgrade()
                        .map(|state| state.measures.borrow().clone())
                        .unwrap_or_default();
                    s.measures = ids
                        .iter()
                        .filter_map(|id| {
                            current
                                .iter()
                                .chain(offered.iter())
                                .find(|m| m.id == *id)
                                .cloned()
                        })
                        .collect()
                }
            }),
            state.measure_options.clone(),
        )
        .label(crate::bundled_i18n::live_message("pivot-measures"));
        let prepare = crate::EditorPreparation::all(vec![
            rows.handle().preparation(),
            columns.handle().preparation(),
            measures.handle().preparation(),
        ]);
        let editor = state.config.editor(
            column().gap(8.).child(rows).child(columns).child(measures),
            Some(prepare),
        );
        let config = crate::disclosure_group(
            crate::bundled_i18n::live_message("pivot-config"),
            Signal::new(false),
        )
        .body(
            crate::container()
                .min_height(360.)
                .height(360.)
                .body(crate::scroll_area(editor).fill()),
        )
        .animate(false)
        .flex_shrink(0.);
        let schema = openapp_signals::derived_with_eq(
            |a: &(Vec<PivotColumn>, Vec<String>, f32, u64), b| a == b,
            {
                let model = state.model.clone();
                let epoch = state.scroll_epoch.clone();
                move || {
                    // The header words are part of the schema: a table holds its
                    // titles as text, so a new language builds it again.
                    let columns = model.columns();
                    let mut titles = vec![crate::bundled_i18n::message("pivot-group")];
                    titles.extend(columns.iter().map(column_name));
                    (
                        columns,
                        titles,
                        crate::typography::content_scale().max(1.),
                        epoch.get(),
                    )
                }
            },
        );
        let table = openapp_widget::dynamic(schema, (), {
            let weak = weak.clone();
            move |(schema, titles, scale, _), _| -> Box<dyn Widget> {
                let Some(s) = weak.upgrade() else {
                    return Box::new(crate::spacer());
                };
                if s.table_states
                    .peek()
                    .and_then(|s| s.peek())
                    .is_some_and(|bits| {
                        bits & (openapp_widget::pseudo::FOCUS
                            | openapp_widget::pseudo::FOCUS_WITHIN)
                            != 0
                    })
                {
                    s.pending_focus.set(true)
                }
                let mut cols = vec![ColumnSpec::new(
                    PivotColumnKey::Group,
                    titles[0].clone(),
                    ColumnWidth::Fixed(220. * scale),
                )];
                cols.extend(schema.iter().zip(&titles[1..]).map(|(c, title)| {
                    ColumnSpec::new(
                        PivotColumnKey::Value(c.id),
                        title.clone(),
                        ColumnWidth::Fixed(180. * scale),
                    )
                    .with_sortable(true)
                }));
                let locale = s.locale.borrow().clone();
                let grid = crate::tree_grid(
                    s.model.clone(),
                    cols,
                    PivotColumnKey::Group,
                    move |_, column, row| {
                        let label = match column {
                            PivotColumnKey::Group => match row.map(|r| r.path.last()) {
                                None => MaybeSignal::value(String::new()),
                                Some(None) => crate::bundled_i18n::live_message("pivot-total"),
                                Some(Some((_, None))) => {
                                    crate::bundled_i18n::live_message("pivot-missing")
                                }
                                Some(Some((_, Some(value)))) => {
                                    MaybeSignal::value(ToString::to_string(value))
                                }
                            },
                            PivotColumnKey::Value(id) => {
                                let cell = row.and_then(|r| r.cell(id)).cloned();
                                let locale = locale.clone();
                                MaybeSignal::computed(move || cell_label(cell.as_ref(), &locale))
                            }
                        };
                        text(label)
                    },
                )
                .expect("pivot-generated columns have unique IDs and a Group column")
                .expanded(s.expanded.clone())
                .node_selection(s.selected.clone())
                .sort(s.sort.clone())
                .scroll(s.scroll.borrow().clone())
                .accessibility_label(crate::bundled_i18n::live_message("pivot-title"))
                .fill();
                s.table_states.attach(grid.focus_states());
                s.table_id.attach(grid.focus_id_signal());
                Box::new(grid)
            }
        })
        .fill()
        .min_height(0.);
        let drill = crate::button(crate::bundled_i18n::live_message("pivot-drill"));
        drill.clicked().listen({
            let weak = weak.clone();
            move |_| {
                if let Some(s) = weak.upgrade() {
                    let node = s
                        .selected
                        .peek()
                        .first()
                        .copied()
                        .unwrap_or(PivotNodeId::GRAND_TOTAL);
                    if let Some(col) = s.model.columns().first() {
                        s.drilled.borrow().fire(s.model.drill_through(node, col.id));
                    }
                }
            }
        });
        let status = MaybeSignal::computed({
            let weak = weak.clone();
            move || {
                weak.upgrade()
                    .map_or_else(String::new, |s| match s.model.status() {
                        PivotStatus::Ready => String::new(),
                        PivotStatus::Failed(e) => error_detail(&e),
                    })
            }
        });
        let body = column()
            .fill()
            .gap(8.)
            .accessibility_label(crate::bundled_i18n::live_message("pivot-title"))
            .child(row().child(drill))
            .child(config)
            .child(table)
            .child(text(status).live_region(openapp_a11y::AxLiveRegion::Polite));
        Self {
            body,
            state,
            handle: None,
            _observe,
        }
    }
    /// A [`PivotViewHandle`] attached to this view now. Call before moving the
    /// view into its parent. For a handle that must exist before the view (or
    /// outlive a rebuild), use [`Self::with_handle`].
    pub fn handle(&self) -> PivotViewHandle<K> {
        PivotViewHandle {
            slot: openapp_widget::__private::HandleSlot::attached(self.state.clone()),
            scroll: self.state.scroll.borrow().clone(),
            drilled: self.state.drilled.borrow().clone(),
        }
    }
    /// Attach `handle` to this view when it mounts. The view adopts the
    /// handle's scroll controller and drill-through event now, so
    /// [`PivotViewHandle::controller`] and [`PivotViewHandle::drilled`] are the
    /// same before mount, while mounted and across a rebuild given the same
    /// handle.
    pub fn with_handle(mut self, handle: &PivotViewHandle<K>) -> Self {
        *self.state.scroll.borrow_mut() = handle.scroll.clone();
        *self.state.drilled.borrow_mut() = handle.drilled.clone();
        self.state.scroll_epoch.update(|e| *e = e.wrapping_add(1));
        self.handle = Some(handle.clone());
        self
    }
    /// Format displayed numbers in `locale` instead of the app's format
    /// locale. An override: the view then does not follow a live locale switch.
    // AP#11-DEFERRED: locale override for displayed numbers (the format-locale builder every formatting widget carries); the shipped examples follow the app's format locale, so the framework has no call site. Intended consumer = an app pinning one PivotView to a fixed locale.
    pub fn locale(self, locale: crate::Locale) -> Self {
        *self.state.locale.borrow_mut() = Some(locale);
        self
    }
}
impl<K: Clone + Eq + Hash + Send + 'static> Drop for PivotView<K> {
    fn drop(&mut self) {
        self.state.alive.set(false)
    }
}
/// Present an admitted PivotModel with the same implementation as PivotView::new.
///
/// The view's rows, columns and sort follow the model; [`PivotView::handle`](crate::PivotView::handle) gives programmatic access.
pub fn pivot_view<K: Clone + Eq + Hash + Send + 'static>(model: PivotModel<K>) -> PivotView<K> {
    PivotView::new(model)
}

impl<K: Clone + Eq + Hash + Send + 'static> openapp_widget::Renderable for PivotView<K> {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(c, b)
    }
}
impl<K: Clone + Eq + Hash + Send + 'static> openapp_widget::Widget for PivotView<K> {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.state.focus.borrow_mut() = mount.focus_requester();
        if let Some(handle) = &self.handle {
            handle.slot.attach(self.state.clone());
        }
        self.body.mount(mount);
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        c: &openapp_widget::GeometryCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(c, b);
        if self.state.pending_focus.get() {
            if let Some(id) = self.state.table_id.peek().and_then(|id| id.peek()) {
                if let Some(focus) = *self.state.focus.borrow() {
                    focus.request(id);
                }
                self.state.pending_focus.set(false);
            }
        }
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
impl<K: Clone + Eq + Hash + Send + 'static> openapp_widget::Sizable for PivotView<K> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl<K: Clone + Eq + Hash + Send + 'static> openapp_style::Styleable for PivotView<K> {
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
impl<K: Clone + Eq + Hash + Send + 'static> openapp_widget::Accessible for PivotView<K> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        openapp_widget::Accessible::ax_decl_mut(&mut self.body)
    }
}
