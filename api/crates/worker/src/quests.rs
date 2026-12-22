//! Misiones (docs/tasks/fase-5-misiones.md, 5.5.2). Nada se siembra: las plantillas son
//! `grimoire_domain::quests::TEMPLATES`, el progreso se suma al leer y lo único que se guarda es
//! el reclamo (decisión 1). El `POST` pasa por la cola (ADR 0008): reintentarlo no paga de nuevo.

use std::collections::{BTreeSet, HashSet};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use grimoire_domain::achievements::{QuestFacts, earned_on_quest};
use grimoire_domain::quests::{
    InvalidPeriod, Metric, Scope, TEMPLATES, claim_period, period_key, progress, window,
};
use grimoire_domain::xp::award_xp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use worker::query;

use crate::habits::{AchievementRow, UnlockedAchievement, UserRow, body};
use crate::stats::{Count, one};
use crate::{AppError, AppState, log_d1, now_utc, today};

/// ?1 desde · ?2 hasta (días locales, incluidos). Las métricas de una ventana en una fila
/// (decisión 4): marcas de todos los hábitos, archivados incluidos; minutos de pomodoros
/// completos; tareas cerradas; entradas escritas; días distintos con sesión de entrenamiento
/// (`weekly_training_3`: tres sesiones el mismo día son un día);
/// días de libro, uno por fila de `xp_log` (el pago del día lleva su fecha en `source_id`).
pub(crate) const SUMS: &str = "SELECT \
     (SELECT COUNT(*) FROM habit_logs WHERE local_date >= ?1 AND local_date <= ?2) \
       AS habits_completed, \
     (SELECT COALESCE(SUM(work_minutes), 0) FROM pomodoro_sessions \
       WHERE completed = 1 AND local_date >= ?1 AND local_date <= ?2) AS focus_minutes, \
     (SELECT COUNT(*) FROM tasks \
       WHERE status = 'done' AND completed_on >= ?1 AND completed_on <= ?2) AS tasks_completed, \
     (SELECT COUNT(*) FROM diary_entries \
       WHERE written = 1 AND local_date >= ?1 AND local_date <= ?2) AS diary_entries, \
     (SELECT COUNT(DISTINCT local_date) FROM training_sessions \
       WHERE local_date >= ?1 AND local_date <= ?2) AS training_days, \
     (SELECT COUNT(*) FROM xp_log \
       WHERE source = 'ledger_day' AND source_id >= ?1 AND source_id <= ?2) AS ledger_days";

#[derive(Deserialize)]
pub(crate) struct Sums {
    habits_completed: i64,
    focus_minutes: i64,
    tasks_completed: i64,
    diary_entries: i64,
    training_days: i64,
    ledger_days: i64,
}

impl Sums {
    fn of(&self, m: Metric) -> i64 {
        match m {
            Metric::HabitsCompleted => self.habits_completed,
            Metric::FocusMinutes => self.focus_minutes,
            Metric::TasksCompleted => self.tasks_completed,
            Metric::DiaryEntries => self.diary_entries,
            Metric::TrainingDays => self.training_days,
            Metric::LedgerDays => self.ledger_days,
        }
    }
}

fn scope_name(s: Scope) -> &'static str {
    match s {
        Scope::Daily => "daily",
        Scope::Weekly => "weekly",
    }
}

// ---------- GET /quests ----------

/// ?1 clave del día · ?2 clave de la semana
const CLAIMED_NOW: &str =
    "SELECT template_key, period_key FROM quest_claims WHERE period_key IN (?1, ?2)";

#[derive(Deserialize)]
struct ClaimRow {
    template_key: String,
    period_key: String,
}

#[derive(Serialize)]
pub struct QuestOut {
    template_key: &'static str,
    scope: &'static str,
    period_key: String,
    title: &'static str,
    icon: &'static str,
    target: u32,
    xp_reward: i64,
    /// Con tope en la meta (v1).
    progress: u32,
    completed: bool,
    claimed: bool,
}

/// Las plantillas del día y la semana de hoy, en el orden de la v1. No escribe nada.
#[worker::send]
pub async fn list(State(s): State<AppState>) -> Result<Json<Vec<QuestOut>>, AppError> {
    let today = today(&s.tz)?;
    let (d0, d1) = window(Scope::Daily, today);
    let (w0, w1) = window(Scope::Weekly, today);
    let (day_key, week_key) = (
        period_key(Scope::Daily, today),
        period_key(Scope::Weekly, today),
    );
    let res =
        s.db.batch(vec![
            query!(&s.db, SUMS, d0.to_string(), d1.to_string())?,
            query!(&s.db, SUMS, w0.to_string(), w1.to_string())?,
            query!(&s.db, CLAIMED_NOW, day_key, week_key)?,
        ])
        .await?;
    log_d1("GET /quests", &res);
    let day = one::<Sums>(&res[0])?;
    let week = one::<Sums>(&res[1])?;
    let claimed: HashSet<(String, String)> = res[2]
        .results::<ClaimRow>()?
        .into_iter()
        .map(|r| (r.template_key, r.period_key))
        .collect();
    let out = TEMPLATES
        .iter()
        .map(|q| {
            let (sums, key) = match q.scope {
                Scope::Daily => (&day, &day_key),
                Scope::Weekly => (&week, &week_key),
            };
            let (progress, completed) = progress(q.target, sums.of(q.metric));
            QuestOut {
                template_key: q.key,
                scope: scope_name(q.scope),
                period_key: key.clone(),
                title: q.title,
                icon: q.icon,
                target: q.target,
                xp_reward: q.xp_reward,
                progress,
                completed,
                claimed: claimed.contains(&(q.key.to_owned(), key.clone())),
            }
        })
        .collect();
    Ok(Json(out))
}

// ---------- POST /quests/{template_key}/claim ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimBody {
    /// El periodo que la tarjeta mostraba: el actual o el inmediatamente anterior (decisión 3).
    period_key: String,
}

#[derive(Serialize)]
pub struct ClaimOut {
    template_key: &'static str,
    period_key: String,
    xp_earned: i64,
    new_xp: i64,
    new_level: u32,
    title: &'static str,
    leveled_up: bool,
    achievements_unlocked: Vec<UnlockedAchievement>,
}

/// ?1 plantilla · ?2 periodo
const IS_CLAIMED: &str = "SELECT EXISTS (SELECT 1 FROM quest_claims \
     WHERE template_key = ?1 AND period_key = ?2) AS v";
const CLAIMS: &str = "SELECT COUNT(*) AS v FROM quest_claims";

// Todo va en un `batch` (una transacción). El pago se decide en SQL, no con lo leído antes: si dos
// reclamos del mismo periodo se cruzan, el primero paga y la guarda `NOT EXISTS` frena al segundo.

/// ?1 plantilla · ?2 periodo · ?3 instante
pub(crate) const CLAIM: &str = "INSERT OR IGNORE INTO quest_claims \
     (template_key, period_key, claimed_at) VALUES (?1, ?2, ?3)";
/// ?1 XP · ?2 usuario · ?3 `mark_id`. Antes de `GRANT`, que crea la fila que esto mira.
pub(crate) const PAY_USER: &str = "UPDATE users SET xp = xp + ?1 WHERE id = ?2 AND ?1 > 0 \
     AND NOT EXISTS (SELECT 1 FROM xp_log WHERE mark_id = ?3)";
/// ?1 id · ?2 XP · ?3 `mark_id` · ?4 instante · ?5 plantilla. Devuelve fila solo si esta escritura
/// pagó.
pub(crate) const GRANT: &str = "INSERT INTO xp_log \
     (id, source, source_id, amount, created_at, mark_id) \
     SELECT ?1, 'quest', ?5, ?2, ?4, ?3 \
     WHERE ?2 > 0 AND NOT EXISTS (SELECT 1 FROM xp_log WHERE mark_id = ?3) RETURNING id";

/// Concesión de un reclamo: una por plantilla y periodo.
pub(crate) fn mark_id(template_key: &str, period_key: &str) -> String {
    format!("quest:{template_key}:{period_key}")
}

#[derive(Deserialize)]
struct IdOnly {
    #[allow(dead_code)]
    id: String,
}

#[derive(Deserialize)]
struct XpOnly {
    xp: i64,
}

#[worker::send]
pub async fn claim(
    State(s): State<AppState>,
    Path(key): Path<String>,
    json: Result<Json<ClaimBody>, JsonRejection>,
) -> Result<Json<ClaimOut>, AppError> {
    let q = TEMPLATES
        .iter()
        .find(|q| q.key == key)
        .ok_or(AppError::NotFound("Misión no encontrada"))?;
    let b = body(json)?;
    let period = claim_period(q.scope, &b.period_key, today(&s.tz)?).map_err(|InvalidPeriod| {
        AppError::Invalid(format!(
            "Periodo inválido para {}: «{}» (el actual o el anterior)",
            q.key, b.period_key
        ))
    })?;
    let mark = mark_id(q.key, &period.key);

    let res =
        s.db.batch(vec![
            s.db.prepare("SELECT id, xp FROM users LIMIT 1"),
            query!(
                &s.db,
                SUMS,
                period.start.to_string(),
                period.end.to_string()
            )?,
            query!(&s.db, IS_CLAIMED, q.key, period.key)?,
            s.db.prepare("SELECT key FROM achievements WHERE unlocked_at IS NOT NULL"),
            s.db.prepare(CLAIMS),
        ])
        .await?;
    log_d1("POST /quests/claim: estado", &res);
    let user = res[0]
        .results::<UserRow>()?
        .pop()
        .ok_or_else(|| AppError::Internal("no hay usuario".into()))?;
    let already = one::<Count>(&res[2])?.v != 0;
    // Ya reclamada: 200 sin pagar, para que la cola dé por hecho el reintento. Se mira antes del
    // progreso porque deshacer lo que la cumplía no devuelve el reclamo (decisión 5).
    if !already && !progress(q.target, one::<Sums>(&res[1])?.of(q.metric)).1 {
        return Err(AppError::Conflict("La misión aún no está cumplida".into()));
    }
    let unlocked: BTreeSet<String> = res[3]
        .results::<AchievementRow>()?
        .into_iter()
        .map(|r| r.key)
        .collect();
    // Sin multiplicador de racha (decisión 5).
    let xp = award_xp(user.xp, if already { 0 } else { q.xp_reward });
    let mut earned = if xp.applied > 0 {
        earned_on_quest(QuestFacts {
            level: xp.new_level,
            claimed: one::<Count>(&res[4])?.v + 1,
        })
    } else {
        Vec::new()
    };
    earned.retain(|k| !unlocked.contains(*k));

    let now = now_utc();
    let mut writes = vec![
        query!(&s.db, CLAIM, q.key, period.key, now)?,
        query!(&s.db, PAY_USER, xp.applied, user.id, mark)?,
        query!(
            &s.db,
            GRANT,
            Uuid::now_v7().to_string(),
            xp.applied,
            mark,
            now,
            q.key
        )?,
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
    log_d1("POST /quests/claim: escritura", &res);
    let paid = !res[2].results::<IdOnly>()?.is_empty();
    // Si otro reclamo del periodo pagó en medio, este no: se informa el XP que quedó.
    let xp = if paid {
        xp
    } else {
        award_xp(one::<XpOnly>(&res[3])?.xp, 0)
    };
    let mut new = if earned.is_empty() {
        Vec::new()
    } else {
        res[4].results::<UnlockedAchievement>()?
    };
    Ok(Json(ClaimOut {
        template_key: q.key,
        period_key: period.key,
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
    use chrono::NaiveDate;
    use grimoire_domain::quests::Period;
    use rusqlite::{Connection, params};

    const USER: &str = "00000000-0000-7000-8000-000000000001";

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

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn sums(c: &Connection, p: &Period) -> [i64; 6] {
        c.query_row(SUMS, [p.start.to_string(), p.end.to_string()], |r| {
            Ok([
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ])
        })
        .unwrap()
    }

    fn template(key: &str) -> &'static grimoire_domain::quests::QuestTemplate {
        TEMPLATES.iter().find(|q| q.key == key).unwrap()
    }

    /// Lo que decide el handler, con `today`: `Err(422)`, `Err(409)` u `Ok(pagó)`.
    fn claim(c: &mut Connection, key: &str, period: &str, today: &str) -> Result<bool, u16> {
        let q = template(key);
        let p = claim_period(q.scope, period, d(today)).map_err(|_| 422u16)?;
        let already: bool = c
            .query_row(IS_CLAIMED, [q.key, p.key.as_str()], |r| r.get(0))
            .unwrap();
        let metric = match q.metric {
            Metric::HabitsCompleted => 0,
            Metric::FocusMinutes => 1,
            Metric::TasksCompleted => 2,
            Metric::DiaryEntries => 3,
            Metric::TrainingDays => 4,
            Metric::LedgerDays => 5,
        };
        if !already && !progress(q.target, sums(c, &p)[metric]).1 {
            return Err(409);
        }
        let amount = if already { 0 } else { q.xp_reward };
        let mark = mark_id(q.key, &p.key);
        let now = "2026-12-15T22:00:00Z";
        let t = c.transaction().unwrap();
        t.execute(CLAIM, params![q.key, p.key, now]).unwrap();
        t.execute(PAY_USER, params![amount, USER, mark]).unwrap();
        let paid = t
            .prepare(GRANT)
            .unwrap()
            .query_map(
                params![Uuid::now_v7().to_string(), amount, mark, now, q.key],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
            .count()
            == 1;
        t.commit().unwrap();
        Ok(paid)
    }

    fn xp(c: &Connection) -> i64 {
        c.query_row("SELECT xp FROM users", [], |r| r.get(0))
            .unwrap()
    }

    fn marks(c: &Connection, days: &[&str]) {
        for (i, day) in days.iter().enumerate() {
            c.execute(
                "INSERT INTO habit_logs (id, habit_id, local_date, completed_at) \
                 VALUES (?1, ?2, ?3, ?3 || 'T17:00:00Z')",
                params![Uuid::now_v7().to_string(), format!("h{}", i % 3), day],
            )
            .unwrap();
        }
    }

    fn seed_habits(c: &Connection) {
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, created_at) VALUES \
               ('h0', 'a', 'Cuerpo', 'daily', '2026-01-01T05:00:00Z'), \
               ('h1', 'b', 'Mente', 'daily', '2026-01-01T05:00:00Z'), \
               ('h2', 'z', 'Archivada', 'daily', '2026-01-01T05:00:00Z'); \
             UPDATE habits SET active = 0 WHERE id = 'h2';",
        )
        .unwrap();
    }

    #[test]
    fn claim_pays_once() {
        let mut c = db();
        seed_habits(&c);
        // tres marcas, una de un hábito archivado: cuenta (decisión 4)
        marks(&c, &["2026-12-15"; 3]);
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-15", "2026-12-15"),
            Ok(true)
        );
        assert_eq!(xp(&c), 25);
        // la cola reintenta: 200 sin pagar
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-15", "2026-12-15"),
            Ok(false)
        );
        assert_eq!(xp(&c), 25);
        let (claims, grants): (i64, i64) = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM quest_claims), \
                 (SELECT COUNT(*) FROM xp_log WHERE mark_id = 'quest:daily_habits_3:2026-12-15')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((claims, grants), (1, 1));
    }

    #[test]
    fn already_claimed_stays_200_after_undoing() {
        let mut c = db();
        seed_habits(&c);
        marks(&c, &["2026-12-15"; 3]);
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-15", "2026-12-15"),
            Ok(true)
        );
        c.execute("DELETE FROM habit_logs WHERE habit_id = 'h0'", [])
            .unwrap();
        // decisión 5: el XP no se devuelve, y el reintento no da 409
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-15", "2026-12-15"),
            Ok(false)
        );
        assert_eq!(xp(&c), 25);
    }

    #[test]
    fn unfinished_quest_is_409() {
        let mut c = db();
        seed_habits(&c);
        marks(&c, &["2026-12-15"; 2]);
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-15", "2026-12-15"),
            Err(409)
        );
        assert_eq!(xp(&c), 0);
        let claims: i64 = c
            .query_row("SELECT COUNT(*) FROM quest_claims", [], |r| r.get(0))
            .unwrap();
        assert_eq!(claims, 0);
    }

    #[test]
    fn previous_period_counts_in_its_own_window() {
        let mut c = db();
        seed_habits(&c);
        // ayer cumplida, hoy no: el reclamo de ayer vale con las marcas de ayer
        marks(&c, &["2026-12-14"; 3]);
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-14", "2026-12-15"),
            Ok(true)
        );
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-15", "2026-12-15"),
            Err(409)
        );
        // anteayer: 422 aunque esté cumplida
        marks(&c, &["2026-12-13"; 3]);
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-13", "2026-12-15"),
            Err(422)
        );
        assert_eq!(
            claim(&mut c, "daily_habits_3", "2026-12-16", "2026-12-15"),
            Err(422)
        );
        assert_eq!(
            claim(&mut c, "daily_habits_3", "ayer", "2026-12-15"),
            Err(422)
        );
    }

    #[test]
    fn tenth_claim_unlocks_quest_devotee() {
        let c = db();
        for day in 1..=9 {
            c.execute(
                "INSERT INTO quest_claims VALUES ('daily_task_2', ?1, '2026-12-15T22:00:00Z')",
                [format!("2026-12-{day:02}")],
            )
            .unwrap();
        }
        let n: u32 = c.query_row(CLAIMS, [], |r| r.get(0)).unwrap();
        // nueve y ésta: 10. 25 XP es nivel 1, sin logros de nivel
        let earned = earned_on_quest(QuestFacts {
            level: 1,
            claimed: n + 1,
        });
        assert_eq!(earned, ["quest_devotee"]);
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
        assert_eq!(keys, ["quest_devotee"]);
    }

    /// Semana del lunes 28 de diciembre de 2026 al domingo 3 de enero de 2027 (`2026-W53`): cruza de
    /// año. Desde el lunes 4 de enero se reclama todavía como la semana anterior.
    #[test]
    fn week_across_the_year_boundary() {
        let mut c = db();
        seed_habits(&c);
        c.execute_batch(
            "INSERT INTO pomodoro_sessions (id, work_minutes, completed, started_at, finished_at, local_date) VALUES \
               ('p1', 50, 1, '2026-12-28T17:00:00Z', '2026-12-28T17:50:00Z', '2026-12-28'), \
               ('p2', 50, 1, '2027-01-03T17:00:00Z', '2027-01-03T17:50:00Z', '2027-01-03'), \
               ('p3', 50, 0, '2027-01-02T17:00:00Z', '2027-01-02T17:30:00Z', '2027-01-02'), \
               ('p4', 25, 1, '2026-12-27T17:00:00Z', '2026-12-27T17:25:00Z', '2026-12-27'), \
               ('p5', 25, 1, '2027-01-04T17:00:00Z', '2027-01-04T17:25:00Z', '2027-01-04'); \
             INSERT INTO tasks (id, title, status, rank, completed_on, created_at) VALUES \
               ('t1', 'a', 'done', 'a', '2027-01-01', '2026-12-01T05:00:00Z'), \
               ('t2', 'b', 'todo', 'b', NULL, '2026-12-01T05:00:00Z'); \
             INSERT INTO diary_entries (id, local_date, content, written, updated_at, save_id) VALUES \
               ('d1', '2026-12-29', 'hola', 1, '2026-12-29T17:00:00Z', 's1'), \
               ('d2', '2026-12-31', '   ', 0, '2026-12-31T17:00:00Z', 's2'), \
               ('d3', '2027-01-02', 'otra', 1, '2027-01-02T17:00:00Z', 's3');",
        )
        .unwrap();
        marks(
            &c,
            &["2026-12-28", "2027-01-01", "2027-01-03", "2027-01-04"],
        );
        let w53 = claim_period(Scope::Weekly, "2026-W53", d("2027-01-04")).unwrap();
        // 4 marcas menos la del 4 de enero; 100 minutos (sin la incompleta ni las de fuera)
        assert_eq!(sums(&c, &w53), [3, 100, 1, 2, 0, 0]);
        // 100 < 120: sin cumplir
        assert_eq!(
            claim(&mut c, "weekly_focus_120", "2026-W53", "2027-01-04"),
            Err(409)
        );
        c.execute(
            "INSERT INTO pomodoro_sessions (id, work_minutes, completed, started_at, finished_at, local_date) \
             VALUES ('p6', 25, 1, '2027-01-01T17:00:00Z', '2027-01-01T17:25:00Z', '2027-01-01')",
            [],
        )
        .unwrap();
        assert_eq!(
            claim(&mut c, "weekly_focus_120", "2026-W53", "2027-01-04"),
            Ok(true)
        );
        assert_eq!(xp(&c), 60);
        // la W52 ya es de hace dos semanas
        assert_eq!(
            claim(&mut c, "weekly_focus_120", "2026-W52", "2027-01-04"),
            Err(422)
        );
        // la semana nueva empieza en 25
        let w01 = claim_period(Scope::Weekly, "2027-W01", d("2027-01-04")).unwrap();
        assert_eq!(sums(&c, &w01), [1, 25, 0, 0, 0, 0]);
    }

    #[test]
    fn claimed_now_reads_both_periods() {
        let c = db();
        c.execute_batch(
            "INSERT INTO quest_claims VALUES \
               ('daily_task_2', '2026-12-15', 'x'), \
               ('daily_task_2', '2026-12-14', 'x'), \
               ('weekly_diary_3', '2026-W51', 'x');",
        )
        .unwrap();
        let mut rows: Vec<(String, String)> = c
            .prepare(CLAIMED_NOW)
            .unwrap()
            .query_map(["2026-12-15", "2026-W51"], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            [
                ("daily_task_2".into(), "2026-12-15".into()),
                ("weekly_diary_3".into(), "2026-W51".into())
            ]
        );
    }

    #[test]
    fn sums_read_by_index() {
        let c = db();
        let details: Vec<String> = c
            .prepare(&format!("EXPLAIN QUERY PLAN {SUMS}"))
            .unwrap()
            .query_map(params!["a", "b"], |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for index in [
            "habit_logs_local_date",
            "pomodoro_sessions_day",
            "diary_entries_written",
            "xp_log_source",
        ] {
            assert!(details.iter().any(|d| d.contains(index)), "{details:?}");
        }
    }

    fn sessions(c: &Connection, days: &[&str]) {
        for (i, day) in days.iter().enumerate() {
            let kind = ["strength", "hema", "cardio"][i % 3];
            c.execute(
                "INSERT INTO training_sessions (id, kind, local_date, created_at) \
                 VALUES (?1, ?2, ?3, ?3 || 'T17:00:00Z')",
                params![Uuid::now_v7().to_string(), kind, day],
            )
            .unwrap();
        }
    }

    #[test]
    fn weekly_training_counts_distinct_days() {
        // v1 `routers/quests.py`: `COUNT(DISTINCT occurred_on)` en la semana; tres sesiones el mismo
        // día son 1
        let mut c = db();
        sessions(&c, &["2026-12-15"; 3]);
        let week = claim_period(Scope::Weekly, "2026-W51", d("2026-12-17")).unwrap();
        assert_eq!(sums(&c, &week)[4], 1);
        assert_eq!(
            claim(&mut c, "weekly_training_3", "2026-W51", "2026-12-17"),
            Err(409)
        );
        // la semana anterior y la siguiente no cuentan
        sessions(&c, &["2026-12-13", "2026-12-21"]);
        assert_eq!(sums(&c, &week)[4], 1);
        sessions(&c, &["2026-12-16", "2026-12-17"]);
        assert_eq!(sums(&c, &week)[4], 3);
        assert_eq!(
            claim(&mut c, "weekly_training_3", "2026-W51", "2026-12-17"),
            Ok(true)
        );
        assert_eq!(xp(&c), 60);
    }

    fn ledger_day(c: &Connection, day: &str) {
        c.execute(
            "INSERT INTO xp_log (id, source, source_id, amount, created_at) \
             VALUES (?1, 'ledger_day', ?2, 5, '2026-12-17T17:00:00Z')",
            params![Uuid::now_v7().to_string(), day],
        )
        .unwrap();
    }

    #[test]
    fn ledger_quests_count_paid_days() {
        // v1 `test_ledger_quests_count_the_act_not_the_expense_date`: cuenta el día del acto, que
        // es el `source_id` del pago
        let mut c = db();
        let today = "2026-12-17";
        assert_eq!(claim(&mut c, "daily_ledger", today, today), Err(409));
        // otro XP con el mismo día no es un día de libro
        c.execute(
            "INSERT INTO xp_log (id, source, source_id, amount, created_at) \
             VALUES ('t', 'training_day', ?1, 5, 'x')",
            [today],
        )
        .unwrap();
        assert_eq!(claim(&mut c, "daily_ledger", today, today), Err(409));
        ledger_day(&c, today);
        assert_eq!(claim(&mut c, "daily_ledger", today, today), Ok(true));
        assert_eq!(xp(&c), 15);
        // la semana: lunes 14 y martes 15, y fuera el domingo 13 y el lunes 21
        for day in ["2026-12-13", "2026-12-14", "2026-12-15", "2026-12-21"] {
            ledger_day(&c, day);
        }
        let week = claim_period(Scope::Weekly, "2026-W51", d(today)).unwrap();
        assert_eq!(sums(&c, &week)[5], 3);
        assert_eq!(
            claim(&mut c, "weekly_ledger_5", "2026-W51", today),
            Err(409)
        );
        ledger_day(&c, "2026-12-16");
        ledger_day(&c, "2026-12-20");
        assert_eq!(
            claim(&mut c, "weekly_ledger_5", "2026-W51", today),
            Ok(true)
        );
        assert_eq!(xp(&c), 65);
    }
}
