export interface UserEvent {
  day: string;
  kind: "life_lost" | "life_regained" | "xp_penalty";
  habits: string[];
  xp_penalty: number;
  /** Día aún sin asentar: puede cambiar si llega una marca tardía (ADR 0005). */
  provisional: boolean;
}

export interface User {
  id: string;
  name: string;
  xp: number;
  level: number;
  title: string;
  lives: number;
  settled_through: string | null;
  xp_for_current_level: number;
  xp_for_next_level: number;
  xp_into_level: number;
  xp_span: number;
  events: UserEvent[];
}

export interface Habit {
  id: string;
  name: string;
  category: string;
  frequency: string;
  /** días en que toca, "0,1,4" con 0 = lunes. null = todos (sólo aplica a "daily") */
  days: string | null;
  /** marcas necesarias para dar la semana por hecha (sólo aplica a "weekly") */
  target_per_week: number;
  xp_reward: number;
  color: string;
  active: boolean;
  notes: string | null;
  tags: string | null;
  created_at: string;
  streak: number;
  /** Constancia de los últimos 90 días, en porcentaje. */
  completion_rate: number;
  done_today: boolean;
  /** La última marca, para deshacerla. */
  last_mark: { id: string; local_date: string } | null;
}

/** Lo que se edita de un hábito. */
export type HabitInput = Pick<
  Habit,
  "name" | "category" | "frequency" | "days" | "target_per_week" | "xp_reward" | "color" | "notes" | "tags"
>;

export interface HabitMark {
  id: string;
  local_date: string;
  completed_at: string;
}

export interface HabitDetail extends Habit {
  best_streak: number;
  total_xp: number;
  last_completed: string | null;
  marks: HabitMark[];
  xp_series: { date: string; xp: number }[];
}

export interface HabitCategory {
  id: string;
  name: string;
  color: string;
  habit_count: number;
}

export interface UnlockedAchievement {
  key: string;
  name: string;
  icon: string;
}

/** Respuesta de marcar y de deshacer. */
export interface CompleteOut {
  xp_earned: number;
  new_xp: number;
  new_level: number;
  title: string;
  leveled_up: boolean;
  streak: number;
  achievements_unlocked: UnlockedAchievement[];
}

// Tareas, proyectos y sesiones de la v2: ids de texto (UUID) e instantes en UTC.

export interface ApiChecklistItem {
  id: string;
  task_id: string;
  text: string;
  done: boolean;
  position: number;
}

export interface ApiTask {
  id: string;
  title: string;
  description: string | null;
  category: string | null;
  priority: "high" | "medium" | "low";
  project_id: string | null;
  due_date: string | null;
  xp_reward: number;
  status: "todo" | "doing" | "done";
  /** Clave fraccionaria del tablero: `ORDER BY rank, id`. */
  rank: string;
  /** La concesión vigente, para descompletar. `null` en una tarea migrada sin XP. */
  grant_id: string | null;
  completed: boolean;
  completed_at: string | null;
  completed_on: string | null;
  remind_at: string | null;
  tags: string | null;
  created_at: string;
  checklist: ApiChecklistItem[];
  checklist_done: number;
  checklist_total: number;
}

/** Lo que se edita de una tarea. Entrar o salir de `done` solo es por completar y descompletar. */
export type TaskInput = Partial<
  Pick<ApiTask, "description" | "category" | "priority" | "project_id" | "due_date" | "xp_reward" | "remind_at" | "tags">
> & { title: string };

export interface TaskHistoryPage {
  tasks: ApiTask[];
  next_cursor: string | null;
}

export interface ApiProject {
  id: string;
  name: string;
  description: string | null;
  status: string;
  color: string;
  category: string | null;
  created_at: string;
  tasks_total: number;
  tasks_pending: number;
  /** Suma de las sesiones completas; las horas, con `pomodoroHours` (fila 31). */
  pomodoro_minutes: number;
}

/** Una sesión de `GET /pomodoro/today`. Instantes en UTC, RFC 3339. */
export interface ApiPomodoroSession {
  id: string;
  task_id: string | null;
  project_id: string | null;
  work_minutes: number;
  completed: boolean;
  started_at: string;
  finished_at: string;
  task_title: string | null;
}

/** La respuesta de `POST /pomodoro/sessions`. `total_today_minutes` es del día de la sesión, que
 *  no es hoy si sincronizó tarde: ver `sessionDayTotal`. */
export interface SessionOut {
  xp_earned: number;
  new_xp: number;
  new_level: number;
  title: string;
  leveled_up: boolean;
  total_today_minutes: number;
  achievements_unlocked: UnlockedAchievement[];
}

export type ProjectInput = Partial<Pick<ApiProject, "description" | "status" | "color" | "category">> & { name: string };

export type Recurrence = "none" | "daily" | "weekly";

/**
 * Una repetición de `GET /calendar` (fase-5-calendario.md, 5.6.2). Las horas son de pared,
 * `YYYY-MM-DDTHH:MM`, sin zona (ADR 0009). `id` es el del maestro: editar o borrar afecta a la serie.
 */
export interface CalendarEvent {
  id: string;
  title: string;
  category: string | null;
  color: string;
  start_at: string;
  end_at: string | null;
  notes: string | null;
  recurrence: Recurrence;
  recurrence_until: string | null;
  /** El `start_at` del maestro: con él se edita la serie (decisión 2). */
  series_start: string;
  is_occurrence: boolean;
}

/** Lo que se escribe de un evento: el maestro de la serie. */
export interface EventInput {
  title: string;
  category: string | null;
  color: string;
  start_at: string;
  end_at: string | null;
  notes: string | null;
  recurrence: Recurrence;
  recurrence_until: string | null;
}

export interface CalendarDay {
  date: string;
  habit_marks: number;
  tasks_done: number;
  tasks_due: number;
}

export interface CalendarSession {
  id: string;
  local_date: string;
  /** Instante UTC; la hora de la rejilla se pasa a Bogotá en el cliente. */
  finished_at: string;
  work_minutes: number;
}

export interface CalendarData {
  events: CalendarEvent[];
  days: CalendarDay[];
  sessions: CalendarSession[];
}

export interface IcsImportResult {
  created: number;
  updated: number;
  events_in_file: number;
  titles: string[];
  warnings: string[];
}

/** La entrada de un día (`GET /diary/{date}`). Sin entrada: `id`, `save_id` y `updated_at` nulos. */
export interface DiaryEntry {
  id: string | null;
  local_date: string;
  content: string;
  tags: string | null;
  /** El cliente lo manda como `base_save_id` en su próximo guardado (fase-2-diario.md, decisión 1). */
  save_id: string | null;
  updated_at: string | null;
}

/** Lo que un guardado pisó sin haberlo visto (decisión 1). */
export interface DiaryConflict {
  id: string;
  content: string;
  tags: string | null;
  created_at: string;
}

/** `GET /diary/{date}`: entrada, copias en conflicto y resumen del día. */
export interface DiaryDay {
  entry: DiaryEntry;
  conflicts: DiaryConflict[];
  summary: DaySummary;
}

/** La respuesta de `PUT /diary/{date}`. `conflicts`: copias del día, con las de este guardado. */
export interface DiarySaveOut {
  entry: DiaryEntry;
  conflicts: number;
  xp_earned: number;
  new_xp: number;
  new_level: number;
  title: string;
  leveled_up: boolean;
  achievements_unlocked: UnlockedAchievement[];
}

export interface DiaryVolume {
  points: { local_date: string; length: number }[];
  total: number;
}

export interface DiarySearchHit {
  local_date: string;
  snippet: string;
}

export interface Checkin {
  id: number;
  checkin_date: string;
  energy: number;
  mood: number;
  note: string | null;
}

export type Tier = "common" | "rare" | "epic" | "legendary";

export interface Achievement {
  key: string;
  name: string;
  description: string;
  icon: string;
  tier: Tier;
  unlocked: boolean;
  unlocked_at: string | null;
  progress: number;
}

/** `GET /quests` (fase-5-misiones.md, 5.5.2): una por plantilla, sin id; la clave es plantilla y periodo. */
export interface Quest {
  template_key: string;
  scope: "daily" | "weekly";
  period_key: string;
  target: number;
  title: string;
  icon: string;
  xp_reward: number;
  /** Con tope en la meta. */
  progress: number;
  completed: boolean;
  claimed: boolean;
}

export interface BackupEntry {
  filename: string;
  kind: "auto" | "manual";
  size_kb: number;
  created_at: string;
}

export interface StreakEval {
  lives: number;
  life_lost: boolean;
  lives_gained: number;
  broken_habits: string[];
  xp_penalty: number;
  new_xp: number;
}

/** Una reseña (`GET /reviews`). Id de texto (UUID) e instantes en UTC. */
export interface WeeklyReview {
  id: string;
  week_iso: string;
  what_worked: string | null;
  what_failed: string | null;
  next_change: string | null;
  rating: number | null;
  created_at: string;
  updated_at: string;
}

/** La respuesta de `PUT /reviews/{week_iso}`. */
export interface ReviewSaveOut {
  review: WeeklyReview;
  xp_earned: number;
  new_xp: number;
  new_level: number;
  title: string;
  leveled_up: boolean;
  achievements_unlocked: UnlockedAchievement[];
}

export interface XPEventResponse {
  xp_earned: number;
  new_xp: number;
  new_level: number;
  title: string;
  leveled_up: boolean;
  streak: number | null;
  total_today_minutes: number | null;
  achievement_unlocked: Achievement | null;
}

/** Resumen del día del diario. Sin check-in hasta la fase 5+ (caracterizacion-v1.md, fila 36). */
export interface DaySummary {
  habits_done: { name: string; color: string; category: string }[];
  pomodoro_sessions: { work_minutes: number; task_title: string | null; finished_at: string }[];
  pomodoro_minutes: number;
  xp_earned: number;
}

export type StatsPeriod = "week" | "month" | "year";

/** `GET /stats`. Las rachas y el heatmap salen de `/habits` y `/habits/heatmap`; energía y ánimo,
 *  cuando se porten los check-ins (fase-5-estadisticas.md, decisiones 1 y 2). */
export interface Stats {
  period: StatsPeriod;
  xp_total: number;
  xp_by_day: { date: string; xp: number }[];
  habits_completed: number;
  habits_possible: number;
  habits_rate: number;
  pomodoro_sessions: number;
  pomodoro_minutes_total: number;
  tasks_closed: number;
  xp_by_category: { category: string; xp: number }[];
  hours_by_project: { project: string; color: string; hours: number }[];
}

/* ---- Erario (fase-5-erario.md). Todo importe es un entero en pesos, siempre COP; ver utils.ts. ---- */

export type EntryKind = "expense" | "income" | "transfer";
export type Flow = "expense" | "income";

export interface Account {
  id: string;
  name: string;
  kind: string; // cash|bank|savings|debt
  opening_minor: number;
  color: string;
  archived: boolean;
  created_at: string;
  /** calculado en el servidor a partir de los asientos; nunca guardado */
  balance_minor: number;
}

export interface LedgerCategory {
  id: string;
  name: string;
  kind: Flow;
  color: string;
  archived: boolean;
  created_at: string;
  // El cerco NO vive aquí: es de un mes. Ver LedgerBudget.
}

/** Cerco vigente de una partida. `source_month` distinto del consultado = viene arrastrado. */
export interface LedgerBudget {
  category_id: string;
  amount_minor: number;
  source_month: string;
}

export interface LedgerEntry {
  id: string;
  kind: EntryKind;
  account_id: string;
  counter_account_id: string | null;
  /** null = sin clasificar, que es un estado válido y visible */
  category_id: string | null;
  /** aporte a una reliquia; solo en un traspaso */
  goal_id: string | null;
  /** siempre positivo: el signo lo pone `kind` */
  amount_minor: number;
  /** el día del gasto, YYYY-MM-DD */
  local_date: string;
  concept: string;
  created_at: string;
}

export interface CategoryTotal {
  /** null = sin partida; gastos e ingresos van en filas aparte */
  category_id: string | null;
  kind: Flow;
  total_minor: number;
  /** el cerco vigente del mes; null = partida sin asignación */
  budget_minor: number | null;
}

export interface LedgerSummary {
  income_minor: number;
  expense_minor: number;
  /** ingresos − gastos; los traspasos no cuentan */
  net_minor: number;
  entry_count: number;
  unclassified_count: number;
  days_with_entries: number;
  /** suma de los cercos de las partidas activas; 0 = todavía no hay asignaciones */
  budget_total_minor: number;
  budgeted_spent_minor: number;
  /** gasto real que no cuenta contra ningún cerco: sin asignación o sin partida */
  unbudgeted_spent_minor: number;
  /** asignado − gastado con cerco; puede ser negativo */
  available_minor: number;
  /** días del mes que quedan, hoy incluido; 0 si el mes ya cerró */
  days_left: number;
  by_category: CategoryTotal[];
}

export interface SavingsGoal {
  id: string;
  name: string;
  target_minor: number;
  account_id: string;
  deadline: string | null;
  /** sellado al alcanzarla; nunca se reabre */
  achieved_at: string | null;
  archived: boolean;
  created_at: string;
  /** deducido de los traspasos marcados; nunca guardado */
  saved_minor: number;
}

/** Forma de la v1, que todavía pinta `CategoryTrend`. Pasa a `LedgerOverview.trend` en la 5.8.6. */
export interface LedgerStats {
  currency: string;
  series: { month: string; category_id: number; name: string; color: string; total_minor: number }[];
}

export interface LedgerMonthReview {
  id: string;
  month: string; // YYYY-MM
  what_worked: string | null;
  what_leaked: string | null;
  next_change: string | null;
  rating: number | null;
  /** cifras congeladas en el primer cierre: solo deciden un logro */
  budget_total_minor: number;
  spent_minor: number;
  unclassified_count: number;
  created_at: string;
  updated_at: string;
}

/** `GET /ledger`: lo que no depende del mes, con lo archivado. */
export interface LedgerOverview {
  accounts: Account[];
  categories: LedgerCategory[];
  goals: SavingsGoal[];
  /** gasto de los últimos 6 meses por partida; null = sin partida */
  trend: { month: string; category_id: string | null; total_minor: number }[];
}

/** `GET /ledger/months/{month}` */
export interface LedgerMonth {
  month: string;
  entries: LedgerEntry[];
  summary: LedgerSummary;
  budgets: LedgerBudget[];
  review: LedgerMonthReview | null;
}

export interface WeekSummary {
  week_iso: string;
  xp_total: number;
  xp_prev: number;
  xp_delta_pct: number | null;
  habits_completed: number;
  habits_possible: number;
  /** Con tope en 100 (caracterizacion-v1.md, fila 52). */
  habits_rate: number;
  pomodoro_sessions: number;
  pomodoro_minutes: number;
  tasks_closed: number;
  tasks_open: number;
  // sin energía ni ánimo: llegan con los check-ins (fila 56)
}

/* ---------------------------------------------------------------------------
   LA PALESTRA
   ---------------------------------------------------------------------------
   El peso viaja SIEMPRE en gramos y las medidas del cuerpo en milésimas de su
   unidad. La conversión ocurre en los bordes —al pintar y al leer lo tecleado—
   con `formatWeight` y `parseWeight` de utils.ts, nunca en medio.

   Los campos marcados como derivados no existen en la base: salen de las series
   o de distancia y duración, igual que el saldo de un arca sale de sus asientos.
   --------------------------------------------------------------------------- */

export type TrainingKind = "strength" | "hema" | "cardio";
export type CardioKind = "run" | "bike" | "other";
export type BodyMetricKind = "weight" | "waist" | "chest" | "arm" | "thigh" | "hip";

export interface MuscleGroup {
  /** clave: legs, back, chest, shoulders, arms, core */
  key: string;
  name: string;
  /** token `var(--gr-cat-*)` */
  color: string;
}

/** Un ejercicio. El id es el UUID v5 de su nombre normalizado (decisión 3). */
export interface Exercise {
  id: string;
  name: string;
  /** clave del grupo: legs, back, chest, shoulders, arms, core */
  muscle_group: string | null;
  /** 0 o 1, como lo guarda D1 */
  archived: number;
  /** el ejercicio más fácil del que éste viene en la cadena de progresión */
  progresses_from_id: string | null;
  notes: string | null;
  /** reps (o segundos, en los estáticos) a partir de las cuales se considera dominado */
  mastery_reps: number | null;
  created_at: string;
}

/** Una plantilla del catálogo. `items`: [ejercicio, series, reps]. */
export interface RoutineTemplate {
  name: string;
  notes: string;
  items: [string, number, number][];
}

export interface TrainingSet {
  position: number;
  exercise_id: string;
  reps: number;
  weight_g: number;
  rpe: number | null;
  /** derivado: Epley, con el peso tal cual a una repetición */
  est_1rm_g: number;
  /** por encima de 10 reps la estimación se marca, no se oculta */
  low_confidence: boolean;
}

export interface TrainingSession {
  id: string;
  kind: TrainingKind;
  /** el día de la sesión, `YYYY-MM-DD` (decisión 4) */
  local_date: string;
  name: string | null;
  duration_s: number | null;
  notes: string | null;
  intensity: number | null;
  techniques: string | null;
  cardio_kind: CardioKind | null;
  distance_m: number | null;
  habit_id: string | null;
  /** la marca de hábito que encoló el cliente con esta sesión (decisión 5) */
  habit_mark_id: string | null;
  /** esa marca existe en el registro de hábitos */
  habit_marked: boolean;
  created_at: string;
  sets: TrainingSet[];
  /** derivados; `null` en una sesión que todavía está en la cola: no se predicen (decisión 8) */
  volume_g: number | null;
  set_count: number;
  /** segundos por kilómetro; null sin distancia — no se divide entre cero */
  pace_s_per_km: number | null;
}

/** Lo que devuelve `POST /training/sessions`; el XP lo lee `summarizeResults`. */
export interface TrainingSessionCreated {
  session: TrainingSession;
  xp_earned: number;
  new_xp: number;
  new_level: number;
  title: string;
  leveled_up: boolean;
  achievements_unlocked: UnlockedAchievement[];
}

export interface StrengthGoal {
  id: string;
  exercise_id: string;
  target_weight_g: number;
  target_reps: number;
  deadline: string | null;
  /** sellado al alcanzarla; nunca se reabre */
  achieved_at: string | null;
  archived: boolean;
  created_at: string;
  /** deducidos de las series; nunca persistidos. `null` en una meta que sigue en la cola */
  best_weight_g: number | null;
  /** solo en las metas de 0 kg; `null` en las demás */
  qualifying_sets: number | null;
}

export interface BodyMetricPoint {
  measured_on: string;
  value_milli: number;
  /** media móvil de cuatro medidas: la respuesta a «¿baja o es ruido?» */
  trend_milli: number;
}

export interface BodyMetricSeries {
  kind: BodyMetricKind;
  unit: string;
  /** cuántas medidas hay del tipo, no solo las 90 que llegan */
  count: number;
  points: BodyMetricPoint[];
}

/** `GET /training` (decisión 7). */
export interface TrainingData {
  rubric: {
    today: TrainingSession | null;
    sessions_this_week: number;
    days_this_week: number;
    volume_this_week_g: number;
  };
  /** las 8 últimas */
  sessions: TrainingSession[];
  /** dónde sigue la bitácora, para `GET /training/sessions?cursor=` */
  next_cursor: string | null;
  exercises: Exercise[];
  templates: RoutineTemplate[];
  /** hábito sugerido por modalidad: el de la última sesión que eligió uno */
  suggested_habit: Record<TrainingKind, string | null>;
  goals: StrengthGoal[];
  hints: ProgressionHint[];
  /** 10 semanas, de la más vieja a la actual */
  volume: VolumeWeek[];
  /** los 6 ejercicios con más series en 90 días */
  featured: { exercise_id: string; sets: number }[];
}

/** Una página de la bitácora. */
export interface TrainingSessionsPage {
  sessions: TrainingSession[];
  next_cursor: string | null;
}

export interface ExercisePoint {
  local_date: string;
  top_weight_g: number;
  est_1rm_g: number;
  reps_at_top: number;
  low_confidence: boolean;
  /** se dibuja en tinta, no se premia: un récord sin meta declarada es dato */
  is_record: boolean;
}

export interface ExerciseProgress {
  exercise_id: string;
  points: ExercisePoint[];
}

export interface VolumeWeek {
  /** el lunes */
  week_start: string;
  /** [grupo o `null` si el ejercicio no tiene, gramos] */
  groups: [string | null, number][];
}

/** Ejercicio dominado con un sucesor sin entrenar. */
export interface ProgressionHint {
  exercise_id: string;
  next_exercise_ids: string[];
  mastery_reps: number;
  sessions_ok: number;
}

/** `POST /training/catalog/calistenia` */
export interface CatalogInstalled {
  exercises_created: number;
  exercises_existing: number;
}

// Antes en context.tsx (v1), que no se porta porque llama a la API.
export interface Toast {
  id: number;
  achievement?: Achievement;
  title: string;
  body: string;
  icon?: string;
  variant?: "default" | "error";
}

export interface LevelUp {
  level: number;
  title: string;
}
