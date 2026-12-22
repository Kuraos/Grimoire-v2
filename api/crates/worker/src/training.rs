//! Entrenamiento: escrituras (docs/tasks/fase-5-entrenamiento.md, 5.7.3). Las lecturas llegan en
//! la 5.7.4. Las reglas están en `grimoire_domain::training`; aquí solo se lee, se decide con el
//! dominio y se escribe en un `batch` (una transacción).
//!
//! Todo pasa por la cola sin conexión (decisión 8) salvo instalar el catálogo: crear repite el id
//! con 200 sin efecto y borrar da 204 aunque no exista. La marca del hábito no se hace aquí: el
//! cliente la encola aparte (decisión 5).

use std::collections::{BTreeSet, HashMap, HashSet};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::NaiveDate;
use grimoire_domain::achievements::{
    StrengthGoalFacts, TrainingFacts, earned_on_strength_goal, earned_on_training_session,
};
use grimoire_domain::reviews::week_bounds;
use grimoire_domain::training::{
    BodyMetricKind, CATALOG, CardioKind, DaySets, Goal, HintExercise, HintSet, InvalidSession,
    Kind, STRENGTH_GOAL_XP, SessionFields, Set, VolumeRow, available_templates, best_month_days,
    best_week_kinds, body_trend, epley_g, exercise_id, exercise_points, goal_reached,
    hint_window_start, low_confidence, muscle_group, pace_s_per_km, progression_hints, session_xp,
    validate_body_metric, validate_goal, validate_session, volume_g, weekly_volume,
};
use grimoire_domain::xp::{award_xp, pay_day};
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
    /// La marca encolada aparte (decisión 5) existe: `LEFT JOIN` lógico con `habit_logs`.
    habit_marked: i64,
}

#[derive(Deserialize)]
pub(crate) struct SetRow {
    session_id: String,
    position: i64,
    exercise_id: String,
    reps: i64,
    weight_g: i64,
    rpe: Option<i64>,
}

#[derive(Serialize, Debug, PartialEq, Clone)]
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
#[derive(Serialize, Debug, PartialEq, Clone)]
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
    habit_marked: bool,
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
        habit_marked: s.habit_marked != 0,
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
    /// Día al que se le paga el XP (`xp::pay_day`).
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
        pay_day: pay_day(logged_on, today),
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
/// Las columnas de una sesión, con si su marca de hábito existe. `$where` va tras `FROM … s`.
macro_rules! session_select {
    ($where:literal) => {
        concat!(
            "SELECT s.id, s.kind, s.local_date, s.name, s.duration_s, s.notes, s.intensity, \
             s.techniques, s.cardio_kind, s.distance_m, s.habit_id, s.habit_mark_id, s.created_at, \
             EXISTS (SELECT 1 FROM habit_logs h WHERE h.id = s.habit_mark_id) AS habit_marked \
             FROM training_sessions s ",
            $where
        )
    };
}
pub(crate) const SELECT_SESSION: &str = session_select!("WHERE s.id = ?1");
pub(crate) const SELECT_SETS: &str = "SELECT session_id, position, exercise_id, reps, weight_g, \
     rpe FROM training_sets WHERE session_id = ?1 ORDER BY position";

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
    qualifying_sets: Option<i64>,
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
    /// Solo en las metas de 0 kg, lo único que la UI muestra («N series de 10+ reps»); en las demás
    /// `null`, para no contarlas en cada lectura.
    qualifying_sets: Option<i64>,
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
/// ?1 id. El progreso es `goal_progress` en SQL, para no traer las series: el mejor peso baja por
/// `training_sets_exercise_weight` y se detiene en la primera serie con reps suficientes; el conteo,
/// solo en las metas de 0 kg. Lo prueba `goal_progress_sql_matches_domain`.
macro_rules! goal_select {
    ($where:literal) => {
        concat!(
            "SELECT g.id, g.exercise_id, g.target_weight_g, \
             g.target_reps, g.deadline, g.achieved_at, g.archived, g.created_at, \
             COALESCE((SELECT s.weight_g FROM training_sets s \
              WHERE s.exercise_id = g.exercise_id AND s.reps >= g.target_reps \
              ORDER BY s.weight_g DESC LIMIT 1), 0) AS best_weight_g, \
             CASE WHEN g.target_weight_g = 0 THEN (SELECT COUNT(*) FROM training_sets s \
              WHERE s.exercise_id = g.exercise_id AND s.reps >= g.target_reps) END \
              AS qualifying_sets \
             FROM strength_goals g ",
            $where
        )
    };
}
pub(crate) const SELECT_GOAL: &str = goal_select!("WHERE g.id = ?1");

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

// ---------- lecturas (5.7.4, decisión 7) ----------

/// Sesiones de la bitácora en `GET /training` y por página.
const RECENT_SESSIONS: usize = 8;
const SESSIONS_PAGE: usize = 50;
/// Semanas del volumen, días de los ejercicios destacados y cuántos (v1: `stats?weeks=10`, las
/// 6 fichas de la curva).
const VOLUME_WEEKS: u32 = 10;
const FEATURED_DAYS: i64 = 90;
const FEATURED: usize = 6;
/// Días de la curva de un ejercicio y medidas de la serie corporal (v1).
const CURVE_DAYS: usize = 40;
const METRIC_POINTS: usize = 90;

/// ?1 día y ?2 id del cursor, sin incluirlo · ?3 cuántas. Orden `(local_date DESC, id DESC)`:
/// estable con dos sesiones el mismo día (ids UUID v7). Va por `training_sessions_date`.
const SESSIONS_BEFORE: &str = session_select!(
    "WHERE (s.local_date, s.id) < (?1, ?2) ORDER BY s.local_date DESC, s.id DESC LIMIT ?3"
);
/// Las series de esas mismas sesiones (por la clave primaria de `training_sets`).
const SETS_BEFORE: &str = "SELECT session_id, position, exercise_id, reps, weight_g, rpe \
     FROM training_sets WHERE session_id IN (SELECT id FROM training_sessions \
     WHERE (local_date, id) < (?1, ?2) ORDER BY local_date DESC, id DESC LIMIT ?3) \
     ORDER BY session_id, position";
/// El cursor de la primera página: después de cualquier fecha posible.
const TOP: (&str, &str) = ("9999-12-31", "");

const EXERCISES: &str = "SELECT id, name, muscle_group, archived, progresses_from_id, notes, \
     mastery_reps, created_at FROM exercises ORDER BY name";
const GOALS: &str = goal_select!("WHERE g.archived = 0 ORDER BY g.id");
/// ?1 lunes · ?2 domingo
const WEEK: &str = "SELECT COUNT(*) AS sessions, COUNT(DISTINCT local_date) AS days \
     FROM training_sessions WHERE local_date BETWEEN ?1 AND ?2";
/// ?1 primer lunes · ?2 hoy. Volumen por día y grupo; las semanas las arma `weekly_volume`.
pub(crate) const VOLUME: &str = "SELECT s.local_date, e.muscle_group, \
     SUM(t.reps * t.weight_g) AS volume_g FROM training_sessions s \
     CROSS JOIN training_sets t ON t.session_id = s.id JOIN exercises e ON e.id = t.exercise_id \
     WHERE s.local_date BETWEEN ?1 AND ?2 GROUP BY s.local_date, e.muscle_group";
/// ?1 primer día · ?2 cuántos. Los ejercicios con más series en los últimos 90 días.
/// `CROSS JOIN` fija el orden (SQLite lo respeta): sin estadísticas, el planificador empezaba por
/// `training_sets` para agrupar y las recorría todas.
pub(crate) const FEATURED_EXERCISES: &str = "SELECT t.exercise_id, COUNT(*) AS sets \
     FROM training_sessions s CROSS JOIN training_sets t ON t.session_id = s.id \
     WHERE s.local_date >= ?1 GROUP BY t.exercise_id ORDER BY sets DESC, t.exercise_id LIMIT ?2";
/// El hábito de la última sesión de cada modalidad que eligió uno (v1: `suggested_habit`), por el
/// índice parcial `training_sessions_habit`.
pub(crate) const SUGGESTED: &str = "SELECT \
     (SELECT habit_id FROM training_sessions WHERE kind = 'strength' AND habit_id IS NOT NULL \
      ORDER BY local_date DESC, id DESC LIMIT 1) AS strength, \
     (SELECT habit_id FROM training_sessions WHERE kind = 'hema' AND habit_id IS NOT NULL \
      ORDER BY local_date DESC, id DESC LIMIT 1) AS hema, \
     (SELECT habit_id FROM training_sessions WHERE kind = 'cardio' AND habit_id IS NOT NULL \
      ORDER BY local_date DESC, id DESC LIMIT 1) AS cardio";
/// ?1 `hint_window_start(hoy)`. Lo que necesita `progression_hints` sin leer el historial entero:
/// de cada candidato (sin archivar, con dominio y con un sucesor sin archivar), las series de sus 2
/// últimas sesiones dentro de la ventana de 90 días (fila 77). Parte de las sesiones de la ventana
/// (`CROSS JOIN` fija el orden) en vez de todas las series de cada candidato; al final, `+` quita
/// el índice de `exercise_id` para que las series de cada sesión salgan por su clave primaria.
pub(crate) const HINT_SETS: &str = "WITH cand AS (SELECT DISTINCT p.id FROM exercises c \
     JOIN exercises p ON p.id = c.progresses_from_id \
     WHERE c.archived = 0 AND p.archived = 0 AND p.mastery_reps > 0), \
     last AS (SELECT exercise_id, session_id, local_date FROM (SELECT t.exercise_id, t.session_id, \
     s.local_date, ROW_NUMBER() OVER (PARTITION BY t.exercise_id \
     ORDER BY s.local_date DESC, t.session_id DESC) AS rn \
     FROM training_sessions s CROSS JOIN training_sets t ON t.session_id = s.id \
     WHERE s.local_date >= ?1 AND t.exercise_id IN (SELECT id FROM cand) \
     GROUP BY t.exercise_id, t.session_id) \
     WHERE rn <= 2) \
     SELECT l.exercise_id, l.session_id, l.local_date, t.reps FROM last l \
     CROSS JOIN training_sets t ON t.session_id = l.session_id AND +t.exercise_id = l.exercise_id";
/// Los sucesores que ya tienen alguna serie: esconden la pista de su antecesor.
pub(crate) const TRAINED_SUCCESSORS: &str = "SELECT c.id FROM exercises c \
     WHERE c.progresses_from_id IS NOT NULL \
     AND EXISTS (SELECT 1 FROM training_sets t WHERE t.exercise_id = c.id)";

#[derive(Deserialize)]
struct WeekRow {
    sessions: u32,
    days: u32,
}

#[derive(Deserialize)]
pub(crate) struct VolumeSqlRow {
    pub local_date: String,
    pub muscle_group: Option<String>,
    pub volume_g: i64,
}

#[derive(Deserialize, Serialize)]
pub struct FeaturedRow {
    exercise_id: String,
    sets: u32,
}

#[derive(Deserialize, Serialize)]
pub struct Suggested {
    strength: Option<String>,
    hema: Option<String>,
    cardio: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct HintSetRow {
    pub exercise_id: String,
    pub session_id: String,
    pub local_date: String,
    pub reps: i64,
}

#[derive(Deserialize)]
pub(crate) struct IdRow {
    pub id: String,
}

#[derive(Serialize)]
pub struct Rubric {
    /// La última sesión de hoy, si la hay.
    today: Option<SessionOut>,
    sessions_this_week: u32,
    days_this_week: u32,
    volume_this_week_g: i64,
}

#[derive(Serialize)]
pub struct TemplateOut {
    name: &'static str,
    notes: &'static str,
    /// (ejercicio, series, repeticiones objetivo)
    items: Vec<(String, u32, u32)>,
}

#[derive(Serialize)]
pub struct HintOut {
    exercise_id: String,
    next_exercise_ids: Vec<String>,
    mastery_reps: u32,
    sessions_ok: usize,
}

#[derive(Serialize)]
pub struct VolumeWeekOut {
    week_start: String,
    groups: Vec<(Option<String>, i64)>,
}

#[derive(Serialize)]
pub struct TrainingOut {
    rubric: Rubric,
    sessions: Vec<SessionOut>,
    /// Para `GET /training/sessions?cursor=`: la bitácora sigue tras las 8.
    next_cursor: Option<String>,
    exercises: Vec<ExerciseRow>,
    goals: Vec<GoalOut>,
    templates: Vec<TemplateOut>,
    hints: Vec<HintOut>,
    volume: Vec<VolumeWeekOut>,
    featured: Vec<FeaturedRow>,
    suggested_habit: Suggested,
}

/// Agrupa las series por sesión y arma cada una; corta en `n` y devuelve el cursor si había más.
fn sessions_page(
    rows: Vec<SessionRow>,
    sets: Vec<SetRow>,
    n: usize,
) -> (Vec<SessionOut>, Option<String>) {
    let more = rows.len() > n;
    let mut by: HashMap<String, Vec<SetRow>> = HashMap::new();
    for s in sets {
        by.entry(s.session_id.clone()).or_default().push(s);
    }
    let out: Vec<SessionOut> = rows
        .into_iter()
        .take(n)
        .map(|r| {
            let sets = by.remove(&r.id).unwrap_or_default();
            session_out(r, sets)
        })
        .collect();
    let cursor = more
        .then(|| out.last())
        .flatten()
        .map(|s| format!("{},{}", s.local_date, s.id));
    (out, cursor)
}

pub(crate) fn hints_of(
    exercises: &[ExerciseRow],
    sets: &[HintSetRow],
    trained: &[IdRow],
) -> Result<Vec<HintOut>, AppError> {
    let active: Vec<HintExercise> = exercises
        .iter()
        .filter(|e| e.archived == 0)
        .map(|e| HintExercise {
            id: &e.id,
            progresses_from: e.progresses_from_id.as_deref(),
            mastery_reps: e.mastery_reps.and_then(|m| u32::try_from(m).ok()),
        })
        .collect();
    let epoch = NaiveDate::MIN;
    let mut hint_sets = sets
        .iter()
        .map(|s| {
            Ok(HintSet {
                exercise_id: &s.exercise_id,
                session_id: &s.session_id,
                local_date: date(&s.local_date, "local_date")?,
                reps: u32::try_from(s.reps).unwrap_or(0),
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    // un sucesor entrenado basta con que aparezca: la fecha y las reps no cuentan
    hint_sets.extend(trained.iter().map(|t| HintSet {
        exercise_id: &t.id,
        session_id: "",
        local_date: epoch,
        reps: 0,
    }));
    Ok(progression_hints(&active, &hint_sets)
        .into_iter()
        .map(|h| HintOut {
            exercise_id: h.exercise_id.to_owned(),
            next_exercise_ids: h
                .next_exercise_ids
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            mastery_reps: h.mastery_reps,
            sessions_ok: h.sessions_ok,
        })
        .collect())
}

pub(crate) fn templates_of(exercises: &[ExerciseRow]) -> Vec<TemplateOut> {
    let active: HashSet<String> = exercises
        .iter()
        .filter(|e| e.archived == 0)
        .map(|e| e.id.clone())
        .collect();
    available_templates(&active)
        .into_iter()
        .map(|t| TemplateOut {
            name: t.name,
            notes: t.notes,
            items: t
                .items
                .iter()
                .map(|(name, sets, reps)| {
                    let id = exercise_id(name).map(|u| u.to_string()).unwrap_or_default();
                    (id, *sets, *reps)
                })
                .collect(),
        })
        .collect()
}

pub(crate) fn volume_of(
    rows: &[VolumeSqlRow],
    today: NaiveDate,
) -> Result<Vec<VolumeWeekOut>, AppError> {
    let rows = rows
        .iter()
        .map(|r| {
            Ok(VolumeRow {
                local_date: date(&r.local_date, "local_date")?,
                muscle_group: r.muscle_group.as_deref(),
                volume_g: r.volume_g,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(weekly_volume(&rows, today, VOLUME_WEEKS)
        .into_iter()
        .map(|w| VolumeWeekOut {
            week_start: w.week_start.to_string(),
            groups: w
                .groups
                .into_iter()
                .map(|(g, v)| (g.map(str::to_owned), v))
                .collect(),
        })
        .collect())
}

/// Todo lo que pinta la palestra al abrir, en un `batch` (v1: once peticiones).
#[worker::send]
pub async fn overview(State(s): State<AppState>) -> Result<Json<TrainingOut>, AppError> {
    let today = today(&s.tz)?;
    let (monday, sunday) = week_bounds(today);
    let first_monday = monday - chrono::Duration::weeks(i64::from(VOLUME_WEEKS) - 1);
    let featured_from = today - chrono::Duration::days(FEATURED_DAYS - 1);
    let n = (RECENT_SESSIONS + 1) as f64;
    let res =
        s.db.batch(vec![
            query!(&s.db, SESSIONS_BEFORE, TOP.0, TOP.1, n)?,
            query!(&s.db, SETS_BEFORE, TOP.0, TOP.1, n)?,
            s.db.prepare(EXERCISES),
            s.db.prepare(GOALS),
            query!(&s.db, WEEK, monday.to_string(), sunday.to_string())?,
            query!(&s.db, VOLUME, first_monday.to_string(), today.to_string())?,
            query!(
                &s.db,
                FEATURED_EXERCISES,
                featured_from.to_string(),
                FEATURED as f64
            )?,
            s.db.prepare(SUGGESTED),
            query!(&s.db, HINT_SETS, hint_window_start(today).to_string())?,
            s.db.prepare(TRAINED_SUCCESSORS),
        ])
        .await?;
    log_d1("GET /training", &res);
    let (sessions, next_cursor) =
        sessions_page(res[0].results()?, res[1].results()?, RECENT_SESSIONS);
    let exercises: Vec<ExerciseRow> = res[2].results()?;
    let week = one::<WeekRow>(&res[4])?;
    let volume = volume_of(&res[5].results::<VolumeSqlRow>()?, today)?;
    // sin fechas futuras (fila 71), la primera de la bitácora es la última de hoy si la hay
    let today_str = today.to_string();
    let rubric_today = sessions
        .first()
        .filter(|x| x.local_date == today_str)
        .cloned();
    let hints = hints_of(
        &exercises,
        &res[8].results::<HintSetRow>()?,
        &res[9].results::<IdRow>()?,
    )?;
    let templates = templates_of(&exercises);
    // `weekly_volume` acaba en la semana de hoy
    let volume_this_week_g = volume
        .last()
        .map(|w| w.groups.iter().map(|(_, v)| v).sum())
        .unwrap_or(0);
    Ok(Json(TrainingOut {
        rubric: Rubric {
            today: rubric_today,
            sessions_this_week: week.sessions,
            days_this_week: week.days,
            volume_this_week_g,
        },
        sessions,
        next_cursor,
        exercises,
        goals: res[3]
            .results::<GoalRow>()?
            .into_iter()
            .map(GoalOut::from)
            .collect(),
        templates,
        hints,
        volume,
        featured: res[6].results()?,
        suggested_habit: one(&res[7])?,
    }))
}

#[derive(Deserialize)]
pub struct PageQuery {
    /// `next_cursor` de la página anterior (o de `GET /training`): `día,id`.
    cursor: Option<String>,
}

#[derive(Serialize)]
pub struct SessionsPage {
    sessions: Vec<SessionOut>,
    next_cursor: Option<String>,
}

fn parse_cursor(raw: Option<&str>) -> Result<(String, String), AppError> {
    match raw {
        None => Ok((TOP.0.to_owned(), TOP.1.to_owned())),
        Some(c) => {
            let (day, id) = c
                .split_once(',')
                .ok_or_else(|| AppError::Invalid("Cursor inválido".into()))?;
            Ok((date(day, "Fecha del cursor")?.to_string(), parse_uuid(id)?))
        }
    }
}

/// La bitácora completa, de la más reciente a la más antigua, de 50 en 50.
#[worker::send]
pub async fn sessions(
    State(s): State<AppState>,
    Query(q): Query<PageQuery>,
) -> Result<Json<SessionsPage>, AppError> {
    let (day, id) = parse_cursor(q.cursor.as_deref())?;
    let n = (SESSIONS_PAGE + 1) as f64;
    let res =
        s.db.batch(vec![
            query!(&s.db, SESSIONS_BEFORE, day, id, n)?,
            query!(&s.db, SETS_BEFORE, day, id, n)?,
        ])
        .await?;
    log_d1("GET /training/sessions", &res);
    let (sessions, next_cursor) =
        sessions_page(res[0].results()?, res[1].results()?, SESSIONS_PAGE);
    Ok(Json(SessionsPage {
        sessions,
        next_cursor,
    }))
}

/// ?1 ejercicio. Todas sus series con su día, en orden.
// ponytail: lee todas las series del ejercicio (cientos con años de historial, ~2 filas leídas
// por serie); si un ejercicio pasa de unas 2 000, acotar con el récord previo en SQL
pub(crate) const EXERCISE_SETS: &str = "SELECT s.local_date, t.reps, t.weight_g \
     FROM training_sets t JOIN training_sessions s ON s.id = t.session_id \
     WHERE t.exercise_id = ?1 ORDER BY s.local_date";

#[derive(Deserialize)]
pub(crate) struct DaySetRow {
    pub local_date: String,
    pub reps: i64,
    pub weight_g: i64,
}

#[derive(Serialize)]
pub struct PointOut {
    local_date: String,
    top_weight_g: i64,
    est_1rm_g: i64,
    reps_at_top: u32,
    low_confidence: bool,
    is_record: bool,
}

#[derive(Serialize)]
pub struct ProgressOut {
    exercise_id: String,
    points: Vec<PointOut>,
}

pub(crate) fn points_of(rows: &[DaySetRow]) -> Result<Vec<PointOut>, AppError> {
    let mut days: Vec<DaySets> = Vec::new();
    for r in rows {
        let d = date(&r.local_date, "local_date")?;
        let set = (u32::try_from(r.reps).unwrap_or(0), r.weight_g);
        match days.last_mut() {
            Some(last) if last.local_date == d => last.sets.push(set),
            _ => days.push(DaySets {
                local_date: d,
                sets: vec![set],
            }),
        }
    }
    Ok(exercise_points(&days, 0, CURVE_DAYS)
        .into_iter()
        .map(|p| PointOut {
            local_date: p.local_date.to_string(),
            top_weight_g: p.top_weight_g,
            est_1rm_g: p.est_1rm_g,
            reps_at_top: p.reps_at_top,
            low_confidence: p.low_confidence,
            is_record: p.is_record,
        })
        .collect())
}

/// La curva de un ejercicio: sus 40 últimos días con series, el récord contra todo su historial
/// (fila 69).
#[worker::send]
pub async fn exercise_progress(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProgressOut>, AppError> {
    let id = parse_uuid(&id)?;
    let res =
        s.db.batch(vec![
            query!(&s.db, EXERCISE_EXISTS, id)?,
            query!(&s.db, EXERCISE_SETS, id)?,
        ])
        .await?;
    log_d1("GET /training/exercises/{id}/progress", &res);
    if one::<Count>(&res[0])?.v == 0 {
        return Err(AppError::NotFound("Ejercicio no encontrado"));
    }
    Ok(Json(ProgressOut {
        points: points_of(&res[1].results()?)?,
        exercise_id: id,
    }))
}

#[derive(Deserialize)]
pub struct MetricQuery {
    kind: Option<String>,
}

/// ?1 tipo · ?2 cuántas. Las más recientes, por `UNIQUE (kind, measured_on)`.
pub(crate) const METRIC_SERIES: &str = "SELECT measured_on, value_milli FROM body_metrics \
     WHERE kind = ?1 ORDER BY measured_on DESC LIMIT ?2";
pub(crate) const METRIC_COUNT: &str = "SELECT COUNT(*) AS v FROM body_metrics WHERE kind = ?1";

#[derive(Deserialize)]
pub(crate) struct MetricPointRow {
    pub measured_on: String,
    pub value_milli: i64,
}

#[derive(Serialize)]
pub struct MetricPointOut {
    measured_on: String,
    value_milli: i64,
    trend_milli: i64,
}

#[derive(Serialize)]
pub struct MetricSeries {
    kind: &'static str,
    unit: &'static str,
    /// Medidas anotadas de este tipo, todas.
    count: u32,
    points: Vec<MetricPointOut>,
}

pub(crate) fn metric_points(mut rows: Vec<MetricPointRow>) -> Vec<MetricPointOut> {
    rows.reverse(); // llegan de la más nueva a la más vieja
    let trend = body_trend(&rows.iter().map(|r| r.value_milli).collect::<Vec<_>>());
    rows.into_iter()
        .zip(trend)
        .map(|(r, t)| MetricPointOut {
            measured_on: r.measured_on,
            value_milli: r.value_milli,
            trend_milli: t,
        })
        .collect()
}

/// La serie de un tipo (90 medidas, en orden de fecha) con su media móvil de 4. La última medida
/// es el último punto. Sin `kind`, el peso (v1).
#[worker::send]
pub async fn body_metric_series(
    State(s): State<AppState>,
    Query(q): Query<MetricQuery>,
) -> Result<Json<MetricSeries>, AppError> {
    let raw = q.kind.as_deref().unwrap_or("weight");
    let kind = BodyMetricKind::parse(raw)
        .ok_or_else(|| AppError::Invalid(format!("Medida desconocida: «{raw}»")))?;
    let res =
        s.db.batch(vec![
            query!(&s.db, METRIC_SERIES, kind.as_str(), METRIC_POINTS as f64)?,
            query!(&s.db, METRIC_COUNT, kind.as_str())?,
        ])
        .await?;
    log_d1("GET /training/body-metrics", &res);
    Ok(Json(MetricSeries {
        kind: kind.as_str(),
        unit: kind.unit(),
        count: one::<Count>(&res[1])?.v,
        points: metric_points(res[0].results()?),
    }))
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
            include_str!("../../../migrations/0013_training_indexes.sql"),
            include_str!("../../../migrations/0014_ledger.sql"),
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
            pay_day: pay_day(d(logged_on), d(TODAY)),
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
        let sql = |id: &str| -> (i64, Option<i64>) {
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
            // el conteo solo viaja en las metas de 0 kg
            let n = (kg == 0.0).then_some(i64::from(n));
            assert_eq!(sql(&id), (best, n), "{id}");
        }
        assert_eq!(sql(&uuid(100)), (90_000, None));
        assert_eq!(sql(&uuid(101)), (0, None));
        // la de 0 kg × 10 se selló con la serie de 10, no con la de 8
        assert_eq!(sql(&uuid(102)), (0, Some(1)));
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

    // ---------------------------------------------------------------- lecturas (5.7.4)

    fn session_rows(
        c: &Connection,
        cursor: (&str, &str),
        n: i64,
    ) -> (Vec<SessionRow>, Vec<SetRow>) {
        let rows = c
            .prepare(SESSIONS_BEFORE)
            .unwrap()
            .query_map(params![cursor.0, cursor.1, n], |r| {
                Ok(SessionRow {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    local_date: r.get(2)?,
                    name: r.get(3)?,
                    duration_s: r.get(4)?,
                    notes: r.get(5)?,
                    intensity: r.get(6)?,
                    techniques: r.get(7)?,
                    cardio_kind: r.get(8)?,
                    distance_m: r.get(9)?,
                    habit_id: r.get(10)?,
                    habit_mark_id: r.get(11)?,
                    created_at: r.get(12)?,
                    habit_marked: r.get(13)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let sets = c
            .prepare(SETS_BEFORE)
            .unwrap()
            .query_map(params![cursor.0, cursor.1, n], |r| {
                Ok(SetRow {
                    session_id: r.get(0)?,
                    position: r.get(1)?,
                    exercise_id: r.get(2)?,
                    reps: r.get(3)?,
                    weight_g: r.get(4)?,
                    rpe: r.get(5)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        (rows, sets)
    }

    /// Una página como la arma el handler: pide n + 1 y corta.
    fn page(c: &Connection, cursor: (&str, &str), n: usize) -> (Vec<SessionOut>, Option<String>) {
        let (rows, sets) = session_rows(c, cursor, n as i64 + 1);
        sessions_page(rows, sets, n)
    }

    #[test]
    fn the_log_pages_without_gaps_or_repeats() {
        let mut c = db();
        let ex = exercise(&c, "Peso muerto");
        // 7 sesiones en 4 días; el 20 tiene tres y el 18 dos (ids v7: crecen)
        let days = [
            "2026-12-15",
            "2026-12-18",
            "2026-12-18",
            "2026-12-20",
            "2026-12-20",
            "2026-12-20",
            "2026-12-21",
        ];
        for (i, day) in days.iter().enumerate() {
            let sets = (0..=i % 3).map(|k| set(&ex, 5, 50.0 + k as f64)).collect();
            post(
                &mut c,
                &checked(&uuid(i as u32 + 1), Kind::Strength, day, day, sets),
            );
        }
        let mut seen = Vec::new();
        let mut cursor = TOP.0.to_owned() + "," + TOP.1;
        loop {
            let (day, id) = cursor.split_once(',').unwrap();
            let (sessions, next) = page(&c, (day, id), 2);
            for s in &sessions {
                // cada sesión lleva sus series, en orden
                let positions: Vec<i64> = s.sets.iter().map(|x| x.position).collect();
                assert_eq!(positions, (0..s.set_count as i64).collect::<Vec<_>>());
                seen.push((s.local_date.clone(), s.id.clone()));
            }
            match next {
                Some(n) => cursor = n,
                None => break,
            }
        }
        let mut expected: Vec<(String, String)> = days
            .iter()
            .enumerate()
            .map(|(i, d)| ((*d).to_owned(), uuid(i as u32 + 1)))
            .collect();
        expected.sort();
        expected.reverse();
        assert_eq!(seen, expected);
        // la página de 2 cortó entre dos sesiones del 20 y siguió sin repetir
        let (first, next) = page(&c, TOP, 2);
        assert_eq!(first[1].local_date, "2026-12-20");
        assert_eq!(next.unwrap(), format!("2026-12-20,{}", uuid(6)));
        // una página exacta no promete otra
        assert_eq!(page(&c, TOP, 7).1, None);
    }

    #[test]
    fn a_session_knows_if_its_habit_mark_arrived() {
        let mut c = db();
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, created_at) \
             VALUES ('h', 'Entrenar', 'Cuerpo', 'daily', 't')",
        )
        .unwrap();
        let mut s = checked(&uuid(1), Kind::Hema, TODAY, TODAY, vec![]);
        s.habit_id = Some("h".into());
        s.habit_mark_id = Some(uuid(90));
        post(&mut c, &s);
        assert!(!page(&c, TOP, 8).0[0].habit_marked);
        c.execute(
            "INSERT INTO habit_logs (id, habit_id, local_date, completed_at) VALUES (?1, 'h', ?2, 't')",
            params![uuid(90), TODAY],
        )
        .unwrap();
        assert!(page(&c, TOP, 8).0[0].habit_marked);
    }

    fn exercise_rows(c: &Connection) -> Vec<ExerciseRow> {
        c.prepare(EXERCISES)
            .unwrap()
            .query_map([], |r| {
                Ok(ExerciseRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    muscle_group: r.get(2)?,
                    archived: r.get(3)?,
                    progresses_from_id: r.get(4)?,
                    notes: r.get(5)?,
                    mastery_reps: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn install(c: &Connection) {
        c.execute(UPSERT_CATALOG, params![catalog_json(), "t"])
            .unwrap();
    }

    #[test]
    fn templates_show_only_with_all_their_exercises_active() {
        let c = db();
        assert!(templates_of(&exercise_rows(&c)).is_empty());
        install(&c);
        let all = templates_of(&exercise_rows(&c));
        assert_eq!(all.len(), TEMPLATES.len());
        // sus ítems llevan el id v5 de cada ejercicio
        assert_eq!(
            all[0].items[0].0,
            TEMPLATES[0].exercise_ids().next().unwrap().to_string()
        );
        let id = TEMPLATES[0].exercise_ids().next().unwrap().to_string();
        c.execute("UPDATE exercises SET archived = 1 WHERE id = ?1", [&id])
            .unwrap();
        let names: Vec<&str> = templates_of(&exercise_rows(&c))
            .iter()
            .map(|t| t.name)
            .collect();
        assert!(!names.contains(&TEMPLATES[0].name));
    }

    fn hints(c: &Connection) -> Vec<(String, Vec<String>)> {
        let start = hint_window_start(d(TODAY)).to_string();
        let sets: Vec<HintSetRow> = c
            .prepare(HINT_SETS)
            .unwrap()
            .query_map([start], |r| {
                Ok(HintSetRow {
                    exercise_id: r.get(0)?,
                    session_id: r.get(1)?,
                    local_date: r.get(2)?,
                    reps: r.get(3)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let trained: Vec<IdRow> = c
            .prepare(TRAINED_SUCCESSORS)
            .unwrap()
            .query_map([], |r| Ok(IdRow { id: r.get(0)? }))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        hints_of(&exercise_rows(c), &sets, &trained)
            .unwrap()
            .into_iter()
            .map(|h| (h.exercise_id, h.next_exercise_ids))
            .collect()
    }

    #[test]
    fn a_hint_shows_after_two_mastered_sessions_and_hides_once_the_successor_is_trained() {
        // v1 `test_progression_hint_needs_two_good_sessions_and_hides_once_advanced`, por SQL
        let mut c = db();
        install(&c);
        let id = |name: &str| exercise_id(name).unwrap().to_string();
        let (base, next) = (id("Flexión con rodillas apoyadas"), id("Flexión"));
        let mastery: i64 = c
            .query_row(
                "SELECT mastery_reps FROM exercises WHERE id = ?1",
                [&base],
                |r| r.get(0),
            )
            .unwrap();
        let good = |n: u32| (0..3).map(|_| set(&base, n, 0.0)).collect::<Vec<_>>();
        // una sesión vieja floja no cuenta: solo las dos últimas
        post(
            &mut c,
            &checked(&uuid(1), Kind::Strength, "2026-12-01", TODAY, good(1)),
        );
        post(
            &mut c,
            &checked(
                &uuid(2),
                Kind::Strength,
                "2026-12-08",
                TODAY,
                good(mastery as u32),
            ),
        );
        assert!(hints(&c).is_empty(), "una sesión dominada no basta");
        post(
            &mut c,
            &checked(
                &uuid(3),
                Kind::Strength,
                "2026-12-10",
                TODAY,
                good(mastery as u32),
            ),
        );
        assert_eq!(hints(&c), [(base.clone(), vec![next.clone()])]);
        // entrenar el sucesor la esconde
        post(
            &mut c,
            &checked(
                &uuid(4),
                Kind::Strength,
                "2026-12-12",
                TODAY,
                vec![set(&next, 3, 0.0)],
            ),
        );
        assert!(hints(&c).is_empty());
    }

    #[test]
    fn a_hint_only_sees_sessions_of_the_last_90_days() {
        // fila 77: hoy 2026-12-22, hace 90 días es el 2026-09-23 (entra) y hace 91 el 22 (no)
        let id = |name: &str| exercise_id(name).unwrap().to_string();
        let (base, next) = (id("Flexión con rodillas apoyadas"), id("Flexión"));
        let run = |older: &str| {
            let mut c = db();
            install(&c);
            let mastery: u32 = c
                .query_row(
                    "SELECT mastery_reps FROM exercises WHERE id = ?1",
                    [&base],
                    |r| r.get(0),
                )
                .unwrap();
            let good = || (0..3).map(|_| set(&base, mastery, 0.0)).collect::<Vec<_>>();
            post(
                &mut c,
                &checked(&uuid(1), Kind::Strength, older, TODAY, good()),
            );
            post(
                &mut c,
                &checked(&uuid(2), Kind::Strength, "2026-12-20", TODAY, good()),
            );
            hints(&c)
        };
        assert_eq!(run("2026-09-23"), [(base.clone(), vec![next])]);
        assert!(run("2026-09-22").is_empty());
    }

    fn volume_rows(c: &Connection, from: &str, to: &str) -> Vec<VolumeSqlRow> {
        c.prepare(VOLUME)
            .unwrap()
            .query_map([from, to], |r| {
                Ok(VolumeSqlRow {
                    local_date: r.get(0)?,
                    muscle_group: r.get(1)?,
                    volume_g: r.get(2)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn volume_and_featured_come_from_the_window() {
        let mut c = db();
        let banca = exercise(&c, "Banca volumen");
        c.execute(
            "UPDATE exercises SET muscle_group = 'chest' WHERE id = ?1",
            [&banca],
        )
        .unwrap();
        let suelto = exercise(&c, "Sin grupo");
        // fuera de las 10 semanas (antes del lunes 2026-10-19) y dentro
        post(
            &mut c,
            &checked(
                &uuid(1),
                Kind::Strength,
                "2026-10-18",
                TODAY,
                vec![set(&banca, 10, 50.0)],
            ),
        );
        post(
            &mut c,
            &checked(
                &uuid(2),
                Kind::Strength,
                "2026-12-21",
                TODAY,
                vec![set(&banca, 10, 50.0), set(&suelto, 5, 20.0)],
            ),
        );
        post(
            &mut c,
            &checked(
                &uuid(3),
                Kind::Strength,
                TODAY,
                TODAY,
                vec![set(&banca, 5, 60.0)],
            ),
        );
        let rows = volume_rows(&c, "2026-10-19", TODAY);
        let weeks = volume_of(&rows, d(TODAY)).unwrap();
        assert_eq!(weeks.len(), 10);
        assert_eq!(weeks[0].week_start, "2026-10-19");
        let last = weeks.last().unwrap();
        assert_eq!(last.week_start, "2026-12-21");
        assert_eq!(
            last.groups,
            [(Some("chest".to_owned()), 800_000), (None, 100_000)]
        );
        assert!(weeks[..9].iter().all(|w| w.groups.is_empty()));
        // destacados: más series primero, solo los 90 días
        let featured: Vec<(String, i64)> = c
            .prepare(FEATURED_EXERCISES)
            .unwrap()
            .query_map(params!["2026-09-24", 6], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(featured, [(banca.clone(), 3), (suelto, 1)]);
        let featured_recent: Vec<i64> = c
            .prepare(FEATURED_EXERCISES)
            .unwrap()
            .query_map(params!["2026-12-21", 6], |r| r.get(1))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(featured_recent, [2, 1]);
    }

    #[test]
    fn the_suggested_habit_is_the_last_one_per_kind() {
        let mut c = db();
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, created_at) VALUES \
             ('h1', 'a', 'Cuerpo', 'daily', 't'), ('h2', 'b', 'Cuerpo', 'daily', 't')",
        )
        .unwrap();
        let with = |id: u32, kind: Kind, on: &str, habit: Option<&str>| {
            let mut s = checked(&uuid(id), kind, on, TODAY, vec![]);
            s.habit_id = habit.map(str::to_owned);
            s
        };
        post(&mut c, &with(1, Kind::Hema, "2026-12-10", Some("h1")));
        post(&mut c, &with(2, Kind::Hema, "2026-12-12", Some("h2")));
        post(&mut c, &with(3, Kind::Hema, "2026-12-14", None)); // sin hábito no cuenta
        post(&mut c, &with(4, Kind::Cardio, "2026-12-14", Some("h1")));
        let row: (Option<String>, Option<String>, Option<String>) = c
            .query_row(SUGGESTED, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        assert_eq!(row, (None, Some("h2".into()), Some("h1".into())));
    }

    #[test]
    fn the_curve_marks_records_against_all_history() {
        // fila 69: con 41 días, el primero de la ventana no es récord si ya se levantó más antes
        let rows: Vec<DaySetRow> = (0..41)
            .map(|i| DaySetRow {
                local_date: (d("2026-01-01") + chrono::Duration::days(i)).to_string(),
                reps: 5,
                weight_g: if i == 0 { 100_000 } else { 60_000 + i * 100 },
            })
            .collect();
        let points = points_of(&rows).unwrap();
        assert_eq!(points.len(), 40);
        assert_eq!(points[0].local_date, "2026-01-02");
        assert!(points.iter().all(|p| !p.is_record));
        // dos series del mismo día son un punto
        let same = [
            DaySetRow {
                local_date: "2026-02-01".into(),
                reps: 3,
                weight_g: 80_000,
            },
            DaySetRow {
                local_date: "2026-02-01".into(),
                reps: 8,
                weight_g: 80_000,
            },
        ];
        let p = points_of(&same).unwrap();
        assert_eq!((p.len(), p[0].reps_at_top, p[0].is_record), (1, 8, true));
    }

    #[test]
    fn exercise_sets_come_in_date_order() {
        let mut c = db();
        let ex = exercise(&c, "Militar curva");
        post(
            &mut c,
            &checked(
                &uuid(2),
                Kind::Strength,
                "2026-12-20",
                TODAY,
                vec![set(&ex, 5, 40.0)],
            ),
        );
        post(
            &mut c,
            &checked(
                &uuid(1),
                Kind::Strength,
                "2026-12-10",
                TODAY,
                vec![set(&ex, 5, 45.0)],
            ),
        );
        let rows: Vec<DaySetRow> = c
            .prepare(EXERCISE_SETS)
            .unwrap()
            .query_map([&ex], |r| {
                Ok(DaySetRow {
                    local_date: r.get(0)?,
                    reps: r.get(1)?,
                    weight_g: r.get(2)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let p = points_of(&rows).unwrap();
        assert_eq!(
            p.iter()
                .map(|x| (x.local_date.as_str(), x.is_record))
                .collect::<Vec<_>>(),
            [("2026-12-10", true), ("2026-12-20", false)]
        );
    }

    #[test]
    fn the_body_series_keeps_the_last_90_in_date_order_with_trend() {
        // v1 `body_metric_series`: las 90 últimas, ordenadas, media móvil de 4
        let c = db();
        for i in 0..95 {
            c.execute(
                UPSERT_METRIC,
                params![
                    uuid(i),
                    "weight",
                    (d("2026-01-01") + chrono::Duration::days(i64::from(i))).to_string(),
                    80_000 + i64::from(i) * 10,
                    None::<String>,
                    "t"
                ],
            )
            .unwrap();
        }
        let rows: Vec<MetricPointRow> = c
            .prepare(METRIC_SERIES)
            .unwrap()
            .query_map(params!["weight", 90], |r| {
                Ok(MetricPointRow {
                    measured_on: r.get(0)?,
                    value_milli: r.get(1)?,
                })
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let points = metric_points(rows);
        assert_eq!(points.len(), 90);
        assert_eq!(points[0].measured_on, "2026-01-06");
        assert_eq!(points[89].value_milli, 80_940);
        // la ventana arranca dentro de la serie: el primer punto es su propia media
        assert_eq!(points[0].trend_milli, 80_050);
        assert_eq!(points[3].trend_milli, 80_065);
        let n: u32 = c.query_row(METRIC_COUNT, ["weight"], |r| r.get(0)).unwrap();
        assert_eq!(n, 95);
    }

    #[test]
    fn reads_go_by_index() {
        let c = db();
        let reads = [
            ("SESSIONS_BEFORE", SESSIONS_BEFORE),
            ("SETS_BEFORE", SETS_BEFORE),
            ("EXERCISES", EXERCISES),
            ("GOALS", GOALS),
            ("WEEK", WEEK),
            ("VOLUME", VOLUME),
            ("FEATURED_EXERCISES", FEATURED_EXERCISES),
            ("SUGGESTED", SUGGESTED),
            ("HINT_SETS", HINT_SETS),
            ("TRAINED_SUCCESSORS", TRAINED_SUCCESSORS),
            ("EXERCISE_SETS", EXERCISE_SETS),
            ("METRIC_SERIES", METRIC_SERIES),
            ("METRIC_COUNT", METRIC_COUNT),
        ];
        for (name, sql) in reads {
            let plan = plan_of(&c, sql);
            println!("{name}: {plan}");
            // `exercises` (alias e, c, p) y `strength_goals` (g: las metas abiertas, unas pocas) son
            // pequeñas y se recorren a propósito
            for scan in plan.split(" | ").filter(|l| l.starts_with("SCAN ")) {
                let table = scan.split_whitespace().nth(1).unwrap();
                // las subconsultas materializadas son temporales
                let temp = table == "cand" || table.starts_with("(subquery");
                assert!(
                    temp || ["exercises", "e", "c", "p", "g", "json_each", "CONSTANT"]
                        .contains(&table),
                    "{name} recorre {table}: {plan}"
                );
            }
        }
    }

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
