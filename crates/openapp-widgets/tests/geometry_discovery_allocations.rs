//! Calling-thread allocation counts for real geometry preparation, separate
//! from timing. Requested bytes include realloc's new size, not live/peak memory.
use openapp_geo::Size;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::geometry_discovery_probe::{self as probe, Mode};
use openapp_widget::{EventCtx, GeometryCtx, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::Column;
use openapp_widgets_testkit::on_main;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Default, Debug)]
struct Allocations {
    allocs: u64,
    reallocs: u64,
    requested_bytes: u64,
}
const ZERO: Allocations = Allocations {
    allocs: 0,
    reallocs: 0,
    requested_bytes: 0,
};
thread_local! {
    static ENABLED:Cell<bool>=const {Cell::new(false)};
    static COUNTS:Cell<[Allocations;probe::STAGES+1]>=const {Cell::new([ZERO;probe::STAGES+1])};
}
fn record(bytes: usize, realloc: bool) {
    if ENABLED.try_with(Cell::get).unwrap_or(false) {
        let slot = probe::active_stage().map_or(probe::STAGES, |s| s as usize);
        let _ = COUNTS.try_with(|c| {
            let mut a = c.get();
            if realloc {
                a[slot].reallocs += 1
            } else {
                a[slot].allocs += 1
            };
            a[slot].requested_bytes += bytes as u64;
            c.set(a);
        });
    }
}
struct CountingAlloc;
// SAFETY: all pointers/layouts pass unchanged to System. Observations use only
// constant-initialized TLS Cells, allocate nothing, and tolerate TLS teardown.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            record(l.size(), false)
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        if !p.is_null() {
            record(l.size(), false)
        }
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let p = unsafe { System.realloc(p, l, n) };
        if !p.is_null() {
            record(n, true)
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;
fn allocations(f: impl FnOnce()) -> [Allocations; probe::STAGES + 1] {
    let mut result = [ZERO; probe::STAGES + 1];
    probe::capture(Mode::Allocations, || {
        COUNTS.with(|c| c.set([ZERO; probe::STAGES + 1]));
        ENABLED.with(|e| {
            assert!(!e.get());
            e.set(true)
        });
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                ENABLED.with(|e| e.set(false));
            }
        }
        let reset = Reset;
        f();
        drop(reset);
        result = COUNTS.with(Cell::get);
    });
    result
}
struct Leaf {
    value: Option<Signal<f32>>,
}
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: 4.0,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.value
            .as_ref()
            .map(|_| openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        _: &GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if let Some(v) = &self.value {
            std::hint::black_box(v.get());
        }
    }
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        _: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
}
fn constructed(n: usize, consumers: usize) -> Runtime {
    let mut rt = Runtime::new(WindowId::MAIN);
    let root = rt.scope_run(|| {
        let mut column = Column::new();
        for i in 0..n {
            column = column.child(Leaf {
                value: (i < consumers).then(|| Signal::new(1.0)),
            });
        }
        column
    });
    let id = rt.insert_dyn_scoped(Box::new(root)).0;
    rt.set_root(id);
    rt
}
fn fixture(n: usize, consumers: usize) -> Runtime {
    let mut rt = constructed(n, consumers);
    rt.layout(Size {
        width: 640.0,
        height: 360.0,
    });
    openapp_signals::SignalRuntime::flush();
    rt.prepare_geometry();
    rt
}
#[test]
fn allocator_observation_is_thread_local_and_panic_safe() {
    let a = allocations(|| {
        std::hint::black_box(vec![0u8; 4096]);
        std::thread::spawn(|| std::hint::black_box(vec![0u8; 100000]))
            .join()
            .unwrap();
    });
    let total: u64 = a.iter().map(|a| a.requested_bytes).sum();
    assert!(total >= 4096);
    assert!(total < 100000);
    assert!(std::panic::catch_unwind(|| allocations(|| panic!("probe cleanup"))).is_err());
    assert!(!ENABLED.with(Cell::get));
}
#[test]
fn geometry_discovery_allocation_matrix() {
    on_main(|| {
        for (n, consumers) in [
            (10, 0),
            (100, 0),
            (1000, 0),
            (10000, 0),
            (1000, 1),
            (1000, 10),
            (1000, 1000),
            (10000, 1),
            (10000, 100),
            (10000, 10000),
        ] {
            let mut rt = fixture(n, consumers);
            for forced in [false, true] {
                let a = allocations(|| {
                    if forced {
                        rt.set_geometry_pruning_for_test(true);
                    }
                    rt.prepare_geometry();
                });
                for (i, a) in a.iter().enumerate() {
                    let stage = if i == probe::STAGES {
                        "Other".to_string()
                    } else {
                        format!("{:?}", probe::ALL_STAGES[i])
                    };
                    eprintln!("DISCOVERY_ALLOC leaves={n} consumers={consumers} forced={forced} stage={stage} allocs={} reallocs={} requested_bytes={}",a.allocs,a.reallocs,a.requested_bytes);
                }
                assert_eq!(a[probe::Stage::Discovery as usize].allocs, 0);
                assert_eq!(a[probe::Stage::Discovery as usize].reallocs, 0);
                if !forced && consumers > 0 {
                    assert_eq!(
                        a.iter().map(|a| a.allocs + a.reallocs).sum::<u64>(),
                        0,
                        "the real unchanged-consumer gate must stay allocation-free"
                    );
                }
            }
        }
    });
}

#[test]
fn geometry_discovery_cold_binding_and_pending_removal_allocations() {
    on_main(|| {
        for consumers in [0, 1, 1000] {
            let mut rt = constructed(1000, consumers);
            let a = allocations(|| rt.prepare_geometry());
            let d = a[probe::Stage::Discovery as usize];
            eprintln!("DISCOVERY_COLD_ALLOC leaves=1000 consumers={consumers} bounds=absent stage=Discovery allocs={} reallocs={} requested_bytes={}",d.allocs,d.reallocs,d.requested_bytes);
            assert_eq!(
                d.allocs + d.reallocs,
                0,
                "prepare-only consumers need no bounds channels"
            );
            let (_, r) = probe::capture(Mode::Counts, || rt.prepare_geometry());
            assert_eq!(r.work.bindings, 0);
            assert_eq!(r.work.bound_skips, 0);
        }
        for pending in [0, 1, 10, 100] {
            let mut rt = fixture(1000, 0);
            let mut children = vec![];
            rt.arena()
                .get(rt.root().unwrap())
                .unwrap()
                .children(&mut children);
            for id in children.into_iter().take(pending) {
                rt.remove_widget(id);
            }
            let a = allocations(|| {
                rt.set_geometry_pruning_for_test(true);
                rt.prepare_geometry();
            });
            let d = a[probe::Stage::Discovery as usize];
            eprintln!("DISCOVERY_PENDING_ALLOC leaves=1000 roots={pending} stage=Discovery allocs={} reallocs={} requested_bytes={}",d.allocs,d.reallocs,d.requested_bytes);
            assert_eq!(d.allocs + d.reallocs, 0);
            assert_eq!(d.requested_bytes, 0);
        }
    });
}

#[test]
fn geometry_mount_construction_allocation_profile() {
    on_main(|| {
        for n in [10, 100, 1000] {
            for consumers in [0, 1, n] {
                let mut runtime = None;
                let a = allocations(|| runtime = Some(constructed(n, consumers)));
                let allocs = a.iter().map(|v| v.allocs).sum::<u64>();
                let reallocs = a.iter().map(|v| v.reallocs).sum::<u64>();
                let bytes = a.iter().map(|v| v.requested_bytes).sum::<u64>();
                eprintln!("DISCOVERY_MOUNT_ALLOC leaves={n} consumers={consumers} allocs={allocs} reallocs={reallocs} requested_bytes={bytes}");
                let mut runtime = runtime.unwrap();
                let (_, report) = probe::capture(Mode::Counts, || runtime.prepare_geometry());
                assert_eq!(report.work.registrations_drained, consumers as u64);
                assert_eq!(report.work.bindings, 0);
                assert_eq!(report.work.ids_collected, 0);
            }
        }
    });
}
