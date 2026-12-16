import { useMemo, useRef, useState } from "react";
import { IconChevronLeft, IconChevronRight, IconPlus, IconTrash, IconEdit, IconCalendarPlus } from "@tabler/icons-react";
import { calendarActions, masterOf, sessionSlot, useCalendar, useIcsImport, type EventMaster } from "../api/calendar";
import { localDate } from "../api/habits";
import { useApp } from "../context";
import { Card } from "../components/ui/Card";
import { Segmented } from "../components/ui/Segmented";
import { SectionBand } from "../components/ui/SectionBand";
import { PageHeader } from "../components/layout/PageHeader";
import { Modal, Field } from "../components/ui/Modal";
import { MoonDisc, moonIllum, moonName, moonPath, moonPhase } from "../components/charts/MoonPhase";
import { confirm } from "../confirm";
import { MONTHS_ES, WEEKDAYS_ES, WEEKDAY_NAMES_ES, DOT_COLORS, toRoman, isoDate, monthCells } from "../utils";
import type { CalendarData, CalendarEvent, CalendarSession, EventInput, Recurrence } from "../types";

/*
 * El Calendario de la v1 (`pages/Calendar.tsx`), fase-5-calendario.md, 5.6.3. Los datos vienen de un
 * solo `GET /calendar` (decisión 4) con la cola encima (`useCalendar`). Las horas son de pared
 * (ADR 0009): se leen del texto, sin pasar por la zona del dispositivo.
 *
 * En el teléfono, una columna: el mes, el día y la luna. En `lg:`, las dos columnas de la v1.
 */

/** Los puntos de cada día: hábitos, eventos, tareas hechas y vencimientos (v1). */
export function dayDots(data: CalendarData | undefined): Record<string, string[]> {
  const m: Record<string, string[]> = {};
  const add = (d: string, c: string) => { (m[d] ??= []).push(c); };
  if (!data) return m;
  data.events.forEach((e) => add(e.start_at.slice(0, 10), DOT_COLORS.event));
  data.days.forEach((d) => {
    if (d.habit_marks > 0) add(d.date, DOT_COLORS.habit);
    if (d.tasks_done > 0) add(d.date, DOT_COLORS.taskDone);
    if (d.tasks_due > 0) add(d.date, DOT_COLORS.taskDue);
  });
  return m;
}

/** Ventana del mes de `cursor` con una semana a cada lado, como la v1: la semana que cruza de mes
 *  también tiene sus eventos. */
export function monthWindow(cursor: Date): { from: string; to: string } {
  const y = cursor.getFullYear(), mo = cursor.getMonth();
  return { from: isoDate(new Date(y, mo, 1 - 7)), to: isoDate(new Date(y, mo + 1, 7)) };
}

const hhmm = (wall: string | null) => (wall ? wall.slice(11, 16) : "");

export default function Calendar() {
  const { pushToast } = useApp();
  const fileRef = useRef<HTMLInputElement>(null);
  const ics = useIcsImport();
  const today = localDate(new Date());
  const [view, setView] = useState<"month" | "week">("month");
  const [cursor, setCursor] = useState(() => new Date(`${today}T12:00`));
  const [selected, setSelected] = useState(today);
  const [modal, setModal] = useState(false);
  const [editEvent, setEditEvent] = useState<EventMaster | null>(null);

  const { from, to } = monthWindow(cursor);
  const { data } = useCalendar(from, to);
  const events = useMemo(() => data?.events ?? [], [data]);
  const dots = useMemo(() => dayDots(data), [data]);

  const onPickFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = ""; // permite reimportar el mismo archivo
    if (!file) return;
    try {
      const res = await ics.run(await file.text());
      const parts = [];
      if (res.created) parts.push(`${res.created} creados`);
      if (res.updated) parts.push(`${res.updated} actualizados`);
      pushToast({
        title: "Calendario importado",
        body: `${res.events_in_file} eventos del archivo · ${parts.join(" · ") || "sin cambios"}`,
        icon: "calendar",
      });
      res.warnings.slice(0, 2).forEach((w) =>
        pushToast({ title: "Aviso de importación", body: w, icon: "alert-triangle", variant: "error" })
      );
    } catch {
      /* el error ya sale en un toast (`onApiError`) */
    }
  };

  const move = (delta: number) => {
    const d = new Date(cursor);
    if (view === "month") d.setMonth(d.getMonth() + delta, 1);
    else d.setDate(d.getDate() + delta * 7);
    setCursor(d);
  };

  const dayEvents = events.filter((e) => e.start_at.slice(0, 10) === selected);

  /* Editar abre el maestro, con su propia fecha (decisión 2): la v1 guardaba la fecha de la
     repetición y mudaba la serie entera. `series_start` viene en cada repetición, así que no hace
     falta otra lectura y funciona sin conexión. */
  const openEdit = (e: CalendarEvent) => {
    setEditEvent(masterOf(e));
    setModal(true);
  };

  const remove = async (e: CalendarEvent) => {
    const serie = e.recurrence !== "none" ? " (toda la serie)" : "";
    if (await confirm({ message: `¿Eliminar el evento «${e.title}»?${serie}`, danger: true })) {
      calendarActions.remove(e);
    }
  };

  const ph = moonPhase(new Date(`${today}T12:00`));

  return (
    <div className="space-y-3">
      <PageHeader title="Calendario" context={`${moonName(ph)} · ${Math.round(moonIllum(ph) * 100)}% iluminada`}>
        <button className="btn" onClick={() => move(-1)} aria-label="Anterior"><IconChevronLeft size={14} /></button>
        <button className="btn" onClick={() => { setCursor(new Date(`${today}T12:00`)); setSelected(today); }}>Hoy</button>
        <button className="btn" onClick={() => move(1)} aria-label="Siguiente"><IconChevronRight size={14} /></button>
        <Segmented label="Vista" value={view} onChange={setView} options={[{ value: "month", label: "Mes" }, { value: "week", label: "Semana" }]} />
        <input ref={fileRef} type="file" accept=".ics,text/calendar" className="hidden" onChange={onPickFile} />
        <button className="btn" onClick={() => fileRef.current?.click()} disabled={ics.pending}
                title="Importar un archivo .ics (horario de clases, etc.)">
          <IconCalendarPlus size={14} /> {ics.pending ? "Importando…" : "Importar .ics"}
        </button>
        <button className="btn btn-primary" onClick={() => { setEditEvent(null); setModal(true); }}><IconPlus size={14} /> Evento</button>
      </PageHeader>

      {/* La rejilla ocupa dos tercios largos en `lg:`: un mes es una superficie, no una lista.
          `min-w-0` en las dos columnas: la rejilla de la semana pide 640px y, sin él, estiraba la
          columna y la vista entera se iba a scroll horizontal (v1). */}
      <div className="grid grid-cols-1 gap-3 lg:grid-cols-[1.75fr_1fr]">
        <div className="min-w-0">
          {view === "month" ? (
            <MonthGrid cursor={cursor} today={today} dots={dots} selected={selected} onSelect={setSelected} />
          ) : (
            <WeekGrid cursor={cursor} events={events} sessions={data?.sessions ?? []} onSelect={setSelected} selected={selected} />
          )}
          <div className="mt-2 flex flex-wrap gap-3 text-xs text-[var(--text-muted)]">
            <Legend c={DOT_COLORS.habit} l="Hábitos" /><Legend c={DOT_COLORS.event} l="Eventos" />
            <Legend c={DOT_COLORS.taskDone} l="Tareas hechas" /><Legend c={DOT_COLORS.taskDue} l="Vencimiento" />
          </div>
        </div>

        <div className="min-w-0 space-y-3">
          <Card>
            {/* El día en Cinzel y la fecha ISO al lado en tinta tenue: el nombre del día es cómo se
                le llama, el ISO es cómo se le identifica. */}
            <div className="gr-sangrado mb-3 flex items-baseline gap-2.5">
              <span className="gr-rubrica">
                {WEEKDAY_NAMES_ES[(new Date(selected + "T00:00").getDay() + 6) % 7]} {Number(selected.slice(8))}
              </span>
              <span className="font-label text-2xs text-[var(--text-faint)]">{selected}</span>
            </div>
            {!data && <p className="text-xs text-[var(--text-muted)]">Sin conexión. El calendario se carga cuando vuelva la señal.</p>}
            {data && dayEvents.length === 0 && <p className="text-xs text-[var(--text-muted)]">Sin eventos este día.</p>}
            {dayEvents.map((e) => (
              <div key={`${e.id}-${e.start_at}`} className="mb-2 rounded-md p-2.5" style={{ background: "var(--bg-elevated)", borderLeft: `2px solid ${e.color}` }}>
                <div className="flex items-center gap-1">
                  {/* El punto repite el color del filete: el filete solo no basta para atar el
                      evento a su categoría cuando se lee la hora y no el borde. */}
                  <span className="h-2 w-2 shrink-0 rounded-full" style={{ background: e.color }} />
                  <span className="min-w-0 text-sm text-[var(--text-primary)]">{e.title}</span>
                  <button className="ml-auto grid min-h-11 min-w-11 shrink-0 place-items-center text-[var(--text-faint)] hover:text-[var(--purple-main)] lg:min-h-0 lg:min-w-0"
                          title={e.recurrence !== "none" ? "Editar (toda la serie)" : "Editar"}
                          aria-label="Editar" onClick={() => openEdit(e)}>
                    <IconEdit size={12} />
                  </button>
                  <button className="grid min-h-11 min-w-11 shrink-0 place-items-center text-[var(--text-faint)] hover:text-[var(--gr-oxblood)] lg:min-h-0 lg:min-w-0"
                          title="Eliminar" aria-label="Eliminar" onClick={() => remove(e)}>
                    <IconTrash size={12} />
                  </button>
                </div>
                <div className="text-xs tabular text-[var(--text-muted)]">
                  {hhmm(e.start_at)}{e.end_at ? ` – ${hhmm(e.end_at)}` : ""}{e.category ? ` · ${e.category}` : ""}
                </div>
                {e.notes && <div className="mt-1 whitespace-pre-line text-xs text-[var(--text-body)]">{e.notes}</div>}
              </div>
            ))}
          </Card>

          <MoonPanel date={selected} />
        </div>
      </div>

      {modal && (
        <EventForm event={editEvent} defaultDate={selected}
                   onClose={() => { setModal(false); setEditEvent(null); }} />
      )}
    </div>
  );
}

function Legend({ c, l }: { c: string; l: string }) {
  return <span className="flex items-center gap-1"><span className="h-2 w-2 rounded-full" style={{ background: c }} /> {l}</span>;
}

/* La luna del día seleccionado, con la lunación entera debajo en ocho discos. Lleva la única
   cadena de la vista: es la sección con nombre propio. */
function MoonPanel({ date }: { date: string }) {
  const d = new Date(date + "T00:00");
  const ph = moonPhase(d);
  const illum = Math.round(moonIllum(ph) * 100);
  const age = Math.round(ph * 29.53);

  // Ocho fases repartidas por el mes del día seleccionado.
  const days = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
  const strip = Array.from({ length: 8 }, (_, i) => {
    const day = Math.round(1 + (i * (days - 1)) / 7);
    return { day, date: new Date(d.getFullYear(), d.getMonth(), day) };
  });

  return (
    <Card rank="pozo" className="flex flex-col">
      <SectionBand sigil="circulo" label="La luna" fill="cadena" count={`${illum}%`} />

      <div className="mt-4 flex items-center gap-5">
        <svg width="132" height="132" viewBox="-70 -70 140 140" fill="none" className="shrink-0"
             role="img" aria-label={`${moonName(ph)}, ${illum}% iluminada`}>
          <circle cx="0" cy="0" r="64" stroke="var(--gr-edge)" strokeWidth="1" />
          <circle cx="0" cy="0" r="52" stroke="var(--border-strong)" strokeWidth="1" strokeDasharray="2 5" />
          <path d={moonPath(ph, 46)} fill="var(--gr-ink-bright)" fillOpacity="0.88" />
          <circle cx="0" cy="0" r="46" stroke="var(--border-strong)" strokeWidth="0.8" />
        </svg>
        <div className="min-w-0">
          <div className="gr-emphasis">{moonName(ph)}</div>
          <div className="mt-1.5 tabular text-xs text-[var(--text-muted)]">{illum}% iluminada</div>
          <div className="tabular text-xs text-[var(--text-muted)]">día {age} de la lunación</div>
        </div>
      </div>

      <div className="mt-auto pt-4">
        <div className="mb-2.5 flex items-center gap-2">
          <span className="font-label text-xs text-[var(--text-muted)]">
            La lunación de {MONTHS_ES[d.getMonth()].toLowerCase()}
          </span>
          <span className="h-px flex-1 bg-[var(--gr-edge)]" />
        </div>
        <div className="flex justify-between gap-1">
          {strip.map((m) => (
            <div key={m.day} className="flex flex-col items-center gap-1.5">
              <MoonDisc date={m.date} opacity={m.day === d.getDate() ? 1 : 0.55} />
              <span className={`tabular text-2xs ${m.day === d.getDate() ? "text-[var(--gr-arcane-bright)]" : "text-[var(--text-faint)]"}`}>
                {m.day}
              </span>
            </div>
          ))}
        </div>
      </div>
    </Card>
  );
}

function MonthGrid({ cursor, today, dots, selected, onSelect }: {
  cursor: Date; today: string; dots: Record<string, string[]>; selected: string; onSelect: (d: string) => void;
}) {
  const year = cursor.getFullYear();
  const month = cursor.getMonth();
  const cells = monthCells(year, month);

  return (
    <Card rank="rubric">
      {/* El mes en Cinzel y el año en números romanos a su lado: es la portada del mes, no un
          rótulo de card. Los días siguen en Inter tabular: Cinzel no tiene cifras tabulares. */}
      <div className="gr-sangrado mb-3.5 flex items-baseline gap-3">
        <span className="gr-emphasis tracking-[0.08em] uppercase">{MONTHS_ES[month]}</span>
        <span className="gr-rubrica text-[var(--text-muted)]">{toRoman(year)}</span>
        <span className="h-px flex-1 self-center bg-[var(--gr-edge)]" />
        <span className="gr-rombo self-center" />
      </div>
      <div className="grid grid-cols-7 gap-1">
        {WEEKDAYS_ES.map((w) => (
          <div key={w} className="pb-1.5 text-center font-label text-2xs tracking-[0.1em] text-[var(--text-faint)]">{w}</div>
        ))}
        {cells.map((d, i) => {
          if (d === null) return <div key={i} />;
          const iso = isoDate(new Date(year, month, d));
          const ds = dots[iso] ?? [];
          return (
            <button
              key={i}
              onClick={() => onSelect(iso)}
              aria-label={iso}
              aria-pressed={iso === selected}
              /* Teléfono: celdas de 44px con los puntos debajo del número. lg: las de 96px de la v1. */
              className={`flex min-h-11 flex-col rounded-md border p-1 text-left text-sm tabular transition-colors lg:min-h-[96px] lg:p-2 ${
                iso === selected
                  ? "border-[var(--gr-arcane)] bg-[var(--gr-arcane-deep)]"
                  : "border-[var(--gr-edge)] bg-[var(--gr-surface-sunken)] hover:border-[var(--border-strong)]"
              } ${iso === today ? "text-[var(--gr-arcane-bright)]" : "text-[var(--text-muted)]"}`}
            >
              {/* Hoy se marca con color, no cambiando de tipografía. */}
              <span className={iso === today ? "font-semibold" : ""}>{d}</span>
              <span className="mt-auto flex flex-wrap gap-[3px]">
                {ds.slice(0, 6).map((c, j) => <span key={j} data-dot={c} className="h-[5px] w-[5px] rounded-full" style={{ background: c }} />)}
              </span>
            </button>
          );
        })}
      </div>
    </Card>
  );
}

function WeekGrid({ cursor, events, sessions, selected, onSelect }: {
  cursor: Date; events: CalendarEvent[]; sessions: CalendarSession[]; selected: string; onSelect: (d: string) => void;
}) {
  const monday = new Date(cursor);
  monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7));
  const days = Array.from({ length: 7 }, (_, i) => {
    const d = new Date(monday);
    d.setDate(d.getDate() + i);
    return d;
  });
  const hours = Array.from({ length: 16 }, (_, i) => i + 7); // 7:00 – 22:00
  const slots = sessions.map((s) => ({ s, ...sessionSlot(s.finished_at) }));

  return (
    <Card title="Semana">
      <div className="overflow-x-auto">
        <div className="grid min-w-[640px]" style={{ gridTemplateColumns: "40px repeat(7, 1fr)" }}>
          <div />
          {days.map((d) => (
            <button key={d.toISOString()} onClick={() => onSelect(isoDate(d))}
              className={`min-h-11 pb-1 text-center text-xs font-display lg:min-h-0 ${isoDate(d) === selected ? "text-[var(--purple-main)]" : "text-[var(--text-muted)]"}`}>
              {WEEKDAYS_ES[(d.getDay() + 6) % 7]} {d.getDate()}
            </button>
          ))}
          {hours.map((h) => (
            <div key={h} className="contents">
              <div className="border-t border-[var(--gr-edge)] py-2 pr-1 text-right text-xs tabular text-[var(--text-faint)]">{h}:00</div>
              {days.map((d) => {
                const iso = isoDate(d);
                const evs = events.filter((e) => e.start_at.slice(0, 10) === iso && Number(e.start_at.slice(11, 13)) === h);
                const ss = slots.filter((x) => x.date === iso && x.hour === h);
                return (
                  <div key={iso + h} className="min-h-[28px] border-t border-l border-[var(--gr-edge)] p-[2px]">
                    {evs.map((e) => (
                      <div key={`${e.id}-${e.start_at}`} className="mb-[2px] rounded px-1 text-xs text-[var(--gr-void)]" style={{ background: e.color }}>{e.title}</div>
                    ))}
                    {ss.map(({ s }) => (
                      <div key={s.id} className="rounded bg-[var(--purple-deep)] px-1 text-xs text-[var(--gr-arcane-bright)]">🍅 {s.work_minutes}m</div>
                    ))}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </Card>
  );
}

export type EventFormValues = {
  title: string; date: string; startTime: string; endTime: string; category: string; color: string;
  notes: string; recurrence: Recurrence; until: string;
};

/** Lo que el formulario manda, o por qué no se puede guardar. El servidor valida lo mismo
 *  (`calendar::validate`); aquí se dice antes, en vez de con un rechazo al sincronizar. */
export function eventPayload(f: EventFormValues): { input: EventInput } | { problem: string } {
  if (!f.title.trim()) return { problem: "Escribe un título" };
  if (!f.date || !f.startTime) return { problem: "Falta la fecha o la hora de inicio" };
  if (f.endTime && f.endTime < f.startTime) return { problem: "El fin va antes del inicio" };
  const until = f.recurrence !== "none" && f.until ? f.until : null;
  if (until && until < f.date) return { problem: "«Hasta» va antes del primer evento" };
  return {
    input: {
      title: f.title.trim(),
      category: f.category.trim() || null,
      color: f.color,
      notes: f.notes.trim() || null,
      start_at: `${f.date}T${f.startTime}`,
      end_at: f.endTime ? `${f.date}T${f.endTime}` : null,
      recurrence: f.recurrence,
      recurrence_until: until,
    },
  };
}

function EventForm({ event, defaultDate, onClose }: { event: EventMaster | null; defaultDate: string; onClose: () => void }) {
  const [f, setF] = useState<EventFormValues>(() => ({
    title: event?.title ?? "",
    date: event ? event.start_at.slice(0, 10) : defaultDate,
    startTime: event ? hhmm(event.start_at) : "09:00",
    endTime: event ? hhmm(event.end_at) : "10:00",
    category: event?.category ?? "",
    color: event?.color ?? DOT_COLORS.event,
    notes: event?.notes ?? "",
    recurrence: event?.recurrence ?? "none",
    until: event?.recurrence_until ?? "",
  }));
  const set = <K extends keyof EventFormValues>(k: K) => (v: EventFormValues[K]) => setF((p) => ({ ...p, [k]: v }));
  const result = eventPayload(f);

  const save = () => {
    if (!("input" in result)) return;
    if (event) calendarActions.update(event, result.input);
    else calendarActions.create(result.input);
    onClose();
  };

  return (
    <Modal title={event ? "Editar evento" : "Nuevo evento"} onClose={onClose}>
      {/* Un evento que se repite no tiene «esta vez»: se guarda un solo maestro y se expande al
          leer. Decirlo antes de tocar la fecha, que es la que arrastra la serie entera. */}
      {event && event.recurrence !== "none" && (
        <p className="mb-3 rounded-md border border-[var(--gr-edge)] bg-[var(--gr-surface-sunken)] px-2.5 py-2 text-xs text-[var(--text-muted)]">
          Esto edita <b className="text-[var(--text-body)]">toda la serie</b>. La fecha es la
          del primer evento: cambiarla mueve todas las repeticiones.
        </p>
      )}
      <Field label="Título"><input className="input" value={f.title} onChange={(e) => set("title")(e.target.value)} /></Field>
      <Field label="Fecha"><input type="date" className="input" value={f.date} onChange={(e) => set("date")(e.target.value)} /></Field>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Inicio"><input type="time" className="input" value={f.startTime} onChange={(e) => set("startTime")(e.target.value)} /></Field>
        <Field label="Fin"><input type="time" className="input" value={f.endTime} onChange={(e) => set("endTime")(e.target.value)} /></Field>
      </div>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Categoría"><input className="input" value={f.category} onChange={(e) => set("category")(e.target.value)} /></Field>
        <Field label="Color"><input type="color" className="input h-9 p-1" value={f.color} onChange={(e) => set("color")(e.target.value)} /></Field>
      </div>
      <Field label="Notas"><textarea className="input" rows={2} value={f.notes} onChange={(e) => set("notes")(e.target.value)} /></Field>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Repetir">
          <select className="input" value={f.recurrence} onChange={(e) => set("recurrence")(e.target.value as Recurrence)}>
            <option value="none">No se repite</option>
            <option value="daily">Cada día</option>
            <option value="weekly">Cada semana</option>
          </select>
        </Field>
        {f.recurrence !== "none" && (
          <Field label="Hasta (opcional)"><input type="date" className="input" value={f.until} onChange={(e) => set("until")(e.target.value)} /></Field>
        )}
      </div>
      {"problem" in result && <p className="mb-2 text-xs text-[var(--text-muted)]">{result.problem}</p>}
      <div className="mt-2 flex justify-end gap-2">
        <button className="btn" onClick={onClose}>Cancelar</button>
        <button className="btn btn-primary" onClick={save} disabled={"problem" in result}>Guardar</button>
      </div>
    </Modal>
  );
}
