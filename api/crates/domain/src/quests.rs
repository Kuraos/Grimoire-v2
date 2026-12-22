//! Misiones diarias y semanales (v1: `routers/quests.py`, `constants.QUEST_TEMPLATES`;
//! `docs/tasks/fase-5-misiones.md`).
//!
//! Las plantillas son constantes y el progreso se calcula al leer; lo único que se guarda es el
//! reclamo (decisión 1). El worker suma las métricas en la ventana y paga.

use chrono::{Duration, NaiveDate};

use crate::reviews::{iso_week_of, week_bounds};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Daily,
    Weekly,
}

/// Lo que se cuenta en la ventana, por día local (decisión 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    /// Marcas de todos los hábitos, archivados incluidos.
    HabitsCompleted,
    /// Minutos de pomodoros completos.
    FocusMinutes,
    /// Tareas cerradas (`completed_on`).
    TasksCompleted,
    /// Entradas escritas (`written = 1`).
    DiaryEntries,
    /// Días distintos con sesión de entrenamiento (`local_date`), sin importar cuántas.
    TrainingDays,
    /// Días de libro: los que pagaron el XP del erario, por día del acto (fase-5-erario.md,
    /// decisión 5). La v1 contaba asientos en la diaria y días en la semanal; la meta es la misma.
    LedgerDays,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestTemplate {
    pub key: &'static str,
    pub scope: Scope,
    pub metric: Metric,
    pub target: u32,
    pub title: &'static str,
    pub icon: &'static str,
    /// Sin multiplicador de racha (decisión 5).
    pub xp_reward: i64,
}

const fn t(
    key: &'static str,
    scope: Scope,
    metric: Metric,
    target: u32,
    title: &'static str,
    icon: &'static str,
    xp_reward: i64,
) -> QuestTemplate {
    QuestTemplate {
        key,
        scope,
        metric,
        target,
        title,
        icon,
        xp_reward,
    }
}

/// Copiadas de `QUEST_TEMPLATES`, en su orden.
pub const TEMPLATES: [QuestTemplate; 9] = {
    use Metric::*;
    use Scope::*;
    [
        t(
            "daily_habits_3",
            Daily,
            HabitsCompleted,
            3,
            "Triple rito del día",
            "checks",
            25,
        ),
        t(
            "daily_focus_50",
            Daily,
            FocusMinutes,
            50,
            "50 minutos de foco",
            "clock-bolt",
            25,
        ),
        t(
            "daily_task_2",
            Daily,
            TasksCompleted,
            2,
            "Despacha 2 tareas",
            "checkbox",
            20,
        ),
        t(
            "weekly_focus_120",
            Weekly,
            FocusMinutes,
            120,
            "2 horas de foco",
            "clock-hour-4",
            60,
        ),
        t(
            "weekly_habits_15",
            Weekly,
            HabitsCompleted,
            15,
            "15 hábitos en la semana",
            "flame",
            60,
        ),
        t(
            "weekly_diary_3",
            Weekly,
            DiaryEntries,
            3,
            "3 entradas de diario",
            "book",
            50,
        ),
        // dos del erario, sobre el acto de anotar y nunca sobre el monto (v1)
        t(
            "daily_ledger",
            Daily,
            LedgerDays,
            1,
            "Asienta el día",
            "feather",
            15,
        ),
        t(
            "weekly_ledger_5",
            Weekly,
            LedgerDays,
            5,
            "Cinco días de cuentas",
            "receipt",
            50,
        ),
        // una sola de entrenamiento, semanal y sobre presentarse: una diaria empujaría a entrenar
        // todos los días, que es como uno se lesiona (v1)
        t(
            "weekly_training_3",
            Weekly,
            TrainingDays,
            3,
            "Tres días de palestra",
            "barbell",
            60,
        ),
    ]
};

/// La fecha `AAAA-MM-DD`, o la semana `AAAA-Www` (v1: `_period_key`).
pub fn period_key(scope: Scope, today: NaiveDate) -> String {
    match scope {
        Scope::Daily => today.to_string(),
        Scope::Weekly => iso_week_of(today),
    }
}

/// Primer y último día local del periodo, ambos incluidos (v1: `_window`).
pub fn window(scope: Scope, today: NaiveDate) -> (NaiveDate, NaiveDate) {
    match scope {
        Scope::Daily => (today, today),
        Scope::Weekly => week_bounds(today),
    }
}

/// Periodo que se puede reclamar, con la ventana en que se mide su progreso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub key: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPeriod;

/// El periodo actual o el inmediatamente anterior (decisión 3): la cola puede enviar el reclamo
/// después de la medianoche. Cualquier otra cadena, mal formada o futura incluida, es `Err`.
pub fn claim_period(
    scope: Scope,
    requested_key: &str,
    today: NaiveDate,
) -> Result<Period, InvalidPeriod> {
    let step = match scope {
        Scope::Daily => Duration::days(1),
        Scope::Weekly => Duration::days(7),
    };
    [today, today - step]
        .into_iter()
        .find(|&day| period_key(scope, day) == requested_key)
        .map(|day| {
            let (start, end) = window(scope, day);
            Period {
                key: requested_key.to_owned(),
                start,
                end,
            }
        })
        .ok_or(InvalidPeriod)
}

/// Progreso con tope en la meta y si está cumplida (v1: `min(prog, target)`, `prog >= target`).
pub fn progress(target: u32, value: i64) -> (u32, bool) {
    let shown = value.clamp(0, i64::from(target)) as u32;
    (shown, value >= i64::from(target))
}
