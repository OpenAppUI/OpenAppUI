//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29), a single-line  ║
//! ║  field's preedit admission disagrees with its own commit.                ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap (`crates/openapp-widgets/src/editor/ime.rs`): `SharedModelAdapter::
//! can_set_composition` admits a preedit through `EditGate::admit_bytes(..,
//! single_line = false)` — it counts every byte of the preedit — while
//! `cap_ime_replace` (the commit) admits with the field's real `single_line`
//! and `user_replacement` strips the hard breaks a single-line field never
//! keeps. A byte-capped single-line field therefore REFUSES to show a preedit
//! whose committed form fits exactly: the IME candidate never appears, yet the
//! same text commits fine. Two admissions, one field.
//!
//! What this pins: a single-line field with `max_utf8_bytes(2)` shows the
//! preedit `"ab\n"` (its single-line form `"ab"` fits) and commits it as
//! `"ab"`. The control (`max_utf8_bytes(3)`) is green today and proves the
//! path: the same preedit is admitted when its raw bytes fit.
//!
//! Greens when preedit admission uses the field's single-line policy (fix
//! plan: "IME admission"). DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{EditHistory, GapBuffer};
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextFieldHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn mount_capped(cap: usize, raw: u64) -> (Runtime, TextFieldHandle<EditHistory<GapBuffer>>) {
    install_defaults();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let builder = text_field(EditHistory::new(GapBuffer::from(String::new())))
        .max_utf8_bytes(cap)
        .auto_focus(true);
    let handle = builder.handle();
    let (id, _keep) = runtime.insert_dyn_scoped(Box::new(builder.build()));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 320.0,
        height: 160.0,
    });
    (runtime, handle)
}

fn compose(runtime: &mut Runtime, preedit: &str) {
    let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
        preedit: preedit.to_owned(),
        cursor: Some((preedit.len(), preedit.len())),
    });
    SignalRuntime::flush();
}

fn commit(runtime: &mut Runtime, text: &str) {
    let _ = runtime.dispatch_event(&UiEvent::ImeCommit {
        text: text.to_owned(),
    });
    SignalRuntime::flush();
}

#[test]
fn a_single_line_field_admits_the_preedit_its_commit_would_accept() {
    on_main(|| {
        // Control (green at HEAD): three raw bytes fit a three-byte cap.
        let (mut runtime, handle) = mount_capped(3, 0x5C1E_0003);
        compose(&mut runtime, "ab\n");
        assert!(
            !handle.text().with(str::to_owned).is_empty(),
            "control: a preedit whose raw bytes fit the cap is shown"
        );
        commit(&mut runtime, "ab\n");
        assert_eq!(
            handle.text().with(str::to_owned),
            "ab",
            "control: the single-line commit strips the hard break"
        );

        // Subject (RED at HEAD): the committed form "ab" fits a two-byte cap,
        // so the preedit must be shown — the field's commit admits it.
        let (mut runtime, handle) = mount_capped(2, 0x5C1E_0002);
        compose(&mut runtime, "ab\n");
        assert!(
            !handle.text().with(str::to_owned).is_empty(),
            "a single-line field must admit a preedit whose single-line form fits its byte cap \
             (RED at HEAD: can_set_composition counts the hard break the commit strips)"
        );
        commit(&mut runtime, "ab\n");
        assert_eq!(
            handle.text().with(str::to_owned),
            "ab",
            "the same text commits as its single-line form"
        );
    });
}
