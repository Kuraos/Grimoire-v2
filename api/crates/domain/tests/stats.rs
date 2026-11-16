//! Casos de la 5.2.1 (fase-5-estadisticas.md): `backend/routers/stats.py` y
//! `scheduled_occasions` de la v1. Fechas fijas: 2026-10-26 es lunes.

use chrono::NaiveDate;
use grimoire_domain::cadence::{Cadence, WeekdaySet, WeeklyTarget};
use grimoire_domain::stats::{Period, fill_days, period_start, rate, scheduled_occasions};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn lv() -> Cadence {
    Cadence::Daily {
        days: WeekdaySet::parse("0,1,2,3,4").unwrap(),
    }
}

fn every_day() -> Cadence {
    Cadence::Daily { days: None }
}

fn weekly(n: u8) -> Cadence {
    Cadence::Weekly {
        target: WeeklyTarget::new(n).unwrap(),
    }
}

#[test]
fn period_parses_the_three_values_and_nothing_else() {
    assert_eq!(Period::parse("week"), Some(Period::Week));
    assert_eq!(Period::parse("month"), Some(Period::Month));
    assert_eq!(Period::parse("year"), Some(Period::Year));
    // v1: `?period=SIGLO` → 422
    assert_eq!(Period::parse("SIGLO"), None);
    assert_eq!(Period::parse(""), None);
}

#[test]
fn period_start_is_today_minus_6_29_or_364() {
    let today = d("2026-11-16");
    assert_eq!(period_start(Period::Week, today), d("2026-11-10"));
    assert_eq!(period_start(Period::Month, today), d("2026-10-18"));
    assert_eq!(period_start(Period::Year, today), d("2025-11-17"));
}

#[test]
fn weekdays_habit_asks_five_times_in_any_seven_days() {
    // v1: test_habits_possible_counts_only_the_occasions_a_habit_asked_for
    let old = d("2026-08-01");
    for end in ["2026-11-01", "2026-10-28", "2026-10-31"] {
        let end = d(end);
        let start = period_start(Period::Week, end);
        assert_eq!(scheduled_occasions(&[(lv(), old)], start, end), 5, "{end}");
    }
}

#[test]
fn weekly_habit_asks_its_target_per_iso_week_touched() {
    let old = d("2026-08-01");
    // lunes a domingo: una semana ISO
    assert_eq!(
        scheduled_occasions(&[(weekly(2), old)], d("2026-10-26"), d("2026-11-01")),
        2
    );
    // miércoles a martes: dos semanas ISO
    assert_eq!(
        scheduled_occasions(&[(weekly(2), old)], d("2026-10-28"), d("2026-11-03")),
        4
    );
}

#[test]
fn a_habit_does_not_ask_before_it_exists() {
    let (start, end) = (d("2026-10-26"), d("2026-11-01"));
    // creado el jueves: jueves a domingo
    assert_eq!(
        scheduled_occasions(&[(every_day(), d("2026-10-29"))], start, end),
        4
    );
    // creado después del periodo
    assert_eq!(
        scheduled_occasions(&[(every_day(), d("2026-11-02"))], start, end),
        0
    );
    // L–V creado el sábado: el fin de semana no pide nada (no hay piso de 1)
    assert_eq!(
        scheduled_occasions(&[(lv(), d("2026-10-31"))], start, end),
        0
    );
    // semanal creado el domingo: esa semana pide la meta entera, como en la v1
    assert_eq!(
        scheduled_occasions(&[(weekly(3), d("2026-11-01"))], start, end),
        3
    );
}

#[test]
fn occasions_add_up_across_habits() {
    let old = d("2026-08-01");
    let habits = [(lv(), old), (every_day(), old), (weekly(2), old)];
    assert_eq!(
        scheduled_occasions(&habits, d("2026-10-26"), d("2026-11-01")),
        5 + 7 + 2
    );
    assert_eq!(
        scheduled_occasions(&[], d("2026-10-26"), d("2026-11-01")),
        0
    );
}

#[test]
fn fill_days_puts_every_day_of_the_range_with_zero_when_empty() {
    let rows = [(d("2026-10-27"), 40), (d("2026-10-30"), 15)];
    let filled = fill_days(d("2026-10-26"), d("2026-11-01"), &rows);
    assert_eq!(
        filled,
        vec![
            (d("2026-10-26"), 0),
            (d("2026-10-27"), 40),
            (d("2026-10-28"), 0),
            (d("2026-10-29"), 0),
            (d("2026-10-30"), 15),
            (d("2026-10-31"), 0),
            (d("2026-11-01"), 0),
        ]
    );
    // un año: 365 días
    assert_eq!(fill_days(d("2025-11-17"), d("2026-11-16"), &[]).len(), 365);
}

#[test]
fn rate_is_a_percentage_with_one_decimal_and_zero_without_occasions() {
    assert_eq!(rate(0, 0), 0.0);
    assert_eq!(rate(3, 0), 0.0);
    assert_eq!(rate(2, 3), 66.7);
    assert_eq!(rate(5, 5), 100.0);
    // un semanal con marcas de más no pasa de 100 (decisión 4)
    assert_eq!(rate(5, 4), 100.0);
}
