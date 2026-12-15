//! `GET /stats?period=week|month|year` (fase-5-estadisticas.md, 5.2.3). Solo lee, en un `batch`.
//! No carga marcas: las rachas y el heatmap los lee la página de `GET /habits` y
//! `GET /habits/heatmap` (decisión 2).

use axum::Json;
use axum::extract::{Query, State};
use chrono::{Days, NaiveDate};
use grimoire_domain::cadence::Cadence;
use grimoire_domain::stats::{Period, fill_days, period_start, rate, scheduled_occasions};
use serde::{Deserialize, Serialize};
use worker::{D1Result, query};

use crate::habits::{cadence_of, parse_date};
use crate::{AppError, AppState, local_date_of, log_d1, today};

/// `xp_log` no tiene `local_date` (decisión 3): el día sale de `created_at` con el desfase de
/// America/Bogota, que no tiene horario de verano. Por fila con `Intl`, como el diario, un año de
/// XP son miles de llamadas y no cabe en los 10 ms.
const LOCAL_SHIFT: &str = "-5 hours";
/// Medianoche local en UTC.
pub(crate) const LOCAL_MIDNIGHT_UTC: &str = "T05:00:00Z";

/// ?1 desde · ?2 hasta (instantes) · ?3 desfase
const XP_BY_DAY: &str = "SELECT date(created_at, ?3) AS day, SUM(amount) AS xp FROM xp_log \
     WHERE created_at >= ?1 AND created_at < ?2 GROUP BY day";
/// ?1 desde · ?2 hasta (instantes). Categoría actual del hábito, archivados incluidos (v1).
const XP_BY_CATEGORY: &str = "SELECT h.category, SUM(x.amount) AS xp FROM xp_log x \
     JOIN habits h ON h.id = x.source_id \
     WHERE x.source = 'habit' AND x.created_at >= ?1 AND x.created_at < ?2 \
     GROUP BY h.category ORDER BY h.category";
/// ?1 desde · ?2 hasta (días). Solo hábitos activos, como el denominador (decisión 4).
pub(crate) const MARKS: &str = "SELECT COUNT(*) AS v FROM habit_logs l JOIN habits h ON h.id = l.habit_id \
     WHERE h.active = 1 AND l.local_date >= ?1 AND l.local_date <= ?2";
pub(crate) const ACTIVE_HABITS: &str =
    "SELECT frequency, days, target_per_week, created_at FROM habits WHERE active = 1";
/// ?1 desde · ?2 hasta (días)
pub(crate) const POMODORO: &str = "SELECT COUNT(*) AS sessions, COALESCE(SUM(work_minutes), 0) AS minutes \
     FROM pomodoro_sessions WHERE completed = 1 AND local_date >= ?1 AND local_date <= ?2";
/// ?1 desde · ?2 hasta (días)
pub(crate) const TASKS_CLOSED: &str = "SELECT COUNT(*) AS v FROM tasks \
     WHERE status = 'done' AND completed_on >= ?1 AND completed_on <= ?2";
/// De siempre, no del periodo (v1).
const PROJECT_MINUTES: &str = "SELECT p.name AS project, p.color, SUM(s.work_minutes) AS minutes \
     FROM pomodoro_sessions s JOIN projects p ON p.id = s.project_id \
     WHERE s.completed = 1 GROUP BY p.id ORDER BY minutes DESC, p.name";

#[derive(Deserialize)]
pub struct StatsQuery {
    period: Option<String>,
}

#[derive(Deserialize)]
struct DayXp {
    day: String,
    xp: i64,
}

#[derive(Deserialize, Serialize)]
struct CategoryXp {
    category: String,
    xp: i64,
}

#[derive(Deserialize)]
pub(crate) struct Count {
    pub v: u32,
}

#[derive(Deserialize)]
pub(crate) struct ActiveHabit {
    frequency: String,
    days: Option<String>,
    target_per_week: u8,
    created_at: String,
}

#[derive(Deserialize)]
pub(crate) struct Pomodoro {
    pub sessions: u32,
    pub minutes: i64,
}

#[derive(Deserialize)]
struct ProjectMinutes {
    project: String,
    color: String,
    minutes: i64,
}

#[derive(Serialize)]
struct DayOut {
    date: String,
    xp: i64,
}

#[derive(Serialize)]
struct ProjectOut {
    project: String,
    color: String,
    hours: f64,
}

#[derive(Serialize)]
pub struct StatsOut {
    period: &'static str,
    xp_total: i64,
    xp_by_day: Vec<DayOut>,
    habits_completed: u32,
    habits_possible: u32,
    habits_rate: f64,
    pomodoro_sessions: u32,
    pomodoro_minutes_total: i64,
    tasks_closed: u32,
    xp_by_category: Vec<CategoryXp>,
    hours_by_project: Vec<ProjectOut>,
}

pub(crate) fn one<T: for<'de> Deserialize<'de>>(r: &D1Result) -> Result<T, AppError> {
    r.results::<T>()?
        .pop()
        .ok_or_else(|| AppError::Internal("consulta sin fila".into()))
}

/// Cadencia y día de creación de los hábitos activos, para `scheduled_occasions`.
pub(crate) fn cadences(r: &D1Result, tz: &str) -> Result<Vec<(Cadence, NaiveDate)>, AppError> {
    r.results::<ActiveHabit>()?
        .into_iter()
        .map(|h| {
            Ok((
                cadence_of(&h.frequency, h.days.as_deref(), h.target_per_week)?,
                local_date_of(&h.created_at, tz)?,
            ))
        })
        .collect()
}

/// Minutos → horas con un decimal, mitades al par como `round` de Python.
fn hours(minutes: i64) -> f64 {
    format!("{:.1}", minutes as f64 / 60.0)
        .parse()
        .unwrap_or(0.0)
}

#[worker::send]
pub async fn stats(
    State(s): State<AppState>,
    Query(q): Query<StatsQuery>,
) -> Result<Json<StatsOut>, AppError> {
    let period = Period::parse(q.period.as_deref().unwrap_or("week"))
        .ok_or_else(|| AppError::Invalid("period debe ser week, month o year".into()))?;
    let end = today(&s.tz)?;
    let start = period_start(period, end);
    let (from_day, to_day) = (start.to_string(), end.to_string());
    let from = format!("{start}{LOCAL_MIDNIGHT_UTC}");
    let to = format!("{}{LOCAL_MIDNIGHT_UTC}", end + Days::new(1));
    let res =
        s.db.batch(vec![
            query!(&s.db, XP_BY_DAY, from, to, LOCAL_SHIFT)?,
            query!(&s.db, XP_BY_CATEGORY, from, to)?,
            query!(&s.db, MARKS, from_day, to_day)?,
            s.db.prepare(ACTIVE_HABITS),
            query!(&s.db, POMODORO, from_day, to_day)?,
            query!(&s.db, TASKS_CLOSED, from_day, to_day)?,
            s.db.prepare(PROJECT_MINUTES),
        ])
        .await?;
    log_d1("GET /stats", &res);

    let xp_rows = res[0]
        .results::<DayXp>()?
        .into_iter()
        .map(|r| Ok((parse_date(&r.day)?, r.xp)))
        .collect::<Result<Vec<(NaiveDate, i64)>, AppError>>()?;
    let xp_by_day = fill_days(start, end, &xp_rows);
    let habits = cadences(&res[3], &s.tz)?;
    let habits_completed = one::<Count>(&res[2])?.v;
    let habits_possible = scheduled_occasions(&habits, start, end);
    let pomodoro = one::<Pomodoro>(&res[4])?;

    Ok(Json(StatsOut {
        period: period.as_str(),
        xp_total: xp_by_day.iter().map(|(_, xp)| xp).sum(),
        xp_by_day: xp_by_day
            .into_iter()
            .map(|(d, xp)| DayOut {
                date: d.to_string(),
                xp,
            })
            .collect(),
        habits_completed,
        habits_possible,
        habits_rate: rate(habits_completed, habits_possible),
        pomodoro_sessions: pomodoro.sessions,
        pomodoro_minutes_total: pomodoro.minutes,
        tasks_closed: one::<Count>(&res[5])?.v,
        xp_by_category: res[1].results()?,
        hours_by_project: res[6]
            .results::<ProjectMinutes>()?
            .into_iter()
            .map(|p| ProjectOut {
                hours: hours(p.minutes),
                project: p.project,
                color: p.color,
            })
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    //! Las sentencias reales, contra SQLite (D1 es SQLite).
    use super::*;
    use rusqlite::{Connection, params};

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(concat!(
            include_str!("../../../migrations/0001_init.sql"),
            include_str!("../../../migrations/0002_lives.sql"),
            include_str!("../../../migrations/0003_achievements.sql"),
            include_str!("../../../migrations/0004_undo_and_categories.sql"),
            include_str!("../../../migrations/0005_tasks.sql"),
            include_str!("../../../migrations/0006_pomodoro.sql"),
            include_str!("../../../migrations/0007_diary.sql"),
            include_str!("../../../migrations/0008_habit_logs_local_date.sql"),
            include_str!("../../../migrations/0009_weekly_reviews.sql"),
        ))
        .unwrap();
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, created_at) VALUES \
               ('a', 'a', 'Cuerpo', 'daily', '2026-01-01T05:00:00Z'), \
               ('b', 'b', 'Mente', 'daily', '2026-01-01T05:00:00Z'), \
               ('z', 'z', 'Archivada', 'daily', '2026-01-01T05:00:00Z'); \
             UPDATE habits SET active = 0 WHERE id = 'z';",
        )
        .unwrap();
        c
    }

    // semana del lunes 26 de octubre al domingo 1 de noviembre (local)
    const FROM: &str = "2026-10-26T05:00:00Z";
    const TO: &str = "2026-11-02T05:00:00Z";

    fn rows<T>(
        c: &Connection,
        sql: &str,
        p: impl rusqlite::Params,
        f: impl Fn(&rusqlite::Row) -> T,
    ) -> Vec<T> {
        c.prepare(sql)
            .unwrap()
            .query_map(p, |r| Ok(f(r)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn xp_falls_on_the_local_day() {
        let c = db();
        c.execute_batch(
            "INSERT INTO xp_log (id, source, source_id, amount, created_at) VALUES \
               ('0', 'habit', 'a', 99, '2026-10-26T04:59:59Z'), \
               ('1', 'habit', 'a', 20, '2026-10-26T05:00:00Z'), \
               ('2', 'habit', 'b', 30, '2026-10-27T04:30:00Z'), \
               ('3', 'task', 't', 15, '2026-10-27T17:00:00Z'), \
               ('4', 'habit', 'a', -20, '2026-10-27T18:00:00Z'), \
               ('5', 'habit', 'a', 40, '2026-11-02T04:59:59Z'), \
               ('6', 'habit', 'a', 77, '2026-11-02T05:00:00Z');",
        )
        .unwrap();
        let got = rows(&c, XP_BY_DAY, params![FROM, TO, LOCAL_SHIFT], |r| {
            (r.get::<_, String>(0).unwrap(), r.get::<_, i64>(1).unwrap())
        });
        let mut got = got;
        got.sort();
        // 04:59 UTC del 26 es el 25 local: fuera. 04:30 del 27 es el 26 local. Lo del 2 a las
        // 04:59 UTC es el domingo 1 local: dentro. A las 05:00 ya es el lunes 2: fuera.
        assert_eq!(
            got,
            vec![
                ("2026-10-26".into(), 50),
                ("2026-10-27".into(), -5),
                ("2026-11-01".into(), 40),
            ]
        );
    }

    #[test]
    fn xp_by_category_uses_the_current_category_and_archived_habits() {
        let c = db();
        c.execute_batch(
            "INSERT INTO xp_log (id, source, source_id, amount, created_at) VALUES \
               ('1', 'habit', 'a', 20, '2026-10-27T17:00:00Z'), \
               ('2', 'habit', 'z', 30, '2026-10-27T17:00:00Z'), \
               ('3', 'task', 'a', 15, '2026-10-27T17:00:00Z'), \
               ('4', 'streak_penalty', NULL, -10, '2026-10-27T17:00:00Z'), \
               ('5', 'habit', 'b', 25, '2026-10-20T17:00:00Z');",
        )
        .unwrap();
        let got = rows(&c, XP_BY_CATEGORY, params![FROM, TO], |r| {
            (r.get::<_, String>(0).unwrap(), r.get::<_, i64>(1).unwrap())
        });
        assert_eq!(got, vec![("Archivada".into(), 30), ("Cuerpo".into(), 20)]);
    }

    #[test]
    fn marks_count_only_active_habits_in_the_period() {
        let c = db();
        c.execute_batch(
            "INSERT INTO habit_logs (id, habit_id, local_date, completed_at) VALUES \
               ('1', 'a', '2026-10-26', '2026-10-26T17:00:00Z'), \
               ('2', 'b', '2026-11-01', '2026-11-01T17:00:00Z'), \
               ('3', 'z', '2026-10-28', '2026-10-28T17:00:00Z'), \
               ('4', 'a', '2026-10-25', '2026-10-25T17:00:00Z'), \
               ('5', 'a', '2026-11-02', '2026-11-02T17:00:00Z');",
        )
        .unwrap();
        let n: u32 = c
            .query_row(MARKS, params!["2026-10-26", "2026-11-01"], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        let active = rows(&c, ACTIVE_HABITS, [], |r| r.get::<_, String>(0).unwrap());
        assert_eq!(active.len(), 2);
    }

    #[test]
    fn pomodoro_tasks_and_projects() {
        let c = db();
        c.execute_batch(
            "INSERT INTO projects (id, name, color, created_at) VALUES \
               ('p', 'Tesis', '#111111', '2026-01-01T05:00:00Z'), \
               ('q', 'Grimoire', '#222222', '2026-01-01T05:00:00Z'), \
               ('r', 'Vacío', '#333333', '2026-01-01T05:00:00Z'); \
             INSERT INTO pomodoro_sessions (id, project_id, work_minutes, completed, started_at, finished_at, local_date) VALUES \
               ('1', 'p', 25, 1, '2026-10-27T17:00:00Z', '2026-10-27T17:25:00Z', '2026-10-27'), \
               ('2', 'q', 50, 1, '2026-10-28T17:00:00Z', '2026-10-28T17:50:00Z', '2026-10-28'), \
               ('3', 'p', 25, 0, '2026-10-28T18:00:00Z', '2026-10-28T18:10:00Z', '2026-10-28'), \
               ('4', 'p', 25, 1, '2026-09-01T17:00:00Z', '2026-09-01T17:25:00Z', '2026-09-01'), \
               ('5', NULL, 25, 1, '2026-10-29T17:00:00Z', '2026-10-29T17:25:00Z', '2026-10-29'); \
             INSERT INTO tasks (id, title, status, rank, completed_on, created_at) VALUES \
               ('t1', 'a', 'done', 'a', '2026-10-27', '2026-10-01T05:00:00Z'), \
               ('t2', 'b', 'done', 'b', '2026-10-20', '2026-10-01T05:00:00Z'), \
               ('t3', 'c', 'todo', 'c', NULL, '2026-10-01T05:00:00Z');",
        )
        .unwrap();
        let (sessions, minutes): (u32, i64) = c
            .query_row(POMODORO, params!["2026-10-26", "2026-11-01"], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((sessions, minutes), (3, 100));
        let closed: u32 = c
            .query_row(TASKS_CLOSED, params!["2026-10-26", "2026-11-01"], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(closed, 1);
        // de siempre (la de septiembre cuenta), sin la incompleta ni la sin proyecto
        let projects = rows(&c, PROJECT_MINUTES, [], |r| {
            (r.get::<_, String>(0).unwrap(), r.get::<_, i64>(2).unwrap())
        });
        // empate en minutos: por nombre
        assert_eq!(
            projects,
            vec![("Grimoire".to_owned(), 50), ("Tesis".to_owned(), 50)]
        );
    }

    #[test]
    fn hours_round_to_one_decimal() {
        assert_eq!(hours(50), 0.8);
        assert_eq!(hours(90), 1.5);
        assert_eq!(hours(0), 0.0);
    }
}
