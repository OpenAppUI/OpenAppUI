//! Allocator RED measured before changing publication: no full buffer copies for unobserved edits.
use super::behav_a4_seam_zero_alloc::{BUFFER_ALLOCS, COUNT_ENABLED};
use crate::common::on_main;
use openapp_text::{BytePos, SharedTextModel};
use std::sync::atomic::Ordering;
const SIZE: usize = 1024 * 1024;
struct Counting;
impl Drop for Counting {
    fn drop(&mut self) {
        COUNT_ENABLED.store(0, Ordering::Relaxed);
    }
}
fn burst(observed_boundary: bool) {
    on_main(move || {
        let model = SharedTextModel::new(openapp_text::GapBuffer::from("x".repeat(SIZE)));
        let observations = observed_boundary.then(|| model.publication());
        model
            .replace(BytePos(SIZE - 1)..BytePos(SIZE), "x")
            .unwrap();
        let before = BUFFER_ALLOCS.load(Ordering::Relaxed);
        COUNT_ENABLED.store(1, Ordering::Relaxed);
        let counting = Counting;
        for edit in 0..10_000 {
            model
                .replace(
                    BytePos(SIZE - 1)..BytePos(SIZE),
                    if edit % 2 == 0 { "y" } else { "x" },
                )
                .unwrap();
        }
        drop(counting);
        let copies = BUFFER_ALLOCS.load(Ordering::Relaxed) - before;
        assert_eq!(model.borrow_untracked().to_string().len(), SIZE); // actual storage survives the measured burst
        assert_eq!(
            copies, 0,
            "10,000 unobserved edits through publication copied the 1 MB buffer {copies} times"
        );
        drop(observations);
    });
}
#[test]
fn unobserved_publication_copies_no_buffer_in_a_ten_thousand_edit_burst() {
    burst(true);
}
#[test]
fn allocator_control_measures_a_storage_only_burst_without_buffer_copies() {
    burst(false);
}
#[test]
fn first_subscriber_added_mid_burst_reads_current_committed_text_without_flush() {
    on_main(|| {
        let model = SharedTextModel::new(openapp_text::GapBuffer::from("x".repeat(SIZE)));
        let _observations = model.publication();
        for _ in 0..5_000 {
            model
                .replace(BytePos(SIZE - 1)..BytePos(SIZE), "y")
                .unwrap();
        }
        let text = model.text_signal();
        assert!(text.peek().with(|text| text.ends_with('y')));
        model
            .replace(BytePos(SIZE - 1)..BytePos(SIZE), "z")
            .unwrap();
        assert!(text.peek().with(|text| text.ends_with('z')));
    });
}

#[test]
fn explicit_owned_reads_share_one_snapshot_per_committed_revision() {
    on_main(|| {
        let model = SharedTextModel::new(openapp_text::GapBuffer::from("x".repeat(SIZE)));
        let text = model.text_signal();
        let before = BUFFER_ALLOCS.load(Ordering::Relaxed);
        COUNT_ENABLED.store(1, Ordering::Relaxed);
        let counting = Counting;
        let first = text.peek().snapshot();
        let second = text.peek().snapshot();
        drop(counting);
        assert!(std::rc::Rc::ptr_eq(&first, &second));
        assert_eq!(
            BUFFER_ALLOCS.load(Ordering::Relaxed) - before,
            1,
            "one owned snapshot for two readers"
        );
        model
            .replace(BytePos(SIZE - 1)..BytePos(SIZE), "y")
            .unwrap();
        let before = BUFFER_ALLOCS.load(Ordering::Relaxed);
        COUNT_ENABLED.store(1, Ordering::Relaxed);
        let counting = Counting;
        let changed = text.peek().snapshot();
        let again = text.peek().snapshot();
        drop(counting);
        assert_eq!(BUFFER_ALLOCS.load(Ordering::Relaxed) - before, 1);
        assert!(std::rc::Rc::ptr_eq(&changed, &again));
        assert!(first.ends_with('x'));
        assert!(changed.ends_with('y'));
        assert!(!std::rc::Rc::ptr_eq(&first, &changed));
    });
}
#[test]
fn held_view_signals_without_owned_reads_still_copy_no_buffer() {
    on_main(|| {
        let model = SharedTextModel::new(openapp_text::GapBuffer::from("x".repeat(SIZE)));
        let text = model.text_signal();
        let before = BUFFER_ALLOCS.load(Ordering::Relaxed);
        COUNT_ENABLED.store(1, Ordering::Relaxed);
        let counting = Counting;
        for _ in 0..10_000 {
            model
                .replace(BytePos(SIZE - 1)..BytePos(SIZE), "y")
                .unwrap();
        }
        drop(counting);
        assert_eq!(BUFFER_ALLOCS.load(Ordering::Relaxed) - before, 0);
        assert!(text.peek().with(|text| text.ends_with('y')));
    });
}

#[test]
fn formatting_undo_and_redo_do_not_publish_plain_text() {
    on_main(|| {
        use openapp_text::{RichStyle, StyledString, StyledTextModel, TextModel};
        use std::{cell::Cell, rc::Rc};
        let model = SharedTextModel::new(StyledString::with_text("seed", RichStyle::plain()));
        let text = model.text_signal();
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let observed = openapp_signals::derived(move || {
            seen.set(seen.get() + 1);
            text.get().with(str::to_owned)
        });
        assert_eq!(observed.peek(), "seed");
        let before = calls.get();
        model
            .borrow_mut()
            .set_style(BytePos(0)..BytePos(4), RichStyle::plain().with_bold(true));
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(calls.get(), before);
        assert!(model.borrow_mut().try_undo().is_some());
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(calls.get(), before);
        assert!(model.borrow_mut().try_redo().is_some());
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(calls.get(), before);
        assert_eq!(observed.peek(), "seed");
    });
}

#[test]
fn publication_views_and_leases_release_their_model_without_a_cycle() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("owned".to_owned()));
        let weak = owner.weak_reader();
        let observations = owner.publication();
        let text = observations.text_signal();
        let view = text.peek();
        drop(owner);
        drop(observations);
        assert!(weak().is_some());
        assert_eq!(view, "owned");
        drop(view);
        drop(text);
        openapp_signals::SignalRuntime::flush();
        assert!(weak().is_none(),"source views must use bare model readers, not observation leases back to their own signal");
    });
}

#[test]
fn unobserved_gap_publication_copies_no_buffer_for_a_mid_buffer_edit_burst() {
    on_main(|| {
        use openapp_text::GapBuffer;
        let model = SharedTextModel::new(GapBuffer::from("x".repeat(SIZE).as_str()));
        let _publication = model.publication();
        let before = BUFFER_ALLOCS.load(Ordering::Relaxed);
        COUNT_ENABLED.store(1, Ordering::Relaxed);
        let counting = Counting;
        for n in 0..10_000 {
            model
                .replace(
                    BytePos(SIZE / 2)..BytePos(SIZE / 2 + 1),
                    if n % 2 == 0 { "y" } else { "z" },
                )
                .unwrap();
        }
        drop(counting);
        assert_eq!(BUFFER_ALLOCS.load(Ordering::Relaxed)-before,0,"an unobserved gap-backed owner must not materialize its whole two-chunk buffer for equality");
    });
}
