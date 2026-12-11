//! JSON scalar writer shared by Chrome trace and EventLog exports.
//! Non-finite floats always become JSON `null`, never quoted pseudo-numbers.
use openapp_trace::OwnedFieldValue;
use std::fmt::Write as _;

pub(crate) fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
}
pub(crate) fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape(s, &mut out);
    out
}
pub(crate) fn number(n: f64) -> String {
    if n.is_finite() {
        n.to_string()
    } else {
        "null".to_string()
    }
}
pub(crate) fn value(v: &OwnedFieldValue, out: &mut String) {
    match v {
        OwnedFieldValue::I64(n) => {
            let _ = write!(out, "{n}");
        }
        OwnedFieldValue::U64(n) => {
            let _ = write!(out, "{n}");
        }
        OwnedFieldValue::F64(n) => out.push_str(&number(*n)),
        OwnedFieldValue::Bool(b) => {
            let _ = write!(out, "{b}");
        }
        OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => {
            out.push('"');
            escape(s, out);
            out.push('"');
        }
    }
}
#[cfg(test)]
#[path = "../../tests/p4_7/lower_crates_l4_scalar_policy.rs"]
mod tests;
