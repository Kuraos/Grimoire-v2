//! Eventos del calendario (v1: `routers/calendar.py`; `docs/tasks/fase-5-calendario.md`).
//!
//! Las horas son de pared, sin zona (ADR 0009): la repetición se expande sobre fechas locales y
//! un martes sigue siendo martes. Se guarda un solo maestro por serie; editar o borrar afecta a
//! toda la serie, como en la v1.

use chrono::{Duration, NaiveDate, NaiveDateTime};

/// Ventana máxima de `GET /calendar`, días inclusive: un mes con una semana a cada lado cabe
/// (decisión 4).
pub const MAX_WINDOW_DAYS: i64 = 62;

/// `YYYY-MM-DDTHH:MM`, sin segundos ni zona (ADR 0009).
pub const WALL_FORMAT: &str = "%Y-%m-%dT%H:%M";

pub fn parse_wall(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, WALL_FORMAT).ok()
}

pub fn format_wall(t: NaiveDateTime) -> String {
    t.format(WALL_FORMAT).to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recurrence {
    None,
    Daily,
    Weekly,
}

impl Recurrence {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "none" => Some(Self::None),
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }

    fn step_days(self) -> Option<i64> {
        match self {
            Self::None => None,
            Self::Daily => Some(1),
            Self::Weekly => Some(7),
        }
    }
}

/// Lo que decide cuándo cae un evento: el arranque del maestro y su repetición.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Series {
    pub start: NaiveDateTime,
    pub recurrence: Recurrence,
    /// Último día en que puede caer una repetición, inclusive (v1: `datetime.max.time()`).
    pub until: Option<NaiveDate>,
}

/// Arranques de la serie cuyo día cae en `[from, to]`, en orden. Salta directo a la primera
/// repetición de la ventana: una serie de hace años no se recorre desde el principio.
pub fn occurrences(s: &Series, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDateTime> {
    let first = s.start.date();
    let Some(step) = s.recurrence.step_days() else {
        return if from <= first && first <= to {
            vec![s.start]
        } else {
            vec![]
        };
    };
    let last = s.until.map_or(to, |u| u.min(to));
    // primera k con first + k·step >= from
    let k = if from > first {
        ((from - first).num_days() + step - 1) / step
    } else {
        0
    };
    let mut day = first + Duration::days(k * step);
    let mut out = Vec::new();
    while day <= last {
        out.push(day.and_time(s.start.time()));
        day += Duration::days(step);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidWindow {
    /// `to` antes que `from`.
    Reversed,
    /// Más de `MAX_WINDOW_DAYS`.
    TooWide,
}

pub fn validate_window(from: NaiveDate, to: NaiveDate) -> Result<(), InvalidWindow> {
    if to < from {
        return Err(InvalidWindow::Reversed);
    }
    if (to - from).num_days() + 1 > MAX_WINDOW_DAYS {
        return Err(InvalidWindow::TooWide);
    }
    Ok(())
}

/// Un evento tal como queda tras crear o editar, para validarlo entero.
#[derive(Debug, Clone, Copy)]
pub struct EventFields<'a> {
    pub title: &'a str,
    pub color: &'a str,
    pub end: Option<NaiveDateTime>,
    pub series: Series,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidEvent {
    EmptyTitle,
    /// No es `#rrggbb`.
    BadColor,
    EndBeforeStart,
    UntilBeforeStart,
    /// `until` en un evento que no se repite.
    UntilWithoutRecurrence,
}

impl InvalidEvent {
    pub fn message(self) -> &'static str {
        match self {
            Self::EmptyTitle => "el título no puede estar vacío",
            Self::BadColor => "el color debe ser #rrggbb",
            Self::EndBeforeStart => "el fin no puede ser antes del inicio",
            Self::UntilBeforeStart => "«hasta» no puede ser antes del primer evento",
            Self::UntilWithoutRecurrence => "«hasta» solo vale en un evento que se repite",
        }
    }
}

/// La v1 no validaba nada de esto salvo el título (fila 67 de `caracterizacion-v1.md`).
pub fn validate(e: &EventFields) -> Result<(), InvalidEvent> {
    if e.title.trim().is_empty() {
        return Err(InvalidEvent::EmptyTitle);
    }
    if !is_hex_color(e.color) {
        return Err(InvalidEvent::BadColor);
    }
    if e.end.is_some_and(|end| end < e.series.start) {
        return Err(InvalidEvent::EndBeforeStart);
    }
    if let Some(until) = e.series.until {
        if e.series.recurrence == Recurrence::None {
            return Err(InvalidEvent::UntilWithoutRecurrence);
        }
        if until < e.series.start.date() {
            return Err(InvalidEvent::UntilBeforeStart);
        }
    }
    Ok(())
}

/// `#rrggbb`, mayúsculas o minúsculas.
pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
