//! Casos de la 5.5.1 (fase-5-misiones.md). Semanas verificadas con `date.isocalendar()` de Python,
//! como la v1 (`_period_key`).

use chrono::NaiveDate;
use grimoire_domain::quests::{
    InvalidPeriod, Metric, Period, Scope, TEMPLATES, claim_period, period_key, progress, window,
};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

#[test]
fn templates_match_v1() {
    // `constants.QUEST_TEMPLATES` completas, en su orden
    let v1 = [
        (
            "daily_habits_3",
            Scope::Daily,
            Metric::HabitsCompleted,
            3,
            "Triple rito del día",
            "checks",
            25,
        ),
        (
            "daily_focus_50",
            Scope::Daily,
            Metric::FocusMinutes,
            50,
            "50 minutos de foco",
            "clock-bolt",
            25,
        ),
        (
            "daily_task_2",
            Scope::Daily,
            Metric::TasksCompleted,
            2,
            "Despacha 2 tareas",
            "checkbox",
            20,
        ),
        (
            "weekly_focus_120",
            Scope::Weekly,
            Metric::FocusMinutes,
            120,
            "2 horas de foco",
            "clock-hour-4",
            60,
        ),
        (
            "weekly_habits_15",
            Scope::Weekly,
            Metric::HabitsCompleted,
            15,
            "15 hábitos en la semana",
            "flame",
            60,
        ),
        (
            "weekly_diary_3",
            Scope::Weekly,
            Metric::DiaryEntries,
            3,
            "3 entradas de diario",
            "book",
            50,
        ),
        (
            "daily_ledger",
            Scope::Daily,
            Metric::LedgerDays,
            1,
            "Asienta el día",
            "feather",
            15,
        ),
        (
            "weekly_ledger_5",
            Scope::Weekly,
            Metric::LedgerDays,
            5,
            "Cinco días de cuentas",
            "receipt",
            50,
        ),
        (
            "weekly_training_3",
            Scope::Weekly,
            Metric::TrainingDays,
            3,
            "Tres días de palestra",
            "barbell",
            60,
        ),
    ];
    assert_eq!(TEMPLATES.len(), v1.len());
    for (q, (key, scope, metric, target, title, icon, xp)) in TEMPLATES.iter().zip(v1) {
        assert_eq!(
            (
                q.key,
                q.scope,
                q.metric,
                q.target,
                q.title,
                q.icon,
                q.xp_reward
            ),
            (key, scope, metric, target, title, icon, xp),
        );
    }
}

#[test]
fn daily_period_is_the_date() {
    for date in ["2026-12-31", "2027-01-01"] {
        assert_eq!(period_key(Scope::Daily, d(date)), date);
        assert_eq!(window(Scope::Daily, d(date)), (d(date), d(date)));
    }
}

#[test]
fn weekly_window_is_monday_to_sunday() {
    let w51 = (d("2026-12-14"), d("2026-12-20"));
    for date in ["2026-12-14", "2026-12-15", "2026-12-20"] {
        assert_eq!(period_key(Scope::Weekly, d(date)), "2026-W51", "{date}");
        assert_eq!(window(Scope::Weekly, d(date)), w51, "{date}");
    }
}

#[test]
fn weekly_period_across_the_year() {
    let w53 = (d("2026-12-28"), d("2027-01-03"));
    for date in ["2026-12-28", "2026-12-31", "2027-01-01", "2027-01-03"] {
        assert_eq!(period_key(Scope::Weekly, d(date)), "2026-W53", "{date}");
        assert_eq!(window(Scope::Weekly, d(date)), w53, "{date}");
    }
    assert_eq!(period_key(Scope::Weekly, d("2027-01-04")), "2027-W01");
    assert_eq!(
        window(Scope::Weekly, d("2027-01-04")),
        (d("2027-01-04"), d("2027-01-10"))
    );
}

fn period(key: &str, start: &str, end: &str) -> Result<Period, InvalidPeriod> {
    Ok(Period {
        key: key.into(),
        start: d(start),
        end: d(end),
    })
}

#[test]
fn daily_claim_accepts_today_and_yesterday_only() {
    let today = d("2027-01-01");
    let claim = |k| claim_period(Scope::Daily, k, today);
    assert_eq!(
        claim("2027-01-01"),
        period("2027-01-01", "2027-01-01", "2027-01-01")
    );
    // la diaria del 31 de diciembre, reclamada desde la cola pasada la medianoche
    assert_eq!(
        claim("2026-12-31"),
        period("2026-12-31", "2026-12-31", "2026-12-31")
    );
    for bad in [
        "2026-12-30",
        "2027-01-02",
        "2027-1-1",
        "2027-01-01 ",
        "",
        "2026-W53",
    ] {
        assert_eq!(claim(bad), Err(InvalidPeriod), "{bad:?}");
    }
}

#[test]
fn weekly_claim_accepts_this_week_and_the_previous_one() {
    // lunes 2027-01-04: la semana anterior es 2026-W53, que cruza el año
    let today = d("2027-01-04");
    let claim = |k| claim_period(Scope::Weekly, k, today);
    assert_eq!(
        claim("2027-W01"),
        period("2027-W01", "2027-01-04", "2027-01-10")
    );
    assert_eq!(
        claim("2026-W53"),
        period("2026-W53", "2026-12-28", "2027-01-03")
    );
    for bad in [
        "2026-W52",
        "2027-W02",
        "2027-W1",
        "2027-w01",
        "2026-W54",
        "2027-01-04",
        "",
    ] {
        assert_eq!(claim(bad), Err(InvalidPeriod), "{bad:?}");
    }
    // domingo: la semana anterior es 2026-W52; la W53 es la actual
    let sunday = d("2027-01-03");
    assert!(claim_period(Scope::Weekly, "2026-W53", sunday).is_ok());
    assert!(claim_period(Scope::Weekly, "2026-W52", sunday).is_ok());
    assert_eq!(
        claim_period(Scope::Weekly, "2027-W01", sunday),
        Err(InvalidPeriod)
    );
}

#[test]
fn progress_is_capped_at_the_target() {
    assert_eq!(progress(3, 0), (0, false));
    assert_eq!(progress(3, 2), (2, false));
    assert_eq!(progress(3, 3), (3, true));
    assert_eq!(progress(50, 75), (50, true));
    assert_eq!(progress(120, 10_000), (120, true));
}
