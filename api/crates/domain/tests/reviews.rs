//! Casos de la 5.4.1 (fase-5-revision.md). Semanas verificadas con `date.isocalendar()` de Python
//! y deltas con `round(x, 1)`, como la v1.

use chrono::NaiveDate;
use grimoire_domain::reviews::{
    InvalidRating, InvalidWeek, IsoWeek, REVIEW_XP, iso_week_of, parse_iso_week, validate_rating,
    validate_week, week_bounds, xp_delta_pct,
};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

#[test]
fn iso_week_matches_python_isocalendar() {
    for (date, week) in [
        ("2025-12-29", "2026-W01"), // lunes de diciembre que ya es 2026
        ("2026-01-01", "2026-W01"),
        ("2026-12-14", "2026-W51"),
        ("2026-12-20", "2026-W51"),
        ("2026-12-21", "2026-W52"),
        ("2026-12-28", "2026-W53"),
        ("2026-12-31", "2026-W53"),
        ("2027-01-01", "2026-W53"), // enero que aún es 2026
        ("2027-01-03", "2026-W53"),
        ("2027-01-04", "2027-W01"),
    ] {
        assert_eq!(iso_week_of(d(date)), week, "{date}");
    }
}

#[test]
fn week_bounds_are_monday_and_sunday() {
    let crossing = (d("2026-12-28"), d("2027-01-03"));
    for date in ["2026-12-28", "2026-12-31", "2027-01-01", "2027-01-03"] {
        assert_eq!(week_bounds(d(date)), crossing, "{date}");
    }
    assert_eq!(week_bounds(d("2027-01-04")).0, d("2027-01-04"));
    assert_eq!(week_bounds(d("2026-12-27")).1, d("2026-12-27"));
}

#[test]
fn parse_accepts_real_weeks() {
    assert_eq!(
        parse_iso_week("2026-W53"),
        Ok(IsoWeek {
            year: 2026,
            week: 53
        })
    );
    assert_eq!(parse_iso_week("2027-W01").unwrap().to_string(), "2027-W01");
    assert_eq!(parse_iso_week("2020-W53").unwrap().week, 53);
}

#[test]
fn parse_rejects_weeks_that_do_not_exist() {
    for raw in ["2026-W00", "2026-W54", "2027-W53", "2025-W53"] {
        assert_eq!(parse_iso_week(raw), Err(InvalidWeek::Malformed), "{raw}");
    }
}

#[test]
fn parse_rejects_bad_shape() {
    for raw in [
        "",
        "2026W51",
        "2026-w51",
        "2026-W5",
        "2026-W051",
        " 2026-W51",
        "2026-W51 ",
        "2026-W+1",
        "+026-W51",
        "26-W51",
        "2026-51",
        "2026-W5a",
        "２026-W51",
    ] {
        assert_eq!(parse_iso_week(raw), Err(InvalidWeek::Malformed), "{raw:?}");
    }
}

#[test]
fn validate_week_rejects_future_and_accepts_past() {
    let today = d("2026-12-15"); // 2026-W51
    assert!(validate_week("2026-W51", today).is_ok());
    assert!(validate_week("2026-W50", today).is_ok());
    assert!(validate_week("2019-W01", today).is_ok());
    assert_eq!(validate_week("2026-W52", today), Err(InvalidWeek::Future));
    assert_eq!(validate_week("2027-W01", today), Err(InvalidWeek::Future));
    assert_eq!(
        validate_week("2026-W54", today),
        Err(InvalidWeek::Malformed)
    );
}

#[test]
fn validate_week_across_the_year_boundary() {
    // el 1 de enero de 2027 sigue en 2026-W53: esa semana no es futura, 2027-W01 sí
    let today = d("2027-01-01");
    assert!(validate_week("2026-W53", today).is_ok());
    assert_eq!(validate_week("2027-W01", today), Err(InvalidWeek::Future));
    // domingo: última hora de la semana; el lunes siguiente ya vale
    assert_eq!(
        validate_week("2027-W01", d("2027-01-03")),
        Err(InvalidWeek::Future)
    );
    assert!(validate_week("2027-W01", d("2027-01-04")).is_ok());
}

#[test]
fn xp_delta_matches_v1() {
    assert_eq!(xp_delta_pct(150, 100), Some(50.0));
    assert_eq!(xp_delta_pct(100, 300), Some(-66.7));
    assert_eq!(xp_delta_pct(0, 50), Some(-100.0));
    // empates al par, como `round` de Python: 0.25 → 0.2 y 0.75 → 0.8
    assert_eq!(xp_delta_pct(401, 400), Some(0.2));
    assert_eq!(xp_delta_pct(403, 400), Some(0.8));
}

#[test]
fn xp_delta_is_none_without_previous_xp() {
    assert_eq!(xp_delta_pct(90, 0), None);
    assert_eq!(xp_delta_pct(0, 0), None);
}

#[test]
fn rating_is_optional_one_to_five() {
    assert_eq!(REVIEW_XP, 30);
    assert_eq!(validate_rating(None), Ok(()));
    for r in 1..=5 {
        assert_eq!(validate_rating(Some(r)), Ok(()));
    }
    assert_eq!(validate_rating(Some(0)), Err(InvalidRating));
    assert_eq!(validate_rating(Some(6)), Err(InvalidRating));
    assert_eq!(validate_rating(Some(-1)), Err(InvalidRating));
}
