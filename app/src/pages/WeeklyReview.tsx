import { useState } from "react";
import { IconStar, IconStarFilled } from "@tabler/icons-react";
import { v7 as uuidv7 } from "uuid";
import { Card } from "../components/ui/Card";
import { SectionBand } from "../components/ui/SectionBand";
import { YearWheel } from "../components/charts/YearWheel";
import { PageHeader } from "../components/layout/PageHeader";
import { useHabitHeatmap } from "../api/habits";
import { isoWeekKey, reviewActions, reviewedWeeks, useReviews, useWeekSummary, type ReviewText } from "../api/reviews";
import { isoDate, todayISO, WEEKDAYS_ES } from "../utils";

/** Port de `WeeklyReview.tsx` de la v1 (fase-5-revision.md, 5.4.3). */

const EMPTY: ReviewText = { what_worked: "", what_failed: "", next_change: "", rating: 3 };

/** Lunes a domingo de la semana de `today`. `future`: el día que aún no llega, que se dibuja vacío. */
function weekDays(today: string, heat: Map<string, number>) {
  const monday = new Date(`${today}T00:00`);
  monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7));
  return Array.from({ length: 7 }, (_, i) => {
    const d = new Date(monday);
    d.setDate(monday.getDate() + i);
    const iso = isoDate(d);
    return { dow: WEEKDAYS_ES[i], day: d.getDate(), count: heat.get(iso) ?? 0, future: iso > today, today: iso === today };
  });
}

export default function WeeklyReview() {
  const today = todayISO();
  // La semana sale del reloj del dispositivo y no del resumen: sin señal, el resumen en caché puede
  // ser de la semana pasada y la reseña caería en la equivocada.
  const week = isoWeekKey(today);
  const [isoYear, weekNo] = week.split("-W").map(Number);

  const summaryQ = useWeekSummary();
  const summary = summaryQ.data?.week_iso === week ? summaryQ.data : undefined;
  const { query, reviews, pending } = useReviews();
  const heatQ = useHabitHeatmap();
  const current = reviews.find((r) => r.week_iso === week);
  const ready = query.data !== undefined || query.isError || query.fetchStatus === "paused";

  // El formulario se carga una vez por semana con lo guardado; desde ahí manda lo que se escribe, y
  // un refresco no pisa lo que aún no se guardó.
  const [form, setForm] = useState<(ReviewText & { week: string }) | null>(null);
  // (estado ajustado durante el render, no en un efecto: así no se pinta una vez vacío)
  if (ready && form?.week !== week) {
    setForm({
      week,
      what_worked: current?.what_worked ?? "",
      what_failed: current?.what_failed ?? "",
      next_change: current?.next_change ?? "",
      rating: current?.rating ?? EMPTY.rating,
    });
  }
  const text = form?.week === week ? form : { ...EMPTY, week };
  const set = (patch: Partial<ReviewText>) => setForm({ ...text, ...patch });

  const save = () => {
    const { week: _, ...body } = text; // eslint-disable-line @typescript-eslint/no-unused-vars
    reviewActions.save(week, current?.id ?? uuidv7(), body);
  };

  const heat = new Map((heatQ.data ?? []).map((d) => [d.date, d.count]));
  const days = weekDays(today, heat);
  const wheel = reviewedWeeks(reviews, isoYear);

  return (
    <div className="space-y-3">
      <PageHeader
        title="Revisión semanal"
        context={
          <span className="flex flex-col not-italic">
            <span className="gr-rubrica text-[var(--text-muted)]">{week}</span>
            <span className="italic">
              {!current ? "Sin completar todavía" : pending.has(week) ? "Completada · sin sincronizar" : "Completada"}
            </span>
          </span>
        }
      />

      {/* La rúbrica ocupa el ancho y cuenta la semana dos veces: las cifras frente a la anterior, y
          los siete días en barras. En teléfono se apilan. */}
      <Card rank="rubric" className="w-full">
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-5 lg:gap-8">
          <div className="lg:col-span-3">
            <SectionBand sigil="diamante" label="Resumen de la semana" fill="linea"
                         right={<span className="normal-case tracking-normal italic text-[var(--text-faint)]">frente a la anterior</span>}>
              {summary ? (
                <div>
                  <LeaderRow label="XP" value={`${summary.xp_total}`} delta={summary.xp_delta_pct} />
                  <LeaderRow label="Hábitos" value={`${summary.habits_completed} / ${summary.habits_possible}`} />
                  <LeaderRow label="Foco" value={`${summary.pomodoro_minutes}m · ${summary.pomodoro_sessions} ses`} />
                  <LeaderRow label="Tareas cerradas / abiertas" value={`${summary.tasks_closed} / ${summary.tasks_open}`} />
                  <p className="pt-2 text-xs italic text-[var(--text-faint)]">
                    Energía y ánimo llegan con los check-ins.
                  </p>
                </div>
              ) : (
                <p className="text-xs text-[var(--text-muted)]">
                  {summaryQ.fetchStatus === "paused" ? "Sin conexión: el resumen llega con señal." : "Cargando…"}
                </p>
              )}
            </SectionBand>
          </div>

          <div className="lg:col-span-2">
            <SectionBand sigil="reloj" label="Los siete días" fill="linea">
              <WeekBars days={days} />
            </SectionBand>
          </div>
        </div>
      </Card>

      <div className="grid grid-cols-1 gap-3 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <div className="gr-sangrado">
            {/* El filete va en arcano: es la única sección de la vista donde se escribe. */}
            <SectionBand sigil="discoDoble" label="Reflexión guiada" fill="arcana" />
          </div>
          <div className="mt-3 space-y-3.5">
            <Question label="¿Qué funcionó bien esta semana?" value={text.what_worked}
                      onChange={(v) => set({ what_worked: v })} />
            <Question label="¿Qué no funcionó o quedó pendiente?" value={text.what_failed}
                      onChange={(v) => set({ what_failed: v })} />
            <Question label="¿Qué cambio concreto haré la semana que viene?" value={text.next_change}
                      onChange={(v) => set({ next_change: v })}
                      hint="Un solo cambio, y que se pueda medir el domingo…" dashed />

            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-[var(--gr-edge)] pt-3.5">
              <span className="font-label text-xs text-[var(--text-muted)]">La semana valió</span>
              <span className="flex" role="radiogroup" aria-label="Nota de la semana">
                {[1, 2, 3, 4, 5].map((n) => (
                  <button key={n} type="button" role="radio" aria-checked={n === text.rating}
                          onClick={() => set({ rating: n })}
                          className="grid min-h-11 min-w-11 place-items-center text-[var(--purple-main)]"
                          title={`${n} de 5`} aria-label={`${n} de 5`}>
                    {n <= text.rating ? <IconStarFilled size={22} /> : <IconStar size={22} className="text-[var(--text-faint)]" />}
                  </button>
                ))}
              </span>
              <span className="tabular text-xs text-[var(--purple-main)]">{text.rating}/5</span>
              <span className="w-full text-xs italic text-[var(--text-faint)] lg:ml-auto lg:w-auto">
                Guardar concede +30 XP, una vez por semana
              </span>
            </div>

            <button type="button" className="btn btn-primary min-h-11 w-full justify-center" onClick={save}
                    disabled={!ready}>
              {current ? "Actualizar reseña" : "Guardar reseña (+30 XP)"}
            </button>
          </div>
        </Card>

        <Card>
          {/* La única cadena de la vista. */}
          <div className="gr-sangrado">
            <SectionBand sigil="libro" label="Reseñas anteriores" count={reviews.length || undefined} fill="cadena" />
          </div>
          <div className="mt-2">
            {reviews.length === 0 && <p className="text-xs text-[var(--text-muted)]">Sin reseñas previas.</p>}
            {reviews.map((r) => (
              <div key={r.id} className="border-b border-[var(--gr-edge)] py-2 last:border-none">
                <div className="flex items-center gap-2">
                  {/* La semana ISO en Cinzel: es un nombre, no una cifra que cambie. */}
                  <span className="font-display text-xs tracking-[0.1em] text-[var(--purple-main)]">{r.week_iso}</span>
                  <span className="flex gap-px text-[var(--purple-main)]" aria-label={`${r.rating ?? 0} de 5`}>
                    {Array.from({ length: r.rating ?? 0 }).map((_, i) => <IconStarFilled key={i} size={11} />)}
                  </span>
                  <span className="ml-auto tabular text-2xs text-[var(--text-faint)]">
                    {new Date(r.created_at).toLocaleDateString()}
                  </span>
                </div>
                {r.what_worked && (
                  <p className="mt-0.5 truncate font-prose text-xs text-[var(--text-muted)]">{r.what_worked}</p>
                )}
              </div>
            ))}
          </div>
        </Card>

        {/* La rueda cierra la columna: el historial dice qué escribiste, la rueda cuánto llevas
            sosteniéndolo. Solo las semanas de este año ISO. */}
        <Card rank="pozo">
          <SectionBand sigil="circulo" label="La rueda del año" fill="linea" count={`${wheel.size}/${weekNo - 1}`}>
            <YearWheel weeks={wheel} current={weekNo} />
          </SectionBand>
        </Card>
      </div>
    </div>
  );
}

/* Fila con guía punteada: rótulo a la izquierda, cifra a la derecha y el punteado uniéndolos. */
function LeaderRow({ label, value, delta }: { label: string; value: string; delta?: number | null }) {
  return (
    <div className="flex items-baseline gap-3 border-b border-[var(--gr-edge)] py-2 last:border-none">
      <span className="text-xs text-[var(--text-muted)]">{label}</span>
      <span className="gr-filete self-center" />
      <span className="tabular text-sm text-[var(--text-primary)]">{value}</span>
      {delta != null && (
        <span className={`tabular text-2xs ${delta >= 0 ? "text-[var(--success)]" : "text-[var(--gr-oxblood)]"}`}>
          {delta >= 0 ? "▲" : "▼"} {Math.abs(delta)}%
        </span>
      )}
    </div>
  );
}

/* Los siete días en barras. El que no ha llegado no se dibuja: no haber llegado no es fallar. */
function WeekBars({ days }: { days: ReturnType<typeof weekDays> }) {
  const max = Math.max(1, ...days.map((d) => d.count));
  return (
    <div className="flex items-end gap-2.5">
      {days.map((d) => (
        <div key={d.dow} className="flex flex-1 flex-col items-center gap-2">
          <span className="tabular text-xs text-[var(--text-faint)]">{d.future ? "" : d.count}</span>
          <span className="flex h-24 w-full items-end">
            <span
              className="w-full rounded-xs"
              style={{
                height: d.future ? 0 : `${Math.max(3, (d.count / max) * 100)}%`,
                background: d.today
                  ? "linear-gradient(180deg, var(--gr-arcane), var(--gr-arcane-deep))"
                  : "var(--gr-surface-raised)",
                border: `1px solid ${d.today ? "var(--gr-arcane)" : "var(--gr-edge)"}`,
              }}
            />
          </span>
          <span className={`font-label text-2xs ${d.today ? "text-[var(--purple-main)]" : "text-[var(--text-faint)]"}`}>
            {d.dow}
          </span>
          <span className="tabular text-2xs text-[var(--text-faint)]">{d.day}</span>
        </div>
      ))}
    </div>
  );
}

/* La pregunta es un pozo, no un input: fondo hundido, borde fuerte y prosa dentro. La tercera va
   con borde discontinuo: es un propósito, todavía no un hecho. */
function Question({ label, value, onChange, hint, dashed }: {
  label: string; value: string; onChange: (v: string) => void; hint?: string; dashed?: boolean;
}) {
  return (
    <label className="block">
      <span className="mb-1.5 block font-label text-xs text-[var(--text-muted)]">{label}</span>
      <textarea
        className="input font-prose min-h-24 resize-y bg-[var(--gr-surface-sunken)] px-3.5 py-3 text-[var(--text-body)]"
        style={{ borderColor: "var(--border-strong)", borderStyle: dashed ? "dashed" : "solid" }}
        placeholder={hint}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
    </label>
  );
}
