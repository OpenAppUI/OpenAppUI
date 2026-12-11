use openapp_signals::{derived, guarded_root_effect, ReadSignal, Signal, SignalRuntime};
use std::{cell::Cell, hint::black_box, rc::Rc, time::Instant};
fn main() {
    println!("case,consumers,iterations,median_us,min_us,max_us");
    for n in [1, 100, 1000, 5000] {
        for depth in [0, 1, 16] {
            let source = Signal::new(0_u64);
            let mut value = source.read_only();
            let mut chain: Vec<ReadSignal<u64>> = Vec::new();
            for _ in 0..depth {
                let parent = value.clone();
                value = derived(move || parent.get() + 1);
                chain.push(value.clone());
            }
            let calls = Rc::new(Cell::new(0_usize));
            let observed = Rc::new(Cell::new(0_u64));
            let handles: Vec<_> = (0..n)
                .map(|_| {
                    let (value, calls, observed) = (value.clone(), calls.clone(), observed.clone());
                    guarded_root_effect(move || {
                        observed.set(black_box(value.get()));
                        calls.set(calls.get() + 1);
                    })
                })
                .collect();
            let iterations = if n >= 1000 { 20 } else { 200 };
            let mut tick = 0;
            let mut run = || {
                tick += 1;
                source.set(black_box(tick));
                SignalRuntime::flush();
            };
            for _ in 0..20 {
                run();
            }
            calls.set(0);
            let mut samples = Vec::new();
            for _ in 0..7 {
                let start = Instant::now();
                for _ in 0..iterations {
                    run();
                }
                samples.push(start.elapsed().as_secs_f64() * 1e6 / iterations as f64);
            }
            assert_eq!(calls.get(), n * iterations * 7);
            assert_eq!(observed.get(), tick + depth);
            black_box(&handles);
            black_box(&chain);
            samples.sort_by(f64::total_cmp);
            println!(
                "depth_{depth},{n},{iterations},{:.3},{:.3},{:.3}",
                samples[3], samples[0], samples[6]
            );
        }
    }
}
