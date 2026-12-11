use openapp_signals::{AggregateBinding, Signal, SignalBinding};
use std::{cell::Cell, hint::black_box, rc::Rc, time::Instant};

fn sample<const COUNT: bool>(widget: bool, unchanged: bool) -> (f64, usize) {
    let source = Signal::new(
        (0..1_000_u32)
            .map(|id| (id, 0_u32, vec![7_u8; 1024]))
            .collect::<Vec<_>>(),
    );
    let reads = Rc::new(Cell::new(0_usize));
    let get_count = reads.clone();
    let peek_count = reads.clone();
    let tracked = source.clone();
    let untracked = source.clone();
    let writer = source.clone();
    let rows = SignalBinding::with_accessors(
        move || {
            if COUNT {
                get_count.set(get_count.get() + 1);
            }
            tracked.get()
        },
        move || {
            if COUNT {
                peek_count.set(peek_count.get() + 1);
            }
            untracked.peek()
        },
        move |value| writer.set_if_changed(value),
    );
    let selected = Signal::new((900..1_000_u32).collect::<Vec<_>>());
    let property =
        AggregateBinding::new(rows, selected.read_only(), |r| r.0, |r| r.1, |r, v| r.1 = v);
    let edit = property.begin_edit();
    let binding = edit.binding();
    edit.preview(1).unwrap();
    reads.set(0);
    let start = Instant::now();
    for next in 2..102 {
        let value = if unchanged { 1 } else { next };
        if widget {
            assert_eq!(binding.set_if_changed(Some(black_box(value))), !unchanged);
        } else {
            edit.preview(black_box(value)).unwrap();
        }
    }
    let elapsed = start.elapsed().as_secs_f64() * 1_000_000.0 / 100.0;
    let per_preview = reads.get() / 100;
    edit.cancel().unwrap();
    assert!(source.peek().iter().all(|r| r.1 == 0));
    (elapsed, per_preview)
}
fn main() {
    let unchanged = std::env::args().any(|arg| arg == "--no-op");
    println!(
        "mode,path,rows,selected,payload_bytes,median_preview_us,collection_reads_per_preview"
    );
    for widget in [false, true] {
        let mut times = (0..9)
            .map(|_| sample::<false>(widget, unchanged).0)
            .collect::<Vec<_>>();
        times.sort_by(f64::total_cmp);
        println!(
            "{},{},1000,100,1024,{:.3},{}",
            if unchanged { "unchanged" } else { "changing" },
            if widget { "widget_binding" } else { "direct" },
            times[4],
            sample::<true>(widget, unchanged).1
        );
    }
}
