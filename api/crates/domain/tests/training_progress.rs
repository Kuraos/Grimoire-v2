//! Casos de la 5.7.2 (fase-5-entrenamiento.md): catálogo, pista de progresión, curva, volumen
//! semanal y logros de la palestra.
//!
//! Los esperados salen de ejecutar la v1: `calistenia_catalog.py` (en
//! `training_catalog_v1.json`), y `/training/progression-hints`, `/exercises/{id}/progress` y
//! `/training/stats` sobre una base temporal con estos mismos datos (2026-12-22). Donde la v2
//! difiere (fila 69) el test dice qué daba la v1.

use std::collections::HashSet;

use chrono::NaiveDate;
use grimoire_domain::achievements::{
    StrengthGoalFacts, TrainingFacts, earned_on_strength_goal, earned_on_training_session,
};
use grimoire_domain::training::{
    CATALOG, DaySets, ExercisePoint, Hint, HintExercise, HintSet, Kind, MUSCLE_GROUPS, TEMPLATES,
    VolumeRow, VolumeWeek, best_month_days, best_week_kinds, exercise_id, exercise_points,
    progression_hints, weekly_volume,
};
use serde_json::Value;

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

// ---------------------------------------------------------------- catálogo

fn golden() -> Value {
    serde_json::from_str(include_str!("training_catalog_v1.json")).unwrap()
}

#[test]
fn catalog_matches_the_v1_output() {
    let g = golden();
    let v1 = g["catalog"].as_array().unwrap();
    assert_eq!(CATALOG.len(), 47);
    assert_eq!(v1.len(), CATALOG.len());
    for (e, x) in CATALOG.iter().zip(v1) {
        assert_eq!(e.name, x["name"]);
        assert_eq!(e.muscle_group, x["group"], "{}", e.name);
        // la clave del grupo corresponde al nombre que la v1 le daba
        let group = MUSCLE_GROUPS
            .iter()
            .find(|m| m.key == e.muscle_group)
            .unwrap();
        assert_eq!(group.name, x["group_v1"], "{}", e.name);
        assert_eq!(e.progresses_from, x["parent"].as_str(), "{}", e.name);
        assert_eq!(u64::from(e.mastery_reps), x["mastery_reps"], "{}", e.name);
        assert_eq!(e.notes, x["notes"], "{}", e.name);
    }
}

#[test]
fn templates_match_the_v1_output() {
    let g = golden();
    let v1 = g["templates"].as_array().unwrap();
    assert_eq!(TEMPLATES.len(), 4);
    assert_eq!(v1.len(), TEMPLATES.len());
    for (t, x) in TEMPLATES.iter().zip(v1) {
        assert_eq!(t.name, x["name"]);
        assert_eq!(t.notes, x["notes"]);
        let items: Vec<(String, u64, u64)> = x["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i[0].as_str().unwrap().to_owned(),
                    i[1].as_u64().unwrap(),
                    i[2].as_u64().unwrap(),
                )
            })
            .collect();
        let ours: Vec<(String, u64, u64)> = t
            .items
            .iter()
            .map(|(n, s, r)| ((*n).to_owned(), u64::from(*s), u64::from(*r)))
            .collect();
        assert_eq!(ours, items, "{}", t.name);
    }
}

#[test]
fn catalog_is_consistent() {
    // v1 `test_calisthenics_catalog_installs_idempotently`: sin nombres repetidos (sin distinguir
    // mayúsculas), todo antecesor existe y todo ejercicio de plantilla también
    let ids: HashSet<_> = CATALOG.iter().map(|e| e.id()).collect();
    assert_eq!(ids.len(), CATALOG.len(), "nombres repetidos en el catálogo");
    for e in &CATALOG {
        if let Some(parent) = e.progresses_from_id() {
            assert!(ids.contains(&parent), "antecesor inexistente de {}", e.name);
        }
        assert!(e.mastery_reps > 0, "{}", e.name);
    }
    for t in &TEMPLATES {
        assert_eq!(t.exercise_ids().count(), t.items.len());
        for id in t.exercise_ids() {
            assert!(ids.contains(&id), "{}: ejercicio inexistente", t.name);
        }
        assert!(t.items.iter().all(|(_, s, r)| *s > 0 && *r > 0));
    }
}

#[test]
fn catalog_ids_are_the_v5_of_their_names() {
    for e in &CATALOG {
        assert_eq!(Some(e.id()), exercise_id(e.name));
        assert_eq!(
            e.progresses_from_id(),
            e.progresses_from.and_then(exercise_id)
        );
    }
    // un ejercicio propio con el mismo nombre (otra caja) cae en la fila del catálogo
    let flexion = CATALOG.iter().find(|e| e.name == "Flexión").unwrap();
    assert_eq!(exercise_id(" flexión "), Some(flexion.id()));
}

// ---------------------------------------------------------------- pista de progresión

fn catalog_ids() -> Vec<String> {
    CATALOG.iter().map(|e| e.id().to_string()).collect()
}

fn hint_exercises(ids: &[String]) -> Vec<HintExercise<'_>> {
    CATALOG
        .iter()
        .zip(ids)
        .map(|(e, id)| HintExercise {
            id,
            progresses_from: e
                .progresses_from
                .map(|p| &ids[CATALOG.iter().position(|x| x.name == p).unwrap()][..]),
            mastery_reps: Some(e.mastery_reps),
        })
        .collect()
}

fn id_of<'a>(ids: &'a [String], name: &str) -> &'a str {
    &ids[CATALOG.iter().position(|e| e.name == name).unwrap()]
}

#[test]
fn progression_hint_needs_two_good_sessions_and_hides_once_advanced() {
    // v1 `test_progression_hint_needs_two_good_sessions_and_hides_once_advanced`, paso a paso;
    // la salida de la v1 tras cada sesión va en el comentario
    let ids = catalog_ids();
    let exercises = hint_exercises(&ids);
    let base = id_of(&ids, "Flexión con rodillas apoyadas");
    let next = id_of(&ids, "Flexión");
    let top = 15; // `mastery_reps` de la base en la v1
    let steps: [(&str, &str, &str, u32, usize); 5] = [
        ("s1", "2026-03-02", base, top, 3),
        ("s2", "2026-03-04", base, top - 1, 3),
        ("s3", "2026-03-06", base, top, 3),
        ("s4", "2026-03-08", base, top, 3),
        ("s5", "2026-03-10", next, 5, 1),
    ];
    let mut sets = Vec::new();
    let mut seen = Vec::new();
    for (session, day, ex, reps, n) in steps {
        for _ in 0..n {
            sets.push(HintSet {
                exercise_id: ex,
                session_id: session,
                local_date: d(day),
                reps,
            });
        }
        seen.push(progression_hints(&exercises, &sets));
    }
    // 02: una sesión no basta; 04: la última se quedó corta; 06: solo una de las dos últimas llega
    assert!(seen[0].is_empty());
    assert!(seen[1].is_empty());
    assert!(seen[2].is_empty());
    // 08: [('Flexión con rodillas apoyadas', ['Flexión'], 15, 2)]
    assert_eq!(
        seen[3],
        [Hint {
            exercise_id: base,
            next_exercise_ids: vec![next],
            mastery_reps: 15,
            sessions_ok: 2,
        }]
    );
    // 10: al entrenar el siguiente, la pista se cumplió
    assert!(seen[4].is_empty());
}

#[test]
fn a_hint_needs_three_mastered_sets_per_session() {
    let ids = catalog_ids();
    let exercises = hint_exercises(&ids);
    let base = id_of(&ids, "Flexión con rodillas apoyadas");
    let set = |s, day, reps| HintSet {
        exercise_id: base,
        session_id: s,
        local_date: d(day),
        reps,
    };
    // dos sesiones con dos series dominadas y una corta cada una: no
    let short = [
        set("a", "2026-03-02", 15),
        set("a", "2026-03-02", 15),
        set("a", "2026-03-02", 9),
        set("b", "2026-03-04", 20),
        set("b", "2026-03-04", 15),
        set("b", "2026-03-04", 14),
    ];
    assert!(progression_hints(&exercises, &short).is_empty());
    // la sesión vieja (corta) ya no cuenta si hay dos más recientes buenas
    let mut good = short.to_vec();
    for s in ["c", "e"] {
        for _ in 0..3 {
            good.push(set(
                s,
                if s == "c" { "2026-03-06" } else { "2026-03-08" },
                16,
            ));
        }
    }
    assert_eq!(progression_hints(&exercises, &good).len(), 1);
}

#[test]
fn an_archived_successor_or_no_mastery_gives_no_hint() {
    // el sucesor archivado no entra en `exercises`: sin sucesor no hay pista
    let sets: Vec<HintSet> = ["a", "b"]
        .iter()
        .flat_map(|s| {
            (0..3).map(move |_| HintSet {
                exercise_id: "base",
                session_id: s,
                local_date: d(if *s == "a" {
                    "2026-03-02"
                } else {
                    "2026-03-04"
                }),
                reps: 20,
            })
        })
        .collect();
    let alone = [HintExercise {
        id: "base",
        progresses_from: None,
        mastery_reps: Some(15),
    }];
    assert!(progression_hints(&alone, &sets).is_empty());
    let no_mastery = [
        HintExercise {
            id: "base",
            progresses_from: None,
            mastery_reps: None,
        },
        HintExercise {
            id: "next",
            progresses_from: Some("base"),
            mastery_reps: Some(10),
        },
    ];
    assert!(progression_hints(&no_mastery, &sets).is_empty());
}

// ---------------------------------------------------------------- curva

fn day(date: &str, sets: &[(u32, i64)]) -> DaySets {
    DaySets {
        local_date: d(date),
        sets: sets.to_vec(),
    }
}

fn point(date: &str, top: i64, est: i64, reps_at_top: u32, low: bool, rec: bool) -> ExercisePoint {
    ExercisePoint {
        local_date: d(date),
        top_weight_g: top,
        est_1rm_g: est,
        reps_at_top,
        low_confidence: low,
        is_record: rec,
    }
}

/// Las sesiones del probe de la v1; el 14 junta dos sesiones del mismo día.
fn bench_days() -> Vec<DaySets> {
    vec![
        day(
            "2026-01-05",
            &[(5, 60_000), (3, 70_000), (3, 70_000), (8, 50_000)],
        ),
        day("2026-01-07", &[(1, 80_000), (12, 40_000)]),
        day("2026-01-09", &[(5, 70_000), (6, 70_000)]),
        day("2026-01-12", &[(15, 0), (20, 0)]),
        day("2026-01-14", &[(2, 82_500), (10, 60_000), (1, 85_000)]),
    ]
}

#[test]
fn exercise_points_match_the_v1() {
    // `GET /training/exercises/{id}/progress` de la v1 sobre esos días
    assert_eq!(
        exercise_points(&bench_days(), 0, 40),
        [
            point("2026-01-05", 70_000, 77_000, 3, false, true),
            point("2026-01-07", 80_000, 80_000, 1, false, true),
            point("2026-01-09", 70_000, 84_000, 6, false, false),
            // todo sin lastre: 1RM 0 y confianza medida con 1 repetición, como la v1
            point("2026-01-12", 0, 0, 20, false, false),
            point("2026-01-14", 85_000, 88_000, 1, false, true),
        ]
    );
}

#[test]
fn exercise_points_keep_the_last_days() {
    // v1 con `?limit=2`
    assert_eq!(
        exercise_points(&bench_days(), 0, 2),
        [
            point("2026-01-12", 0, 0, 20, false, false),
            point("2026-01-14", 85_000, 88_000, 1, false, true),
        ]
    );
}

#[test]
fn a_record_is_measured_against_all_previous_history() {
    // fila 69, comprobada en la v1: tras un día de 60 kg, la ventana de días de 40 kg marcaba el
    // primero como récord, porque el récord empezaba en 0 dentro de la ventana
    let days = [
        day("2026-06-01", &[(1, 60_000)]),
        day("2026-06-03", &[(1, 40_000)]),
        day("2026-06-05", &[(1, 40_000)]),
    ];
    let pts = exercise_points(&days, 0, 2);
    assert_eq!(pts.len(), 2);
    assert!(pts.iter().all(|p| !p.is_record));
    // lo mismo si lo anterior llega como `prior_record` (el worker no lee el historial entero)
    let pts = exercise_points(&days[1..], 60_000, 40);
    assert!(pts.iter().all(|p| !p.is_record));
    // y un peso que sí lo supera es récord
    let pts = exercise_points(&[day("2026-06-07", &[(1, 61_000)])], 60_000, 40);
    assert!(pts[0].is_record);
}

#[test]
fn high_rep_best_estimate_is_low_confidence() {
    // 40 kg × 12 = 56 kg estimados, por encima de 50 × 1: la mejor estimación es poco fiable
    let pts = exercise_points(&[day("2026-02-01", &[(1, 50_000), (12, 40_000)])], 0, 40);
    assert_eq!(pts[0], point("2026-02-01", 50_000, 56_000, 1, true, true));
    assert!(exercise_points(&[], 0, 40).is_empty());
}

// ---------------------------------------------------------------- volumen semanal

#[test]
fn weekly_volume_matches_the_v1_across_the_year() {
    // `GET /training/stats?weeks=3` de la v1 con hoy = miércoles 2027-01-06. En la v1 los grupos
    // eran ids (1 Pierna, 2 Espalda, 3 Pecho); aquí, sus claves
    let row = |date, group, volume| VolumeRow {
        local_date: d(date),
        muscle_group: group,
        volume_g: volume,
    };
    let rows = [
        row("2026-12-20", Some("legs"), 500_000), // domingo antes de la ventana
        row("2026-12-22", Some("legs"), 500_000),
        row("2026-12-22", Some("chest"), 480_000),
        row("2026-12-31", Some("back"), 500_000),
        row("2026-12-31", None, 100_000),
        row("2027-01-01", Some("chest"), 350_000),
        row("2027-01-01", Some("legs"), 0), // sentadilla sin lastre
        row("2027-01-05", Some("legs"), 360_000),
    ];
    assert_eq!(
        weekly_volume(&rows, d("2027-01-06"), 3),
        [
            VolumeWeek {
                week_start: d("2026-12-21"),
                groups: vec![(Some("legs"), 500_000), (Some("chest"), 480_000)],
            },
            VolumeWeek {
                week_start: d("2026-12-28"),
                groups: vec![
                    (Some("legs"), 0),
                    (Some("back"), 500_000),
                    (Some("chest"), 350_000),
                    (None, 100_000),
                ],
            },
            VolumeWeek {
                week_start: d("2027-01-04"),
                groups: vec![(Some("legs"), 360_000)],
            },
        ]
    );
}

#[test]
fn weekly_volume_has_every_week_even_empty() {
    let weeks = weekly_volume(&[], d("2026-12-22"), 10);
    assert_eq!(weeks.len(), 10);
    assert_eq!(weeks[0].week_start, d("2026-10-19"));
    assert_eq!(weeks[9].week_start, d("2026-12-21"));
    assert!(weeks.iter().all(|w| w.groups.is_empty()));
}

// ---------------------------------------------------------------- logros

fn days_in(month_first: &str, n: u32) -> Vec<NaiveDate> {
    d(month_first).iter_days().take(n as usize).collect()
}

#[test]
fn training_month_needs_twelve_distinct_days() {
    // dos sesiones el mismo día cuentan uno
    let mut eleven = days_in("2026-03-01", 11);
    eleven.push(d("2026-03-11"));
    assert_eq!(best_month_days(&eleven), 11);
    let twelve = days_in("2026-03-01", 12);
    assert_eq!(best_month_days(&twelve), 12);
    // repartidos entre dos meses no suman
    let mut split = days_in("2026-03-25", 7);
    split.extend(days_in("2026-04-01", 6));
    assert_eq!(best_month_days(&split), 7);
    assert_eq!(best_month_days(&[]), 0);

    let at = |month_days| {
        earned_on_training_session(TrainingFacts {
            level: 1,
            sessions: 12,
            month_days,
            week_kinds: 1,
        })
    };
    assert_eq!(at(11), ["first_session"]);
    assert_eq!(at(12), ["first_session", "training_month"]);
}

#[test]
fn triathlete_needs_three_kinds_in_one_iso_week() {
    use Kind::*;
    // lunes 28/12/2026 y viernes 1/1/2027 son la misma semana ISO
    let two = [(Strength, d("2026-12-28")), (Hema, d("2027-01-01"))];
    assert_eq!(best_week_kinds(&two), 2);
    let three = [
        (Strength, d("2026-12-28")),
        (Hema, d("2027-01-01")),
        (Cardio, d("2027-01-03")),
    ];
    assert_eq!(best_week_kinds(&three), 3);
    // el cardio del lunes siguiente es otra semana
    let apart = [
        (Strength, d("2026-12-28")),
        (Hema, d("2027-01-01")),
        (Cardio, d("2027-01-04")),
    ];
    assert_eq!(best_week_kinds(&apart), 2);
    assert_eq!(best_week_kinds(&[(Strength, d("2026-12-28")); 3]), 1);

    let at = |week_kinds| {
        earned_on_training_session(TrainingFacts {
            level: 1,
            sessions: 3,
            month_days: 3,
            week_kinds,
        })
    };
    assert_eq!(at(2), ["first_session"]);
    assert_eq!(at(3), ["first_session", "triathlete"]);
}

#[test]
fn session_thresholds_are_inclusive_and_in_v1_order() {
    let at = |level, sessions| {
        earned_on_training_session(TrainingFacts {
            level,
            sessions,
            month_days: 12,
            week_kinds: 3,
        })
    };
    assert_eq!(at(1, 49), ["first_session", "training_month", "triathlete"]);
    assert_eq!(
        at(5, 200),
        [
            "ascension",
            "first_session",
            "training_50",
            "training_200",
            "training_month",
            "triathlete"
        ]
    );
    let none = earned_on_training_session(TrainingFacts {
        level: 1,
        sessions: 0,
        month_days: 0,
        week_kinds: 0,
    });
    assert!(none.is_empty());
}

#[test]
fn strength_goals_count_the_sealed_ones() {
    let at = |level, sealed_goals| {
        earned_on_strength_goal(StrengthGoalFacts {
            level,
            sealed_goals,
        })
    };
    assert!(at(1, 0).is_empty());
    assert_eq!(at(1, 1), ["first_strength_goal"]);
    assert_eq!(at(1, 2), ["first_strength_goal"]);
    assert_eq!(
        at(10, 3),
        [
            "ascension",
            "contemplator",
            "first_strength_goal",
            "strength_goal_hoard"
        ]
    );
}

#[test]
fn a_template_hides_while_one_of_its_exercises_is_missing() {
    // decisión 2: sin catálogo no hay plantillas; con todo instalado, las 4 en su orden
    use grimoire_domain::training::{TEMPLATES, available_templates};
    assert!(available_templates(&HashSet::new()).is_empty());
    let all: HashSet<String> = catalog_ids().into_iter().collect();
    let names: Vec<&str> = available_templates(&all).iter().map(|t| t.name).collect();
    assert_eq!(names, TEMPLATES.iter().map(|t| t.name).collect::<Vec<_>>());
    // archivar (o no tener) un ejercicio de la primera la esconde a ella y a las que lo usen
    let first: Vec<String> = TEMPLATES[0].exercise_ids().map(|u| u.to_string()).collect();
    let missing = &first[0];
    let mut some = all.clone();
    some.remove(missing);
    let shown: Vec<&str> = available_templates(&some).iter().map(|t| t.name).collect();
    let expected: Vec<&str> = TEMPLATES
        .iter()
        .filter(|t| t.exercise_ids().all(|u| &u.to_string() != missing))
        .map(|t| t.name)
        .collect();
    assert_eq!(shown, expected);
    assert!(!shown.contains(&TEMPLATES[0].name));
    assert!(!shown.is_empty(), "las otras plantillas siguen");
}

#[test]
fn the_hint_window_takes_day_90_but_not_day_91() {
    // fila 77: la pista solo mira sesiones de los últimos 90 días
    use grimoire_domain::training::{HINT_WINDOW_DAYS, hint_window_start};
    let today = d("2026-12-22");
    let start = hint_window_start(today);
    assert_eq!(HINT_WINDOW_DAYS, 90);
    assert_eq!(start, d("2026-09-23"));
    assert_eq!((today - start).num_days(), 90); // hace 90 días: entra (>= start)
    assert!(d("2026-09-22") < start); // hace 91: fuera
}
