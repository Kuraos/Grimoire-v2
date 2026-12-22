//! Entrenamiento: sesiones, series, metas de fuerza y medidas del cuerpo (v1:
//! `routers/training.py`, `constants.py`; `docs/tasks/fase-5-entrenamiento.md`).
//!
//! La tesis de la v1 se porta tal cual: el XP premia asentar, nunca la carga. Un récord se dibuja
//! y no paga; el peso corporal no da XP, racha ni logro. Pesos en gramos y distancias en metros,
//! siempre enteros; todo lo derivado (1RM, ritmo, volumen, tendencia) se calcula, no se guarda.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use uuid::Uuid;

use crate::reviews::week_bounds;

pub mod catalog;
pub use catalog::{CATALOG, CatalogExercise, TEMPLATES, Template};

// Techos de cordura de la v1 (`constants.py`): filtran erratas, no son límites físicos.
pub const MAX_WEIGHT_G: i64 = 1_000_000;
pub const MAX_REPS: u32 = 1000;
pub const MAX_DISTANCE_M: i64 = 1_000_000;
pub const MAX_DURATION_S: i64 = 86_400;
/// Series por sesión: acota la escritura con `json_each` y los 10 ms de CPU (plan, 5.7.1).
pub const MAX_SETS: usize = 100;
/// Por encima, Epley se marca como poco fiable (v1: `EPLEY_CONFIDENT_REPS`).
pub const EPLEY_CONFIDENT_REPS: u32 = 10;
/// XP de dejar el entrenamiento asentado, una vez por día del acto (v1: `BASE_XP`).
pub const TRAINING_DAY_XP: i64 = 5;
/// XP plano de una meta de fuerza sellada (v1: `BASE_XP["strength_goal_achieved"]`).
pub const STRENGTH_GOAL_XP: i64 = 50;
/// Días hacia atrás que vale el día del acto (`logged_on`), la gracia del ADR 0005 (decisión 6).
pub const LOGGED_ON_GRACE_DAYS: i64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Strength,
    Hema,
    Cardio,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "strength" => Some(Self::Strength),
            "hema" => Some(Self::Hema),
            "cardio" => Some(Self::Cardio),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Strength => "strength",
            Self::Hema => "hema",
            Self::Cardio => "cardio",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardioKind {
    Run,
    Bike,
    Other,
}

impl CardioKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "run" => Some(Self::Run),
            "bike" => Some(Self::Bike),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Bike => "bike",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyMetricKind {
    Weight,
    Waist,
    Chest,
    Arm,
    Thigh,
    Hip,
}

impl BodyMetricKind {
    pub const ALL: [Self; 6] = [
        Self::Weight,
        Self::Waist,
        Self::Chest,
        Self::Arm,
        Self::Thigh,
        Self::Hip,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Weight => "weight",
            Self::Waist => "waist",
            Self::Chest => "chest",
            Self::Arm => "arm",
            Self::Thigh => "thigh",
            Self::Hip => "hip",
        }
    }

    /// Unidad canónica; `value_milli` son milésimas de ella (v1: `BODY_METRIC_UNITS`).
    pub fn unit(self) -> &'static str {
        match self {
            Self::Weight => "kg",
            _ => "cm",
        }
    }
}

/// Grupo muscular: constante, sin tabla (decisión 2). La clave va en `exercises.muscle_group`;
/// el color lo pone la app con un token `--gr-cat-*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MuscleGroup {
    pub key: &'static str,
    pub name: &'static str,
}

/// En el orden de `MUSCLE_GROUP_DEFAULTS` de la v1.
pub const MUSCLE_GROUPS: [MuscleGroup; 6] = [
    MuscleGroup {
        key: "legs",
        name: "Pierna",
    },
    MuscleGroup {
        key: "back",
        name: "Espalda",
    },
    MuscleGroup {
        key: "chest",
        name: "Pecho",
    },
    MuscleGroup {
        key: "shoulders",
        name: "Hombro",
    },
    MuscleGroup {
        key: "arms",
        name: "Brazo",
    },
    MuscleGroup {
        key: "core",
        name: "Core",
    },
];

pub fn muscle_group(key: &str) -> Option<&'static MuscleGroup> {
    MUSCLE_GROUPS.iter().find(|g| g.key == key)
}

/// Una serie: solo en sesiones de fuerza. Un peso de 0 es legítimo (dominada sin lastre).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub exercise_id: String,
    pub reps: u32,
    pub weight_g: i64,
    pub rpe: Option<u8>,
}

/// Una sesión tal como llega, para validarla entera.
#[derive(Debug, Clone, Copy)]
pub struct SessionFields<'a> {
    pub kind: Kind,
    pub local_date: NaiveDate,
    pub duration_s: Option<i64>,
    pub intensity: Option<u8>,
    pub techniques: Option<&'a str>,
    pub cardio_kind: Option<CardioKind>,
    pub distance_m: Option<i64>,
    pub sets: &'a [Set],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidSession {
    /// Posterior a hoy (fila 71).
    FutureDate,
    Duration,
    Intensity,
    Distance,
    /// Distancia o tipo de cardio fuera de cardio.
    CardioFieldsOutsideCardio,
    /// Intensidad o técnicas fuera de HEMA.
    HemaFieldsOutsideHema,
    /// Series fuera de fuerza.
    SetsOutsideStrength,
    TooManySets,
    Reps,
    Weight,
    Rpe,
}

impl InvalidSession {
    pub fn message(self) -> &'static str {
        match self {
            Self::FutureDate => "la fecha de la sesión no puede ser posterior a hoy",
            Self::Duration => "la duración debe estar entre 1 s y 24 h",
            Self::Intensity => "la intensidad debe estar entre 1 y 5",
            Self::Distance => "la distancia debe estar entre 0 y 1000 km",
            Self::CardioFieldsOutsideCardio => {
                "distancia y tipo de cardio solo valen en una sesión de cardio"
            }
            Self::HemaFieldsOutsideHema => "intensidad y técnicas solo valen en una sesión de HEMA",
            Self::SetsOutsideStrength => "solo una sesión de fuerza lleva series",
            Self::TooManySets => "una sesión admite como máximo 100 series",
            Self::Reps => "las repeticiones deben estar entre 1 y 1000",
            Self::Weight => "el peso debe estar entre 0 y 1000 kg",
            Self::Rpe => "el RPE debe estar entre 1 y 10",
        }
    }
}

/// Las reglas de `_validate_session`, `_replace_sets` y los `Field` de la v1, más la fecha
/// futura (fila 71). Un campo de otra modalidad se rechaza si viene, aunque sea 0 o vacío: la
/// v1 dejaba pasar `distance_m: 0` o `techniques: ""` en fuerza por ser falsos en Python.
pub fn validate_session(s: &SessionFields, today: NaiveDate) -> Result<(), InvalidSession> {
    use InvalidSession::*;
    if s.local_date > today {
        return Err(FutureDate);
    }
    if s.duration_s
        .is_some_and(|d| !(1..=MAX_DURATION_S).contains(&d))
    {
        return Err(Duration);
    }
    if s.intensity.is_some_and(|i| !(1..=5).contains(&i)) {
        return Err(Intensity);
    }
    if s.distance_m
        .is_some_and(|d| !(0..=MAX_DISTANCE_M).contains(&d))
    {
        return Err(Distance);
    }
    if s.kind != Kind::Cardio && (s.distance_m.is_some() || s.cardio_kind.is_some()) {
        return Err(CardioFieldsOutsideCardio);
    }
    if s.kind != Kind::Hema && (s.intensity.is_some() || s.techniques.is_some()) {
        return Err(HemaFieldsOutsideHema);
    }
    if s.kind != Kind::Strength && !s.sets.is_empty() {
        return Err(SetsOutsideStrength);
    }
    if s.sets.len() > MAX_SETS {
        return Err(TooManySets);
    }
    for set in s.sets {
        if !(1..=MAX_REPS).contains(&set.reps) {
            return Err(Reps);
        }
        if !(0..=MAX_WEIGHT_G).contains(&set.weight_g) {
            return Err(Weight);
        }
        if set.rpe.is_some_and(|r| !(1..=10).contains(&r)) {
            return Err(Rpe);
        }
    }
    Ok(())
}

/// `num / den` redondeado con mitades hacia arriba, para `num >= 0` y `den > 0` (fila 73).
fn div_round(num: i64, den: i64) -> i64 {
    (2 * num + den) / (2 * den)
}

/// 1RM estimado por Epley, en gramos: `peso × (1 + reps/30)`. Con una repetición (o menos) es el
/// peso mismo: la fórmula inflaría un 3,3 % justo la máxima medida (v1: `estimated_1rm_g`).
pub fn epley_g(weight_g: i64, reps: u32) -> i64 {
    if reps <= 1 {
        return weight_g;
    }
    div_round(weight_g * (30 + i64::from(reps)), 30)
}

/// La estimación de Epley deja de ser fiable por encima de diez repeticiones; se marca, no se
/// oculta.
pub fn low_confidence(reps: u32) -> bool {
    reps > EPLEY_CONFIDENT_REPS
}

/// Segundos por kilómetro, o `None` sin distancia (una cinta) o sin duración: sin la guarda, una
/// distancia de 0 divide entre cero (v1: `_pace_s_per_km`).
pub fn pace_s_per_km(distance_m: Option<i64>, duration_s: Option<i64>) -> Option<i64> {
    match (distance_m, duration_s) {
        (Some(dist), Some(dur)) if dist > 0 && dur > 0 => Some(div_round(dur * 1000, dist)),
        _ => None,
    }
}

/// Volumen de fuerza: Σ reps × gramos.
pub fn volume_g(sets: &[Set]) -> i64 {
    sets.iter().map(|s| i64::from(s.reps) * s.weight_g).sum()
}

/// Día al que se le paga el XP del entrenamiento: el del acto (`logged_on`, el día local en que
/// se pulsó guardar), si está dentro de la gracia; si no, hoy. Nunca el de la sesión: anotar de
/// una sentada las sesiones de la semana pasada es un día de constancia, no cuatro (decisión 6).
pub fn training_day(logged_on: NaiveDate, today: NaiveDate) -> NaiveDate {
    let earliest = today - Duration::days(LOGGED_ON_GRACE_DAYS);
    if (earliest..=today).contains(&logged_on) {
        logged_on
    } else {
        today
    }
}

/// Una meta de fuerza, con lo que decide si se sella.
#[derive(Debug, Clone, Copy)]
pub struct Goal<'a> {
    pub exercise_id: &'a str,
    pub target_weight_g: i64,
    pub target_reps: u32,
    pub sealed: bool,
    pub archived: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidGoal {
    Weight,
    Reps,
}

impl InvalidGoal {
    pub fn message(self) -> &'static str {
        match self {
            Self::Weight => "el peso objetivo debe estar entre 0 y 1000 kg",
            Self::Reps => "las repeticiones objetivo deben estar entre 1 y 1000",
        }
    }
}

/// Los `Field` de `StrengthGoalCreate` en la v1.
pub fn validate_goal(target_weight_g: i64, target_reps: u32) -> Result<(), InvalidGoal> {
    if !(0..=MAX_WEIGHT_G).contains(&target_weight_g) {
        return Err(InvalidGoal::Weight);
    }
    if !(1..=MAX_REPS).contains(&target_reps) {
        return Err(InvalidGoal::Reps);
    }
    Ok(())
}

fn qualifies(goal: &Goal, set: &Set) -> bool {
    set.exercise_id == goal.exercise_id && set.reps >= goal.target_reps
}

/// ¿Las series **de esta escritura** sellan la meta? Hace falta una serie del ejercicio con al
/// menos `target_reps` repeticiones y `target_weight_g` gramos (fila 68): la v1 miraba el mejor
/// de todo el historial, y una serie de 10 kg sellaba una meta de 50 si antes se habían
/// levantado 70. Una meta sellada o archivada no se vuelve a sellar.
pub fn goal_reached(goal: &Goal, new_sets: &[Set]) -> bool {
    !goal.sealed
        && !goal.archived
        && new_sets
            .iter()
            .any(|s| qualifies(goal, s) && s.weight_g >= goal.target_weight_g)
}

/// Progreso mostrado: el mejor peso entre las series del ejercicio con al menos `target_reps`, y
/// cuántas califican (v1: `_goal_progress`). El contador importa: una meta de 0 kg se cumpliría
/// sola con cero series si solo se mirara el peso.
pub fn goal_progress(goal: &Goal, sets: &[Set]) -> (i64, u32) {
    sets.iter()
        .filter(|s| qualifies(goal, s))
        .fold((0, 0), |(best, n), s| (best.max(s.weight_g), n + 1))
}

/// XP que paga una sesión nueva: el del día, si ese día del acto no estaba pagado, y 50 planos por
/// cada meta que sella. Sin multiplicador de racha: un mes de gimnasio no infla el XP de apuntar
/// una serie (v1: `_award_training_day`, `_seal_reached_goals`).
pub fn session_xp(day_already_paid: bool, goals_sealed: usize) -> i64 {
    let day = if day_already_paid { 0 } else { TRAINING_DAY_XP };
    day + STRENGTH_GOAL_XP * goals_sealed as i64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidBodyMetric;

impl InvalidBodyMetric {
    pub fn message(self) -> &'static str {
        "la medida debe ser mayor que 0"
    }
}

/// `BodyMetricCreate` de la v1: solo `value_milli > 0`. Anotar una medida no paga nada.
pub fn validate_body_metric(value_milli: i64) -> Result<(), InvalidBodyMetric> {
    if value_milli > 0 {
        Ok(())
    } else {
        Err(InvalidBodyMetric)
    }
}

/// Media móvil de las cuatro últimas medidas (con menos al principio), entera con mitades hacia
/// arriba (v1: `body_metric_series`; fila 73). `values` en orden de fecha.
pub fn body_trend(values: &[i64]) -> Vec<i64> {
    (0..values.len())
        .map(|i| {
            let window = &values[i.saturating_sub(3)..=i];
            div_round(window.iter().sum(), window.len() as i64)
        })
        .collect()
}

/// Clave de un nombre de ejercicio: recortado y en minúsculas, como la v1
/// (`func.lower(name) == name.strip().lower()`). `None` si queda vacío.
pub fn normalize_name(raw: &str) -> Option<String> {
    let key = raw.trim().to_lowercase();
    (!key.is_empty()).then_some(key)
}

/// Id de un ejercicio: UUID v5 de su nombre normalizado (decisión 3). El mismo nombre da el
/// mismo id en cualquier dispositivo, con o sin conexión; la app lo calcula igual con `uuid`
/// de npm (`v5("urn:grimoire:exercise:" + clave, v5.URL)`).
pub fn exercise_id(raw: &str) -> Option<Uuid> {
    let key = normalize_name(raw)?;
    Some(Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("urn:grimoire:exercise:{key}").as_bytes(),
    ))
}

// --------------------------------------------------------------------------- progresión

/// Sesiones seguidas con el ejercicio dominado, y series dominadas por sesión, antes de sugerir
/// el siguiente (v1: `HINT_SESSIONS`, `HINT_SETS`). La pista no da XP.
pub const HINT_SESSIONS: usize = 2;
pub const HINT_SETS: usize = 3;
/// Solo cuentan las sesiones de los últimos 90 días (fila 77): tras más tiempo sin el ejercicio,
/// sugerir subir de variante es mal consejo. La v1 miraba las dos últimas sesiones, fueran de
/// cuando fueran.
pub const HINT_WINDOW_DAYS: i64 = 90;

/// Primer día que cuenta para la pista: hace 90 días entra, hace 91 no.
pub fn hint_window_start(today: NaiveDate) -> NaiveDate {
    today - Duration::days(HINT_WINDOW_DAYS)
}

/// Un ejercicio **sin archivar**, con lo que necesita la pista.
#[derive(Debug, Clone, Copy)]
pub struct HintExercise<'a> {
    pub id: &'a str,
    pub progresses_from: Option<&'a str>,
    pub mastery_reps: Option<u32>,
}

/// Una serie de un candidato o de un sucesor, con su sesión y su día.
#[derive(Debug, Clone, Copy)]
pub struct HintSet<'a> {
    pub exercise_id: &'a str,
    pub session_id: &'a str,
    pub local_date: NaiveDate,
    pub reps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint<'a> {
    pub exercise_id: &'a str,
    pub next_exercise_ids: Vec<&'a str>,
    pub mastery_reps: u32,
    pub sessions_ok: usize,
}

/// Ejercicios dominados en sus `HINT_SESSIONS` últimas sesiones (en cada una, al menos
/// `HINT_SETS` series con `mastery_reps`) que tienen un sucesor sin archivar y ninguno entrenado
/// todavía (v1: `progression_hints`). En el orden de `exercises`.
///
/// Basta con que `sets` traiga, de cada candidato, las series de sus últimas `HINT_SESSIONS`
/// sesiones, y de cada sucesor, alguna serie si lo hay: el worker no necesita leer el historial
/// entero. Dos sesiones del mismo día se ordenan por id (UUID v7: la última creada primero); la
/// v1 las dejaba en el orden de la consulta.
pub fn progression_hints<'a>(
    exercises: &[HintExercise<'a>],
    sets: &[HintSet<'_>],
) -> Vec<Hint<'a>> {
    let mut children: HashMap<&str, Vec<&'a str>> = HashMap::new();
    for e in exercises {
        if let Some(parent) = e.progresses_from {
            children.entry(parent).or_default().push(e.id);
        }
    }
    // ejercicio -> sesión -> (día, reps)
    let mut per: HashMap<&str, HashMap<&str, (NaiveDate, Vec<u32>)>> = HashMap::new();
    for s in sets {
        per.entry(s.exercise_id)
            .or_default()
            .entry(s.session_id)
            .or_insert_with(|| (s.local_date, Vec::new()))
            .1
            .push(s.reps);
    }
    exercises
        .iter()
        .filter_map(|e| {
            let mastery = e.mastery_reps.filter(|m| *m > 0)?;
            let next = children.get(e.id)?;
            if next.iter().any(|c| per.contains_key(c)) {
                return None;
            }
            let mut sessions: Vec<_> = per.get(e.id)?.iter().collect();
            sessions.sort_by(|(ia, (da, _)), (ib, (db, _))| db.cmp(da).then(ib.cmp(ia)));
            let recent = &sessions[..sessions.len().min(HINT_SESSIONS)];
            let mastered = recent.len() == HINT_SESSIONS
                && recent.iter().all(|(_, (_, reps))| {
                    reps.iter().filter(|r| **r >= mastery).count() >= HINT_SETS
                });
            mastered.then(|| Hint {
                exercise_id: e.id,
                next_exercise_ids: next.clone(),
                mastery_reps: mastery,
                sessions_ok: recent.len(),
            })
        })
        .collect()
}

/// Las series de un ejercicio en un día: (reps, gramos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaySets {
    pub local_date: NaiveDate,
    pub sets: Vec<(u32, i64)>,
}

/// Un punto de la curva de un ejercicio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExercisePoint {
    pub local_date: NaiveDate,
    pub top_weight_g: i64,
    /// El mejor 1RM de Epley del día.
    pub est_1rm_g: i64,
    /// Entre las series del peso máximo, la de más repeticiones.
    pub reps_at_top: u32,
    /// La serie del mejor 1RM tiene más de diez repeticiones.
    pub low_confidence: bool,
    /// El peso máximo supera todo lo anterior. Se dibuja, no se paga.
    pub is_record: bool,
}

/// La curva de los últimos `limit` días con series (v1: `exercise_progress`). `days` en orden de
/// fecha; `prior_record` es el peso máximo de antes de `days`. El récord se mide contra todo el
/// historial previo, el que llega en `prior_record` y el de los días de `days` que quedan fuera
/// del límite: la v1 lo empezaba en 0 dentro de la ventana y el primer punto siempre era récord
/// (fila 69).
pub fn exercise_points(days: &[DaySets], prior_record: i64, limit: usize) -> Vec<ExercisePoint> {
    let days: Vec<&DaySets> = days.iter().filter(|d| !d.sets.is_empty()).collect();
    let (before, window) = days.split_at(days.len().saturating_sub(limit));
    let top = |d: &DaySets| d.sets.iter().map(|(_, w)| *w).max().unwrap_or(0);
    let mut record = before.iter().map(|d| top(d)).fold(prior_record, i64::max);
    window
        .iter()
        .map(|d| {
            let top_weight_g = top(d);
            let reps_at_top = d
                .sets
                .iter()
                .filter(|(_, w)| *w == top_weight_g)
                .map(|(r, _)| *r)
                .max()
                .unwrap_or(0);
            // la primera serie que supera estrictamente, como la v1: con todo en 0 kg el 1RM es 0
            // y la confianza se mide con 1 repetición
            let (mut best, mut best_reps) = (0, 1);
            for &(reps, weight) in &d.sets {
                let est = epley_g(weight, reps);
                if est > best {
                    (best, best_reps) = (est, reps);
                }
            }
            let is_record = top_weight_g > record;
            record = record.max(top_weight_g);
            ExercisePoint {
                local_date: d.local_date,
                top_weight_g,
                est_1rm_g: best,
                reps_at_top,
                low_confidence: low_confidence(best_reps),
                is_record,
            }
        })
        .collect()
}

// --------------------------------------------------------------------------- volumen

/// Volumen de un día y un grupo (`None`: ejercicio sin grupo).
#[derive(Debug, Clone, Copy)]
pub struct VolumeRow<'a> {
    pub local_date: NaiveDate,
    pub muscle_group: Option<&'a str>,
    pub volume_g: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeWeek<'a> {
    /// El lunes.
    pub week_start: NaiveDate,
    /// En el orden de `MUSCLE_GROUPS`, sin grupo al final. Un grupo aparece si tiene alguna fila,
    /// aunque su volumen sea 0 (series sin lastre), como en la v1.
    pub groups: Vec<(Option<&'a str>, i64)>,
}

/// Volumen de fuerza de las `weeks` semanas que acaban en la de hoy, de la más vieja a la actual,
/// todas aunque estén vacías (v1: `stats`). Las filas fuera de esas semanas se ignoran.
pub fn weekly_volume<'a>(
    rows: &[VolumeRow<'a>],
    today: NaiveDate,
    weeks: u32,
) -> Vec<VolumeWeek<'a>> {
    let monday = week_bounds(today).0;
    let first = monday - Duration::weeks(i64::from(weeks.max(1)) - 1);
    let rank = |g: Option<&str>| {
        g.map_or(usize::MAX, |k| {
            MUSCLE_GROUPS
                .iter()
                .position(|m| m.key == k)
                .unwrap_or(MUSCLE_GROUPS.len())
        })
    };
    let mut buckets: BTreeMap<NaiveDate, BTreeMap<(usize, Option<&'a str>), i64>> = (0..weeks
        .max(1))
        .map(|i| (first + Duration::weeks(i64::from(i)), BTreeMap::new()))
        .collect();
    for r in rows {
        let wk = week_bounds(r.local_date).0;
        if let Some(groups) = buckets.get_mut(&wk) {
            *groups
                .entry((rank(r.muscle_group), r.muscle_group))
                .or_insert(0) += r.volume_g;
        }
    }
    buckets
        .into_iter()
        .map(|(week_start, groups)| VolumeWeek {
            week_start,
            groups: groups.into_iter().map(|((_, g), v)| (g, v)).collect(),
        })
        .collect()
}

// --------------------------------------------------------------------------- plantillas

/// Las plantillas que se pueden usar: todos sus ejercicios existen sin archivar (decisión 2). En la
/// v1 vivían en tablas que solo creaba el catálogo; aquí son constantes, así que una plantilla se
/// esconde mientras falte alguno (catálogo sin instalar, o un ejercicio archivado).
pub fn available_templates(active_exercise_ids: &HashSet<String>) -> Vec<&'static Template> {
    TEMPLATES
        .iter()
        .filter(|t| {
            t.exercise_ids()
                .all(|id| active_exercise_ids.contains(&id.to_string()))
        })
        .collect()
}

// --------------------------------------------------------------------------- contadores de logros

/// Días distintos con sesión en el mes más entrenado (v1: métrica `training_month_days`). Con las
/// fechas de un solo mes, son los días de ese mes (decisión 10).
pub fn best_month_days(dates: &[NaiveDate]) -> u32 {
    let mut months: HashMap<(i32, u32), BTreeSet<NaiveDate>> = HashMap::new();
    for d in dates {
        months.entry((d.year(), d.month())).or_default().insert(*d);
    }
    months.values().map(|s| s.len() as u32).max().unwrap_or(0)
}

/// Modalidades distintas en la mejor semana ISO (v1: `_best_week_kinds`). Con las sesiones de
/// una sola semana, las de esa semana (decisión 10).
pub fn best_week_kinds(sessions: &[(Kind, NaiveDate)]) -> u32 {
    let mut weeks: HashMap<NaiveDate, Vec<Kind>> = HashMap::new();
    for (kind, d) in sessions {
        let kinds = weeks.entry(week_bounds(*d).0).or_default();
        if !kinds.contains(kind) {
            kinds.push(*kind);
        }
    }
    weeks.values().map(|k| k.len() as u32).max().unwrap_or(0)
}
