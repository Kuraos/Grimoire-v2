//! Catálogo de calistenia y sus plantillas (v1: `calistenia_catalog.py`; fase-5-entrenamiento.md,
//! decisión 2).
//!
//! **Generado**, no escrito a mano: transcripción de correr `calistenia_catalog.py` de la v1 con
//! Python. `tests/training_catalog_v1.json` es la misma salida y el test la compara entera.
//! Los nombres son la identidad (el id es `exercise_id(nombre)`): no se renombran nunca. Las
//! notas son de la v1, con sus advertencias de lo que no es del libro.
//!
//! En los estáticos, los que llevan «(s)», las repeticiones son segundos (convención de la v1).

use uuid::Uuid;

use super::exercise_id;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogExercise {
    pub name: &'static str,
    /// Clave de `MUSCLE_GROUPS`.
    pub muscle_group: &'static str,
    /// El ejercicio más fácil del que este viene, por nombre.
    pub progresses_from: Option<&'static str>,
    /// Repeticiones (o segundos) a partir de las cuales está dominado.
    pub mastery_reps: u32,
    pub notes: &'static str,
}

impl CatalogExercise {
    pub fn id(&self) -> Uuid {
        exercise_id(self.name).expect("los nombres del catálogo no están vacíos")
    }

    pub fn progresses_from_id(&self) -> Option<Uuid> {
        self.progresses_from.and_then(exercise_id)
    }
}

/// Una lista de ejercicios con series y repeticiones objetivo para precargar el formulario. No
/// asienta nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    pub name: &'static str,
    pub notes: &'static str,
    /// (ejercicio, series, repeticiones)
    pub items: &'static [(&'static str, u32, u32)],
}

impl Template {
    /// Ids de sus ejercicios, en orden y con repetidos si los hubiera.
    pub fn exercise_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.items
            .iter()
            .filter_map(|(name, _, _)| exercise_id(name))
    }
}

pub const CATALOG: [CatalogExercise; 47] = [
    CatalogExercise {
        name: "Flexión inclinada",
        muscle_group: "chest",
        progresses_from: None,
        mastery_reps: 20,
        notes: "Manos en un apoyo alto (banca, barra baja). Cuanto más alto el apoyo, más fácil: baja la altura a medida que subas.",
    },
    CatalogExercise {
        name: "Flexión con rodillas apoyadas",
        muscle_group: "chest",
        progresses_from: Some("Flexión inclinada"),
        mastery_reps: 15,
        notes: "Rodillas en el suelo, espalda recta, rango completo hasta rozar el pecho.",
    },
    CatalogExercise {
        name: "Flexión",
        muscle_group: "chest",
        progresses_from: Some("Flexión con rodillas apoyadas"),
        mastery_reps: 15,
        notes: "Cuerpo en bloque de cabeza a talones. Sin hundir la cadera.",
    },
    CatalogExercise {
        name: "Flexión diamante",
        muscle_group: "arms",
        progresses_from: Some("Flexión"),
        mastery_reps: 12,
        notes: "Manos juntas bajo el pecho; carga más el tríceps.",
    },
    CatalogExercise {
        name: "Flexión espartana",
        muscle_group: "chest",
        progresses_from: Some("Flexión"),
        mastery_reps: 12,
        notes: "Un brazo adelantado y otro atrasado; alterna cuál va delante cada serie.",
    },
    CatalogExercise {
        name: "Flexión de agarre amplio",
        muscle_group: "chest",
        progresses_from: Some("Flexión"),
        mastery_reps: 12,
        notes: "Manos al menos al doble del ancho de hombros.",
    },
    CatalogExercise {
        name: "Flexión arquera",
        muscle_group: "chest",
        progresses_from: Some("Flexión de agarre amplio"),
        mastery_reps: 8,
        notes: "Flexionas un brazo y el otro queda estirado; gira las manos para acompañar. Pone a prueba el hombro: sube despacio.",
    },
    CatalogExercise {
        name: "Flexión explosiva",
        muscle_group: "chest",
        progresses_from: Some("Flexión"),
        mastery_reps: 10,
        notes: "Empuja lo bastante rápido para despegar las manos. Sólo cuando la flexión normal sea fluida.",
    },
    CatalogExercise {
        name: "Flexión declinada",
        muscle_group: "shoulders",
        progresses_from: Some("Flexión"),
        mastery_reps: 12,
        notes: "Pies elevados. Cuanto más alto, más trabajo de hombro.",
    },
    CatalogExercise {
        name: "Pike push-up",
        muscle_group: "shoulders",
        progresses_from: Some("Flexión declinada"),
        mastery_reps: 10,
        notes: "Cadera arriba, manos y pies cerca; la cabeza baja entre los brazos. Hombro que sostiene la guardia.",
    },
    CatalogExercise {
        name: "Flexión hindú",
        muscle_group: "shoulders",
        progresses_from: Some("Pike push-up"),
        mastery_reps: 8,
        notes: "Desde el pike, la cabeza pasa entre los brazos en arco. Técnica compleja: despacio y con calentamiento de hombros.",
    },
    CatalogExercise {
        name: "Fondo en banco",
        muscle_group: "arms",
        progresses_from: None,
        mastery_reps: 20,
        notes: "Manos en un banco a tu espalda, pies en el suelo. El punto de entrada al fondo.",
    },
    CatalogExercise {
        name: "Fondo en barra",
        muscle_group: "chest",
        progresses_from: Some("Fondo en banco"),
        mastery_reps: 12,
        notes: "En paralelas o dos barras. Hombros abajo y lejos de las orejas; si te duele la clavícula, vuelve al banco.",
    },
    CatalogExercise {
        name: "Fondo espartano",
        muscle_group: "chest",
        progresses_from: Some("Fondo en barra"),
        mastery_reps: 8,
        notes: "Fondo con una mano adelantada; alterna el lado.",
    },
    CatalogExercise {
        name: "Dead hang (s)",
        muscle_group: "back",
        progresses_from: None,
        mastery_reps: 45,
        notes: "Colgarte de la barra con brazos estirados. Agarre y antebrazo: reps = segundos. Útil para sostener el arma.",
    },
    CatalogExercise {
        name: "Retracción escapular",
        muscle_group: "back",
        progresses_from: None,
        mastery_reps: 12,
        notes: "Colgado, sube sólo moviendo las escápulas sin doblar codos. Base de toda dominada.",
    },
    CatalogExercise {
        name: "Remo australiano alto",
        muscle_group: "back",
        progresses_from: None,
        mastery_reps: 15,
        notes: "Barra a la altura del pecho o más, cuerpo inclinado hacia atrás. Baja la barra para endurecerlo. La guía lo llama «australian pull-up asistida».",
    },
    CatalogExercise {
        name: "Remo australiano bajo",
        muscle_group: "back",
        progresses_from: Some("Remo australiano alto"),
        mastery_reps: 12,
        notes: "Barra baja, cuerpo casi horizontal; pecho a la barra.",
    },
    CatalogExercise {
        name: "Dominada asistida",
        muscle_group: "back",
        progresses_from: None,
        mastery_reps: 8,
        notes: "Barra baja y pies en el suelo: ayuda lo mínimo con las piernas e irás soltándolas.",
    },
    CatalogExercise {
        name: "Dominada negativa",
        muscle_group: "back",
        progresses_from: Some("Dominada asistida"),
        mastery_reps: 5,
        notes: "Subes con salto o apoyo y bajas lento (3-5 s) por tu cuenta. Reps = bajadas completas.",
    },
    CatalogExercise {
        name: "Dominada supina",
        muscle_group: "back",
        progresses_from: Some("Dominada negativa"),
        mastery_reps: 8,
        notes: "Palmas hacia ti, algo más fácil que la prona por el bíceps.",
    },
    CatalogExercise {
        name: "Dominada prona",
        muscle_group: "back",
        progresses_from: Some("Dominada supina"),
        mastery_reps: 8,
        notes: "Palmas al frente. Barbilla por encima de la barra, descenso completo.",
    },
    CatalogExercise {
        name: "Dominada en agarre neutro",
        muscle_group: "back",
        progresses_from: Some("Dominada supina"),
        mastery_reps: 8,
        notes: "Palmas enfrentadas, la más amable con el hombro.",
    },
    CatalogExercise {
        name: "Dominada arquera",
        muscle_group: "back",
        progresses_from: Some("Dominada prona"),
        mastery_reps: 6,
        notes: "Subes hacia una mano y la otra queda estirada; avanzada.",
    },
    CatalogExercise {
        name: "Sentadilla asistida",
        muscle_group: "legs",
        progresses_from: None,
        mastery_reps: 20,
        notes: "Agarrado a algo para aliviar peso. Espalda recta.",
    },
    CatalogExercise {
        name: "Sentadilla",
        muscle_group: "legs",
        progresses_from: Some("Sentadilla asistida"),
        mastery_reps: 20,
        notes: "Hasta unos 90° de rodilla, espalda recta, rodillas siguiendo los pies.",
    },
    CatalogExercise {
        name: "Zancada",
        muscle_group: "legs",
        progresses_from: Some("Sentadilla"),
        mastery_reps: 12,
        notes: "Complemento mío, no es del libro. Paso largo al frente y baja la rodilla trasera; por pierna. Es el gesto base de la estocada.",
    },
    CatalogExercise {
        name: "Zancada lateral",
        muscle_group: "legs",
        progresses_from: Some("Sentadilla"),
        mastery_reps: 12,
        notes: "Paso al lado y flexiona esa pierna; por lado. Ayuda a ganar movilidad de cadera.",
    },
    CatalogExercise {
        name: "Sentadilla búlgara",
        muscle_group: "legs",
        progresses_from: Some("Zancada"),
        mastery_reps: 12,
        notes: "Pie trasero elevado en un banco; por pierna. Pierna delantera hace todo el trabajo.",
    },
    CatalogExercise {
        name: "Zancada explosiva con cambio",
        muscle_group: "legs",
        progresses_from: Some("Zancada"),
        mastery_reps: 10,
        notes: "Saltas y cambias de pierna en el aire. Potencia de pierna para el avance; sólo con tobillos y rodillas ya fuertes.",
    },
    CatalogExercise {
        name: "Sentadilla explosiva",
        muscle_group: "legs",
        progresses_from: Some("Sentadilla"),
        mastery_reps: 12,
        notes: "Subes con salto. Aterriza suave.",
    },
    CatalogExercise {
        name: "Sentadilla corta a una pierna",
        muscle_group: "legs",
        progresses_from: Some("Sentadilla búlgara"),
        mastery_reps: 8,
        notes: "Sobre una pierna, rango corto; por pierna. Equilibrio y control de rodilla.",
    },
    CatalogExercise {
        name: "Pistol squat asistida",
        muscle_group: "legs",
        progresses_from: Some("Sentadilla corta a una pierna"),
        mastery_reps: 6,
        notes: "Sentadilla a una pierna agarrándote a algo; por pierna.",
    },
    CatalogExercise {
        name: "Pistol squat",
        muscle_group: "legs",
        progresses_from: Some("Pistol squat asistida"),
        mastery_reps: 5,
        notes: "Sentadilla completa a una pierna; por pierna. Meta de largo plazo.",
    },
    CatalogExercise {
        name: "Levantamiento de gemelos",
        muscle_group: "legs",
        progresses_from: None,
        mastery_reps: 25,
        notes: "Elevación de talones en el suelo o en un escalón. Pantorrilla y tobillo: rebote en la guardia.",
    },
    CatalogExercise {
        name: "Curl femoral con peso corporal",
        muscle_group: "legs",
        progresses_from: None,
        mastery_reps: 12,
        notes: "Tumbado, talones apoyados, subes la cadera flexionando las rodillas. Isquios, que equilibran la zancada.",
    },
    CatalogExercise {
        name: "Sentadilla estática contra la pared (s)",
        muscle_group: "legs",
        progresses_from: None,
        mastery_reps: 60,
        notes: "Espalda en la pared, muslos horizontales: reps = segundos.",
    },
    CatalogExercise {
        name: "Plancha abdominal (s)",
        muscle_group: "core",
        progresses_from: None,
        mastery_reps: 60,
        notes: "Antebrazos y puntas de pies, cuerpo recto: reps = segundos.",
    },
    CatalogExercise {
        name: "Plancha lateral (s)",
        muscle_group: "core",
        progresses_from: Some("Plancha abdominal (s)"),
        mastery_reps: 45,
        notes: "De lado sobre un antebrazo, cadera arriba; por lado, reps = segundos. Oblicuos para la rotación del tronco.",
    },
    CatalogExercise {
        name: "Crunch corto en suelo",
        muscle_group: "core",
        progresses_from: None,
        mastery_reps: 25,
        notes: "Sólo se despegan los hombros del suelo.",
    },
    CatalogExercise {
        name: "Tijeras en suelo",
        muscle_group: "core",
        progresses_from: None,
        mastery_reps: 30,
        notes: "Piernas casi estiradas cruzándose arriba y abajo, lumbar pegada al suelo.",
    },
    CatalogExercise {
        name: "Leg raise en suelo",
        muscle_group: "core",
        progresses_from: Some("Crunch corto en suelo"),
        mastery_reps: 15,
        notes: "Piernas elevadas y bajadas sin tocar el suelo, lumbar pegada.",
    },
    CatalogExercise {
        name: "Russian twist crunch",
        muscle_group: "core",
        progresses_from: None,
        mastery_reps: 20,
        notes: "Crunch girando el torso a un lado y a otro. Rotación del tronco para el combate.",
    },
    CatalogExercise {
        name: "Windshield wipers en suelo",
        muscle_group: "core",
        progresses_from: Some("Leg raise en suelo"),
        mastery_reps: 10,
        notes: "Piernas elevadas bajando a un lado y al otro, como un limpiaparabrisas; por lado.",
    },
    CatalogExercise {
        name: "Knee raise en barra",
        muscle_group: "core",
        progresses_from: Some("Leg raise en suelo"),
        mastery_reps: 12,
        notes: "Colgado, subes las rodillas al pecho sin balancear.",
    },
    CatalogExercise {
        name: "L-sit raise en barra",
        muscle_group: "core",
        progresses_from: Some("Knee raise en barra"),
        mastery_reps: 8,
        notes: "Colgado, piernas estiradas hasta formar una L.",
    },
    CatalogExercise {
        name: "Windshield wiper en barra",
        muscle_group: "core",
        progresses_from: Some("L-sit raise en barra"),
        mastery_reps: 5,
        notes: "Colgado, piernas arriba bajándolas de lado a lado. Avanzado.",
    },
];

pub const TEMPLATES: [Template; 4] = [
    Template {
        name: "Nivel 0 — base",
        notes: "Rutina de arranque de la guía, para quien aún no hace las básicas de tren superior. 2-3 veces por semana, no en días seguidos, hasta que se sienta fácil. Calentamiento articular antes y estiramientos después.",
        items: &[
            ("Dominada asistida", 4, 5),
            ("Flexión inclinada", 4, 10),
            ("Remo australiano alto", 4, 8),
            ("Sentadilla", 4, 10),
        ],
    },
    Template {
        name: "Cuerpo completo A",
        notes: "Siguiente paso tras el nivel 0 (con la barra del parque). Un ejercicio por zona: tirón, empuje, pierna, core y hombro.",
        items: &[
            ("Dominada negativa", 4, 5),
            ("Flexión", 4, 10),
            ("Zancada", 4, 10),
            ("Plancha abdominal (s)", 4, 30),
            ("Pike push-up", 4, 6),
        ],
    },
    Template {
        name: "Cuerpo completo B",
        notes: "Alterna con la A. Más tirón de espalda y agarre, y core colgado.",
        items: &[
            ("Remo australiano bajo", 4, 10),
            ("Fondo en banco", 4, 12),
            ("Sentadilla búlgara", 4, 8),
            ("Knee raise en barra", 4, 8),
            ("Flexión declinada", 4, 8),
            ("Dead hang (s)", 3, 30),
        ],
    },
    Template {
        name: "Softcombat — lanza corta y estoque",
        notes: "Diseño propio, no es del libro: es una hipótesis para tu práctica, no una pauta probada. Pierna unilateral y de avance (zancadas), tobillo y pantorrilla, hombro que sostiene el arma, rotación de tronco y agarre. Como complemento a 2 cuerpos completos por semana, no en lugar de ellos.",
        items: &[
            ("Zancada", 4, 10),
            ("Zancada lateral", 3, 10),
            ("Levantamiento de gemelos", 3, 20),
            ("Pike push-up", 4, 6),
            ("Russian twist crunch", 3, 15),
            ("Plancha lateral (s)", 3, 30),
            ("Dead hang (s)", 3, 30),
        ],
    },
];
