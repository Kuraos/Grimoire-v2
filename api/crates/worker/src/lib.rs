//! Adaptador delgado: rutas, D1, auth y zona horaria. Las reglas viven en `grimoire-domain`.

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use chrono::{NaiveDate, NaiveDateTime};
use tower_service::Service;
use worker::js_sys::{self, Object, Reflect};
use worker::{D1Database, D1Result, Env, HttpRequest, console_error, console_log, event};

mod achievements;
mod auth;
mod calendar;
mod categories;
mod diary;
mod habits;
mod ledger;
mod pomodoro;
mod projects;
mod quests;
mod reviews;
mod stats;
mod tasks;
mod training;
mod user;

#[derive(Clone)]
pub(crate) struct AppState {
    pub db: Arc<D1Database>,
    pub tz: Arc<str>,
}

#[event(fetch)]
async fn fetch(req: HttpRequest, env: Env, _ctx: worker::Context) -> worker::Result<Response> {
    // CORS solo para el origen de la APK (CORS_ORIGIN); la web la sirve el propio
    // worker, así que es mismo origen y no lo necesita
    let allowed = env.var("CORS_ORIGIN")?.to_string();
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .filter(|o| o.as_bytes() == allowed.as_bytes())
        .cloned();

    // el preflight no lleva Authorization: se responde antes del chequeo de auth
    let mut res = if req.method() == Method::OPTIONS {
        let mut res = StatusCode::NO_CONTENT.into_response();
        if origin.is_some() {
            let h = res.headers_mut();
            h.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
            );
            h.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("Authorization, Content-Type"),
            );
            h.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("86400"),
            );
        }
        res
    } else if req.uri().path() != "/health" && !signed_in(&req, &env) {
        AppError::Unauthorized.into_response()
    } else {
        let state = AppState {
            db: Arc::new(env.d1("DB")?),
            tz: env.var("GRIMOIRE_TZ")?.to_string().into(),
        };
        let router = Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/habits", get(habits::list).post(habits::create))
            .route("/habits/heatmap", get(habits::heatmap))
            .route(
                "/habits/{id}",
                get(habits::detail)
                    .patch(habits::update)
                    .delete(habits::archive),
            )
            .route("/habits/{id}/complete", post(habits::complete))
            .route("/habits/{id}/marks/{mark_id}", delete(habits::undo))
            .route(
                "/habit-categories",
                get(categories::list).post(categories::create),
            )
            .route("/habit-categories/{id}", delete(categories::delete))
            .route("/tasks", get(tasks::list).post(tasks::create))
            .route("/tasks/history", get(tasks::history))
            .route("/tasks/{id}", patch(tasks::update).delete(tasks::remove))
            .route("/tasks/{id}/complete", post(tasks::complete))
            .route("/tasks/{id}/uncomplete", post(tasks::uncomplete))
            .route("/tasks/{id}/checklist", post(tasks::add_item))
            .route(
                "/tasks/checklist/{id}",
                patch(tasks::update_item).delete(tasks::remove_item),
            )
            .route("/projects", get(projects::list).post(projects::create))
            .route(
                "/projects/{id}",
                patch(projects::update).delete(projects::remove),
            )
            .route("/pomodoro/sessions", post(pomodoro::create))
            .route("/pomodoro/today", get(pomodoro::today_sessions))
            .route("/diary/volume", get(diary::volume))
            .route("/diary/search", get(diary::search))
            .route("/diary/conflicts/{id}", delete(diary::discard_conflict))
            .route("/diary/{date}", get(diary::day).put(diary::save))
            .route("/quests", get(quests::list))
            .route("/quests/{template_key}/claim", post(quests::claim))
            .route("/reviews", get(reviews::list))
            .route("/reviews/summary", get(reviews::summary))
            .route("/reviews/{week_iso}", put(reviews::save))
            .route("/calendar", get(calendar::read))
            .route("/calendar/events", post(calendar::create))
            .route(
                "/calendar/events/{id}",
                patch(calendar::update).delete(calendar::remove),
            )
            .route("/calendar/import-ics", post(calendar::import))
            .route("/training", get(training::overview))
            .route("/training/exercises", post(training::create_exercise))
            .route(
                "/training/exercises/{id}/progress",
                get(training::exercise_progress),
            )
            .route(
                "/training/sessions",
                get(training::sessions).post(training::create_session),
            )
            .route("/training/sessions/{id}", delete(training::remove_session))
            .route("/training/goals", post(training::create_goal))
            .route("/training/goals/{id}", delete(training::remove_goal))
            .route(
                "/training/body-metrics",
                get(training::body_metric_series).post(training::save_body_metric),
            )
            .route(
                "/training/catalog/calistenia",
                post(training::install_catalog),
            )
            .route("/ledger", get(ledger::overview))
            .route("/ledger/months/{month}", get(ledger::month_detail))
            .route("/ledger/categories/usage", get(ledger::usage))
            .route("/ledger/entries", post(ledger::create_entry))
            .route(
                "/ledger/entries/{id}",
                put(ledger::update_entry).delete(ledger::remove_entry),
            )
            .route("/ledger/reviews/{month}", put(ledger::save_review))
            .route("/ledger/accounts", post(ledger::create_account))
            .route(
                "/ledger/accounts/{id}",
                patch(ledger::update_account).delete(ledger::remove_account),
            )
            .route("/ledger/categories", post(ledger::create_category))
            .route(
                "/ledger/categories/{id}",
                patch(ledger::update_category).delete(ledger::remove_category),
            )
            .route("/ledger/budgets/{month}", put(ledger::set_budgets))
            .route("/ledger/goals", post(ledger::create_goal))
            .route("/ledger/goals/{id}", delete(ledger::remove_goal))
            .route("/achievements", get(achievements::list))
            .route("/stats", get(stats::stats))
            .route("/user", get(user::read).patch(user::rename))
            .with_state(state);
        router.into_service().call(req).await?
    };

    // también en 401 y errores: si no, la APK no puede leer el motivo
    let h = res.headers_mut();
    h.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
    Ok(res)
}

/// `Authorization: Bearer <token>` contra el secreto de cada dispositivo (`auth.rs`). Un
/// secreto que no existe no autoriza nada. Al log va qué dispositivo entró, nunca el token.
fn signed_in(req: &HttpRequest, env: &Env) -> bool {
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let secrets = auth::DEVICES.map(|(_, name)| env.secret(name).ok().map(|s| s.to_string()));
    match auth::device_for(bearer, &secrets.each_ref().map(|s| s.as_deref())) {
        Some(device) => {
            console_log!("dispositivo={device}");
            true
        }
        None => false,
    }
}

/// «Hoy» en la zona del usuario (ADR 0004).
pub(crate) fn today(tz: &str) -> Result<NaiveDate, AppError> {
    local_date(&js_sys::Date::new_0(), tz)
}

/// Día local de un instante RFC 3339 (p. ej. `habits.created_at`).
pub(crate) fn local_date_of(instant: &str, tz: &str) -> Result<NaiveDate, AppError> {
    local_date(&js_sys::Date::new(&instant.into()), tz)
}

/// Hora de pared en la zona del usuario de una hora UTC (ADR 0009), con `Intl`. `sv-SE` formatea
/// como `2026-08-05 20:00:00`; `h23` evita el «24:00» de medianoche.
pub(crate) fn wall_clock_of_utc(utc: NaiveDateTime, tz: &str) -> Result<NaiveDateTime, AppError> {
    let date = js_sys::Date::new(&(utc.and_utc().timestamp_millis() as f64).into());
    let opts = Object::new();
    for (k, v) in [("timeZone", tz), ("hourCycle", "h23")] {
        Reflect::set(&opts, &k.into(), &v.into())
            .map_err(|_| AppError::Internal("no se pudo armar Intl".into()))?;
    }
    let s: String = date.to_locale_string("sv-SE", &opts).into();
    NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S")
        .map_err(|_| AppError::Internal(format!("hora local inesperada de Intl: {s}")))
}

/// Con `Intl` del runtime: no hace falta empaquetar la base de zonas en el wasm.
fn local_date(date: &js_sys::Date, tz: &str) -> Result<NaiveDate, AppError> {
    // con una fecha inválida toLocaleDateString lanza RangeError, que en wasm aborta
    if date.get_time().is_nan() {
        return Err(AppError::Internal("instante inválido".into()));
    }
    let opts = Object::new();
    Reflect::set(&opts, &"timeZone".into(), &tz.into())
        .map_err(|_| AppError::Internal("no se pudo armar Intl".into()))?;
    // en-CA formatea como YYYY-MM-DD
    let s: String = date.to_locale_date_string("en-CA", &opts).into();
    s.parse()
        .map_err(|_| AppError::Internal("fecha local inesperada de Intl".into()))
}

/// Filas que D1 escaneó y escribió en un `batch` (cuotas del plan gratis: 5 M
/// leídas y 100 000 escritas por día, ADR 0007). Sale en `wrangler tail`.
pub(crate) fn log_d1(what: &str, results: &[D1Result]) {
    let (mut read, mut written) = (0, 0);
    for meta in results.iter().filter_map(|r| r.meta().ok().flatten()) {
        read += meta.rows_read.unwrap_or(0);
        written += meta.rows_written.unwrap_or(0);
    }
    console_log!("{what} rows_read={read} rows_written={written}");
}

/// Instante actual en UTC, RFC 3339.
pub(crate) fn now_utc() -> String {
    js_sys::Date::new_0().to_iso_string().into()
}

#[derive(Debug)]
pub(crate) enum AppError {
    Unauthorized,
    NotFound(&'static str),
    Invalid(String),
    Conflict(String),
    Internal(String),
}

impl From<worker::Error> for AppError {
    fn from(e: worker::Error) -> Self {
        // los errores de serde citan el valor que no encajó: no van al log
        match e {
            worker::Error::SerdeJsonError(_) | worker::Error::SerdeWasmBindgenError(_) => {
                AppError::Internal("fila de D1 con forma inesperada".into())
            }
            e => AppError::Internal(e.to_string()),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, detail) = match self {
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "No autorizado".to_owned()),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, m.to_owned()),
            AppError::Invalid(m) => (StatusCode::UNPROCESSABLE_ENTITY, m),
            AppError::Conflict(m) => (StatusCode::CONFLICT, m),
            AppError::Internal(m) => {
                console_error!("{m}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Error interno".to_owned(),
                )
            }
        };
        (status, axum::Json(serde_json::json!({ "detail": detail }))).into_response()
    }
}
