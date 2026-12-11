//! One textual field renderer for the log and performance subscribers.
use crate::{Field, OwnedFieldValue, RedactedFieldValue};
use std::fmt::Write as _;

pub(crate) fn render_fields(fields: &[Field<'_>]) -> String {
    let mut out = String::new();
    for (index, (key, value)) in fields.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let value = RedactedFieldValue::from_borrowed(key, value);
        let _ = write!(out, "{key}=");
        match value.as_owned() {
            OwnedFieldValue::I64(v) => {
                let _ = write!(out, "{v}");
            }
            OwnedFieldValue::U64(v) => {
                let _ = write!(out, "{v}");
            }
            OwnedFieldValue::F64(v) => {
                let _ = write!(out, "{v}");
            }
            OwnedFieldValue::Bool(v) => {
                let _ = write!(out, "{v}");
            }
            OwnedFieldValue::Str(v) | OwnedFieldValue::Debug(v) => out.push_str(v),
        }
    }
    out
}
