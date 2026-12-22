//! Entrenamiento: escrituras (docs/tasks/fase-5-entrenamiento.md, 5.7.3). Las lecturas llegan en
//! la 5.7.4. Las reglas están en `grimoire_domain::training`; aquí solo se lee, se decide con el
//! dominio y se escribe en un `batch` (una transacción).
//!
//! Todo pasa por la cola sin conexión (decisión 8) salvo instalar el catálogo: crear repite el id
//! con 200 sin efecto y borrar da 204 aunque no exista. La marca del hábito no se hace aquí: el
//! cliente la encola aparte (decisión 5).

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::NaiveDate;
use grimoire_domain::achievements::{
    StrengthGoalFacts, TrainingFacts, earned_on_strength_goal, earned_on_training_session,
};
use grimoire_domain::reviews::week_bounds;
use grimoire_domain::training::{
    BodyMetricKind, CATALOG, CardioKind, Goal, InvalidSession, Kind, STRENGTH_GOAL_XP,
    SessionFields, Set, best_month_days, best_week_kinds, epley_g, exercise_id, goal_reached,
    low_confidence, muscle_group, pace_s_per_km, session_xp, training_day, validate_body_metric,
    validate_goal, validate_session, volume_g,
};
use grimoire_domain::xp::award_xp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use worker::query;

use crate::habits::{
    AchievementRow, UNLOCK_ACHIEVEMENTS, UnlockedAchievement, UserRow, body, parse_uuid,
};
use crate::stats::{Count, one};
use crate::{AppError, AppState, log_d1, now_utc, today};

fn date(raw: &str, field: &str) -> Result<NaiveDate, AppError> {
    raw.parse()
        .map_err(|_| AppError::Invalid(format!("{field} inválida: «{raw}» (YYYY-MM-DD)")))
}

fn json_text(v: &serde_json::Value) -> String {
    v.to_string()
}

// ---------- POST /training/exercises ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewExercise {
    /// UUID v5 del nombre normalizado, calculado por el cliente (decisión 3).
    id: String,
    name: String,
    muscle_group: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct ExerciseRow {
    id: String,
    name: String,
    muscle_group: Option<String>,
    archived: i64,
    progresses_from_id: Option<String>,
    notes: Option<String>,
    mastery_reps: Option<i64>,
    created_at: String,
}

/// El id tiene que ser el v5 del nombre: así dos dispositivos que escriben el mismo nombre sin
/// conexión caen en la misma fila. Devuelve el id normalizado y el nombre recortado.
pub(crate) fn check_exercise(id: &str, name: &str) -> Result<(String, String), AppError> {
    let expected = exercise_id(name)
        .ok_or_else(|| AppError::Invalid("El nombre del ejercicio no puede estar vacío".into()))?;
    let id = parse_uuid(id)?;
    if id != expected.to_string() {
        return Err(AppError::Invalid(format!(
            "El id no corresponde al nombre: «{}» tiene el id {expected}",
            name.trim()
        )));
    }
    Ok((id, name.trim().to_owned()))
}

pub(crate) const EXERCISE_EXISTS: &str = "SELECT COUNT(*) AS v FROM exercises WHERE id = ?1";
/// ?1 id · ?2 nombre · ?3 grupo · ?4 instante. Idempotente por nombre como la v1: el que ya existe
/// se desarchiva y toma el grupo si viene; su nombre no cambia.
pub(crate) const UPSERT_EXERCISE: &str = "INSERT INTO exercises (id, name, muscle_group, created_at) \
     VALUES (?1, ?2, ?3, ?4) ON CONFLICT (id) DO UPDATE SET archived = 0, \
     muscle_group = COALESCE(excluded.muscle_group, exercises.muscle_group)";
const SELECT_EXERCISE: &str = "SELECT id, name, muscle_group, archived, progresses_from_id, \
     notes, mastery_reps, created_at FROM exercises WHERE id = ?1";

#[worker::send]
pub async fn create_exercise(
    State(s): State<AppState>,
    json: Result<Json<NewExercise>, JsonRejection>,
) -> Result<(StatusCode, Json<ExerciseRow>), AppError> {
    let e = body(json)?;
    let (id, name) = check_exercise(&e.id, &e.name)?;
    if let Some(g) = e.muscle_group.as_deref() {
        muscle_group(g)
            .ok_or_else(|| AppError::Invalid(format!("Grupo muscular desconocido: «{g}»")))?;
    }
    let res =
        s.db.batch(vec![
            query!(&s.db, EXERCISE_EXISTS, id)?,
            query!(&s.db, UPSERT_EXERCISE, id, name, e.muscle_group, now_utc())?,
            query!(&s.db, SELECT_EXERCISE, id)?,
        ])
        .await?;
    log_d1("POST /training/exercises", &res);
    let existed = one::<Count>(&res[0])?.v > 0;
    let status = if existed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json(one(&res[2])?)))
}

// ---------- POST /training/sessions ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSet {
    exercise_id: String,
    reps: i64,
    weight_g: i64,
    rpe: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSession {
    id: String,
    kind: String,
    local_date: String,
    /// Día local en que se pulsó guardar: decide el XP del día (decisión 6).
    logged_on: String,
    name: Option<String>,
    duration_s: Option<i64>,
    notes: Option<String>,
    intensity: Option<i64>,
    techniques: Option<String>,
    cardio_kind: Option<String>,
    distance_m: Option<i64>,
    habit_id: Option<String>,
    habit_mark_id: Option<String>,
    #[serde(default)]
    sets: Vec<NewSet>,
}

#[derive(Deserialize)]
pub(crate) struct SessionRow {
    id: String,
    kind: String,
    local_date: String,
    name: Option<String>,
    duration_s: Option<i64>,
    notes: Option<String>,
    intensity: Option<i64>,
    techniques: Option<String>,
    cardio_kind: Option<String>,
    distance_m: Option<i64>,
    habit_id: Option<String>,
    habit_mark_id: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
pub(crate) struct SetRow {
    position: i64,
    exercise_id: String,
    reps: i64,
    weight_g: i64,
    rpe: Option<i64>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SetOut {
    position: i64,
    exercise_id: String,
    reps: i64,
    weight_g: i64,
    rpe: Option<i64>,
    est_1rm_g: i64,
    low_confidence: bool,
}

/// La sesión con sus derivados, que no se guardan (v1: `_session_out`).
#[derive(Serialize, Debug, PartialEq)]
pub struct SessionOut {
    id: String,
    kind: String,
    local_date: String,
    name: Option<String>,
    duration_s: Option<i64>,
    notes: Option<String>,
    intensity: Option<i64>,
    techniques: Option<String>,
    cardio_kind: Option<String>,
    distance_m: Option<i64>,
    habit_id: Option<String>,
    habit_mark_id: Option<String>,
    created_at: String,
    sets: Vec<SetOut>,
    volume_g: i64,
    set_count: usize,
    pace_s_per_km: Option<i64>,
}

fn domain_set(r: &SetRow) -> Set {
    Set {
        exercise_id: r.exercise_id.clone(),
        reps: u32::try_from(r.reps).unwrap_or(0),
        weight_g: r.weight_g,
        rpe: None,
    }
}

pub(crate) fn session_out(s: SessionRow, sets: Vec<SetRow>) -> SessionOut {
    let domain: Vec<Set> = sets.iter().map(domain_set).collect();
    SessionOut {
        volume_g: volume_g(&domain),
        set_count: sets.len(),
        pace_s_per_km: pace_s_per_km(s.distance_m, s.duration_s),
        sets: sets
            .into_iter()
            .map(|r| {
                let reps = u32::try_from(r.reps).unwrap_or(0);
                SetOut {
                    est_1rm_g: epley_g(r.weight_g, reps),
                    low_confidence: low_confidence(reps),
                    position: r.position,
                    exercise_id: r.exercise_id,
                    reps: r.reps,
                    weight_g: r.weight_g,
                    rpe: r.rpe,
                }
            })
            .collect(),
        id: s.id,
        kind: s.kind,
        local_date: s.local_date,
        name: s.name,
        duration_s: s.duration_s,
        notes: s.notes,
        intensity: s.intensity,
        techniques: s.techniques,
        cardio_kind: s.cardio_kind,
        distance_m: s.distance_m,
        habit_id: s.habit_id,
        habit_mark_id: s.habit_mark_id,
        created_at: s.created_at,
    }
}

#[derive(Serialize)]
pub struct SessionCreated {
    session: SessionOut,
    xp_earned: i64,
    new_xp: i64,
    new_level: u32,
    title: &'static str,
    leveled_up: bool,
    /// Lista, no el primero (fila 4).
    achievements_unlocked: Vec<UnlockedAchievement>,
}

/// La sesión validada, lista para escribir.
pub(crate) struct Checked {
    pub id: String,
    pub kind: Kind,
    pub local_date: NaiveDate,
    /// Día al que se le paga el XP (`training_day`).
    pub pay_day: NaiveDate,
    pub cardio_kind: Option<CardioKind>,
    pub habit_id: Option<String>,
    pub habit_mark_id: Option<String>,
    pub sets: Vec<Set>,
}

fn small<T: TryFrom<i64>>(v: Option<i64>, err: InvalidSession) -> Result<Option<T>, AppError> {
    v.map(|x| T::try_from(x).map_err(|_| AppError::Invalid(err.message().into())))
        .transpose()
}

/// Forma del cuerpo y reglas del dominio (`validate_session`).
pub(crate) fn check_session(b: &NewSession, today: NaiveDate) -> Result<Checked, AppError> {
    let id = parse_uuid(&b.id)?;
    let kind = Kind::parse(&b.kind)
        .ok_or_else(|| AppError::Invalid(format!("Modalidad desconocida: «{}»", b.kind)))?;
    let cardio_kind = b
        .cardio_kind
        .as_deref()
        .map(|c| {
            CardioKind::parse(c)
                .ok_or_else(|| AppError::Invalid(format!("Tipo de cardio desconocido: «{c}»")))
        })
        .transpose()?;
    let local_date = date(&b.local_date, "Fecha de la sesión")?;
    let logged_on = date(&b.logged_on, "logged_on")?;
    let habit_id = b.habit_id.as_deref().map(parse_uuid).transpose()?;
    let habit_mark_id = b.habit_mark_id.as_deref().map(parse_uuid).transpose()?;
    if habit_mark_id.is_some() && habit_id.is_none() {
        return Err(AppError::Invalid(
            "habit_mark_id solo vale con habit_id".into(),
        ));
    }
    let sets = b
        .sets
        .iter()
        .map(|s| {
            Ok(Set {
                exercise_id: parse_uuid(&s.exercise_id)?,
                reps: small(Some(s.reps), InvalidSession::Reps)?.unwrap_or(0),
                weight_g: s.weight_g,
                rpe: small(s.rpe, InvalidSession::Rpe)?,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    validate_session(
        &SessionFields {
            kind,
            local_date,
            duration_s: b.duration_s,
            intensity: small(b.intensity, InvalidSession::Intensity)?,
            techniques: b.techniques.as_deref(),
            cardio_kind,
            distance_m: b.distance_m,
            sets: &sets,
        },
        today,
    )
    .map_err(|e| AppError::Invalid(e.message().into()))?;
    Ok(Checked {
        id,
        kind,
        local_date,
        pay_day: training_day(logged_on, today),
        cardio_kind,
        habit_id,
        habit_mark_id,
        sets,
    })
}

/// ?1 ids de ejercicio en JSON: los que no existen.
pub(crate) const MISSING_EXERCISES: &str =
    "SELECT value AS id FROM json_each(?1) WHERE value NOT IN (SELECT id FROM exercises)";
pub(crate) const SESSION_EXISTS: &str = "SELECT COUNT(*) AS v FROM training_sessions WHERE id = ?1";
/// ?1 hábito o `NULL`
pub(crate) const HABIT_EXISTS: &str = "SELECT COUNT(*) AS v FROM habits WHERE id = ?1";
/// ?1 día del acto
pub(crate) const DAY_PAID: &str = "SELECT EXISTS (SELECT 1 FROM xp_log \
     WHERE source = 'training_day' AND source_id = ?1) AS v";
/// ?1 ids de ejercicio en JSON: las metas abiertas que esta sesión podría sellar.
pub(crate) const OPEN_GOALS: &str = "SELECT id, exercise_id, target_weight_g, target_reps \
     FROM strength_goals WHERE achieved_at IS NULL AND archived = 0 \
     AND exercise_id IN (SELECT value FROM json_each(?1))";
pub(crate) const SESSIONS: &str = "SELECT COUNT(*) AS v FROM training_sessions";
/// ?1 primer día · ?2 último (texto: `AAAA-MM-31` acota cualquier mes)
pub(crate) const DATES_IN: &str =
    "SELECT DISTINCT local_date FROM training_sessions WHERE local_date BETWEEN ?1 AND ?2";
/// ?1 lunes · ?2 domingo
pub(crate) const KINDS_IN: &str =
    "SELECT DISTINCT kind, local_date FROM training_sessions WHERE local_date BETWEEN ?1 AND ?2";
pub(crate) const SEALED_GOALS: &str =
    "SELECT COUNT(*) AS v FROM strength_goals WHERE achieved_at IS NOT NULL";

#[derive(Deserialize, Clone)]
pub(crate) struct OpenGoal {
    pub id: String,
    pub exercise_id: String,
    pub target_weight_g: i64,
    pub target_reps: i64,
}

#[derive(Deserialize)]
pub(crate) struct DateRow {
    pub local_date: String,
}

#[derive(Deserialize)]
pub(crate) struct KindRow {
    pub kind: String,
    pub local_date: String,
}

/// Lo leído antes de escribir.
pub(crate) struct SessionState {
    pub user_xp: i64,
    pub day_paid: bool,
    pub open_goals: Vec<OpenGoal>,
    pub sessions: u32,
    pub month_dates: Vec<NaiveDate>,
    pub week: Vec<(Kind, NaiveDate)>,
    pub sealed_goals: u32,
    pub unlocked: BTreeSet<String>,
}

/// Lo que decide el dominio: qué metas se sellan, cuánto se espera pagar y qué logros salen.
pub(crate) struct SessionPlan {
    pub day_xp: i64,
    pub seal: Vec<String>,
    pub earned: Vec<&'static str>,
}

/// Los logros se evalúan en cada sesión nueva (fila 70); los del mes y la semana, solo con ese mes
/// y esa semana (decisión 10).
pub(crate) fn plan_session(st: &SessionState, c: &Checked) -> SessionPlan {
    let seal: Vec<String> = st
        .open_goals
        .iter()
        .filter(|g| {
            goal_reached(
                &Goal {
                    exercise_id: &g.exercise_id,
                    target_weight_g: g.target_weight_g,
                    target_reps: u32::try_from(g.target_reps).unwrap_or(u32::MAX),
                    sealed: false,
                    archived: false,
                },
                &c.sets,
            )
        })
        .map(|g| g.id.clone())
        .collect();
    let day_xp = session_xp(st.day_paid, 0);
    // el nivel con el que se evalúan los logros: el que deja esta sesión
    let level = award_xp(st.user_xp, session_xp(st.day_paid, seal.len())).new_level;
    let mut month = st.month_dates.clone();
    month.push(c.local_date);
    let mut week = st.week.clone();
    week.push((c.kind, c.local_date));
    let mut earned = earned_on_training_session(TrainingFacts {
        level,
        sessions: st.sessions + 1,
        month_days: best_month_days(&month),
        week_kinds: best_week_kinds(&week),
    });
    if !seal.is_empty() {
        earned.extend(earned_on_strength_goal(StrengthGoalFacts {
            level,
            sealed_goals: st.sealed_goals + seal.len() as u32,
        }));
    }
    let mut seen = BTreeSet::new();
    earned.retain(|k| seen.insert(*k) && !st.unlocked.contains(*k));
    SessionPlan {
        day_xp,
        seal,
        earned,
    }
}

/// ?1 id · ?2 modalidad · ?3 día · ?4 nombre · ?5 duración · ?6 notas · ?7 intensidad · ?8 técnicas
/// · ?9 tipo de cardio · ?10 distancia · ?11 hábito · ?12 marca · ?13 instante
pub(crate) const INSERT_SESSION: &str = "INSERT INTO training_sessions (id, kind, local_date, \
     name, duration_s, notes, intensity, techniques, cardio_kind, distance_m, habit_id, \
     habit_mark_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
     ON CONFLICT (id) DO NOTHING";
/// ?1 sesión · ?2 series en JSON. Un solo `INSERT` para todas: D1 limita los parámetros por
/// sentencia (como la importación del calendario). La posición es el índice en el arreglo.
pub(crate) const INSERT_SETS: &str = "INSERT INTO training_sets \
     (session_id, position, exercise_id, reps, weight_g, rpe) \
     SELECT ?1, CAST(key AS INTEGER), json_extract(value, '$.exercise_id'), \
     json_extract(value, '$.reps'), json_extract(value, '$.weight_g'), json_extract(value, '$.rpe') \
     FROM json_each(?2) WHERE true ON CONFLICT DO NOTHING";
/// ?1 id de `xp_log` · ?2 día del acto · ?3 XP · ?4 instante. El pago se decide en SQL: dos
/// sesiones del mismo día que se cruzan pagan una vez. Devuelve fila solo si pagó.
pub(crate) const GRANT_DAY: &str = "INSERT INTO xp_log (id, source, source_id, amount, created_at) \
     SELECT ?1, 'training_day', ?2, ?3, ?4 WHERE ?3 > 0 AND NOT EXISTS \
     (SELECT 1 FROM xp_log WHERE source = 'training_day' AND source_id = ?2) RETURNING amount";
/// ?1 instante · ?2 ids de meta en JSON. Nunca reabre ni sella una archivada.
pub(crate) const SEAL_GOALS: &str = "UPDATE strength_goals SET achieved_at = ?1 \
     WHERE id IN (SELECT value FROM json_each(?2)) AND achieved_at IS NULL AND archived = 0";
/// ?1 `[{goal, xp}]` en JSON · ?2 XP · ?3 instante. 50 planos por meta sellada, una vez
/// (`mark_id` = id de la meta).
pub(crate) const GRANT_GOALS: &str = "INSERT INTO xp_log \
     (id, source, source_id, amount, created_at, mark_id) \
     SELECT json_extract(j.value, '$.xp'), 'strength_goal', g.id, ?2, ?3, g.id \
     FROM json_each(?1) j JOIN strength_goals g ON g.id = json_extract(j.value, '$.goal') \
     WHERE g.achieved_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM xp_log x WHERE x.mark_id = g.id) \
     RETURNING amount";
/// ?1 ids de `xp_log` generados en esta petición, en JSON · ?2 usuario. Suma solo lo que de verdad
/// se concedió arriba.
pub(crate) const PAY_USER: &str = "UPDATE users SET xp = xp + (SELECT COALESCE(SUM(amount), 0) \
     FROM xp_log WHERE id IN (SELECT value FROM json_each(?1))) WHERE id = ?2";
pub(crate) const SELECT_SESSION: &str = "SELECT id, kind, local_date, name, duration_s, notes, \
     intensity, techniques, cardio_kind, distance_m, habit_id, habit_mark_id, created_at \
     FROM training_sessions WHERE id = ?1";
pub(crate) const SELECT_SETS: &str = "SELECT position, exercise_id, reps, weight_g, rpe \
     FROM training_sets WHERE session_id = ?1 ORDER BY position";

#[derive(Deserialize)]
struct Amount {
    amount: i64,
}

#[derive(Deserialize)]
struct XpOnly {
    xp: i64,
}

fn sets_json(sets: &[Set]) -> String {
    json_text(&serde_json::Value::Array(
        sets.iter()
            .map(|s| {
                serde_json::json!({
                    "exercise_id": s.exercise_id,
                    "reps": s.reps,
                    "weight_g": s.weight_g,
                    "rpe": s.rpe,
                })
            })
            .collect(),
    ))
}

fn exercise_ids_json(sets: &[Set]) -> String {
    let ids: BTreeSet<&str> = sets.iter().map(|s| s.exercise_id.as_str()).collect();
    json_text(&serde_json::json!(ids))
}

fn kind_of(raw: &str) -> Result<Kind, AppError> {
    Kind::parse(raw).ok_or_else(|| AppError::Internal(format!("modalidad «{raw}» en la base")))
}

/// Escribe la sesión, sus series, el XP del día, el sello de metas y los logros en un `batch`.
/// Repetir el id devuelve la sesión guardada (200) sin pagar ni duplicar nada.
#[worker::send]
pub async fn create_session(
    State(s): State<AppState>,
    json: Result<Json<NewSession>, JsonRejection>,
) -> Result<(StatusCode, Json<SessionCreated>), AppError> {
    let b = body(json)?;
    let today = today(&s.tz)?;
    let c = check_session(&b, today)?;
    let ex_ids = exercise_ids_json(&c.sets);
    let (monday, sunday) = week_bounds(c.local_date);
    let month = c.local_date.format("%Y-%m").to_string();
    let res =
        s.db.batch(vec![
            s.db.prepare("SELECT id, xp FROM users LIMIT 1"),
            query!(&s.db, SESSION_EXISTS, c.id)?,
            query!(&s.db, MISSING_EXERCISES, ex_ids)?,
            query!(&s.db, HABIT_EXISTS, c.habit_id)?,
            query!(&s.db, DAY_PAID, c.pay_day.to_string())?,
            query!(&s.db, OPEN_GOALS, ex_ids)?,
            s.db.prepare(SESSIONS),
            query!(
                &s.db,
                DATES_IN,
                format!("{month}-01"),
                format!("{month}-31")
            )?,
            query!(&s.db, KINDS_IN, monday.to_string(), sunday.to_string())?,
            s.db.prepare(SEALED_GOALS),
            s.db.prepare("SELECT key FROM achievements WHERE unlocked_at IS NOT NULL"),
        ])
        .await?;
    log_d1("POST /training/sessions: estado", &res);
    let user = res[0]
        .results::<UserRow>()?
        .pop()
        .ok_or_else(|| AppError::Internal("no hay usuario".into()))?;

    if one::<Count>(&res[1])?.v > 0 {
        // reintento de la cola: la sesión ya está, no se paga ni se escribe nada
        let res =
            s.db.batch(vec![
                query!(&s.db, SELECT_SESSION, c.id)?,
                query!(&s.db, SELECT_SETS, c.id)?,
            ])
            .await?;
        let xp = award_xp(user.xp, 0);
        return Ok((
            StatusCode::OK,
            Json(SessionCreated {
                session: session_out(one(&res[0])?, res[1].results()?),
                xp_earned: 0,
                new_xp: xp.new_xp,
                new_level: xp.new_level,
                title: xp.title,
                leveled_up: false,
                achievements_unlocked: Vec::new(),
            }),
        ));
    }
    if !res[2].results::<serde_json::Value>()?.is_empty() {
        return Err(AppError::NotFound("Ejercicio no encontrado"));
    }
    if c.habit_id.is_some() && one::<Count>(&res[3])?.v == 0 {
        return Err(AppError::NotFound("Hábito no encontrado"));
    }
    let st = SessionState {
        user_xp: user.xp,
        day_paid: one::<Count>(&res[4])?.v != 0,
        open_goals: res[5].results()?,
        sessions: one::<Count>(&res[6])?.v,
        month_dates: res[7]
            .results::<DateRow>()?
            .iter()
            .map(|r| date(&r.local_date, "local_date"))
            .collect::<Result<_, _>>()?,
        week: res[8]
            .results::<KindRow>()?
            .iter()
            .map(|r| Ok((kind_of(&r.kind)?, date(&r.local_date, "local_date")?)))
            .collect::<Result<_, AppError>>()?,
        sealed_goals: one::<Count>(&res[9])?.v,
        unlocked: res[10]
            .results::<AchievementRow>()?
            .into_iter()
            .map(|r| r.key)
            .collect(),
    };
    let plan = plan_session(&st, &c);

    let now = now_utc();
    let day_xp_id = Uuid::now_v7().to_string();
    let goal_grants: Vec<serde_json::Value> = plan
        .seal
        .iter()
        .map(|g| serde_json::json!({ "goal": g, "xp": Uuid::now_v7().to_string() }))
        .collect();
    let mut xp_ids = vec![serde_json::json!(day_xp_id)];
    xp_ids.extend(goal_grants.iter().map(|g| g["xp"].clone()));
    let mut writes = vec![
        query!(
            &s.db,
            INSERT_SESSION,
            c.id,
            c.kind.as_str(),
            c.local_date.to_string(),
            b.name,
            b.duration_s,
            b.notes,
            b.intensity,
            b.techniques,
            c.cardio_kind.map(CardioKind::as_str),
            b.distance_m,
            c.habit_id,
            c.habit_mark_id,
            now
        )?,
        query!(&s.db, INSERT_SETS, c.id, sets_json(&c.sets))?,
        query!(
            &s.db,
            GRANT_DAY,
            day_xp_id,
            c.pay_day.to_string(),
            plan.day_xp,
            now
        )?,
        query!(
            &s.db,
            SEAL_GOALS,
            now,
            json_text(&serde_json::json!(plan.seal))
        )?,
        query!(
            &s.db,
            GRANT_GOALS,
            json_text(&serde_json::Value::Array(goal_grants)),
            STRENGTH_GOAL_XP,
            now
        )?,
        query!(
            &s.db,
            PAY_USER,
            json_text(&serde_json::Value::Array(xp_ids)),
            user.id
        )?,
        query!(&s.db, SELECT_SESSION, c.id)?,
        query!(&s.db, SELECT_SETS, c.id)?,
        s.db.prepare("SELECT xp FROM users LIMIT 1"),
    ];
    if !plan.earned.is_empty() {
        let earned_json =
            serde_json::to_string(&plan.earned).map_err(|e| AppError::Internal(e.to_string()))?;
        writes.push(query!(&s.db, UNLOCK_ACHIEVEMENTS, now, earned_json)?);
    }
    let res = s.db.batch(writes).await?;
    log_d1("POST /training/sessions: escritura", &res);
    let created = res[0].meta()?.and_then(|m| m.changes).unwrap_or(0) > 0;
    // lo que de verdad se pagó: si otra sesión del mismo día pagó en medio, aquí no
    let earned_xp: i64 = res[2]
        .results::<Amount>()?
        .iter()
        .chain(res[4].results::<Amount>()?.iter())
        .map(|a| a.amount)
        .sum();
    let final_xp = one::<XpOnly>(&res[8])?.xp;
    let xp = award_xp(final_xp - earned_xp, earned_xp);
    let mut new = if plan.earned.is_empty() {
        Vec::new()
    } else {
        res[9].results::<UnlockedAchievement>()?
    };
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((
        status,
        Json(SessionCreated {
            session: session_out(one(&res[6])?, res[7].results()?),
            xp_earned: xp.applied,
            new_xp: xp.new_xp,
            new_level: xp.new_level,
            title: xp.title,
            leveled_up: xp.leveled_up,
            // RETURNING no garantiza orden: se conserva el del dominio
            achievements_unlocked: plan
                .earned
                .into_iter()
                .filter_map(|k| {
                    let i = new.iter().position(|r| r.key == k)?;
                    Some(new.swap_remove(i))
                })
                .collect(),
        }),
    ))
}

// ---------- DELETE /training/sessions/{id} ----------

/// Borra la sesión y sus series (`ON DELETE CASCADE`). No toca `habit_logs` ni `xp_log`: borrar y
/// reponer no vuelve a pagar, y el hábito se desmarca en Hábitos (v1). Repetirlo da 204.
#[worker::send]
pub async fn remove_session(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = parse_uuid(&id)?;
    let res =
        s.db.batch(vec![query!(
            &s.db,
            "DELETE FROM training_sessions WHERE id = ?1",
            id
        )?])
        .await?;
    log_d1("DELETE /training/sessions/{id}", &res);
    Ok(StatusCode::NO_CONTENT)
}

// ---------- POST /training/goals ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewGoal {
    id: String,
    exercise_id: String,
    target_weight_g: i64,
    target_reps: Option<i64>,
    deadline: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct GoalRow {
    id: String,
    exercise_id: String,
    target_weight_g: i64,
    target_reps: i64,
    deadline: Option<String>,
    achieved_at: Option<String>,
    archived: i64,
    created_at: String,
    best_weight_g: i64,
    qualifying_sets: i64,
}

#[derive(Serialize)]
pub struct GoalOut {
    id: String,
    exercise_id: String,
    target_weight_g: i64,
    target_reps: i64,
    deadline: Option<String>,
    achieved_at: Option<String>,
    archived: bool,
    created_at: String,
    /// Derivados de las series, nunca guardados (`training::goal_progress`).
    best_weight_g: i64,
    qualifying_sets: i64,
}

impl From<GoalRow> for GoalOut {
    fn from(g: GoalRow) -> Self {
        GoalOut {
            id: g.id,
            exercise_id: g.exercise_id,
            target_weight_g: g.target_weight_g,
            target_reps: g.target_reps,
            deadline: g.deadline,
            achieved_at: g.achieved_at,
            archived: g.archived != 0,
            created_at: g.created_at,
            best_weight_g: g.best_weight_g,
            qualifying_sets: g.qualifying_sets,
        }
    }
}

/// ?1 id · ?2 ejercicio · ?3 peso · ?4 reps · ?5 plazo · ?6 instante. Crear no sella aunque ya se
/// levante la cifra (v1): hace falta una serie posterior. Sin el ejercicio no inserta nada.
pub(crate) const INSERT_GOAL: &str = "INSERT INTO strength_goals \
     (id, exercise_id, target_weight_g, target_reps, deadline, created_at) \
     SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE EXISTS (SELECT 1 FROM exercises WHERE id = ?2) \
     ON CONFLICT (id) DO NOTHING";
/// ?1 id. El progreso es `goal_progress` en SQL (MAX y COUNT con el índice de
/// `training_sets_exercise`), para no traer las series: lo prueba `goal_progress_sql_matches_domain`.
pub(crate) const SELECT_GOAL: &str = "SELECT g.id, g.exercise_id, g.target_weight_g, \
     g.target_reps, g.deadline, g.achieved_at, g.archived, g.created_at, \
     (SELECT COALESCE(MAX(s.weight_g), 0) FROM training_sets s \
      WHERE s.exercise_id = g.exercise_id AND s.reps >= g.target_reps) AS best_weight_g, \
     (SELECT COUNT(*) FROM training_sets s \
      WHERE s.exercise_id = g.exercise_id AND s.reps >= g.target_reps) AS qualifying_sets \
     FROM strength_goals g WHERE g.id = ?1";

#[worker::send]
pub async fn create_goal(
    State(s): State<AppState>,
    json: Result<Json<NewGoal>, JsonRejection>,
) -> Result<(StatusCode, Json<GoalOut>), AppError> {
    let g = body(json)?;
    let id = parse_uuid(&g.id)?;
    let exercise = parse_uuid(&g.exercise_id)?;
    let reps = g.target_reps.unwrap_or(1);
    let reps_u32 = u32::try_from(reps).unwrap_or(0);
    validate_goal(g.target_weight_g, reps_u32)
        .map_err(|e| AppError::Invalid(e.message().into()))?;
    let deadline = g
        .deadline
        .as_deref()
        .map(|d| date(d, "Plazo").map(|d| d.to_string()))
        .transpose()?;
    let res =
        s.db.batch(vec![
            query!(&s.db, EXERCISE_EXISTS, exercise)?,
            query!(
                &s.db,
                INSERT_GOAL,
                id,
                exercise,
                g.target_weight_g,
                reps,
                deadline,
                now_utc()
            )?,
            query!(&s.db, SELECT_GOAL, id)?,
        ])
        .await?;
    log_d1("POST /training/goals", &res);
    let created = res[1].meta()?.and_then(|m| m.changes).unwrap_or(0) > 0;
    let row = res[2].results::<GoalRow>()?.pop();
    match row {
        Some(row) => Ok((
            if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            Json(row.into()),
        )),
        None if one::<Count>(&res[0])?.v == 0 => Err(AppError::NotFound("Ejercicio no encontrado")),
        None => Err(AppError::Internal("meta sin escribir".into())),
    }
}

// ---------- DELETE /training/goals/{id} ----------

pub(crate) const ARCHIVE_SEALED_GOAL: &str =
    "UPDATE strength_goals SET archived = 1 WHERE id = ?1 AND achieved_at IS NOT NULL";
pub(crate) const DELETE_OPEN_GOAL: &str =
    "DELETE FROM strength_goals WHERE id = ?1 AND achieved_at IS NULL";

/// Una meta sellada se archiva (es un hecho del historial y su XP está pagado); una abierta se
/// borra (v1). Repetirlo da 204.
#[worker::send]
pub async fn remove_goal(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = parse_uuid(&id)?;
    let res =
        s.db.batch(vec![
            query!(&s.db, ARCHIVE_SEALED_GOAL, id)?,
            query!(&s.db, DELETE_OPEN_GOAL, id)?,
        ])
        .await?;
    log_d1("DELETE /training/goals/{id}", &res);
    Ok(StatusCode::NO_CONTENT)
}

// ---------- POST /training/body-metrics ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewMetric {
    id: String,
    kind: String,
    measured_on: String,
    value_milli: i64,
    note: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct MetricRow {
    id: String,
    kind: String,
    measured_on: String,
    value_milli: i64,
    note: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
pub struct MetricOut {
    id: String,
    kind: String,
    measured_on: String,
    value_milli: i64,
    note: Option<String>,
    unit: &'static str,
    created_at: String,
}

/// ?1 tipo · ?2 día
pub(crate) const METRIC_EXISTS: &str =
    "SELECT COUNT(*) AS v FROM body_metrics WHERE kind = ?1 AND measured_on = ?2";
/// ?1 id · ?2 tipo · ?3 día · ?4 valor · ?5 nota · ?6 instante. Medir dos veces el mismo día
/// corrige, no acumula (v1); la fila conserva su id.
pub(crate) const UPSERT_METRIC: &str = "INSERT INTO body_metrics \
     (id, kind, measured_on, value_milli, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
     ON CONFLICT (kind, measured_on) DO UPDATE SET value_milli = excluded.value_milli, \
     note = excluded.note";
const SELECT_METRIC: &str = "SELECT id, kind, measured_on, value_milli, note, created_at \
     FROM body_metrics WHERE kind = ?1 AND measured_on = ?2";

/// No paga XP, no hace racha y no desbloquea nada (v1).
#[worker::send]
pub async fn save_body_metric(
    State(s): State<AppState>,
    json: Result<Json<NewMetric>, JsonRejection>,
) -> Result<(StatusCode, Json<MetricOut>), AppError> {
    let m = body(json)?;
    let id = parse_uuid(&m.id)?;
    let kind = BodyMetricKind::parse(&m.kind)
        .ok_or_else(|| AppError::Invalid(format!("Medida desconocida: «{}»", m.kind)))?;
    let on = date(&m.measured_on, "Fecha de la medida")?.to_string();
    validate_body_metric(m.value_milli).map_err(|e| AppError::Invalid(e.message().into()))?;
    let res =
        s.db.batch(vec![
            query!(&s.db, METRIC_EXISTS, kind.as_str(), on)?,
            query!(
                &s.db,
                UPSERT_METRIC,
                id,
                kind.as_str(),
                on,
                m.value_milli,
                m.note,
                now_utc()
            )?,
            query!(&s.db, SELECT_METRIC, kind.as_str(), on)?,
        ])
        .await?;
    log_d1("POST /training/body-metrics", &res);
    let existed = one::<Count>(&res[0])?.v > 0;
    let r = one::<MetricRow>(&res[2])?;
    Ok((
        if existed {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        },
        Json(MetricOut {
            id: r.id,
            unit: kind.unit(),
            kind: r.kind,
            measured_on: r.measured_on,
            value_milli: r.value_milli,
            note: r.note,
            created_at: r.created_at,
        }),
    ))
}

// ---------- POST /training/catalog/calistenia ----------

#[derive(Serialize, Debug, PartialEq)]
pub struct CatalogOut {
    exercises_created: usize,
    exercises_existing: usize,
}

/// El catálogo del dominio en JSON, con los ids v5 de sus nombres.
pub(crate) fn catalog_json() -> String {
    json_text(&serde_json::Value::Array(
        CATALOG
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.id().to_string(),
                    "name": e.name,
                    "muscle_group": e.muscle_group,
                    "progresses_from_id": e.progresses_from_id().map(|u| u.to_string()),
                    "mastery_reps": e.mastery_reps,
                    "notes": e.notes,
                })
            })
            .collect(),
    ))
}

/// ?1 catálogo en JSON
pub(crate) const CATALOG_EXISTING: &str = "SELECT COUNT(*) AS v FROM exercises \
     WHERE id IN (SELECT json_extract(value, '$.id') FROM json_each(?1))";
/// ?1 catálogo en JSON · ?2 instante. Un ejercicio que ya existe conserva lo que tenga: solo se
/// rellena lo vacío y se desarchiva (v1).
pub(crate) const UPSERT_CATALOG: &str = "INSERT INTO exercises \
     (id, name, muscle_group, progresses_from_id, notes, mastery_reps, created_at) \
     SELECT json_extract(value, '$.id'), json_extract(value, '$.name'), \
     json_extract(value, '$.muscle_group'), json_extract(value, '$.progresses_from_id'), \
     json_extract(value, '$.notes'), json_extract(value, '$.mastery_reps'), ?2 \
     FROM json_each(?1) WHERE true ON CONFLICT (id) DO UPDATE SET archived = 0, \
     muscle_group = COALESCE(exercises.muscle_group, excluded.muscle_group), \
     progresses_from_id = COALESCE(exercises.progresses_from_id, excluded.progresses_from_id), \
     notes = COALESCE(exercises.notes, excluded.notes), \
     mastery_reps = COALESCE(exercises.mastery_reps, excluded.mastery_reps)";

/// Acción explícita del usuario, fuera de la cola (decisión 2). Idempotente por id: 201 si creó
/// alguno, 200 si ya estaban todos.
#[worker::send]
pub async fn install_catalog(
    State(s): State<AppState>,
) -> Result<(StatusCode, Json<CatalogOut>), AppError> {
    let rows = catalog_json();
    let res =
        s.db.batch(vec![
            query!(&s.db, CATALOG_EXISTING, rows)?,
            query!(&s.db, UPSERT_CATALOG, rows, now_utc())?,
        ])
        .await?;
    log_d1("POST /training/catalog/calistenia", &res);
    let existing = one::<Count>(&res[0])?.v as usize;
    Ok((
        // repetirlo no crea nada: 200, como repetir cualquier creación
        if existing < CATALOG.len() {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(CatalogOut {
            exercises_created: CATALOG.len() - existing,
            exercises_existing: existing,
        }),
    ))
}

#[cfg(test)]
mod tests {
    //! Las sentencias reales, contra SQLite (D1 es SQLite) con claves foráneas, como D1. Un `batch`
    //! se aplica como transacción. Los esperados salen de los tests de la v1 cuando los tiene.
    use super::*;
    use grimoire_domain::training::{TEMPLATES, goal_progress};
    use rusqlite::{Connection, params};

    const USER: &str = "00000000-0000-7000-8000-000000000001";
    const TODAY: &str = "2026-12-22";

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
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
        ))
        .unwrap();
        c
    }

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn exercise(c: &Connection, name: &str) -> String {
        let id = exercise_id(name).unwrap().to_string();
        c.execute(UPSERT_EXERCISE, params![id, name, None::<String>, "t"])
            .unwrap();
        id
    }

    fn set(ex: &str, reps: u32, kg: f64) -> Set {
        Set {
            exercise_id: ex.to_owned(),
            reps,
            weight_g: (kg * 1000.0).round() as i64,
            rpe: None,
        }
    }

    fn checked(id: &str, kind: Kind, on: &str, logged_on: &str, sets: Vec<Set>) -> Checked {
        Checked {
            id: id.to_owned(),
            kind,
            local_date: d(on),
            pay_day: training_day(d(logged_on), d(TODAY)),
            cardio_kind: None,
            habit_id: None,
            habit_mark_id: None,
            sets,
        }
    }

    fn count(c: &Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn xp(c: &Connection) -> i64 {
        count(c, "SELECT xp FROM users")
    }

    /// El handler de `POST /training/sessions` sin HTTP: mismas lecturas, mismo `plan_session` y
    /// mismas escrituras. Devuelve (201, XP pagado, logros) o (200, 0, []) si el id ya estaba.
    fn post(c: &mut Connection, s: &Checked) -> (u16, i64, Vec<&'static str>) {
        let ids = exercise_ids_json(&s.sets);
        if count(
            c,
            &format!(
                "SELECT COUNT(*) FROM training_sessions WHERE id = '{}'",
                s.id
            ),
        ) > 0
        {
            return (200, 0, vec![]);
        }
        let missing: Vec<String> = c
            .prepare(MISSING_EXERCISES)
            .unwrap()
            .query_map([&ids], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(missing.is_empty(), "ejercicio inexistente");
        let (monday, sunday) = week_bounds(s.local_date);
        let month = s.local_date.format("%Y-%m").to_string();
        let st = SessionState {
            user_xp: xp(c),
            day_paid: c
                .query_row(DAY_PAID, [s.pay_day.to_string()], |r| r.get::<_, i64>(0))
                .unwrap()
                != 0,
            open_goals: c
                .prepare(OPEN_GOALS)
                .unwrap()
                .query_map([&ids], |r| {
                    Ok(OpenGoal {
                        id: r.get(0)?,
                        exercise_id: r.get(1)?,
                        target_weight_g: r.get(2)?,
                        target_reps: r.get(3)?,
                    })
                })
                .unwrap()
                .map(Result::unwrap)
                .collect(),
            sessions: count(c, SESSIONS) as u32,
            month_dates: c
                .prepare(DATES_IN)
                .unwrap()
                .query_map([format!("{month}-01"), format!("{month}-31")], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap()
                .map(|x| d(&x.unwrap()))
                .collect(),
            week: c
                .prepare(KINDS_IN)
                .unwrap()
                .query_map([monday.to_string(), sunday.to_string()], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .unwrap()
                .map(|x| {
                    let (k, on) = x.unwrap();
                    (Kind::parse(&k).unwrap(), d(&on))
                })
                .collect(),
            sealed_goals: count(c, SEALED_GOALS) as u32,
            unlocked: c
                .prepare("SELECT key FROM achievements WHERE unlocked_at IS NOT NULL")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect(),
        };
        let plan = plan_session(&st, s);
        let now = "2026-12-22T15:00:00Z";
        let day_xp_id = Uuid::now_v7().to_string();
        let grants: Vec<serde_json::Value> = plan
            .seal
            .iter()
            .map(|g| serde_json::json!({ "goal": g, "xp": Uuid::now_v7().to_string() }))
            .collect();
        let mut xp_ids = vec![serde_json::json!(day_xp_id)];
        xp_ids.extend(grants.iter().map(|g| g["xp"].clone()));

        let t = c.transaction().unwrap();
        let created = t
            .execute(
                INSERT_SESSION,
                params![
                    s.id,
                    s.kind.as_str(),
                    s.local_date.to_string(),
                    None::<String>,
                    None::<i64>,
                    None::<String>,
                    None::<i64>,
                    None::<String>,
                    None::<String>,
                    None::<i64>,
                    s.habit_id,
                    s.habit_mark_id,
                    now
                ],
            )
            .unwrap();
        t.execute(INSERT_SETS, params![s.id, sets_json(&s.sets)])
            .unwrap();
        let mut paid: i64 = t
            .prepare(GRANT_DAY)
            .unwrap()
            .query_map(
                params![day_xp_id, s.pay_day.to_string(), plan.day_xp, now],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
            .map(Result::unwrap)
            .sum();
        t.execute(
            SEAL_GOALS,
            params![now, serde_json::json!(plan.seal).to_string()],
        )
        .unwrap();
        paid += t
            .prepare(GRANT_GOALS)
            .unwrap()
            .query_map(
                params![
                    serde_json::Value::Array(grants).to_string(),
                    STRENGTH_GOAL_XP,
                    now
                ],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
            .map(Result::unwrap)
            .sum::<i64>();
        t.execute(
            PAY_USER,
            params![serde_json::Value::Array(xp_ids).to_string(), USER],
        )
        .unwrap();
        if !plan.earned.is_empty() {
            let mut q = t.prepare(UNLOCK_ACHIEVEMENTS).unwrap();
            let _ = q
                .query_map(
                    params![now, serde_json::to_string(&plan.earned).unwrap()],
                    |r| r.get::<_, String>(0),
                )
                .unwrap()
                .count();
        }
        t.commit().unwrap();
        (if created > 0 { 201 } else { 200 }, paid, plan.earned)
    }

    fn uuid(n: u32) -> String {
        format!("0193f000-0000-7000-8000-{n:012x}")
    }

    fn delete(c: &Connection, id: &str) {
        c.execute("DELETE FROM training_sessions WHERE id = ?1", [id])
            .unwrap();
    }

    fn sets_of(c: &Connection, id: &str) -> i64 {
        c.query_row(
            "SELECT COUNT(*) FROM training_sets WHERE session_id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    }

    // ---------------------------------------------------------------- XP del día

    #[test]
    fn training_pays_once_a_day_no_matter_how_many_sessions() {
        // v1 `test_training_pays_once_a_day_no_matter_how_many_sessions`
        let mut c = db();
        let today = TODAY;
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(1), Kind::Strength, today, today, vec![])
            )
            .1,
            5
        );
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(2), Kind::Strength, today, today, vec![])
            )
            .1,
            0
        );
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(3), Kind::Cardio, today, today, vec![])
            )
            .1,
            0
        );
        assert_eq!(xp(&c), 5);
        assert_eq!(
            count(
                &c,
                "SELECT COUNT(*) FROM xp_log WHERE source = 'training_day'"
            ),
            1
        );
    }

    #[test]
    fn training_xp_cannot_be_farmed_by_deleting_and_reposting() {
        // v1 `test_training_xp_cannot_be_farmed_by_deleting_and_reposting`
        let mut c = db();
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(1), Kind::Strength, TODAY, TODAY, vec![])
            )
            .1,
            5
        );
        delete(&c, &uuid(1));
        assert_eq!(xp(&c), 5); // borrar no devuelve nada
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(2), Kind::Strength, TODAY, TODAY, vec![])
            )
            .1,
            0
        );
        assert_eq!(xp(&c), 5);
        assert_eq!(
            count(
                &c,
                "SELECT COUNT(*) FROM xp_log WHERE source = 'training_day'"
            ),
            1
        );
    }

    #[test]
    fn a_past_dated_session_still_pays_the_day() {
        // v1 `test_a_past_dated_session_still_pays_the_day`: hace 9 días, asentada hoy
        let mut c = db();
        let s = checked(&uuid(1), Kind::Hema, "2026-12-13", TODAY, vec![]);
        assert_eq!(post(&mut c, &s), (201, 5, vec!["first_session"]));
        assert_eq!(xp(&c), 5);
    }

    #[test]
    fn an_old_logged_on_pays_today() {
        // decisión 6: un acto de hace 5 días (fuera de la gracia) paga hoy; otro de hoy no repaga
        let mut c = db();
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(1), Kind::Hema, "2026-12-17", "2026-12-17", vec![])
            )
            .1,
            5
        );
        let day: String = c
            .query_row(
                "SELECT source_id FROM xp_log WHERE source = 'training_day'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(day, TODAY);
        assert_eq!(
            post(&mut c, &checked(&uuid(2), Kind::Hema, TODAY, TODAY, vec![])).1,
            0
        );
        // dentro de la gracia, el día del acto: anteayer paga aparte de hoy
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(3), Kind::Hema, "2026-12-20", "2026-12-20", vec![])
            )
            .1,
            5
        );
        assert_eq!(xp(&c), 10);
    }

    // ---------------------------------------------------------------- idempotencia

    #[test]
    fn retrying_a_session_does_not_duplicate_sets_or_xp() {
        let mut c = db();
        let ex = exercise(&c, "Press banca");
        let s = checked(
            &uuid(1),
            Kind::Strength,
            TODAY,
            TODAY,
            vec![set(&ex, 10, 72.5), set(&ex, 8, 77.5), set(&ex, 6, 82.5)],
        );
        assert_eq!(post(&mut c, &s).0, 201);
        assert_eq!(post(&mut c, &s), (200, 0, vec![]));
        assert_eq!(sets_of(&c, &uuid(1)), 3);
        assert_eq!(xp(&c), 5);
        // y aunque se repitieran las escrituras tal cual, la clave primaria y la guarda frenan
        let t = c.transaction().unwrap();
        assert_eq!(
            t.execute(INSERT_SETS, params![uuid(1), sets_json(&s.sets)])
                .unwrap(),
            0
        );
        t.commit().unwrap();
        // las series quedan en su orden, con el volumen de la v1 (1840 kg)
        let rows: Vec<(i64, i64, i64)> = c
            .prepare("SELECT position, reps, weight_g FROM training_sets ORDER BY position")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows, [(0, 10, 72_500), (1, 8, 77_500), (2, 6, 82_500)]);
        assert_eq!(volume_g(&s.sets), 1_840_000);
    }

    #[test]
    fn twenty_sets_go_in_one_statement() {
        let mut c = db();
        let ex = exercise(&c, "Sentadilla");
        let sets: Vec<Set> = (0..20).map(|i| set(&ex, 5, 60.0 + f64::from(i))).collect();
        post(
            &mut c,
            &checked(&uuid(1), Kind::Strength, TODAY, TODAY, sets),
        );
        assert_eq!(sets_of(&c, &uuid(1)), 20);
    }

    #[test]
    fn deleting_twice_is_fine_and_cascades_the_sets() {
        let mut c = db();
        let ex = exercise(&c, "Remo");
        post(
            &mut c,
            &checked(
                &uuid(1),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 5, 50.0)],
            ),
        );
        delete(&c, &uuid(1));
        delete(&c, &uuid(1));
        assert_eq!(sets_of(&c, &uuid(1)), 0);
        assert_eq!(count(&c, "SELECT COUNT(*) FROM training_sessions"), 0);
        // no toca `xp_log` (v1 `test_deleting_a_session_never_unmarks_the_rite`)
        assert_eq!(count(&c, "SELECT COUNT(*) FROM xp_log"), 1);
    }

    #[test]
    fn a_missing_exercise_is_reported() {
        let c = db();
        let known = exercise(&c, "Dominada");
        let ghost = exercise_id("Fantasma").unwrap().to_string();
        let ids = serde_json::json!([known, ghost]).to_string();
        let missing: Vec<String> = c
            .prepare(MISSING_EXERCISES)
            .unwrap()
            .query_map([ids], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(missing, [ghost]);
    }

    // ---------------------------------------------------------------- metas

    fn goal(c: &Connection, id: &str, ex: &str, kg: f64, reps: i64) {
        assert_eq!(
            c.execute(
                INSERT_GOAL,
                params![
                    id,
                    ex,
                    (kg * 1000.0).round() as i64,
                    reps,
                    None::<String>,
                    "t"
                ],
            )
            .unwrap(),
            1
        );
    }

    fn sealed(c: &Connection, id: &str) -> bool {
        c.query_row(
            "SELECT achieved_at IS NOT NULL FROM strength_goals WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn a_strength_goal_pays_a_flat_fifty_once() {
        // v1 `test_a_strength_goal_pays_a_flat_fifty` y `..._seals_once_and_cannot_be_recharged`
        let mut c = db();
        let ex = exercise(&c, "Sentadilla de meta");
        goal(&c, &uuid(100), &ex, 100.0, 1);
        let (_, paid, earned) = post(
            &mut c,
            &checked(
                &uuid(1),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 1, 120.0)],
            ),
        );
        assert_eq!(paid, 55);
        assert_eq!(earned, ["first_session", "first_strength_goal"]);
        assert!(sealed(&c, &uuid(100)));
        // segunda y tercera sesión con más peso: ni el día ni la meta repagan
        post(
            &mut c,
            &checked(
                &uuid(2),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 1, 95.0)],
            ),
        );
        post(
            &mut c,
            &checked(
                &uuid(3),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 3, 100.0)],
            ),
        );
        assert_eq!(xp(&c), 55);
        assert_eq!(
            count(
                &c,
                "SELECT COUNT(*) FROM xp_log WHERE source = 'strength_goal'"
            ),
            1
        );
    }

    #[test]
    fn only_a_set_of_this_session_seals_a_goal() {
        // fila 68: con 70 kg ya levantados, una serie de 10 kg no sella una meta de 50
        let mut c = db();
        let ex = exercise(&c, "Remo rebajado");
        post(
            &mut c,
            &checked(
                &uuid(1),
                Kind::Strength,
                "2026-12-20",
                TODAY,
                vec![set(&ex, 5, 70.0)],
            ),
        );
        goal(&c, &uuid(100), &ex, 50.0, 1);
        post(
            &mut c,
            &checked(
                &uuid(2),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 1, 10.0)],
            ),
        );
        assert!(!sealed(&c, &uuid(100)));
        post(
            &mut c,
            &checked(
                &uuid(3),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 1, 60.0)],
            ),
        );
        assert!(sealed(&c, &uuid(100)));
    }

    #[test]
    fn an_archived_or_deleted_goal_never_seals() {
        let mut c = db();
        let ex = exercise(&c, "Banca");
        goal(&c, &uuid(100), &ex, 50.0, 1);
        goal(&c, &uuid(101), &ex, 60.0, 1);
        // la abierta se borra; la sellada se archiva
        c.execute(DELETE_OPEN_GOAL, [uuid(100)]).unwrap();
        c.execute(ARCHIVE_SEALED_GOAL, [uuid(100)]).unwrap();
        assert_eq!(count(&c, "SELECT COUNT(*) FROM strength_goals"), 1);
        post(
            &mut c,
            &checked(
                &uuid(1),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&ex, 1, 70.0)],
            ),
        );
        assert!(sealed(&c, &uuid(101)));
        c.execute(DELETE_OPEN_GOAL, [uuid(101)]).unwrap();
        c.execute(ARCHIVE_SEALED_GOAL, [uuid(101)]).unwrap();
        let archived: i64 = c
            .query_row(
                "SELECT archived FROM strength_goals WHERE id = ?1",
                [uuid(101)],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(archived, 1);
        // y repetir el borrado no cambia nada
        c.execute(DELETE_OPEN_GOAL, [uuid(101)]).unwrap();
        assert_eq!(count(&c, "SELECT COUNT(*) FROM strength_goals"), 1);
    }

    #[test]
    fn a_goal_needs_its_exercise_and_is_idempotent() {
        let c = db();
        let ghost = exercise_id("Fantasma").unwrap().to_string();
        assert_eq!(
            c.execute(
                INSERT_GOAL,
                params![uuid(100), ghost, 0, 1, None::<String>, "t"]
            )
            .unwrap(),
            0
        );
        let ex = exercise(&c, "Dominadas limpias");
        goal(&c, &uuid(100), &ex, 0.0, 10);
        assert_eq!(
            c.execute(
                INSERT_GOAL,
                params![uuid(100), ex, 0, 10, None::<String>, "t"]
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn goal_progress_sql_matches_domain() {
        // v1 `test_a_bodyweight_goal_needs_a_real_set` y `test_goal_progress_is_per_exercise_and_derived`
        let mut c = db();
        let banca = exercise(&c, "Banca separada");
        let militar = exercise(&c, "Militar separado");
        let dom = exercise(&c, "Dominadas");
        goal(&c, &uuid(100), &banca, 200.0, 1);
        goal(&c, &uuid(101), &militar, 200.0, 1);
        goal(&c, &uuid(102), &dom, 0.0, 10);
        let sets = vec![
            set(&banca, 1, 90.0),
            set(&banca, 5, 80.0),
            set(&dom, 8, 0.0),
            set(&dom, 10, 0.0),
        ];
        post(
            &mut c,
            &checked(&uuid(1), Kind::Strength, TODAY, TODAY, sets.clone()),
        );
        let sql = |id: &str| -> (i64, i64) {
            c.query_row(SELECT_GOAL, [id], |r| Ok((r.get(8)?, r.get(9)?)))
                .unwrap()
        };
        let dom_goal = |ex, kg: f64, reps| Goal {
            exercise_id: ex,
            target_weight_g: (kg * 1000.0) as i64,
            target_reps: reps,
            sealed: false,
            archived: false,
        };
        for (id, ex, kg, reps) in [
            (uuid(100), &banca, 200.0, 1),
            (uuid(101), &militar, 200.0, 1),
            (uuid(102), &dom, 0.0, 10),
        ] {
            let (best, n) = goal_progress(&dom_goal(ex, kg, reps), &sets);
            assert_eq!(sql(&id), (best, i64::from(n)), "{id}");
        }
        assert_eq!(sql(&uuid(100)), (90_000, 2));
        assert_eq!(sql(&uuid(101)), (0, 0));
        // la de 0 kg × 10 se selló con la serie de 10, no con la de 8
        assert_eq!(sql(&uuid(102)), (0, 1));
        assert!(sealed(&c, &uuid(102)));
    }

    // ---------------------------------------------------------------- logros

    #[test]
    fn triathlete_unlocks_on_a_second_session_of_the_same_day() {
        // fila 70, comprobada en la v1: fuerza, cardio y HEMA el mismo día no daban `triathlete`
        let mut c = db();
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(1), Kind::Strength, TODAY, TODAY, vec![])
            )
            .2,
            ["first_session"]
        );
        assert!(
            post(
                &mut c,
                &checked(&uuid(2), Kind::Cardio, TODAY, TODAY, vec![])
            )
            .2
            .is_empty()
        );
        assert_eq!(
            post(&mut c, &checked(&uuid(3), Kind::Hema, TODAY, TODAY, vec![])).2,
            ["triathlete"]
        );
    }

    #[test]
    fn training_month_counts_distinct_days_of_the_session_month() {
        let mut c = db();
        for day in 1..=11 {
            let on = format!("2026-11-{day:02}");
            assert!(
                !post(&mut c, &checked(&uuid(day), Kind::Hema, &on, TODAY, vec![]))
                    .2
                    .contains(&"training_month")
            );
        }
        // otra sesión del 11 no suma día; el 12 sí
        assert!(
            post(
                &mut c,
                &checked(&uuid(50), Kind::Cardio, "2026-11-11", TODAY, vec![])
            )
            .2
            .is_empty()
        );
        assert_eq!(
            post(
                &mut c,
                &checked(&uuid(51), Kind::Hema, "2026-11-12", TODAY, vec![])
            )
            .2,
            ["training_month"]
        );
    }

    // ---------------------------------------------------------------- medidas

    #[test]
    fn measuring_twice_the_same_day_corrects_instead_of_stacking() {
        // v1 `test_measuring_twice_the_same_day_corrects_instead_of_stacking`
        let c = db();
        let up = |id: &str, v: i64| {
            c.execute(
                UPSERT_METRIC,
                params![id, "waist", "2026-11-12", v, None::<String>, "t"],
            )
            .unwrap();
        };
        up(&uuid(1), 84_000);
        up(&uuid(2), 82_000);
        let rows: Vec<(String, i64)> = c
            .prepare("SELECT id, value_milli FROM body_metrics")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows, [(uuid(1), 82_000)]);
        // y no paga nada (v1 `test_body_metrics_pay_nothing_at_all`)
        assert_eq!(count(&c, "SELECT COUNT(*) FROM xp_log"), 0);
    }

    // ---------------------------------------------------------------- catálogo y ejercicios

    #[test]
    fn calisthenics_catalog_installs_idempotently() {
        // v1 `test_calisthenics_catalog_installs_idempotently`
        let c = db();
        let mine = exercise(&c, "flexión");
        c.execute(
            "UPDATE exercises SET archived = 1, notes = 'mía' WHERE id = ?1",
            [&mine],
        )
        .unwrap();
        let rows = catalog_json();
        let existing = |c: &Connection| -> i64 {
            c.query_row(CATALOG_EXISTING, [&rows], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(existing(&c), 1);
        c.execute(UPSERT_CATALOG, params![rows, "t"]).unwrap();
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM exercises"),
            CATALOG.len() as i64
        );
        assert_eq!(existing(&c), CATALOG.len() as i64); // la segunda vez: 0 creados
        c.execute(UPSERT_CATALOG, params![rows, "t"]).unwrap();
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM exercises"),
            CATALOG.len() as i64
        );
        // el ejercicio propio del mismo nombre se desarchiva y conserva lo suyo; lo vacío se rellena
        let (name, archived, notes, mastery, parent): (String, i64, String, i64, String) = c
            .query_row(
                "SELECT name, archived, notes, mastery_reps, progresses_from_id FROM exercises WHERE id = ?1",
                [&mine],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(
            (name.as_str(), archived, notes.as_str(), mastery),
            ("flexión", 0, "mía", 15)
        );
        assert_eq!(
            parent,
            exercise_id("Flexión con rodillas apoyadas")
                .unwrap()
                .to_string()
        );
        // todas las plantillas tienen sus ejercicios
        for t in &TEMPLATES {
            for id in t.exercise_ids() {
                let n: i64 = c
                    .query_row(
                        "SELECT COUNT(*) FROM exercises WHERE id = ?1",
                        [id.to_string()],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "{}", t.name);
            }
        }
        // el catálogo no da XP
        assert_eq!(xp(&c), 0);
    }

    #[test]
    fn creating_an_exercise_is_idempotent_by_name() {
        // v1 `create_exercise`: reusa la fila, la desarchiva y le pone el grupo
        let c = db();
        let id = exercise(&c, "Press banca");
        c.execute("UPDATE exercises SET archived = 1 WHERE id = ?1", [&id])
            .unwrap();
        c.execute(UPSERT_EXERCISE, params![id, "press banca", "chest", "t"])
            .unwrap();
        let (name, group, archived): (String, String, i64) = c
            .query_row(
                "SELECT name, muscle_group, archived FROM exercises",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (name.as_str(), group.as_str(), archived),
            ("Press banca", "chest", 0)
        );
        // sin grupo no borra el que tenía
        c.execute(
            UPSERT_EXERCISE,
            params![id, "Press banca", None::<String>, "t"],
        )
        .unwrap();
        assert_eq!(
            count(
                &c,
                "SELECT COUNT(*) FROM exercises WHERE muscle_group = 'chest'"
            ),
            1
        );
    }

    #[test]
    fn the_exercise_id_must_be_the_v5_of_its_name() {
        let id = exercise_id("Press Banca").unwrap().to_string();
        assert_eq!(
            check_exercise(&id, " Press Banca ").unwrap(),
            (id.clone(), "Press Banca".to_owned())
        );
        assert!(matches!(
            check_exercise(&id, "Press militar"),
            Err(AppError::Invalid(_))
        ));
        assert!(matches!(
            check_exercise(&uuid(1), "Press Banca"),
            Err(AppError::Invalid(_))
        ));
        assert!(matches!(
            check_exercise(&id, "  "),
            Err(AppError::Invalid(_))
        ));
    }

    // ---------------------------------------------------------------- validación del cuerpo

    fn body_of(json: serde_json::Value) -> NewSession {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn session_bodies_are_checked_by_the_domain() {
        let ok = serde_json::json!({
            "id": uuid(1), "kind": "cardio", "local_date": TODAY, "logged_on": TODAY,
            "cardio_kind": "run", "distance_m": 5000, "duration_s": 1800,
        });
        assert!(check_session(&body_of(ok.clone()), d(TODAY)).is_ok());
        let bad = |patch: serde_json::Value| {
            let mut b = ok.clone();
            for (k, v) in patch.as_object().unwrap() {
                b[k] = v.clone();
            }
            check_session(&body_of(b), d(TODAY)).is_err()
        };
        assert!(bad(serde_json::json!({ "local_date": "2026-12-23" }))); // fila 71
        assert!(bad(serde_json::json!({ "kind": "strength" }))); // distancia fuera de cardio
        assert!(bad(serde_json::json!({ "kind": "yoga" })));
        assert!(bad(serde_json::json!({ "cardio_kind": "swim" })));
        assert!(bad(serde_json::json!({ "logged_on": "ayer" })));
        assert!(bad(serde_json::json!({ "intensity": 4 })));
        assert!(bad(serde_json::json!({ "habit_mark_id": uuid(9) }))); // marca sin hábito
        assert!(bad(
            serde_json::json!({ "kind": "strength", "distance_m": null, "cardio_kind": null,
            "sets": [{ "exercise_id": uuid(5), "reps": -1, "weight_g": 0 }] })
        ));
        assert!(
            serde_json::from_value::<NewSession>(serde_json::json!({
                "id": uuid(1), "kind": "hema", "local_date": TODAY, "logged_on": TODAY, "extra": 1
            }))
            .is_err()
        );
    }

    // ---------------------------------------------------------------- planes de consulta

    fn plan_of(c: &Connection, sql: &str) -> String {
        let mut q = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let params: Vec<String> = (0..q.parameter_count()).map(|_| "[]".to_owned()).collect();
        q.query_map(rusqlite::params_from_iter(params), |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .map(Result::unwrap)
        .collect::<Vec<_>>()
        .join(" | ")
    }

    #[test]
    fn writes_and_their_reads_go_by_index() {
        let c = db();
        let plans = [
            ("DAY_PAID", plan_of(&c, DAY_PAID)),
            ("GRANT_DAY", plan_of(&c, GRANT_DAY)),
            ("OPEN_GOALS", plan_of(&c, OPEN_GOALS)),
            ("DATES_IN", plan_of(&c, DATES_IN)),
            ("KINDS_IN", plan_of(&c, KINDS_IN)),
            ("SELECT_GOAL", plan_of(&c, SELECT_GOAL)),
            ("SELECT_SETS", plan_of(&c, SELECT_SETS)),
            ("METRIC_EXISTS", plan_of(&c, METRIC_EXISTS)),
            ("GRANT_GOALS", plan_of(&c, GRANT_GOALS)),
            ("MISSING_EXERCISES", plan_of(&c, MISSING_EXERCISES)),
            ("INSERT_SETS", plan_of(&c, INSERT_SETS)),
            ("SEAL_GOALS", plan_of(&c, SEAL_GOALS)),
            ("PAY_USER", plan_of(&c, PAY_USER)),
            ("SESSION_EXISTS", plan_of(&c, SESSION_EXISTS)),
            ("CATALOG_EXISTING", plan_of(&c, CATALOG_EXISTING)),
            ("UPSERT_CATALOG", plan_of(&c, UPSERT_CATALOG)),
            ("ARCHIVE_SEALED_GOAL", plan_of(&c, ARCHIVE_SEALED_GOAL)),
            ("DELETE_OPEN_GOAL", plan_of(&c, DELETE_OPEN_GOAL)),
            (
                "DELETE session",
                plan_of(&c, "DELETE FROM training_sessions WHERE id = ?1"),
            ),
        ];
        for (name, plan) in &plans {
            println!("{name}: {plan}");
            for table in [
                "training_sets",
                "training_sessions",
                "xp_log",
                "strength_goals",
                "body_metrics",
            ] {
                assert!(
                    !plan.contains(&format!("SCAN {table}")),
                    "{name} recorre {table}: {plan}"
                );
            }
        }
    }
}
