import { useState } from "react";
import { v7 as uuidv7 } from "uuid";
import { IconPlus, IconRosette, IconTrash } from "@tabler/icons-react";
import {
  ledgerActions, ledgerRequests, monthLabel, parseBudget, planEntry, useLedgerDirect, useLedgerUsage, type EntryDraft,
  type MonthClose,
} from "../api/ledger";
import { HoldButton } from "../components/ui/HoldButton";
import { Field, Modal } from "../components/ui/Modal";
import { confirm } from "../confirm";
import { chartPalette } from "../theme-tokens";
import { formatMoney, parseMoney } from "../utils";
import type { Account, Flow, LedgerBudget, LedgerCategory, LedgerSummary, SavingsGoal } from "../types";

/*
 * Los diálogos del Erario de la v1 (fase-5-erario.md, 5.8.6), aparte para que la vista se lea.
 *
 * Aportar y cerrar el mes van por la cola. Arcas, partidas, cercos y reliquias, no: necesitan
 * conexión, y si fallan el diálogo queda abierto con lo escrito (el motivo sale en un aviso).
 * El id de lo nuevo nace al abrir el diálogo: reintentar no duplica.
 */

const INPUT = "input text-base lg:text-sm";
const BTN = "btn min-h-11 lg:min-h-0";
const MAX_AMOUNT = 10 ** 12;

const Dot = ({ color }: { color: string }) => (
  <span className="inline-block h-2 w-2 shrink-0 rounded-xs" style={{ background: color }} />
);

/* ----------------------------------------------------------------- reliquias */

/** Crear una reliquia: hacia qué se ahorra, cuánto, y en qué arca vive. */
export function GoalModal({ accounts, onClose }: { accounts: Account[]; onClose: () => void }) {
  const direct = useLedgerDirect();
  const [id] = useState(() => uuidv7());
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  // por defecto el arca de ahorro si la hay: es donde vive este dinero
  const [accountId, setAccountId] = useState(accounts.find((a) => a.kind === "savings")?.id ?? accounts[0]?.id ?? "");
  const [deadline, setDeadline] = useState("");

  const minor = parseMoney(target);
  const badTarget = target.trim() !== "" && (minor === null || minor <= 0 || minor > MAX_AMOUNT);
  const valid = name.trim() !== "" && target.trim() !== "" && !badTarget && accountId !== "";

  const submit = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!valid || direct.pending) return;
    const ok = await direct.run(ledgerRequests.createGoal({
      id, name: name.trim(), target_minor: minor!, account_id: accountId, deadline: deadline || null,
    }));
    if (ok) onClose();
  };

  return (
    <Modal title="Nueva reliquia" onClose={onClose}>
      <form onSubmit={submit}>
        <Field label="Hacia qué ahorras">
          <input className={INPUT} placeholder="Sable nuevo" value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        </Field>
        <Field label="Cuánto (COP)">
          <input className={`${INPUT} tabular`} inputMode="numeric" placeholder="1.200.000" value={target} onChange={(e) => setTarget(e.target.value)} />
        </Field>
        <Field label="En qué arca vive">
          <select className={INPUT} value={accountId} onChange={(e) => setAccountId(e.target.value)}>
            {accounts.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
          </select>
        </Field>
        <Field label="Para cuándo (opcional)">
          <input className={`${INPUT} tabular`} type="date" value={deadline} onChange={(e) => setDeadline(e.target.value)} />
        </Field>
        {badTarget && <p role="alert" className="mb-2 text-xs text-[var(--danger)]">La meta va de 1 peso a un billón.</p>}
        <p className="text-2xs text-[var(--text-muted)]">
          El progreso sale de los traspasos que marques como aporte, no del saldo del
          arca: así dos reliquias en la misma arca llevan cada una su cuenta.
        </p>
        <div className="mt-4 flex justify-end gap-2">
          <button type="button" className={BTN} onClick={onClose}>Cancelar</button>
          <button type="submit" className={`${BTN} btn-primary`} disabled={!valid || direct.pending}>
            {direct.pending ? "Guardando…" : "Crear"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

/** Aportar a una reliquia: un traspaso de verdad, marcado con la meta. */
export function ContributeModal({ goal, accounts, today, onClose }: {
  goal: SavingsGoal;
  accounts: Account[];
  today: string;
  onClose: () => void;
}) {
  const home = accounts.find((a) => a.id === goal.account_id)?.name;
  const origins = accounts.filter((a) => a.id !== goal.account_id && !a.archived);
  const [d, setD] = useState<EntryDraft>({
    kind: "transfer", amount: "", concept: `Aporte · ${goal.name}`, date: today,
    accountId: origins[0]?.id ?? "", counterId: goal.account_id, categoryId: "", goalId: goal.id,
  });
  const [tried, setTried] = useState(false);
  const set = (patch: Partial<EntryDraft>) => setD((old) => ({ ...old, ...patch }));
  const plan = planEntry(d, { id: null, now: new Date(), goals: [goal] });

  const submit = (ev: React.FormEvent) => {
    ev.preventDefault();
    if ("error" in plan) return setTried(true);
    ledgerActions.save(plan.request);
    onClose();
  };

  /* Un aporte es un traspaso de verdad, así que necesita un arca de la que salir. Con una sola no
     queda ninguna, y el desplegable salía vacío con el botón apagado para siempre (v1). */
  if (origins.length === 0) {
    return (
      <Modal title={`Aportar a ${goal.name}`} onClose={onClose}>
        <p className="font-prose text-sm text-[var(--text-body)]">
          Un aporte es un traspaso: el dinero tiene que salir de otra arca y entrar en{" "}
          <span className="text-[var(--text-primary)]">{home ?? "la de la reliquia"}</span>. Ahora mismo no hay ninguna otra.
        </p>
        <p className="mt-2 text-xs text-[var(--text-muted)]">
          Crea una segunda arca —la cuenta de donde sale el dinero— y vuelve aquí.
        </p>
        <div className="mt-4 flex justify-end">
          <button className={BTN} onClick={onClose}>Entendido</button>
        </div>
      </Modal>
    );
  }

  return (
    <Modal title={`Aportar a ${goal.name}`} onClose={onClose}>
      <form onSubmit={submit} noValidate>
        <p className="mb-3 text-xs text-[var(--text-muted)]">
          Faltan <span className="tabular text-[var(--text-primary)]">{formatMoney(goal.target_minor - goal.saved_minor)}</span>.
          El aporte se anota como traspaso a {home ?? "su arca"}.
        </p>
        <Field label="Cuánto (COP)">
          <input className={`${INPUT} tabular`} inputMode="numeric" placeholder="100.000" autoFocus
                 value={d.amount} onChange={(e) => set({ amount: e.target.value })} />
        </Field>
        <Field label="Desde qué arca">
          <select className={INPUT} value={d.accountId} onChange={(e) => set({ accountId: e.target.value })}>
            {origins.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
          </select>
        </Field>
        <Field label="Fecha">
          <input className={`${INPUT} tabular`} type="date" max={today} value={d.date} onChange={(e) => set({ date: e.target.value })} />
        </Field>
        {"error" in plan && (tried || d.amount.trim() !== "") && (
          <p role="alert" className="text-xs text-[var(--danger)]">{plan.error}.</p>
        )}
        <div className="mt-4 flex justify-end gap-2">
          <button type="button" className={BTN} onClick={onClose}>Cancelar</button>
          <button type="submit" className={`${BTN} btn-primary`}>Aportar</button>
        </div>
      </form>
    </Modal>
  );
}

/* -------------------------------------------------------------------- cierre */

/** Cerrar el mes: mirar lo que pasó, escribir qué cambia, y cobrar una vez.
 *
 *  Es la pantalla que justifica el módulo: lo que cambia la conducta no es anotar, es la revisión.
 *  Por eso paga como la revisión semanal y no como un asiento (v1). */
export function CloseMonthModal({ month, summary: s, categories, review, unsynced, onClose }: {
  month: string;
  summary: LedgerSummary;
  categories: LedgerCategory[];
  review: MonthClose | null;
  unsynced: number;
  onClose: () => void;
}) {
  const [id] = useState(() => review?.id ?? uuidv7());
  const [worked, setWorked] = useState(review?.what_worked ?? "");
  const [leaked, setLeaked] = useState(review?.what_leaked ?? "");
  const [change, setChange] = useState(review?.next_change ?? "");
  const [rating, setRating] = useState<number | null>(review?.rating ?? null);

  const submit = () => {
    ledgerActions.close(month, id, {
      what_worked: worked.trim() || null,
      what_leaked: leaked.trim() || null,
      next_change: change.trim() || null,
      rating,
    });
    onClose();
  };

  const worst = s.by_category
    .filter((c) => c.kind === "expense" && (c.budget_minor ?? 0) > 0)
    .sort((a, b) => b.total_minor / b.budget_minor! - a.total_minor / a.budget_minor!)[0];
  const line = (label: string, value: string) => (
    <div className="flex justify-between gap-3">
      <span>{label}</span>
      <span className="tabular text-right text-[var(--text-primary)]">{value}</span>
    </div>
  );
  const area = (label: string, value: string, onChange: (v: string) => void, placeholder: string) => (
    <Field label={label}>
      <textarea className={`${INPUT} min-h-[56px] resize-y`} value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} />
    </Field>
  );

  return (
    <Modal title={`${review ? "Revisión de" : "Cerrar"} ${monthLabel(month)}`} onClose={onClose}>
      <div className="mb-4 space-y-1 border-b border-[var(--gr-edge)] pb-3 text-xs text-[var(--text-muted)]">
        {line("Gastado", formatMoney(s.expense_minor) + (s.budget_total_minor > 0 ? ` de ${formatMoney(s.budget_total_minor)}` : ""))}
        {line("Ingresado", formatMoney(s.income_minor))}
        {worst && line(
          "Partida más apretada",
          `${categories.find((c) => c.id === worst.category_id)?.name ?? "Partida"} · ${Math.round((worst.total_minor / worst.budget_minor!) * 100)}%`,
        )}
        {s.unclassified_count > 0 && (
          <div className="flex justify-between text-[var(--gr-amber)]">
            <span>Sin clasificar</span>
            <span className="tabular">{s.unclassified_count}</span>
          </div>
        )}
        {unsynced > 0 && <div>Cifras sin contar {unsynced} por sincronizar</div>}
      </div>

      {area("Qué funcionó", worked, setWorked, "El cerco de alimentación aguantó todo el mes.")}
      {area("Por dónde se fue", leaked, setLeaked, "Salidas de fin de semana, sin cerco.")}
      {area("Qué cambia el mes que viene", change, setChange, "Asignarle un cerco a Ocio.")}
      {/* No es un `Field`: su `label` llevaría el toque en el rótulo al primer botón */}
      <div role="group" aria-label="Cómo salió el mes" className="mb-3">
        <span className="mb-1 block font-label text-xs text-[var(--text-muted)]">Cómo salió el mes</span>
        <div className="flex gap-1">
          {[1, 2, 3, 4, 5].map((n) => (
            <button
              key={n}
              type="button"
              aria-pressed={rating === n}
              onClick={() => setRating(rating === n ? null : n)}
              className={`min-h-11 flex-1 rounded-md border py-1 text-xs transition-colors lg:min-h-0 ${
                rating === n
                  ? "border-[var(--border-accent)] bg-[var(--gr-arcane-deep)] text-[var(--gr-arcane-bright)]"
                  : "border-[var(--gr-edge)] text-[var(--text-muted)] hover:text-[var(--text-body)]"
              }`}
            >
              {n}
            </button>
          ))}
        </div>
      </div>

      {/* Se dice antes de pulsar: reabrir un cierre actualiza el texto y no vuelve a pagar. */}
      <p className="mt-4 text-2xs text-[var(--text-muted)]">
        {review ? "Ya cerrado — editar no vuelve a otorgar XP" : "Cerrar el mes otorga 30 XP, una vez"}
      </p>
      <div className="mt-2 flex items-center justify-end gap-2">
        <button className={BTN} onClick={onClose}>Cancelar</button>
        {/* Sellar el mes es uno de los dos oros legítimos del erario y se cobra una sola vez: se
            mantiene pulsado. Editar una revisión ya sellada no paga y es un botón normal (v1). */}
        {review ? (
          <button className={`${BTN} btn-primary`} onClick={submit}>Guardar</button>
        ) : (
          <HoldButton tone="gilded" className="min-h-11 lg:min-h-0" icon={<IconRosette size={13} />} completeLabel="Sellado" onComplete={submit}>
            Sellar el mes
          </HoldButton>
        )}
      </div>
    </Modal>
  );
}

/* -------------------------------------------------------------------- cercos */

/** Fijar el cerco de cada partida EN EL MES QUE SE ESTÁ VIENDO.
 *
 *  El cerco es un dato de un mes, no una propiedad de la partida: guardar aquí no toca ningún mes
 *  anterior. Lo prerrellenado puede venir arrastrado de un mes previo, y el modal lo dice (v1). */
export function BudgetModal({ month, categories, budgets, onClose }: {
  month: string;
  /** las de gasto, activas */
  categories: LedgerCategory[];
  budgets: LedgerBudget[];
  onClose: () => void;
}) {
  const direct = useLedgerDirect();
  // lo que había al abrir: un refresco con el diálogo abierto no pisa lo escrito
  const [lines] = useState(() => categories.map((c) => {
    const b = budgets.find((x) => x.category_id === c.id && x.amount_minor > 0);
    return { ...c, amount: b?.amount_minor ?? 0, from: b && b.source_month !== month ? b.source_month : null };
  }));
  const [draft, setDraft] = useState<Record<string, string>>(() =>
    Object.fromEntries(lines.map((l) => [l.id, l.amount > 0 ? formatMoney(l.amount, "COP", { symbol: false }) : ""])));

  const items = lines.map((l) => ({ category_id: l.id, amount_minor: parseBudget(draft[l.id]) }));
  const bad = items.some((i) => i.amount_minor === null);
  const total = items.reduce((sum, i) => sum + (i.amount_minor ?? 0), 0);
  const inherited = lines.filter((l) => l.from).length;

  const submit = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (bad || direct.pending) return;
    // Se manda TODO el mes: un campo vacío vale 0, que es «este mes, sin cerco», y corta el
    // arrastre a propósito (v1).
    const ok = await direct.run(ledgerRequests.setBudgets(month, items.map((i) => ({ ...i, amount_minor: i.amount_minor! }))));
    if (ok) onClose();
  };

  return (
    <Modal title={`Asignaciones · ${monthLabel(month)}`} onClose={onClose}>
      <form onSubmit={submit}>
        <p className="mb-3 text-xs text-[var(--text-muted)]">
          Lo que le asignas a cada partida <b className="text-[var(--text-body)]">este mes</b>.
          En blanco es sin cerco. Los meses siguientes heredan esto hasta que les
          pongas otra cosa; los anteriores no se tocan.
        </p>
        <div className="max-h-[42vh] space-y-2 overflow-y-auto p-1">
          {lines.map((l) => (
            <label key={l.id} className="flex items-center gap-3">
              <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 text-xs text-[var(--text-body)]">
                <Dot color={l.color} />
                <span className="min-w-0 break-words">{l.name}</span>
                {l.from && <span className="text-2xs text-[var(--text-muted)]">· viene de {monthLabel(l.from)}</span>}
              </span>
              <input
                className="input tabular min-h-11 !w-32 shrink-0 text-right text-base lg:min-h-0 lg:text-xs"
                inputMode="numeric"
                placeholder="sin cerco"
                value={draft[l.id]}
                onChange={(e) => setDraft({ ...draft, [l.id]: e.target.value })}
              />
            </label>
          ))}
        </div>
        <div className="mt-3 flex items-baseline justify-between border-t border-[var(--gr-edge)] pt-3 text-xs">
          <span className="font-label text-2xs text-[var(--text-muted)]">Asignado en total</span>
          <span className="tabular font-semibold text-[var(--text-primary)]">{formatMoney(total)}</span>
        </div>
        {inherited > 0 && (
          <p className="mt-2 text-2xs text-[var(--text-muted)]">
            {inherited === 1 ? "Una partida trae" : `${inherited} partidas traen`} su cerco de un mes anterior.
            Al guardar {inherited === 1 ? "queda fijada" : "quedan fijadas"} para {monthLabel(month)}.
          </p>
        )}
        {bad && <p role="alert" className="mt-2 text-xs text-[var(--danger)]">Hay un monto que no se entiende.</p>}
        <div className="mt-4 flex justify-end gap-2">
          <button type="button" className={BTN} onClick={onClose}>Cancelar</button>
          <button type="submit" className={`${BTN} btn-primary`} disabled={bad || direct.pending}>
            {direct.pending ? "Guardando…" : "Guardar"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

/* --------------------------------------------------------------------- arcas */

export function AccountModal({ account, onClose }: { account: Account | null; onClose: () => void }) {
  const direct = useLedgerDirect();
  const [id] = useState(() => account?.id ?? uuidv7());
  const [name, setName] = useState(account?.name ?? "");
  const [kind, setKind] = useState(account?.kind ?? "bank");
  const [opening, setOpening] = useState(account ? formatMoney(account.opening_minor, "COP", { symbol: false }) : "");
  // <input type="color"> exige un hex literal
  const [color, setColor] = useState(() => account?.color ?? chartPalette().arcane);

  // Un saldo de apertura vacío es cero, no un error (v1).
  const minor = opening.trim() === "" ? 0 : parseMoney(opening);
  const badOpening = minor === null || Math.abs(minor) > MAX_AMOUNT;
  const valid = name.trim() !== "" && !badOpening;

  const submit = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!valid || direct.pending) return;
    const input = { name: name.trim(), kind, opening_minor: minor!, color };
    if (await direct.run(account ? ledgerRequests.updateAccount(account, input) : ledgerRequests.createAccount({ id, ...input }))) onClose();
  };

  const retire = async () => {
    if (!account || !(await confirm({
      title: `Retirar «${account.name}»`,
      message: "Si tiene asientos o reliquias se archiva y su historial se queda intacto; si nunca se usó, se borra. "
        + "Una arca retirada deja de ofrecerse para anotar, y se puede restaurar desde la lista.",
      confirmLabel: "Retirar",
      danger: true,
    }))) return;
    if (await direct.run(ledgerRequests.retireAccount(account))) onClose();
  };

  return (
    <Modal title={account ? "Editar arca" : "Abrir arca"} onClose={onClose}>
      <form onSubmit={submit}>
        <Field label="Nombre">
          <input className={INPUT} value={name} onChange={(e) => setName(e.target.value)} placeholder="Cuenta de ahorros" autoFocus />
        </Field>
        <Field label="Tipo">
          <select className={INPUT} value={kind} onChange={(e) => setKind(e.target.value)}>
            <option value="cash">Efectivo</option>
            <option value="bank">Banco</option>
            <option value="savings">Ahorro</option>
            <option value="debt">Deuda</option>
          </select>
        </Field>
        <div className="flex gap-3">
          <div className="min-w-0 flex-1">
            <Field label="Saldo de apertura (COP)">
              {/* una deuda abre en negativo, y el teclado numérico de Android no trae el signo */}
              <input className={`${INPUT} tabular`} value={opening} inputMode={kind === "debt" ? "text" : "numeric"}
                     onChange={(e) => setOpening(e.target.value)} placeholder={kind === "debt" ? "-800.000" : "0"} />
            </Field>
          </div>
          <div className="w-16">
            <Field label="Color">
              <input type="color" className="input h-11 p-1 lg:h-9" value={color} onChange={(e) => setColor(e.target.value)} />
            </Field>
          </div>
        </div>
        {badOpening && (
          <p role="alert" className="mb-3 text-xs text-[var(--danger)]">
            {minor === null ? "No se entiende ese saldo de apertura." : "El saldo de apertura pasa de un billón de pesos."}
          </p>
        )}
        <div className="mt-4 flex justify-end gap-2">
          {account && (
            <button type="button" className={`${BTN} btn-ghost mr-auto text-[var(--danger)]`} onClick={retire} disabled={direct.pending}>
              <IconTrash size={13} /> Retirar
            </button>
          )}
          <button type="button" className={`${BTN} btn-ghost`} onClick={onClose}>Cancelar</button>
          <button type="submit" className={`${BTN} btn-primary`} disabled={!valid || direct.pending}>{account ? "Guardar" : "Abrir"}</button>
        </div>
      </form>
    </Modal>
  );
}

/* ------------------------------------------------------------------ partidas */

/**
 * El catálogo de partidas: crear, renombrar, recolorear y retirar.
 *
 * **El tipo no se edita**: una de gasto que pasara a ingreso reinterpretaría el signo de todo lo ya
 * clasificado con ella. Los campos guardan al perder el foco y solo si cambiaron (v1).
 */
export function CategoriesModal({ categories, onClose }: { categories: LedgerCategory[]; onClose: () => void }) {
  const direct = useLedgerDirect();
  const usage = useLedgerUsage();
  const [id, setId] = useState(() => uuidv7());
  const [name, setName] = useState("");
  const [kind, setKind] = useState<Flow>("expense");
  const [color, setColor] = useState(() => chartPalette().arcane);

  const count = (c: LedgerCategory) => usage.data && (usage.data.find((u) => u.category_id === c.id)?.entry_count ?? 0);
  const retired = categories.filter((c) => c.archived);

  const add = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!name.trim() || direct.pending) return;
    if (await direct.run(ledgerRequests.createCategory({ id, name: name.trim(), kind, color }))) {
      setName("");
      setId(uuidv7());
    }
  };

  const rename = async (c: LedgerCategory, input: HTMLInputElement) => {
    const next = input.value.trim();
    if (next === c.name) return;
    // un nombre vacío o repetido no se queda escrito como si valiera
    if (!next || !(await direct.run(ledgerRequests.updateCategory(c, { name: next })))) input.value = c.name;
  };

  const retire = async (c: LedgerCategory) => {
    const n = count(c);
    const kept = "sigue contando en los totales del mes; lo que cambia es que deja de ofrecerse para clasificar lo nuevo. "
      + "Se puede restaurar desde esta lista.";
    if (!(await confirm({
      title: `Retirar «${c.name}»`,
      message: n === undefined ? `Si algún asiento la usa, se archiva y ${kept} Si no la usa ninguno, se borra.`
        : n === 0 ? "No la usa ningún asiento, así que se borra, con sus cercos."
        : n === 1 ? `Se archiva. Su único asiento conserva esta partida y ${kept}`
        : `Se archiva. Sus ${n} asientos conservan esta partida, que ${kept}`,
      confirmLabel: "Retirar",
      danger: true,
    }))) return;
    await direct.run(ledgerRequests.retireCategory(c));
  };

  const group = (title: string, flow: Flow) => {
    const rows = categories.filter((c) => !c.archived && c.kind === flow);
    if (rows.length === 0) return null;
    return (
      <div className="mb-3">
        <p className="mb-1 font-label text-2xs text-[var(--text-faint)]">{title}</p>
        {rows.map((c) => (
          <div key={c.id} className="flex items-center gap-2 border-b border-[var(--gr-edge)] py-1 last:border-none">
            <input
              key={c.color}
              type="color" defaultValue={c.color} aria-label={`Color de «${c.name}»`}
              className="h-11 w-8 shrink-0 cursor-pointer rounded-xs border-none bg-transparent p-0 lg:h-5 lg:w-5"
              // el `change` nativo llega al cerrar el selector; el `onChange` de React, con cada tono que se roza
              ref={(el) => {
                const save = () => void direct.run(ledgerRequests.updateCategory(c, { color: el!.value }));
                el?.addEventListener("change", save);
                return () => el?.removeEventListener("change", save);
              }}
            />
            <input
              key={c.name}
              className="input min-w-0 flex-1 text-base lg:!py-1 lg:text-sm"
              defaultValue={c.name} aria-label={`Nombre de «${c.name}»`} enterKeyHint="done"
              onBlur={(e) => void rename(c, e.currentTarget)}
              onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
            />
            <span className="w-20 shrink-0 whitespace-nowrap text-right tabular text-2xs text-[var(--text-faint)]">
              {count(c) ?? "—"} {count(c) === 1 ? "asiento" : "asientos"}
            </span>
            <button
              type="button"
              onClick={() => retire(c)}
              aria-label={`Retirar «${c.name}»`}
              className="grid h-11 w-11 shrink-0 place-items-center text-[var(--text-faint)] hover:text-[var(--gr-oxblood)] lg:h-7 lg:w-7"
            >
              <IconTrash size={14} />
            </button>
          </div>
        ))}
      </div>
    );
  };

  return (
    <Modal title="Partidas del erario" onClose={onClose}>
      {retired.length === categories.length && <p className="mb-3 text-xs text-[var(--text-muted)]">Ninguna partida.</p>}
      {group("Gastos", "expense")}
      {group("Ingresos", "income")}

      {retired.length > 0 && (
        <div className="mb-3 border-t border-[var(--gr-edge)] pt-2">
          <p className="mb-1 font-label text-2xs text-[var(--text-faint)]">Retiradas</p>
          {retired.map((c) => (
            <div key={c.id} className="flex items-center gap-2 py-1 text-xs text-[var(--text-faint)]">
              <Dot color={c.color} />
              <span className="min-w-0 flex-1 break-words">{c.name}</span>
              <button type="button" className="min-h-11 text-[var(--purple-main)] hover:underline lg:min-h-0"
                      aria-label={`Restaurar «${c.name}»`} disabled={direct.pending}
                      onClick={() => direct.run(ledgerRequests.updateCategory(c, { archived: false }, "Restaurar"))}>
                Restaurar
              </button>
            </div>
          ))}
        </div>
      )}

      <form onSubmit={add} className="border-t border-[var(--gr-edge)] pt-3">
        <Field label="Nueva partida">
          <input className={INPUT} value={name} placeholder="Suscripciones" onChange={(e) => setName(e.target.value)} />
        </Field>
        <div className="flex items-center gap-2">
          <select className={`${INPUT} min-w-0 flex-1`} aria-label="Tipo de la partida nueva" value={kind} onChange={(e) => setKind(e.target.value as Flow)}>
            <option value="expense">Gasto</option>
            <option value="income">Ingreso</option>
          </select>
          <input type="color" className="input h-11 !w-12 shrink-0 p-1 lg:h-9" aria-label="Color de la partida nueva"
                 value={color} onChange={(e) => setColor(e.target.value)} />
          <button type="submit" className={`${BTN} btn-primary shrink-0`} disabled={!name.trim() || direct.pending}>
            <IconPlus size={13} /> Añadir
          </button>
        </div>
      </form>
    </Modal>
  );
}
