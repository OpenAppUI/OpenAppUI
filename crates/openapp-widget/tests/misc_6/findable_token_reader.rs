//! A custom `Findable` reads back the undo token it opened its replace-all
//! transaction with: `ReplaceAllTransaction::edit_history_token(&self)` returns
//! what `with_edit_history_token` stored, and `None` for the no-op handle.

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_widget::{FindMatch, FindOptions, Findable, ReplaceAllTransaction};

struct Editor {
    committed: Cell<Option<Option<u64>>>,
}

impl Findable for Editor {
    fn find(&self, _query: &str, _options: FindOptions) -> Vec<FindMatch> {
        Vec::new()
    }
    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        ReplaceAllTransaction::with_edit_history_token(7)
    }
    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        self.committed.set(Some(txn.edit_history_token()));
    }
}

#[test]
fn a_custom_findable_reads_its_token_back_at_commit() {
    let editor = Editor {
        committed: Cell::new(None),
    };
    let txn = editor.begin_replace_all_transaction();
    editor.commit_replace_all_transaction(txn);
    assert_eq!(editor.committed.get(), Some(Some(7)));
    assert_eq!(ReplaceAllTransaction::noop().edit_history_token(), None);
}
