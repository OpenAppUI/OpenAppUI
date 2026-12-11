//! A handle taken from an editor builder hands out the editor's refusal
//! signal at once, before `build()`: the signal bound then is the one the
//! built editor writes its refusals to. Pinned for the four editors.

#![forbid(unsafe_code)]

use openapp_text::{EditHistory, GapBuffer, RichStyle, StyledString};
use openapp_widgets::{rich_text_area, rich_text_field, text_area, text_field, TextInputRefusal};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const OVER_BUDGET: Option<TextInputRefusal> = Some(TextInputRefusal::Utf8ByteLimit {
    limit: 3,
    resulting_bytes: 8,
});

/// Take the handle and its refusal signal first, build second, then make the
/// built editor refuse a checked write.
macro_rules! bound_before_build_sees_the_refusal {
    ($builder:expr) => {{
        let builder = $builder.max_utf8_bytes(3);
        let handle = builder.handle();
        let refusal = handle.input_refusal_signal();
        assert_eq!(refusal.get(), None, "nothing was refused yet");
        let _editor = builder.build();
        assert!(handle.set_text_checked("too long").is_err());
        assert_eq!(refusal.get(), OVER_BUDGET);
        assert_eq!(handle.input_refusal_signal().get(), OVER_BUDGET);
        assert_eq!(handle.clone().input_refusal_signal().get(), OVER_BUDGET);
    }};
}

#[test]
fn a_text_fields_refusal_signal_bound_before_build_sees_the_refusal() {
    on_main(|| {
        bound_before_build_sees_the_refusal!(text_field(EditHistory::new(GapBuffer::new())));
    });
}

#[test]
fn a_text_areas_refusal_signal_bound_before_build_sees_the_refusal() {
    on_main(|| {
        bound_before_build_sees_the_refusal!(text_area(EditHistory::new(GapBuffer::new())));
    });
}

#[test]
fn a_rich_text_fields_refusal_signal_bound_before_build_sees_the_refusal() {
    on_main(|| {
        bound_before_build_sees_the_refusal!(rich_text_field(StyledString::with_text(
            "",
            RichStyle::default()
        )));
    });
}

#[test]
fn a_rich_text_areas_refusal_signal_bound_before_build_sees_the_refusal() {
    on_main(|| {
        bound_before_build_sees_the_refusal!(rich_text_area(StyledString::with_text(
            "",
            RichStyle::default()
        )));
    });
}
