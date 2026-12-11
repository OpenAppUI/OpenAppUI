//! Workspace restore/save and persistence refusals carry a kind an app can
//! match on, not only a message.
#![cfg(feature = "ui-testing")]
use openapp::{prelude::*, testing::run};

fn app_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!(
        "openapp-workspace-kinds-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

fn codec() -> WorkspaceCodec<u32> {
    WorkspaceCodec::new(
        1,
        |value: &u32| Ok(value.to_le_bytes().to_vec()),
        |_, bytes| {
            <[u8; 4]>::try_from(bytes)
                .map(u32::from_le_bytes)
                .map_err(|_| WorkspaceError::new(WorkspaceErrorKind::Decode, "short payload"))
        },
    )
}

fn envelope(version: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = b"OAWS".to_vec();
    bytes.extend(version.to_le_bytes());
    bytes.extend(payload);
    bytes
}

fn stored(id: &str, bytes: &[u8]) {
    Preferences::load(id)
        .unwrap()
        .try_set_bytes("workspace", bytes)
        .unwrap();
}

fn restore_kind(id: &str) -> WorkspaceErrorKind {
    WorkspaceState::restore(id, "workspace", 0, codec())
        .err()
        .expect("restore refused")
        .kind()
}

#[test]
fn restore_refusals_name_their_cause() {
    run(|| {
        let id = app_id();
        stored(&id, b"junk");
        assert_eq!(restore_kind(&id), WorkspaceErrorKind::Malformed);
        stored(&id, &envelope(9, &1u32.to_le_bytes()));
        assert_eq!(restore_kind(&id), WorkspaceErrorKind::NewerVersion);
        stored(&id, &envelope(1, b"x"));
        assert_eq!(restore_kind(&id), WorkspaceErrorKind::Decode);
    });
}

#[test]
fn save_refusals_name_their_cause() {
    run(|| {
        let id = app_id();
        let owner = SignalScope::new();
        let state = owner.run(|| WorkspaceState::restore(&id, "workspace", 7, codec()).unwrap());
        state.flush().unwrap();
        // Another writer replaced the stored workspace with a damaged one.
        stored(&id, &envelope(1, b"broken"));
        state.update_model(|value| *value = 8);
        let conflict = state.flush().expect_err("refused");
        assert_eq!(conflict.kind(), WorkspaceErrorKind::Conflict);
        assert!(!conflict.to_string().is_empty());
        drop(owner);
        assert_eq!(
            state.flush().expect_err("refused").kind(),
            WorkspaceErrorKind::Retired
        );
    });
}

#[test]
fn a_writer_refusal_and_a_retired_owner_are_different_persist_kinds() {
    run(|| {
        let owner = SignalScope::new();
        let source = Signal::new(1u32);
        let binding = owner.run(|| {
            persist_with(source.read_only(), |_| {
                Err(PersistError::new(PersistErrorKind::Rejected, "no"))
            })
        });
        assert_eq!(
            binding.flush().unwrap_err().kind(),
            PersistErrorKind::Rejected
        );
        drop(owner);
        assert_eq!(
            binding.flush().unwrap_err().kind(),
            PersistErrorKind::Retired
        );
    });
}

#[test]
fn a_failed_commit_is_observed_as_the_typed_persist_error() {
    run(|| {
        let owner = SignalScope::new();
        let source = Signal::new(1u32);
        let binding = owner.run(|| {
            persist_with(source.read_only(), |_| {
                Err(PersistError::new(PersistErrorKind::Storage, "disk full"))
            })
        });
        let _ = binding.flush();
        let observed: Option<PersistError> = binding.error_signal().peek();
        assert_eq!(observed.map(|e| e.kind()), Some(PersistErrorKind::Storage));
    });
}
