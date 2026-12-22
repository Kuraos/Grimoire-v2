//! Casos de la 5.7.1 (fase-5-entrenamiento.md): sesiones, metas y medidas.
//!
//! Los esperados salen de correr el código de la v1 (`constants.estimated_1rm_g`,
//! `routers.training._pace_s_per_km`, la media de `body_metric_series`) y de sus tests de
//! `test_api.py` (1684–2104), no de cálculos a mano. Donde la v2 difiere (filas 68, 71 y 73 de
//! `caracterizacion-v1.md`) el test dice qué daba la v1.

use chrono::NaiveDate;
use grimoire_domain::training::{
    BodyMetricKind, CardioKind, Goal, InvalidGoal, InvalidSession, Kind, MUSCLE_GROUPS,
    SessionFields, Set, body_trend, epley_g, exercise_id, goal_progress, goal_reached,
    low_confidence, muscle_group, normalize_name, pace_s_per_km, training_day, validate_goal,
    validate_session, volume_g,
};
use grimoire_domain::training::{InvalidBodyMetric, session_xp, validate_body_metric};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

const TODAY: &str = "2026-12-22";

/// `_serie` de los tests de la v1: kilos a gramos.
fn set(ex: &str, reps: u32, kg: f64) -> Set {
    Set {
        exercise_id: ex.to_string(),
        reps,
        weight_g: (kg * 1000.0).round() as i64,
        rpe: None,
    }
}

fn session(kind: Kind) -> SessionFields<'static> {
    SessionFields {
        kind,
        local_date: d(TODAY),
        duration_s: None,
        intensity: None,
        techniques: None,
        cardio_kind: None,
        distance_m: None,
        sets: &[],
    }
}

fn check(s: &SessionFields) -> Result<(), InvalidSession> {
    validate_session(s, d(TODAY))
}

fn goal(ex: &str, kg: f64, reps: u32) -> Goal<'_> {
    Goal {
        exercise_id: ex,
        target_weight_g: (kg * 1000.0).round() as i64,
        target_reps: reps,
        sealed: false,
        archived: false,
    }
}

// ---------------------------------------------------------------- derivados

#[test]
fn epley_returns_the_weight_itself_for_a_single() {
    // v1 `test_epley_returns_the_weight_itself_for_a_single`
    assert_eq!(epley_g(100_000, 1), 100_000);
    assert_eq!(epley_g(80_000, 5), 93_333);
    assert_eq!(epley_g(40_000, 12), 56_000);
    assert!(!low_confidence(1));
    assert!(low_confidence(12));
    // el borde: diez todavía es fiable, once no (`reps > EPLEY_CONFIDENT_REPS`)
    assert!(!low_confidence(10));
    assert!(low_confidence(11));
    // v1: `estimated_1rm_g(0, 10)` y `(100000, 0)`
    assert_eq!(epley_g(0, 10), 0);
    assert_eq!(epley_g(100_000, 0), 100_000);
}

#[test]
fn epley_rounds_halves_up() {
    // fila 73: 15 g × (1 + 3/30) = 16,5. La v1 da 16 (`round` al par); la v2, 17. Con pesos
    // múltiplos de 10 g no hay mitades exactas, así que la v1 y la v2 coinciden siempre.
    assert_eq!(epley_g(15, 3), 17);
}

#[test]
fn pace_needs_a_distance() {
    // v1 `test_pace_needs_a_distance`: 6400 m en 2040 s = 5:19 /km
    assert_eq!(pace_s_per_km(Some(6400), Some(2040)), Some(319));
    assert_eq!(pace_s_per_km(None, Some(1800)), None);
    assert_eq!(pace_s_per_km(Some(0), Some(1800)), None);
    assert_eq!(pace_s_per_km(Some(5000), None), None);
}

#[test]
fn pace_rounds_halves_up() {
    // fila 73: 1 s en 2000 m = 0,5 s/km y en 400 m = 2,5; la v1 da 0 y 2
    assert_eq!(pace_s_per_km(Some(2000), Some(1)), Some(1));
    assert_eq!(pace_s_per_km(Some(400), Some(1)), Some(3));
}

#[test]
fn volume_is_derived() {
    // v1 `test_volume_is_derived_and_never_stored`: 725 + 620 + 495 = 1840 kg
    let sets = [set("a", 10, 72.5), set("a", 8, 77.5), set("a", 6, 82.5)];
    assert_eq!(volume_g(&sets), 1_840_000);
    assert_eq!(volume_g(&[]), 0);
}

#[test]
fn body_trend_is_a_four_point_moving_average() {
    // `body_metric_series` de la v1 sobre estas medidas da exactamente esto
    assert_eq!(
        body_trend(&[76_900, 77_100, 76_800, 77_200, 76_500]),
        [76_900, 77_000, 76_933, 77_000, 76_900]
    );
    assert_eq!(body_trend(&[76_900]), [76_900]);
    assert!(body_trend(&[]).is_empty());
}

#[test]
fn body_trend_rounds_halves_up() {
    // fila 73: (76901 + 76900) / 2 = 76900,5; la v1 da 76900
    assert_eq!(body_trend(&[76_901, 76_900]), [76_901, 76_901]);
}

// ---------------------------------------------------------------- sesiones

#[test]
fn a_session_refuses_fields_from_another_modality() {
    // v1 `test_a_session_refuses_fields_from_another_modality` (400 en la v1)
    let mut s = session(Kind::Strength);
    s.distance_m = Some(5000);
    assert_eq!(check(&s), Err(InvalidSession::CardioFieldsOutsideCardio));

    let mut s = session(Kind::Cardio);
    s.intensity = Some(4);
    assert_eq!(check(&s), Err(InvalidSession::HemaFieldsOutsideHema));

    let sets = [set("a", 5, 50.0)];
    let mut s = session(Kind::Cardio);
    s.cardio_kind = Some(CardioKind::Run);
    s.sets = &sets;
    assert_eq!(check(&s), Err(InvalidSession::SetsOutsideStrength));

    let mut s = session(Kind::Hema);
    s.cardio_kind = Some(CardioKind::Bike);
    assert_eq!(check(&s), Err(InvalidSession::CardioFieldsOutsideCardio));

    let mut s = session(Kind::Strength);
    s.techniques = Some("Zwerchhau");
    assert_eq!(check(&s), Err(InvalidSession::HemaFieldsOutsideHema));
}

#[test]
fn a_falsy_field_from_another_modality_is_refused_too() {
    // la v1 dejaba pasar `distance_m: 0` y `techniques: ""` en fuerza (falsos en Python)
    let mut s = session(Kind::Strength);
    s.distance_m = Some(0);
    assert_eq!(check(&s), Err(InvalidSession::CardioFieldsOutsideCardio));
    let mut s = session(Kind::Strength);
    s.techniques = Some("");
    assert_eq!(check(&s), Err(InvalidSession::HemaFieldsOutsideHema));
}

#[test]
fn valid_sessions_of_each_modality() {
    // las de los tests de la v1: HEMA de 90 min a intensidad 4, cardio de 5 km en 30 min
    let sets = [set("a", 1, 100.0), set("a", 5, 80.0), set("a", 12, 40.0)];
    let mut s = session(Kind::Strength);
    s.sets = &sets;
    assert_eq!(check(&s), Ok(()));

    let mut s = session(Kind::Hema);
    s.duration_s = Some(5400);
    s.intensity = Some(4);
    s.techniques = Some("Zwerchhau, Krumphau");
    assert_eq!(check(&s), Ok(()));

    let mut s = session(Kind::Cardio);
    s.cardio_kind = Some(CardioKind::Run);
    s.distance_m = Some(5000);
    s.duration_s = Some(1800);
    assert_eq!(check(&s), Ok(()));

    // una sesión de fuerza sin series vale (solo el nombre), como en la v1
    assert_eq!(check(&session(Kind::Strength)), Ok(()));
}

#[test]
fn a_future_date_is_refused() {
    // fila 71: la v1 guardaba una sesión del 2030
    let mut s = session(Kind::Hema);
    s.local_date = d("2026-12-23");
    assert_eq!(check(&s), Err(InvalidSession::FutureDate));
    s.local_date = d("2030-01-01");
    assert_eq!(check(&s), Err(InvalidSession::FutureDate));
    // hoy y una fecha vieja sí (la v1 asienta sesiones de hace 9 días)
    s.local_date = d(TODAY);
    assert_eq!(check(&s), Ok(()));
    s.local_date = d("2026-12-13");
    assert_eq!(check(&s), Ok(()));
}

#[test]
fn ranges_follow_the_v1_caps() {
    let mut s = session(Kind::Hema);
    s.duration_s = Some(0);
    assert_eq!(check(&s), Err(InvalidSession::Duration));
    s.duration_s = Some(86_401);
    assert_eq!(check(&s), Err(InvalidSession::Duration));
    s.duration_s = Some(86_400);
    assert_eq!(check(&s), Ok(()));
    s.intensity = Some(0);
    assert_eq!(check(&s), Err(InvalidSession::Intensity));
    s.intensity = Some(6);
    assert_eq!(check(&s), Err(InvalidSession::Intensity));

    let mut s = session(Kind::Cardio);
    s.distance_m = Some(-1);
    assert_eq!(check(&s), Err(InvalidSession::Distance));
    s.distance_m = Some(1_000_001);
    assert_eq!(check(&s), Err(InvalidSession::Distance));
    s.distance_m = Some(0);
    assert_eq!(check(&s), Ok(()));

    let cases: [(Set, InvalidSession); 5] = [
        (set("a", 0, 50.0), InvalidSession::Reps),
        (set("a", 1001, 50.0), InvalidSession::Reps),
        (set("a", 5, -0.001), InvalidSession::Weight),
        (set("a", 5, 1000.001), InvalidSession::Weight),
        (
            Set {
                rpe: Some(11),
                ..set("a", 5, 50.0)
            },
            InvalidSession::Rpe,
        ),
    ];
    for (bad, err) in cases {
        let sets = [bad];
        let mut s = session(Kind::Strength);
        s.sets = &sets;
        assert_eq!(check(&s), Err(err));
    }
    // el peso 0 es legítimo y los topes exactos valen
    let sets = [set("a", 1000, 0.0), set("a", 1, 1000.0)];
    let mut s = session(Kind::Strength);
    s.sets = &sets;
    assert_eq!(check(&s), Ok(()));
}

#[test]
fn at_most_one_hundred_sets() {
    let sets: Vec<Set> = (0..101).map(|_| set("a", 10, 0.0)).collect();
    let mut s = session(Kind::Strength);
    s.sets = &sets[..100];
    assert_eq!(check(&s), Ok(()));
    s.sets = &sets;
    assert_eq!(check(&s), Err(InvalidSession::TooManySets));
}

#[test]
fn kinds_round_trip() {
    for k in [Kind::Strength, Kind::Hema, Kind::Cardio] {
        assert_eq!(Kind::parse(k.as_str()), Some(k));
    }
    for k in [CardioKind::Run, CardioKind::Bike, CardioKind::Other] {
        assert_eq!(CardioKind::parse(k.as_str()), Some(k));
    }
    assert_eq!(Kind::parse("yoga"), None);
    assert_eq!(CardioKind::parse("swim"), None);
}

// ---------------------------------------------------------------- XP del día

#[test]
fn the_training_day_is_the_day_of_the_act() {
    let today = d(TODAY);
    // dentro de la gracia de dos días: el día en que se pulsó guardar
    assert_eq!(training_day(today, today), today);
    assert_eq!(training_day(d("2026-12-21"), today), d("2026-12-21"));
    assert_eq!(training_day(d("2026-12-20"), today), d("2026-12-20"));
    // más viejo, o de un reloj adelantado: hoy
    assert_eq!(training_day(d("2026-12-19"), today), today);
    assert_eq!(training_day(d("2026-12-23"), today), today);
    // cruza el año
    assert_eq!(
        training_day(d("2026-12-31"), d("2027-01-02")),
        d("2026-12-31")
    );
}

// ---------------------------------------------------------------- metas

#[test]
fn a_strength_goal_is_reached_with_any_heavier_set() {
    // v1 `test_a_strength_goal_pays_a_flat_fifty`: 120 kg sella una meta de 100; el pago es
    // plano (`STRENGTH_GOAL_XP`), así que pasarse no cambia nada aquí
    let g = goal("sentadilla", 100.0, 1);
    assert!(goal_reached(&g, &[set("sentadilla", 1, 120.0)]));
    assert!(goal_reached(&g, &[set("sentadilla", 1, 100.0)]));
    assert!(!goal_reached(&g, &[set("sentadilla", 1, 99.999)]));
    assert_eq!(
        goal_progress(&g, &[set("sentadilla", 1, 120.0)]),
        (120_000, 1)
    );
}

#[test]
fn a_bodyweight_goal_needs_a_real_set() {
    // v1 `test_a_bodyweight_goal_needs_a_real_set`: 0 kg × 10 reps
    let g = goal("dominadas", 0.0, 10);
    assert!(!goal_reached(&g, &[]));
    assert_eq!(goal_progress(&g, &[]), (0, 0));
    assert!(!goal_reached(&g, &[set("dominadas", 8, 0.0)]));
    assert_eq!(goal_progress(&g, &[set("dominadas", 8, 0.0)]), (0, 0));
    assert!(goal_reached(&g, &[set("dominadas", 10, 0.0)]));
}

#[test]
fn only_a_set_of_this_write_can_seal_a_goal() {
    // fila 68, comprobada en la v1: con 70 kg ya levantados, una meta de 50 kg se sellaba con
    // una serie de 10 kg, porque se comparaba con el mejor de todo el historial
    let g = goal("remo", 50.0, 1);
    let history = [set("remo", 5, 70.0), set("remo", 1, 10.0)];
    assert_eq!(goal_progress(&g, &history), (70_000, 2));
    assert!(!goal_reached(&g, &[set("remo", 1, 10.0)]));
    // una serie posterior que la alcanza sí (v1 `test_lowering_the_target_does_not_award_the_goal`)
    assert!(goal_reached(&g, &[set("remo", 1, 60.0)]));
}

#[test]
fn a_sealed_or_archived_goal_never_reseals() {
    // v1 `test_a_strength_goal_seals_once_and_cannot_be_recharged`
    let heavy = [set("peso muerto", 3, 100.0)];
    let mut g = goal("peso muerto", 80.0, 1);
    g.sealed = true;
    assert!(!goal_reached(&g, &heavy));
    let mut g = goal("peso muerto", 80.0, 1);
    g.archived = true;
    assert!(!goal_reached(&g, &heavy));
}

#[test]
fn goal_progress_is_per_exercise_and_derived() {
    // v1 `test_goal_progress_is_per_exercise_and_derived`
    let sets = [set("banca", 1, 90.0)];
    assert_eq!(goal_progress(&goal("banca", 200.0, 1), &sets), (90_000, 1));
    assert_eq!(goal_progress(&goal("militar", 200.0, 1), &sets), (0, 0));
    assert!(!goal_reached(&goal("militar", 0.0, 1), &sets));
}

#[test]
fn goal_progress_only_counts_sets_with_enough_reps() {
    let g = goal("banca", 80.0, 5);
    let sets = [
        set("banca", 1, 100.0),
        set("banca", 5, 70.0),
        set("banca", 8, 60.0),
    ];
    assert_eq!(goal_progress(&g, &sets), (70_000, 2));
    assert!(!goal_reached(&g, &sets));
}

#[test]
fn goal_targets_follow_the_v1_caps() {
    assert_eq!(validate_goal(0, 1), Ok(()));
    assert_eq!(validate_goal(1_000_000, 1000), Ok(()));
    assert_eq!(validate_goal(-1, 1), Err(InvalidGoal::Weight));
    assert_eq!(validate_goal(1_000_001, 1), Err(InvalidGoal::Weight));
    assert_eq!(validate_goal(100_000, 0), Err(InvalidGoal::Reps));
    assert_eq!(validate_goal(100_000, 1001), Err(InvalidGoal::Reps));
}

// ---------------------------------------------------------------- catálogos y ids

#[test]
fn muscle_groups_match_the_v1_defaults() {
    // `MUSCLE_GROUP_DEFAULTS`, en su orden
    let names: Vec<_> = MUSCLE_GROUPS.iter().map(|g| g.name).collect();
    assert_eq!(
        names,
        ["Pierna", "Espalda", "Pecho", "Hombro", "Brazo", "Core"]
    );
    assert_eq!(muscle_group("legs").unwrap().name, "Pierna");
    assert_eq!(muscle_group("Pierna"), None);
}

#[test]
fn body_metric_units_match_the_v1() {
    // `BODY_METRIC_UNITS`
    let units: Vec<_> = BodyMetricKind::ALL
        .iter()
        .map(|k| (k.as_str(), k.unit()))
        .collect();
    assert_eq!(
        units,
        [
            ("weight", "kg"),
            ("waist", "cm"),
            ("chest", "cm"),
            ("arm", "cm"),
            ("thigh", "cm"),
            ("hip", "cm"),
        ]
    );
    assert_eq!(BodyMetricKind::parse("waist"), Some(BodyMetricKind::Waist));
    assert_eq!(BodyMetricKind::parse("neck"), None);
}

#[test]
fn exercise_id_matches_python_and_npm() {
    // uuid.uuid5(uuid.NAMESPACE_URL, "urn:grimoire:exercise:press banca") en Python y
    // v5("urn:grimoire:exercise:press banca", v5.URL) con `uuid` de npm dan este mismo id
    const PRESS_BANCA: &str = "95f169bb-b41f-5419-b7fe-3552cbaeaaa6";
    assert_eq!(
        exercise_id("Press Banca ").unwrap().to_string(),
        PRESS_BANCA
    );
    // idempotente por nombre sin distinguir mayúsculas (v1 `create_exercise`)
    assert_eq!(
        exercise_id("  press banca").unwrap().to_string(),
        PRESS_BANCA
    );
    assert_eq!(exercise_id("PRESS BANCA").unwrap().to_string(), PRESS_BANCA);
    assert_ne!(
        exercise_id("Press banca inclinado"),
        exercise_id("Press banca")
    );
    assert_eq!(exercise_id("   "), None);
}

#[test]
fn names_normalize_like_the_v1() {
    assert_eq!(
        normalize_name(" Flexión Diamante "),
        Some("flexión diamante".into())
    );
    assert_eq!(normalize_name(""), None);
}

#[test]
fn a_session_pays_the_day_once_and_fifty_per_goal() {
    // v1: 5 del día + 50 planos de la meta (`test_a_strength_goal_pays_a_flat_fifty`: 55); el día
    // ya pagado no repaga (`test_training_pays_once_a_day_no_matter_how_many_sessions`)
    assert_eq!(session_xp(false, 0), 5);
    assert_eq!(session_xp(false, 1), 55);
    assert_eq!(session_xp(true, 0), 0);
    assert_eq!(session_xp(true, 2), 100);
}

#[test]
fn a_body_metric_must_be_positive() {
    // v1 `BodyMetricCreate`: `value_milli` > 0
    assert_eq!(validate_body_metric(76_900), Ok(()));
    assert_eq!(validate_body_metric(1), Ok(()));
    assert_eq!(validate_body_metric(0), Err(InvalidBodyMetric));
    assert_eq!(validate_body_metric(-5), Err(InvalidBodyMetric));
}
