//! `GET /achievements`: el catálogo con el progreso de cada logro (fase-5-logros.md, 5.1.3).
//! Solo lee. Los conteos van en un `batch` junto con el catálogo; la racha máxima, con la
//! misma carga que `GET /habits`.

use axum::Json;
use axum::extract::State;
use grimoire_domain::achievements::{Metrics, progress};
use grimoire_domain::xp::xp_to_level;
use serde::{Deserialize, Serialize};

use crate::habits::max_current_streak;
use crate::{AppError, AppState, log_d1, today};

/// En el orden del `INSERT` de `0003`, como el `ORDER BY id` de la v1.
const CATALOG: &str = "SELECT key, name, description, icon, tier, unlocked_at \
     FROM achievements ORDER BY rowid";

/// Los contadores de `Metrics`, salvo la racha y el nivel (que sale de `xp`). Los de la palestra
/// recorren todo el historial como la v1 (`best_month_days` y `best_week_kinds` en SQL: el mes por
/// `AAAA-MM`, la semana ISO por su lunes); lo prueba `training_counts_match_the_domain`. Son
/// ~200 sesiones al año por el índice `training_sessions_kind`.
const COUNTS: &str = "SELECT \
     (SELECT COUNT(*) FROM habit_logs) AS habit_logs, \
     (SELECT COUNT(DISTINCT category) FROM habits WHERE active = 1) AS habit_categories, \
     (SELECT COUNT(*) FROM pomodoro_sessions WHERE completed = 1) AS pomodoros, \
     (SELECT COUNT(*) FROM diary_entries WHERE written = 1) AS diary_entries, \
     (SELECT COUNT(*) FROM tasks WHERE status = 'done') AS tasks_done,      (SELECT COUNT(*) FROM weekly_reviews) AS reviews, \
     (SELECT COUNT(*) FROM quest_claims) AS quests_claimed, \
     (SELECT COALESCE(MAX(xp), 0) FROM users) AS xp, \
     (SELECT COUNT(*) FROM training_sessions) AS training_sessions, \
     (SELECT COALESCE(MAX(n), 0) FROM (SELECT COUNT(DISTINCT local_date) AS n \
       FROM training_sessions GROUP BY substr(local_date, 1, 7))) AS training_month_days, \
     (SELECT COALESCE(MAX(n), 0) FROM (SELECT COUNT(DISTINCT kind) AS n \
       FROM training_sessions GROUP BY date(local_date, 'weekday 0', '-6 days'))) \
       AS training_kinds_best_week, \
     (SELECT COUNT(*) FROM strength_goals WHERE achieved_at IS NOT NULL) AS strength_goals, \
     (SELECT COUNT(*) FROM xp_log WHERE source = 'ledger_day') AS ledger_days, \
     (SELECT COUNT(*) FROM ledger_month_reviews) AS months_closed, \
     (SELECT COUNT(*) FROM ledger_goals WHERE achieved_at IS NOT NULL) AS relics";

#[derive(Deserialize)]
struct CatalogRow {
    key: String,
    name: String,
    description: String,
    icon: String,
    tier: String,
    unlocked_at: Option<String>,
}

#[derive(Deserialize)]
struct CountsRow {
    habit_logs: u32,
    habit_categories: u32,
    pomodoros: u32,
    diary_entries: u32,
    tasks_done: u32,
    reviews: u32,
    quests_claimed: u32,
    xp: i64,
    training_sessions: u32,
    training_month_days: u32,
    training_kinds_best_week: u32,
    strength_goals: u32,
    ledger_days: u32,
    months_closed: u32,
    relics: u32,
}

#[derive(Serialize)]
pub struct AchievementOut {
    key: String,
    name: String,
    description: String,
    icon: String,
    tier: String,
    unlocked: bool,
    unlocked_at: Option<String>,
    progress: f64,
}

#[worker::send]
pub async fn list(State(s): State<AppState>) -> Result<Json<Vec<AchievementOut>>, AppError> {
    let res =
        s.db.batch(vec![s.db.prepare(CATALOG), s.db.prepare(COUNTS)])
            .await?;
    log_d1("GET /achievements", &res);
    let c = res[1]
        .results::<CountsRow>()?
        .pop()
        .ok_or_else(|| AppError::Internal("GET /achievements: sin conteos".into()))?;
    let metrics = Metrics {
        habit_logs: c.habit_logs,
        max_streak: max_current_streak(&s, today(&s.tz)?).await?,
        habit_categories: c.habit_categories,
        pomodoros: c.pomodoros,
        level: xp_to_level(c.xp),
        diary_entries: c.diary_entries,
        tasks_done: c.tasks_done,
        reviews: c.reviews,
        quests_claimed: c.quests_claimed,
        training_sessions: c.training_sessions,
        training_month_days: c.training_month_days,
        training_kinds_best_week: c.training_kinds_best_week,
        strength_goals: c.strength_goals,
        ledger_days: c.ledger_days,
        months_closed: c.months_closed,
        relics: c.relics,
    };
    let out = res[0]
        .results::<CatalogRow>()?
        .into_iter()
        .map(|r| {
            let unlocked = r.unlocked_at.is_some();
            AchievementOut {
                progress: progress(&r.key, unlocked, &metrics),
                key: r.key,
                name: r.name,
                description: r.description,
                icon: r.icon,
                tier: r.tier,
                unlocked,
                unlocked_at: r.unlocked_at,
            }
        })
        .collect();
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    //! Las sentencias reales, contra SQLite (D1 es SQLite).
    use super::{CATALOG, COUNTS};
    use rusqlite::Connection;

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
            include_str!("../../../migrations/0010_quest_claims.sql"),
            include_str!("../../../migrations/0011_calendar_events.sql"),
            include_str!("../../../migrations/0012_training.sql"),
            include_str!("../../../migrations/0013_training_indexes.sql"),
            include_str!("../../../migrations/0014_ledger.sql"),
        ))
        .unwrap();
        c
    }

    #[test]
    fn catalog_keeps_the_insert_order() {
        let c = db();
        let keys: Vec<String> = c
            .prepare(CATALOG)
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(keys.len(), 34);
        assert_eq!(keys[0], "first_blood");
        assert_eq!(keys[33], "strength_goal_hoard");
    }

    #[test]
    fn counts_months_closed_and_sealed_relics() {
        let c = db();
        c.execute_batch(
            "INSERT INTO ledger_month_reviews (id, month, budget_total_minor, spent_minor, \
               unclassified_count, created_at, updated_at) VALUES \
               ('1', '2026-10', 0, 1, 0, 't', 't'), ('2', '2026-11', 0, 1, 3, 't', 't'); \
             INSERT INTO ledger_goals (id, name, target_minor, account_id, achieved_at, archived, \
               created_at) SELECT g.id, g.id, 1, a.id, g.at, g.archived, 't' FROM ledger_accounts a, \
               (SELECT 'x' AS id, 't' AS at, 0 AS archived UNION ALL SELECT 'y', 't', 1 \
                UNION ALL SELECT 'z', NULL, 0) g;",
        )
        .unwrap();
        let got = c
            .query_row(COUNTS, [], |r| {
                Ok((r.get("months_closed")?, r.get("relics")?))
            })
            .unwrap();
        // una reliquia sellada y archivada cuenta
        assert_eq!(got, (2, 2));
    }

    #[test]
    fn counts_only_what_each_metric_means() {
        let c = db();
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, created_at) VALUES \
               ('a', 'a', 'Cuerpo', 'daily', '2026-01-01T05:00:00Z'), \
               ('b', 'b', 'Mente', 'daily', '2026-01-01T05:00:00Z'), \
               ('c', 'c', 'Cuerpo', 'daily', '2026-01-01T05:00:00Z'), \
               ('z', 'z', 'Archivada', 'daily', '2026-01-01T05:00:00Z'); \
             UPDATE habits SET active = 0 WHERE id = 'z'; \
             INSERT INTO habit_logs (id, habit_id, local_date, completed_at) VALUES \
               ('1', 'a', '2026-11-01', '2026-11-01T17:00:00Z'), \
               ('2', 'z', '2026-11-01', '2026-11-01T17:00:00Z'); \
             INSERT INTO pomodoro_sessions (id, work_minutes, completed, started_at, finished_at, local_date) VALUES \
               ('p1', 25, 1, '2026-11-01T17:00:00Z', '2026-11-01T17:25:00Z', '2026-11-01'), \
               ('p2', 25, 0, '2026-11-01T18:00:00Z', '2026-11-01T18:10:00Z', '2026-11-01'); \
             INSERT INTO diary_entries (id, local_date, content, written, updated_at, save_id) VALUES \
               ('d1', '2026-11-01', 'hola', 1, '2026-11-01T17:00:00Z', 's1'), \
               ('d2', '2026-11-02', '   ', 0, '2026-11-02T17:00:00Z', 's2');",
        )
        .unwrap();
        let row: (u32, u32, u32, u32, u32, u32, u32, i64) = c
            .query_row(COUNTS, [], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })
            .unwrap();
        // marcas de archivados sí cuentan (v1: `COUNT(HabitLog.id)`); categorías, solo activos
        assert_eq!(row, (2, 2, 1, 1, 0, 0, 0, 0));
    }

    #[test]
    fn training_counts_match_the_domain() {
        use chrono::NaiveDate;
        use grimoire_domain::training::{Kind, best_month_days, best_week_kinds};
        let c = db();
        // la semana del 2026-12-28 cruza el año: lunes 28 (fuerza), jueves 1 (HEMA), domingo 3
        // (cardio) son una semana ISO; noviembre tiene 12 días distintos con una repetida
        let mut rows: Vec<(&str, &str)> = vec![
            ("strength", "2026-12-28"),
            ("hema", "2027-01-01"),
            ("cardio", "2027-01-03"),
            ("cardio", "2027-01-04"), // otra semana
            ("hema", "2026-11-11"),
        ];
        let nov: Vec<String> = (1..=12).map(|d| format!("2026-11-{d:02}")).collect();
        rows.extend(nov.iter().map(|d| ("strength", d.as_str())));
        for (i, (kind, day)) in rows.iter().enumerate() {
            c.execute(
                "INSERT INTO training_sessions (id, kind, local_date, created_at) \
                 VALUES (?1, ?2, ?3, 't')",
                rusqlite::params![format!("s{i:03}"), kind, day],
            )
            .unwrap();
        }
        c.execute_batch(
            "INSERT INTO exercises (id, name, created_at) VALUES ('e', 'e', 't'); \
             INSERT INTO strength_goals (id, exercise_id, target_weight_g, achieved_at, archived, created_at) VALUES \
               ('g1', 'e', 1, 't', 1, 't'), ('g2', 'e', 1, 't', 0, 't'), ('g3', 'e', 1, NULL, 0, 't');",
        )
        .unwrap();
        let got: (u32, u32, u32, u32) = c
            .query_row(COUNTS, [], |r| {
                Ok((r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?))
            })
            .unwrap();
        let sessions: Vec<(Kind, NaiveDate)> = rows
            .iter()
            .map(|(k, d)| (Kind::parse(k).unwrap(), d.parse().unwrap()))
            .collect();
        let dates: Vec<NaiveDate> = sessions.iter().map(|s| s.1).collect();
        assert_eq!(best_month_days(&dates), 12);
        assert_eq!(best_week_kinds(&sessions), 3);
        // selladas, archivadas incluidas (v1)
        assert_eq!(
            got,
            (
                rows.len() as u32,
                best_month_days(&dates),
                best_week_kinds(&sessions),
                2
            )
        );
    }

    #[test]
    fn ledger_days_are_the_paid_ones() {
        let c = db();
        c.execute_batch(
            "INSERT INTO xp_log (id, source, source_id, amount, created_at) VALUES \
               ('1', 'ledger_day', '2026-12-14', 5, 'x'), \
               ('2', 'ledger_day', '2026-12-15', 5, 'x'), \
               ('3', 'training_day', '2026-12-16', 5, 'x');",
        )
        .unwrap();
        let days: u32 = c.query_row(COUNTS, [], |r| r.get("ledger_days")).unwrap();
        assert_eq!(days, 2);
    }
}
