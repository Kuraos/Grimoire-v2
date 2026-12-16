//! Calendario (docs/tasks/fase-5-calendario.md, 5.6.2). Horas de pared, sin zona (ADR 0009): se
//! guardan y se devuelven como `YYYY-MM-DDTHH:MM`. Un solo maestro por serie; `GET /calendar`
//! expande las repeticiones de la ventana con `domain::calendar`.
//!
//! Crear, editar y borrar pasan por la cola (ADR 0008): crear con el mismo id da 200 y borrar lo
//! que ya no existe da 204. Importar un `.ics` va fuera de la cola (decisión 3) y es idempotente
//! porque el id es UUID v5 del `ics_uid`.

use std::collections::{BTreeMap, HashSet};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{NaiveDate, NaiveDateTime};
use grimoire_domain::calendar::{
    EventFields, InvalidWindow, Recurrence, Series, format_wall, is_hex_color, occurrences,
    parse_wall, validate, validate_window,
};
use grimoire_domain::ics;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use worker::wasm_bindgen::JsValue;
use worker::{console_error, query};

use crate::habits::{body, opt_text, parse_uuid, present};
use crate::stats::{Count, one};
use crate::{AppError, AppState, log_d1, now_utc, today, wall_clock_of_utc};

/// Color de un evento nuevo sin color (v1: `EventBase.color`).
const DEFAULT_COLOR: &str = "#9b7fc4";
/// Color y categoría de lo importado (v1: `IcsImportRequest`).
const IMPORT_COLOR: &str = "#7f8fc4";
const IMPORT_CATEGORY: &str = "Importado";

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub(crate) struct EventRow {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub color: String,
    pub start_at: String,
    pub end_at: Option<String>,
    pub notes: Option<String>,
    pub recurrence: String,
    pub recurrence_until: Option<String>,
}

const SELECT_EVENT: &str = "SELECT id, title, category, color, start_at, end_at, notes, recurrence, \
     recurrence_until FROM calendar_events WHERE id = ?1";

// ---------- GET /calendar ----------

// Todas con ?1 desde · ?2 hasta (días locales, incluidos).

/// Eventos sueltos de la ventana. `start_at` ordena como el tiempo, así que el rango va por índice.
pub(crate) const SINGLES: &str = "SELECT id, title, category, color, start_at, end_at, notes, \
     recurrence, recurrence_until FROM calendar_events \
     WHERE recurrence = 'none' AND start_at >= ?1 AND start_at < date(?2, '+1 day')";

/// Series que pueden tener una repetición en la ventana: empezaron antes de que termine y no
/// acabaron antes de que empiece.
pub(crate) const SERIES: &str = "SELECT id, title, category, color, start_at, end_at, notes, \
     recurrence, recurrence_until FROM calendar_events \
     WHERE recurrence <> 'none' AND start_at < date(?2, '+1 day') \
     AND (recurrence_until IS NULL OR recurrence_until >= ?1)";

/// Marcas de todos los hábitos, archivados incluidos (decisión 4, como Misiones).
pub(crate) const HABIT_DAYS: &str = "SELECT local_date AS day, COUNT(*) AS n FROM habit_logs \
     WHERE local_date >= ?1 AND local_date <= ?2 GROUP BY local_date";

pub(crate) const TASKS_DONE_DAYS: &str = "SELECT completed_on AS day, COUNT(*) AS n FROM tasks \
     WHERE status = 'done' AND completed_on >= ?1 AND completed_on <= ?2 GROUP BY completed_on";

/// Vencimientos de tareas abiertas (v1: `due_date && !completed`).
pub(crate) const TASKS_DUE_DAYS: &str = "SELECT due_date AS day, COUNT(*) AS n FROM tasks \
     WHERE status <> 'done' AND due_date >= ?1 AND due_date <= ?2 GROUP BY due_date";

/// Pomodoros completos de la ventana, para la rejilla semanal. La hora la pone el cliente en la
/// zona del usuario a partir de `finished_at`.
pub(crate) const SESSIONS: &str = "SELECT id, local_date, finished_at, work_minutes \
     FROM pomodoro_sessions WHERE completed = 1 AND local_date >= ?1 AND local_date <= ?2 \
     ORDER BY finished_at, id";

#[derive(Deserialize)]
pub struct WindowQuery {
    from: String,
    to: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DayCount {
    pub day: String,
    pub n: u32,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct SessionRow {
    pub id: String,
    pub local_date: String,
    pub finished_at: String,
    pub work_minutes: u32,
}

#[derive(Debug, Serialize, PartialEq)]
pub(crate) struct Occurrence {
    id: String,
    title: String,
    category: Option<String>,
    color: String,
    /// El de esta repetición.
    start_at: String,
    end_at: Option<String>,
    notes: Option<String>,
    recurrence: String,
    recurrence_until: Option<String>,
    /// El `start_at` del maestro: con él se edita la serie sin otra lectura (decisión 2).
    series_start: String,
    is_occurrence: bool,
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub(crate) struct DayOut {
    date: String,
    habit_marks: u32,
    tasks_done: u32,
    tasks_due: u32,
}

#[derive(Serialize)]
pub struct CalendarOut {
    events: Vec<Occurrence>,
    days: Vec<DayOut>,
    sessions: Vec<SessionRow>,
}

fn day(s: &str, field: &str) -> Result<NaiveDate, AppError> {
    s.parse()
        .map_err(|_| AppError::Invalid(format!("{field} debe ser AAAA-MM-DD")))
}

fn wall(s: &str, field: &str) -> Result<NaiveDateTime, AppError> {
    parse_wall(s).ok_or_else(|| AppError::Invalid(format!("{field} debe ser AAAA-MM-DDTHH:MM")))
}

fn recurrence(s: &str) -> Result<Recurrence, AppError> {
    Recurrence::parse(s).ok_or_else(|| AppError::Invalid(format!("Repetición inválida: «{s}»")))
}

/// Un maestro guardado, ya parseado. Las filas las escribe solo este módulo, así que una que no
/// parsea es un error interno.
fn series_of(r: &EventRow) -> Result<(Series, Option<NaiveDateTime>), AppError> {
    let bad = || AppError::Internal(format!("evento {} con forma inesperada", r.id));
    let start = parse_wall(&r.start_at).ok_or_else(bad)?;
    let end = r
        .end_at
        .as_deref()
        .map(|e| parse_wall(e).ok_or_else(bad))
        .transpose()?;
    let until = r
        .recurrence_until
        .as_deref()
        .map(|u| u.parse().map_err(|_| bad()))
        .transpose()?;
    let recurrence = Recurrence::parse(&r.recurrence).ok_or_else(bad)?;
    Ok((
        Series {
            start,
            recurrence,
            until,
        },
        end,
    ))
}

/// Las repeticiones de los maestros que caen en `[from, to]`, en orden de arranque.
pub(crate) fn expand(
    rows: Vec<EventRow>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Occurrence>, AppError> {
    let mut out = Vec::new();
    for r in rows {
        let (series, end) = series_of(&r)?;
        let duration = end.map(|e| e - series.start);
        for t in occurrences(&series, from, to) {
            out.push(Occurrence {
                id: r.id.clone(),
                title: r.title.clone(),
                category: r.category.clone(),
                color: r.color.clone(),
                start_at: format_wall(t),
                end_at: duration.map(|d| format_wall(t + d)),
                notes: r.notes.clone(),
                recurrence: r.recurrence.clone(),
                recurrence_until: r.recurrence_until.clone(),
                series_start: r.start_at.clone(),
                is_occurrence: t != series.start,
            });
        }
    }
    out.sort_by(|a, b| (&a.start_at, &a.id).cmp(&(&b.start_at, &b.id)));
    Ok(out)
}

/// Los tres conteos por día en una lista, solo los días con algo.
pub(crate) fn merge_days(
    habits: Vec<DayCount>,
    done: Vec<DayCount>,
    due: Vec<DayCount>,
) -> Vec<DayOut> {
    let mut days: BTreeMap<String, DayOut> = BTreeMap::new();
    let mut add = |rows: Vec<DayCount>, set: fn(&mut DayOut, u32)| {
        for r in rows {
            let d = days.entry(r.day.clone()).or_insert_with(|| DayOut {
                date: r.day,
                ..DayOut::default()
            });
            set(d, r.n);
        }
    };
    add(habits, |d, n| d.habit_marks = n);
    add(done, |d, n| d.tasks_done = n);
    add(due, |d, n| d.tasks_due = n);
    days.into_values().collect()
}

pub(crate) fn window(q: &WindowQuery) -> Result<(NaiveDate, NaiveDate), AppError> {
    let (from, to) = (day(&q.from, "from")?, day(&q.to, "to")?);
    validate_window(from, to).map_err(|e| {
        AppError::Invalid(match e {
            InvalidWindow::Reversed => "to no puede ser antes de from".into(),
            InvalidWindow::TooWide => "La ventana no puede pasar de 62 días".into(),
        })
    })?;
    Ok((from, to))
}

/// Todo lo que la página necesita para la ventana, en un `batch` (decisión 4).
#[worker::send]
pub async fn read(
    State(s): State<AppState>,
    Query(q): Query<WindowQuery>,
) -> Result<Json<CalendarOut>, AppError> {
    let (from, to) = window(&q)?;
    let (f, t) = (from.to_string(), to.to_string());
    let res =
        s.db.batch(vec![
            query!(&s.db, SINGLES, f, t)?,
            query!(&s.db, SERIES, f, t)?,
            query!(&s.db, HABIT_DAYS, f, t)?,
            query!(&s.db, TASKS_DONE_DAYS, f, t)?,
            query!(&s.db, TASKS_DUE_DAYS, f, t)?,
            query!(&s.db, SESSIONS, f, t)?,
        ])
        .await?;
    log_d1("GET /calendar", &res);
    let mut rows = res[0].results::<EventRow>()?;
    rows.extend(res[1].results::<EventRow>()?);
    Ok(Json(CalendarOut {
        events: expand(rows, from, to)?,
        days: merge_days(res[2].results()?, res[3].results()?, res[4].results()?),
        sessions: res[5].results()?,
    }))
}

// ---------- POST /calendar/events ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewEvent {
    id: String,
    title: String,
    category: Option<String>,
    color: Option<String>,
    start_at: String,
    end_at: Option<String>,
    notes: Option<String>,
    recurrence: Option<String>,
    recurrence_until: Option<String>,
}

fn check(
    title: &str,
    color: &str,
    start: NaiveDateTime,
    end: Option<NaiveDateTime>,
    recurrence: Recurrence,
    until: Option<NaiveDate>,
) -> Result<(), AppError> {
    validate(&EventFields {
        title,
        color,
        end,
        series: Series {
            start,
            recurrence,
            until,
        },
    })
    .map_err(|e| AppError::Invalid(e.message().into()))
}

/// Repetir el id devuelve el evento que ya existe (200); crearlo, 201.
#[worker::send]
pub async fn create(
    State(s): State<AppState>,
    json: Result<Json<NewEvent>, JsonRejection>,
) -> Result<(StatusCode, Json<EventRow>), AppError> {
    let e = body(json)?;
    let id = parse_uuid(&e.id)?;
    let start = wall(&e.start_at, "start_at")?;
    let end = e.end_at.as_deref().map(|v| wall(v, "end_at")).transpose()?;
    let rec = recurrence(e.recurrence.as_deref().unwrap_or("none"))?;
    let until = e
        .recurrence_until
        .as_deref()
        .map(|v| day(v, "recurrence_until"))
        .transpose()?;
    let color = e.color.as_deref().unwrap_or(DEFAULT_COLOR);
    check(&e.title, color, start, end, rec, until)?;
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                "INSERT INTO calendar_events (id, title, category, color, start_at, end_at, notes, \
                 recurrence, recurrence_until, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT (id) DO NOTHING",
                id,
                e.title,
                e.category,
                color,
                format_wall(start),
                end.map(format_wall),
                e.notes,
                rec.as_str(),
                until.map(|u| u.to_string()),
                now_utc()
            )?,
            query!(&s.db, SELECT_EVENT, id)?,
        ])
        .await?;
    log_d1("POST /calendar/events", &res);
    let created = res[0].meta()?.and_then(|m| m.changes).unwrap_or(0) > 0;
    let event = one::<EventRow>(&res[1])?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(event)))
}

// ---------- PATCH /calendar/events/{id} ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventPatch {
    title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    category: Option<Option<String>>,
    color: Option<String>,
    start_at: Option<String>,
    #[serde(default, deserialize_with = "present")]
    end_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    notes: Option<Option<String>>,
    recurrence: Option<String>,
    #[serde(default, deserialize_with = "present")]
    recurrence_until: Option<Option<String>>,
}

/// Edita la serie entera (v1). Valida el evento como queda, pero solo asigna los campos que
/// vienen: repetirlo da lo mismo y no pisa lo que otro dispositivo cambió en los demás.
#[worker::send]
pub async fn update(
    State(s): State<AppState>,
    Path(id): Path<String>,
    json: Result<Json<EventPatch>, JsonRejection>,
) -> Result<Json<EventRow>, AppError> {
    let p = body(json)?;
    let id = parse_uuid(&id)?;
    let res = s.db.batch(vec![query!(&s.db, SELECT_EVENT, id)?]).await?;
    let cur = res[0]
        .results::<EventRow>()?
        .pop()
        .ok_or(AppError::NotFound("Evento no encontrado"))?;
    let (cur_series, cur_end) = series_of(&cur)?;

    let start = match &p.start_at {
        Some(v) => wall(v, "start_at")?,
        None => cur_series.start,
    };
    let end = match &p.end_at {
        Some(v) => v.as_deref().map(|v| wall(v, "end_at")).transpose()?,
        None => cur_end,
    };
    let rec = match &p.recurrence {
        Some(v) => recurrence(v)?,
        None => cur_series.recurrence,
    };
    let until = match &p.recurrence_until {
        Some(v) => v
            .as_deref()
            .map(|v| day(v, "recurrence_until"))
            .transpose()?,
        None => cur_series.until,
    };
    let title = p.title.as_deref().unwrap_or(&cur.title);
    let color = p.color.as_deref().unwrap_or(&cur.color);
    check(title, color, start, end, rec, until)?;

    let mut sets: Vec<(&str, JsValue)> = Vec::new();
    if let Some(v) = &p.title {
        sets.push(("title", v.as_str().into()));
    }
    if let Some(v) = &p.category {
        sets.push(("category", opt_text(v.as_deref())));
    }
    if let Some(v) = &p.color {
        sets.push(("color", v.as_str().into()));
    }
    if p.start_at.is_some() {
        sets.push(("start_at", format_wall(start).into()));
    }
    if p.end_at.is_some() {
        sets.push(("end_at", opt_text(end.map(format_wall).as_deref())));
    }
    if let Some(v) = &p.notes {
        sets.push(("notes", opt_text(v.as_deref())));
    }
    if p.recurrence.is_some() {
        sets.push(("recurrence", rec.as_str().into()));
    }
    if p.recurrence_until.is_some() {
        sets.push((
            "recurrence_until",
            opt_text(until.map(|u| u.to_string()).as_deref()),
        ));
    }
    let mut stmts = Vec::new();
    if !sets.is_empty() {
        let assigns: Vec<String> = sets
            .iter()
            .enumerate()
            .map(|(i, (col, _))| format!("{col} = ?{}", i + 1))
            .collect();
        let mut binds: Vec<JsValue> = sets.into_iter().map(|(_, v)| v).collect();
        binds.push(id.as_str().into());
        stmts.push(
            s.db.prepare(format!(
                "UPDATE calendar_events SET {} WHERE id = ?{}",
                assigns.join(", "),
                binds.len()
            ))
            .bind(&binds)?,
        );
    }
    stmts.push(query!(&s.db, SELECT_EVENT, id)?);
    let res = s.db.batch(stmts).await?;
    log_d1("PATCH /calendar/events/{id}", &res);
    res.last()
        .unwrap()
        .results::<EventRow>()?
        .pop()
        .map(Json)
        .ok_or(AppError::NotFound("Evento no encontrado"))
}

// ---------- DELETE /calendar/events/{id} ----------

/// Borra la serie entera (v1). Repetirlo da 204.
#[worker::send]
pub async fn remove(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = parse_uuid(&id)?;
    let res =
        s.db.batch(vec![query!(
            &s.db,
            "DELETE FROM calendar_events WHERE id = ?1",
            id
        )?])
        .await?;
    log_d1("DELETE /calendar/events/{id}", &res);
    Ok(StatusCode::NO_CONTENT)
}

// ---------- POST /calendar/import-ics ----------

/// ?1 eventos en JSON (`imported_json`). Los que ya existen, antes de escribir.
pub(crate) const EXISTING: &str = "SELECT COUNT(*) AS v FROM calendar_events \
     WHERE id IN (SELECT json_extract(value, '$.id') FROM json_each(?1))";

/// ?1 eventos en JSON · ?2 categoría · ?3 color · ?4 ahora. Un solo `INSERT` para todo el archivo:
/// D1 limita los parámetros por sentencia, no el tamaño de uno. Reimportar actualiza lo que viene
/// del archivo, color y categoría incluidos, como la v1.
pub(crate) const UPSERT: &str = "INSERT INTO calendar_events (id, title, category, color, start_at, \
     end_at, notes, recurrence, recurrence_until, ics_uid, created_at) \
     SELECT json_extract(value, '$.id'), json_extract(value, '$.title'), ?2, ?3, \
     json_extract(value, '$.start_at'), json_extract(value, '$.end_at'), \
     json_extract(value, '$.notes'), json_extract(value, '$.recurrence'), \
     json_extract(value, '$.recurrence_until'), json_extract(value, '$.ics_uid'), ?4 \
     FROM json_each(?1) WHERE true \
     ON CONFLICT (id) DO UPDATE SET title = excluded.title, category = excluded.category, \
     color = excluded.color, start_at = excluded.start_at, end_at = excluded.end_at, \
     notes = excluded.notes, recurrence = excluded.recurrence, \
     recurrence_until = excluded.recurrence_until";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IcsBody {
    content: String,
    color: Option<String>,
    /// Sin la clave, «Importado»; con `null`, sin categoría (v1).
    #[serde(default, deserialize_with = "present")]
    category: Option<Option<String>>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ImportOut {
    created: usize,
    updated: usize,
    events_in_file: usize,
    titles: Vec<String>,
    warnings: Vec<String>,
}

/// El id de un evento importado: el mismo `ics_uid` da siempre el mismo id.
pub(crate) fn import_id(ics_uid: &str) -> String {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("urn:grimoire:ics:{ics_uid}").as_bytes(),
    )
    .hyphenated()
    .to_string()
}

/// Los eventos del archivo listos para `UPSERT`, y los avisos de los que no valen. Un `until`
/// anterior al arranque lo deja pasar el lector (v1) pero no `validate`: se salta con aviso.
pub(crate) fn imported_json(
    imp: &ics::Import,
    color: &str,
) -> (serde_json::Value, HashSet<String>, Vec<String>) {
    let mut rows = Vec::new();
    let mut ids = HashSet::new();
    let mut warnings = Vec::new();
    for e in &imp.events {
        let fields = EventFields {
            title: &e.title,
            color,
            end: e.end,
            series: Series {
                start: e.start,
                recurrence: e.recurrence,
                until: e.until,
            },
        };
        if let Err(err) = validate(&fields) {
            warnings.push(format!("«{}»: {}; no se importó.", e.title, err.message()));
            continue;
        }
        let id = import_id(&e.ics_uid);
        ids.insert(id.clone());
        rows.push(serde_json::json!({
            "id": id,
            "title": e.title,
            "start_at": format_wall(e.start),
            "end_at": e.end.map(format_wall),
            "notes": e.notes,
            "recurrence": e.recurrence.as_str(),
            "recurrence_until": e.until.map(|u| u.to_string()),
            "ics_uid": e.ics_uid,
        }));
    }
    (serde_json::Value::Array(rows), ids, warnings)
}

/// Creados y actualizados como la v1: por evento, y un id repetido en el mismo archivo cuenta como
/// actualizado.
pub(crate) fn counts(rows: usize, distinct: usize, existing: usize) -> (usize, usize) {
    let created = distinct - existing;
    (created, rows - created)
}

#[worker::send]
pub async fn import(
    State(s): State<AppState>,
    json: Result<Json<IcsBody>, JsonRejection>,
) -> Result<Json<ImportOut>, AppError> {
    let b = body(json)?;
    let color = b.color.as_deref().unwrap_or(IMPORT_COLOR);
    if !is_hex_color(color) {
        return Err(AppError::Invalid("El color debe ser #rrggbb".into()));
    }
    let category = match b.category {
        None => Some(IMPORT_CATEGORY.to_owned()),
        Some(c) => c,
    };
    // `today` falla con una zona inválida: así la conversión de abajo no puede fallar
    today(&s.tz)?;
    let tz = s.tz.clone();
    let to_local = move |t: NaiveDateTime| {
        wall_clock_of_utc(t, &tz).unwrap_or_else(|e| {
            console_error!("hora UTC del .ics sin convertir: {e:?}");
            t
        })
    };
    let imp =
        ics::import(&b.content, &to_local).map_err(|e| AppError::Invalid(e.message().into()))?;
    let (rows, ids, skipped) = imported_json(&imp, color);
    let n = rows.as_array().map_or(0, Vec::len);
    let rows = rows.to_string();
    let res =
        s.db.batch(vec![
            query!(&s.db, EXISTING, rows)?,
            query!(&s.db, UPSERT, rows, category, color, now_utc())?,
        ])
        .await?;
    log_d1("POST /calendar/import-ics", &res);
    let existing = one::<Count>(&res[0])?.v as usize;
    let (created, updated) = counts(n, ids.len(), existing);
    let mut warnings = imp.warnings;
    warnings.extend(skipped);
    Ok(Json(ImportOut {
        created,
        updated,
        events_in_file: imp.events_in_file,
        titles: imp.titles,
        warnings,
    }))
}

#[cfg(test)]
mod tests {
    //! Las sentencias reales, contra SQLite (D1 es SQLite). Un `batch` se aplica como transacción.
    use super::*;
    use chrono::Duration;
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
            include_str!("../../../migrations/0010_quest_claims.sql"),
            include_str!("../../../migrations/0011_calendar_events.sql"),
        ))
        .unwrap();
        c
    }

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn insert(c: &Connection, id: &str, start: &str, rec: &str, until: Option<&str>) {
        c.execute(
            "INSERT INTO calendar_events (id, title, color, start_at, end_at, recurrence, \
             recurrence_until, created_at) VALUES (?1, ?1, '#9b7fc4', ?2, NULL, ?3, ?4, 'x')",
            params![id, start, rec, until],
        )
        .unwrap();
    }

    fn events(c: &Connection, sql: &str, from: &str, to: &str) -> Vec<EventRow> {
        let mut st = c.prepare(sql).unwrap();
        st.query_map([from, to], |r| {
            Ok(EventRow {
                id: r.get(0)?,
                title: r.get(1)?,
                category: r.get(2)?,
                color: r.get(3)?,
                start_at: r.get(4)?,
                end_at: r.get(5)?,
                notes: r.get(6)?,
                recurrence: r.get(7)?,
                recurrence_until: r.get(8)?,
            })
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    /// Lo que arma `read` con los eventos: las dos consultas y la expansión.
    fn read(c: &Connection, from: &str, to: &str) -> Vec<(String, String, bool)> {
        let mut rows = events(c, SINGLES, from, to);
        rows.extend(events(c, SERIES, from, to));
        expand(rows, d(from), d(to))
            .unwrap()
            .into_iter()
            .map(|o| (o.id, o.start_at, o.is_occurrence))
            .collect()
    }

    fn counts_of(c: &Connection, sql: &str, from: &str, to: &str) -> Vec<DayCount> {
        let mut st = c.prepare(sql).unwrap();
        st.query_map([from, to], |r| {
            Ok(DayCount {
                day: r.get(0)?,
                n: r.get(1)?,
            })
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    #[test]
    fn weekly_series_in_a_month_window() {
        let c = db();
        insert(
            &c,
            "clase",
            "2026-08-05T09:30",
            "weekly",
            Some("2026-11-28"),
        );
        insert(&c, "suelto", "2026-08-12T23:30", "none", None);
        insert(&c, "fuera", "2026-09-01T00:00", "none", None);
        let got = read(&c, "2026-08-01", "2026-08-31");
        let s = |id: &str, t: &str, occ: bool| (id.to_string(), t.to_string(), occ);
        assert_eq!(
            got,
            [
                s("clase", "2026-08-05T09:30", false),
                s("clase", "2026-08-12T09:30", true),
                s("suelto", "2026-08-12T23:30", false),
                s("clase", "2026-08-19T09:30", true),
                s("clase", "2026-08-26T09:30", true),
            ]
        );
        // el último minuto del último día entra; el primero del siguiente, no
        insert(&c, "borde", "2026-08-31T23:59", "none", None);
        assert!(
            read(&c, "2026-08-01", "2026-08-31")
                .iter()
                .any(|o| o.0 == "borde")
        );
        assert!(
            !read(&c, "2026-08-01", "2026-08-30")
                .iter()
                .any(|o| o.0 == "borde")
        );
    }

    #[test]
    fn ended_or_future_series_are_not_read() {
        let c = db();
        insert(
            &c,
            "acabada",
            "2026-08-05T09:30",
            "weekly",
            Some("2026-09-26"),
        );
        insert(&c, "futura", "2026-11-02T08:00", "daily", None);
        assert!(events(&c, SERIES, "2026-10-01", "2026-10-31").is_empty());
        // el día de `until` todavía cuenta
        assert_eq!(events(&c, SERIES, "2026-09-26", "2026-10-31").len(), 1);
    }

    #[test]
    fn occurrence_carries_series_start_and_end() {
        let c = db();
        c.execute(
            "INSERT INTO calendar_events (id, title, color, start_at, end_at, recurrence, created_at) \
             VALUES ('n', 'Noche', '#9b7fc4', '2026-08-05T23:00', '2026-08-06T01:00', 'weekly', 'x')",
            [],
        )
        .unwrap();
        let rows = events(&c, SERIES, "2026-08-10", "2026-08-16");
        let o = expand(rows, d("2026-08-10"), d("2026-08-16")).unwrap();
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].start_at, "2026-08-12T23:00");
        // cruza la medianoche: la duración se conserva
        assert_eq!(o[0].end_at.as_deref(), Some("2026-08-13T01:00"));
        assert_eq!(o[0].series_start, "2026-08-05T23:00");
        assert!(o[0].is_occurrence);
    }

    #[test]
    fn days_count_marks_tasks_and_due_by_local_day() {
        let c = db();
        c.execute_batch(
            "INSERT INTO habits (id, name, category, frequency, target_per_week, xp_reward, color, \
               created_at, active) VALUES \
               ('h1', 'a', 'Otro', 'daily', 7, 10, '#9b7fc4', '2026-08-01T00:00:00Z', 1), \
               ('h2', 'b', 'Otro', 'daily', 7, 10, '#9b7fc4', '2026-08-01T00:00:00Z', 0);
             INSERT INTO habit_logs (id, habit_id, completed_at, local_date) VALUES \
               ('l1', 'h1', '2026-08-06T04:30:00Z', '2026-08-05'), \
               ('l2', 'h2', '2026-08-05T15:00:00Z', '2026-08-05'), \
               ('l3', 'h1', '2026-08-07T15:00:00Z', '2026-08-07');
             INSERT INTO tasks (id, title, status, rank, completed_on, due_date, created_at) VALUES \
               ('t1', 'hecha', 'done', 'a', '2026-08-05', '2026-08-09', 'x'), \
               ('t2', 'abierta', 'todo', 'b', NULL, '2026-08-09', 'x'), \
               ('t3', 'fuera', 'todo', 'c', NULL, '2026-09-09', 'x');",
        )
        .unwrap();
        let (f, t) = ("2026-08-01", "2026-08-31");
        let days = merge_days(
            counts_of(&c, HABIT_DAYS, f, t),
            counts_of(&c, TASKS_DONE_DAYS, f, t),
            counts_of(&c, TASKS_DUE_DAYS, f, t),
        );
        let got: Vec<_> = days
            .iter()
            .map(|d| (d.date.as_str(), d.habit_marks, d.tasks_done, d.tasks_due))
            .collect();
        // el archivado cuenta; la tarea hecha no vence; la de septiembre queda fuera
        assert_eq!(
            got,
            [
                ("2026-08-05", 2, 1, 0),
                ("2026-08-07", 1, 0, 0),
                ("2026-08-09", 0, 0, 1),
            ]
        );
    }

    #[test]
    fn late_pomodoro_stays_on_its_local_day() {
        let c = db();
        // 23:30 en Bogotá es 04:30Z del día siguiente
        c.execute_batch(
            "INSERT INTO pomodoro_sessions (id, work_minutes, completed, started_at, finished_at, \
               local_date) VALUES \
               ('p1', 25, 1, '2026-08-06T04:05:00Z', '2026-08-06T04:30:00Z', '2026-08-05'), \
               ('p2', 25, 0, '2026-08-05T15:00:00Z', '2026-08-05T15:25:00Z', '2026-08-05');",
        )
        .unwrap();
        let mut st = c.prepare(SESSIONS).unwrap();
        let got: Vec<(String, String)> = st
            .query_map(["2026-08-05", "2026-08-05"], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        // la incompleta no se pinta
        assert_eq!(got, [("p1".to_string(), "2026-08-05".to_string())]);
    }

    fn bogota(t: NaiveDateTime) -> NaiveDateTime {
        t - Duration::hours(5)
    }

    /// Lo que hace `import` contra la base: `(created, updated)`.
    fn import_into(c: &mut Connection, text: &str, category: Option<&str>) -> (usize, usize) {
        let imp = ics::import(text, &bogota).unwrap();
        let (rows, ids, _) = imported_json(&imp, IMPORT_COLOR);
        let n = rows.as_array().unwrap().len();
        let rows = rows.to_string();
        let tx = c.transaction().unwrap();
        let existing: usize = tx.query_row(EXISTING, [&rows], |r| r.get(0)).unwrap();
        tx.execute(UPSERT, params![rows, category, IMPORT_COLOR, "ahora"])
            .unwrap();
        tx.commit().unwrap();
        counts(n, ids.len(), existing)
    }

    const SAMPLE: &str = "BEGIN:VCALENDAR
BEGIN:VEVENT
DTSTART;TZID=America/Bogota:20260805T093000
DTEND;TZID=America/Bogota:20260805T105000
SUMMARY:Astrof&iacute\\;sica
RRULE:FREQ=WEEKLY;UNTIL=20261128T225900;BYDAY=WE,FR
UID:evt-2
END:VEVENT
END:VCALENDAR
";

    #[test]
    fn reimporting_updates_instead_of_duplicating() {
        let mut c = db();
        assert_eq!(import_into(&mut c, SAMPLE, Some("Importado")), (2, 0));
        assert_eq!(import_into(&mut c, SAMPLE, Some("Importado")), (0, 2));
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM calendar_events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        // cambia el título en el origen: la misma fila, con el título nuevo
        let renamed = SAMPLE.replace("Astrof&iacute\\;sica", "Astrofísica II");
        assert_eq!(import_into(&mut c, &renamed, None), (0, 2));
        let rows = events(&c, SERIES, "2026-08-01", "2026-08-31");
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|r| r.title == "Astrofísica II" && r.category.is_none())
        );
        assert_eq!(rows[0].id, import_id("evt-2#2"));
        assert_eq!(rows[0].start_at, "2026-08-05T09:30");
        assert_eq!(rows[0].end_at.as_deref(), Some("2026-08-05T10:50"));
        assert_eq!(rows[0].recurrence_until.as_deref(), Some("2026-11-28"));
    }

    #[test]
    fn same_uid_twice_in_one_file_counts_like_v1() {
        let mut c = db();
        let twice = "BEGIN:VEVENT\nDTSTART:20261001T070000\nSUMMARY:a\nUID:x\nEND:VEVENT\n\
                     BEGIN:VEVENT\nDTSTART:20261002T070000\nSUMMARY:b\nUID:x\nEND:VEVENT\n";
        assert_eq!(import_into(&mut c, twice, None), (1, 1));
        let title: String = c
            .query_row("SELECT title FROM calendar_events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "b");
    }

    #[test]
    fn invalid_imported_event_is_skipped_with_a_warning() {
        let imp = ics::import(
            "BEGIN:VEVENT\nDTSTART:20261001T070000\nSUMMARY:mal\nRRULE:FREQ=DAILY;UNTIL=20260901\nUID:m\nEND:VEVENT\n",
            &bogota,
        )
        .unwrap();
        let (rows, ids, warnings) = imported_json(&imp, IMPORT_COLOR);
        assert_eq!(rows.as_array().unwrap().len(), 0);
        assert!(ids.is_empty());
        assert_eq!(
            warnings,
            ["«mal»: «hasta» no puede ser antes del primer evento; no se importó."]
        );
    }

    #[test]
    fn delete_twice_and_window_limits() {
        let c = db();
        insert(&c, "e", "2026-08-05T09:30", "none", None);
        for _ in 0..2 {
            c.execute("DELETE FROM calendar_events WHERE id = ?1", ["e"])
                .unwrap();
        }
        assert!(read(&c, "2026-08-01", "2026-08-31").is_empty());
        let w = |f: &str, t: &str| {
            window(&WindowQuery {
                from: f.into(),
                to: t.into(),
            })
        };
        assert!(w("2026-08-01", "2026-10-01").is_ok());
        assert!(matches!(
            w("2026-08-01", "2026-10-02"),
            Err(AppError::Invalid(_))
        ));
        assert!(matches!(
            w("2026-08-02", "2026-08-01"),
            Err(AppError::Invalid(_))
        ));
        assert!(matches!(w("ayer", "2026-08-01"), Err(AppError::Invalid(_))));
    }

    #[test]
    fn schema_rejects_bad_rows() {
        let c = db();
        let bad = |sql: &str| c.execute(sql, []).is_err();
        assert!(bad(
            "INSERT INTO calendar_events (id, title, color, start_at, created_at) \
             VALUES ('a', '  ', '#000000', '2026-08-05T09:30', 'x')"
        ));
        assert!(bad(
            "INSERT INTO calendar_events (id, title, color, start_at, recurrence, created_at) \
             VALUES ('a', 't', '#000000', '2026-08-05T09:30', 'monthly', 'x')"
        ));
    }
}
