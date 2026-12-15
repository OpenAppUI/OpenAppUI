use openapp_civil::*;
fn dt(y: i32, m: u8, d: u8, h: u8, min: u8) -> DateTime {
    DateTime::new(CalendarDate::from_ymd(y, m, d), Time::from_hms(h, min, 0))
}
#[test]
fn folds_gaps_and_exact_instant_roundtrips() {
    let zone = CivilTimeZone::named("America/Los_Angeles").unwrap();
    assert_eq!(
        zone.resolve_local(dt(2026, 3, 8, 2, 30)),
        Ok(LocalResolution::Gap)
    );
    let LocalResolution::Fold(early, late) = zone.resolve_local(dt(2026, 11, 1, 1, 30)).unwrap()
    else {
        panic!("fold required")
    };
    assert_eq!(late.unix_seconds() - early.unix_seconds(), 3600);
    assert_eq!(early.offset_seconds(), -25200);
    assert_eq!(late.offset_seconds(), -28800);
    assert_eq!(early.date_time(), late.date_time());
    assert_eq!(zone.at_instant(early.unix_seconds()).unwrap(), early);
    assert_eq!(zone.at_instant(late.unix_seconds()).unwrap(), late);
}
#[test]
fn civil_day_boundaries_resolve_actual_lengths_and_skipped_dates() {
    for (zone, date, want) in [
        ("America/Los_Angeles", dt(2026, 3, 8, 0, 0).date, 23 * 3600),
        ("America/Los_Angeles", dt(2026, 11, 1, 0, 0).date, 25 * 3600),
        (
            "Australia/Lord_Howe",
            dt(2026, 4, 5, 0, 0).date,
            24 * 3600 + 1800,
        ),
        (
            "Australia/Lord_Howe",
            dt(2026, 10, 4, 0, 0).date,
            23 * 3600 + 1800,
        ),
        ("Pacific/Apia", dt(2011, 12, 30, 0, 0).date, 0),
    ] {
        let day = CivilTimeZone::named(zone).unwrap().day(date).unwrap();
        assert_eq!(day.duration_seconds(), want, "{zone} {date:?}");
    }
    let zone = CivilTimeZone::named("America/Sao_Paulo").unwrap();
    let day = zone.day(dt(2018, 11, 4, 0, 0).date).unwrap();
    assert_eq!(
        zone.at_instant(day.start()).unwrap().date_time().time.hour,
        1
    );
    assert_eq!(day.duration_seconds(), 23 * 3600);
}
#[test]
fn checked_edits_refuse_invalid_raw_inputs_and_unknown_zones() {
    assert!(matches!(
        CivilTimeZone::named("No/Such_Zone"),
        Err(ZoneError::UnknownZone)
    ));
    let zone = CivilTimeZone::named("UTC").unwrap();
    let mut raw = dt(2026, 2, 28, 12, 0);
    raw.date.day = 30;
    assert_eq!(zone.resolve_local(raw), Err(ZoneError::InvalidCivil));
    raw = dt(2026, 2, 28, 12, 0);
    raw.time.hour = 25;
    assert_eq!(zone.resolve_local(raw), Err(ZoneError::InvalidCivil));
    assert_eq!(zone.at_instant(i64::MAX), Err(ZoneError::OutOfRange));
    assert_eq!(zone.offset_at(i64::MAX), 0);
    assert_eq!(zone.offset_at(i64::MIN), 0);
}
