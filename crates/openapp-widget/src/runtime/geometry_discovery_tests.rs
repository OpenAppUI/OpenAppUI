//! Discovery contracts run against real Runtime functions, before optimization.
use super::*;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use crate::geometry_discovery_probe::{self as probe, Mode, Stage};

fn unprepared(root: Box<Node>) -> Runtime {
    let mut rt = receiving_window_fixture(
        WindowId::MAIN,
        Size {
            width: 640.0,
            height: 360.0,
        },
    );
    let id = rt.arena_mut().insert(root).0;
    rt.set_root(id);
    rt.drain_drop_queue_for_test_support();
    let ids: Vec<_> = rt
        .arena()
        .id_to_slot_for_test_support()
        .keys()
        .copied()
        .collect();
    for id in ids {
        rt.bounds.insert(id, Rect::new(0.0, 0.0, 640.0, 360.0));
    }
    rt
}
fn fixture(n: usize, consumers: usize, depth: usize) -> (Runtime, Vec<Rc<Work>>, Vec<Signal<f32>>) {
    let mut children = vec![];
    let mut works = vec![];
    let mut values = vec![];
    for i in 0..n {
        let value = (i < consumers).then(|| Signal::new(1.0));
        if let Some(v) = &value {
            values.push(v.clone());
        }
        let (leaf, work) = node(value, vec![]);
        children.push(leaf as Box<dyn Widget>);
        works.push(work);
    }
    let (mut root, _) = node(None, children);
    for _ in 0..depth {
        root = node(None, vec![root]).0;
    }
    (unprepared(root), works, values)
}
fn settle(rt: &mut Runtime) {
    rt.prepare_geometry();
    SignalRuntime::flush();
    rt.prepare_geometry();
}
fn counts(rt: &mut Runtime, forced: bool) -> probe::Work {
    probe::capture(Mode::Counts, || {
        if forced {
            force_prepare(rt)
        } else {
            rt.prepare_geometry()
        }
    })
    .1
    .work
}
fn bound(work: &Work) -> Option<Rect> {
    assert!(work.bounds.is_bound(), "consumer was bound");
    work.bounds.get()
}
/// Removal unbinds the consumer's sink: it reads `None` because
/// no source is bound, not because a retired one answers `None`.
fn unbound(work: &Work) -> bool {
    !work.bounds.is_bound() && work.bounds.get().is_none()
}
fn attached(rt: &mut Runtime, child: Box<dyn Widget>) -> WidgetId {
    let id = rt.arena_mut().insert_dyn(child).0;
    let root = rt.root.unwrap();
    let mut arena = rt.arena_mut();
    (arena.get_mut(root).unwrap() as &mut dyn std::any::Any)
        .downcast_mut::<Node>()
        .unwrap()
        .children
        .push(id);
    arena.record_parent_links_for(root);
    drop(arena);
    rt.bounds.insert(id, Rect::new(5.0, 7.0, 40.0, 30.0));
    id
}
#[test]
fn cold_binding_counts_match_actual_hooks() {
    on_main(|| {
        for consumers in [0, 1, 10, 20] {
            let (mut rt, works, _) = fixture(20, consumers, 0);
            let w = counts(&mut rt, false);
            assert_eq!(w.discovery_calls, 2);
            assert_eq!(w.ids_collected, 0);
            assert_eq!(w.bindings, consumers as u64);
            assert_eq!(
                works.iter().map(|w| w.bindings.get()).sum::<usize>(),
                consumers
            );
            assert_eq!(w.preparations, consumers as u64);
            assert_eq!(w.participation_checks, 0);
        }
    });
}
#[test]
fn unchanged_consumer_tree_uses_the_outer_gate() {
    on_main(|| {
        let (mut rt, works, _) = fixture(100, 1, 0);
        settle(&mut rt);
        let before = works[0].preparations.get();
        let w = counts(&mut rt, false);
        assert_eq!(w.prepare_requests, 1);
        assert_eq!(w.gate_skips, 1);
        assert_eq!(w.discovery_calls, 0);
        assert_eq!(w.ids_collected, 0);
        assert_eq!(w.path_calls, 0);
        assert_eq!(works[0].preparations.get(), before);
    });
}
#[test]
fn unchanged_nonconsumer_tree_still_runs_framework_boundaries() {
    on_main(|| {
        let (mut rt, _, _) = fixture(100, 0, 0);
        settle(&mut rt);
        let w = counts(&mut rt, false);
        assert_eq!(w.gate_skips, 0);
        assert_eq!(w.discovery_calls, 2);
        assert_eq!(w.ids_collected, 0);
        assert_eq!(w.participation_checks, 0);
        assert_eq!(w.preparations, 0);
        assert_eq!(w.bindings, 0);
        assert!(!rt.bounds.layout_in_progress());
    });
}
#[test]
fn forced_warm_walk_does_no_discovery_or_rebinding() {
    on_main(|| {
        let (mut rt, works, _) = fixture(100, 10, 0);
        settle(&mut rt);
        let w = counts(&mut rt, true);
        assert_eq!(w.ids_collected, 0);
        assert_eq!(w.bound_skips, 0);
        assert_eq!(w.participation_checks, 0);
        assert_eq!(w.bindings, 0);
        assert_eq!(w.preparations, 0);
        assert!(works[..10].iter().all(|w| w.bindings.get() == 1));
    });
}
#[test]
fn binding_before_layout_exposes_none_then_live_bounds() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut rt = Runtime::new(WindowId::MAIN);
        let id = rt.arena_mut().insert(leaf).0;
        rt.set_root(id);
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
        assert_eq!(bound(&work), None);
        assert_eq!(work.preparations.get(), 0);
        rt.layout(Size {
            width: 640.0,
            height: 360.0,
        });
        assert_eq!(bound(&work), Some(Rect::new(0.0, 0.0, 640.0, 360.0)));
        assert_eq!(
            work.preparations.get(),
            1,
            "first real layout prepares the existing binding once"
        );
        assert_eq!(work.bindings.get(), 1);
        let rect = Rect::new(11.0, 13.0, 80.0, 40.0);
        rt.bounds.insert(id, rect);
        rt.prepare_geometry();
        assert_eq!(bound(&work), Some(rect));
        assert_eq!(
            work.preparations.get(),
            2,
            "the later literal allocation prepares exactly once more"
        );
        assert_eq!(work.bindings.get(), 1);
    });
}
#[test]
fn lost_then_restored_bounds_do_not_rebind_identity() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut rt = seed(node(None, vec![leaf]).0);
        let id = root_ids(&rt)[0];
        let root = rt.root.unwrap();
        let root_bounds = rt.bounds.get(root).unwrap();
        rt.bounds.begin_layout();
        rt.bounds.insert(root, root_bounds);
        rt.prepare_geometry();
        assert_eq!(bound(&work), None);
        let rect = Rect::new(4.0, 8.0, 30.0, 40.0);
        rt.bounds.begin_layout();
        rt.bounds.insert(root, root_bounds);
        rt.bounds.insert(id, rect);
        rt.prepare_geometry();
        assert_eq!(bound(&work), Some(rect));
        assert_eq!(work.bindings.get(), 1);
    });
}
#[test]
fn opt_out_then_reenable_keeps_one_bounds_binding() {
    on_main(|| {
        let enabled = Signal::new(false);
        let (mut leaf, work) = node(Some(Signal::new(7.0)), vec![]);
        leaf.enabled = Some(enabled.read_only());
        let mut children = inert_children(20);
        children.push(leaf);
        let mut rt = seed(node(None, children).0);
        assert_eq!(work.bindings.get(), 1);
        for _ in 0..3 {
            enabled.set(true);
            SignalRuntime::flush();
            rt.prepare_geometry();
            assert_eq!(work.value.get(), 7.0);
            enabled.set(false);
            SignalRuntime::flush();
            rt.prepare_geometry();
            let id = *root_ids(&rt).last().unwrap();
            assert!(rt.geometry_prepared.borrow().contains_key(&id));
        }
        assert_eq!(work.bindings.get(), 1);
    });
}
#[test]
fn registered_capability_survives_disabled_behavior() {
    on_main(|| {
        let enabled = Signal::new(true);
        let (mut leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        leaf.enabled = Some(enabled.read_only());
        let mut children = inert_children(20);
        children.push(leaf);
        let mut rt = seed(node(None, children).0);
        let id = *root_ids(&rt).last().unwrap();
        enabled.set(false);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
        assert!(rt.arena.borrow().capabilities.has_geometry(id));
        assert!(rt.geometry_prepared.borrow().contains_key(&id));
        let w = counts(&mut rt, true);
        assert_eq!(w.preparations, 0);
        // Characterization: traversal paths still contain a now-inactive identity.
        assert_eq!(w.path_nodes, 4);
    });
}
#[test]
fn derived_participation_tracks_its_selected_dependency() {
    on_main(|| {
        let choose = Signal::new(false);
        let a = Signal::new(false);
        let b = Signal::new(false);
        let enabled = openapp_signals::derived({
            let choose = choose.clone();
            let a = a.clone();
            let b = b.clone();
            move || if choose.get() { b.get() } else { a.get() }
        });
        let (mut leaf, work) = node(Some(Signal::new(6.0)), vec![]);
        leaf.enabled = Some(enabled);
        let mut rt = seed(node(None, vec![leaf]).0);
        b.set(true);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
        choose.set(true);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
        b.set(false);
        SignalRuntime::flush();
        rt.prepare_geometry();
        let before = work.preparations.get();
        a.set(true);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.preparations.get(), before);
        choose.set(false);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.preparations.get(), before + 1);
    });
}
#[test]
fn behavior_activated_during_preparation_updates_registered_consumer() {
    on_main(|| {
        let enabled = Signal::new(false);
        let (mut writer, _) = node(Some(Signal::new(1.0)), vec![]);
        writer.after_prepare = Some(enabled.clone());
        let (mut target, work) = node(Some(Signal::new(9.0)), vec![]);
        target.enabled = Some(enabled.read_only());
        let mut children = inert_children(30);
        children.push(writer);
        children.push(target);
        let mut rt = unprepared(node(None, children).0);
        let w = counts(&mut rt, false);
        assert_eq!(work.bindings.get(), 1);
        assert_eq!(work.value.get(), 9.0);
        assert_eq!(w.bindings, 2);
        assert_eq!(w.discovery_calls, 2);
        assert!(!rt.bounds.layout_in_progress());
    });
}
#[test]
fn pending_new_consumer_is_never_bound() {
    on_main(|| {
        let (mut rt, _, _) = fixture(20, 1, 0);
        settle(&mut rt);
        let (leaf, work) = node(Some(Signal::new(9.0)), vec![]);
        let id = attached(&mut rt, leaf);
        rt.remove_widget(id);
        let w = counts(&mut rt, true);
        assert_eq!(work.bindings.get(), 0);
        assert_eq!(work.preparations.get(), 0);
        assert!(w.pending_skips >= 1);
    });
}
#[test]
fn removal_retires_retained_source_and_insertion_binds_fresh_identity() {
    on_main(|| {
        let source = Signal::new(1.0);
        let (leaf, old) = node(Some(source.clone()), vec![]);
        let mut rt = seed(node(None, vec![leaf]).0);
        let id = root_ids(&rt)[0];
        let before = old.preparations.get();
        rt.remove_widget_now(id);
        assert!(unbound(&old), "removal unbinds the retained sink");
        assert!(!rt.arena.borrow().capabilities.has_geometry(id));
        let (leaf, new) = node(Some(Signal::new(2.0)), vec![]);
        let new_id = attached(&mut rt, leaf);
        assert_ne!(id, new_id);
        source.set(99.0);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(old.preparations.get(), before);
        assert_eq!(new.bindings.get(), 1);
        assert_eq!(new.value.get(), 2.0);
    });
}
#[test]
fn temporary_rebuild_detach_does_not_rebind_same_object() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut rt = seed(node(None, vec![leaf]).0);
        let id = root_ids(&rt)[0];
        let object = rt.arena_mut().detach_for_rebuild(id).unwrap();
        rt.arena_mut().reattach_after_rebuild(id, object);
        force_prepare(&mut rt);
        assert_eq!(work.bindings.get(), 1);
        assert!(bound(&work).is_some());
    });
}
#[test]
fn shared_ancestors_are_inserted_once_per_path_build() {
    on_main(|| {
        let (mut rt, _, _) = fixture(100, 10, 8);
        settle(&mut rt);
        let w = counts(&mut rt, true);
        assert_eq!(w.path_calls, 2);
        assert_eq!(w.path_nodes, 38);
        assert_eq!(w.parent_links, 38);
        assert_eq!(w.path_candidates, 20);
        assert!(w.path_attempts <= w.parent_links + w.path_candidates);
    });
}
#[test]
fn dense_fallback_threshold_does_not_change_prepared_results() {
    on_main(|| {
        for consumers in [9, 10, 11, 20] {
            let (mut rt, works, _) = fixture(20, consumers, 0);
            settle(&mut rt);
            let w = counts(&mut rt, true);
            assert_eq!(w.dense_fallbacks, if consumers >= 11 { 2 } else { 0 });
            assert_eq!(w.preparations, 0);
            assert!(works[..consumers].iter().all(|w| w.value.get() == 1.0));
        }
    });
}
#[test]
fn one_changed_geometry_input_prepares_one_consumer() {
    on_main(|| {
        let (mut rt, works, values) = fixture(100, 10, 0);
        settle(&mut rt);
        let before: usize = works.iter().map(|w| w.preparations.get()).sum();
        values[4].set(8.0);
        SignalRuntime::flush();
        let w = counts(&mut rt, false);
        assert_eq!(w.preparations, 1);
        assert_eq!(works[4].value.get(), 8.0);
        assert_eq!(
            works.iter().map(|w| w.preparations.get()).sum::<usize>(),
            before + 1
        );
        assert_eq!(w.bindings, 0);
    });
}
#[test]
fn all_changed_inputs_prepare_each_consumer_once() {
    on_main(|| {
        let (mut rt, works, values) = fixture(50, 50, 0);
        settle(&mut rt);
        for value in values {
            value.set(3.0);
        }
        SignalRuntime::flush();
        let w = counts(&mut rt, false);
        assert_eq!(w.preparations, 50);
        assert_eq!(w.bindings, 0);
        assert!(works.iter().all(|w| w.value.get() == 3.0));
    });
}
#[test]
fn narrow_damage_consumer_reprepares_without_whole_widget_damage() {
    on_main(|| {
        let value = Signal::new(1.0);
        let (mut leaf, work) = node(Some(value.clone()), vec![]);
        leaf.narrow = true;
        let mut rt = seed(node(None, vec![leaf]).0);
        let id = root_ids(&rt)[0];
        rt.arena().clear_all_dirty_bits();
        value.set(2.0);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.value.get(), 2.0);
        assert!(!rt.arena().dirty_bits_for(id).unwrap().paint_dirty());
    });
}
#[test]
fn separate_windows_bind_shared_signal_consumers_independently() {
    on_main(|| {
        let value = Signal::new(1.0);
        let (a, wa) = node(Some(value.clone()), vec![]);
        let (b, wb) = node(Some(value.clone()), vec![]);
        let mut a = seed(node(None, vec![a]).0);
        let mut b = seed_window(
            node(None, vec![b]).0,
            WindowId::from_raw(std::num::NonZeroU64::new(72).unwrap()),
        );
        value.set(7.0);
        SignalRuntime::flush();
        a.prepare_geometry();
        b.prepare_geometry();
        assert_eq!(wa.value.get(), 7.0);
        assert_eq!(wb.value.get(), 7.0);
        assert_eq!(wa.bindings.get(), 1);
        assert_eq!(wb.bindings.get(), 1);
        a.remove_widget_now(a.root.unwrap());
        value.set(9.0);
        SignalRuntime::flush();
        b.prepare_geometry();
        assert!(unbound(&wa), "removal unbinds the retained sink");
        assert_eq!(wb.value.get(), 9.0);
    });
}
#[test]
fn probe_is_panic_safe_and_rejects_nested_capture() {
    let failed = std::panic::catch_unwind(|| {
        probe::capture(Mode::Counts, || probe::capture(Mode::Counts, || ()))
    });
    assert!(failed.is_err());
    assert!(probe::active_stage().is_none());
    let (_, r) = probe::capture(Mode::Counts, || ());
    assert_eq!(r.work, Default::default());
}
#[test]
fn probe_modes_separate_counts_and_inclusive_clocks() {
    on_main(|| {
        let (mut rt, _, _) = fixture(10, 1, 0);
        settle(&mut rt);
        let (_, r) = probe::capture(Mode::Timing, || force_prepare(&mut rt));
        assert_eq!(r.work, Default::default());
        assert_eq!(r.stage_calls[Stage::Discovery as usize], 2);
        assert_eq!(r.stage_calls[Stage::Paths as usize], 2);
        assert!(r.stage_ns[Stage::Prepare as usize] >= r.stage_ns[Stage::Discovery as usize]);
        let (_, r) = probe::capture(Mode::Counts, || force_prepare(&mut rt));
        assert!(r.stage_ns.iter().all(|n| *n == 0));
        assert_eq!(r.work.ids_collected, 0);
    });
}

#[test]
fn discovery_work_matrix() {
    on_main(|| {
        for n in [10, 100, 1000, 10000] {
            let mut densities = vec![0, 1, n / 100, n / 2, n];
            densities.sort_unstable();
            densities.dedup();
            for consumers in densities {
                let (mut rt, works, values) = fixture(n, consumers, 0);
                for phase in ["cold", "idle", "forced", "one_change", "all_change"] {
                    if phase == "idle" {
                        settle(&mut rt);
                    }
                    if phase == "one_change" {
                        if let Some(v) = values.first() {
                            v.set(2.0);
                        }
                        SignalRuntime::flush();
                    }
                    if phase == "all_change" {
                        for v in &values {
                            v.set(3.0);
                        }
                        SignalRuntime::flush();
                    }
                    let w = counts(&mut rt, phase == "forced");
                    eprintln!("DISCOVERY_WORK leaves={n} consumers={consumers} depth=0 phase={phase} {w:?}");
                    assert!(w.bindings <= consumers as u64);
                    assert!(w.ids_collected <= 2 * (n + 1) as u64);
                    if phase == "forced" {
                        assert_eq!(w.preparations, 0);
                    }
                }
                assert!(works[..consumers].iter().all(|w| w.value.get() == 3.0));
            }
        }
        for depth in [1, 8, 32, 64] {
            let (mut rt, _, _) = fixture(100, 1, depth);
            settle(&mut rt);
            let w = counts(&mut rt, true);
            eprintln!("DISCOVERY_WORK leaves=100 consumers=1 depth={depth} phase=forced {w:?}");
            assert_eq!(w.path_nodes, 2 * (depth + 2) as u64);
        }
    });
}

#[test]
fn discovery_stage_timing_matrix() {
    on_main(|| {
        let samples = openapp_env::var("OPENAPP_DISCOVERY_SAMPLES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(32)
            .clamp(8, 1000);
        for (n, consumers, depth) in [
            (10, 0, 0),
            (100, 0, 0),
            (1000, 0, 0),
            (10000, 0, 0),
            (1000, 1, 0),
            (1000, 10, 0),
            (1000, 1000, 0),
            (10000, 1, 0),
            (10000, 100, 0),
            (10000, 10000, 0),
            (1000, 1, 32),
        ] {
            let (mut rt, _, _) = fixture(n, consumers, depth);
            settle(&mut rt);
            let mut timings: Vec<_> = (0..probe::STAGES)
                .map(|_| Vec::with_capacity(samples))
                .collect();
            let mut off = Vec::with_capacity(samples);
            let mut on = Vec::with_capacity(samples);
            for i in 0..samples + 4 {
                for instrumented in if i % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let start = Instant::now();
                    if instrumented {
                        let (_, r) = probe::capture(Mode::Timing, || force_prepare(&mut rt));
                        if i >= 4 {
                            on.push(start.elapsed().as_nanos());
                            for stage in probe::ALL_STAGES {
                                timings[stage as usize].push(r.stage_ns[stage as usize]);
                            }
                        }
                    } else {
                        force_prepare(&mut rt);
                        if i >= 4 {
                            off.push(start.elapsed().as_nanos());
                        }
                    }
                }
            }
            off.sort_unstable();
            on.sort_unstable();
            eprintln!("DISCOVERY_CALIBRATION leaves={n} consumers={consumers} depth={depth} samples={samples} off_p50_ns={} on_p50_ns={}",off[samples/2],on[samples/2]);
            for stage in probe::ALL_STAGES {
                let v = &mut timings[stage as usize];
                v.sort_unstable();
                eprintln!("DISCOVERY_TIME leaves={n} consumers={consumers} depth={depth} samples={samples} stage={stage:?} p50_ns={} p95_ns={} p99_ns={} max_ns={}",v[samples/2],v[(samples*95/100).min(samples-1)],v[(samples*99/100).min(samples-1)],v[samples-1]);
            }
        }
    });
}

#[test]
fn unchanged_discovery_does_not_copy_pending_drop_entries() {
    on_main(|| {
        let (mut rt, _, _) = fixture(100, 0, 0);
        settle(&mut rt);
        let ids = root_ids(&rt);
        for id in &ids[..10] {
            rt.arena.borrow().enqueue_drop(*id);
        }
        let w = counts(&mut rt, true);
        assert_eq!(w.pending_checks, 0);
        assert_eq!(w.pending_skips, 0);
        assert_eq!(w.bindings, 0);
        eprintln!("DISCOVERY_PENDING leaves=100 roots=10 {w:?}");
    });
}
#[test]
fn an_overlay_pass_keeps_the_converged_root_walk() {
    on_main(|| {
        let (mut rt, works, values) = fixture(30, 20, 0);
        settle(&mut rt);
        // Settled, no overlay: the second stage does not traverse the root.
        let w = counts(&mut rt, true);
        assert_eq!((w.overlay_root_reuses, w.overlay_root_walks), (1, 0));
        let (mut content, popup_work) = node(Some(Signal::new(8.0)), vec![]);
        content.intrinsic = Some(Size {
            width: 40.0,
            height: 30.0,
        });
        rt.push_popup(
            crate::popup::Popup::new(*content),
            crate::OverlayOrigin::Window,
        );
        force_prepare(&mut rt);
        assert_eq!(popup_work.value.get(), 8.0);
        // Settled, with an overlay mounted: still one root traversal.
        let w = counts(&mut rt, true);
        assert_eq!((w.overlay_root_reuses, w.overlay_root_walks), (1, 0));
        // A root consumer invalidated before the walk is still prepared once,
        // by the ordinary walk, and the overlay consumer is left alone.
        let before: Vec<_> = works.iter().map(|w| w.preparations.get()).collect();
        let popup_before = popup_work.preparations.get();
        values[1].set(5.0);
        SignalRuntime::flush();
        let w = counts(&mut rt, false);
        assert_eq!((w.overlay_root_reuses, w.overlay_root_walks), (1, 0));
        assert_eq!(works[1].value.get(), 5.0);
        assert_eq!(works[1].preparations.get(), before[1] + 1);
        assert_eq!(works[0].preparations.get(), before[0]);
        assert_eq!(popup_work.preparations.get(), popup_before);
        // The kept visited set still names the root's nodes: a later
        // convergence check must see an invalidated root consumer.
        values[2].set(6.0);
        assert!(rt.geometry_preparation_invalidated(&rt.geometry_visited.borrow()));
    });
}
#[test]
fn popup_consumers_bind_once_and_retire_on_dismissal() {
    on_main(|| {
        let (mut rt, _, _) = fixture(30, 0, 0);
        settle(&mut rt);
        let (mut content, work) = node(Some(Signal::new(8.0)), vec![]);
        content.intrinsic = Some(Size {
            width: 40.0,
            height: 30.0,
        });
        let popup = rt.push_popup(
            crate::popup::Popup::new(*content),
            crate::OverlayOrigin::Window,
        );
        force_prepare(&mut rt);
        assert_eq!(work.value.get(), 8.0);
        assert_eq!(work.bindings.get(), 1);
        let before = work.preparations.get();
        force_prepare(&mut rt);
        assert_eq!(work.bindings.get(), 1);
        rt.dismiss_popup(popup, crate::popup::PopupDismissReason::Programmatic);
        force_prepare(&mut rt);
        assert_eq!(work.preparations.get(), before);
    });
}
#[test]
fn probe_captures_are_thread_local() {
    let (_, outer) = probe::capture(Mode::Counts, || {
        probe::add(|w| w.prepare_requests += 1);
        let inner = std::thread::spawn(|| {
            probe::capture(Mode::Counts, || probe::add(|w| w.prepare_requests += 99)).1
        })
        .join()
        .unwrap();
        assert_eq!(inner.work.prepare_requests, 99);
    });
    assert_eq!(outer.work.prepare_requests, 1);
}

#[test]
fn reparenting_invalidates_the_natural_gate_without_rebinding() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let (mut first, old_parent) = node(None, vec![leaf]);
        first.props.font_size = Some(openapp_style::FontSize::Px(18.0).into());
        let (mut second, _) = node(None, inert_children(30));
        second.props.font_size = Some(openapp_style::FontSize::Px(29.0).into());
        let mut rt = seed(node(None, vec![first, second]).0);
        let ids = root_ids(&rt);
        {
            let mut arena = rt.arena_mut();
            let a = (arena.get_mut(ids[0]).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<Node>()
                .unwrap();
            let child = a.children.pop().unwrap();
            let b = (arena.get_mut(ids[1]).unwrap() as &mut dyn std::any::Any)
                .downcast_mut::<Node>()
                .unwrap();
            b.children.push(child);
            arena.record_parent_links_for(ids[0]);
            arena.record_parent_links_for(ids[1]);
        }
        old_parent.styles.set(0);
        let w = counts(&mut rt, false);
        assert_eq!(work.font.get(), 29.0);
        assert_eq!(work.bindings.get(), 1);
        assert_eq!(w.bindings, 0);
        assert_eq!(old_parent.styles.get(), 0);
    });
}
#[test]
fn dense_membership_can_all_disable_then_reenable_without_new_bindings() {
    on_main(|| {
        let enabled = Signal::new(true);
        let mut children = vec![];
        let mut works = vec![];
        for _ in 0..32 {
            let (mut leaf, work) = node(Some(Signal::new(4.0)), vec![]);
            leaf.enabled = Some(enabled.read_only());
            children.push(leaf as Box<dyn Widget>);
            works.push(work);
        }
        let mut rt = seed(node(None, children).0);
        assert_eq!(rt.geometry_prepared.borrow().len(), 32);
        enabled.set(false);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(rt.geometry_prepared.borrow().len(), 32);
        enabled.set(true);
        SignalRuntime::flush();
        let w = counts(&mut rt, false);
        assert_eq!(w.preparations, 32);
        assert_eq!(w.bindings, 0);
        assert!(works.iter().all(|w| w.bindings.get() == 1));
    });
}
#[test]
fn pending_drop_timing_profile() {
    on_main(|| {
        let samples = openapp_env::var("OPENAPP_DISCOVERY_SAMPLES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(32)
            .clamp(8, 1000);
        for pending in [0, 1, 10, 100] {
            let (mut rt, _, _) = fixture(1000, 0, 0);
            settle(&mut rt);
            let ids = root_ids(&rt);
            for id in &ids[..pending] {
                rt.arena.borrow().enqueue_drop(*id);
            }
            let w = counts(&mut rt, true);
            eprintln!("DISCOVERY_PENDING leaves=1000 roots={pending} {w:?}");
            let mut values = Vec::with_capacity(samples);
            for i in 0..samples + 4 {
                let (_, r) = probe::capture(Mode::Timing, || force_prepare(&mut rt));
                if i >= 4 {
                    values.push(r.stage_ns[Stage::Discovery as usize]);
                }
            }
            values.sort_unstable();
            eprintln!("DISCOVERY_PENDING_TIME leaves=1000 roots={pending} samples={samples} p50_ns={} p95_ns={} p99_ns={} max_ns={}",values[samples/2],values[(samples*95/100).min(samples-1)],values[(samples*99/100).min(samples-1)],values[samples-1]);
        }
    });
}

#[test]
fn dispatch_discovery_does_not_settle_a_pending_participation_derived() {
    on_main(|| {
        let source = Signal::new(false);
        let runs = Rc::new(Cell::new(0));
        let enabled = openapp_signals::derived({
            let source = source.clone();
            let runs = runs.clone();
            move || {
                runs.set(runs.get() + 1);
                source.get()
            }
        });
        let (mut target, work) = node(Some(Signal::new(6.0)), vec![]);
        target.enabled = Some(enabled);
        let mut rt = seed(node(None, vec![target]).0);
        let runs_before = runs.get();
        let flushes = rt.boundary_flush_count_for_test();
        source.set(true);
        let guard = super::super::DispatchDepthGuard::enter(&rt.dispatch_depth);
        let w = counts(&mut rt, true);
        assert_eq!(runs.get(), runs_before);
        assert_eq!(work.bindings.get(), 1);
        assert_eq!(work.layouts.get(), 0);
        assert_eq!(rt.boundary_flush_count_for_test(), flushes);
        assert_eq!(w.discovery_calls, 2);
        drop(guard);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
        assert_eq!(work.value.get(), 6.0);
    });
}

#[test]
fn no_root_does_not_bind_orphaned_arena_entries() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut rt = Runtime::new(WindowId::MAIN);
        let id = rt.arena_mut().insert(leaf).0;
        let w = counts(&mut rt, false);
        assert_eq!(w.discovery_calls, 0);
        assert_eq!(work.bindings.get(), 0);
        rt.set_root(id);
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
    });
}
/// **Removal unbinds; a re-mount of the SAME instance binds afresh.**
/// The arena hands a removed widget back, so one instance can be
/// mounted twice. Its geometry sink must be unbound when it leaves (the
/// runtime owns that door) — else the second mount's bind would race the
/// retired source, which the debug assert in `MountBound::bind` rejects.
#[test]
fn removal_unbinds_and_a_remount_of_the_same_instance_binds_afresh() {
    on_main(|| {
        let (mut rt, _, _) = fixture(1, 0, 0);
        settle(&mut rt);
        let (child, work) = node(Some(Signal::new(2.0)), vec![]);
        let id = attached(&mut rt, child);
        settle(&mut rt);
        let committed = Rect::new(5.0, 7.0, 40.0, 30.0);
        assert_eq!(bound(&work), Some(committed));

        let root = rt.root.unwrap();
        (rt.arena_mut().get_mut(root).unwrap() as &mut dyn std::any::Any)
            .downcast_mut::<Node>()
            .unwrap()
            .children
            .retain(|child| *child != id);
        let widget = rt.arena_mut().remove(id).expect("the child was mounted");
        assert!(
            !work.bounds.is_bound(),
            "removal must unbind the geometry sink"
        );
        assert_eq!(work.bounds.peek(), None, "an unbound sink reads None");

        let _id = attached(&mut rt, widget);
        settle(&mut rt);
        assert_eq!(
            bound(&work),
            Some(committed),
            "the re-mount binds the sink afresh"
        );
    });
}
#[test]
fn window_drop_retires_externally_retained_bounds_source() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(1.0)), vec![]);
        let mut rt = seed(node(None, vec![leaf]).0);
        assert!(bound(&work).is_some());
        let children = root_ids(&rt);
        assert_eq!(children.len(), 1, "the real mounted bounds consumer");
        // Observe the same canonical source the geometry declaration bound.
        // Keep it separately so sink unbinding cannot hide a stale live source.
        let retained_source = rt.bounds.observe(children[0]);
        assert_eq!(retained_source.get(), bound(&work));
        drop(rt);
        assert!(
            unbound(&work),
            "whole-window teardown unbinds the retained sink"
        );
        assert_eq!(
            retained_source.get(),
            None,
            "the original bounds source also retires"
        );
    });
}

#[test]
fn mounted_declarations_are_not_queried_again_on_forced_boundaries() {
    on_main(|| {
        let (mut rt, works, _) = fixture(1000, 10, 0);
        settle(&mut rt);
        for _ in 0..5 {
            let w = counts(&mut rt, true);
            assert_eq!(w.registrations_drained, 0);
            assert_eq!(w.pending_checks, 0);
            assert_eq!(w.ids_collected, 0);
        }
        assert!(works.iter().all(|w| w.declarations.get() == 1));
    });
}

#[test]
fn one_inserted_consumer_drains_one_registration_among_a_thousand_nodes() {
    on_main(|| {
        let (mut rt, _, _) = fixture(1000, 10, 0);
        settle(&mut rt);
        let (child, work) = node(Some(Signal::new(8.0)), vec![]);
        attached(&mut rt, child);
        let w = counts(&mut rt, false);
        assert_eq!(w.registrations_drained, 1);
        assert_eq!(w.bindings, 1);
        assert_eq!(w.ids_collected, 0);
        assert_eq!(work.value.get(), 8.0);
    });
}

#[test]
fn binding_factory_can_mount_another_consumer_without_an_arena_borrow_panic() {
    on_main(|| {
        for has_viewport in [false, true] {
            let mut rt = if has_viewport {
                receiving_window_fixture(
                    WindowId::MAIN,
                    Size {
                        width: 640.0,
                        height: 360.0,
                    },
                )
            } else {
                Runtime::new(WindowId::MAIN)
            };
            let arena = rt.arena.clone();
            let (nested, nested_work) = node(Some(Signal::new(2.0)), vec![]);
            let pending = Rc::new(std::cell::RefCell::new(Some(nested)));
            let (mut first, work) = node(Some(Signal::new(1.0)), vec![]);
            first.after_bind = Some(Rc::new(move || {
                let child = pending.borrow_mut().take().unwrap();
                arena.borrow_mut().insert(child);
            }));
            let id = rt.arena_mut().insert(first).0;
            rt.set_root(id);
            if has_viewport {
                rt.drain_drop_queue_for_test_support();
            }
            let w = counts(&mut rt, false);
            assert_eq!(w.registrations_drained, 2);
            assert_eq!(work.bindings.get(), 1);
            assert_eq!(nested_work.bindings.get(), 1);
            // No receiving viewport: only registration discovery is legal.
            // A completed window also runs the normal preparation-boundary discovery.
            assert_eq!(w.discovery_calls, if has_viewport { 2 } else { 1 });
            assert_eq!(work.layouts.get(), 0);
            assert_eq!(nested_work.layouts.get(), 0);
            assert_eq!(work.preparations.get(), 0);
            assert_eq!(nested_work.preparations.get(), 0);
        }
    });
}

#[test]
fn removal_by_one_factory_cancels_a_later_registration() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let arena = rt.arena.clone();
        let target = Rc::new(Cell::new(None));
        let removed = target.clone();
        let (mut first, first_work) = node(Some(Signal::new(1.0)), vec![]);
        first.after_bind = Some(Rc::new(move || {
            drop(arena.borrow_mut().remove(removed.get().unwrap()));
        }));
        let (later, later_work) = node(Some(Signal::new(2.0)), vec![]);
        let root = node(None, vec![first, later]).0;
        let id = rt.arena_mut().insert(root).0;
        rt.set_root(id);
        target.set(Some(root_ids(&rt)[1]));
        let w = counts(&mut rt, false);
        assert_eq!(first_work.bindings.get(), 1);
        assert_eq!(later_work.bindings.get(), 0);
        assert_eq!(w.registrations_drained, 1);
        assert!(!rt
            .arena
            .borrow()
            .capabilities
            .has_geometry(target.get().unwrap()));
    });
}

#[test]
fn factory_removing_its_own_identity_retires_the_retained_source() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let arena = rt.arena.clone();
        let target = Rc::new(Cell::new(None));
        let removed = target.clone();
        let (mut first, work) = node(Some(Signal::new(1.0)), vec![]);
        first.after_bind = Some(Rc::new(move || {
            drop(arena.borrow_mut().remove(removed.get().unwrap()));
        }));
        let id = rt.arena_mut().insert(first).0;
        target.set(Some(id));
        rt.set_root(id);
        rt.bounds.insert(id, Rect::new(1.0, 2.0, 3.0, 4.0));
        rt.prepare_geometry();
        assert_eq!(work.bindings.get(), 1);
        assert!(
            unbound(&work),
            "a node removed while binding leaves its sink unbound"
        );
        assert_eq!(work.preparations.get(), 0);
        assert!(!rt.arena.borrow().capabilities.has_geometry(id));
    });
}

#[test]
fn nested_boxes_declare_the_concrete_geometry_once() {
    on_main(|| {
        let (leaf, work) = node(Some(Signal::new(3.0)), vec![]);
        let boxed: Box<dyn Widget> = leaf;
        let nested: Box<dyn Widget> = Box::new(boxed);
        let mut rt = Runtime::new(WindowId::MAIN);
        let id = rt.arena_mut().insert_dyn(nested).0;
        rt.set_root(id);
        rt.prepare_geometry();
        rt.prepare_geometry();
        assert_eq!(work.declarations.get(), 1);
        assert_eq!(work.bindings.get(), 1);
    });
}

#[test]
fn new_registration_without_layout_cannot_be_hidden_by_a_warm_gate() {
    on_main(|| {
        let (mut rt, _, _) = fixture(10, 1, 0);
        settle(&mut rt);
        let (leaf, work) = node(Some(Signal::new(3.0)), vec![]);
        rt.arena_mut().insert(leaf);
        let w = counts(&mut rt, false);
        assert_eq!(w.gate_skips, 0);
        assert_eq!(w.registrations_drained, 1);
        assert_eq!(work.bindings.get(), 1);
        assert_eq!(bound(&work), None);
        assert_eq!(work.preparations.get(), 0);
    });
}

#[test]
fn direction_change_is_live_in_runtime_mapping_and_existing_geometry_bounds() {
    on_main(|| {
        let (mut rt, works, _) = fixture(10, 1, 0);
        settle(&mut rt);
        let before = bound(&works[0]).expect("mounted geometry source is present");
        for direction in [
            openapp_geo::LayoutDirection::Rtl,
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            rt.set_direction(direction);
            assert_eq!(rt.direction(), direction);
            assert_eq!(rt.arena.borrow().mappings.frame_state().1, direction);
            assert_eq!(
                works[0].bounds.direction(),
                Some(direction),
                "the handle reads the same live source before preparation"
            );
            settle(&mut rt);
            assert_eq!(
                bound(&works[0]),
                Some(before),
                "direction is independent of this fixed fixture's rectangle"
            );
        }
    });
}
