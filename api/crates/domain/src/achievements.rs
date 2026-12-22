//! Logros que dispara marcar un hábito (v1: `achievements.py::check_achievements`).
//!
//! El dominio dice cuáles se cumplen; cuáles son nuevos lo decide la base, que recuerda
//! los ya desbloqueados. Ventana de historial que necesitan (ADR 0007): la racha, la que
//! ya se leyó del hábito marcado; `polymath`, ninguna; `total_discipline`, 7 días.

use chrono::{Days, NaiveDate};

use crate::cadence::scheduled_on;
use crate::lives::DailyHabit;

/// Lo que hay que saber después de una marca aceptada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkFacts {
    /// Nivel con el XP de la marca ya sumado.
    pub level: u32,
    /// Racha real del hábito marcado, con la marca incluida. Marcar un hábito no cambia
    /// la de los demás; la v1 las recalculaba todas (caracterizacion-v1.md, fila 8). En
    /// un semanal cuenta semanas (fila 7).
    pub streak: u32,
    pub active_categories: usize,
    pub total_discipline: bool,
}

const LEVELS: [(u32, &str); 4] = [
    (5, "ascension"),
    (10, "contemplator"),
    (15, "archon"),
    (20, "ether_being"),
];
const STREAKS: [(u32, &str); 4] = [
    (7, "iron_constancy"),
    (30, "iron_month"),
    (60, "streak_60"),
    (100, "streak_centurion"),
];
const POLYMATH_CATEGORIES: usize = 4;
pub const POLYMATH: &str = "polymath";
pub const TOTAL_DISCIPLINE: &str = "total_discipline";

/// Todos los logros que se cumplen, en el orden de la v1: nivel, primera marca, racha,
/// `polymath` y `total_discipline`. La v1 solo informaba el primero (fila 4).
pub fn earned_on_mark(f: MarkFacts) -> Vec<&'static str> {
    let mut earned: Vec<&'static str> = LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .map(|(_, key)| *key)
        .collect();
    earned.push("first_blood");
    earned.extend(
        STREAKS
            .iter()
            .filter(|(min, _)| f.streak >= *min)
            .map(|(_, key)| *key),
    );
    if f.active_categories >= POLYMATH_CATEGORIES {
        earned.push(POLYMATH);
    }
    if f.total_discipline {
        earned.push(TOTAL_DISCIPLINE);
    }
    earned
}

/// Lo que hay que saber después de completar una tarea.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskFacts {
    /// Nivel con el XP de la tarea ya sumado.
    pub level: u32,
    /// Algún proyecto con tareas las tiene todas hechas, sea o no el de esta tarea (v1).
    pub project_finished: bool,
    /// Tareas completadas en total, con esta incluida.
    pub completed_tasks: u32,
}

pub const PROJECT_MASTER: &str = "project_master";
pub const TASK_CENTURION: &str = "task_centurion";
const CENTURION_TASKS: u32 = 100;

/// Todos los logros que se cumplen, en el orden de la v1: nivel, proyecto y centenar. La v1 solo
/// informaba el primero (caracterizacion-v1.md, fila 4). Las tareas no dan `first_blood`.
pub fn earned_on_task_complete(f: TaskFacts) -> Vec<&'static str> {
    let mut earned: Vec<&'static str> = LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .map(|(_, key)| *key)
        .collect();
    if f.project_finished {
        earned.push(PROJECT_MASTER);
    }
    if f.completed_tasks >= CENTURION_TASKS {
        earned.push(TASK_CENTURION);
    }
    earned
}

/// Lo que hay que saber después de una sesión completa. Una incompleta no revisa logros (v1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PomodoroFacts {
    /// Nivel con el XP de la sesión ya sumado.
    pub level: u32,
    /// Sesiones completas en total, con esta incluida.
    pub completed_sessions: u32,
}

pub const FOCUS_CENTURION: &str = "focus_centurion";
pub const FOCUS_LEGEND: &str = "focus_legend";
const FOCUS: [(u32, &str); 2] = [(100, FOCUS_CENTURION), (250, FOCUS_LEGEND)];

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego foco. La v1 solo informaba
/// el primero (caracterizacion-v1.md, fila 4). Las sesiones no dan `first_blood`.
pub fn earned_on_pomodoro(f: PomodoroFacts) -> Vec<&'static str> {
    LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .chain(FOCUS.iter().filter(|(min, _)| f.completed_sessions >= *min))
        .map(|(_, key)| *key)
        .collect()
}

/// Lo que hay que saber después de un guardado que pagó. Uno que no paga no revisa logros (v1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiaryFacts {
    /// Nivel con el XP de la entrada ya sumado.
    pub level: u32,
    /// Entradas escritas en total, con esta incluida (`diary::is_written`, fila 35).
    pub written_entries: u32,
}

pub const ARCHIVIST: &str = "archivist";
pub const DIARY_CENTURY: &str = "diary_century";
const DIARY: [(u32, &str); 2] = [(30, ARCHIVIST), (100, DIARY_CENTURY)];

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego diario.
pub fn earned_on_diary(f: DiaryFacts) -> Vec<&'static str> {
    LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .chain(DIARY.iter().filter(|(min, _)| f.written_entries >= *min))
        .map(|(_, key)| *key)
        .collect()
}

/// Lo que hay que saber después de una reseña que pagó (la primera de su semana). Actualizar una
/// no revisa logros (v1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewFacts {
    /// Nivel con el XP de la reseña ya sumado.
    pub level: u32,
    /// Reseñas en total, con esta incluida.
    pub reviews: u32,
}

pub const GREAT_REVIEW: &str = "great_review";
const GREAT_REVIEW_COUNT: u32 = 4;

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego `great_review`.
pub fn earned_on_review(f: ReviewFacts) -> Vec<&'static str> {
    let mut earned: Vec<&'static str> = LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .map(|(_, key)| *key)
        .collect();
    if f.reviews >= GREAT_REVIEW_COUNT {
        earned.push(GREAT_REVIEW);
    }
    earned
}

/// Lo que hay que saber después de un reclamo que pagó. Uno repetido no revisa logros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestFacts {
    /// Nivel con el XP de la misión ya sumado.
    pub level: u32,
    /// Misiones reclamadas en total, con esta incluida. De por vida: la v1 contaba solo las que
    /// sobrevivían a su purga de 60 días (fila 59).
    pub claimed: u32,
}

pub const QUEST_DEVOTEE: &str = "quest_devotee";
const QUEST_DEVOTEE_COUNT: u32 = 10;

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego `quest_devotee`.
pub fn earned_on_quest(f: QuestFacts) -> Vec<&'static str> {
    let mut earned: Vec<&'static str> = LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .map(|(_, key)| *key)
        .collect();
    if f.claimed >= QUEST_DEVOTEE_COUNT {
        earned.push(QUEST_DEVOTEE);
    }
    earned
}

/// Lo que hay que saber después de asentar una sesión de entrenamiento. Se evalúa en **cada**
/// sesión nueva: la v1 solo lo hacía en la que pagaba el día (fila 70).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrainingFacts {
    /// Nivel con el XP de la sesión ya sumado.
    pub level: u32,
    /// Sesiones en total, con esta incluida.
    pub sessions: u32,
    /// Días distintos con sesión en el mes de esta (`training::best_month_days`). Solo ese mes
    /// puede completarse con ella (decisión 10); la v1 recorría todos.
    pub month_days: u32,
    /// Modalidades distintas en la semana ISO de esta (`training::best_week_kinds`).
    pub week_kinds: u32,
}

pub const FIRST_SESSION: &str = "first_session";
pub const TRAINING_50: &str = "training_50";
pub const TRAINING_200: &str = "training_200";
pub const TRAINING_MONTH: &str = "training_month";
pub const TRIATHLETE: &str = "triathlete";
const TRAINING: [(u32, &str); 3] = [(1, FIRST_SESSION), (50, TRAINING_50), (200, TRAINING_200)];
const TRAINING_MONTH_DAYS: u32 = 12;
const TRIATHLETE_KINDS: u32 = 3;

/// Todos los logros que se cumplen, en el orden de la v1: nivel, cantidad de sesiones, mes y
/// semana. Sobre la práctica de presentarse, nunca sobre la carga.
pub fn earned_on_training_session(f: TrainingFacts) -> Vec<&'static str> {
    let mut earned: Vec<&'static str> = LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .chain(TRAINING.iter().filter(|(min, _)| f.sessions >= *min))
        .map(|(_, key)| *key)
        .collect();
    if f.month_days >= TRAINING_MONTH_DAYS {
        earned.push(TRAINING_MONTH);
    }
    if f.week_kinds >= TRIATHLETE_KINDS {
        earned.push(TRIATHLETE);
    }
    earned
}

/// Lo que hay que saber después de sellar una meta de fuerza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrengthGoalFacts {
    /// Nivel con el XP de la meta ya sumado.
    pub level: u32,
    /// Metas selladas en total, archivadas incluidas y con esta: una marca alcanzada no se pierde
    /// por dejar de levantar ese peso (v1).
    pub sealed_goals: u32,
}

pub const FIRST_STRENGTH_GOAL: &str = "first_strength_goal";
pub const STRENGTH_GOAL_HOARD: &str = "strength_goal_hoard";
const STRENGTH_GOALS: [(u32, &str); 2] = [(1, FIRST_STRENGTH_GOAL), (3, STRENGTH_GOAL_HOARD)];

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego metas.
pub fn earned_on_strength_goal(f: StrengthGoalFacts) -> Vec<&'static str> {
    LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .chain(
            STRENGTH_GOALS
                .iter()
                .filter(|(min, _)| f.sealed_goals >= *min),
        )
        .map(|(_, key)| *key)
        .collect()
}

/// Lo que hay que saber después de un asiento que pagó el día. Los demás no cambian la cuenta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerDayFacts {
    /// Nivel con el XP del día ya sumado.
    pub level: u32,
    /// Días de libro pagados en total, con este incluido. La v1 contaba días de los asientos que
    /// seguían existiendo: borrar uno podía quitar un día ya pagado (fila 90).
    pub days: u32,
}

pub const FIRST_ENTRY: &str = "first_entry";
pub const LEDGER_30: &str = "ledger_30";
pub const LEDGER_180: &str = "ledger_180";
const LEDGER_DAYS: [(u32, &str); 3] = [(1, FIRST_ENTRY), (30, LEDGER_30), (180, LEDGER_180)];

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego días. Sobre la práctica de
/// anotar, nunca sobre el monto.
pub fn earned_on_ledger_day(f: LedgerDayFacts) -> Vec<&'static str> {
    LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .chain(LEDGER_DAYS.iter().filter(|(min, _)| f.days >= *min))
        .map(|(_, key)| *key)
        .collect()
}

/// Lo que hay que saber después de cerrar un mes por primera vez. Editar un cierre no revisa
/// logros (v1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthCloseFacts {
    /// Nivel con el XP del cierre ya sumado.
    pub level: u32,
    /// Meses cerrados en total, con este incluido.
    pub months_closed: u32,
    /// Algún cierre, este incluido, congeló 0 asientos sin partida. Se mira la cifra del cierre, no
    /// la de hoy: no se gana ni se pierde después (v1).
    pub any_clean: bool,
}

pub const CLOSED_BOOKS: &str = "closed_books";
pub const FULL_LEDGER: &str = "full_ledger";
const CLOSED_BOOKS_MONTHS: u32 = 3;

/// Todos los logros que se cumplen, en el orden de la v1: nivel, cierres y cierre limpio.
pub fn earned_on_month_close(f: MonthCloseFacts) -> Vec<&'static str> {
    let mut earned: Vec<&'static str> = LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .map(|(_, key)| *key)
        .collect();
    if f.months_closed >= CLOSED_BOOKS_MONTHS {
        earned.push(CLOSED_BOOKS);
    }
    if f.any_clean {
        earned.push(FULL_LEDGER);
    }
    earned
}

/// Lo que hay que saber después de sellar una reliquia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelicFacts {
    /// Nivel con el XP de la reliquia ya sumado.
    pub level: u32,
    /// Reliquias selladas en total, archivadas incluidas y con esta: no se pierden por sacar el
    /// dinero después (v1).
    pub sealed_relics: u32,
}

pub const FIRST_RELIC: &str = "first_relic";
pub const RELIC_HOARD: &str = "relic_hoard";
const RELICS: [(u32, &str); 2] = [(1, FIRST_RELIC), (3, RELIC_HOARD)];

/// Todos los logros que se cumplen, en el orden de la v1: nivel y luego reliquias.
pub fn earned_on_relic(f: RelicFacts) -> Vec<&'static str> {
    LEVELS
        .iter()
        .filter(|(min, _)| f.level >= *min)
        .chain(RELICS.iter().filter(|(min, _)| f.sealed_relics >= *min))
        .map(|(_, key)| *key)
        .collect()
}

const DISCIPLINE_DAYS: u64 = 7;

/// Primer día que mira `total_discipline`.
pub fn discipline_window_start(today: NaiveDate) -> NaiveDate {
    today - Days::new(DISCIPLINE_DAYS - 1)
}

/// 7 días seguidos hasta hoy en que cada hábito diario activo que existía y tocaba quedó
/// marcado. Alguno tiene que llevar la ventana entera: si no, crear un hábito y marcarlo
/// una vez bastaría (v1: `_check_total_discipline`).
pub fn total_discipline(habits: &[DailyHabit<'_>], today: NaiveDate) -> bool {
    let start = discipline_window_start(today);
    habits.iter().any(|h| h.created_on <= start)
        && start.iter_days().take(DISCIPLINE_DAYS as usize).all(|day| {
            habits
                .iter()
                .filter(|h| h.created_on <= day && scheduled_on(h.days, day))
                .all(|h| h.marks.contains(&day))
        })
}

/// Contadores de los que sale el progreso de un logro bloqueado (fase-5-logros.md). Las
/// métricas de módulos que la v2 todavía no tiene no están: sus logros van en `NOT_PORTED`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Metrics {
    /// Marcas en total.
    pub habit_logs: u32,
    /// La racha **actual** más alta entre los hábitos activos (v1: `_max_current_streak`).
    pub max_streak: u32,
    /// Categorías distintas entre los hábitos activos.
    pub habit_categories: u32,
    /// Sesiones de pomodoro completadas.
    pub pomodoros: u32,
    pub level: u32,
    /// Entradas de diario escritas (`diary::is_written`; la v1 contaba `content != ""`).
    pub diary_entries: u32,
    pub tasks_done: u32,
    /// Reseñas semanales guardadas.
    pub reviews: u32,
    /// Misiones reclamadas, de por vida.
    pub quests_claimed: u32,
    /// Sesiones de entrenamiento.
    pub training_sessions: u32,
    /// Días distintos con sesión en el mes más entrenado (`training::best_month_days`).
    pub training_month_days: u32,
    /// Modalidades distintas en la mejor semana ISO (`training::best_week_kinds`).
    pub training_kinds_best_week: u32,
    /// Metas de fuerza selladas, archivadas incluidas.
    pub strength_goals: u32,
    /// Días de libro pagados.
    pub ledger_days: u32,
    /// Meses del erario cerrados.
    pub months_closed: u32,
    /// Reliquias selladas, archivadas incluidas.
    pub relics: u32,
}

type Metric = fn(&Metrics) -> u32;

/// Clave → métrica y meta, como `PROGRESS_METRICS` de la v1.
const PROGRESS: [(&str, Metric, u32); 30] = [
    ("first_blood", |m| m.habit_logs, 1),
    ("iron_constancy", |m| m.max_streak, 7),
    ("iron_month", |m| m.max_streak, 30),
    ("streak_60", |m| m.max_streak, 60),
    ("streak_centurion", |m| m.max_streak, 100),
    ("polymath", |m| m.habit_categories, 4),
    ("focus_centurion", |m| m.pomodoros, 100),
    ("focus_legend", |m| m.pomodoros, 250),
    ("ascension", |m| m.level, 5),
    ("contemplator", |m| m.level, 10),
    ("archon", |m| m.level, 15),
    ("ether_being", |m| m.level, 20),
    ("archivist", |m| m.diary_entries, 30),
    ("diary_century", |m| m.diary_entries, 100),
    ("task_centurion", |m| m.tasks_done, 100),
    (GREAT_REVIEW, |m| m.reviews, GREAT_REVIEW_COUNT),
    (QUEST_DEVOTEE, |m| m.quests_claimed, QUEST_DEVOTEE_COUNT),
    (FIRST_SESSION, |m| m.training_sessions, 1),
    (TRAINING_50, |m| m.training_sessions, 50),
    (TRAINING_200, |m| m.training_sessions, 200),
    (
        TRAINING_MONTH,
        |m| m.training_month_days,
        TRAINING_MONTH_DAYS,
    ),
    (TRIATHLETE, |m| m.training_kinds_best_week, TRIATHLETE_KINDS),
    (FIRST_STRENGTH_GOAL, |m| m.strength_goals, 1),
    (STRENGTH_GOAL_HOARD, |m| m.strength_goals, 3),
    (FIRST_ENTRY, |m| m.ledger_days, 1),
    (LEDGER_30, |m| m.ledger_days, 30),
    (LEDGER_180, |m| m.ledger_days, 180),
    (CLOSED_BOOKS, |m| m.months_closed, CLOSED_BOOKS_MONTHS),
    (FIRST_RELIC, |m| m.relics, 1),
    (RELIC_HOARD, |m| m.relics, 3),
    // los de `NOT_PORTED` entran aquí con su métrica cuando se porte su módulo
];

/// Sí o no: media barra sería una cifra inventada (v1, comentario de `PROGRESS_METRICS`).
#[cfg(test)] // solo lo comprueba `every_catalog_key_is_decided`
const NO_METRIC: [&str; 3] = [TOTAL_DISCIPLINE, PROJECT_MASTER, FULL_LEDGER];

/// Su métrica es de un módulo que la v2 todavía no tiene: progreso 0 (decisión 1).
#[cfg(test)]
const NOT_PORTED: [&str; 1] = ["introspection"];

/// Progreso en [0, 1] de un logro: 1 si está desbloqueado; si no, `min(1, valor / meta)`, o 0
/// si no tiene métrica (v1: `routers/achievements.py::list_achievements`).
pub fn progress(key: &str, unlocked: bool, m: &Metrics) -> f64 {
    if unlocked {
        return 1.0;
    }
    PROGRESS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or(0.0, |(_, metric, target)| {
            (f64::from(metric(m)) / f64::from(*target)).min(1.0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cadence::WeekdaySet;
    use crate::habits::Marks;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn run(from: &str, to: &str) -> Marks {
        d(from).iter_days().take_while(|x| *x <= d(to)).collect()
    }

    fn facts(level: u32, streak: u32, cats: usize, discipline: bool) -> Vec<&'static str> {
        earned_on_mark(MarkFacts {
            level,
            streak,
            active_categories: cats,
            total_discipline: discipline,
        })
    }

    #[test]
    fn thresholds_are_inclusive_and_in_v1_order() {
        assert_eq!(facts(4, 6, 3, false), ["first_blood"]);
        assert_eq!(
            facts(5, 7, 4, true),
            [
                "ascension",
                "first_blood",
                "iron_constancy",
                "polymath",
                "total_discipline"
            ]
        );
        assert_eq!(
            facts(20, 100, 1, false),
            [
                "ascension",
                "contemplator",
                "archon",
                "ether_being",
                "first_blood",
                "iron_constancy",
                "iron_month",
                "streak_60",
                "streak_centurion"
            ]
        );
    }

    fn habit<'a>(days: Option<WeekdaySet>, created: &str, marks: &'a Marks) -> DailyHabit<'a> {
        DailyHabit {
            id: "h",
            days,
            created_on: d(created),
            marks,
        }
    }

    #[test]
    fn discipline_needs_seven_real_days() {
        // 2026-03-08 es domingo; la ventana es del 2 al 8
        let m = run("2026-03-02", "2026-03-08");
        let today = d("2026-03-08");
        assert!(total_discipline(&[habit(None, "2026-03-02", &m)], today));
        // creado un día tarde: nadie lleva la ventana entera
        assert!(!total_discipline(&[habit(None, "2026-03-03", &m)], today));
        assert!(!total_discipline(&[], today));
    }

    #[test]
    fn discipline_fails_on_a_missed_day_of_a_habit_that_existed() {
        let mut m = run("2026-03-02", "2026-03-08");
        m.remove(&d("2026-03-05"));
        assert!(!total_discipline(
            &[habit(None, "2026-03-02", &m)],
            d("2026-03-08")
        ));
    }

    #[test]
    fn discipline_ignores_days_off_and_days_before_a_habit_existed() {
        let lv = WeekdaySet::parse("0,1,2,3,4").unwrap();
        // L–V marcado toda la semana, sin el fin de semana: los días que no toca no cuentan
        let weekdays = run("2026-03-02", "2026-03-06");
        let old = run("2026-03-02", "2026-03-08");
        // el nuevo solo cuenta desde que existe
        let new = run("2026-03-07", "2026-03-08");
        let today = d("2026-03-08");
        assert!(total_discipline(
            &[
                habit(lv, "2026-03-02", &weekdays),
                habit(None, "2026-03-02", &old),
                habit(None, "2026-03-07", &new),
            ],
            today
        ));
    }

    // ---- progreso (fase-5-logros.md, 5.1.1: casos de `PROGRESS_METRICS` de la v1) ----

    fn m() -> Metrics {
        Metrics::default()
    }

    #[test]
    fn unlocked_is_full_whatever_the_metrics() {
        assert_eq!(progress("first_blood", true, &m()), 1.0);
        assert_eq!(progress("total_discipline", true, &m()), 1.0);
    }

    #[test]
    fn locked_is_value_over_target_capped_at_one() {
        let x = Metrics {
            habit_categories: 3,
            max_streak: 10,
            pomodoros: 100,
            level: 4,
            ..m()
        };
        assert_eq!(progress("polymath", false, &x), 0.75);
        assert_eq!(progress("iron_constancy", false, &x), 1.0);
        assert_eq!(progress("iron_month", false, &x), 10.0 / 30.0);
        assert_eq!(progress("focus_legend", false, &x), 0.4);
        assert_eq!(progress("ascension", false, &x), 0.8);
        assert_eq!(progress("first_blood", false, &x), 0.0);
    }

    #[test]
    fn yes_or_no_achievements_have_no_bar() {
        let x = Metrics {
            habit_logs: 500,
            max_streak: 500,
            habit_categories: 9,
            pomodoros: 500,
            level: 30,
            diary_entries: 500,
            tasks_done: 500,
            reviews: 500,
            quests_claimed: 500,
            training_sessions: 500,
            training_month_days: 31,
            training_kinds_best_week: 3,
            strength_goals: 500,
            ledger_days: 500,
            months_closed: 500,
            relics: 500,
        };
        for key in ["total_discipline", "project_master", "full_ledger"] {
            assert_eq!(progress(key, false, &x), 0.0, "{key}");
        }
    }

    #[test]
    fn each_metric_feeds_its_achievements() {
        let x = Metrics {
            habit_logs: 1,
            diary_entries: 15,
            tasks_done: 50,
            reviews: 3,
            quests_claimed: 4,
            ..m()
        };
        assert_eq!(progress("first_blood", false, &x), 1.0);
        assert_eq!(progress("archivist", false, &x), 0.5);
        assert_eq!(progress("diary_century", false, &x), 0.15);
        assert_eq!(progress("task_centurion", false, &x), 0.5);
        assert_eq!(progress("great_review", false, &x), 0.75);
        assert_eq!(progress("quest_devotee", false, &x), 0.4);
    }

    #[test]
    fn training_metrics_feed_the_palestra_achievements() {
        // `PROGRESS_METRICS` de la v1: sesiones, mejor mes, mejor semana y metas selladas
        let x = Metrics {
            training_sessions: 25,
            training_month_days: 9,
            training_kinds_best_week: 2,
            strength_goals: 2,
            ..m()
        };
        assert_eq!(progress("first_session", false, &x), 1.0);
        assert_eq!(progress("training_50", false, &x), 0.5);
        assert_eq!(progress("training_200", false, &x), 0.125);
        assert_eq!(progress("training_month", false, &x), 0.75);
        assert_eq!(progress("triathlete", false, &x), 2.0 / 3.0);
        assert_eq!(progress("first_strength_goal", false, &x), 1.0);
        assert_eq!(progress("strength_goal_hoard", false, &x), 2.0 / 3.0);
    }

    #[test]
    fn ledger_metrics_feed_the_erario_achievements() {
        let x = Metrics {
            ledger_days: 45,
            months_closed: 1,
            relics: 2,
            ..m()
        };
        assert_eq!(progress("first_entry", false, &x), 1.0);
        assert_eq!(progress("ledger_30", false, &x), 1.0);
        assert_eq!(progress("ledger_180", false, &x), 0.25);
        assert_eq!(progress("closed_books", false, &x), 1.0 / 3.0);
        assert_eq!(progress("first_relic", false, &x), 1.0);
        assert_eq!(progress("relic_hoard", false, &x), 2.0 / 3.0);
    }

    #[test]
    fn ledger_days_unlock_by_practice() {
        let at = |level, days| earned_on_ledger_day(LedgerDayFacts { level, days });
        assert_eq!(at(1, 1), ["first_entry"]);
        assert_eq!(at(1, 29), ["first_entry"]);
        assert_eq!(at(1, 30), ["first_entry", "ledger_30"]);
        assert_eq!(at(1, 179), ["first_entry", "ledger_30"]);
        assert_eq!(
            at(5, 180),
            ["ascension", "first_entry", "ledger_30", "ledger_180"]
        );
    }

    #[test]
    fn closing_months_unlocks_three_and_a_clean_one() {
        let at = |level, months_closed, any_clean| {
            earned_on_month_close(MonthCloseFacts {
                level,
                months_closed,
                any_clean,
            })
        };
        assert!(at(1, 2, false).is_empty());
        assert_eq!(at(1, 3, false), ["closed_books"]);
        assert_eq!(at(1, 1, true), ["full_ledger"]);
        assert_eq!(at(5, 3, true), ["ascension", "closed_books", "full_ledger"]);
    }

    #[test]
    fn sealed_relics_unlock_one_and_three() {
        let at = |level, sealed_relics| {
            earned_on_relic(RelicFacts {
                level,
                sealed_relics,
            })
        };
        assert_eq!(at(1, 1), ["first_relic"]);
        assert_eq!(at(1, 2), ["first_relic"]);
        assert_eq!(at(5, 3), ["ascension", "first_relic", "relic_hoard"]);
    }

    #[test]
    fn quest_devotee_needs_ten_claims() {
        let at = |level, claimed| earned_on_quest(QuestFacts { level, claimed });
        assert!(at(1, 9).is_empty());
        assert_eq!(at(1, 10), ["quest_devotee"]);
        assert_eq!(at(5, 10), ["ascension", "quest_devotee"]);
    }

    #[test]
    fn great_review_needs_four_reviews() {
        let at = |level, reviews| earned_on_review(ReviewFacts { level, reviews });
        assert!(at(1, 3).is_empty());
        assert_eq!(at(1, 4), ["great_review"]);
        assert_eq!(at(5, 4), ["ascension", "great_review"]);
    }

    #[test]
    fn every_catalog_key_is_decided() {
        let catalog = include_str!("../../../migrations/0003_achievements.sql");
        let keys: Vec<&str> = catalog
            .lines()
            .filter_map(|l| l.trim().strip_prefix("('"))
            .filter_map(|l| l.split('\'').next())
            .collect();
        assert_eq!(keys.len(), 34);
        for key in keys {
            let decided = PROGRESS.iter().any(|(k, _, _)| *k == key)
                || NO_METRIC.contains(&key)
                || NOT_PORTED.contains(&key);
            assert!(decided, "{key} no tiene métrica decidida");
        }
    }
}
