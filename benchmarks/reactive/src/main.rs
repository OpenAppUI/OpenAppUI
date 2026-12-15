use openapp_signals::{derived, Signal, SignalRuntime};
use std::{hint::black_box, time::Instant};
fn main() {
    println!("consumers,iterations,median_us,min_us,max_us");
    for n in [1, 8, 16, 32, 100, 128, 129, 256, 257, 512, 1000, 10000] {
        let source = Signal::new(0_u64);
        let consumers: Vec<_> = (0..n)
            .map(|i| {
                let source = source.clone();
                derived(move || source.get() + i as u64)
            })
            .collect();
        let iterations = if n == 10000 { 20 } else { 200 };
        let mut tick = 0;
        let mut run = || {
            tick += 1;
            source.set(black_box(tick));
            SignalRuntime::flush();
            for consumer in &consumers {
                black_box(consumer.get());
            }
        };
        for _ in 0..20 {
            run();
        }
        let mut samples = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            for _ in 0..iterations {
                run();
            }
            samples.push(start.elapsed().as_secs_f64() * 1e6 / iterations as f64);
        }
        for (i, consumer) in consumers.iter().enumerate() {
            assert_eq!(consumer.peek(), tick + i as u64);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{n},{iterations},{:.3},{:.3},{:.3}",
            samples[3], samples[0], samples[6]
        );
    }
}
