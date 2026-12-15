use openapp_signals::{AggregateBinding, Signal};
use std::{cell::Cell, hint::black_box, rc::Rc, time::Instant};

fn sample<const COUNT: bool>(
    count: u32,
    selected_count: u32,
    iterations: u32,
) -> (f64, f64, f64, usize) {
    let rows = Signal::new((0..count).map(|id| (id, 0_u32)).collect::<Vec<_>>());
    let keys = Signal::new((count - selected_count..count).collect::<Vec<_>>());
    let calls = Rc::new(Cell::new(0_usize));
    let counter = calls.clone();
    let property = AggregateBinding::new(
        rows.clone(),
        keys.read_only(),
        move |row| {
            if COUNT {
                counter.set(counter.get() + 1);
            }
            row.0
        },
        |row| row.1,
        |row, value| row.1 = value,
    );
    let start = Instant::now();
    let edit = property.begin_edit();
    let begin_us = start.elapsed().as_secs_f64() * 1_000_000.0;
    edit.preview(1).unwrap();
    calls.set(0);
    let start = Instant::now();
    for value in 2..iterations + 2 {
        edit.preview(black_box(value)).unwrap();
    }
    let preview_us = start.elapsed().as_secs_f64() * 1_000_000.0 / iterations as f64;
    let calls_per_preview = calls.get() / iterations as usize;
    rows.update(|rows| rows.reverse());
    let start = Instant::now();
    edit.preview(iterations + 2).unwrap();
    let reorder_us = start.elapsed().as_secs_f64() * 1_000_000.0;
    edit.cancel().unwrap();
    assert!(rows.peek().iter().all(|row| row.1 == 0));
    (preview_us, begin_us, reorder_us, calls_per_preview)
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}
fn main() {
    println!("rows,selected,previews,median_preview_us,median_begin_us,median_reordered_preview_us,key_calls_per_preview");
    for (count, selected, iterations) in [(100, 1, 200), (1_000, 100, 40), (10_000, 1_000, 10)] {
        // Timings omit counter instrumentation; count selectors in a separate pass.
        let samples = (0..5)
            .map(|_| sample::<false>(count, selected, iterations))
            .collect::<Vec<_>>();
        let calls = sample::<true>(count, selected, 2).3;
        println!(
            "{count},{selected},{iterations},{:.3},{:.3},{:.3},{calls}",
            median(samples.iter().map(|s| s.0).collect()),
            median(samples.iter().map(|s| s.1).collect()),
            median(samples.iter().map(|s| s.2).collect())
        );
    }
}
