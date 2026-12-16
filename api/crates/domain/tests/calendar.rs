//! Casos de la 5.6.1 (fase-5-calendario.md): expansión de series (v1: `_occurrences`) y validación.
//! Días de la semana comprobados con `date.weekday()` de Python.

use chrono::{NaiveDate, NaiveDateTime};
use grimoire_domain::calendar::{
    EventFields, InvalidEvent, InvalidWindow, Recurrence, Series, format_wall, occurrences,
    parse_wall, validate, validate_window,
};

fn dt(s: &str) -> NaiveDateTime {
    parse_wall(s).unwrap()
}

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn series(start: &str, recurrence: Recurrence, until: Option<&str>) -> Series {
    Series {
        start: dt(start),
        recurrence,
        until: until.map(d),
    }
}

fn starts(s: &Series, from: &str, to: &str) -> Vec<String> {
    occurrences(s, d(from), d(to))
        .into_iter()
        .map(format_wall)
        .collect()
}

#[test]
fn weekly_series_in_a_month_window() {
    // v1 `test_calendar_accepts_utc_iso_range`: miércoles 5 de agosto a las 9:30, hasta el 28/11
    let s = series("2026-08-05T09:30", Recurrence::Weekly, Some("2026-11-28"));
    assert_eq!(
        starts(&s, "2026-08-01", "2026-08-31"),
        [
            "2026-08-05T09:30",
            "2026-08-12T09:30",
            "2026-08-19T09:30",
            "2026-08-26T09:30"
        ]
    );
    // salta directo a noviembre; el 25 es la última antes de `until`
    assert_eq!(starts(&s, "2026-11-20", "2026-12-31"), ["2026-11-25T09:30"]);
}

#[test]
fn until_is_inclusive() {
    let s = series("2026-10-01T06:00", Recurrence::Daily, Some("2026-10-03"));
    assert_eq!(
        starts(&s, "2026-09-01", "2026-10-31"),
        ["2026-10-01T06:00", "2026-10-02T06:00", "2026-10-03T06:00"]
    );
}

#[test]
fn window_edges_count() {
    let s = series("2026-08-05T23:59", Recurrence::Weekly, None);
    // exactamente en `from` y en `to`
    assert_eq!(
        starts(&s, "2026-08-12", "2026-08-19"),
        ["2026-08-12T23:59", "2026-08-19T23:59"]
    );
    // un día antes de la primera
    assert!(starts(&s, "2026-08-01", "2026-08-04").is_empty());
}

#[test]
fn weekly_across_new_year_keeps_the_weekday() {
    // martes 29 de diciembre de 2026 → martes 5 y 12 de enero de 2027
    let s = series("2026-12-29T20:00", Recurrence::Weekly, None);
    let got = occurrences(&s, d("2027-01-01"), d("2027-01-14"));
    assert_eq!(got, [dt("2027-01-05T20:00"), dt("2027-01-12T20:00")]);
    assert!(got.iter().all(|t| t.format("%a").to_string() == "Tue"));
}

#[test]
fn single_event_only_on_its_day() {
    let s = series("2026-08-06T12:00", Recurrence::None, None);
    assert_eq!(starts(&s, "2026-08-01", "2026-08-31"), ["2026-08-06T12:00"]);
    assert!(starts(&s, "2026-08-07", "2026-08-31").is_empty());
}

#[test]
fn series_that_ended_before_the_window() {
    let s = series("2026-08-05T09:30", Recurrence::Weekly, Some("2026-09-26"));
    assert!(starts(&s, "2026-10-01", "2026-10-31").is_empty());
}

#[test]
fn reversed_window_is_empty() {
    let s = series("2026-08-05T09:30", Recurrence::Daily, None);
    assert!(starts(&s, "2026-08-10", "2026-08-09").is_empty());
}

#[test]
fn window_limits() {
    assert_eq!(validate_window(d("2026-08-01"), d("2026-10-01")), Ok(())); // 62 días
    assert_eq!(
        validate_window(d("2026-08-01"), d("2026-10-02")),
        Err(InvalidWindow::TooWide)
    );
    assert_eq!(
        validate_window(d("2026-08-02"), d("2026-08-01")),
        Err(InvalidWindow::Reversed)
    );
}

#[test]
fn wall_format_has_no_seconds_or_zone() {
    assert_eq!(format_wall(dt("2026-08-05T09:30")), "2026-08-05T09:30");
    assert!(parse_wall("2026-08-05T09:30:00").is_none());
    assert!(parse_wall("2026-08-05T09:30Z").is_none());
    assert!(parse_wall("2026-08-05").is_none());
}

#[test]
fn recurrence_roundtrip() {
    for r in [Recurrence::None, Recurrence::Daily, Recurrence::Weekly] {
        assert_eq!(Recurrence::parse(r.as_str()), Some(r));
    }
    assert_eq!(Recurrence::parse("monthly"), None);
}

#[test]
fn validation() {
    let base = EventFields {
        title: "Clase",
        color: "#9b7fc4",
        end: Some(dt("2026-08-05T10:50")),
        series: series("2026-08-05T09:30", Recurrence::Weekly, Some("2026-11-28")),
    };
    assert_eq!(validate(&base), Ok(()));
    let check = |f: EventFields| validate(&f);
    assert_eq!(
        check(EventFields {
            title: "  ",
            ..base
        }),
        Err(InvalidEvent::EmptyTitle)
    );
    for bad in ["9b7fc4", "#9b7fc", "#9b7fcg", "purple", "#9B7FC4F"] {
        assert_eq!(
            check(EventFields { color: bad, ..base }),
            Err(InvalidEvent::BadColor),
            "{bad}"
        );
    }
    assert_eq!(
        check(EventFields {
            color: "#9B7FC4",
            ..base
        }),
        Ok(())
    );
    assert_eq!(
        check(EventFields {
            end: Some(dt("2026-08-05T09:29")),
            ..base
        }),
        Err(InvalidEvent::EndBeforeStart)
    );
    // sin fin, y fin igual al inicio, valen; terminar al día siguiente también
    assert_eq!(check(EventFields { end: None, ..base }), Ok(()));
    assert_eq!(
        check(EventFields {
            end: Some(dt("2026-08-06T01:00")),
            ..base
        }),
        Ok(())
    );
    assert_eq!(
        check(EventFields {
            series: series("2026-08-05T09:30", Recurrence::Weekly, Some("2026-08-04")),
            ..base
        }),
        Err(InvalidEvent::UntilBeforeStart)
    );
    assert_eq!(
        check(EventFields {
            series: series("2026-08-05T09:30", Recurrence::None, Some("2026-11-28")),
            ..base
        }),
        Err(InvalidEvent::UntilWithoutRecurrence)
    );
}
