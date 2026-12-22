//! Erario: asientos, cierre del mes, arcas, partidas, cercos y reliquias
//! (docs/tasks/fase-5-erario.md, 5.8.3). Las reglas están en `grimoire_domain::ledger`.
//!
//! Los asientos y el cierre pasan por la cola sin conexión (ADR 0008); lo demás exige conexión
//! (decisión 7). Ni conceptos ni montos en `console_log!` ni en `AppError::Internal`, que
//! `wrangler tail` muestra (decisión 9).

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::{Months, NaiveDate};
use grimoire_domain::achievements::{
    LedgerDayFacts, MonthCloseFacts, RelicFacts, earned_on_ledger_day, earned_on_month_close,
    earned_on_relic,
};
use grimoire_domain::ledger::month::{
    BudgetRow, Category, Month, MonthEntry, MonthSummary, can_close, effective_budgets,
    month_summary,
};
use grimoire_domain::ledger::{
    AccountKind, EntryFields, EntryKind, Flow, InvalidLedgerItem, LEDGER_DAY_XP, MONTH_CLOSE_XP,
    Movement, RELIC_XP, category_key, entry_xp, relic_saved, validate_account, validate_budget,
    validate_category, validate_entry, validate_goal,
};
use grimoire_domain::reviews::{InvalidRating, validate_rating};
use grimoire_domain::xp::{award_xp, pay_day};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use worker::{D1Result, query};

use crate::habits::{
    AchievementRow, UNLOCK_ACHIEVEMENTS, UnlockedAchievement, UserRow, body, parse_uuid,
};
use crate::stats::{Count, one};
use crate::training::PAY_USER;
use crate::{AppError, AppState, log_d1, now_utc, today};

#[cfg(test)]
mod tests;

const USER: &str = "SELECT id, xp FROM users LIMIT 1";
const UNLOCKED: &str = "SELECT key FROM achievements WHERE unlocked_at IS NOT NULL";

fn date(raw: &str, field: &str) -> Result<NaiveDate, AppError> {
    raw.parse()
        .map_err(|_| AppError::Invalid(format!("{field} inválida: «{raw}» (YYYY-MM-DD)")))
}

fn month(raw: &str) -> Result<Month, AppError> {
    Month::parse(raw).ok_or_else(|| AppError::Invalid(format!("Mes inválido: «{raw}» (AAAA-MM)")))
}

fn invalid_item(e: InvalidLedgerItem) -> AppError {
    AppError::Invalid(e.message().into())
}

fn changed(r: &D1Result) -> Result<bool, AppError> {
    Ok(r.meta()?.and_then(|m| m.changes).unwrap_or(0) > 0)
}

fn created_or_ok(created: bool) -> StatusCode {
    if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    }
}

fn user_and_unlocked(
    user: &D1Result,
    keys: &D1Result,
) -> Result<(UserRow, BTreeSet<String>), AppError> {
    let user = user
        .results::<UserRow>()?
        .pop()
        .ok_or_else(|| AppError::Internal("no hay usuario".into()))?;
    let unlocked = keys
        .results::<AchievementRow>()?
        .into_iter()
        .map(|r| r.key)
        .collect();
    Ok((user, unlocked))
}

#[derive(Deserialize)]
struct XpOnly {
    xp: i64,
}

#[derive(Deserialize)]
struct Amount {
    amount: i64,
}

fn paid(r: &D1Result) -> Result<i64, AppError> {
    Ok(r.results::<Amount>()?.iter().map(|a| a.amount).sum())
}

/// Lo que ganó una escritura: el XP que de verdad se sumó y todos los logros nuevos (fila 94).
#[derive(Serialize)]
pub struct Reward {
    xp_earned: i64,
    new_xp: i64,
    new_level: u32,
    title: &'static str,
    leveled_up: bool,
    achievements_unlocked: Vec<UnlockedAchievement>,
}

/// `final_xp` ya incluye `earned_xp`. `RETURNING` no garantiza orden: los logros van en el del
/// dominio (`earned`).
fn reward(
    final_xp: i64,
    earned_xp: i64,
    earned: &[&str],
    mut new: Vec<UnlockedAchievement>,
) -> Reward {
    let xp = award_xp(final_xp - earned_xp, earned_xp);
    Reward {
        xp_earned: xp.applied,
        new_xp: xp.new_xp,
        new_level: xp.new_level,
        title: xp.title,
        leveled_up: xp.leveled_up,
        achievements_unlocked: earned
            .iter()
            .filter_map(|k| {
                let i = new.iter().position(|r| r.key == *k)?;
                Some(new.swap_remove(i))
            })
            .collect(),
    }
}

// ---------- asientos ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryBody {
    /// Solo al crear: el id del cliente. En el `PUT` va en la ruta.
    id: Option<String>,
    /// Solo al crear: día local en que se pulsó guardar, que decide el XP del día (decisión 5).
    logged_on: Option<String>,
    kind: String,
    account_id: String,
    counter_account_id: Option<String>,
    category_id: Option<String>,
    goal_id: Option<String>,
    amount_minor: i64,
    local_date: String,
    concept: String,
}

/// El asiento con sus ids ya normalizados; falta contrastarlo con la base (`check_entry`).
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub id: String,
    pub kind: EntryKind,
    pub account_id: String,
    pub counter_account_id: Option<String>,
    pub category_id: Option<String>,
    pub goal_id: Option<String>,
    pub amount_minor: i64,
    pub local_date: NaiveDate,
    pub concept: String,
}

fn parse_entry(id: &str, b: EntryBody) -> Result<Entry, AppError> {
    let uuid = |v: Option<&str>| v.map(parse_uuid).transpose();
    Ok(Entry {
        id: parse_uuid(id)?,
        kind: EntryKind::parse(&b.kind).ok_or_else(|| {
            AppError::Invalid(format!("Tipo de asiento desconocido: «{}»", b.kind))
        })?,
        account_id: parse_uuid(&b.account_id)?,
        counter_account_id: uuid(b.counter_account_id.as_deref())?,
        category_id: uuid(b.category_id.as_deref())?,
        goal_id: uuid(b.goal_id.as_deref())?,
        amount_minor: b.amount_minor,
        local_date: date(&b.local_date, "Fecha del asiento")?,
        concept: b.concept,
    })
}

/// Lo ahorrado en la reliquia `g`: `ledger::relic_saved` en SQL. `$and` filtra más los asientos.
macro_rules! saved {
    ($and:literal) => {
        concat!(
            "COALESCE((SELECT SUM(CASE WHEN e.counter_account_id = g.account_id \
             THEN e.amount_minor ELSE -e.amount_minor END) \
             FROM ledger_entries e WHERE e.goal_id = g.id",
            $and,
            "), 0)"
        )
    };
}

/// ?1 arca · ?2 destino · ?3 partida · ?4 reliquia · ?5 asiento. Siempre una fila. Lo ahorrado va sin
/// este asiento: al editar, su versión vieja no cuenta. Un arca archivada vale (decisión 7).
pub(crate) const REFS: &str = concat!(
    "SELECT EXISTS (SELECT 1 FROM ledger_accounts WHERE id = ?1) AS account, \
     EXISTS (SELECT 1 FROM ledger_accounts WHERE id = ?2) AS counter, \
     (SELECT kind FROM ledger_categories WHERE id = ?3) AS category_kind, \
     g.account_id AS goal_account_id, COALESCE(g.target_minor, 0) AS goal_target, \
     g.achieved_at IS NOT NULL AS goal_sealed, ",
    saved!(" AND e.id <> ?5"),
    " AS goal_saved FROM (SELECT 1) LEFT JOIN ledger_goals g ON g.id = ?4"
);

#[derive(Deserialize)]
pub(crate) struct Refs {
    pub account: i64,
    pub counter: i64,
    pub category_kind: Option<String>,
    pub goal_account_id: Option<String>,
    pub goal_target: i64,
    pub goal_sealed: i64,
    pub goal_saved: i64,
}

/// Que lo que nombra exista (404) y las reglas del dominio (422). Recorta el concepto.
pub(crate) fn check_entry(e: &mut Entry, r: &Refs, today: NaiveDate) -> Result<(), AppError> {
    if r.account == 0 {
        return Err(AppError::NotFound("Arca no encontrada"));
    }
    if e.counter_account_id.is_some() && r.counter == 0 {
        return Err(AppError::NotFound("Arca de destino no encontrada"));
    }
    if e.category_id.is_some() && r.category_kind.is_none() {
        return Err(AppError::NotFound("Partida no encontrada"));
    }
    if e.goal_id.is_some() && r.goal_account_id.is_none() {
        return Err(AppError::NotFound("Reliquia no encontrada"));
    }
    let concept = validate_entry(
        &EntryFields {
            kind: e.kind,
            amount_minor: e.amount_minor,
            local_date: e.local_date,
            concept: &e.concept,
            account_id: &e.account_id,
            counter_account_id: e.counter_account_id.as_deref(),
            category_flow: r.category_kind.as_deref().map(flow_of).transpose()?,
            goal_account_id: r.goal_account_id.as_deref(),
        },
        today,
    )
    .map_err(|e| AppError::Invalid(e.message().into()))?
    .to_owned();
    e.concept = concept;
    Ok(())
}

fn flow_of(raw: &str) -> Result<Flow, AppError> {
    Flow::parse(raw).ok_or_else(|| AppError::Internal("tipo de partida inesperado".into()))
}

pub(crate) const ENTRY_EXISTS: &str = "SELECT COUNT(*) AS v FROM ledger_entries WHERE id = ?1";
/// ?1 día del acto, o `NULL` al editar
pub(crate) const DAY_PAID: &str = "SELECT EXISTS (SELECT 1 FROM xp_log \
     WHERE source = 'ledger_day' AND source_id = ?1) AS v";
pub(crate) const LEDGER_DAYS: &str = "SELECT COUNT(*) AS v FROM xp_log WHERE source = 'ledger_day'";
pub(crate) const SEALED_RELICS: &str =
    "SELECT COUNT(*) AS v FROM ledger_goals WHERE achieved_at IS NOT NULL";

/// Lo leído antes de escribir un asiento.
pub(crate) struct EntryState {
    pub user_xp: i64,
    /// El día ya pagó, o no toca pagarlo (editar).
    pub day_paid: bool,
    pub ledger_days: u32,
    pub sealed_relics: u32,
    pub unlocked: BTreeSet<String>,
}

/// Los logros nuevos de esta escritura. El pago y el sello los decide el SQL; esto se adelanta para
/// evaluarlos en el mismo `batch`, como en Entrenamiento.
pub(crate) fn plan_entry(e: &Entry, r: &Refs, st: &EntryState) -> Vec<&'static str> {
    let seals = match (&e.goal_id, &r.goal_account_id) {
        (Some(goal), Some(goal_account)) if r.goal_sealed == 0 => {
            let this = Movement {
                kind: e.kind,
                account_id: &e.account_id,
                counter_account_id: e.counter_account_id.as_deref(),
                goal_id: Some(goal),
                amount_minor: e.amount_minor,
            };
            r.goal_saved + relic_saved(goal, goal_account, &[this]) >= r.goal_target
        }
        _ => false,
    };
    let level = award_xp(st.user_xp, entry_xp(st.day_paid, seals)).new_level;
    let mut earned = Vec::new();
    if !st.day_paid {
        earned.extend(earned_on_ledger_day(LedgerDayFacts {
            level,
            days: st.ledger_days + 1,
        }));
    }
    if seals {
        earned.extend(earned_on_relic(RelicFacts {
            level,
            sealed_relics: st.sealed_relics + 1,
        }));
    }
    let mut seen = BTreeSet::new();
    earned.retain(|k| seen.insert(*k) && !st.unlocked.contains(*k));
    earned
}

/// ?1 id · ?2 tipo · ?3 arca · ?4 destino · ?5 partida · ?6 reliquia · ?7 monto · ?8 día · ?9 concepto
/// · ?10 instante
pub(crate) const INSERT_ENTRY: &str = "INSERT INTO ledger_entries (id, kind, account_id, \
     counter_account_id, category_id, goal_id, amount_minor, local_date, concept, created_at) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT (id) DO NOTHING";
/// Los mismos parámetros, sin el instante. Si otro dispositivo lo borró, no lo resucita.
pub(crate) const UPDATE_ENTRY: &str = "UPDATE ledger_entries SET kind = ?2, account_id = ?3, \
     counter_account_id = ?4, category_id = ?5, goal_id = ?6, amount_minor = ?7, local_date = ?8, \
     concept = ?9 WHERE id = ?1";
/// ?1 id de `xp_log` · ?2 día del acto · ?3 XP · ?4 instante. El pago se decide en SQL: dos
/// asientos del mismo día que se cruzan pagan una vez. Sin día (editar) no paga.
pub(crate) const GRANT_DAY: &str = "INSERT INTO xp_log (id, source, source_id, amount, created_at) \
     SELECT ?1, 'ledger_day', ?2, ?3, ?4 WHERE ?2 IS NOT NULL AND NOT EXISTS \
     (SELECT 1 FROM xp_log WHERE source = 'ledger_day' AND source_id = ?2) RETURNING amount";
/// ?1 instante · ?2 reliquia o `NULL`. Tras escribir el asiento; nunca reabre.
pub(crate) const SEAL_RELIC: &str = concat!(
    "UPDATE ledger_goals AS g SET achieved_at = ?1 \
     WHERE g.id = ?2 AND g.achieved_at IS NULL AND ",
    saved!(""),
    " >= g.target_minor"
);
/// ?1 id de `xp_log` · ?2 XP · ?3 instante · ?4 reliquia o `NULL`. 50 planos si la selló esta
/// escritura (mismo instante), una vez por reliquia (`mark_id` = su id).
pub(crate) const GRANT_RELIC: &str = "INSERT INTO xp_log \
     (id, source, source_id, amount, created_at, mark_id) \
     SELECT ?1, 'relic', g.id, ?2, ?3, g.id FROM ledger_goals g \
     WHERE g.id = ?4 AND g.achieved_at = ?3 \
     AND NOT EXISTS (SELECT 1 FROM xp_log x WHERE x.mark_id = g.id) RETURNING amount";
pub(crate) const SELECT_ENTRY: &str = "SELECT id, kind, account_id, counter_account_id, \
     category_id, goal_id, amount_minor, local_date, concept, created_at \
     FROM ledger_entries WHERE id = ?1";

#[derive(Deserialize, Serialize)]
pub struct EntryRow {
    id: String,
    kind: String,
    account_id: String,
    counter_account_id: Option<String>,
    category_id: Option<String>,
    goal_id: Option<String>,
    amount_minor: i64,
    local_date: String,
    concept: String,
    created_at: String,
}

#[derive(Serialize)]
pub struct EntrySaved {
    entry: EntryRow,
    #[serde(flatten)]
    reward: Reward,
}

/// Escribe el asiento, el XP del día, el sello de la reliquia y los logros en un `batch`.
/// `pay_on` es el día que se paga al crear; `None` es editar.
async fn save_entry(
    s: &AppState,
    mut e: Entry,
    pay_on: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<(StatusCode, Json<EntrySaved>), AppError> {
    let day = pay_on.map(|d| d.to_string());
    let res =
        s.db.batch(vec![
            s.db.prepare(USER),
            s.db.prepare(UNLOCKED),
            query!(&s.db, ENTRY_EXISTS, e.id)?,
            query!(
                &s.db,
                REFS,
                e.account_id,
                e.counter_account_id,
                e.category_id,
                e.goal_id,
                e.id
            )?,
            query!(&s.db, DAY_PAID, day)?,
            s.db.prepare(LEDGER_DAYS),
            s.db.prepare(SEALED_RELICS),
            query!(&s.db, SELECT_ENTRY, e.id)?,
        ])
        .await?;
    log_d1("asiento: estado", &res);
    let (user, unlocked) = user_and_unlocked(&res[0], &res[1])?;
    let exists = one::<Count>(&res[2])?.v > 0;
    if exists && pay_on.is_some() {
        // reintento de la cola: ya está, no se paga ni se escribe nada
        return Ok((
            StatusCode::OK,
            Json(EntrySaved {
                entry: one(&res[7])?,
                reward: reward(user.xp, 0, &[], Vec::new()),
            }),
        ));
    }
    if !exists && pay_on.is_none() {
        return Err(AppError::NotFound("Asiento no encontrado"));
    }
    let refs = one::<Refs>(&res[3])?;
    check_entry(&mut e, &refs, today)?;
    let earned = plan_entry(
        &e,
        &refs,
        &EntryState {
            user_xp: user.xp,
            day_paid: pay_on.is_none() || one::<Count>(&res[4])?.v != 0,
            ledger_days: one::<Count>(&res[5])?.v,
            sealed_relics: one::<Count>(&res[6])?.v,
            unlocked,
        },
    );

    let now = now_utc();
    let (day_xp, relic_xp) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let (kind, on) = (e.kind.as_str(), e.local_date.to_string());
    let write = if pay_on.is_some() {
        query!(
            &s.db,
            INSERT_ENTRY,
            e.id,
            kind,
            e.account_id,
            e.counter_account_id,
            e.category_id,
            e.goal_id,
            e.amount_minor,
            on,
            e.concept,
            now
        )?
    } else {
        query!(
            &s.db,
            UPDATE_ENTRY,
            e.id,
            kind,
            e.account_id,
            e.counter_account_id,
            e.category_id,
            e.goal_id,
            e.amount_minor,
            on,
            e.concept
        )?
    };
    let mut writes = vec![
        write,
        query!(&s.db, GRANT_DAY, day_xp, day, LEDGER_DAY_XP, now)?,
        query!(&s.db, SEAL_RELIC, now, e.goal_id)?,
        query!(&s.db, GRANT_RELIC, relic_xp, RELIC_XP, now, e.goal_id)?,
        query!(
            &s.db,
            PAY_USER,
            serde_json::json!([day_xp, relic_xp]).to_string(),
            user.id
        )?,
        query!(&s.db, SELECT_ENTRY, e.id)?,
        s.db.prepare("SELECT xp FROM users LIMIT 1"),
    ];
    if !earned.is_empty() {
        writes.push(query!(
            &s.db,
            UNLOCK_ACHIEVEMENTS,
            now,
            serde_json::json!(earned).to_string()
        )?);
    }
    let res = s.db.batch(writes).await?;
    log_d1("asiento: escritura", &res);
    // si otro dispositivo lo borró entre las dos tandas, el `UPDATE` no encontró nada
    let entry = res[5]
        .results::<EntryRow>()?
        .pop()
        .ok_or(AppError::NotFound("Asiento no encontrado"))?;
    let created = pay_on.is_some() && changed(&res[0])?;
    let new = match res.get(7) {
        Some(r) => r.results()?,
        None => Vec::new(),
    };
    Ok((
        created_or_ok(created),
        Json(EntrySaved {
            entry,
            // lo que de verdad se pagó: si otro asiento del día pagó en medio, aquí no
            reward: reward(
                one::<XpOnly>(&res[6])?.xp,
                paid(&res[1])? + paid(&res[3])?,
                &earned,
                new,
            ),
        }),
    ))
}

/// Repetir el id devuelve el asiento guardado (200) sin pagar ni duplicar nada.
#[worker::send]
pub async fn create_entry(
    State(s): State<AppState>,
    json: Result<Json<EntryBody>, JsonRejection>,
) -> Result<(StatusCode, Json<EntrySaved>), AppError> {
    let b = body(json)?;
    let (Some(id), Some(logged_on)) = (b.id.clone(), b.logged_on.as_deref()) else {
        return Err(AppError::Invalid("Faltan id o logged_on".into()));
    };
    let today = today(&s.tz)?;
    let day = pay_day(date(logged_on, "logged_on")?, today);
    save_entry(&s, parse_entry(&id, b)?, Some(day), today).await
}

/// Reemplaza el asiento completo. No paga el día, pero puede sellar una reliquia (fila 87).
#[worker::send]
pub async fn update_entry(
    State(s): State<AppState>,
    Path(id): Path<String>,
    json: Result<Json<EntryBody>, JsonRejection>,
) -> Result<(StatusCode, Json<EntrySaved>), AppError> {
    let b = body(json)?;
    if b.id.is_some() || b.logged_on.is_some() {
        return Err(AppError::Invalid(
            "id y logged_on solo valen al crear".into(),
        ));
    }
    let today = today(&s.tz)?;
    save_entry(&s, parse_entry(&id, b)?, None, today).await
}

/// No devuelve XP ni reabre una reliquia sellada (v1). Repetirlo da 204.
#[worker::send]
pub async fn remove_entry(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = parse_uuid(&id)?;
    let res =
        s.db.batch(vec![query!(
            &s.db,
            "DELETE FROM ledger_entries WHERE id = ?1",
            id
        )?])
        .await?;
    log_d1("DELETE /ledger/entries/{id}", &res);
    Ok(StatusCode::NO_CONTENT)
}

// ---------- PUT /ledger/reviews/{month} ----------

/// ?1 primer día · ?2 último
pub(crate) const MONTH_ENTRIES: &str = "SELECT id, kind, account_id, counter_account_id, \
     category_id, goal_id, amount_minor, local_date, concept, created_at \
     FROM ledger_entries WHERE local_date BETWEEN ?1 AND ?2 ORDER BY local_date DESC, id DESC";
pub(crate) const CATEGORIES: &str = "SELECT id, name, kind, color, archived, created_at \
     FROM ledger_categories ORDER BY kind, name_key";
/// ?1 mes. La fila que rige en cada partida: una búsqueda por partida en la clave primaria
/// (`CROSS JOIN` fija el orden: sin él, SQLite recorre todos los cercos). Trae los 0; los descarta el
/// dominio.
pub(crate) const BUDGETS: &str = "SELECT b.category_id, b.month, b.amount_minor \
     FROM ledger_categories c CROSS JOIN ledger_budgets b ON b.category_id = c.id AND b.month = \
     (SELECT x.month FROM ledger_budgets x WHERE x.category_id = c.id AND x.month <= ?1 \
      ORDER BY x.month DESC LIMIT 1)";

#[derive(Deserialize)]
pub(crate) struct BudgetDbRow {
    pub category_id: String,
    pub month: String,
    pub amount_minor: i64,
}

fn budget_rows(rows: &[BudgetDbRow]) -> Result<Vec<BudgetRow<'_>>, AppError> {
    rows.iter()
        .map(|b| {
            Ok(BudgetRow {
                category_id: &b.category_id,
                month: Month::parse(&b.month)
                    .ok_or_else(|| AppError::Internal("mes de cerco inesperado".into()))?,
                amount_minor: b.amount_minor,
            })
        })
        .collect()
}

/// `ledger::month::month_summary` con las filas de la base.
pub(crate) fn summarize<'a>(
    entries: &'a [EntryRow],
    categories: &'a [CategoryRow],
    budgets: &'a [BudgetDbRow],
    month: Month,
    today: NaiveDate,
) -> Result<MonthSummary<'a>, AppError> {
    let entries = entries
        .iter()
        .map(|e| {
            Ok(MonthEntry {
                kind: EntryKind::parse(&e.kind)
                    .ok_or_else(|| AppError::Internal("tipo de asiento inesperado".into()))?,
                local_date: date(&e.local_date, "local_date")?,
                category_id: e.category_id.as_deref(),
                amount_minor: e.amount_minor,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    let categories = categories
        .iter()
        .map(|c| {
            Ok(Category {
                id: &c.id,
                flow: flow_of(&c.kind)?,
                archived: c.archived != 0,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(month_summary(
        &entries,
        &categories,
        &budget_rows(budgets)?,
        month,
        today,
    ))
}

/// ?1 mes
pub(crate) const REVIEW: &str = "SELECT id, month, what_worked, what_leaked, next_change, rating, \
     budget_total_minor, spent_minor, unclassified_count, created_at, updated_at \
     FROM ledger_month_reviews WHERE month = ?1";
/// ?1 mes: los otros cierres, y cuántos congelaron 0 sin partida.
pub(crate) const OTHER_REVIEWS: &str = "SELECT COUNT(*) AS closed, \
     COUNT(CASE WHEN unclassified_count = 0 THEN 1 END) AS clean \
     FROM ledger_month_reviews WHERE month <> ?1";

#[derive(Deserialize, Serialize)]
pub struct MonthReviewRow {
    id: String,
    month: String,
    what_worked: Option<String>,
    what_leaked: Option<String>,
    next_change: Option<String>,
    rating: Option<i64>,
    /// Las cifras del primer cierre.
    budget_total_minor: i64,
    spent_minor: i64,
    unclassified_count: i64,
    created_at: String,
    updated_at: String,
}

#[derive(Deserialize)]
pub(crate) struct OtherReviews {
    pub closed: u32,
    pub clean: u32,
}

/// Los logros nuevos del primer cierre de un mes.
pub(crate) fn plan_close(
    user_xp: i64,
    others: &OtherReviews,
    unclassified: usize,
    unlocked: &BTreeSet<String>,
) -> Vec<&'static str> {
    let mut earned = earned_on_month_close(MonthCloseFacts {
        level: award_xp(user_xp, MONTH_CLOSE_XP).new_level,
        months_closed: others.closed + 1,
        any_clean: others.clean > 0 || unclassified == 0,
    });
    earned.retain(|k| !unlocked.contains(*k));
    earned
}

/// ?1 id · ?2 mes · ?3–?5 textos · ?6 nota · ?7 asignado · ?8 gastado · ?9 sin partida · ?10 instante.
/// Editar cambia los textos y la nota: ni el id ni las cifras.
pub(crate) const UPSERT_REVIEW: &str = "INSERT INTO ledger_month_reviews \
     (id, month, what_worked, what_leaked, next_change, rating, budget_total_minor, spent_minor, \
     unclassified_count, created_at, updated_at) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10) \
     ON CONFLICT (month) DO UPDATE SET what_worked = excluded.what_worked, \
     what_leaked = excluded.what_leaked, next_change = excluded.next_change, \
     rating = excluded.rating, updated_at = excluded.updated_at";
/// ?1 id de `xp_log` · ?2 XP · ?3 mes · ?4 instante. Paga solo la escritura que creó el
/// cierre (mismo instante); editarlo, no.
pub(crate) const GRANT_REVIEW: &str = "INSERT INTO xp_log \
     (id, source, source_id, amount, created_at, mark_id) \
     SELECT ?1, 'ledger_month_close', r.id, ?2, ?4, r.id FROM ledger_month_reviews r \
     WHERE r.month = ?3 AND r.created_at = ?4 AND NOT EXISTS (SELECT 1 FROM xp_log WHERE mark_id = r.id) \
     RETURNING amount";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewBody {
    /// Id del cierre, del cliente. Si el mes ya está cerrado, se conserva el que hay.
    id: String,
    what_worked: Option<String>,
    what_leaked: Option<String>,
    next_change: Option<String>,
    rating: Option<i64>,
}

#[derive(Serialize)]
pub struct ReviewSaved {
    review: MonthReviewRow,
    #[serde(flatten)]
    reward: Reward,
}

/// Cierra el mes (30 XP, una vez) o corrige los textos de un cierre ya hecho.
#[worker::send]
pub async fn save_review(
    State(s): State<AppState>,
    Path(raw): Path<String>,
    json: Result<Json<ReviewBody>, JsonRejection>,
) -> Result<Json<ReviewSaved>, AppError> {
    let m = month(&raw)?;
    let b = body(json)?;
    let id = parse_uuid(&b.id)?;
    validate_rating(b.rating)
        .map_err(|InvalidRating| AppError::Invalid("La nota va de 1 a 5".into()))?;
    let today = today(&s.tz)?;
    let key = m.to_string();
    let res =
        s.db.batch(vec![
            s.db.prepare(USER),
            s.db.prepare(UNLOCKED),
            query!(&s.db, REVIEW, key)?,
            query!(&s.db, OTHER_REVIEWS, key)?,
            query!(
                &s.db,
                MONTH_ENTRIES,
                m.first().to_string(),
                m.last().to_string()
            )?,
            s.db.prepare(CATEGORIES),
            query!(&s.db, BUDGETS, key)?,
        ])
        .await?;
    log_d1("PUT /ledger/reviews: estado", &res);
    let (user, unlocked) = user_and_unlocked(&res[0], &res[1])?;
    let closing = res[2].results::<MonthReviewRow>()?.is_empty();
    let (entries, categories, budgets) = (
        res[4].results::<EntryRow>()?,
        res[5].results::<CategoryRow>()?,
        res[6].results::<BudgetDbRow>()?,
    );
    let sum = summarize(&entries, &categories, &budgets, m, today)?;
    let earned = if closing {
        can_close(m, sum.entry_count, today).map_err(|e| AppError::Invalid(e.message().into()))?;
        plan_close(user.xp, &one(&res[3])?, sum.unclassified_count, &unlocked)
    } else {
        Vec::new()
    };

    let now = now_utc();
    let xp_id = Uuid::now_v7().to_string();
    let mut writes = vec![
        query!(
            &s.db,
            UPSERT_REVIEW,
            id,
            key,
            b.what_worked,
            b.what_leaked,
            b.next_change,
            b.rating,
            sum.budget_total_minor,
            sum.expense_minor,
            sum.unclassified_count as i64,
            now
        )?,
        query!(&s.db, GRANT_REVIEW, xp_id, MONTH_CLOSE_XP, key, now)?,
        query!(
            &s.db,
            PAY_USER,
            serde_json::json!([xp_id]).to_string(),
            user.id
        )?,
        query!(&s.db, REVIEW, key)?,
        s.db.prepare("SELECT xp FROM users LIMIT 1"),
    ];
    if !earned.is_empty() {
        writes.push(query!(
            &s.db,
            UNLOCK_ACHIEVEMENTS,
            now,
            serde_json::json!(earned).to_string()
        )?);
    }
    let res = s.db.batch(writes).await?;
    log_d1("PUT /ledger/reviews: escritura", &res);
    let new = match res.get(5) {
        Some(r) => r.results()?,
        None => Vec::new(),
    };
    Ok(Json(ReviewSaved {
        review: one(&res[3])?,
        reward: reward(one::<XpOnly>(&res[4])?.xp, paid(&res[1])?, &earned, new),
    }))
}

// ---------- arcas ----------

/// Las columnas de un arca con su saldo: `ledger::balance` en SQL. Cada suma va por un índice que la
/// cubre. `$tail` va tras `FROM … a`.
macro_rules! account_select {
    ($tail:literal) => {
        concat!(
            "SELECT a.id, a.name, a.kind, a.opening_minor, a.color, a.archived, a.created_at, \
             a.opening_minor \
             + COALESCE((SELECT SUM(CASE e.kind WHEN 'income' THEN e.amount_minor \
                ELSE -e.amount_minor END) FROM ledger_entries e WHERE e.account_id = a.id), 0) \
             + COALESCE((SELECT SUM(e.amount_minor) FROM ledger_entries e \
                WHERE e.counter_account_id = a.id), 0) AS balance_minor \
             FROM ledger_accounts a ",
            $tail
        )
    };
}
pub(crate) const SELECT_ACCOUNT: &str = account_select!("WHERE a.id = ?1");

#[derive(Deserialize)]
pub(crate) struct AccountRow {
    id: String,
    name: String,
    kind: String,
    opening_minor: i64,
    color: String,
    archived: i64,
    created_at: String,
    balance_minor: i64,
}

#[derive(Serialize)]
pub struct AccountOut {
    id: String,
    name: String,
    kind: String,
    opening_minor: i64,
    color: String,
    archived: bool,
    created_at: String,
    balance_minor: i64,
}

impl From<AccountRow> for AccountOut {
    fn from(a: AccountRow) -> Self {
        Self {
            id: a.id,
            name: a.name,
            kind: a.kind,
            opening_minor: a.opening_minor,
            color: a.color,
            archived: a.archived != 0,
            created_at: a.created_at,
            balance_minor: a.balance_minor,
        }
    }
}

fn account_kind(raw: &str) -> Result<&'static str, AppError> {
    AccountKind::parse(raw)
        .map(AccountKind::as_str)
        .ok_or_else(|| AppError::Invalid(format!("Tipo de arca desconocido: «{raw}»")))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAccount {
    id: String,
    name: String,
    kind: String,
    opening_minor: i64,
    color: String,
}

/// ?1 id · ?2 nombre · ?3 tipo · ?4 apertura · ?5 color · ?6 instante
pub(crate) const INSERT_ACCOUNT: &str = "INSERT INTO ledger_accounts \
     (id, name, kind, opening_minor, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
     ON CONFLICT (id) DO NOTHING";

#[worker::send]
pub async fn create_account(
    State(s): State<AppState>,
    json: Result<Json<NewAccount>, JsonRejection>,
) -> Result<(StatusCode, Json<AccountOut>), AppError> {
    let a = body(json)?;
    let id = parse_uuid(&a.id)?;
    let kind = account_kind(&a.kind)?;
    let name = validate_account(&a.name, a.opening_minor, &a.color).map_err(invalid_item)?;
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                INSERT_ACCOUNT,
                id,
                name,
                kind,
                a.opening_minor,
                a.color,
                now_utc()
            )?,
            query!(&s.db, SELECT_ACCOUNT, id)?,
        ])
        .await?;
    log_d1("POST /ledger/accounts", &res);
    Ok((
        created_or_ok(changed(&res[0])?),
        Json(one::<AccountRow>(&res[1])?.into()),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountPatch {
    name: Option<String>,
    kind: Option<String>,
    opening_minor: Option<i64>,
    color: Option<String>,
    /// `false` la restaura.
    archived: Option<bool>,
}

/// ?1 id · ?2 nombre · ?3 tipo · ?4 apertura · ?5 color · ?6 archivada. `NULL` deja lo que hay.
pub(crate) const UPDATE_ACCOUNT: &str = "UPDATE ledger_accounts SET name = COALESCE(?2, name), \
     kind = COALESCE(?3, kind), opening_minor = COALESCE(?4, opening_minor), \
     color = COALESCE(?5, color), archived = COALESCE(?6, archived) WHERE id = ?1";

#[worker::send]
pub async fn update_account(
    State(s): State<AppState>,
    Path(id): Path<String>,
    json: Result<Json<AccountPatch>, JsonRejection>,
) -> Result<Json<AccountOut>, AppError> {
    let id = parse_uuid(&id)?;
    let p = body(json)?;
    let kind = p.kind.as_deref().map(account_kind).transpose()?;
    let res = s.db.batch(vec![query!(&s.db, SELECT_ACCOUNT, id)?]).await?;
    log_d1("PATCH /ledger/accounts: estado", &res);
    let now = res[0]
        .results::<AccountRow>()?
        .pop()
        .ok_or(AppError::NotFound("Arca no encontrada"))?;
    // se valida como quedaría; se escribe solo lo que vino
    let name = validate_account(
        p.name.as_deref().unwrap_or(&now.name),
        p.opening_minor.unwrap_or(now.opening_minor),
        p.color.as_deref().unwrap_or(&now.color),
    )
    .map_err(invalid_item)?;
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                UPDATE_ACCOUNT,
                id,
                p.name.as_ref().map(|_| name),
                kind,
                p.opening_minor,
                p.color,
                p.archived.map(i64::from)
            )?,
            query!(&s.db, SELECT_ACCOUNT, id)?,
        ])
        .await?;
    log_d1("PATCH /ledger/accounts: escritura", &res);
    res[1]
        .results::<AccountRow>()?
        .pop()
        .map(|a| Json(a.into()))
        .ok_or(AppError::NotFound("Arca no encontrada"))
}

macro_rules! account_used {
    () => {
        "(EXISTS (SELECT 1 FROM ledger_entries WHERE account_id = ?1) \
          OR EXISTS (SELECT 1 FROM ledger_entries WHERE counter_account_id = ?1) \
          OR EXISTS (SELECT 1 FROM ledger_goals WHERE account_id = ?1))"
    };
}
pub(crate) const ARCHIVE_USED_ACCOUNT: &str = concat!(
    "UPDATE ledger_accounts SET archived = 1 WHERE id = ?1 AND ",
    account_used!()
);
pub(crate) const DELETE_UNUSED_ACCOUNT: &str = concat!(
    "DELETE FROM ledger_accounts WHERE id = ?1 AND NOT ",
    account_used!()
);

/// Un arca con asientos o reliquias se archiva; si no, se borra (v1; las reliquias, fila 85).
/// Repetirlo da 204.
#[worker::send]
pub async fn remove_account(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    archive_or_delete(&s, "arca", &id, ARCHIVE_USED_ACCOUNT, DELETE_UNUSED_ACCOUNT).await
}

async fn archive_or_delete(
    s: &AppState,
    what: &str,
    id: &str,
    archive: &str,
    delete: &str,
) -> Result<StatusCode, AppError> {
    let id = parse_uuid(id)?;
    let res =
        s.db.batch(vec![
            query!(&s.db, archive, id)?,
            query!(&s.db, delete, id)?,
        ])
        .await?;
    log_d1(&format!("DELETE {what}"), &res);
    Ok(StatusCode::NO_CONTENT)
}

// ---------- partidas ----------

#[derive(Deserialize)]
pub(crate) struct CategoryRow {
    pub id: String,
    name: String,
    pub kind: String,
    color: String,
    pub archived: i64,
    created_at: String,
}

#[derive(Serialize)]
pub struct CategoryOut {
    id: String,
    name: String,
    kind: String,
    color: String,
    archived: bool,
    created_at: String,
}

impl From<CategoryRow> for CategoryOut {
    fn from(c: CategoryRow) -> Self {
        Self {
            id: c.id,
            name: c.name,
            kind: c.kind,
            color: c.color,
            archived: c.archived != 0,
            created_at: c.created_at,
        }
    }
}

const SELECT_CATEGORY: &str = "SELECT id, name, kind, color, archived, created_at \
     FROM ledger_categories WHERE id = ?1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCategory {
    id: String,
    name: String,
    kind: String,
    color: String,
}

/// ?1 id · ?2 nombre · ?3 clave · ?4 tipo · ?5 color · ?6 instante. Ni repite el id ni el nombre.
pub(crate) const INSERT_CATEGORY: &str = "INSERT INTO ledger_categories \
     (id, name, name_key, kind, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
     ON CONFLICT DO NOTHING";
/// ?1 tipo · ?2 clave
pub(crate) const SAME_NAME: &str = "SELECT id, name, kind, color, archived, created_at \
     FROM ledger_categories WHERE kind = ?1 AND name_key = ?2";

fn duplicated(c: &CategoryRow) -> AppError {
    AppError::Conflict(if c.archived != 0 {
        format!("«{}» ya existe y está retirada: restáurala", c.name)
    } else {
        format!("Ya existe la partida «{}»", c.name)
    })
}

#[worker::send]
pub async fn create_category(
    State(s): State<AppState>,
    json: Result<Json<NewCategory>, JsonRejection>,
) -> Result<(StatusCode, Json<CategoryOut>), AppError> {
    let c = body(json)?;
    let id = parse_uuid(&c.id)?;
    let kind = Flow::parse(&c.kind)
        .ok_or_else(|| AppError::Invalid(format!("Tipo de partida desconocido: «{}»", c.kind)))?
        .as_str();
    let name = validate_category(&c.name, &c.color).map_err(invalid_item)?;
    let key = category_key(name);
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                INSERT_CATEGORY,
                id,
                name,
                key,
                kind,
                c.color,
                now_utc()
            )?,
            query!(&s.db, SELECT_CATEGORY, id)?,
            query!(&s.db, SAME_NAME, kind, key)?,
        ])
        .await?;
    log_d1("POST /ledger/categories", &res);
    match res[1].results::<CategoryRow>()?.pop() {
        Some(row) => Ok((created_or_ok(changed(&res[0])?), Json(row.into()))),
        None => Err(duplicated(&one(&res[2])?)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryPatch {
    name: Option<String>,
    color: Option<String>,
    /// `false` la restaura.
    archived: Option<bool>,
}

/// ?1 id · ?2 nombre · ?3 clave · ?4 color · ?5 archivada. `NULL` deja lo que hay. El tipo no se edita:
/// reinterpretaría los asientos que ya la usan (v1).
pub(crate) const UPDATE_CATEGORY: &str = "UPDATE ledger_categories SET \
     name = COALESCE(?2, name), name_key = COALESCE(?3, name_key), color = COALESCE(?4, color), \
     archived = COALESCE(?5, archived) WHERE id = ?1";
/// ?1 id · ?2 clave o `NULL`: otra partida del mismo tipo con ese nombre.
pub(crate) const OTHER_SAME_NAME: &str = "SELECT id, name, kind, color, archived, created_at \
     FROM ledger_categories WHERE kind = (SELECT kind FROM ledger_categories WHERE id = ?1) \
     AND name_key = ?2 AND id <> ?1";

#[worker::send]
pub async fn update_category(
    State(s): State<AppState>,
    Path(id): Path<String>,
    json: Result<Json<CategoryPatch>, JsonRejection>,
) -> Result<Json<CategoryOut>, AppError> {
    let id = parse_uuid(&id)?;
    let p = body(json)?;
    let key = p.name.as_deref().map(category_key);
    let res =
        s.db.batch(vec![
            query!(&s.db, SELECT_CATEGORY, id)?,
            query!(&s.db, OTHER_SAME_NAME, id, key)?,
        ])
        .await?;
    log_d1("PATCH /ledger/categories: estado", &res);
    let now = res[0]
        .results::<CategoryRow>()?
        .pop()
        .ok_or(AppError::NotFound("Partida no encontrada"))?;
    let name = validate_category(
        p.name.as_deref().unwrap_or(&now.name),
        p.color.as_deref().unwrap_or(&now.color),
    )
    .map_err(invalid_item)?;
    if let Some(other) = res[1].results::<CategoryRow>()?.first() {
        return Err(duplicated(other));
    }
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                UPDATE_CATEGORY,
                id,
                p.name.as_ref().map(|_| name),
                key,
                p.color,
                p.archived.map(i64::from)
            )?,
            query!(&s.db, SELECT_CATEGORY, id)?,
        ])
        .await?;
    log_d1("PATCH /ledger/categories: escritura", &res);
    res[1]
        .results::<CategoryRow>()?
        .pop()
        .map(|c| Json(c.into()))
        .ok_or(AppError::NotFound("Partida no encontrada"))
}

pub(crate) const ARCHIVE_USED_CATEGORY: &str = "UPDATE ledger_categories SET archived = 1 \
     WHERE id = ?1 AND EXISTS (SELECT 1 FROM ledger_entries WHERE category_id = ?1)";
/// Se lleva sus cercos (`ON DELETE CASCADE`, fila 85).
pub(crate) const DELETE_UNUSED_CATEGORY: &str = "DELETE FROM ledger_categories \
     WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM ledger_entries WHERE category_id = ?1)";

/// Una partida con asientos se archiva: ellos la conservan (v1). Repetirlo da 204.
#[worker::send]
pub async fn remove_category(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    archive_or_delete(
        &s,
        "partida",
        &id,
        ARCHIVE_USED_CATEGORY,
        DELETE_UNUSED_CATEGORY,
    )
    .await
}

// ---------- PUT /ledger/budgets/{month} ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetItem {
    category_id: String,
    amount_minor: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetsBody {
    items: Vec<BudgetItem>,
}

/// Cerco vigente, con el mes del que viene.
#[derive(Serialize)]
pub struct BudgetOut {
    category_id: String,
    amount_minor: i64,
    source_month: String,
}

/// ?1 `[{category_id, amount_minor}]` en JSON: las que no son partidas de gasto, con su tipo.
pub(crate) const BAD_BUDGETS: &str = "SELECT c.kind FROM json_each(?1) j \
     LEFT JOIN ledger_categories c ON c.id = json_extract(j.value, '$.category_id') \
     WHERE c.kind IS NOT 'expense'";
/// ?1 lo mismo · ?2 mes. Solo filas de ese mes: los anteriores no cambian y los siguientes heredan.
pub(crate) const UPSERT_BUDGETS: &str = "INSERT INTO ledger_budgets \
     (category_id, month, amount_minor) SELECT json_extract(value, '$.category_id'), ?2, \
     json_extract(value, '$.amount_minor') FROM json_each(?1) WHERE true \
     ON CONFLICT (category_id, month) DO UPDATE SET amount_minor = excluded.amount_minor";

#[derive(Deserialize)]
struct KindRow {
    kind: Option<String>,
}

/// Los cercos que rigen en `month`, por partida, sin los que están en 0.
fn budgets_out(rows: &[BudgetDbRow], month: Month) -> Result<Vec<BudgetOut>, AppError> {
    let mut out: Vec<BudgetOut> = effective_budgets(&budget_rows(rows)?, month)
        .into_iter()
        .map(|(id, b)| BudgetOut {
            category_id: id.to_owned(),
            amount_minor: b.amount_minor,
            source_month: b.source.to_string(),
        })
        .collect();
    out.sort_by(|a, b| a.category_id.cmp(&b.category_id));
    Ok(out)
}

#[worker::send]
pub async fn set_budgets(
    State(s): State<AppState>,
    Path(raw): Path<String>,
    json: Result<Json<BudgetsBody>, JsonRejection>,
) -> Result<Json<Vec<BudgetOut>>, AppError> {
    let m = month(&raw)?;
    let b = body(json)?;
    let items = b
        .items
        .iter()
        .map(|i| {
            validate_budget(i.amount_minor).map_err(invalid_item)?;
            Ok(serde_json::json!({
                "category_id": parse_uuid(&i.category_id)?,
                "amount_minor": i.amount_minor,
            }))
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    let items = serde_json::Value::Array(items).to_string();
    let res = s.db.batch(vec![query!(&s.db, BAD_BUDGETS, items)?]).await?;
    log_d1("PUT /ledger/budgets: estado", &res);
    let bad = res[0].results::<KindRow>()?;
    if bad.iter().any(|r| r.kind.is_none()) {
        return Err(AppError::NotFound("Partida no encontrada"));
    }
    if !bad.is_empty() {
        return Err(AppError::Invalid(
            "solo una partida de gasto lleva cerco".into(),
        ));
    }
    let key = m.to_string();
    let res =
        s.db.batch(vec![
            query!(&s.db, UPSERT_BUDGETS, items, key)?,
            query!(&s.db, BUDGETS, key)?,
        ])
        .await?;
    log_d1("PUT /ledger/budgets: escritura", &res);
    Ok(Json(budgets_out(&res[1].results::<BudgetDbRow>()?, m)?))
}

// ---------- reliquias ----------

macro_rules! goal_select {
    ($tail:literal) => {
        concat!(
            "SELECT g.id, g.name, g.target_minor, g.account_id, g.deadline, g.achieved_at, \
             g.archived, g.created_at, ",
            saved!(""),
            " AS saved_minor FROM ledger_goals g ",
            $tail
        )
    };
}
pub(crate) const SELECT_GOAL: &str = goal_select!("WHERE g.id = ?1");

#[derive(Deserialize)]
pub(crate) struct GoalRow {
    id: String,
    name: String,
    target_minor: i64,
    account_id: String,
    deadline: Option<String>,
    achieved_at: Option<String>,
    archived: i64,
    created_at: String,
    saved_minor: i64,
}

#[derive(Serialize)]
pub struct GoalOut {
    id: String,
    name: String,
    target_minor: i64,
    account_id: String,
    deadline: Option<String>,
    achieved_at: Option<String>,
    archived: bool,
    created_at: String,
    saved_minor: i64,
}

impl From<GoalRow> for GoalOut {
    fn from(g: GoalRow) -> Self {
        Self {
            id: g.id,
            name: g.name,
            target_minor: g.target_minor,
            account_id: g.account_id,
            deadline: g.deadline,
            achieved_at: g.achieved_at,
            archived: g.archived != 0,
            created_at: g.created_at,
            saved_minor: g.saved_minor,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewGoal {
    id: String,
    name: String,
    target_minor: i64,
    account_id: String,
    deadline: Option<String>,
}

/// ?1 id · ?2 nombre · ?3 meta · ?4 arca · ?5 plazo · ?6 instante. Sin el arca no inserta nada.
pub(crate) const INSERT_GOAL: &str = "INSERT INTO ledger_goals \
     (id, name, target_minor, account_id, deadline, created_at) SELECT ?1, ?2, ?3, ?4, ?5, ?6 \
     WHERE EXISTS (SELECT 1 FROM ledger_accounts WHERE id = ?4) ON CONFLICT (id) DO NOTHING";

#[worker::send]
pub async fn create_goal(
    State(s): State<AppState>,
    json: Result<Json<NewGoal>, JsonRejection>,
) -> Result<(StatusCode, Json<GoalOut>), AppError> {
    let g = body(json)?;
    let id = parse_uuid(&g.id)?;
    let account = parse_uuid(&g.account_id)?;
    let name = validate_goal(&g.name, g.target_minor).map_err(invalid_item)?;
    let deadline = g
        .deadline
        .as_deref()
        .map(|d| date(d, "Plazo").map(|d| d.to_string()))
        .transpose()?;
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                INSERT_GOAL,
                id,
                name,
                g.target_minor,
                account,
                deadline,
                now_utc()
            )?,
            query!(&s.db, SELECT_GOAL, id)?,
        ])
        .await?;
    log_d1("POST /ledger/goals", &res);
    let row = res[1]
        .results::<GoalRow>()?
        .pop()
        .ok_or(AppError::NotFound("Arca no encontrada"))?;
    Ok((created_or_ok(changed(&res[0])?), Json(row.into())))
}

pub(crate) const ARCHIVE_USED_GOAL: &str = "UPDATE ledger_goals SET archived = 1 \
     WHERE id = ?1 AND (achieved_at IS NOT NULL \
     OR EXISTS (SELECT 1 FROM ledger_entries WHERE goal_id = ?1))";
pub(crate) const DELETE_UNUSED_GOAL: &str = "DELETE FROM ledger_goals \
     WHERE id = ?1 AND achieved_at IS NULL \
     AND NOT EXISTS (SELECT 1 FROM ledger_entries WHERE goal_id = ?1)";

/// Una reliquia sellada siempre se archiva: es un hecho y su XP está pagado (fila 86). Con aportes,
/// también. Si no, se borra. Repetirlo da 204.
#[worker::send]
pub async fn remove_goal(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    archive_or_delete(&s, "reliquia", &id, ARCHIVE_USED_GOAL, DELETE_UNUSED_GOAL).await
}

// ---------- GET /ledger ----------

/// Con las archivadas: la vista las muestra al pie, con «Restaurar».
pub(crate) const ACCOUNTS: &str = account_select!("ORDER BY a.created_at, a.id");
pub(crate) const GOALS: &str = goal_select!("ORDER BY g.created_at, g.id");
/// ?1 primer día. El gasto de cada mes por partida, con el que no tiene en una fila `NULL` (fila 89):
/// la suma de un mes es su gasto. Los traspasos no son gasto.
pub(crate) const TREND: &str = "SELECT substr(local_date, 1, 7) AS month, category_id, \
     SUM(amount_minor) AS total_minor FROM ledger_entries \
     WHERE local_date >= ?1 AND kind = 'expense' GROUP BY month, category_id \
     ORDER BY month, category_id";

/// La serie son 6 meses con el de hoy (v1).
pub(crate) fn trend_start(today: NaiveDate) -> NaiveDate {
    Month::of(today).first() - Months::new(5)
}

#[derive(Deserialize, Serialize)]
pub struct TrendRow {
    month: String,
    category_id: Option<String>,
    total_minor: i64,
}

#[derive(Serialize)]
pub struct LedgerOut {
    accounts: Vec<AccountOut>,
    categories: Vec<CategoryOut>,
    goals: Vec<GoalOut>,
    trend: Vec<TrendRow>,
}

/// Lo que no depende del mes que se mira (decisión 8). Los saldos leen todo el historial.
#[worker::send]
pub async fn overview(State(s): State<AppState>) -> Result<Json<LedgerOut>, AppError> {
    let from = trend_start(today(&s.tz)?).to_string();
    let res =
        s.db.batch(vec![
            s.db.prepare(ACCOUNTS),
            s.db.prepare(CATEGORIES),
            s.db.prepare(GOALS),
            query!(&s.db, TREND, from)?,
        ])
        .await?;
    log_d1("GET /ledger", &res);
    Ok(Json(LedgerOut {
        accounts: all::<AccountRow, _>(&res[0])?,
        categories: all::<CategoryRow, _>(&res[1])?,
        goals: all::<GoalRow, _>(&res[2])?,
        trend: res[3].results()?,
    }))
}

fn all<R: serde::de::DeserializeOwned, O: From<R>>(r: &D1Result) -> Result<Vec<O>, AppError> {
    Ok(r.results::<R>()?.into_iter().map(O::from).collect())
}

// ---------- GET /ledger/months/{month} ----------

#[derive(Serialize)]
pub struct CategoryTotalOut {
    /// `null` es «Sin partida».
    category_id: Option<String>,
    kind: &'static str,
    total_minor: i64,
    budget_minor: Option<i64>,
}

/// `ledger::month::MonthSummary`, tal cual.
#[derive(Serialize)]
pub struct SummaryOut {
    income_minor: i64,
    expense_minor: i64,
    net_minor: i64,
    entry_count: usize,
    unclassified_count: usize,
    days_with_entries: usize,
    budget_total_minor: i64,
    budgeted_spent_minor: i64,
    unbudgeted_spent_minor: i64,
    available_minor: i64,
    days_left: u32,
    by_category: Vec<CategoryTotalOut>,
}

impl From<&MonthSummary<'_>> for SummaryOut {
    fn from(m: &MonthSummary) -> Self {
        Self {
            income_minor: m.income_minor,
            expense_minor: m.expense_minor,
            net_minor: m.net_minor,
            entry_count: m.entry_count,
            unclassified_count: m.unclassified_count,
            days_with_entries: m.days_with_entries,
            budget_total_minor: m.budget_total_minor,
            budgeted_spent_minor: m.budgeted_spent_minor,
            unbudgeted_spent_minor: m.unbudgeted_spent_minor,
            available_minor: m.available_minor,
            days_left: m.days_left,
            by_category: m
                .by_category
                .iter()
                .map(|c| CategoryTotalOut {
                    category_id: c.category_id.map(str::to_owned),
                    kind: c.flow.as_str(),
                    total_minor: c.total_minor,
                    budget_minor: c.budget_minor,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct MonthOut {
    month: String,
    /// El mes completo (fila 80): se filtra y se busca en el cliente.
    entries: Vec<EntryRow>,
    summary: SummaryOut,
    budgets: Vec<BudgetOut>,
    review: Option<MonthReviewRow>,
}

#[worker::send]
pub async fn month_detail(
    State(s): State<AppState>,
    Path(raw): Path<String>,
) -> Result<Json<MonthOut>, AppError> {
    let m = month(&raw)?;
    let key = m.to_string();
    let res =
        s.db.batch(vec![
            query!(
                &s.db,
                MONTH_ENTRIES,
                m.first().to_string(),
                m.last().to_string()
            )?,
            s.db.prepare(CATEGORIES),
            query!(&s.db, BUDGETS, key)?,
            query!(&s.db, REVIEW, key)?,
        ])
        .await?;
    log_d1("GET /ledger/months/{month}", &res);
    let entries = res[0].results::<EntryRow>()?;
    let categories = res[1].results::<CategoryRow>()?;
    let budgets = res[2].results::<BudgetDbRow>()?;
    let summary = SummaryOut::from(&summarize(
        &entries,
        &categories,
        &budgets,
        m,
        today(&s.tz)?,
    )?);
    Ok(Json(MonthOut {
        month: key,
        summary,
        budgets: budgets_out(&budgets, m)?,
        review: res[3].results()?.pop(),
        entries,
    }))
}

// ---------- GET /ledger/categories/usage ----------

/// Las partidas sin asientos no salen. Recorre todo el historial: solo al abrir el catálogo.
pub(crate) const USAGE: &str = "SELECT category_id, COUNT(*) AS entry_count FROM ledger_entries \
     WHERE category_id IS NOT NULL GROUP BY category_id";

#[derive(Deserialize, Serialize)]
pub struct UsageRow {
    category_id: String,
    entry_count: i64,
}

#[worker::send]
pub async fn usage(State(s): State<AppState>) -> Result<Json<Vec<UsageRow>>, AppError> {
    let res = s.db.batch(vec![s.db.prepare(USAGE)]).await?;
    log_d1("GET /ledger/categories/usage", &res);
    Ok(Json(res[0].results()?))
}
