import { useState } from "react";
import { IconFlame } from "@tabler/icons-react";
import { useHabitCategories } from "../api/categories";
import { useHabitHeatmap, useHabits } from "../api/habits";
import { useStats } from "../api/stats";
import { Card } from "../components/ui/Card";
import { Segmented } from "../components/ui/Segmented";
import { Figure } from "../components/ui/Figure";
import { SectionBand } from "../components/ui/SectionBand";
import { Skeleton } from "../components/ui/Skeleton";
import { PageHeader } from "../components/layout/PageHeader";
import { XPBarChart } from "../components/charts/XPBarChart";
import { ProjectHoursBar } from "../components/charts/ProjectHoursBar";
import { HabitHeatmap } from "../components/charts/HabitHeatmap";
import { CategoryRadar } from "../components/charts/CategoryRadar";
import { ChartEmpty } from "../components/charts/kit";
import { CATEGORY_COLORS, streakUnit } from "../utils";
import type { Habit, StatsPeriod } from "../types";

const PERIODS: { value: StatsPeriod; label: string }[] = [
  { value: "week", label: "Semana" },
  { value: "month", label: "Mes" },
  { value: "year", label: "Año" },
];

/** Las rachas vivas, de la más larga a la más corta (v1: `top_streaks` y el filtro de la vista). */
export function liveStreaks(habits: Pick<Habit, "id" | "name" | "color" | "frequency" | "streak" | "active">[]) {
  return habits
    .filter((h) => h.active && h.streak > 0)
    .sort((a, b) => b.streak - a.streak)
    .slice(0, 4);
}

export default function Stats() {
  const [period, setPeriod] = useState<StatsPeriod>("week");
  const query = useStats(period);
  const { habits } = useHabits(false);
  const heat = useHabitHeatmap().data ?? [];
  const cats = useHabitCategories().data ?? [];
  const data = query.data;

  // colores del catálogo del usuario (las propias tienen el suyo), y el mapa fijo de reserva
  const catColors = Object.fromEntries(cats.map((c) => [c.name, c.color]));
  const colorFor = (name: string) => catColors[name] ?? CATEGORY_COLORS[name] ?? "var(--gr-arcane)";

  const marks = heat.reduce((s, d) => s + d.count, 0);
  const vivas = liveStreaks(habits);
  const label = PERIODS.find((p) => p.value === period)!.label.toLowerCase();

  return (
    <div className="space-y-3">
      <PageHeader
        title="Estadísticas"
        context={data && `${label} · ${data.xp_total.toLocaleString()} XP · ${data.habits_rate}% de hábitos cumplidos`}
      >
        <Segmented label="Periodo" value={period} onChange={setPeriod} options={PERIODS} />
      </PageHeader>

      {query.isPending && query.fetchStatus === "paused" && (
        <Card><p className="gr-sangrado text-xs text-[var(--text-muted)]">Sin conexión. Las estadísticas se cargan cuando vuelva la señal.</p></Card>
      )}
      {query.isPending && query.fetchStatus !== "paused" && <Skeleton className="h-40 rounded-lg" />}
      {query.isError && !data && (
        <Card>
          <p className="gr-sangrado text-xs text-[var(--text-muted)]">No se pudieron cargar las estadísticas.</p>
          <button className="btn mt-2" onClick={() => query.refetch()}>Reintentar</button>
        </Card>
      )}

      {data && (
        <>
          {/* Las cuatro cifras y el XP del periodo comparten la rúbrica: son la
              misma pregunta —cuánto llevas— contada en total y en el tiempo. */}
          <Card rank="rubric">
            <div className="flex flex-wrap items-start gap-x-10 gap-y-5">
              <div className="grid grid-cols-2 gap-x-10 gap-y-4 sm:flex sm:flex-wrap">
                <Figure value={data.xp_total} label="XP total" gold />
                <Figure value={`${data.habits_completed} · ${data.habits_rate}%`} label="Hábitos" />
                <Figure value={`${data.pomodoro_minutes_total}m`} label="Foco" />
                <Figure value={data.tasks_closed} label="Tareas cerradas" />
              </div>
              <div className="min-w-0 flex-1 basis-full lg:basis-0">
                <div className="mb-2 flex items-center gap-2">
                  <span className="font-label text-xs text-[var(--text-muted)]">XP diario</span>
                  <span className="gr-filete" />
                  <span className="gr-rombo" />
                </div>
                <XPBarChart data={data.xp_by_day} />
              </div>
            </div>
          </Card>

          {/* Tres paneles en fila desde lg; en el teléfono, uno debajo de otro. Las
              rachas viven dentro del panel de foco porque hablan de lo mismo — sostener. */}
          <div className="grid grid-cols-1 gap-3 lg:grid-cols-3">
            <Card title="Energía · Ánimo · XP">
              {/* decisión 1: la v2 no tiene check-ins todavía */}
              <ChartEmpty>Energía y ánimo llegan con los check-ins.</ChartEmpty>
            </Card>
            <Card title="XP por categoría">
              <CategoryRadar data={data.xp_by_category} colorFor={colorFor} />
            </Card>
            <Card title="Horas de foco" right={
              <span className="normal-case tracking-normal text-2xs text-[var(--text-faint)]">por proyecto</span>
            }>
              <ProjectHoursBar data={data.hours_by_project} />
              <div className="mt-3 flex items-center gap-2.5">
                <span className="font-label text-2xs text-[var(--text-muted)]">Rachas más largas</span>
                <span className="gr-filete" />
                <span className="gr-rombo" />
              </div>
              <div className="mt-1.5">
                {/* Solo las rachas vivas: una racha de cero no se ganó nada, y en oro mentiría. */}
                {vivas.length === 0 ? (
                  <p className="text-xs text-[var(--text-muted)]">
                    {habits.length === 0 ? "Sin hábitos." : "Ninguna racha viva."}
                  </p>
                ) : (
                  vivas.map((s) => (
                    <div key={s.id} className="flex items-center gap-2 border-b border-[var(--gr-edge)] py-1.5 text-xs last:border-none">
                      <span className="h-2 w-2 shrink-0 rounded-full" style={{ background: s.color }} />
                      <span className="truncate text-[var(--text-body)]">{s.name}</span>
                      <span className="ml-auto shrink-0 tabular text-[var(--gr-gilded)]">
                        <IconFlame size={12} className="inline" /> {s.streak} {streakUnit(s, s.streak)}
                      </span>
                    </div>
                  ))
                )}
              </div>
            </Card>
          </div>

          {/* El único pozo de la vista: el mapa de doce meses es lo que se viene a ver. */}
          <Card rank="pozo">
            <SectionBand sigil="rombo" label="Mapa de consistencia · 12 meses" fill="cadena">
              <div className="flex flex-wrap items-start gap-8">
                <div className="min-w-0 flex-1 basis-full lg:basis-0"><HabitHeatmap data={heat} /></div>
                <div className="flex gap-8 lg:block lg:space-y-4">
                  <Figure value={marks} label="Marcas en 12 meses" />
                  <Figure value={`${data.habits_rate}%`} label="Constancia media" />
                </div>
              </div>
            </SectionBand>
          </Card>
        </>
      )}
    </div>
  );
}
