//! Revisión semanal (docs/tasks/fase-5-revision.md, 5.4.2). El `PUT` pasa por la cola sin conexión
//! (ADR 0008): la semana es la clave y gana la última escritura (decisión 1); el XP se paga una sola
//! vez por reseña, con `mark_id` = id (decisión 4). Las reglas están en `grimoire_domain::reviews`.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use chrono::{Days, NaiveDate};
use grimoire_domain::achievements::{ReviewFacts, earned_on_review};
use grimoire_domain::reviews::{
    InvalidRating, InvalidWeek, REVIEW_XP, iso_week_of, validate_rating, validate_week,
    week_bounds, xp_delta_pct,
};
use grimoire_domain::stats::{rate, scheduled_occasions};
use grimoire_domain::xp::award_xp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use worker::query;

use crate::habits::{AchievementRow, UnlockedAchievement, UserRow, body, parse_uuid};
use crate::stats::{
    ACTIVE_HABITS, Count, LOCAL_MIDNIGHT_UTC, MARKS, POMODORO, Pomodoro, TASKS_CLOSED, cadences,
    one,
};
use crate::{AppError, AppState, log_d1, now_utc, today};

#[derive(Deserialize, Serialize)]
pub struct ReviewRow {
    id: String,
    week_iso: String,
    what_worked: Option<String>,
    what_failed: Option<String>,
    next_change: Option<String>,
    rating: Option<i64>,
    created_at: String,
    updated_at: String,
}

// ---------- GET /reviews ----------

/// De la más reciente a la más antigua por creación, como la v1.
pub(crate) const LIST: &str = "SELECT id, week_iso, what_worked, what_failed, next_change, \
     rating, created_at, updated_at FROM weekly_reviews ORDER BY created_at DESC, id DESC";

#[worker::send]
pub async fn list(State(s): State<AppState>) -> Result<Json<Vec<ReviewRow>>, AppError> {
    let res = s.db.batch(vec![s.db.prepare(LIST)]).await?;
    log_d1("GET /reviews", &res);
    Ok(Json(res[0].results()?))
}

// ---------- GET /reviews/summary ----------

/// Instantes UTC de las medianoches locales: lunes previo, lunes de esta semana y lunes siguiente.
/// Como en `GET /stats`, el día del XP es el de America/Bogota (decisión 3 de la 5.2).
pub(crate) fn xp_window(today: NaiveDate) -> (String, String, String) {
    let (monday, _) = week_bounds(today);
    let at = |d: NaiveDate| format!("{d}{LOCAL_MIDNIGHT_UTC}");
    (
        at(monday - Days::new(7)),
        at(monday),
        at(monday + Days::new(7)),
    )
}

/// ?1 lunes previo · ?2 este lunes · ?3 lunes siguiente (instantes)
pub(crate) const XP_WEEKS: &str = "SELECT \
     COALESCE(SUM(CASE WHEN created_at >= ?2 THEN amount END), 0) AS current, \
     COALESCE(SUM(CASE WHEN created_at < ?2 THEN amount END), 0) AS previous \
     FROM xp_log WHERE created_at >= ?1 AND created_at < ?3";
pub(crate) const TASKS_OPEN: &str = "SELECT COUNT(*) AS v FROM tasks WHERE status != 'done'";

#[derive(Deserialize)]
struct XpWeeks {
    current: i64,
    previous: i64,
}

/// Decisión 3: sin `avg_energy` ni `avg_mood` (fila 56).
#[derive(Serialize)]
pub struct SummaryOut {
    week_iso: String,
    xp_total: i64,
    xp_prev: i64,
    xp_delta_pct: Option<f64>,
    habits_completed: u32,
    habits_possible: u32,
    /// Con tope en 100, como `GET /stats` (fila 52).
    habits_rate: f64,
    pomodoro_sessions: u32,
    pomodoro_minutes: i64,
    tasks_closed: u32,
    tasks_open: u32,
}

/// La semana ISO en curso hasta hoy frente a la anterior completa (decisión 5). Lo que se pidió a
/// los hábitos se cuenta hasta hoy; las marcas de días que no han llegado no existen.
#[worker::send]
pub async fn summary(State(s): State<AppState>) -> Result<Json<SummaryOut>, AppError> {
    let today = today(&s.tz)?;
    let (monday, _) = week_bounds(today);
    let (prev, from, to) = xp_window(today);
    let (start, end) = (monday.to_string(), today.to_string());
    let res =
        s.db.batch(vec![
            query!(&s.db, XP_WEEKS, prev, from, to)?,
            query!(&s.db, MARKS, start, end)?,
            s.db.prepare(ACTIVE_HABITS),
            query!(&s.db, POMODORO, start, end)?,
            query!(&s.db, TASKS_CLOSED, start, end)?,
            s.db.prepare(TASKS_OPEN),
        ])
        .await?;
    log_d1("GET /reviews/summary", &res);
    let xp = one::<XpWeeks>(&res[0])?;
    let habits_completed = one::<Count>(&res[1])?.v;
    let habits_possible = scheduled_occasions(&cadences(&res[2], &s.tz)?, monday, today);
    let pomodoro = one::<Pomodoro>(&res[3])?;
    Ok(Json(SummaryOut {
        week_iso: iso_week_of(today),
        xp_total: xp.current,
        xp_prev: xp.previous,
        xp_delta_pct: xp_delta_pct(xp.current, xp.previous),
        habits_completed,
        habits_possible,
        habits_rate: rate(habits_completed, habits_possible),
        pomodoro_sessions: pomodoro.sessions,
        pomodoro_minutes: pomodoro.minutes,
        tasks_closed: one::<Count>(&res[4])?.v,
        tasks_open: one::<Count>(&res[5])?.v,
    }))
}

// ---------- PUT /reviews/{week_iso} ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveBody {
    /// Id de la reseña, generado por el cliente. Si la semana ya tiene una, se conserva la que hay.
    id: String,
    what_worked: Option<String>,
    what_failed: Option<String>,
    next_change: Option<String>,
    rating: Option<i64>,
}

#[derive(Serialize)]
pub struct SaveOut {
    review: ReviewRow,
    xp_earned: i64,
    new_xp: i64,
    new_level: u32,
    title: &'static str,
    leveled_up: bool,
    achievements_unlocked: Vec<UnlockedAchievement>,
}

/// ?1 semana · ?2 id del cliente: la concesión es por id de la reseña, la que haya o la nueva.
const GRANTED: &str = "SELECT EXISTS (SELECT 1 FROM xp_log WHERE mark_id = \
     COALESCE((SELECT id FROM weekly_reviews WHERE week_iso = ?1), ?2)) AS v";
/// ?1 semana: reseñas sin contar la de esta semana.
const OTHERS: &str = "SELECT COUNT(*) AS v FROM weekly_reviews WHERE week_iso != ?1";
/// ?1 semana
const REVIEW: &str = "SELECT id, week_iso, what_worked, what_failed, next_change, rating, \
     created_at, updated_at FROM weekly_reviews WHERE week_iso = ?1";

// Todo va en un `batch` (una transacción). El pago se decide en SQL, no con lo leído antes: si dos
// guardados de la misma semana se cruzan, el primero paga y la guarda `NOT EXISTS` frena al segundo.

/// ?1 id · ?2 semana · ?3–?5 textos · ?6 nota · ?7 instante. El id de una reseña existente no cambia.
pub(crate) const UPSERT: &str = "INSERT INTO weekly_reviews \
     (id, week_iso, what_worked, what_failed, next_change, rating, created_at, updated_at) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7) \
     ON CONFLICT (week_iso) DO UPDATE SET what_worked = excluded.what_worked, \
     what_failed = excluded.what_failed, next_change = excluded.next_change, \
     rating = excluded.rating, updated_at = excluded.updated_at";
/// ?1 XP · ?2 usuario · ?3 semana. Antes de `GRANT`, que crea la fila que esto mira.
pub(crate) const PAY_USER: &str = "UPDATE users SET xp = xp + ?1 WHERE id = ?2 AND ?1 > 0 \
     AND NOT EXISTS (SELECT 1 FROM xp_log WHERE mark_id = \
     (SELECT id FROM weekly_reviews WHERE week_iso = ?3))";
/// ?1 id · ?2 XP · ?3 semana · ?4 instante. Devuelve fila solo si esta escritura pagó.
pub(crate) const GRANT: &str = "INSERT INTO xp_log \
     (id, source, source_id, amount, created_at, mark_id) \
     SELECT ?1, 'weekly_review', r.id, ?2, ?4, r.id FROM weekly_reviews r \
     WHERE ?2 > 0 AND r.week_iso = ?3 AND NOT EXISTS (SELECT 1 FROM xp_log WHERE mark_id = r.id) \
     RETURNING id";

#[derive(Deserialize)]
struct IdOnly {
    #[allow(dead_code)]
    id: String,
}

#[derive(Deserialize)]
struct XpOnly {
    xp: i64,
}

fn week_error(raw: &str, e: InvalidWeek) -> AppError {
    AppError::Invalid(match e {
        InvalidWeek::Malformed => format!("Semana inválida: «{raw}» (AAAA-Www)"),
        InvalidWeek::Future => format!("La semana {raw} todavía no empieza"),
    })
}

#[worker::send]
pub async fn save(
    State(s): State<AppState>,
    Path(raw): Path<String>,
    json: Result<Json<SaveBody>, JsonRejection>,
) -> Result<Json<SaveOut>, AppError> {
    let week = validate_week(&raw, today(&s.tz)?)
        .map_err(|e| week_error(&raw, e))?
        .to_string();
    let b = body(json)?;
    let id = parse_uuid(&b.id)?;
    validate_rating(b.rating)
        .map_err(|InvalidRating| AppError::Invalid("La nota va de 1 a 5".into()))?;

    let res =
        s.db.batch(vec![
            s.db.prepare("SELECT id, xp FROM users LIMIT 1"),
            query!(&s.db, GRANTED, week, id)?,
            s.db.prepare("SELECT key FROM achievements WHERE unlocked_at IS NOT NULL"),
            query!(&s.db, OTHERS, week)?,
        ])
        .await?;
    log_d1("PUT /reviews: estado", &res);
    let user = res[0]
        .results::<UserRow>()?
        .pop()
        .ok_or_else(|| AppError::Internal("no hay usuario".into()))?;
    let granted = one::<Count>(&res[1])?.v != 0;
    let unlocked: BTreeSet<String> = res[2]
        .results::<AchievementRow>()?
        .into_iter()
        .map(|r| r.key)
        .collect();
    let xp = award_xp(user.xp, if granted { 0 } else { REVIEW_XP });
    // Actualizar no revisa logros (v1). `great_review` cuenta esta reseña.
    let mut earned = if xp.applied > 0 {
        earned_on_review(ReviewFacts {
            level: xp.new_level,
            reviews: one::<Count>(&res[3])?.v + 1,
        })
    } else {
        Vec::new()
    };
    earned.retain(|k| !unlocked.contains(*k));

    let now = now_utc();
    let mut writes = vec![
        query!(
            &s.db,
            UPSERT,
            id,
            week,
            b.what_worked,
            b.what_failed,
            b.next_change,
            b.rating,
            now
        )?,
        query!(&s.db, PAY_USER, xp.applied, user.id, week)?,
        query!(
            &s.db,
            GRANT,
            Uuid::now_v7().to_string(),
            xp.applied,
            week,
            now
        )?,
        query!(&s.db, REVIEW, week)?,
        s.db.prepare("SELECT xp FROM users LIMIT 1"),
    ];
    if !earned.is_empty() {
        let earned_json =
            serde_json::to_string(&earned).map_err(|e| AppError::Internal(e.to_string()))?;
        writes.push(query!(
            &s.db,
            crate::habits::UNLOCK_ACHIEVEMENTS,
            now,
            earned_json
        )?);
    }
    let res = s.db.batch(writes).await?;
    log_d1("PUT /reviews: escritura", &res);
    let paid = !res[2].results::<IdOnly>()?.is_empty();
    // Si otro guardado de la semana pagó en medio, este no: se informa el XP que quedó.
    let xp = if paid {
        xp
    } else {
        award_xp(one::<XpOnly>(&res[4])?.xp, 0)
    };
    let mut new = if earned.is_empty() {
        Vec::new()
    } else {
        res[5].results::<UnlockedAchievement>()?
    };
    Ok(Json(SaveOut {
        review: one(&res[3])?,
        xp_earned: xp.applied,
        new_xp: xp.new_xp,
        new_level: xp.new_level,
        title: xp.title,
        leveled_up: xp.leveled_up,
        // RETURNING no garantiza orden: se conserva el del dominio
        achievements_unlocked: earned
            .into_iter()
            .filter_map(|k| {
                let i = new.iter().position(|r| r.key == k)?;
                Some(new.swap_remove(i))
            })
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    //! Las sentencias reales, contra SQLite (D1 es SQLite). Un `batch` se aplica como transacción.
    use super::*;
    use crate::habits::UNLOCK_ACHIEVEMENTS;
    use rusqlite::{Connection, params};

    const USER: &str = "00000000-0000-7000-8000-000000000001";
    const A: &str = "0193f000-0000-7000-8000-00000000000a";
    const B: &str = "0193f000-0000-7000-8000-00000000000b";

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
        c
    }

    /// La escritura del `PUT` como la arma el handler. Devuelve si pagó (`GRANT` con fila).
    fn put(c: &mut Connection, id: &str, week: &str, text: &str, xp: i64) -> bool {
        let t = c.transaction().unwrap();
        let now = "2026-12-15T22:00:00Z";
        t.execute(
            UPSERT,
            params![id, week, text, None::<String>, None::<String>, 4, now],
        )
        .unwrap();
        t.execute(PAY_USER, params![xp, USER, week]).unwrap();
        let paid = t
            .prepare(GRANT)
            .unwrap()
            .query_map(params![Uuid::now_v7().to_string(), xp, week, now], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
            .count()
            == 1;
        t.commit().unwrap();
        paid
    }

    fn xp(c: &Connection) -> i64 {
        c.query_row("SELECT xp FROM users", [], |r| r.get(0))
            .unwrap()
    }

    fn grants(c: &Connection) -> i64 {
        c.query_row(
            "SELECT COUNT(*) FROM xp_log WHERE source = 'weekly_review'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn first_save_pays_once_and_updates_do_not() {
        let mut c = db();
        assert!(put(&mut c, A, "2026-W51", "uno", REVIEW_XP));
        assert_eq!((xp(&c), grants(&c)), (30, 1));
        // el mismo PUT repetido por la cola
        assert!(!put(&mut c, A, "2026-W51", "uno", REVIEW_XP));
        // otro dispositivo con otro id para la misma semana: actualiza, conserva el id, no paga
        assert!(!put(&mut c, B, "2026-W51", "dos", REVIEW_XP));
        assert_eq!((xp(&c), grants(&c)), (30, 1));
        let (id, text, mark): (String, String, String) = c
            .query_row(
                "SELECT r.id, r.what_worked, x.mark_id FROM weekly_reviews r \
                 JOIN xp_log x ON x.mark_id = r.id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((id.as_str(), text.as_str(), mark.as_str()), (A, "dos", A));
        // otra semana sí paga
        assert!(put(&mut c, B, "2026-W50", "tres", REVIEW_XP));
        assert_eq!((xp(&c), grants(&c)), (60, 2));
    }

    #[test]
    fn granted_reads_the_stored_id() {
        let mut c = db();
        let granted = |c: &Connection, week: &str, id: &str| -> i64 {
            c.query_row(GRANTED, params![week, id], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(granted(&c, "2026-W51", A), 0);
        put(&mut c, A, "2026-W51", "uno", REVIEW_XP);
        assert_eq!(granted(&c, "2026-W51", A), 1);
        // con otro id del cliente, cuenta el de la reseña guardada
        assert_eq!(granted(&c, "2026-W51", B), 1);
        assert_eq!(granted(&c, "2026-W50", B), 0);
    }

    #[test]
    fn rating_outside_one_to_five_is_rejected_by_the_table_too() {
        let c = db();
        let ins = |r: Option<i64>| {
            c.execute(
                "INSERT INTO weekly_reviews (id, week_iso, rating, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, 'x', 'x')",
                params![Uuid::now_v7().to_string(), Uuid::now_v7().to_string(), r],
            )
        };
        assert!(ins(None).is_ok());
        assert!(ins(Some(1)).is_ok());
        assert!(ins(Some(5)).is_ok());
        assert!(ins(Some(0)).is_err());
        assert!(ins(Some(6)).is_err());
    }

    #[test]
    fn fourth_review_unlocks_great_review() {
        let mut c = db();
        for (i, week) in ["2026-W48", "2026-W49", "2026-W50"].iter().enumerate() {
            put(
                &mut c,
                &format!("0193f000-0000-7000-8000-00000000010{i}"),
                week,
                "x",
                30,
            );
        }
        let others: u32 = c.query_row(OTHERS, ["2026-W51"], |r| r.get(0)).unwrap();
        assert_eq!(others, 3);
        // tres reseñas y ésta: 4. 120 XP es nivel 1-2, sin logros de nivel
        let earned = earned_on_review(ReviewFacts {
            level: 2,
            reviews: others + 1,
        });
        assert_eq!(earned, ["great_review"]);
        let keys: Vec<String> = c
            .prepare(UNLOCK_ACHIEVEMENTS)
            .unwrap()
            .query_map(
                params![
                    "2026-12-15T22:00:00Z",
                    serde_json::to_string(&earned).unwrap()
                ],
                |r| r.get(0),
            )
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(keys, ["great_review"]);
        // con la misma semana ya guardada, OTHERS no la cuenta dos veces
        put(&mut c, A, "2026-W51", "x", 30);
        let others: u32 = c.query_row(OTHERS, ["2026-W51"], |r| r.get(0)).unwrap();
        assert_eq!(others, 3);
    }

    #[test]
    fn list_is_newest_first() {
        let c = db();
        c.execute_batch(
            "INSERT INTO weekly_reviews (id, week_iso, created_at, updated_at) VALUES \
               ('a', '2026-W49', '2026-12-06T22:00:00Z', '2026-12-06T22:00:00Z'), \
               ('b', '2026-W51', '2026-12-15T22:00:00Z', '2026-12-15T22:00:00Z'), \
               ('c', '2026-W48', '2026-12-10T22:00:00Z', '2026-12-10T22:00:00Z');",
        )
        .unwrap();
        let ids: Vec<String> = c
            .prepare(LIST)
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        // por creación, como la v1: la W48 escrita tarde va antes que la W49
        assert_eq!(ids, ["b", "c", "a"]);
    }

    /// Semana del lunes 28 de diciembre de 2026 al domingo 3 de enero de 2027 (`2026-W53`), con hoy
    /// el viernes 1 de enero: cruza de año.
    #[test]
    fn summary_across_the_year_boundary() {
        let c = db();
        let today: NaiveDate = "2027-01-01".parse().unwrap();
        assert_eq!(iso_week_of(today), "2026-W53");
        let (prev, from, to) = xp_window(today);
        assert_eq!(
            (prev.as_str(), from.as_str(), to.as_str()),
            (
                "2026-12-21T05:00:00Z",
                "2026-12-28T05:00:00Z",
                "2027-01-04T05:00:00Z"
            )
        );
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, created_at) VALUES \
               ('a', 'a', 'Cuerpo', 'daily', '2026-01-01T05:00:00Z'), \
               ('b', 'b', 'Mente', 'daily', '2026-12-30T15:00:00Z'), \
               ('z', 'z', 'Archivada', 'daily', '2026-01-01T05:00:00Z'); \
             UPDATE habits SET active = 0 WHERE id = 'z'; \
             INSERT INTO xp_log (id, source, source_id, amount, created_at) VALUES \
               ('0', 'habit', 'a', 99, '2026-12-21T04:59:59Z'), \
               ('1', 'habit', 'a', 40, '2026-12-21T05:00:00Z'), \
               ('2', 'habit', 'a', 20, '2026-12-28T04:59:59Z'), \
               ('3', 'habit', 'a', 50, '2026-12-28T05:00:00Z'), \
               ('4', 'task', 't', 15, '2027-01-01T17:00:00Z'), \
               ('5', 'habit', 'a', 77, '2027-01-04T05:00:00Z'); \
             INSERT INTO habit_logs (id, habit_id, local_date, completed_at) VALUES \
               ('1', 'a', '2026-12-28', '2026-12-28T17:00:00Z'), \
               ('2', 'a', '2027-01-01', '2027-01-01T17:00:00Z'), \
               ('3', 'b', '2026-12-31', '2026-12-31T17:00:00Z'), \
               ('4', 'z', '2026-12-29', '2026-12-29T17:00:00Z'), \
               ('5', 'a', '2026-12-27', '2026-12-27T17:00:00Z'); \
             INSERT INTO pomodoro_sessions (id, work_minutes, completed, started_at, finished_at, local_date) VALUES \
               ('p1', 25, 1, '2026-12-31T17:00:00Z', '2026-12-31T17:25:00Z', '2026-12-31'), \
               ('p2', 50, 1, '2027-01-01T17:00:00Z', '2027-01-01T17:50:00Z', '2027-01-01'), \
               ('p3', 25, 1, '2026-12-27T17:00:00Z', '2026-12-27T17:25:00Z', '2026-12-27'); \
             INSERT INTO tasks (id, title, status, rank, completed_on, created_at) VALUES \
               ('t1', 'a', 'done', 'a', '2027-01-01', '2026-12-01T05:00:00Z'), \
               ('t2', 'b', 'done', 'b', '2026-12-27', '2026-12-01T05:00:00Z'), \
               ('t3', 'c', 'todo', 'c', NULL, '2026-12-01T05:00:00Z'), \
               ('t4', 'd', 'doing', 'd', NULL, '2026-12-01T05:00:00Z');",
        )
        .unwrap();
        let (current, previous): (i64, i64) = c
            .query_row(XP_WEEKS, params![prev, from, to], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        // previa: 40 + 20 (el 28 a las 04:59 UTC es el domingo 27 local); actual: 50 + 15
        assert_eq!((current, previous), (65, 60));
        assert_eq!(xp_delta_pct(current, previous), Some(8.3));

        let (start, end) = ("2026-12-28", "2027-01-01");
        let marks: u32 = c.query_row(MARKS, [start, end], |r| r.get(0)).unwrap();
        assert_eq!(marks, 3);
        // 'a' del lunes al viernes (5) y 'b' desde el miércoles 30 (3); el archivado no
        let habits: Vec<_> = c
            .prepare("SELECT frequency, created_at FROM habits WHERE active = 1")
            .unwrap()
            .query_map([], |r| {
                let created: String = r.get(1)?;
                Ok(created[..10].parse::<NaiveDate>().unwrap())
            })
            .unwrap()
            .map(|d| {
                (
                    crate::habits::cadence_of("daily", None, 1).unwrap(),
                    d.unwrap(),
                )
            })
            .collect();
        let monday = week_bounds(today).0;
        assert_eq!(scheduled_occasions(&habits, monday, today), 8);
        assert_eq!(rate(marks, 8), 37.5);

        let (sessions, minutes): (u32, i64) = c
            .query_row(POMODORO, [start, end], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((sessions, minutes), (2, 75));
        let closed: u32 = c
            .query_row(TASKS_CLOSED, [start, end], |r| r.get(0))
            .unwrap();
        let open: u32 = c.query_row(TASKS_OPEN, [], |r| r.get(0)).unwrap();
        assert_eq!((closed, open), (1, 2));
    }

    #[test]
    fn xp_weeks_reads_by_index() {
        let c = db();
        let details: Vec<String> = c
            .prepare(&format!("EXPLAIN QUERY PLAN {XP_WEEKS}"))
            .unwrap()
            .query_map(params!["a", "b", "c"], |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            details.iter().any(|d| d.contains("xp_log_created")),
            "{details:?}"
        );
    }
}
