use openapp_model::*;
fn doc() -> DocumentSession<EditStore<String>> {
    DocumentSession::new(EditStore::new("a".into(), 10), Some("original.txt".into()))
}
#[test]
fn save_acknowledges_exact_snapshot_and_undo_reaches_saved_state() {
    let d = doc();
    d.model().edit("B", |v| *v = "b".into()).unwrap();
    let save = d.begin_save(None).unwrap();
    d.model().edit("C", |v| *v = "c".into()).unwrap();
    assert!(matches!(d.begin_save(None), Err(DocumentError::Busy)));
    d.finish_save(&save, Ok(())).unwrap();
    assert!(d.is_dirty());
    d.model().undo().unwrap();
    assert!(!d.is_dirty());
}
#[test]
fn failed_save_as_preserves_original_location_and_dirty_state() {
    let d = doc();
    d.model().edit("edit", |v| v.push('!')).unwrap();
    let s = d.begin_save(Some("new.txt".into())).unwrap();
    assert!(d
        .finish_save(&s, Err(DocumentError::Failed("disk full".into())))
        .is_err());
    assert_eq!(
        d.state_signal().peek().location,
        Some("original.txt".into())
    );
    assert!(d.is_dirty());
}
#[test]
fn picker_cancellation_and_busy_reservation_are_synchronous() {
    let d = doc();
    d.begin_choose().unwrap();
    assert!(matches!(d.begin_save(None), Err(DocumentError::Busy)));
    d.finish_choose().unwrap();
    assert_eq!(
        d.state_signal().peek().location,
        Some("original.txt".into())
    );
    assert_eq!(d.state_signal().peek().phase, DocumentPhase::Idle);
}
#[test]
fn discard_never_authorizes_newer_edits() {
    let d = doc();
    let request = d.request_leave().unwrap();
    d.model().edit("later", |v| v.push('!')).unwrap();
    assert_eq!(
        d.resolve_leave(&request, LeaveIntent::DiscardChanges),
        LeaveResolution::Changed
    );
    assert_eq!(
        d.resolve_leave(&request, LeaveIntent::DiscardChanges),
        LeaveResolution::Stale
    );
}
#[test]
fn saving_during_confirmation_allows_only_clean_completion() {
    let d = doc();
    d.model().edit("edit", |v| v.push('!')).unwrap();
    let r = d.request_leave().unwrap();
    let s = d.begin_save(None).unwrap();
    assert_eq!(
        d.check_leave(&r, LeaveIntent::RequireSaved),
        LeaveResolution::Changed
    );
    d.finish_save(&s, Ok(())).unwrap();
    assert_eq!(
        d.resolve_leave(&r, LeaveIntent::RequireSaved),
        LeaveResolution::Allowed
    );
}
#[test]
fn foreign_and_retired_results_are_inert() {
    let a = doc();
    let b = doc();
    let save = a.begin_save(None).unwrap();
    assert_eq!(b.finish_save(&save, Ok(())), Err(DocumentError::Stale));
    a.retire();
    assert_eq!(a.finish_save(&save, Ok(())), Err(DocumentError::Stale));
    assert_eq!(a.state_signal().peek().phase, DocumentPhase::Retired);
}
#[test]
fn active_preview_cannot_be_saved_or_discarded() {
    let d = doc();
    let _preview = d.model().begin("preview").unwrap();
    assert!(matches!(d.begin_save(None), Err(DocumentError::Unsettled)));
    assert!(matches!(d.request_leave(), Err(DocumentError::Unsettled)));
}
#[test]
fn recovery_never_changes_acknowledged_file_baseline() {
    let d = doc();
    d.model().edit("edit", |v| v.push('!')).unwrap();
    assert_eq!(d.begin_recovery().unwrap(), "a!");
    assert!(d.is_dirty());
    assert!(matches!(d.begin_save(None), Err(DocumentError::Busy)));
    d.finish_recovery(Ok(()));
    assert!(d.is_dirty());
}
#[test]
fn recovered_data_is_explicitly_unsaved_without_new_history() {
    let d = doc();
    d.model().mark_unsaved();
    assert!(d.is_dirty());
    assert!(d.model().status_signal().peek().undo_label.is_none());
    let s = d.begin_save(None).unwrap();
    d.finish_save(&s, Ok(())).unwrap();
    assert!(!d.is_dirty());
}
#[test]
fn repeated_close_reuses_decision_and_cancel_does_not_close_other_document() {
    let a = doc();
    let b = doc();
    let r = a.request_leave().unwrap();
    let repeat = a.request_leave().unwrap();
    assert_eq!(b.cancel_leave(&r), LeaveResolution::Stale);
    assert_eq!(a.cancel_leave(&repeat), LeaveResolution::Cancelled);
    assert_eq!(
        a.check_leave(&r, LeaveIntent::DiscardChanges),
        LeaveResolution::Stale
    );
}
