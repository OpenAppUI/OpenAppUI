//! Owned, once-only geometry binding declarations.
use crate::{GeometryBounds, PreparedGeometry};
use openapp_geo::{LayoutDirection, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{ReadSignal, Signal};
use std::rc::Rc;

/// One equality-gated cascade publication, shared with the preparation key.
#[derive(Clone, Debug)]
pub(crate) struct GeometryStyle {
    pub(crate) style: openapp_style::ComputedStyle,
    pub(crate) app_theme: Option<Rc<openapp_style::Theme>>,
}
impl PartialEq for GeometryStyle {
    fn eq(&self, other: &Self) -> bool {
        self.style == other.style
            && match (&self.app_theme, &other.app_theme) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Read-only geometry inputs for one mount or explicit detached fixture.
/// Bounds and direction are source handles, never copied rectangle/direction
/// state. Inline bounds projections preserve the receiving owner's identity.
#[derive(Clone)]
pub struct GeometryBinding {
    pub(crate) bounds: ReadSignal<Option<Rect>>,
    pub(crate) direction: ReadSignal<LayoutDirection>,
    pub(crate) style: ReadSignal<Option<GeometryStyle>>,
    pub(crate) pseudo: Rc<dyn Fn() -> Option<ReadSignal<crate::PseudoBits>>>,
    pub(crate) owner: Option<GeometryOwner>,
    pub(crate) paint_fixture: Option<openapp_paint::PaintOwnerKey>,
}
#[derive(Clone)]
pub(crate) struct GeometryOwner {
    pub(crate) window: WindowId,
    pub(crate) widget: WidgetId,
    pub(crate) bounds_identity: Rc<()>,
}

impl GeometryOwner {
    pub(crate) fn paint_key(&self) -> openapp_paint::PaintOwnerKey {
        openapp_paint::PaintOwnerKey::in_domain(
            self.bounds_identity.clone(),
            self.widget.raw().get(),
        )
    }
}

impl GeometryBinding {
    pub(crate) fn mounted(
        bounds: ReadSignal<Option<Rect>>,
        direction: ReadSignal<LayoutDirection>,
        style: ReadSignal<Option<GeometryStyle>>,
        pseudo: Rc<dyn Fn() -> Option<ReadSignal<crate::PseudoBits>>>,
        window: WindowId,
        widget: WidgetId,
        bounds_identity: Rc<()>,
    ) -> Self {
        Self {
            bounds,
            direction,
            style,
            pseudo,
            paint_fixture: None,
            owner: Some(GeometryOwner {
                window,
                widget,
                bounds_identity,
            }),
        }
    }
    /// Bind a fixture's explicit direction source without claiming a window.
    pub fn detached(
        bounds: ReadSignal<Option<Rect>>,
        direction: ReadSignal<LayoutDirection>,
    ) -> Self {
        Self::detached_with_style(bounds, direction, Signal::new(None).read_only())
    }
    /// An explicit fixture supplies the same computed-style input its geometry
    /// and paint use. No theme/default snapshot is invented by this binding.
    pub fn detached_with_style(
        bounds: ReadSignal<Option<Rect>>,
        direction: ReadSignal<LayoutDirection>,
        style: ReadSignal<Option<openapp_style::ComputedStyle>>,
    ) -> Self {
        let publication = openapp_signals::derived_with_eq(
            |a, b| a == b,
            move || {
                style.get().map(|style| GeometryStyle {
                    style,
                    app_theme: None,
                })
            },
        );
        let bits = Signal::new(0).read_only();
        Self {
            bounds,
            direction,
            style: publication,
            pseudo: Rc::new(move || Some(bits.clone())),
            owner: None,
            paint_fixture: None,
        }
    }
    /// Explicit detached inputs: computed cascade, matching application theme,
    /// and fixture-produced pseudo state. No production state is copied.
    /// Framework-internal: the pseudo state is raw `__runtime-internal` bits.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    pub fn detached_with_theme(
        bounds: ReadSignal<Option<Rect>>,
        direction: ReadSignal<LayoutDirection>,
        style: ReadSignal<Option<openapp_style::ComputedStyle>>,
        app_theme: ReadSignal<Option<Rc<openapp_style::Theme>>>,
        pseudo: ReadSignal<crate::PseudoBits>,
    ) -> Self {
        let publication = openapp_signals::derived_with_eq(
            |a, b| a == b,
            move || {
                Some(GeometryStyle {
                    style: style.get()?,
                    app_theme: app_theme.get(),
                })
            },
        );
        Self {
            bounds,
            direction,
            style: publication,
            pseudo: Rc::new(move || Some(pseudo.clone())),
            owner: None,
            paint_fixture: None,
        }
    }
    /// Project only the bounds channel of an inline engine, retaining direction
    /// and owner. The closure derives from the canonical input source.
    pub fn map_bounds(
        mut self,
        make: impl FnOnce(ReadSignal<Option<Rect>>) -> ReadSignal<Option<Rect>>,
    ) -> Self {
        self.bounds = make(self.bounds);
        self
    }
}
impl From<ReadSignal<Option<Rect>>> for GeometryBinding {
    fn from(bounds: ReadSignal<Option<Rect>>) -> Self {
        // Compatibility for explicit detached fixtures; Runtime never enters
        // through this spelling. A fixture already owns a reactive scope.
        Self::detached(bounds, Signal::new(LayoutDirection::Ltr).read_only())
    }
}

/// Geometry capability declared at mounting, never polled during dispatch.
/// Ordinary bounds sinks do not allocate a callback. Specialized factories run
/// once at an existing runtime binding boundary, in the mounted signal scope.
pub struct GeometryMount(Binding, Vec<WidgetId>);
enum Binding {
    Prepare,
    Bounds(GeometryBounds),
    Custom(Box<dyn FnOnce(GeometryBinding) -> GeometryUnbind>),
}

/// What one [`GeometryMount::bind`] connected, cleared when the mounted node
/// is removed. The runtime keeps it in the node's capability
/// record and runs it on removal, so every handle a mount bound is unbound
/// again and a re-mount binds it afresh. A detached fixture may drop it: its
/// handles then stay bound to the fixture's source.
pub struct GeometryUnbind(Vec<Box<dyn FnOnce()>>);

impl GeometryUnbind {
    pub(crate) fn none() -> Self {
        Self(Vec::new())
    }
    fn one(unbind: impl FnOnce() + 'static) -> Self {
        Self(vec![Box::new(unbind)])
    }
    fn join(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }
    /// Clear every handle this bind connected.
    pub(crate) fn run(self) {
        for unbind in self.0 {
            unbind();
        }
    }
    /// A custom test binding that connects no mount-bound handle.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn nothing() -> Self {
        Self::none()
    }
}
impl GeometryMount {
    /// Prepare using GeometryCtx and the supplied rectangle, with no bounds channel.
    pub fn prepare() -> Self {
        Self(Binding::Prepare, Vec::new())
    }
    /// Connect an existing shared handle to the canonical read-only bounds source.
    pub fn bounds(sink: &GeometryBounds) -> Self {
        Self(Binding::Bounds(sink.clone()), Vec::new())
    }
    /// Specialized once-only binding. Capture owned handles, never widget borrows.
    /// The binding returns what it connected — the [`GeometryUnbind`] of the
    /// child declarations it binds — so removal clears it.
    pub fn bind_with(bind: impl FnOnce(GeometryBinding) -> GeometryUnbind + 'static) -> Self {
        Self(Binding::Custom(Box::new(bind)), Vec::new())
    }
    /// Connect another sink to the same source, without a second bounds channel.
    pub fn also_bounds(self, sink: &GeometryBounds) -> Self {
        self.and(Self::bounds(sink))
    }
    /// Compose internal geometry bindings under one mounted identity.
    pub fn and(mut self, mut other: Self) -> Self {
        let mut children = std::mem::take(&mut self.1);
        for child in std::mem::take(&mut other.1) {
            if !children.contains(&child) {
                children.push(child);
            }
        }
        let mut joined = if !self.needs_bounds() {
            other
        } else if !other.needs_bounds() {
            self
        } else {
            Self::bind_with(move |source| self.bind(source.clone()).join(other.bind(source)))
        };
        joined.1 = children;
        joined
    }
    /// Observe a mounted direct child's canonical allocation during preparation.
    /// Ensures that the canonical entry is reactive (another child consumer
    /// may already have promoted it). Reads through `GeometryCtx::child_bounds`
    /// invalidate and schedule this
    /// owner's preparation when the child's allocation changes. Detached binding
    /// does not install child observations.
    pub fn observe_child(mut self, child: WidgetId) -> Self {
        if !self.1.contains(&child) {
            self.1.push(child);
        }
        self
    }
    pub(crate) fn observed_children(&self) -> &[WidgetId] {
        &self.1
    }
    /// Install an existing derived-output sink. Only derived consumers need shared storage.
    pub fn derived<T: Clone + 'static>(
        sink: &Rc<PreparedGeometry<T>>,
        make: impl FnOnce(ReadSignal<Option<Rect>>) -> ReadSignal<Option<T>> + 'static,
    ) -> Self {
        let sink = Rc::clone(sink);
        Self::bind_with(move |source| {
            let output = make(source.bounds);
            #[cfg(any(test, feature = "__test-support"))]
            let observation = source.owner.as_ref().map(|owner| {
                crate::geometry_discovery_probe::register_derived(
                    (owner.window.raw().get(), owner.widget.raw().get()),
                    output.id(),
                )
            });
            sink.bind(output);
            GeometryUnbind::one(move || {
                sink.unbind();
                #[cfg(any(test, feature = "__test-support"))]
                drop(observation);
            })
        })
    }
    pub(crate) fn needs_bounds(&self) -> bool {
        !matches!(self.0, Binding::Prepare)
    }
    /// Bind an explicit detached fixture without running its general mount lifecycle.
    /// Mounted widgets are bound by Runtime; consuming the declaration enforces once-only use.
    /// Returns what it connected; the runtime runs it when the node is removed.
    pub fn bind(self, source: impl Into<GeometryBinding>) -> GeometryUnbind {
        let source = source.into();
        match self.0 {
            Binding::Prepare => GeometryUnbind::none(),
            Binding::Bounds(sink) => {
                sink.bind_geometry(source);
                GeometryUnbind::one(move || sink.unbind())
            }
            Binding::Custom(bind) => bind(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_signals::{Signal, SignalRuntime};
    use std::cell::Cell;

    #[test]
    fn child_observations_survive_composition_without_duplicate_sources() {
        // Fixture id: descriptor-only test, never inserted or resolved.
        let a = WidgetId::from_raw(std::num::NonZeroU64::new(101).unwrap());
        // Fixture id: descriptor-only test, never inserted or resolved.
        let b = WidgetId::from_raw(std::num::NonZeroU64::new(102).unwrap());
        let sink = GeometryBounds::default();
        let mount = GeometryMount::prepare().observe_child(a).and(
            GeometryMount::bounds(&sink)
                .observe_child(b)
                .observe_child(a),
        );
        assert_eq!(mount.observed_children(), &[a, b]);
        assert!(mount.needs_bounds());
    }
    #[test]
    fn derived_work_counts_equal_output_and_retires_per_window_binding() {
        crate::runtime::tests_support::on_main(|| {
            // Fixture id: explicit owner-key collision control across windows.
            let id = WidgetId::from_raw(std::num::NonZeroU64::new(123).unwrap());
            let value = Signal::new(1_u32);
            let make = |window: u64| {
                let sink = Rc::new(PreparedGeometry::default());
                let input = value.clone();
                let mount = GeometryMount::derived(&sink, move |_| {
                    openapp_signals::derived_with_eq(|a, b| a == b, move || Some(input.get() % 2))
                });
                let binding = GeometryBinding::mounted(
                    Signal::new(Some(Rect::new(0.0, 0.0, 20.0, 20.0))).read_only(),
                    Signal::new(LayoutDirection::Ltr).read_only(),
                    Signal::new_shared_payload(None).read_only(),
                    Rc::new(|| None),
                    WindowId::from_raw(std::num::NonZeroU64::new(window).unwrap()),
                    id,
                    Rc::new(()),
                );
                (sink, mount.bind(binding))
            };
            let (a, unbind_a) = make(71);
            let (b, unbind_b) = make(72);
            SignalRuntime::settle_derived();
            let before = crate::geometry_discovery_probe::derived_counts();
            value.set(3);
            SignalRuntime::settle_derived();
            let after = crate::geometry_discovery_probe::derived_counts();
            for window in [71, 72] {
                let key = (window, id.raw().get());
                assert_eq!(after[&key] - before[&key], 1);
            }
            assert_eq!(a.get(), Some(1));
            assert_eq!(b.get(), Some(1));
            unbind_a.run();
            assert!(!crate::geometry_discovery_probe::derived_counts()
                .contains_key(&(71, id.raw().get())));
            assert!(crate::geometry_discovery_probe::derived_counts()
                .contains_key(&(72, id.raw().get())));
            unbind_b.run();
            let (_a, rebound) = make(71);
            assert_eq!(
                crate::geometry_discovery_probe::derived_counts()[&(71, id.raw().get())],
                0
            );
            rebound.run();
            assert!(!crate::geometry_discovery_probe::derived_counts()
                .contains_key(&(71, id.raw().get())));
        });
    }
    #[test]
    fn prepare_only_needs_no_channel() {
        assert!(!GeometryMount::prepare().needs_bounds());
    }
    #[test]
    fn bounds_source_absence_change_and_retirement_are_shared() {
        let sink = GeometryBounds::default();
        let source = Signal::new(None);
        GeometryMount::bounds(&sink).bind(source.read_only());
        assert_eq!(sink.get(), None);
        let rect = Rect::new(1.0, 2.0, 3.0, 4.0);
        source.set(Some(rect));
        assert_eq!(sink.get(), Some(rect));
        source.set(None);
        assert_eq!(sink.get(), None);
    }
    /// **An effect that reads an UNBOUND handle re-runs when it binds.** A
    /// widget mints effects before it is mounted (a menu's anchor bridge);
    /// the runtime binds the handle later. `get()` on an unbound handle must
    /// still subscribe — to the bind itself — or the effect keeps its
    /// pre-mount `None` forever (the MenuButton keyboard-open anchor bug).
    #[test]
    fn an_effect_reading_an_unbound_handle_reruns_when_it_binds() {
        let sink = GeometryBounds::default();
        let seen = Rc::new(Cell::new(None));
        let runs = Rc::new(Cell::new(0));
        let (s, k, r) = (sink.clone(), seen.clone(), runs.clone());
        let _effect = openapp_signals::guarded_root_effect(move || {
            r.set(r.get() + 1);
            k.set(s.get());
        });
        SignalRuntime::flush();
        let before = runs.get();
        assert_eq!(seen.get(), None, "an unbound handle reads None");
        let rect = Rect::new(5.0, 6.0, 70.0, 80.0);
        let source = Signal::new(Some(rect));
        GeometryMount::bounds(&sink).bind(source.read_only());
        SignalRuntime::flush();
        assert!(
            runs.get() > before,
            "binding the handle must re-run an effect that read it unbound"
        );
        assert_eq!(seen.get(), Some(rect), "the re-run sees the bound rect");
    }
    #[test]
    fn composed_sinks_observe_one_source() {
        let a = GeometryBounds::default();
        let b = GeometryBounds::default();
        let source = Signal::new(None);
        GeometryMount::bounds(&a)
            .also_bounds(&b)
            .bind(source.read_only());
        source.set(Some(Rect::new(3.0, 4.0, 5.0, 6.0)));
        assert_eq!(a.get(), b.get());
        assert!(a.get().is_some());
    }
    #[test]
    fn factory_is_deferred_and_consumed_once() {
        let calls = Rc::new(Cell::new(0));
        let c = calls.clone();
        let mount = GeometryMount::bind_with(move |_| {
            c.set(c.get() + 1);
            GeometryUnbind::nothing()
        });
        assert_eq!(calls.get(), 0);
        mount.bind(Signal::new(None).read_only());
        assert_eq!(calls.get(), 1);
    }
    #[test]
    fn dropping_pending_factory_releases_captures_without_invocation() {
        let token = Rc::new(());
        let weak = Rc::downgrade(&token);
        let mount = GeometryMount::bind_with(move |_| {
            drop(token);
            #[allow(unreachable_code)]
            {
                panic!("must not run");
                GeometryUnbind::nothing()
            }
        });
        assert!(weak.upgrade().is_some());
        drop(mount);
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn derived_binding_reacts_without_recreating_factory() {
        let sink = Rc::new(PreparedGeometry::default());
        let source = Signal::new(Some(Rect::new(0.0, 0.0, 10.0, 4.0)));
        let weight = Signal::new(2.0);
        let input = weight.clone();
        GeometryMount::derived(&sink, move |bounds| {
            openapp_signals::derived_with_eq(
                |a, b| a == b,
                move || bounds.get().map(|r| r.size.width * input.get()),
            )
        })
        .bind(source.read_only());
        SignalRuntime::settle_derived();
        assert_eq!(sink.get(), Some(20.0));
        weight.set(3.0);
        SignalRuntime::settle_derived();
        assert_eq!(sink.get(), Some(30.0));
        sink.set_detached(99.0);
        assert_eq!(sink.get(), Some(30.0));
        source.set(None);
        SignalRuntime::settle_derived();
        assert_eq!(sink.get(), None);
    }

    /// **An effect that reads UNPREPARED derived geometry re-runs when mount
    /// binds it**. A widget can mint an effect over its prepared
    /// output before it is mounted; the runtime binds the derived source later.
    /// An unprepared read must subscribe to the bind, or the effect keeps its
    /// pre-mount `None` forever — the GeometryBounds bug, in the second
    /// mount-filled cell of this module.
    #[test]
    fn an_effect_reading_unprepared_geometry_reruns_when_it_binds() {
        let sink: Rc<PreparedGeometry<f32>> = Rc::new(PreparedGeometry::default());
        let seen = Rc::new(Cell::new(None));
        let runs = Rc::new(Cell::new(0));
        let (s, k, r) = (Rc::clone(&sink), seen.clone(), runs.clone());
        let _effect = openapp_signals::guarded_root_effect(move || {
            r.set(r.get() + 1);
            k.set(s.get());
        });
        SignalRuntime::flush();
        let before = runs.get();
        assert_eq!(seen.get(), None, "unprepared geometry reads None");
        let source = Signal::new(Some(Rect::new(0.0, 0.0, 12.0, 4.0)));
        GeometryMount::derived(&sink, |bounds| {
            openapp_signals::derived_with_eq(
                |a, b| a == b,
                move || bounds.get().map(|r| r.size.width),
            )
        })
        .bind(source.read_only());
        SignalRuntime::settle_derived();
        SignalRuntime::flush();
        assert!(
            runs.get() > before,
            "binding the derived source must re-run an effect that read it unprepared"
        );
        assert_eq!(seen.get(), Some(12.0), "the re-run sees the bound output");
    }
    #[test]
    fn mounted_direction_binding_is_shared_projected_and_retired_without_bounds_dirt() {
        crate::runtime::tests_support::on_main(|| {
            let sink = GeometryBounds::default();
            let projected = GeometryBounds::default();
            let bounds = Signal::new(Some(Rect::new(3.0, 4.0, 50.0, 60.0)));
            let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
            let window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(60145).unwrap());
            struct Identity;
            impl crate::Renderable for Identity {
                fn paint(&self, _: &mut crate::PaintCtx<'_>, _: Rect) {}
            }
            impl crate::Widget for Identity {
                fn intrinsic_size(
                    &self,
                    _: &crate::MeasureCtx<'_>,
                ) -> Option<crate::IntrinsicSize> {
                    Some(crate::IntrinsicSize::new(Default::default()))
                }
                fn style_properties(&self) -> Option<&crate::StyleProps> {
                    None
                }
            }
            let mut arena = crate::WidgetArena::new();
            let (widget, _) = arena.insert_dyn(Box::new(Identity));
            let runs = Rc::new(Cell::new(0));
            let seen = Rc::new(Cell::new(None));
            let (reader, count, value) = (sink.clone(), runs.clone(), seen.clone());
            let _effect = openapp_signals::guarded_root_effect(move || {
                count.set(count.get() + 1);
                value.set(reader.direction());
            });
            SignalRuntime::flush();
            assert_eq!(seen.get(), None);
            let other = projected.clone();
            let declaration =
                GeometryMount::bounds(&sink).and(GeometryMount::bind_with(move |source| {
                    GeometryMount::bounds(&other).bind(source.map_bounds(|bounds| {
                        openapp_signals::derived_with_eq(
                            |a, b| a == b,
                            move || {
                                bounds.get().map(|rect| {
                                    Rect::new(
                                        rect.origin.x + 2.0,
                                        rect.origin.y,
                                        10.0,
                                        rect.size.height,
                                    )
                                })
                            },
                        )
                    }))
                }));
            let unbind = declaration.bind(GeometryBinding::mounted(
                bounds.read_only(),
                direction.read_only(),
                Signal::new_shared_payload(None).read_only(),
                {
                    let bits = Signal::new(0).read_only();
                    Rc::new(move || Some(bits.clone()))
                },
                window,
                widget,
                Rc::new(()),
            ));
            SignalRuntime::settle_derived();
            SignalRuntime::flush();
            assert_eq!(seen.get(), Some(openapp_geo::LayoutDirection::Ltr));
            assert_eq!(projected.get(), Some(Rect::new(5.0, 4.0, 10.0, 60.0)));
            let before = runs.get();
            bounds.set(Some(Rect::new(7.0, 8.0, 70.0, 80.0)));
            SignalRuntime::settle_derived();
            SignalRuntime::flush();
            assert_eq!(
                runs.get(),
                before,
                "direction-only readers do not subscribe to rectangle movement"
            );
            assert_eq!(projected.get(), Some(Rect::new(9.0, 8.0, 10.0, 80.0)));
            direction.set(openapp_geo::LayoutDirection::Rtl);
            SignalRuntime::flush();
            assert_eq!(runs.get(), before + 1);
            assert_eq!(seen.get(), Some(openapp_geo::LayoutDirection::Rtl));
            assert_eq!(projected.direction(), seen.get());
            unbind.run();
            SignalRuntime::flush();
            assert_eq!(sink.get(), None);
            assert_eq!(projected.get(), None);
            assert_eq!(sink.direction(), None);
            assert_eq!(projected.direction(), None);
            assert_eq!(seen.get(), None);
        });
    }
}

#[test]
fn owner_local_visual_rectangle_uses_live_direction_and_single_owner_origin() {
    crate::runtime::tests_support::on_main(|| {
        use openapp_geo::space::{Committed, Rect as SpaceRect};
        let owner = GeometryBounds::default();
        let bounds = Signal::new(Some(SpaceRect::<Committed>::new(40.25, 70.5, 120.0, 40.0)));
        let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
        let unbind = GeometryMount::bounds(&owner).bind(GeometryBinding::detached(
            bounds.read_only(),
            direction.read_only(),
        ));
        let region = SpaceRect::<Committed>::new(43.25, 72.5, 90.0, 20.0);
        let rectangle = SpaceRect::<Committed>::new(50.25, 74.5, 10.0, 5.0);
        let local_region = owner.to_local_rect(region);
        let local_rectangle = owner.to_local_rect(rectangle);
        assert_eq!(local_rectangle.origin.x, 10.0);
        assert_eq!(local_rectangle.origin.y, 4.0);
        assert_eq!(
            owner.to_committed_visual_rect(owner.visual(local_region, local_rectangle)),
            rectangle
        );
        direction.set(openapp_geo::LayoutDirection::Rtl);
        assert_eq!(
            owner.to_committed_visual_rect(owner.visual(local_region, local_rectangle)),
            SpaceRect::<Committed>::new(116.25, 74.5, 10.0, 5.0),
            "subregion reflects, owner origin added once"
        );
        bounds.set(Some(SpaceRect::<Committed>::new(
            140.25, 170.5, 120.0, 40.0,
        )));
        assert_eq!(
            owner.to_committed_visual_rect(owner.visual(local_region, local_rectangle)),
            SpaceRect::<Committed>::new(216.25, 174.5, 10.0, 5.0),
            "new canonical origin without reprepare"
        );
        unbind.run();
        assert!(!owner.is_bound());
        assert_eq!(
            owner.peek(),
            None,
            "retirement disconnects canonical bounds"
        );
        assert_eq!(owner.direction(), None, "retirement disconnects direction");
        let retired = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            owner.to_local_rect(rectangle)
        }));
        assert_eq!(
            retired.is_err(),
            cfg!(debug_assertions),
            "unprepared geometry follows the documented debug-only guard"
        );
        if let Ok(local) = retired {
            assert_eq!(
                (local.origin.x, local.origin.y),
                (rectangle.origin.x, rectangle.origin.y),
                "release retains require_prepared's documented origin-zero fallback"
            );
        }
    });
}
