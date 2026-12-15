//! Revisión semanal (v1: `routers/reviews.py`; `docs/tasks/fase-5-revision.md`).
//!
//! La semana es la ISO 8601 (lunes a domingo, la semana 1 es la del primer jueves) y su clave el
//! texto `AAAA-Www`, como `date.isocalendar()` de la v1. El worker lee, escribe y paga.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

/// XP de la primera vez que se guarda cada semana, sin multiplicador (v1: `BASE_XP`; decisión 4).
pub const REVIEW_XP: i64 = 30;

/// Semana ISO ya validada: existe en el calendario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct IsoWeek {
    pub year: i32,
    pub week: u32,
}

impl IsoWeek {
    pub fn of(date: NaiveDate) -> Self {
        let w = date.iso_week();
        Self {
            year: w.year(),
            week: w.week(),
        }
    }
}

impl std::fmt::Display for IsoWeek {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-W{:02}", self.year, self.week)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidWeek {
    /// No es `AAAA-Www` o la semana no existe (`W00`, `W54`, `W53` en un año de 52).
    Malformed,
    /// Posterior a la semana de hoy (decisión 2).
    Future,
}

/// `AAAA-Www` de la semana de `date` (v1: `_iso_week`).
pub fn iso_week_of(date: NaiveDate) -> String {
    IsoWeek::of(date).to_string()
}

/// Exactamente `AAAA-Www`, con dos dígitos de semana; nada de espacios ni signos.
pub fn parse_iso_week(raw: &str) -> Result<IsoWeek, InvalidWeek> {
    let b = raw.as_bytes();
    let shape = b.len() == 8
        && b[..4].iter().all(u8::is_ascii_digit)
        && &b[4..6] == b"-W"
        && b[6..].iter().all(u8::is_ascii_digit);
    if !shape {
        return Err(InvalidWeek::Malformed);
    }
    let year: i32 = raw[..4].parse().map_err(|_| InvalidWeek::Malformed)?;
    let week: u32 = raw[6..].parse().map_err(|_| InvalidWeek::Malformed)?;
    // `from_isoywd_opt` rechaza la semana 0, la 54 y la 53 de un año que no la tiene.
    NaiveDate::from_isoywd_opt(year, week, Weekday::Mon).ok_or(InvalidWeek::Malformed)?;
    Ok(IsoWeek { year, week })
}

/// Lunes y domingo de la semana de `date` (v1: `_week_bounds`).
pub fn week_bounds(date: NaiveDate) -> (NaiveDate, NaiveDate) {
    let monday = date - Duration::days(i64::from(date.weekday().num_days_from_monday()));
    (monday, monday + Duration::days(6))
}

/// Semana válida y no futura (decisión 2). Una pasada sí vale: la cola puede enviarla tarde.
pub fn validate_week(raw: &str, today: NaiveDate) -> Result<IsoWeek, InvalidWeek> {
    let week = parse_iso_week(raw)?;
    if week > IsoWeek::of(today) {
        return Err(InvalidWeek::Future);
    }
    Ok(week)
}

/// Cambio del XP frente a la semana previa, en porcentaje con un decimal; `None` si la previa es 0
/// (v1: `round(..., 1) if xp_prev else None`). `{:.1}` redondea el decimal exacto del `f64` al par,
/// como `round` de Python (igual que `habits::completion_rate`).
pub fn xp_delta_pct(current: i64, previous: i64) -> Option<f64> {
    if previous == 0 {
        return None;
    }
    let pct = (current - previous) as f64 / previous as f64 * 100.0;
    format!("{pct:.1}").parse().ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRating;

/// Nota de 1 a 5, opcional (v1: `Field(ge=1, le=5)`).
pub fn validate_rating(rating: Option<i64>) -> Result<(), InvalidRating> {
    match rating {
        None | Some(1..=5) => Ok(()),
        Some(_) => Err(InvalidRating),
    }
}
