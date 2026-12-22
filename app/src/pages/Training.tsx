import { useMemo, useState } from "react";
import { IconPlus, IconTrash, IconBarbell, IconSwords, IconRun, IconCheck, IconInfoCircle, IconScaleOutline, IconTargetArrow } from "@tabler/icons-react";
import {
  EMPTY_SET, KIND_LABEL, MUSCLE_GROUPS, distanceMeters, durationSeconds, metricRequest, planGoal, planSession,
  trainingActions, useBodyMetrics, useCatalogInstall, useExerciseProgress, useTraining, useTrainingLog,
  type GoalDraft, type SessionDraft, type SetDraft,
} from "../api/training";
import { useHabits } from "../api/habits";
import { useApp } from "../context";
import { Card } from "../components/ui/Card";
import { Segmented } from "../components/ui/Segmented";
import { Figure } from "../components/ui/Figure";
import { SectionBand } from "../components/ui/SectionBand";
import { StrengthGoalRail } from "../components/ui/StrengthGoalRail";
import { ExerciseProgress } from "../components/charts/ExerciseProgress";
import { VolumeByGroup } from "../components/charts/VolumeByGroup";
import { BodyTrend } from "../components/charts/BodyTrend";
import { PageHeader } from "../components/layout/PageHeader";
import { Modal, Field } from "../components/ui/Modal";
import { confirm } from "../confirm";
import {
  formatWeight, formatVolume, parseWeight, formatPace, formatDuration, formatBodyMetric, bodyMetricUnit, MONTHS_ES,
  WEEKDAY_NAMES_ES,
} from "../utils";
import type {
  BodyMetricKind, Exercise, Habit, RoutineTemplate, StrengthGoal, TrainingData, TrainingKind, TrainingSession,
} from "../types";

/*
 * El Entrenamiento de la v1 (`pages/Training.tsx`), fase-5-entrenamiento.md, 5.7.5 y
 * 5.7.6. Los datos vienen de `GET /training` con la cola encima; la curva y las medidas tienen su
 * propia lectura.
 *
 * Teléfono: una columna, el formulario en hoja inferior y las series apiladas. En `lg:`, la
 * columna única de la v1.
 */

const KIND_ICON: Record<TrainingKind, typeof IconBarbell> = { strength: IconBarbell, hema: IconSwords, cardio: IconRun };
const KINDS = Object.keys(KIND_LABEL) as TrainingKind[];

const METRIC_LABEL: Record<BodyMetricKind, string> = {
  weight: "Peso", waist: "Cintura", chest: "Pecho", arm: "Brazo", thigh: "Muslo", hip: "Cadera",
};
const METRICS = Object.keys(METRIC_LABEL) as BodyMetricKind[];

/** Filas de la bitácora antes de «Ver más» (v1: el registro es consulta; lo que la vista
 *  contesta está más abajo). */
const LOG_ROWS = 8;

/** «Martes, 22 de diciembre», leído del texto del día: sin la zona del dispositivo. */
export function dayTitle(day: string): string {
  const weekday = (new Date(Date.parse(`${day}T00:00Z`)).getUTCDay() + 6) % 7;
  return `${WEEKDAY_NAMES_ES[weekday]}, ${Number(day.slice(8, 10))} de ${MONTHS_ES[Number(day.slice(5, 7)) - 1].toLowerCase()}`;
}

/** Con coma, como el peso y el volumen (la v1 ponía punto solo aquí). */
const km = (m: number | null) =>
  `${((m ?? 0) / 1000).toLocaleString("es-CO", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} km`;

export default function Training() {
  const { pushToast } = useApp();
  const { data, today } = useTraining();
  const { habits } = useHabits(false);
  const [form, setForm] = useState<TrainingKind | null>(null);
  const [metricForm, setMetricForm] = useState(false);
  const [metricKind, setMetricKind] = useState<BodyMetricKind>("weight");
  const [goalForm, setGoalForm] = useState(false);
  const [allLog, setAllLog] = useState(false);
  const log = useTrainingLog(data?.next_cursor ?? null, allLog);

  const rubric = data?.rubric;
  const first = data?.sessions ?? [];
  const sessions = allLog
    ? [...first, ...log.sessions.filter((s) => !first.some((f) => f.id === s.id))]
    : first.slice(0, LOG_ROWS);
  const more = first.length > LOG_ROWS || data?.next_cursor != null;

  const remove = async (s: TrainingSession) => {
    if (!(await confirm({
      title: "Borrar la sesión",
      message: "El hábito que marcó se queda marcado y su XP no se devuelve: la marca vive en el registro de hábitos, no en esta fila.",
      danger: true,
    }))) return;
    trainingActions.remove(s);
  };

  const names = useMemo(() => new Map(data?.exercises.map((e) => [e.id, e.name])), [data?.exercises]);
  const exerciseName = (id: string) => names.get(id) ?? "Ejercicio";

  return (
    <div className="space-y-4">
      <PageHeader
        title="Entrenamiento"
        context={
          rubric && rubric.sessions_this_week > 0
            ? `${rubric.sessions_this_week} ${rubric.sessions_this_week === 1 ? "sesión" : "sesiones"} esta semana · ${formatVolume(rubric.volume_this_week_g)} de volumen`
            : "Sin sesiones esta semana"
        }
      >
        <button className="btn btn-primary min-h-11 lg:min-h-0" onClick={() => setForm("strength")}>
          <IconPlus size={15} /> Registrar sesión
        </button>
        <button className="btn min-h-11 lg:min-h-0" onClick={() => setMetricForm(true)}>
          <IconScaleOutline size={15} /> Métrica corporal
        </button>
      </PageHeader>

      {/* La rúbrica: lo que el día exige. Una por vista. */}
      <TodayRubric title={dayTitle(today)} rubric={rubric ?? null} habits={habits} onStart={setForm} />

      <Card named title="La bitácora">
        <div className="mb-2 flex items-center gap-2 font-label text-xs tracking-[0.1em] text-[var(--text-muted)]">
          <span className="gr-cadena" />
          <span className="normal-case tracking-normal text-2xs">
            {allLog ? `${sessions.length} sesiones` : `Últimas ${Math.min(LOG_ROWS, sessions.length)}`}
          </span>
          <span className="gr-rombo" />
        </div>
        {sessions.length === 0 ? (
          <div className="border-t border-[var(--border)] py-8 text-center text-xs text-[var(--text-muted)]">
            Nada asentado todavía.
          </div>
        ) : (
          sessions.map((s) => <SessionRow key={s.id} session={s} onDelete={() => remove(s)} />)
        )}
        {allLog && log.query.hasNextPage && (
          <button
            className="mt-2 min-h-11 w-full border-t border-[var(--border)] pt-2.5 text-2xs text-[var(--purple-main)] hover:underline lg:min-h-0"
            disabled={log.query.isFetchingNextPage}
            onClick={() => log.query.fetchNextPage()}
          >
            {log.query.isFetchingNextPage ? "Cargando…" : "Ver más"}
          </button>
        )}
        {more && (
          <button
            className="mt-2 min-h-11 w-full border-t border-[var(--border)] pt-2.5 text-2xs text-[var(--purple-main)] hover:underline lg:min-h-0"
            onClick={() => setAllLog(!allLog)}
          >
            {allLog ? "Ver solo las últimas" : "Ver más"}
          </button>
        )}
      </Card>

      {data && (
        <>
          <ProgressCard featured={data.featured.map((f) => f.exercise_id)} exerciseName={exerciseName} />
          <CalisthenicsCard hints={data.hints} installed={data.templates.length > 0} exerciseName={exerciseName} />
          <Card rank="pozo">
            <SectionBand sigil="triangulo" label="Volumen semanal de fuerza">
              <VolumeByGroup weeks={data.volume} groups={MUSCLE_GROUPS} unit="kg" />
            </SectionBand>
          </Card>
        </>
      )}

      {/* `items-start`: sin él la rejilla estira las dos cards a la altura de la más alta y la de
          metas queda con un vacío dentro de su propio borde (v1). `grid-cols-1`: sin él, la fila de
          fichas ensancha la columna más allá del teléfono. */}
      <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-2">
        {data && <GoalsCard goals={data.goals} exerciseName={exerciseName} onDeclare={() => setGoalForm(true)} />}
        <MetricsCard kind={metricKind} onKind={setMetricKind} />
      </div>

      {metricForm && (
        <BodyMetricModal
          today={today} initialKind={metricKind}
          onClose={() => setMetricForm(false)}
          onSaved={(kind) => { setMetricForm(false); setMetricKind(kind); }}
        />
      )}
      {goalForm && data && <GoalModal exercises={data.exercises} onClose={() => setGoalForm(false)} />}

      {form && data && (
        <SessionModal
          kind={form}
          today={today}
          habits={habits}
          exercises={data.exercises}
          templates={data.templates}
          suggestedHabit={data.suggested_habit[form]}
          onClose={() => setForm(null)}
          onSaved={(note) => {
            setForm(null);
            if (note) pushToast({ ...note, icon: note.title === "Hábito marcado" ? "check" : "info-circle" });
          }}
        />
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ rúbrica */

function TodayRubric({ title, rubric, habits, onStart }: {
  title: string;
  rubric: TrainingData["rubric"] | null;
  habits: Habit[];
  onStart: (k: TrainingKind) => void;
}) {
  const hoy = rubric?.today ?? null;

  if (!hoy) {
    return (
      <Card rank="rubric" named title={title}>
        <div className="flex flex-wrap items-center gap-x-8 gap-y-3">
          <div>
            <div className="text-sm text-[var(--text-body)]">Nada asentado hoy.</div>
            <div className="text-xs text-[var(--text-muted)]">
              Asienta la sesión y el hábito del día se marca solo.
            </div>
          </div>
          <div className="flex flex-wrap gap-2 lg:ml-auto">
            {KINDS.map((k) => {
              const Icon = KIND_ICON[k];
              return (
                <button key={k} className={`min-h-11 lg:min-h-0 ${k === "strength" ? "btn btn-primary" : "btn"}`} onClick={() => onStart(k)}>
                  <Icon size={15} /> {KIND_LABEL[k]}
                </button>
              );
            })}
          </div>
        </div>
      </Card>
    );
  }

  const Icon = KIND_ICON[hoy.kind];
  const rito = habits.find((h) => h.id === hoy.habit_id);

  return (
    <Card rank="rubric" named title={title}>
      <div className="flex flex-wrap items-start gap-x-8 gap-y-4">
        <div className="flex min-w-[186px] items-center gap-3">
          <span className="text-[var(--text-muted)]"><Icon size={22} /></span>
          <div>
            <div className="text-sm leading-snug text-[var(--text-primary)]">
              {KIND_LABEL[hoy.kind]}{hoy.name ? ` · ${hoy.name}` : ""}
            </div>
            <div className="tabular text-xs text-[var(--text-muted)]">
              {hoy.kind === "strength"
                ? `${hoy.set_count} ${hoy.set_count === 1 ? "serie" : "series"}`
                : hoy.kind === "cardio"
                  ? `${km(hoy.distance_m)} · ${formatPace(hoy.pace_s_per_km)} /km`
                  : `Intensidad ${hoy.intensity ?? "—"}/5`}
            </div>
          </div>
        </div>

        <div className="flex gap-6 lg:gap-11">
          {hoy.kind === "strength" && (
            <SplitFigure text={hoy.volume_g === null ? "—" : formatVolume(hoy.volume_g)} label="Volumen" />
          )}
          <SplitFigure text={formatDuration(hoy.duration_s)} label="Duración" />
          {/* texto y no número: NumberFlow baja la cifra y desalinea la fila */}
          <Figure value={String(rubric?.days_this_week ?? 0)} label="Días esta semana" muted />
        </div>

        {/* El oro aquí NO marca un dato de entrenamiento: marca el hábito cumplido, que es XP de
            Hábitos asomándose. Ver la ley del acento. */}
        <div className="flex flex-col items-end gap-2 lg:ml-auto">
          {hoy.habit_marked && rito ? (
            <span className="inline-flex items-center gap-1.5 rounded-md border border-[var(--gr-gilded)] bg-[var(--gr-gilded-deep)] px-2.5 py-1 font-label text-2xs text-[var(--gr-gilded-bright)]">
              <IconCheck size={13} /> {rito.name}
            </span>
          ) : (
            <span className="inline-flex items-center gap-1.5 rounded-md border border-[var(--border-strong)] px-2.5 py-1 font-label text-2xs text-[var(--text-muted)]">
              Sin hábito marcado
            </span>
          )}
        </div>
      </div>
    </Card>
  );
}

/** Parte una cifra ya formateada en número y unidad: «2,4 t» → 2,4 + t (v1). «1 h 02» no lleva
 *  unidad y se deja entera. */
function SplitFigure({ text, label, muted }: { text: string; label: string; muted?: boolean }) {
  const i = text.lastIndexOf(" ");
  const unidad = i > 0 && /[^\d\s]/.test(text.slice(i + 1));
  return <Figure value={unidad ? text.slice(0, i) : text} suffix={unidad ? `\u00a0${text.slice(i + 1)}` : undefined} label={label} muted={muted} />;
}

/* ------------------------------------------------------------------- fila */

function SessionRow({ session, onDelete }: { session: TrainingSession; onDelete: () => void }) {
  const Icon = KIND_ICON[session.kind];
  const main = session.kind === "strength"
    ? (session.volume_g === null ? "—" : formatVolume(session.volume_g))
    : session.kind === "cardio" ? km(session.distance_m) : formatDuration(session.duration_s);
  const side = session.kind === "strength"
    ? `${session.set_count} ${session.set_count === 1 ? "serie" : "series"}`
    : session.kind === "cardio" ? `${formatPace(session.pace_s_per_km)} /km` : `${session.intensity ?? "—"}/5`;

  return (
    <div className="grid grid-cols-[26px_1fr_auto] items-center gap-x-3 border-t border-[var(--border)] py-2.5">
      <span className="text-[var(--text-muted)]"><Icon size={20} /></span>
      <div className="min-w-0">
        <div className="truncate text-sm leading-snug text-[var(--text-primary)]">
          {KIND_LABEL[session.kind]}{session.name ? ` · ${session.name}` : ""}
        </div>
        <div className="tabular text-2xs text-[var(--text-muted)]">
          {session.local_date}
          {session.duration_s ? ` · ${formatDuration(session.duration_s)}` : ""}
          {/* en el teléfono la segunda cifra baja aquí: a lo ancho no caben las dos */}
          {" "}<span className="whitespace-nowrap lg:hidden">· {side}</span>
        </div>
      </div>
      <div className="flex items-center gap-2 lg:gap-4">
        <span className="tabular text-right text-sm text-[var(--text-body)] lg:w-[104px]">{main}</span>
        <span className="tabular hidden w-[76px] text-right text-xs text-[var(--text-muted)] lg:inline">
          {/* El ritmo es derivado: el punteado lo dice sin una leyenda. */}
          {session.kind === "cardio"
            ? <span className="border-b border-dotted border-[var(--text-faint)] pb-px">{side}</span>
            : side}
        </span>
        <span
          title={session.habit_marked ? "Marcó el hábito del día" : "No marcó ningún hábito"}
          className={`h-[7px] w-[7px] shrink-0 rounded-full ${
            session.habit_marked ? "bg-[var(--gr-gilded)]" : "border border-[var(--border-strong)]"
          }`}
        />
        <button
          className="grid min-h-11 min-w-11 place-items-center text-[var(--text-faint)] hover:text-[var(--danger)] lg:min-h-0 lg:min-w-0"
          onClick={onDelete} title="Borrar la sesión" aria-label="Borrar la sesión"
        >
          <IconTrash size={15} />
        </button>
      </div>
    </div>
  );
}

/* ------------------------------------------- progresión, calistenia, metas y medidas */

/** Ficha de una fila de opciones: la del ejercicio de la curva o la del tipo de medida. */
function Chip({ active, onClick, children }: { active: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button" aria-pressed={active} onClick={onClick}
      className={`min-h-11 shrink-0 whitespace-nowrap rounded-sm border px-3 text-2xs normal-case tracking-normal transition-colors lg:min-h-0 lg:px-2 lg:py-[2px] ${
        active
          ? "border-[var(--gr-arcane)] bg-[var(--accent-deep)] text-[var(--accent-strong)]"
          : "border-[var(--border)] text-[var(--text-muted)] hover:text-[var(--text-body)]"
      }`}
    >
      {children}
    </button>
  );
}

const Aviso = ({ children }: { children: React.ReactNode }) => (
  <div className="py-8 text-center text-xs text-[var(--text-muted)]">{children}</div>
);

function ProgressCard({ featured, exerciseName }: { featured: string[]; exerciseName: (id: string) => string }) {
  const [focus, setFocus] = useState<string | null>(null);
  // el elegido, o el que más series tiene: sin esto la sección arranca vacía aunque haya datos (v1)
  const shown = focus ?? featured[0] ?? null;
  const progress = useExerciseProgress(shown);
  const chips = featured.map((id) => (
    <Chip key={id} active={id === shown} onClick={() => setFocus(id)}>{exerciseName(id)}</Chip>
  ));

  return (
    <Card rank="pozo">
      <SectionBand
        sigil="rombo" label="Progresión"
        right={chips.length > 0 ? <span className="hidden flex-wrap gap-1.5 lg:flex">{chips}</span> : undefined}
      >
        {/* En el teléfono no caben junto al rótulo: van debajo, con desplazamiento horizontal. */}
        {chips.length > 0 && <div className="mb-3 flex gap-1.5 overflow-x-auto lg:hidden">{chips}</div>}
        {shown === null ? (
          <Aviso>La curva de un ejercicio aparece con su segunda sesión.</Aviso>
        ) : progress.data ? (
          <ExerciseProgress points={progress.data.points} unit="kg" />
        ) : (
          <Aviso>{progress.isLoading && progress.fetchStatus !== "paused" ? "Cargando…" : "Sin conexión. La curva se carga cuando vuelva la señal."}</Aviso>
        )}
      </SectionBand>
    </Card>
  );
}

function CalisthenicsCard({ hints, installed, exerciseName }: {
  hints: TrainingData["hints"];
  installed: boolean;
  exerciseName: (id: string) => string;
}) {
  const { pushToast } = useApp();
  const catalog = useCatalogInstall();
  const install = async () => {
    try {
      const r = await catalog.run();
      pushToast({ title: "Catálogo instalado", body: r.exercises_created ? `${r.exercises_created} ejercicios nuevos` : "Ya estaba completo" });
    } catch {
      /* el error ya sale en un toast (`onApiError`) */
    }
  };

  return (
    <Card named title="Calistenia" right={
      <span className="text-2xs normal-case italic tracking-normal text-[var(--text-faint)]">Pista de progresión: sin XP</span>
    }>
      {!installed ? (
        <div className="border-t border-[var(--border)] py-5 text-center">
          <p className="mb-3 text-xs text-[var(--text-muted)]">
            Catálogo de ejercicios de calistenia con su cadena de progresión y cuatro plantillas (nivel 0,
            cuerpo completo A y B, softcombat). Se añade a tu lista; no toca lo que ya tienes.
          </p>
          <button className="btn btn-primary min-h-11 lg:min-h-0" onClick={install} disabled={catalog.pending}>
            {catalog.pending ? "Instalando…" : "Instalar catálogo de calistenia"}
          </button>
        </div>
      ) : (
        <div className="border-t border-[var(--border)] pt-3">
          {hints.length === 0 ? (
            <p className="text-xs text-[var(--text-muted)]">
              Sin pistas todavía. Cuando completes un ejercicio en su tope durante dos sesiones seguidas
              (3 series o más), aquí te propondré el siguiente de la cadena.
            </p>
          ) : (
            <ul className="space-y-1.5">
              {hints.map((h) => (
                <li key={h.exercise_id} className="text-xs text-[var(--text-body)]">
                  <strong className="text-[var(--text-primary)]">{exerciseName(h.exercise_id)}</strong>
                  {" "}llegó a {h.mastery_reps} en {h.sessions_ok} sesiones seguidas. Puedes probar:{" "}
                  {h.next_exercise_ids.map(exerciseName).join(" o ")}.
                </li>
              ))}
            </ul>
          )}
          <p className="mt-3 border-t border-[var(--border)] pt-2.5 text-2xs leading-relaxed text-[var(--text-faint)]">
            Es una sugerencia, no una orden: tendones y articulaciones se adaptan más despacio que el
            músculo. En los estáticos (los que llevan «(s)») las repeticiones son segundos.
          </p>
        </div>
      )}
    </Card>
  );
}

function GoalsCard({ goals, exerciseName, onDeclare }: {
  goals: StrengthGoal[];
  exerciseName: (id: string) => string;
  onDeclare: () => void;
}) {
  const retire = async (g: StrengthGoal) => {
    const name = exerciseName(g.exercise_id);
    if (await confirm({ title: "Retirar la meta", message: name, danger: true })) trainingActions.removeGoal(g, name);
  };
  return (
    <Card named title="Metas de fuerza" right={
      <button className="btn btn-ghost min-h-11 !text-2xs lg:min-h-0 lg:!px-2.5 lg:!py-1" onClick={onDeclare}>
        <IconPlus size={12} /> Declarar
      </button>
    }>
      {goals.length === 0 ? (
        <div className="border-t border-[var(--border)] py-6 text-center text-xs text-[var(--text-muted)]">
          Ninguna meta declarada.
        </div>
      ) : (
        <div className="space-y-3 border-t border-[var(--border)] pt-3">
          {goals.map((g) => (
            <StrengthGoalRail key={g.id} goal={g} unit="kg" exerciseName={exerciseName(g.exercise_id)} onDelete={retire} />
          ))}
        </div>
      )}
      {/* La regla, escrita donde se declara: si no, sorprende el día que alguien baje la cifra
          esperando cobrar (v1). */}
      <p className="mt-3 border-t border-[var(--border)] pt-2.5 text-2xs leading-relaxed text-[var(--text-faint)]">
        Una meta se declara <em>antes</em>. Bajar la cifra por debajo de lo que ya levantas no la sella
        sola: hace falta una serie posterior que la alcance. Un récord sin meta declarada es dato, no
        medalla — se dibuja en la curva y no paga XP.
      </p>
    </Card>
  );
}

function MetricsCard({ kind, onKind }: { kind: BodyMetricKind; onKind: (k: BodyMetricKind) => void }) {
  const { query, series } = useBodyMetrics(kind);
  const last = series?.points.at(-1);
  return (
    <Card named title="Métricas corporales" right={
      <span className="text-2xs normal-case italic tracking-normal text-[var(--text-faint)]">Dato neutro: sin XP ni racha</span>
    }>
      <div className="flex gap-1.5 overflow-x-auto border-t border-[var(--border)] pt-3 lg:flex-wrap">
        {METRICS.map((k) => <Chip key={k} active={k === kind} onClick={() => onKind(k)}>{METRIC_LABEL[k]}</Chip>)}
      </div>
      <div className="mt-3.5 flex gap-9">
        <SplitFigure text={last ? formatBodyMetric(last.value_milli, kind) : "—"} label={`${METRIC_LABEL[kind]} · última`} muted />
        <Figure value={series ? String(series.count) : "—"} label="Medidas anotadas" muted />
      </div>
      <div className="mt-3 border-t border-[var(--border)] pt-3">
        {series ? <BodyTrend series={series} /> : (
          <Aviso>{query.isLoading && query.fetchStatus !== "paused" ? "Cargando…" : "Sin conexión. Las medidas se cargan cuando vuelva la señal."}</Aviso>
        )}
      </div>
    </Card>
  );
}

function BodyMetricModal({ today, initialKind, onClose, onSaved }: {
  today: string;
  initialKind: BodyMetricKind;
  onClose: () => void;
  onSaved: (kind: BodyMetricKind) => void;
}) {
  const [kind, setKind] = useState(initialKind);
  const [date, setDate] = useState(today);
  const [value, setValue] = useState("");
  const valid = metricRequest(kind, date, value, today) !== null;
  const save = () => {
    const request = metricRequest(kind, date, value, today);
    if (!request) return;
    trainingActions.save([request]);
    onSaved(kind);
  };

  return (
    <Modal title="Anotar medida" onClose={onClose}>
      <Field label="Qué se mide">
        <select className="input min-h-11 lg:min-h-0" value={kind} onChange={(e) => setKind(e.target.value as BodyMetricKind)}>
          {METRICS.map((k) => <option key={k} value={k}>{METRIC_LABEL[k]} ({bodyMetricUnit(k)})</option>)}
        </select>
      </Field>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Fecha">
          <input type="date" className="input tabular min-h-11 lg:min-h-0" value={date} max={today}
                 onChange={(e) => setDate(e.target.value)} />
        </Field>
        <Field label={`Valor — ${bodyMetricUnit(kind)}`}>
          <input className="input tabular min-h-11 text-right lg:min-h-0" value={value} inputMode="decimal"
                 placeholder="76,9" onChange={(e) => setValue(e.target.value)} />
        </Field>
      </div>
      <p className="mb-3 text-2xs leading-relaxed text-[var(--text-faint)]">
        Las medidas no dan XP, ni racha, ni logros: son dato de tendencia. Medir dos veces el mismo día
        corrige la anterior en vez de acumular dos puntos.
      </p>
      <div className="flex justify-end gap-2 border-t border-[var(--border)] pt-3.5">
        <button className="btn min-h-11 lg:min-h-0" onClick={onClose}>Cancelar</button>
        <button className="btn btn-primary min-h-11 lg:min-h-0" disabled={!valid} onClick={save}>Anotar</button>
      </div>
    </Modal>
  );
}

function GoalModal({ exercises, onClose }: { exercises: Exercise[]; onClose: () => void }) {
  const [d, setD] = useState<GoalDraft>({ exercise: "", weight: "", reps: "1", deadline: "" });
  const field = (k: keyof GoalDraft) => ({
    value: d[k],
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => setD((p) => ({ ...p, [k]: e.target.value })),
  });
  const valid = !("error" in planGoal(d, exercises));
  const save = () => {
    const plan = planGoal(d, exercises);
    if ("error" in plan) return;
    trainingActions.save(plan.requests);
    onClose();
  };

  return (
    <Modal title="Declarar meta de fuerza" onClose={onClose}>
      <Field label="Ejercicio">
        <input className="input min-h-11 lg:min-h-0" list="gr-ejercicios-meta" placeholder="Press banca" {...field("exercise")} />
        <datalist id="gr-ejercicios-meta">
          {exercises.filter((e) => !e.archived).map((e) => <option key={e.id} value={e.name} />)}
        </datalist>
      </Field>
      <div className="grid grid-cols-2 gap-x-3">
        <Field label="Objetivo — kg">
          <input className="input tabular min-h-11 text-right lg:min-h-0" inputMode="decimal" placeholder="100" {...field("weight")} />
        </Field>
        <Field label="Repeticiones">
          <input className="input tabular min-h-11 text-right lg:min-h-0" inputMode="numeric" {...field("reps")} />
        </Field>
      </div>
      <Field label="Fecha límite — opcional">
        <input type="date" className="input tabular min-h-11 lg:min-h-0" {...field("deadline")} />
      </Field>
      <p className="mb-3 flex items-start gap-2 text-2xs leading-relaxed text-[var(--text-faint)]">
        <IconTargetArrow size={14} className="mt-px shrink-0" />
        <span>
          Se declara ahora y se sella con una serie posterior que la alcance. Un objetivo de 0 kg sirve
          para las metas a peso corporal: «10 dominadas limpias».
        </span>
      </p>
      <div className="flex justify-end gap-2 border-t border-[var(--border)] pt-3.5">
        <button className="btn min-h-11 lg:min-h-0" onClick={onClose}>Cancelar</button>
        <button className="btn btn-primary min-h-11 lg:min-h-0" disabled={!valid} onClick={save}>Declarar meta</button>
      </div>
    </Modal>
  );
}

/* ------------------------------------------------------------------ sesión */

function SessionModal({ kind, today, habits, exercises, templates, suggestedHabit, onClose, onSaved }: {
  kind: TrainingKind;
  today: string;
  habits: Habit[];
  exercises: Exercise[];
  templates: RoutineTemplate[];
  suggestedHabit: string | null;
  onClose: () => void;
  onSaved: (note: { title: string; body: string } | null) => void;
}) {
  const [d, setD] = useState<SessionDraft>(() => ({
    kind, date: today, name: "",
    habitId: suggestedHabit && habits.some((h) => h.id === suggestedHabit) ? suggestedHabit : "",
    duration: "", notes: "", intensity: null, techniques: "", cardioKind: "run", distance: "",
    sets: [{ ...EMPTY_SET }],
  }));
  const set = <K extends keyof SessionDraft>(k: K) => (v: SessionDraft[K]) => setD((p) => ({ ...p, [k]: v }));
  const plan = planSession(d, { now: new Date(), exercises, habits });

  const esHoy = d.date === today;
  const rito = habits.find((h) => h.id === d.habitId);
  const distanceM = distanceMeters(d.distance);
  const durationS = durationSeconds(d.duration);
  const pace = distanceM && durationS ? Math.round((durationS * 1000) / distanceM) : null;
  const volumeG = useMemo(
    () => d.sets.reduce((acc, s) => {
      const g = parseWeight(s.weight);
      const reps = Number(s.reps);
      return acc + (g != null && reps > 0 ? g * reps : 0);
    }, 0),
    [d.sets],
  );

  const save = () => {
    if ("error" in plan) return;
    trainingActions.save(plan.requests);
    onSaved(plan.note);
  };

  return (
    <Modal title={`Asentar sesión de ${KIND_LABEL[d.kind].toLowerCase()}`} onClose={onClose} wide>
      <div className="mb-3 flex">
        <Segmented label="Modalidad" value={d.kind} onChange={set("kind")} options={KINDS.map((k) => {
          const Icon = KIND_ICON[k];
          return { value: k, label: <><Icon size={14} /> {KIND_LABEL[k]}</> };
        })} />
      </div>

      <div className="grid grid-cols-[150px_1fr] gap-3">
        <Field label="Fecha">
          <input type="date" className="input tabular min-h-11 lg:min-h-0" value={d.date} max={today}
                 onChange={(e) => set("date")(e.target.value)} />
        </Field>
        <Field label="Nombre — opcional">
          <input className="input min-h-11 lg:min-h-0" value={d.name} placeholder="Empuje, Montante…"
                 onChange={(e) => set("name")(e.target.value)} />
        </Field>
      </div>

      <Field label="Hábito que marca — opcional">
        <select className="input min-h-11 lg:min-h-0" value={d.habitId} onChange={(e) => set("habitId")(e.target.value)}>
          <option value="">Ninguno</option>
          {habits.map((h) => <option key={h.id} value={h.id}>{h.name}</option>)}
        </select>
      </Field>

      {/* La consecuencia se declara ANTES de que ocurra, y con fecha pasada NO es un error: es la
          regla de que el hábito se marca el día que se entrena (decisión 5). */}
      {rito && (
        <HabitNotice
          tone={esHoy && !rito.done_today ? "arcane" : "muted"}
          text={!esHoy
            ? <>Fecha pasada: la sesión queda anotada, pero <strong className="text-[var(--text-body)]">no marca el hábito</strong>. El hábito se marca el día en que se entrena.</>
            : rito.done_today
              ? <><strong className="text-[var(--text-body)]">{rito.name}</strong> ya estaba marcado hoy: la sesión queda anotada sin volver a marcarlo.</>
              : <>Al asentar se marcará <strong className="text-[var(--text-primary)]">{rito.name}</strong>, con su XP y su racha.</>}
        />
      )}

      {d.kind === "strength" && templates.length > 0 && (
        <Field label="Empezar desde plantilla — opcional">
          <select className="input min-h-11 lg:min-h-0" value="" onChange={(e) => {
            const tpl = templates[Number(e.target.value)];
            if (!tpl) return;
            const byId = new Map(exercises.map((x) => [x.id, x.name]));
            // Solo precarga el formulario: no asienta nada. El peso va en 0 porque el peso
            // corporal no se levanta; se corrige si hay lastre.
            setD((p) => ({
              ...p,
              name: p.name.trim() ? p.name : tpl.name,
              sets: tpl.items.flatMap(([id, n, reps]) =>
                Array.from({ length: n }, () => ({ exercise: byId.get(id) ?? "", reps: String(reps), weight: "0", rpe: "" }))),
            }));
          }}>
            <option value="">Ninguna — serie en blanco</option>
            {templates.map((t, i) => <option key={t.name} value={i}>{t.name}</option>)}
          </select>
        </Field>
      )}

      {d.kind === "strength" && <SetsEditor sets={d.sets} setSets={set("sets")} exercises={exercises} />}

      {d.kind === "hema" && (
        <>
          <Field label="Intensidad percibida — opcional">
            <div className="flex items-center gap-1.5">
              {[1, 2, 3, 4, 5].map((n) => (
                <button
                  key={n} type="button"
                  onClick={() => set("intensity")(d.intensity === n ? null : n)}
                  className={`tabular inline-flex h-11 w-11 items-center justify-center rounded-md border text-sm transition-colors lg:h-[34px] lg:w-[38px] ${
                    d.intensity === n
                      ? "border-[var(--gr-arcane)] bg-[var(--accent-deep)] text-[var(--accent-strong)]"
                      : "border-[var(--border)] text-[var(--text-muted)]"
                  }`}
                >
                  {n}
                </button>
              ))}
            </div>
          </Field>
          <Field label="Técnicas — opcional">
            <input className="input min-h-11 lg:min-h-0" value={d.techniques} placeholder="Zwerchhau, Krumphau"
                   onChange={(e) => set("techniques")(e.target.value)} />
          </Field>
        </>
      )}

      {d.kind === "cardio" && (
        <>
          <Field label="Tipo">
            <div className="flex gap-1.5">
              {(["run", "bike", "other"] as const).map((k) => (
                <button key={k} type="button" onClick={() => set("cardioKind")(k)}
                        className={`btn min-h-11 lg:min-h-0 lg:!py-1.5 ${k === d.cardioKind ? "btn-primary" : ""}`}>
                  {k === "run" ? "Correr" : k === "bike" ? "Bici" : "Otro"}
                </button>
              ))}
            </div>
          </Field>
          <div className="grid grid-cols-3 gap-3">
            <Field label="Distancia — km">
              <input className="input tabular min-h-11 text-right lg:min-h-0" value={d.distance} placeholder="6,40" inputMode="decimal"
                     onChange={(e) => set("distance")(e.target.value)} />
            </Field>
            <Field label="Duración — min">
              <input className="input tabular min-h-11 text-right lg:min-h-0" value={d.duration} placeholder="34" inputMode="numeric"
                     onChange={(e) => set("duration")(e.target.value)} />
            </Field>
            <Field label="Ritmo — calculado">
              {/* Se muestra, nunca se pide. Sin distancia se queda en «—» en vez de dividir entre cero. */}
              <div className="flex min-h-11 items-baseline justify-end gap-1 rounded-md border border-dotted border-[var(--border-strong)] px-3 py-2 lg:h-[38px] lg:min-h-0">
                <span className="tabular text-sm text-[var(--text-body)]">{formatPace(pace)}</span>
                <span className="text-2xs text-[var(--text-faint)]">min/km</span>
              </div>
            </Field>
          </div>
        </>
      )}

      {d.kind !== "cardio" && (
        <Field label="Duración — opcional, en minutos">
          <input className="input tabular min-h-11 lg:min-h-0" value={d.duration} placeholder="62" inputMode="numeric"
                 onChange={(e) => set("duration")(e.target.value)} />
        </Field>
      )}

      <Field label="Notas — opcional">
        <textarea className="input min-h-[64px] resize-none" value={d.notes} onChange={(e) => set("notes")(e.target.value)} />
      </Field>

      {"error" in plan && <p className="mb-2 text-xs text-[var(--warning)]">{plan.error}</p>}
      <div className="flex items-center gap-4 border-t border-[var(--border)] pt-3.5">
        {d.kind === "strength" && volumeG > 0 && (
          <span className="tabular text-sm text-[var(--text-body)]">
            {formatVolume(volumeG)}
            <span className="ml-2 font-label text-2xs text-[var(--text-muted)]">Volumen</span>
          </span>
        )}
        <div className="ml-auto flex gap-2">
          <button className="btn min-h-11 lg:min-h-0" onClick={onClose}>Cancelar</button>
          <button className="btn btn-primary min-h-11 lg:min-h-0" onClick={save} disabled={"error" in plan}>Asentar</button>
        </div>
      </div>
    </Modal>
  );
}

function HabitNotice({ tone, text }: { tone: "arcane" | "muted"; text: React.ReactNode }) {
  const arcane = tone === "arcane";
  return (
    <div className={`mb-3 flex items-start gap-2.5 rounded-sm border-l-2 py-2 pl-3 pr-3 ${
      arcane ? "border-[var(--gr-edge-arcane)] bg-[var(--gr-arcane-deep)]" : "border-[var(--border-strong)] bg-[var(--gr-surface-sunken)]"
    }`}>
      <span className={arcane ? "text-[var(--purple-main)]" : "text-[var(--text-muted)]"}>
        {arcane ? <IconCheck size={15} /> : <IconInfoCircle size={15} />}
      </span>
      <span className={`text-xs leading-snug ${arcane ? "text-[var(--text-body)]" : "text-[var(--text-muted)]"}`}>{text}</span>
    </div>
  );
}

/** Columnas de una serie en `lg:` (v1). En el teléfono: el ejercicio arriba y las cifras debajo. */
const SET_COLS = "lg:grid-cols-[1fr_62px_78px_58px_74px_24px]";

function SetsEditor({ sets, setSets, exercises }: {
  sets: SetDraft[];
  setSets: (s: SetDraft[]) => void;
  exercises: Exercise[];
}) {
  const patch = (i: number, key: keyof SetDraft, value: string) =>
    setSets(sets.map((s, j) => (j === i ? { ...s, [key]: value } : s)));
  const num = "input tabular min-h-11 text-right !px-2 lg:min-h-0";

  return (
    <div className="mb-3">
      <div className="mb-1.5 flex items-center gap-2">
        <span className="font-label text-2xs text-[var(--text-muted)]">Series</span>
        <span className="gr-filete" />
        <span className="gr-rombo" />
      </div>
      <div className={`mb-1 grid grid-cols-4 gap-1.5 px-0.5 ${SET_COLS}`}>
        <span className="hidden font-label text-2xs text-[var(--text-muted)] lg:inline">Ejercicio</span>
        <span className="text-right font-label text-2xs text-[var(--text-muted)]">Reps</span>
        <span className="text-right font-label text-2xs text-[var(--text-muted)]">Peso</span>
        <span className="text-right font-label text-2xs text-[var(--text-faint)]">RPE</span>
        <span className="text-right font-label text-2xs text-[var(--text-faint)]">1RM</span>
        <span className="hidden lg:inline" />
      </div>
      {sets.map((s, i) => {
        const g = parseWeight(s.weight);
        const reps = Number(s.reps);
        // Epley con el clamp: a una repetición el 1RM es el peso, sin inflar.
        const est = g != null && reps > 0 ? (reps <= 1 ? g : Math.round(g * (1 + reps / 30))) : null;
        const floja = reps > 10;
        return (
          <div key={i} className={`mb-2 grid grid-cols-4 items-center gap-1.5 border-b border-[var(--border)] pb-2 lg:mb-1.5 lg:border-none lg:pb-0 ${SET_COLS}`}>
            <input className="input col-span-3 min-h-11 lg:col-span-1 lg:min-h-0" list="gr-ejercicios" value={s.exercise}
                   placeholder="Press banca" aria-label={`Ejercicio de la serie ${i + 1}`}
                   onChange={(e) => patch(i, "exercise", e.target.value)} />
            <button
              type="button"
              className="flex min-h-11 justify-center text-[var(--text-faint)] hover:text-[var(--danger)] lg:order-last lg:min-h-0"
              onClick={() => setSets(sets.length > 1 ? sets.filter((_, j) => j !== i) : [{ ...EMPTY_SET }])}
              title="Quitar la serie" aria-label={`Quitar la serie ${i + 1}`}
            >
              <IconTrash size={14} className="self-center" />
            </button>
            <input className={num} value={s.reps} inputMode="numeric" placeholder="Reps" aria-label="Repeticiones"
                   onChange={(e) => patch(i, "reps", e.target.value)} />
            <input className={num} value={s.weight} inputMode="decimal" placeholder="kg" aria-label="Peso en kg"
                   onChange={(e) => patch(i, "weight", e.target.value)} />
            {/* El RPE se ve opcional: borde discontinuo y tinta tenue. */}
            <input className={`${num} !border-dashed text-[var(--text-muted)]`}
                   value={s.rpe} inputMode="numeric" placeholder="RPE" aria-label="RPE, opcional"
                   onChange={(e) => patch(i, "rpe", e.target.value)} />
            <span className={`tabular text-right text-xs ${floja ? "text-[var(--warning)]" : "text-[var(--text-faint)]"}`}>
              {est != null ? (
                <span className={`border-b border-dotted pb-px ${floja ? "border-[var(--warning)]" : "border-[var(--text-faint)]"}`}>
                  {formatWeight(est, "kg", { suffix: false })}{floja ? " ~" : ""}
                </span>
              ) : "—"}
            </span>
          </div>
        );
      })}
      {sets.some((s) => Number(s.reps) > 10) && (
        <div className="mb-2 flex items-center gap-2 text-2xs text-[var(--warning)]">
          <span className="h-2 w-2 rounded-full border-[1.5px] border-[var(--warning)]" />
          Por encima de 10 repeticiones, Epley pierde precisión: úsalo como referencia, no como cifra.
        </div>
      )}
      <datalist id="gr-ejercicios">
        {exercises.filter((e) => !e.archived).map((e) => <option key={e.id} value={e.name} />)}
      </datalist>
      <div className="flex gap-2">
        <button type="button" className="btn btn-ghost min-h-11 !text-2xs lg:min-h-0 lg:!py-1.5"
                onClick={() => setSets([...sets, { ...EMPTY_SET }])}>
          <IconPlus size={13} /> Añadir serie
        </button>
        <button type="button" className="btn btn-ghost min-h-11 !text-2xs lg:min-h-0 lg:!py-1.5" disabled={sets.length === 0}
                onClick={() => setSets([...sets, { ...sets[sets.length - 1] }])}>
          Repetir la última
        </button>
      </div>
    </div>
  );
}
