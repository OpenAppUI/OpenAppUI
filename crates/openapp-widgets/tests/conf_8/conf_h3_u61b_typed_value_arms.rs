//! **Heat 3 / U6-1 stage b — the date arms of `Value` carry the civil family.**
//!
//! `format::value(&Value, &Locale)` is the one formatting door, and its date
//! arms took loose fields (`Date { year, month, day, style }`, `Time { hour,
//! minute, second }`, …) beside the civil family (`openapp_civil::{CalendarDate,
//! Time, DateTime}`) every producer already holds: each call site unpacked its
//! value field by field, and a zoned instant's `date_time()` could not be
//! handed over whole. The door (ruling: opted in): `Value::Date { date:
//! CalendarDate, .. }`, `Value::YearMonth { date: CalendarDate }`,
//! `Value::Time { time: Time, .. }`, `Value::DateTime { date_time: DateTime,
//! .. }`.
//!
//! The source arm reads `crates/openapp-i18n/src/format/value.rs` as Rust (syn —
//! comments are not code): each of the four arms carries no loose civil field
//! (`year` `month` `day` `hour` `minute` `second`) and holds its family type.
//! Each finding names the arm and the field.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// `(arm, the family type it must hold)`.
const ARMS: [(&str, &str); 4] = [
    ("Date", "CalendarDate"),
    ("YearMonth", "CalendarDate"),
    ("Time", "Time"),
    ("DateTime", "DateTime"),
];
const LOOSE: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];

fn findings(file: &syn::File) -> Vec<String> {
    let Some(value) = file.items.iter().find_map(|item| match item {
        syn::Item::Enum(e) if e.ident == "Value" => Some(e),
        _ => None,
    }) else {
        return vec!["no `enum Value` in format/value.rs".to_owned()];
    };
    let mut out = Vec::new();
    for (arm, family) in ARMS {
        let Some(variant) = value.variants.iter().find(|v| v.ident == arm) else {
            out.push(format!("`Value::{arm}` is missing"));
            continue;
        };
        let fields: Vec<(String, String)> = variant
            .fields
            .iter()
            .map(|f| {
                let name = f
                    .ident
                    .as_ref()
                    .map_or_else(String::new, ToString::to_string);
                let ty = match &f.ty {
                    syn::Type::Path(p) => p
                        .path
                        .segments
                        .last()
                        .map_or_else(String::new, |s| s.ident.to_string()),
                    _ => String::new(),
                };
                (name, ty)
            })
            .collect();
        for (name, _) in fields
            .iter()
            .filter(|(name, _)| LOOSE.contains(&name.as_str()))
        {
            out.push(format!("`Value::{arm}` carries the loose field `{name}`"));
        }
        if !fields.iter().any(|(_, ty)| ty == family) {
            out.push(format!("`Value::{arm}` holds no `{family}`"));
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=source-arm; mechanism=crates/openapp-i18n/src/format/value.rs's enum Value: the Date / YearMonth / Time / DateTime arms carry no loose year / month / day / hour / minute / second field and hold CalendarDate / CalendarDate / Time / DateTime
#[test]
fn the_date_arms_carry_the_civil_family() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-i18n/src/format/value.rs");
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let file = syn::parse_file(&source).expect("value.rs parses");
    let out = findings(&file);
    assert!(
        out.is_empty(),
        "[U6-1 b source] {} finding(s):\n{}",
        out.len(),
        out.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=source-arm; mechanism=the U6-1 b arm reports a loose field, a missing family type and a missing arm, and accepts the typed shape
#[test]
fn the_typed_arm_census_sees_every_shape() {
    let loose: syn::File = syn::parse_str(
        "pub enum Value { Date { year: i32, month: u8, day: u8, style: DateStyle }, YearMonth { date: CalendarDate }, \
         Time { time: Time, seconds: bool } }",
    )
    .unwrap();
    let got = findings(&loose);
    assert_eq!(got.len(), 5, "[U6-1 b census self-test] {got:#?}");
    for want in [
        "`Value::Date` carries the loose field `year`",
        "`Value::Date` holds no `CalendarDate`",
        "`Value::DateTime` is missing",
    ] {
        assert!(got.iter().any(|f| f == want), "{want}: {got:#?}");
    }
    let typed: syn::File = syn::parse_str(
        "pub enum Value { Date { date: CalendarDate, style: DateStyle }, YearMonth { date: openapp_civil::CalendarDate }, \
         Time { time: Time, seconds: bool }, DateTime { date_time: DateTime, style: DateStyle } }",
    )
    .unwrap();
    assert!(findings(&typed).is_empty(), "{:#?}", findings(&typed));
}
