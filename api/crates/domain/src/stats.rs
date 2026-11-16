//! Estadísticas de un periodo (v1: `backend/routers/stats.py`; fase-5-estadisticas.md).

use std::collections::HashMap;

use chrono::{Days, NaiveDate};

use crate::cadence::{Cadence, scheduled_on, week_monday};
use crate::habits::completion_rate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Year,
}

impl Period {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

/// Primer día del periodo, que termina hoy: 7, 30 o 365 días.
pub fn period_start(period: Period, today: NaiveDate) -> NaiveDate {
    let back = match period {
        Period::Week => 6,
        Period::Month => 29,
        Period::Year => 364,
    };
    today - Days::new(back)
}

/// Marcas que pidieron los hábitos activos entre `start` y `end`, cada uno desde que existe
/// (v1: `scheduled_occasions`). Diario: días programados. Semanal: semanas ISO tocadas × meta.
/// Sin el piso de 1 de `total_units`: un L–V creado el sábado no pide nada ese fin de semana.
pub fn scheduled_occasions(
    habits: &[(Cadence, NaiveDate)],
    start: NaiveDate,
    end: NaiveDate,
) -> u32 {
    habits
        .iter()
        .map(|&(cadence, created_on)| {
            let first = start.max(created_on);
            if first > end {
                return 0;
            }
            match cadence {
                Cadence::Weekly { target } => {
                    let weeks = (week_monday(end) - week_monday(first)).num_days() / 7 + 1;
                    weeks as u32 * u32::from(target.get())
                }
                Cadence::Daily { days } => first
                    .iter_days()
                    .take_while(|d| *d <= end)
                    .filter(|&d| scheduled_on(days, d))
                    .count() as u32,
            }
        })
        .sum()
}

/// Todos los días de `start..=end`, con el valor de `rows` o 0.
pub fn fill_days(
    start: NaiveDate,
    end: NaiveDate,
    rows: &[(NaiveDate, i64)],
) -> Vec<(NaiveDate, i64)> {
    let by_day: HashMap<NaiveDate, i64> = rows.iter().copied().collect();
    start
        .iter_days()
        .take_while(|d| *d <= end)
        .map(|d| (d, by_day.get(&d).copied().unwrap_or(0)))
        .collect()
}

/// Hábitos cumplidos en porcentaje, con un decimal; 0 si el periodo no pidió nada. No pasa de
/// 100 (decisión 4): un semanal con marcas de más no infla la tasa.
pub fn rate(done: u32, possible: u32) -> f64 {
    if possible == 0 {
        0.0
    } else {
        completion_rate(done, possible)
    }
}
