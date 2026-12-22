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

/// Los contadores de `Metrics`, salvo la racha y el nivel (que sale de `xp`).
const COUNTS: &str = "SELECT \
     (SELECT COUNT(*) FROM habit_logs) AS habit_logs, \
     (SELECT COUNT(DISTINCT category) FROM habits WHERE active = 1) AS habit_categories, \
     (SELECT COUNT(*) FROM pomodoro_sessions WHERE completed = 1) AS pomodoros, \
     (SELECT COUNT(*) FROM diary_entries WHERE written = 1) AS diary_entries, \
     (SELECT COUNT(*) FROM tasks WHERE status = 'done') AS tasks_done,      (SELECT COUNT(*) FROM weekly_reviews) AS reviews, \
     (SELECT COUNT(*) FROM quest_claims) AS quests_claimed, \
     (SELECT COALESCE(MAX(xp), 0) FROM users) AS xp";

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
        // en 0 hasta la 5.7.4, que los cuenta de `training_sessions` y `strength_goals`
        training_sessions: 0,
        training_month_days: 0,
        training_kinds_best_week: 0,
        strength_goals: 0,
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
}
