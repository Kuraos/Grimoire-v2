import { useNavigate } from "react-router-dom";
import { IconCalendar, IconChartBar, IconClock, IconListCheck, IconRepeat } from "@tabler/icons-react";
import { useHome } from "../api/home";
import { habitActions } from "../api/habits";
import { taskActions } from "../api/tasks";
import { questActions, useQuests } from "../api/quests";
import { useCalendar } from "../api/calendar";
import { localDate } from "../api/habits";
import { usePomodoroCtx } from "../pomodoro-context";
import { PageHeader } from "../components/layout/PageHeader";
import { XPBar } from "../components/ui/XPBar";
import { Card } from "../components/ui/Card";
import { SectionBand } from "../components/ui/SectionBand";
import { HabitRow } from "../components/ui/HabitRow";
import { TaskCard } from "../components/ui/TaskCard";
import { QuestsCard } from "../components/ui/QuestsCard";
import { sigilDeCategoria } from "../components/ui/Sigil";
import { DaySigil } from "../components/charts/DaySigil";
import { MiniCalendar } from "../components/ui/MiniCalendar";
import { DOT_COLORS, MONTHS_ES, isoDate } from "../utils";
import { ClockedTimer } from "./Pomodoro";
import type { Habit } from "../types";

/*
 * El Inicio de la v1 (`Dashboard.tsx`) sin Energía/Ánimo (fila 46). El minicalendario volvió en la
 * 5.6.3 (fila 47, `fase-5-calendario.md`, decisión 5): eventos y días con hábitos del mes.
 * Misiones, desde la 5.5.3 (`useQuests`). Los datos vienen de `useHome` (2.5.3): hábitos, tareas y minutos de foco con la cola encima;
 * el XP, del servidor. En el teléfono, una columna con la `rubric` primero; en `lg:`, las columnas
 * de la v1.
 */
export default function Home() {
  const h = useHome();
  const pomo = usePomodoroCtx();
  const nav = useNavigate();
  const { quests } = useQuests();
  const month = useMonthMarks();

  const undo = (habit: Habit) => {
    if (habit.last_mark) habitActions.undo(habit, habit.last_mark.id);
  };
  const xpToday = h.xpToday ?? 0;

  return (
    <div className="space-y-3">
      <PageHeader
        title="Hoy"
        context={
          h.habitsOffline
            ? "Sin conexión"
            : h.habitsTotal > 0
            ? `${h.habitsDone} de ${h.habitsTotal} hábitos · ${xpToday} XP · ${h.focusMinutes} min de foco`
            : "Sin hábitos todavía"
        }
      />

      {/* Sin usuario y sin conexión, la barra diría «Cargando…» para siempre: no se muestra. */}
      {(h.user || !h.habitsOffline) && (
        <XPBar user={h.user} xpToday={h.xpToday ?? undefined} streakBonus={h.streakBonus} />
      )}

      {/* Tres columnas flex, no una rejilla, como en la v1: cada tarjeta mide lo que su contenido. La
          del medio es la de la v1 sin Energía (Pomodoro y Misiones); en el teléfono, una columna en el
          mismo orden. */}
      <div className="flex flex-col gap-3 lg:flex-row lg:items-start">
        <div className="min-w-0 lg:flex-[1.4]">
          <Card
            rank="rubric"
            title="Hábitos de hoy"
            icon={<IconRepeat size={14} />}
            right={!h.habitsOffline && (
              <span className="gr-figure">
                <span className="text-[var(--gr-gilded)]">{h.habitsDone}</span>
                <span className="text-[var(--text-faint)]">/{h.habitsTotal}</span>
              </span>
            )}
          >
            {h.habitsOffline ? (
              <p className="text-sm text-[var(--text-muted)]">Sin conexión. Los hábitos se cargan cuando vuelva la señal.</p>
            ) : h.habitsTotal === 0 ? (
              <p className="text-sm text-[var(--text-muted)]">Sin hábitos. Créalos en la sección Hábitos.</p>
            ) : null}
            {h.groups.map((g) => (
              <div key={g.category} className="pt-2 first:pt-0">
                <SectionBand
                  sigil={sigilDeCategoria(g.category)}
                  label={g.category}
                  count={`${g.items.filter((x) => x.done_today).length}/${g.items.length}`}
                  fill="linea"
                  spine
                >
                  {g.items.map((habit) => (
                    <HabitRow key={habit.id} habit={habit} onComplete={habitActions.complete} onUndo={undo}
                      onClick={() => nav("/habitos")} />
                  ))}
                </SectionBand>
              </div>
            ))}
          </Card>
        </div>

        <div className="flex min-w-0 flex-1 flex-col gap-3">
          {pomo && (
            <Card title="Pomodoro" icon={<IconClock size={14} />}>
              <ClockedTimer
                phase={pomo.phase}
                running={pomo.running}
                subtitle={pomo.activeTask?.title}
                big={false}
                onStart={pomo.start}
                onPause={pomo.pause}
                side={
                  <button className="btn justify-center" onClick={() => nav("/pomodoro")}>
                    {pomo.running ? "Ver sesión" : "Configurar"}
                  </button>
                }
              />
            </Card>
          )}

          {/* Sin datos (sin conexión al abrir) no se muestra: seis ceros parecerían un día vacío. */}
          {quests && <QuestsCard quests={quests} claim={questActions.claim} />}
        </div>

        <div className="flex min-w-0 flex-1 flex-col gap-3">
          <Card title="Tareas prioritarias" icon={<IconListCheck size={14} />}>
            {h.tasksOffline ? (
              <p className="text-sm text-[var(--text-muted)]">Sin conexión. Las tareas se cargan cuando vuelva la señal.</p>
            ) : h.priorityTasks.length === 0 && <p className="text-sm text-[var(--text-muted)]">Nada pendiente. ✦</p>}
            {h.priorityTasks.map((t) => (
              <TaskCard key={t.id} task={t} pending={h.pendingTaskIds.has(t.id)} onComplete={taskActions.complete} />
            ))}
            {/* Dos filetes de cierre, el segundo más tenue: la lista se apaga en vez de cortarse. */}
            <div className="mt-2 flex items-center gap-2.5">
              <span className="gr-filete" />
              <span className="gr-rombo" />
            </div>
            <div className="mt-2 flex items-center gap-2.5">
              <span className="gr-filete" />
              <span className="gr-rombo opacity-40" />
            </div>
          </Card>

          {/* Sin datos (sin conexión al abrir) no se muestra: un mes sin puntos parecería vacío. */}
          {month.marks && (
            <Card title={month.title} icon={<IconCalendar size={14} />}>
              <MiniCalendar month={month.month} year={month.year} marks={month.marks} onSelect={() => nav("/calendario")} />
            </Card>
          )}

          <DaySigil habits={h.habits} />
        </div>
      </div>

      {/* Sin datos, tres ceros parecerían un día vacío. */}
      {!h.habitsOffline && (
        <Card rank="marginalia" title="Resumen del día" icon={<IconChartBar size={14} />}>
          <div className="flex flex-wrap gap-x-10 gap-y-3">
            <Stat value={`${xpToday}`} label="XP hoy" gold />
            <Stat value={`${h.habitsDone}/${h.habitsTotal}`} label="Hábitos" />
            <Stat value={`${h.focusMinutes}m`} label="Foco" />
          </div>
        </Card>
      )}
    </div>
  );
}

/** Los puntos del minicalendario, como la v1: eventos y días con hábitos del mes en curso. */
function useMonthMarks() {
  const today = localDate(new Date());
  const year = Number(today.slice(0, 4)), month = Number(today.slice(5, 7)) - 1;
  const { data } = useCalendar(isoDate(new Date(year, month, 1)), isoDate(new Date(year, month + 1, 0)));
  if (!data) return { year, month, title: "", marks: null };
  const marks: Record<string, string[]> = {};
  data.events.forEach((e) => (marks[e.start_at.slice(0, 10)] ??= []).push(DOT_COLORS.event));
  data.days.filter((d) => d.habit_marks > 0).forEach((d) => (marks[d.date] ??= []).push(DOT_COLORS.habit));
  return { year, month, title: `${MONTHS_ES[month]} ${year}`, marks };
}

/* Sin caja: en marginalia la cifra y su rótulo se sostienen solos. */
function Stat({ value, label, gold }: { value: string; label: string; gold?: boolean }) {
  return (
    <div>
      <div className="text-xl tabular leading-none" style={{ color: gold ? "var(--gr-gilded)" : "var(--text-primary)" }}>
        {value}
      </div>
      <div className="mt-1.5 text-2xs font-label text-[var(--text-muted)]">{label}</div>
    </div>
  );
}
