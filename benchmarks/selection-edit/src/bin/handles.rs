use openapp_signals::{AggregateBinding, Signal};
use std::{
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
static CLONES: AtomicUsize = AtomicUsize::new(0);

struct Payload<const COUNT: bool> {
    bytes: Vec<u8>,
}
impl<const COUNT: bool> Clone for Payload<COUNT> {
    fn clone(&self) -> Self {
        if COUNT {
            CLONES.fetch_add(1, Ordering::Relaxed);
        }
        Self {
            bytes: self.bytes.clone(),
        }
    }
}
impl<const COUNT: bool> PartialEq for Payload<COUNT> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}
fn sample<const COUNT: bool>() -> (f64, usize) {
    let rows = Signal::new(
        (0..1000_u32)
            .map(|id| {
                (
                    id,
                    Payload::<COUNT> {
                        bytes: vec![7; 1024],
                    },
                )
            })
            .collect::<Vec<_>>(),
    );
    let selected = Signal::new((0..1000_u32).collect::<Vec<_>>());
    let property = AggregateBinding::new(
        rows,
        selected.read_only(),
        |row| row.0,
        |row| row.1.clone(),
        |row, value| row.1 = value,
    );
    let edit = property.begin_edit();
    CLONES.store(0, Ordering::Relaxed);
    let start = Instant::now();
    for _ in 0..100 {
        drop(black_box(edit.clone()));
    }
    let elapsed = start.elapsed().as_secs_f64() * 1_000_000.0;
    let copies = CLONES.load(Ordering::Relaxed) / 100;
    edit.cancel().unwrap();
    (elapsed, copies)
}
fn main() {
    let mut samples = (0..9).map(|_| sample::<false>().0).collect::<Vec<_>>();
    samples.sort_by(f64::total_cmp);
    println!("selected,property_bytes,handle_clones,median_batch_us,payload_clones_per_handle");
    println!("1000,1024,100,{:.3},{}", samples[4], sample::<true>().1);
}
