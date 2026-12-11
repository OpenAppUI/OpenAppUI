//! Keyed mounted chips. ItemRows owns each actual Chip node and its scope;
//! the builder runs once per key. Wrap reads retained measurement declarations.
use super::chip_widget::{Chip, ChipMeasurement};
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_signals::{Event, ReadSignal, Signal, SignalBinding};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, UiEvent, Widget};
#[cfg(any(test, feature = "__test-support"))]
use std::cell::Cell;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
/// Builds one configured Chip for an item. Invoked only when its key mounts.
pub type ChipBuilder<T> = Box<dyn Fn(&T) -> Chip>;

/// Reactive removable chips, mounted once per stable value occurrence.
/// The group emits removed() with the current index/value; the owner edits
/// the backing Signal. Equal values remain distinct chips, without T:Hash.
pub struct ChipGroup<T: Clone + Eq + 'static> {
    sizing: openapp_widget::LayoutStyle,
    items: SignalBinding<Vec<T>>,
    chip_builder: Option<Rc<ChipBuilder<T>>>,
    navigation: ChipFocus<T>,
    keyboard_navigation: bool,
    removed: Rc<crate::lazy_event::LazyEvent<(usize, T)>>,
    wrap: bool,
    gap: openapp_style::Spacing,
    ax: openapp_widget::AxDecl,
    geometry_bounds: openapp_widget::GeometryBounds,
    rows: openapp_widget::ItemRows<u64>,
    pointer: openapp_widget::ItemPointerState<u64>,
    keys: Rc<RefCell<ChipKeys<T>>>,
    measurements: Rc<RefCell<HashMap<u64, ChipMeasurement>>>,
    measure_revision: Signal<u64>,
    wrap_inputs: RefCell<Option<WrapInputs>>,
    prepared_chips: Rc<openapp_widget::PreparedGeometry<Rc<ChipGeometry>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
}
struct ChipKeys<T> {
    next: u64,
    entries: Vec<(u64, T)>,
}
impl<T: Clone + Eq> ChipKeys<T> {
    fn sync(&mut self, values: &[T]) {
        if self.entries.iter().map(|(_, v)| v).eq(values.iter()) {
            return;
        }
        let mut old = std::mem::take(&mut self.entries);
        self.entries = values
            .iter()
            .map(|value| {
                if let Some(index) = old.iter().position(|(_, v)| v == value) {
                    old.remove(index)
                } else {
                    let key = self.next;
                    self.next = self.next.checked_add(1).expect("chip key space exhausted");
                    (key, value.clone())
                }
            })
            .collect();
    }
}
#[derive(PartialEq)]
struct ChipGeometry {
    rects: Vec<Rect<Local>>,
    rows: usize,
}
#[derive(PartialEq)]
struct WrapInputs {
    width: f32,
    gap: f32,
    wrap: bool,
    dims: Vec<(f32, f32)>,
}
/// Construct a keyed [`ChipGroup`] backed by reactive items. Equal values remain separate
/// occurrences, and removal events leave edits of the backing signal to its owner.
pub fn chip_group<T: Clone + Eq + 'static>(
    items: impl Into<SignalBinding<Vec<T>>>,
) -> ChipGroup<T> {
    ChipGroup::new(items)
}
impl<T: Clone + Eq + 'static> ChipGroup<T> {
    /// Bind the group to its owner-controlled item vector.
    pub fn new(items: impl Into<SignalBinding<Vec<T>>>) -> Self {
        let keys = Rc::new(RefCell::new(ChipKeys {
            next: 1,
            entries: Vec::new(),
        }));
        Self {
            sizing: Default::default(),
            items: items.into(),
            chip_builder: None,
            navigation: ChipFocus {
                keys: keys.clone(),
                targets: Default::default(),
                requester: Default::default(),
                exit: Default::default(),
            },
            keyboard_navigation: false,
            removed: Rc::new(crate::lazy_event::LazyEvent::new()),
            wrap: true,
            gap: openapp_style::SpacingStep::Lg.half(),
            ax: Default::default(),
            geometry_bounds: Default::default(),
            rows: openapp_widget::ItemRows::new(),
            pointer: openapp_widget::ItemPointerState::new(),
            keys,
            measurements: Rc::new(RefCell::new(HashMap::new())),
            measure_revision: Signal::new(0),
            wrap_inputs: RefCell::new(None),
            prepared_chips: Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
        }
    }
    /// Opt into horizontal arrow/Home/End navigation among operable chips.
    /// Ordinary native Tab traversal and Chip activation/removal remain unchanged.
    pub fn keyboard_navigation(mut self, enabled: bool) -> Self {
        self.keyboard_navigation = enabled;
        self
    }
    pub(crate) fn focus_handle(&self) -> ChipFocus<T> {
        self.navigation.clone()
    }
    pub(crate) fn input_exit(self, exit: impl Fn() + 'static) -> Self {
        *self.navigation.exit.borrow_mut() = Some(Rc::new(exit));
        self.keyboard_navigation(true)
    }
    /// Configure the once-per-key chip template.
    pub fn chip_builder(mut self, builder: impl Fn(&T) -> Chip + 'static) -> Self {
        self.chip_builder = Some(Rc::new(Box::new(builder)));
        self
    }
    /// Dismiss event carrying the current item index and value. The owner edits the vector.
    pub fn removed(&self) -> Event<(usize, T)>
    where
        T: Send,
    {
        self.removed.get()
    }
    /// Enable wrapping at the assigned width; true by default.
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
    /// Spacing between chips and rows, resolved against the current ramp.
    pub fn gap(mut self, gap: impl Into<openapp_style::Spacing>) -> Self {
        self.gap = gap.into();
        self
    }
    fn live_keys(&self) -> Vec<u64> {
        let values = self.items.get();
        let mut keys = self.keys.borrow_mut();
        keys.sync(&values);
        if self.chip_builder.is_some() {
            keys.entries.iter().map(|(key, _)| *key).collect()
        } else {
            Vec::new()
        }
    }
    fn item_keys(&self) -> crate::row_keys::ItemKeys<u64> {
        crate::row_keys::ItemKeys::new(self.live_keys().into_iter().map(Some).collect())
    }
    fn item_geometry(&self) -> openapp_widget::ItemGeometry {
        let rects = self.prepared_chips.get().map_or_else(Vec::new, |g| {
            g.rects
                .iter()
                .map(|rect| {
                    self.geometry_bounds
                        .to_committed_visual_rect(self.geometry_bounds.visual(
                            Rect::new(
                                0.0,
                                0.0,
                                self.geometry_bounds.peek().map_or(0.0, |r| r.size.width),
                                self.geometry_bounds.peek().map_or(0.0, |r| r.size.height),
                            ),
                            *rect,
                        ))
                })
                .collect()
        });
        openapp_widget::ItemGeometry::rects(rects.into())
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn chip_rects_for_test(&self) -> Vec<Rect<Local>> {
        self.prepared_chips
            .get()
            .map_or_else(Vec::new, |g| g.rects.clone())
    }
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn row_count_for_test(&self) -> usize {
        self.prepared_chips.get().map_or(0, |g| g.rows)
    }
    pub(crate) fn intrinsic_measure(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> Box<dyn Fn(Option<f32>) -> Size> {
        let _ = self.measure_revision.get();
        let keys = self.live_keys();
        let declared = self.measurements.borrow();
        let measurements: Vec<_> = keys
            .iter()
            .filter_map(|key| declared.get(key).cloned())
            .collect();
        let theme = theme.clone();
        let gap = self.gap.resolve(&theme.spacing);
        let wrap = self.wrap;
        Box::new(move |width| {
            let budget = width.filter(|v| v.is_finite()).unwrap_or(f32::INFINITY);
            let dims: Vec<_> = measurements
                .iter()
                .map(|m| {
                    m.size(
                        &theme,
                        Size {
                            width: budget,
                            height: f32::INFINITY,
                        },
                    )
                })
                .map(|size| (size.width, size.height))
                .collect();
            let (rects, _) = wrap_chips(
                &dims,
                gap,
                wrap,
                Rect::<Local>::new(0.0, 0.0, budget, f32::INFINITY),
            );
            Size {
                width: if budget.is_finite() {
                    budget
                } else {
                    rects
                        .iter()
                        .map(|r| r.origin.x + r.size.width)
                        .fold(0.0, f32::max)
                },
                height: wrap_extent(&rects),
            }
        })
    }
}
impl<T: Clone + Eq + 'static> Renderable for ChipGroup<T> {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect<Committed>) {}
}
impl<T: Clone + Eq + 'static> openapp_widget::Sizable for ChipGroup<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl<T: Clone + Eq + 'static> openapp_widget::Accessible for ChipGroup<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}
impl<T: Clone + Eq + 'static> Widget for ChipGroup<T> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn type_name(&self) -> &'static str {
        "ChipGroup"
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.rows.bind(mount);
        if self.keyboard_navigation {
            *self.navigation.requester.borrow_mut() = mount.focus_requester();
        }
        mount.item_host(openapp_widget::ItemHost::new(
            &self.pointer,
            |group: &Self| Rc::new(group.item_keys()) as Rc<dyn openapp_widget::RowKeys<u64>>,
            |group: &Self, _| group.item_geometry(),
        ));
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.rows.children(out)
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.rows.forget(id)
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if self.keyboard_navigation {
            if let UiEvent::KeyDown {
                key,
                modifiers,
                repeat: false,
                ..
            } = event
            {
                if *modifiers == openapp_platform::Modifiers::NONE {
                    if let Some(step) = crate::row_cursor::RowStep::for_axis_key(
                        &ctx.direction().horizontal_key(key),
                        openapp_geo::Orientation::Horizontal,
                    ) {
                        return self.navigation.navigate(ctx.target(), step);
                    }
                }
            }
        }
        EventResult::Ignored
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        theme: &openapp_style::ComputedStyle,
        size: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let keys = self.live_keys();
        self.measurements
            .borrow_mut()
            .retain(|key, _| keys.contains(key));
        let pointer = self.pointer.clone();
        let state: openapp_widget::RowState<u64> = Rc::new(move |key| {
            let (hovered, active) = pointer.pointer_signal().get().of(key);
            openapp_widget::ItemState::default()
                .with_hovered(hovered)
                .with_active(active)
        });
        let (Some(builder), items, book, removed, measurements, revision) = (
            self.chip_builder.clone(),
            self.items.clone(),
            self.keys.clone(),
            self.removed.clone(),
            self.measurements.clone(),
            self.measure_revision.clone(),
        ) else {
            return Some(openapp_widget::StructuralPlacement::new(Vec::new()));
        };
        let navigation = self.navigation.clone();
        navigation
            .targets
            .borrow_mut()
            .retain(|key, _| keys.contains(key));
        let template: openapp_widget::RowTemplate<u64> = Rc::new(move |key, _| {
            let value = book
                .borrow()
                .entries
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .expect("requested chip key is materialized");
            let chip = builder(&value);
            navigation
                .targets
                .borrow_mut()
                .insert(*key, chip.focus_target());
            measurements.borrow_mut().insert(*key, chip.measurement());
            revision.update(|r| *r += 1);
            let (items, book, removed, key) = (items.clone(), book.clone(), removed.clone(), *key);
            chip.removed().listen(move |_| {
                let values = items.get();
                let mut book = book.borrow_mut();
                book.sync(&values);
                let event = book
                    .entries
                    .iter()
                    .position(|(k, _)| *k == key)
                    .map(|index| (index, values[index].clone()));
                drop(book);
                if let Some(event) = event {
                    removed.fire(event);
                }
            });
            Box::new(chip)
        });
        self.rows.want(keys.clone(), Some(0), &state, &template);
        // A new row contributes declarations when its commit runs. Do not publish
        // or count a speculative zero-size wrap before that same frame stabilizes.
        if keys
            .iter()
            .any(|key| !self.measurements.borrow().contains_key(key))
        {
            return Some(openapp_widget::StructuralPlacement::new(
                self.rows.placements(|_| None),
            ));
        }
        let dims = keys
            .iter()
            .map(|key| {
                self.measurements
                    .borrow()
                    .get(key)
                    .map(|m| m.size(theme, size))
                    .map_or((0.0, 0.0), |s| (s.width, s.height))
            })
            .collect();
        let input = WrapInputs {
            width: size.width,
            gap: self.gap.resolve(&theme.spacing),
            wrap: self.wrap,
            dims,
        };
        let g = if self.wrap_inputs.borrow().as_ref() == Some(&input) {
            self.prepared_chips.get().expect("cached wrap is published")
        } else {
            let (rects, rows) = wrap_chips(
                &input.dims,
                input.gap,
                input.wrap,
                Rect::new(0.0, 0.0, size.width, size.height),
            );
            let g = Rc::new(ChipGeometry { rects, rows });
            #[cfg(any(test, feature = "__test-support"))]
            self.geometry_evaluations
                .set(self.geometry_evaluations.get() + 1);
            self.prepared_chips.set_detached(g.clone());
            *self.wrap_inputs.borrow_mut() = Some(input);
            g
        };
        Some(openapp_widget::StructuralPlacement::new(
            self.rows.placements(|key| {
                let index = keys.iter().position(|k| k == key)?;
                Some(direction.visual(
                    Rect::new(0.0, 0.0, size.width, size.height),
                    *g.rects.get(index)?,
                ))
            }),
        ))
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let measure = self.intrinsic_measure(theme);
        Some(Box::new(move |input| {
            // The natural size: the solve applies a known height itself (U5-17).
            openapp_widget::Measured::new(measure(input.width))
        }))
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(crate::collection_a11y::item_node_full(
            openapp_a11y::AxRole::Generic,
            None,
            false,
            None,
            None,
        ))
    }
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        use openapp_widget::RowKeys as _;
        let keys = self.item_keys();
        let g = self.prepared_chips.get()?;
        let frame = self.geometry_bounds.local()?;
        let items = (0..keys.len())
            .filter_map(|i| {
                let key = keys.key_at(i)?;
                let r = self.geometry_bounds.visual(
                    Rect::new(0.0, 0.0, frame.size.width, frame.size.height),
                    *g.rects.get(i)?,
                );
                openapp_widget::ax_item(
                    &keys,
                    &key,
                    crate::collection_a11y::item_node_full(
                        openapp_a11y::AxRole::Generic,
                        None,
                        false,
                        None,
                        None,
                    ),
                    Some([r.origin.x, r.origin.y, r.size.width, r.size.height]),
                )
            })
            .collect::<Vec<_>>();
        Some(openapp_widget::ax_items(&keys, items))
    }
}

fn wrap_chips<S>(
    dims: &[(f32, f32)],
    gap: f32,
    wrap: bool,
    container: Rect<S>,
) -> (Vec<Rect<S>>, usize) {
    let gap = openapp_geo::finitize_length(gap);
    let mut rects = Vec::with_capacity(dims.len());
    if dims.is_empty() {
        return (rects, 0);
    }
    let max_x = container.origin.x + container.size.width;
    let mut cursor_x = container.origin.x;
    let mut cursor_y = container.origin.y;
    let mut row_height: f32 = 0.0;
    let mut row_count: usize = 1;
    for &(w, h) in dims.iter() {
        let w = openapp_geo::finitize_length(w);
        let h = openapp_geo::finitize_length(h);
        // Wrap if needed.
        if wrap && cursor_x > container.origin.x && cursor_x + w > max_x {
            cursor_x = container.origin.x;
            cursor_y += row_height.max(h) + gap;
            row_height = 0.0;
            row_count += 1;
        }
        let r = Rect {
            origin: Point::new(cursor_x, cursor_y),
            size: Size {
                width: w,
                height: h,
            },
        };
        rects.push(r);
        cursor_x += w + gap;
        if h > row_height {
            row_height = h;
        }
    }
    (rects, row_count)
}

/// The wrap extent a chip layout commits as its height — the last chip
/// rect's bottom edge (group.rs `:244-249`). `0.0` for an empty layout.
fn wrap_extent<S>(rects: &[Rect<S>]) -> f32 {
    rects
        .last()
        .map(|r| r.origin.y + r.size.height)
        .unwrap_or(0.0)
}

#[cfg(test)]
mod direct_region_contract {
    use super::*;
    fn bounds(w: f32) -> Rect {
        Rect {
            origin: Point::new(17.0, 23.0),
            size: Size {
                width: w,
                height: 100.0,
            },
        }
    }
    #[test]
    fn direct_region_wrap_preserves_natural_oversize() {
        let (r, n) = wrap_chips(&[(200.0, 20.0)], 4.0, true, bounds(10.0));
        assert_eq!(n, 1);
        assert_eq!(r[0].size.width, 200.0);
    }
    #[test]
    fn direct_region_wrap_unbounded_measurement() {
        let (r, n) = wrap_chips(&[(50.0, 20.0); 3], 4.0, true, bounds(f32::INFINITY));
        assert_eq!(n, 1);
        assert_eq!(r[2].origin.x, 125.0);
    }
    #[test]
    fn direct_region_wrap_invalid_children() {
        let (r, n) = wrap_chips(
            &[(f32::NAN, -1.0), (20.0, 10.0)],
            f32::NAN,
            true,
            bounds(100.0),
        );
        assert_eq!(n, 1);
        assert_eq!(
            r[0].size,
            Size {
                width: 0.0,
                height: 0.0
            }
        );
        assert_eq!(r[1].origin, Point::new(17.0, 23.0));
    }
    #[test]
    fn direct_region_wrap_empty() {
        let (r, n) = wrap_chips(&[], 4.0, true, bounds(100.0));
        assert!(r.is_empty());
        assert_eq!(n, 0);
    }
}

#[cfg(test)]
mod mounted_geometry_controls {
    use super::*;
    use openapp_platform::headless::HeadlessHarness;
    use openapp_widget::WidgetApp;
    use openapp_widget::{Sizable as _, Styled as _};
    fn scene(icons: bool) -> (HeadlessHarness<WidgetApp>, Signal<openapp_geo::Insets>) {
        let padding = Signal::new(openapp_geo::Insets {
            left: 100.0,
            top: 200.0,
            ..Default::default()
        });
        let shift = padding.clone();
        let app = WidgetApp::new_once(move || {
            let group = ChipGroup::new(Signal::new(vec!["A", "Longer"]))
                .chip_builder(move |label| {
                    let chip = super::super::chip_widget::chip(*label).removable(true);
                    if icons { chip.icon(openapp_paint::Icon::template(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M1 1 L9 5 L1 9 Z"/></svg>"#).unwrap()) }
                    else { chip }
                }).width(400.0).height(80.0);
            WidgetApp::root(crate::container().padding(padding).body(group))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 650.0,
            height: 350.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..5 {
            h.tick();
        }
        (h, shift)
    }
    fn read<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&ChipGroup<&'static str>) -> R) -> R {
        let id = h.find(openapp_platform::query::Query::of::<ChipGroup<&'static str>>())[0].owner;
        let arena = h.app().runtime(h.window_id()).unwrap().arena();
        f((arena.get(id).unwrap() as &dyn std::any::Any)
            .downcast_ref()
            .unwrap())
    }
    #[test]
    fn pointer_readers_share_the_bundle_and_its_vector_allocations() {
        crate::test_worker::on_main(|| {
            let (mut h, padding) = scene(false);
            let first = read(&h, |g| g.prepared_chips.get().unwrap());
            assert_eq!(first.rects.len(), 2);
            let evaluations = read(&h, |g| g.geometry_evaluations_for_test());
            for _ in 0..32 {
                h.mouse_move(openapp_geo::Point::new(101.0, 201.0));
                read(&h, |g| {
                    assert_eq!(
                        g.item_geometry().position_at(Point::new(101.0, 201.0)),
                        Some(0)
                    );
                    let same = g.prepared_chips.get().unwrap();
                    assert!(Rc::ptr_eq(&first, &same));
                    assert_eq!(first.rects.as_ptr(), same.rects.as_ptr());
                });
            }
            assert_eq!(read(&h, |g| g.geometry_evaluations_for_test()), evaluations);
            let prepared = read(&h, |g| g.prepared_chips.clone());
            let reads = Rc::new(Cell::new(0));
            let counted = reads.clone();
            let consumer = openapp_signals::derived_with_eq(
                |a, b| a == b,
                move || {
                    counted.set(counted.get() + 1);
                    prepared.get().map(|g| g.rows)
                },
            );
            assert_eq!(consumer.get(), Some(1));
            let before = reads.get();
            padding.set(openapp_geo::Insets {
                left: 120.0,
                top: 240.0,
                ..Default::default()
            });
            for _ in 0..3 {
                h.tick();
            }
            let moved = read(&h, |g| g.prepared_chips.get().unwrap());
            assert_eq!(moved.rects, first.rects);
            assert!(
                Rc::ptr_eq(&first, &moved),
                "translation retains logical geometry"
            );
            assert_eq!(consumer.get(), Some(1));
            assert_eq!(reads.get(), before);
        });
    }
    #[test]
    fn live_direction_moves_chip_paint_and_both_hit_regions_without_rewrap() {
        crate::test_worker::on_main(|| {
            use openapp_geo::LayoutDirection;
            use openapp_paint::test_support::{MockPainter, PaintCall};
            let (mut h, _) = scene(true);
            let logical = read(&h, |g| g.prepared_chips.get().unwrap());
            let evaluations = read(&h, |g| g.geometry_evaluations_for_test());
            for direction in [
                LayoutDirection::Ltr,
                LayoutDirection::Rtl,
                LayoutDirection::Ltr,
            ] {
                let window = h.window_id();
                h.app_mut().set_layout_direction(window, direction);
                for _ in 0..3 {
                    h.tick();
                }
                let rt = h.app_mut().runtime_mut(window).unwrap();
                let mut painter = MockPainter::new();
                rt.mark_window_paint_dirty_for_test();
                rt.paint(&mut painter);
                let ids = rt.find(openapp_platform::query::Query::of::<Chip>());
                let group_id =
                    rt.find(openapp_platform::query::Query::of::<ChipGroup<&'static str>>())[0];
                let bounds = rt.bounds_snapshot_for_test();
                let arena = rt.arena();
                let group = (arena.get(group_id).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<ChipGroup<&'static str>>()
                    .unwrap();
                for (index, id) in ids.iter().enumerate() {
                    let chip = (arena.get(*id).unwrap() as &dyn std::any::Any)
                        .downcast_ref::<Chip>()
                        .unwrap();
                    let rect = bounds.iter().find(|(node, _)| node == id).unwrap().1;
                    let region = Rect::<Local>::new(0.0, 0.0, rect.size.width, rect.size.height);
                    let local = direction.visual(region, chip.dismiss_rect_in(region));
                    let dismiss = Rect::<Committed>::new(
                        rect.origin.x + local.origin.x,
                        rect.origin.y + local.origin.y,
                        local.size.width,
                        local.size.height,
                    );
                    let paragraph = &painter.paragraph_records[index];
                    let left = paragraph.origin.x;
                    let right = left + paragraph.intrinsic_size.width;
                    assert!(
                        right <= dismiss.origin.x || left >= dismiss.origin.x + dismiss.size.width,
                        "label does not overlap actual dismiss disc"
                    );
                    let icon = painter.image_rects[index];
                    assert!(
                        icon.origin.x + icon.size.width <= left || icon.origin.x >= right,
                        "icon reserves space beside label"
                    );
                    assert!(
                        icon.origin.x + icon.size.width <= dismiss.origin.x
                            || icon.origin.x >= dismiss.origin.x + dismiss.size.width,
                        "icon and dismiss do not overlap"
                    );
                    if direction.is_rtl() {
                        assert!(icon.origin.x >= right);
                    } else {
                        assert!(icon.origin.x + icon.size.width <= left);
                    }
                    assert_eq!(
                        group.item_geometry().position_at(Point::new(
                            rect.origin.x + rect.size.width * 0.5,
                            rect.origin.y + rect.size.height * 0.5
                        )),
                        Some(index)
                    );
                    assert!(dismiss.contains(Point::new(
                        dismiss.origin.x + dismiss.size.width * 0.5,
                        dismiss.origin.y + dismiss.size.height * 0.5
                    )));
                    let same = |a: &Rect<Committed>, b: &Rect<Committed>| {
                        (a.origin.x - b.origin.x).abs() <= 1e-3
                            && (a.origin.y - b.origin.y).abs() <= 1e-3
                            && (a.size.width - b.size.width).abs() <= 1e-3
                            && (a.size.height - b.size.height).abs() <= 1e-3
                    };
                    assert!(painter.calls.iter().any(|c| matches!(c,PaintCall::FillRrect {rect:painted,..} if same(painted,&rect))));
                    // The disc's paint includes the intentional circle extent;
                    // hit region and paint share the actual chip's geometry.
                    assert!(painter.calls.iter().any(|c| matches!(c,PaintCall::FillRrect {rect:painted,..} if same(painted,&dismiss))));
                }
                drop(arena);
                if direction.is_rtl() {
                    read(&h, |g| {
                        assert_eq!(
                            g.item_geometry().position_at(Point::new(101.0, 201.0)),
                            None,
                            "old leading allocation no longer hits"
                        )
                    });
                }
                assert!(Rc::ptr_eq(
                    &logical,
                    &read(&h, |g| g.prepared_chips.get().unwrap())
                ));
                assert_eq!(
                    read(&h, |g| g.geometry_evaluations_for_test()),
                    evaluations,
                    "direction changes transform, not wrapping"
                );
            }
        });
    }
}

type ChipTarget = (
    ReadSignal<Option<WidgetId>>,
    openapp_widget::MaybeSignal<bool>,
);
#[derive(Clone)]
pub(crate) struct ChipFocus<T: Clone + Eq + 'static> {
    keys: Rc<RefCell<ChipKeys<T>>>,
    targets: Rc<RefCell<HashMap<u64, ChipTarget>>>,
    requester: Rc<RefCell<Option<openapp_widget::FocusRequester>>>,
    #[allow(clippy::type_complexity)]
    exit: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
}
impl<T: Clone + Eq + 'static> ChipFocus<T> {
    fn request(&self, key: u64) -> bool {
        let id = self
            .targets
            .borrow()
            .get(&key)
            .and_then(|(id, enabled)| enabled.peek().then(|| id.peek()).flatten());
        if let (Some(id), Some(focus)) = (id, *self.requester.borrow()) {
            focus.request(id);
            true
        } else {
            false
        }
    }
    pub(crate) fn last(&self) -> bool {
        let keys = self
            .keys
            .borrow()
            .entries
            .iter()
            .map(|(k, _)| *k)
            .collect::<Vec<_>>();
        keys.into_iter().rev().any(|key| self.request(key))
    }
    pub(crate) fn after_removal(&self, value: &T) {
        let entries = self.keys.borrow().entries.clone();
        let Some(index) = entries.iter().position(|(_, v)| v == value) else {
            return;
        };
        if entries
            .iter()
            .skip(index + 1)
            .chain(entries[..index].iter().rev())
            .any(|(key, _)| self.request(*key))
        {
            return;
        }
        if let Some(exit) = self.exit.borrow().as_ref() {
            exit()
        }
    }
    fn navigate(&self, target: Option<WidgetId>, step: crate::row_cursor::RowStep) -> EventResult {
        use crate::row_cursor::{RowCursor, RowStep};
        let keys = self
            .keys
            .borrow()
            .entries
            .iter()
            .map(|(k, _)| *k)
            .collect::<Vec<_>>();
        let current =
            self.targets.borrow().iter().find_map(|(key, (id, _))| {
                (id.peek() == target && target.is_some()).then_some(*key)
            });
        let Some(current) = current else {
            return EventResult::Ignored;
        };
        let enabled = |index: usize| {
            self.targets
                .borrow()
                .get(&keys[index])
                .is_some_and(|(_, enabled)| enabled.peek())
        };
        let at_end = matches!(step, RowStep::Next)
            && !keys
                .iter()
                .position(|k| *k == current)
                .is_some_and(|i| (i + 1..keys.len()).any(enabled));
        if at_end {
            if let Some(exit) = self.exit.borrow().as_ref() {
                exit();
                return EventResult::Handled;
            }
        }
        let next = std::cell::Cell::new(Some(current));
        let cursor = RowCursor::bind(|_| next.get(), |key| next.set(key), false);
        cursor.step(keys.as_slice(), step, 1, enabled);
        if let Some(key) = next.get() {
            self.request(key);
        }
        EventResult::Handled
    }
}
